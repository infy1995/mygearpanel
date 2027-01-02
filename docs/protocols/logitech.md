# Logitech HID++ 2.0

> For: anyone working on the Logitech driver. Contains: IDs, report format, every command, decisions, open questions and sources.

"HID++ 2.0" names the protocol generation (feature based), not an exact
version: devices of this generation report protocol version 2.0 or higher
through the root ping, and the Superlight 2 reports 4.2 [S12][S9].

Logitech's own protocol on top of HID, used by its mice, keyboards and
receivers to read and change settings. Version 2.0 ("feature based") is what
current gaming mice speak; version 1.0 ("register based") is still spoken by
the receivers themselves. MyGearPanel uses it for the PRO X Superlight 2
(receiver and cable).

Knowledge level: report format, error replies, root, feature set and the
read functions below are confirmed with our own capture
([capture](captures/logitech-pro-x-superlight-2.md)).
The set functions are taken from two other projects; setDpi (with the
lift-off distance), setOnboardMode and setRate (on the receiver) are
confirmed by our own capture (see each function below).

## Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |
| LIGHTSPEED receiver (Superlight 2) | USB | `0x046D` | `0xC54D` | interface 2: `0xFF00` usage `0x0001` (short reports), `0xFF00` usage `0x0002` (long reports) [S6][S9] |
| PRO X Superlight 2 | USB cable | `0x046D` | `0xC09B` | interface 2: `0xFF00` usage `0x0001` (7-byte reports), usage `0x0002` (20-byte reports); device index `0xFF` [S4][S9] |
| PRO X Superlight 2 | behind the receiver | wireless PID `0x40A9` | | device index 1 on the receiver [S5][S9] |

On Windows the two `FF00` collections are two separate HID device paths.
Our capture [S9]: a short request may be written to usage `0x0001`, but
**every HID++ 2.0 reply from the mouse arrives as a long report on usage
`0x0002`**, also for short requests. The receiver's own HID++ 1.0 errors
(for example "unknown device") arrive as short reports on usage `0x0001`.
A driver therefore opens both collections, or sends long requests on
usage `0x0002` and reads both. MyGearPanel does the latter: a long ping to the
receiver itself (index `0xFF`) and a long request to an empty slot were
answered with short 1.0 errors on usage `0x0001`
([capture](captures/logitech-pro-x-superlight-2.md), "Receiver") [S9].

The wireless PID is not a USB product ID: the receiver reports it in its
connection notification and in its pairing information (see below), and
the mouse returns it in its model ID (`40A9C09B0000`: wireless PID
followed by USB PID) [S5]. MyGearPanel reads it from the pairing
information.

## Report format

Two report IDs carry HID++ [S12][S1][S7]:

| Report | Report ID | Total length | Parameter bytes |
| ------ | --------- | ------------ | --------------- |
| short  | `0x10`    | 7 bytes      | 3               |
| long   | `0x11`    | 20 bytes     | 16              |

HID++ 2.0 request and reply, both report types [S12][S1][S2][S3]:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| 0 | 1 | report ID, `0x10` or `0x11` |
| 1 | 1 | device index (see below) |
| 2 | 1 | feature index: the device's runtime number for a feature, looked up through the root feature |
| 3 | 1 | high nibble: function number (0..15); low nibble: software ID |
| 4 | 3 or 16 | parameters, unused bytes are zero |

Logitech's own page [S12] names the same fields in the same order, but its
table does not show how byte 3 is split between function and software ID
(its bit labels for byte 3 do not match a single byte). The split into two
nibbles comes from [S1][S2][S3][S7] and our capture: requests with
`0x1A` / `0x1B` were answered as function 1 with software ID A / B [S9].

- **Device index**: `0xFF` is the receiver itself, or a device on a cable
  or Bluetooth. `0x01` and up address a device paired with a receiver, by
  its slot [S1][S3]. Logitech's page reserves `0xFF` for receivers and
  devices on a cable [S12]. The Superlight 2 receiver has two slots [S10]; the
  owner's mouse is in slot 1 [S9].
- **Software ID**: picked by the host, 1..15. The reply echoes bytes 1..3 of
  the request, so the host matches a reply by bytes 1..3, whatever its
  report ID.
  A report with software ID 0 is an event sent by the device on its own, not
  a reply [S1]. Logitech's page gives the same purpose for the software
  ID: several programs share one device and each one recognises its own
  replies [S12]. MyGearPanel uses A, B and 1..7 in turn, a new one for every
  request. Other programs were seen with 8, 9, A, C, D, E and F on the owner's
  mouse; G HUB picks its ID anew at each start (E, then A), so another program may use
  one of ours [S9]. A reply does not say which request it answers, so with one fixed ID
  the late reply to a request that timed out was taken for the reply to the
  same request sent again, and every later reply was one off.
- **Multi-byte numbers are big-endian** (DPI, feature IDs, bit fields)
  [S2][S3].
