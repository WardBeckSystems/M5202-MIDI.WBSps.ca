// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MIDI in the Tap (user, 2026-12-12: "All of these conversions and hand offs should be there", "all the modules
//! do is control the tap portions that drive it", "the midi needs an analyzer as well").
//!
//! The XTM's MIDI layer, moved out of the browser: MIDI in moves the console (the FADERS rack, /api/faders, called
//! in process through the plugin contract), and every move the console makes (by hand, by the Tap, by any page)
//! goes out as the same channel and value. Nothing goes back where it came from. The maps are map.rs (WBS CC and
//! Mackie HUI); the ports are midir's (ALSA on Linux, CoreMIDI on macOS, WinMM on Windows).
//!
//! - Its own ports: "WBS XTM MIDI", an input and an output (virtual: Linux and macOS), so a DAW connects with no
//!   hardware. Made while the layer is on.
//! - INPUT "*" listens to every port plugged in; a name, to that one (and the Tap's own). OUTPUT a port's name,
//!   beside the Tap's own.
//! - Supervision (ports.rs, after APK.plugin.protocol.MIDI): the lists asked again on the hot-plug curves, the
//!   inputs attached again when the set changes, the Tap's own ports never taken for devices.
//! - The analyzer (analyzer.rs): every message on every port, in and out, with what the XTM did with it. While it
//!   is watched (or the layer is on) every input port is attached.
//!
//! GET  /api/midi    {on, map, bank, in, out, ins: [names], outs: [names], virtual, scan, absent, table, log}
//! POST /api/midi    any of {"on": bool, "map": "cc"|"hui", "bank": 1-17, "in": "*"|""|name, "out": ""|name};
//!                   {"send": {"topic": "Output/Dev0/Channel1/Note/60", "payload": "100"}} (wire.rs; Dev0 = the
//!                   layer's outputs, Dev n = the n-th of outs)
//! GET  /api/midi/analyzer?since=<µs>, POST /api/midi/analyzer: analyzer.rs
//!
//! Saved in midi.json beside the log (WBS_MIDI_FILE over it).

pub mod analyzer;
pub mod map;
mod plugin;
pub mod ports;
pub mod wire;
pub use plugin::plug;

use analyzer::Dir;
use map::{Ctl, Hui, Map, CHANNELS, CTLS};
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use ports::{Found, Pace, Ports, OWN};
use serde_json::{json, Map as Obj, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use wbs_plugin::Reply;

/// the layer's log lines kept for the face
const LOG_LINES: usize = 20;
/// a message heard again this soon after the Tap sent it is its own, back through a loop
const ECHO: Duration = Duration::from_millis(250);
/// a HUI fader is let go this long after it last moved
const TOUCH: Duration = Duration::from_millis(400);
/// the face watching (GET within this long) keeps the lists asked and, for the analyzer, every input attached
const WATCHED: Duration = Duration::from_secs(10);
/// the console read for changes, ten times a second (as the browser did)
const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq)]
pub struct Conf {
    pub on: bool,
    pub map: Map,
    /// the first console channel the map reaches
    pub bank: usize,
    /// "*" every port, "" none (the Tap's own only), else a port's name
    pub input: String,
    /// "" the Tap's own only, else a port's name
    pub output: String,
}

impl Default for Conf {
    fn default() -> Self {
        Conf { on: false, map: Map::Cc, bank: 1, input: "*".into(), output: String::new() }
    }
}

