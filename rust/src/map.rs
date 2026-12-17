// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The two maps between MIDI and the console (the FADERS rack), as the XTM's browser layer had them, now in the Tap.
//!
//! The user asked for them (user, 2026-12-06: "a midi layer in the settings that maps the midi input to all the
//! controllers and then generates an equivalent channel and value output accordingly"; "the console to be mapped to
//! HUI ... so it generates and creates hui ... mackie hui"), and then in the Tap (user, 2026-12-12: "All of these
//! conversions and hand offs should be there").
//!
//! - WBS CC: MIDI channel n = console CH BANK+n-1 (16 MIDI channels: BANK 1 = CH 1-16, BANK 9 = CH 9-24).
//!   CC 7 FADER, CC 10 PAN, CC 12 SENS, CC 16-19 AUX 1-4 (0-127 across the range of each control).
//!   CC 20 CH ON, CC 21 SOLO, CC 22 FLT, CC 23 COMP (≥ 64 = in).
//! - HUI: the console is a Mackie HUI surface on MIDI channel 1: strips 1-8 = CH BANK…BANK+7. Faders 14-bit
//!   (B0 0z / 2z) with touch. V-pots = PAN (B0 4z deltas out, rings B0 1z in). MUTE (= not CH ON) and SOLO switches
//!   (B0 0F zone / 2F port). The ping is answered (90 00 7F).
//!
//! Why a separate file: the maps are one job with no I/O: bytes in → moves, a change → bytes out. layer.rs owns the
//! console and the echo guard, and worker.rs owns the ports. Used by layer.rs, conf.rs (Map, CHANNELS) and lib.rs
//! (the MAP table).

use serde_json::{json, Value};

/// The console's channels (Faders STRIPS: 1-24 the placement's, 25-128 the user's own; 128 since 2026-12-13: "Make
/// the console 128 channels wide").
///
/// Why: the maps and the BANK check stop at the last channel.
pub const CHANNELS: usize = 128;
/// The fader's bottom (off), in dB. Why: the taper and the CC scale end here.
pub const FADER_OFF: f64 = -80.0;
/// The fader's top, as gain in dB; unity (0 dB) is the −15 mark (user, 2026-12-16). Why: CC 127 and the HUI top are this level.
pub const FADER_MAX: f64 = 15.0;
/// The bottom of an AUX send, in dB. Why: CC 0 is this level.
pub const AUX_OFF: f64 = -60.0;
/// The top of an AUX send, in dB. Why: CC 127 is this level.
pub const AUX_MAX: f64 = 10.0;
/// The bottom of SENS, in dB. Why: CC 0 is this gain.
pub const SENS_MIN: f64 = -20.0;
/// The top of SENS, in dB. Why: CC 127 is this gain.
pub const SENS_MAX: f64 = 20.0;

/// The P&G fader's taper (Faders.WBSps.ca/web/faders.ts FADER_TAPER). Why: a motor fader must travel as the cap does.
const TAPER: [(f64, f64); 11] = [
    (FADER_MAX, 1.0), (10.0, 0.8784), (5.0, 0.7621), (0.0, 0.6315), (-5.0, 0.517), (-15.0, 0.3918), (-25.0, 0.2683),
    (-35.0, 0.1556), (-45.0, 0.1002), (-55.0, 0.0465), (FADER_OFF, 0.0),
];

/// Gives the position of the cap for a level: 0 bottom … 1 top. Why: CC and HUI send the cap's position.
pub fn fader_pos(db: f64) -> f64 {
    let v = db.clamp(FADER_OFF, FADER_MAX);
    for w in TAPER.windows(2) {
        let ((d0, p0), (d1, p1)) = (w[0], w[1]);
        if v >= d1 {
            return p1 + (v - d1) / (d0 - d1) * (p0 - p1);
        }
    }
    0.0
}

/// Gives the level for a position of the cap, to the half dB (the bottom is off). Why: CC and HUI in set the level.
pub fn fader_db(pos: f64) -> f64 {
    let p = pos.clamp(0.0, 1.0);
    for w in TAPER.windows(2) {
        let ((d0, p0), (d1, p1)) = (w[0], w[1]);
        if p >= p1 {
            return ((d1 + (p - p1) / (p0 - p1) * (d0 - d1)) * 2.0).round() / 2.0;
        }
    }
    FADER_OFF
}

