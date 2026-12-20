// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The MIDI (Musical Instrument Digital Interface) ANALYZER (user, 2026-12-12: "the midi needs an analyzer as well"): each message on each port, in and
//! out, as the Tap heard or sent it, decoded, with what the XTM (Ward-Beck XTM console) did with it. The face only shows it.
//!
//! - A ring of rows, never more than five minutes (the house rule: analyzers never hold more than 5 minutes), nor more
//!   than ROWS_MAXIMUM rows (a clock at 24 pulses a quarter note is 48 a second per port).
//! - For each port: messages a second, last seen, clock and active sensing present, traffic on each channel (counts
//!   and the last time, for the face's 16 lamps), stuck notes (a note on with no off yet).
//!
//! GET  /api/midi/analyzer?since=<microseconds>   `{now, paused, filter, rows: [{"t", "port", "dir", raw, type, kind, channel,
//!   data, note, cc, path, payload, did}], next, ports: [stats], lamps: [microseconds ×16], stuck}`
//! POST /api/midi/analyzer               {"clear": true} | {"pause": true|false} | {"filter": {"port", "channel", "type"}}

//!
//! Why a separate file: the analyzer is one job, apart from the layer. Used by layer.rs and worker.rs (record),
//! lib.rs (snapshot, now_microseconds) and plugin.rs (control, snapshot).

use crate::wire;
use serde_json::{json, Map as JsonObject, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The longest time that a row is kept, in microseconds. Why: analyzers never hold more than 5 minutes.
pub const KEEP_MICROSECONDS: u64 = 5 * 60 * 1_000_000;
/// The most rows kept. Why: a clock at 24 pulses a quarter note is 48 messages a second on each port.
pub const ROWS_MAXIMUM: usize = 60_000;
/// The most rows that one GET returns (the newest). Why: one poll must stay small.
pub const PAGE: usize = 400;
/// The filter keys of the face. Why: POST filter.type accepts only these.
pub const KINDS: [&str; 7] = ["note", "cc", "pb", "pc", "sysex", "clock", "other"];

/// The direction of a message. Why: each row and the counts of each port tell in from out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
}

impl Direction {
    /// Gives the key in the API (Application Programming Interface) ("in", "out"). Why: each row names its direction so.
    fn key(self) -> &'static str {
        match self {
            Direction::In => "in",
            Direction::Out => "out",
        }
    }
}

/// One message on a port, with the time in microseconds and what the XTM did with it. Why: the ring keeps rows.
#[derive(Clone, Debug)]
pub struct Row {
    pub time: u64,
    pub port: String,
    pub direction: Direction,
    pub bytes: Vec<u8>,
    pub did: String,
}

/// The counts of one port. Why: the face shows the rate, the clock, the 16 channel lamps and the stuck notes.
#[derive(Clone, Debug, Default)]
struct Stats {
    messages_in: u64,
    messages_out: u64,
    recent: VecDeque<u64>,
    last: u64,
    clock_at: u64,
    sense_at: u64,
    channel_counts: [u64; 16],
    channel_seen_at: [u64; 16],
    stuck: BTreeSet<(u8, u8)>,
}

/// The face's filter: a port, a channel (0 = all), the kinds (empty = all). Why: a GET gives only the rows that pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub port: String,
    pub channel: u8,
    pub kinds: Vec<String>,
}

/// The test of a row against the filter.
impl Filter {
    /// Tells if a row passes the filter. Why: snapshot uses it.
    fn passes(&self, row: &Row) -> bool {
        if !self.port.is_empty() && row.port != self.port {
            return false;
        }
        let decoded = decode(&row.bytes);
        if self.channel != 0 && decoded.channel != self.channel {
            return false;
        }
        self.kinds.is_empty() || self.kinds.iter().any(|kind| kind == decoded.kind)
    }
}

/// The analyzer: the ring of rows, the counts of each port, pause and filter. Why: one lock holds all of it.
#[derive(Default)]
struct Analyzer {
    rows: VecDeque<Row>,
    ports: BTreeMap<String, Stats>,
    paused: bool,
    filter: Filter,
    last_time: u64,
}

