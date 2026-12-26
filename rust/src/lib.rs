// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MIDI in the Tap: the MIDI layer of the XTM and the MIDI ANALYZER.
//!
//! Why: the user asked to move the MIDI work into the Tap (user, 2026-12-12: "All of these conversions and hand offs
//! should be there", "all the modules do is control the tap portions that drive it", "the midi needs an analyzer as
//! well").
//!
//! The XTM's MIDI layer, moved out of the browser: MIDI in moves the console (the FADERS rack, /api/faders, called in
//! process through the plugin contract). Each move of the console (by hand, by the Tap, by any page) goes out as the
//! same channel and value. Nothing goes back to where it came from. The ports are midir's (ALSA on Linux, CoreMIDI on
//! macOS, WinMM on Windows).
//!
//! - Its own ports: "WBS XTM MIDI", an input and an output (virtual: Linux and macOS), so that a DAW connects with no
//!   hardware. The worker makes them while the layer is on.
//! - INPUT "*" listens to each port plugged in. A name listens to that port (and the Tap's own). OUTPUT is a port's
//!   name, beside the Tap's own.
//! - Supervision (ports.rs, after APK.plugin.protocol.MIDI): the worker asks for the lists again on the hot-plug
//!   curves, attaches the inputs again when the set changes, and never takes the Tap's own ports for devices.
//! - The analyzer (analyzer.rs): each message on each port, in and out, with what the XTM did with it. While it is
//!   watched (or the layer is on), each input port is attached.
//!
//! This file holds the shared state, the log and the API. Other files:
//! - conf.rs: the settings and midi.json.
//! - layer.rs: the conversions, in and out.
//! - worker.rs: the worker thread and the ports.
//! - map.rs: WBS CC and Mackie HUI.
//! - ports.rs: the port lists and the retry curves.
//! - wire.rs: the grammar of one message.
//! - analyzer.rs: the analyzer.
//! - plugin.rs: the plugin that connects the crate to the Tap host.
//!
//! API:
//! - GET  /api/midi: {on, map, bank, in, out, ins: [names], outs: [names], virtual, scan, absent, table, log}
//! - POST /api/midi: any of {"on": bool, "map": "cc"|"hui", "bank": 1-121 (the first CH), "in": "*"|""|name,
//!   "out": ""|name};
//!   {"send": {"topic": "Output/Dev0/Channel1/Note/60", "payload": "100"}} (wire.rs; Dev0 = the layer's outputs,
//!   Dev n = the n-th of outs)
//! - GET  /api/midi/analyzer?since=<µs>, POST /api/midi/analyzer: analyzer.rs
//!
//! The Tap keeps the settings in midi.json beside the log (WBS_MIDI_FILE sets another path).

pub mod analyzer;
pub mod bucket_midi;
pub mod buckets;
#[cfg(target_os = "linux")]
mod buckets_alsa;
pub mod midi2;
pub mod midi2_api;
pub mod midi2_node;
mod conf;
mod layer;
pub mod map;
mod plugin;
pub mod ports;
pub mod wire;
mod worker;
pub use conf::Conf;
pub use plugin::plug;
pub use worker::start;

use analyzer::Dir;
use conf::{load, save};
use layer::{live, send};
use ports::{Ports, OWN};
use serde_json::{json, Map as Obj, Value};
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;
use worker::open_output;

/// The number of log lines kept for the face.
const LOG_LINES: usize = 20;

/// The shared state of the layer: the settings, the ports found, the log and the times of the last asks.
///
/// Why: the API, the worker and the conversions share it through one mutex. Lock order: LIVE, then STATE, then the
/// analyzer's.
struct State {
    conf: Conf,
    gen: u64,
    ports: Ports,
    scan: String,
    absent: bool,
    log: VecDeque<String>,
    virt: bool,
    attached: Vec<String>,
    face_at: Option<Instant>,
    analyzer_at: Option<Instant>,
}

/// Gives the shared state, locked. On the first call, it loads the saved settings.
///
/// Why: each reader and writer of the settings goes through this lock.
pub(crate) fn state() -> MutexGuard<'static, State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(State { conf: load(), gen: 1, ports: Ports::default(), scan: "not asked yet".into(), absent: false, log: VecDeque::new(), virt: false, attached: Vec::new(), face_at: None, analyzer_at: None })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}


/// Adds a line to the top of the layer's log, and keeps the last LOG_LINES.
///
/// Why: the face shows what came in, what went out and what went wrong.
pub(crate) fn log(line: String) {
    let mut s = state();
    s.log.push_front(line);
    s.log.truncate(LOG_LINES);
}

/// Gives bytes as hex text. Why: the log and the send reply show the bytes.
pub(crate) fn hex(b: &[u8]) -> String {
    wire::sysex_hex(b)
}

