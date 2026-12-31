// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The grammar of one MIDI (Musical Instrument Digital Interface) message, both ways (user, 2026-12-12: "the midi needs an analyzer as well...
//! https://github.com/LikeDotAudio/APK.plugin.protocol.MIDI check this out").
//!
//! Ported from APK.plugin.protocol.MIDI `SRC/src/wire.rs` (Anthony Kuzub, APK.audio, MIT), with its test vectors
//! (`vectors/midi_wire.json`, copied as they are, run in this crate's tests). The paths are that bridge's:
//!
//! ```text
//! Channel<c>/Note/<note>           velocity (0 = released)
//! Channel<c>/ControlChange/<cc>    value
//! Channel<c>/ProgramChange         program
//! Channel<c>/PitchBend             0..16383 (8192 = centre)
//! Channel<c>/Raw/<status & 0xF0>   data1 (anything else)
//! SysEx                            hexadecimal bytes, "F0 … F7"
//! ```
//!
//! Here the Tap's test sender speaks it (POST /api/midi {"send": {"topic": "Output/Dev0/Channel1/Note/60",
//! "payload": "100"}}) and the analyzer names what it heard with it. `Channel1` is wire channel 0. SysEx crosses
//! both ways, so a HUI / MCU surface's LCD text (`F0 00 00 66 05 00 …`) can be read and sent.
//!
//! Why a separate file: the grammar is one job with no I/O, checked against the bridge's vectors. Used by lib.rs (the
//! send by hand), layer.rs (split) and analyzer.rs (the path of each row).

/// The bridge's root. Why: the tests check the vector file as it is.
pub const DEVICE_ROOT: &str = "APK.audio/System/Protocols/midi/Device";

/// The leaf under `Dev<n>` that carries a SysEx message. Why: both directions name SysEx so.
pub const SYSEX: &str = "SysEx";

/// Gives the path and payload of one message read from a port. `None` for an empty message only.
///
/// Why: the analyzer names each message with it.
pub fn input_message(raw: &[u8]) -> Option<(String, String)> {
    let status = *raw.first()?;
    if status == 0xF0 {
        return Some((SYSEX.to_owned(), sysex_hexadecimal(raw)));
    }
    let channel = (status & 0x0F) as u16 + 1;
    let command = status & 0xF0;
    let data1 = raw.get(1).copied().unwrap_or(0) as u16;
    let data2 = raw.get(2).copied().unwrap_or(0) as u16;
    let (path, value) = match command {
        0x80 => (format!("Channel{channel}/Note/{data1}"), 0),
        0x90 => (format!("Channel{channel}/Note/{data1}"), data2),
        0xB0 => (format!("Channel{channel}/ControlChange/{data1}"), data2),
        0xC0 => (format!("Channel{channel}/ProgramChange"), data1),
        0xE0 => (format!("Channel{channel}/PitchBend"), (data2 << 7) | data1),
        _ => (format!("Channel{channel}/Raw/{command}"), data1),
    };
    Some((path, value.to_string()))
}