/// Gives the analyzer, locked. Why: the inputs' threads, the worker and the API share it.
fn analyzer() -> MutexGuard<'static, Analyzer> {
    static ANALYZER: OnceLock<Mutex<Analyzer>> = OnceLock::new();
    ANALYZER.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Gives the time now in microseconds since 1970. Why: rows and `since` use this clock.
pub fn now_microseconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_micros() as u64).unwrap_or(0)
}

/// Records one message on a port, and what the XTM did with it. The counts go on while paused; rows do not.
///
/// Why: each message in and out goes through it.
pub fn record(port: &str, direction: Direction, bytes: &[u8], did: impl Into<String>) {
    let mut state = analyzer();
    let time = now_microseconds().max(state.last_time + 1);
    state.last_time = time;
    note_stats(state.ports.entry(port.to_string()).or_default(), direction, bytes, time);
    if state.paused {
        return;
    }
    state.rows.push_back(Row { time, port: port.into(), direction, bytes: bytes.to_vec(), did: did.into() });
    prune(&mut state.rows, time);
}

/// Removes the oldest rows past five minutes or ROWS_MAXIMUM. Why: the house rule of 5 minutes.
fn prune(rows: &mut VecDeque<Row>, now: u64) {
    while rows.len() > ROWS_MAXIMUM || rows.front().is_some_and(|row| row.time + KEEP_MICROSECONDS < now) {
        rows.pop_front();
    }
}

/// Adds one message to the counts of its port. Why: record calls it, also while paused.
fn note_stats(stats: &mut Stats, direction: Direction, bytes: &[u8], time: u64) {
    match direction {
        Direction::In => stats.messages_in += 1,
        Direction::Out => stats.messages_out += 1,
    }
    stats.last = time;
    stats.recent.push_back(time);
    while stats.recent.front().is_some_and(|heard_at| heard_at + 1_000_000 < time) {
        stats.recent.pop_front();
    }
    let Some(&status) = bytes.first() else { return };
    match status {
        0xF8 => stats.clock_at = time,
        0xFE => stats.sense_at = time,
        0x80..=0xEF => {
            let channel_index = (status & 0x0F) as usize;
            stats.channel_counts[channel_index] += 1;
            stats.channel_seen_at[channel_index] = time;
            let (command, number, velocity) = (status & 0xF0, bytes.get(1).copied().unwrap_or(0), bytes.get(2).copied().unwrap_or(0));
            if command == 0x90 && velocity > 0 {
                stats.stuck.insert((channel_index as u8, number));
            } else if command == 0x80 || command == 0x90 {
                stats.stuck.remove(&(channel_index as u8, number));
            } else if command == 0xB0 && (number == 123 || number == 120) {
                stats.stuck.retain(|(channel, _)| *channel as usize != channel_index); // all notes off / all sound off
            }
        }
        _ => {}
    }
}

/// What one message is. Why: each row and the filter show it.
#[derive(Debug, PartialEq)]
pub struct Decoded {
    pub type_name: &'static str,
    pub kind: &'static str,
    /// 1-16, 0 for a system message.
    pub channel: u8,
    pub data: String,
    pub note: String,
    pub cc: String,
}

/// The note names of an octave.
const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// Gives the name of a note: 60 = C4 (middle C). Why: rows and stuck notes show it.
pub fn note_name(note_number: u8) -> String {
    format!("{}{}", NAMES[note_number as usize % 12], note_number as i32 / 12 - 1)
}

/// Gives the name of a controller as the MIDI 1.0 specification names it. Why: each CC row shows it.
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

/// Gives a HUI or MCU SysEx (F0 00 00 66 <model> …) as words: the strip, LCD or time code text.
///
/// Why: the analyzer shows what a surface writes on its screen.
pub fn surface_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 7 || bytes[..4] != [0xF0, 0x00, 0x00, 0x66] {
        return None;
    }
    let ascii = |text_bytes: &[u8]| text_bytes.iter().filter(|byte| **byte != 0xF7).map(|byte| if (0x20..0x7F).contains(byte) { *byte as char } else { ' ' }).collect::<String>();
    match (bytes[4], bytes[5], bytes[6]) {
        (0x05, 0x00, 0x10) if bytes.len() > 8 => Some(format!("HUI strip {} \"{}\"", bytes[7] + 1, ascii(&bytes[8..]))),
        (0x05, 0x00, 0x12) if bytes.len() > 8 => Some(format!("HUI LCD zone {} \"{}\"", bytes[7], ascii(&bytes[8..]))),
        (0x05, 0x00, 0x11) => Some("HUI time code".into()),
        (0x14 | 0x15, 0x12, _) if bytes.len() > 7 => Some(format!("MCU LCD @{} \"{}\"", bytes[6], ascii(&bytes[7..]))),
        _ => Some(format!("surface model {:02X}", bytes[4])),
    }
}

