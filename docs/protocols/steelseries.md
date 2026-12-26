# SteelSeries HID protocols

> For: driver authors. Contains: the HID protocols of SteelSeries Apex keyboards and Arctis Nova 7 wireless headsets, with sources, decisions and open questions.

This file documents two SteelSeries USB HID protocols:

- **Apex keyboards** (OLED display and direct per-key RGB lighting, starting
  with the wired Apex Pro `1038:1610`).
- **Arctis Nova 7 wireless headsets** (status, notifications, audio/microphone
  settings, power/LED settings and equalizer over the USB wireless
  transmitter `1038:22A1`).

Vendor application process names observed on Windows (`SteelSeries GG`):
`SteelSeriesGG.exe`, `SteelSeriesEngine.exe`, `SteelSeriesGGClient.exe`,
`SteelSeriesPrism.exe`.

## Apex keyboards (OLED and direct RGB)

The USB HID protocol used by wired SteelSeries Apex keyboards with a 128×40
monochrome OLED display (starting with the Apex Pro, `1038:1610`). Our
knowledge currently covers the volatile OLED framebuffer update, volatile
direct per-key RGB lighting, returning to onboard lighting, and reading the
firmware version, confirmed both against public reverse-engineering notes and
by our own capture on real hardware.

### Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |
| Apex Pro | wired USB | `0x1038` | `0x1610` | `MI_01`, usage page `0xFFC0`, usage `0x0001` (feature length 643 bytes) |

### Report format

Windows HID collection `MI_01` (`0xFFC0:0x0001`) declares unnumbered reports
(`report ID 0x00`), so Windows prefixes every report buffer with a leading
`0x00` report ID byte (`input=65`, `output=65`, `feature=643`).

#### OLED feature report (`643` bytes on Windows)

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | Windows HID report ID (`0x00`) |
| `1` | 1 | Command byte `0x61` (draw OLED bitmap) |
| `2..642` | 640 | 128×40 monochrome pixel bitmap (1 bit per pixel, `1` = lit) |
| `642` | 1 | Trailing zero byte (`0x00`) |

#### Direct RGB feature report (`643` bytes on Windows)

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | Windows HID report ID (`0x00`) |
| `1` | 1 | Command byte `0x3A` (set per-key RGB colors directly) |
| `2` | 1 | Key count (`1..=112`; `0x70` = 112 for all Apex Pro Gen 1 keys) |
| `3..3+4*n` | `4*n` | `n` tuples of `[key_id, R, G, B]` |
| `3+4*n..643` | padding | Zero bytes (`0x00`) |

#### Output reports (`65` bytes on Windows)

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | Windows HID report ID (`0x00`) |
| `1` | 1 | Command byte (`0x3B`, `0x90`, ...) |
| `2..65` | 63 | Command payload, zero-padded |

### Commands

#### OLED frame update (`0x61`)

- Request (Feature Report via `HidD_SetFeature`, 643 bytes):
  `00 61 <640 pixel bytes> 00`
- Response: none (HID `SET_REPORT` control transfer status only)
- Notes:
  - The display is `128 × 40` pixels (`5120` bits = `640` bytes).
  - **Pixel layout on `1038:1610` is row-major:** 40 rows of 16 bytes each
    (`row * 16 + (x / 8)`), MSB-first (`0x80 >> (x % 8)`). Sending `0xFF` in
    the first 32 pixel bytes lit a 2-pixel-tall horizontal line across the
    entire 128-pixel top edge of the physical display (ruling out SSD1306
    page-major column packing on this model). Note that in `apex-tux` [S1],
    page-major packing is used only for **Gen 3** keyboards; adding a Gen 3
    model later therefore needs its own encoder, not only a new row in the
    model table.
  - The update is volatile (RAM framebuffer only); it does not write to
    onboard flash or persistent device memory.
  - Sending all-zero pixel bytes (`00 61 00 ... 00`) clears the OLED screen
    to black. On `1038:1610` the keyboard does not automatically restore its
    boot logo or a stored onboard picture after a blank frame; the screen stays
    black until another frame is sent or the keyboard is unplugged and
    reconnected (verified on real hardware).
