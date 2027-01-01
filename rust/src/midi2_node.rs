// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The Tap's MIDI (Musical Instrument Digital Interface) 2.0 devices: one for each module of each bucket, named by bucket identifier and module identifier,
//! all behind one port. A device answers discovery, profiles and property exchange (`ResourceList`, `DeviceInfo`,
//! `X-State`, `X-ParameterList`: the module's tree, in pages, and `X-Blocks`: its processing blocks and their
//! connections). It follows the `X-State` of an identical module of another Tap: same bucket, module and parameters.
//!
//! Our own resources start with `X-`, as the common rules for property exchange ask (M2-103-UM). `X-State` was named
//! `State` until 2026-12-31; that name is a standard resource with another meaning. The old name is still answered for
//! one release, so that a Tap of before still follows this one.
//!
//! No start-up swap and no loop: only changes (notifications) are applied, and a value held already is left alone.

use crate::buckets::{layout, Channel};
use crate::midi2::{self, kind, Envelope, Identity, Property, EVERYONE};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use wbs_plugin::blocks::Graph;
use wbs_plugin::params::{Kind, Parameter};

/// What has arrived of one property message: its header, its data, the number of its last chunk, and the count of
/// messages received when it started.
type Gathering = (Vec<u8>, Vec<u8>, u32, u64);

/// The resource of a module's values.
pub const STATE: &str = "X-State";
/// Its name until 2026-12-31, still answered for one release.
pub const STATE_BEFORE: &str = "State";
/// The resource of a module's tree: each parameter with its place, kind and value, in pages.
pub const PARAMETER_LIST: &str = "X-ParameterList";
/// The most devices of others that are held. Why: an identifier has 28 bits, and a client that says ever new ones
/// must not fill the memory (tools issue 41).
const MOST_HEARD: usize = 2048;
/// The most followers of one of our devices.
const MOST_FOLLOWERS: usize = 64;
/// The most property messages that are being put together at one time.
const MOST_GATHERINGS: usize = 64;
/// An unfinished property message is dropped after this many other messages.
const GATHERING_HOLDS: u64 = 4096;

fn is_state(resource: &str) -> bool {
    resource == STATE || resource == STATE_BEFORE
}

/// The place of a parameter in the tree of every control protocol: 0 an input of the module, 1 a named parameter, 2 a
/// bare numbered control (the owner's rule, XTM (Ward-Beck XTM console) issue 260).
pub fn group_of(parameter: &Parameter) -> u8 {
    if parameter.path.starts_with("inputs/") {
        return 0;
    }
    let last = parameter.label.rsplit(" · ").next().unwrap_or("").trim();
    let number = ["CONTROLLER", "CONTROL", "KNOB", "PARAMETER", "BUTTON", "SWITCH", "KEY"].iter().find_map(|word| last.strip_prefix(word)).unwrap_or(last).trim();
    if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) { 2 } else { 1 }
}

/// The parameters of a channel in the order of the tree: the inputs (source, state, level of each), the named
/// parameters, the bare numbered controls.
fn tree_of(channel: &Channel) -> Vec<&Parameter> {
    let place_in_input = |parameter: &Parameter| match parameter.path.rsplit('/').next() {
        Some("source") => 0,
        Some("state") => 1,
        Some("level_db") => 2,
        _ => 3,
    };
    let mut ordered: Vec<&Parameter> = channel.parameters.iter().collect();
    ordered.sort_by_key(|parameter| {
        let group = group_of(parameter);
        let head = if group == 0 { parameter.path.rsplit_once('/').map_or("", |parts| parts.0) } else { parameter.path.as_str() };
        (group, head.to_string(), if group == 0 { place_in_input(parameter) } else { 0 })
    });
    ordered
}

/// What one more chunk made of a property message.
enum Gathered {
    /// the header and the data
    Whole(Vec<u8>, Vec<u8>),
    More,
    OutOfSequence(u32),
}

/// The JSON Pointer (RFC, Request For Comments, 6901) of a parameter's value in `State`.
fn pointer_of(path: &str) -> String {
    format!("/parameters/{}", path.replace('~', "~0").replace('/', "~1"))
}

