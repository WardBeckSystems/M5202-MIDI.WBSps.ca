// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The MIDI ANALYZER (user, 2026-12-12: "the midi needs an analyzer as well"): every message on every port, in and
//! out, as the Tap heard or sent it, decoded, with what the XTM did with it. The face only shows it.
//!
//! - A ring of rows, never more than five minutes (the house rule: analyzers never hold more than 5 min), nor more
//!   than ROWS_MAX rows (a clock at 24 ppqn is 48 a second per port).
//! - Per port: messages a second, last seen, clock and active sensing present, traffic per channel (counts and the
//!   last time, for the face's 16 lamps), stuck notes (a note on with no off yet).
//!
//! GET  /api/midi/analyzer?since=<µs>   {now, paused, filter, rows: [{t, port, dir, raw, type, kind, channel, data,
//!                                       note, cc, path, payload, did}], next, ports: [stats], lamps: [µs ×16], stuck}
//! POST /api/midi/analyzer               {"clear": true} | {"pause": true|false} | {"filter": {"port", "channel", "type"}}

use crate::wire;
use serde_json::{json, Map as Obj, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const KEEP_US: u64 = 5 * 60 * 1_000_000;
pub const ROWS_MAX: usize = 60_000;
/// the most rows one GET returns (the newest)
pub const PAGE: usize = 400;
/// the filter keys of the face
pub const KINDS: [&str; 7] = ["note", "cc", "pb", "pc", "sysex", "clock", "other"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    In,
    Out,
}

impl Dir {
    fn key(self) -> &'static str {
        match self {
            Dir::In => "in",
            Dir::Out => "out",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub t: u64,
    pub port: String,
    pub dir: Dir,
    pub bytes: Vec<u8>,
    pub did: String,
}

#[derive(Clone, Debug, Default)]
struct Stats {
    msgs_in: u64,
    msgs_out: u64,
    recent: VecDeque<u64>,
    last: u64,
    clock_at: u64,
    sense_at: u64,
    ch_count: [u64; 16],
    ch_at: [u64; 16],
    stuck: BTreeSet<(u8, u8)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub port: String,
    pub channel: u8,
    pub kinds: Vec<String>,
}

impl Filter {
    fn passes(&self, r: &Row) -> bool {
        if !self.port.is_empty() && r.port != self.port {
            return false;
        }
        let d = decode(&r.bytes);
        if self.channel != 0 && d.channel != self.channel {
            return false;
        }
        self.kinds.is_empty() || self.kinds.iter().any(|k| k == d.kind)
    }
}

#[derive(Default)]
struct Analyzer {
    rows: VecDeque<Row>,
    ports: BTreeMap<String, Stats>,
    paused: bool,
    filter: Filter,
    last_t: u64,
}

fn an() -> MutexGuard<'static, Analyzer> {
    static A: OnceLock<Mutex<Analyzer>> = OnceLock::new();
    A.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now_us() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0)
}

/// One message on a port, and what the XTM did with it.
pub fn record(port: &str, dir: Dir, bytes: &[u8], did: impl Into<String>) {
    let mut a = an();
    let t = now_us().max(a.last_t + 1);
    a.last_t = t;
    note_stats(a.ports.entry(port.to_string()).or_default(), dir, bytes, t);
    if a.paused {
        return;
    }
    a.rows.push_back(Row { t, port: port.into(), dir, bytes: bytes.to_vec(), did: did.into() });
    prune(&mut a.rows, t);
}

/// Five minutes, ROWS_MAX rows: the oldest go.
fn prune(rows: &mut VecDeque<Row>, t: u64) {
    while rows.len() > ROWS_MAX || rows.front().is_some_and(|r| r.t + KEEP_US < t) {
        rows.pop_front();
    }
}

