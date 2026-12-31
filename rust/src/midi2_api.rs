// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MIDI (Musical Instrument Digital Interface) 2.0's API (Application Programming Interface), thread and port.
//!
//! GET /api/midi2: {running, control, own: [device], heard: [device]}
//! GET /api/midi2/log?since=n: {next, rows: [{n, way, text}]}
//! POST /api/midi2: {"discover": true} | {"control": true or false} | {"send": "F0 7E … F7"} (the generator)

use crate::midi2_node::{Node, MANUFACTURER_IDENTIFIER};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

static CONTROL: AtomicBool = AtomicBool::new(true);
static RUNNING: AtomicBool = AtomicBool::new(false);
static DISCOVER: AtomicBool = AtomicBool::new(false);

/// The most messages of the generator that wait to be sent.
const MOST_WAITING: usize = 256;

/// The protocol of the UMP (Universal MIDI Packet) port: 0 while there is none, else 1 (MIDI 1.0) or 2 (MIDI 2.0).
static PACKET_PROTOCOL: AtomicU8 = AtomicU8::new(0);
/// True when the sequencer was told the endpoint and its function block.
static REGISTERED: AtomicBool = AtomicBool::new(false);

static GIVEN: OnceLock<String> = OnceLock::new();
static NAMED: OnceLock<String> = OnceLock::new();
/// True in a first run: the port joins no other client, it only answers the ones that join it.
static ALONE: AtomicBool = AtomicBool::new(false);

/// The name of the sequencer client: "WBS2 <identifier>", or the name that a test gave.
fn client_name() -> String {
    NAMED.get().cloned().unwrap_or_else(|| format!("WBS2 {}", identifier()))
}

/// Runs the port under a given identifier and client name. Why: a first run of the UMP port beside a running Tap must
/// not be joined by it, and Taps join each client whose name starts with "WBS2 ".
#[cfg(target_os = "linux")]
pub fn run_named(identifier: String, name: String) -> Result<(), String> {
    let _ = GIVEN.set(identifier);
    let _ = NAMED.set(name);
    ALONE.store(true, Ordering::Relaxed);
    RUNNING.store(true, Ordering::Relaxed);
    let result = port::run();
    RUNNING.store(false, Ordering::Relaxed);
    result
}

/// Lays these parameters out as the devices of the port. Why: the first-run example has no Tap behind it.
pub fn lay(parameters: Vec<wbs_plugin::params::Parameter>) {
    node().lay(parameters.into_iter());
}

fn identifier() -> &'static str {
    GIVEN.get().map_or_else(|| crate::bucket_midi::unique_identifier(), String::as_str)
}

/// Runs the port under a given identifier. Why: the example that tries two of them.
#[cfg(target_os = "linux")]
pub fn run_as(identifier: String) -> Result<(), String> {
    let _ = GIVEN.set(identifier);
    port::run()
}

fn node() -> MutexGuard<'static, Node> {
    static NODE: OnceLock<Mutex<Node>> = OnceLock::new();
    NODE.get_or_init(|| Mutex::new(Node::new(identifier().to_string()))).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn outbox() -> MutexGuard<'static, Vec<Vec<u8>>> {
    static OUTBOX: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
    OUTBOX.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn status() -> Value {
    let mut listing = node().listing();
    listing["running"] = json!(RUNNING.load(Ordering::Relaxed));
    listing["control"] = json!(CONTROL.load(Ordering::Relaxed));
    listing["manufacturer_identifier"] = json!(MANUFACTURER_IDENTIFIER);
    // the packet port: none (the MIDI 1.0 port carries the messages), or its protocol and if the sequencer knows the endpoint
    listing["packets"] = match PACKET_PROTOCOL.load(Ordering::Relaxed) {
        0 => Value::Null,
        protocol => json!({"protocol": if protocol == 2 { "MIDI 2.0" } else { "MIDI 1.0" }, "registered": REGISTERED.load(Ordering::Relaxed)}),
    };
    listing
}

pub fn log(query: &str) -> Value {
    let since: u64 = query.split('&').find_map(|pair| pair.strip_prefix("since=")).and_then(|text| text.parse().ok()).unwrap_or(0);
    let node = node();
    let rows: Vec<Value> = node.log.iter().filter(|row| row.0 > since).map(|(number, way, text)| json!({"count": number, "way": way, "text": text})).collect();
    json!({"next": node.log.back().map_or(since, |row| row.0), "rows": rows})
}