/// The values that a `State` body changes, by parameter path. Two forms: `{"parameters": {path: value}}`, and a partial
/// one, each key a JSON Pointer (M2-103-UM, section 10). None for a body that has neither.
fn changes_of(body: &Value) -> Option<Map<String, Value>> {
    if let Some(values) = body["parameters"].as_object() {
        return Some(values.clone());
    }
    let pointers: Map<String, Value> = body.as_object()?.iter().filter_map(|(key, value)| Some((key.strip_prefix("/parameters/")?.replace("~1", "/").replace("~0", "~"), value.clone()))).collect();
    (!pointers.is_empty()).then_some(pointers)
}

/// A number's range at least this wide is one that the Tap did not declare.
const UNDECLARED: f64 = 1e9;
/// Our manufacturer System Exclusive identifier, as the three bytes of MIDI-CI (MIDI Capability Inquiry). A one-byte
/// identifier is followed by two zeros; a registered three-byte one starts with 00. Why: this is the one place to change
/// when the registered identifier is supplied (WardBeckSystems/XTM.WBSps.ca#259). Until then: 7D, the development identifier (not registered).
pub const MANUFACTURER_IDENTIFIER: [u8; 3] = [0x7d, 0x00, 0x00];
/// The identifier as the number that an identity carries (7 bits a byte, the first byte lowest).
const MANUFACTURER: u32 = MANUFACTURER_IDENTIFIER[0] as u32 | (MANUFACTURER_IDENTIFIER[1] as u32) << 7 | (MANUFACTURER_IDENTIFIER[2] as u32) << 14;
const LOG: usize = 500;

fn hash(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
}

/// A device's MUID (MIDI Unique Identifier): 28 bits, below the reserved ones.
pub fn unique_of(tap: &str, bucket: &str, module: &str) -> u32 {
    hash(&format!("{tap}|{bucket}|{module}")) % 0x0fff_ff00
}

