# MIDI · WBSps.ca

<!-- made:blocks -->
## Block diagrams

Solid lines: audio or data. Dotted lines: side chain or control. What each block does: [BLOCKS.md](BLOCKS.md).

### M5202 MIDI layer (and bucket MIDI)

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

### M5202-ANALYZER MIDI Analyzer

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

### M5202-MIDI-2 MIDI 2.0 Browser, Tree and Generator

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

<!-- /made:blocks -->

<!-- made:top -->
| Module | What it does | Live module | Archive document | Core code |
|---|---|---|---|---|
| **M5202 MIDI** | MIDI MOVES THE CONSOLE, BOTH WAYS | [#discovery-10](https://xtm.wbsps.ca/#discovery-10) | new module | [wbs-midi](https://github.com/WardBeckSystems/M5202-MIDI.WBSps.ca/tree/main/rust/src) |
| **M5202 MIDI Analyzer** | EVERY MIDI MESSAGE, DECODED | [#discovery-10](https://xtm.wbsps.ca/#discovery-10) | new module | [wbs-midi](https://github.com/WardBeckSystems/M5202-MIDI.WBSps.ca/tree/main/rust/src) |
| **M5202 Console 1** | A CONSOLE 1 SURFACE ON THE CONSOLE | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-console1](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap/tree/main/apps/console1/src) |
| **M5202 MIDI 2.0 Browser** | EVERY MIDI 2.0 DEVICE, OWN AND HEARD | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-midi](https://github.com/WardBeckSystems/M5202-MIDI.WBSps.ca/tree/main/rust/src) |
| **M5202 MIDI 2.0 Tree** | MIDI 2.0 DEVICES BY BUCKET AND MODULE | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-midi](https://github.com/WardBeckSystems/M5202-MIDI.WBSps.ca/tree/main/rust/src) |
| **M5202 MIDI 2.0 Generator** | SEND A MIDI 2.0 MESSAGE | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-midi](https://github.com/WardBeckSystems/M5202-MIDI.WBSps.ca/tree/main/rust/src) |
<!-- /made:top -->

This module is the **MIDI** (Musical Instrument Digital Interface) part of the Ward-Beck XTM and Audio Tap.

- `web/` holds the faces. They show in the XTM under **NMOS → MIDI** and **NMOS → MIDI 2.0**.
- `rust/` holds the Tap plugin (crate `wbs-midi`).
- All the faces have the model number **M5202**. The word at the foot tells them apart.

> "All of these conversions and hand offs should be there" · "all the modules do is control the tap portions that drive it" · "the midi needs an analyzer as well" (2026-12-12)

The Tap does each conversion. The faces only show and set it.

## Manual

<!-- made:manual -->
The same manual is in the console: put the pointer on the module and press **?**.

- M5202 MIDI
- M5202 MIDI Analyzer
- M5202 Console 1
- M5202 MIDI 2.0 Browser
- M5202 MIDI 2.0 Tree
- M5202 MIDI 2.0 Generator

### M5202 MIDI

#### What it is for

This module connects a MIDI (Musical Instrument Digital Interface) controller to the faders of the console. Use it to work the console from a fader box or from an audio workstation, and to let motor faders follow the console.

#### How it works

The Audio Tap reads the MIDI input and moves the console. Each move of the console, from any hand, goes out as MIDI in the same way. On Linux and macOS the Tap also makes its own port, WBS XTM MIDI, so that a program on this computer can connect without hardware. MAP selects the language: WBS CC or Mackie HUI.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **ON** | Starts and stops the connection and the port WBS XTM MIDI. It starts off. |
| 2 | **State line** | Shows PORTS WBS XTM MIDI, ON, OFF or NO MIDI ON THIS COMPUTER. |
| 3 | **INPUT** | Selects the port that the console listens to: every input, WBS XTM MIDI only, or one port. BACK and NEXT step, and a push on the screen opens the list. It starts at every input. |
| 4 | **OUTPUT** | Selects one port that also gets the moves of the console. It starts at WBS XTM MIDI only. |
| 5 | **MAP** | Selects WBS CC, one MIDI channel for each console channel, or Mackie HUI. It starts at WBS CC. |
| 6 | **BANK** | Selects the console channels that the controller works on: 16 with WBS CC, 8 with Mackie HUI. It starts at channel 1. |
| 7 | **Map screen** | Shows which message moves which control. |
| 8 | **Event lines** | Show the last events of the connection. |

#### How to connect a fader box

1. Connect the box to this computer.
2. Push ON until it lights.
3. Step INPUT to the name of the box.
4. Step OUTPUT to the same name, if the box has motor faders or lamps.
5. Step MAP to Mackie HUI, or to WBS CC and set the box as the map screen shows.
6. Move a fader on the box.

**Result:** The console fader moves with the box.

#### How to connect an audio workstation on this computer

1. Push ON until it lights.
2. Step INPUT to WBS XTM MIDI only.
3. Select WBS XTM MIDI as input and output in the workstation.
4. Send CC 7 on MIDI channel 1.

**Result:** The fader of the first channel in BANK moves.

#### How to work on other channels

1. Look at BANK.
2. Push NEXT until it shows the channels that you want.
3. Move a fader on the controller.

**Result:** The controller works on the channels that BANK shows.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The state line shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap on this computer. If you do not have it, push the NO TAP screen to download it. |
| The state line shows NO MIDI ON THIS COMPUTER. | The system has no MIDI service. | Install the MIDI support of the system, and start the Tap again. |
| The controller moves, but the console does not. | ON is dark, the wrong INPUT is selected, or the MAP does not fit. | Look at the message in ANALYZER. Its last words tell what the console did with it. |
| The name of the port shows “(not plugged in)”. | The controller is not connected. | Connect it. The Tap finds it again after some seconds. |
| The controller works, but CONSOLE 1 has its port. | A port that CONSOLE 1 uses is left to that module. | Set the port in CONSOLE 1 to None, or use another port here. |

#### Good to know

- With WBS CC, CC 7 is the fader, CC 10 is PAN, CC 20 is CH ON and CC 21 is SOLO. Value 80 of CC 7 is unity.
- With Mackie HUI, MUTE on the controller is CH ON off.

### M5202 MIDI Analyzer

#### What it is for

This module shows each MIDI message with its meaning and with what the console did. MIDI is the Musical Instrument Digital Interface. Use it to find out what a controller sends, or why it does not move the console.

#### How it works

The Audio Tap keeps the messages of all ports, in and out, for 5 min at most. The analyzer works also when ON is off in the MIDI module. The lamps, PORT and the kind keys only select what you see.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **Channel lamps 1 to 16** | Light at each message on that MIDI channel. Push one to see only that channel. Push it again to see all. |
| 2 | **PORT** | Selects one port, or every port. It starts at every port. |
| 3 | **NOTE, CC, PB, PC, SYSEX and CLOCK** | Show or hide one kind of message. CC is control change, PB is pitch bend, PC is program change and SYSEX is system exclusive. All start on. |
| 4 | **PAUSE** | Stops the list. The key lights. Push it again to continue. |
| 5 | **CLEAR** | Empties the list. |
| 6 | **Rate line** | Shows the messages in one second. CLOCK and SENSE show when the port sends clock or active sensing. |
| 7 | **STUCK line** | Names each note that started and did not stop. |
| 8 | **Message list** | Shows the time, IN or OUT, the type, the channel, the data and the effect. Hold the pointer on a line to read the port and the bytes. |

#### How to find out what a knob sends

1. Step PORT to your controller.
2. Push CLOCK until it is dark, if clock messages fill the list.
3. Push CLEAR.
4. Turn the knob.
5. Read the type, the channel and the data.

**Result:** You know the message, such as CC 7 on CH 3.

#### How to find out why a control does not work

1. Push CLEAR.
2. Move the control on the controller.
3. Look for the new IN line.
4. Read the last words of the line.

**Result:** The words name the console control that moved, or the reason why nothing moved.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The rate line shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap on this computer. If you do not have it, push the NO TAP screen to download it. |
| No line comes when you move the controller. | The wrong port, channel or kind is selected, or PAUSE is lit. | Step PORT to every port, push all kind keys on, and push the lit channel lamp and PAUSE. |
| A line says “ignored (MIDI layer off)”. | ON is dark in the MIDI module. | Push ON in the MIDI module. |
| A line says “echo suppressed”. | The message is the Tap’s own, which came back from the controller. | No action is necessary. This stops a loop. |
| STUCK shows a note. | A key stays down, or its end message was lost. | Push and release that key again. |

### M5202 Console 1

#### What it is for

This module connects a Softube Console 1 channel unit and its fader unit to the console. Use it to work one channel with real knobs: level, filter, equalizer and compressor.

#### How it works

You pick a MIDI (Musical Instrument Digital Interface) port for each unit, in both directions. A track key on the unit selects a console channel, and the knobs then work on that channel. The equalizer and compressor keys switch the inserts of the channel in and out. Their knobs move the module that stands in the insert. The lamps and meters of the unit follow the console.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **CONSOLE 1 INPUT** | Selects the port that the channel unit sends to the Tap. BACK and NEXT step, and a push on the screen opens the list. It starts at None. |
| 2 | **CONSOLE 1 OUTPUT** | Selects the port for the lamps and meters of the channel unit. It starts at None. |
| 3 | **FADER INPUT** | Selects the port that the fader unit sends to the Tap. It starts at None. |
| 4 | **FADER OUTPUT** | Selects the port for the motors and lamps of the fader unit. It starts at None. |
| 5 | **State line** | Shows for each unit OPEN, INPUT OPEN, OUTPUT OPEN, NOT PLUGGED IN or NO PORT PICKED, and then the selected channel. |

#### How to connect a Console 1 channel unit

1. Connect the unit to this computer.
2. Step CONSOLE 1 INPUT to the name of the unit.
3. Step CONSOLE 1 OUTPUT to the same name.
4. Look at the state line.
5. Push a track key on the unit.
6. Turn the volume knob.

**Result:** The state line shows OPEN and the channel, and the channel fader moves.

#### How to put an equalizer in a channel from the unit

1. Make sure that the channel has a flow.
2. Push the track key of the channel.
3. Push the equalizer key of the unit until it lights.
4. Turn its knobs.

**Result:** The equalizer of the channel is in, and its module follows the knobs.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The state line shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap on this computer. If you do not have it, push the NO TAP screen to download it. |
| The state line shows NOT PLUGGED IN. | The picked port is not on this computer. | Connect the unit and make sure that it has power. |
| The knobs do nothing, and the keys stay dark. | No channel is selected. | Push a track key on the unit. |
| The equalizer key lights, but the sound does not change. | The channel has no flow, or its module is switched off in the console. | Give the channel a flow at the fader, and look at the equalizer module. |
| The unit moves the console, but its lamps stay dark. | No OUTPUT is picked. | Step the OUTPUT of that unit to its name. |

### M5202 MIDI 2.0 Browser

#### What it is for

This module lists the MIDI 2.0 devices: the modules of this Audio Tap and the devices that it hears. MIDI is the Musical Instrument Digital Interface. Use it to see who is there and to pick a device for a message.

#### How it works

Each Tap module is one MIDI 2.0 device with a number of its own. The Tap asks every 10 s which devices are there. Before the first DISCOVER, it speaks only with other Taps. After it, the Tap also asks all other MIDI ports of this computer. An identical module of another Tap is followed: its changes come to this Tap.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **DISCOVER** | Asks all MIDI devices on this computer to answer. |
| 2 | **CONTROL** | Permits received values to change the modules of this Tap. It starts on at each start of the Tap. |
| 3 | **FIND** | Shows only the devices that have your text in the number, bucket, module or port. |
| 4 | **Count line** | Shows the number of OWN and HEARD devices. NOT RUNNING means that the MIDI 2.0 port is not open. |
| 5 | **Device list** | Shows the number, the bucket, the module and the port of each device, 200 at most. THIS TAP is your own. FOLLOWED is an identical module. Push a line to put its number in GENERATOR. |

#### How to find a MIDI 2.0 device

1. Connect the device to this computer.
2. Push DISCOVER.
3. Look at HEARD on the count line.
4. Type a part of its name in FIND.

**Result:** The device is in the list with its number.

#### How to let two Taps follow each other

1. Start the Tap on both sides and connect their MIDI ports.
2. Look for the word FOLLOWED on the lines.
3. Push CONTROL until it lights.
4. Move a control on the other Tap.

**Result:** The same control moves on this Tap.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The count line shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap on this computer. If you do not have it, push the NO TAP screen to download it. |
| The count line shows NOT RUNNING. | The system is not Linux, or the install profile does not announce. | Use a Tap on Linux with a profile that announces. |
| A device is connected, but it is not in the list. | It does not support MIDI 2.0 discovery. | Use the MIDI module for a MIDI 1.0 controller. |
| A followed module does not move. | CONTROL is off. | Push CONTROL until it lights. |

#### Good to know

- The MIDI 2.0 tab is not in the console yet. This text is for the version that has it.

### M5202 MIDI 2.0 Tree

#### What it is for

This module shows the same MIDI 2.0 devices as BROWSER, in order of bucket. MIDI is the Musical Instrument Digital Interface. Use it when you know where a module is, but not its number.

#### How it works

The devices of one bucket are together under the name of that bucket. The words in FIND of BROWSER also make this tree shorter. A push on a module puts its number in GENERATOR.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **Buckets** | Show the name of each bucket and its number of devices. Push one to open or close it. |
| 2 | **Modules** | In an open bucket. Show the number, bucket, module and port of each device. Push one to choose it for GENERATOR. |

#### How to choose a module for a message

1. Push the bucket of the module.
2. Push the module.
3. Look at TO in GENERATOR.

**Result:** TO shows the number of that module.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The tree is empty. | The Tap does not run, or FIND has words that match nothing. | Look at the count line of BROWSER, and clear FIND. |
| A bucket shows only a number. | The other device gave no name for its bucket. | Open it, and look at the port to see which device it is. |

#### Good to know

- The MIDI 2.0 tab is not in the console yet. This text is for the version that has it.

### M5202 MIDI 2.0 Generator

#### What it is for

This module makes and sends one MIDI 2.0 message. MIDI is the Musical Instrument Digital Interface. Use it to test whether a device answers.

#### How it works

The three question keys write a complete message in the box, for the device at TO. You can change the message before you send it. SEND puts it on the MIDI 2.0 port of the Tap. The question and the answer show in the ANALYZER of MIDI 2.0.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **TO** | The number of the device, in hexadecimal. An empty box is all devices. A push on a device in BROWSER or TREE fills it. |
| 2 | **DISCOVERY** | Writes the question: who are you? |
| 3 | **PROFILES** | Writes the question: which profiles do you have? |
| 4 | **GET STATE** | Writes the question: what are your values now? |
| 5 | **MESSAGE** | Shows the message in hexadecimal. It starts with F0 and ends with F7. |
| 6 | **SEND** | Sends the message. |
| 7 | **Error line** | Shows the reason when a message is refused. |

#### How to ask a device for its values

1. Push the device in BROWSER.
2. Push GET STATE.
3. Push SEND.
4. Look at ANALYZER.

**Result:** An OUT line shows the question, and an IN line shows the answer.

#### How to ask who is there

1. Clear TO.
2. Push DISCOVERY.
3. Push SEND.
4. Look at HEARD in BROWSER.

**Result:** Each MIDI 2.0 device answers with its own number.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The error line asks for a System Exclusive message. | MESSAGE is empty or has an error. | Push one of the question keys to write a correct message. Then push SEND. |
| No answer comes. | The device does not support that question, or TO has the wrong number. | Push DISCOVERY first. Then pick the device again in BROWSER, because its number can change at a restart. |
| SEND gives no error, but no OUT line comes. | The MIDI 2.0 port is not open. | Look for NOT RUNNING in BROWSER. |

#### Good to know

- The MIDI 2.0 tab is not in the console yet. This text is for the version that has it.
<!-- /made:manual -->

## Front

<!-- made:front -->
<img src="docs/front.png" alt="The front of the M5202 MIDI" height="420">
<img src="docs/front-m5202-analyzer.png" alt="The front of the M5202 MIDI Analyzer" height="420">
<!-- /made:front -->

## In its bucket

<!-- made:bucket -->
<img src="docs/bucket.png" alt="The whole bucket: DISCOVERY in the XTM" width="100%">
<!-- /made:bucket -->

## Its board

<!-- made:board -->
Hold the model number M5202 for 0.6 s: the board opens.

<img src="docs/pcb.png" alt="The board: IN, GUIDE, CIRCUIT, SETTINGS, OUT" width="100%">
<!-- /made:board -->

## How to use

<!-- made:use -->
Open the XTM at [#discovery-10](https://xtm.wbsps.ca/#discovery-10) and [#discovery](https://xtm.wbsps.ca/#discovery). The [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) must run on the same computer.

The steps of each job are in the [Manual](#manual).
<!-- /made:use -->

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
| CONSOLE 1 INPUT · OUTPUT | The ports of the Console 1 surface (the channel strip unit). `NONE` until you pick one. The line below says whether each is open. |
| FADER INPUT · OUTPUT | The ports of the Console 1 fader unit. What the keys of the surface switch: [the Audio Tap docs/CONSOLE1.md](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap/blob/main/docs/CONSOLE1.md). |

## Ins and outs

<!-- made:io -->
M5202: in: data only, no audio; out: data only, no audio.

M5202: in: data only, no audio; out: nothing.

Control by a protocol: each line of [Parameters](#parameters) has the same path in NMOS IS-12, NMOS IS-07 (a tally), Ember+ and SMPTE ST 2138. By RPC, `midi/bank` is `GetMidiBank` and `SetMidiBank`; by OSC, the address `/midi/bank`.
<!-- /made:io -->

## API

<!-- made:api -->
The Tap answers on `http://localhost:8467`. The answers below are from a Tap with no settings, cut where "…" stands. Send a body with `curl -s localhost:8467/<route> -d '<body>'`.

**`GET /api/midi`**

```json
{
  "on": false,
  "map": "cc",
  "bank": 1,
  "in": "*",
  "out": "",
  "ins": [],
  "outs": [],
  "virtual": null,
  "attached": [],
  "scan": "there is no MIDI subsystem on this machine: MIDI support cou …",
  "absent": true,
  "table": "MIDI ch 1-16 = CH 1-16\nCC  7  FADER\nCC 10  PAN\nCC 12  SENS\nC …",
  "log": []
}
```

**`POST /api/midi`**. The answer is the new state, as `GET` gives it.

```jsonc
{"on":false}
{"map":"cc"}
```

**`GET /api/midi/analyzer`**

```json
{
  "now": 1797520983203307,
  "paused": false,
  "keep_s": 300,
  "held": 0,
  "filter": { "port": "", "channel": 0, "type": [] },
  "rows": [],
  "next": 18446744073709552000,
  "ports": [],
  "lamps": [0, 0, "… 14 more"],
  "stuck": []
}
```

**`POST /api/midi/analyzer`**. The answer is the new state, as `GET` gives it.

```jsonc
{"pause":true}
{"clear":true}
```
<!-- /made:api -->

| Call | What |
|---|---|
| `GET /api/midi` | `{on, map, bank, in, out, ins, outs, virtual, attached, scan, absent, table, log}` |
| `POST /api/midi` | any of `{"on": bool, "map": "cc" \| "hui", "bank": 1-121 (the first CH), "in": "*" \| "" \| name, "out": "" \| name}` |
| `POST /api/midi` | `{"send": {"topic": "Output/Dev0/Channel1/Note/60", "payload": "100"}}`: one message in the wire grammar (Dev0 = the layer's outputs, Dev n = the n-th of `outs`); SysEx as `Output/Dev0/SysEx` with `"F0 … F7"` |
| `GET /api/midi/analyzer?since=<µs>` | `{now, paused, filter, rows, next, ports, lamps, stuck}` (without `since`: the stats alone) |
| `POST /api/midi/analyzer` | `{"clear": true}`, `{"pause": bool}`, `{"filter": {"port": name \| "", "channel": 0-16, "type": ["note", "cc", "pb", "pc", "sysex", "clock", "other"]}}` |

Saved in `midi.json` beside the Tap's log (`WBS_MIDI_FILE` over it). The settings and the analyzer's PAUSE and CLEAR are parameters (`midi/…`), so NMOS IS-12, ST 2138, IS-07 and the API card reach them; the layer and the analyzer are devices of the plugin.

## Parameters

<!-- made:params -->
| Path | Label | Kind | Range | Unit | Step |  |
|---|---|---|---|---|---|---|
| `midi/on` | MIDI · ON | bool | true, false | – | – | get, set |
| `midi/map` | MIDI · MAP | enum | cc, hui | – | – | get, set |
| `midi/bank` | MIDI · BANK | number | 1 … 121 | CH | 8 | get, set |
| `midi/in` | MIDI · INPUT | text | – | – | – | get, set |
| `midi/out` | MIDI · OUTPUT | text | – | – | – | get, set |
| `midi/analyzer/pause` | MIDI ANALYZER · PAUSE | bool | true, false | – | – | get, set |
| `midi/analyzer/clear` | MIDI ANALYZER · CLEAR | action | – | – | – | fire |

All of them, with their values now: `GET /api/params`.
<!-- /made:params -->

## Hooks and handles

<!-- made:hooks -->
### DSP and engine

Crate [`wbs-midi`](https://github.com/WardBeckSystems/M5202-MIDI.WBSps.ca/tree/main/rust/src)

<details>
<summary>75 public items</summary>

| Public item | What it does |
|---|---|
| `const KEEP_MICROSECONDS: u64 = 5 * 60 * 1_000_000` (`analyzer`) | The longest time that a row is kept, in microseconds. |
| `const ROWS_MAXIMUM: usize = 60_000` (`analyzer`) | The most rows kept. |
| `const PAGE: usize = 400` (`analyzer`) | The most rows that one GET returns (the newest). |
| `const KINDS: [&str; 7] = ["note", "cc", "pb", "pc", "sysex", "clock", "o …` (`analyzer`) | The filter keys of the face. |
| `enum Direction` (`analyzer`) | The direction of a message. |
| `struct Row` (`analyzer`) | One message on a port, with the time in microseconds and what the XTM did with it. |
| `struct Filter` (`analyzer`) | The face's filter: a port, a channel (0 = all), the kinds (empty = all). |
| `fn now_microseconds() -> u64` (`analyzer`) | Gives the time now in microseconds since 1970. |
| `fn record(port: &str, direction: Direction, bytes: &[u8], did: impl Into<String>)` (`analyzer`) | Records one message on a port, and what the XTM did with it. |
| `struct Decoded` (`analyzer`) | What one message is. |
| `fn note_name(note_number: u8) -> String` (`analyzer`) | Gives the name of a note: 60 = C4 (middle C). |
| `fn cc_name(cc: u8) -> &'static str` (`analyzer`) | Gives the name of a controller as the MIDI 1.0 specification names it. |
| `fn surface_text(bytes: &[u8]) -> Option<String>` (`analyzer`) | Gives a HUI or MCU SysEx (F0 00 00 66 &lt;model> …) as words: the strip, LCD or time code text. |
| `fn decode(bytes: &[u8]) -> Decoded` (`analyzer`) | Gives what one message is. |
| `fn snapshot(since: u64) -> Value` (`analyzer`) | Gives the reply of GET /api/midi/analyzer: the rows after `since` that pass the filter, and the counts. |
| `fn control(request: &JsonObject<String, Value>) -> Result<Value, String>` (`analyzer`) | Applies POST /api/midi/analyzer: clear, pause or filter. |
| `struct Configuration` | The settings of the MIDI layer. |
| `fn apply(&self, request: &JsonObject<String, Value>) -> Result<Configuration, String>` (`Configuration`) | Gives these settings with a POST's settings on them. |
| `const CHANNELS: usize = 128` (`map`) | The console's channels (Faders STRIPS: 1-24 the placement's, 25-128 the user's own; 128 since 2026-12-13: "Make the console 128 channels wide"). |
| `const FADER_OFF: f64 = -80.0` (`map`) | The fader's bottom (off), in decibels. |
| `const FADER_MAXIMUM: f64 = 15.0` (`map`) | The fader's top, as gain in decibels; unity (0 decibels) is the −15 mark. |
| `const AUXILIARY_OFF: f64 = -60.0` (`map`) | The bottom of an auxiliary send, in decibels. |
| `const AUXILIARY_MAXIMUM: f64 = 10.0` (`map`) | The top of an auxiliary send, in decibels. |
| `const SENSITIVITY_MINIMUM: f64 = -20.0` (`map`) | The bottom of SENS (sensitivity), in decibels. |
| `const SENSITIVITY_MAXIMUM: f64 = 20.0` (`map`) | The top of SENS (sensitivity), in decibels. |
| `fn fader_position(decibels: f64) -> f64` (`map`) | Gives the position of the cap for a level: 0 bottom … 1 top. |
| `fn fader_decibels(position: f64) -> f64` (`map`) | Gives the level for a position of the cap, to the half decibel (the bottom is off). |
| `enum Control` (`map`) | A control of a console channel that the maps reach. |
| `const CONTROLS: [Control; 11] = [Control::Level, Control::Pan, Control::Sensiti …` (`map`) | Each control, in CC order. |
| `fn cc(self) -> u8` (`map`, `Control`) | Gives the WBS CC number of the control. |
| `fn from_cc(cc: u8) -> Option<Control>` (`map`, `Control`) | Gives the control of a WBS CC number. |
| `fn name(self) -> String` (`map`, `Control`) | Gives the name of the control as the console shows it. |
| `fn switch(self) -> bool` (`map`, `Control`) | Tells if the control is a switch (in / out). |
| `fn read(self, channel: &Value) -> Option<f64>` (`map`, `Control`) | Gives its value in one channel of GET /api/faders (`channels[n]`). |
| `fn body(self, channel: usize, value: f64) -> Value` (`map`, `Control`) | Gives the POST /api/faders body that sets it. |
| `fn as_text(self, value: f64) -> String` (`map`, `Control`) | Gives a value as text (IN / OUT, a pan, decibels). |
| `fn to_unit(self, value: f64) -> f64` (`map`, `Control`) | Gives a value as 0 … 1 (for the fader: where the cap sits). |
| `fn from_unit(self, unit: f64) -> f64` (`map`, `Control`) | Gives the value of 0 … 1. |
| `enum Map` (`map`) | The map in use: WBS CC or Mackie HUI. |
| `fn key(self) -> &'static str` (`map`, `Map`) | Gives the key of the map in the API (Application Programming Interface) ("cc", "hui"). |
| `fn of(key: &str) -> Option<Map>` (`map`, `Map`) | Gives the map of a key, or None. |
| `fn width(self) -> usize` (`map`, `Map`) | Gives the number of channels that a bank reaches: CC 16 MIDI channels, HUI 8 strips. |
| `struct Hui` (`map`) | The state of a HUI host between messages: the zone that it addressed, and the MSB (Most Significant Byte) of each fader. |
| `struct Decoded` (`map`) | What one message asks of the console: moves (channel, control, value), bytes to answer with, and what it was. |
| `fn decode(map: Map, bank: usize, hui: &mut Hui, message: &[u8]) -> Decoded` (`map`) | Gives what the console does for one message in. |
| `fn touch(strip: u8, on: bool) -> Vec<u8>` (`map`) | Gives the bytes of a HUI fader touched or released. |
| `fn encode(map: Map, bank: usize, channel: usize, control: Control, value: f64, previous: f64) -> Vec<u8>` (`map`) | Gives the bytes out for one console change (empty when the map has nothing for it). |
| `fn table(map: Map, bank: usize) -> String` (`map`) | Gives the map as words. |
| `fn plug()` | Plugs MIDI into the host, with its parameters. |
| `const OWN: &str = "WBS XTM MIDI"` (`ports`) | The Tap's own client and port name. |
| `fn is_own_port(name: &str) -> bool` (`ports`) | Tells if this Tap opened the port itself (and so it is not a device). |
| `struct Ports` (`ports`) | The input and output ports found. |
| `fn scan_inputs() -> Result<Vec<String>, String>` (`ports`) | Gives the input ports, or why the input side could not be asked. |
| `fn scan_outputs() -> Result<Vec<String>, String>` (`ports`) | Gives the output ports, or why the output side could not be asked. |
| `fn describe(inputs: &Result<Vec<String>, String>, outputs: &Result<Vec<String>, String>) -> String` (`ports`) | Gives one sentence about a scan that says which of the two facts was measured (APK (APK.audio) scan::describe). |
| `fn subsystem_absent(inputs: &Result<Vec<String>, String>, outputs: &Result<Vec<String>, String>) -> bool` (`ports`) | Tells if neither side could be opened: the subsystem is absent, not idle. |
| `const TRANSIENT_FLOOR: Duration = Duration::from_millis(250)` (`ports`) | The first wait when the subsystem is there and nothing is plugged in. |
| `const TRANSIENT_CEILING: Duration = Duration::from_secs(5)` (`ports`) | The longest wait on the short curve, and the watch period of a set that is there. |
| `const REFUSAL_FLOOR: Duration = Duration::from_secs(2)` (`ports`) | The first wait when there is no MIDI subsystem. |
| `const REFUSAL_CEILING: Duration = Duration::from_secs(60)` (`ports`) | The longest wait on the long curve. |
| `struct Pace` (`ports`) | When to ask again, from what the last scan found. |
| `enum Found` (`ports`) | What a scan found. |
| `fn after(&mut self, found: Found) -> Duration` (`ports`, `Pace`) | Gives the wait before the next scan, after a scan that found `f`. |
| `const DEVICE_ROOT: &str = "APK.audio/System/Protocols/midi/Device"` (`wire`) | The bridge's root. |
| `const SYSEX: &str = "SysEx"` (`wire`) | The leaf under `Dev<n>` that carries a SysEx message. |
| `fn input_message(raw: &[u8]) -> Option<(String, String)>` (`wire`) | Gives the path and payload of one message read from a port. |
| `fn output_message(topic: &str, payload: &str) -> Option<(usize, Vec<u8>)>` (`wire`) | Gives (port index, raw bytes) for `…Output/Dev1/Channel1/Note/60` and a payload, or `None` for a topic that names no message that this can send. |
| `fn sysex_hexadecimal(bytes: &[u8]) -> String` (`wire`) | Gives bytes as `F0 00 66 F7`: upper-case hexadecimal, one space between bytes. |
| `fn parse_sysex(text: &str) -> Option<Vec<u8>>` (`wire`) | Reads a SysEx payload as hexadecimal (spaces optional, any case). |
| `fn split(bytes: &[u8]) -> Vec<Vec<u8>>` (`wire`) | Splits a byte stream into whole messages: SysEx to its F7, a status with its data bytes (running status kept), real-time bytes alone where they fall. |
| `fn start()` | Starts the worker thread: the lists on their curves, the inputs attached on a change, the console read for changes. |
| `fn status() -> Value` | Gives the reply of GET /api/midi. |
| `fn control(request: &JsonObject<String, Value>) -> Result<Value, String>` | Applies POST /api/midi: a send by hand, or the settings (checked first, saved when changed). |
| `fn analyzer_status(query: &str) -> Value` | Gives the reply of GET /api/midi/analyzer (?since=&lt;microseconds>: the rows after that time; without it, only the stats). |
| `fn devices() -> Vec<wbs_plugin::Device>` | Gives the plugin's devices: the layer and its analyzer. |

</details>

### Face

| Export | File | What it is |
|---|---|---|
| `class MidiView` | [web/index.ts](web/index.ts) | The MIDI and MIDI ANALYZER modules. |
| `class Midi2View` | [web/midi2.ts](web/midi2.ts) | – |

`data-*` handles (the code looks for them): `data-bucket`, `data-dm-up`, `data-midi`, `data-midi-an`, `data-midi-ch`, `data-midi-kind`, `data-midi-log`, `data-midi-map`, `data-midi-port`, `data-midi-state`, `data-midi-strip`, `data-midi-stuck`, `data-midi-val`, `data-midi2`, `data-midi2-bytes`, `data-midi2-count`, `data-midi2-find`, `data-midi2-list`, `data-midi2-log`, `data-midi2-sent`, `data-midi2-to`, `data-midi2-tree`, `data-midi2-unique`, `data-step-dir`.

`data-*` marks (the face writes them; the XTM's shell or CSS reads them): `data-rack-break`, `data-rack-group`, `data-rack-units`.
<!-- /made:hooks -->

## Build with it

<!-- made:build -->
The crate `wbs-midi` is a member of the workspace of the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap), where this repo is `modules/MIDI.WBSps.ca`. It builds there, not alone. Another crate of the workspace uses it with:

```toml
[dependencies]
wbs-midi = { path = "../../MIDI.WBSps.ca/rust" }
```

The example [rust/examples/use_it.rs](rust/examples/use_it.rs):

```rust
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
```

Build and test:

```sh
git clone --recurse-submodules https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap && cd Ward-Beck-Audio-Tap
cargo test -p wbs-midi
cargo run -p wbs-midi --example use_it

# the face, in the XTM
git clone --recurse-submodules https://github.com/WardBeckSystems/XTM.WBSps.ca && cd XTM.WBSps.ca
npm install && npx vite
```
<!-- /made:build -->

## Reuse it

<!-- made:reuse -->
- **As a Tap plugin**: `wbs-midi` plugs into the Audio Tap. Put it in the dependencies of `host/`; the host finds its `plug()`. Leave it out, and the Tap runs without it.
- **As a face**: the XTM mounts this repo as `MIDI.WBSps.ca/`. The face imports the parts that it shares (the module shell, the dot screens) from the `src/` of the XTM, so it runs inside the XTM or a page with that folder. The XTM uses it so (`src/views/discovery-view.ts`):

  ```ts
  import { MidiView } from '../../MIDI.WBSps.ca/web';
  ```
- **Licence**: Apache 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). Keep the notices. Ward-Beck Systems is a trademark; the licence does not cover the name.
<!-- /made:reuse -->

## Test

<!-- made:test -->
The tests and the procedure by hand: [TEST.md](TEST.md). From the XTM's folder:

```sh
node tools/module-test.mjs MIDI.WBSps.ca
```
<!-- /made:test -->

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

## Files

| Path | What |
|---|---|
| `web/index.ts` | `MidiView`: the MIDI module and the MIDI ANALYZER, mounted by the XTM's CONTROL ▸ MIDI tab |
| `web/midi.css` | their faces, in the theme's tokens |
| `web/midi2.ts`, `web/midi2.css` | `Midi2View`: the MIDI 2.0 BROWSER, TREE, GENERATOR and ANALYZER (draft) |
| `rust/build.rs` | writes the endpoint catalogue that `wbs_plugin::endpoints!()` reads |
| `rust/src/lib.rs` | the shared state, the log and the API (`status`, `control`, the send by hand, `analyzer_status`, `devices`) |
| `rust/src/configuration.rs` | the settings (`Configuration`), their checks and `midi.json` |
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

`wire.rs`, its vectors, the port supervision (`is_own_port`, the two retry curves, an empty bench told apart from no MIDI subsystem) and the SysEx both ways come from APK.plugin.protocol.MIDI (LikeDotAudio, a private repository; APK.audio, MIT).

A port that the Softube Console 1 surface of the Audio Tap is picked on is left to that surface: the layer does not listen to it
or send to it, so one knob moves one target.

## MIDI 2.0

**Draft.** The faces BROWSER, TREE, GENERATOR and ANALYZER of MIDI 2.0 (`web/midi2.ts`) call these paths:

| Call | What |
|---|---|
| `GET /api/midi2` | `{running, control, own: [device], heard: [device]}` |
| `GET /api/midi2/log?since=n` | `{next, rows: [{count, way, text}]}` |
| `POST /api/midi2` | `{"discover": true}`, `{"control": bool}` or `{"send": "F0 7E … F7"}` (a System Exclusive message in hexadecimal) |

The Audio Tap answers them: `rust/src/midi2_api.rs` (port and paths), `midi2_node.rs` (one device for each module) and
`midi2.rs` (the MIDI-CI (Capability Inquiry) messages). A device answers discovery, endpoint inquiry, profile inquiry and
On / Off, and property exchange (`ResourceList` with the JSON Schema of `X-State`, `DeviceInfo`, `X-State`,
`X-ParameterList`, `X-Blocks`, subscriptions to `X-State`), in ASCII or Mcoded7.

| Resource | What |
|---|---|
| `X-State` | `{"parameters": {path: value}}`: every value of the module. Get, partial Set, Subscribe. Before 26.12.31 its name was `State`, which the standard keeps for another use (a whole-device state for save and recall); `State` is still answered the same way for one release (Get, Set, Subscribe), and is no longer listed. |
| `X-ParameterList` | The tree of the module as a list, in the order of every control protocol of the Tap: each input first (`source`, `state`, `level_db`), then the named parameters, then bare numbered controls. Each entry: `path`, `label`, `kind`, `group` (`input`, `parameter` or `numbered control`), `readOnly`, `value` (null while the Tap does not know it), and the range, unit or options. It is given in pages: `offset` and `limit` in the request header, `totalCount` in the reply header. |
| `X-Blocks` | The blocks of the module (BLOCKS.md). |

A request that the device cannot serve gets its status: 404 for a resource it has not got (also a subscription to one),
400 for a bad `offset` or `limit`, 415 for an encoding it has not got, 429 when 64 devices follow the module already.
What the device keeps of others has a limit: 2048 devices heard (the oldest is forgotten), 64 followers a module, 64
messages in parts at a time, each given up after 30 seconds. It refuses what it cannot do with a NAK (negative acknowledge), takes a new MUID (MIDI Unique
Identifier) at every start and after a collision, and sends Invalidate MUID when the Tap stops. A partial Set of `State`
takes `{"parameters": {path: value}}` or JSON Pointer keys (`{"/parameters/faders~11~1level": -9.0}`); followers are told
in the pointer form.

**UMP (Universal MIDI Packet) transport**, off unless the Tap starts with `WBS_MIDI2_UMP=1`: a UMP port of the ALSA
(Advanced Linux Sound Architecture) sequencer (Linux 6.5, alsa-lib 1.2.10 or later), else the MIDI 1.0 port as before.
`midi2_ump.rs` sends System Exclusive as 64-bit packets and answers Endpoint Discovery, Stream Configuration and Function
Block Discovery (one block, group 1). `midi2_ump_port.rs` is the port; it also tells the sequencer the endpoint and the
function block (`snd_seq_set_ump_endpoint_info`, `snd_seq_set_ump_block_info`), so `snd_seq_get_ump_endpoint_info` of
another program gives them.

**Protocol.** The endpoint starts in the MIDI 1.0 Protocol and says that it can do both. A Stream Configuration Request
for the MIDI 2.0 Protocol is taken (and answered with the Stream Configuration Notification; a request for timestamps
is not taken); the sequencer client changes with it. `GET /api/midi2` shows it: `"packets": {"protocol": "MIDI 2.0",
"registered": true}` (`null` while the port is the MIDI 1.0 one).

**The control change with 32 bits.** While the endpoint is in the MIDI 2.0 Protocol and the MIDI layer is on with MAP
WBS CC, a MIDI 2.0 Control Change on the packet port moves the console as the same CC does on `WBS XTM MIDI`, with all
32 bits of its value: MIDI channel n of the bank is console channel BANK + n, the controllers are those of the map
above. Each change of the console goes out there as a MIDI 2.0 Control Change with 32 bits (also a change too small
for the 7 bits of MIDI 1.0); its echo is dropped. The analyzer shows the message on the port `WBS2 MIDI 2.0` with its
7 highest bits, and `(32 bits)` in what was done. The HUI map has no 32-bit form. In the MIDI 1.0 Protocol the packet
port carries System Exclusive only.

The messages are covered by unit tests, and were run once against JUCE `midi_ci` ([XTM issue 259](https://github.com/WardBeckSystems/XTM.WBSps.ca/issues/259)),
before `State` became `X-State`: [test/conformance](test/conformance) asks by the new names now and was not run again.
The UMP port had its first run on a live sequencer on 2026-12-31 (Linux 7.0, alsa-lib 1.2.11, no root and no kernel
module to load), against a second implementation written in C on alsa-lib alone: [test/ump](test/ump), 14 checks of 14.
**Not tested:** the MIDI 1.0 ALSA port against another program, another maker's MIDI 2.0 device or host, a USB MIDI 2.0
device, CoreMIDI (the port is for Linux only: on macOS and Windows there is no MIDI 2.0 port). The manufacturer
identifier is the development one, 7D: registering one with the MIDI Association is the owner's step; in the code it is
one constant, `MANUFACTURER_IDENTIFIER` in `rust/src/midi2_node.rs`, which the profile generator reads.

The MIDI 2.0 profile of this module is also a draft: [midi/README.md](midi/README.md) and [midi/profile.json](midi/profile.json).
`tools/midi2_profiles.py` of the WBSps.ca workspace generates the two files. Do not edit them by hand. The profile covers the
parameters of the `midi` plugin (`midi/…`).

## Install

A module has no installer of its own. The plugin is part of the Audio Tap. The faces are part of the XTM. On Linux, the ports use ALSA (Advanced Linux Sound Architecture).

1. Install the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) from its latest release:
   - Linux: unpack `ward-beck-audio-tap-linux.tar.gz`. Then run `bash install.sh`.
   - macOS 14.2 or later (developer preview): unzip `ward-beck-audio-tap-macos.zip`. Then run `bash install.sh`.
   - Windows (developer preview): unzip `ward-beck-audio-tap-dos.zip`. Then start `WARD-BECK-TAP.bat`.
2. Open https://xtm.wbsps.ca. Allow the browser to reach devices on your network, if it asks.

A release holds a change to this module only if it was built after that change.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

## Licence

Apache License 2.0: [LICENSE](LICENSE), [NOTICE](NOTICE).
