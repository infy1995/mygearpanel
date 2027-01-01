# Logitech PRO X Superlight 2: recorded traffic

> For: driver authors who need real bytes. Contains: requests and replies recorded from a PRO X Superlight 2.

Raw request and reply bytes recorded from the owner's PRO X Superlight 2.
Meaning and sources: [logitech.md](../logitech.md). Tests copy bytes from
here as arrays, with a `// capture:` comment naming the entry.

- Date: 2026-12-19.
- Tool: a throwaway script outside the repository that wrote short
  requests to the receiver's collection `FF00` usage `0x0001` (interface 2,
  Col01), long requests to usage `0x0002` (Col02), and read both. Entries
  marked "(hid send)" were made with `mygearpanel-cli hid send`, which writes
  and reads usage `0x0001` only.
- Connection: LIGHTSPEED receiver `046D:C54D`, receiver slot 1 (device
  index `0x01`).
- Firmware: mouse 32.5.29, receiver 7.2.11 (as given by the owner from
  G HUB; not read by us).
- Software running alongside: G HUB. Its requests and replies (other
  software IDs) arrived on the same collections and are left out.
- Requests sent: read only. Software ID `0xA` or `0xB` unless noted.

## Receiver

Receiver ping, 2.0 request to index `0xFF` (hid send,
request typed by hand with software ID 0):

```text
> 10 ff 00 10 00 00 00
< 10 ff 8f 00 10 01 00
```

Ping to slot 1 while the mouse was asleep (hid send):

```text
> 10 01 00 1a 00 00 5a
< 10 01 8f 00 1a 08 00
```

Long requests to usage `0x0002`, read from both collections (2026-12-20,
throwaway probe over `HidInterfaceTransport`, G HUB running): the receiver
answers on usage `0x0001`; slot 2 is empty.

```text
> 11 ff 00 1a 00 00 5a 00 00 00 00 00 00 00 00 00 00 00 00 00
< 10 ff 8f 00 1a 01 00
> 11 02 00 0a 22 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 10 02 8f 00 0a 08 00
```

Short pings to slots 3 and 6 (hid send, usage `0x0001`):

```text
> 10 03 00 1a 00 00 5a
< 10 03 8f 00 1a 08 00
> 10 06 00 1a 00 00 5a
< 10 06 8f 00 1a 08 00
```

## Root (0x0000)

Ping, short request:

```text
> 10 01 00 1a 00 00 5a
< 11 01 00 1a 04 02 5a 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Ping, long request:

```text
> 11 01 00 1b 00 00 5b 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 1b 04 02 5b 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x0001`:

```text
> 10 01 00 0a 00 01 00
< 11 01 00 0a 01 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x1004`:

```text
> 10 01 00 0a 10 04 00
< 11 01 00 0a 06 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x2202`, short and long request:

```text
> 10 01 00 0a 22 02 00
< 11 01 00 0a 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 00 0b 22 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 0b 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x8061`:

```text
> 10 01 00 0a 80 61 00
< 11 01 00 0a 0c 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x8100`:

```text
> 10 01 00 0a 81 00 00
< 11 01 00 0a 0d 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Feature set (0x0001, index 0x01)

getCount:

```text
> 10 01 01 0a 00 00 00
< 11 01 01 0a 20 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeatureId of index `0x09`:

```text
> 10 01 01 1a 09 00 00
< 11 01 01 1a 22 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Unified battery (0x1004, index 0x06)

getStatus (function 1):

```text
> 10 01 06 1a 00 00 00
< 11 01 06 1a 5b 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Extended adjustable DPI (0x2202, index 0x09)

Function 0 (sensor count):

```text
> 10 01 09 0a 00 00 00
< 11 01 09 0a 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 1 (capabilities), sensor 0:

