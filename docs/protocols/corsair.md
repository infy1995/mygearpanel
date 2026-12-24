# Corsair keyboard protocol ("Bragi")

> For: driver authors. Contains: the facts about the vendor protocol of the Corsair K100 RGB, with sources, and open questions.

The USB HID protocol of newer Corsair keyboards and mice, which other
projects call "Bragi". These notes cover the K100 RGB only. Our knowledge
comes from public projects and from what the keyboard tells Windows about
itself; **we have not recorded any traffic yet**, so no setter below is
confirmed and MyGearPanel sends none of them.

## Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |
| K100 RGB (Cherry MX switches) | cable | `0x1B1C` | `0x1B7D` | control: `MI_01`, `0xFF42:0x0001`; events: `MI_02`, `0xFF42:0x0002` |
| K100 RGB Optical (OPX switches), not tried | cable | `0x1B1C` | `0x1B7C`, `0x1BC5` | the same usage page, from [S2] and [S3] |

Sources: [S1] for `0x1B7D`, which names itself "CORSAIR K100 RGB Mechanical
Gaming Keyboard"; [S2], [S3] and [S4] list all three IDs.

All collections of `1B1C:1B7D` (device revision `0x0020`), from [S1]. The
lengths are in bytes as Windows counts them, with the report ID:

| Interface | Usage page : usage | Input | Output | Feature |
| --------- | ------------------ | ----- | ------ | ------- |
| `MI_00` | `0001:0006` keyboard | 16 | 2 | 0 |
| `MI_00` | `000C:0001` consumer control | 3 | 0 | 0 |
| `MI_00` | `0001:0002` mouse | 9 | 0 | 0 |
| `MI_01` | `FF42:0001` control | 1025 | 1025 | 0 |
| `MI_02` | `FF42:0002` events | 65 | 0 | 0 |

There is no HID LampArray collection, so Windows cannot control the lights
by itself (Dynamic Lighting).

The vendor app is iCUE; its process is `iCUE.exe` [S1].

## Report format

The control collection has unnumbered reports. Windows puts the report ID
`0x00` in front of every report. The offsets below include it.

Request, 1025 bytes, unused bytes zero:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | report ID `0x00` |
| `1` | 1 | `0x08`: the keyboard itself (a wireless receiver uses other values) |
| `2` | 1 | command |
| `3..` | | arguments of the command |

Reply, 1025 bytes:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | report ID `0x00` |
| `1` | 1 | not described by the sources |
| `2` | 1 | the command it answers |
| `3` | 1 | status: `0x00` success, everything else an error |
| `4..` | | data |

Status values other than success: `0x01` invalid value, `0x03` failed (for
example the handle is already open, or not open), `0x05` not supported
[S2], [S3]. Some K100 keyboards also answer `0x06` when a resource is not
available [S2].

Source: [S2], [S3], [S4]. The offsets in those projects do not count the
report ID. [S3] lists a report length of 65 bytes for `0x1B7D`; our keyboard
declares 1025 [S1], like [S2] and [S4] use.

## Commands

### Read a property (`0x02`)

- Request: `00 08 02 <property>`
- Response: `00 .. 02 <status> <value>`, the value little endian
- Source: [S2], [S3], [S4]

### Write a property (`0x01`)

- Request: `00 08 01 <property> 00 <value>`, the value little endian
- Response: `00 .. 01 <status>`
- Source: [S2], [S3], [S4]

| Property | Meaning | Values | Source |
| -------- | ------- | ------ | ------ |
| `0x01` | polling rate | `1` to `7`: 125, 250, 500, 1000, 2000, 4000, 8000 Hz | [S2], [S4] |
| `0x02` | brightness | `0` to `1000` | [S2], [S4] |
| `0x03` | who controls the keyboard | `1` the keyboard itself, `2` the computer | [S2], [S3], [S4], [S5] |
| `0x13` | firmware version (read only) | three parts: byte, byte, 16 bits little endian | [S2], [S4] |
| `0x41` | physical layout (read only) | not listed here | [S2], [S3] |
| `0x45` | shortcut lock | `0` off, `1` on | **single source** [S4] |
| `0x4A` | shortcuts the lock blocks | bits: `1` Windows key, `2` Alt+Tab, `4` Alt+F4, `8` Shift+Tab | **single source** [S4] |

