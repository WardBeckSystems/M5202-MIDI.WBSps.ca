// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The device side of the first run of the UMP (Universal MIDI (Musical Instrument Digital Interface) Packet) port
//! (test/ump): the Tap's own port code on the ALSA (Advanced Linux Sound Architecture) sequencer of this computer, with
//! one console channel behind it and no Tap.
//!
//! `ump_first_run <client name>`: the client name must not start with "WBS2 ", so that a running Tap does not join it
//! (test/ump/run.sh gives "WBS XTM MIDI UMP TEST <number>", which a Tap takes for one of its own and leaves alone).
//! Each console value that arrives is printed as `console {…}`; a line `pan <value>` on standard input moves the
//! console's PAN of channel 1, which the layer then sends out.

use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::Mutex;
use wbs_plugin::params::Parameter;
use wbs_plugin::{json_reply, Plugin, RouteResult};

static CHANNEL: Mutex<Option<Value>> = Mutex::new(None);

fn channel() -> Value {
    CHANNEL.lock().unwrap().get_or_insert_with(|| json!({"ch": 1, "level_db": 0.0, "pan": 0.0, "on": true})).clone()
}

/// A console of one channel: POST /api/faders takes a value as the FADERS bucket does, GET gives the channel.
struct Console;

impl Plugin for Console {
    fn name(&self) -> &'static str {
        "faders"
    }
    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
        (path == "/api/faders").then(|| Ok(json_reply(&json!({"channels": [channel()]}))))
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        (path == "/api/faders").then(|| {
            let mut now = channel();
            if let Ok(Value::Object(change)) = serde_json::from_str(body) {
                println!("console {}", Value::Object(change.clone()));
                for (key, value) in change.into_iter().filter(|(key, _)| key != "ch") {
                    now[key] = value;
                }
            }
            *CHANNEL.lock().unwrap() = Some(now.clone());
            Ok(json_reply(&json!({"channels": [now]})))
        })
    }
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| format!("WBS XTM MIDI UMP TEST {}", std::process::id()));
    assert!(!name.starts_with("WBS2 "), "a running Tap joins every client whose name starts with WBS2");
    std::env::set_var("WBS_MIDI2_UMP", "1");
    wbs_plugin::register(&Console);
    let read = |parameter: Parameter, key: &str| parameter.read("/api/faders", format!("/channels/0/{key}"));
    wbs_midi::midi2_api::lay(vec![
        read(Parameter::number("faders", "faders/1/level", "FADERS 1 · LEVEL", -80.0, 15.0, "dB", 0.5), "level_db").write("/api/faders", r#"{"ch": 1, "level_db": $v}"#),
        read(Parameter::number("faders", "faders/1/pan", "FADERS 1 · PAN", -1.0, 1.0, "", 0.0), "pan").write("/api/faders", r#"{"ch": 1, "pan": $v}"#),
    ]);
    // the layer on, with the WBS (Ward-Beck Systems) CC (control change) map: it is what turns a control change into a move of the console
    // (no input and no output of this computer is chosen: only the packet port moves this console)
    let on: serde_json::Map<String, Value> = serde_json::from_str(r#"{"on": true, "map": "cc", "bank": 1, "in": "no input", "out": ""}"#).unwrap();
    println!("layer {}", wbs_midi::control(&on).map_or_else(|error| error, |status| status["on"].to_string()));
    wbs_midi::start();
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Some(pan) = line.strip_prefix("pan ").and_then(|text| text.trim().parse::<f64>().ok()) {
                let mut now = channel();
                now["pan"] = json!(pan);
                *CHANNEL.lock().unwrap() = Some(now);
                println!("moved pan {pan}");
            }
        }
    });
    println!("port {name}");
    match wbs_midi::midi2_api::run_named(format!("{:08x}", std::process::id()), name) {
        Ok(()) => println!("stopped"),
        Err(error) => println!("failed {error}"),
    }
}
