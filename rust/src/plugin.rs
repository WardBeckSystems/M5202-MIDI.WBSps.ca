// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin of MIDI: it plugs in /api/midi and /api/midi/analyzer, declares its parameters (IS-07, IS-12, ST 2138,
//! the API card) and starts its worker.
//!
//! Why a separate file: the connection to the Tap host is one job, apart from the layer. Used by the Tap host
//! (plug, through lib.rs) and by the test below.

use wbs_plugin::reply::loads_obj;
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
            "/api/midi" => Some(loads_obj(body).and_then(|d| crate::control(&d)).map(|v| json_reply(&v))),
            "/api/midi/buckets" => Some(loads_obj(body).map(|request| json_reply(&crate::bucket_midi::control(&request)))),
            "/api/midi2" => Some(loads_obj(body).and_then(|request| crate::midi2_api::control(&request)).map(|answer| json_reply(&answer))),
            "/api/midi/analyzer" => Some(loads_obj(body).and_then(|d| crate::analyzer::control(&d)).map(|v| json_reply(&v))),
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
pub fn params() -> Vec<wbs_plugin::params::Param> {
    use wbs_plugin::params::Param;
    const M: &str = "midi";
    const A: &str = "/api/midi";
    const Z: &str = "/api/midi/analyzer";
    const BUCKETS: &str = "/api/midi/buckets";
    vec![
        Param::boolean(M, "midi/buckets/send", "BUCKET MIDI · SEND").read(BUCKETS, "/send").write(BUCKETS, r#"{"send": $v}"#),
        Param::boolean(M, "midi/buckets/receive", "BUCKET MIDI · RECEIVE").read(BUCKETS, "/receive").write(BUCKETS, r#"{"receive": $v}"#),
        Param::boolean(M, "midi/on", "MIDI · ON").read(A, "/on").write(A, r#"{"on": $v}"#),
        Param::options(M, "midi/map", "MIDI · MAP", &["cc", "hui"]).read(A, "/map").write(A, r#"{"map": $v}"#),
        Param::number(M, "midi/bank", "MIDI · BANK", 1.0, (crate::map::CHANNELS - 7) as f64, "CH", 8.0).read(A, "/bank").write(A, r#"{"bank": $v}"#),
        Param::text(M, "midi/in", "MIDI · INPUT").read(A, "/in").write(A, r#"{"in": $v}"#),
        Param::text(M, "midi/out", "MIDI · OUTPUT").read(A, "/out").write(A, r#"{"out": $v}"#),
        Param::boolean(M, "midi/analyzer/pause", "MIDI ANALYZER · PAUSE").read(Z, "/paused").write(Z, r#"{"pause": $v}"#),
        Param::action(M, "midi/analyzer/clear", "MIDI ANALYZER · CLEAR").write(Z, r#"{"clear": true}"#),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    /// Each parameter reads a value, and its body parses.
    fn every_parameter_reads_a_value_and_its_body_parses() {
        let st = crate::status();
        let an = crate::analyzer::snapshot(u64::MAX);
        for p in super::params() {
            if let Some((path, ptr)) = &p.get {
                let buckets = crate::bucket_midi::status();
                let v = if path == "/api/midi" { &st } else if path == "/api/midi/buckets" { &buckets } else { &an };
                assert!(v.pointer(ptr).is_some(), "{} reads nothing at {ptr}", p.path);
            }
            let probe = match &p.kind {
                wbs_plugin::params::Kind::Text | wbs_plugin::params::Kind::Enum(_) => serde_json::json!("cc"),
                wbs_plugin::params::Kind::Bool => serde_json::json!(true),
                _ => serde_json::json!(1),
            };
            p.body(&probe).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    #[test]
    /// The BANK range ends where Conf::apply ends it (CHANNELS - 7 = 121).
    ///
    /// Why: the face and POST /api/midi set banks up to 121; a smaller declared range shows them out of range.
    fn bank_range_ends_where_conf_ends_it() {
        let p = super::params().into_iter().find(|p| p.path == "midi/bank").expect("midi/bank");
        let wbs_plugin::params::Kind::Number { min, max, step, .. } = p.kind else { panic!("midi/bank is not a number") };
        assert_eq!((min, max, step), (1.0, (crate::map::CHANNELS - 7) as f64, 8.0));
        assert!(p.body(&serde_json::json!(121)).is_ok(), "bank 121 must be accepted");
    }
}