- **Every program sees every reply.** On Windows several programs may hold
  the receiver open (G HUB, MyGearPanel); each one reads every report the
  receiver sends, including replies to the others' requests. A report is
  the answer to our request only when it matches one of these rules
  (indexes are byte offsets in the report):
  - **reply**: `[1..3]` equal our request's `[1..3]`;
  - **HID++ 2.0 error**: `[1]` = our device index, `[2]` = `0xFF`, and
    `[3..4]` equal our request's `[2..3]` (feature index, function /
    software ID);
  - **HID++ 1.0 error**: `[1]` = our device index, `[2]` = `0x8F`, and
    `[3..4]` equal our request's `[2..3]`.

  Everything else (other programs' replies, events) is skipped, never
  treated as an answer. The error layouts are under "Errors" below.
  Observed: `10 01 8f 00 1d 08 00`, a reply to someone else's
  request with software ID `0xD`, arrived while we waited for ours, and G
  HUB's replies (software IDs 9, C, D, E) were mixed with ours during the
  whole capture [S9].
- **Feature indexes differ between firmware versions** of the same model
  (`0x8061` is at `0x0B` in [S5] and at `0x0C` on the owner's mouse [S9]):
  a driver looks every index up with getFeature after each connect.

### Errors

HID++ 2.0 error reply (feature index `0xFF`) [S1][S2][S7]:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| 0 | 1 | report ID (the device may answer a short request with a long error) |
| 1 | 1 | device index |
| 2 | 1 | `0xFF` |
| 3 | 1 | feature index of the failed request |
| 4 | 1 | function / software ID byte of the failed request |
| 5 | 1 | error code |

| Code | Meaning |
| ---- | ------- |
| `0x01` | unknown |
| `0x02` | invalid argument |
| `0x03` | out of range |
| `0x04` | hardware error |
| `0x05` | Logitech internal / not allowed |
| `0x06` | invalid feature index |
| `0x07` | invalid function |
| `0x08` | busy |
| `0x09` | unsupported |

Example from another project's log, a Superlight 2 refusing LOD value 0:
`11 01 ff 09 6b 02 ...` (feature index 9, function 6 with software ID B,
invalid argument) [S8].

HID++ 1.0 error reply (sub-ID `0x8F`), sent by the receiver [S1][S7]:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| 2 | 1 | `0x8F` |
| 3 | 1 | byte 2 of the failed request (sub-ID, or feature index) |
| 4 | 1 | byte 3 of the failed request (address, or function / software ID) |
| 5 | 1 | error code |

Codes we have met: `0x01` invalid sub-ID, when a 2.0 request
(`10 ff 00 10 00 00 00`) went to the receiver itself, which only speaks
1.0 (see [capture](captures/logitech-pro-x-superlight-2.md)); `0x08`
unknown device (the slot is empty, or
the paired mouse is asleep or switched off) [S7][S9]. The full list is in
[S1] and [S7]; a driver treats every 1.0 error as "device not reachable" or
"not supported", never as success.

## Commands

The function number below is the high nibble of byte 3. In the request
examples the software ID is `x` (any of 1..15), the feature index `ii`
(looked up first) and the device index `dd`.

### Root (0x0000), always at feature index 0

- **getFeature** (function 0)
  - Request: `10 dd 00 0x HH LL 00`, `HHLL` = feature ID.
  - Reply params: `[0]` feature index (0 = the device does not have the
    feature), `[1]` type flags (bit 7 obsolete, bit 6 hidden, bit 5
    internal), `[2]` feature version (starts at 0).
  - Source: [S12][S2][S3][S7]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md). Logitech's page
    [S12] defines only bits 7 (obsolete) and 6 (hidden); bit 5 "internal"
    comes from Solaar [S2].
- **getProtocolVersion / ping** (function 1)
  - Request: `10 dd 00 1x 00 00 PP`, `PP` = any byte, echoed back.
  - Reply params: `[0]` protocol major, `[1]` minor, `[2]` echo of `PP`.
    Major 4 = HID++ 2.0, major 2 = HID++ 2.0 on older devices [S12]. The
    owner's mouse answers 4.2 [S9].
  - A HID++ 1.0 device or an empty slot answers with a 1.0 error instead
    (byte 2 = `0x8F`; Logitech's page lists `0x8F` in the major-version
    table as "HID++ 1.0") [S12][S7].
  - Source: [S12][S2][S3][S7]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md).
- Root event 0 ("no operation", no data) may be sent by the device to stay
  awake; the host ignores it [S12].

### Feature set (0x0001)

- **getCount** (function 0): reply `[0]` = number of features, the root
  not counted (32 on the owner's mouse). Source: [S2][S3]. Confirmed:
  [capture](captures/logitech-pro-x-superlight-2.md).
- **getFeatureId** (function 1): request param `[0]` = feature index;
  reply `[0..1]` feature ID, `[2]` type flags, `[3]` version.
  Source: [S2][S3]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md).

### Unified battery (0x1004)

- **getStatus** (function 1)
  - Request: `10 dd ii 1x 00 00 00`.
  - Reply params: `[0]` charge in percent (0 when the device only reports
    levels), `[1]` level bits (bit 0 critical, 1 low, 2 good, 3 full),
    `[2]` charging status (0 discharging, 1 charging, 2 charging slowly,
    3 full, 4 error), `[3]` external power present.
    A charge of 0 without the critical bit counts as unknown.
  - Source: [S2][S7]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md) (`5b 08 00 00`: 91 %,
    full, discharging, on the receiver; `5b 08 01 01` over the cable:
    charging, external power).
- Function 0 returns the battery capabilities; MyGearPanel does not call it.
- **Battery event** (function 0, software ID 0): the device sends the
  status layout above on its own when it changes [S7][S9]. MyGearPanel follows
  the battery with it, so it never asks on a timer.

### Extended adjustable DPI (0x2202)

Every function except getSensorCount (function 0) takes the sensor index
(0 for this mouse) as its first parameter, and its reply starts with that
sensor index [S2][S4]. getSensorCount takes no parameter, and its reply
`[0]` is the count.

- **getSensorCount** (function 0): reply `[0]` = number of sensors.
  **Single source** [S4] (Solaar does not call it); both sources name
  function 6 as the only setter of this feature. Confirmed:
  [capture](captures/logitech-pro-x-superlight-2.md) (1).
- **getSensorCapabilities** (function 1): request `[0]` sensor; reply
  `[2]` flags: bit 0 = Y can be set apart from X, bit 1 = lift-off
  distance can be set [S2][S4]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md) (`00 05 0f`;
  byte `[1]` and flag bits 2 and 3 are not understood, see "Open
  questions").
- **getDpiList** (function 2): request `[0]` sensor, `[1]` axis (0 = X,
  1 = Y), `[2]` page (0, 1, ...). Reply `[0..2]` echo, then from `[3]` 13
  bytes of a list of big-endian 16-bit values. The pages are one byte
  stream: a value can be split between two pages, so the pages are joined
  before decoding.
  - a plain value is one DPI the sensor takes;
  - a value whose top three bits are `111` is a step: the low 13 bits are
    the step size, and the next value is the last DPI of the range; the
    range starts one step above the value before the step marker;
  - `0x0000` ends the list (read pages until it appears).
  Source: [S2][S4]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md)
  (4 pages per axis, X and Y lists equal). In that capture `03 | e8`
  is split between pages 0 and 1 and the end marker `00 | 00` between
  pages 2 and 3. Decoded:

  | Values | Meaning |
  | ------ | ------- |
  | `0064` | 100 |
  | `e001 00c8` | step 1 up to 200 |
  | `e002 01f4` | step 2 up to 500 |
  | `e005 03e8` | step 5 up to 1000 |
  | `e00a 07d0` | step 10 up to 2000 |
  | `e014 1388` | step 20 up to 5000 |
  | `e032 2710` | step 50 up to 10000 |
  | `e064 4e20` | step 100 up to 20000 |
  | `e07d 7d00` | step 125 up to 32000 |
  | `e0c8 abe0` | step 200 up to 44000 |
  | `0000` | end |
