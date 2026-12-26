// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The conversions of the MIDI (Musical Instrument Digital Interface) layer: MIDI in moves the console, and each move of the console goes out as MIDI.
//!
//! Why a separate file: the conversions are one job, with no port I/O of their own, so that the tests can step them.
//! Used by worker.rs (on_midi, tick_out, the outputs), lib.rs (send by hand) and the analyzer rows that they write.

use crate::analyzer::{self, Direction};
use crate::configuration::Configuration;
use crate::map::{self, Control, Hui, Map, CONTROLS};
use crate::ports::OWN;
use crate::{hexadecimal, log, wire};
use midir::MidiOutputConnection;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use wbs_plugin::Reply;

/// A message heard again this soon after the Tap sent it is the Tap's own, back through a loop.
const ECHO: Duration = Duration::from_millis(250);
/// A HUI fader is released this long after its last move.
const TOUCH: Duration = Duration::from_millis(400);

/// What the conversions hold between messages. Lock order: LIVE, then STATE, then the analyzer's.
///
/// Why: a value must never go back to where it came from, and a HUI fader needs its touch state.
pub(crate) struct Live {
    pub(crate) configuration: Configuration,
    /// What the console holds, as last sent or heard, for each (channel, control). Thus a value never goes back to where it
    /// came from.
    pub(crate) known: HashMap<(usize, Control), f64>,
    pub(crate) hui: Hui,
    /// The Tap's own output ("WBS XTM MIDI").
    pub(crate) own_output: Option<MidiOutputConnection>,
    /// The port chosen as OUTPUT.
    pub(crate) outputs: Vec<(String, MidiOutputConnection)>,
    pub(crate) sent: VecDeque<(Vec<u8>, Instant)>,
    pub(crate) touched: [Option<Instant>; 8],
    /// The ports that a control surface of the Tap is picked on.
    pub(crate) claimed: Claimed,
}

/// The names of the ports that a control surface holds: the layer does not listen to the inputs or send to the outputs,
/// so that one knob moves one target (XTM.WBSps.ca#258).
#[derive(Default, Clone, PartialEq, Debug)]
pub(crate) struct Claimed {
    pub(crate) inputs: Vec<String>,
    pub(crate) outputs: Vec<String>,
}

impl Claimed {
    /// Reads {"in": [names], "out": [names]}; anything else claims nothing.
    pub(crate) fn from_json(reply: &Value) -> Claimed {
        let names = |side: &str| reply[side].as_array().map(|list| list.iter().filter_map(|name| name.as_str().map(str::to_string)).collect()).unwrap_or_default();
        Claimed { inputs: names("in"), outputs: names("out") }
    }
}

/// Asks the host which ports the Console 1 surface is picked on. A Tap without that plugin claims nothing.
pub(crate) fn claimed_ports() -> Claimed {
    match wbs_plugin::route_get("/api/console1/claimed", "") {
        Some(Ok(Reply::Json(_, body))) => serde_json::from_slice(&body).map(|reply| Claimed::from_json(&reply)).unwrap_or_default(),
        _ => Claimed::default(),
    }
}

/// Gives the conversion state, locked. Why: the inputs' threads, the worker and the API (Application Programming Interface) share it.
pub(crate) fn live() -> MutexGuard<'static, Live> {
    static LIVE: OnceLock<Mutex<Live>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(Live { configuration: Configuration::default(), known: HashMap::new(), hui: Hui::default(), own_output: None, outputs: Vec::new(), sent: VecDeque::new(), touched: [None; 8], claimed: Claimed::default() }))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ── MIDI in ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Takes one message from `port`: moves the console (or says why not), writes the analyzer row, and sends the answer
/// (a HUI ping's).
///
/// Why: each input connection calls it for each message.
pub(crate) fn on_midi(port: &str, bytes: &[u8]) {
    let mut live_state = live();
    let (did, reply) = handle_in(&mut live_state, port, bytes, &mut |body| post_faders(body));
    analyzer::record(port, Direction::In, bytes, did);
    if !reply.is_empty() {
        send(&mut live_state, &reply, "ping answered");
    }
}

/// Sets the console through POST /api/faders, and gives its answer: its channels (as GET /api/faders gives them), or
/// None with no FADERS bucket in this Tap.
///
/// Why: MIDI in moves the console in process, through the plugin contract.
fn post_faders(body: &Value) -> Option<Value> {
    match wbs_plugin::route_post("/api/faders", &body.to_string())? {
        Ok(Reply::Json(_, b)) => serde_json::from_slice(&b).ok(),
        _ => None,
    }
}