- Source: [S1], [S2]

#### Direct per-key RGB lighting (`0x3A`)

- Request (Feature Report via `HidD_SetFeature`, 643 bytes):
  `00 3A <count> <key_id R G B>... 00...`
- Response: none (HID `SET_REPORT` control transfer status only)
- Notes:
  - Volatile: overrides only the listed keys in RAM without touching onboard
    profiles or flash memory. Unlisted keys keep their previous color or
    onboard effect.
  - Verified 112 key IDs on `1038:1610` (`count = 0x70`, 451 bytes used,
    zero-padded to 643), in ascending ranges:
    `0x04..=0x64` (97 keys), `0x87..=0x8B` (5 international keys),
    `0xE0..=0xE7` (8 modifiers), `0xF0` (SteelSeries key) and `0xFB`
    (media/logo LED). Because every 4-byte entry carries its own key ID, entry
    order in the packet does not matter.
  - Takes absolute RGB values (`0..=255` per channel). The keyboard does not
    report its current direct color or brightness back, so lighting and
    brightness are write-only on `1038:1610`.
  - Brightness scaling on `1038:1610` is applied in software by scaling the
    `R`, `G` and `B` channels before sending `0x3A` (see `0xA3` / `0x23`
    below).
- Source: [S2], [S3]

#### Return to onboard lighting (`0x3B`)

- Request (Output Report, 65 bytes): `00 3B 00...`
- Response: none
- Notes:
  - Volatile: clears the direct RGB override and restores the keyboard's active
    onboard lighting profile immediately.
- Source: [S2], [S3]

#### Firmware version (`0x90`)

- Request (Output Report, 65 bytes): `00 90 00...`
- Response (Input Report, 65 bytes): `00 <ASCII version string> 00...`
  (observed `4.16.8` on `1038:1610`).
- Source: [S2], [S3]

#### Hardware brightness query and set (`0xA3` / `0x23`) — not supported on Gen 1 `1038:1610`

- Request tested on `1038:1610` (`MI_01`, FW `4.16.8`):
  - `00 A3 00...` (get brightness): no reply within 500 ms.
  - `00 23 02 00...` and `00 23 00 00...` (set brightness): ignored; onboard
    backlight stayed unchanged.
- Notes:
  - Matches OpenRGB [S3], which only exposes hardware brightness (`0x23`) on
    models that answer `0xA3`, and notes that direct per-key mode (`0x3A`)
    ignores hardware brightness anyway. On Gen 1 `1038:1610` we therefore do
    not send `0xA3` or `0x23`, and scale static-color RGB values in software
    instead.
- Source: [S2], [S3]

### Layout of the Apex Pro

Where the keys are, for the drawing in the app
(`crates/mygearpanel-steelseries/src/layout.rs`). It holds for the original
full-size model `1038:1610` with US keys. The places are our own drawing; nobody
measured them or compared them with the keyboard yet.

- The keys that type are at the places of the common full-size ANSI keyboard
  with 104 keys. The key IDs above are the HID usages of these keys.
- The row of the space bar has seven keys as wide as 1.25 letters and a space bar
  of 6.25: Ctrl, Windows, Alt, space, Alt, Windows, SteelSeries key, Ctrl. There
  is no menu key, which agrees with the key IDs: `0x65` is not among them.
  The widths are those of a common keyboard. Source: photo in [S6].
- The screen is above the left half of the number pad, as high as the row with
  Esc. Right of it, above the `*` key, are the volume roller and below it the
  media key, a flat key with a short line in its middle that is lit. The places are
  estimated from a photo taken at an angle. Source: photo in [S7].
