// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The two maps between MIDI (Musical Instrument Digital Interface) and the console (the FADERS rack), as the XTM
//! (Ward-Beck XTM console)'s browser layer had them, now in the Tap.
//!
//! The user asked for them (user, 2026-12-06: "a midi layer in the settings that maps the midi input to all the
//! controllers and then generates an equivalent channel and value output accordingly"; "the console to be mapped to
//! HUI ... so it generates and creates hui ... mackie hui"), and then in the Tap (user, 2026-12-12: "All of these
//! conversions and hand offs should be there").
//!
//! - WBS (Ward-Beck Systems) CC (Control Change): MIDI channel n = console channel BANK+n-1 (16 MIDI channels:
//!   BANK 1 = channels 1-16, BANK 9 = channels 9-24).
//!   CC 7 FADER, CC 10 PAN, CC 12 SENS (sensitivity), CC 16-19 auxiliary sends 1-4 (0-127 across the range of each
//!   control). CC 20 channel ON, CC 21 SOLO, CC 22 filter, CC 23 compressor (≥ 64 = in).
//! - HUI (Human User Interface): the console is a Mackie HUI surface on MIDI channel 1: strips 1-8 = channels
//!   BANK…BANK+7. Faders 14-bit (B0 0z / 2z) with touch. V-pots = PAN (B0 4z deltas out, rings B0 1z in). MUTE
//!   (= not channel ON) and SOLO switches
//!   (B0 0F zone / 2F port). The ping is answered (90 00 7F).
//!
//! Why a separate file: the maps are one job with no I/O: bytes in → moves, a change → bytes out. layer.rs owns the
//! console and the echo guard, and worker.rs owns the ports. Used by layer.rs, configuration.rs (Map, CHANNELS) and lib.rs
//! (the MAP table).

use serde_json::{json, Value};

/// The console's channels (Faders STRIPS: 1-24 the placement's, 25-128 the user's own; 128 since 2026-12-13: "Make
/// the console 128 channels wide").
///
/// Why: the maps and the BANK check stop at the last channel.
pub const CHANNELS: usize = 128;
/// The fader's bottom (off), in decibels. Why: the taper and the CC scale end here.
pub const FADER_OFF: f64 = -80.0;
/// The fader's top, as gain in decibels; unity (0 decibels) is the −15 mark (user, 2026-12-16). Why: CC 127 and the HUI top are this level.
pub const FADER_MAXIMUM: f64 = 15.0;
/// The bottom of an auxiliary send, in decibels. Why: CC 0 is this level.
pub const AUXILIARY_OFF: f64 = -60.0;
/// The top of an auxiliary send, in decibels. Why: CC 127 is this level.
pub const AUXILIARY_MAXIMUM: f64 = 10.0;
/// The bottom of SENS (sensitivity), in decibels. Why: CC 0 is this gain.
pub const SENSITIVITY_MINIMUM: f64 = -20.0;
/// The top of SENS (sensitivity), in decibels. Why: CC 127 is this gain.
pub const SENSITIVITY_MAXIMUM: f64 = 20.0;

/// The P&G fader's taper (SUB MODULE - Faders.WBSps.ca/web/faders.ts FADER_TAPER). Why: a motor fader must travel as the cap does.
const TAPER: [(f64, f64); 11] = [
    (FADER_MAXIMUM, 1.0), (10.0, 0.8784), (5.0, 0.7621), (0.0, 0.6315), (-5.0, 0.517), (-15.0, 0.3918), (-25.0, 0.2683),
    (-35.0, 0.1556), (-45.0, 0.1002), (-55.0, 0.0465), (FADER_OFF, 0.0),
];

/// Gives the position of the cap for a level: 0 bottom … 1 top. Why: CC and HUI send the cap's position.
pub fn fader_position(decibels: f64) -> f64 {
    let level = decibels.clamp(FADER_OFF, FADER_MAXIMUM);
    for pair in TAPER.windows(2) {
        let ((upper_decibels, upper_position), (lower_decibels, lower_position)) = (pair[0], pair[1]);
        if level >= lower_decibels {
            return lower_position + (level - lower_decibels) / (upper_decibels - lower_decibels) * (upper_position - lower_position);
        }
    }
    0.0
}

