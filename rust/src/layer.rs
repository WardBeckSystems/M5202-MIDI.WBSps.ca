// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The conversions of the MIDI layer: MIDI in moves the console, and each move of the console goes out as MIDI.
//!
//! Why a separate file: the conversions are one job, with no port I/O of their own, so that the tests can step them.
//! Used by worker.rs (on_midi, tick_out, the outputs), lib.rs (send by hand) and the analyzer rows that they write.

use crate::analyzer::{self, Dir};
use crate::conf::Conf;
use crate::map::{self, Ctl, Hui, Map, CTLS};
use crate::ports::OWN;
use crate::{hex, log, wire};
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
    pub(crate) conf: Conf,
    /// What the console holds, as last sent or heard, for each (CH, control). Thus a value never goes back to where it
    /// came from.
    pub(crate) known: HashMap<(usize, Ctl), f64>,
    pub(crate) hui: Hui,
    /// The Tap's own output ("WBS XTM MIDI").
    pub(crate) own_out: Option<MidiOutputConnection>,
    /// The port chosen as OUTPUT.
    pub(crate) outs: Vec<(String, MidiOutputConnection)>,
    pub(crate) sent: VecDeque<(Vec<u8>, Instant)>,
    pub(crate) touched: [Option<Instant>; 8],
}

/// Gives the conversion state, locked. Why: the inputs' threads, the worker and the API share it.
pub(crate) fn live() -> MutexGuard<'static, Live> {
    static L: OnceLock<Mutex<Live>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Live { conf: Conf::default(), known: HashMap::new(), hui: Hui::default(), own_out: None, outs: Vec::new(), sent: VecDeque::new(), touched: [None; 8] }))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

