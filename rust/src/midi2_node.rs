// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The Tap's MIDI (Musical Instrument Digital Interface) 2.0 devices: one for each module of each bucket, named by bucket identifier and module identifier,
//! all behind one port. A device answers discovery, profiles and property exchange (`ResourceList`, `DeviceInfo`,
//! `State`). It follows the `State` of an identical module of another Tap: same bucket, module and parameters.
//!
//! No start-up swap and no loop: only changes (notifications) are applied, and a value held already is left alone.

use crate::buckets::{layout, Channel};
use crate::midi2::{self, kind, Envelope, Identity, EVERYONE};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use wbs_plugin::blocks::Graph;
use wbs_plugin::params::Param;

/// The development manufacturer identifier (not registered).
const MANUFACTURER: u32 = 0x7d;
const LOG: usize = 500;

fn hash(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
}

/// A device's MUID (MIDI Unique Identifier): 28 bits, below the reserved ones.
pub fn unique_of(tap: &str, bucket: &str, module: &str) -> u32 {
    hash(&format!("{tap}|{bucket}|{module}")) % 0x0fff_ff00
}

/// A device that was heard.
#[derive(Debug, Clone, Default)]
pub struct Heard {
    pub identity: Identity,
    pub port: String,
    pub bucket: String,
    pub module: String,
}

/// What a command asks to be set.
pub type Sets = Vec<(Param, Value)>;

pub struct Node {
    tap: String,
    /// our devices: MUID → the module
    pub devices: BTreeMap<u32, Channel>,
    pub heard: BTreeMap<u32, Heard>,
    values: HashMap<String, Value>,
    /// the blocks and connections of the devices (wbs_plugin::blocks)
    graph: Graph,
    /// our devices whose profile is switched off: they set nothing
    disabled: HashSet<u32>,
    /// our device → the devices that follow it
    subscribers: HashMap<u32, HashSet<u32>>,
    /// a peer device that one of ours follows → ours
    following: HashMap<u32, u32>,
    /// (source, destination, request) → the chunks so far
    parts: HashMap<(u32, u32, u8), (Vec<u8>, Vec<u8>)>,
    pub log: VecDeque<(u64, String, String)>,
    logged: u64,
}

/// The bucket's identifier: its place in the console's list.
fn bucket_number(bucket: &str) -> u32 {
    const BUCKETS: [&str; 23] = ["INPUTS", "OUTPUTS", "CONSOLE", "SUMMING", "PLACEMENT", "PROCESSING", "MIXERS", "EFFECTS", "MONITORING", "INTERCOM", "TURRETS", "PANELS", "TIMING", "CAPTURE", "PLAYOUT", "MOIP", "MXL", "NMOS", "CONTROL", "TONES", "ANALYZERS", "LOGIC", "SCTE"];
    BUCKETS.iter().position(|name| *name == bucket).map_or(0, |place| place as u32 + 1)
}

/// The module's identifier inside its bucket, from its name, so that it is the same on every Tap.
fn module_number(module: &str) -> u32 {
    hash(module) % 0x3fff
}

fn identity(channel: &Channel) -> Identity {
    Identity { manufacturer: MANUFACTURER, family: bucket_number(channel.bucket), model: module_number(&channel.module), revision: channel.signature & 0x0fff_ffff }
}

/// The profile identifier of a module: the development (non-commercial) identifier, the bucket, version 1.
fn profile_of(channel: &Channel) -> [u8; 5] {
    [MANUFACTURER as u8, 0, 0, bucket_number(channel.bucket) as u8, 1]
}

impl Node {
    pub fn new(tap: String) -> Node {
        Node { tap, devices: BTreeMap::new(), heard: BTreeMap::new(), values: HashMap::new(), graph: Graph::default(), disabled: HashSet::new(), subscribers: HashMap::new(), following: HashMap::new(), parts: HashMap::new(), log: VecDeque::new(), logged: 0 }
    }

    pub fn lay(&mut self, parameters: impl Iterator<Item = Param>) {
        let parameters: Vec<Param> = parameters.collect();
        self.graph = wbs_plugin::blocks::graph(parameters.iter());
        self.devices = layout(parameters.into_iter()).into_iter().map(|channel| (unique_of(&self.tap, channel.bucket, &channel.module), channel)).collect();
    }

    pub fn note(&mut self, way: &str, bytes: &[u8]) {
        self.logged += 1;
        self.log.push_back((self.logged, way.to_string(), midi2::describe(bytes)));
        while self.log.len() > LOG {
            self.log.pop_front();
        }
    }