- **Not checked:** that the light `0xFB` is the line on the media key. On the
  drawing it has the same color as all keys, so a mistake would not show there.
- There are no G keys and no lights round the edge (seen in [S6] and [S7]).

### Open questions (Apex)

- OmniPoint actuation depth commands on `1038:1610` (tracked in `#42`;
  public notes mostly cover newer TKL/Gen 3 models, so a real USB capture is
  needed before sending any setter).
- Interface `MI_04` (`0xFFC1:0x0001`, `input=65`, `output=0`, `feature=0`):
  observed during enumeration; unused.

## Arctis Nova 7 wireless headset

The USB HID protocol spoken with the SteelSeries Arctis Nova 7 Wireless
transmitter (`1038:22A1`). Every command and notification below was recorded
from one real headset (`FW 2.31` / `2.29` / `2.31`) running alongside
SteelSeries GG [S4], and cross-checked with HeadsetControl [S5].

### Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |
| Arctis Nova 7 Wireless | USB wireless transmitter | `0x1038` | `0x22A1` | `MI_03`, usage page `0xFFC0`, usage `0x0001` (`ep=0x84` IN, commands/replies) |
| Arctis Nova 7 Wireless | USB wireless transmitter | `0x1038` | `0x22A1` | `MI_05`, usage page `0xFF00`, usage `0x0001` (`ep=0x86` IN, notifications) |

- Collection sizes reported by `HidP_GetCaps` on Windows:
  - `MI_03` (`0xFFC0:0x0001`): `input=65 output=65 feature=515`.
  - `MI_05` (`0xFF00:0x0001`): `input=65 output=65 feature=0`.
  - `MI_04` (`0x000C:0x0001`, `ep=0x85` IN, `wMaxPacketSize=4`): `input=5 output=0 feature=0` (standard Consumer Control, unused for vendor protocol).
- Model note: the retail box label of the captured device is "Arctis Nova 7
  Wireless". HeadsetControl [S5] lists `0x1038:0x22A1` as the regular Arctis
  Nova 7 after its January 2026 firmware update, while Arctis Nova 7 Gen 2
  uses `0x1038:0x227E` (not yet captured).

### Report format

| Direction | Endpoint / transfer | Length | Layout |
| --------- | ------------------- | ------ | ------ |
| Host → transmitter | Control OUT `ep=0x00` (`SET_REPORT`, `bmRequestType=0x21`, `bRequest=0x09`, `wValue=0x0200`, `wIndex=3`) | 64 bytes (65 on Windows HID with leading `0x00`) | `<cmd> <payload...> 00...` |
| Transmitter → host (reply) | Interrupt IN `ep=0x84` (`MI_03`) | 64 bytes (65 on Windows HID with leading `0x00`) | `<cmd> <payload...> 00...` |
| Transmitter → host (notification) | Interrupt IN `ep=0x86` (`MI_05`) | 64 bytes (65 on Windows HID with leading `0x00`) | `<event> <payload...> 00...` |

- Equalizer band frequencies in 6-byte records are unsigned 16-bit
  little-endian; see Equalizer bands (`0x32` / `0x33`) and Open questions for
  the remaining bytes of each record.
- The transmitter sends unsolicited notifications on `MI_05` (`ep=0x86`) for
  battery percentage, charging state, headset connection state, microphone mute
  and ChatMix dial changes, so no background polling is required.
- GG sends `0x09` after every saved setting change; whether each setting
  persists across power cycles is still an open question (see Open questions).

### Settings summary