Notes:

- After a change of the polling rate [S4] ends its session with the
  keyboard, which suggests that the keyboard disconnects and comes back.
- [S2] switches to computer control before it reads properties. Whether the
  reads also work without that is open.

### Lighting

Only possible while the computer controls the keyboard (property `0x03` is
`2`).

- Open: `00 08 0D <handle> 22 00`. `0x0022` is the lighting resource and the
  handle is a small number the program picks.
- First part: `00 08 06 <handle> <length> <data>`, the length of all data as
  32 bits little endian.
- Further parts: `00 08 07 <handle> <data>`.
- Close: `00 08 05 01 <handle>`.
- Data: `12 00`, then red, green and blue for each of the 193 lights (581
  bytes), so with 1025-byte reports one part is enough.
- Notes: wait for each reply; the keyboard drops parts sent back to back
  [S3]. There is an older resource, `0x0001`, with all red values first: some
  K100 keyboards refuse it [S2], others accept it but show nothing [S3].
- Source: [S2], [S3], [S4], and [S5] for another Corsair keyboard

### Keep alive (`0x12`)

- Request: `00 08 12`
- Notes: sent every 50 s [S2] or every 20 s [S4] while the computer controls
  the keyboard. What the keyboard does without it is open.
- Source: [S2], [S4]

### Keys the keyboard types itself

- Open handle `2` on resource `0x0002`, then write one byte per key: `1` the
  keyboard types the key itself, `0` it only sends an event.
- Source: **single source** [S4]

### Events

Reports of the events collection (65 bytes) while the computer controls the
keyboard. They contain **every key the user presses**: never log, store or
show them, and never put them in a capture file.

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | report ID `0x00` |
| `1` | 1 | not described by the sources |
| `2` | 1 | `0x02` keys, `0x05` control wheel, `0x01` notification |
| `3..` | | keys: one bit for each key that is down |
| `5..9` | 4 | wheel: signed steps, little endian; positive is clockwise |

Source: [S2], [S4]

## Open questions

Never send these to a device before our own recording explains them.

- Does the keyboard answer reads, and accept brightness and polling rate,
  while it controls itself? Does it keep them when unplugged?
- Which polling rates does `1B1C:1B7D` accept?
- What happens without the keep alive, and when the program that took
  control ends without giving it back?
- The shortcut lock (`0x45`, `0x4A`) and the keys resource have one source.
- [S4] also writes property `0x6D` with the brightness, and `0x09`, `0x0A`,
  `0x38` and `0x39` for a switch debounce time. Neither is needed so far.
- Onboard profiles (lighting layers, macros, wheel modes; 8 MB of storage
  according to [S6]): no source describes how they are stored.
- Property `0x96` is left out on purpose: [S2] says it is known only from the
  vendor app's log, which is not a source we use.

## Sources

Knowledge, not code: we cite where a fact comes from; we never copy code
from it.

- [S1] What the owner's keyboard declares to Windows: hardware IDs, product
  name and HID capabilities, read on 2026-12-24 without sending it anything.
- [S2] ckb-next, the daemon's Bragi files, and its issues
  [#1037](https://github.com/ckb-next/ckb-next/issues/1037) and
  [#1340](https://github.com/ckb-next/ckb-next/issues/1340):
  <https://github.com/ckb-next/ckb-next>. Not yet confirmed.
- [S3] OpenRGB, the Corsair Peripheral V2 controller:
  <https://gitlab.com/CalcProgrammer1/OpenRGB>. Not yet confirmed.
- [S4] OpenLinkHub, the K100 device:
  <https://github.com/jurkovic-nikola/OpenLinkHub>. Not yet confirmed.
- [S5] keel, protocol notes on the Corsair Galleon 100 SD:
  <https://github.com/twidtwid/keel>. Another keyboard, so it supports a fact
  but does not confirm it for the K100.
- [S6] Corsair, "K100 RGB Mechanical Gaming Keyboard" quick start guide,
  49-002054 AC.
