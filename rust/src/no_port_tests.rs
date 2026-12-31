// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Tests of the threads of MIDI (Musical Instrument Digital Interface) with no port: what the worker keeps of the ports
//! that a control surface claims, and the hold that the MIDI 2.0 thread takes on the exit.
//!
//! Each runs in a process of its own (`with_no_midi`) in which ALSA (Advanced Linux Sound Architecture) has no
//! configuration, so its sequencer does not open and no port is made on this computer. Why a process: the shutdown
//! flag, the settings and the registered plugins are one for the process.

use crate::layer::{claimed_ports, live, on_midi, Claimed};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use wbs_common::exit_hold::stop_and_wait;
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// Set in the process that `with_no_midi` starts.
const CHILD: &str = "WBS_MIDI_NO_PORT_TEST_CHILD";

/// Runs `body` in a new process of this test program that runs the test `name` only, with no sequencer. `announce` is
/// the value of WBS_BUCKET_MIDI_LIVE: "1" lets a test start the threads that tell other Taps of this one.
fn with_no_midi(name: &str, announce: &str, body: fn()) {
    if std::env::var_os(CHILD).is_some() {
        assert!(crate::ports::scan_inputs().is_err() && crate::ports::scan_outputs().is_err(), "a sequencer is there: not tested, so that no port is made");
        return body();
    }
    let folder = std::env::temp_dir().join(format!("wbs-midi-no-port-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("midi.json"), json!({"on": true, "in": "*"}).to_string()).expect("the settings");
    let output = std::process::Command::new(std::env::current_exe().expect("this test program"))
        .args(["--exact", &format!("no_port_tests::{name}"), "--nocapture"])
        .env(CHILD, "1")
        .env("ALSA_CONFIG_PATH", folder.join("no-such-file"))
        .env("WBS_BUCKET_MIDI_LIVE", announce)
        .env("WBS_MIDI_FILE", folder.join("midi.json"))
        .env("WBS_LOG_FILE", folder.join("tap.log"))
        .output()
        .expect("the child process runs");
    let text = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
    let _ = std::fs::remove_dir_all(&folder);
    assert!(output.status.success() && text.contains("1 passed"), "{text}");
}

/// Waits at most ten seconds for `done`.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "waited for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What the stand-in for the Console 1 surface answers.
static ANSWER: Mutex<Option<Result<Value, String>>> = Mutex::new(None);

/// A stand-in for the plugin of the Console 1 surface: it answers GET /api/console1/claimed.
struct StandInSurface;

impl Plugin for StandInSurface {
    fn name(&self) -> &'static str {
        "midi-test-surface"
    }
    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
        let answer = (path == "/api/console1/claimed").then(|| ANSWER.lock().unwrap().clone()).flatten()?;
        Some(answer.map(|claimed| json_reply(&claimed)))
    }
}

/// The worker asks for the claimed ports at each pass and the layer then leaves them alone; the claim ends with the
/// answer (XTM (Ward-Beck XTM console) issue 258).
#[test]
fn the_worker_follows_the_claimed_ports() {
    with_no_midi("the_worker_follows_the_claimed_ports", "0", || {
        let answer = |reply: Option<Result<Value, String>>| *ANSWER.lock().unwrap() = reply;
        assert_eq!(claimed_ports(), Claimed::default(), "a Tap without that plugin");
        wbs_plugin::register(&StandInSurface);
        for nothing in [None, Some(Err("refused".to_string())), Some(Ok(json!({"in": "no list"})))] {
            answer(nothing.clone());
            assert_eq!(claimed_ports(), Claimed::default(), "{nothing:?}");
        }

        answer(Some(Ok(json!({"in": ["Console 1 in"], "out": ["Console 1 out"]}))));
        crate::start();
        let wanted = Claimed { inputs: vec!["Console 1 in".into()], outputs: vec!["Console 1 out".into()] };
        wait_for("the claim in the layer", || live().claimed == wanted);
        crate::analyzer_status("since=0");
        wait_for("the settings in the layer", || live().configuration.on);
        on_midi("Console 1 in", &[0xB0, 7, 100]);
        on_midi("Keyboard", &[0xB0, 7, 100]);
        let rows = crate::analyzer_status("since=0")["rows"].clone();
        let did = |port: &str| rows.as_array().unwrap().iter().find(|row| row["port"] == port).map(|row| row["did"].as_str().unwrap().to_string());
        assert_eq!(did("Console 1 in").as_deref(), Some("ignored (a control surface's port)"));
        assert!(did("Keyboard").is_some_and(|what| what.starts_with("→ CH 1 FADER")), "{rows}");

        answer(None);
        wait_for("the end of the claim", || live().claimed == Claimed::default());
    });
}

/// The exit waits for the MIDI 2.0 thread as long as the thread works, and the hold is given back when the thread ends
/// with no port. The configuration of ALSA is a named pipe here, so the thread waits in the open of its sequencer until
/// the test writes the (empty) configuration.
#[test]
fn the_exit_waits_for_the_midi_2_thread() {
    with_no_midi("the_exit_waits_for_the_midi_2_thread", "1", || {
        let pipe = std::env::temp_dir().join(format!("wbs-midi-pipe-{}", std::process::id()));
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().expect("mkfifo").success());
        std::env::set_var("ALSA_CONFIG_PATH", &pipe);
        crate::midi2_api::start();
        wait_for("the thread", || crate::midi2_api::status()["running"] == true);
        assert!(!stop_and_wait(Duration::from_millis(100)), "the exit goes on while the thread works");
        std::fs::write(&pipe, "").expect("the configuration");
        assert!(stop_and_wait(Duration::from_secs(10)), "the hold is given back");
        assert_eq!(crate::midi2_api::status()["running"], false);
        let _ = std::fs::remove_file(&pipe);
    });
}

/// A Tap that tells nobody about itself starts no MIDI 2.0 thread and holds no exit.
#[test]
fn a_quiet_tap_starts_no_midi_2_thread() {
    with_no_midi("a_quiet_tap_starts_no_midi_2_thread", "0", || {
        crate::midi2_api::start();
        assert!(stop_and_wait(Duration::ZERO), "no hold");
        std::thread::sleep(Duration::from_millis(200));
        let log = std::fs::read_to_string(wbs_log::log_path()).unwrap_or_default();
        assert!(!log.contains("MIDI 2.0 off"), "{log}");
    });
}
