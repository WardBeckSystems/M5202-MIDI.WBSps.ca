# Block diagrams: MIDI.WBSps.ca

Written from `blocks.json` by `tools/block_diagrams.py`; do not edit by hand. Solid lines: audio or data. Dotted lines: side chain or control.

## M5202 MIDI layer (and bucket MIDI)

Read from: [rust/src/lib.rs](rust/src/lib.rs), [rust/src/plugin.rs](rust/src/plugin.rs), [rust/src/configuration.rs](rust/src/configuration.rs), [rust/src/worker.rs](rust/src/worker.rs), [rust/src/ports.rs](rust/src/ports.rs), [rust/src/layer.rs](rust/src/layer.rs), [rust/src/map.rs](rust/src/map.rs), [rust/src/wire.rs](rust/src/wire.rs), [rust/src/bucket_midi.rs](rust/src/bucket_midi.rs), [rust/src/buckets.rs](rust/src/buckets.rs), [rust/src/buckets_alsa.rs](rust/src/buckets_alsa.rs), [web/index.ts](web/index.ts)

```mermaid
flowchart LR
    M5202__ports(["MIDI PORTS IN"])
    M5202__gate{{"LAYER ON, ECHO"}}
    M5202__decode["MAP DECODE"]
    M5202__console["FADERS BUCKET"]
    M5202__watch>"CONSOLE CHANGES"]
    M5202__encode["MAP ENCODE"]
    M5202__outputs(["MIDI PORTS OUT"])
    M5202__registry[("PARAMETER REGISTRY")]
    M5202__bucket["BUCKET MIDI NODE"]
    M5202__peers(["OTHER TAPS"])
    M5202__ports --> M5202__gate
    M5202__gate --> M5202__decode
    M5202__decode --> M5202__console
    M5202__console --> M5202__watch
    M5202__watch --> M5202__encode
    M5202__encode --> M5202__outputs
    M5202__registry --> M5202__bucket
    M5202__bucket --> M5202__peers
    M5202__peers --> M5202__bucket
    M5202__decode -.-> M5202__outputs
    M5202__bucket -.-> M5202__registry
```

| Block | Role | What it does | Parameters |
|---|---|---|---|
| MIDI PORTS IN | input | Hot-plugged ports and the virtual 'WBS XTM MIDI' input (not Windows); rescans back off 250 ms to 5 s, 2 s to 60 s with no subsystem | `midi/in` |
| LAYER ON, ECHO | switch | Drops input when the layer is off or the port not chosen, and its own bytes heard back within 250 ms | `midi/on` `midi/in` |
| MAP DECODE | processor | WBS CC (16 channels from BANK) or Mackie HUI (8 strips, 14-bit faders, ping answered); BANK 1-121 of 128 channels | `midi/map` `midi/bank` |
| FADERS BUCKET | processor | POST /api/faders in process; the value the console took is remembered so it is not sent back | – |
| CONSOLE CHANGES | detector | Reads GET /api/faders every 100 ms while on; the first read only learns | – |
| MAP ENCODE | processor | Change to CC or HUI bytes inside the bank window; HUI fader touched, released after 400 ms | `midi/map` `midi/bank` |
| MIDI PORTS OUT | output | The virtual 'WBS XTM MIDI' output and the chosen port; also a send by hand (POST /api/midi) | `midi/on` `midi/out` |
| PARAMETER REGISTRY | store | Served parameters and their changes, read every 200 ms by bucket MIDI | – |
| BUCKET MIDI NODE | processor | One channel per module, 16 per device, parameters as 14-bit NRPN, text as System Exclusive; applies only a peer's later changes (own echo held 3 s) | – |
| OTHER TAPS | output | Linux ALSA client 'WBS <identifier>' joined to same-named ports; 20 ms tick, at most 128 events, state repeated when idle | – |

## M5202-ANALYZER MIDI Analyzer

Read from: [rust/src/analyzer.rs](rust/src/analyzer.rs), [rust/src/lib.rs](rust/src/lib.rs), [rust/src/worker.rs](rust/src/worker.rs), [rust/src/layer.rs](rust/src/layer.rs), [web/index.ts](web/index.ts)

