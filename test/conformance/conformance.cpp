// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
// Conformance with a second implementation: the JUCE MIDI (Musical Instrument Digital Interface) CI, MIDI-CI (MIDI Capability Inquiry), device as the initiator, our
// device (rust/examples/conformance_device.rs) as the responder. The messages cross as lines of text between the two
// processes: no MIDI port is opened. Run it with test/conformance/run.sh.

#include <juce_events/juce_events.h>
#include <juce_midi_ci/juce_midi_ci.h>

#include <cstdio>
#include <deque>
#include <string>
#include <sys/wait.h>
#include <unistd.h>

using namespace juce;
using namespace juce::midi_ci;

// The other process, spoken to by lines.
class Responder
{
public:
    explicit Responder (const char* program)
    {
        int toChild[2], fromChild[2];
        if (pipe (toChild) != 0 || pipe (fromChild) != 0)
            std::exit (2);
        child = fork();
        if (child == 0)
        {
            dup2 (toChild[0], 0);
            dup2 (fromChild[1], 1);
            close (toChild[1]);
            close (fromChild[0]);
            execl (program, program, static_cast<char*> (nullptr));
            _exit (127);
        }
        close (toChild[0]);
        close (fromChild[1]);
        input = fdopen (toChild[1], "w");
        output = fdopen (fromChild[0], "r");
    }

    ~Responder()
    {
        fclose (input);
        fclose (output);
        waitpid (child, nullptr, 0);
    }

    // Says one line and gives the lines of the answer, up to the line with a dot.
    StringArray say (const String& line)
    {
        fprintf (input, "%s\n", line.toRawUTF8());
        fflush (input);
        StringArray answers;
        char buffer[16384];
        while (fgets (buffer, sizeof (buffer), output) != nullptr)
        {
            const auto answer = String (buffer).trim();
            if (answer == ".")
                return answers;
            answers.add (answer);
        }
        std::fprintf (stderr, "the responder stopped\n");
        std::exit (2);
    }

private:
    pid_t child {};
    FILE* input {};
    FILE* output {};
};

// Holds what the JUCE device sends until it is carried across.
struct Outbox : public DeviceMessageHandler
{
    void processMessage (ump::BytesOnGroup message) override
    {
        String line ("F0");
        for (auto byte : message.bytes)
            line << " " << String::toHexString (static_cast<int> (byte)).paddedLeft ('0', 2);
        lines.push_back (line + " F7");
    }

    std::deque<String> lines;
};

struct Heard : public DeviceListener
{
    void deviceAdded (MUID unique) override { devices.push_back (unique); }
    void messageNotAcknowledged (MUID, Message::NAK) override { ++refusals; }
    void profileStateReceived (MUID, ChannelInGroup) override { ++profileReplies; }
    void profilePresenceChanged (MUID, ChannelInGroup, Profile found, bool) override { profile = found; }
    void profileEnablementChanged (MUID, ChannelInGroup, Profile changed, int channels) override
    {
        profile = changed;
        enabled.push_back (channels > 0);
    }
    void propertySubscriptionDataReceived (MUID, const PropertySubscriptionData& data) override
    {
        commands.push_back (data.header.command);
        bodies.add (String::fromUTF8 (reinterpret_cast<const char*> (data.body.data()), static_cast<int> (data.body.size())));
    }
    void propertySubscriptionChanged (SubscriptionKey, const std::optional<String>& identifier) override { subscribed = identifier.has_value(); }

    std::vector<MUID> devices;
    std::optional<Profile> profile;
    std::vector<bool> enabled;
    std::vector<PropertySubscriptionCommand> commands;
    StringArray bodies;
    int refusals = 0, profileReplies = 0;
    bool subscribed = false;
};

class Run
{
public:
    explicit Run (const char* program) : responder (program)
    {
        device.addListener (heard);
    }

    int all()
    {
        discovery();
        if (heard.devices.size() != 1)
            return failures;
        profiles();
        properties();
        subscription();
        std::printf ("%d checks, %d failed\n", checks, failures);
        return failures;
    }

private:
    void check (bool passed, const char* what)
    {
        ++checks;
        failures += passed ? 0 : 1;
        std::printf ("%s %s\n", passed ? "ok  " : "FAIL", what);
    }

    void give (const String& line)
    {
        MemoryBlock bytes;
        bytes.loadFromHexString (line);
        const auto size = bytes.getSize();
        if (size > 2)
            device.processMessage ({ 0, Span<const std::byte> (static_cast<const std::byte*> (bytes.getData()) + 1, size - 2) });
    }

    // Carries messages until both sides are quiet.
    void settle()
    {
        for (int round = 0; round < 64; ++round)
        {
            device.sendPendingMessages();
            if (outbox.lines.empty())
                return;
            const auto line = outbox.lines.front();
            outbox.lines.pop_front();
            for (const auto& answer : responder.say (line))
                give (answer);
        }
    }

