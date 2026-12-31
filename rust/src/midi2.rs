// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MIDI (Musical Instrument Digital Interface) 2.0, the capability inquiry part (MIDI-CI, version 2 of its messages):
//! discovery, profiles and property exchange, as universal System Exclusive messages `F0 7E 7F 0D …`. Bytes in, values
//! out; no input or output here. These messages travel over any MIDI 1.0 port.

/// Every device (the broadcast MUID (MIDI Unique Identifier)).
pub const EVERYONE: u32 = 0x0fff_ffff;
/// The device identifier of a message to or from the whole function block.
pub const WHOLE: u8 = 0x7f;
/// The largest System Exclusive message that a device here takes.
pub const LARGEST: u32 = 4096;
/// The most property data in one chunk. With the header and the fields around them a message stays within the 512 bytes
/// that a device which starts property exchange must take (M2-101-UM, 5.5.3), whatever larger size it declares.
const CHUNK: usize = 400;

/// The message kinds (sub identifier 2).
pub mod kind {
    pub const DISCOVERY: u8 = 0x70;
    pub const DISCOVERY_REPLY: u8 = 0x71;
    pub const INVALIDATE: u8 = 0x7e;
    pub const ENDPOINT_INQUIRY: u8 = 0x72;
    pub const ENDPOINT_REPLY: u8 = 0x73;
    /// Acknowledge.
    pub const ACKNOWLEDGE: u8 = 0x7d;
    /// Negative acknowledge.
    pub const NEGATIVE_ACKNOWLEDGE: u8 = 0x7f;
    pub const PROFILE_INQUIRY: u8 = 0x20;
    pub const PROFILE_REPLY: u8 = 0x21;
    pub const PROFILE_ON: u8 = 0x22;
    pub const PROFILE_OFF: u8 = 0x23;
    pub const PROFILE_ENABLED: u8 = 0x24;
    pub const PROFILE_DISABLED: u8 = 0x25;
    pub const PROPERTY_CAPABILITIES: u8 = 0x30;
    pub const PROPERTY_CAPABILITIES_REPLY: u8 = 0x31;
    pub const GET: u8 = 0x34;
    pub const GET_REPLY: u8 = 0x35;
    pub const SET: u8 = 0x36;
    pub const SET_REPLY: u8 = 0x37;
    pub const SUBSCRIPTION: u8 = 0x38;
    pub const SUBSCRIPTION_REPLY: u8 = 0x39;
}

/// The words for a message kind. Why: the analyzer.
pub fn name_of(kind_byte: u8) -> &'static str {
    match kind_byte {
        kind::DISCOVERY => "Discovery",
        kind::DISCOVERY_REPLY => "Reply to Discovery",
        kind::INVALIDATE => "Invalidate MUID",
        kind::ENDPOINT_INQUIRY => "Endpoint Inquiry",
        kind::ENDPOINT_REPLY => "Reply to Endpoint Inquiry",
        kind::ACKNOWLEDGE => "ACK (acknowledge)",
        kind::NEGATIVE_ACKNOWLEDGE => "NAK (negative acknowledge)",
        kind::PROFILE_INQUIRY => "Profile Inquiry",
        kind::PROFILE_REPLY => "Reply to Profile Inquiry",
        kind::PROFILE_ON => "Set Profile On",
        kind::PROFILE_OFF => "Set Profile Off",
        kind::PROFILE_ENABLED => "Profile Enabled Report",
        kind::PROFILE_DISABLED => "Profile Disabled Report",
        kind::PROPERTY_CAPABILITIES => "Property Exchange Capabilities",
        kind::PROPERTY_CAPABILITIES_REPLY => "Reply to Capabilities",
        kind::GET => "Get Property",
        kind::GET_REPLY => "Reply to Get",
        kind::SET => "Set Property",
        kind::SET_REPLY => "Reply to Set",
        kind::SUBSCRIPTION => "Subscription",
        kind::SUBSCRIPTION_REPLY => "Reply to Subscription",
        _ => "other",
    }
}

/// One capability inquiry message.
#[derive(Debug, Clone, PartialEq)]
pub struct Envelope {
    pub kind: u8,
    pub source: u32,
    pub destination: u32,
    pub data: Vec<u8>,
}

/// A number as `count` bytes of 7 bits, the low byte first.
pub fn split(value: u32, count: usize) -> Vec<u8> {
    (0..count).map(|place| ((value >> (7 * place)) & 127) as u8).collect()
}

