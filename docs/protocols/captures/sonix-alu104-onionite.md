# Dark Project ALU104 Onionite: recorded traffic

> For: driver authors who need real bytes. Contains: requests and replies recorded from an ALU104 Onionite.

Raw bytes recorded from one real ALU104 Onionite wireless. Meaning and sources:
[sonix.md](../sonix.md). Tests copy bytes from here as arrays, with a
`// capture:` comment naming the entry.

- Date: 2026-12-26
- Tool: `mygearpanel-cli hid send` and `mygearpanel-cli hid listen`
- Connection: receiver (`0C45:FEFE`, `FF60:0061`) and cable (`0C45:80CC`,
  `FF68:0061`); status collection `FFFF:0001`
- Firmware: not known; device info bytes 8 and 9 are `25 01`
- Software running alongside: none that talks to the keyboard, except where noted
- Requests sent: reads, and the writes marked as such, each restored afterwards except the color of the light, which could not be read
- Left out: serial numbers and Bluetooth addresses were not read; the macros that were stored are not shown here

Reports are padded with `00` to 33 bytes on the receiver and 65 on the cable; the
padding is left out here. The leading `00` is the report ID that Windows adds.
The replies of blocks are shown as the contents of the whole block.

## Settings, receiver

Three packets, whole reports:

```text
> 00 aa 11 18 00 00 00 00 00
< 00 55 11 18 00 00 00 00 00 00 00 00 03 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 00 aa 11 18 18 00 00 00 00
< 00 55 11 18 18 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 00 aa 11 08 30 00 00 01 00
< 00 55 11 08 30 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Write: sleep time from 3 to 5 minutes, then a read. Writing 3 again gave the first
reading, byte for byte:

```text
> 00 aa 21 18 00 00 00 00 00 00 00 00 05 02
< 00 55 21 18 00 00 00 00 00 00 00 00 05 02
> 00 aa 21 18 18 00 00 00 00
< 00 55 21 18 18 00 00 00 00
> 00 aa 21 08 30 00 00 01 00
< 00 55 21 08 30 00 00 01 00
> 00 aa 11 18 00 00 00 00 00
< 00 55 11 18 00 00 00 00 00 00 00 00 05 02
```

## Device info, receiver

Contents of the block, 35 %, not charging:

```text
40 00 00 0c 45 0c cc 80 25 01 ff ff 07 00 1b 00
02 23 00 00 00 00 00 00 00 00 00 00 00 00 00 00
00 00 00 00 00 00 00 00 02 23 00 00 00 00 00 00
```

Only its first packet, marked as the last; three of three such reads were answered,
with the first 24 bytes of the block as the data:

```text
> 00 aa 10 18 00 00 00 01 00
< 00 55 10 18 00 00 00 01 00
```

## Device info, cable

Contents of the block, 31 %, charging:

```text
40 00 00 0c 45 0c cc 80 25 01 ff ff 07 00 1b 00
00 1f 01 00 00 00 00 00 00 00 00 00 00 00 00 00
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Lighting

Contents of the block while the configurator showed "Snowfall", RGB, brightness
5, speed 3:

```text
05 fd fd fd 00 00 00 00 01 05 03 00 00 00 00 00
```

Another effect, on the receiver and on the cable:

```text
0b fd fd fd 00 00 00 00 01 05 03 00 00 00 00 00
```

## Table packets, receiver

Replies to the requests of the configurator. Keys, offset `0x0108`, and the last
packet, offset `0x01f8`:

```text
< 00 55 12 18 08 01 00 00 00 02 00 1b 00 02 00 06 00 02 00 19 00 02 00 05 00 02 00 11 00 02 00 10 00
< 00 55 12 08 f8 01 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Key colors that were never set by the owner, offset `0x0000` (contents, first 8 bytes)
and the whole packet at offset `0x0030`:

```text
01 00 00 ff 00 00 00 ff
< 00 55 14 18 30 00 00 00 00 00 00 00 00 00 00 00 00 00 00 ff 00 00 00 aa 55 00 00 00 00 00 00 00 00
```

## Keys

Positions 0 (Esc), 1 (F1), 13 (volume up), 49 (A) and 51 (D):

```text
02 00 29 00
02 00 3a 00
03 e9 00 00
0b 03 04 07
0b 03 04 07
```

## Positions of the keys, receiver

The key of each record in the table of keys, read on 2026-12-26 before any change; the
cable gave the same bytes. Ten positions in a row, the first one in front. A plain number
is the usage in a record `02 00 <usage> 00`; `c` and a number is the consumer usage in a
record `03 <usage, little endian> 00`:

```text
  0: 29 3a 3b 3c 3d 3e 3f 40 41 42
 10: 43 44 45 c00e9 c00ea c00e2 35 1e 1f 20
 20: 21 22 23 24 25 26 27 2d 2e 53
 30: 54 55 2b 14 1a 08 15 17 1c 18
 40: 0c 12 13 2f 30 5f 60 61 39 04
 50: 16 07 09 0a 0b 0d 0e 0f 33 34
 60: 31 5c 5d 5e e1 1d 1b 06 19 05
 70: 11 10 36 37 38 e5 28 59 5a 5b
 80: e0 e3 e2 2c e6 af 65 e4 50 51
 90: 52 4f 2a 62 63 58 c0192 32 64 46
