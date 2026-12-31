// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! UMP (Universal MIDI (Musical Instrument Digital Interface) Packet), after M2-104-UM version 1.1.1: System Exclusive
//! messages as packets and back, the endpoint's answers to the stream messages (with the choice of the MIDI 1.0 or the
//! MIDI 2.0 Protocol), and the MIDI 2.0 control change with its 32-bit value. Words in, words out; no input or output here.

use std::collections::HashMap;

/// The longest System Exclusive message that is gathered (without F0 and F7).
const LONGEST: usize = 1 << 16;

/// The words of a packet whose first word this is, from its message type.
pub fn words_of(first: u32) -> usize {
    match first >> 28 {
        0x0..=0x2 | 0x6 | 0x7 => 1,
        0x3 | 0x4 | 0x8..=0xa => 2,
        0xb | 0xc => 3,
        _ => 4,
    }
}

/// One System Exclusive message (F0 … F7) as packets of message type 3 in `group`, six bytes of it in each.
pub fn system_exclusive(group: u8, message: &[u8]) -> Vec<[u32; 2]> {
    let data = message.strip_prefix(&[0xf0]).unwrap_or(message);
    let data = data.strip_suffix(&[0xf7]).unwrap_or(data);
    let pieces: Vec<&[u8]> = if data.is_empty() { vec![&[]] } else { data.chunks(6).collect() };
    let last = pieces.len() - 1;
    pieces
        .iter()
        .enumerate()
        .map(|(place, piece)| {
            // complete, start, continue, end
            let status: u32 = match (place == 0, place == last) {
                (true, true) => 0,
                (true, false) => 1,
                (false, false) => 2,
                (false, true) => 3,
            };
            let mut bytes = [0u8; 6];
            bytes[..piece.len()].copy_from_slice(piece);
            let first = 0x3000_0000 | u32::from(group & 15) << 24 | status << 20 | (piece.len() as u32) << 16 | u32::from(bytes[0]) << 8 | u32::from(bytes[1]);
            [first, u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]])]
        })
        .collect()
}

/// Puts the System Exclusive messages of each group together again.
#[derive(Debug, Default)]
pub struct Gatherer {
    partial: HashMap<u8, Vec<u8>>,
}

impl Gatherer {
    /// Takes one packet. Gives the group and the message (F0 … F7) when this packet completes one.
    pub fn take(&mut self, words: &[u32]) -> Option<(u8, Vec<u8>)> {
        let first = *words.first()?;
        let kind = first >> 28;
        let group = ((first >> 24) & 15) as u8;
        if kind != 0x3 {
            // any other message of the group ends an unfinished one, except the groupless ones and system real time
            let groupless = kind == 0x0 || kind == 0xf;
            let real_time = kind == 0x1 && (first >> 16) & 0xff >= 0xf8;
            if !groupless && !real_time {
                self.partial.remove(&group);
            }
            return None;
        }
        let second = *words.get(1)?;
        let (status, count) = ((first >> 20) & 15, ((first >> 16) & 15) as usize);
        if status > 3 || count > 6 {
            self.partial.remove(&group);
            return None;
        }
        let [_, _, third, fourth] = first.to_be_bytes();
        let [fifth, sixth, seventh, eighth] = second.to_be_bytes();
        let bytes = [third, fourth, fifth, sixth, seventh, eighth];
        if status <= 1 {
            self.partial.insert(group, vec![0xf0]);
        }
        // a continue or an end with no start is dropped
        let gathered = self.partial.get_mut(&group)?;
        gathered.extend(bytes[..count].iter().map(|byte| byte & 127));
        if gathered.len() > LONGEST {
            self.partial.remove(&group);
            return None;
        }
        if status == 1 || status == 2 {
            return None;
        }
        let mut message = self.partial.remove(&group)?;
        message.push(0xf7);
        Some((group, message))
    }
}

/// What the endpoint says of itself.
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub name: String,
    pub product_instance: String,
    /// the manufacturer's System Exclusive identifier, as three bytes
    pub manufacturer: [u8; 3],
    pub revision: [u8; 4],
    pub block_name: String,
    /// the protocol in use: MIDI_1_0 until a peer asks for the other
    pub protocol: u8,
}