// ── MIDI in ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Takes one message from `port`: moves the console (or says why not), writes the analyzer row, and sends the answer
/// (a HUI ping's).
///
/// Why: each input connection calls it for each message.
pub(crate) fn on_midi(port: &str, bytes: &[u8]) {
    let mut l = live();
    let (did, reply) = handle_in(&mut l, port, bytes, &mut |b| post_faders(b));
    analyzer::record(port, Dir::In, bytes, did);
    if !reply.is_empty() {
        send(&mut l, &reply, "ping answered");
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
fn handle_in(l: &mut Live, port: &str, bytes: &[u8], post: &mut dyn FnMut(&Value) -> Option<Value>) -> (String, Vec<u8>) {
    if !l.conf.on {
        return ("ignored (MIDI layer off)".into(), Vec::new());
    }
    if l.conf.input != "*" && port != l.conf.input && port != OWN {
        return ("ignored (not the chosen input)".into(), Vec::new());
    }
    let now = Instant::now();
    l.sent.retain(|(_, t)| now.duration_since(*t) < ECHO);
    if let Some(i) = l.sent.iter().position(|(b, _)| b == bytes) {
        l.sent.remove(i);
        return ("echo suppressed".into(), Vec::new());
    }
    let d = map::decode(l.conf.map, l.conf.bank, &mut l.hui, bytes);
    if d.moves.is_empty() {
        let why = if d.note.is_empty() { "ignored" } else { d.note };
        return (if d.reply.is_empty() { format!("ignored ({why})") } else { why.to_string() }, d.reply);
    }
    let mut did = Vec::new();
    for (ch, k, v) in d.moves {
        l.known.insert((ch, k), v);
        let what = format!("→ CH {ch} {} {}", k.name(), k.fmt(v));
        match post(&k.body(ch, v)) {
            Some(st) => {
                // What the console took (clamped, rounded) is what it holds. Thus no echo of the difference goes out.
                if let Some(now) = st["channels"].get(ch - 1).and_then(|c| k.read(c)) {
                    l.known.insert((ch, k), now);
                }
                did.push(what);
            }
            None => did.push(format!("{what} (no FADERS bucket)")),
        }
    }
    let did = did.join(" · ");
    log(format!("IN  {} {did}", hex(bytes)));
    (did, d.reply)
}

// ── MIDI out ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Sends bytes to each output of the layer, one message at a time, each with an analyzer row. It keeps each message
/// to find its echo.
///
/// Why: each MIDI out (a console move, a touch, a ping answer, a send by hand) goes through it.
pub(crate) fn send(l: &mut Live, bytes: &[u8], why: &str) {
    for m in wire::split(bytes) {
        let own = l.own_out.as_mut().map(|c| (OWN, c));
        for (name, c) in own.into_iter().chain(l.outs.iter_mut().map(|(n, c)| (n.as_str(), c))) {
            let did = match c.send(&m) {
                Ok(()) => why.to_string(),
                Err(e) => format!("{why} (not sent: {e})"),
            };
            analyzer::record(name, Dir::Out, &m, did);
        }
        l.sent.push_back((m, Instant::now()));
    }
    while l.sent.len() > 256 {
        l.sent.pop_front();
    }
}

/// Compares the console now (the channels of GET /api/faders) with what is known, and sends the changes that MIDI did
/// not make. The first read of a control only learns it.
///
/// Why: each move of the console must go out as MIDI.
fn console_out(l: &mut Live, channels: &[Value]) {
    for c in channels {
        let Some(ch) = c["ch"].as_u64().map(|n| n as usize) else { continue };
        for k in CTLS {
            let Some(v) = k.read(c) else { continue };
            let was = l.known.get(&(ch, k)).copied();
            if was.is_some_and(|w| (w - v).abs() < 1e-3) {
                continue;
            }
            l.known.insert((ch, k), v);
            let Some(was) = was else { continue }; // The first read only learns the value.
            let bytes = map::encode(l.conf.map, l.conf.bank, ch, k, v, was);
            if bytes.is_empty() {
                continue;
            }
            let why = format!("← CH {ch} {} {}", k.name(), k.fmt(v));
            if l.conf.map == Map::Hui && k == Ctl::Lvl {
                let z = ch - l.conf.bank;
                if l.touched[z].is_none() {
                    send(l, &map::touch(z as u8, true), "touch");
                }
                l.touched[z] = Some(Instant::now());
            }
            send(l, &bytes, &why);
            log(format!("OUT {} {why}", hex(&bytes)));
        }
    }
}

/// Releases the HUI faders that did not move for TOUCH, then reads the console and sends its changes.
///
/// Why: the worker calls it ten times a second while the layer is on.
pub(crate) fn tick_out() {
    let mut l = live();
    let now = Instant::now();
    for z in 0..8 {
        if l.touched[z].is_some_and(|t| now.duration_since(t) >= TOUCH) {
            l.touched[z] = None;
            send(&mut l, &map::touch(z as u8, false), "release");
        }
    }
    if l.outs.is_empty() && l.own_out.is_none() {
        return;
    }
    let Some(Ok(Reply::Json(_, b))) = wbs_plugin::route_get("/api/faders", "") else { return };
    let Ok(v) = serde_json::from_slice::<Value>(&b) else { return };
    if let Some(chs) = v["channels"].as_array() {
        console_out(&mut l, chs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Gives a conversion state with no ports.
    fn test_live(conf: Conf) -> Live {
        Live { conf, known: HashMap::new(), hui: Hui::default(), own_out: None, outs: Vec::new(), sent: VecDeque::new(), touched: [None; 8] }
    }

    #[test]
    fn in_moves_the_console_once_and_says_so() {
        let mut l = test_live(Conf { on: true, ..Conf::default() });
        let mut posted = Vec::new();
        let mut post = |b: &Value| {
            posted.push(b.clone());
            Some(json!({"channels": [{"ch": 1}, {"ch": 2, "level_db": 15.0}]}))
        };
        let (did, reply) = handle_in(&mut l, "KB", &[0xB1, 7, 127], &mut post);
        assert_eq!(did, "→ CH 2 FADER 15.0 dB");
        assert!(reply.is_empty());
        assert_eq!(posted, vec![json!({"ch": 2, "level_db": 15.0})]);
        // The console then reads the same value: nothing goes back out.
        console_out(&mut l, &[json!({"ch": 2, "level_db": 15.0})]);
        assert!(l.sent.is_empty());
    }

    #[test]
    fn off_unchosen_echo_and_unmapped_are_ignored() {
        let mut never = |_: &Value| -> Option<Value> { panic!("the console was set") };
        let mut l = test_live(Conf::default());
        assert_eq!(handle_in(&mut l, "KB", &[0xB0, 7, 1], &mut never).0, "ignored (MIDI layer off)");
        let mut l = test_live(Conf { on: true, input: "PAD".into(), ..Conf::default() });
        assert_eq!(handle_in(&mut l, "KB", &[0xB0, 7, 1], &mut never).0, "ignored (not the chosen input)");
        l.sent.push_back((vec![0xB0, 7, 1], Instant::now()));
        assert_eq!(handle_in(&mut l, "PAD", &[0xB0, 7, 1], &mut never).0, "echo suppressed");
        assert_eq!(handle_in(&mut l, "PAD", &[0x90, 60, 1], &mut never).0, "ignored (not mapped)");
        let mut l = test_live(Conf { on: true, map: Map::Hui, ..Conf::default() });
        assert_eq!(handle_in(&mut l, "DAW", &[0x90, 0, 0], &mut never), ("ping answered".into(), vec![0x90, 0, 0x7F]));
    }

    #[test]
    fn console_changes_are_learned_first_then_sent() {
        let mut l = test_live(Conf { on: true, ..Conf::default() });
        console_out(&mut l, &[json!({"ch": 1, "level_db": -10.0, "on": true})]);
        assert!(l.sent.is_empty(), "the first read only learns");
        console_out(&mut l, &[json!({"ch": 1, "level_db": 15.0, "on": true})]);
        let sent: Vec<Vec<u8>> = l.sent.iter().map(|(b, _)| b.clone()).collect();
        assert_eq!(sent, vec![vec![0xB0, 7, 127]]);
    }
}
