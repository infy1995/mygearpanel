# Corsair keyboard protocol ("Bragi")

> For: driver authors. Contains: the facts about the vendor protocol of the Corsair K100 RGB, with sources, and open questions.

The USB HID protocol of newer Corsair keyboards and mice, which other
projects call "Bragi". These notes cover the K100 RGB only. Our knowledge
comes from public projects, from what the keyboard tells Windows about itself,
from one [recording](captures/corsair-k100-rgb.md) of the vendor app at work
[C] and from three tests of our own requests on the keyboard [T] [T2] [T3].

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
| `1` | 1 | always `0x00` in our recording [C] |
| `2` | 1 | the command it answers |
| `3` | 1 | status: `0x00` success, everything else an error |
| `4..` | | data |

The bytes after an error status are left over from an earlier reply [C]: never
read them. Status values other than success: `0x01` invalid value, `0x03` failed (for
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
| `0x01` | polling rate | `1` to `7`: 125, 250, 500, 1000, 2000, 4000, 8000 Hz | [S2], [S4], [C] |
| `0x02` | brightness | `0` to `1000` | [S2], [S4], [C] |
| `0x03` | who controls the keyboard | `1` the keyboard itself, `2` the computer | [S2], [S3], [S4], [S5], [C] |
| `0x13` | firmware version (read only) | three parts: byte, byte, 16 bits little endian | [S2], [S4], [C] |
| `0x41` | physical layout (read only) | `1` on a keyboard with the US layout [C] | [S2], [S3], [C] |
| `0x45` | shortcut lock | `0` off, `1` on | [S4], [C] |
| `0x4A` | shortcuts the lock blocks | bits: `1` Windows key, `2` Alt+Tab, `4` Alt+F4, `8` Shift+Tab | [S4], [C] |

Notes:

- After a change of the polling rate the keyboard leaves the USB bus and comes
  back within a few seconds [C].
- Reading `0x03` and `0x13` also works while the keyboard controls itself [C],
  and so does reading `0x01` and `0x02` [T].
- While the keyboard controls itself it refuses to change `0x01` and `0x02`
  with status `0x03`. Set `0x03` to `2`, make the change, then set it back to
  `1` [T].
- The keyboard keeps the brightness and the polling rate when the control goes
  back to it and when it is unplugged [T].
- After a change of the polling rate it comes back controlling itself, in
  about a second [T].
- The vendor app writes every brightness to `0x6D` as well [C], [S4]. What that
  property does alone is open.
- While the computer is in control, the lock button only sends an event. The
  program then writes `0x45` itself [C].
- The vendor app gives control back with `0x03` = `1` and nothing else [C].
- While the computer is in control the keyboard still types all normal keys
  itself, also after the program that took the control has ended [T2].
- Unplugged while the computer is in control, it comes back controlling itself
  and with its own lights [T2].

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
- The vendor app opens the resource once with handle `1`, writes a frame every
  40 ms while an effect runs, and nothing while the colours stay the same. The
  colours stayed for more than 40 s without a new frame [C].
- Source: [S2], [S3], [S4], [C], and [S5] for another Corsair keyboard

Which light is where [C], found by lighting them one at a time in the vendor
app (US layout):

| Light | Where |
| ----- | ----- |
| `4..=101` | keys, by their HID usage of the keyboard page (`4` is A, `41` Esc) |
| `102` | mute |
| `105..=111` | left Ctrl, left Shift, left Alt, left Windows, right Ctrl, right Shift, right Alt |
| `114` | shortcut lock button, right of the wheel |
| `122` | Fn |
| `123..=126` | stop, previous, play, next |
| `128` | profile button, left of the wheel |
| `131..=136` | G1 to G6 |
| `137` | middle of the wheel |
| `138..=159` | top edge, left to right |
| `160..=170` | left edge, top to bottom |
| `171..=181` | right edge, top to bottom |
| `182..=189` | ring of the wheel, 8 lights; order open |
| `190..=192` | logo, left to right |

The vendor app leaves `0..=3`, `50`, `100`, `103`, `104`, `112`, `113`,
`115..=121`, `127`, `129` and `130` dark; the light of Menu is `101`.

A second layer lies on top of these colours: resource `0x002E`, opened with
handle `0`. Data: `2B 00`, then 14 records of 5 bytes: light, red, green, blue,
and `FF` to show the record or `00` to let the colour below through. Lights
`0..=2` of this layer are the indicators next to the logo (`1` mute, `2`
shortcut lock). **single source** [C]

### Keep alive (`0x12`)

- Request: `00 08 12`
- Notes: sent every 50 s [S2], every 20 s [S4], or 68 s apart by the vendor
  app [C] while the computer controls the keyboard.
- Without any request the keyboard takes the control back by itself after
  about a minute and shows its own lights again [T2]. So it also recovers when
  the program that took the control ends without giving it back.
- Sent every 50 s it holds the control on its own: after 150 s with no other
  request the computer was still in control [T3]. Longer times are not tested.
- Source: [S2], [S4], [C], [T2], [T3]

### Keys the keyboard types itself

- Open handle `2` on resource `0x0002`, write 138 bytes, close the handle. One
  byte per key, with the same numbers as the lights: `1` the keyboard types the
  key itself, `0` it only sends an event.
- The vendor app writes `0` for each remapped key and sends the new key from
  the computer.
- Source: [S4], [C]

### Events

Reports of the events collection (65 bytes) while the computer controls the
keyboard. They contain **every key the user presses**: never log, store or
show them, and never put them in a capture file.

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | report ID `0x00` |
| `1` | 1 | always `0x00` in our recording [C] |
| `2` | 1 | `0x02` keys, `0x05` control wheel, `0x01` notification |
| `3..` | | keys: one bit for each key that is down, with the same numbers as the lights |
| `3` | 1 | wheel: `0x60` |
| `5..9` | 4 | wheel: signed steps, little endian; positive is clockwise [S2], [S4] |

Fn (`122`) is among the keys too, although it works only inside the keyboard [T4].

The volume roller sends keys `103` (up) and `104` (down), pressing the wheel
sends key `137`. The wheel and the roller of the recorded keyboard are worn:
one step gives a burst of reports in both directions within milliseconds, so
this recording cannot confirm the direction of the wheel. Windows gets volume up and
volume down from the roller, also in bursts (our trial, 2027-01-02). In [T2] one movement
gave 26 reports within 0.2 s, 15 forwards and 11 backwards.

Source: [S2], [S4], [C], [T4]

## Open questions

Never send these to a device before our own recording explains them.

- The vendor app also writes `0x09`, `0x0A`, `0x38` and `0x39` when it takes
  over [C]; [S4] uses them for a switch debounce time. Not needed so far.
- Onboard profiles (lighting layers, macros, wheel modes; 8 MB of storage
  according to [S6]): the vendor app reads files with the commands `0x08` and
  `0x09` at its start [C]. Their format is not decoded.
- Property `0x96` is left out on purpose: [S2] says it is known only from the
  vendor app's log, which is not a source we use.

## Sources

Knowledge, not code: we cite where a fact comes from; we never copy code
from it.

- [S1] What the owner's keyboard declares to Windows: hardware IDs, product
  name and HID capabilities, read on 2026-12-24 without sending it anything.
- [C] Our recording of 2026-12-25:
  [captures/corsair-k100-rgb.md](captures/corsair-k100-rgb.md).
- [T] Our test of 2026-12-25 on the owner's keyboard with the vendor app
  closed: brightness 50 % and 92 %, polling rate 1000 and 8000 Hz.
- [T2] Our second test of 2026-12-25 on the same keyboard, vendor app closed:
  one color on all lights, 150 s without a request, a program that ends
  without giving the control back, and unplugging in that state. The owner
  watched the lights and typed.
- [T3] Our third test of 2026-12-25 on the same keyboard, vendor app closed:
  the control taken, a keep alive after 50 and 100 s, the controller read after
  150 s, the control given back.
- [T4] Our trial of 2027-01-02 on the same keyboard, seen through an effect: with "Key glow",
  which lights the keys that the events name, Fn lit up when it was pressed.
- [S2] ckb-next, the daemon's Bragi files, and its issues
  [#1037](https://github.com/ckb-next/ckb-next/issues/1037) and
  [#1340](https://github.com/ckb-next/ckb-next/issues/1340):
  <https://github.com/ckb-next/ckb-next>. Confirmed by [C] where a row or note above names both.
- [S3] OpenRGB, the Corsair Peripheral V2 controller:
  <https://gitlab.com/CalcProgrammer1/OpenRGB>. Confirmed by [C] where a row or note above names both.
- [S4] OpenLinkHub, the K100 device:
  <https://github.com/jurkovic-nikola/OpenLinkHub>. Confirmed by [C] where a row or note above names both.
- [S5] keel, protocol notes on the Corsair Galleon 100 SD:
  <https://github.com/twidtwid/keel>. Another keyboard, so it supports a fact
  but does not confirm it for the K100.
- [S6] Corsair, "K100 RGB Mechanical Gaming Keyboard" quick start guide,
  49-002054 AC.