```mermaid
flowchart LR
    M5202_ANALYZER__ports(["EVERY PORT"])
    M5202_ANALYZER__record>"RECORD AND COUNT"]
    M5202_ANALYZER__ring[("ROW RING")]
    M5202_ANALYZER__filter["FILTER"]
    M5202_ANALYZER__face(["GET ANALYZER"])
    M5202_ANALYZER__ports --> M5202_ANALYZER__record
    M5202_ANALYZER__record --> M5202_ANALYZER__ring
    M5202_ANALYZER__ring --> M5202_ANALYZER__filter
    M5202_ANALYZER__filter --> M5202_ANALYZER__face
    M5202__outputs --> M5202_ANALYZER__record
    M5202_ANALYZER__face -.-> M5202_ANALYZER__ports
    M5202__outputs["M5202 · MIDI PORTS OUT"]:::outside
    classDef outside stroke-dasharray: 4 4
```

| Block | Role | What it does | Parameters |
|---|---|---|---|
| EVERY PORT | input | Every input is attached while the analyzer was asked within 10 s | – |
| RECORD AND COUNT | meter | Each message in and out with what the Tap did; per port rate, clock, sensing, 16 channel counts, stuck notes (also while paused) | – |
| ROW RING | store | At most 60000 rows and 5 minutes | `midi/analyzer/pause` `midi/analyzer/clear` |
| FILTER | filter | Port, channel 0-16 and kinds note, cc, pb, pc, sysex, clock, other | – |
| GET ANALYZER | output | GET /api/midi/analyzer?since= gives the newest 400 matching rows, port counts and lamps | – |

## M5202-MIDI-2 MIDI 2.0 Browser, Tree and Generator

Read from: [rust/src/midi2_api.rs](rust/src/midi2_api.rs), [rust/src/midi2_node.rs](rust/src/midi2_node.rs), [rust/src/midi2.rs](rust/src/midi2.rs), [web/midi2.ts](web/midi2.ts)

```mermaid
flowchart LR
    M5202_MIDI_2__port(["MIDI 2.0 PORT IN"])
    M5202_MIDI_2__decode["ENVELOPE DECODE"]
    M5202_MIDI_2__node["MODULE DEVICES"]
    M5202_MIDI_2__access{{"CONTROL AND PROFILE"}}
    M5202_MIDI_2__registry[("PARAMETER REGISTRY")]
    M5202_MIDI_2__generator(["GENERATOR, DISCOVER"])
    M5202_MIDI_2__out(["MIDI 2.0 PORT OUT"])
    M5202_MIDI_2__face(["BROWSER AND LOG"])
    M5202_MIDI_2__port --> M5202_MIDI_2__decode
    M5202_MIDI_2__decode --> M5202_MIDI_2__node
    M5202_MIDI_2__node --> M5202_MIDI_2__access
    M5202_MIDI_2__access --> M5202_MIDI_2__registry
    M5202_MIDI_2__registry --> M5202_MIDI_2__node
    M5202_MIDI_2__node --> M5202_MIDI_2__out
    M5202_MIDI_2__generator --> M5202_MIDI_2__out
    M5202_MIDI_2__node --> M5202_MIDI_2__face
    M5202_MIDI_2__port --> M5202_MIDI_2__face
    M5202_MIDI_2__out --> M5202_MIDI_2__face
    M5202_MIDI_2__generator -.-> M5202_MIDI_2__node
```

| Block | Role | What it does | Parameters |
|---|---|---|---|
| MIDI 2.0 PORT IN | input | Linux ALSA client 'WBS2 <identifier>'; other Taps joined every 2 s, other devices after DISCOVER; long System Exclusive gathered | – |
| ENVELOPE DECODE | processor | Discovery, profile inquiry and on/off, property get, set and subscription | – |
| MODULE DEVICES | processor | One MIDI 2.0 device per module of each bucket: ResourceList, DeviceInfo, X-State, X-ParameterList, X-Blocks; follows an identical module of another Tap | – |
| CONTROL AND PROFILE | switch | Sets only while CONTROL is on (POST /api/midi2) and the module's profile is enabled | – |
| PARAMETER REGISTRY | store | Sets go to the registry; its changes are read every 200 ms and notified to subscribers | – |
| GENERATOR, DISCOVER | generator | A typed F0 … F7 message, or a discovery inquiry (also every 10 s) | – |
| MIDI 2.0 PORT OUT | output | At most 32 messages each 20 ms tick | – |
| BROWSER AND LOG | output | GET /api/midi2 lists own and heard devices; /api/midi2/log keeps 500 lines | – |

## Parameters in no block

- `console1/fader/in`
- `console1/fader/out`
- `console1/strip/in`
- `console1/strip/out`
- `midi/buckets/receive`
- `midi/buckets/send`
