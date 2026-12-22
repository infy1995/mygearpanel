# SteelSeries Apex HID protocol

> For: driver authors. Contains: the facts about the OLED display of SteelSeries Apex keyboards, with sources, and open questions.

The USB HID protocol used by wired SteelSeries Apex keyboards with a 128×40
monochrome OLED display (starting with the Apex Pro, `1038:1610`). Our
knowledge currently covers the volatile OLED framebuffer update, confirmed
both against public reverse-engineering notes and by our own capture on real
hardware.

## Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |
| Apex Pro | wired USB | `0x1038` | `0x1610` | `MI_01`, usage page `0xFFC0`, usage `0x0001` (feature length 643 bytes) |

Vendor application process names observed on Windows (`SteelSeries GG`):
`SteelSeriesGG.exe`, `SteelSeriesEngine.exe`, `SteelSeriesGGClient.exe`,
`SteelSeriesPrism.exe`.

## Report format

Windows HID collection `MI_01` (`0xFFC0:0x0001`) declares unnumbered reports
(`report ID 0x00`), so Windows prefixes every report buffer with a leading
`0x00` report ID byte (`input=65`, `output=65`, `feature=643`).

### OLED feature report (`643` bytes on Windows)

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 1 | Windows HID report ID (`0x00`) |
| `1` | 1 | Command byte `0x61` (draw OLED bitmap) |
| `2..642` | 640 | 128×40 monochrome pixel bitmap (1 bit per pixel, `1` = lit) |
| `642` | 1 | Trailing zero byte (`0x00`) |

## Commands

### OLED frame update (`0x61`)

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

## Open questions

- Direct per-key RGB lighting and global brightness commands on `1038:1610`
  (tracked in `#41`; not sent yet).
- OmniPoint actuation depth commands on `1038:1610` (tracked in `#42`;
  public notes mostly cover newer TKL/Gen 3 models, so a real USB capture is
  needed before sending any setter).
- Interface `MI_04` (`0xFFC1:0x0001`, `input=65`, `output=0`, `feature=0`):
  observed during enumeration; unused.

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
- [S2] Own hardware capture on wired SteelSeries Apex Pro (`1038:1610`),
  2026-12-21: [captures/steelseries-apex-pro.md](captures/steelseries-apex-pro.md).