/// Gives what the layer does with one message: (what it did, bytes to answer). `post` sets the console.
///
/// Why: on_midi calls it. The tests call it with a fake `post`.
fn handle_in(live_state: &mut Live, port: &str, bytes: &[u8], post: &mut dyn FnMut(&Value) -> Option<Value>) -> (String, Vec<u8>) {
    if !live_state.configuration.on {
        return ("ignored (MIDI layer off)".into(), Vec::new());
    }
    if live_state.claimed.inputs.iter().any(|claimed| claimed == port) {
        return ("ignored (a control surface's port)".into(), Vec::new());
    }
    if live_state.configuration.input != "*" && port != live_state.configuration.input && port != OWN {
        return ("ignored (not the chosen input)".into(), Vec::new());
    }
    let now = Instant::now();
    live_state.sent.retain(|(_, sent_at)| now.duration_since(*sent_at) < ECHO);
    if let Some(position) = live_state.sent.iter().position(|(sent_bytes, _)| sent_bytes == bytes) {
        live_state.sent.remove(position);
        return ("echo suppressed".into(), Vec::new());
    }
    let decoded = map::decode(live_state.configuration.map, live_state.configuration.bank, &mut live_state.hui, bytes);
    if decoded.moves.is_empty() {
        let why = if decoded.note.is_empty() { "ignored" } else { decoded.note };
        return (if decoded.reply.is_empty() { format!("ignored ({why})") } else { why.to_string() }, decoded.reply);
    }
    let mut did = Vec::new();
    for (channel, control, value) in decoded.moves {
        live_state.known.insert((channel, control), value);
        let what = format!("→ CH {channel} {} {}", control.name(), control.as_text(value));
        match post(&control.body(channel, value)) {
            Some(answer) => {
                // What the console took (clamped, rounded) is what it holds. Thus no echo of the difference goes out.
                if let Some(now) = answer["channels"].get(channel - 1).and_then(|channel_state| control.read(channel_state)) {
                    live_state.known.insert((channel, control), now);
                }
                did.push(what);
            }
            None => did.push(format!("{what} (no FADERS bucket)")),
        }
    }
    let did = did.join(" · ");
    log(format!("IN  {} {did}", hexadecimal(bytes)));
    (did, decoded.reply)
}

// ── MIDI out ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Sends bytes to each output of the layer, one message at a time, each with an analyzer row. It keeps each message
/// to find its echo.
///
/// Why: each MIDI out (a console move, a touch, a ping answer, a send by hand) goes through it.
pub(crate) fn send(live_state: &mut Live, bytes: &[u8], why: &str) {
    for message in wire::split(bytes) {
        let own = live_state.own_output.as_mut().map(|connection| (OWN, connection));
        let claimed = &live_state.claimed.outputs;
        let chosen = live_state.outputs.iter_mut().filter(|(name, _)| !claimed.contains(name)).map(|(name, connection)| (name.as_str(), connection));
        for (name, connection) in own.into_iter().chain(chosen) {
            let did = match connection.send(&message) {
                Ok(()) => why.to_string(),
                Err(send_error) => format!("{why} (not sent: {send_error})"),
            };
            analyzer::record(name, Direction::Out, &message, did);
        }
        live_state.sent.push_back((message, Instant::now()));
    }
    while live_state.sent.len() > 256 {
        live_state.sent.pop_front();
    }
}

/// Compares the console now (the channels of GET /api/faders) with what is known, and sends the changes that MIDI did
/// not make. The first read of a control only learns it.
///
/// Why: each move of the console must go out as MIDI.
fn console_out(live_state: &mut Live, channels: &[Value]) {
    for channel_state in channels {
        let Some(channel) = channel_state["ch"].as_u64().map(|number| number as usize) else { continue };
        for control in CONTROLS {
            let Some(value) = control.read(channel_state) else { continue };
            let was = live_state.known.get(&(channel, control)).copied();
            if was.is_some_and(|known_value| (known_value - value).abs() < 1e-3) {
                continue;
            }
            live_state.known.insert((channel, control), value);
            let Some(was) = was else { continue }; // The first read only learns the value.
            let bytes = map::encode(live_state.configuration.map, live_state.configuration.bank, channel, control, value, was);
            if bytes.is_empty() {
                continue;
            }
            let why = format!("← CH {channel} {} {}", control.name(), control.as_text(value));
            if live_state.configuration.map == Map::Hui && control == Control::Level {
                let strip = channel - live_state.configuration.bank;
                if live_state.touched[strip].is_none() {
                    send(live_state, &map::touch(strip as u8, true), "touch");
                }
                live_state.touched[strip] = Some(Instant::now());
            }
            send(live_state, &bytes, &why);
            log(format!("OUT {} {why}", hexadecimal(&bytes)));
        }
    }
}