// ── The API ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Gives the reply of GET /api/midi. The call records that the face watches.
///
/// Why: the face polls it. While the face watches, the worker keeps the port lists current.
pub fn status() -> Value {
    let mut s = state();
    s.face_at = Some(Instant::now());
    let c = &s.conf;
    json!({"on": c.on, "map": c.map.key(), "bank": c.bank, "in": c.input, "out": c.output,
        "ins": s.ports.inputs, "outs": s.ports.outputs, "virtual": if s.virt { Value::from(OWN) } else { Value::Null },
        "attached": s.attached, "scan": s.scan, "absent": s.absent, "table": map::table(c.map, c.bank), "log": s.log})
}

/// Applies POST /api/midi: a send by hand, or the settings (checked first, saved when changed).
///
/// Why: the face, the parameters and LOGIC change the layer through it.
pub fn control(d: &Obj<String, Value>) -> Result<Value, String> {
    if let Some(x) = d.get("send") {
        return send_by_hand(x);
    }
    {
        let mut s = state();
        let c = s.conf.apply(d)?;
        if c != s.conf {
            save(&c);
            s.conf = c;
            s.gen += 1;
        }
    }
    Ok(status())
}

/// Sends {"send": {"topic", "payload"}}: one message in the wire grammar, to the layer's outputs (Dev0) or a port
/// (Dev n).
///
/// Why: a test, a script or LOGIC (wbs_midi_send) can send any message.
fn send_by_hand(x: &Value) -> Result<Value, String> {
    let topic = x["topic"].as_str().ok_or("send: {\"topic\": \"Output/Dev0/Channel1/Note/60\", \"payload\": \"100\"}")?;
    let payload = x["payload"].as_str().map(str::to_string).unwrap_or_else(|| x["payload"].to_string());
    let (dev, bytes) = wire::output_message(topic, &payload).ok_or(format!("send: {topic} = {payload} is no message (see wire.rs)"))?;
    if dev == 0 {
        let mut l = live();
        if l.outs.is_empty() && l.own_out.is_none() {
            return Err("send: Dev0 is the MIDI layer's outputs, and the layer is off".into());
        }
        send(&mut l, &bytes, "sent by hand");
    } else {
        let name = state().ports.outputs.get(dev - 1).cloned().ok_or(format!("send: there is no Dev{dev} (outs has {})", state().ports.outputs.len()))?;
        let mut c = open_output(&name)?;
        for m in wire::split(&bytes) {
            let did = c.send(&m).map(|_| "sent by hand".to_string()).unwrap_or_else(|e| format!("not sent: {e}"));
            analyzer::record(&name, Dir::Out, &m, did);
        }
    }
    log(format!("OUT {} sent by hand", hex(&bytes)));
    Ok(json!({"ok": true, "dev": dev, "bytes": hex(&bytes)}))
}

/// Gives the reply of GET /api/midi/analyzer (?since=<µs>: the rows after that time; without it, only the stats).
/// A call with `since` records that the analyzer is watched.
///
/// Why: the analyzer face polls it. While it is watched, the worker attaches each input.
pub fn analyzer_status(query: &str) -> Value {
    let since = wbs_plugin::reply::qs_first(query, "since").and_then(|s| s.parse::<u64>().ok());
    if since.is_some() {
        state().analyzer_at = Some(Instant::now());
    }
    analyzer::snapshot(since.unwrap_or(u64::MAX))
}

/// Gives the plugin's devices: the layer and its analyzer.
///
/// Why: GET /api/plugins, NMOS IS-12 and ST 2138 show each device of each plugin.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let s = state();
    let c = &s.conf;
    let mut writes = Vec::new();
    if c.on {
        writes.push(OWN.to_string());
        if !c.output.is_empty() {
            writes.push(c.output.clone());
        }
    }
    vec![
        wbs_plugin::Device {
            id: "midi".into(),
            label: "MIDI".into(),
            kind: "midi-layer".into(),
            on: c.on,
            writes,
            reads: s.attached.clone(),
            endpoints: vec!["/api/midi".into()],
            extra: json!({"map": c.map.key(), "bank": c.bank, "in": c.input, "out": c.output, "virtual": s.virt, "scan": s.scan}),
        },
        wbs_plugin::Device {
            id: "analyzer".into(),
            label: "MIDI ANALYZER".into(),
            kind: "analyzer".into(),
            on: true,
            writes: Vec::new(),
            reads: s.ports.inputs.clone(),
            endpoints: vec!["/api/midi/analyzer".into()],
            extra: json!({"keep_s": analyzer::KEEP_US / 1_000_000}),
        },
    ]
}
