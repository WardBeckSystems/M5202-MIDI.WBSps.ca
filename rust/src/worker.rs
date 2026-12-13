// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The MIDI worker thread: the port lists on their hot-plug curves, the Tap's own pair, the inputs and the output
//! attached again on a change, and the console read for changes.
//!
//! Why a separate file: the ports and the thread are one job, apart from the conversions (layer.rs) and the API
//! (lib.rs). Used by lib.rs (start, open_output) and plugin.rs (start, through lib.rs).

use crate::conf::Conf;
use crate::layer::{live, on_midi, tick_out};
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
/// (own_ports), so that a DAW connected to it stays connected through a hot-plug.
///
/// Why: the worker calls it when the settings or the port lists change.
fn attach(inputs: &mut Vec<MidiInputConnection<()>>, conf: &Conf, p: &Ports, every_input: bool) {
    // Drop the old connections with no lock held: the thread of a connection can wait for a lock.
    inputs.clear();
    let mut outs: Vec<(String, MidiOutputConnection)> = Vec::new();
    let mut attached = Vec::new();
    if every_input || conf.on {
        for name in p.inputs.iter().filter(|n| every_input || conf.input == "*" || **n == conf.input) {
            let Ok(mut m) = MidiInput::new(&format!("{OWN} in")) else { continue };
            m.ignore(Ignore::None);
            let Some(port) = m.ports().into_iter().find(|x| m.port_name(x).ok().as_deref() == Some(name.as_str())) else { continue };
            let n = name.clone();
            match m.connect(&port, &format!("{OWN} in"), move |_, b, _| on_midi(&n, b), ()) {
                Ok(c) => {
                    inputs.push(c);
                    attached.push(name.clone());
                }
                Err(e) => problem(format!("input {name}: {e}")),
            }
        }
    }
    if conf.on && !conf.output.is_empty() && p.outputs.contains(&conf.output) {
        match open_output(&conf.output) {
            Ok(c) => outs.push((conf.output.clone(), c)),
            Err(e) => problem(e),
        }
    }
    let old = {
        let mut l = live();
        l.conf = conf.clone();
        l.known.clear();
        l.hui = Hui::default();
        l.touched = [None; 8];
        l.sent.clear();
        std::mem::replace(&mut l.outs, outs)
    };
    drop(old);
    state().attached = attached;
}

/// Writes a problem to the Tap's log and to the layer's log. Why: the face shows why a port did not attach.
fn problem(s: String) {
    wbs_log::warn("MIDI", &s);
    log(format!("--  {s}"));
}

/// Makes the Tap's own pair, "WBS XTM MIDI" in and out (virtual: Linux and macOS), while the layer is on. Removes it
/// when the layer is off.
///
/// Why: a DAW connects to the Tap with no hardware.
fn own_ports(own_in: &mut Option<MidiInputConnection<()>>, on: bool) {
    if !on {
        own_in.take();
        let old = live().own_out.take();
        drop(old);
        state().virt = false;
        return;
    }
    #[cfg(not(windows))]
    {
        use midir::ext::{VirtualInput, VirtualOutput};
        if own_in.is_none() {
            match MidiInput::new(OWN).map_err(|e| e.to_string()).and_then(|mut m| {
                m.ignore(Ignore::None);
                m.create_virtual(OWN, |_, b, _| on_midi(OWN, b), ()).map_err(|e| e.to_string())
            }) {
                Ok(c) => *own_in = Some(c),
                Err(e) => problem(format!("the Tap's own input: {e}")),
            }
        }
        if live().own_out.is_none() {
            match MidiOutput::new(OWN).map_err(|e| e.to_string()).and_then(|m| m.create_virtual(OWN).map_err(|e| e.to_string())) {
                Ok(c) => live().own_out = Some(c),
                Err(e) => problem(format!("the Tap's own output: {e}")),
            }
        }
        state().virt = own_in.is_some();
    }
}

