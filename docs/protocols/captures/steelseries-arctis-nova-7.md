# SteelSeries Arctis Nova 7 Wireless: recorded traffic

> For: driver authors who need real bytes. Contains: requests, replies and notifications recorded from an Arctis Nova 7 Wireless.

Raw request, reply and notification bytes recorded from one real SteelSeries
Arctis Nova 7 Wireless (`1038:22A1`). Meaning and sources:
[steelseries.md](../steelseries.md). Tests copy bytes from here as arrays,
with a `// capture:` comment naming the entry.

- Date: 2026-12-25
- Tool: USBPcap 1.5.4.0 (capturing only the wireless transmitter device on its root hub, `--devices 1`); `mygearpanel-cli hid list` and `mygearpanel-cli hid caps` for read-only HID collection enumeration
- Connection: USB wireless transmitter (`1038:22A1`), interface 3 (`MI_03`, `0xFFC0:0x0001`, `ep=0x84` IN) for commands and replies, and interface 5 (`MI_05`, `0xFF00:0x0001`, `ep=0x86` IN) for unsolicited notifications
- Firmware: `2.31` / `2.29` / `2.31` (`bcdDevice 0x0231`; read via `0x10` as ASCII `"2.312.292.310000"`)
- Software running alongside: SteelSeries GG; it sent every request below
- Requests sent: reads, and writes of the settings named below; every value was restored afterwards, except the first two microphone EQ bands (31 and 62 Hz at startup, 32 and 64 Hz after restoring `Flat`)
- Privacy: no serial numbers or device MAC addresses appeared in the captured HID reports; USB string descriptors are omitted

## Bytes

Every host request is a 64-byte HID Output Report sent via USB control
transfer `SET_REPORT` (`bmRequestType=0x21`, `bRequest=0x09`,
`wValue=0x0200`, `wIndex=3`, `wLength=64`). Every reply (`ep=0x84`) and
notification (`ep=0x86`) is a 64-byte Interrupt IN report. Trailing `00`
padding is omitted below. On Windows HID APIs (`WriteFile` / `ReadFile`) each
report buffer includes a leading `0x00` report ID byte (65 bytes total).

## HID interfaces and capabilities

Read-only enumeration (`mygearpanel-cli hid list` and `mygearpanel-cli hid caps`)
and USB descriptor endpoints on `1038:22A1`:

```text
1038:22a1 ffc0:0001 MI_03 (ep=0x84 IN, wMaxPacketSize=64)
input=65 output=65 feature=515

1038:22a1 ff00:0001 MI_05 (ep=0x86 IN, wMaxPacketSize=64)
input=65 output=65 feature=0

1038:22a1 000c:0001 MI_04 (ep=0x85 IN, wMaxPacketSize=4)
input=5 output=0 feature=0
```

## Startup readback

Status (`b0`), headset on, 48% shown in GG, discharging, ChatMix centered:

```text
> b0
< b0 03 30 03 64 64
```

Firmware version (`10`):

```text
> 10
< 10 32 2e 33 31 32 2e 32 39 32 2e 33 31 30 30 30 30
```

Unknown query (`14`):

```text
> 14
< 14 ff
```

Equalizer preset name, 2.4 GHz audio (`a6 00`, `"Flat"`):

```text
> a6 00
< a6 00 00 46 6c 61 74
```

Equalizer preset name, Bluetooth audio (`a6 01`, `"Flat"`):

```text
> a6 01
< a6 01 00 46 6c 61 74
```

Equalizer preset name, microphone (`a6 02`, `"Flat"`):

```text
> a6 02
< a6 02 00 46 6c 61 74
```

Equalizer bands, 2.4 GHz audio (`32 00`):

```text
> 32 00
< 32 00 20 00 01 00 86 05 40 00 01 00 86 05 7d 00 01 00 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
```

Equalizer bands, Bluetooth audio (`32 01`):