/// A control of a console channel that the maps reach. Why: both maps and the echo guard name controls by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ctl {
    /// FADER, in dB (FADER_OFF to FADER_MAX, on the fader's taper).
    Lvl,
    /// PAN: -1 left, 0 centre, 1 right.
    Pan,
    /// SENS, in dB (SENS_MIN to SENS_MAX).
    Sens,
    /// AUX send 1 to 4, in dB (AUX_OFF to AUX_MAX).
    Aux(u8),
    /// CH ON: 1 is on, 0 is off.
    On,
    /// SOLO: 1 is on, 0 is off.
    Solo,
    /// FLT, the filter: 1 is in, 0 is out.
    Filt,
    /// COMP, the compressor: 1 is in, 0 is out.
    Comp,
}

/// Each control, in CC order. Why: the console read and the CC decode walk them.
pub const CTLS: [Ctl; 11] = [Ctl::Lvl, Ctl::Pan, Ctl::Sens, Ctl::Aux(1), Ctl::Aux(2), Ctl::Aux(3), Ctl::Aux(4), Ctl::On, Ctl::Solo, Ctl::Filt, Ctl::Comp];

/// What each control is, and its scales.
impl Ctl {
    /// Gives the WBS CC number of the control. Why: the CC map sends and reads it.
    pub fn cc(self) -> u8 {
        match self {
            Ctl::Lvl => 7,
            Ctl::Pan => 10,
            Ctl::Sens => 12,
            Ctl::Aux(k) => 15 + k,
            Ctl::On => 20,
            Ctl::Solo => 21,
            Ctl::Filt => 22,
            Ctl::Comp => 23,
        }
    }
    /// Gives the control of a WBS CC number. Why: the CC map reads it.
    pub fn from_cc(cc: u8) -> Option<Ctl> {
        CTLS.into_iter().find(|c| c.cc() == cc)
    }
    /// Gives the name of the control as the console shows it. Why: the log and the analyzer rows name it.
    pub fn name(self) -> String {
        match self {
            Ctl::Lvl => "FADER".into(),
            Ctl::Pan => "PAN".into(),
            Ctl::Sens => "SENS".into(),
            Ctl::Aux(k) => format!("AUX {k}"),
            Ctl::On => "CH ON".into(),
            Ctl::Solo => "SOLO".into(),
            Ctl::Filt => "FLT".into(),
            Ctl::Comp => "COMP".into(),
        }
    }
    /// Tells if the control is a switch (in / out). Why: a switch reads ≥ 64 as in.
    pub fn switch(self) -> bool {
        matches!(self, Ctl::On | Ctl::Solo | Ctl::Filt | Ctl::Comp)
    }
    /// Gives the range of a linear control, or None (the fader has a taper, a switch has two values).
    fn range(self) -> Option<(f64, f64)> {
        match self {
            Ctl::Pan => Some((-1.0, 1.0)),
            Ctl::Sens => Some((SENS_MIN, SENS_MAX)),
            Ctl::Aux(_) => Some((AUX_OFF, AUX_MAX)),
            _ => None,
        }
    }
    /// Gives its value in one channel of GET /api/faders (`channels[n]`). Why: the console read compares it.
    pub fn read(self, c: &Value) -> Option<f64> {
        let b = |k: &str| c.get(k).and_then(Value::as_bool).map(|b| b as u8 as f64);
        match self {
            Ctl::Lvl => c["level_db"].as_f64(),
            Ctl::Pan => c["pan"].as_f64(),
            Ctl::Sens => Some(c["sens_db"].as_f64().unwrap_or(0.0)),
            Ctl::Aux(k) => Some(c["aux"][k as usize - 1]["level_db"].as_f64().unwrap_or(AUX_OFF)),
            Ctl::On => b("on"),
            Ctl::Solo => b("solo"),
            Ctl::Filt => b("filt"),
            Ctl::Comp => b("comp"),
        }
    }
    /// Gives the POST /api/faders body that sets it. Why: MIDI in sets the console with it.
    pub fn body(self, ch: usize, v: f64) -> Value {
        match self {
            Ctl::Aux(k) => json!({"ch": ch, "aux": k, "level_db": v}),
            Ctl::Lvl => json!({"ch": ch, "level_db": v}),
            Ctl::Pan => json!({"ch": ch, "pan": v}),
            Ctl::Sens => json!({"ch": ch, "sens_db": v}),
            Ctl::On => json!({"ch": ch, "on": v >= 0.5}),
            Ctl::Solo => json!({"ch": ch, "solo": v >= 0.5}),
            Ctl::Filt => json!({"ch": ch, "filt": v >= 0.5}),
            Ctl::Comp => json!({"ch": ch, "comp": v >= 0.5}),
        }
    }
    /// Gives a value as text (IN / OUT, a pan, dB). Why: the log and the analyzer rows show it.
    pub fn fmt(self, v: f64) -> String {
        if self.switch() {
            (if v >= 0.5 { "IN" } else { "OUT" }).into()
        } else if self == Ctl::Pan {
            format!("{v:.2}")
        } else {
            format!("{v:.1} dB")
        }
    }
    /// Gives a value as 0 … 1 (for the fader: where the cap sits). Why: CC and HUI out scale it.
    pub fn to_unit(self, v: f64) -> f64 {
        match (self, self.range()) {
            (Ctl::Lvl, _) => fader_pos(v),
            (_, Some((a, b))) => (v.clamp(a, b) - a) / (b - a),
            _ => v,
        }
    }
    /// Gives the value of 0 … 1. Why: CC and HUI in scale it back.
    pub fn from_unit(self, u: f64) -> f64 {
        match (self, self.range()) {
            (Ctl::Lvl, _) => fader_db(u),
            (_, Some((a, b))) => a + u.clamp(0.0, 1.0) * (b - a),
            _ => (u >= 0.5) as u8 as f64,
        }
    }
}