```text
> 10 01 09 1a 00 00 00
< 11 01 09 1a 00 05 0f 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 2 (DPI list), sensor 0, axis X, pages 0 to 3:

```text
> 10 01 09 2a 00 00 00
< 11 01 09 2a 00 00 00 00 64 e0 01 00 c8 e0 02 01 f4 e0 05 03
> 10 01 09 2b 00 00 01
< 11 01 09 2b 00 00 01 e8 e0 0a 07 d0 e0 14 13 88 e0 32 27 10
> 10 01 09 2b 00 00 02
< 11 01 09 2b 00 00 02 e0 64 4e 20 e0 7d 7d 00 e0 c8 ab e0 00
> 10 01 09 2b 00 00 03
< 11 01 09 2b 00 00 03 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 2 (DPI list), sensor 0, axis Y, pages 0 to 3:

```text
> 10 01 09 2a 00 01 00
< 11 01 09 2a 00 01 00 00 64 e0 01 00 c8 e0 02 01 f4 e0 05 03
> 10 01 09 2b 00 01 01
< 11 01 09 2b 00 01 01 e8 e0 0a 07 d0 e0 14 13 88 e0 32 27 10
> 10 01 09 2b 00 01 02
< 11 01 09 2b 00 01 02 e0 64 4e 20 e0 7d 7d 00 e0 c8 ab e0 00
> 10 01 09 2b 00 01 03
< 11 01 09 2b 00 01 03 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 5 (get DPI), sensor 0:

```text
> 10 01 09 5a 00 00 00
< 11 01 09 5a 00 03 20 03 20 03 20 03 20 02 00 00 00 00 00 00
```

## Extended adjustable report rate (0x8061, index 0x0C)

Function 1 (rate list), parameter 0 and parameter 1:

```text
> 10 01 0c 1a 00 00 00
< 11 01 0c 1a 00 7f 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0c 1a 01 00 00
< 11 01 0c 1a 00 7f 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 2 (current rate), parameter 0 and parameter 1:

```text
> 10 01 0c 2a 00 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0c 2a 01 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Onboard profiles (0x8100, index 0x0D)

Function 2 (onboard mode):

```text
> 10 01 0d 2a 00 00 00
< 11 01 0d 2a 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Recorded 2026-12-30 with a USB recorder, receiver slot 1, in onboard mode. The requests
are those of G HUB (software ID E). Function 0 (description of the memory), function 4
(active profile) and function 11 (current DPI slot):

