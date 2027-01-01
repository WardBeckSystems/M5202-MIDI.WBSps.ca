// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The tests of the MIDI (Musical Instrument Digital Interface) 2.0 node (midi2_node.rs).
//!
//! Why a separate file: the node and its tests together were longer than the limit of a file (800 lines).

use super::*;

/// Why: the identifier is one constant; what carries it must follow it (WardBeckSystems/XTM.WBSps.ca#259).
#[test]
fn the_manufacturer_identifier_is_carried_as_the_constant_gives_it() {
    assert_eq!(midi2::split(MANUFACTURER, 3), MANUFACTURER_IDENTIFIER.to_vec());
}

fn node(tap: &str) -> Node {
    let mut node = Node::new(tap.into());
    node.lay([Parameter::number("faders", "faders/1/level", "LEVEL", -80.0, 15.0, "dB", 0.5).read("/a", "/b").write("/a", "$v")].into_iter());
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
    let report = midi2::decode(&out[0]).unwrap();
    // the profile, then the number of channels
    assert_eq!((report.kind, report.data.len(), &report.data[5..]), (kind::PROFILE_DISABLED, 7, &[0, 0][..]));
    let body = midi2::plain(&json!({"parameters": {"faders/1/level": -9.0}}).to_string());
    let set = midi2::property_data(1, &json!({"resource": STATE}).to_string(), &body).remove(0);
    assert!(only.received("p", &ask(kind::SET, set)).1.is_empty());
}