/// The map in use: WBS CC or Mackie HUI. Why: the setting MAP picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Map {
    /// WBS CC: a MIDI channel for each console channel, a CC number for each control.
    #[default]
    Cc,
    /// Mackie HUI: eight strips on MIDI channel 1.
    Hui,
}

/// The keys and widths of the maps.
impl Map {
    /// Gives the key of the map in the API ("cc", "hui"). Why: the API and midi.json name it so.
    pub fn key(self) -> &'static str {
        match self {
            Map::Cc => "cc",
            Map::Hui => "hui",
        }
    }
    /// Gives the map of a key, or None. Why: the API and midi.json read it.
    pub fn of(s: &str) -> Option<Map> {
        match s {
            "cc" => Some(Map::Cc),
            "hui" => Some(Map::Hui),
            _ => None,
        }
    }
    /// Gives the number of channels that a bank reaches: CC 16 MIDI channels, HUI 8 strips. Why: encode stops there.
    pub fn width(self) -> usize {
        match self {
            Map::Cc => 16,
            Map::Hui => 8,
        }
    }
}

/// The state of a HUI host between messages: the zone that it addressed, and the MSB of each fader.
///
/// Why: a HUI switch and a 14-bit fader take two messages.
#[derive(Clone, Debug, Default)]
pub struct Hui {
    zone: Option<u8>,
    msb: [u8; 8],
}

/// What one message asks of the console: moves (CH, control, value), bytes to answer with, and what it was.
///
/// Why: decode gives it to layer.rs, which moves the console and answers.
#[derive(Debug, Default, PartialEq)]
pub struct Decoded {
    /// The moves of the console: the channel (from 1), the control, the value.
    pub moves: Vec<(usize, Ctl, f64)>,
    /// The bytes to send back (the answer to a HUI ping), or none.
    pub reply: Vec<u8>,
    /// Why nothing moved ("" when something did).
    pub note: &'static str,
}

