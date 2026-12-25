# Corsair K100 RGB: recorded traffic

> For: driver authors who need real bytes. Contains: requests and replies recorded from a K100 RGB.

Bytes recorded from one real K100 RGB (`1B1C:1B7D`). Meaning and sources:
[corsair.md](../corsair.md). Tests copy bytes from here as arrays, with a
`// capture:` comment naming the entry.

- Date: 2026-12-25
- Tool: USBPcap, limited to the USB address of the keyboard
- Connection: cable
- Firmware: `0.32.262`
- Software running alongside: iCUE 5, which sent every request below. The
  settings were changed one at a time in its window; MyGearPanel sent nothing.
- Left out: everything of the keyboard interface (`MI_00`), the keys of the
  owner's typing, the profile files iCUE reads from the keyboard, and
  the colours of effects. No serial number was read.

`>` is a request to the control collection, `<` its reply, `!` a report of the
events collection. The recording has no report ID; the leading `00` that
Windows adds is written here so that the offsets match the notes. Requests and
replies are padded with `00` to 1025 bytes, events to 65 bytes.

## Start and end of computer control

iCUE starts. It reads who is in control, takes over and reads the settings:

```text
> 00 08 02 03
< 00 00 02 00 01
> 00 08 01 03 00 02
< 00 00 01
> 00 08 02 13
< 00 00 02 00 00 20 06 01
> 00 08 02 01
< 00 00 02 00 07
> 00 08 02 02
< 00 00 02 00 98 03
> 00 08 02 41
< 00 00 02 00 01
> 00 08 02 4a
< 00 00 02 00 01
> 00 08 02 45
< 00 00 02
```

A property the keyboard does not have (status `05`, then old bytes):

```text
> 00 08 02 5a
< 00 00 02 05 2d 3e 01
```

The firmware reads the same before the takeover, while the keyboard controls
itself. iCUE quits with one request:

```text
> 00 08 01 03 00 01
< 00 00 01
```

## Keep alive

```text
> 00 08 12
< 00 00 12
```

## Polling rate

125, 250, 500, 1000, 2000, 4000 and 8000 Hz were chosen; 125 and 8000 Hz:

```text
> 00 08 01 01 00 01
< 00 00 01
> 00 08 01 01 00 07
< 00 00 01
```

The keyboard then leaves the USB bus and comes back with a new address.

## Brightness

44 %, 0 %, 92 % and 100 %, each followed by the same value for `6d`:

```text
> 00 08 01 02 00 b8 01
> 00 08 01 02 00 00 00
> 00 08 01 02 00 98 03
> 00 08 01 02 00 e8 03
< 00 00 01
```

## Lighting

iCUE opens the resource once, right after it took over, and then only writes.
All lights red (the first lights stay dark, see the notes):

```text
> 00 08 0d 01 22
< 00 00 0d
> 00 08 06 01 45 02 00 00 12 00 00 00 00 00 00 00 00 00 00 00 00 00 ff 00 00 ff 00 00 (and so on, 581 data bytes)
< 00 00 06
```

Second layer with the indicators. Shortcut lock just switched on (light `72` in
hex, red), the wheel dark:

```text
> 00 08 0d 00 2e
< 00 00 0d
> 00 08 06 00 48 00 00 00 2b 00 00 00 00 00 00 01 00 00 00 ff 02 ff ff ff ff 72 ff 00 00 ff 80 00 00 00 00 89 00 00 00 00 b6 00 00 00 00 (b7 to bd alike)
< 00 00 06
```

## Shortcut lock

Alt+Tab, Alt+F4 and Shift+Tab added one by one, then the Windows key removed:

```text
> 00 08 01 4a 00 03
> 00 08 01 4a 00 07
> 00 08 01 4a 00 0f
> 00 08 01 4a 00 0e
```

The lock button pressed twice; the program switches the lock itself:

```text
! 00 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 04
> 00 08 01 45 00 01
> 00 08 01 45 00 00
```

## Keys the keyboard types itself

G1 and Scroll Lock remapped in iCUE: bytes `83` (G1) and `47` (Scroll Lock) of
the 138 data bytes are `00`, all others `01`.

```text
> 00 08 0d 02 02
< 00 00 0d
> 00 08 06 02 8a 00 00 00 01 01 01 01 01 01 01 01 (and so on, 138 data bytes)
< 00 00 06
> 00 08 05 01 02
< 00 00 05
```

## Events

G1 down, G6 down, all keys up:

```text
! 00 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 08
! 00 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 01
! 00 00 02
```

Control wheel, one step each way:

```text
! 00 00 05 60 00 01
! 00 00 05 60 00 ff ff ff ff
```