/// The header and the body of a Get's reply, the chunks put together.
fn got(only: &mut Node, device: u32, header: Value) -> (Value, Value) {
    let (out, _) = ask(only, kind::GET, device, midi2::property_data(1, &header.to_string(), &[]).remove(0));
    let chunks: Vec<Property> = out.iter().map(|envelope| midi2::property_of(&envelope.data).unwrap()).collect();
    let body: Vec<u8> = chunks.iter().flat_map(|chunk| chunk.data.clone()).collect();
    (serde_json::from_slice(&chunks[0].header).unwrap(), serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// A module with two inputs, named parameters and a bare numbered control, declared out of order.
fn tree_node() -> (Node, u32) {
    let read = |parameter: Parameter| parameter.read("/a", "/b");
    let mut node = Node::new("aaaa".into());
    node.lay(
        [
            read(Parameter::number("matrix", "matrix/zone", "MATRIX · 7", 0.0, 1.0, "", 0.0)).write("/a", "$v"),
            read(Parameter::number("matrix", "matrix/gain", "MATRIX · GAIN", -80.0, 10.0, "dB", 0.5)).write("/a", "$v"),
            read(Parameter::number("matrix", "inputs/matrix/in2-read-1/level_db", "MATRIX IN 2 INPUT · LEVEL", -120.0, 24.0, "dB", 1.0)),
            read(Parameter::text("matrix", "inputs/matrix/in2-read-1/source", "MATRIX IN 2 INPUT · SOURCE")),
            read(Parameter::options("matrix", "inputs/matrix/in2-read-1/state", "MATRIX IN 2 INPUT · STATE", &["null", "connected", "silent", "active"])),
            read(Parameter::options("matrix", "inputs/matrix/in1-read-1/state", "MATRIX IN 1 INPUT · STATE", &["null", "connected", "silent", "active"])),
            read(Parameter::text("matrix", "inputs/matrix/in1-read-1/source", "MATRIX IN 1 INPUT · SOURCE")),
            read(Parameter::number("matrix", "inputs/matrix/in1-read-1/level_db", "MATRIX IN 1 INPUT · LEVEL", -120.0, 24.0, "dB", 1.0)),
            read(Parameter::boolean("matrix", "matrix/mute", "MATRIX · MUTE")).write("/a", "$v"),
        ]
        .into_iter(),
    );
    let device = *node.devices.keys().next().unwrap();
    (node, device)
}

/// Why: the owner's rule (XTM (Ward-Beck XTM console) issue 260): each input first (which source, signal on, level),
/// then the named parameters, a bare numbered control only at the end; and no value that the Tap did not report.
#[test]
fn the_parameter_list_is_the_tree_inputs_first_and_numbered_controls_last() {
    let (mut only, device) = tree_node();
    only.changed("inputs/matrix/in1-read-1/state", &json!("null"));
    let (header, list) = got(&mut only, device, json!({"resource": PARAMETER_LIST}));
    assert_eq!(header, json!({"status": 200, "totalCount": 9}));
    let paths: Vec<&str> = list.as_array().unwrap().iter().map(|entry| entry["path"].as_str().unwrap()).collect();
    assert_eq!(paths, [
        "inputs/matrix/in1-read-1/source", "inputs/matrix/in1-read-1/state", "inputs/matrix/in1-read-1/level_db",
        "inputs/matrix/in2-read-1/source", "inputs/matrix/in2-read-1/state", "inputs/matrix/in2-read-1/level_db",
        "matrix/gain", "matrix/mute", "matrix/zone",
    ]);
    assert_eq!((list[1]["value"].clone(), list[1]["group"].clone(), list[1]["readOnly"].clone()), (json!("null"), json!("input"), json!(true)));
    // a value that was never reported is null, never a made-up one
    assert_eq!(list[2]["value"], Value::Null);
    assert_eq!((list[6]["group"].clone(), list[6]["readOnly"].clone(), list[8]["group"].clone()), (json!("parameter"), json!(false), json!("numbered control")));
    // the list holds the same names as the values do
    let mut listed: Vec<&str> = paths.clone();
    listed.sort_unstable();
    let held: Vec<&str> = only.devices[&device].parameters.iter().map(|parameter| parameter.path.as_str()).collect();
    assert_eq!(listed, held);
}

#[test]
fn the_parameter_list_is_given_in_pages() {
    let (mut only, device) = tree_node();
    let (header, page) = got(&mut only, device, json!({"resource": PARAMETER_LIST, "offset": 6, "limit": 2}));
    assert_eq!(header["totalCount"], 9);
    let paths: Vec<&str> = page.as_array().unwrap().iter().map(|entry| entry["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["matrix/gain", "matrix/mute"]);
    // past the end: an empty page, with the count
    let (header, page) = got(&mut only, device, json!({"resource": PARAMETER_LIST, "offset": 40, "limit": 2}));
    assert_eq!((header["status"].clone(), header["totalCount"].clone(), page), (json!(200), json!(9), json!([])));
    assert_eq!(got(&mut only, device, json!({"resource": PARAMETER_LIST, "offset": -1})).0, json!({"status": 400}));
    // every page together is the whole list
    let whole = got(&mut only, device, json!({"resource": PARAMETER_LIST})).1;
    let mut joined = Vec::new();
    for offset in (0..9).step_by(4) {
        joined.extend(got(&mut only, device, json!({"resource": PARAMETER_LIST, "offset": offset, "limit": 4, "mutualEncoding": "ASCII"})).1.as_array().unwrap().clone());
    }
    assert_eq!(Value::Array(joined), whole);
    let listed = got(&mut only, device, json!({"resource": "ResourceList"})).1;
    assert_eq!(listed[2], json!({"resource": PARAMETER_LIST, "canPaginate": true, "encodings": ["ASCII", "Mcoded7"]}));
}

/// Why: `State` is a standard resource with another meaning; ours is `X-State`, and a Tap of before still asks by the old name.
#[test]
fn the_values_have_the_new_name_and_the_name_of_before_is_still_answered() {
    let mut only = node("aaaa");
    let device = *only.devices.keys().next().unwrap();
    only.changed("faders/1/level", &json!(-3.0));
    let listed = got(&mut only, device, json!({"resource": "ResourceList"})).1;
    let names: Vec<&str> = listed.as_array().unwrap().iter().map(|entry| entry["resource"].as_str().unwrap()).collect();
    assert_eq!(names, ["DeviceInfo", "X-State", "X-ParameterList", "X-Blocks"]);
    let now = got(&mut only, device, json!({"resource": "X-State"}));
    assert_eq!(now.1["parameters"]["faders/1/level"], -3.0);
    assert_eq!(got(&mut only, device, json!({"resource": "State"})), now);
    for (resource, status, set_count) in [("X-State", 200, 1), ("State", 200, 1), ("X-Blocks", 404, 0)] {
        let body = midi2::plain(&json!({"parameters": {"faders/1/level": -9.0}}).to_string());
        let (out, sets) = ask(&mut only, kind::SET, device, midi2::property_data(1, &json!({"resource": resource}).to_string(), &body).remove(0));
        assert_eq!((midi2::property_of(&out[0].data).unwrap().header, sets.len()), (json!({"status": status}).to_string().into_bytes(), set_count), "{resource}");
    }
    let start = |resource: Value| json!({"command": "start", "resource": resource}).to_string();
    let status = |only: &mut Node, header: String| serde_json::from_slice::<Value>(&midi2::property_of(&ask(only, kind::SUBSCRIPTION, device, midi2::property_data(1, &header, &[]).remove(0)).0[0].data).unwrap().header).unwrap()["status"].clone();
    assert_eq!(status(&mut only, start(json!("State"))), 200);
    assert_eq!(status(&mut only, start(json!("X-State"))), 200);
    assert_eq!(status(&mut only, start(json!("X-Blocks"))), 404);
    assert_eq!(status(&mut only, json!({"command": "start"}).to_string()), 200);
}

/// Why: a client that says ever new identifiers must not fill the memory (tools issue 41).
#[test]
fn what_is_held_of_others_has_a_limit() {
    let mut only = node("aaaa");
    let device = *only.devices.keys().next().unwrap();
    let from = |source: u32, kind_byte: u8, data: Vec<u8>| midi2::encode(&Envelope { kind: kind_byte, source, destination: device, data });
    // discovery replies from ever new devices
    let identity = midi2::identity_data(Identity { manufacturer: 1, family: 2, model: 3, revision: 4 }, true);
    for source in 0..(MOST_HEARD as u32 + 300) {
        only.received("p", &from(source + 16, kind::DISCOVERY_REPLY, identity.clone()));
    }
    assert_eq!((only.heard.len(), only.heard_order.len()), (MOST_HEARD, MOST_HEARD));
    assert!(!only.heard.contains_key(&16) && only.heard.contains_key(&(MOST_HEARD as u32 + 300 + 15)));
    // followers of one device
    let start = midi2::property_data(1, &json!({"command": "start", "resource": STATE}).to_string(), &[]).remove(0);
    let mut statuses = Vec::new();
    for source in 0..(MOST_FOLLOWERS as u32 + 2) {
        let (out, _) = only.received("p", &from(source + 16, kind::SUBSCRIPTION, start.clone()));
        statuses.push(serde_json::from_slice::<Value>(&midi2::property_of(&midi2::decode(&out[0]).unwrap().data).unwrap().header).unwrap()["status"].clone());
    }
    assert_eq!((statuses[MOST_FOLLOWERS - 1].clone(), statuses[MOST_FOLLOWERS].clone(), only.subscribers[&device].len()), (json!(200), json!(429), MOST_FOLLOWERS));
    // first chunks of messages that never end
    let first = midi2::property_data(1, "{}", &[0; 600]).remove(0);
    for source in 0..(MOST_GATHERINGS as u32 * 3) {
        only.received("p", &from(source + 16, kind::SET, first.clone()));
    }
    assert_eq!(only.parts.len(), MOST_GATHERINGS);
}

fn ask(only: &mut Node, kind_byte: u8, destination: u32, data: Vec<u8>) -> (Vec<Envelope>, Sets) {
    let (out, sets) = only.received("p", &midi2::encode(&Envelope { kind: kind_byte, source: 5, destination, data }));
    (out.iter().map(|bytes| midi2::decode(bytes).unwrap()).collect(), sets)
}

#[test]
fn what_cannot_be_done_is_refused() {
    let mut only = node("aaaa");
    let device = *only.devices.keys().next().unwrap();
    // process inquiry is not supported
    let (out, _) = ask(&mut only, 0x40, device, Vec::new());
    assert_eq!((out[0].kind, out[0].data[0], out[0].data[1], out[0].data.len()), (kind::NEGATIVE_ACKNOWLEDGE, 0x40, midi2::status::NOT_SUPPORTED, 10));
    assert!(ask(&mut only, 0x40, EVERYONE, Vec::new()).0.is_empty());
    // the second chunk with no first
    let second = midi2::property_data(1, "{}", &[0; 600]).remove(1);
    let (out, _) = ask(&mut only, kind::SET, device, second);
    assert_eq!((out[0].kind, out[0].data[1]), (kind::NEGATIVE_ACKNOWLEDGE, midi2::status::CHUNKS_OUT_OF_SEQUENCE));
}

#[test]
fn a_set_in_mcoded7_is_applied_and_an_unknown_encoding_is_refused() {
    let mut only = node("aaaa");
    let device = *only.devices.keys().next().unwrap();
    let body = midi2::to_mcoded7(json!({"parameters": {"faders/1/level": -9.0}}).to_string().as_bytes());
    let mut send = |encoding: &str| {
        let header = json!({"resource": STATE, "mutualEncoding": encoding}).to_string();
        let (out, sets) = ask(&mut only, kind::SET, device, midi2::property_data(1, &header, &body).remove(0));
        (midi2::property_of(&out[0].data).unwrap().header, sets.len())
    };
    assert_eq!(send("Mcoded7"), (br#"{"status":200}"#.to_vec(), 1));
    assert_eq!(send("zlib+Mcoded7"), (br#"{"status":415}"#.to_vec(), 0));
}

#[test]
fn a_collision_gives_the_device_a_new_identifier() {
    let mut only = node("aaaa");
    let device = *only.devices.keys().next().unwrap();
    let other = midi2::identity_data(Identity { manufacturer: 9, ..Default::default() }, false);
    let (out, _) = only.received("p", &midi2::encode(&Envelope { kind: kind::DISCOVERY, source: device, destination: EVERYONE, data: other }));
    assert_eq!(midi2::decode(&out[0]).unwrap().kind, kind::INVALIDATE);
    assert!(!only.devices.contains_key(&device));
    assert_eq!(only.devices.len(), 1);
}

#[test]
fn a_tap_that_left_is_followed_again_when_it_returns() {
    let (mut first, mut second) = (node("aaaa"), node("bbbb"));
    let inquiry = first.discovery();
    talk(&mut first, &mut second, vec![inquiry.clone()]);
    first.gone("p");
    assert!(first.heard.is_empty() && first.following.is_empty());
    let mut again = node("bbbb");
    talk(&mut first, &mut again, vec![inquiry]);
    assert!(!again.changed("faders/1/level", &json!(-20.0)).is_empty());
}

#[test]
fn a_stopping_tap_is_forgotten_by_its_peer() {
    let (mut first, mut second) = (node("aaaa"), node("bbbb"));
    let inquiry = first.discovery();
    talk(&mut first, &mut second, vec![inquiry]);
    assert_eq!(first.heard.len(), 1);
    for message in second.farewell() {
        first.received("p", &message);
    }
    assert!(first.heard.is_empty() && first.following.is_empty());
}

#[test]
fn the_resource_list_carries_the_schema_of_the_state() {
    let only = node("aaaa");
    let channel = only.devices.values().next().unwrap();
    let (_, body) = only.get(channel, "ResourceList", "ASCII");
    let list: Value = serde_json::from_slice(&body).unwrap();
    let level = &list[1]["schema"]["properties"]["parameters"]["properties"]["faders/1/level"];
    assert_eq!((level["type"].as_str(), level["minimum"].as_f64(), level["maximum"].as_f64(), level["multipleOf"].as_f64()), (Some("number"), Some(-80.0), Some(15.0), Some(0.5)));
}

#[test]
fn the_blocks_of_a_module_are_listed_and_served_in_both_encodings() {
    wbs_plugin::blocks::declare(r#"{"format": 1, "devices": [{"device": "T1", "title": "Test", "blocks": [{"id": "level", "label": "LEVEL", "role": "gain", "parameters": ["faders/N/level"]}], "connections": []}]}"#);
    let only = node("aaaa");
    let channel = only.devices.values().next().unwrap();
    let (_, body) = only.get(channel, "ResourceList", "ASCII");
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()[3]["resource"], "X-Blocks");
    let (_, plain) = only.get(channel, "X-Blocks", "ASCII");
    let (_, packed) = only.get(channel, "X-Blocks", "Mcoded7");
    assert_eq!(midi2::from_mcoded7(&packed), plain);
    assert!(serde_json::from_slice::<Value>(&plain).unwrap()["blocks"][0]["name"].as_str().unwrap().starts_with("T1/level"));
}

#[test]
fn a_changed_list_of_parameters_is_said_to_the_followers() {
    let level = || Parameter::number("faders", "faders/1/level", "LEVEL", -80.0, 15.0, "dB", 0.5).read("/a", "/b").write("/a", "$v");
    let mut only = node("aaaa");
    let device = *only.devices.keys().next().unwrap();
    let start = midi2::property_data(1, &json!({"command": "start", "resource": "State"}).to_string(), &[]).remove(0);
    ask(&mut only, kind::SUBSCRIPTION, device, start);
    // the same list laid again says nothing
    assert!(only.lay([level()].into_iter()).is_empty());
    let notices = only.lay([level(), Parameter::boolean("faders", "faders/1/mute", "MUTE").read("/a", "/c")].into_iter());
    assert_eq!(notices.len(), 1);
    let notice = midi2::decode(&notices[0]).unwrap();
    assert_eq!((notice.kind, notice.source, notice.destination), (kind::SUBSCRIPTION, device, 5));
    let header: Value = serde_json::from_slice(&midi2::property_of(&notice.data).unwrap().header).unwrap();
    assert_eq!(header, json!({"command": "notify", "subscribeId": "state"}));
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