/// Gives what the console does for one message in. Why: layer.rs calls it for each message.
pub fn decode(map: Map, bank: usize, hui: &mut Hui, d: &[u8]) -> Decoded {
    let mut r = Decoded::default();
    if d.len() < 2 {
        r.note = "not mapped";
        return r;
    }
    let (st, chan, a, b) = (d[0] & 0xF0, (d[0] & 0x0F) as usize + 1, d[1], d.get(2).copied().unwrap_or(0));
    let ch_ok = |ch: usize| (1..=CHANNELS).contains(&ch);
    match map {
        Map::Cc => {
            let ch = bank + chan - 1;
            match (st, Ctl::from_cc(a)) {
                (0xB0, Some(k)) if ch_ok(ch) => r.moves.push((ch, k, k.from_unit(b as f64 / 127.0))),
                (0xB0, Some(_)) => r.note = "past CH 128",
                _ => r.note = "not mapped",
            }
        }
        Map::Hui => {
            if st == 0x90 && a == 0 && b == 0 {
                r.reply = vec![0x90, 0x00, 0x7F]; // The ping: answer "I am here".
                r.note = "ping answered";
                return r;
            }
            if st != 0xB0 || chan != 1 {
                r.note = "not mapped";
                return r;
            }
            match a {
                0x00..=0x07 => {
                    hui.msb[a as usize] = b; // The fader MSB. The LSB is the move.
                    r.note = "fader MSB";
                }
                0x20..=0x27 => {
                    let z = (a - 0x20) as usize;
                    let v14 = ((hui.msb[z] as u32) << 7) | b as u32;
                    if ch_ok(bank + z) {
                        r.moves.push((bank + z, Ctl::Lvl, Ctl::Lvl.from_unit(v14 as f64 / 16383.0)));
                    }
                }
                0x10..=0x17 => {
                    let pos = b & 0x0F; // The V-pot ring: the pan.
                    if (1..=11).contains(&pos) && ch_ok(bank + (a - 0x10) as usize) {
                        r.moves.push((bank + (a - 0x10) as usize, Ctl::Pan, (pos as f64 - 6.0) / 5.0));
                    } else {
                        r.note = "ring off";
                    }
                }
                0x0C => {
                    hui.zone = Some(b); // The LED zone.
                    r.note = "LED zone";
                }
                0x2C => match hui.zone.filter(|z| *z <= 7) {
                    Some(z) => {
                        let (port, lit, ch) = (b & 0x0F, b & 0x40 != 0, bank + z as usize);
                        match port {
                            2 if ch_ok(ch) => r.moves.push((ch, Ctl::On, if lit { 0.0 } else { 1.0 })),
                            3 if ch_ok(ch) => r.moves.push((ch, Ctl::Solo, if lit { 1.0 } else { 0.0 })),
                            _ => r.note = "LED not mapped",
                        }
                    }
                    None => r.note = "LED outside the strips",
                },
                _ => r.note = "not mapped",
            }
        }
    }
    r
}

/// Gives the bytes that press a HUI switch on strip `z` (zone, port down, zone, port up). Why: MUTE and SOLO out.
fn press(z: u8, port: u8) -> Vec<u8> {
    vec![0xB0, 0x0F, z, 0xB0, 0x2F, 0x40 | port, 0xB0, 0x0F, z, 0xB0, 0x2F, port]
}
/// Gives the bytes of a HUI fader touched or released. Why: a HUI host moves a fader only while it is touched.
pub fn touch(z: u8, on: bool) -> Vec<u8> {
    vec![0xB0, 0x0F, z, 0xB0, 0x2F, if on { 0x40 } else { 0x00 }]
}