- **getDpi** (function 5): request `[0]` sensor. Reply `[0]` sensor,
  `[1..2]` current X DPI, `[3..4]` default X DPI, `[5..6]` current Y DPI,
  `[7..8]` default Y DPI, `[9]` lift-off distance. A current value of 0
  means "use the default". Source for the field order: [S2] (Solaar reads
  X from `[1..2]`, falls back to `[3..4]`, Y from `[5..6]` / `[7..8]`, LOD
  from `[9]`) and [S4] (libratbag names the same fields "current" and
  "default"). Confirmed: [capture](captures/logitech-pro-x-superlight-2.md), "Set functions": after
  setting X 1600 and Y 800, `[1..2]` read 1600, `[5..6]` 800, and
  `[3..4]`, `[7..8]` stayed 800; lift-off `[9]` followed every set.
- **setDpi** (function 6, long report): request
  `[0]` sensor, `[1..2]` X DPI, `[3..4]` Y DPI, `[5]` lift-off distance
  [S2][S4]. Example from another project's log of this mouse, accepted
  (the reply echoes the parameters): `11 01 09 64 00 03 20 03 20 02 ...`
  sets 800 DPI on both axes with lift-off distance 2 [S11]. The same log
  then shows an event (function 0, software ID 0) carrying the new values
  `00 03 20 03 20 02` [S11]. Confirmed:
  [capture](captures/logitech-pro-x-superlight-2.md), "Set functions" (1600/1600, 1600/800 and
  800/800 DPI; the reply echoes the parameters and the event follows). The driver tells this
  event as a changed DPI. Whether it also comes when a button of the mouse changes the DPI in
  onboard mode is not verified.
- **Lift-off distance** values: the request
  `11 01 09 6b 00 0c 80 0c 80 00 ...` (3200 DPI, lift-off **0**) is
  **rejected** by this mouse with `11 01 ff 09 6b 02 ...` (invalid
  argument) [S8]. Sources disagree on the mapping:
  - 1 = low, 2 = medium, 3 = high: libratbag's profile format for this
    mouse [S4] and the tests in Solaar issue 3372, where raw 1, 2 and 3
    were accepted and read back and raw 0 was always rejected [S8];
  - 0 = low, 1 = medium, 2 = high: the mapping Solaar's code sends today
    [S2], which is the bug that issue 3372 reports.

  The driver uses **1 = low, 2 = medium, 3 = high** and never sends 0,
  because the device's own rejection of 0 is the strongest evidence.
  Confirmed for 1 and 2: [capture](captures/logitech-pro-x-superlight-2.md), "Set functions" (set 1,
  getDpi `[9]` read 1; set 2, read 2). G HUB sends 3 for "high"; the mouse took it and its
  event carried 3 ([capture](captures/logitech-pro-x-superlight-2.md), "Lift-off distance high") [S9].
  A mouse whose capabilities have no lift-off flag gets the byte back that getDpi
  gave, whatever it is; no such mouse was tried.
- **Lift-off distance and surface mode**: G HUB (Polish UI) shows this
  setting as "Odległość czujnika od powierzchni (LOD)" and says that with the
  surface mode on Automatic it applies only while the sensor recognises a suitable
  surface. MyGearPanel's lift-off writes
  are confirmed in the register only (getDpi `[9]`); whether they change
  the physical lift-off distance while the surface mode is Automatic is
  not verified. The surface mode itself is in 0x8090 ("Mode status").

### Extended adjustable report rate (0x8061)

Rates are given as an index; the list is a bit field with one bit per
index [S2][S4]:

| Index / bit | Interval | Rate |
| ----------- | -------- | ---- |
| 0 | 8 ms | 125 Hz |
| 1 | 4 ms | 250 Hz |
| 2 | 2 ms | 500 Hz |
| 3 | 1 ms | 1000 Hz |
| 4 | 500 µs | 2000 Hz |
| 5 | 250 µs | 4000 Hz |
| 6 | 125 µs | 8000 Hz |

- **getRateList** (function 1): reply `[0..1]` = big-endian bit field of
  the rates the device takes. **Single source** for function 1 as the
  list: Solaar's code [S2] (libratbag [S4] calls function 0 the list; see
  "Open questions"); both sources name function 3 as the only setter.
  Logs of this mouse show `0x001F` (up to
  2000 Hz) before the 8 kHz firmware and `0x007F` after it [S5][S10].
  Confirmed: [capture](captures/logitech-pro-x-superlight-2.md):
  `0x007F` (up to 8000 Hz) on the receiver and `0x000F` (up to 1000 Hz)
  over the cable, each the same with parameter 0 and with 1. The list
  describes the connection in use (this rests on one wired and one
  wireless reading), so a driver reads it again after every connect and
  never offers a rate from the other connection.
- **getRate** (function 2): request `[0]` = connection type, 0 = cable,
  1 = wireless [S4]; reply `[0]` = the rate index of that connection type
  [S2][S4]. The mouse keeps one rate per connection type, so only the
  connection in use tells the rate it runs at; MyGearPanel sends 0 on the
  cable and 1 through the receiver. Confirmed on the receiver:
  [capture](captures/logitech-pro-x-superlight-2.md), "Report rate getter after a set" (after setRate 4,
  parameter 1 answered 4 and parameter 0 still 3). Earlier both answered
  3 because both rates were 1000 Hz. Over the cable parameter 0 is
  assumed by symmetry, not yet seen after a change.
- **setRate** (function 3): request `[0]` = index [S2][S4]; it sets the
  rate of the connection in use. The reply has zero parameters, and the
  rate event (function 0) carries the new index (`01 04` after index 4).
  Confirmed on the receiver: [capture](captures/logitech-pro-x-superlight-2.md), "Set functions" and
  "Report rate getter after a set".
- See "Open questions" for the connection-type parameter.

### Onboard profiles (0x8100)

- **getOnboardMode** (function 2): reply `[0]` = mode, 1 = onboard (the
  mouse uses its stored profiles), 2 = host (the mouse takes settings from
  software) [S2][S3]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md) (2, with G HUB running).
- **setOnboardMode** (function 1): request `[0]` = mode, 1 or 2 as above [S2][S3]. The only
  request that changes something which MyGearPanel sends to this feature: a mode, not a write
  of the memory. Each value is sent only after function 2 told the other one.
  - 2 (host) is confirmed: [capture](captures/logitech-pro-x-superlight-2.md), "Set functions":
    after G HUB was closed the mouse was in onboard mode (1); set 2 was answered with zero
    parameters and every later read gave 2.
  - 1 (onboard): G HUB sends it when its onboard memory is switched on and when it closes. The
    mouse answers without an error and function 2 then reads 1 [S9]. Not tried yet with
    MyGearPanel. Only a model that was tried gets it (`Model::tested`).
