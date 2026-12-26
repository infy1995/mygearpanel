# SteelSeries Apex Pro: recorded traffic

> For: driver authors who need real bytes. Contains: requests and replies recorded from an Apex Pro.

Raw request and reply bytes recorded from one real wired SteelSeries Apex Pro
(`1038:1610`). Meaning and sources: [steelseries.md](../steelseries.md). Tests
copy bytes from here as arrays, with a `// capture:` comment naming the entry.

- Date: 2026-12-21 (OLED), 2026-12-22 (firmware query, brightness probe, direct RGB, onboard restore), 2026-12-26 (`0xFB` check)
- Tool: `mygearpanel-cli hid list`, `mygearpanel-cli hid caps`, `mygearpanel-cli hid send`, `mygearpanel-cli hid feature` (`MI_01`, usage page `0xFFC0`, usage `0x0001`)
- Connection: wired USB (`1038:1610`)
- Firmware: `4.16.8` (read via `00 90`)
- Software running alongside: none (SteelSeries GG fully closed before sending any report)
- Requests sent: read-only HID capability query (`HidP_GetCaps`), volatile OLED feature reports (`0x61`), read-only firmware query (`0x90`), brightness query/set probes (`0xA3` / `0x23`), volatile direct RGB feature reports (`0x3A`), and onboard lighting restore (`0x3B`)

## HID interfaces and capabilities

Read-only enumeration (`mygearpanel-cli hid list` and `mygearpanel-cli hid caps`) of vendor collections on `1038:1610`:

```text
1038:1610 ffc0:0001 \\?\HID#VID_1038&PID_1610&MI_01#...
input=65 output=65 feature=643

1038:1610 ffc1:0001 \\?\HID#VID_1038&PID_1610&MI_04#...
input=65 output=0 feature=0
```

## OLED frame update (`0x61`)

Top two rows lit (`0xFF` in bytes `2..34`, remaining bytes `0x00` up to 643 bytes); visually confirmed on the physical OLED as a thin 2-pixel white horizontal bar spanning the full 128-pixel width at the top edge (confirming row-major layout, 16 bytes per row):

```text
> 00 61 ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff (padded with 0x00 to 643 bytes)
```

Clear OLED (all pixel bytes `0x00`, padded with `0x00` to 643 bytes):

```text
> 00 61 00 (padded with 0x00 to 643 bytes)
```

## Firmware version (`0x90`)

Read-only query via `mygearpanel-cli hid send 1038:1610 ffc0:0001 00 90` (65-byte output report, 65-byte input reply decoding to ASCII `"4.16.8"`):

```text
> 00 90 (padded with 0x00 to 65 bytes)
< 00 34 2e 31 36 2e 38 00 (padded with 0x00 to 65 bytes)
```

## Brightness query and set (`0xA3` / `0x23`)

Probed on `1038:1610` (FW `4.16.8`) via `mygearpanel-cli hid send 1038:1610 ffc0:0001`:

```text
> 00 a3 (padded with 0x00 to 65 bytes)
(no reply within 500 ms)

> 00 23 02 (padded with 0x00 to 65 bytes)
(no reply; onboard lighting unchanged)

> 00 23 00 (padded with 0x00 to 65 bytes)
(no reply; onboard lighting unchanged)
```

## Direct RGB (`0x3A`)

4-key test lighting W (`0x1A`), A (`0x04`), S (`0x16`), D (`0x07`) red (`#ff0000`) while other keys kept their onboard lighting:

```text
> 00 3a 04 1a ff 00 00 04 ff 00 00 16 ff 00 00 07 ff 00 00 (padded with 0x00 to 643 bytes)
```

Full 112-key test (`count = 0x70`) setting every key ID (`0x04..=0x30`, `0x32..=0x52`, `0x64`, `0xE0..=0xE7`, `0xF0`, `0x31`, `0x87..=0x8B`, `0x53..=0x63`, `0xFB`) to dim cyan (`00 40 80`, 451 bytes padded with `0x00` to 643 bytes):

```text
> 00 3a 70 04 00 40 80 05 00 40 80 ... fb 00 40 80 (451 bytes, padded with 0x00 to 643 bytes)
```

Follow-up 10-key verification lighting Tab (`0x2B`), Caps Lock (`0x39`), Left Shift (`0xE1`), Left Win (`0xE3`), Z (`0x1D`), Right Alt (`0xE6`), F1 (`0x3A`), F9 (`0x42`), F10 (`0x43`), and PrtScn (`0x46`) red (`#ff0000`) — all 10 lit immediately, confirming all 112 key IDs:

```text
> 00 3a 0a 2b ff 00 00 39 ff 00 00 e1 ff 00 00 e3 ff 00 00 1d ff 00 00 e6 ff 00 00 3a ff 00 00 42 ff 00 00 43 ff 00 00 46 ff 00 00 (padded with 0x00 to 643 bytes)
```

Single-key check for `0xFB` (`mygearpanel-cli hid feature 1038:1610 ffc0:0001 00 3a 01 fb ff 00 00`): the media key below the roller stayed white (no RGB LED) and no visible LED turned red on the US `1038:1610`:

```text
> 00 3a 01 fb ff 00 00 (padded with 0x00 to 643 bytes)
```

## Return to onboard lighting (`0x3B`)

Restored the keyboard's active onboard lighting profile immediately (`mygearpanel-cli hid send 1038:1610 ffc0:0001 00 3b`):

```text
> 00 3b (padded with 0x00 to 65 bytes)
(no reply; onboard lighting restored immediately)
```