/// The number that bytes of 7 bits say.
pub fn join(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |value, byte| (value << 7) | (*byte & 127) as u32)
}

pub fn encode(envelope: &Envelope) -> Vec<u8> {
    let mut bytes = vec![0xf0, 0x7e, 0x7f, 0x0d, envelope.kind, 0x02];
    bytes.extend(split(envelope.source, 4));
    bytes.extend(split(envelope.destination, 4));
    bytes.extend(&envelope.data);
    bytes.push(0xf7);
    bytes
}

pub fn decode(bytes: &[u8]) -> Option<Envelope> {
    if bytes.len() < 15 || bytes[..2] != [0xf0, 0x7e] || !matches!(bytes[2], 0..=0x0f | 0x7e | WHOLE) || bytes[3] != 0x0d || bytes.last() != Some(&0xf7) {
        return None;
    }
    Some(Envelope { kind: bytes[4], source: join(&bytes[6..10]), destination: join(&bytes[10..14]), data: bytes[14..bytes.len() - 1].to_vec() })
}

/// Who a device says it is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Identity {
    pub manufacturer: u32,
    /// Here: the bucket's identifier.
    pub family: u32,
    /// Here: the module's identifier.
    pub model: u32,
    /// Here: the signature of the module's parameters.
    pub revision: u32,
}

/// The data of Discovery and of its reply: identity, categories (profiles 0x04, property exchange 0x08), largest message.
pub fn identity_data(identity: Identity, reply: bool) -> Vec<u8> {
    let mut data = split(identity.manufacturer, 3);
    data.extend(split(identity.family, 2));
    data.extend(split(identity.model, 2));
    data.extend(split(identity.revision, 4));
    data.push(0x0c);
    data.extend(split(LARGEST, 4));
    data.push(0);
    if reply {
        // function block: none
        data.push(0x7f);
    }
    data
}

pub fn identity_of(data: &[u8]) -> Option<Identity> {
    (data.len() >= 16).then(|| Identity { manufacturer: join(&data[0..3]), family: join(&data[3..5]), model: join(&data[5..7]), revision: join(&data[7..11]) })
}

/// JSON (JavaScript Object Notation) in 7 bits: every other character escaped.
pub fn plain(json: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(json.len());
    for character in json.chars() {
        if character.is_ascii() {
            out.push(character as u8);
        } else {
            let mut units = [0u16; 2];
            for unit in character.encode_utf16(&mut units) {
                out.extend(format!("\\u{unit:04x}").bytes());
            }
        }
    }
    out
}

/// Why a message is not acknowledged (the status code of a NAK).
pub mod status {
    pub const NOT_SUPPORTED: u8 = 0x01;
    pub const VERSION_NOT_SUPPORTED: u8 = 0x02;
    pub const PROFILE_NOT_SUPPORTED: u8 = 0x04;
    pub const CHUNKS_OUT_OF_SEQUENCE: u8 = 0x21;
    pub const MALFORMED: u8 = 0x41;
}

/// The data of a NAK (negative acknowledge): the kind refused, the status, and no status data, details or text.
pub fn refusal_data(refused: u8, status_code: u8) -> Vec<u8> {
    let mut data = vec![refused, status_code];
    data.extend([0; 1 + 5 + 2]);
    data
}

/// Mcoded7: each group of up to seven bytes goes as their high bits in one byte, then their low seven bits.
pub fn to_mcoded7(bytes: &[u8]) -> Vec<u8> {
    bytes
        .chunks(7)
        .flat_map(|group| {
            let high = group.iter().enumerate().fold(0, |high, (place, byte)| high | ((byte >> 7) << (6 - place)));
            std::iter::once(high).chain(group.iter().map(|byte| byte & 127))
        })
        .collect()
}

pub fn from_mcoded7(bytes: &[u8]) -> Vec<u8> {
    bytes.chunks(8).flat_map(|group| group[1..].iter().enumerate().map(|(place, byte)| byte | (((group[0] >> (6 - place)) & 1) << 7))).collect()
}

/// One chunk of a property exchange message.
#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub request: u8,
    pub header: Vec<u8>,
    pub chunks: u32,
    pub chunk: u32,
    pub data: Vec<u8>,
}

