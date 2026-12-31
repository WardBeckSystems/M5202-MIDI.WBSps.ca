// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The MIDI (Musical Instrument Digital Interface) worker thread: the port lists on their hot-plug curves, the Tap's own pair, the inputs and the output
//! attached again on a change, and the console read for changes.
//!
//! Why a separate file: the ports and the thread are one job, apart from the conversions (layer.rs) and the API (Application
//! Programming Interface) (lib.rs). Used by lib.rs (start, open_output) and plugin.rs (start, through lib.rs).

use crate::configuration::Configuration;
use crate::layer::{claimed_ports, live, on_midi, tick_out};
use crate::map::Hui;
use crate::ports::{self, Found, Pace, Ports, OWN};
use crate::{log, state};
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The face is watching when it asked within this time. Then the worker keeps the lists asked, and for the analyzer,
/// each input attached.
const WATCHED: Duration = Duration::from_secs(10);
/// The worker reads the console for changes ten times a second (as the browser did).
const TICK: Duration = Duration::from_millis(100);

// ── The ports ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Attaches the ports that are plugged in, again: each input when wanted (the analyzer), else the chosen input(s)
/// while the layer is on. It attaches the chosen output while the layer is on. It does not touch the Tap's own pair
/// (own_ports), so that a DAW (Digital Audio Workstation) connected to it stays connected through a hot-plug.
///
/// Why: the worker calls it when the settings or the port lists change.
fn attach(inputs: &mut Vec<MidiInputConnection<()>>, configuration: &Configuration, found_ports: &Ports, every_input: bool) {
    // Drop the old connections with no lock held: the thread of a connection can wait for a lock.
    inputs.clear();
    let mut outputs: Vec<(String, MidiOutputConnection)> = Vec::new();
    let mut attached = Vec::new();
    if every_input || configuration.on {
        for name in found_ports.inputs.iter().filter(|port_name| every_input || configuration.input == "*" || **port_name == configuration.input) {
            let Ok(mut midi_input) = MidiInput::new(&format!("{OWN} in")) else { continue };
            midi_input.ignore(Ignore::None);
            let Some(port) = midi_input.ports().into_iter().find(|candidate| midi_input.port_name(candidate).ok().as_deref() == Some(name.as_str())) else { continue };
            let port_name = name.clone();
            match midi_input.connect(&port, &format!("{OWN} in"), move |_, bytes, _| on_midi(&port_name, bytes), ()) {
                Ok(connection) => {
                    inputs.push(connection);
                    attached.push(name.clone());
                }
                Err(connect_error) => problem(format!("input {name}: {connect_error}")),
            }
        }
    }
    if configuration.on && !configuration.output.is_empty() && found_ports.outputs.contains(&configuration.output) {
        match open_output(&configuration.output) {
            Ok(connection) => outputs.push((configuration.output.clone(), connection)),
            Err(connect_error) => problem(connect_error),
        }
    }
    let old = {
        let mut live_state = live();
        live_state.configuration = configuration.clone();
        live_state.known.clear();
        live_state.hui = Hui::default();
        live_state.touched = [None; 8];
        live_state.sent.clear();
        std::mem::replace(&mut live_state.outputs, outputs)
    };
    drop(old);
    state().attached = attached;
}

/// Writes a problem to the Tap's log and to the layer's log. Why: the face shows why a port did not attach.
fn problem(message: String) {
    wbs_log::warn("MIDI", &message);
    log(format!("--  {message}"));
}