impl Conf {
    fn json(&self) -> Value {
        json!({"on": self.on, "map": self.map.key(), "bank": self.bank, "in": self.input, "out": self.output})
    }
    fn from_json(v: &Value) -> Conf {
        let d = Conf::default();
        Conf {
            on: v["on"].as_bool().unwrap_or(d.on),
            map: v["map"].as_str().and_then(Map::of).unwrap_or(d.map),
            bank: v["bank"].as_u64().map(|b| b as usize).filter(|b| (1..=CHANNELS - 7).contains(b)).unwrap_or(d.bank),
            input: v["in"].as_str().map(Into::into).unwrap_or(d.input),
            output: v["out"].as_str().map(Into::into).unwrap_or(d.output),
        }
    }
    /// A POST's settings onto these. Err names the first bad one (and nothing is changed).
    pub fn apply(&self, d: &Obj<String, Value>) -> Result<Conf, String> {
        let mut c = self.clone();
        if let Some(v) = d.get("on") {
            c.on = v.as_bool().ok_or("on: true | false")?;
        }
        if let Some(v) = d.get("map") {
            c.map = v.as_str().and_then(Map::of).ok_or("map: \"cc\" | \"hui\"")?;
        }
        if let Some(v) = d.get("bank") {
            c.bank = v.as_u64().map(|b| b as usize).filter(|b| (1..=CHANNELS - 7).contains(b)).ok_or(format!("bank: the first channel, 1-{}", CHANNELS - 7))?;
        }
        if let Some(v) = d.get("in") {
            c.input = v.as_str().ok_or("in: \"*\" (every port), \"\" (the Tap's own) or a port's name")?.to_string();
        }
        if let Some(v) = d.get("out") {
            c.output = v.as_str().ok_or("out: \"\" (the Tap's own) or a port's name")?.to_string();
        }
        Ok(c)
    }
}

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

fn state() -> MutexGuard<'static, State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(State { conf: load(), gen: 1, ports: Ports::default(), scan: "not asked yet".into(), absent: false, log: VecDeque::new(), virt: false, attached: Vec::new(), face_at: None, analyzer_at: None })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

/// What the conversions hold between messages. Lock order: LIVE, then STATE, then the analyzer's.
struct Live {
    conf: Conf,
    /// what the console holds, as last sent or heard, per (CH, control): so a value never goes back where it came from
    known: HashMap<(usize, Ctl), f64>,
    hui: Hui,
    /// the Tap's own output ("WBS XTM MIDI")
    own_out: Option<MidiOutputConnection>,
    /// the port chosen as OUTPUT
    outs: Vec<(String, MidiOutputConnection)>,
    sent: VecDeque<(Vec<u8>, Instant)>,
    touched: [Option<Instant>; 8],
}

fn live() -> MutexGuard<'static, Live> {
    static L: OnceLock<Mutex<Live>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Live { conf: Conf::default(), known: HashMap::new(), hui: Hui::default(), own_out: None, outs: Vec::new(), sent: VecDeque::new(), touched: [None; 8] }))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn save_path() -> std::path::PathBuf {
    std::env::var("WBS_MIDI_FILE").map(Into::into).unwrap_or_else(|_| wbs_log::log_path().with_file_name("midi.json"))
}
fn load() -> Conf {
    std::fs::read_to_string(save_path()).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| Conf::from_json(&v)).unwrap_or_default()
}
fn save(c: &Conf) {
    let _ = std::fs::write(save_path(), c.json().to_string());
}

fn log(line: String) {
    let mut s = state();
    s.log.push_front(line);
    s.log.truncate(LOG_LINES);
}

fn hex(b: &[u8]) -> String {
    wire::sysex_hex(b)
}

// ── MIDI in ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// One message off `port`: the console moves (or why not), the analyzer row, the answer (a HUI ping's).
fn on_midi(port: &str, bytes: &[u8]) {
    let mut l = live();
    let (did, reply) = handle_in(&mut l, port, bytes, &mut |b| post_faders(b));
    analyzer::record(port, Dir::In, bytes, did);
    if !reply.is_empty() {
        send(&mut l, &reply, "ping answered");
    }
}

/// The console's answer to a set: its channels (GET /api/faders's), or None with no FADERS rack in this Tap.
fn post_faders(body: &Value) -> Option<Value> {
    match wbs_plugin::route_post("/api/faders", &body.to_string())? {
        Ok(Reply::Json(_, b)) => serde_json::from_slice(&b).ok(),
        _ => None,
    }
}

/// What the layer does with one message: (what it did, bytes to answer). `post` sets the console.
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
                // what the console took (clamped, rounded) is what it holds: no echo of the difference
                if let Some(now) = st["channels"].get(ch - 1).and_then(|c| k.read(c)) {
                    l.known.insert((ch, k), now);
                }
                did.push(what);
            }
            None => did.push(format!("{what} (no FADERS rack)")),
        }
    }
    let did = did.join(" · ");
    log(format!("IN  {} {did}", hex(bytes)));
    (did, d.reply)
}

