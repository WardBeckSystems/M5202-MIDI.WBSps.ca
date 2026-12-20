// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings of the MIDI (Musical Instrument Digital Interface) layer (ON, MAP, BANK, INPUT, OUTPUT) and their file midi.json, beside the Tap's log.
//!
//! Why a separate file: the settings and their checks are one job, apart from the conversions and the ports. Used by
//! lib.rs (the API (Application Programming Interface), the state), layer.rs and worker.rs (the settings that they follow).

use crate::map::{Map, CHANNELS};
use serde_json::{json, Map as JsonObject, Value};

/// The settings of the MIDI layer.
///
/// Why: the API, the worker and the conversions all follow them. A change makes the worker attach the ports again.
#[derive(Clone, Debug, PartialEq)]
pub struct Configuration {
    pub on: bool,
    pub map: Map,
    /// The first console channel that the map reaches.
    pub bank: usize,
    /// "*" each port, "" none (the Tap's own only), else a port's name.
    pub input: String,
    /// "" the Tap's own only, else a port's name.
    pub output: String,
}

/// Gives the default settings: off, WBS (Ward-Beck Systems) CC (Control Change), bank 1, each input, no output beside the Tap's own.
impl Default for Configuration {
    fn default() -> Self {
        Configuration { on: false, map: Map::Cc, bank: 1, input: "*".into(), output: String::new() }
    }
}

/// The JSON (JavaScript Object Notation) forms and the checks of the settings.
impl Configuration {
    /// Gives the settings as JSON, as midi.json and the API keep them. Why: the save writes it.
    fn json(&self) -> Value {
        json!({"on": self.on, "map": self.map.key(), "bank": self.bank, "in": self.input, "out": self.output})
    }
    /// Gives the settings from JSON. A bad or missing value keeps its default. Why: the load reads midi.json with it.
    fn from_json(saved: &Value) -> Configuration {
        let defaults = Configuration::default();
        Configuration {
            on: saved["on"].as_bool().unwrap_or(defaults.on),
            map: saved["map"].as_str().and_then(Map::of).unwrap_or(defaults.map),
            bank: saved["bank"].as_u64().map(|bank| bank as usize).filter(|bank| (1..=CHANNELS - 7).contains(bank)).unwrap_or(defaults.bank),
            input: saved["in"].as_str().map(Into::into).unwrap_or(defaults.input),
            output: saved["out"].as_str().map(Into::into).unwrap_or(defaults.output),
        }
    }
    /// Gives these settings with a POST's settings on them. An Err names the first bad setting, and nothing changes.
    ///
    /// Why: POST /api/midi must refuse a bad setting as a whole.
    pub fn apply(&self, request: &JsonObject<String, Value>) -> Result<Configuration, String> {
        let mut changed = self.clone();
        if let Some(value) = request.get("on") {
            changed.on = value.as_bool().ok_or("on: true | false")?;
        }
        if let Some(value) = request.get("map") {
            changed.map = value.as_str().and_then(Map::of).ok_or("map: \"cc\" | \"hui\"")?;
        }
        if let Some(value) = request.get("bank") {
            changed.bank = value.as_u64().map(|bank| bank as usize).filter(|bank| (1..=CHANNELS - 7).contains(bank)).ok_or(format!("bank: the first channel, 1-{}", CHANNELS - 7))?;
        }
        if let Some(value) = request.get("in") {
            changed.input = value.as_str().ok_or("in: \"*\" (every port), \"\" (the Tap's own) or a port's name")?.to_string();
        }
        if let Some(value) = request.get("out") {
            changed.output = value.as_str().ok_or("out: \"\" (the Tap's own) or a port's name")?.to_string();
        }
        Ok(changed)
    }
}

/// Gives the path of the settings file: WBS_MIDI_FILE, else midi.json beside the Tap's log.
///
/// Why: the save and the load use the same file. A test can point it elsewhere.
fn save_path() -> std::path::PathBuf {
    std::env::var("WBS_MIDI_FILE").map(Into::into).unwrap_or_else(|_| wbs_log::log_path().with_file_name("midi.json"))
}
/// Gives the saved settings, or the defaults. Why: the state loads them on its first use.
pub(crate) fn load() -> Configuration {
    std::fs::read_to_string(save_path()).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).map(|saved| Configuration::from_json(&saved)).unwrap_or_default()
}
/// Writes the settings. A failure is ignored. Why: the settings must stay after the Tap restarts.
pub(crate) fn save(settings: &Configuration) {
    let _ = std::fs::write(save_path(), settings.json().to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_apply_and_refuse() {
        let defaults = Configuration::default();
        let ok: JsonObject<String, Value> = serde_json::from_value(json!({"on": true, "map": "hui", "bank": 9, "in": "KB", "out": ""})).unwrap();
        let applied = defaults.apply(&ok).unwrap();
        assert_eq!((applied.on, applied.map, applied.bank, applied.input.as_str()), (true, Map::Hui, 9, "KB"));
        for bad in [json!({"map": "mcu"}), json!({"bank": 122}), json!({"bank": 0}), json!({"on": "yes"}), json!({"in": 3})] {
            assert!(defaults.apply(bad.as_object().unwrap()).is_err(), "{bad}");
        }
        assert_eq!(Configuration::from_json(&applied.json()), applied);
        assert_eq!(Configuration::from_json(&json!({"bank": 41})).bank, 41, "CH 41-48");
        assert_eq!(Configuration::from_json(&json!({"bank": 121})).bank, 121, "CH 121-128");
        assert_eq!(Configuration::from_json(&json!({"bank": 122})).bank, 1, "past CH 121-128");
    }
}
