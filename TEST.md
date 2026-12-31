# Test: MIDI

## Automated

From a clone of this repository alone: `node test/run.mjs` (it fetches the shell that
[module-interface.json](module-interface.json) names and writes `test/results/`; the guide is "Test a module" in the XTM's
[docs/SDK.md](https://github.com/WardBeckSystems/XTM.WBSps.ca/blob/main/docs/SDK.md#test-a-module)).

From the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca)):

```sh
node tools/module-test.mjs MIDI.WBSps.ca
```

It runs [test/module-test.json](test/module-test.json): links, `cargo test -p wbs-midi`, the XTM headless (the MIDI and MIDI ANALYZER modules in LOGIC ▸ MIDI), and `GET /api/midi` and `GET /api/midi/analyzer` when the Tap answers.

`cargo test -p wbs-midi` covers:

- The wire grammar against the APK vectors ([rust/vectors/midi_wire.json](rust/vectors/midi_wire.json)): Note, CC, PC, 14-bit PitchBend, Raw, SysEx both ways with its 7-bit check. A byte stream split into whole messages (running status, real-time bytes, SysEx).
- The maps: the fader taper both ways, WBS CC in and out on every control, the bank, Mackie HUI faders (14-bit), V-pot rings and deltas, mute and solo, the ping.
- The layer: a message moves the console once and is not sent back; off, an unchosen input, a port that the Console 1 surface is picked on, an echo and an unmapped message are ignored and say so; a console change is learned first, then sent.
- Port supervision: an empty bench and no MIDI subsystem read differently, the two retry curves (250 ms → 5 s, 2 s → 60 s), the Tap's own ports are never devices.
- The analyzer: names (C4, Volume), decoding (HUI strip text from SysEx), rows since a time, stats per port (clock, sense, channels), stuck notes, the filter, pause, clear, five minutes at most.
- Every parameter reads a value and its body parses.

With ALSA (`/dev/snd/seq`): `cargo test -p wbs-midi -- --ignored` makes the Tap's own `WBS XTM MIDI` pair, sees it from another client, sends a CC and a SysEx out on it and a note in, and finds both in the analyzer.
It also starts the worker with the layer off, watches the analyzer once, and checks that each input is attached while watched and let go within 11 s after.

What `aconnect -l` shows (Linux):

- `WBS XTM MIDI` (one client, port `WBS XTM MIDI`): the Tap's own pair. It is there only while the layer is ON, and `/api/midi` then reads `"virtual": "WBS XTM MIDI"`. With the layer off, `"virtual"` is `null`.
- `WBS XTM MIDI in` (one client for each attached input, connected from that input): the Tap listening to a port. It is there while the layer is ON, or while a page shows the ANALYZER (also through the page's flow, which the HTTP log does not count), and 10 s after. `/api/midi` lists these ports in `"attached"`. It is not the Tap's own pair: do not connect a DAW to it.

## By hand

1. LOGIC ▸ MIDI. Both modules show M5202 at the top right. **ON**: the state reads `PORTS WBS XTM MIDI`. `aconnect -l` (Linux) lists `WBS XTM MIDI`; a DAW lists it as an input and an output.
2. Plug a keyboard or controller in: within 5 s it is in INPUT's list and in the analyzer's PORT list, and its channel lamps light as it plays.
3. MAP WBS CC, BANK CH 1-16: send CC 7 on MIDI channel 3. FADERS CH 3 moves; the analyzer row says `→ CH 3 FADER …`.
4. Move FADERS CH 3 by hand: CC 7 on MIDI channel 3 goes out on `WBS XTM MIDI` (and OUTPUT), an `OUT` row each; nothing comes back in as a move (`echo suppressed` if a loop sends it back).
5. MAP Mackie HUI with a DAW's HUI surface on `WBS XTM MIDI`: the ping is answered, the DAW's faders move CH 1-8 and the console's go back. Its strip names show as SysEx rows (`HUI strip 1 "…"`).
6. ANALYZER: NOTE off hides notes; PAUSE stops new rows; CLEAR empties it; hold a note with its off lost: `STUCK: CH 1 C4`.

The MIDI 2.0 faces (NMOS ▸ MIDI 2.0) have no automated test of their own. Their engine (`rust/src/midi2*.rs`) is in `cargo test`; the ALSA ports are not tested. `rust/src/no_port_tests.rs` runs the threads in a process with no sequencer, so no port is made: the exit waits for the MIDI 2.0 thread, a quiet Tap starts none, and the worker follows the ports that a control surface claims.

## The UMP (Universal MIDI Packet) port on a live sequencer

`test/ump/run.sh` builds the example `ump_first_run` (the Tap's own port code with a console of one channel behind it,
no Tap) and `ump_peer.c` (a second implementation: alsa-lib only, its own packet code), runs the two against each other
on the ALSA sequencer of the computer, and `check.py` reads what they printed. It needs cargo, cc, the alsa-lib headers
and a kernel with `CONFIG_SND_SEQ_UMP`; no root. Both clients have names that start with `WBS XTM MIDI`, which a
running Tap never joins, so a Tap on the same computer is left alone. The 14 checks: the sequencer was told the
endpoint and the block; Endpoint, Device Identity, Name, Product Instance, Stream Configuration and Function Block
notifications; a MIDI-CI Reply to Discovery put together from its packets; the MIDI 2.0 Protocol asked for and taken
(also by the sequencer); a control change with 32 bits moves the console's PAN to a value that 7 bits cannot say; a
change of the console goes out with 32 bits; the MIDI 1.0 Protocol asked for and taken. Run on 2026-12-31: 14 of 14.

By hand, with a Tap: start it with `WBS_MIDI2_UMP=1`; `aconnect -l` lists `WBS2 <identifier>`, the log says nothing of
"without UMP", `GET /api/midi2` has `"packets": {"protocol": "MIDI 1.0", "registered": true}`, and a MIDI 2.0 host finds
the endpoint and its devices. Not done with a Tap, and not with a host of another maker.

## Conformance of MIDI 2.0 with a second implementation

[test/conformance](test/conformance) runs JUCE's MIDI-CI (MIDI Capability Inquiry) device against ours: discovery, profile inquiry, on and off,
property exchange (Get, partial Set, an unknown resource), and a subscription (`partial` and `notify`). The messages cross as
text between two processes, so no MIDI port is opened. JUCE is not part of this repository and keeps its own licence.

```sh
git clone --depth 1 --branch 8.0.6 https://github.com/juce-framework/JUCE /tmp/JUCE
test/conformance/run.sh /tmp/JUCE /tmp/midi-conformance
```

Last run: 2026-12-31, JUCE 8.0.6, 14 checks passed.

Last test by hand: not recorded.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```