```text
> 32 01
< 32 01 20 00 01 00 86 05 40 00 01 00 86 05 7d 00 01 00 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
```

Equalizer bands, microphone (`32 02`):

```text
> 32 02
< 32 02 1f 00 01 00 86 05 3e 00 01 00 86 05 7d 00 01 00 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
```

Audio and microphone settings (`20`):

```text
> 20
< 20 07 00 01
```

Power and mute LED settings (`a0`):

```text
> a0
< a0 1e 02 01 00 ff
```

## Power, charging and battery notifications

Battery drop from 48% to 47%, followed by status poll:

```text
< [ep=0x86] b7 2f
> b0
< b0 03 2f 03 64 64
```

Headset switched off, followed by two status polls:

```text
< [ep=0x86] b9 02
> b0
< b0 02 2f 00 64 64 00 00 01
> b0
< b0 02 30 03 64 64
```

Headset switched on, followed by audio/mic readback and host write:

```text
< [ep=0x86] b9 03
> 20
< 20 07 00 00
> 3a 00
```

USB-C charging cable plugged in:

```text
< [ep=0x86] bb 01
< [ep=0x86] b7 32
> b0
< b0 03 32 01 64 64
```

USB-C charging cable unplugged, then battery drop to 49% (shown in GG):

```text
< [ep=0x86] bb 03
> b0
< b0 03 32 03 64 64
< [ep=0x86] b7 31
> b0
< b0 03 31 03 64 64
```

## Headset controls

Microphone muted on the headset:

```text
< [ep=0x86] 52 00 01
```

Microphone unmuted on the headset:

```text
< [ep=0x86] 52 00 00
```

ChatMix dial centered:

```text
< [ep=0x86] 45 64 64
```

ChatMix dial turned toward Game (samples):

```text
< [ep=0x86] 45 64 63
< [ep=0x86] 45 64 45
< [ep=0x86] 45 64 27
< [ep=0x86] 45 64 06
< [ep=0x86] 45 64 01
```

ChatMix dial turned toward Chat (samples) and status poll readback:

```text
< [ep=0x86] 45 5a 64
< [ep=0x86] 45 43 64
< [ep=0x86] 45 00 64
< [ep=0x86] 45 0c 64
> b0
< b0 03 2f 03 0c 64
```

## Settings writes

All writes were sent on `ep=0x00` (`wIndex=3`) with no reply on `ep=0x84`
unless shown below.

Auto-off set to 15 min, then restored to 30 min:

```text
> a3 0f
> 09
> a3 1e
> 09
```

Mute LED brightness set to low, high, then restored to medium:

```text
> ae 01
> 09
> ae 03
> 09
> ae 02
> 09
```

Bluetooth default on power-up enabled (followed by status poll), then restored to off:

```text
> b2 01
> 09
> b0
< b0 03 2f 03 64 64
> b2 00
> 09
```

Bluetooth call attenuation set to -12 dB, mute game audio, then restored to do nothing (each followed by status poll):

```text
> b3 01
> 09
> b0
< b0 03 2f 03 64 64 00 00 01
> b3 02
> 09
> b0
< b0 03 2f 03 64 64 00 00 02
> b3 00
> 09
> b0
< b0 03 2f 03 64 64 00 00 00
```

Microphone volume set to 3, then restored to 7:

```text
> 37 03
> 09
> 37 07
> 09
```

Sidetone set to medium, then restored to off:

```text
> 39 02
> 09
> 39 00
> 09
```

Volume limiter set to off, then restored to on:

```text
> 3a 00
> 09
> 3a 01
> 09
```

Equalizer, 2.4 GHz audio, preset `#Blud`:

```text
> a7 00 00 23 42 6c 75 64
> 33 00 3c 00 01 3c c3 02 78 00 01 1e c3 02 fa 00 01 0a c3 02 d0 07 01 14 e8 03 70 17 01 14 c3 02 40 1f 01 14 c3 02 e0 2e 01 28 c3 02 10 27 00 00 c3 02 10 27 00 00 c3 02 10 27 00 00 c3 02
> 27
> 09
```