100: 47 e7 48 49 4a 4b 4c 4d 4e 56
110: 57 ae 85 87 89 88 8a 8b 90 91
```

Positions 49 (`04`) and 51 (`07`) held the pair shown under "Keys" instead of a plain key.

## Keys with Fn

Positions 69 (B), 89 (Down), 90 (Up) and 106 (Del):

```text
0d 00 00 07
0d 00 00 0e
0d 00 00 0d
0d 00 00 01
```

## Reports sent on their own, receiver

Waking with a key after the keyboard had slept, status collection:

```text
< 05 a6 ff 01
```

Moving the switch from 2.4 GHz to the cable, and in another run to Bluetooth;
first the status collection, then the request collection, 2 ms apart:

```text
< 05 a6 fe 02
< 00 55 fc 04
```

Moving it back to 2.4 GHz, two reports 1.5 s apart:

```text
< 05 a6 ff 01
< 05 a6 ff 01
```

Falling asleep three minutes after the last key, request collection. It came while
the device info was asked for every 20 seconds; in another run, without requests,
nothing came:

```text
< 00 55 fc 04
```

The same in two later runs, with the bytes behind it, which are only what was left of the
last reply: charging, asked every 20 seconds, 179 s after
the last key; and on the battery, asked once a minute, of which only the start and the
bytes `25..27` were noted:

```text
< 00 55 fc 04 18 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 02 28 01 00 00 00 00 00
< 00 55 fc 04 .. 02 29 00
```

Waking with a key after each of them, status collection:

```text
< 05 a6 ff 01
```

Pairs of keys switched on, then off, with Fn+S, on the request collection:

```text
00 55 fa 07 01 01 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
00 55 fa 07 00 01 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Writing the light, receiver

Brightness from 5 to 3 in the effect "Snowfall", then a read:

```text
> 00 aa 23 10 00 00 00 01 00 05 fd fd fd ff 00 00 00 01 03 03 00 00 00 aa 55
< 00 55 23 10 00 00 00 01 00 05 fd fd fd ff 00 00 00 01 03 03 00 00 00 aa 55
```

```text
05 fd fd fd 00 00 00 00 01 03 03 00 00 00 00 00
```

Contents of the block, written and then read, for a static red, key colors and off:

```text
> 01 ff 00 00 ff 00 00 00 00 05 03 00 00 00 aa 55
< 01 fd fd fd 00 00 00 00 00 05 03 00 00 00 00 00
> 80 ff 00 00 ff 00 00 00 00 05 03 00 00 00 aa 55
< 14 fd fd fd 00 00 00 00 00 05 03 00 00 00 00 00
> 00 ff 00 00 ff 00 00 00 00 05 03 00 00 00 aa 55
< 15 fd fd fd 00 00 00 00 00 05 03 00 00 00 00 00
```

## The color of the light, receiver

2026-12-28, reads only, except for the marked write of the app. Set by the app, then the color
changed twice with Fn+Enter:

```text
< 09 fd fd fd 00 00 00 00 01 05 03 00 00 00 00 00
< 09 ff 00 00 00 00 00 00 00 05 03 00 00 00 00 00
< 09 ff 80 00 00 00 00 00 00 05 03 00 00 00 00 00
```

Green from Fn, then the app writes a blue:

```text
< 09 00 ff 00 00 00 00 00 00 05 03 00 00 00 00 00
> 09 00 55 ff ff 00 00 00 00 05 03 00 00 00 aa 55
< 09 fd fd fd 00 00 00 00 00 05 03 00 00 00 00 00
```

Then the next effect, and the next color:

```text
< 0a fd fd fd 00 00 00 00 01 05 04 00 00 00 00 00
< 0a ff 00 00 00 00 00 00 00 05 04 00 00 00 00 00
```

All colors in turn, with the static effect. After the last one the rainbow, then red again:

