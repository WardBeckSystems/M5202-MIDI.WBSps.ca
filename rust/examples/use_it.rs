// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Uses the MIDI (Musical Instrument Digital Interface) map without a port: a fader message becomes a move of the console, and a move becomes a message.
//! Run it with `cargo run -p wbs-midi --example use_it`.

use wbs_midi::map::{decode, encode, Control, Hui, Map};

fn main() {
    // CC 7 on MIDI channel 3, with BANK at channel 1: the fader of channel 3 goes to the top.
    let heard = decode(Map::Cc, 1, &mut Hui::default(), &[0xB2, 7, 127]);
    assert_eq!(heard.moves, [(3, Control::Level, 15.0)]);

    // Channel 3 goes on at the console: CC 20 on MIDI channel 3 goes out.
    let sent = encode(Map::Cc, 1, 3, Control::On, 1.0, 0.0);
    assert_eq!(sent, [0xB2, 20, 127]);
    println!("heard {:?}, sent {sent:02X?}", heard.moves);
}