/// Gives the level for a position of the cap, to the half decibel (the bottom is off). Why: CC and HUI in set the level.
pub fn fader_decibels(position: f64) -> f64 {
    let clamped_position = position.clamp(0.0, 1.0);
    for pair in TAPER.windows(2) {
        let ((upper_decibels, upper_position), (lower_decibels, lower_position)) = (pair[0], pair[1]);
        if clamped_position >= lower_position {
            return ((lower_decibels + (clamped_position - lower_position) / (upper_position - lower_position) * (upper_decibels - lower_decibels)) * 2.0).round() / 2.0;
        }
    }
    FADER_OFF
}

/// A control of a console channel that the maps reach. Why: both maps and the echo guard name controls by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    /// FADER, in decibels (FADER_OFF to FADER_MAXIMUM, on the fader's taper).
    Level,
    /// PAN: -1 left, 0 centre, 1 right.
    Pan,
    /// SENS (sensitivity), in decibels (SENSITIVITY_MINIMUM to SENSITIVITY_MAXIMUM).
    Sensitivity,
    /// Auxiliary send 1 to 4, in decibels (AUXILIARY_OFF to AUXILIARY_MAXIMUM).
    Auxiliary(u8),
    /// Channel ON: 1 is on, 0 is off.
    On,
    /// SOLO: 1 is on, 0 is off.
    Solo,
    /// The filter: 1 is in, 0 is out.
    Filter,
    /// The compressor: 1 is in, 0 is out.
    Compressor,
}

/// Each control, in CC order. Why: the console read and the CC decode walk them.
pub const CONTROLS: [Control; 11] = [Control::Level, Control::Pan, Control::Sensitivity, Control::Auxiliary(1), Control::Auxiliary(2), Control::Auxiliary(3), Control::Auxiliary(4), Control::On, Control::Solo, Control::Filter, Control::Compressor];

