// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The device side of the conformance run (test/conformance): one module, FADERS 1, with no Tap and no port.
//! Each line of standard input is one System Exclusive message in hexadecimal (`F0 … F7`), or `change <level>`
//! (a value of this Tap) or `grow` (a parameter joins the module). The answers go to standard output in the same form,
//! followed by one line with a dot.

use serde_json::json;
use std::io::{BufRead, Write};
use wbs_midi::midi2_node::Node;
use wbs_plugin::params::Parameter;

fn parameters(grown: bool) -> Vec<Parameter> {
    let level = Parameter::number("faders", "faders/1/level", "LEVEL", -80.0, 15.0, "dB", 0.5).read("/api/demo", "/level").write("/api/demo", "$v");
    let mute = Parameter::boolean("faders", "faders/1/mute", "MUTE").read("/api/demo", "/mute").write("/api/demo", "$v");
    if grown {
        vec![level, mute]
    } else {
        vec![level]
    }
}

fn main() {
    let mut node = Node::new("conformance".into());
    node.lay(parameters(false).into_iter());
    node.changed("faders/1/level", &json!(-3.0));
    let mut output = std::io::stdout();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let answers = if let Some(level) = line.strip_prefix("change ") {
            node.changed("faders/1/level", &json!(level.parse::<f64>().unwrap_or(0.0)))
        } else if line == "grow" {
            node.lay(parameters(true).into_iter())
        } else {
            let bytes: Vec<u8> = line.split_whitespace().filter_map(|word| u8::from_str_radix(word, 16).ok()).collect();
            let (answers, sets) = node.received("conformance", &bytes);
            for (parameter, value) in sets {
                // the Tap would set the value and then read it back
                eprintln!("set {} {value}", parameter.path);
                node.changed(&parameter.path, &value);
            }
            answers
        };
        for message in answers {
            let words: Vec<String> = message.iter().map(|byte| format!("{byte:02X}")).collect();
            let _ = writeln!(output, "{}", words.join(" "));
        }
        let _ = writeln!(output, ".");
        let _ = output.flush();
    }
}
