// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! What is plugged in: the port lists, asked again and again (hot-plug), and never the Tap's own ports.
//!
//! The rules are APK.plugin.protocol.MIDI's (`SRC/src/lib.rs` enumerate_ports / is_own_port / supervise and
//! `SRC/src/scan.rs`; Anthony Kuzub, APK.audio, MIT):
//!
//! - "Nothing plugged in" is not "no MIDI here". An empty list is a keyboard still in its case, asked again on a
//!   short curve (250 ms doubling to 5 s); no MIDI subsystem at all (no ALSA sequencer, a container without
//!   /dev/snd) will not fix itself and is asked on a long one (2 s doubling to 60 s). A set that is there is
//!   watched every 5 s.
//! - Do not discover yourself. On ALSA every connection is a sequencer client with a port of its own, and the next
//!   list shows it beside the hardware; attaching to it opens another, and the set grows on every pass. Every client
//!   the Tap opens is named "WBS XTM MIDI…", and that prefix is left out.
//! - The port set is compared, not just read: the inputs are attached again only when it changes.
//!
//! Why a separate file: the scans and their curves are one job, apart from the attach (worker.rs). Used by worker.rs
//! (scans, Pace, Found), lib.rs (Ports, OWN) and layer.rs (OWN).

use midir::{MidiInput, MidiOutput};
use std::time::Duration;

/// The Tap's own client and port name (user, 2026-12-12: the TAP's own virtual ports, "WBS XTM MIDI").
///
/// Why: each client that the Tap opens has this prefix, so the scans can leave them out.
pub const OWN: &str = "WBS XTM MIDI";

/// Tells if this Tap opened the port itself (and so it is not a device). Why: the Tap must not discover itself.
pub fn is_own_port(name: &str) -> bool {
    name.starts_with(OWN) || is_bucket_port(name)
}

