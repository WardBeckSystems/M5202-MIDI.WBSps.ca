# MIDI 2.0 profile: MIDI.WBSps.ca

Draft, under the development manufacturer identifier 7D. Written by `tools/midi2_profiles.py`; do not edit by hand.

## Profile messages (universal System Exclusive sub-ID 2)

| Sub-ID | Message |
|---|---|
| `20` | Profile Inquiry |
| `21` | Reply to Profile Inquiry |
| `22` | Set Profile On |
| `23` | Set Profile Off |
| `24` | Profile Enabled Report |
| `25` | Profile Disabled Report |

## console1 (bucket CONTROL, 19)

Profile `7D 00 00 13 01`. Resources: ResourceList, DeviceInfo, State.

| Parameter | Kind |
|---|---|
| `console1/fader/in` | text |
| `console1/fader/out` | text |
| `console1/strip/in` | text |
| `console1/strip/out` | text |

## midi (bucket CONTROL, 19)

Profile `7D 00 00 13 01`. Resources: ResourceList, DeviceInfo, State, X-Blocks.

Blocks and connections: [BLOCKS.md](../BLOCKS.md).

| Parameter | Kind |
|---|---|
| `midi/analyzer/clear` | action |
| `midi/analyzer/pause` | bool |
| `midi/bank` | number |
| `midi/buckets/receive` | bool |
| `midi/buckets/send` | bool |
| `midi/in` | text |
| `midi/map` | enum |
| `midi/on` | bool |
| `midi/out` | text |