// ── MIDI out ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Bytes to every output of the layer, a message at a time, each an analyzer row; remembered against its echo.
fn send(l: &mut Live, bytes: &[u8], why: &str) {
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

/// The console now (GET /api/faders's channels), against what is known: the changes MIDI did not make go out.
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
            let Some(was) = was else { continue }; // the first read: only learned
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

fn tick_out() {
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

// ── the ports ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Attach (again) the ports plugged in: every input when wanted (the analyzer), else the chosen one(s) while the
/// layer is on; the chosen output while it is on. The Tap's own pair is not touched (own_ports), so a DAW connected
/// to it stays connected through a hot-plug.
fn attach(inputs: &mut Vec<MidiInputConnection<()>>, conf: &Conf, p: &Ports, every_input: bool) {
    // dropped with no lock held: a connection's own thread may be waiting on one
    inputs.clear();
    let mut outs: Vec<(String, MidiOutputConnection)> = Vec::new();
    let mut attached = Vec::new();
    if every_input || conf.on {
        for name in p.inputs.iter().filter(|n| every_input || conf.input == "*" || **n == conf.input) {
            let Ok(mut m) = MidiInput::new(&format!("{OWN} in")) else { continue };
            m.ignore(Ignore::None);
            let Some(port) = m.ports().into_iter().find(|x| m.port_name(x).ok().as_deref() == Some(name.as_str())) else { continue };
            let n = name.clone();
            match m.connect(&port, &format!("{OWN} in"), move |_, b, _| on_midi(&n, b), ()) {
                Ok(c) => {
                    inputs.push(c);
                    attached.push(name.clone());
                }
                Err(e) => problem(format!("input {name}: {e}")),
            }
        }
    }
    if conf.on && !conf.output.is_empty() && p.outputs.contains(&conf.output) {
        match open_output(&conf.output) {
            Ok(c) => outs.push((conf.output.clone(), c)),
            Err(e) => problem(e),
        }
    }
    let old = {
        let mut l = live();
        l.conf = conf.clone();
        l.known.clear();
        l.hui = Hui::default();
        l.touched = [None; 8];
        l.sent.clear();
        std::mem::replace(&mut l.outs, outs)
    };
    drop(old);
    state().attached = attached;
}

fn problem(s: String) {
    wbs_log::warn("MIDI", &s);
    log(format!("--  {s}"));
}

/// The Tap's own pair, "WBS XTM MIDI" in and out (virtual: Linux and macOS), while the layer is on.
fn own_ports(own_in: &mut Option<MidiInputConnection<()>>, on: bool) {
    if !on {
        own_in.take();
        let old = live().own_out.take();
        drop(old);
        state().virt = false;
        return;
    }
    #[cfg(not(windows))]
    {
        use midir::ext::{VirtualInput, VirtualOutput};
        if own_in.is_none() {
            match MidiInput::new(OWN).map_err(|e| e.to_string()).and_then(|mut m| {
                m.ignore(Ignore::None);
                m.create_virtual(OWN, |_, b, _| on_midi(OWN, b), ()).map_err(|e| e.to_string())
            }) {
                Ok(c) => *own_in = Some(c),
                Err(e) => problem(format!("the Tap's own input: {e}")),
            }
        }
        if live().own_out.is_none() {
            match MidiOutput::new(OWN).map_err(|e| e.to_string()).and_then(|m| m.create_virtual(OWN).map_err(|e| e.to_string())) {
                Ok(c) => live().own_out = Some(c),
                Err(e) => problem(format!("the Tap's own output: {e}")),
            }
        }
        state().virt = own_in.is_some();
    }
}

/// A port by its name, for sending.
fn open_output(name: &str) -> Result<MidiOutputConnection, String> {
    let m = MidiOutput::new(&format!("{OWN} out")).map_err(|e| format!("output {name}: {e}"))?;
    let port = m.ports().into_iter().find(|x| m.port_name(x).ok().as_deref() == Some(name)).ok_or(format!("output {name}: not plugged in"))?;
    m.connect(&port, &format!("{OWN} out")).map_err(|e| format!("output {name}: {e}"))
}

static STARTED: AtomicBool = AtomicBool::new(false);

/// The worker: the lists on their curves, the inputs attached on a change, the console read for changes.
pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let on = state().conf.on;
    wbs_log::info("MIDI", if on { "the MIDI layer is on" } else { "the MIDI layer is off (CONTROL ▸ MIDI)" });
    let _ = std::thread::Builder::new().name("midi".into()).spawn(|| {
        let mut inputs: Vec<MidiInputConnection<()>> = Vec::new();
        let mut own_in: Option<MidiInputConnection<()>> = None;
        let mut own_on = false;
        let mut own_retry = Instant::now();
        let mut pace = Pace::default();
        let mut next_scan = Instant::now();
        let mut was: Option<(u64, Ports, bool)> = None;
        loop {
            std::thread::sleep(TICK);
            let now = Instant::now();
            let (conf, gen, faced, analyzed) = {
                let s = state();
                let w = |t: Option<Instant>| t.is_some_and(|t| now.duration_since(t) < WATCHED);
                (s.conf.clone(), s.gen, w(s.face_at), w(s.analyzer_at))
            };
            let every_input = analyzed;
            if (conf.on || faced || analyzed) && now >= next_scan {
                let (i, o) = (ports::scan_inputs(), ports::scan_outputs());
                let found = if ports::subsystem_absent(&i, &o) {
                    Found::Absent
                } else if i.as_ref().map_or(true, Vec::is_empty) && o.as_ref().map_or(true, Vec::is_empty) {
                    Found::Empty
                } else {
                    Found::Ports
                };
                next_scan = now + pace.after(found);
                let mut s = state();
                if found == Found::Absent && !s.absent {
                    wbs_log::warn("MIDI", &ports::describe(&i, &o));
                }
                s.scan = ports::describe(&i, &o);
                s.absent = found == Found::Absent;
                s.ports = Ports { inputs: i.unwrap_or_default(), outputs: o.unwrap_or_default() };
            }
            // made when the layer turns on, unmade when it turns off; asked again every 5 s if refused
            if conf.on != own_on || (conf.on && cfg!(not(windows)) && !state().virt && now >= own_retry) {
                own_ports(&mut own_in, conf.on);
                own_on = conf.on;
                own_retry = now + ports::TRANSIENT_CEILING;
            }
            let p = state().ports.clone();
            let key = (gen, p.clone(), every_input);
            if was.as_ref() != Some(&key) {
                attach(&mut inputs, &conf, &p, every_input);
                was = Some(key);
            }
            if conf.on {
                tick_out();
            }
        }
    });
}

// ── the API ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// GET /api/midi
pub fn status() -> Value {
    let mut s = state();
    s.face_at = Some(Instant::now());
    let c = &s.conf;
    json!({"on": c.on, "map": c.map.key(), "bank": c.bank, "in": c.input, "out": c.output,
        "ins": s.ports.inputs, "outs": s.ports.outputs, "virtual": if s.virt { Value::from(OWN) } else { Value::Null },
        "attached": s.attached, "scan": s.scan, "absent": s.absent, "table": map::table(c.map, c.bank), "log": s.log})
}

/// POST /api/midi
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

/// {"send": {"topic", "payload"}}: one message in the wire grammar, to the layer's outputs (Dev0) or a port (Dev n).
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

/// GET /api/midi/analyzer (?since=<µs>: rows after it; without, the stats alone)
pub fn analyzer_status(query: &str) -> Value {
    let since = wbs_plugin::reply::qs_first(query, "since").and_then(|s| s.parse::<u64>().ok());
    if since.is_some() {
        state().analyzer_at = Some(Instant::now());
    }
    analyzer::snapshot(since.unwrap_or(u64::MAX))
}

/// The devices (GET /api/plugins, NMOS IS-12, ST 2138): the layer and its analyzer.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_live(conf: Conf) -> Live {
        Live { conf, known: HashMap::new(), hui: Hui::default(), own_out: None, outs: Vec::new(), sent: VecDeque::new(), touched: [None; 8] }
    }

    #[test]
    fn settings_apply_and_refuse() {
        let c = Conf::default();
        let ok: Obj<String, Value> = serde_json::from_value(json!({"on": true, "map": "hui", "bank": 9, "in": "KB", "out": ""})).unwrap();
        let n = c.apply(&ok).unwrap();
        assert_eq!((n.on, n.map, n.bank, n.input.as_str()), (true, Map::Hui, 9, "KB"));
        for bad in [json!({"map": "mcu"}), json!({"bank": 42}), json!({"bank": 0}), json!({"on": "yes"}), json!({"in": 3})] {
            assert!(c.apply(bad.as_object().unwrap()).is_err(), "{bad}");
        }
        assert_eq!(Conf::from_json(&n.json()), n);
        assert_eq!(Conf::from_json(&json!({"bank": 41})).bank, 41, "CH 41-48");
        assert_eq!(Conf::from_json(&json!({"bank": 42})).bank, 1);
    }

    #[test]
    fn in_moves_the_console_once_and_says_so() {
        let mut l = test_live(Conf { on: true, ..Conf::default() });
        let mut posted = Vec::new();
        let mut post = |b: &Value| {
            posted.push(b.clone());
            Some(json!({"channels": [{"ch": 1}, {"ch": 2, "level_db": 0.0}]}))
        };
        let (did, reply) = handle_in(&mut l, "KB", &[0xB1, 7, 127], &mut post);
        assert_eq!(did, "→ CH 2 FADER 0.0 dB");
        assert!(reply.is_empty());
        assert_eq!(posted, vec![json!({"ch": 2, "level_db": 0.0})]);
        // the console then reads the same: nothing goes back out
        console_out(&mut l, &[json!({"ch": 2, "level_db": 0.0})]);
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
        console_out(&mut l, &[json!({"ch": 1, "level_db": 0.0, "on": true})]);
        let sent: Vec<Vec<u8>> = l.sent.iter().map(|(b, _)| b.clone()).collect();
        assert_eq!(sent, vec![vec![0xB0, 7, 127]]);
    }

    /// On a machine with ALSA (cargo test -p wbs-midi -- --ignored): the Tap's own pair shows to every other client,
    /// is left out of its own lists, and a message sent on it arrives, an analyzer row each way.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn live_own_ports() {
        let mut own_in = None;
        own_ports(&mut own_in, true);
        assert!(own_in.is_some() && live().own_out.is_some(), "{:?}", state().log);
        let m = MidiInput::new("test lister").unwrap();
        let all: Vec<String> = m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect();
        assert!(all.iter().any(|n| ports::is_own_port(n)), "{all:?}");
        assert!(!ports::scan_inputs().unwrap().iter().any(|n| ports::is_own_port(n)));
        // a listener on the Tap's own output hears what the layer sends
        let (tx, rx) = std::sync::mpsc::channel();
        let mut m = MidiInput::new("test ear").unwrap();
        m.ignore(Ignore::None);
        let port = m.ports().into_iter().find(|p| m.port_name(p).is_ok_and(|n| n.starts_with(OWN))).unwrap();
        let _ear = m.connect(&port, "ear", move |_, b, _| tx.send(b.to_vec()).unwrap(), ()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        send(&mut live(), &[0xB0, 7, 100, 0xF0, 0x00, 0x00, 0x66, 0x05, 0x00, 0x10, 0x00, b'V', b'O', b'X', b' ', 0xF7], "test");
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), vec![0xB0, 7, 100]);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap()[..4], [0xF0, 0x00, 0x00, 0x66]);
        // and a sender into the Tap's own input is heard (the layer off: recorded, ignored)
        let out = MidiOutput::new("test mouth").unwrap();
        let port = out.ports().into_iter().find(|p| out.port_name(p).is_ok_and(|n| n.starts_with(OWN))).unwrap();
        let mut mouth = out.connect(&port, "mouth").unwrap();
        mouth.send(&[0x90, 60, 100]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let snap = analyzer::snapshot(0);
        let rows = snap["rows"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["dir"] == "in" && r["note"] == "C4" && r["did"] == "ignored (MIDI layer off)"), "{rows:?}");
        assert!(rows.iter().any(|r| r["dir"] == "out" && r["type"] == "SYSEX"), "{rows:?}");
        own_ports(&mut own_in, false);
    }
}