```text
> 10 01 0d 0e 00 00 00
< 11 01 0d 0e 01 07 01 05 01 05 10 00 ff 0a 04 00 00 00 00 00
> 10 01 0d 4e 00 00 00
< 11 01 0d 4e 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0d be 00 00 00
< 11 01 0d be 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 5 (read 16 bytes), the first and the last request for sector 1. G HUB asks for
the offsets 0, 16, ... 224 and 239, each answered after 9 ms:

```text
> 11 01 0d 5e 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0d 5e 03 03 00 00 20 03 20 03 02 b0 04 b0 04 02 40 06
> 11 01 0d 5e 00 01 00 ef 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0d 5e 00 00 03 00 00 00 00 00 1f 40 32 00 00 03 84 db
```

Sector 0 (directory), its first 20 bytes; the others are `ff` up to the checksum:

```text
00: 00 01 01 ff 00 02 00 ff 00 03 00 ff 00 04 00 ff
10: 00 05 00 ff
```

Sector 1, a profile as from the factory, joined from the replies (255 bytes):

```text
00: 03 03 00 00 20 03 20 03 02 b0 04 b0 04 02 40 06
10: 40 06 02 60 09 60 09 02 80 0c 80 0c 02 00 00 00
20: 00 ff 00 ff ff ff ff ff ff ff ff ff 3c 00 2c 01
30: 80 01 00 01 80 01 00 02 80 01 00 04 80 01 00 08
40: 80 01 00 10 ff ff ff ff ff ff ff ff ff ff ff ff
50: ff (up to cf)
d0: 03 00 00 00 00 00 1f 40 00 00 00 03 00 00 00 00
e0: 00 1f 40 00 00 00 03 00 00 00 00 00 1f 40 32 00
f0: 00 03 00 00 00 00 00 1f 40 32 00 00 03 84 db
```

Sector 2, the test profile: G HUB wrote it with a different value in every option it
offers, and read it back with function 5 before its next change. It has 2000 Hz over
the air (the rate over the cable stayed at 1000 Hz), DPI slot 2 as the default, slot 3 at
1600 x 1700 DPI with lift-off "medium", slot 4 at 2400 DPI with lift-off "high", slot 5
off, BHOP 600 ms, and other actions for the last three buttons:

```text
00: 04 03 01 00 20 03 20 03 02 b0 04 b0 04 02 40 06
10: a4 06 02 60 09 60 09 03 00 00 00 00 02 00 00 00
20: 00 ff 00 ff ff 3c ff ff ff ff ff ff 3c 00 2c 01
30: 80 01 00 01 80 01 00 02 90 0b 00 00 80 02 01 06
40: 80 03 00 e9 ff ff ff ff ff ff ff ff ff ff ff ff
50: ff (up to 6f)
70: 90 05 00 00 00 01 00 00 90 0b 00 00 90 03 00 00
80: 90 0a 00 00 ff ff ff ff ff ff ff ff ff ff ff ff
90: ff (up to 9f)
a0: 50 00 52 00 4f 00 46 00 49 00 4c 00 45 00 5f 00
b0: 4e 00 41 00 4d 00 45 00 5f 00 44 00 45 00 46 00
c0: 41 00 55 00 4c 00 54 00 00 00 00 00 00 00 00 00
d0: 03 00 00 00 00 00 1f 40 00 00 00 03 00 00 00 00
e0: 00 1f 40 00 00 00 03 00 00 00 00 00 1f 40 32 00
f0: 00 03 00 00 00 00 00 1f 40 32 00 00 03 94 4d
```

## Cable

Recorded 2026-12-19, later the same day. Connection: USB cable,
`046D:C09B`, device index `0xFF`; the receiver stayed plugged in. Same
throwaway script: short requests to the cable's `FF00` usage `0x0001`
(interface 2, Col01, 7-byte reports), every reply on usage `0x0002`
(Col02, 20-byte reports). G HUB running. Read only. Function bytes
`xa` / `xb` differ only in the software ID (A or B, alternating).

Ping:

```text
> 10 ff 00 1a 00 00 5a
< 11 ff 00 1a 04 02 5a 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x0001`, `0x1004`, `0x2202`, `0x8061`, `0x8100`:

```text
> 10 ff 00 0a 00 01 00
< 11 ff 00 0a 01 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 00 0a 10 04 00
< 11 ff 00 0a 06 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 00 0a 22 02 00
< 11 ff 00 0a 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 00 0a 80 61 00
< 11 ff 00 0a 0c 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 00 0a 81 00 00
< 11 ff 00 0a 0d 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Feature set getCount:

```text
> 10 ff 01 0a 00 00 00
< 11 ff 01 0a 20 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Unified battery getStatus (function 1):

```text
> 10 ff 06 1a 00 00 00
< 11 ff 06 1a 5b 08 01 01 00 00 00 00 00 00 00 00 00 00 00 00
```

0x2202 function 0, function 1 (sensor 0), function 5 (sensor 0):

```text
> 10 ff 09 0a 00 00 00
< 11 ff 09 0a 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 09 1a 00 00 00
< 11 ff 09 1a 00 05 0f 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 09 5a 00 00 00
< 11 ff 09 5a 00 03 20 03 20 03 20 03 20 02 00 00 00 00 00 00
```

0x2202 function 2 (DPI list), sensor 0, axis X, pages 0 to 3 (axis Y: the
same bytes with `00 01 0p`):

```text
> 10 ff 09 2a 00 00 00
< 11 ff 09 2a 00 00 00 00 64 e0 01 00 c8 e0 02 01 f4 e0 05 03
> 10 ff 09 2b 00 00 01
< 11 ff 09 2b 00 00 01 e8 e0 0a 07 d0 e0 14 13 88 e0 32 27 10
> 10 ff 09 2a 00 00 02
< 11 ff 09 2a 00 00 02 e0 64 4e 20 e0 7d 7d 00 e0 c8 ab e0 00
> 10 ff 09 2b 00 00 03
< 11 ff 09 2b 00 00 03 00 00 00 00 00 00 00 00 00 00 00 00 00
```

0x8061 function 1 (rate list), parameter 0 and parameter 1:

```text
> 10 ff 0c 1a 00 00 00
< 11 ff 0c 1a 00 0f 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 0c 1b 01 00 00
< 11 ff 0c 1b 00 0f 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