/// Gives (port index, raw bytes) for `…Output/Dev1/Channel1/Note/60` and a payload, or `None` for a topic that names
/// no message that this can send. The level after `Output` is the port (APK (APK.audio): "the level after Output, not the
/// first one starting "Dev"").
///
/// Why: the send by hand (POST /api/midi {"send"}) reads its topic with it.
pub fn output_message(topic: &str, payload: &str) -> Option<(usize, Vec<u8>)> {
    let parts: Vec<&str> = topic.split('/').collect();
    let device_level = parts.iter().position(|&part| part == "Output")? + 1;
    let port_index = parts.get(device_level)?.strip_prefix("Dev")?.parse::<usize>().ok()?;
    let payload = payload.trim();
    if parts.get(device_level + 1) == Some(&SYSEX) && parts.len() == device_level + 2 {
        return parse_sysex(payload).map(|bytes| (port_index, bytes));
    }
    if !(device_level + 2 < parts.len() && parts[device_level + 1].starts_with("Channel")) {
        return None;
    }
    let channel_display = parts[device_level + 1].trim_start_matches("Channel").parse::<u8>().ok()?;
    // Channel0 clamps to 1. A channel past 16 is refused: OR-ed into the status byte, it would change the command.
    if channel_display > 16 {
        return None;
    }
    let channel = channel_display.saturating_sub(1);
    let message_type = parts[device_level + 2];
    let data1 = parts.get(device_level + 3).and_then(|text| text.parse::<u8>().ok()).unwrap_or(0);
    let value = payload.parse::<u8>().unwrap_or(0);
    let raw = match message_type {
        "Note" if value > 0 => vec![0x90 | channel, data1, value],
        "Note" => vec![0x80 | channel, data1, 0],
        "ControlChange" => vec![0xB0 | channel, data1, value],
        "ProgramChange" => vec![0xC0 | channel, value, 0],
        "PitchBend" => {
            let pitch_bend_value = payload.parse::<u16>().unwrap_or(0);
            vec![0xE0 | channel, (pitch_bend_value & 0x7F) as u8, ((pitch_bend_value >> 7) & 0x7F) as u8]
        }
        _ => return None,
    };
    Some((port_index, raw))
}

/// Gives bytes as `F0 00 66 F7`: upper-case hexadecimal, one space between bytes. Why: the SysEx payload uses this form.
pub fn sysex_hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
}

/// Reads a SysEx payload as hexadecimal (spaces optional, any case). It must start with F0, end with F7 and carry only 7-bit
/// data between. Anything else is refused.
///
/// Why: a half-formed SysEx must not go to a port.
pub fn parse_sysex(text: &str) -> Option<Vec<u8>> {
    let digits: String = text.chars().filter(|character| !character.is_whitespace()).collect();
    // not ASCII (American Standard Code for Information Interchange): no hexadecimal, and a cut inside one of its characters would stop the thread (tools issue 41)
    if !digits.is_ascii() || digits.len() < 4 || !digits.len().is_multiple_of(2) {
        return None;
    }
    let bytes = (0..digits.len()).step_by(2).map(|offset| u8::from_str_radix(&digits[offset..offset + 2], 16).ok()).collect::<Option<Vec<u8>>>()?;
    let (first, last) = (*bytes.first()?, *bytes.last()?);
    let inner_ok = bytes[1..bytes.len() - 1].iter().all(|byte| *byte < 0x80);
    (first == 0xF0 && last == 0xF7 && inner_ok).then_some(bytes)
}