/// Releases the HUI faders that did not move for TOUCH, then reads the console and sends its changes.
///
/// Why: the worker calls it ten times a second while the layer is on.
pub(crate) fn tick_out() {
    let mut live_state = live();
    let now = Instant::now();
    for strip in 0..8 {
        if live_state.touched[strip].is_some_and(|touched_at| now.duration_since(touched_at) >= TOUCH) {
            live_state.touched[strip] = None;
            send(&mut live_state, &map::touch(strip as u8, false), "release");
        }
    }
    if live_state.outputs.is_empty() && live_state.own_output.is_none() {
        return;
    }
    let Some(Ok(Reply::Json(_, body))) = wbs_plugin::route_get("/api/faders", "") else { return };
    let Ok(value) = serde_json::from_slice::<Value>(&body) else { return };
    if let Some(channels) = value["channels"].as_array() {
        console_out(&mut live_state, channels);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Gives a conversion state with no ports.
    fn test_live(configuration: Configuration) -> Live {
        Live { configuration, known: HashMap::new(), hui: Hui::default(), own_output: None, outputs: Vec::new(), sent: VecDeque::new(), touched: [None; 8], claimed: Claimed::default() }
    }

    #[test]
    fn in_moves_the_console_once_and_says_so() {
        let mut live_state = test_live(Configuration { on: true, ..Configuration::default() });
        let mut posted = Vec::new();
        let mut post = |body: &Value| {
            posted.push(body.clone());
            Some(json!({"channels": [{"ch": 1}, {"ch": 2, "level_db": 15.0}]}))
        };
        let (did, reply) = handle_in(&mut live_state, "KB", &[0xB1, 7, 127], &mut post);
        assert_eq!(did, "→ CH 2 FADER 15.0 dB");
        assert!(reply.is_empty());
        assert_eq!(posted, vec![json!({"ch": 2, "level_db": 15.0})]);
        // The console then reads the same value: nothing goes back out.
        console_out(&mut live_state, &[json!({"ch": 2, "level_db": 15.0})]);
        assert!(live_state.sent.is_empty());
    }

    #[test]
    fn off_unchosen_echo_and_unmapped_are_ignored() {
        let mut never = |_: &Value| -> Option<Value> { panic!("the console was set") };
        let mut live_state = test_live(Configuration::default());
        assert_eq!(handle_in(&mut live_state, "KB", &[0xB0, 7, 1], &mut never).0, "ignored (MIDI layer off)");
        let mut live_state = test_live(Configuration { on: true, input: "PAD".into(), ..Configuration::default() });
        assert_eq!(handle_in(&mut live_state, "KB", &[0xB0, 7, 1], &mut never).0, "ignored (not the chosen input)");
        live_state.sent.push_back((vec![0xB0, 7, 1], Instant::now()));
        assert_eq!(handle_in(&mut live_state, "PAD", &[0xB0, 7, 1], &mut never).0, "echo suppressed");
        assert_eq!(handle_in(&mut live_state, "PAD", &[0x90, 60, 1], &mut never).0, "ignored (not mapped)");
        let mut live_state = test_live(Configuration { on: true, map: Map::Hui, ..Configuration::default() });
        assert_eq!(handle_in(&mut live_state, "DAW", &[0x90, 0, 0], &mut never), ("ping answered".into(), vec![0x90, 0, 0x7F]));
    }

    #[test]
    fn a_control_surfaces_port_moves_nothing_here() {
        let mut never = |_: &Value| -> Option<Value> { panic!("the console was set") };
        let mut live_state = test_live(Configuration { on: true, input: "*".into(), ..Configuration::default() });
        live_state.claimed = Claimed::from_json(&json!({"in": ["Console 1"], "out": ["Console 1"]}));
        assert_eq!(handle_in(&mut live_state, "Console 1", &[0xB0, 7, 100], &mut never).0, "ignored (a control surface's port)");
        assert_eq!(Claimed::from_json(&json!(null)), Claimed::default());
    }

    #[test]
    fn console_changes_are_learned_first_then_sent() {
        let mut live_state = test_live(Configuration { on: true, ..Configuration::default() });
        console_out(&mut live_state, &[json!({"ch": 1, "level_db": -10.0, "on": true})]);
        assert!(live_state.sent.is_empty(), "the first read only learns");
        console_out(&mut live_state, &[json!({"ch": 1, "level_db": 15.0, "on": true})]);
        let sent: Vec<Vec<u8>> = live_state.sent.iter().map(|(sent_bytes, _)| sent_bytes.clone()).collect();
        assert_eq!(sent, vec![vec![0xB0, 7, 127]]);
    }
}
