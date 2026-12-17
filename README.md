# MIDI · WBSps.ca

The Ward-Beck Audio Tap's **MIDI**, as a module: its faces (`web/`, a tab of the XTM's CONTROL bay, **MIDI**: the MIDI module and the MIDI ANALYZER) and its Tap plugin (`rust/`, crate `wbs-midi`), together. Both faces carry the model number **M5202**; the word at the foot tells them apart (MIDI, ANALYZER).

> "All of these conversions and hand offs should be there" · "all the modules do is control the tap portions that drive it" · "the midi needs an analyzer as well" (2026-12-12)

Every conversion and hand-off happens in the Tap. The faces only show and set it. Until 2026-12-12 this was Web MIDI in the browser (the XTM's `src/app/midi-layer.ts`).

## The layer

MIDI in moves the console (the FADERS bucket, `/api/faders`, called in process through the Tap's plugin contract). Every move the console makes, by hand, by the Tap or by any page, goes out as the same channel and value. Nothing is sent back to where it came from: the value MIDI set is known, and a message heard again within 250 ms of being sent is the Tap's own (`echo suppressed`).

| Map | In and out |
|---|---|
| **WBS CC** | MIDI channel n = console CH BANK+n−1 (BANK 1: CH 1-16, BANK 9: CH 9-24). CC 7 FADER, CC 10 PAN, CC 12 SENS, CC 16-19 AUX 1-4 (0-127 across each control's range; the fader on its taper: 127 = the top, +15 dB; unity is its −15 mark, value 80), CC 20 CH ON, 21 SOLO, 22 FLT, 23 COMP (≥ 64 = in). |
| **Mackie HUI** | The console is a HUI surface on MIDI channel 1: strips 1-8 = CH BANK…BANK+7 (BANK 1, 9 or 17). Faders 14-bit with touch, V-pots = PAN, MUTE (= CH ON off), SOLO, the ping answered. |

- **Its own ports**: `WBS XTM MIDI`, an input and an output (virtual: Linux and macOS), made while the layer is on, so a DAW connects with no hardware.
- **INPUT**: every port plugged in (`*`), the Tap's own only (`""`), or one port. **OUTPUT**: the Tap's own, and one port beside it.
- **Hot-plug**: the port lists are asked again and again: 250 ms doubling to 5 s while nothing is plugged in, every 5 s while something is, 2 s doubling to 60 s with no MIDI subsystem at all (a different fault, logged once). The inputs are attached again when the set changes; the Tap's own pair is not touched, so a DAW stays connected.
- The Tap never takes its own ports for devices (`is_own_port`: every client it opens is named `WBS XTM MIDI…`).

## The analyzer

Every message on every port, in and out, as the Tap heard or sent it, for **five minutes at most** (and 60,000 rows). Each row: the time (µs), the port, the direction, the bytes, what it is (type, channel 1-16, data, note name such as C4, the CC's name), and what the XTM did with it (`→ CH 3 FADER -12.0 dB`, `ignored (MIDI layer off)`, `echo suppressed`, `ping answered`). While the analyzer is watched, every input port is attached, even with the layer off.

Per port: messages a second, last seen, clock and active sensing present, messages per channel, and stuck notes (a note on with no off yet).

The face: 16 channel lamps (click one: that channel alone), PORT, filter keys NOTE / CC / PB / PC / SYSEX / CLOCK, PAUSE, CLEAR, the stuck notes, and the messages on the paper strip. Polled only while shown.

## Controls

| Control | What it does |
|---|---|
| ON | Starts and stops the layer and the Tap's own ports. The words beside it say `PORTS WBS XTM MIDI`, `OFF`, `NO TAP` or `NO MIDI ON THIS COMPUTER`. |
| INPUT · OUTPUT | The port that the Tap listens to · the port that it also sends to. BACK and NEXT go through the list. |
| MAP | WBS CC or Mackie HUI. The text below shows which message moves which control. |
| BANK | The console channels that the map reaches: 16 with WBS CC, 8 with Mackie HUI. |
| Channel lamps 1-16 | Light at each message on that channel. Push one to see that channel alone; push it again for all. |
| PORT | The port that the analyzer shows, or every port. |
| NOTE · CC · PB · PC · SYSEX · CLOCK | Show or hide that kind of message. |
| PAUSE · CLEAR | Stops the list · empties it. |

## API

| Call | What |
|---|---|
| `GET /api/midi` | `{on, map, bank, in, out, ins, outs, virtual, attached, scan, absent, table, log}` |
| `POST /api/midi` | any of `{"on": bool, "map": "cc" \| "hui", "bank": 1-121 (the first CH), "in": "*" \| "" \| name, "out": "" \| name}` |
| `POST /api/midi` | `{"send": {"topic": "Output/Dev0/Channel1/Note/60", "payload": "100"}}`: one message in the wire grammar (Dev0 = the layer's outputs, Dev n = the n-th of `outs`); SysEx as `Output/Dev0/SysEx` with `"F0 … F7"` |
| `GET /api/midi/analyzer?since=<µs>` | `{now, paused, filter, rows, next, ports, lamps, stuck}` (without `since`: the stats alone) |
| `POST /api/midi/analyzer` | `{"clear": true}`, `{"pause": bool}`, `{"filter": {"port": name \| "", "channel": 0-16, "type": ["note", "cc", "pb", "pc", "sysex", "clock", "other"]}}` |

Saved in `midi.json` beside the Tap's log (`WBS_MIDI_FILE` over it). The settings and the analyzer's PAUSE and CLEAR are parameters (`midi/…`), so NMOS IS-12, ST 2138, IS-07 and the API card reach them; the layer and the analyzer are devices of the plugin.

## Files

| Path | What |
|---|---|
| `web/index.ts` | `MidiView`: the MIDI module and the MIDI ANALYZER, mounted by the XTM's CONTROL ▸ MIDI tab |
| `web/midi.css` | their faces, in the theme's tokens |
| `rust/build.rs` | writes the endpoint catalogue that `wbs_plugin::endpoints!()` reads |
| `rust/src/lib.rs` | the shared state, the log and the API (`status`, `control`, the send by hand, `analyzer_status`, `devices`) |
| `rust/src/conf.rs` | the settings (`Conf`), their checks and `midi.json` |
| `rust/src/layer.rs` | the conversions: MIDI in moves the console, a console change goes out, the echo guard, the HUI touch |
| `rust/src/worker.rs` | the worker thread: the scans on their curves, the Tap's own pair, the inputs and output attached |
| `rust/src/map.rs` | WBS CC and Mackie HUI, both ways |
| `rust/src/ports.rs` | the port lists, the retry curves, `is_own_port` |
| `rust/src/wire.rs` | the grammar of one message, both ways |
| `rust/src/analyzer.rs` | the ring, the decoding, the stats |
| `rust/src/plugin.rs` | the plugin: routes, parameters, start |
| `rust/examples/use_it.rs` | the map in a program of its own, with no port |
| `rust/vectors/midi_wire.json` | the wire grammar's test vectors |
| `test/module-test.json` | what `node tools/module-test.mjs MIDI.WBSps.ca` checks |

## Credit

`wire.rs`, its vectors, the port supervision (`is_own_port`, the two retry curves, an empty bench told apart from no MIDI subsystem) and the SysEx both ways come from APK.plugin.protocol.MIDI (LikeDotAudio, a private repository; Anthony Kuzub, APK.audio, MIT).

## Test

[TEST.md](TEST.md).

## Licence

Apache License 2.0: [LICENSE](LICENSE), [NOTICE](NOTICE).