/// Makes the Tap's own pair, "WBS XTM MIDI" in and out (virtual: Linux and macOS), while the layer is on. Removes it
/// when the layer is off.
///
/// Why: a DAW connects to the Tap with no hardware.
fn own_ports(own_in: &mut Option<MidiInputConnection<()>>, on: bool) {
    if !on {
        own_in.take();
        let old = live().own_output.take();
        drop(old);
        state().own_ports_virtual = false;
        return;
    }
    #[cfg(not(windows))]
    {
        use midir::ext::{VirtualInput, VirtualOutput};
        if own_in.is_none() {
            match MidiInput::new(OWN).map_err(|midi_error| midi_error.to_string()).and_then(|mut midi_client| {
                midi_client.ignore(Ignore::None);
                midi_client.create_virtual(OWN, |_, bytes, _| on_midi(OWN, bytes), ()).map_err(|midi_error| midi_error.to_string())
            }) {
                Ok(connection) => *own_in = Some(connection),
                Err(midi_error) => problem(format!("the Tap's own input: {midi_error}")),
            }
        }
        if live().own_output.is_none() {
            match MidiOutput::new(OWN).map_err(|midi_error| midi_error.to_string()).and_then(|midi_client| midi_client.create_virtual(OWN).map_err(|midi_error| midi_error.to_string())) {
                Ok(connection) => live().own_output = Some(connection),
                Err(midi_error) => problem(format!("the Tap's own output: {midi_error}")),
            }
        }
        state().own_ports_virtual = own_in.is_some();
    }
}

/// Opens an output port by its name. Why: the chosen OUTPUT and a send by hand to Dev1 and up use it.
pub(crate) fn open_output(name: &str) -> Result<MidiOutputConnection, String> {
    let midi_output = MidiOutput::new(&format!("{OWN} out")).map_err(|midi_error| format!("output {name}: {midi_error}"))?;
    let port = midi_output.ports().into_iter().find(|candidate| midi_output.port_name(candidate).ok().as_deref() == Some(name)).ok_or(format!("output {name}: not plugged in"))?;
    midi_output.connect(&port, &format!("{OWN} out")).map_err(|midi_error| format!("output {name}: {midi_error}"))
}