/// Splits a byte stream into whole messages: SysEx to its F7, a status with its data bytes (running status kept),
/// real-time bytes alone where they fall.
///
/// Why: a port takes one message at a time, and the analyzer writes one row for each message.
pub fn split(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut messages: Vec<Vec<u8>> = Vec::new();
    let mut current: Vec<u8> = Vec::new();
    let mut running = 0u8;
    let need = |status: u8| match status & 0xF0 {
        0xC0 | 0xD0 => 1,
        0xF0 => match status {
            0xF1 | 0xF3 => 1,
            0xF2 => 2,
            _ => 0,
        },
        _ => 2,
    };
    let mut in_sysex = false;
    for &byte in bytes {
        if byte >= 0xF8 {
            messages.push(vec![byte]);
            continue;
        }
        if in_sysex {
            current.push(byte);
            if byte == 0xF7 {
                messages.push(std::mem::take(&mut current));
                in_sysex = false;
            }
            continue;
        }
        if byte == 0xF0 {
            if !current.is_empty() {
                messages.push(std::mem::take(&mut current));
            }
            current.push(byte);
            in_sysex = true;
            continue;
        }
        if byte & 0x80 != 0 {
            if !current.is_empty() {
                messages.push(std::mem::take(&mut current));
            }
            running = if byte < 0xF0 { byte } else { 0 };
            current.push(byte);
        } else {
            if current.is_empty() {
                if running == 0 {
                    continue;
                }
                current.push(running);
            }
            current.push(byte);
        }
        if current[0] != 0xF0 && current.len() > need(current[0]) {
            messages.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() && (current[0] == 0xF0 || current.len() > need(current[0])) {
        messages.push(current);
    }
    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The bridge's test vectors, as they are.
    const VECTORS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/midi_wire.json"));

    /// Gives a JSON (JavaScript Object Notation) array of numbers as bytes.
    fn bytes(vectors: &Value) -> Vec<u8> {
        vectors.as_array().unwrap().iter().map(|number| number.as_u64().unwrap() as u8).collect()
    }

    #[test]
    fn the_vectors_name_the_root() {
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        assert_eq!(vectors["version"], 1);
        assert_eq!(vectors["root"], DEVICE_ROOT);
    }

    #[test]
    fn every_output_vector_holds() {
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        for case in vectors["output"].as_array().unwrap() {
            let topic = format!("{DEVICE_ROOT}/{}", case["topic"].as_str().unwrap());
            let got = output_message(&topic, case["payload"].as_str().unwrap());
            if case["refused"].as_bool() == Some(true) {
                assert_eq!(got, None, "{case}");
            } else {
                assert_eq!(got, Some((case["port"].as_u64().unwrap() as usize, bytes(&case["bytes"]))), "{case}");
            }
        }
    }

    #[test]
    fn every_input_vector_holds() {
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        for case in vectors["input"].as_array().unwrap() {
            let got = input_message(&bytes(&case["bytes"])).unwrap();
            assert_eq!(got.0, case["path"].as_str().unwrap(), "{case}");
            assert_eq!(got.1, case["payload"].as_str().unwrap(), "{case}");
        }
    }

    #[test]
    fn sysex_round_trips() {
        let lcd = [0xF0, 0x00, 0x00, 0x66, 0x05, 0x00, 0x12, 0x00, 0x48, 0x49, 0xF7];
        let (path, payload) = input_message(&lcd).unwrap();
        assert_eq!(path, SYSEX);
        assert_eq!(output_message(&format!("Output/Dev3/{path}"), &payload), Some((3, lcd.to_vec())));
    }

    /// Why: a cut inside a character that is not ASCII stopped the request's thread (tools issue 41).
    #[test]
    fn a_sysex_text_that_is_not_ascii_is_refused() {
        assert_eq!(parse_sysex("F0 é7 F7"), None);
        assert_eq!(parse_sysex("F0 ௫ 00 F7"), None);
        assert_eq!(parse_sysex("éé"), None);
        assert_eq!(parse_sysex("f0 01 f7"), Some(vec![0xF0, 0x01, 0xF7]));
    }

    #[test]
    fn an_input_topic_is_not_an_output() {
        assert_eq!(output_message(&format!("{DEVICE_ROOT}/Input/Dev1/Channel1/Note/60"), "1"), None);
    }

    #[test]
    fn a_stream_splits_into_messages() {
        let stream = [0xB0, 0x0F, 0x02, 0xB0, 0x2F, 0x42, 0xF8, 0xF0, 0x00, 0x66, 0xF7, 0x90, 0x3C, 0x40, 0x3E, 0x40];
        let messages = split(&stream);
        assert_eq!(messages, vec![vec![0xB0, 0x0F, 0x02], vec![0xB0, 0x2F, 0x42], vec![0xF8], vec![0xF0, 0x00, 0x66, 0xF7], vec![0x90, 0x3C, 0x40], vec![0x90, 0x3E, 0x40]]);
        assert_eq!(split(&[0xC0, 0x05, 0xE0, 0x00, 0x40]), vec![vec![0xC0, 0x05], vec![0xE0, 0x00, 0x40]]);
    }
}