/// The MIDI 1.0 Protocol, as a stream configuration names it.
pub const MIDI_1_0: u8 = 1;
/// The MIDI 2.0 Protocol: channel voice messages of message type 4, a control change with 32 bits.
pub const MIDI_2_0: u8 = 2;

/// The first word of a stream message (message type F) with its form and status.
fn stream(form: u32, status: u32, low: u32) -> u32 {
    0xf000_0000 | form << 26 | status << 16 | (low & 0xffff)
}

/// A text as stream messages. `lead` is what stands before the text in the first word's low half (the function block
/// number), if anything: the text then has one byte less room.
fn text_packets(status: u32, lead: Option<u8>, text: &str, longest: usize) -> Vec<[u32; 4]> {
    let room = if lead.is_some() { 13 } else { 14 };
    let mut end = text.len().min(longest);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let pieces: Vec<&[u8]> = text.as_bytes()[..end].chunks(room).collect();
    let last = pieces.len().saturating_sub(1);
    pieces
        .iter()
        .enumerate()
        .map(|(place, piece)| {
            let form = match (place == 0, place == last) {
                (true, true) => 0,
                (true, false) => 1,
                (false, false) => 2,
                (false, true) => 3,
            };
            let mut bytes: Vec<u8> = lead.into_iter().collect();
            bytes.extend_from_slice(piece);
            bytes.resize(14, 0);
            let word = |from: usize| u32::from_be_bytes([bytes[from], bytes[from + 1], bytes[from + 2], bytes[from + 3]]);
            [stream(form, status, u32::from(bytes[0]) << 8 | u32::from(bytes[1])), word(2), word(6), word(10)]
        })
        .collect()
}

/// Endpoint Information Notification: version 1.1, one static function block, the MIDI 1.0 and the MIDI 2.0 Protocol,
/// no timestamps.
fn endpoint_information() -> [u32; 4] {
    [stream(0, 0x01, 0x0101), 0x8000_0000 | 1 << 24 | 1 << 9 | 1 << 8, 0, 0]
}

fn device_identity(endpoint: &Endpoint) -> [u32; 4] {
    let [first, second, third] = endpoint.manufacturer;
    // family and model of the endpoint itself: none
    [stream(0, 0x02, 0), u32::from_be_bytes([0, first, second, third]), 0, u32::from_be_bytes(endpoint.revision)]
}

/// Stream Configuration Notification: the protocol in use, no timestamps. It is also the answer to a request: for
/// one of the two protocols it says the new one, for anything else the one that stays.
fn configuration(protocol: u8) -> [u32; 4] {
    [stream(0, 0x06, u32::from(protocol) << 8), 0, 0, 0]
}

/// The one function block: active, number 0, sender and receiver, not MIDI 1.0, both directions; group 1 of the
/// endpoint only, MIDI-CI message version 2, no System Exclusive 8.
fn block_information() -> [u32; 4] {
    [stream(0, 0x11, 0x8000 | 0b11 << 4 | 0b11), 1 << 16 | 0x02 << 8, 0, 0]
}

/// The endpoint's answers to one packet; empty for anything that is not a question to it. A Stream Configuration
/// Request for the MIDI 1.0 or the MIDI 2.0 Protocol changes `endpoint.protocol`; timestamps are never taken.
pub fn answers(words: &[u32], endpoint: &mut Endpoint) -> Vec<[u32; 4]> {
    let mut out = Vec::new();
    let (Some(&first), Some(&second)) = (words.first(), words.get(1)) else { return out };
    if first >> 28 != 0xf {
        return out;
    }
    match (first >> 16) & 0x3ff {
        0x00 => {
            let asked = |bit: u32| second & (1 << bit) != 0;
            if asked(0) {
                out.push(endpoint_information());
            }
            if asked(1) {
                out.push(device_identity(endpoint));
            }
            if asked(2) {
                out.extend(text_packets(0x03, None, &endpoint.name, 98));
            }
            if asked(3) {
                out.extend(text_packets(0x04, None, &endpoint.product_instance, 42));
            }
            if asked(4) {
                out.push(configuration(endpoint.protocol));
            }
        }
        0x05 => {
            let wanted = ((first >> 8) & 0xff) as u8;
            if wanted == MIDI_1_0 || wanted == MIDI_2_0 {
                endpoint.protocol = wanted;
            }
            out.push(configuration(endpoint.protocol));
        }
        0x10 => {
            let (block, filter) = ((first >> 8) & 0xff, first & 0xff);
            if block == 0 || block == 0xff {
                if filter & 1 != 0 {
                    out.push(block_information());
                }
                if filter & 2 != 0 {
                    out.extend(text_packets(0x12, Some(0), &endpoint.block_name, 98));
                }
            }
        }
        _ => {}
    }
    out
}