fn note_stats(s: &mut Stats, dir: Dir, b: &[u8], t: u64) {
    match dir {
        Dir::In => s.msgs_in += 1,
        Dir::Out => s.msgs_out += 1,
    }
    s.last = t;
    s.recent.push_back(t);
    while s.recent.front().is_some_and(|x| x + 1_000_000 < t) {
        s.recent.pop_front();
    }
    let Some(&st) = b.first() else { return };
    match st {
        0xF8 => s.clock_at = t,
        0xFE => s.sense_at = t,
        0x80..=0xEF => {
            let c = (st & 0x0F) as usize;
            s.ch_count[c] += 1;
            s.ch_at[c] = t;
            let (cmd, n, v) = (st & 0xF0, b.get(1).copied().unwrap_or(0), b.get(2).copied().unwrap_or(0));
            if cmd == 0x90 && v > 0 {
                s.stuck.insert((c as u8, n));
            } else if cmd == 0x80 || cmd == 0x90 {
                s.stuck.remove(&(c as u8, n));
            } else if cmd == 0xB0 && (n == 123 || n == 120) {
                s.stuck.retain(|(ch, _)| *ch as usize != c); // all notes off / all sound off
            }
        }
        _ => {}
    }
}

/// What one message is.
#[derive(Debug, PartialEq)]
pub struct Decoded {
    pub ty: &'static str,
    pub kind: &'static str,
    /// 1-16, 0 for a system message
    pub channel: u8,
    pub data: String,
    pub note: String,
    pub cc: String,
}

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// 60 = C4 (middle C)
pub fn note_name(n: u8) -> String {
    format!("{}{}", NAMES[n as usize % 12], n as i32 / 12 - 1)
}

/// The controllers the MIDI 1.0 specification names.
pub fn cc_name(cc: u8) -> &'static str {
    match cc {
        0 => "Bank Select",
        1 => "Modulation",
        2 => "Breath",
        4 => "Foot",
        5 => "Portamento Time",
        6 => "Data Entry",
        7 => "Volume",
        8 => "Balance",
        10 => "Pan",
        11 => "Expression",
        12 => "Effect 1",
        13 => "Effect 2",
        16..=19 => "General Purpose",
        32 => "Bank Select LSB",
        33..=63 => "LSB",
        64 => "Sustain",
        65 => "Portamento",
        66 => "Sostenuto",
        67 => "Soft Pedal",
        68 => "Legato",
        69 => "Hold 2",
        70..=79 => "Sound Controller",
        84 => "Portamento Control",
        91 => "Reverb",
        92 => "Tremolo",
        93 => "Chorus",
        94 => "Detune",
        95 => "Phaser",
        96 => "Data Increment",
        97 => "Data Decrement",
        98 => "NRPN LSB",
        99 => "NRPN MSB",
        100 => "RPN LSB",
        101 => "RPN MSB",
        120 => "All Sound Off",
        121 => "Reset All Controllers",
        122 => "Local Control",
        123 => "All Notes Off",
        124 => "Omni Off",
        125 => "Omni On",
        126 => "Mono On",
        127 => "Poly On",
        _ => "",
    }
}

/// A HUI / MCU SysEx (F0 00 00 66 <model> …) as words: the strip, LCD or time code text.
pub fn surface_text(b: &[u8]) -> Option<String> {
    if b.len() < 7 || b[..4] != [0xF0, 0x00, 0x00, 0x66] {
        return None;
    }
    let ascii = |x: &[u8]| x.iter().filter(|c| **c != 0xF7).map(|c| if (0x20..0x7F).contains(c) { *c as char } else { ' ' }).collect::<String>();
    match (b[4], b[5], b[6]) {
        (0x05, 0x00, 0x10) if b.len() > 8 => Some(format!("HUI strip {} \"{}\"", b[7] + 1, ascii(&b[8..]))),
        (0x05, 0x00, 0x12) if b.len() > 8 => Some(format!("HUI LCD zone {} \"{}\"", b[7], ascii(&b[8..]))),
        (0x05, 0x00, 0x11) => Some("HUI time code".into()),
        (0x14 | 0x15, 0x12, _) if b.len() > 7 => Some(format!("MCU LCD @{} \"{}\"", b[6], ascii(&b[7..]))),
        _ => Some(format!("surface model {:02X}", b[4])),
    }
}