0x8061 function 2 (current rate), parameter 0 and parameter 1:

```text
> 10 ff 0c 2a 00 00 00
< 11 ff 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 ff 0c 2b 01 00 00
< 11 ff 0c 2b 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

0x8100 function 2 (onboard mode):

```text
> 10 ff 0d 2a 00 00 00
< 11 ff 0d 2a 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Receiver slot 1 ping while the mouse was on the cable:

```text
> 10 01 00 1b 00 00 5b
< 10 01 8f 00 1b 08 00
```

Battery event over the cable (software ID 0), unsolicited:

```text
< 11 ff 06 00 5c 08 01 01 00 00 00 00 00 00 00 00 00 00 00 00
```

## Connection notifications

Recorded 2026-12-19. A listener read the receiver's two `FF00`
collections (and the cable's while present) for 120 s and sent nothing,
while the owner switched the mouse off and on, then plugged the cable in
and unplugged it; an earlier run recorded one unplug. Times are seconds
from the start of each run. G HUB ran; its requests and replies (they
include the unit ID) are left out.

Mouse switched off (t = 26.5):

```text
< 10 01 41 11 62 a9 40
```

Mouse switched on (t = 34.0), then the mouse's events:

```text
< 10 01 41 11 a2 a9 40
< 11 01 04 00 01 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 04 00 01 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 09 00 00 03 20 03 20 02 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 00 01 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 06 00 5c 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Cable plugged in (t = 53.5): battery event (charging), then link down:

```text
< 11 01 06 00 5c 08 01 01 00 00 00 00 00 00 00 00 00 00 00 00
< 10 01 41 11 62 a9 40
```

Cable unplugged (t = 75.1), then the mouse's events:

```text
< 10 01 41 11 a2 a9 40
< 11 01 09 00 00 03 20 03 20 02 00 00 00 00 00 00 00 00 00 00
< 11 01 04 00 01 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 00 01 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 06 00 5c 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Cable unplugged, earlier run: the cable's handles closed with "device not
connected" at t = 32.408, then the receiver at t = 32.449:

```text
< 10 01 41 11 a2 a9 40
```

0x41 reports that each followed G HUB's receiver register traffic
(sub-ID `0x80` / `0x81` / `0x83` replies) with no off/on or cable change:

```text
< 10 01 41 11 62 a9 40
< 10 01 41 11 a2 a9 40
< 10 01 41 11 22 a9 40
```

Event of the feature at index `0x0E`, unsolicited (t = 85.0):

```text
< 11 01 0e 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeatureId of index `0x04` and `0x0E` (receiver, slot 1):

```text
> 10 01 01 1a 04 00 00
< 11 01 01 1a 1d 4b 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 0e 00 00
< 11 01 01 1a 81 10 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Set functions

Recorded 2026-12-20. Receiver slot 1, G HUB closed (only `lghub_updater`
ran). The requests were sent by `mygearpanel-cli set` (software ID A; the
request bytes are what MyGearPanel's encoder builds for these values); a
listener that sent nothing read both `FF00` collections and recorded the
replies and events. Every `mygearpanel-cli` run connects first (feature lookup,
onboard mode, sensor capabilities, DPI list, rate list) and these replies
are left out except the onboard mode.

Onboard mode on the first run after G HUB was closed: onboard (1), so
the connect switched the mouse to host mode; every later run read host (2):

```text
> 11 01 0d 2a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0d 2a 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 0d 1a 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0d 1a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

`set dpi 1600` (lift-off medium kept), reply, event, then `get dpi`:

```text
> 11 01 09 6a 00 06 40 06 40 02 00 00 00 00 00 00 00 00 00 00
< 11 01 09 6a 00 06 40 06 40 02 00 00 00 00 00 00 00 00 00 00
< 11 01 09 00 00 06 40 06 40 02 00 00 00 00 00 00 00 00 00 00
> 11 01 09 5a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 09 5a 00 06 40 03 20 06 40 03 20 02 00 00 00 00 00 00
```

`set dpi-xy 1600 800`, then `get dpi-xy`:

```text
> 11 01 09 6a 00 06 40 03 20 02 00 00 00 00 00 00 00 00 00 00
< 11 01 09 6a 00 06 40 03 20 02 00 00 00 00 00 00 00 00 00 00
< 11 01 09 00 00 06 40 03 20 02 00 00 00 00 00 00 00 00 00 00
< 11 01 09 5a 00 06 40 03 20 03 20 03 20 02 00 00 00 00 00 00
```

`set lift-off low`, then `get lift-off`:

```text
> 11 01 09 6a 00 06 40 03 20 01 00 00 00 00 00 00 00 00 00 00
< 11 01 09 6a 00 06 40 03 20 01 00 00 00 00 00 00 00 00 00 00
< 11 01 09 00 00 06 40 03 20 01 00 00 00 00 00 00 00 00 00 00
< 11 01 09 5a 00 06 40 03 20 03 20 03 20 01 00 00 00 00 00 00
```

`set polling-rate 2000` (index 4): event with index 4, then the reply;
`get polling-rate` (function 2, no parameter) still answered index 3:

```text
> 11 01 0c 3a 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 00 01 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 3a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 0c 2a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Restore: `set dpi 800`, `set lift-off medium`, `set polling-rate 1000`:

```text
< 11 01 09 6a 00 03 20 03 20 01 00 00 00 00 00 00 00 00 00 00
< 11 01 09 6a 00 03 20 03 20 02 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 00 01 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 3a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 09 5a 00 03 20 03 20 03 20 03 20 02 00 00 00 00 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Another program read the DPI meanwhile (software ID E), and the
receiver answered a register request of another program
(`10 ff 8f 83 b5 09 00`); both are not ours.

## Report rate getter after a set

Recorded 2026-12-20, receiver slot 1, G HUB closed. getRate (0x8061
function 2) with parameter 0 and parameter 1 (raw requests from a
throwaway probe), around `mygearpanel-cli set polling-rate 2000` and
`mygearpanel-cli set polling-rate 1000`.

Before:

```text
> 11 01 0c 2a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 0c 2b 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 2b 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

After `set polling-rate 2000`:

```text
> 11 01 0c 2a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 0c 2b 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 2b 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

After `set polling-rate 1000`: both answered `03` again (same bytes as
"Before"), and `mygearpanel-cli get polling-rate` printed `1000 Hz`.

## Device name and pairing information

Recorded 2026-12-20, receiver slot 1, G HUB closed, read only (throwaway
probe over `HidInterfaceTransport`). Bytes of the pairing reply that
MyGearPanel does not use (they identify the unit) were masked by the probe
before printing and are shown as `xx`.

getFeature `0x0005`:

```text
> 11 01 00 0a 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 0a 03 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getCount:

```text
> 11 01 03 0a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 03 0a 07 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getDeviceName offset 0 (`PRO X 2`), then offset 7, past the end:

```text
> 11 01 03 1a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 03 1a 50 52 4f 20 58 20 32 00 00 00 00 00 00 00 00 00
> 11 01 03 1a 07 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 ff 03 1a 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Pairing information of slot 1 (short request on usage `0x0001`, long
reply):

```text
> 10 ff 83 b5 20 00 00
< 11 ff 83 b5 20 xx xx 40 a9 xx xx 02 xx xx xx xx xx xx xx xx
```

Pairing information of slot 2 (nothing paired):

```text
> 10 ff 83 b5 21 00 00
< 10 ff 8f 83 b5 09 00
```

## Feature set, all entries

Recorded 2026-12-19, receiver, slot 1, G HUB running. getFeatureId
(feature set, index `0x01`, function 1) for every index from `0x00` to
`0x20`; software ID alternating A / B.

```text
> 10 01 01 1a 00 00 00
< 11 01 01 1a 00 00 00 02 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 01 00 00
< 11 01 01 1b 00 01 00 02 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 02 00 00
< 11 01 01 1a 00 03 00 07 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 03 00 00
< 11 01 01 1b 00 05 00 05 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 04 00 00
< 11 01 01 1a 1d 4b 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 05 00 00
< 11 01 01 1b 00 20 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 06 00 00
< 11 01 01 1a 10 04 00 05 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 07 00 00
< 11 01 01 1b 22 50 00 01 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 08 00 00
< 11 01 01 1a 22 51 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 09 00 00
< 11 01 01 1b 22 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 0a 00 00
< 11 01 01 1a 80 90 00 03 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 0b 00 00
< 11 01 01 1b 80 e0 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 0c 00 00
< 11 01 01 1a 80 61 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 0d 00 00
< 11 01 01 1b 81 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 0e 00 00
< 11 01 01 1a 81 10 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 0f 00 00
< 11 01 01 1b 15 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 10 00 00
< 11 01 01 1a 18 01 70 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 11 00 00
< 11 01 01 1b 18 02 70 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 12 00 00
< 11 01 01 1a 18 03 70 01 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 13 00 00
< 11 01 01 1b 18 06 70 08 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 14 00 00
< 11 01 01 1a 18 17 70 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 15 00 00
< 11 01 01 1b 18 05 60 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 16 00 00
< 11 01 01 1a 18 30 70 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 17 00 00
< 11 01 01 1b 18 75 70 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 18 00 00
< 11 01 01 1a 18 61 70 01 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 19 00 00
< 11 01 01 1b 18 90 68 09 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 1a 00 00
< 11 01 01 1a 18 a1 70 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 1b 00 00
< 11 01 01 1b 1e 00 40 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 1c 00 00
< 11 01 01 1a 1e 02 60 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 1d 00 00
< 11 01 01 1b 1e 22 70 01 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 1e 00 00
< 11 01 01 1a 16 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1b 1f 00 00
< 11 01 01 1b 1e b0 70 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 01 1a 20 00 00
< 11 01 01 1a 18 b1 70 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Sleep and wake, G HUB closed

Recorded 2026-12-20, receiver, slot 1. `lghub.exe`, `lghub_agent.exe`
and MyGearPanel were not running; `lghub_updater` and
`logi_lamparray_service` were. A listener read the receiver's two `FF00`
collections for about 10 minutes and sent nothing; the mouse was not
touched until it slept, then the owner moved it once. Times are seconds
from the start of the listener. Unit-ID bytes are shown as `<uid>`; the
pairing-register replies (`83 b5`, they carry the unit ID) are left out.
Replies with software IDs 9, C, D, E belong to another program (see
"Poller"); its requests are not visible to us.

Notification flags (register `0x00`), read before the listener started:

```text
> 10 ff 81 00 00 00 00
< 10 ff 81 00 00 01 00
```

Poller while the mouse was awake (t = 19, every 60 s):

```text
< 10 ff 81 00 00 01 00
< 10 01 41 11 22 a9 40
< 10 ff 80 02 00 00 00
< 11 01 00 19 04 02 5a 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 0d 03 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 03 0e 07 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 03 1c 50 52 4f 20 58 20 32 00 00 00 00 00 00 00 00 00
< 11 01 03 29 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 0d 06 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 06 1e 5c 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 0c 02 00 07 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 02 09 02 <uid> 00 0c 40 a9 c0 9b 00 00 00 01 00
< 11 01 09 5d 00 03 20 03 20 03 20 03 20 02 00 00 00 00 00 00
```

Mouse fell asleep (t = 308.169), nothing else around it:

```text
< 10 01 41 11 62 a9 40
```

Poller while the mouse was asleep (t = 319, then every 7 to 13 s):

```text
< 10 ff 81 00 00 01 00
< 10 01 41 11 62 a9 40
< 10 ff 80 02 00 00 00
< 10 01 8f 00 1e 08 00
```

Mouse moved by the owner, wake (t = 545.213 to 546.195):

```text
< 10 01 41 11 a2 a9 40
< 11 01 04 00 01 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 04 00 01 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 09 00 00 03 20 03 20 02 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 00 01 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 0f 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 06 00 5c 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Poller's next 0x41 after the wake (t = 552.130 and 559.130):

```text
< 10 01 41 11 22 a9 40
< 10 01 41 11 a2 a9 40
```

Our reads about 45 s after the wake (onboard mode, rate, DPI):

```text
> 10 01 0d 2a 00 00 00
> 10 01 0c 2b 00 00 00
< 11 01 0d 2a 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0c 2b 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 09 5a 00 00 00
< 11 01 09 5a 00 03 20 03 20 03 20 03 20 02 00 00 00 00 00 00
```

## Mode status (0x8090, index 0x0A)

Recorded 2026-12-29 and 2026-12-30 with a USB recorder, receiver slot 1. The requests
are those of G HUB (software ID E) while the owner's settings were changed in it.

Function 2 (configuration), sent when onboard mode was switched on:

```text
< 11 01 0a 2e 00 0c 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 1 (set), the reply is all zeros. LIGHTFORCE hybrid with surface "on", "off"
and "automatic", then automatic with LIGHTFORCE optical:

```text
> 11 01 0a 1e 00 03 00 07 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 1e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 0a 1e 00 05 00 07 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 1e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 0a 1e 00 01 00 07 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 1e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 0a 1e 00 00 00 07 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 1e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 0 (get), read after the changes, in the same order:

```text
> 10 01 0a 0e 00 00 00
< 11 01 0a 0e 00 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 0e 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 0e 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 0e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Time from a set to its reply: 0.9 to 1.4 s for the first request after a pause, 12 ms
for one right after another. A get after a set was answered in 7 to 9 ms.

G HUB was closed with surface "off", LIGHTFORCE optical and BHOP 1000 ms set. In
onboard mode, and again after the mouse was switched off for 14 s, our get read both
modes unchanged:

```text
> 11 01 0a 0a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 0a 0a 00 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

On its next start G HUB switched to host mode and sent DPI, rate and BHOP (`64`), but no
set of 0x8090.

## BHOP (0x80E0, index 0x0B)

Recorded like "Mode status" above. Function 2 (set): 100, 600 and 1000 ms, then off:

```text
> 10 01 0b 2e 0a 00 00
< 11 01 0b 2e 0a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0b 2e 3c 00 00
< 11 01 0b 2e 3c 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0b 2e 64 00 00
< 11 01 0b 2e 64 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0b 2e 00 00 00
< 11 01 0b 2e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Time from a set to its reply: 0.7 to 1.7 s. While G HUB was closed (onboard mode) every
single scroll step counted again, though 1000 ms had been set before.

## Lift-off distance high

Recorded like "Mode status" above: setDpi of G HUB for the lift-off distance "high", its
reply and the event of the mouse:

```text
> 11 01 09 6e 00 03 20 03 20 03 00 00 00 00 00 00 00 00 00 00
< 11 01 09 6e 00 03 20 03 20 03 00 00 00 00 00 00 00 00 00 00
< 11 01 09 00 00 03 20 03 20 03 00 00 00 00 00 00 00 00 00 00
```

Three sets, each after a pause, were answered after 1.6, 0.7 and 1.8 s.

## Firmware versions

Recorded 2026-12-30 with a USB recorder, receiver slot 1, while G HUB started; the
requests are its own (software ID A). G HUB shows 32.5.29 for the mouse and 7.2.11 for
the receiver.

Device information (0x0003, index `0x02`), function 1, entities 0 and 1. The later bytes
of both replies are left out (`...`), because they are not decoded:

```text
> 10 01 02 1a 00 00 00
< 11 01 02 1a 01 42 4c 31 71 00 00 12 ...
> 10 01 02 1a 01 00 00
< 11 01 02 1a 00 4d 50 4d 32 05 00 29 ...
```

Entity 2 and up were refused with the HID++ 2.0 error "invalid argument".

Receiver register `0xF1`, sub-registers 1 and 2:

```text
> 10 ff 81 f1 01 00 00
< 10 ff 81 f1 01 07 02
> 10 ff 81 f1 02 00 00
< 10 ff 81 f1 02 00 11
```
