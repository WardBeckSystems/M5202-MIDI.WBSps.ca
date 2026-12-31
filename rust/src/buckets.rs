// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Bucket MIDI (Musical Instrument Digital Interface): each bucket of the console is a MIDI device, each module of the
//! bucket one MIDI channel of it. A Tap always sends the status of its modules and always awaits the status of the
//! identical modules of other Taps.
//!
//! Why: the user (2026-12-23): "each channel and each bucket is a midi device that transmits its status and receives
//! the status of the identical channels. Each module is a channel in the device … they all have a unique identifier and bucket ID".
//!
//! - Device: one per bucket and per 16 modules ("CONSOLE 1", "CONSOLE 2" …), of the client "WBS <unique identifier>".
//! - Channel: one module, such as faders/3. A parameter is one NRPN (Non-Registered Parameter Number): controllers
//!   99 and 98 the number, 6 and 38 the value in 14 bits. The number is the parameter's place in the module's sorted list.
//! - Identity, one SysEx (System Exclusive) message per channel: unique identifier, bucket, device, channel, module and
//!   a signature of the module's parameters. A peer's channel is taken only when module and signature are identical.
//! - Text is SysEx too. Actions are not status: they are not sent.
//! - No start-up swap and no loop: a peer's first report of a value is only remembered; a later change of it is
//!   applied, unless this Tap holds it already or sent it in the last moments.
//!
//! This file is the logic, with no input or output; buckets_alsa.rs owns the ports.

use crate::midi2_node::MANUFACTURER_IDENTIFIER;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};
use wbs_plugin::params::{Kind, Parameter};

/// How long a value that was sent counts as this Tap's own when it comes back.
const OWN_ECHO: Duration = Duration::from_secs(3);
/// The largest 14-bit value.
const TOP: f64 = 16_383.0;
/// The longest text that goes in one message, in bytes.
const TEXT: usize = 100;
/// The start of each SysEx (System Exclusive) message here: F0, our manufacturer identifier (one byte, or all three
/// when it starts with 00), "WB".
fn head() -> Vec<u8> {
    let length = if MANUFACTURER_IDENTIFIER[0] == 0 { 3 } else { 1 };
    [&[0xf0], &MANUFACTURER_IDENTIFIER[..length], &b"WB"[..]].concat()
}
const IDENTITY: u8 = 1;
const WORDS: u8 = 2;

/// One message on one device.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Controller { channel: u8, controller: u8, value: u8 },
    SystemExclusive(Vec<u8>),
}

/// The bucket of a module's plugin. None: the plugin is not mirrored (the process racks must never follow another Tap).
pub fn bucket_of(plugin: &str) -> Option<&'static str> {
    Some(match plugin {
        "racks" => return None,
        "faders" | "pods" => "CONSOLE",
        "dist" => "OUTPUTS",
        "stage" => "PLACEMENT",
        "conditioning" => "PROCESSING",
        "premix" | "a566" | "matrix" => "MIXERS",
        "cld" => "EFFECTS",
        "headphones" | "cinema" => "MONITORING",
        "coms" => "INTERCOM",
        "ltc" | "timer" => "TIMING",
        "sprockets" => "CAPTURE",
        "paging" | "carts" | "loops" => "PLAYOUT",
        "anc" | "ndi" | "webrtc" => "MOIP",
        "vmix" | "vrouter" | "mv" | "ccu" | "ptz" | "gfx" | "lighting" | "c303" | "captions" => "MXL",
        name if name.starts_with("x-") => "MXL",
        "tsig" => "TONES",
        "signal-presence" | "vmeasure" => "ANALYZERS",
        "touchpanel" => "LOGIC",
        _ => "CONTROL",
    })
}

/// The module of a parameter: its path up to the first number ("faders/3/level" → "faders/3"), else its plugin.
pub fn module_of(parameter: &Parameter) -> String {
    let parts: Vec<&str> = parameter.path.split('/').collect();
    match parts.iter().position(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())) {
        Some(place) => parts[..=place].join("/"),
        None => parameter.module.to_string(),
    }
}

/// Sorts "faders/2" before "faders/10".
fn natural(name: &str) -> Vec<(u64, String)> {
    name.split('/').map(|part| (part.parse().unwrap_or(u64::MAX), part.to_string())).collect()
}

