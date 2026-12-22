# SteelSeries Apex Pro: recorded traffic

> For: driver authors who need real bytes. Contains: requests and replies recorded from an Apex Pro.

Raw request and reply bytes recorded from one real wired SteelSeries Apex Pro
(`1038:1610`). Meaning and sources: [steelseries.md](../steelseries.md). Tests
copy bytes from here as arrays, with a `// capture:` comment naming the entry.

- Date: 2026-12-21
- Tool: `omnigear hid list`, `omnigear hid caps`, `omnigear hid feature` (`MI_01`, usage page `0xFFC0`, usage `0x0001`)
- Connection: wired USB (`1038:1610`)
- Firmware: factory firmware on the owner's keyboard (no firmware version read command sent yet)
- Software running alongside: none (SteelSeries GG fully closed before sending any feature report)
- Requests sent: read-only HID capability query (`HidP_GetCaps`), then two volatile OLED feature reports (top-bar orientation pattern and all-zero clear)

## HID interfaces and capabilities

Read-only enumeration (`omnigear hid list` and `omnigear hid caps`) of vendor collections on `1038:1610`:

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