/// Reads "F0 7E … F7".
fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let bytes: Option<Vec<u8>> = text.split_whitespace().map(|word| u8::from_str_radix(word, 16).ok()).collect();
    bytes.filter(|bytes| bytes.len() >= 2 && bytes.len() <= 4096 && bytes[0] == 0xf0 && bytes.last() == Some(&0xf7) && bytes[1..bytes.len() - 1].iter().all(|byte| *byte < 128))
}

pub fn control(request: &Map<String, Value>) -> Result<Value, String> {
    if let Some(on) = request.get("control").and_then(Value::as_bool) {
        CONTROL.store(on, Ordering::Relaxed);
    }
    if request.get("discover").and_then(Value::as_bool) == Some(true) {
        DISCOVER.store(true, Ordering::Relaxed);
    }
    if let Some(text) = request.get("send").and_then(Value::as_str) {
        let bytes = bytes_of(text).ok_or("send: a System Exclusive message in hexadecimal, F0 … F7")?;
        // nothing empties the queue while the port does not run, and a full one is not added to (tools issue 41)
        if !RUNNING.load(Ordering::Relaxed) {
            return Err("send: the MIDI 2.0 port does not run".into());
        }
        let mut waiting = outbox();
        if waiting.len() >= MOST_WAITING {
            return Err("send: too many messages wait".into());
        }
        waiting.push(bytes);
    }
    Ok(status())
}

/// Starts the port. Not in a Tap that tells nobody about itself.
pub fn start() {
    if !wbs_common::profile::announce_with(Some("WBS_BUCKET_MIDI_LIVE")) {
        return;
    }
    // The exit waits for this thread (at most 2 seconds): it says Invalidate MUID (MIDI Unique Identifier) when the Tap
    // stops, and `std::process::exit` would otherwise end it before it has said so.
    #[cfg(target_os = "linux")]
    let hold = wbs_common::exit_hold::hold_exit();
    #[cfg(target_os = "linux")]
    std::thread::Builder::new()
        .name("midi2".into())
        .spawn(move || {
            let _hold = hold;
            RUNNING.store(true, Ordering::Relaxed);
            if let Err(error) = port::run() {
                wbs_log::warn("MIDI", &format!("MIDI 2.0 off: {error}"));
            }
            RUNNING.store(false, Ordering::Relaxed);
        })
        .ok();
}

/// One ALSA (Advanced Linux Sound Architecture) sequencer client "WBS2 <identifier>" with one port. Other Taps are
/// joined by themselves; other devices only when DISCOVER is pushed.
#[cfg(target_os = "linux")]
mod port {
    use super::*;
    use alsa::seq::{Addr, ClientIter, Event, EventType, PortCap, PortIter, PortSubscribe, PortType, Seq};
    use std::collections::{HashMap, VecDeque};
    use std::time::{Duration, Instant};
    use wbs_plugin::params;

    fn join(sequencer: &Seq, own: i32, port: i32, everyone: bool, joined: &mut HashMap<(i32, i32), String>) {
        for client in ClientIter::new(sequencer) {
            let Ok(name) = client.get_name().map(String::from) else { continue };
            let tap = name.starts_with("WBS2 ");
            // never the system, the loop-through port, or this Tap's other clients
            if client.get_client() == own || client.get_client() == 0 || name.starts_with("WBS ") || name.starts_with("Midi Through") || name.starts_with("PipeWire") || !(tap || everyone) {
                continue;
            }
            for other in PortIter::new(sequencer, client.get_client()) {
                let capabilities = other.get_capability();
                let address = Addr { client: client.get_client(), port: other.get_port() };
                if capabilities.contains(PortCap::READ | PortCap::SUBS_READ) {
                    if let Ok(subscription) = PortSubscribe::empty() {
                        subscription.set_sender(address);
                        subscription.set_dest(Addr { client: own, port });
                        let _ = sequencer.subscribe_port(&subscription);
                        joined.insert((address.client, address.port), name.clone());
                    }
                }
                if !tap && capabilities.contains(PortCap::WRITE | PortCap::SUBS_WRITE) {
                    if let Ok(subscription) = PortSubscribe::empty() {
                        subscription.set_sender(Addr { client: own, port });
                        subscription.set_dest(address);
                        let _ = sequencer.subscribe_port(&subscription);
                    }
                }
            }
        }
    }