pub fn decode(b: &[u8]) -> Decoded {
    let mut d = Decoded { ty: "EMPTY", kind: "other", channel: 0, data: String::new(), note: String::new(), cc: String::new() };
    let Some(&st) = b.first() else { return d };
    let (a, v) = (b.get(1).copied().unwrap_or(0), b.get(2).copied().unwrap_or(0));
    if st < 0xF0 {
        d.channel = (st & 0x0F) + 1;
    }
    match st & 0xF0 {
        0x80 | 0x90 => {
            let on = st & 0xF0 == 0x90 && v > 0;
            (d.ty, d.kind) = (if on { "NOTE ON" } else { "NOTE OFF" }, "note");
            d.note = note_name(a);
            d.data = format!("{} {a} vel {v}", d.note);
        }
        0xA0 => {
            (d.ty, d.note) = ("POLY AT", note_name(a));
            d.data = format!("{} {v}", d.note);
        }
        0xB0 => {
            (d.ty, d.kind) = ("CC", "cc");
            d.cc = cc_name(a).into();
            d.data = if d.cc.is_empty() { format!("{a} = {v}") } else { format!("{a} {} = {v}", d.cc) };
        }
        0xC0 => (d.ty, d.kind, d.data) = ("PC", "pc", format!("{}", a)),
        0xD0 => (d.ty, d.data) = ("CH AT", format!("{a}")),
        0xE0 => {
            let p = ((v as i32) << 7) | a as i32;
            (d.ty, d.kind, d.data) = ("PB", "pb", format!("{p} ({:+})", p - 8192));
        }
        _ => {
            let (ty, kind) = match st {
                0xF0 => ("SYSEX", "sysex"),
                0xF1 => ("MTC", "clock"),
                0xF2 => ("SPP", "clock"),
                0xF3 => ("SONG", "other"),
                0xF6 => ("TUNE", "other"),
                0xF8 => ("CLOCK", "clock"),
                0xFA => ("START", "clock"),
                0xFB => ("CONTINUE", "clock"),
                0xFC => ("STOP", "clock"),
                0xFE => ("SENSE", "clock"),
                0xFF => ("RESET", "other"),
                _ => ("SYSTEM", "other"),
            };
            (d.ty, d.kind) = (ty, kind);
            d.data = match st {
                0xF0 => format!("{} bytes{}", b.len(), surface_text(b).map(|s| format!(" · {s}")).unwrap_or_default()),
                0xF2 => format!("{}", ((v as u32) << 7) | a as u32),
                0xF1 => format!("{a:02X}"),
                _ => String::new(),
            };
        }
    }
    d
}

fn row_json(r: &Row) -> Value {
    let d = decode(&r.bytes);
    let (path, payload) = wire::input_message(&r.bytes).unwrap_or_default();
    json!({"t": r.t, "port": r.port, "dir": r.dir.key(), "raw": wire::sysex_hex(&r.bytes), "type": d.ty, "kind": d.kind,
        "channel": d.channel, "data": d.data, "note": d.note, "cc": d.cc, "path": path, "payload": payload, "did": r.did})
}

fn stuck_names(s: &Stats) -> Vec<String> {
    s.stuck.iter().map(|(c, n)| format!("CH {} {}", c + 1, note_name(*n))).collect()
}