fn run_of_now() -> String {
    let nanoseconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    format!("{nanoseconds}-{}", std::process::id())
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
pub type Sets = Vec<(Parameter, Value)>;

pub struct Node {
    tap: String,
    /// differs at every start, so that the identifiers do too
    run: String,
    /// our devices: MUID → the module
    pub devices: BTreeMap<u32, Channel>,
    pub heard: BTreeMap<u32, Heard>,
    /// the devices heard, the oldest first: the oldest is forgotten when there are too many
    heard_order: VecDeque<u32>,
    /// the count of messages received
    received: u64,
    values: HashMap<String, Value>,
    /// how often a module's device took a new identifier after a collision
    renamed: HashMap<(&'static str, String), usize>,
    /// the blocks and connections of the devices (wbs_plugin::blocks)
    graph: Graph,
    /// our devices whose profile is switched off: they set nothing
    disabled: HashSet<u32>,
    /// our device → the devices that follow it
    subscribers: HashMap<u32, HashSet<u32>>,
    /// a peer device that one of ours follows → ours
    following: HashMap<u32, u32>,
    /// (source, destination, request) → the header, the data so far and the number of chunks so far
    parts: HashMap<(u32, u32, u8), Gathering>,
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

/// The JSON (JavaScript Object Notation) Schema of a module's `State`: each parameter with its type, range, unit, step
/// and choices. A range that the Tap does not declare is left out.
fn schema_of(channel: &Channel) -> Value {
    let parameters: Map<String, Value> = channel
        .parameters
        .iter()
        .map(|parameter| {
            let mut schema = match &parameter.kind {
                Kind::Bool => json!({"type": "boolean"}),
                Kind::Number { min, max, unit, step } => {
                    let mut number = json!({"type": "number"});
                    if max - min < UNDECLARED {
                        number["minimum"] = json!(min);
                        number["maximum"] = json!(max);
                    }
                    if *step > 0.0 {
                        number["multipleOf"] = json!(step);
                    }
                    if !unit.is_empty() {
                        number["unit"] = json!(unit);
                    }
                    number
                }
                Kind::Enum(options) => json!({"type": "string", "enum": options}),
                Kind::Text | Kind::Action => json!({"type": "string"}),
            };
            schema["title"] = json!(parameter.label);
            if parameter.set.is_none() {
                schema["readOnly"] = json!(true);
            }
            (parameter.path.clone(), schema)
        })
        .collect();
    json!({"$schema": "http://json-schema.org/draft-04/schema#", "type": "object", "properties": {
        "bucket": {"type": "string"}, "module": {"type": "string"}, "parameters": {"type": "object", "properties": parameters}}})
}

fn identity(channel: &Channel) -> Identity {
    Identity { manufacturer: MANUFACTURER, family: bucket_number(channel.bucket), model: module_number(&channel.module), revision: channel.signature & 0x0fff_ffff }
}

/// The profile identifier of a module: the development (non-commercial) identifier, the bucket, version 1.
fn profile_of(channel: &Channel) -> [u8; 5] {
    let [first, second, third] = MANUFACTURER_IDENTIFIER;
    [first, second, third, bucket_number(channel.bucket) as u8, 1]
}

/// The resource "DeviceInfo": the identity as Discovery gives it, and its names (M2-105-UM, section 3).
fn device_information(channel: &Channel) -> Vec<u8> {
    let identity = identity(channel);
    midi2::plain(&json!({
        "manufacturerId": MANUFACTURER_IDENTIFIER, "familyId": midi2::split(identity.family, 2), "modelId": midi2::split(identity.model, 2), "versionId": midi2::split(identity.revision, 4),
        "manufacturer": "Ward-Beck Systems", "family": channel.bucket, "model": channel.module, "version": format!("{:08x}", channel.signature)}).to_string())
}

impl Node {
    pub fn new(tap: String) -> Node {
        Node { tap, run: run_of_now(), devices: BTreeMap::new(), heard: BTreeMap::new(), heard_order: VecDeque::new(), received: 0, values: HashMap::new(), renamed: HashMap::new(), graph: Graph::default(), disabled: HashSet::new(), subscribers: HashMap::new(), following: HashMap::new(), parts: HashMap::new(), log: VecDeque::new(), logged: 0 }
    }

    /// Lays the modules out as devices. Gives a `notify` for each follower of a device whose list of parameters changed,
    /// so that it asks for the resources again.
    pub fn lay(&mut self, parameters: impl Iterator<Item = Parameter>) -> Vec<Vec<u8>> {
        let parameters: Vec<Parameter> = parameters.collect();
        self.graph = wbs_plugin::blocks::graph(parameters.iter());
        let before: HashMap<u32, u32> = self.devices.iter().map(|(unique, channel)| (*unique, channel.signature)).collect();
        self.devices = layout(parameters.into_iter()).into_iter().map(|channel| (self.identifier_of(&channel), channel)).collect();
        let changed = |unique: &u32| self.devices.get(unique).zip(before.get(unique)).is_some_and(|(channel, signature)| channel.signature != *signature);
        let notify = json!({"command": "notify", "subscribeId": "state"});
        self.subscribers
            .iter()
            .filter(|(unique, _)| changed(unique))
            .flat_map(|(unique, followers)| followers.iter().flat_map(|follower| Self::property(kind::SUBSCRIPTION, *unique, *follower, 1, notify.clone(), &[])))
            .collect()
    }

    fn identifier_of(&self, channel: &Channel) -> u32 {
        let collisions = self.renamed.get(&(channel.bucket, channel.module.clone())).copied().unwrap_or(0);
        unique_of(&format!("{}{}#{}", self.tap, "+".repeat(collisions), self.run), channel.bucket, &channel.module)
    }

    /// Gives one of our devices a new identifier, because another device has the same one. Its followers ask again.
    fn rename(&mut self, unique: u32) {
        let Some(channel) = self.devices.remove(&unique) else { return };
        *self.renamed.entry((channel.bucket, channel.module.clone())).or_default() += 1;
        let renamed = self.identifier_of(&channel);
        self.devices.insert(renamed, channel);
        self.subscribers.remove(&unique);
        self.following.retain(|_, own| *own != unique);
        if self.disabled.remove(&unique) {
            self.disabled.insert(renamed);
        }
    }

    /// Forgets a device that left.
    fn forget(&mut self, gone: u32) {
        self.heard.remove(&gone);
        self.heard_order.retain(|unique| *unique != gone);
        self.following.remove(&gone);
        self.subscribers.values_mut().for_each(|followers| {
            followers.remove(&gone);
        });
        self.parts.retain(|(source, _, _), _| *source != gone);
    }

    /// A port went away (its Tap stopped): its devices are forgotten, so that they are followed again when they return.
    pub fn gone(&mut self, port: &str) {
        let left: Vec<u32> = self.heard.iter().filter(|(_, device)| device.port == port).map(|(unique, _)| *unique).collect();
        for unique in left {
            self.forget(unique);
        }
    }

    pub fn note(&mut self, way: &str, bytes: &[u8]) {
        self.logged += 1;
        self.log.push_back((self.logged, way.to_string(), midi2::describe(bytes)));
        while self.log.len() > LOG {
            self.log.pop_front();
        }
    }

    /// Invalidate MUID for each of our devices: said when the Tap stops, so that no peer keeps them.
    pub fn farewell(&self) -> Vec<Vec<u8>> {
        self.devices.keys().map(|unique| midi2::encode(&Envelope { kind: kind::INVALIDATE, source: *unique, destination: EVERYONE, data: midi2::split(*unique, 4) })).collect()
    }

    /// Discovery from each of our devices is not needed: one inquiry asks everyone.
    pub fn discovery(&self) -> Vec<u8> {
        let identity = Identity { manufacturer: MANUFACTURER, ..Default::default() };
        midi2::encode(&Envelope { kind: kind::DISCOVERY, source: unique_of(&format!("{}#{}", self.tap, self.run), "", ""), destination: EVERYONE, data: midi2::identity_data(identity, false) })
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
                let body = midi2::plain(&json!({ (pointer_of(path)): value }).to_string());
                out.extend(Self::property(kind::SUBSCRIPTION, *unique, *follower, 1, json!({"command": "partial", "subscribeId": "state"}), &body));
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

    /// The answer of one of our devices to a Get: the reply's header and data, in the encoding asked for.
    fn get(&self, channel: &Channel, resource: &str, encoding: &str) -> (Value, Vec<u8>) {
        if !matches!(encoding, "ASCII" | "Mcoded7") {
            return (json!({"status": 415}), Vec::new());
        }
        let body = match resource {
            "ResourceList" => midi2::plain(&json!([{"resource": "DeviceInfo", "encodings": ["ASCII", "Mcoded7"]}, {"resource": STATE, "canSubscribe": true, "canSet": "partial", "encodings": ["ASCII", "Mcoded7"], "schema": schema_of(channel)}, {"resource": PARAMETER_LIST, "canPaginate": true, "encodings": ["ASCII", "Mcoded7"]}, {"resource": "X-Blocks", "encodings": ["ASCII", "Mcoded7"]}]).to_string()),
            "DeviceInfo" => device_information(channel),
            name if is_state(name) => self.state(channel),
            "X-Blocks" => self.blocks_of(channel),
            _ => return (json!({"status": 404}), Vec::new()),
        };
        Self::encoded(json!({"status": 200}), body, encoding)
    }

    fn encoded(mut header: Value, body: Vec<u8>, encoding: &str) -> (Value, Vec<u8>) {
        if encoding == "Mcoded7" {
            header["mutualEncoding"] = json!("Mcoded7");
            (header, midi2::to_mcoded7(&body))
        } else {
            (header, body)
        }
    }

    /// The resource "X-ParameterList": the tree of one module, one entry for each parameter, in the order of the tree.
    /// `offset` and `limit` of the request's header give one page of it; the reply's header says the whole count
    /// (M2-103-UM, pagination).
    fn parameter_list(&self, channel: &Channel, header: &Value, encoding: &str) -> (Value, Vec<u8>) {
        if !matches!(encoding, "ASCII" | "Mcoded7") {
            return (json!({"status": 415}), Vec::new());
        }
        let tree = tree_of(channel);
        let whole = |key: &str| header.get(key).map(|value| value.as_u64().map(|number| number as usize));
        let (offset, limit) = match (whole("offset"), whole("limit")) {
            // a number that is not a whole one from zero up
            (Some(None), _) | (_, Some(None)) => return (json!({"status": 400}), Vec::new()),
            (offset, limit) => (offset.flatten().unwrap_or(0), limit.flatten().unwrap_or(usize::MAX)),
        };
        let page: Vec<Value> = tree
            .iter()
            .skip(offset)
            .take(limit)
            .map(|parameter| {
                let mut entry = parameter.json(self.values.get(&parameter.path).unwrap_or(&Value::Null), 0);
                if let Some(described) = entry.as_object_mut() {
                    described.retain(|key, _| matches!(key.as_str(), "path" | "label" | "kind" | "min" | "max" | "unit" | "step" | "options" | "value"));
                    described.insert("group".into(), json!(["input", "parameter", "numbered control"][group_of(parameter) as usize]));
                    described.insert("readOnly".into(), json!(parameter.set.is_none()));
                }
                entry
            })
            .collect();
        Self::encoded(json!({"status": 200, "totalCount": tree.len()}), midi2::plain(&Value::Array(page).to_string()), encoding)
    }

    /// Takes one message. Gives the answers to send and the parameters to set.
    pub fn received(&mut self, port: &str, bytes: &[u8]) -> (Vec<Vec<u8>>, Sets) {
        let (mut out, mut sets) = (Vec::new(), Sets::new());
        let Some(envelope) = midi2::decode(bytes) else { return (out, sets) };
        self.received += 1;
        if self.devices.contains_key(&envelope.source) {
            self.collided(&envelope, &mut out);
        } else if bytes[5] & 0x70 != 0 {
            // reserved bits of the message version: a later major version (M2-101-UM, 5.3)
            self.refuse(&envelope, midi2::status::VERSION_NOT_SUPPORTED, &mut out);
        } else if bytes[2] != midi2::WHOLE {
            self.channel_asked(bytes[2], &envelope, &mut out);
        } else {
            match envelope.kind {
                kind::DISCOVERY => self.discovered(&envelope, &mut out),
                kind::DISCOVERY_REPLY => self.replied(port, &envelope, &mut out),
                kind::INVALIDATE => self.invalidated(&envelope),
                kind::PROFILE_INQUIRY => self.profiles(&envelope, &mut out),
                kind::PROFILE_ON | kind::PROFILE_OFF => self.switch_profile(&envelope, &mut out),
                kind::PROPERTY_CAPABILITIES => {
                    for unique in self.targets(envelope.destination) {
                        out.push(Self::answer(&envelope, kind::PROPERTY_CAPABILITIES_REPLY, unique, vec![1, 0, 0]));
                    }
                }
                kind::GET | kind::SET | kind::SUBSCRIPTION => self.exchange(&envelope, &mut out, &mut sets),
                kind::ENDPOINT_INQUIRY => self.endpoint(&envelope, &mut out),
                // replies and reports ask for nothing
                kind::ACKNOWLEDGE | kind::NEGATIVE_ACKNOWLEDGE | kind::PROFILE_REPLY | kind::PROFILE_ENABLED..=0x27 | kind::PROPERTY_CAPABILITIES_REPLY | kind::GET_REPLY | kind::SET_REPLY | kind::SUBSCRIPTION_REPLY | 0x3f => {}
                // refused only when one device is asked: a broadcast would bring a refusal from every module
                _ => {
                    if envelope.destination != EVERYONE {
                        self.refuse(&envelope, midi2::status::NOT_SUPPORTED, &mut out);
                    }
                }
            }
        }
        (out, sets)
    }

    /// Our devices that a message to `destination` is for.
    fn targets(&self, destination: u32) -> Vec<u32> {
        if destination == EVERYONE {
            self.devices.keys().copied().collect()
        } else {
            self.devices.contains_key(&destination).then_some(destination).into_iter().collect()
        }
    }

    fn answer(asked: &Envelope, kind_byte: u8, from: u32, data: Vec<u8>) -> Vec<u8> {
        midi2::encode(&Envelope { kind: kind_byte, source: from, destination: asked.source, data })
    }

    /// A negative acknowledgement from each of our devices that was asked.
    fn refuse(&self, asked: &Envelope, status: u8, out: &mut Vec<Vec<u8>>) {
        for unique in self.targets(asked.destination) {
            out.push(Self::answer(asked, kind::NEGATIVE_ACKNOWLEDGE, unique, midi2::refusal_data(asked.kind, status)));
        }
    }

    /// A message that names one of our identifiers as its source. Our own discovery come back round a loop says what we
    /// say; another identity is a collision.
    fn collided(&mut self, envelope: &Envelope, out: &mut Vec<Vec<u8>>) {
        let source = envelope.source;
        let collision = matches!(envelope.kind, kind::DISCOVERY | kind::DISCOVERY_REPLY) && midi2::identity_of(&envelope.data).zip(self.devices.get(&source)).is_some_and(|(found, channel)| found != identity(channel));
        if collision {
            out.push(midi2::encode(&Envelope { kind: kind::INVALIDATE, source, destination: EVERYONE, data: midi2::split(source, 4) }));
            self.rename(source);
        }
    }

    /// A message to one channel or group: our profile is of the whole function block only, so a Profile Inquiry there gets
    /// two empty lists (M2-101-UM, 7.13).
    fn channel_asked(&self, address: u8, envelope: &Envelope, out: &mut Vec<Vec<u8>>) {
        if envelope.kind != kind::PROFILE_INQUIRY {
            return;
        }
        for unique in self.targets(envelope.destination) {
            let mut reply = Self::answer(envelope, kind::PROFILE_REPLY, unique, vec![0; 4]);
            reply[2] = address;
            out.push(reply);
        }
    }

    fn discovered(&self, envelope: &Envelope, out: &mut Vec<Vec<u8>>) {
        for unique in self.targets(envelope.destination) {
            let mut data = midi2::identity_data(identity(&self.devices[&unique]), true);
            // the reply gives back the initiator's output path identifier
            data[16] = envelope.data.get(16).copied().unwrap_or(0);
            out.push(Self::answer(envelope, kind::DISCOVERY_REPLY, unique, data));
        }
    }

    /// A reply to our discovery: a device that is heard, and followed when it is the same module as one of ours.
    fn replied(&mut self, port: &str, envelope: &Envelope, out: &mut Vec<Vec<u8>>) {
        let Some(found) = midi2::identity_of(&envelope.data) else { return };
        let identical = self.devices.iter().find(|(_, channel)| found.manufacturer == MANUFACTURER && identity(channel) == found).map(|(unique, channel)| (*unique, channel.bucket.to_string(), channel.module.clone()));
        let mut heard = Heard { identity: found, port: port.to_string(), ..Default::default() };
        if let Some((own, bucket, module)) = identical {
            heard.bucket = bucket;
            heard.module = module;
            if self.following.insert(envelope.source, own).is_none() {
                out.extend(Self::property(kind::SUBSCRIPTION, own, envelope.source, 1, json!({"command": "start", "resource": STATE}), &[]));
            }
        }
        if self.heard.insert(envelope.source, heard).is_none() {
            self.heard_order.push_back(envelope.source);
        }
        // too many: the oldest is forgotten, as if it had left
        while self.heard_order.len() > MOST_HEARD {
            let Some(oldest) = self.heard_order.front().copied() else { break };
            self.forget(oldest);
        }
    }

    fn invalidated(&mut self, envelope: &Envelope) {
        let gone = envelope.data.get(..4).map(midi2::join).unwrap_or(envelope.source);
        // someone else has our identifier: take another
        self.rename(gone);
        self.forget(gone);
    }

    /// Our one profile of each device asked, in the list of the enabled ones or of the disabled ones.
    fn profiles(&self, envelope: &Envelope, out: &mut Vec<Vec<u8>>) {
        for unique in self.targets(envelope.destination) {
            let channel = &self.devices[&unique];
            let off = self.disabled.contains(&unique);
            let mut data = midi2::split(u32::from(!off), 2);
            if !off {
                data.extend(profile_of(channel));
            }
            data.extend(midi2::split(u32::from(off), 2));
            if off {
                data.extend(profile_of(channel));
            }
            out.push(Self::answer(envelope, kind::PROFILE_REPLY, unique, data));
        }
    }

    fn switch_profile(&mut self, envelope: &Envelope, out: &mut Vec<Vec<u8>>) {
        let destination = envelope.destination;
        let Some(channel) = self.devices.get(&destination) else { return };
        let profile = profile_of(channel);
        if envelope.data.get(..5) != Some(&profile[..]) {
            out.push(Self::answer(envelope, kind::NEGATIVE_ACKNOWLEDGE, destination, midi2::refusal_data(envelope.kind, midi2::status::PROFILE_NOT_SUPPORTED)));
            return;
        }
        let report = if envelope.kind == kind::PROFILE_ON {
            self.disabled.remove(&destination);
            kind::PROFILE_ENABLED
        } else {
            self.disabled.insert(destination);
            kind::PROFILE_DISABLED
        };
        // a report goes to everyone; after the profile, message version 2 has the number of channels, which is zero for
        // a whole device
        let mut data = profile.to_vec();
        data.extend(midi2::split(0, 2));
        out.push(midi2::encode(&Envelope { kind: report, source: destination, destination: EVERYONE, data }));
    }

    /// Status 0: the product instance identifier, at most 16 characters. No other status is defined.
    fn endpoint(&self, envelope: &Envelope, out: &mut Vec<Vec<u8>>) {
        if envelope.data.first() != Some(&0) {
            self.refuse(envelope, midi2::status::NOT_SUPPORTED, out);
            return;
        }
        let instance: Vec<u8> = self.tap.bytes().filter(u8::is_ascii_graphic).take(16).collect();
        for unique in self.targets(envelope.destination) {
            let mut data = vec![0];
            data.extend(midi2::split(instance.len() as u32, 2));
            data.extend(&instance);
            out.push(Self::answer(envelope, kind::ENDPOINT_REPLY, unique, data));
        }
    }

    /// Get, Set and Subscription of property exchange, once all chunks are in.
    fn exchange(&mut self, envelope: &Envelope, out: &mut Vec<Vec<u8>>, sets: &mut Sets) {
        let (source, destination) = (envelope.source, envelope.destination);
        if !self.devices.contains_key(&destination) {
            return;
        }
        let Some(property) = midi2::property_of(&envelope.data) else {
            self.refuse(envelope, midi2::status::MALFORMED, out);
            return;
        };
        let request = property.request;
        let (header, body) = match self.gather(source, destination, property) {
            Gathered::Whole(header, body) => (header, body),
            Gathered::More => return,
            Gathered::OutOfSequence(chunk) => {
                let mut data = midi2::refusal_data(envelope.kind, midi2::status::CHUNKS_OUT_OF_SEQUENCE);
                // the details: the request identifier and the chunk's number
                data[3] = request;
                data[4..6].copy_from_slice(&midi2::split(chunk, 2));
                out.push(Self::answer(envelope, kind::NEGATIVE_ACKNOWLEDGE, destination, data));
                return;
            }
        };
        let header: Value = serde_json::from_slice(&header).unwrap_or(Value::Null);
        let encoding = header["mutualEncoding"].as_str().unwrap_or("ASCII");
        let body = if encoding == "Mcoded7" { midi2::from_mcoded7(&body) } else { body };
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let resource = header["resource"].as_str().unwrap_or("");
        let (reply_kind, reply, data) = match envelope.kind {
            kind::GET => {
                let Some(channel) = self.devices.get(&destination) else { return };
                let (reply, data) = if resource == PARAMETER_LIST { self.parameter_list(channel, &header, encoding) } else { self.get(channel, resource, encoding) };
                (kind::GET_REPLY, reply, data)
            }
            kind::SET => {
                let status = if !is_state(resource) {
                    404
                } else if !matches!(encoding, "ASCII" | "Mcoded7") {
                    415
                } else if let Some(values) = changes_of(&body) {
                    self.write(destination, &values, sets);
                    200
                } else {
                    400
                };
                (kind::SET_REPLY, json!({"status": status}), Vec::new())
            }
            _ => (kind::SUBSCRIPTION_REPLY, self.subscription(source, destination, &header, &body, sets), Vec::new()),
        };
        out.extend(Self::property(reply_kind, destination, source, request, reply, &data));
    }

    /// Adds one chunk to what has arrived of its message.
    fn gather(&mut self, source: u32, destination: u32, property: Property) -> Gathered {
        let key = (source, destination, property.request);
        // an unfinished message that is old is dropped; with too many, the oldest is
        let now = self.received;
        self.parts.retain(|_, gathering| now.saturating_sub(gathering.3) < GATHERING_HOLDS);
        if self.parts.len() >= MOST_GATHERINGS && !self.parts.contains_key(&key) {
            if let Some(oldest) = self.parts.iter().min_by_key(|(_, gathering)| gathering.3).map(|(key, _)| *key) {
                self.parts.remove(&oldest);
            }
        }
        let entry = self.parts.entry(key).or_default();
        if property.chunk == 1 {
            *entry = (property.header, Vec::new(), 0, now);
        }
        if property.chunk != entry.2 + 1 {
            self.parts.remove(&key);
            return Gathered::OutOfSequence(property.chunk);
        }
        entry.2 = property.chunk;
        entry.1.extend(&property.data);
        // zero chunks: the sender does not know the number yet
        if (property.chunks == 0 || property.chunk < property.chunks) && entry.1.len() < 1 << 20 {
            return Gathered::More;
        }
        let (header, body, _, _) = self.parts.remove(&key).unwrap_or_default();
        Gathered::Whole(header, body)
    }

    /// The values that differ from what is held, for the parameters of `destination` that can be set; none while its
    /// profile is off.
    fn write(&self, destination: u32, values: &Map<String, Value>, sets: &mut Sets) {
        let Some(channel) = self.devices.get(&destination).filter(|_| !self.disabled.contains(&destination)) else { return };
        for (path, value) in values {
            let parameter = channel.parameters.iter().find(|parameter| &parameter.path == path && parameter.set.is_some());
            if let Some(parameter) = parameter.filter(|_| self.values.get(path) != Some(value)) {
                sets.push((parameter.clone(), value.clone()));
            }
        }
    }

    /// Takes one subscription command. Gives the header of the reply (every command has one).
    fn subscription(&mut self, source: u32, destination: u32, header: &Value, body: &Value, sets: &mut Sets) -> Value {
        let followed = self.following.get(&source) == Some(&destination);
        match header["command"].as_str() {
            Some("start") => {
                // only the values can be followed; no resource named is the values (a Tap of before names none other)
                if header["resource"].as_str().is_some_and(|resource| !is_state(resource)) {
                    return json!({"status": 404});
                }
                let followers = self.subscribers.entry(destination).or_default();
                if followers.len() >= MOST_FOLLOWERS && !followers.contains(&source) {
                    return json!({"status": 429});
                }
                followers.insert(source);
                return json!({"status": 200, "subscribeId": "state"});
            }
            Some("end") => {
                self.subscribers.entry(destination).or_default().remove(&source);
            }
            // a change from the device that this one follows
            Some("partial" | "full") if followed => {
                if let Some(values) = changes_of(body) {
                    self.write(destination, &values, sets);
                }
            }
            Some("notify") => {}
            _ => return json!({"status": 400}),
        }
        json!({"status": 200})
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
#[path = "midi2_node_tests.rs"]
mod tests;
