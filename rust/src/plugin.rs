// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin of MIDI (Musical Instrument Digital Interface): it plugs in /api/midi and /api/midi/analyzer, declares its parameters (IS-07, IS-12, ST 2138,
//! the API (Application Programming Interface) card) and starts its worker.
//!
//! Why a separate file: the connection to the Tap host is one job, apart from the layer. Used by the Tap host
//! (plug, through lib.rs) and by the test below.

use wbs_plugin::reply::loads_object;
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// The MIDI plugin. Why: the host calls it for its name, devices, start and routes.
struct Midi;

/// The plugin contract of MIDI.
impl Plugin for Midi {
    wbs_plugin::endpoints!();
    /// Gives the plugin's name. Why: the host lists it.
    fn name(&self) -> &'static str {
        "midi"
    }
    /// Gives the layer and the analyzer as devices. Why: GET /api/plugins, IS-12 and ST 2138 show them.
    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }
    /// Starts the worker. Why: the host starts each plugin once.
    fn start(&self) {
        crate::start();
        crate::bucket_midi::start();
        crate::midi2_api::start();
    }
    /// Answers GET /api/midi and /api/midi/analyzer. Why: the faces poll them.
    fn get(&self, path: &str, query: &str) -> Option<RouteResult> {
        match path {
            "/api/midi" => Some(Ok(json_reply(&crate::status()))),
            "/api/midi/buckets" => Some(Ok(json_reply(&crate::bucket_midi::status()))),
            "/api/midi2" => Some(Ok(json_reply(&crate::midi2_api::status()))),
            "/api/midi2/log" => Some(Ok(json_reply(&crate::midi2_api::log(query)))),
            "/api/midi/analyzer" => Some(Ok(json_reply(&crate::analyzer_status(query)))),
            _ => None,
        }
    }
    /// Answers POST /api/midi and /api/midi/analyzer. Why: the faces and the parameters set them.
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        match path {
            "/api/midi" => Some(loads_object(body).and_then(|request| crate::control(&request)).map(|reply| json_reply(&reply))),
            "/api/midi/buckets" => Some(loads_object(body).map(|request| json_reply(&crate::bucket_midi::control(&request)))),
            "/api/midi2" => Some(loads_object(body).and_then(|request| crate::midi2_api::control(&request)).map(|answer| json_reply(&answer))),
            "/api/midi/analyzer" => Some(loads_object(body).and_then(|request| crate::analyzer::control(&request)).map(|reply| json_reply(&reply))),
            _ => None,
        }
    }
}

/// Plugs MIDI into the host, with its parameters. Why: the Tap host calls it when it starts.
pub fn plug() {
    wbs_plugin::register(&Midi);
    wbs_plugin::params::declare(params());
}

/// Gives the layer's settings and the analyzer's keys, as parameters.
///
/// Why: IS-07, IS-12, ST 2138 and the API card read and set them.
pub fn params() -> Vec<wbs_plugin::params::Parameter> {
    use wbs_plugin::params::Parameter;
    const PLUGIN: &str = "midi";
    const LAYER_PATH: &str = "/api/midi";
    const ANALYZER_PATH: &str = "/api/midi/analyzer";
    const BUCKETS_PATH: &str = "/api/midi/buckets";
    vec![
        Parameter::boolean(PLUGIN, "midi/buckets/send", "BUCKET MIDI · SEND").read(BUCKETS_PATH, "/send").write(BUCKETS_PATH, r#"{"send": $v}"#),
        Parameter::boolean(PLUGIN, "midi/buckets/receive", "BUCKET MIDI · RECEIVE").read(BUCKETS_PATH, "/receive").write(BUCKETS_PATH, r#"{"receive": $v}"#),
        Parameter::boolean(PLUGIN, "midi/on", "MIDI · ON").read(LAYER_PATH, "/on").write(LAYER_PATH, r#"{"on": $v}"#),
        Parameter::options(PLUGIN, "midi/map", "MIDI · MAP", &["cc", "hui"]).read(LAYER_PATH, "/map").write(LAYER_PATH, r#"{"map": $v}"#),
        Parameter::number(PLUGIN, "midi/bank", "MIDI · BANK", 1.0, (crate::map::CHANNELS - 7) as f64, "CH", 8.0).read(LAYER_PATH, "/bank").write(LAYER_PATH, r#"{"bank": $v}"#),
        Parameter::text(PLUGIN, "midi/in", "MIDI · INPUT").read(LAYER_PATH, "/in").write(LAYER_PATH, r#"{"in": $v}"#),
        Parameter::text(PLUGIN, "midi/out", "MIDI · OUTPUT").read(LAYER_PATH, "/out").write(LAYER_PATH, r#"{"out": $v}"#),
        Parameter::boolean(PLUGIN, "midi/analyzer/pause", "MIDI ANALYZER · PAUSE").read(ANALYZER_PATH, "/paused").write(ANALYZER_PATH, r#"{"pause": $v}"#),
        Parameter::action(PLUGIN, "midi/analyzer/clear", "MIDI ANALYZER · CLEAR").write(ANALYZER_PATH, r#"{"clear": true}"#),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    /// Each parameter reads a value, and its body parses.
    fn every_parameter_reads_a_value_and_its_body_parses() {
        let status = crate::status();
        let analyzer_reply = crate::analyzer::snapshot(u64::MAX);
        let buckets = crate::bucket_midi::status();
        for parameter in super::params() {
            if let Some((path, pointer)) = &parameter.get {
                let reply = if path == "/api/midi" { &status } else if path == "/api/midi/buckets" { &buckets } else { &analyzer_reply };
                assert!(reply.pointer(pointer).is_some(), "{} reads nothing at {pointer}", parameter.path);
            }
            let probe = match &parameter.kind {
                wbs_plugin::params::Kind::Text | wbs_plugin::params::Kind::Enum(_) => serde_json::json!("cc"),
                wbs_plugin::params::Kind::Bool => serde_json::json!(true),
                _ => serde_json::json!(1),
            };
            parameter.body(&probe).unwrap_or_else(|body_error| panic!("{body_error}"));
        }
    }

    #[test]
    /// The BANK range ends where Configuration::apply ends it (CHANNELS - 7 = 121).
    ///
    /// Why: the face and POST /api/midi set banks up to 121; a smaller declared range shows them out of range.
    fn bank_range_ends_where_configuration_ends_it() {
        let parameter = super::params().into_iter().find(|parameter| parameter.path == "midi/bank").expect("midi/bank");
        let wbs_plugin::params::Kind::Number { min, max, step, .. } = parameter.kind else { panic!("midi/bank is not a number") };
        assert_eq!((min, max, step), (1.0, (crate::map::CHANNELS - 7) as f64, 8.0));
        assert!(parameter.body(&serde_json::json!(121)).is_ok(), "bank 121 must be accepted");
    }
}