/// GET /api/midi/analyzer
pub fn snapshot(since: u64) -> Value {
    let mut a = an();
    let now = now_us();
    let f = a.filter.clone();
    let rows: Vec<&Row> = a.rows.iter().rev().take_while(|r| r.t > since).filter(|r| f.passes(r)).take(PAGE).collect();
    let rows: Vec<Value> = rows.into_iter().rev().map(row_json).collect();
    let next = a.rows.back().map(|r| r.t).unwrap_or(since).max(since);
    let mut lamps = [0u64; 16];
    let mut stuck = Vec::new();
    let mut ports = Vec::new();
    for (name, s) in a.ports.iter_mut() {
        while s.recent.front().is_some_and(|x| x + 1_000_000 < now) {
            s.recent.pop_front();
        }
        if f.port.is_empty() || f.port == *name {
            for c in 0..16 {
                lamps[c] = lamps[c].max(s.ch_at[c]);
            }
            stuck.extend(stuck_names(s).into_iter().map(|n| if f.port.is_empty() { format!("{n} ({name})") } else { n }));
        }
        ports.push(json!({"port": name, "in": s.msgs_in, "out": s.msgs_out, "per_s": s.recent.len(), "last": s.last,
            "clock": s.clock_at + 1_000_000 > now && s.clock_at > 0, "sense": s.sense_at + 1_000_000 > now && s.sense_at > 0,
            "channels": s.ch_count, "stuck": stuck_names(s)}));
    }
    json!({"now": now, "paused": a.paused, "keep_s": KEEP_US / 1_000_000, "held": a.rows.len(),
        "filter": {"port": f.port, "channel": f.channel, "type": f.kinds}, "rows": rows, "next": next,
        "ports": ports, "lamps": lamps, "stuck": stuck})
}

/// POST /api/midi/analyzer
pub fn control(d: &Obj<String, Value>) -> Result<Value, String> {
    let mut done = false;
    if d.get("clear").and_then(Value::as_bool) == Some(true) {
        let mut a = an();
        a.rows.clear();
        a.ports.clear();
        done = true;
    }
    if let Some(p) = d.get("pause") {
        an().paused = p.as_bool().ok_or("pause: true | false")?;
        done = true;
    }
    if let Some(f) = d.get("filter") {
        let f = f.as_object().ok_or("filter: {port, channel, type}")?;
        let mut a = an();
        if let Some(p) = f.get("port") {
            a.filter.port = p.as_str().ok_or("filter.port: a port's name, or \"\" for every port")?.to_string();
        }
        if let Some(c) = f.get("channel") {
            a.filter.channel = c.as_u64().filter(|c| *c <= 16).ok_or("filter.channel: 1-16, or 0 for all")? as u8;
        }
        if let Some(t) = f.get("type") {
            let list: Vec<String> = match t {
                Value::Array(v) => v.iter().filter_map(Value::as_str).map(str::to_lowercase).collect(),
                Value::String(s) => s.split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect(),
                Value::Null => Vec::new(),
                _ => return Err("filter.type: [\"note\", \"cc\", …] or \"\"".into()),
            };
            if let Some(bad) = list.iter().find(|k| !KINDS.contains(&k.as_str())) {
                return Err(format!("filter.type: {bad} is not one of {}", KINDS.join(" ")));
            }
            a.filter.kinds = list;
        }
        done = true;
    }
    if !done {
        return Err("send {\"clear\": true}, {\"pause\": bool} or {\"filter\": {port, channel, type}}".into());
    }
    Ok(snapshot(u64::MAX))
}