    // Has the responder do something on its own side, and takes what it says.
    void tell (const String& line)
    {
        for (const auto& answer : responder.say (line))
            give (answer);
        settle();
    }

    void discovery()
    {
        device.sendDiscovery();
        settle();
        check (heard.devices.size() == 1, "discovery finds one device");
    }

    void profiles()
    {
        const auto unique = heard.devices.front();
        const ChannelInGroup whole = ChannelInGroup::wholeBlock;
        device.sendProfileInquiry (unique, whole);
        settle();
        if (const auto* state = device.getProfileStateForMuid (unique, ChannelAddress {}.withGroup (0).withChannel (whole)))
            if (const auto active = state->getActive(); active.size() == 1)
                heard.profile = active.front();
        check (heard.profileReplies > 0 && heard.profile.has_value(), "profile inquiry gives one profile");
        if (! heard.profile.has_value())
            return;
        device.sendProfileEnablement (unique, whole, *heard.profile, 0);
        settle();
        check (! heard.enabled.empty() && ! heard.enabled.back(), "set profile off is reported disabled");
        device.sendProfileEnablement (unique, whole, *heard.profile, 1);
        settle();
        check (! heard.enabled.empty() && heard.enabled.back(), "set profile on is reported enabled");
    }

    // One Get; gives the status and the body.
    std::pair<int, var> get (const String& resource)
    {
        PropertyRequestHeader header;
        header.resource = resource;
        std::pair<int, var> result { 0, {} };
        device.sendPropertyGetInquiry (heard.devices.front(), header, [&result] (const PropertyExchangeResult& reply)
        {
            const auto body = reply.getBody();
            result = { reply.getHeaderAsReplyHeader().status,
                       JSON::parse (String::fromUTF8 (reinterpret_cast<const char*> (body.data()), static_cast<int> (body.size()))) };
        });
        settle();
        return result;
    }

    int set (const String& resource, const String& body)
    {
        PropertyRequestHeader header;
        header.resource = resource;
        header.setPartial = true;
        int status = 0;
        device.sendPropertySetInquiry (heard.devices.front(), header,
                                       Span<const std::byte> (reinterpret_cast<const std::byte*> (body.toRawUTF8()), body.getNumBytesAsUTF8()),
                                       [&status] (const PropertyExchangeResult& reply) { status = reply.getHeaderAsReplyHeader().status; });
        settle();
        return status;
    }

    void properties()
    {
        device.sendPropertyCapabilitiesInquiry (heard.devices.front());
        settle();
        check (get ("ResourceList").second.size() >= 2, "Get ResourceList");
        check (get ("DeviceInfo").second["model"].toString().isNotEmpty(), "Get DeviceInfo");
        check (static_cast<double> (get ("X-State").second["parameters"]["faders/1/level"]) == -3.0, "Get X-State");
        check (static_cast<double> (get ("State").second["parameters"]["faders/1/level"]) == -3.0, "the name of before, State, is still answered");
        check (get ("X-ParameterList").second.size() >= 1, "Get X-ParameterList");
        check (get ("Nothing").first == 404, "an unknown resource is 404");
        check (set ("X-State", R"({"parameters":{"faders/1/level":-9.0}})") == 200, "partial Set X-State");
        check (static_cast<double> (get ("X-State").second["parameters"]["faders/1/level"]) == -9.0, "the Set is read back");
    }

    void subscription()
    {
        PropertySubscriptionHeader header;
        header.resource = "X-State";
        header.command = PropertySubscriptionCommand::start;
        device.beginSubscription (heard.devices.front(), header);
        settle();
        check (heard.subscribed, "subscribe X-State");
        tell ("change -20.0");
        check (! heard.commands.empty() && heard.commands.back() == PropertySubscriptionCommand::partial && heard.bodies[heard.bodies.size() - 1].contains ("-20"),
               "a change arrives as partial");
        const auto before = heard.commands.size();
        tell ("grow");
        check (heard.commands.size() > before && heard.commands.back() == PropertySubscriptionCommand::notify, "a changed list arrives as notify");
        check (heard.refusals == 0, "nothing was refused");
    }

    Responder responder;
    Outbox outbox;
    Heard heard;
    Device device { DeviceOptions {}
                        .withOutputs ({ &outbox })
                        .withDeviceInfo ({ { std::byte { 0x7d }, std::byte {}, std::byte {} }, { std::byte { 1 }, std::byte {} }, { std::byte { 1 }, std::byte {} }, {} })
                        .withFeatures (DeviceFeatures {}.withProfileConfigurationSupported().withPropertyExchangeSupported())
                        .withMaxSysExSize (4096) };
    int checks = 0, failures = 0;
};

int main (int argumentCount, char** argumentValues)
{
    if (argumentCount < 2)
    {
        std::fprintf (stderr, "usage: midi_conformance <path of conformance_device>\n");
        return 2;
    }
    ScopedJuceInitialiser_GUI juce;
    Run run (argumentValues[1]);
    return run.all() == 0 ? 0 : 1;
}