Equalizer, 2.4 GHz audio, restored to `Flat`:

```text
> a7 00 00 46 6c 61 74
> 33 00 20 00 01 00 86 05 40 00 01 00 86 05 7d 00 01 00 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
> 27
> 09
```

Equalizer, Bluetooth audio, preset `#Blud`:

```text
> a7 01 00 23 42 6c 75 64
> 33 01 3c 00 01 3c c3 02 78 00 01 1e c3 02 fa 00 01 0a c3 02 d0 07 01 14 e8 03 70 17 01 14 c3 02 40 1f 01 14 c3 02 e0 2e 01 28 c3 02 10 27 00 00 c3 02 10 27 00 00 c3 02 10 27 00 00 c3 02
> 27
> 09
```

Equalizer, Bluetooth audio, restored to `Flat`:

```text
> a7 01 00 46 6c 61 74
> 33 01 20 00 01 00 86 05 40 00 01 00 86 05 7d 00 01 00 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
> 27
> 09
```

Equalizer, microphone, preset `Balanced`:

```text
> a7 02 00 42 61 6c 61 6e 63 65 64
> 33 02 1f 00 04 88 c3 02 3e 00 01 00 c3 02 7d 00 01 00 c3 02 fa 00 01 e2 c3 02 f4 01 01 ec c3 02 e8 03 01 00 c3 02 d0 07 01 14 c3 02 a0 0f 01 1e c3 02 40 1f 01 0a c3 02 80 3e 05 00 c3 02
> 27
> 09
```

Equalizer, microphone, restored to `Flat`:

```text
> a7 02 00 46 6c 61 74
> 33 02 20 00 01 00 86 05 40 00 01 00 86 05 7d 00 01 00 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
> 27
> 09
```

## Persistence test

Recorded 2026-12-26 with read-only HID queries on `MI_03` (`0xFFC0:0x0001`)
after changing all settings in SteelSeries GG, clicking Save, and closing GG
completely.

After saving and closing GG:

```text
> b0
< b0 03 64 03 64 64 00 01 01
> 20
< 20 04 02 00
> a0
< a0 0f 03 01 00 ff
```

After switching the headset off (~5 s) and back on, and again after unplugging
and replugging the USB transmitter (GG still closed; `0xB0` byte `[6]` changed
from `0x00` to `0x02` as Bluetooth powered on by default):

```text
> b0
< b0 03 64 03 64 64 02 01 01
> 20
< 20 04 02 00
> a0
< a0 0f 03 01 00 ff
```

After setting microphone volume (`0x37 0x07`), sidetone (`0x39 0x01`), and
auto-off Never (`0xA3 0x00`) with `0x09` from MyGearPanel:

```text
> 20
< 20 07 01 01
> a0
< a0 00 03 01 00 ff
```

Direct write-and-readback verification on `MI_03` (`0xB2 0x01` immediate
readback, restore `0xB2 0x00`, and `0xAE 0x00` mute LED off):

```text
> b2 01
> 09
> b0
< b0 03 5d 03 64 64 00 01 00
> b2 00
> 09
> b0
< b0 03 5d 03 64 64 00 00 00
> ae 00
> 09
> a0
< a0 14 00 01 00 ff
```

### Microphone mute readback (`0xB0` byte `[9]`) and volume limiter power-cycle check (2026-12-27)

Direct readback on `MI_03` (`1038:22A1`, GG closed) before muting (unmuted,
volume limiter on):

```text
> b0
< b0 03 57 03 64 64 00 00 01 00
> 20
< 20 07 00 01
> a0
< a0 00 03 01 00 ff
```

After pressing the microphone mute button on the headset (muted, LED on;
`0xB0` byte `[9]` changed from `0x00` to `0x01`, while `0x20` and `0xA0` stayed
unchanged):