/// The chunks of one property message, each as envelope data. The header goes in the first.
pub fn property_data(request: u8, header: &str, body: &[u8]) -> Vec<Vec<u8>> {
    let pieces: Vec<&[u8]> = if body.is_empty() { vec![&[]] } else { body.chunks(CHUNK).collect() };
    pieces
        .iter()
        .enumerate()
        .map(|(place, piece)| {
            let header = if place == 0 { plain(header) } else { Vec::new() };
            let mut data = vec![request & 127];
            data.extend(split(header.len() as u32, 2));
            data.extend(header);
            data.extend(split(pieces.len() as u32, 2));
            data.extend(split(place as u32 + 1, 2));
            data.extend(split(piece.len() as u32, 2));
            data.extend(*piece);
            data
        })
        .collect()
}

pub fn property_of(data: &[u8]) -> Option<Property> {
    let request = *data.first()?;
    let header_length = join(data.get(1..3)?) as usize;
    let header = data.get(3..3 + header_length)?.to_vec();
    let rest = data.get(3 + header_length..)?;
    let length = join(rest.get(4..6)?) as usize;
    Some(Property { request, header, chunks: join(rest.get(0..2)?), chunk: join(rest.get(2..4)?), data: rest.get(6..6 + length)?.to_vec() })
}

/// One line of text for any message. Why: the analyzer.
pub fn describe(bytes: &[u8]) -> String {
    let Some(envelope) = decode(bytes) else {
        let hexadecimal: Vec<String> = bytes.iter().take(32).map(|byte| format!("{byte:02X}")).collect();
        return format!("not capability inquiry: {}{}", hexadecimal.join(" "), if bytes.len() > 32 { " …" } else { "" });
    };
    let mut line = format!("{} {:07X} → {}", name_of(envelope.kind), envelope.source, if envelope.destination == EVERYONE { "all".into() } else { format!("{:07X}", envelope.destination) });
    match envelope.kind {
        kind::DISCOVERY | kind::DISCOVERY_REPLY => {
            if let Some(identity) = identity_of(&envelope.data) {
                line += &format!(" · manufacturer {:X} bucket {} module {} revision {:07X}", identity.manufacturer, identity.family, identity.model, identity.revision);
            }
        }
        kind::GET | kind::GET_REPLY | kind::SET | kind::SET_REPLY | kind::SUBSCRIPTION | kind::SUBSCRIPTION_REPLY => {
            if let Some(property) = property_of(&envelope.data) {
                line += &format!(" · #{} {}/{} {} {}", property.request, property.chunk, property.chunks, String::from_utf8_lossy(&property.header), String::from_utf8_lossy(&property.data).chars().take(160).collect::<String>());
            }
        }
        _ => {}
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_go_both_ways() {
        let identity = Identity { manufacturer: 0x7d, family: 3, model: 200, revision: 0x00ab_cdef };
        let sent = Envelope { kind: kind::DISCOVERY, source: 0x123_4567, destination: EVERYONE, data: identity_data(identity, false) };
        let bytes = encode(&sent);
        assert!(bytes[1..bytes.len() - 1].iter().all(|byte| *byte < 128));
        assert_eq!(decode(&bytes).unwrap(), sent);
        assert_eq!(identity_of(&sent.data).unwrap(), identity);
    }

    #[test]
    fn mcoded7_goes_both_ways() {
        assert_eq!(to_mcoded7(&[0x80, 0x01, 0xff]), [0x50, 0x00, 0x01, 0x7f]);
        let bytes: Vec<u8> = (0..=255).collect();
        for length in [0, 1, 6, 7, 8, 256] {
            let coded = to_mcoded7(&bytes[..length]);
            assert!(coded.iter().all(|byte| *byte < 128));
            assert_eq!(from_mcoded7(&coded), bytes[..length]);
        }
    }

    #[test]
    fn long_property_data_is_chunked_and_plain() {
        let body = plain(&format!("\"{}·\"", "x".repeat(1200)));
        let chunks: Vec<Property> = property_data(1, "{\"resource\":\"State\"}", &body).iter().map(|data| property_of(data).unwrap()).collect();
        assert_eq!(chunks.len(), 4);
        assert_eq!(chunks.iter().flat_map(|chunk| chunk.data.clone()).collect::<Vec<_>>(), body);
        assert!(body.iter().all(u8::is_ascii));
    }
}
