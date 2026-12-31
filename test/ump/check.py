#!/usr/bin/env python3
# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
"""Reads what the two sides of the first run of the UMP (Universal MIDI (Musical Instrument Digital Interface) Packet) port printed (run.sh) and says, check
by check, if the port did what the standard asks. Exit 0 only when every check passed.

    check.py <output of the device> <output of the peer>
"""
import json
import re
import sys


def steps_of(lines):
    """The peer's lines, in a list for each step."""
    steps, name = {}, "start"
    for line in lines:
        if line.startswith("step "):
            name = line[5:].strip()
        steps.setdefault(name, []).append(line.strip())
    return steps


def packets(lines):
    return [[int(word, 16) for word in line.split()[1:]] for line in lines if line.startswith("packet ")]


def messages(lines):
    return [[int(byte, 16) for byte in line.split()[1:]] for line in lines if line.startswith("message ")]


def main():
    device = open(sys.argv[1], encoding="utf-8", errors="replace").read().splitlines()
    steps = steps_of(open(sys.argv[2], encoding="utf-8", errors="replace").read().splitlines())
    joined = next((lines for name, lines in steps.items() if name.startswith("joined")), [])
    checks = []

    def check(name, passed, seen=""):
        checks.append(passed)
        print(("PASS  " if passed else "FAIL  ") + name + (f"   [{seen}]" if seen and not passed else ""))

    # the sequencer knows the endpoint and its block
    endpoint = next((line for line in joined if line.startswith("sequencer endpoint")), "")
    block = next((line for line in joined if line.startswith("sequencer block")), "")
    check("the sequencer was told the endpoint: name, manufacturer 7D 00 00, one static block, both protocols",
          'name="WBS XTM MIDI UMP TEST' in endpoint and "manufacturer=7D0000" in endpoint and "blocks=1" in endpoint and "capabilities=0300" in endpoint and "protocol=0100" in endpoint, endpoint)
    check("the sequencer was told the function block: active, group 1, both ways", 'name="Ward-Beck modules"' in block and "active=1" in block and "first_group=0" in block and "groups=1" in block and "direction=3" in block, block)

    # endpoint discovery
    found = packets(steps.get("endpoint discovery", []))
    information = next((words for words in found if words[0] >> 16 == 0xF001), None)
    check("Endpoint Info Notification: one static function block, MIDI 1.0 and MIDI 2.0 Protocol", information is not None and information[1] == 0x81000300, str(information))
    kinds = {(words[0] >> 16) & 0x3FF for words in found if words[0] >> 28 == 0xF}
    check("Device Identity, Endpoint Name, Product Instance and Stream Configuration Notifications", {0x02, 0x03, 0x04, 0x06} <= kinds, str(sorted(kinds)))
    name_bytes = b"".join(b"".join(word.to_bytes(4, "big") for word in words)[2:] for words in found if (words[0] >> 16) & 0x3FF == 0x03)
    check("the endpoint name comes back whole from its packets", name_bytes.rstrip(b"\0").decode("ascii", "replace").startswith("WBS XTM MIDI UMP TEST"), repr(name_bytes))
    configuration = next((words for words in found if (words[0] >> 16) & 0x3FF == 0x06), [0])
    check("the configuration starts as the MIDI 1.0 Protocol", configuration[0] == 0xF0060100, hex(configuration[0]))

    # function blocks
    found = packets(steps.get("function block discovery", []))
    check("Function Block Info and Name Notifications", any((words[0] >> 16) & 0x3FF == 0x11 for words in found) and any((words[0] >> 16) & 0x3FF == 0x12 for words in found), str(found))

    # MIDI-CI over System Exclusive 7 packets
    heard = messages(steps.get("capability inquiry discovery", []))
    reply = next((message for message in heard if len(message) > 16 and message[1:3] == [0x7E, 0x7F] and message[3:5] == [0x0D, 0x71]), None)
    check("a Reply to Discovery arrives, put together from its packets, to the identifier 01 02 03 04", reply is not None and reply[10:14] == [1, 2, 3, 4], str(heard)[:200])
    check("the reply names the manufacturer 7D 00 00", reply is not None and reply[14:17] == [0x7D, 0, 0])

    # protocol negotiation
    asked = steps.get("ask for the MIDI 2.0 Protocol", [])
    check("a Stream Configuration Request for the MIDI 2.0 Protocol is answered with it", [0xF0060200, 0, 0, 0] in packets(asked), str(packets(asked)))
    check("the sequencer then has the client and the endpoint in the MIDI 2.0 Protocol", any("protocol=0200" in line for line in asked) and any(line == "sequencer client version=2" for line in asked), str(asked))

    # the 32-bit control change reaches the console
    consoles = [json.loads(line[8:]) for line in device if line.startswith("console ")]
    pans = [console["pan"] for console in consoles if "pan" in console]
    expected = (0x80400000 / 0xFFFFFFFF) * 2 - 1
    check("the control change with 32 bits moved the console's PAN to its exact value (7 bits cannot say it)", any(abs(pan - expected) < 1e-6 for pan in pans) and 0 < expected < 1 / 127, f"{pans} expected {expected}")

    # the console's own change goes out with 32 bits
    out = [words for words in packets(steps.get("listen for the console", [])) if words[0] >> 28 == 0x4 and (words[0] >> 20) & 0xF == 0xB]
    wanted = round((0.001 + 1) / 2 * 0xFFFFFFFF)
    check("a change of the console went out as a MIDI 2.0 control change with 32 bits", any(words[0] == 0x40B00A00 and abs(words[1] - wanted) <= 1 for words in out), f"{[[hex(word) for word in words] for words in out]} wanted {wanted:#x}")

    back = steps.get("ask for the MIDI 1.0 Protocol", [])
    check("a request for the MIDI 1.0 Protocol is answered with it, and the sequencer has it", [0xF0060100, 0, 0, 0] in packets(back) and any("protocol=0100" in line for line in back), str(back))
    print(f"{sum(checks)} of {len(checks)} checks passed")
    return 0 if all(checks) else 1


if __name__ == "__main__":
    sys.exit(main())