```text
< 01 ff 00 00 00 00 00 00 00 05 04 00 00 00 00 00
< 01 ff 80 00 00 00 00 00 00 05 04 00 00 00 00 00
< 01 ff ff 00 00 00 00 00 00 05 04 00 00 00 00 00
< 01 00 ff 00 00 00 00 00 00 05 04 00 00 00 00 00
< 01 00 ff ff 00 00 00 00 00 05 04 00 00 00 00 00
< 01 00 00 ff 00 00 00 00 00 05 04 00 00 00 00 00
< 01 a0 20 f0 00 00 00 00 00 05 04 00 00 00 00 00
< 01 ff ff ff 00 00 00 00 00 05 04 00 00 00 00 00
< 01 fd fd fd 00 00 00 00 01 05 04 00 00 00 00 00
```

## Writing tables, receiver

Written as whole tables and read back without a difference. The changed records:

Key colors, positions 0 (Esc) green, 34 (W) red and 83 (Space) blue:

```text
00 00 ff 00
22 ff 00 00
53 00 00 ff
```

Keys, and in another run keys with Fn, position 102 (Pause), before and after it was
changed to "mute":

```text
02 00 48 00
03 e2 00 00
```

The pair A and D, first with the modes 1, 2 and 4, then taken apart. Both positions hold
the same record of a pair:

```text
0b 01 04 07
0b 02 04 07
0b 04 04 07
02 00 04 00
02 00 07 00
```

The first 8 bytes of the settings with the debounce levels 5 and 1:

```text
00 00 00 03 05 00 00 00
00 00 00 03 01 00 00 00
```

Two pairs of keys at once, set in the configurator: positions 49 (A) and 51 (D), then
50 (S) and 66 (X):

```text
0b 03 04 07
0b 03 04 07
0b 03 1b 16
0b 03 1b 16
```

## Keys with Fn, whole table, receiver

2026-12-27. The table as it was found, read with `0x16`, and the factory table, read with
`0x1C`: the same 512 bytes. 32 bytes in a line, so 8 positions:

```text
02 00 29 00 02 00 3a 00 02 00 3b 00 02 00 3c 00 02 00 3d 00 02 00 3e 00 02 00 3f 00 02 00 40 00
02 00 41 00 02 00 42 00 02 00 43 00 02 00 44 00 02 00 45 00 03 e9 00 00 03 ea 00 00 03 e2 00 00
02 00 35 00 0d 00 00 02 0d 00 00 03 0d 00 00 04 0d 00 00 05 02 00 22 00 02 00 23 00 02 00 24 00
02 00 25 00 02 00 26 00 02 00 27 00 02 00 2d 00 02 00 2e 00 02 00 53 00 02 00 54 00 02 00 55 00
02 00 2b 00 02 00 14 00 02 00 1a 00 02 00 08 00 02 00 15 00 02 00 17 00 02 00 1c 00 02 00 18 00
02 00 0c 00 02 00 12 00 0d 00 00 4b 02 00 2f 00 02 00 30 00 02 00 5f 00 02 00 60 00 02 00 61 00
02 00 39 00 02 00 04 00 0d 00 00 66 02 00 07 00 02 00 09 00 02 00 0a 00 02 00 0b 00 02 00 0d 00
02 00 0e 00 02 00 0f 00 02 00 33 00 02 00 34 00 02 00 31 00 02 00 5c 00 02 00 5d 00 02 00 5e 00
02 00 e1 00 02 00 1d 00 02 00 1b 00 02 00 06 00 02 00 19 00 0d 00 00 07 02 00 11 00 02 00 10 00
02 00 36 00 02 00 37 00 02 00 38 00 0d 00 00 0b 0d 00 00 0c 02 00 59 00 02 00 5a 00 02 00 5b 00
02 00 e0 00 0d 00 00 16 0d 00 00 9e 0d 00 00 07 02 00 e6 00 02 00 af 00 02 00 65 00 02 00 e4 00
0d 00 00 10 0d 00 00 0e 0d 00 00 0d 0d 00 00 0f 02 00 2a 00 02 00 62 00 02 00 63 00 02 00 58 00
03 92 01 00 02 00 32 00 02 00 64 00 0d 00 00 11 02 00 47 00 02 00 e7 00 02 00 48 00 02 00 49 00
02 00 4a 00 02 00 4b 00 0d 00 00 01 02 00 4d 00 02 00 4e 00 02 00 56 00 02 00 57 00 02 00 ae 00
02 00 85 00 02 00 87 00 02 00 89 00 02 00 88 00 02 00 8a 00 02 00 8b 00 02 00 90 00 02 00 91 00
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Other work on keys, receiver

2026-12-27. Records that were written and read back, one for each kind, and restored
afterwards. In the table of keys:

```text
02 01 68 00
02 02 68 00
02 04 68 00
02 08 68 00
02 07 68 00
03 cd 00 00
03 b6 00 00
03 b5 00 00
01 01 01 00
01 01 02 00
01 01 04 00
01 01 08 00
01 01 10 00
01 03 01 00
01 03 ff 00
05 03 00 00
02 00 00 00
0d 00 00 0e
```

The first 16 bytes of the lighting block, before and after the functions `0b` and `0c` were
used on the keyboard:

```text
06 fd fd fd 00 00 00 00 01 05 03 00 00 00 00 00
07 00 ff 00 00 00 00 00 00 05 04 00 00 00 00 00
```

## Writing macros, receiver

2026-12-28. Test macros of our own with F13 to F19 and left Shift, written with a small program of
our own. Every packet was answered with the same report, `55` in place of `AA`; the data of the
replies was compared and not recorded, so only requests stand here. Packets that hold nothing but
zeros are left out where the text says so.

First try: the index and 232 bytes of macros. The first packet, the second one and the last one of
the index (between them only zeros), then all packets of the macros:

```text
> 00 aa 25 18 00 00 00 00 00 90 01 00 00 a4 01 00 00 b0 01 00 00 bc 01 00 00 d0 01 00 00 24 02 00 00
> 00 aa 25 18 18 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 00 aa 25 10 80 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 00 aa 25 18 90 01 00 00 00 08 00 00 00 64 00 68 b0 2c 01 68 30 bc 02 69 b0 dc 05 69 30 04 00 00 00
> 00 aa 25 18 a8 01 00 00 00 32 00 6a b0 96 00 6a 30 04 00 00 00 64 00 6b b0 c8 00 6b 30 08 00 00 00
> 00 aa 25 18 c0 01 00 00 00 32 00 e1 b0 32 00 6c b0 32 00 6c 30 32 00 e1 30 28 00 00 00 0a 00 6d b0
> 00 aa 25 18 d8 01 00 00 00 0a 00 6d 30 0a 00 6d b0 0a 00 6d 30 0a 00 6d b0 0a 00 6d 30 0a 00 6d b0
> 00 aa 25 18 f0 01 00 00 00 0a 00 6d 30 0a 00 6d b0 0a 00 6d 30 0a 00 6d b0 0a 00 6d 30 0a 00 6d b0
> 00 aa 25 18 08 02 00 00 00 0a 00 6d 30 0a 00 6d b0 0a 00 6d 30 0a 00 6d b0 0a 00 6d 30 0a 00 6d b0
> 00 aa 25 18 20 02 00 00 00 0a 00 6d 30 28 00 00 00 01 00 6e b0 01 00 6e 30 01 00 6e b0 01 00 6e 30
> 00 aa 25 18 38 02 00 00 00 01 00 6e b0 01 00 6e 30 01 00 6e b0 01 00 6e 30 01 00 6e b0 01 00 6e 30
> 00 aa 25 18 50 02 00 00 00 01 00 6e b0 01 00 6e 30 01 00 6e b0 01 00 6e 30 01 00 6e b0 01 00 6e 30
> 00 aa 25 10 68 02 00 01 00 01 00 6e b0 01 00 6e 30 01 00 6e b0 01 00 6e 30 00 00 00 00 00 00 00 00
```

Second try: the index and 512 bytes, so 912 with the free part as zeros. The first packet, the
packets with macros, and the last one; every other packet holds only zeros:

```text
> 00 aa 25 18 00 00 00 00 00 90 01 00 00 98 01 00 00 a4 01 00 00 b0 01 00 00 bc 01 00 00 c8 01 00 00
> 00 aa 25 18 90 01 00 00 00 02 00 00 00 e8 03 68 b0 04 00 00 00 30 75 69 b0 0a 00 69 30 04 00 00 00
> 00 aa 25 18 a8 01 00 00 00 64 00 6a b0 64 00 6a 30 04 00 00 00 a0 0f e1 b0 0a 00 e1 30 04 00 00 00
> 00 aa 25 18 c0 01 00 00 00 32 00 6b b0 32 00 6b 30 08 00 00 00 64 00 6c b0 2c 01 6c 30 bc 02 6d b0
> 00 aa 25 18 d8 01 00 00 00 dc 05 6d 30 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 00 aa 25 08 88 03 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Records of keys that play a macro. **They are not from a recording but from the source of the program
that wrote them.** In the table of keys, on keys of the number pad: once, three times, over and over,
and one whose number had no entry in the index. The first one was also written in the table of keys
with Fn, on J:

```text
06 00 00 00
06 01 01 03
06 02 02 00
06 32 00 00
```