- **Description of the memory** (function 0): reply `[1]` = format of the profiles, `[3]` =
  number of profiles, `[7..9]` = size of a sector in bytes (big endian) [S9]. This mouse
  answers format 7, 5 profiles and 255 bytes.
- **Active profile** (function 4): reply `[0..2]` = its sector (big endian): `00 01` in
  onboard mode, `00 00` in host mode [S9]. No other answer was recorded; that 2 to 5 mean the
  profiles in those sectors is inferred from the directory.
- **Current DPI slot** (function 11): reply `[0]` = slot, from 0. G HUB reads it in onboard
  mode, and the answer was always 0 [S9]. That it is the slot in use comes from other
  projects [S2][S3] and is not proven yet on this mouse.
- **Read the memory** (function 5): request `[0..2]` = sector, `[2..4]` = offset (both big
  endian); reply = 16 bytes from there. The last offset is the size of the sector less 16
  (239) [S9]. The reply does not name its offset, so a late one can be taken for
  another part: check the checksum.
- **Sectors**: 0 is the directory (4 bytes for each profile: sector, 1 = enabled, `ff`), 1 to
  5 are the profiles in this order, 0x0101 is the factory profile, without a checksum [S9].
- **Checksum**: the last two bytes of a sector (big endian), CRC-CCITT (start `FFFF`,
  polynomial `1021`) of all bytes before them. Right in every sector from 0 to 5 that was
  recorded [S9].
- Never used by MyGearPanel: the functions that change the memory or what is in force, 3 (set
  the active profile), 6, 7 and 8 (write a sector) and 12 (set the DPI slot), and every
  function that is not named here.

Layout of a profile of format 7. A test profile with other values than the factory one
confirmed it [S9], except for the left and the right button, which kept their factory values:

| Offset | Meaning |
| ------ | ------- |
| `0x00` | index of the report rate over the air, as in 0x8061 |
| `0x02` | default DPI slot, from 0 |
| `0x04` | 5 DPI slots of 5 bytes: X, Y (**little endian**), lift-off as in setDpi; X and Y are 0 in a slot that is off |
| `0x25` | BHOP, ms / 10; `ff` = off |
| `0x30` | 5 buttons of 4 bytes: left, right, middle, back, forward; `80 01 00` and `01`, `02`, `04`, `08`, `10` from the factory |
| `0x70` | the same buttons on the second layer (G-Shift) |
| `0xa0` | name, UTF-16 little endian, 24 characters |
| `0xfd` | checksum |

`0x01` is probably the report rate over the cable, but it was 1000 Hz in every recording, so
nothing confirms it.

### Mode status (0x8090): surface mode and LIGHTFORCE

One status byte holds both settings:

| Bits | Meaning | Values |
| ---- | ------- | ------ |
| 0 | main button switches (LIGHTFORCE) | 1 hybrid (mechanical and optical), 0 optical only |
| 1-2 | surface mode | 0 automatic, 1 on ("gaming"), 2 off ("standard") |

- **getModeStatus** (function 0): reply `[1]` = the status byte [S14][S15][S9].
- **setModeStatus** (function 1, long report): request `[1]` = the status byte,
  `[3]` = the bits that change; the reply is all zeros and tells nothing, so read the
  status after it [S14][S15][S9]. G HUB always sends the mask `07`, and so does
  MyGearPanel, with the other setting as just read. A smaller mask was not tried.
- **getDeviceConfig** (function 2): this mouse answers `00 0c` [S9]. Bit
  `04` of `[1]` = the mouse has LIGHTFORCE: **single source** [S15]. That bit `08` = it has a surface
  mode is a guess. MyGearPanel offers both settings only when both bits are set, the one
  combination that was recorded.
- **Stored in the mouse for good**: both values survived the change between onboard
  and host mode and 14 s switched off, and G HUB does not send them when it starts [S9].
  So MyGearPanel reads them on connect, sends them only when the user changes them and
  never writes a value that the mouse has already. It switches to host mode before a
  change, because a change in onboard mode was never recorded.
- Confirmed: [capture](captures/logitech-pro-x-superlight-2.md), "Mode status": every
  value of both settings was set and read back.

### BHOP (0x80E0): ignore a single scroll step

With the filter on, the mouse ignores the first scroll step unless a second one
follows within the set time (text of G HUB).

- **Set** (function 2): request `[0]` = time in ms / 10, `00` = off; the reply echoes
  it [S14][S9]. G HUB offers 100 to 1000 ms in steps of 10, and so does MyGearPanel.
- No request that reads the time in host mode is known, so the app remembers it. The time of
  onboard mode is in the stored profile ("Onboard profiles").
- **Belongs to the mode**: with G HUB closed the mouse was in onboard mode and the filter
  was off, as in the active profile; G HUB sends its saved value after each switch to
  host mode [S9]. So MyGearPanel sends the saved value after every connect. Whether host mode
  keeps it during sleep was not tried; the mouse woke in onboard mode.
- Confirmed: [capture](captures/logitech-pro-x-superlight-2.md), "BHOP" (100, 600 and
  1000 ms and off).

### Device information (0x0003): firmware version

- **Version of one entity** (function 1): request `[0]` = entity, counted from 0; an entity that the
  device does not have is refused with 2.0 error `0x02` (invalid argument) [S9]. Reply:

  | Offset | Size | Meaning |
  | ------ | ---- | ------- |
  | 0 | 1 | low nibble: type, 0 = main program, 1 = bootloader |
  | 1 | 3 | name, ASCII |
  | 4 | 1 | major version |
  | 5 | 1 | minor version |
  | 6 | 2 | build, big endian |

  The later bytes are not decoded.
- **The digits are read as hexadecimal**: `32`, `05`, `00 29` is 32.5.29, the version that
  G HUB shows [S2][S9].
