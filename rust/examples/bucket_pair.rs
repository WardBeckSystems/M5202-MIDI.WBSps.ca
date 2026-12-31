// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! One side of a bucket MIDI pair, with two small modules and no Tap. Run it twice:
//! `bucket_pair aaaa change` and `bucket_pair bbbb` — the second follows the first.

use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;
use wbs_plugin::params::{self, Parameter};
use wbs_plugin::{json_reply, Plugin, RouteResult};

static STATE: Mutex<Option<Value>> = Mutex::new(None);

fn state() -> Value {
    STATE.lock().unwrap().get_or_insert_with(|| json!({"level": 0.0, "label": ""})).clone()
}

struct Demo;

impl Plugin for Demo {
    fn name(&self) -> &'static str {
        "faders"
    }
    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
        (path == "/api/demo").then(|| Ok(json_reply(&state())))
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        (path == "/api/demo").then(|| {
            let mut now = state();
            if let Ok(Value::Object(change)) = serde_json::from_str(body) {
                for (key, value) in change {
                    now[key] = value;
                }
            }
            *STATE.lock().unwrap() = Some(now.clone());
            Ok(json_reply(&now))
        })
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let identifier = arguments.next().unwrap_or_else(|| "aaaa".into());
    let change = arguments.next().is_some();
    wbs_plugin::register(&Demo);
    let parameter = |made: Parameter, key: &str| made.read("/api/demo", format!("/{key}")).write("/api/demo", format!("{{\"{key}\": $v}}"));
    params::declare(vec![
        parameter(Parameter::number("faders", "faders/1/level", "LEVEL", -80.0, 15.0, "dB", 0.5), "level"),
        parameter(Parameter::text("faders", "faders/1/label", "LABEL"), "label"),
    ]);
    params::refresh(None);
    std::thread::spawn(|| loop {
        params::refresh(None);
        std::thread::sleep(Duration::from_millis(100));
    });
    let second_version = std::env::var_os("MIDI2").is_some();
    std::thread::spawn(move || if second_version { wbs_midi::midi2_api::run_as(identifier).unwrap() } else { wbs_midi::bucket_midi::run_as(identifier).unwrap() });
    if change {
        std::thread::sleep(Duration::from_secs(14));
        params::set("faders/1/level", &json!(-12.5)).unwrap();
        params::set("faders/1/label", &json!("HOST")).unwrap();
    }
    std::thread::sleep(Duration::from_secs(if change { 5 } else { 20 }));
    println!("{}", state());
}