/// Gives the bytes out for one console change (empty when the map has nothing for it). For a HUI fader, the caller
/// adds the touch (touch(z, true) first, touch(z, false) when it stops).
///
/// Why: layer.rs sends each console change with it.
pub fn encode(map: Map, bank: usize, ch: usize, k: Ctl, v: f64, prev: f64) -> Vec<u8> {
    let Some(off) = ch.checked_sub(bank).filter(|o| *o < map.width()) else { return Vec::new() };
    match map {
        Map::Cc => vec![0xB0 | off as u8, k.cc(), (k.to_unit(v) * 127.0).round() as u8],
        Map::Hui => {
            let z = off as u8;
            match k {
                Ctl::Lvl => {
                    let v14 = (k.to_unit(v) * 16383.0).round() as u16;
                    vec![0xB0, z, (v14 >> 7) as u8, 0xB0, 0x20 + z, (v14 & 0x7F) as u8]
                }
                Ctl::Pan => {
                    let steps = ((v - prev) * 32.0).round().clamp(-63.0, 63.0) as i8;
                    match steps {
                        0 => Vec::new(),
                        s if s > 0 => vec![0xB0, 0x40 + z, 0x40 | s as u8],
                        s => vec![0xB0, 0x40 + z, (-s) as u8],
                    }
                }
                Ctl::On => press(z, 2),
                Ctl::Solo => press(z, 3),
                _ => Vec::new(),
            }
        }
    }
}