#[cfg(test)]
pub(crate) fn reset() {
    let mut a = an();
    *a = Analyzer::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(69), "A4");
        assert_eq!(note_name(0), "C-1");
        assert_eq!(cc_name(7), "Volume");
        assert_eq!(cc_name(64), "Sustain");
        assert_eq!(cc_name(3), "");
    }

    #[test]
    fn decoding() {
        let d = decode(&[0x92, 60, 100]);
        assert_eq!((d.ty, d.kind, d.channel, d.note.as_str()), ("NOTE ON", "note", 3, "C4"));
        assert_eq!(decode(&[0x92, 60, 0]).ty, "NOTE OFF");
        let d = decode(&[0xBF, 7, 64]);
        assert_eq!((d.kind, d.channel, d.cc.as_str()), ("cc", 16, "Volume"));
        assert_eq!(decode(&[0xE0, 0, 64]).data, "8192 (+0)");
        assert_eq!(decode(&[0xF8]).kind, "clock");
        assert_eq!(decode(&[0xFE]).ty, "SENSE");
        let lcd = [0xF0, 0x00, 0x00, 0x66, 0x05, 0x00, 0x10, 0x02, b'V', b'O', b'X', b' ', 0xF7];
        assert_eq!(decode(&lcd).data, "13 bytes · HUI strip 3 \"VOX \"");
    }

    #[test]
    fn rows_stats_filter_stuck_pause_clear() {
        reset();
        record("KB", Dir::In, &[0x90, 60, 100], "ignored");
        record("KB", Dir::In, &[0x91, 62, 100], "ignored");
        record("KB", Dir::In, &[0x80, 60, 0], "ignored");
        record("KB", Dir::In, &[0xF8], "ignored");
        record("WBS XTM MIDI", Dir::Out, &[0xB0, 7, 100], "← CH 1 FADER");
        let s = snapshot(0);
        assert_eq!(s["rows"].as_array().unwrap().len(), 5);
        assert_eq!(s["stuck"], json!(["CH 2 D4 (KB)"]));
        let kb = s["ports"].as_array().unwrap().iter().find(|p| p["port"] == "KB").unwrap().clone();
        assert_eq!(kb["in"], 4);
        assert_eq!(kb["clock"], true);
        assert_eq!(kb["sense"], false);
        assert_eq!(kb["channels"][1], 1);
        // since: only what is new
        let next = s["next"].as_u64().unwrap();
        assert!(snapshot(next)["rows"].as_array().unwrap().is_empty());
        // the filter
        let mut f = Obj::new();
        f.insert("filter".into(), json!({"port": "KB", "type": ["note"]}));
        control(&f).unwrap();
        let s = snapshot(0);
        assert_eq!(s["rows"].as_array().unwrap().len(), 3);
        f.insert("filter".into(), json!({"type": ["bogus"]}));
        assert!(control(&f).is_err());
        f.insert("filter".into(), json!({"port": "", "channel": 1, "type": ""}));
        control(&f).unwrap();
        assert_eq!(snapshot(0)["rows"].as_array().unwrap().len(), 3, "CH 1: two notes and the CC");
        // pause: stats go on, rows do not
        let mut p = Obj::new();
        p.insert("pause".into(), json!(true));
        control(&p).unwrap();
        record("KB", Dir::In, &[0xB0, 1, 1], "ignored");
        assert_eq!(snapshot(0)["held"], 5);
        p.insert("pause".into(), json!(false));
        control(&p).unwrap();
        let mut c = Obj::new();
        c.insert("clear".into(), json!(true));
        let s = control(&c).unwrap();
        assert_eq!((s["held"].as_u64(), s["ports"].as_array().unwrap().len()), (Some(0), 0));
        reset();
    }

    #[test]
    fn never_more_than_five_minutes() {
        let mut a = Analyzer::default();
        for t in [0u64, KEEP_US / 2, KEEP_US + 10] {
            a.rows.push_back(Row { t, port: "x".into(), dir: Dir::In, bytes: vec![0xF8], did: String::new() });
        }
        prune(&mut a.rows, KEEP_US + 10);
        assert_eq!(a.rows.len(), 2);
        for t in 0..ROWS_MAX as u64 + 5 {
            a.rows.push_back(Row { t: KEEP_US + 10 + t, port: "x".into(), dir: Dir::In, bytes: vec![0xF8], did: String::new() });
        }
        prune(&mut a.rows, KEEP_US + 10);
        assert_eq!(a.rows.len(), ROWS_MAX);
    }
}