/// Gives what one message is. Why: each row, the filter and the counts use it.
pub fn decode(bytes: &[u8]) -> Decoded {
    let mut decoded = Decoded { type_name: "EMPTY", kind: "other", channel: 0, data: String::new(), note: String::new(), cc: String::new() };
    let Some(&status) = bytes.first() else { return decoded };
    let (data_first, data_second) = (bytes.get(1).copied().unwrap_or(0), bytes.get(2).copied().unwrap_or(0));
    if status < 0xF0 {
        decoded.channel = (status & 0x0F) + 1;
    }
    match status & 0xF0 {
        0x80 | 0x90 => {
            let on = status & 0xF0 == 0x90 && data_second > 0;
            (decoded.type_name, decoded.kind) = (if on { "NOTE ON" } else { "NOTE OFF" }, "note");
            decoded.note = note_name(data_first);
            decoded.data = format!("{} {data_first} vel {data_second}", decoded.note);
        }
        0xA0 => {
            (decoded.type_name, decoded.note) = ("POLY AT", note_name(data_first));
            decoded.data = format!("{} {data_second}", decoded.note);
        }
        0xB0 => {
            (decoded.type_name, decoded.kind) = ("CC", "cc");
            decoded.cc = cc_name(data_first).into();
            decoded.data = if decoded.cc.is_empty() { format!("{data_first} = {data_second}") } else { format!("{data_first} {} = {data_second}", decoded.cc) };
        }
        0xC0 => (decoded.type_name, decoded.kind, decoded.data) = ("PC", "pc", format!("{}", data_first)),
        0xD0 => (decoded.type_name, decoded.data) = ("CH AT", format!("{data_first}")),
        0xE0 => {
            let bend = ((data_second as i32) << 7) | data_first as i32;
            (decoded.type_name, decoded.kind, decoded.data) = ("PB", "pb", format!("{bend} ({:+})", bend - 8192));
        }
        _ => {
            let (type_name, kind) = match status {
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
            (decoded.type_name, decoded.kind) = (type_name, kind);
            decoded.data = match status {
                0xF0 => format!("{} bytes{}", bytes.len(), surface_text(bytes).map(|text| format!(" · {text}")).unwrap_or_default()),
                0xF2 => format!("{}", ((data_second as u32) << 7) | data_first as u32),
                0xF1 => format!("{data_first:02X}"),
                _ => String::new(),
            };
        }
    }
    decoded
}

/// Gives one row as the API sends it. Why: snapshot sends each row so.
fn row_json(row: &Row) -> Value {
    let decoded = decode(&row.bytes);
    let (path, payload) = wire::input_message(&row.bytes).unwrap_or_default();
    json!({"t": row.time, "port": row.port, "dir": row.direction.key(), "raw": wire::sysex_hexadecimal(&row.bytes), "type": decoded.type_name, "kind": decoded.kind,
        "channel": decoded.channel, "data": decoded.data, "note": decoded.note, "cc": decoded.cc, "path": path, "payload": payload, "did": row.did})
}

/// Gives the stuck notes of a port as words. Why: the face shows them.
fn stuck_names(stats: &Stats) -> Vec<String> {
    stats.stuck.iter().map(|(channel_index, note_number)| format!("CH {} {}", channel_index + 1, note_name(*note_number))).collect()
}

/// Gives the reply of GET /api/midi/analyzer: the rows after `since` that pass the filter, and the counts.
///
/// Why: the analyzer face polls it, and plugin.rs reads its parameters from it.
pub fn snapshot(since: u64) -> Value {
    let mut state = analyzer();
    let now = now_microseconds();
    let filter = state.filter.clone();
    let rows: Vec<&Row> = state.rows.iter().rev().take_while(|row| row.time > since).filter(|row| filter.passes(row)).take(PAGE).collect();
    let rows: Vec<Value> = rows.into_iter().rev().map(row_json).collect();
    let next = state.rows.back().map(|row| row.time).unwrap_or(since).max(since);
    let mut lamps = [0u64; 16];
    let mut stuck = Vec::new();
    let mut ports = Vec::new();
    for (name, stats) in state.ports.iter_mut() {
        while stats.recent.front().is_some_and(|heard_at| heard_at + 1_000_000 < now) {
            stats.recent.pop_front();
        }
        if filter.port.is_empty() || filter.port == *name {
            for channel_index in 0..16 {
                lamps[channel_index] = lamps[channel_index].max(stats.channel_seen_at[channel_index]);
            }
            stuck.extend(stuck_names(stats).into_iter().map(|stuck_name| if filter.port.is_empty() { format!("{stuck_name} ({name})") } else { stuck_name }));
        }
        ports.push(json!({"port": name, "in": stats.messages_in, "out": stats.messages_out, "per_s": stats.recent.len(), "last": stats.last,
            "clock": stats.clock_at + 1_000_000 > now && stats.clock_at > 0, "sense": stats.sense_at + 1_000_000 > now && stats.sense_at > 0,
            "channels": stats.channel_counts, "stuck": stuck_names(stats)}));
    }
    json!({"now": now, "paused": state.paused, "keep_s": KEEP_MICROSECONDS / 1_000_000, "held": state.rows.len(),
        "filter": {"port": filter.port, "channel": filter.channel, "type": filter.kinds}, "rows": rows, "next": next,
        "ports": ports, "lamps": lamps, "stuck": stuck})
}

/// Applies POST /api/midi/analyzer: clear, pause or filter.
///
/// Why: the face's keys and the parameters change the analyzer through it.
pub fn control(request: &JsonObject<String, Value>) -> Result<Value, String> {
    let mut done = false;
    if request.get("clear").and_then(Value::as_bool) == Some(true) {
        let mut state = analyzer();
        state.rows.clear();
        state.ports.clear();
        done = true;
    }
    if let Some(pause) = request.get("pause") {
        analyzer().paused = pause.as_bool().ok_or("pause: true | false")?;
        done = true;
    }
    if let Some(filter) = request.get("filter") {
        let filter = filter.as_object().ok_or("filter: {port, channel, type}")?;
        let mut state = analyzer();
        if let Some(port) = filter.get("port") {
            state.filter.port = port.as_str().ok_or("filter.port: a port's name, or \"\" for every port")?.to_string();
        }
        if let Some(channel) = filter.get("channel") {
            state.filter.channel = channel.as_u64().filter(|channel| *channel <= 16).ok_or("filter.channel: 1-16, or 0 for all")? as u8;
        }
        if let Some(kinds) = filter.get("type") {
            let list: Vec<String> = match kinds {
                Value::Array(array) => array.iter().filter_map(Value::as_str).map(str::to_lowercase).collect(),
                Value::String(text) => text.split(',').map(|kind| kind.trim().to_lowercase()).filter(|kind| !kind.is_empty()).collect(),
                Value::Null => Vec::new(),
                _ => return Err("filter.type: [\"note\", \"cc\", …] or \"\"".into()),
            };
            if let Some(bad) = list.iter().find(|kind| !KINDS.contains(&kind.as_str())) {
                return Err(format!("filter.type: {bad} is not one of {}", KINDS.join(" ")));
            }
            state.filter.kinds = list;
        }
        done = true;
    }
    if !done {
        return Err("send {\"clear\": true}, {\"pause\": bool} or {\"filter\": {port, channel, type}}".into());
    }
    Ok(snapshot(u64::MAX))
}

/// Empties the analyzer. Why: each test starts with no rows.
#[cfg(test)]
pub(crate) fn reset() {
    let mut state = analyzer();
    *state = Analyzer::default();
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
        let decoded = decode(&[0x92, 60, 100]);
        assert_eq!((decoded.type_name, decoded.kind, decoded.channel, decoded.note.as_str()), ("NOTE ON", "note", 3, "C4"));
        assert_eq!(decode(&[0x92, 60, 0]).type_name, "NOTE OFF");
        let decoded = decode(&[0xBF, 7, 64]);
        assert_eq!((decoded.kind, decoded.channel, decoded.cc.as_str()), ("cc", 16, "Volume"));
        assert_eq!(decode(&[0xE0, 0, 64]).data, "8192 (+0)");
        assert_eq!(decode(&[0xF8]).kind, "clock");
        assert_eq!(decode(&[0xFE]).type_name, "SENSE");
        let lcd = [0xF0, 0x00, 0x00, 0x66, 0x05, 0x00, 0x10, 0x02, b'V', b'O', b'X', b' ', 0xF7];
        assert_eq!(decode(&lcd).data, "13 bytes · HUI strip 3 \"VOX \"");
    }

    #[test]
    fn rows_stats_filter_stuck_pause_clear() {
        reset();
        record("KB", Direction::In, &[0x90, 60, 100], "ignored");
        record("KB", Direction::In, &[0x91, 62, 100], "ignored");
        record("KB", Direction::In, &[0x80, 60, 0], "ignored");
        record("KB", Direction::In, &[0xF8], "ignored");
        record("WBS XTM MIDI", Direction::Out, &[0xB0, 7, 100], "← CH 1 FADER");
        let snapshot_value = snapshot(0);
        assert_eq!(snapshot_value["rows"].as_array().unwrap().len(), 5);
        assert_eq!(snapshot_value["stuck"], json!(["CH 2 D4 (KB)"]));
        let keyboard_port = snapshot_value["ports"].as_array().unwrap().iter().find(|port| port["port"] == "KB").unwrap().clone();
        assert_eq!(keyboard_port["in"], 4);
        assert_eq!(keyboard_port["clock"], true);
        assert_eq!(keyboard_port["sense"], false);
        assert_eq!(keyboard_port["channels"][1], 1);
        // since: only what is new.
        let next = snapshot_value["next"].as_u64().unwrap();
        assert!(snapshot(next)["rows"].as_array().unwrap().is_empty());
        // The filter.
        let mut filter_request = JsonObject::new();
        filter_request.insert("filter".into(), json!({"port": "KB", "type": ["note"]}));
        control(&filter_request).unwrap();
        let snapshot_value = snapshot(0);
        assert_eq!(snapshot_value["rows"].as_array().unwrap().len(), 3);
        filter_request.insert("filter".into(), json!({"type": ["bogus"]}));
        assert!(control(&filter_request).is_err());
        filter_request.insert("filter".into(), json!({"port": "", "channel": 1, "type": ""}));
        control(&filter_request).unwrap();
        assert_eq!(snapshot(0)["rows"].as_array().unwrap().len(), 3, "CH 1: two notes and the CC");
        // Pause: the counts go on, the rows do not.
        let mut request = JsonObject::new();
        request.insert("pause".into(), json!(true));
        control(&request).unwrap();
        record("KB", Direction::In, &[0xB0, 1, 1], "ignored");
        assert_eq!(snapshot(0)["held"], 5);
        request.insert("pause".into(), json!(false));
        control(&request).unwrap();
        let mut clear_request = JsonObject::new();
        clear_request.insert("clear".into(), json!(true));
        let snapshot_value = control(&clear_request).unwrap();
        assert_eq!((snapshot_value["held"].as_u64(), snapshot_value["ports"].as_array().unwrap().len()), (Some(0), 0));
        reset();
    }

    #[test]
    fn never_more_than_five_minutes() {
        let mut state = Analyzer::default();
        for time_offset in [0u64, KEEP_MICROSECONDS / 2, KEEP_MICROSECONDS + 10] {
            state.rows.push_back(Row { time: time_offset, port: "x".into(), direction: Direction::In, bytes: vec![0xF8], did: String::new() });
        }
        prune(&mut state.rows, KEEP_MICROSECONDS + 10);
        assert_eq!(state.rows.len(), 2);
        for time_offset in 0..ROWS_MAXIMUM as u64 + 5 {
            state.rows.push_back(Row { time: KEEP_MICROSECONDS + 10 + time_offset, port: "x".into(), direction: Direction::In, bytes: vec![0xF8], did: String::new() });
        }
        prune(&mut state.rows, KEEP_MICROSECONDS + 10);
        assert_eq!(state.rows.len(), ROWS_MAXIMUM);
    }
}