| Setting | Readback | Write | GG sends `0x09` | Observed values / notes |
| ------- | -------- | ----- | --------------- | ----------------------- |
| Auto-off timer | `0xA0` byte `[1]` (**single source**) | `0xA3 <min>` | yes | `0x0F` (15 min), `0x1E` (30 min) captured; GG offers Never, 1, 5, 10, 15, 30, 45, 60, 75, 90 min (`0x00` not yet captured) |
| Mute LED brightness | `0xA0` byte `[2]` (**single source**) | `0xAE <level>` | yes | `0x01` (low), `0x02` (medium), `0x03` (high) captured; HeadsetControl [S5] lists `0x00..=0x03` (`0x00` off not yet captured) |
| Bluetooth default on power-up | `0xB0` byte `[7]` (see quirk) | `0xB2 <0/1>` | yes | `0x00` (off), `0x01` (on); `0xB0` byte `[7]` remained `0x00` after `0xB2 0x01` + `0x09` |
| Bluetooth call attenuation | `0xB0` byte `[8]` (**single source**) | `0xB3 <mode>` | yes | `0x00` (do nothing), `0x01` (-12 dB), `0x02` (mute game audio); updated live in `0xB0` |
| Microphone volume | `0x20` byte `[1]` (**single source**) | `0x37 <level>` | yes | `0x03`, `0x07` captured; HeadsetControl [S5] lists `0..=7` (8 levels) |
| Sidetone | `0x20` byte `[2]` | `0x39 <level>` | yes | `0x00` (off), `0x02` (medium) captured; GG shows Off / Low / Medium / High (`0x00..=0x03`) |
| Volume limiter | `0x20` byte `[3]` (**single source**) | `0x3A <0/1>` | yes | `0x00` (off), `0x01` (on); see open question about post-power-cycle readback |
| 2.4 GHz audio EQ | `0xA6 0x00`, `0x32 0x00` | `0xA7 0x00`, `0x33 0x00`, `0x27` | yes | 10 × 6-byte band records + ASCII preset name (**single source** [S4]) |
| Bluetooth audio EQ | `0xA6 0x01`, `0x32 0x01` | `0xA7 0x01`, `0x33 0x01`, `0x27` | yes | 10 × 6-byte band records + ASCII preset name (**single source** [S4]) |
| Microphone EQ | `0xA6 0x02`, `0x32 0x02` | `0xA7 0x02`, `0x33 0x02`, `0x27` | yes | 10 × 6-byte band records + ASCII preset name (**single source** [S4]) |

### Commands

All commands are sent on `ep=0x00` (`wIndex=3`); replies arrive on `ep=0x84`
(`MI_03`). Setters produced no reply on `ep=0x84`.

#### Status (`0xB0`)

- Request: `b0 00...`
- Response: `b0 <conn> <battery> <charge> <game> <chat> <bt_state?> <bt_default?> <bt_call> 00...`

| Offset | Size | Meaning | Observed values |
| ------ | ---- | ------- | --------------- |
| `0` | 1 | Command echo | `0xB0` |
| `1` | 1 | Headset link state | `0x02` disconnected / reconnecting, `0x03` connected (**single source** [S4]) |
| `2` | 1 | Battery percentage | `0x2F`–`0x32` (47–50%), matching GG UI; valid only while link state (`byte[1]`) is `0x03` |
| `3` | 1 | Charging state | `0x01` charging (USB-C connected), `0x03` discharging (**single source** [S4]); valid only while link state (`byte[1]`) is `0x03` (see notes) |
| `4` | 1 | ChatMix game level | `0x00..=0x64` (`0..=100`); `0x64` when centered or turned toward Game |
| `5` | 1 | ChatMix chat level | `0x00..=0x64` (`0..=100`); `0x64` when centered or turned toward Chat |
| `6` | 1 | Unknown (possibly BT link state) | always `0x00` in captures (BT button not tested) |
| `7` | 1 | Bluetooth default on power-up (expected) | remained `0x00` even after `0xB2 0x01` + `0x09` |
| `8` | 1 | Bluetooth call attenuation | `0x00` do nothing, `0x01` -12 dB, `0x02` mute game (updated live; **single source** [S4]; see open questions for offline value) |