/// True after the first start. Why: the worker must start only once.
static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts the worker thread: the lists on their curves, the inputs attached on a change, the console read for changes.
///
/// Why: the plugin calls it once when the Tap starts. A second call does nothing.
pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let on = state().configuration.on;
    wbs_log::information("MIDI", if on { "the MIDI layer is on" } else { "the MIDI layer is off (CONTROL ▸ MIDI)" });
    let _ = std::thread::Builder::new().name("midi".into()).spawn(|| {
        let mut inputs: Vec<MidiInputConnection<()>> = Vec::new();
        let mut own_in: Option<MidiInputConnection<()>> = None;
        let mut own_on = false;
        let mut own_retry = Instant::now();
        let mut pace = Pace::default();
        let mut next_scan = Instant::now();
        let mut was: Option<(u64, Ports, bool)> = None;
        loop {
            std::thread::sleep(TICK);
            let now = Instant::now();
            let (configuration, generation, faced, analyzed) = {
                let shared = state();
                let watched = |asked_at: Option<Instant>| asked_at.is_some_and(|asked_at| now.duration_since(asked_at) < WATCHED);
                (shared.configuration.clone(), shared.generation, watched(shared.face_at), watched(shared.analyzer_at))
            };
            let every_input = analyzed;
            if configuration.on {
                let claimed = claimed_ports();
                live().claimed = claimed;
            }
            if (configuration.on || faced || analyzed) && now >= next_scan {
                let (inputs_found, outputs_found) = (ports::scan_inputs(), ports::scan_outputs());
                let found = if ports::subsystem_absent(&inputs_found, &outputs_found) {
                    Found::Absent
                } else if inputs_found.as_ref().map_or(true, Vec::is_empty) && outputs_found.as_ref().map_or(true, Vec::is_empty) {
                    Found::Empty
                } else {
                    Found::Ports
                };
                next_scan = now + pace.after(found);
                let mut shared = state();
                if found == Found::Absent && !shared.absent {
                    wbs_log::warn("MIDI", &ports::describe(&inputs_found, &outputs_found));
                }
                shared.scan = ports::describe(&inputs_found, &outputs_found);
                shared.absent = found == Found::Absent;
                shared.ports = Ports { inputs: inputs_found.unwrap_or_default(), outputs: outputs_found.unwrap_or_default() };
            }
            // Make the pair when the layer turns on, remove it when it turns off. Try again each 5 seconds after a refusal.
            if configuration.on != own_on || (configuration.on && cfg!(not(windows)) && !state().own_ports_virtual && now >= own_retry) {
                own_ports(&mut own_in, configuration.on);
                own_on = configuration.on;
                own_retry = now + ports::TRANSIENT_CEILING;
            }
            let found_ports = state().ports.clone();
            let key = (generation, found_ports.clone(), every_input);
            if was.as_ref() != Some(&key) {
                attach(&mut inputs, &configuration, &found_ports, every_input);
                was = Some(key);
            }
            if configuration.on {
                tick_out();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzer;
    use crate::layer::send;

    /// On a machine with ALSA (Advanced Linux Sound Architecture) (cargo test -p wbs-midi -- --ignored): the Tap's own pair shows to each other client,
    /// it is not in its own lists, and a message sent on it arrives, with an analyzer row each way.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn live_own_ports() {
        let mut own_in = None;
        own_ports(&mut own_in, true);
        assert!(own_in.is_some() && live().own_output.is_some(), "{:?}", state().log);
        let midi_input = MidiInput::new("test lister").unwrap();
        let all: Vec<String> = midi_input.ports().iter().filter_map(|candidate| midi_input.port_name(candidate).ok()).collect();
        assert!(all.iter().any(|port_name| ports::is_own_port(port_name)), "{all:?}");
        assert!(!ports::scan_inputs().unwrap().iter().any(|port_name| ports::is_own_port(port_name)));
        // A listener on the Tap's own output hears what the layer sends.
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut midi_input = MidiInput::new("test ear").unwrap();
        midi_input.ignore(Ignore::None);
        let port = midi_input.ports().into_iter().find(|candidate| midi_input.port_name(candidate).is_ok_and(|port_name| port_name.starts_with(OWN))).unwrap();
        let _ear = midi_input.connect(&port, "ear", move |_, bytes, _| sender.send(bytes.to_vec()).unwrap(), ()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        send(&mut live(), &[0xB0, 7, 100, 0xF0, 0x00, 0x00, 0x66, 0x05, 0x00, 0x10, 0x00, b'V', b'O', b'X', b' ', 0xF7], "test");
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)).unwrap(), vec![0xB0, 7, 100]);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)).unwrap()[..4], [0xF0, 0x00, 0x00, 0x66]);
        // A sender into the Tap's own input is heard (the layer is off: recorded, ignored).
        let out = MidiOutput::new("test mouth").unwrap();
        let port = out.ports().into_iter().find(|candidate| out.port_name(candidate).is_ok_and(|port_name| port_name.starts_with(OWN))).unwrap();
        let mut mouth = out.connect(&port, "mouth").unwrap();
        mouth.send(&[0x90, 60, 100]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let analyzer_snapshot = analyzer::snapshot(0);
        let rows = analyzer_snapshot["rows"].as_array().unwrap();
        assert!(rows.iter().any(|row| row["dir"] == "in" && row["note"] == "C4" && row["did"] == "ignored (MIDI layer off)"), "{rows:?}");
        assert!(rows.iter().any(|row| row["dir"] == "out" && row["type"] == "SYSEX"), "{rows:?}");
        own_ports(&mut own_in, false);
    }

    /// On a machine with ALSA (cargo test -p wbs-midi -- --ignored): with the layer off, the worker attaches each
    /// input while the analyzer is watched, and lets them go within WATCHED + a tick once nobody watches.
    ///
    /// Why: XTM.WBSps.ca#82 found "WBS XTM MIDI in" still listed by aconnect with the layer off and no analyzer open.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn live_analyzer_attach_ends() {
        std::env::set_var("WBS_MIDI_FILE", std::env::temp_dir().join("wbs-midi-test-attach.json"));
        assert!(!state().configuration.on);
        start();
        crate::analyzer_status("since=0");
        std::thread::sleep(Duration::from_secs(2));
        assert!(!state().attached.is_empty(), "nothing attached while watched (is Midi Through loaded?)");
        std::thread::sleep(WATCHED + Duration::from_secs(1));
        assert!(state().attached.is_empty(), "still attached after the watch ended: {:?}", state().attached);
    }
}