/// What each control is, and its scales.
impl Control {
    /// Gives the WBS CC number of the control. Why: the CC map sends and reads it.
    pub fn cc(self) -> u8 {
        match self {
            Control::Level => 7,
            Control::Pan => 10,
            Control::Sensitivity => 12,
            Control::Auxiliary(send) => 15 + send,
            Control::On => 20,
            Control::Solo => 21,
            Control::Filter => 22,
            Control::Compressor => 23,
        }
    }
    /// Gives the control of a WBS CC number. Why: the CC map reads it.
    pub fn from_cc(cc: u8) -> Option<Control> {
        CONTROLS.into_iter().find(|control| control.cc() == cc)
    }
    /// Gives the name of the control as the console shows it. Why: the log and the analyzer rows name it.
    pub fn name(self) -> String {
        match self {
            Control::Level => "FADER".into(),
            Control::Pan => "PAN".into(),
            Control::Sensitivity => "SENS".into(),
            Control::Auxiliary(send) => format!("AUX {send}"),
            Control::On => "CH ON".into(),
            Control::Solo => "SOLO".into(),
            Control::Filter => "FLT".into(),
            Control::Compressor => "COMP".into(),
        }
    }
    /// Tells if the control is a switch (in / out). Why: a switch reads ≥ 64 as in.
    pub fn switch(self) -> bool {
        matches!(self, Control::On | Control::Solo | Control::Filter | Control::Compressor)
    }
    /// Gives the range of a linear control, or None (the fader has a taper, a switch has two values).
    fn range(self) -> Option<(f64, f64)> {
        match self {
            Control::Pan => Some((-1.0, 1.0)),
            Control::Sensitivity => Some((SENSITIVITY_MINIMUM, SENSITIVITY_MAXIMUM)),
            Control::Auxiliary(_) => Some((AUXILIARY_OFF, AUXILIARY_MAXIMUM)),
            _ => None,
        }
    }
    /// Gives its value in one channel of GET /api/faders (`channels[n]`). Why: the console read compares it.
    pub fn read(self, channel: &Value) -> Option<f64> {
        let switch_of = |key: &str| channel.get(key).and_then(Value::as_bool).map(|is_on| is_on as u8 as f64);
        match self {
            Control::Level => channel["level_db"].as_f64(),
            Control::Pan => channel["pan"].as_f64(),
            Control::Sensitivity => Some(channel["sens_db"].as_f64().unwrap_or(0.0)),
            Control::Auxiliary(send) => Some(channel["aux"][send as usize - 1]["level_db"].as_f64().unwrap_or(AUXILIARY_OFF)),
            Control::On => switch_of("on"),
            Control::Solo => switch_of("solo"),
            Control::Filter => switch_of("filt"),
            Control::Compressor => switch_of("comp"),
        }
    }
    /// Gives the POST /api/faders body that sets it. Why: MIDI in sets the console with it.
    pub fn body(self, channel: usize, value: f64) -> Value {
        match self {
            Control::Auxiliary(send) => json!({"ch": channel, "aux": send, "level_db": value}),
            Control::Level => json!({"ch": channel, "level_db": value}),
            Control::Pan => json!({"ch": channel, "pan": value}),
            Control::Sensitivity => json!({"ch": channel, "sens_db": value}),
            Control::On => json!({"ch": channel, "on": value >= 0.5}),
            Control::Solo => json!({"ch": channel, "solo": value >= 0.5}),
            Control::Filter => json!({"ch": channel, "filt": value >= 0.5}),
            Control::Compressor => json!({"ch": channel, "comp": value >= 0.5}),
        }
    }
    /// Gives a value as text (IN / OUT, a pan, decibels). Why: the log and the analyzer rows show it.
    pub fn as_text(self, value: f64) -> String {
        if self.switch() {
            (if value >= 0.5 { "IN" } else { "OUT" }).into()
        } else if self == Control::Pan {
            format!("{value:.2}")
        } else {
            format!("{value:.1} dB")
        }
    }
    /// Gives a value as 0 … 1 (for the fader: where the cap sits). Why: CC and HUI out scale it.
    pub fn to_unit(self, value: f64) -> f64 {
        match (self, self.range()) {
            (Control::Level, _) => fader_position(value),
            (_, Some((bottom, top))) => (value.clamp(bottom, top) - bottom) / (top - bottom),
            _ => value,
        }
    }
    /// Gives the value of 0 … 1. Why: CC and HUI in scale it back.
    pub fn from_unit(self, unit: f64) -> f64 {
        match (self, self.range()) {
            (Control::Level, _) => fader_decibels(unit),
            (_, Some((bottom, top))) => bottom + unit.clamp(0.0, 1.0) * (top - bottom),
            _ => (unit >= 0.5) as u8 as f64,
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
    /// Gives the key of the map in the API (Application Programming Interface) ("cc", "hui"). Why: the API and midi.json name it so.
    pub fn key(self) -> &'static str {
        match self {
            Map::Cc => "cc",
            Map::Hui => "hui",
        }
    }
    /// Gives the map of a key, or None. Why: the API and midi.json read it.
    pub fn of(key: &str) -> Option<Map> {
        match key {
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

/// The state of a HUI host between messages: the zone that it addressed, and the MSB (Most Significant Byte) of each fader.
///
/// Why: a HUI switch and a 14-bit fader take two messages.
#[derive(Clone, Debug, Default)]
pub struct Hui {
    zone: Option<u8>,
    most_significant_bytes: [u8; 8],
}

/// What one message asks of the console: moves (channel, control, value), bytes to answer with, and what it was.
///
/// Why: decode gives it to layer.rs, which moves the console and answers.
#[derive(Debug, Default, PartialEq)]
pub struct Decoded {
    /// The moves of the console: the channel (from 1), the control, the value.
    pub moves: Vec<(usize, Control, f64)>,
    /// The bytes to send back (the answer to a HUI ping), or none.
    pub reply: Vec<u8>,
    /// Why nothing moved ("" when something did).
    pub note: &'static str,
}

/// Gives what the console does for one message in. Why: layer.rs calls it for each message.
pub fn decode(map: Map, bank: usize, hui: &mut Hui, message: &[u8]) -> Decoded {
    let mut decoded = Decoded::default();
    if message.len() < 2 {
        decoded.note = "not mapped";
        return decoded;
    }
    let (status, midi_channel, data_first, data_second) = (message[0] & 0xF0, (message[0] & 0x0F) as usize + 1, message[1], message.get(2).copied().unwrap_or(0));
    let channel_ok = |channel: usize| (1..=CHANNELS).contains(&channel);
    match map {
        Map::Cc => {
            let channel = bank + midi_channel - 1;
            match (status, Control::from_cc(data_first)) {
                (0xB0, Some(control)) if channel_ok(channel) => decoded.moves.push((channel, control, control.from_unit(data_second as f64 / 127.0))),
                (0xB0, Some(_)) => decoded.note = "past CH 128",
                _ => decoded.note = "not mapped",
            }
        }
        Map::Hui => {
            if status == 0x90 && data_first == 0 && data_second == 0 {
                decoded.reply = vec![0x90, 0x00, 0x7F]; // The ping: answer "I am here".
                decoded.note = "ping answered";
                return decoded;
            }
            if status != 0xB0 || midi_channel != 1 {
                decoded.note = "not mapped";
                return decoded;
            }
            match data_first {
                0x00..=0x07 => {
                    hui.most_significant_bytes[data_first as usize] = data_second; // The fader MSB. The LSB (Least Significant Byte) is the move.
                    decoded.note = "fader MSB";
                }
                0x20..=0x27 => {
                    let strip = (data_first - 0x20) as usize;
                    let fourteen_bit = ((hui.most_significant_bytes[strip] as u32) << 7) | data_second as u32;
                    if channel_ok(bank + strip) {
                        decoded.moves.push((bank + strip, Control::Level, Control::Level.from_unit(fourteen_bit as f64 / 16383.0)));
                    }
                }
                0x10..=0x17 => {
                    let ring_position = data_second & 0x0F; // The V-pot ring: the pan.
                    if (1..=11).contains(&ring_position) && channel_ok(bank + (data_first - 0x10) as usize) {
                        decoded.moves.push((bank + (data_first - 0x10) as usize, Control::Pan, (ring_position as f64 - 6.0) / 5.0));
                    } else {
                        decoded.note = "ring off";
                    }
                }
                0x0C => {
                    hui.zone = Some(data_second); // The LED zone.
                    decoded.note = "LED zone";
                }
                0x2C => match hui.zone.filter(|strip| *strip <= 7) {
                    Some(strip) => {
                        let (port, lit, channel) = (data_second & 0x0F, data_second & 0x40 != 0, bank + strip as usize);
                        match port {
                            2 if channel_ok(channel) => decoded.moves.push((channel, Control::On, if lit { 0.0 } else { 1.0 })),
                            3 if channel_ok(channel) => decoded.moves.push((channel, Control::Solo, if lit { 1.0 } else { 0.0 })),
                            _ => decoded.note = "LED not mapped",
                        }
                    }
                    None => decoded.note = "LED outside the strips",
                },
                _ => decoded.note = "not mapped",
            }
        }
    }
    decoded
}

/// Gives the move of the console for a MIDI 2.0 control change of the WBS CC map: MIDI channel `midi_channel` (from 0)
/// of the bank, controller `controller`, and the value as 0 … 1 from its 32 bits. None: not mapped, or past the last
/// channel.
///
/// Why: the UMP (Universal MIDI Packet) port takes a fader with 32 bits where the MIDI 1.0 map has 7.
pub fn decode_unit(bank: usize, midi_channel: u8, controller: u8, unit: f64) -> Option<(usize, Control, f64)> {
    let channel = bank + midi_channel as usize;
    let control = Control::from_cc(controller)?;
    (1..=CHANNELS).contains(&channel).then(|| (channel, control, control.from_unit(unit)))
}

/// Gives the MIDI channel (from 0), the controller and the value as 0 … 1 of one console change in the WBS CC map, or
/// None for a channel outside the bank. Why: the same change as `encode` gives, before it is cut to 7 bits.
pub fn encode_unit(bank: usize, channel: usize, control: Control, value: f64) -> Option<(u8, u8, f64)> {
    let offset = channel.checked_sub(bank).filter(|offset| *offset < Map::Cc.width())?;
    Some((offset as u8, control.cc(), control.to_unit(value)))
}

/// Gives the bytes that press a HUI switch on strip `z` (zone, port down, zone, port up). Why: MUTE and SOLO out.
fn press(strip: u8, port: u8) -> Vec<u8> {
    vec![0xB0, 0x0F, strip, 0xB0, 0x2F, 0x40 | port, 0xB0, 0x0F, strip, 0xB0, 0x2F, port]
}
/// Gives the bytes of a HUI fader touched or released. Why: a HUI host moves a fader only while it is touched.
pub fn touch(strip: u8, on: bool) -> Vec<u8> {
    vec![0xB0, 0x0F, strip, 0xB0, 0x2F, if on { 0x40 } else { 0x00 }]
}

/// Gives the bytes out for one console change (empty when the map has nothing for it). For a HUI fader, the caller
/// adds the touch (touch(z, true) first, touch(z, false) when it stops).
///
/// Why: layer.rs sends each console change with it.
pub fn encode(map: Map, bank: usize, channel: usize, control: Control, value: f64, previous: f64) -> Vec<u8> {
    let Some(offset) = channel.checked_sub(bank).filter(|offset| *offset < map.width()) else { return Vec::new() };
    match map {
        Map::Cc => vec![0xB0 | offset as u8, control.cc(), (control.to_unit(value) * 127.0).round() as u8],
        Map::Hui => {
            let strip = offset as u8;
            match control {
                Control::Level => {
                    let fourteen_bit = (control.to_unit(value) * 16383.0).round() as u16;
                    vec![0xB0, strip, (fourteen_bit >> 7) as u8, 0xB0, 0x20 + strip, (fourteen_bit & 0x7F) as u8]
                }
                Control::Pan => {
                    let steps = ((value - previous) * 32.0).round().clamp(-63.0, 63.0) as i8;
                    match steps {
                        0 => Vec::new(),
                        step_count if step_count > 0 => vec![0xB0, 0x40 + strip, 0x40 | step_count as u8],
                        step_count => vec![0xB0, 0x40 + strip, (-step_count) as u8],
                    }
                }
                Control::On => press(strip, 2),
                Control::Solo => press(strip, 3),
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
            let mut text = format!("MIDI ch 1-{} = CH {bank}-{last}\n", last - bank + 1);
            for control in CONTROLS {
                text.push_str(&format!("CC {:>2}  {}\n", control.cc(), control.name()));
            }
            text.trim_end().into()
        }
        Map::Hui => format!("HUI on MIDI ch 1, strips 1-8 = CH {bank}-{}\nFADER 14-bit + touch · V-POT = PAN\nMUTE = CH ON off · SOLO · ping answered", (bank + 7).min(CHANNELS)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_taper_is_the_faces() {
        assert_eq!(fader_position(15.0), 1.0);
        assert_eq!(fader_position(0.0), 0.6315, "unity is the −15 mark");
        assert_eq!(fader_position(-80.0), 0.0);
        assert!((fader_position(-5.0) - 0.517).abs() < 1e-9);
        for decibels in [-55.0, -40.0, -12.5, -3.0, 0.0, 7.5, 15.0] {
            assert_eq!(fader_decibels(fader_position(decibels)), decibels);
        }
        assert_eq!(fader_decibels(0.0), FADER_OFF);
    }

    #[test]
    fn cc_in_moves_the_channel_of_the_midi_channel() {
        let mut hui_state = Hui::default();
        let decoded = decode(Map::Cc, 1, &mut hui_state, &[0xB2, 7, 127]);
        assert_eq!(decoded.moves, vec![(3, Control::Level, FADER_MAXIMUM)]);
        let decoded = decode(Map::Cc, 9, &mut hui_state, &[0xB0, 10, 0]);
        assert_eq!(decoded.moves, vec![(9, Control::Pan, -1.0)]);
        let decoded = decode(Map::Cc, 1, &mut hui_state, &[0xB0, 21, 64]);
        assert_eq!(decoded.moves, vec![(1, Control::Solo, 1.0)]);
        let decoded = decode(Map::Cc, 1, &mut hui_state, &[0xB0, 18, 127]);
        assert_eq!(decoded.moves, vec![(1, Control::Auxiliary(3), AUXILIARY_MAXIMUM)]);
        assert_eq!(decode(Map::Cc, 41, &mut hui_state, &[0xB8, 7, 1]).moves.len(), 1, "CH 49: on the 128-channel console");
        assert!(decode(Map::Cc, 121, &mut hui_state, &[0xB8, 7, 1]).moves.is_empty(), "CH 128 + 1");
        assert_eq!(decode(Map::Cc, 33, &mut hui_state, &[0xBF, 7, 127]).moves, vec![(48, Control::Level, FADER_MAXIMUM)], "CH 48");
        assert_eq!(decode(Map::Cc, 113, &mut hui_state, &[0xBF, 7, 127]).moves, vec![(128, Control::Level, FADER_MAXIMUM)], "CH 128");
        assert_eq!(decode(Map::Cc, 9, &mut hui_state, &[0xBF, 7, 127]).moves, vec![(24, Control::Level, FADER_MAXIMUM)]);
        assert_eq!(decode(Map::Cc, 1, &mut hui_state, &[0xB0, 1, 1]).note, "not mapped");
    }

    #[test]
    fn cc_out_is_the_same_channel_and_value() {
        assert_eq!(encode(Map::Cc, 1, 3, Control::Level, FADER_MAXIMUM, -10.0), vec![0xB2, 7, 127]);
        assert_eq!(encode(Map::Cc, 1, 1, Control::On, 1.0, 0.0), vec![0xB0, 20, 127]);
        assert_eq!(encode(Map::Cc, 1, 17, Control::On, 1.0, 0.0), Vec::<u8>::new(), "CH 17 is past the 16 MIDI channels of bank 1");
        assert_eq!(encode(Map::Cc, 9, 24, Control::Pan, 0.0, 0.5), vec![0xBF, 10, 64]);
        // A value through CC and back comes to where it was (to the step).
        let mut hui_state = Hui::default();
        for control in CONTROLS {
            let value = control.from_unit(0.5);
            let bytes = encode(Map::Cc, 1, 2, control, value, 0.0);
            let back = decode(Map::Cc, 1, &mut hui_state, &bytes).moves[0].2;
            assert!((back - value).abs() < 0.6, "{control:?} {value} {back}");
        }
    }

    #[test]
    fn hui_fader_both_ways() {
        let mut hui_state = Hui::default();
        let bytes = encode(Map::Hui, 9, 11, Control::Level, -10.0, 0.0);
        assert_eq!(bytes[..2], [0xB0, 2]);
        assert!(decode(Map::Hui, 9, &mut hui_state, &bytes[..3]).moves.is_empty());
        let decoded = decode(Map::Hui, 9, &mut hui_state, &bytes[3..]);
        assert_eq!(decoded.moves, vec![(11, Control::Level, -10.0)]);
        assert_eq!(encode(Map::Hui, 9, 17, Control::Level, -10.0, 0.0), Vec::<u8>::new(), "strip 9");
    }

    #[test]
    fn hui_ping_pan_mute_solo() {
        let mut hui_state = Hui::default();
        assert_eq!(decode(Map::Hui, 1, &mut hui_state, &[0x90, 0, 0]).reply, vec![0x90, 0, 0x7F]);
        assert_eq!(decode(Map::Hui, 1, &mut hui_state, &[0xB0, 0x12, 0x46]).moves, vec![(3, Control::Pan, 0.0)]);
        assert_eq!(decode(Map::Hui, 1, &mut hui_state, &[0xB0, 0x12, 0x41]).moves, vec![(3, Control::Pan, -1.0)]);
        decode(Map::Hui, 1, &mut hui_state, &[0xB0, 0x0C, 4]);
        assert_eq!(decode(Map::Hui, 1, &mut hui_state, &[0xB0, 0x2C, 0x42]).moves, vec![(5, Control::On, 0.0)]);
        assert_eq!(decode(Map::Hui, 1, &mut hui_state, &[0xB0, 0x2C, 0x03]).moves, vec![(5, Control::Solo, 0.0)]);
        assert_eq!(encode(Map::Hui, 1, 2, Control::Pan, 0.5, 0.0), vec![0xB0, 0x41, 0x50]);
        assert_eq!(encode(Map::Hui, 1, 2, Control::Pan, 0.0, 0.5), vec![0xB0, 0x41, 0x10]);
        assert_eq!(encode(Map::Hui, 1, 2, Control::On, 0.0, 1.0), press(1, 2));
        assert_eq!(encode(Map::Hui, 1, 2, Control::Sensitivity, 3.0, 0.0), Vec::<u8>::new());
    }

    #[test]
    fn bodies_are_the_faders_api() {
        assert_eq!(Control::Auxiliary(2).body(4, -6.0), json!({"ch": 4, "aux": 2, "level_db": -6.0}));
        assert_eq!(Control::On.body(4, 1.0), json!({"ch": 4, "on": true}));
        let channel_state = json!({"level_db": -3.0, "pan": 0.25, "sens_db": 2.0, "on": true, "solo": false, "filt": true, "comp": false, "aux": [{"level_db": -60.0}, {"level_db": -6.0}, {}, {}]});
        assert_eq!(Control::Auxiliary(2).read(&channel_state), Some(-6.0));
        assert_eq!(Control::On.read(&channel_state), Some(1.0));
        assert_eq!(Control::Solo.read(&channel_state), Some(0.0));
    }
}