/// A value of `source_bits` bits in `destination_bits` bits (at most 32), by the method that keeps the centre (M2-104-UM,
/// appendix D.1.3): zero, the centre and the maximum stay zero, centre and maximum.
pub fn scale_up(value: u32, source_bits: u32, destination_bits: u32) -> u32 {
    let shift = destination_bits - source_bits;
    let shifted = value << shift;
    if value <= 1 << (source_bits - 1) {
        return shifted;
    }
    // the bits below the highest one, repeated downwards
    let repeat_bits = source_bits - 1;
    let low = value & ((1 << repeat_bits) - 1);
    let mut repeat = if shift > repeat_bits { low << (shift - repeat_bits) } else { low >> (repeat_bits - shift) };
    let mut out = shifted;
    while repeat != 0 {
        out |= repeat;
        repeat >>= repeat_bits;
    }
    out
}

/// A 32-bit value as 0 … 1. Why: the console's controls are scaled from it.
pub fn unit_of(value: u32) -> f64 {
    f64::from(value) / f64::from(u32::MAX)
}

/// 0 … 1 as a 32-bit value.
pub fn value_of_unit(unit: f64) -> u32 {
    (unit.clamp(0.0, 1.0) * f64::from(u32::MAX)).round() as u32
}

/// A MIDI 2.0 Control Change (message type 4): group, channel, controller number and 32-bit value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlChange {
    pub group: u8,
    pub channel: u8,
    pub controller: u8,
    pub value: u32,
}

impl ControlChange {
    pub fn words(self) -> [u32; 2] {
        [0x40b0_0000 | u32::from(self.group & 15) << 24 | u32::from(self.channel & 15) << 16 | u32::from(self.controller & 127) << 8, self.value]
    }

