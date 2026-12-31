// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The UMP (Universal MIDI (Musical Instrument Digital Interface) Packet) port of the ALSA (Advanced Linux Sound
//! Architecture) sequencer: Linux 6.5 or later with alsa-lib 1.2.10 or later. The `alsa` crate has no interface to it, so
//! the functions are called here; they are looked up when the port is opened, so that the Tap still starts where
//! alsa-lib lacks them.

use crate::midi2_ump::words_of;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};

/// The sequencer's address of a port.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Address {
    pub client: u8,
    pub port: u8,
}

/// `snd_seq_ump_event_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Event {
    kind: u8,
    flags: u8,
    tag: u8,
    queue: u8,
    time: [u32; 2],
    source: Address,
    destination: Address,
    words: [u32; 4],
}

const OPEN_DUPLEX: c_int = 3;
const NONBLOCK: c_int = 1;
const UMP_MIDI_1_0: c_int = 1;
const FLAG_UMP: u8 = 1 << 5;
const QUEUE_DIRECT: u8 = 253;
const SUBSCRIBERS: u8 = 254;
const UNKNOWN: u8 = 253;

type Handle = *mut c_void;

/// The functions of alsa-lib that are used.
struct Library {
    open: unsafe extern "C" fn(*mut Handle, *const c_char, c_int, c_int) -> c_int,
    close: unsafe extern "C" fn(Handle) -> c_int,
    set_client_name: unsafe extern "C" fn(Handle, *const c_char) -> c_int,
    set_client_midi_version: unsafe extern "C" fn(Handle, c_int) -> c_int,
    client_id: unsafe extern "C" fn(Handle) -> c_int,
    create_simple_port: unsafe extern "C" fn(Handle, *const c_char, c_uint, c_uint) -> c_int,
    output: unsafe extern "C" fn(Handle, *mut Event) -> c_int,
    input_pending: unsafe extern "C" fn(Handle, c_int) -> c_int,
    input: unsafe extern "C" fn(Handle, *mut *mut Event) -> c_int,
}

impl Library {
    // the type of each function is its field's, written above
    #[allow(clippy::missing_transmute_annotations)]
    fn load() -> Result<Library, String> {
        // SAFETY: the library stays loaded for the life of the process, and each name is cast to its type in seq.h.
        unsafe {
            let library = libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_NOW);
            if library.is_null() {
                return Err("libasound.so.2 is not there".into());
            }
            let find = |name: &CStr| {
                let found = libc::dlsym(library, name.as_ptr());
                if found.is_null() { Err(format!("alsa-lib has no {}", name.to_string_lossy())) } else { Ok(found) }
            };
            macro_rules! function {
                ($name:literal) => {
                    std::mem::transmute::<*mut c_void, _>(find($name)?)
                };
            }
            Ok(Library {
                open: function!(c"snd_seq_open"),
                close: function!(c"snd_seq_close"),
                set_client_name: function!(c"snd_seq_set_client_name"),
                set_client_midi_version: function!(c"snd_seq_set_client_midi_version"),
                client_id: function!(c"snd_seq_client_id"),
                create_simple_port: function!(c"snd_seq_create_simple_port"),
                output: function!(c"snd_seq_ump_event_output_direct"),
                input_pending: function!(c"snd_seq_event_input_pending"),
                input: function!(c"snd_seq_ump_event_input"),
            })
        }
    }
}

/// One sequencer client that speaks UMP with the MIDI 1.0 Protocol, with one port.
pub struct Port {
    library: Library,
    handle: Handle,
    pub client: i32,
    pub port: i32,
}

fn checked(code: c_int, what: &str) -> Result<c_int, String> {
    if code < 0 { Err(format!("{what}: error {code}")) } else { Ok(code) }
}

impl Port {
    pub fn open(name: &CStr, port_name: &CStr, capabilities: u32, kind: u32) -> Result<Port, String> {
        let library = Library::load()?;
        let mut handle: Handle = std::ptr::null_mut();
        // SAFETY: the pointers live through each call; the handle is closed by `Drop` once it is held by the port.
        unsafe {
            checked((library.open)(&mut handle, c"default".as_ptr(), OPEN_DUPLEX, NONBLOCK), "open")?;
            let mut port = Port { library, handle, client: 0, port: 0 };
            checked((port.library.set_client_midi_version)(handle, UMP_MIDI_1_0), "the kernel has no UMP sequencer")?;
            checked((port.library.set_client_name)(handle, name.as_ptr()), "name")?;
            port.client = checked((port.library.client_id)(handle), "client")?;
            port.port = checked((port.library.create_simple_port)(handle, port_name.as_ptr(), capabilities, kind), "port")?;
            Ok(port)
        }
    }

    /// Sends one packet to every subscriber.
    pub fn send(&self, packet: &[u32]) {
        let mut words = [0; 4];
        words[..packet.len().min(4)].copy_from_slice(&packet[..packet.len().min(4)]);
        let mut event = Event {
            flags: FLAG_UMP,
            queue: QUEUE_DIRECT,
            source: Address { client: 0, port: self.port as u8 },
            destination: Address { client: SUBSCRIBERS, port: UNKNOWN },
            words,
            ..Event::default()
        };
        // SAFETY: the event is complete and lives through the call.
        unsafe { (self.library.output)(self.handle, &mut event) };
    }

    /// The next packet that waits, with the port it came from. Events that are not packets are passed over.
    pub fn receive(&self) -> Option<(Address, Vec<u32>)> {
        // SAFETY: a returned event is alsa-lib's, valid until the next input call; it is copied before that.
        unsafe {
            while (self.library.input_pending)(self.handle, 1) > 0 {
                let mut event: *mut Event = std::ptr::null_mut();
                if (self.library.input)(self.handle, &mut event) < 0 || event.is_null() {
                    return None;
                }
                // a legacy event is shorter than a packet event: its flags are read before its words
                if std::ptr::addr_of!((*event).flags).read() & FLAG_UMP != 0 {
                    let event = *event;
                    return Some((event.source, event.words[..words_of(event.words[0])].to_vec()));
                }
            }
        }
        None
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: the handle came from `open` and is closed once.
        unsafe { (self.library.close)(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Why: the structure is written here by hand; these are the sizes and places that C gives it (alsa-lib 1.2.11).
    #[test]
    fn the_event_is_laid_out_as_the_header_has_it() {
        assert_eq!(std::mem::size_of::<Event>(), 32);
        assert_eq!(
            [std::mem::offset_of!(Event, flags), std::mem::offset_of!(Event, queue), std::mem::offset_of!(Event, source), std::mem::offset_of!(Event, destination), std::mem::offset_of!(Event, words)],
            [1, 3, 12, 14, 16]
        );
    }
}
