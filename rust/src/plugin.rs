// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MIDI plugs in /api/midi and /api/midi/analyzer, declares its parameters (IS-07, IS-12, ST 2138, the API card) and
//! starts its worker.

use wbs_plugin::reply::loads_obj;
use wbs_plugin::{json_reply, Plugin, RouteResult};

struct Midi;

impl Plugin for Midi {
    wbs_plugin::endpoints!();
    fn name(&self) -> &'static str {
        "midi"
    }
    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }
    fn start(&self) {
        crate::start();
    }
    fn get(&self, path: &str, query: &str) -> Option<RouteResult> {
        match path {
            "/api/midi" => Some(Ok(json_reply(&crate::status()))),
            "/api/midi/analyzer" => Some(Ok(json_reply(&crate::analyzer_status(query)))),
            _ => None,
        }
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        match path {
            "/api/midi" => Some(loads_obj(body).and_then(|d| crate::control(&d)).map(|v| json_reply(&v))),
            "/api/midi/analyzer" => Some(loads_obj(body).and_then(|d| crate::analyzer::control(&d)).map(|v| json_reply(&v))),
            _ => None,
        }
    }
}

/// Plug MIDI into the host.
pub fn plug() {
    wbs_plugin::register(&Midi);
    wbs_plugin::params::declare(params());
}

/// The layer's settings and the analyzer's keys, as parameters.
pub fn params() -> Vec<wbs_plugin::params::Param> {
    use wbs_plugin::params::Param;
    const M: &str = "midi";
    const A: &str = "/api/midi";
    const Z: &str = "/api/midi/analyzer";
    vec![
        Param::boolean(M, "midi/on", "MIDI · ON").read(A, "/on").write(A, r#"{"on": $v}"#),
        Param::options(M, "midi/map", "MIDI · MAP", &["cc", "hui"]).read(A, "/map").write(A, r#"{"map": $v}"#),
        Param::number(M, "midi/bank", "MIDI · BANK", 1.0, 17.0, "CH", 8.0).read(A, "/bank").write(A, r#"{"bank": $v}"#),
        Param::text(M, "midi/in", "MIDI · INPUT").read(A, "/in").write(A, r#"{"in": $v}"#),
        Param::text(M, "midi/out", "MIDI · OUTPUT").read(A, "/out").write(A, r#"{"out": $v}"#),
        Param::boolean(M, "midi/analyzer/pause", "MIDI ANALYZER · PAUSE").read(Z, "/paused").write(Z, r#"{"pause": $v}"#),
        Param::action(M, "midi/analyzer/clear", "MIDI ANALYZER · CLEAR").write(Z, r#"{"clear": true}"#),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_parameter_reads_a_value_and_its_body_parses() {
        let st = crate::status();
        let an = crate::analyzer::snapshot(u64::MAX);
        for p in super::params() {
            if let Some((path, ptr)) = &p.get {
                let v = if path == "/api/midi" { &st } else { &an };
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
}
