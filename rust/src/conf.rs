// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings of the MIDI layer (ON, MAP, BANK, INPUT, OUTPUT) and their file midi.json, beside the Tap's log.
//!
//! Why a separate file: the settings and their checks are one job, apart from the conversions and the ports. Used by
//! lib.rs (the API, the state), layer.rs and worker.rs (the settings that they follow).

use crate::map::{Map, CHANNELS};
use serde_json::{json, Map as Obj, Value};

/// The settings of the MIDI layer.
///
/// Why: the API, the worker and the conversions all follow them. A change makes the worker attach the ports again.
#[derive(Clone, Debug, PartialEq)]
pub struct Conf {
    pub on: bool,
    pub map: Map,
    /// The first console channel that the map reaches.
    pub bank: usize,
    /// "*" each port, "" none (the Tap's own only), else a port's name.
    pub input: String,
    /// "" the Tap's own only, else a port's name.
    pub output: String,
}

/// Gives the default settings: off, WBS CC, bank 1, each input, no output beside the Tap's own.
impl Default for Conf {
    fn default() -> Self {
        Conf { on: false, map: Map::Cc, bank: 1, input: "*".into(), output: String::new() }
    }
}

/// The JSON forms and the checks of the settings.
impl Conf {
    /// Gives the settings as JSON, as midi.json and the API keep them. Why: the save writes it.
    fn json(&self) -> Value {
        json!({"on": self.on, "map": self.map.key(), "bank": self.bank, "in": self.input, "out": self.output})
    }
    /// Gives the settings from JSON. A bad or missing value keeps its default. Why: the load reads midi.json with it.
    fn from_json(v: &Value) -> Conf {
        let d = Conf::default();
        Conf {
            on: v["on"].as_bool().unwrap_or(d.on),
            map: v["map"].as_str().and_then(Map::of).unwrap_or(d.map),
            bank: v["bank"].as_u64().map(|b| b as usize).filter(|b| (1..=CHANNELS - 7).contains(b)).unwrap_or(d.bank),
            input: v["in"].as_str().map(Into::into).unwrap_or(d.input),
            output: v["out"].as_str().map(Into::into).unwrap_or(d.output),
        }
    }
    /// Gives these settings with a POST's settings on them. An Err names the first bad setting, and nothing changes.
    ///
    /// Why: POST /api/midi must refuse a bad setting as a whole.
    pub fn apply(&self, d: &Obj<String, Value>) -> Result<Conf, String> {
        let mut c = self.clone();
        if let Some(v) = d.get("on") {
            c.on = v.as_bool().ok_or("on: true | false")?;
        }
        if let Some(v) = d.get("map") {
            c.map = v.as_str().and_then(Map::of).ok_or("map: \"cc\" | \"hui\"")?;
        }
        if let Some(v) = d.get("bank") {
            c.bank = v.as_u64().map(|b| b as usize).filter(|b| (1..=CHANNELS - 7).contains(b)).ok_or(format!("bank: the first channel, 1-{}", CHANNELS - 7))?;
        }
        if let Some(v) = d.get("in") {
            c.input = v.as_str().ok_or("in: \"*\" (every port), \"\" (the Tap's own) or a port's name")?.to_string();
        }
        if let Some(v) = d.get("out") {
            c.output = v.as_str().ok_or("out: \"\" (the Tap's own) or a port's name")?.to_string();
        }
        Ok(c)
    }
}

/// Gives the path of the settings file: WBS_MIDI_FILE, else midi.json beside the Tap's log.
///
/// Why: the save and the load use the same file. A test can point it elsewhere.
fn save_path() -> std::path::PathBuf {
    std::env::var("WBS_MIDI_FILE").map(Into::into).unwrap_or_else(|_| wbs_log::log_path().with_file_name("midi.json"))
}
/// Gives the saved settings, or the defaults. Why: the state loads them on its first use.
pub(crate) fn load() -> Conf {
    std::fs::read_to_string(save_path()).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| Conf::from_json(&v)).unwrap_or_default()
}
/// Writes the settings. A failure is ignored. Why: the settings must stay after the Tap restarts.
pub(crate) fn save(c: &Conf) {
    let _ = std::fs::write(save_path(), c.json().to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_apply_and_refuse() {
        let c = Conf::default();
        let ok: Obj<String, Value> = serde_json::from_value(json!({"on": true, "map": "hui", "bank": 9, "in": "KB", "out": ""})).unwrap();
        let n = c.apply(&ok).unwrap();
        assert_eq!((n.on, n.map, n.bank, n.input.as_str()), (true, Map::Hui, 9, "KB"));
        for bad in [json!({"map": "mcu"}), json!({"bank": 122}), json!({"bank": 0}), json!({"on": "yes"}), json!({"in": 3})] {
            assert!(c.apply(bad.as_object().unwrap()).is_err(), "{bad}");
        }
        assert_eq!(Conf::from_json(&n.json()), n);
        assert_eq!(Conf::from_json(&json!({"bank": 41})).bank, 41, "CH 41-48");
        assert_eq!(Conf::from_json(&json!({"bank": 121})).bank, 121, "CH 121-128");
        assert_eq!(Conf::from_json(&json!({"bank": 122})).bank, 1, "past CH 121-128");
    }
}