/// Opens an output port by its name. Why: the chosen OUTPUT and a send by hand to Dev n use it.
pub(crate) fn open_output(name: &str) -> Result<MidiOutputConnection, String> {
    let m = MidiOutput::new(&format!("{OWN} out")).map_err(|e| format!("output {name}: {e}"))?;
    let port = m.ports().into_iter().find(|x| m.port_name(x).ok().as_deref() == Some(name)).ok_or(format!("output {name}: not plugged in"))?;
    m.connect(&port, &format!("{OWN} out")).map_err(|e| format!("output {name}: {e}"))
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
    let on = state().conf.on;
    wbs_log::info("MIDI", if on { "the MIDI layer is on" } else { "the MIDI layer is off (CONTROL ▸ MIDI)" });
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
            let (conf, gen, faced, analyzed) = {
                let s = state();
                let w = |t: Option<Instant>| t.is_some_and(|t| now.duration_since(t) < WATCHED);
                (s.conf.clone(), s.gen, w(s.face_at), w(s.analyzer_at))
            };
            let every_input = analyzed;
            if (conf.on || faced || analyzed) && now >= next_scan {
                let (i, o) = (ports::scan_inputs(), ports::scan_outputs());
                let found = if ports::subsystem_absent(&i, &o) {
                    Found::Absent
                } else if i.as_ref().map_or(true, Vec::is_empty) && o.as_ref().map_or(true, Vec::is_empty) {
                    Found::Empty
                } else {
                    Found::Ports
                };
                next_scan = now + pace.after(found);
                let mut s = state();
                if found == Found::Absent && !s.absent {
                    wbs_log::warn("MIDI", &ports::describe(&i, &o));
                }
                s.scan = ports::describe(&i, &o);
                s.absent = found == Found::Absent;
                s.ports = Ports { inputs: i.unwrap_or_default(), outputs: o.unwrap_or_default() };
            }
            // Make the pair when the layer turns on, remove it when it turns off. Try again each 5 s after a refusal.
            if conf.on != own_on || (conf.on && cfg!(not(windows)) && !state().virt && now >= own_retry) {
                own_ports(&mut own_in, conf.on);
                own_on = conf.on;
                own_retry = now + ports::TRANSIENT_CEILING;
            }
            let p = state().ports.clone();
            let key = (gen, p.clone(), every_input);
            if was.as_ref() != Some(&key) {
                attach(&mut inputs, &conf, &p, every_input);
                was = Some(key);
            }
            if conf.on {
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

    /// On a machine with ALSA (cargo test -p wbs-midi -- --ignored): the Tap's own pair shows to each other client,
    /// it is not in its own lists, and a message sent on it arrives, with an analyzer row each way.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn live_own_ports() {
        let mut own_in = None;
        own_ports(&mut own_in, true);
        assert!(own_in.is_some() && live().own_out.is_some(), "{:?}", state().log);
        let m = MidiInput::new("test lister").unwrap();
        let all: Vec<String> = m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect();
        assert!(all.iter().any(|n| ports::is_own_port(n)), "{all:?}");
        assert!(!ports::scan_inputs().unwrap().iter().any(|n| ports::is_own_port(n)));
        // A listener on the Tap's own output hears what the layer sends.
        let (tx, rx) = std::sync::mpsc::channel();
        let mut m = MidiInput::new("test ear").unwrap();
        m.ignore(Ignore::None);
        let port = m.ports().into_iter().find(|p| m.port_name(p).is_ok_and(|n| n.starts_with(OWN))).unwrap();
        let _ear = m.connect(&port, "ear", move |_, b, _| tx.send(b.to_vec()).unwrap(), ()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        send(&mut live(), &[0xB0, 7, 100, 0xF0, 0x00, 0x00, 0x66, 0x05, 0x00, 0x10, 0x00, b'V', b'O', b'X', b' ', 0xF7], "test");
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), vec![0xB0, 7, 100]);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap()[..4], [0xF0, 0x00, 0x00, 0x66]);
        // A sender into the Tap's own input is heard (the layer is off: recorded, ignored).
        let out = MidiOutput::new("test mouth").unwrap();
        let port = out.ports().into_iter().find(|p| out.port_name(p).is_ok_and(|n| n.starts_with(OWN))).unwrap();
        let mut mouth = out.connect(&port, "mouth").unwrap();
        mouth.send(&[0x90, 60, 100]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let snap = analyzer::snapshot(0);
        let rows = snap["rows"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["dir"] == "in" && r["note"] == "C4" && r["did"] == "ignored (MIDI layer off)"), "{rows:?}");
        assert!(rows.iter().any(|r| r["dir"] == "out" && r["type"] == "SYSEX"), "{rows:?}");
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
        assert!(!state().conf.on);
        start();
        crate::analyzer_status("since=0");
        std::thread::sleep(Duration::from_secs(2));
        assert!(!state().attached.is_empty(), "nothing attached while watched (is Midi Through loaded?)");
        std::thread::sleep(WATCHED + Duration::from_secs(1));
        assert!(state().attached.is_empty(), "still attached after the watch ended: {:?}", state().attached);
    }
}
