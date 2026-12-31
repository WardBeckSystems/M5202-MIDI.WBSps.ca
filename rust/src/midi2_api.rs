// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MIDI (Musical Instrument Digital Interface) 2.0's API (Application Programming Interface), thread and port.
//!
//! GET /api/midi2: {running, control, own: [device], heard: [device]}
//! GET /api/midi2/log?since=n: {next, rows: [{n, way, text}]}
//! POST /api/midi2: {"discover": true} | {"control": true or false} | {"send": "F0 7E … F7"} (the generator)

use crate::midi2_node::{Node, MANUFACTURER_IDENTIFIER};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

static CONTROL: AtomicBool = AtomicBool::new(true);
static RUNNING: AtomicBool = AtomicBool::new(false);
static DISCOVER: AtomicBool = AtomicBool::new(false);

static GIVEN: OnceLock<String> = OnceLock::new();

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
        outbox().push(bytes_of(text).ok_or("send: a System Exclusive message in hexadecimal, F0 … F7")?);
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

    /// Sends one System Exclusive message to every subscriber.
    fn say(sequencer: &Seq, port: i32, bytes: Vec<u8>) {
        node().note("OUT", &bytes);
        let mut event = Event::new_ext(EventType::Sysex, bytes);
        event.set_source(port);
        event.set_subs();
        event.set_direct();
        let _ = sequencer.event_output_direct(&mut event);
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
        let name = std::ffi::CString::new(format!("WBS2 {}", identifier())).map_err(|error| error.to_string())?;
        sequencer.set_client_name(&name).map_err(fault)?;
        let own = sequencer.client_id().map_err(fault)?;
        let capabilities = PortCap::READ | PortCap::SUBS_READ | PortCap::WRITE | PortCap::SUBS_WRITE;
        let port = sequencer.create_simple_port(c"MIDI 2.0", capabilities, PortType::MIDI_GENERIC | PortType::APPLICATION).map_err(fault)?;
        let mut joined = HashMap::new();
        let mut waiting: VecDeque<Vec<u8>> = VecDeque::new();
        let mut partial: HashMap<(i32, i32), Vec<u8>> = HashMap::new();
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
                join(&sequencer, own, port, everyone, &mut joined);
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
            {
                let mut input = sequencer.input();
                while input.event_input_pending(true).unwrap_or(0) > 0 {
                    let Ok(event) = input.event_input() else { break };
                    if event.get_type() != EventType::Sysex {
                        continue;
                    }
                    let source = event.get_source();
                    let Some(piece) = event.get_ext() else { continue };
                    // a long message comes in pieces
                    let gathered = partial.entry((source.client, source.port)).or_default();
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
                    let bytes = std::mem::take(gathered);
                    let name = joined.get(&(source.client, source.port)).cloned().unwrap_or_default();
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
                say(&sequencer, port, bytes);
            }
            if wbs_common::is_shutting_down() {
                say_farewell(|bytes| say(&sequencer, port, bytes));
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