- Never used: function 0. It gives the number of entities [S2], but its reply also holds
  the unit ID and the model IDs ([capture](captures/logitech-pro-x-superlight-2.md), "Sleep
  and wake") [S9].
- MyGearPanel asks entity 0, 1, ... for the first main program. The error
  `0x02` from the second entity on, or four entities without one, ends the search and no
  version is shown. Every other error, such as "busy", fails the read.
- Source: [S2]. Confirmed: [capture](captures/logitech-pro-x-superlight-2.md), "Firmware
  versions" (entity 0 is the bootloader `BL1`, entity 1 the main program `MPM`).

### Device name and type (0x0005)

- **getCount** (function 0): reply `[0]` = length of the name in bytes
  [S7][S2].
- **getDeviceName** (function 1): request `[0]` = offset into the name;
  reply = the name bytes from that offset, as many as fit (16 in a long
  report), zero-padded after the end. The host asks again with the next
  offset until it has the whole length [S7][S2]. An offset at the end of
  the name is refused with 2.0 error `0x02` (invalid argument) [S9].
- Function 2 (device type) is not used.
- Confirmed: [capture](captures/logitech-pro-x-superlight-2.md), "Device
  name and pairing information": index `0x03`, length 7, name `PRO X 2`
  (the mouse's own name, shorter than the product name).

### Receiver: pairing information (HID++ 1.0 register 0xB5)

A long register read (sub-ID `0x83`) of register `0xB5` with
sub-register `0x20 + slot - 1` returns what the receiver keeps about the
device paired in that slot [S2][S7]. Request, a short report to the
receiver itself, written to usage `0x0001`: `10 ff 83 b5 2n 00 00`. Reply,
a long report:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| 0..4 | 4 | `11 ff 83 b5` |
| 4 | 1 | echo of the sub-register |
| 7..9 | 2 | wireless PID, big endian |
| 11 | 1 | low nibble: device kind (2 = mouse) |

Only these fields are used. The other bytes are not described here and
never stored or shown; Solaar reads the device's serial number from the
neighbouring sub-registers `0x3n` [S2], which MyGearPanel never asks for. An
empty slot answers with HID++ 1.0 error `0x09` [S9]. Sources: [S2]
(`receiver.py`, `hidpp10_constants.py`: register `0x2B5`, sub-register
`0x20` + slot, PID at reply `[3..5]` of the register data), [S7]
(`HIDPP_GET_LONG_REGISTER` `0x83`, `HIDPP_REG_PAIRING_INFORMATION`
`0xB5`). Confirmed: [capture](captures/logitech-pro-x-superlight-2.md),
"Device name and pairing information" (slot 1: `40 a9`, kind 2).

### Receiver: firmware version (HID++ 1.0 register 0xF1)

A short register read (sub-ID `0x81`) of register `0xF1`, a short report to the receiver
itself: `10 ff 81 f1 0n 00 00`. The reply is short too and echoes the sub-register:

| Sub-register | Reply `[5]` | Reply `[6]` |
| ------------ | ----------- | ----------- |
| `1` | major version | minor version |
| `2` | build, high byte | build, low byte |

The digits are read as hexadecimal, as for the mouse: `07 02` and `00 11` are 7.2.11, the
version that G HUB shows. Not tried by us on other receivers, so MyGearPanel reads
it only from `046D:C54D`, while the mouse uses it. An error does not name the sub-register, so
after an error it is asked once more ("Decisions"). If the receiver answers with an error
again, or not in time, only the version of the mouse is shown. Source: [S2]. Confirmed:
[capture](captures/logitech-pro-x-superlight-2.md), "Firmware versions".

### Receiver: device connection notification (HID++ 1.0, sub-ID 0x41)

Sent by the receiver on its own when a paired device connects or drops
out [S2][S6]:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| 0 | 1 | `0x10` |
| 1 | 1 | slot (device index) |
| 2 | 1 | `0x41` |
| 3 | 1 | wireless protocol (`0x11` = LIGHTSPEED on this receiver) |
| 4 | 1 | low nibble: device kind (2 = mouse); bit 6: link **not** established; bit 5: encrypted |
| 5 | 1 | wireless PID, low byte |
| 6 | 1 | wireless PID, high byte |

Example from another project's log: `10 01 41 11 32 a9 40`: slot 1,
LIGHTSPEED, mouse, link up, wireless PID `0x40A9` [S5].

Confirmed by our [capture](captures/logitech-pro-x-superlight-2.md)
(only the flags byte changed):

| Moment | Flags | Link |
| ------ | ----- | ---- |
| mouse switched off | `0x62` | down |
| mouse switched on | `0xA2` | up |
| cable plugged in (the mouse moves to the cable) | `0x62` | down |
| cable unplugged (the mouse returns to the receiver) | `0xA2` | up |

Right after G HUB's receiver register requests the receiver also sent
0x41 notifications with mixed flags (`0x62`, `0xA2`, `0x22`) while
nothing changed; the cause is unknown (see "Open questions"). Driver
rule: a link-up after a link-down is a (re)connect and triggers sending
the saved settings again. A spurious down/up pair only costs one extra,
harmless re-apply. While the link is down, requests to the slot get
HID++ 1.0 error `0x08` (unknown device).

### Cable connection

Over the cable the mouse is its own USB device `046D:C09B` and is
addressed with device index `0xFF` [S1][S12]. It has the same two `FF00`
collections as the receiver, the same feature indexes and the same
answers as on the receiver, except the report-rate list (see 0x8061) and
the battery status (charging, external power) [S9]. Unplugging closes the
cable's HID handles ("device not connected"); about 40 ms later the
receiver reports the link up again [S9].

### Events after a (re)connect

Software ID 0, sent by the mouse on its own [S1][S9]. Each arrived right
after the receiver's link-up notification, after power-on and after the
cable was unplugged:

| Feature (index on this mouse) | Report params | Meaning |
| ----------------------------- | ------------- | ------- |
| 0x1D4B wireless device status (`0x04`) | `01 01 01` | `[1]` = 1: the device asks software to configure it again; `[2]` = 1: powered on. **Single source** [S2]. Sent twice at power-on, once after the cable was unplugged [S9] |
| 0x2202 (`0x09`) | `00 03 20 03 20 02` | **inferred**, not confirmed: the getDpi layout without defaults (sensor, X, Y, lift-off distance); X and Y were equal in every capture [S9][S11] |
| 0x8061 (`0x0C`) | `01 03` | `[1]` = current rate index; `[0]` unknown (see "Open questions") [S9] |
| 0x1004 (`0x06`) | `5c 08 00 00` | the getStatus layout [S7][S9] |

The 0x1D4B "configure me again" event is the signal to send the saved
settings again (see "Decisions"). Index `0x04` = 0x1D4B was read with
getFeatureId [S9].

### Receiver notification flags (HID++ 1.0 register 0x00)

Sub-ID `0x81` reads a short receiver register and `0x80` writes one
[S2][S7]. Register `0x00` holds the notification flags (3 bytes,
big-endian); bit `0x000100` turns on wireless on/off-line notifications
(the 0x41 report), bit `0x000800` tells the receiver software is present
[S2][S6]. The Linux driver writes `0x000900` there [S6]. Read on the
owner's receiver with G HUB closed: `10 ff 81 00 00 01 00`, i.e.
`0x000100` [S9]. MyGearPanel only reads this register.

### Sleep and wake

Observed once over the receiver with G HUB closed, all in the
[capture](captures/logitech-pro-x-superlight-2.md) [S9]:

- **Sleep**: after about 5 minutes untouched, the receiver sent 0x41 with
  flags `0x62` (link down) on its own. The mouse sent nothing before it.
  Requests to the slot then get HID++ 1.0 error `0x08`.
- **Wake** (the mouse moved): within about 1 s the receiver sent 0x41
  with flags `0xA2` (link up) and the mouse sent the same events as after
  power-on: 0x1D4B `01 01 01` twice, the 0x2202 and 0x8061 events, a
  battery event, and one report `11 01 00 0f 00 ...` (root, function 0,
  software ID F) that we do not understand. How long after the physical
  move this was is unknown.
- **The mouse woke in onboard mode**: 0x8100 getOnboardMode read 1 about
  45 s after the wake. The mode before the sleep was not read in this run.
  Together with the 0x1D4B "configure me again" event this means a driver
  must treat every link-up as a reconnect: set host mode and send the
  saved settings again.
- **Another battery-monitoring program polls the mouse** even with G HUB
  closed (identified on the capture machine; only these facts about its
  traffic are recorded). It uses software IDs 9, C, D and E. About every
  60 s while the mouse is awake and every 7 to 13 s
  while it sleeps, it reads receiver registers `0xB5` and `0x00` and
  writes receiver register `0x02`; while the mouse is awake it also reads
  ping, device name, battery and DPI. MyGearPanel uses none of these IDs.
  After each `0x02` write the receiver sends a 0x41 again (`0x22` or
  `0xA2` while awake, `0x62` while asleep); MyGearPanel's driver sees the
  same link state as before and treats it as a repeat, not a reconnect.

## Features of the PRO X Superlight 2

Every entry of the feature set, read with getFeatureId over the receiver
(firmware 32.5.29), [capture](captures/logitech-pro-x-superlight-2.md)
[S9]. Flags: H = hidden (bit 6) [S12], I = internal (bit 5) [S2]; bits 4
and 3 are set on some entries and are not understood (`b4`, `b3`). Names
come from Logitech's feature list [S12] where it has one, else from
Solaar's constants [S2]; IDs neither names are "unknown". The MyGearPanel
column: used; later (a goal, not yet understood); not planned (buttons);
internal (firmware, pairing, diagnostics, identity, and every hidden or
internal entry, see the notes); unknown (what it does for us is not
known yet).

| Index | ID | Name | Flags | Ver | MyGearPanel |
| ----- | -- | ---- | ----- | --- | -------- |
| `0x00` | `0x0000` | Root [S12] | | 2 | used |
| `0x01` | `0x0001` | Feature set [S12] | | 2 | used |
| `0x02` | `0x0003` | Device information [S12] | | 7 | used (firmware version) |
| `0x03` | `0x0005` | Device name and type [S12] | | 5 | used (name) |
| `0x04` | `0x1D4B` | Wireless device status [S12] | | 0 | used (reconnect event) |
| `0x05` | `0x0020` | Config change [S12] | | 0 | internal |
| `0x06` | `0x1004` | Unified battery [S2] | | 5 | used |
| `0x07` | `0x2250` | XY stats [S2] | | 1 | unknown |
| `0x08` | `0x2251` | Wheel stats [S2] | | 0 | unknown |
| `0x09` | `0x2202` | Extended adjustable DPI [S2] | | 0 | used |
| `0x0A` | `0x8090` | Mode status [S12] | | 3 | used (surface mode, LIGHTFORCE) |
| `0x0B` | `0x80E0` | Bunny hopping [S2] | | 0 | used (set only) |
| `0x0C` | `0x8061` | Extended adjustable report rate [S2] | | 0 | used |
| `0x0D` | `0x8100` | Onboard profiles [S12] | | 0 | used (mode; profile only read) |
| `0x0E` | `0x8110` | Mouse button filter [S12] ("mouse button spy" [S2]) | | 0 | not planned (buttons) |
| `0x0F` | `0x1500` | Force pairing [S2] | | 0 | internal |
| `0x10` | `0x1801` | unknown | H I b4 | 0 | internal |
| `0x11` | `0x1802` | Device reset [S2] | H I b4 | 0 | internal |
| `0x12` | `0x1803` | unknown | H I b4 | 1 | internal |
| `0x13` | `0x1806` | Config device props [S2] | H I b4 | 8 | internal |
| `0x14` | `0x1817` | unknown | H I b4 | 0 | internal |
| `0x15` | `0x1805` | OOB state [S2] | H I | 0 | internal |
| `0x16` | `0x1830` | unknown | H I b4 | 0 | internal |
| `0x17` | `0x1875` | unknown | H I b4 | 0 | internal |
| `0x18` | `0x1861` | unknown | H I b4 | 1 | internal |
| `0x19` | `0x1890` | unknown | H I b3 | 9 | internal |
| `0x1A` | `0x18A1` | unknown | H I b4 | 0 | internal |
| `0x1B` | `0x1E00` | Enable hidden features [S2] | H | 0 | internal |
| `0x1C` | `0x1E02` | unknown | H I | 0 | internal |
| `0x1D` | `0x1E22` | unknown | H I b4 | 1 | internal |
| `0x1E` | `0x1602` | unknown | | 0 | unknown |
| `0x1F` | `0x1EB0` | unknown | H I b4 | 0 | internal |
| `0x20` | `0x18B1` | unknown | H I b4 | 0 | internal |

Notes:

- The hidden and internal entries (`0x10`..`0x20` except `0x1E`) are
  marked "internal" because of their flags, not because we know what they
  do. MyGearPanel never sends anything to them.
- Sensor calibration has no feature we can name in this list. Logitech's list
  names surface tuning `0x2240` [S12]; this mouse does not have it: its surface mode
  is in `0x8090`.
- The list differs from Solaar's listing of the same model on older
  firmware: there `0x8061` was at `0x0B` and `0x80E0` was absent [S10].

## Battery life

Not part of the protocol: how long a full battery of the PRO X Superlight 2
lasts. 95 hours at 1000 Hz and 51 hours at 2000 Hz [S13]. We have no
trustworthy number for 4000 and 8000 Hz. MyGearPanel does not use these hours:
the Battery tab shows only what it measured itself.

## Decisions

- **Host mode instead of profile writes.** In onboard mode the Superlight 2
  takes DPI and report rate from profiles stored in its flash, and the DPI
  and rate functions above may have no effect; Solaar tells its users to
  turn onboard profiles off before changing them [S2][S5]. There are two
  ways out. Writing the profiles means writing the
  mouse's flash through the 0x8100 memory functions, in a profile format
  that is not public and that changed with a firmware update (profile type
  6, then 7) [S4]. Switching to host mode (0x8100 function 1, value 2) is a
  single flag, which is how Solaar handles this mouse [S5]. MyGearPanel
  switches to host mode, unless the user chose the memory of the mouse (below), and then uses
  the 0x2202 and 0x8061 functions; it never writes profile memory. Cost: these values are not stored in the mouse,
  so the app sends them again on every connect (0x8090 is different, see "Mode
  status"). Reading changes nothing: the
  switch comes right before a value is sent, and the app also makes it when it
  finds the mouse or the mouse reconnects. On exit MyGearPanel leaves
  the mouse in host mode (owner's decision).
- **Back to the memory, by choice.** The user can let the mouse use its own memory instead.
  Then MyGearPanel reads the mode, sends function 1 with 1 only if the mouse is in host mode,
  and reads the mode again: a mouse that stays in host mode is a failure. Nothing of the memory
  is written, and the mouse gets no setting, also none of 0x8090: no change of it in onboard
  mode was recorded.
- **First run on a mouse in onboard mode.** When no setting of the mouse is saved,
  MyGearPanel reads what the mouse uses in onboard mode and saves it **before** the first
  switch to host mode, so that the mouse feels the same. It sends functions 2, 0, 4 and 11
  of 0x8100 and reads the sector of the active profile with function 5 (20 requests, and up
  to 3 of getDpi for what the profile lacks). In host mode it stops after function 2: what
  the mouse uses then is what getDpi and getRate tell.
  - Taken over: DPI and lift-off of the slot in use, the report rate over the air and the
    BHOP time. A value without a known meaning, or one that the mouse does not offer, is
    left out alone. getDpi tells a DPI or lift-off distance that is left out, for example
    because the slot is off, still before the switch. The rate over the cable is left out,
    because its byte is not confirmed.
  - Taken over too: the DPI slots that are on, as the DPI levels, with the slot in use marked;
    they are in the same sector. A slot with a DPI that the mouse does not offer is left out.
    If the slot in use is off, missing or left out, no levels are taken over.
  - Buttons are not taken over; the driver tells that some are not the factory
    ones, and the page of the mouse says so until the user hides it or the app ends.
  - The profile counts only with format 7, 255 bytes, an active profile from 1 to the number
    of profiles and a right checksum. A wrong checksum is read once more. Otherwise the
    values come from getDpi and getRate, still before the switch. Whether those tell the
    values of the profile is not known.
  - A request answered with the error "busy" is sent once more after 50 ms (our choice; the
    error was never recorded), because the import happens only once.
  - If the mouse does not answer, nothing is saved and the switch is not made. It is tried again
    with the next connect.

- **Finding the mice (discovery).** Every Logitech HID interface with an
  `FF00` usage `0x0002` collection is probed, known model or not. A ping
  (root getProtocolVersion) to index `0xFF` tells the two apart: a HID++
  2.0 reply means a device on a cable, which is used at `0xFF`; a HID++
  1.0 error other than "unknown device" means a receiver [S12][S9]. On a
  receiver MyGearPanel reads the pairing information of slots 1 to 6. This
  is our choice, not a documented limit: the Superlight 2 receiver has two
  slots [S10]. A slot without a pairing (error `0x09`) is skipped; a
  paired slot whose mouse is not reachable (asleep, off, on the cable)
  becomes a waiting device (see "Mouse asleep at discovery"). Every device
  with 0x2202 and 0x8061 becomes a mouse.
- **Naming a mouse.** The model comes from the mouse, never from the
  receiver: the model row is found by the mouse's own product ID (its USB
  PID on a cable, the wireless PID from the pairing information behind a
  receiver). A known model is shown with its row's name, the product name
  (the Superlight 2 calls itself "PRO X 2" through 0x0005). A mouse
  without a row is shown as untested, with its own product ID and the
  name it gives itself through 0x0005; if that name cannot be read, it
  keeps the generic name and still works.
- **Receiver registers next to other programs.** G HUB may read the same
  register at the same time. A reply counts only with our sub-register; an
  error does not name it, so after an error the register is asked once more
  before the slot counts as empty or the firmware version as not told.
- **Discovery cost.** Every Logitech interface with an `FF00` usage
  `0x0002` collection that does not answer the ping costs one request
  timeout (1 s) during discovery.
- **Slow first reply.** A mouse that rested a while may answer the first
  request only after more than the request timeout of 1 s (1.3 s seen at an
  app start, up to 1.8 s for a change [S9], over the receiver; the next request is
  answered within about 10 ms). That connect fails
  with a timeout; the app tries again. The requests of a change, of the
  switch to host mode, for the firmware version of the mouse and for its own settings
  (see "First run") wait up to 2.5 s.
- **Mouse asleep at discovery.** A paired mouse whose connect fails with
  the HID++ 1.0 error `0x08` "unknown device" (asleep, off, on the cable)
  is returned as a waiting device: it keeps the receiver open, sends
  nothing, and the receiver's 0x41 link-up report ("Receiver: device
  connection notification") tells the caller to connect again. It is
  the handle of the failed connect with the reports read meanwhile, so a
  link-up during the connect is not lost.
- **Cable before receiver.** When the same known model is found on both,
  it is listed once, on the cable (devices are compared by vendor and
  product ID). An unknown model has different product IDs on the two
  connections, so it may be listed twice. In practice the receiver already answers
  "unknown device" for a mouse on the cable (see "Cable").

## Open questions

Never send these to a device.

- **Connection-type parameter of 0x8061.** libratbag's work for this mouse
  calls function 0 "get rate list" and passes a connection type (0 cable,
  1 LIGHTSPEED) as the first parameter to the list and get functions [S4];
  Solaar calls function 1 for the list with no parameter [S2], and in its
  logs of this mouse function 0 only shows up as an event (software ID 0,
  e.g. `11 01 0b 00 01 04 ...`) [S5]. Our capture: function 1 returns the
  list and function 2 the rate. For the list, parameter 0 and 1 gave the
  same answer on the receiver and over the cable: the connection in use
  decides. For getRate the parameter **does** select the connection type
  (settled 2026-12-20, see 0x8061 getRate). Function 0 is not sent until two
  sources agree what it does. The event (function 0) carries two bytes,
  `01 03` on our receiver capture; `[1]` matches the current rate index,
  `[0]` may be the connection type but is unconfirmed.
- **0x2202 getSensorCapabilities**: byte `[1]` (`0x05`) and flag bits 2
  and 3 (`0x0F`) are not understood.
- **Response to a short request** comes as a long report: is this always
  so for this receiver, or only for some functions? Every reply in our
  capture was long.
- **0x8090 and 0x80E0 over the cable**: only recorded over the receiver.
- **Events of 0x8090 and 0x80E0**: none was seen, so what they would tell is unknown;
  the driver does not note them in its log.
- **HERO sensor calibration**: unknown; never sent.
- **Bit 7 of the 0x41 flags byte**: set in the receiver's own link-up
  notifications (`0xA2`), but also clear (`0x22`) in one that followed
  another program's receiver register request; meaning unknown, a driver
  ignores it.
- **0x41 notifications after another program's receiver requests**: the
  receiver sent `0x62`, `0xA2` and `0x22` right after G HUB's receiver
  register requests, without a real change; why is unknown.
- **Onboard mode after sleep**: seen once (mode 1 after a wake, mode
  before the sleep not read). Does the mouse always fall back to onboard
  mode on wake, or only after power-on-like wakes?
- **Root report `11 01 00 0f 00 ...` on wake**: function 0 with software
  ID F, not ours; meaning unknown.
- **The other program's polling** (see "Sleep and wake"): whether its register
  `0x02` writes and pings affect when the mouse sleeps.
- **Event of 0x8110 at index `0x0E`** (`11 01 0e 00 00 01` / `00 00`): while
  G HUB runs, one for every press and release of a button, with a bit mask of
  the pressed buttons (own measurement, 2026-12-22). Ignored; the log
  names only the index, once per connection.

## Sources

Knowledge, not code: we cite where a fact comes from; we never copy code
from it.

- [S1] OpenLogi docs, HID++ reference, <https://openlogi.org/hidpp>, read
  2026-12-19. Report layout, errors, device index.
- [S2] Solaar, <https://github.com/pwr-Solaar/Solaar>, files
  `lib/logitech_receiver/hidpp20.py`, `hidpp20_constants.py`,
  `settings_templates.py`, `base.py`, `notifications.py`, master read
  2026-12-19; `receiver.py`, `hidpp10_constants.py` (pairing register)
  read 2026-12-20; `get_firmware` in `hidpp20.py` and `hidpp10.py` (0x0003,
  register 0xF1) read 2026-12-31.
- [S3] libratbag, <https://github.com/libratbag/libratbag>, `src/hidpp20.c`,
  `src/hidpp20.h`, master read 2026-12-19.
- [S4] libratbag pull request 1676, "Support for Logitech G Pro X
  Superlight 2", <https://github.com/libratbag/libratbag/pull/1676>
  (open, read 2026-12-19): 0x2202, 0x8061, device IDs.
- [S5] Solaar issue 2207, "Logitech G Pro X Superlight 2 support",
  <https://github.com/pwr-Solaar/Solaar/issues/2207>: feature list and
  traffic logs of this mouse, onboard profiles.
- [S6] Linux kernel, `drivers/hid/hid-logitech-dj.c`,
  <https://github.com/torvalds/linux/blob/master/drivers/hid/hid-logitech-dj.c>:
  receiver `0xC54D`, connection notification layout.
- [S7] Linux kernel, `drivers/hid/hid-logitech-hidpp.c`,
  <https://github.com/torvalds/linux/blob/master/drivers/hid/hid-logitech-hidpp.c>:
  report IDs, error codes, root functions, unified battery; device name
  (0x0005) and the pairing register, read 2026-12-20.
- [S8] Solaar issue 3372, "LOW LOD write fails (INVALID_ARGUMENT)",
  <https://github.com/pwr-Solaar/Solaar/issues/3372>.
- [S9] Our capture,
  [captures/logitech-pro-x-superlight-2.md](captures/logitech-pro-x-superlight-2.md),
  2026-12-19, mouse firmware 32.5.29, receiver firmware 7.2.11: receiver,
  cable, connection notifications and events; 2026-12-20: setDpi,
  setOnboardMode and setRate with G HUB closed; 2026-12-29 and 2026-12-30: 0x8090 and
  0x80E0 as G HUB uses them, and its reads of the firmware versions and of the
  profile memory (0x8100), and a test profile that it wrote.
- [S10] Solaar issue 2631, "add 8000Hz wireless polling rate support",
  <https://github.com/pwr-Solaar/Solaar/issues/2631>.
- [S11] Solaar issue 2823, "Optical/mechanical button switches support"
  (also a traffic log of this mouse with an accepted setDpi),
  <https://github.com/pwr-Solaar/Solaar/issues/2823>.
- [S12] Logitech, cpg-docs (Logitech's own public HID++ 2.0 notes),
  <https://github.com/Logitech/cpg-docs>, files `hidpp20/README.rst`
  (report format, feature list) and `hidpp20/features/0x0000-IRoot.rst`
  (root feature), read 2026-12-19. Official, but it covers only the root
  feature: none of 0x0001, 0x1004, 0x2202, 0x8061 or 0x8100 is described
  there. The repository has no license file, so we take facts only.
- [S13] Tom's Hardware, review of the Logitech G Pro X Superlight 2,
  <https://www.tomshardware.com/uk/reviews/logitech-g-pro-x-superlight-2>,
  read 2026-12-26: battery life at 1000 and 2000 Hz.
- [S14] OpenMouse, mouse-protocol, <https://github.com/OpenMouse-Project/mouse-protocol>,
  read 2026-12-29: 0x8090 status byte, 0x80E0 function 2. AGPL: facts only.
- [S15] LogiLite, <https://github.com/DarknessVN-1/logilite>, read 2026-12-29: 0x8090
  functions 0 to 2, the LIGHTFORCE bit of the configuration.