    /// What carries the System Exclusive messages: a MIDI 1.0 port, or a UMP (Universal MIDI Packet) one.
    pub(super) trait Transport {
        /// The sequencer's client and port numbers of it.
        fn address(&self) -> (i32, i32);
        /// Sends one System Exclusive message to every subscriber.
        fn say(&mut self, bytes: Vec<u8>);
        /// The complete messages that have arrived, each with the client and port that sent it.
        fn hear(&mut self) -> Vec<((i32, i32), Vec<u8>)>;
        /// Sends the control changes with 32 bits that the layer has for the port. A MIDI 1.0 port has none.
        fn say_control_changes(&mut self) {}
    }

    const CAPABILITIES: PortCap = PortCap::READ.union(PortCap::SUBS_READ).union(PortCap::WRITE).union(PortCap::SUBS_WRITE);
    const KIND: PortType = PortType::MIDI_GENERIC.union(PortType::APPLICATION);

    /// The MIDI 1.0 port, on the sequencer handle that also lists and joins.
    struct Bytes<'sequencer> {
        sequencer: &'sequencer Seq,
        address: (i32, i32),
        partial: HashMap<(i32, i32), Vec<u8>>,
    }

    impl Transport for Bytes<'_> {
        fn address(&self) -> (i32, i32) {
            self.address
        }

        fn say(&mut self, bytes: Vec<u8>) {
            let mut event = Event::new_ext(EventType::Sysex, bytes);
            event.set_source(self.address.1);
            event.set_subs();
            event.set_direct();
            let _ = self.sequencer.event_output_direct(&mut event);
        }

        fn hear(&mut self) -> Vec<((i32, i32), Vec<u8>)> {
            let mut heard = Vec::new();
            let mut input = self.sequencer.input();
            while input.event_input_pending(true).unwrap_or(0) > 0 {
                let Ok(event) = input.event_input() else { break };
                if event.get_type() != EventType::Sysex {
                    continue;
                }
                let source = event.get_source();
                let Some(piece) = event.get_ext() else { continue };
                // a long message comes in pieces
                let gathered = self.partial.entry((source.client, source.port)).or_default();
                if piece.first() == Some(&0xf0) {
                    gathered.clear();
                }
                gathered.extend(piece);
                if gathered.last() != Some(&0xf7) {
                    if gathered.len() > 1 << 16 {
                        gathered.clear();
                    }
                    continue;
                }
                heard.push(((source.client, source.port), std::mem::take(gathered)));
            }
            heard
        }
    }

    /// The UMP port. A message is answered in the group that it came in.
    struct Packets {
        port: crate::midi2_ump_port::Port,
        endpoint: crate::midi2_ump::Endpoint,
        gatherers: HashMap<(i32, i32), crate::midi2_ump::Gatherer>,
        group: u8,
    }

    impl Transport for Packets {
        fn address(&self) -> (i32, i32) {
            (self.port.client, self.port.port)
        }

        fn say(&mut self, bytes: Vec<u8>) {
            for packet in crate::midi2_ump::system_exclusive(self.group, &bytes) {
                self.port.send(&packet);
            }
        }

        fn say_control_changes(&mut self) {
            for change in crate::layer::take_control_changes() {
                self.port.send(&change.words());
            }
        }

        fn hear(&mut self) -> Vec<((i32, i32), Vec<u8>)> {
            let mut heard = Vec::new();
            while let Some((source, words)) = self.port.receive() {
                let before = self.endpoint.protocol;
                for answer in crate::midi2_ump::answers(&words, &mut self.endpoint) {
                    self.port.send(&answer);
                }
                if self.endpoint.protocol != before {
                    self.chose();
                }
                self.channel_voice(&words);
                let source = (i32::from(source.client), i32::from(source.port));
                if let Some((group, message)) = self.gatherers.entry(source).or_default().take(&words) {
                    self.group = group;
                    heard.push((source, message));
                }
            }
            heard
        }
    }

    impl Packets {
        /// A peer chose the other protocol: the sequencer is told, and the layer sends 32 bits or stops.
        fn chose(&mut self) {
            let protocol = self.endpoint.protocol;
            if let Err(error) = self.port.set_protocol(protocol) {
                wbs_log::warn("MIDI", &format!("MIDI 2.0: the protocol stays: {error}"));
                self.endpoint.protocol = if protocol == crate::midi2_ump::MIDI_2_0 { crate::midi2_ump::MIDI_1_0 } else { crate::midi2_ump::MIDI_2_0 };
                return;
            }
            REGISTERED.store(self.port.register(&self.endpoint).is_ok(), Ordering::Relaxed);
            PACKET_PROTOCOL.store(protocol, Ordering::Relaxed);
            crate::layer::set_high_resolution(protocol == crate::midi2_ump::MIDI_2_0);
            wbs_log::information("MIDI", &format!("MIDI 2.0: a peer chose the MIDI {protocol}.0 Protocol"));
        }

        /// A control change with 32 bits moves the console through the layer, once a peer chose the MIDI 2.0
        /// Protocol. In the MIDI 1.0 Protocol the port carries System Exclusive only: the layer's own pair
        /// ("WBS XTM MIDI") is where a control change of 7 bits goes, and it must not move the console two times.
        fn channel_voice(&self, words: &[u32]) {
            if self.endpoint.protocol != crate::midi2_ump::MIDI_2_0 {
                return;
            }
            if let Some(change) = crate::midi2_ump::ControlChange::of(words) {
                crate::layer::on_control_change(change);
            }
        }
    }

    fn packets(name: &std::ffi::CStr) -> Result<Packets, String> {
        let port = crate::midi2_ump_port::Port::open(name, c"MIDI 2.0", CAPABILITIES.bits() | crate::midi2_ump_port::CAPABILITY_ENDPOINT, KIND.bits() | crate::midi2_ump_port::KIND_PACKETS)?;
        let endpoint = crate::midi2_ump::Endpoint {
            name: name.to_string_lossy().into_owned(),
            product_instance: identifier().bytes().filter(u8::is_ascii_graphic).take(16).map(char::from).collect(),
            manufacturer: MANUFACTURER_IDENTIFIER,
            revision: [0; 4],
            block_name: "Ward-Beck modules".into(),
            protocol: crate::midi2_ump::MIDI_1_0,
        };
        match port.register(&endpoint) {
            Ok(()) => REGISTERED.store(true, Ordering::Relaxed),
            Err(error) => wbs_log::warn("MIDI", &format!("MIDI 2.0: the sequencer was not told the endpoint: {error}")),
        }
        PACKET_PROTOCOL.store(endpoint.protocol, Ordering::Relaxed);
        Ok(Packets { port, endpoint, gatherers: HashMap::new(), group: 0 })
    }

    /// The UMP port when `WBS_MIDI2_UMP` is 1 (not tried on a live sequencer yet), else and failing that the MIDI 1.0 one.
    fn transport<'sequencer>(sequencer: &'sequencer Seq, name: &std::ffi::CStr) -> Result<Box<dyn Transport + 'sequencer>, String> {
        let fault = |error: alsa::Error| error.to_string();
        if std::env::var("WBS_MIDI2_UMP").as_deref() == Ok("1") {
            match packets(name) {
                Ok(packets) => return Ok(Box::new(packets)),
                Err(error) => wbs_log::warn("MIDI", &format!("MIDI 2.0 without UMP: {error}")),
            }
        }
        sequencer.set_client_name(name).map_err(fault)?;
        let port = sequencer.create_simple_port(c"MIDI 2.0", CAPABILITIES, KIND).map_err(fault)?;
        let own = sequencer.client_id().map_err(fault)?;
        Ok(Box::new(Bytes { sequencer, address: (own, port), partial: HashMap::new() }))
    }

    /// Sends one message and notes it.
    fn say(transport: &mut dyn Transport, bytes: Vec<u8>) {
        node().note("OUT", &bytes);
        transport.say(bytes);
    }

    /// Takes each message that arrived: its answers wait to be sent, its parameters are set.
    fn take(transport: &mut dyn Transport, joined: &HashMap<(i32, i32), String>, waiting: &mut VecDeque<Vec<u8>>) {
        for (source, bytes) in transport.hear() {
            let name = joined.get(&source).cloned().unwrap_or_default();
            let (answers, sets) = {
                let mut node = node();
                node.note("IN", &bytes);
                node.received(&name, &bytes)
            };
            waiting.extend(answers);
            for (parameter, value) in sets.into_iter().filter(|_| CONTROL.load(Ordering::Relaxed)) {
                if let Err(error) = params::set(&parameter.path, &value) {
                    wbs_log::warn("MIDI", &format!("MIDI 2.0 {}: {error}", parameter.path));
                }
            }
        }
    }

    /// Gives each farewell message to `send`. They are taken first: `send` locks the node too, and a `for` over
    /// `node().farewell()` would keep the node locked until the loop ends.
    pub(super) fn say_farewell(send: impl FnMut(Vec<u8>)) {
        let messages = node().farewell();
        messages.into_iter().for_each(send);
    }

    pub fn run() -> Result<(), String> {
        let fault = |error: alsa::Error| error.to_string();
        let sequencer = Seq::open(None, None, true).map_err(fault)?;
        let name = std::ffi::CString::new(client_name()).map_err(|error| error.to_string())?;
        let mut transport = transport(&sequencer, &name)?;
        let (own, port) = transport.address();
        let mut joined = HashMap::new();
        let mut waiting: VecDeque<Vec<u8>> = VecDeque::new();
        let (mut counted, mut revision) = (0, 0);
        let long_ago = Instant::now() - Duration::from_secs(60);
        let (mut looked, mut read, mut asked) = (long_ago, long_ago, long_ago);
        let mut everyone = false;
        loop {
            let at = Instant::now();
            if params::count() != counted && at.duration_since(looked) >= Duration::from_secs(1) {
                counted = params::count();
                waiting.extend(node().lay(params::served().into_iter().map(|entry| entry.param)));
                revision = 0;
            }
            let pushed = DISCOVER.swap(false, Ordering::Relaxed);
            everyone |= pushed;
            if pushed || at.duration_since(looked) >= Duration::from_secs(2) {
                looked = at;
                if !ALONE.load(Ordering::Relaxed) {
                    join(&sequencer, own, port, everyone, &mut joined);
                }
                // a port that is gone takes its devices with it
                joined.retain(|(client, number), name| {
                    let there = sequencer.get_any_port_info(Addr { client: *client, port: *number }).is_ok();
                    if !there {
                        node().gone(name);
                    }
                    there
                });
            }
            if pushed || at.duration_since(asked) >= Duration::from_secs(10) {
                asked = at;
                let inquiry = node().discovery();
                waiting.push_back(inquiry);
            }
            take(transport.as_mut(), &joined, &mut waiting);
            if at.duration_since(read) >= Duration::from_millis(200) {
                read = at;
                let (now, changed) = params::since_served(revision);
                revision = now;
                let mut node = node();
                for entry in changed {
                    waiting.extend(node.changed(&entry.param.path, &entry.value));
                }
            }
            waiting.extend(outbox().drain(..));
            for bytes in waiting.drain(..waiting.len().min(32)) {
                say(transport.as_mut(), bytes);
            }
            transport.say_control_changes();
            if wbs_common::is_shutting_down() {
                PACKET_PROTOCOL.store(0, Ordering::Relaxed);
                crate::layer::set_high_resolution(false);
                say_farewell(|bytes| say(transport.as_mut(), bytes));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::time::Duration;
    use wbs_plugin::params::Parameter;

    /// Why: nothing empties the queue while the port does not run, so a send must not add to it (tools issue 41).
    #[test]
    fn a_send_is_refused_while_the_port_does_not_run() {
        let request = |text: &str| serde_json::from_str::<Map<String, Value>>(text).unwrap();
        assert!(!RUNNING.load(Ordering::Relaxed));
        assert_eq!(control(&request(r#"{"send": "F0 7E 7F F7"}"#)).unwrap_err(), "send: the MIDI 2.0 port does not run");
        assert!(outbox().is_empty());
        assert!(control(&request(r#"{"send": "F0 80 F7"}"#)).unwrap_err().starts_with("send: a System Exclusive message"));
        assert!(control(&request(r#"{"discover": true}"#)).is_ok());
    }

    /// Why: saying a message notes it in the node, so the node must be free while the farewell is said.
    /// No port is opened; a locked node shows as a time-out.
    #[test]
    fn the_farewell_is_said_with_the_node_free() {
        node().lay([Parameter::number("faders", "faders/1/level", "LEVEL", -80.0, 15.0, "dB", 0.5).read("/a", "/b").write("/a", "$v")].into_iter());
        let expected = node().farewell().len();
        assert!(expected > 0);
        let (said, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            port::say_farewell(|bytes| {
                node().note("OUT", &bytes);
                let _ = said.send(bytes);
            });
        });
        for _ in 0..expected {
            heard.recv_timeout(Duration::from_secs(5)).expect("a farewell message");
        }
    }
}
