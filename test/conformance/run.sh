#!/bin/sh
# Conformance with JUCE's MIDI (Musical Instrument Digital Interface) CI, MIDI-CI (MIDI Capability Inquiry). No MIDI port is opened.
# Usage: test/conformance/run.sh <folder of a JUCE clone> [build folder]
set -eu
[ $# -ge 1 ] || { echo "usage: $0 <JUCE folder> [build folder]" >&2; exit 2; }
juce_directory=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
build=${2:-$here/build}
cargo build --locked --manifest-path "$here/../../rust/Cargo.toml" --example conformance_device --target-dir "$build/rust"
cmake -S "$here" -B "$build/juce" -DJUCE_DIRECTORY="$juce_directory" -DCMAKE_BUILD_TYPE=Release
cmake --build "$build/juce" --target midi_conformance --parallel 4
"$build/juce/midi_conformance_artefacts/Release/midi_conformance" "$build/rust/debug/examples/conformance_device"