    /// Discovery from each of our devices is not needed: one inquiry asks everyone.
    pub fn discovery(&self) -> Vec<u8> {
        let identity = Identity { manufacturer: MANUFACTURER, ..Default::default() };
        midi2::encode(&Envelope { kind: kind::DISCOVERY, source: unique_of(&self.tap, "", ""), destination: EVERYONE, data: midi2::identity_data(identity, false) })
    }

    fn property(kind_byte: u8, source: u32, destination: u32, request: u8, header: Value, body: &[u8]) -> Vec<Vec<u8>> {
        midi2::property_data(request, &header.to_string(), body).into_iter().map(|data| midi2::encode(&Envelope { kind: kind_byte, source, destination, data })).collect()
    }

    fn state(&self, channel: &Channel) -> Vec<u8> {
        let values: Map<String, Value> = channel.parameters.iter().filter_map(|parameter| Some((parameter.path.clone(), self.values.get(&parameter.path)?.clone()))).collect();
        midi2::plain(&json!({"bucket": channel.bucket, "module": channel.module, "parameters": values}).to_string())
    }

    /// A value of this Tap. Gives the notifications for the devices that follow its module.
    pub fn changed(&mut self, path: &str, value: &Value) -> Vec<Vec<u8>> {
        if self.values.insert(path.to_string(), value.clone()).as_ref() == Some(value) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (unique, followers) in &self.subscribers {
            if !self.devices.get(unique).is_some_and(|channel| channel.parameters.iter().any(|parameter| parameter.path == path)) {
                continue;
            }
            for follower in followers {
                let body = midi2::plain(&json!({"parameters": {path: value}}).to_string());
                out.extend(Self::property(kind::SUBSCRIPTION, *unique, *follower, 1, json!({"command": "partial", "resource": "State"}), &body));
            }
        }
        out
    }

    /// The resource "X-Blocks" of one channel: its processing blocks with their parameters, and each connection that
    /// starts or ends at one of them. The names are those of the AES70 device's blocks.
    fn blocks_of(&self, channel: &Channel) -> Vec<u8> {
        let held: HashSet<&str> = channel.parameters.iter().map(|parameter| parameter.path.as_str()).collect();
        // the whole of each device that has a parameter on this channel
        let places: HashSet<usize> = self.graph.devices.iter().filter(|device| device.blocks.iter().any(|&place| self.graph.blocks[place].parameters.iter().any(|path| held.contains(path.as_str())))).flat_map(|device| device.blocks.iter().copied()).collect();
        let blocks: Vec<Value> = self.graph.blocks.iter().enumerate().filter(|(place, _)| places.contains(place)).map(|(_, block)| json!({"name": block.name, "label": block.label, "role": block.role, "parameters": block.parameters})).collect();
        let connections: Vec<Value> = self
            .graph
            .links
            .iter()
            .filter(|link| places.contains(&link.source) || places.contains(&link.destination))
            .map(|link| json!({"source": self.graph.blocks[link.source].name, "destination": self.graph.blocks[link.destination].name, "control": link.control}))
            .collect();
        midi2::plain(&json!({"blocks": blocks, "connections": connections}).to_string())
    }

    /// The answer of one of our devices to a Get.
    fn get(&self, channel: &Channel, resource: &str) -> (u32, Vec<u8>) {
        let body = match resource {
            "ResourceList" => json!([{"resource": "DeviceInfo"}, {"resource": "State", "canSubscribe": true, "canSet": "partial"}, {"resource": "X-Blocks"}]).to_string().into_bytes(),
            "DeviceInfo" => midi2::plain(&json!({"manufacturer": "Ward-Beck Systems", "family": channel.bucket, "model": channel.module, "version": format!("{:08x}", channel.signature)}).to_string()),
            "State" => self.state(channel),
            "X-Blocks" => self.blocks_of(channel),
            _ => return (404, Vec::new()),
        };
        (200, body)
    }