- Notes:
  - Both ChatMix bytes are `0x64` when the dial is centered. Turning toward
    Game lowers byte `[5]` while byte `[4]` stays `0x64`; turning toward Chat
    lowers byte `[4]` while byte `[5]` stays `0x64`.
  - Two disconnected replies (`byte[1] == 0x02`) were captured after
    switching the headset off: first `b0 02 2f 00 64 64 00 00 01`
    (`byte[2] = 0x2F` 47%, `byte[3] = 0x00`), then while reconnecting
    `b0 02 30 03 64 64` (`byte[2] = 0x30` 48%, `byte[3] = 0x03`). **Battery
    (`byte[2]`) and charging (`byte[3]`) bytes are only valid while link state
    (`byte[1]`) is `0x03`.**
- Source: [S4] (all bytes); [S5] (`byte[2]` battery percentage, `byte[3] = 0x01`
  charging, and `byte[4..=5]` ChatMix only; `byte[1]`, `byte[3] = 0x03` and
  `byte[8]` are **single source**)

#### Firmware version (`0x10`)

- Request: `10 00...`
- Response: `10 <ASCII string> 00...`
  - Observed: `32 2e 33 31 32 2e 32 39 32 2e 33 31 30 30 30 30`
    (`"2.312.292.310000"`).
  - Contains concatenated version strings (`2.31`, `2.29`, `2.31`), matching
    `bcdDevice 0x0231` in the USB device descriptor.
- Source: [S4] (**single source**)

#### Audio and microphone settings read (`0x20`)

- Request: `20 00...`
- Response: `20 <mic_volume> <sidetone> <volume_limiter> 00...`
  - Observed on startup: `20 07 00 01`.
  - Observed after headset power cycle: `20 07 00 00`, followed immediately by
    GG writing `3a 00` (see open questions).
- Source: [S4] (all bytes); [S5] (command `0x20` and `byte[2]` sidetone on
  Gen 2 `0x227E` only; `byte[1]` microphone volume and `byte[3]` volume
  limiter are **single source**)

#### Power and mute LED settings read (`0xA0`)

- Request: `a0 00...`
- Response: `a0 <auto_off_min> <mute_led> <unknown: 3 bytes> 00...`
  - Observed: `a0 1e 02 01 00 ff` (30 min auto-off, medium mute LED).
  - Meaning of trailing bytes `[3..=5]` (`01 00 ff`) is unknown.
- Source: [S4] (**single source**)

#### Equalizer preset name read (`0xA6`) and write (`0xA7`)

- Read request: `a6 <domain> 00...`
- Read response: `a6 <domain> 00 <ASCII preset name> 00...`
- Write request: `a7 <domain> 00 <ASCII preset name> 00...`
- Response to write: none
- Domain byte:
  - `0x00`: 2.4 GHz wireless audio
  - `0x01`: Bluetooth audio
  - `0x02`: microphone
- Notes:
  - Byte `[2]` was `0x00` in every captured read and write.
  - Observed names: `"Flat"` (`46 6c 61 74`), `"#Blud"` (`23 42 6c 75 64`),
    `"Balanced"` (`42 61 6c 61 6e 63 65 64`).
- Source: [S4] (**single source**)

#### Equalizer bands read (`0x32`), write (`0x33`) and post-write command (`0x27`)

- Read request: `32 <domain> 00...`
- Read response: `32 <domain> <10 x 6-byte band records> 00 00` (62 bytes used)
- Write request: `33 <domain> <10 x 6-byte band records> 00 00` (62 bytes used)
- Post-write command: `27 00...`
- Response to write / `0x27`: none

Each 6-byte band record:

| Band offset | Size | Type | Observed values / meaning |
| ----------- | ---- | ---- | ------------------------- |
| `0` | 2 | `u16` LE | Frequency in Hz (`32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000` in `Flat`; `31, 62` on mic startup / `Balanced`; `60, 120, 250, 2000, 6000, 8000, 12000` in `#Blud`; `10000` in the last 3 bands of `#Blud`) |
| `2` | 1 | `u8` | Unknown: `0x00` in the last 3 bands of `#Blud`; `0x01` in all bands of `Flat`, bands 1–7 of `#Blud` and bands 2–9 of `Balanced`; `0x04` in band 1 of `Balanced`; `0x05` in band 10 of `Balanced` (see Open questions) |
| `3` | 1 | `i8`? | `0x00` in every band of `Flat`; observed `0x0A`, `0x14`, `0x1E`, `0x28`, `0x3C`, `0x88`, `0xE2`, `0xEC` in non-flat presets (likely signed gain in tenths of a dB, e.g. `0x88` = -120 matching GG's ±12 dB range; unconfirmed — see Open questions) |
| `4` | 2 | `u16` LE? | Unknown: `86 05` (`0x0586`) in `Flat`, `c3 02` (`0x02C3`) in most `#Blud` and `Balanced` bands, and `e8 03` (`0x03E8`) in band 4 of `#Blud` (see Open questions) |

- Notes:
  - The last 3 bands of `#Blud` were all `10 27 00 00 c3 02`.
  - On startup the microphone EQ read back `31 Hz` / `62 Hz` (`1f 00`, `3e 00`)
    for the first two bands, while restoring `Flat` wrote `32 Hz` / `64 Hz`
    (`20 00`, `40 00`).
  - GG writes a preset using the 4-frame sequence:
    `0xA7` (name) → `0x33` (bands) → `0x27` (unknown role) → `0x09` (see Open
    questions).
  - HeadsetControl [S5] uses a different `0x33` layout (one byte per band, no
    domain byte), so it does not confirm these 6-byte band records.
  - Microphone EQ in GG offered 9 presets: `Flat`, `Balanced`,
    `Broadcast High Pitch`, `Broadcast Low Pitch`, `Clarity High Pitch`,
    `Clarity Low Pitch`, `Deep Voice`, `Less Nasal`, `Walkie Talkie`.
- Source: [S4] (**single source**)

#### Auto-off timer (`0xA3`)

- Request: `a3 <minutes> 00...`
- Response: none
- Observed: `0x0F` (15 min), `0x1E` (30 min). GG UI lists Never, 1, 5, 10, 15,
  30 (default), 45, 60, 75, 90 minutes.
- Source: [S4], [S5]

#### Mute LED brightness (`0xAE`)

- Request: `ae <level> 00...`
- Response: none
- Observed: `0x01` (low), `0x02` (medium), `0x03` (high); HeadsetControl [S5]
  lists `0x00..=0x03` (`0x00` off not yet captured).
- Source: [S4], [S5]

#### Bluetooth default on power-up (`0xB2`)

- Request: `b2 <enabled> 00...`
- Response: none
- Observed: `0x00` (off), `0x01` (on).
- Quirk: `0xB0` byte `[7]` stayed `0x00` even after sending `b2 01` and `09`.
- Source: [S4], [S5]

#### Bluetooth call attenuation (`0xB3`)

- Request: `b3 <mode> 00...`
- Response: none
- Observed: `0x00` (do nothing), `0x01` (-12 dB), `0x02` (mute game audio).
  Reflected immediately in `0xB0` byte `[8]`.
- Source: [S4], [S5]

#### Microphone volume (`0x37`)

- Request: `37 <level> 00...`
- Response: none
- Observed: `0x03`, `0x07`. HeadsetControl [S5] lists `0x00..=0x07`
  (8 levels).
- Source: [S4], [S5]

#### Sidetone (`0x39`)

- Request: `39 <level> 00...`
- Response: none
- Observed: `0x00` (off), `0x02` (medium). GG UI shows four steps: Off, Low,
  Medium, High.
- Source: [S4], [S5]

#### Volume limiter (`0x3A`)

- Request: `3a <enabled> 00...`
- Response: none
- Observed: `0x00` (off), `0x01` (on).
- Source: [S4], [S5]

#### Post-write command (`0x09`)

- Request: `09 00...`
- Response: none
- Notes:
  - GG sends `0x09` after every saved setting change.
  - HeadsetControl [S5] sends `0x09` as a save command after Gen 2 sidetone
    (`00 09`) and after Bluetooth default on power-up (`06 09`).
  - After sending `0x09`, GG waited roughly 2.5–3.5 s before clearing the save
    button.
  - Whether `0x09` actually persists every setting across power cycles on
    `1038:22A1` is not yet verified (see Open questions).
- Source: [S4], [S5]

### Notifications (`MI_05`, `0xFF00:0x0001`, `ep=0x86`)

| Event byte | Format | Meaning | Observed values |
| ---------- | ------ | ------- | --------------- |
| `0x45` | `45 <game> <chat>` | ChatMix dial moved | `0x00..=0x64` per byte; `45 64 64` centered (minor idle jitter `63`/`64` seen) |
| `0x52` | `52 00 <muted>` | Microphone mute toggled on headset | `0x00` unmuted, `0x01` muted |
| `0xB7` | `b7 <percent>` | Battery level changed | `0x2F` (47%), `0x31` (49%), `0x32` (50%) |
| `0xB9` | `b9 <state>` | Headset link state changed | `0x02` disconnected, `0x03` connected |
| `0xBB` | `bb <state>` | Charging state changed | `0x01` charging (USB-C plugged in), `0x03` discharging (unplugged) |

Source: [S4] (**single source**)

### Decisions (Arctis Nova 7)

- Only USB traffic from our own device, the device's answers, and public
  open-source references were used. Nothing was taken from the vendor
  application's code, files or logs.
- Persistence across power cycles has not yet been confirmed for each setting
  (see Open questions). A future driver should wait for that test before
  deciding which settings rely on onboard memory versus resending on
  reconnect.
- Because `MI_05` (`ep=0x86`) pushes battery, charging, connection, mic mute and
  ChatMix updates without polling, a future driver does not need background
  polling (matching CONTRIBUTING.md "Stay light").

### Open questions (Arctis Nova 7)

Observed or referenced elsewhere but not yet confirmed by capture. Never send
unconfirmed setters to a device.

- **Setting persistence across power cycles:** GG sends `0x09` after every
  saved change, but persistence has not yet been tested per setting (change in
  GG → close GG completely → switch the headset off and on → record GG startup
  to see what the headset first reports). In particular, volume limiter
  (`0x20` byte `[3]`) read back as `0` after a power cycle even though `3a 01`
  + `09` had been sent earlier, and GG immediately wrote `3a 00`.
- Bluetooth power/link notifications and `0xB0` byte `[6]` were not captured
  because the Bluetooth button test was skipped.
- `0xB0` byte `[7]` remained `0x00` after writing `b2 01` and `09`; it is not
  yet known whether Bluetooth default on power-up can be read back reliably
  (or only takes effect after a power cycle).
- `0xB0` byte `[8]` briefly reported `0x01` while the headset was disconnected
  (`b0 02 2f 00 64 64 00 00 01`), even though Bluetooth call attenuation had
  been restored to `0x00`.
- Exact meaning of the remaining fields in each 6-byte `0x32` / `0x33` EQ band
  record: band offset `2` (`0x00`, `0x01`, `0x04`, `0x05`), confirmation of
  band offset `3` scaling (likely signed tenths of a dB), band offsets `4..=5`
  (`0x0586`, `0x02C3`, `0x03E8`), and the exact role of `0x27` between `0x33`
  and `0x09`.
- Meaning of `0xA0` trailing bytes `[3..=5]` (`01 00 ff`), query `0x14`
  (reply `14 ff`), and `0xA6`/`0xA7` byte `[2]` (`0x00`).
- Untested value endpoints: auto-off `0x00` (Never) and other `1..90` values,
  mute LED `0x00` (off), sidetone `0x01` / `0x03`, and microphone volume
  `0x00..=0x02` / `0x04..=0x06` (HeadsetControl [S5] lists `0..=7`).
- Whether `0x09` is required for settings to take effect immediately or only to
  persist them across power cycles.
- Purpose of the 515-byte feature report on `MI_03` (`0xFFC0:0x0001`).
- Whether connecting the headset directly over USB-C exposes a separate HID
  interface or PID.

## Sources

Knowledge, not code: we cite where a fact comes from; we never copy code
from it.

- [S1] Community Apex OLED protocol notes:
  `apex-tux`, <https://github.com/not-jan/apex-tux>, and
  `ss-oled`, <https://github.com/immortal1sm/ss-oled>
  (VID `0x1038`, PID `0x1610`, interface `MI_01` / usage page `0xFFC0`, feature
  report command `0x61`, 640-byte 128×40 bitmap + trailing `0x00`); confirmed
  with our own capture (`confirmed: captures/steelseries-apex-pro.md`). In
  `apex-tux`, SSD1306 page-major packing applies only to Gen 3 keyboards, while
  our capture on `1038:1610` confirmed **row-major** packing.
- [S2] Own hardware captures on wired SteelSeries Apex Pro (`1038:1610`),
  2026-12-21 and 2026-12-22: [captures/steelseries-apex-pro.md](captures/steelseries-apex-pro.md).
- [S3] OpenRGB, <https://gitlab.com/CalcProgrammer1/OpenRGB>,
  `Controllers/SteelSeriesController/SteelSeriesApexBaseController.h` and
  `Controllers/SteelSeriesController/SteelSeriesApexController/SteelSeriesApexController.cpp`
  (read 2026-12-22; direct RGB feature command `0x3A`, onboard restore output
  command `0x3B`, firmware version query `0x90`, key ID list for Gen 1 Apex
  Pro, and `0xA3`/`0x23` brightness support check); confirmed with our own
  capture (`confirmed: captures/steelseries-apex-pro.md`).
- [S4] Own USBPcap captures on SteelSeries Arctis Nova 7 Wireless
  (`1038:22A1`, FW `2.31` / `2.29`), 2026-12-25:
  [captures/steelseries-arctis-nova-7.md](captures/steelseries-arctis-nova-7.md).
- [S5] HeadsetControl, <https://github.com/Sapd/HeadsetControl>,
  `lib/devices/steelseries_arctis_nova_7.hpp` and
  `lib/devices/protocols/steelseries_protocol.hpp` (read 2026-12-25; PID
  `0x22A1` for post-January-2026 firmware Arctis Nova 7 vs `0x227E` for Gen 2,
  interface 3 / `0xFFC0:0x0001`, status `0xB0` battery % `[2]`, charging `[3]`
  and ChatMix `[4..=5]`, `0x20` read for Gen 2 sidetone `[2]`, `0x37` mic volume
  `0..=7`, `0x39` sidetone `0..=3`, `0x3A` volume limiter, `0xA3` auto-off,
  `0xAE` mute LED `0..=3`, `0xB2` BT default on power-up, `0xB3` BT call
  attenuation `0..=2`, and `0x09` save): confirmed except untested value
  endpoints (`confirmed: captures/steelseries-arctis-nova-7.md`). `[S5]` does
  not contain `0xA0`, `0xA6`/`0xA7`, `0x32`, `0x27` or `MI_05` notifications,
  and uses a different 1-byte-per-band `0x33` equalizer format.
- [S6] RTINGS.com, review of the SteelSeries Apex Pro,
  <https://www.rtings.com/keyboard/reviews/steelseries/apex-pro> (photos seen
  2026-12-26; the keys of the US model).
- [S7] Windows Central, review of the SteelSeries Apex Pro,
  <https://www.windowscentral.com/steelseries-apex-pro-review> (photos seen
  2026-12-26; screen, roller and media key).
