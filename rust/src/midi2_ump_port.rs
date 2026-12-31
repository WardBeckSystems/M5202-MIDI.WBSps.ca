// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The UMP (Universal MIDI (Musical Instrument Digital Interface) Packet) port of the ALSA (Advanced Linux Sound
//! Architecture) sequencer: Linux 6.5 or later with alsa-lib 1.2.10 or later. The `alsa` crate has no interface to it, so
//! the functions are called here; they are looked up when the port is opened, so that the Tap still starts where
//! alsa-lib lacks them.
//!
//! The client also tells the sequencer its endpoint and its one function block (`snd_seq_set_ump_endpoint_info`,
//! `snd_seq_set_ump_block_info`), so that another program reads them from the sequencer without asking the endpoint.
//! alsa-lib 1.2.11 has no functions that fill these two structures, so they are laid out here as the kernel has them.

use crate::midi2_ump::{words_of, Endpoint, MIDI_2_0};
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

/// `struct snd_ump_endpoint_info` of the kernel (sound/asound.h), which has no padding.
#[repr(C, packed)]
struct EndpointInformation {
    card: c_int,
    device: c_int,
    flags: c_uint,
    protocol_capabilities: c_uint,
    protocol: c_uint,
    block_count: c_uint,
    version: u16,
    family: u16,
    model: u16,
    manufacturer: c_uint,
    software_revision: [u8; 4],
    padding: u16,
    name: [u8; 128],
    product: [u8; 128],
    reserved: [u8; 32],
}

/// `struct snd_ump_block_info` of the kernel.
#[repr(C, packed)]
struct BlockInformation {
    card: c_int,
    device: c_int,
    block: u8,
    direction: u8,
    active: u8,
    first_group: u8,
    group_count: u8,
    capability_inquiry_version: u8,
    system_exclusive_8_streams: u8,
    interface_hint: u8,
    flags: c_uint,
    name: [u8; 128],
    reserved: [u8; 32],
}

/// The blocks do not change while the endpoint lives.
const STATIC_BLOCKS: c_uint = 0x01;
const PROTOCOL_MIDI_1_0: c_uint = 0x0100;
const PROTOCOL_MIDI_2_0: c_uint = 0x0200;
/// A block that sends and receives, and is shown as both.
const BOTH_WAYS: u8 = 0x03;
/// The port is the endpoint itself: every group, no conversion (`SNDRV_SEQ_PORT_CAP_UMP_ENDPOINT`).
pub const CAPABILITY_ENDPOINT: u32 = 1 << 9;
/// The port speaks packets (`SNDRV_SEQ_PORT_TYPE_MIDI_UMP`).
pub const KIND_PACKETS: u32 = 1 << 7;

/// A text in a field of 128 bytes, cut so that a zero ends it.
fn text_field(text: &str) -> [u8; 128] {
    let mut field = [0u8; 128];
    let bytes: Vec<u8> = text.bytes().filter(|byte| byte.is_ascii_graphic() || *byte == b' ').take(127).collect();
    field[..bytes.len()].copy_from_slice(&bytes);
    field
}

fn endpoint_information(endpoint: &Endpoint) -> EndpointInformation {
    let [first, second, third] = endpoint.manufacturer;
    EndpointInformation {
        card: -1,
        device: -1,
        flags: STATIC_BLOCKS,
        protocol_capabilities: PROTOCOL_MIDI_1_0 | PROTOCOL_MIDI_2_0,
        protocol: if endpoint.protocol == MIDI_2_0 { PROTOCOL_MIDI_2_0 } else { PROTOCOL_MIDI_1_0 },
        block_count: 1,
        // UMP version 1.1
        version: 0x0101,
        family: 0,
        model: 0,
        manufacturer: u32::from_be_bytes([0, first, second, third]),
        software_revision: endpoint.revision,
        padding: 0,
        name: text_field(&endpoint.name),
        product: text_field(&endpoint.product_instance),
        reserved: [0; 32],
    }
}