```text
> b0
< b0 03 57 03 64 64 00 00 01 01
> 20
< 20 07 00 01
> a0
< a0 00 03 01 00 ff
```

After unmuting the microphone and switching the headset off and back on
(`0xB0` byte `[9]` returned to `0x00`; `0x20` byte `[3]` stayed `0x01`,
confirming volume limiter persists across power cycles):

```text
> b0
< b0 03 57 03 64 64 00 00 01 00
> 20
< 20 07 00 01
> a0
< a0 00 03 01 00 ff
```

### Custom equalizer band capture (2026-12-27)

Direct readback on `MI_03` (`1038:22A1`, GG closed) after editing 2.4 GHz
equalizer bands in GG starting from `Flat` (band 1 = `+6.0 dB`, band 2 =
`-6.0 dB`, band 3 = `+12.0 dB`, band 4 = `+0.1 dB`), clicking Save, and closing
GG:

```text
> a6 00
< a6 00 01 46 6c 61 74 20 65 64 69 74 65 64
> 32 00
< 32 00 21 00 01 3c 86 05 42 00 01 c4 86 05 7c 00 01 78 86 05 f9 00 01 01 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
```

Confirms `0xA6`/`0xA7` byte `[2] = 0x01` for an edited preset (`"Flat edited"`)
and `band[3]` as signed `i8` gain in tenths of a dB (`0x3c` = +60, `0xc4` = -60,
`0x78` = +120, `0x01` = +1).

After writing custom equalizer bands from MyGearPanel (`a7 <domain> 01 "Custom"`
→ `33 <domain> ...` → `27` → `09`) for both 2.4 GHz audio and microphone (setting
all bands to `0.0 dB` while preserving each band's existing frequency, type, and
Q bytes), followed by direct readback on `MI_03`:

```text
> a7 00 01 43 75 73 74 6f 6d
> 33 00 21 00 01 00 86 05 42 00 01 00 86 05 7c 00 01 00 86 05 f9 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
> 27
> 09
> a6 00
< a6 00 01 43 75 73 74 6f 6d
> 32 00
< 32 00 21 00 01 00 86 05 42 00 01 00 86 05 7c 00 01 00 86 05 f9 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05

> a7 02 01 43 75 73 74 6f 6d
> 33 02 1f 00 04 00 c3 02 3e 00 01 00 c3 02 7d 00 01 00 c3 02 fa 00 01 00 c3 02 f4 01 01 00 c3 02 e8 03 01 00 c3 02 d0 07 01 00 c3 02 a0 0f 01 00 c3 02 40 1f 01 00 c3 02 80 3e 05 00 c3 02
> 27
> 09
> a6 02
< a6 02 01 43 75 73 74 6f 6d
> 32 02
< 32 02 1f 00 04 00 c3 02 3e 00 01 00 c3 02 7d 00 01 00 c3 02 fa 00 01 00 c3 02 f4 01 01 00 c3 02 e8 03 01 00 c3 02 d0 07 01 00 c3 02 a0 0f 01 00 c3 02 40 1f 01 00 c3 02 80 3e 05 00 c3 02
```

### Built-in equalizer presets (2026-12-27)

Direct readback on `MI_03` (`1038:22A1`) after saving each preset in GG:

2.4 GHz audio, `Bass Boost`:

```text
> a6 00
< a6 00 00 42 61 73 73 20 42 6f 6f 73 74
> 32 00
< 32 00 20 00 04 23 86 05 40 00 01 37 86 05 7d 00 01 28 86 05 fa 00 01 0a 86 05 f4 01 01 f1 86 05 e8 03 01 f1 86 05 d0 07 01 f6 86 05 a0 0f 01 f6 86 05 40 1f 01 f6 86 05 80 3e 05 f6 86 05
```

2.4 GHz audio, `Smiley`:

```text
> a6 00
< a6 00 00 53 6d 69 6c 65 79
> 32 00
< 32 00 20 00 04 1e 86 05 40 00 01 23 86 05 7d 00 01 0f 86 05 fa 00 01 f1 86 05 f4 01 01 d8 86 05 e8 03 01 d8 86 05 d0 07 01 e7 86 05 a0 0f 01 0f 86 05 40 1f 01 1e 86 05 80 3e 05 28 86 05
```

2.4 GHz audio, `Focus`:

```text
> a6 00
< a6 00 00 46 6f 63 75 73
> 32 00
< 32 00 20 00 04 ce 86 05 40 00 01 dd 86 05 7d 00 01 f6 86 05 fa 00 01 dd 86 05 f4 01 01 e7 86 05 e8 03 01 28 86 05 d0 07 01 3c 86 05 a0 0f 01 23 86 05 40 1f 01 dd 86 05 80 3e 05 00 86 05
```

Microphone, `Deep Voice`:

```text
> a6 02
< a6 02 00 44 65 65 70 20 56 6f 69 63 65
> 32 02
< 32 02 1f 00 04 88 c3 02 3e 00 01 28 c3 02 7d 00 01 28 c3 02 fa 00 01 1e c3 02 f4 01 01 00 c3 02 e8 03 01 e2 c3 02 d0 07 01 f6 c3 02 a0 0f 01 00 c3 02 40 1f 01 00 c3 02 80 3e 05 00 c3 02
```

Microphone, `Clarity High Pitch`:

```text
> a6 02
< a6 02 00 43 6c 61 72 69 74 79 20 48 69 67 68 20 50 69 74 63 68
> 32 02
< 32 02 1f 00 04 88 c3 02 3e 00 01 88 c3 02 7d 00 01 d8 c3 02 fa 00 01 d8 c3 02 f4 01 01 00 c3 02 e8 03 01 00 c3 02 d0 07 01 1e c3 02 a0 0f 01 28 c3 02 40 1f 01 28 c3 02 80 3e 05 28 c3 02
```

### Deferred save (`0x09`) and live update checks (2026-12-27)

Recorded on `1038:22A1` (FW `2.31` / `2.29` / `2.31`) over `MI_03` (`0xFFC0:0x0001`)
with audio playing and no vendor software running.

1. Baseline readback:

```text
> b0
< b0 03 4a 03 64 64 00 00 00 00
> 20
< 20 07 00 01
> a6 00
< a6 00 00 46 6c 61 74
> 32 00
< 32 00 20 00 01 00 86 05 40 00 01 00 86 05 7d 00 01 00 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 00 86 05 d0 07 01 00 86 05 a0 0f 01 00 86 05 40 1f 01 00 86 05 80 3e 01 00 86 05
```

2. Equalizer writes without `0x09` (readback immediately returns the new values;
   all changes take effect immediately in audio with no crackle):

```text
# Bass Boost via 0xA7 + 0x33 without 0x27 and without 0x09 (no crackle)
> a7 00 00 42 61 73 73 20 42 6f 6f 73 74
> 33 00 20 00 04 23 86 05 40 00 01 37 86 05 7d 00 01 28 86 05 fa 00 01 0a 86 05 f4 01 01 f1 86 05 e8 03 01 f1 86 05 d0 07 01 f6 86 05 a0 0f 01 f6 86 05 40 1f 01 f6 86 05 80 3e 05 f6 86 05
> a6 00
< a6 00 00 42 61 73 73 20 42 6f 6f 73 74
> 32 00
< 32 00 20 00 04 23 86 05 40 00 01 37 86 05 7d 00 01 28 86 05 fa 00 01 0a 86 05 f4 01 01 f1 86 05 e8 03 01 f1 86 05 d0 07 01 f6 86 05 a0 0f 01 f6 86 05 40 1f 01 f6 86 05 80 3e 05 f6 86 05

# 0x27 alone without 0x09 (no crackle)
> 27

# Focus via 0xA7 + 0x33 + 0x27 without 0x09 (immediate audible change, no crackle)
> a7 00 00 46 6f 63 75 73
> 33 00 20 00 04 ce 86 05 40 00 01 dd 86 05 7d 00 01 f6 86 05 fa 00 01 dd 86 05 f4 01 01 e7 86 05 e8 03 01 28 86 05 d0 07 01 3c 86 05 a0 0f 01 23 86 05 40 1f 01 dd 86 05 80 3e 05 00 86 05
> 27

# Extreme curve (+12 dB low, -12 dB high) via 0x33 alone without 0x27 or 0x09 (immediate audible change, no crackle)
> 33 00 20 00 04 78 86 05 40 00 01 78 86 05 7d 00 01 78 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 88 86 05 d0 07 01 88 86 05 a0 0f 01 88 86 05 40 1f 01 88 86 05 80 3e 05 88 86 05
```