    /// Takes one message. Gives the answers to send and the parameters to set.
    pub fn received(&mut self, port: &str, bytes: &[u8]) -> (Vec<Vec<u8>>, Sets) {
        let (mut out, mut sets) = (Vec::new(), Sets::new());
        let Some(envelope) = midi2::decode(bytes) else { return (out, sets) };
        let (source, destination) = (envelope.source, envelope.destination);
        if self.devices.contains_key(&source) {
            return (out, sets);
        }
        let targets: Vec<u32> = if destination == EVERYONE { self.devices.keys().copied().collect() } else { self.devices.contains_key(&destination).then_some(destination).into_iter().collect() };
        let answer = |kind_byte: u8, from: u32, data: Vec<u8>| midi2::encode(&Envelope { kind: kind_byte, source: from, destination: source, data });
        match envelope.kind {
            kind::DISCOVERY => {
                for unique in targets {
                    out.push(answer(kind::DISCOVERY_REPLY, unique, midi2::identity_data(identity(&self.devices[&unique]), true)));
                }
            }
            kind::DISCOVERY_REPLY => {
                let Some(found) = midi2::identity_of(&envelope.data) else { return (out, sets) };
                let identical = self.devices.iter().find(|(_, channel)| found.manufacturer == MANUFACTURER && identity(channel) == found).map(|(unique, channel)| (*unique, channel.bucket.to_string(), channel.module.clone()));
                let mut heard = Heard { identity: found, port: port.to_string(), ..Default::default() };
                if let Some((own, bucket, module)) = identical {
                    heard.bucket = bucket;
                    heard.module = module;
                    if self.following.insert(source, own).is_none() {
                        out.extend(Self::property(kind::SUBSCRIPTION, own, source, 1, json!({"command": "start", "resource": "State"}), &[]));
                    }
                }
                self.heard.insert(source, heard);
            }
            kind::INVALIDATE => {
                let gone = envelope.data.get(..4).map(midi2::join).unwrap_or(source);
                self.heard.remove(&gone);
                self.following.remove(&gone);
                self.subscribers.values_mut().for_each(|followers| {
                    followers.remove(&gone);
                });
            }
            kind::PROFILE_INQUIRY => {
                for unique in targets {
                    let channel = &self.devices[&unique];
                    // our one profile, in the list of the enabled ones or of the disabled ones
                    let off = self.disabled.contains(&unique);
                    let mut data = midi2::split(u32::from(!off), 2);
                    if !off {
                        data.extend(profile_of(channel));
                    }
                    data.extend(midi2::split(u32::from(off), 2));
                    if off {
                        data.extend(profile_of(channel));
                    }
                    out.push(answer(kind::PROFILE_REPLY, unique, data));
                }
            }
            kind::PROFILE_ON | kind::PROFILE_OFF => {
                let Some(channel) = self.devices.get(&destination) else { return (out, sets) };
                let profile = profile_of(channel);
                if envelope.data.get(..5) != Some(&profile[..]) {
                    return (out, sets);
                }
                let report = if envelope.kind == kind::PROFILE_ON {
                    self.disabled.remove(&destination);
                    kind::PROFILE_ENABLED
                } else {
                    self.disabled.insert(destination);
                    kind::PROFILE_DISABLED
                };
                // a report goes to everyone
                out.push(midi2::encode(&Envelope { kind: report, source: destination, destination: EVERYONE, data: profile.to_vec() }));
            }
            kind::PROPERTY_CAPABILITIES => {
                for unique in targets {
                    out.push(answer(kind::PROPERTY_CAPABILITIES_REPLY, unique, vec![1, 0, 0]));
                }
            }
            kind::GET | kind::SET | kind::SUBSCRIPTION => {
                let Some(property) = midi2::property_of(&envelope.data) else { return (out, sets) };
                let key = (source, destination, property.request);
                let entry = self.parts.entry(key).or_default();
                if property.chunk == 1 {
                    *entry = (property.header.clone(), Vec::new());
                }
                entry.1.extend(&property.data);
                if property.chunk < property.chunks && entry.1.len() < 1 << 20 {
                    return (out, sets);
                }
                let (header, body) = self.parts.remove(&key).unwrap_or_default();
                let header: Value = serde_json::from_slice(&header).unwrap_or(Value::Null);
                let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let Some(channel) = self.devices.get(&destination) else { return (out, sets) };
                let writes = |sets: &mut Sets| {
                    if self.disabled.contains(&destination) {
                        return;
                    }
                    let Some(values) = body["parameters"].as_object() else { return };
                    for (path, value) in values {
                        let parameter = channel.parameters.iter().find(|parameter| &parameter.path == path && parameter.set.is_some());
                        if let Some(parameter) = parameter.filter(|_| self.values.get(path) != Some(value)) {
                            sets.push((parameter.clone(), value.clone()));
                        }
                    }
                };
                let resource = header["resource"].as_str().unwrap_or("");
                if envelope.kind == kind::GET {
                    let (status, data) = self.get(channel, resource);
                    out.extend(Self::property(kind::GET_REPLY, destination, source, property.request, json!({"status": status}), &data));
                } else if envelope.kind == kind::SET {
                    writes(&mut sets);
                    let status = if resource == "State" { 200 } else { 404 };
                    out.extend(Self::property(kind::SET_REPLY, destination, source, property.request, json!({"status": status}), &[]));
                } else {
                    match header["command"].as_str() {
                        Some("start") => {
                            self.subscribers.entry(destination).or_default().insert(source);
                            out.extend(Self::property(kind::SUBSCRIPTION_REPLY, destination, source, property.request, json!({"status": 200, "subscribeId": "state"}), &[]));
                        }
                        Some("end") => {
                            self.subscribers.entry(destination).or_default().remove(&source);
                        }
                        // a change from the device that this one follows
                        Some("partial") if self.following.get(&source) == Some(&destination) => writes(&mut sets),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        (out, sets)
    }

    /// The devices for the browser and the tree: ours and the ones heard.
    pub fn listing(&self) -> Value {
        let own: Vec<Value> = self.devices.iter().map(|(unique, channel)| json!({"unique": format!("{unique:07X}"), "bucket": channel.bucket, "bucket_identifier": bucket_number(channel.bucket),
            "module": channel.module, "module_identifier": module_number(&channel.module), "parameters": channel.parameters.len(), "followers": self.subscribers.get(unique).map_or(0, HashSet::len)})).collect();
        let heard: Vec<Value> = self.heard.iter().map(|(unique, device)| json!({"unique": format!("{unique:07X}"), "port": device.port, "manufacturer": format!("{:X}", device.identity.manufacturer),
            "bucket": device.bucket, "bucket_identifier": device.identity.family, "module": device.module, "module_identifier": device.identity.model, "identical": self.following.contains_key(unique)})).collect();
        json!({"own": own, "heard": heard})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(tap: &str) -> Node {
        let mut node = Node::new(tap.into());
        node.lay([Param::number("faders", "faders/1/level", "LEVEL", -80.0, 15.0, "dB", 0.5).read("/a", "/b").write("/a", "$v")].into_iter());
        node
    }

    /// Carries messages back and forth until both are quiet.
    fn talk(first: &mut Node, second: &mut Node, mut messages: Vec<Vec<u8>>) -> Sets {
        let mut sets = Sets::new();
        let mut to_second = true;
        for _ in 0..8 {
            let mut answers = Vec::new();
            for bytes in &messages {
                let (out, wanted) = if to_second { second.received("p", bytes) } else { first.received("p", bytes) };
                answers.extend(out);
                sets.extend(wanted);
            }
            messages = answers;
            to_second = !to_second;
        }
        sets
    }

    #[test]
    fn a_profile_switched_off_sets_nothing() {
        let mut only = node("aaaa");
        let device = *only.devices.keys().next().unwrap();
        let profile = profile_of(&only.devices[&device]).to_vec();
        let ask = |kind_byte, data| midi2::encode(&Envelope { kind: kind_byte, source: 5, destination: device, data });
        let (out, _) = only.received("p", &ask(kind::PROFILE_OFF, profile));
        assert_eq!(midi2::decode(&out[0]).unwrap().kind, kind::PROFILE_DISABLED);
        let body = midi2::plain(&json!({"parameters": {"faders/1/level": -9.0}}).to_string());
        let set = midi2::property_data(1, &json!({"resource": "State"}).to_string(), &body).remove(0);
        assert!(only.received("p", &ask(kind::SET, set)).1.is_empty());
    }

    #[test]
    fn identical_modules_find_each_other_and_a_change_crosses() {
        let (mut first, mut second) = (node("aaaa"), node("bbbb"));
        first.changed("faders/1/level", &json!(-3.0));
        second.changed("faders/1/level", &json!(0.0));
        let inquiry = first.discovery();
        // the meeting itself sets nothing
        assert!(talk(&mut first, &mut second, vec![inquiry]).is_empty());
        assert_eq!(first.heard.len(), 1);
        let notices = second.changed("faders/1/level", &json!(-20.0));
        assert!(!notices.is_empty());
        let sets = talk(&mut second, &mut first, notices);
        assert_eq!((sets[0].0.path.as_str(), &sets[0].1), ("faders/1/level", &json!(-20.0)));
    }
}