/// The one function block: active, group 1 only, both ways, MIDI-CI (MIDI Capability Inquiry) message version 2.
fn block_information(endpoint: &Endpoint) -> BlockInformation {
    BlockInformation { card: -1, device: -1, block: 0, direction: BOTH_WAYS, active: 1, first_group: 0, group_count: 1, capability_inquiry_version: 2, system_exclusive_8_streams: 0, interface_hint: BOTH_WAYS, flags: 0, name: text_field(&endpoint.block_name), reserved: [0; 32] }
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
    /// None where alsa-lib has not got them: the port then works unregistered
    set_endpoint_information: Option<unsafe extern "C" fn(Handle, *const c_void) -> c_int>,
    set_block_information: Option<unsafe extern "C" fn(Handle, c_int, *const c_void) -> c_int>,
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
                set_endpoint_information: find(c"snd_seq_set_ump_endpoint_info").ok().map(|found| std::mem::transmute::<*mut c_void, _>(found)),
                set_block_information: find(c"snd_seq_set_ump_block_info").ok().map(|found| std::mem::transmute::<*mut c_void, _>(found)),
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

    /// Tells the sequencer the endpoint and its function block, as they are now. Other programs read them from the
    /// sequencer (`snd_seq_get_ump_endpoint_info`); the questions that arrive as packets are still answered by the Tap.
    pub fn register(&self, endpoint: &Endpoint) -> Result<(), String> {
        let (Some(set_endpoint), Some(set_block)) = (self.library.set_endpoint_information, self.library.set_block_information) else {
            return Err("alsa-lib has no snd_seq_set_ump_endpoint_info".into());
        };
        let (endpoint_information, block_information) = (endpoint_information(endpoint), block_information(endpoint));
        // SAFETY: both structures are the kernel's, complete, and live through the calls, which copy them.
        unsafe {
            checked(set_endpoint(self.handle, std::ptr::addr_of!(endpoint_information).cast()), "endpoint information")?;
            checked(set_block(self.handle, 0, std::ptr::addr_of!(block_information).cast()), "block information")?;
        }
        Ok(())
    }

    /// Changes the protocol of the client: the sequencer then converts what goes to and comes from the clients that
    /// speak the other one (a control change of 7 bits becomes one of 32, and back).
    pub fn set_protocol(&self, protocol: u8) -> Result<(), String> {
        // SAFETY: the handle is open for the life of the port.
        unsafe { checked((self.library.set_client_midi_version)(self.handle, c_int::from(protocol)), "protocol").map(|_| ()) }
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
    fn the_endpoint_and_the_block_are_told_as_the_endpoint_says_them() {
        let endpoint = Endpoint { name: "WBS2 0a1b2c3d".into(), product_instance: "0a1b2c3d".into(), manufacturer: [0x7d, 0, 0], revision: [0; 4], block_name: "Ward-Beck modules".into(), protocol: MIDI_2_0 };
        let told = endpoint_information(&endpoint);
        assert_eq!(({ told.manufacturer }, { told.protocol }, { told.protocol_capabilities }, { told.block_count }, { told.flags }), (0x007d_0000, 0x0200, 0x0300, 1, 1));
        assert_eq!(&told.name[..14], b"WBS2 0a1b2c3d\0");
        let block = block_information(&endpoint);
        assert_eq!((block.active, block.first_group, block.group_count, block.direction, block.capability_inquiry_version), (1, 0, 1, 3, 2));
        assert_eq!(&block.name[..18], b"Ward-Beck modules\0");
    }

    #[test]
    fn the_event_is_laid_out_as_the_header_has_it() {
        assert_eq!(std::mem::size_of::<Event>(), 32);
        // the two structures that the sequencer copies (sound/asound.h of Linux 6.5 and later)
        assert_eq!((std::mem::size_of::<EndpointInformation>(), std::mem::size_of::<BlockInformation>()), (328, 180));
        assert_eq!([std::mem::offset_of!(EndpointInformation, version), std::mem::offset_of!(EndpointInformation, manufacturer), std::mem::offset_of!(EndpointInformation, name), std::mem::offset_of!(EndpointInformation, product)], [24, 30, 40, 168]);
        assert_eq!([std::mem::offset_of!(BlockInformation, block), std::mem::offset_of!(BlockInformation, flags), std::mem::offset_of!(BlockInformation, name)], [8, 16, 20]);
        assert_eq!(
            [std::mem::offset_of!(Event, flags), std::mem::offset_of!(Event, queue), std::mem::offset_of!(Event, source), std::mem::offset_of!(Event, destination), std::mem::offset_of!(Event, words)],
            [1, 3, 12, 14, 16]
        );
    }
}
