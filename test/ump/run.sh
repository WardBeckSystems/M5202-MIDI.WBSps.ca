#!/bin/sh
# The first run of the UMP (Universal MIDI (Musical Instrument Digital Interface) Packet) port on the ALSA (Advanced
# Linux Sound Architecture) sequencer of this computer: the Tap's own port code (rust/examples/ump_first_run.rs)
# against a second implementation in C (ump_peer.c, alsa-lib only). No root, no kernel module, no Tap.
# A running Tap is left alone: both clients have names that start with "WBS XTM MIDI", which a Tap never joins.
# Usage: test/ump/run.sh [build folder]        Needs: cargo, cc, the alsa-lib headers, a kernel with CONFIG_SND_SEQ_UMP.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
build=${2:-${1:-$here/build}}
mkdir -p "$build"
name="WBS XTM MIDI UMP TEST $$"
cargo build --locked --manifest-path "$here/../../rust/Cargo.toml" --example ump_first_run --target-dir "${CARGO_TARGET_DIR:-$build/rust}"
cc -Wall -Wextra -o "$build/ump_peer" "$here/ump_peer.c" -lasound
device="${CARGO_TARGET_DIR:-$build/rust}/debug/examples/ump_first_run"
mkfifo "$build/commands.$$"
# the settings and the log of the example go to the build folder, never to a Tap's own
WBS_MIDI_FILE="$build/midi.$$.json" WBS_LOG_FILE="$build/device.$$.log" "$device" "$name" < "$build/commands.$$" > "$build/device.$$.out" 2>&1 &
device_process=$!
exec 3> "$build/commands.$$"
trap 'exec 3>&-; kill "$device_process" 2>/dev/null || true; rm -f "$build/commands.$$"' EXIT
sleep 2
# while the peer listens for the console, the console's PAN moves
(sleep 4.2; echo "pan 0.001" >&3) &
"$build/ump_peer" "$name" > "$build/peer.$$.out" 2>&1 || true
sleep 0.5
kill "$device_process" 2>/dev/null || true
echo "---- device"; cat "$build/device.$$.out"
echo "---- peer"; cat "$build/peer.$$.out"
python3 "$here/check.py" "$build/device.$$.out" "$build/peer.$$.out"