/// Tells if a port is one of bucket MIDI's (buckets.rs), of this Tap or of another: the client "WBS <hexadecimal
/// identifier>". Why: the layer must never read a bucket's parameter numbers as faders.
fn is_bucket_port(name: &str) -> bool {
    name.strip_prefix("WBS ").or_else(|| name.strip_prefix("WBS2 ")).and_then(|rest| rest.split_once(':')).is_some_and(|(identifier, _)| !identifier.is_empty() && identifier.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// The input and output ports found. Why: the worker compares the set and attaches again only on a change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ports {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

/// Gives the input ports, or why the input side could not be asked. Why: the worker scans with it.
pub fn scan_inputs() -> Result<Vec<String>, String> {
    let m = MidiInput::new(&format!("{OWN} list")).map_err(|e| e.to_string())?;
    Ok(m.ports().iter().filter_map(|p| m.port_name(p).ok()).filter(|n| !is_own_port(n)).collect())
}

/// Gives the output ports, or why the output side could not be asked. Why: the worker scans with it.
pub fn scan_outputs() -> Result<Vec<String>, String> {
    let m = MidiOutput::new(&format!("{OWN} list")).map_err(|e| e.to_string())?;
    Ok(m.ports().iter().filter_map(|p| m.port_name(p).ok()).filter(|n| !is_own_port(n)).collect())
}

/// Gives one sentence about a scan that says which of the two facts was measured (APK scan::describe).
///
/// Why: the face shows it as the scan line.
pub fn describe(inputs: &Result<Vec<String>, String>, outputs: &Result<Vec<String>, String>) -> String {
    match (inputs, outputs) {
        (Ok(i), Ok(o)) => format!("{} in, {} out", i.len(), o.len()),
        (Err(i), Err(o)) if i == o => format!("there is no MIDI subsystem on this machine: {i}"),
        (Err(i), Err(o)) => format!("there is no MIDI subsystem on this machine: input {i}, output {o}"),
        (Err(i), Ok(o)) => format!("no MIDI input subsystem ({i}); {} out", o.len()),
        (Ok(i), Err(o)) => format!("{} in; no MIDI output subsystem ({o})", i.len()),
    }
}

/// Tells if neither side could be opened: the subsystem is absent, not idle. Why: the long curve applies then.
pub fn subsystem_absent(inputs: &Result<Vec<String>, String>, outputs: &Result<Vec<String>, String>) -> bool {
    inputs.is_err() && outputs.is_err()
}

/// The first wait when the subsystem is there and nothing is plugged in. Why: a keyboard plugged in shows soon.
pub const TRANSIENT_FLOOR: Duration = Duration::from_millis(250);
/// The longest wait on the short curve, and the watch period of a set that is there.
pub const TRANSIENT_CEILING: Duration = Duration::from_secs(5);
/// The first wait when there is no MIDI subsystem. Why: it will not fix itself soon.
pub const REFUSAL_FLOOR: Duration = Duration::from_secs(2);
/// The longest wait on the long curve.
pub const REFUSAL_CEILING: Duration = Duration::from_secs(60);

/// When to ask again, from what the last scan found. Why: the worker paces its scans with it.
#[derive(Debug, Clone)]
pub struct Pace {
    next: Duration,
}

/// Starts on the short curve's floor.
impl Default for Pace {
    fn default() -> Self {
        Pace { next: TRANSIENT_FLOOR }
    }
}

/// What a scan found. Why: it picks the curve for the next wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// Ports are there: watch at the ceiling.
    Ports,
    /// The subsystem is there, nothing is plugged in.
    Empty,
    /// No MIDI subsystem.
    Absent,
}

/// The two retry curves.
impl Pace {
    /// Gives the wait before the next scan, after a scan that found `f`. Why: the worker sleeps for it.
    pub fn after(&mut self, f: Found) -> Duration {
        let (floor, ceil) = match f {
            Found::Ports => {
                self.next = TRANSIENT_FLOOR;
                return TRANSIENT_CEILING;
            }
            Found::Empty => (TRANSIENT_FLOOR, TRANSIENT_CEILING),
            Found::Absent => (REFUSAL_FLOOR, REFUSAL_CEILING),
        };
        let now = self.next.clamp(floor, ceil);
        self.next = (now * 2).min(ceil);
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives the error of a missing ALSA sequencer.
    fn gone() -> Result<Vec<String>, String> {
        Err("ALSA sequencer not available".into())
    }

    #[test]
    fn an_empty_bench_and_a_missing_subsystem_do_not_read_the_same() {
        let empty = describe(&Ok(Vec::new()), &Ok(Vec::new()));
        let absent = describe(&gone(), &gone());
        assert_eq!(empty, "0 in, 0 out");
        assert!(absent.contains("no MIDI subsystem"));
        assert!(!subsystem_absent(&Ok(Vec::new()), &Ok(Vec::new())));
        assert!(subsystem_absent(&gone(), &gone()));
        let one = describe(&Ok(vec!["A".into()]), &gone());
        assert!(one.starts_with("1 in;") && one.contains("no MIDI output subsystem"));
    }

    #[test]
    fn own_ports_are_not_devices() {
        assert!(is_own_port("WBS XTM MIDI:WBS XTM MIDI 128:0"));
        assert!(is_own_port("WBS XTM MIDI list"));
        assert!(is_own_port("WBS 0a1b2c3d:CONSOLE 1 129:0"));
        assert!(!is_own_port("Midi Through:Midi Through Port-0 14:0"));
    }

    #[test]
    fn the_two_curves() {
        let mut p = Pace::default();
        let empty: Vec<u128> = (0..7).map(|_| p.after(Found::Empty).as_millis()).collect();
        assert_eq!(empty, [250, 500, 1000, 2000, 4000, 5000, 5000]);
        assert_eq!(p.after(Found::Ports), TRANSIENT_CEILING);
        assert_eq!(p.after(Found::Empty).as_millis(), 250, "a set that was there resets the curve");
        let mut p = Pace::default();
        let absent: Vec<u64> = (0..7).map(|_| p.after(Found::Absent).as_secs()).collect();
        assert_eq!(absent, [2, 4, 8, 16, 32, 60, 60]);
    }
}