3. Audio/microphone setters without `0x09` (immediate audible effect, immediate
   readback, no crackle), followed by one `0x09` and a headset power cycle (all
   changes persisted):

```text
> 3a 00
> 39 03
> 37 03
> 20
< 20 03 03 00
> 09

# After switching headset off and back on:
> 20
< 20 03 03 00
> a6 00
< a6 00 00 46 6f 63 75 73
> 32 00
< 32 00 20 00 04 78 86 05 40 00 01 78 86 05 7d 00 01 78 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 88 86 05 d0 07 01 88 86 05 a0 0f 01 88 86 05 40 1f 01 88 86 05 80 3e 05 88 86 05
```

4. Unsaved changes without `0x09` across a headset power cycle (all reverted to
   the last `0x09`-saved values):

```text
# Sent Bass Boost (0xA7 + 0x33 + 0x27) and 0x3A 01, 0x39 00, 0x37 07 without 0x09
> 20
< 20 07 00 01
> a6 00
< a6 00 00 42 61 73 73 20 42 6f 6f 73 74

# After switching headset off and back on:
> 20
< 20 03 03 00
> a6 00
< a6 00 00 46 6f 63 75 73
> 32 00
< 32 00 20 00 04 78 86 05 40 00 01 78 86 05 7d 00 01 78 86 05 fa 00 01 00 86 05 f4 01 01 00 86 05 e8 03 01 88 86 05 d0 07 01 88 86 05 a0 0f 01 88 86 05 40 1f 01 88 86 05 80 3e 05 88 86 05
```

5. Crackle isolation while audio is playing:
   - 6x alternating `Bass Boost` / `Focus` via `0xA7` + `0x33` + `0x27` (400 ms
     apart, without `0x09`): zero crackles.
   - 6x `0x09` alone (500 ms apart) right after dirty unsaved changes: crackled
     once on the first `0x09`, none on the five subsequent identical `0x09`
     calls.

6. Auto-off (`0xA3`), mute LED (`0xAE`), and Bluetooth settings (`0xB2`, `0xB3`)
   without `0x09`:

```text
# Baseline:
> a0
< a0 14 03 01 00 ff
> b0
< b0 03 49 03 64 64 00 00 00 00

# Write without 0x09, read back before 0x09, then send 0x09 once:
> a3 0f
> ae 01
> b2 01
> b3 01
> a0
< a0 0f 01 01 00 ff
> b0
< b0 03 49 03 64 64 00 01 01 00
> 09

# After power cycle 1 (all persisted):
> a0
< a0 0f 01 01 00 ff
> b0
< b0 03 4a 03 64 64 02 01 01 00

# Write baseline values without 0x09, then power cycle 2 (all four already persisted without 0x09):
> a3 14
> ae 03
> b2 00
> b3 00
> a0
< a0 14 03 01 00 ff
> b0
< b0 03 4a 03 64 64 02 00 00 00

# After power cycle 2:
> a0
< a0 14 03 01 00 ff
> b0
< b0 03 49 03 64 64 02 00 00 00
```