/// FNV-1a (Fowler–Noll–Vo) of the words.
fn hash<'words>(words: impl Iterator<Item = &'words str>) -> u32 {
    words.flat_map(|word| word.bytes().chain([0])).fold(0x811c_9dc5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
}

/// One channel of one device.
#[derive(Debug, Clone)]
pub struct Channel {
    pub device: String,
    pub bucket: &'static str,
    pub channel: u8,
    pub module: String,
    pub parameters: Vec<Parameter>,
    pub signature: u32,
}

/// Puts every module on a channel of a device.
pub fn layout(parameters: impl Iterator<Item = Parameter>) -> Vec<Channel> {
    let mut buckets: BTreeMap<&'static str, BTreeMap<Vec<(u64, String)>, (String, Vec<Parameter>)>> = BTreeMap::new();
    for parameter in parameters.filter(|parameter| parameter.kind != Kind::Action && parameter.get.is_some()) {
        let Some(bucket) = bucket_of(parameter.module) else { continue };
        let module = module_of(&parameter);
        buckets.entry(bucket).or_default().entry(natural(&module)).or_insert_with(|| (module, Vec::new())).1.push(parameter);
    }
    let mut channels = Vec::new();
    for (bucket, modules) in buckets {
        for (place, (module, mut list)) in modules.into_values().enumerate() {
            list.sort_by(|first, second| first.path.cmp(&second.path));
            list.truncate(TOP as usize);
            let signature = hash(list.iter().map(|parameter| parameter.path.as_str()));
            channels.push(Channel { device: format!("{bucket} {}", place / 16 + 1), bucket, channel: (place % 16) as u8, module, parameters: list, signature });
        }
    }
    channels
}

/// A value in 14 bits; None for text.
pub fn quantize(kind: &Kind, value: &Value) -> Option<u16> {
    match kind {
        Kind::Bool => value.as_bool().map(|on| if on { TOP as u16 } else { 0 }),
        Kind::Number { min, max, .. } => value.as_f64().map(|number| (((number - min) / (max - min).max(f64::EPSILON)).clamp(0.0, 1.0) * TOP).round() as u16),
        Kind::Enum(options) => options.iter().position(|option| Some(option.as_str()) == value.as_str()).map(|place| place as u16),
        Kind::Text | Kind::Action => None,
    }
}

/// The value that 14 bits say, on the parameter's own steps.
pub fn value_of(kind: &Kind, raw: u16) -> Option<Value> {
    match kind {
        Kind::Bool => Some(json!(raw >= 8192)),
        Kind::Number { min, max, step, .. } => {
            let number = min + raw as f64 / TOP * (max - min);
            let snapped = if *step > 0.0 { min + ((number - min) / step).round() * step } else { number };
            Some(json!((snapped.clamp(*min, *max) * 10_000.0).round() / 10_000.0))
        }
        Kind::Enum(options) => options.get(raw as usize).map(|option| json!(option)),
        Kind::Text | Kind::Action => None,
    }
}

/// A value as it travels, to compare one with another.
#[derive(Debug, Clone, PartialEq)]
pub enum Wire {
    Number(u16),
    Text(String),
}

fn wire_of(kind: &Kind, value: &Value) -> Option<Wire> {
    if *kind != Kind::Text {
        return quantize(kind, value).map(Wire::Number);
    }
    let mut text = value.as_str()?.to_string();
    while text.len() > TEXT {
        text.pop();
    }
    Some(Wire::Text(text))
}

fn system_exclusive(kind: u8, words: &str) -> Message {
    let mut bytes = head();
    bytes.push(kind);
    // hexadecimal keeps every byte of the text below 128
    bytes.extend(words.bytes().flat_map(|byte| format!("{byte:02x}").into_bytes()));
    bytes.push(0xf7);
    Message::SystemExclusive(bytes)
}

fn words_of(bytes: &[u8]) -> Option<(u8, String)> {
    let body = bytes.strip_prefix(head().as_slice())?.strip_suffix(&[0xf7])?;
    let (kind, digits) = body.split_first()?;
    let decoded: Option<Vec<u8>> = digits.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect();
    Some((*kind, String::from_utf8(decoded?).ok()?))
}

/// The NRPN number and value being put together on one channel of one peer.
#[derive(Default, Clone, Copy)]
struct Partial {
    number: u16,
    value: u16,
}

/// What a peer's device sent lately.
#[derive(Default)]
struct Peer {
    partial: [Partial; 16],
    /// channel → this Tap's channel place, when module and signature are identical
    identical: HashMap<u8, usize>,
    unique_identifier: String,
}

/// This Tap's side of bucket MIDI.
pub struct Node {
    pub unique_identifier: String,
    pub channels: Vec<Channel>,
    /// parameter path → (channel place, number)
    places: HashMap<String, (usize, u16)>,
    now: HashMap<(usize, u16), Wire>,
    sent: HashMap<(usize, u16), VecDeque<(Wire, Instant)>>,
    /// (peer identifier, channel place, number) → the last value it reported
    heard: HashMap<(String, usize, u16), Wire>,
    peers: HashMap<(u32, String), Peer>,
}

impl Node {
    pub fn new(unique_identifier: String, channels: Vec<Channel>) -> Node {
        let places = channels.iter().enumerate().flat_map(|(place, channel)| channel.parameters.iter().enumerate().map(move |(number, parameter)| (parameter.path.clone(), (place, number as u16)))).collect();
        Node { unique_identifier, channels, places, now: HashMap::new(), sent: HashMap::new(), heard: HashMap::new(), peers: HashMap::new() }
    }

    /// The identity message of one channel.
    pub fn identity(&self, place: usize) -> (String, Message) {
        let channel = &self.channels[place];
        let words = format!("{}|{}|{}|{}|{:08x}", self.unique_identifier, channel.bucket, channel.channel, channel.module, channel.signature);
        (channel.device.clone(), system_exclusive(IDENTITY, &words))
    }

    fn messages(&mut self, place: usize, number: u16, wire: Wire, at: Instant) -> (String, Vec<Message>) {
        let channel = self.channels[place].channel;
        let history = self.sent.entry((place, number)).or_default();
        history.push_back((wire.clone(), at));
        while history.front().is_some_and(|(_, then)| at.duration_since(*then) > OWN_ECHO) {
            history.pop_front();
        }
        let messages = match wire {
            Wire::Number(value) => [(99, (number >> 7) as u8), (98, (number & 127) as u8), (6, (value >> 7) as u8), (38, (value & 127) as u8)]
                .into_iter()
                .map(|(controller, value)| Message::Controller { channel, controller, value })
                .collect(),
            Wire::Text(text) => vec![system_exclusive(WORDS, &format!("{channel}|{number}|{text}"))],
        };
        (self.channels[place].device.clone(), messages)
    }

    /// Takes a value of this Tap. Gives what to send when it changed.
    pub fn changed(&mut self, path: &str, value: &Value, at: Instant) -> Option<(String, Vec<Message>)> {
        let (place, number) = *self.places.get(path)?;
        let wire = wire_of(&self.channels[place].parameters[number as usize].kind, value)?;
        if self.now.insert((place, number), wire.clone()) == Some(wire.clone()) {
            return None;
        }
        Some(self.messages(place, number, wire, at))
    }

    /// The identity and every value of one channel, to say again.
    pub fn refresh(&mut self, place: usize, at: Instant) -> (String, Vec<Message>) {
        let (device, identity) = self.identity(place);
        let mut messages = vec![identity];
        for number in 0..self.channels[place].parameters.len() as u16 {
            if let Some(wire) = self.now.get(&(place, number)).cloned() {
                messages.extend(self.messages(place, number, wire, at).1);
            }
        }
        (device, messages)
    }

    /// Takes one message of a peer's device. Gives the parameter to set, when the peer changed it.
    pub fn received(&mut self, client: u32, device: &str, message: &Message, at: Instant) -> Option<(Parameter, Value)> {
        let peer = self.peers.entry((client, device.to_string())).or_default();
        let (channel, number, wire) = match message {
            Message::Controller { channel, controller, value } => {
                let partial = &mut peer.partial[(*channel & 15) as usize];
                let value = (*value & 127) as u16;
                match controller {
                    99 => partial.number = (partial.number & 127) | (value << 7),
                    98 => partial.number = (partial.number & !127) | value,
                    6 => partial.value = value << 7,
                    38 => partial.value = (partial.value & !127) | value,
                    _ => return None,
                }
                if *controller != 38 {
                    return None;
                }
                (*channel & 15, partial.number, Wire::Number(partial.value))
            }
            Message::SystemExclusive(bytes) => {
                let (kind, words) = words_of(bytes)?;
                if kind == IDENTITY {
                    let parts: Vec<&str> = words.split('|').collect();
                    let [unique_identifier, bucket, channel, module, signature] = parts[..] else { return None };
                    let channel: u8 = channel.parse().ok()?;
                    peer.identical.remove(&channel);
                    peer.unique_identifier = unique_identifier.to_string();
                    let found = self.channels.iter().position(|own| own.bucket == bucket && own.module == module && format!("{:08x}", own.signature) == signature);
                    if let Some(place) = found.filter(|_| unique_identifier != self.unique_identifier) {
                        peer.identical.insert(channel, place);
                    }
                    return None;
                }
                let mut parts = words.splitn(3, '|');
                (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, Wire::Text(parts.next()?.to_string()))
            }
        };
        let place = *peer.identical.get(&channel)?;
        let parameter = self.channels[place].parameters.get(number as usize)?;
        let before = self.heard.insert((peer.unique_identifier.clone(), place, number), wire.clone());
        let ours = self.now.get(&(place, number)) == Some(&wire)
            || self.sent.get(&(place, number)).is_some_and(|history| history.iter().any(|(sent, then)| *sent == wire && at.duration_since(*then) <= OWN_ECHO));
        if before.is_none() || before == Some(wire.clone()) || ours || parameter.set.is_none() {
            return None;
        }
        let value = match &wire {
            Wire::Number(raw) => value_of(&parameter.kind, *raw)?,
            Wire::Text(text) if parameter.kind == Kind::Text => json!(text),
            Wire::Text(_) => return None,
        };
        Some((parameter.clone(), value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameters() -> Vec<Parameter> {
        let mut list = Vec::new();
        for strip in 1..=20 {
            list.push(Parameter::number("faders", format!("faders/{strip}/level"), "LEVEL", -80.0, 15.0, "dB", 0.5).read("/a", "/b").write("/a", "$v"));
            list.push(Parameter::boolean("faders", format!("faders/{strip}/on"), "ON").read("/a", "/b").write("/a", "$v"));
            list.push(Parameter::text("faders", format!("faders/{strip}/label"), "LABEL").read("/a", "/b").write("/a", "$v"));
        }
        list
    }

    fn node(name: &str) -> Node {
        Node::new(name.into(), layout(parameters().into_iter()))
    }

    fn carry(to: &mut Node, device: &str, messages: &[Message], at: Instant) -> Vec<(String, Value)> {
        messages.iter().filter_map(|message| to.received(1, device, message, at)).map(|(parameter, value)| (parameter.path, value)).collect()
    }

    #[test]
    fn a_module_is_a_channel_and_sixteen_are_a_device() {
        let channels = layout(parameters().into_iter());
        assert_eq!(channels.len(), 20);
        assert_eq!((channels[1].module.as_str(), channels[1].device.as_str(), channels[1].channel), ("faders/2", "CONSOLE 1", 1));
        assert_eq!((channels[16].module.as_str(), channels[16].device.as_str(), channels[16].channel), ("faders/17", "CONSOLE 2", 0));
    }

    #[test]
    fn a_change_crosses_to_the_identical_channel_without_swap_or_loop() {
        let (mut first, mut second) = (node("aaaa"), node("bbbb"));
        let at = Instant::now();
        first.changed("faders/3/level", &json!(-10.0), at);
        first.changed("faders/3/label", &json!("VOICE · 1"), at);
        second.changed("faders/3/level", &json!(0.0), at);
        second.changed("faders/3/label", &json!(""), at);
        // the first report is only remembered: two Taps do not swap their values at the start
        let (device, messages) = first.refresh(2, at);
        assert!(carry(&mut second, &device, &messages, at).is_empty());
        let (device, messages) = first.changed("faders/3/level", &json!(-20.0), at).unwrap();
        assert_eq!(carry(&mut second, &device, &messages, at), vec![("faders/3/level".to_string(), json!(-20.0))]);
        let (device, messages) = first.changed("faders/3/label", &json!("HOST"), at).unwrap();
        assert_eq!(carry(&mut second, &device, &messages, at), vec![("faders/3/label".to_string(), json!("HOST"))]);
        // the second takes it and sends it: the first holds it already, so nothing comes back
        let (device, identity) = second.identity(2);
        carry(&mut first, &device, &[identity], at);
        let (device, messages) = second.changed("faders/3/level", &json!(-20.0), at).unwrap();
        assert!(carry(&mut first, &device, &messages, at).is_empty());
    }

    #[test]
    fn a_channel_that_is_not_identical_is_left_alone() {
        let mut second = node("bbbb");
        let other = system_exclusive(IDENTITY, "cccc|CONSOLE|0|faders/1|00000000");
        let at = Instant::now();
        assert!(carry(&mut second, "CONSOLE 1", &[other], at).is_empty());
        for value in [1, 2] {
            let messages: Vec<Message> = [(99, 0), (98, 0), (6, value), (38, 0)].map(|(controller, value)| Message::Controller { channel: 0, controller, value }).to_vec();
            assert!(carry(&mut second, "CONSOLE 1", &messages, at).is_empty());
        }
    }
}