/// Gives the map as words. Why: the face's MAP screen shows it.
pub fn table(map: Map, bank: usize) -> String {
    match map {
        Map::Cc => {
            let last = (bank + 15).min(CHANNELS);
            let mut s = format!("MIDI ch 1-{} = CH {bank}-{last}\n", last - bank + 1);
            for k in CTLS {
                s.push_str(&format!("CC {:>2}  {}\n", k.cc(), k.name()));
            }
            s.trim_end().into()
        }
        Map::Hui => format!("HUI on MIDI ch 1, strips 1-8 = CH {bank}-{}\nFADER 14-bit + touch · V-POT = PAN\nMUTE = CH ON off · SOLO · ping answered", (bank + 7).min(CHANNELS)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_taper_is_the_faces() {
        assert_eq!(fader_pos(15.0), 1.0);
        assert_eq!(fader_pos(0.0), 0.6315, "unity is the −15 mark");
        assert_eq!(fader_pos(-80.0), 0.0);
        assert!((fader_pos(-5.0) - 0.517).abs() < 1e-9);
        for db in [-55.0, -40.0, -12.5, -3.0, 0.0, 7.5, 15.0] {
            assert_eq!(fader_db(fader_pos(db)), db);
        }
        assert_eq!(fader_db(0.0), FADER_OFF);
    }

    #[test]
    fn cc_in_moves_the_channel_of_the_midi_channel() {
        let mut h = Hui::default();
        let d = decode(Map::Cc, 1, &mut h, &[0xB2, 7, 127]);
        assert_eq!(d.moves, vec![(3, Ctl::Lvl, FADER_MAX)]);
        let d = decode(Map::Cc, 9, &mut h, &[0xB0, 10, 0]);
        assert_eq!(d.moves, vec![(9, Ctl::Pan, -1.0)]);
        let d = decode(Map::Cc, 1, &mut h, &[0xB0, 21, 64]);
        assert_eq!(d.moves, vec![(1, Ctl::Solo, 1.0)]);
        let d = decode(Map::Cc, 1, &mut h, &[0xB0, 18, 127]);
        assert_eq!(d.moves, vec![(1, Ctl::Aux(3), AUX_MAX)]);
        assert_eq!(decode(Map::Cc, 41, &mut h, &[0xB8, 7, 1]).moves.len(), 1, "CH 49: on the 128-channel console");
        assert!(decode(Map::Cc, 121, &mut h, &[0xB8, 7, 1]).moves.is_empty(), "CH 128 + 1");
        assert_eq!(decode(Map::Cc, 33, &mut h, &[0xBF, 7, 127]).moves, vec![(48, Ctl::Lvl, FADER_MAX)], "CH 48");
        assert_eq!(decode(Map::Cc, 113, &mut h, &[0xBF, 7, 127]).moves, vec![(128, Ctl::Lvl, FADER_MAX)], "CH 128");
        assert_eq!(decode(Map::Cc, 9, &mut h, &[0xBF, 7, 127]).moves, vec![(24, Ctl::Lvl, FADER_MAX)]);
        assert_eq!(decode(Map::Cc, 1, &mut h, &[0xB0, 1, 1]).note, "not mapped");
    }

    #[test]
    fn cc_out_is_the_same_channel_and_value() {
        assert_eq!(encode(Map::Cc, 1, 3, Ctl::Lvl, FADER_MAX, -10.0), vec![0xB2, 7, 127]);
        assert_eq!(encode(Map::Cc, 1, 1, Ctl::On, 1.0, 0.0), vec![0xB0, 20, 127]);
        assert_eq!(encode(Map::Cc, 1, 17, Ctl::On, 1.0, 0.0), Vec::<u8>::new(), "CH 17 is past the 16 MIDI channels of bank 1");
        assert_eq!(encode(Map::Cc, 9, 24, Ctl::Pan, 0.0, 0.5), vec![0xBF, 10, 64]);
        // A value through CC and back comes to where it was (to the step).
        let mut h = Hui::default();
        for k in CTLS {
            let v = k.from_unit(0.5);
            let b = encode(Map::Cc, 1, 2, k, v, 0.0);
            let back = decode(Map::Cc, 1, &mut h, &b).moves[0].2;
            assert!((back - v).abs() < 0.6, "{k:?} {v} {back}");
        }
    }

    #[test]
    fn hui_fader_both_ways() {
        let mut h = Hui::default();
        let b = encode(Map::Hui, 9, 11, Ctl::Lvl, -10.0, 0.0);
        assert_eq!(b[..2], [0xB0, 2]);
        assert!(decode(Map::Hui, 9, &mut h, &b[..3]).moves.is_empty());
        let d = decode(Map::Hui, 9, &mut h, &b[3..]);
        assert_eq!(d.moves, vec![(11, Ctl::Lvl, -10.0)]);
        assert_eq!(encode(Map::Hui, 9, 17, Ctl::Lvl, -10.0, 0.0), Vec::<u8>::new(), "strip 9");
    }

    #[test]
    fn hui_ping_pan_mute_solo() {
        let mut h = Hui::default();
        assert_eq!(decode(Map::Hui, 1, &mut h, &[0x90, 0, 0]).reply, vec![0x90, 0, 0x7F]);
        assert_eq!(decode(Map::Hui, 1, &mut h, &[0xB0, 0x12, 0x46]).moves, vec![(3, Ctl::Pan, 0.0)]);
        assert_eq!(decode(Map::Hui, 1, &mut h, &[0xB0, 0x12, 0x41]).moves, vec![(3, Ctl::Pan, -1.0)]);
        decode(Map::Hui, 1, &mut h, &[0xB0, 0x0C, 4]);
        assert_eq!(decode(Map::Hui, 1, &mut h, &[0xB0, 0x2C, 0x42]).moves, vec![(5, Ctl::On, 0.0)]);
        assert_eq!(decode(Map::Hui, 1, &mut h, &[0xB0, 0x2C, 0x03]).moves, vec![(5, Ctl::Solo, 0.0)]);
        assert_eq!(encode(Map::Hui, 1, 2, Ctl::Pan, 0.5, 0.0), vec![0xB0, 0x41, 0x50]);
        assert_eq!(encode(Map::Hui, 1, 2, Ctl::Pan, 0.0, 0.5), vec![0xB0, 0x41, 0x10]);
        assert_eq!(encode(Map::Hui, 1, 2, Ctl::On, 0.0, 1.0), press(1, 2));
        assert_eq!(encode(Map::Hui, 1, 2, Ctl::Sens, 3.0, 0.0), Vec::<u8>::new());
    }

    #[test]
    fn bodies_are_the_faders_api() {
        assert_eq!(Ctl::Aux(2).body(4, -6.0), json!({"ch": 4, "aux": 2, "level_db": -6.0}));
        assert_eq!(Ctl::On.body(4, 1.0), json!({"ch": 4, "on": true}));
        let c = json!({"level_db": -3.0, "pan": 0.25, "sens_db": 2.0, "on": true, "solo": false, "filt": true, "comp": false, "aux": [{"level_db": -60.0}, {"level_db": -6.0}, {}, {}]});
        assert_eq!(Ctl::Aux(2).read(&c), Some(-6.0));
        assert_eq!(Ctl::On.read(&c), Some(1.0));
        assert_eq!(Ctl::Solo.read(&c), Some(0.0));
    }
}
