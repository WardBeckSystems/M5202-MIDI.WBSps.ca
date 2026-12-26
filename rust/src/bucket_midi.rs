// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings, counts and start of bucket MIDI (Musical Instrument Digital Interface) (buckets.rs).
//!
//! GET /api/midi/buckets: {unique_identifier, running, send, receive, devices, channels, peers, applied}
//! POST /api/midi/buckets: {"send": true|false} and / or {"receive": true|false}

use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;

static SEND: AtomicBool = AtomicBool::new(true);
static RECEIVE: AtomicBool = AtomicBool::new(true);
static RUNNING: AtomicBool = AtomicBool::new(false);
static DEVICES: AtomicUsize = AtomicUsize::new(0);
static CHANNELS: AtomicUsize = AtomicUsize::new(0);
static PEERS: AtomicUsize = AtomicUsize::new(0);
static APPLIED: AtomicUsize = AtomicUsize::new(0);

fn save_path() -> std::path::PathBuf {
    wbs_log::log_path().with_file_name("bucket-midi.json")
}

fn saved() -> Value {
    std::fs::read_to_string(save_path()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null)
}

fn save() {
    let settings = json!({"unique_identifier": unique_identifier(), "send": sending(), "receive": receiving()});
    if let Err(error) = std::fs::write(save_path(), settings.to_string()) {
        wbs_log::warn("MIDI", &format!("save {}: {error}", save_path().display()));
    }
}

/// This Tap's unique identifier: made once, then kept.
pub fn unique_identifier() -> &'static str {
    static IDENTIFIER: OnceLock<String> = OnceLock::new();
    IDENTIFIER.get_or_init(|| {
        if let Some(kept) = saved()["unique_identifier"].as_str() {
            return kept.to_string();
        }
        let moment = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos() as u64);
        format!("{:08x}", (moment ^ (std::process::id() as u64) << 32) as u32 ^ (moment >> 32) as u32)
    })
}

pub fn sending() -> bool {
    SEND.load(Ordering::Relaxed)
}

pub fn receiving() -> bool {
    RECEIVE.load(Ordering::Relaxed)
}

#[cfg(target_os = "linux")]
pub(crate) fn counted(devices: usize, channels: usize, peers: usize) {
    DEVICES.store(devices, Ordering::Relaxed);
    CHANNELS.store(channels, Ordering::Relaxed);
    PEERS.store(peers, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
pub(crate) fn applied() {
    APPLIED.fetch_add(1, Ordering::Relaxed);
}

/// Starts the thread. Not in a Tap that tells nobody about itself (a dry run or a test): it would move the live one.
pub fn start() {
    if !wbs_common::profile::announce_with(Some("WBS_BUCKET_MIDI_LIVE")) {
        return;
    }
    let settings = saved();
    SEND.store(settings["send"].as_bool().unwrap_or(true), Ordering::Relaxed);
    RECEIVE.store(settings["receive"].as_bool().unwrap_or(true), Ordering::Relaxed);
    save();
    #[cfg(target_os = "linux")]
    std::thread::Builder::new()
        .name("midi-buckets".into())
        .spawn(|| {
            RUNNING.store(true, Ordering::Relaxed);
            if let Err(error) = crate::buckets_alsa::run(unique_identifier().to_string()) {
                wbs_log::warn("MIDI", &format!("bucket MIDI off: {error}"));
            }
            RUNNING.store(false, Ordering::Relaxed);
        })
        .ok();
}

pub fn status() -> Value {
    json!({
        "unique_identifier": unique_identifier(),
        "running": RUNNING.load(Ordering::Relaxed),
        "send": sending(),
        "receive": receiving(),
        "devices": DEVICES.load(Ordering::Relaxed),
        "channels": CHANNELS.load(Ordering::Relaxed),
        "peers": PEERS.load(Ordering::Relaxed),
        "applied": APPLIED.load(Ordering::Relaxed),
    })
}

pub fn control(request: &Map<String, Value>) -> Value {
    if let Some(on) = request.get("send").and_then(Value::as_bool) {
        SEND.store(on, Ordering::Relaxed);
    }
    if let Some(on) = request.get("receive").and_then(Value::as_bool) {
        RECEIVE.store(on, Ordering::Relaxed);
    }
    save();
    status()
}

/// Runs bucket MIDI under a given identifier, without the saved settings. Why: the example that tries two of them.
#[cfg(target_os = "linux")]
pub fn run_as(identifier: String) -> Result<(), String> {
    crate::buckets_alsa::run(identifier)
}