    pub fn of(words: &[u32]) -> Option<ControlChange> {
        let (&first, &value) = (words.first()?, words.get(1)?);
        (first & 0xf0f0_0000 == 0x40b0_0000).then_some(ControlChange { group: ((first >> 24) & 15) as u8, channel: ((first >> 16) & 15) as u8, controller: ((first >> 8) & 127) as u8, value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_exclusive_message_goes_both_ways() {
        for length in [0, 1, 6, 7, 12, 13, 600] {
            let mut message = vec![0xf0];
            message.extend((0..length).map(|place| (place % 128) as u8));
            message.push(0xf7);
            let packets = system_exclusive(3, &message);
            assert_eq!(packets.len(), (length.max(1) as usize).div_ceil(6));
            let mut gatherer = Gatherer::default();
            let done: Vec<(u8, Vec<u8>)> = packets.iter().filter_map(|packet| gatherer.take(packet)).collect();
            assert_eq!(done, [(3, message)]);
        }
        // one packet: complete, two bytes, group 0
        assert_eq!(system_exclusive(0, &[0xf0, 0x7e, 0x7f, 0xf7]), [[0x3002_7e7f, 0]]);
    }

    #[test]
    fn another_message_of_the_group_ends_an_unfinished_one() {
        let packets = system_exclusive(0, &[0xf0, 1, 2, 3, 4, 5, 6, 7, 0xf7]);
        for (between, survives) in [(0x2090_3c40, false), (0x2190_3c40, true), (0x10f8_0000, true), (0x0000_0000, true)] {
            let mut gatherer = Gatherer::default();
            assert!(gatherer.take(&packets[0]).is_none());
            assert!(gatherer.take(&[between]).is_none());
            assert_eq!(gatherer.take(&packets[1]).is_some(), survives, "{between:08x}");
        }
    }

    fn endpoint() -> Endpoint {
        Endpoint { name: "WBS2 a name that needs two packets".into(), product_instance: "tap".into(), manufacturer: [0x7d, 0, 0], revision: [1, 2, 3, 4], block_name: "Modules".into(), protocol: MIDI_1_0 }
    }

    #[test]
    fn endpoint_discovery_is_answered_as_asked() {
        let replies = answers(&[0xf000_0101, 0x1f, 0, 0], &mut endpoint());
        let statuses: Vec<u32> = replies.iter().map(|packet| (packet[0] >> 16) & 0x3ff).collect();
        assert_eq!(statuses, [1, 2, 3, 3, 3, 4, 6]);
        // one static function block; both protocols can be chosen
        assert_eq!(replies[0][1], 0x8100_0300);
        assert_eq!(replies[1][1..], [0x007d_0000, 0, 0x0102_0304]);
        // the name's forms: start, continue, end
        assert_eq!([replies[2][0] >> 26 & 3, replies[3][0] >> 26 & 3, replies[4][0] >> 26 & 3], [1, 2, 3]);
        assert_eq!(answers(&[0xf000_0101, 0x01, 0, 0], &mut endpoint()).len(), 1);
        assert!(answers(&[0x2090_3c40, 0], &mut endpoint()).is_empty());
    }

    #[test]
    fn the_function_block_and_the_protocol_are_answered() {
        let replies = answers(&[0xf010_ff03, 0, 0, 0], &mut endpoint());
        assert_eq!(replies[0], [0xf011_8033, 0x0001_0200, 0, 0]);
        assert_eq!(replies[1][0], 0xf012_004d);
    }

    #[test]
    fn the_protocol_is_the_one_that_a_peer_asks_for() {
        let mut endpoint = endpoint();
        // the configuration as it starts: the MIDI 1.0 Protocol
        assert_eq!(answers(&[0xf000_0101, 0x10, 0, 0], &mut endpoint), [[0xf006_0100, 0, 0, 0]]);
        // a request for the MIDI 2.0 Protocol: it is taken, and said
        assert_eq!(answers(&[0xf005_0200, 0, 0, 0], &mut endpoint), [[0xf006_0200, 0, 0, 0]]);
        assert_eq!(endpoint.protocol, MIDI_2_0);
        // with timestamps asked for: the protocol is taken, the timestamps are not
        assert_eq!(answers(&[0xf005_0203, 0, 0, 0], &mut endpoint), [[0xf006_0200, 0, 0, 0]]);
        // a protocol that does not exist: the one in use stays, and is said
        assert_eq!(answers(&[0xf005_0700, 0, 0, 0], &mut endpoint), [[0xf006_0200, 0, 0, 0]]);
        assert_eq!(answers(&[0xf005_0100, 0, 0, 0], &mut endpoint), [[0xf006_0100, 0, 0, 0]]);
        assert_eq!(endpoint.protocol, MIDI_1_0);
    }

    #[test]
    fn thirty_two_bits_and_the_unit_go_both_ways() {
        assert_eq!((unit_of(0), unit_of(u32::MAX), unit_of(0x8000_0000) > 0.5), (0.0, 1.0, true));
        assert_eq!((value_of_unit(0.0), value_of_unit(1.0), value_of_unit(7.0), value_of_unit(-1.0)), (0, u32::MAX, u32::MAX, 0));
        assert!([0u32, 1, 0x1234_5678, 0x8000_0000, u32::MAX - 1].iter().all(|value| value_of_unit(unit_of(*value)) == *value));
    }

    #[test]
    fn values_scale_up_around_the_centre() {
        assert_eq!(scale_up(0, 7, 32), 0);
        assert_eq!(scale_up(10, 7, 16), 0x1400);
        assert_eq!(scale_up(64, 7, 32), 0x8000_0000);
        assert_eq!(scale_up(127, 7, 32), u32::MAX);
        assert_eq!(scale_up(16383, 14, 32), u32::MAX);
        assert!((0..127).all(|value| scale_up(value, 7, 32) < scale_up(value + 1, 7, 32) && scale_up(value, 7, 32) >> 25 == value));
    }

    #[test]
    fn a_control_change_carries_thirty_two_bits() {
        let change = ControlChange { group: 2, channel: 5, controller: 7, value: 0x1234_5678 };
        assert_eq!(change.words(), [0x42b5_0700, 0x1234_5678]);
        assert_eq!(ControlChange::of(&change.words()), Some(change));
        assert_eq!(ControlChange::of(&[0x2090_3c40, 0]), None);
    }
}
