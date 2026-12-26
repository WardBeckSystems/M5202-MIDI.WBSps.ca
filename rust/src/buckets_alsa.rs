// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ports of bucket MIDI (Musical Instrument Digital Interface) (buckets.rs): one ALSA (Advanced Linux Sound Architecture) sequencer client "WBS (Ward-Beck Systems) <unique
//! identifier>" with one port for each device, joined by itself to the same-named ports of every other such client.
//!
//! Why ALSA and not midir here: midir makes a client for each port, and ALSA allows few clients.

use crate::buckets::{layout, Message, Node};
use alsa::seq::{Addr, ClientIter, EvCtrl, Event, EventType, PortCap, PortIter, PortSubscribe, PortType, Seq};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::CString;
use std::time::{Duration, Instant};
use wbs_plugin::params;

const TICK: Duration = Duration::from_millis(20);
/// The most events that go out in one tick, so that no reader's queue overflows.
const EVENTS_EACH_TICK: usize = 128;

fn send(sequencer: &Seq, port: i32, message: &Message) {
    let mut event = match message {
        Message::Controller { channel, controller, value } => Event::new(EventType::Controller, &EvCtrl { channel: *channel, param: *controller as u32, value: *value as i32 }),
        Message::SystemExclusive(bytes) => Event::new_ext(EventType::Sysex, bytes.clone()),
    };
    event.set_source(port);
    event.set_subs();
    event.set_direct();
    // nobody listening is no fault; a full queue is said again by the next refresh
    let _ = sequencer.event_output_direct(&mut event);
}

/// Joins each port of every other Tap to our port of the same name. Gives the address → device name of what is joined.
fn join(sequencer: &Seq, own: i32, ports: &HashMap<String, i32>) -> HashMap<(i32, i32), String> {
    let mut joined = HashMap::new();
    for client in ClientIter::new(sequencer) {
        if client.get_client() == own || !client.get_name().is_ok_and(|name| name.starts_with("WBS ")) {
            continue;
        }
        for port in PortIter::new(sequencer, client.get_client()) {
            let Ok(name) = port.get_name() else { continue };
            let Some(mine) = ports.get(name) else { continue };
            let Ok(subscription) = PortSubscribe::empty() else { continue };
            subscription.set_sender(Addr { client: client.get_client(), port: port.get_port() });
            subscription.set_dest(Addr { client: own, port: *mine });
            // joined already is fine
            let _ = sequencer.subscribe_port(&subscription);
            joined.insert((client.get_client(), port.get_port()), name.to_string());
        }
    }
    joined
}

/// Sends and receives for as long as the Tap runs.
pub fn run(unique_identifier: String) -> Result<(), String> {
    let fault = |error: alsa::Error| error.to_string();
    let sequencer = Seq::open(None, None, true).map_err(fault)?;
    sequencer.set_client_name(&CString::new(format!("WBS {unique_identifier}")).map_err(|error| error.to_string())?).map_err(fault)?;
    let own = sequencer.client_id().map_err(fault)?;
    let mut node = Node::new(unique_identifier.clone(), Vec::new());
    let mut ports: HashMap<String, i32> = HashMap::new();
    let mut joined = HashMap::new();
    let mut waiting: VecDeque<(i32, Message)> = VecDeque::new();
    let (mut counted, mut revision, mut next_refresh) = (0, 0, 0);
    let (mut looked, mut read) = (Instant::now() - Duration::from_secs(60), Instant::now() - Duration::from_secs(60));
    loop {
        let at = Instant::now();
        if params::count() != counted && at.duration_since(looked) >= Duration::from_secs(1) {
            counted = params::count();
            node = Node::new(unique_identifier.clone(), layout(params::served().into_iter().map(|entry| entry.param)));
            for channel in &node.channels {
                if !ports.contains_key(&channel.device) {
                    let name = CString::new(channel.device.clone()).map_err(|error| error.to_string())?;
                    let capabilities = PortCap::READ | PortCap::SUBS_READ | PortCap::WRITE | PortCap::SUBS_WRITE;
                    let port = sequencer.create_simple_port(&name, capabilities, PortType::MIDI_GENERIC | PortType::APPLICATION).map_err(fault)?;
                    ports.insert(channel.device.clone(), port);
                }
            }
            revision = 0;
            waiting.clear();
        }
        if at.duration_since(looked) >= Duration::from_secs(2) {
            looked = at;
            joined = join(&sequencer, own, &ports);
            let peers: HashSet<i32> = joined.keys().map(|address| address.0).collect();
            crate::bucket_midi::counted(ports.len(), node.channels.len(), peers.len());
        }
        {
            let mut input = sequencer.input();
            while input.event_input_pending(true).unwrap_or(0) > 0 {
                let Ok(event) = input.event_input() else { break };
                let source = event.get_source();
                let Some(device) = joined.get(&(source.client, source.port)) else { continue };
                let message = match event.get_type() {
                    EventType::Controller => event.get_data::<EvCtrl>().map(|data| Message::Controller { channel: data.channel, controller: data.param as u8, value: data.value as u8 }),
                    EventType::Sysex => event.get_ext().map(|bytes| Message::SystemExclusive(bytes.to_vec())),
                    _ => None,
                };
                let Some(message) = message else { continue };
                let wanted = node.received(source.client as u32, device, &message, at);
                if let Some((parameter, value)) = wanted.filter(|_| crate::bucket_midi::receiving()) {
                    match params::set(&parameter.path, &value) {
                        Ok(_) => crate::bucket_midi::applied(),
                        Err(error) => wbs_log::warn("MIDI", &format!("bucket {}: {error}", parameter.path)),
                    }
                }
            }
        }
        if at.duration_since(read) >= Duration::from_millis(200) {
            read = at;
            let (now, changed) = params::since_served(revision);
            revision = now;
            for entry in changed {
                if let Some((device, messages)) = node.changed(&entry.param.path, &entry.value, at) {
                    let Some(port) = ports.get(&device) else { continue };
                    if crate::bucket_midi::sending() {
                        // changes go before the refresh
                        for message in messages.into_iter().rev() {
                            waiting.push_front((*port, message));
                        }
                    }
                }
            }
        }
        // always saying it again: one channel after the other, whenever nothing else waits
        if waiting.is_empty() && crate::bucket_midi::sending() && !node.channels.is_empty() {
            next_refresh %= node.channels.len();
            let (device, messages) = node.refresh(next_refresh, at);
            next_refresh += 1;
            if let Some(port) = ports.get(&device) {
                waiting.extend(messages.into_iter().map(|message| (*port, message)));
            }
        }
        for (port, message) in waiting.drain(..waiting.len().min(EVENTS_EACH_TICK)) {
            send(&sequencer, port, &message);
        }
        std::thread::sleep(TICK);
    }
}
