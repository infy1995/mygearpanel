# Sonix keyboard protocol (`AA` / `55`)

> For: driver authors. Contains: the facts about the protocol of the Dark Project ALU104 Onionite keyboard, with sources, and open questions.

A HID protocol of keyboards with Sonix controllers, sold under several brands.
Requests start with `AA`, replies with `55`. These notes cover the Dark Project
ALU104 Onionite wireless (104 keys) only. Everything marked [C] is in our
recording of one real keyboard; [O] was seen on the same keyboard, but without bytes in
the recording. **Single source** marks what only one source says and we have not tried.

**License of the vendor's configurator.** The settings are changed on a web page,
app.darkproject.eu [S1]. On 2026-12-26 it showed no license and no notice about
analysis; the terms of the vendor's shop cover the shop only. Only plain facts
were taken from it.

## Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |
| ALU104 Onionite | cable | `0x0C45` | `0x80CC` | requests: `0xFF68:0x0061`; status: `0xFFFF:0x0001` |
| ALU104 Onionite | receiver | `0x0C45` | `0xFEFE` | requests: `0xFF60:0x0061`; status: `0xFFFF:0x0001` |
| ALU104 Onionite | Bluetooth LE | `0x0C45` | `0xFEFE` | no channel for settings; the battery through the standard battery service, see "Bluetooth" |

- **`0xFEFE` does not name the model**, the USB product name of the receiver
  does: this one is `ALU104 Onionite WH 2.4G` [O]. The device
  info gives the ID of the keyboard itself, `0x80CC`, on the receiver too [C].
- Lengths in bytes as Windows counts them, with the report ID: requests 33 in and
  out on the receiver, 65 in and out on the cable; status 4 in, no output [O].
- The switch on the keyboard has three places: 2.4 GHz, cable, Bluetooth. A cable
  that is plugged in while it is on a wireless place only charges [S3] [O].
- In the places "cable" and "Bluetooth" the receiver stays in Windows and does
  not answer [O].

## Report format

The reports have no ID; Windows puts `0x00` in front. The offsets include it.

| Offset | Size | Request | Reply |
| ------ | ---- | ------- | ----- |
| `0` | 1 | report ID `0x00` | the same |
| `1` | 1 | `0xAA` | `0x55` |
| `2` | 1 | command | the same |
| `3` | 1 | number of data bytes in this packet | the same |
| `4..5` | 2 | offset in the block, little endian | the same |
| `6` | 1 | `0x00` | `0x00` |
| `7` | 1 | `0x01` in the last packet of a block | the same |
| `8` | 1 | `0x00` | `0x00` |
| `9..` | | data; zeros in a read request | data |

A packet holds 24 data bytes on the receiver and 56 on the cable. The next one is
sent after the reply to the one before; there is no checksum [S1] [O]. The
last-packet mark may also stand on the first packet: such a read of the device info
gets that one packet, and later reads of whole blocks work as before [C] [O]. The
configurator waits 500 ms for a reply and tries three more times [S1]. A keyboard
that sleeps does not answer, and a request does not wake it [O]. A read request
every 20 seconds did not keep it from sleeping after its three minutes, and one every 5 to 7
seconds not after one minute, twice [O]. Two
questions while it slept got no answer [O].

Every program that has the collection open gets every reply. A reply must
therefore be checked against the command and the offset that were asked for [O].

## Commands

| Block | Bytes | Read | Write |
| ----- | ----- | ---- | ----------------- |
| device info | 48 | `0x10` [C] | - |
| settings | 56 | `0x11` [C] | `0x21` [C] [S1] [S2] |
| lighting | 16 | `0x13` [C] | `0x23` [C] [S1] [S2] |
| keys | 512 | `0x12` [C] | `0x22` [C] [S1] |
| key colors | 512 | `0x14` [C] | `0x24` [C] [S1] [S2] |
| keys with Fn | 512 | `0x16` [C] | `0x26` [C] [S1] |
| keys with Fn from the factory | 512 | `0x1C` [C] | - |
| macros | 912 used, see "Macros" | `0x15` [O] | `0x25` [C] [S1] |

A block is always written whole [S1]. The reply to each packet of a write repeats
its offset and its data [C]. A read right after it gives the new values, except for
a part of the lighting block, see below [C].

- Written on the receiver: all blocks [C]. On the cable: settings, lighting, key colors, the
  table of keys without Fn and the macros, the last two with this app: a media key and a macro set
  there worked [O]. The table of keys with Fn was not written on the cable yet.
- The sleep time, mode, brightness and color survive switching the keyboard off [O].
- **A write makes the light blink**, also when it changes nothing; a read does not.
  Seen for lighting and for the keys with Fn, on the receiver [O].

### Device info

| Offset | Meaning | Measured |
| ------ | ------- | -------- |
| `4..5` | vendor ID, little endian | `0x0C45` |
| `6..7` | product ID of the keyboard, little endian | `0x80CC` on both connections |
| `8..9` | firmware version (**single source** [S1]), little endian, its digits read as hexadecimal: high byte, dot, low byte | `25 01` = 1.25 |
| `16` | place of the switch | `0` cable, `2` receiver |
| `17` | battery in percent; `0` for a few seconds after the switch moves from Bluetooth to 2.4 GHz [O] | `0x23` = 35 |
| `18` | charging | `1` on the cable, `0` on the battery |
| `33` | highest profile | `0`: no profiles in the keyboard |

Source: meanings [S1], values [C]. That `8..9` is the firmware version is said
only by the configurator [S1]; the export that names the version 1.25 of our keyboard comes
from the same tool. On the receiver the bytes `40..47` repeat `16..23`; on the cable they
are zero. The driver reads only the first packet, in one request, and keeps the version that
it read on connect.

### Settings

| Offset | Meaning | Values |
| ------ | ------- | ------ |
| `3` | sleep after minutes without typing | `1..30`, `0` = never [S1]; `3` and `5` [C]; `1` and `3` made it sleep after that time, see below [O] |
| `4` | debounce level [S1] [S8] | `1..5` (**single source** [S1]); `2`, and `1` and `5` written and read back [C] |

The sleep time, seen on the receiver [O]:

- `1`: the light went out about a minute after the last key press.
- `30`: awake after 6 minutes, where `3` had made it sleep. Not tried to the end.
- `0`: awake after 18 minutes. No key was pressed after the write.
- On the cable, `1` while it charged: still lit about two minutes after a key press; it
  answered every read, one every 20 seconds, and reported nothing. So in this one run it did
  not fall asleep on the cable.
- `1` written over `0`: still awake after 3 minutes without a key press. It slept only
  after the next one, so the time seems to count from a key press, not from the write.

The debounce level, on the receiver [O]: quick taps on one key looked the same at `1` and `5`, the
shortest about 65 ms with both. That a low level reacts faster and may repeat keys is only what the
configurator says [S1].

The other bytes are kept as they are read. The configurator hides the polling
rate for this model [S1], so it is not offered.

### Lighting

`mode, R, G, B, -, -, -, -, rainbow, brightness, speed, direction, ...`

**A block that was read must never be written back as it is.** It mostly holds no color,
and for two modes a wrong number. Before a write, change what was read like this:

| Offset | Read | Write |
| ------ | ---- | ----- |
| `0` mode | `0x15` (off), `0x14` (key colors) | `0x00`, `0x80`; every other mode as it was read [C] |
| `1..3` color | a color chosen with Fn, else `FD FD FD` | that color, or the one the app has set last; see "Decisions" when there is none |
| `4` | `00` | `FF` [C] |
| `14..15` | `00 00` | `AA 55` [C] |

- The configurator writes the same form, once for every new level of a slider [O].
- Brightness and speed go from 1 to 5 [S1]. Rainbow is `1`, one color is `0` [S1] [C].
- **At brightness `1` the keyboard is dark** [O]: `2` to `5` are the four levels of light, and
  `1` is read as off, with the effect that the mode names. Fn goes through the same five
  levels, one at a press, and never to `0` [O], which was not tried and is read as `1`. So the
  app shows 0, 25, 50, 75 and 100 %, and writes mode `0x00` for 0 %.
- Switching off writes mode `0x00` and leaves brightness, speed and direction as they
  are [S1].
- **A color that was written is not read back.** After writing red the read gave `FD FD FD` [C];
  after turquoise too, although the light was turquoise [O]. That is so too if a color from Fn
  was read before the write: it does not come back [C].
- **A color that was chosen with Fn is read** (function `0C`, from the factory on Fn+Enter), with
  rainbow `0` [C]. It goes around through `FF 00 00`, `FF 80 00`, `FF FF 00`, `00 FF 00`,
  `00 FF FF`, `00 00 FF`, `A0 20 F0`, `FF FF FF` and the rainbow (`FD FD FD`, rainbow `1`) [C]. It
  is read until the light is written or the next effect is chosen: also at brightness `1`, after sleep, and after the switch
  was on Bluetooth meanwhile [O]. All this was tried on the receiver only.
- The next effect with Fn begins with the rainbow, whatever color the last one had [C]. An effect
  without a color stays as it is when the color is changed with Fn [O].
- **Light off with Fn (`11`, Fn+Print Screen) is not told**: the keyboard was dark, and mode,
  brightness and color were read as before [O].

The effects, by their number at offset 0. The sources tell the same numbers and block:
the configurator [S1] and three independent projects for another keyboard of the family,
the AK820 Pro [S6] [S7] [S8]. The names are our own words for what the sources call them.
Speed, direction and color say what the configurator lets the user choose for this
model [S1]; the number of a direction is at offset 11, the usual one first.

| Mode | Effect | Speed | Direction | Color |
| ---- | ------ | ----- | --------- | ----- |
| `1` | static | no | - | yes |
| `2` | a pressed key lights up | yes | - | yes |
| `3` | a pressed key goes dark | yes | - | yes |
| `4` | stars | yes | - | yes |
| `5` | snow | yes | - | yes |
| `6` | colorful | yes | - | no |
| `7` | breathing | yes | - | yes |
| `8` | color cycle | yes | - | no |
| `9` | fountain | yes | - | yes |
| `10` | curtain | yes | `0` down, `1` up | yes |
| `11` | wave | yes | `0` right, `1` left | yes |
| `12` | rotating | yes | `0` right (turns counterclockwise), `1` left | yes |
| `13` | explode | yes | - | yes |
| `14` | launch | yes | - | yes |
| `15` | rings | yes | - | yes |
| `16` | flowing | yes | `0` right, `1` left | yes |
| `17` | pulsating | yes | - | yes |
| `18` | tilt | yes | `0` right, `1` left | yes |
| `19` | shuttle | yes | - | yes |
| `0x80`, read `0x14` | key colors | no | - | for each key |

- Confirmed on our keyboard: mode `1` is one static color [C] [O]; the configurator
  named `5` "Snowfall" [C]; `11` was read while another effect was shown [C].
- Every mode from `1` to `19`, with brightness 5 and speed 3, was written on the
  receiver and answered [O].
- A video of these writes shows how they look [O]: modes `1` to `5`, `7` and `9` to `19`
  in one color, and `4` to `12` and `16` to `19` in the rainbow. They look like their
  names. After a key press, `2` lights the key and fades, `13` runs along its row to both
  sides, and `14` sends two bars over the full height to the left and to the right.
- Directions in the video [O]: `0` goes right for `11`, `16` and `18` and turns
  counterclockwise for `12`. Mode `10` was written with `3` there and goes down.
- Not in the video: how `3` and `15` react to a key press, every other direction, other
  speeds and levels, and modes `1`, `2`, `3`, `13`, `14` and `15` in the rainbow.
- [S7] says that on its keyboard `0` goes right or down and `1` left or up. Ours keeps only
  these two for mode `10`: after a write of `3` it gives `0`, after `2` it gives `1`, and `0`
  and `1` come back as they are [O]. The configurator writes `3` and `2` [S1]; the driver
  writes `0` and `1`. Any other number is read as the usual direction.
- For an effect without a direction, the driver writes `0` at offset 11 when the mode
  changes and leaves the byte alone otherwise.

### Key colors

128 records of 4 bytes, `position, R, G, B`; record `n` is for key position `n`
("Key positions").
`00 00 00` is dark. Shown in the lighting mode `0x80`. The whole table reads back
as it was written, on both connections; the colors were seen on the right keys on
the receiver [O].

Before its key colors were set, the keyboard held other bytes: record 0 began with
`01`, and bytes 62 and 63 were `AA 55` [C]. Such a table is saved and restored as it is,
but not shown as colors: a record counts only when its first byte is its position.
Writing a whole table over it did no harm, and position 15 (Mute) is a record like the
others then [O].

On 2026-12-27 the driver changed key colors on the receiver [O]:

- Reading the table took 0.3 s, a whole change (read, write, read back) 1.05 s, and switching
  the light 0.05 s.
- The colors came to the right keys. The brightness of the light works on them too, at 25, 50,
  75 and 100 %.
- About 3 blinks were seen while the table was written 3 more times and the light 5 times.
  When they came was not noted, so which of the writes blink is not known.

### Keys

128 records of 4 bytes, one per key position; the same positions in both tables.

| Record | Meaning | Source |
| ------ | ------- | ------ |
| `02 <modifiers> <usage> 00` | a key, by its HID usage, with the modifiers held | [C] [O] |
| `03 <usage, little endian> 00` | a media key, by its consumer usage | [C] |
| `0D 00 00 <code>` | a function of the keyboard itself | [C] |
| `01 01 <button> 00` | a mouse button: `01` left, `02` right, `04` middle, `08` back, `10` forward | [S1] [O] |
| `01 03 <direction> 00` | the wheel: `01` up, `FF` down | [S1] [O] |
| `06 <number> <mode> <count>` | a macro, see "Macros" | [C] [O] [S1] |
| `0B <mode> <usage> <usage>` | two keys that cancel each other; the same record on both keys, several pairs at once | [C] |

A changed key works at once, in both tables [O]. The mode of a pair says what happens
while both keys are held [S1], and all four did just that on 2026-12-27, with A and D in both
orders [O]:

| Mode | While both are held | When the second one is let go |
| ---- | ------------------- | ----------------------------- |
| `1` | the first key of the record; the other one is not seen | the one still held types |
| `2` | the second key of the record | the same |
| `3` | the one pressed later | the one still held types again |
| `4` | none of them | the one still held types again |

- **Pairs can be switched off as a whole**, and then both keys type as usual although their
  records stay. Fn+S (`0D 00 00 66` in the table of keys with Fn) switches them off and on [O].
  Nothing that can be read tells which it is: 72 raw answers (settings, lighting, keys, keys with
  Fn, key colors and the 48 bytes of the device info) were the same byte for byte with the pairs on
  and off on 2026-12-28 [O]. No command that sets it is known, and none is tried. Writing a pair does not
  switch them on [O]. The keyboard only reports the change, see "Reports the
  keyboard sends on its own". It remembers the state while the switch is moved to the middle
  and back [O].
- A pair is taken apart by writing the plain key `02 00 <usage> 00` to both; they type as usual
  then [O]. The configurator writes zeros, the factory default (**single source** [S1]).
- The configurator stores at most 40 pairs (**single source** [S1]). More were not tried.
- A write of the whole table took 0.46 s on the receiver [O].

Tried on 2026-12-27 on the receiver [O]:

- **Modifiers** are one bit each: `01` left Ctrl, `02` left Shift, `04` left Alt, `08` left
  Windows. Each worked with F13 (usage `68`), and Ctrl, Shift and Alt together too. The right
  ones are `10` to `80` [S1], which was not tried. The configurator writes only keys without
  modifiers [S1]. A held key repeats.
- **Media:** play (`CD`), previous (`B6`) and next (`B5`) worked, and mute (`E2`).
- **Mouse:** all five buttons and both directions of the wheel. A held key keeps the button
  down; the wheel makes one step for one press and does not repeat.
- **Nothing:** a key with `02 00 00 00` sent nothing, and so did one with `05 03 00 00`.
- **A function works on any key**, in both tables: `0E` was tried on End without Fn, the others
  below on letters with Fn.
- **A key with its plain record types itself with Fn too** (G).
- **F1 with Fn did not take a new record:** with `02 00 68 00` stored, F13 did not come. The
  configurator lets nobody change F1 to F12 with Fn [S1]; F2 to F12 were not tried.

| Code | Function | From the factory with Fn | Tried on another key |
| ---- | -------- | ------------------------ | -------------------- |
| `01` | factory reset | Del | never |
| `02` `03` `04` | Bluetooth 1, 2, 3 | 1, 2, 3 | `02`: with the switch on Bluetooth it went back to the first device; `03`, `04` no |
| `05` | connect again | 4 | no |
| `07` | show the battery | B and Space | yes |
| `0B` / `0C` | next effect / color of the effect | right Shift / Enter | yes |
| `0D` / `0E` | brighter / dimmer | up / down | yes |
| `0F` / `10` | faster / slower | right / left | yes |
| `11` | light off, and on again | Print Screen | yes |
| `16` | lock of the left Windows key, and off again | left Windows | yes |
| `4B` | opens the page of the configurator | P | no |
| `66` | pairs of keys on or off | S | yes |
| `9E` | lock of the Command key | left Alt | no |

The names are from the configurator [S1], the keys from the recording [C]. Every other key has
its plain record in the table of shortcuts, and the four keys above the number pad their media
record. **The factory table (`0x1C`) was the same as ours**, all 512 bytes [C].

`0D 00 00 01` is the factory reset, on Fn+Del [S1]. Zeros mean the factory default (**single
source** [S1]), so on Del with Fn they are the reset too. It stays where it was read and is
never offered or written for another key.

### Macros

One block for all macros, read with `0x15` and written with `0x25`. Tried twice on
2026-12-28 with test macros of our own, on the receiver unless said; every block was restored and
compared after it [C] [O]. Then with this app: saved on the receiver and on the cable, and played on
both [O]. A whole save took 4 to 6 seconds on the receiver and about one on the cable.

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0..400` | 100 x 4 | the index: for each number from 0 the offset of its macro from the start of the block, little endian; `0` means none |
| `400..` | | the macros, each at its offset |

A macro is `count` (4 bytes, little endian: **twice** the number of events), then 4 bytes for
each event:

| Offset | Size | Meaning |
| ------ | ---- | ------- |
| `0` | 2 | pause after the event, little endian |
| `2` | 1 | key, by its HID usage; left Shift (`E1`) works too |
| `3` | 1 | `B0` down, `30` up |

The packets have the usual form, and their offsets count on from the index to the macros. The
index is written first, without the last-packet mark: its last packet ends at 400, so on the
receiver it has 16 bytes. The mark stands on the last packet of the macros.

- **Written and read back the same:** the index with 232 bytes of macros (632 bytes, 547 ms), and
  with 512 bytes, the free part filled with zeros (912 bytes, 798 ms); 912 zeros took 804 ms [O].
- The keyboard names 3072 bytes for the macros [O]; the configurator keeps to 512 for all of them
  [S1]. More than 512 was not tried.
- **A pause comes after its event.** That of the last event is not played, in a loop either:
  about 12 ms lie between the end and the next start [O].
- **Everything takes 1.23 times the stored pause:** 100, 300, 700 and 10 became 123, 370, 862 and
  12 ms; on the cable 100, 300 and 700 became 124, 377 and 880 [O].
- Ten taps with pauses of 10 all arrived. With 1 most were not seen by our listener, so nothing
  below 10 is proven [O].

The mode in the record of the key, `06 <number> <mode> <count>`. All three were tried without Fn;
with Fn only `06 00 00 00` was, and it worked [O]:

| Mode | Plays | Count |
| ---- | ----- | ----- |
| `0` | once | `0` |
| `1` | as often as the count says; 3 was tried | the count |
| `2` | over and over, until the key is pressed again, which stops it at once | `0` |

What was seen [O]:

- **A key whose macro is missing** (its entry in the index is `0`) **plays everything that is
  stored**, one macro after the other.
- Holding the key changes nothing: mode `1` played three times on a tap and on a hold of 3 s.
- A macro with a down and no up is held in mode `2` without a gap: 5.7 s with a pause of 1000,
  and 5.1 s with one of 30 s. The second press lets go at once. Shift and three letters were held
  together in the same way, and all were let go.
- A macro that is cut in the middle lets go of its key at once.
- **The first write after one that broke off may not be kept.** The switch was moved to Bluetooth in
  the middle of a write of the table of keys. Back on the receiver the next whole write of the same
  table was confirmed packet by packet, but the changed record read back as before. The same write
  sent again was kept. It was seen once.
- When the keyboard is switched off while a macro holds a key, the key is let go. After the return
  the macro does not go on, and all macros are still stored.

| What happens while a macro runs | What the macro does |
| ------------------------------- | ------------------- |
| a write of the macros or of a table of keys | stops at once and lets go of its key; the next single press starts it again |
| a read of the settings, the light, the keys or the index of the macros, with and without the last-packet mark (each once) | the same |
| the key of another macro is pressed | ends; a held Shift is let go before the other one starts |
| a read of the device info, which holds the battery (three times) | goes on |
| other keys are typed | goes on |

### Key positions

Which key has which position, the record number in the tables of keys and of key
colors. Read from the table of keys of our keyboard before anything in it was
changed; the cable gave the same bytes [C] [O].

| Positions | Keys, in the order of the positions |
| --------- | ----------------------------------- |
| `0..12` | Esc, F1 to F12 |
| `13..15` | volume up, volume down, mute |
| `16..28` | `` ` ``, 1 to 9, 0, `-`, `=` |
| `29..31` | number pad: Num Lock, `/`, `*` |
| `32..44` | Tab, Q W E R T Y U I O P, `[`, `]` |
| `45..47` | number pad: 7, 8, 9 |
| `48..60` | Caps Lock, A S D F G H J K L, `;`, `'`, `\` |
| `61..63` | number pad: 4, 5, 6 |
| `64..76` | left Shift, Z X C V B N M, `,`, `.`, `/`, right Shift, Enter |
| `77..79` | number pad: 1, 2, 3 |
| `80..87` | left Ctrl, left Windows, left Alt, space, right Alt, Fn, menu, right Ctrl |
| `88..91` | left, down, up, right |
| `92` | Backspace |
| `93..95` | number pad: 0, `.`, Enter |
| `96` | calculator |
| `99`, `100`, `102` | Print Screen, Scroll Lock, Pause |
| `103..108` | Insert, Home, Page Up, Delete, End, Page Down |
| `109`, `110` | number pad: `-`, `+` |

- These are the 108 parts of the drawing in the app, each with one position.
- `49` (A) and `51` (D) held a pair of keys that cancel each other. The recording
  names the key of each [C].
- Fn holds `02 00 AF 00`, which looks like a key with the usage `AF` [C].
- The positions `97`, `98`, `101` and `111..119` are filled too [C]. No key of this keyboard
  has them. Probably they are for other layouts, which is an assumption.

### Layout of the ALU104 Onionite

Where the keys are, for the drawing in the app
(`crates/mygearpanel-sonix/src/layout.rs`). The places are our own drawing; nobody
measured them or compared them with the keyboard yet.

- The keys that type are at the places of the common full-size ANSI keyboard with 104
  keys. That it has them is from the list of keys in the configurator [S1].
- Above the number pad are four media keys, from the left: calculator, mute, volume down
  and volume up [S1].
- The row of the space bar: Ctrl, Windows, Alt, space, Alt, Fn, menu, Ctrl [S1], seven
  keys as wide as 1.25 letters and a space bar of 6.25. The widths are those of a common
  keyboard. The configurator calls the key right of Fn "Super"; its cap has the sign
  of the menu key [O].
- The key IDs are the HID usages. Fn and the media keys have none on the keyboard page, so
  they got `0xF0` to `0xF4`, which are our own numbers and not known to the keyboard.

## Reports the keyboard sends on its own

Listened to on `FF60`, `FF59` (not in the first run) and `FFFF:0001` of the
receiver, and on `FF68` and `FFFF:0001` of the cable. The bytes are in the recording [C];
that nothing came is [O]:

| What happens | Status collection | Request collection |
| ------------ | ----------------- | ------------------ |
| it comes back to the receiver | `05 A6 FF 01`, once or twice | - |
| it wakes up | `05 A6 FF 01`, once or twice, but not always | - |
| the switch leaves 2.4 GHz (to the cable or Bluetooth) | `05 A6 FE 02` | `00 55 FC 04` |
| it falls asleep | - | `00 55 FC 04` often, else - |
| Fn+S switches the pairs of keys on | - | `00 55 FA 07 01` ... |
| Fn+S switches them off | - | `00 55 FA 07 00` ... |
| Fn+B, brightness with Fn, on the receiver or the cable | - | - |
| a charging cable is plugged in on 2.4 GHz | - | - |
| the battery charges on 2.4 GHz, from 31 to 38 % in 20 minutes | - | - |

The reports of Fn+S were seen once each on the receiver in the recording, with `01 00 01` after the
state [C]. On 2026-12-28 each of four presses there was reported, with `00 00 01` after it [O]. What these
bytes mean is not known, so nothing may rely on them. Three times the switch was moved away from
2.4 GHz and back while the pairs were on: no report told the state [O]. The cable and Bluetooth were not
tried.

Moving the switch to the cable, in two runs [O]: the report of leaving 2.4 GHz came within a
second of the new cable device in one, and 6 to 8 seconds after it in the other. There the
cable device also went away after about a second and came again a second later, to stay.
On the cable, moving the switch away removes the device; then `05 A6 FF 01` comes twice.

A charging cable that is plugged in with the switch on 2.4 GHz gives no report on `FF60`,
`FF59`, `FFFF:0001` or the media, system control and `0001:000E` collections, and no device in
Windows; it was plugged in and pulled out four times, and only the reads showed it [O]. So
charging can only be asked for there. The same while it sleeps: no report when the cable is plugged
in, and it does not wake up; it tells that it charges once a key was pressed [O].

Once, on 2026-12-28, Windows showed a USB device without a name (`0000:0002`, its descriptor could
not be read) when the switch was moved from the cable to 2.4 GHz with the cable plugged in, after a
write on the receiver had been broken off. It came again with the cable, until the switch was moved
to the cable with the cable plugged in anew [O]. The cause is not known.

Falling asleep was reported in the moment in which the light went out, once 179 s after the last
key with a sleep time of 3 minutes, and waking at the key press. In the
first seven runs falling asleep was reported in five. On 2026-12-27, with a sleep time of one
minute and a listener on all three collections, both reports were missing at times, each
without the other: it slept without `00 55 FC 04` three times, and once it woke by a key press
without `05 A6 FF 01` and answered a request 53 seconds later [O]. Other projects read
`55 FC 04` as the receiver telling that the link was lost [S9]. When the reports are left out
is not known.

**The report of falling asleep must not be decoded further.** The bytes behind `00 55 FC 04` are
what was left of the last reply, or zeros [O]. Twice they looked like a device info with the
battery [C], because that had been read last.

## Bluetooth

The name of the device in Windows is `ALU104 WL BT1`; the number is the profile, 1 to 3. The
product string of its HID collections is empty. All of this was observed on 2026-12-27 [O]:

- **No settings.** Nothing takes requests there. The only thing used is the level (`0x2A19`)
  of the standard battery service (`0x180F`), one byte in percent. Windows has subscribed to
  its notifications already, so listening to them writes nothing.
- **Awake** the keyboard notifies its level on its own: every 5 seconds in use, about every
  10 when it lies there; the longest gap was 14.2 seconds. **Asleep** it notifies nothing,
  but stays connected, and its HID collections stay in Windows. The first key press brings a
  notification at once. Listening does not keep it awake: it fell asleep after its 3 minutes.
- **After it connects** the level jumps for about 15 seconds (68, 71, 59; 68, 67, 59; 69 after
  58), then it is steady. After waking it does not jump.
- **Charging is not told.** With a charging cable plugged in on Bluetooth no USB device appears,
  the notification stays one byte with the level, the system control and `0001:000E`
  collections report nothing, and of what Windows keeps about the device only the level and
  its time change. The level rose by one point in two to four minutes with the cable, and
  stayed the same for some minutes without it. It did not jump when the cable was pulled out,
  nor within a minute and a half after it was plugged in again.
- **No firmware version.** Read once on 2026-12-31 [O]: the standard device information service
  (`0x180A`) answers with the placeholders of a template, "Firmware Revision" (`0x2A26`),
  "Hardware Revision" (`0x2A27`), "Model Number" (`0x2A24`) and "Manufacturer Name" (`0x2A29`).
  Only the software revision (`0x2A28`) holds a value, "2024.07.26 SVN0138"; the PnP ID
  (`0x2A50`) has the same `0x0138` as its product version. That is not the 1.25 of the
  device info, probably the version of the Bluetooth part alone, so the driver tells none. The
  serial number (`0x2A25`) and the system ID (`0x2A23`) were not read.
- **When the switch leaves Bluetooth** its HID collections are gone from Windows within about
  2 seconds. When it comes back, a listener that was kept gets the notifications again.

So the driver counts the keyboard as asleep after 20 seconds without a notification and until
the first one, and leaves out the levels of the first 15 seconds.

## Decisions

- **One device.** The driver uses `0x0C45:0x80CC` on both connections.
- **A cable device `0x80CC` in Windows means that the switch is on the cable.** On 2.4 GHz a
  cable only charges, and this device is not there [O]. The receiver may tell of the
  move seconds later. So the cable is asked as soon as it is there, also
  while the keyboard seems to be connected through its receiver.
- **Only a known receiver is asked.** Without a known product name nothing is sent.
  Only the color `WH` was measured; other colors are accepted by the form of the name
  (`ALU104 Onionite`, one word of letters, `2.4G`) and confirmed by the product ID in the
  device info, but whether they use the same ID is not known.
- **`55 FC 04` means that the keyboard is gone from the receiver**, not why. With
  `05 A6 FE 02` at the same time (2 ms apart) the switch was moved: not asleep, but on
  another connection. Alone it means asleep. It does not come every time the keyboard
  falls asleep, so a request without an answer counts as asleep too.
- **The battery is read every minute** while the keyboard is awake, every 20 seconds while the
  window is shown, or the taskbar shows it on the receiver, and every 5 seconds while its
  page is shown: it does not report its level or that it charges, and not always that it
  falls asleep. Asking every 5 to 7 seconds did not keep it awake ("Report format" above),
  so never more often. One missed answer means little, three in a row mean that it sleeps;
  on the receiver they follow 2 seconds apart, on the cable 5. The configurator is a web
  page, so nothing tells when it is in use.
- **A sleeping keyboard on the receiver is asked for its device info every 10 seconds**, because
  the report that it woke up can be missing: only while the user sees it in the window or on
  the taskbar and has used the computer in the last 20 seconds. The driver sends one request
  and does not wait; any reply later means that the keyboard is awake.
- **A write happens once**, when the user lets go of a control, and never when nothing
  changed, because of the blinking. Only without an answer is it sent again. With one
  color this can repeat a write that was taken, because the color cannot be read back.
- **The app remembers the light it has set last**, in its settings file, and takes from it
  what the keyboard does not tell: the color, and the effect and direction while the light
  is off. It never sends it on its own. If another program or computer has set the color, the
  app cannot know and shows the old one until the user chooses a color.
  After a failed change to another color it is unknown, because the keyboard may have
  taken it.
- **Before a change of something else of the light the color is read**, and a told one is sent in
  place of the shown one, which may be older: the light is not read all the time.
- **A color that the keyboard tells replaces the remembered one** at every read of the light. Else
  the app would show and send an old color once the keyboard does not tell its own any more. `FD FD
  FD` is taken for not told, and so is black: nobody has seen it, and it could be an empty block.
- **While the color is unknown and the light has one color** (rainbow `0`), nothing of the
  light is written before the user has chosen a color: any other write would replace theirs
  unseen. The one exception is turning the key colors on, which the user asks for: the
  color of the effect is lost then and becomes the rainbow.
- **The backup has the color of the light only if it was chosen with Fn**, because no other can
  be read. The user is told so. Macros are not in the backup either: they are what somebody
  typed. The settings, the light, the keys with and without Fn and the key
  colors are saved.
- **A backup holds the blocks as they are read**, without the device info. So the
  lighting in it must be changed before a write, like every lighting block that was read.
- **A backup goes back as single changes, never as the blocks that were read.** The sleep
  time, the debounce level and the light are changed like a choice of the user. In the two
  tables of keys a key that plays a macro keeps it, because its macro would stay behind
  unseen, and a pair with such a key does not come back. A key that played a macro in the
  backup gets its default: the backup has no macros. The factory reset is not written here
  either, so Del with Fn stays as it is if the backup has the reset there. Keys that are
  fixed and positions without a key stay as they are. A table is written whole also if it
  reads as wanted, because a write that broke off can look finished.
- **After a lighting write** the mode, compared through the first table in "Lighting", must
  be as written, and while the light is on the brightness too. Rainbow, speed and
  direction are compared only for an effect that has them in the table of effects: whether the
  keyboard keeps them for the others is not known. The other bytes are not compared: the
  color that was written is not read back, and nothing is known about the rest.
- **A light in one color is always written**, also when nothing else differs, because the
  keyboard does not tell a color that was written. So the app sends it only when the user asks for it.
- **Tables of keys are read again right before a write**, since the configurator may
  have changed them.
- **A change of key colors touches only the keys that were asked for.** The table is
  written whole, and every byte of it must read back as written. A record that holds no
  color is written as a dark one at its position, also where no key is. Nothing is written
  when the records of the asked keys hold their colors already; one without a color does not
  hold black.
- **A block whose write broke off is written whole once more**, also when it reads as wanted by
  then: the packets that did not arrive may hold nothing new, but the last one of them has the
  mark that ends the block. What the keyboard does without that mark is not known.
- **A block that reads back as before the write is written once more**, because the first write
  after one that broke off may not be kept ("Macros"). If it reads back in any other way, that is
  an error at once. Macros are written again also then: a save only if the block can still be ours,
  and removing all of them in any case.
- **A pair is the same record on both keys, which it names.** A record that names its own
  key while the other key does not hold the same one is half of a pair: a write that broke
  off can leave it. It can be made whole or taken apart, and its other key gets no other pair.
- **A key that does something else is never put into a pair**, because the pair would replace
  that work. The page names the key and leads to the tab that shows its work. That is every record but the plain key of its own usage, zeros and
  a pair: also a pair with an unknown mode, one that does not name its key, and one whose other
  key is not on this keyboard. Fn and the four keys above the number pad can never be in a pair.
- **A change of a pair touches only its two records.** They are looked at in the table that is
  read right before the write. If a key has other work or another pair by then, or 40 pairs are
  stored already, nothing is written and the caller is told that the keys were changed. When a
  first write broke off before that, it may have left half of the pair. All 512 bytes must read
  back as written. Nothing is written when the pair is stored already, also with its keys in the
  other order when that means the same. Taking a pair apart writes the plain key, not zeros, and
  only to the keys that hold the pair.
- **What a key does is changed in one record of one table**, looked at in the table that is read
  right before the write. If the key does something else by then than the page showed, nothing is
  written and the caller is told; for a record that we do not know, its four bytes are compared.
  When a first write broke off, the wanted record may be there already, and the table is still sent
  whole once more. If the key does something else by then, that is an error, not a refusal: the first
  write may have left a part. All 512 bytes must read back as written. Nothing
  is written when the key does the wanted work already, because a write makes the light
  blink. Only a change that gives a key a macro or takes one from it is written even then, for the
  same reason as the macros: the end of an earlier write may be missing.
- **The default of a key is written as its record of the factory table, never as zeros**, which are
  only read as the default. For Del with Fn it is the plain Del, not the reset.
- **No change puts the factory reset on a key**: not `0D 00 00 01` and not zeros, in both tables.
  It is no work that can be asked for, and right before every write of a table of keys or pairs the
  driver compares it with the one it read and refuses it if a position would get one of the two
  records anew. Those that the keyboard holds already are written back as they are.
- **A record is known only in the exact form that we would write**, for the keys, media keys, mouse
  and functions in "Keys". Any other keeps its bytes and is shown as unknown: right modifiers,
  usages that no key of this keyboard has, `05 03 00 00`, a pair in the table with Fn, and a macro
  with another mode or count than those in "Macros". Such a macro still counts as used by the key.
  `0D 00 00 01` is read as the reset on every key.
- **Refused before anything is sent:** Fn in both tables, F1 to F12 with Fn, a key of a pair (it is
  taken apart first), and the functions `05`, `4B` and `9E` as a choice. They are named when they
  are read, and come back to their own key as its default.
- **Of a table of keys that reads back wrong the error names only the position**, because its bytes
  tell what the user types.
- **The macros are always written and compared whole**: 912 bytes, the free part as zeros, so that
  nothing of a removed macro stays. Never more than 512 bytes after the index.
- **No key may point to a missing macro**, because it would play all of them. The driver takes no
  macro away while a record in one of the two tables names it, and reads the index right before it
  gives a key a macro. A record counts at every position, also where this keyboard has no key and
  with a mode that we do not know.
- **Macros of another program are not read, changed or shown.** The driver compares the index with
  that of our own macros first, and reads the rest only when it can be ours. It tells the app
  the numbers in the index and whose the block is, never what is in it.
- **A write of the macros that broke off can be told**: every packet of the block is then that of
  the macros before or after the change. It counts for the packets of both connections, because the
  switch may be moved in between.
- **Macros that read as wanted after a write that broke off are not finished**: the last packets hold
  mostly zeros, before and after, so only the last-packet mark may be missing, and what the keyboard
  does without it is not known. If it dropped the write when it is switched off, a key could name a
  missing macro. So a change of the macros always writes the whole block, and removing all macros
  always writes both tables of keys and the block, whatever they hold.
- **Removing all macros works from every state.** Every record `06` in both tables gets the default
  of its position, or `02 00 00 00` where no key of ours is; only then the block gets zeros. What was
  in it is not read.
- **Pauses are stored as real time / 1.23**, rounded and never below 10.
- **Of macros that read back wrong the error names only the offset**, because their bytes tell what
  somebody typed.
- **The page says what a change cannot undo, before it is made**: for unknown work, for
  a function that is not offered (a key can have it from elsewhere, for example "connect again" on
  G), for the reset, which can only be turned off, and for the last key known to have `16`, `66` or
  `9E`: what is locked or switched off then may stay so until a key with that function is pressed.
  That was not tried with `9E`. A key of the other table counts only if that table was read. Of the
  reset it says what the key does then: with Fn, a key without a shortcut in the factory table types
  itself; every other one does its usual work again.
- **A key with Fn that has no shortcut is called "no shortcut"**, not by what it types, because
  a key that has other work without Fn was not tried with Fn.
- **Whether the pairs are switched on is unknown until Fn+S is pressed**, because nothing asks
  for it. The app remembers what the keyboard told last (`pairs_on` in `settings.ini`), over a restart
  and for every connection, and shows it as a sign, not as a switch. If they were switched on another
  computer, or while the app did not run, the sign is wrong until Fn+S is pressed again.
- **A debounce level outside `1..5` is shown as unknown**, not as an error. A change keeps all
  other bytes of the settings. The page shows the levels without a number of milliseconds,
  because none is known.
- **Key colors are written before the light that shows them**, so that the old ones never
  show. The light is read after them and written only if it does not show the key colors
  yet, because Fn may have changed it. Its brightness, speed and known color stay.
- **At the exit a waiting change of key colors or of a pair is still sent**, unless there is no
  backup yet. The app waits 2 s for it, and a whole change took 1.05 s on the receiver [O]. One
  that would not be done by then, such as one right after another, is left out, so that no
  table is half written. Only one that breaks off and is repeated may still not fit; then some
  keys can keep what they had, which the page shows when it reads them.
- **Only the user turns the key colors on**: with a new color or with the button for it. Looking
  at them on the page writes nothing, and taking a color back writes the table alone, so an
  effect goes on.
- **One choice is one write of the table.** A drag shows its colors on the page and is written
  when the mouse is let go; a held key makes one step. The reason: a change takes about 1 s on
  the receiver and may blink [O]. A color that all the asked keys have already writes no table.
  A key whose record holds no color counts as dark there: the driver would write black to it,
  but the page takes it for dark already and does not ask for that alone.
- **The view of the key colors has the brightness too**, because it works on them [O].
- **The key colors are read only for the page that shows them**: when it comes into view, when
  the keyboard is back while it is, and after a failed change. That is the whole table, 22
  requests on the receiver and 10 on the cable, so never on a timer. A read that
  failed is tried once more when the keyboard answers again, as it may have slept. After
  two in a row, only the report of waking, a new connection or the user is a reason for the
  next one: a keyboard that answers everything else would be read again and again.
- **Of the Fn shortcuts only Fn+S is known to be reported**, so the settings are read again when the
  keyboard wakes and when its page is opened. The light is also read with the battery,
  every 5 seconds, but only for 30 seconds after the user came to the page that shows it, or
  after it changed.
- **Reading the light keeps the keyboard awake**, unlike reading the battery. With a sleep
  time of one minute and both read every 5 seconds it was still awake after four and a half
  minutes; with only the battery it fell asleep [O]. So the light is never read all the time.
  With the limit of 30 seconds it fell asleep 80 seconds after the last read of the light [O].

## Never send

- `AA 0F` (factory reset, and with the part `04` it erases the macros) and `AA 80` to `AA 86` (firmware, bootloader, serial
  number) [S1]. "Restore defaults" must write normal settings instead.
- In both tables of keys, the record `0D 00 00 01` or zeros for any position that did not have just that.
- A record `06` whose number has no entry in the index, a part of the block of macros, or more than
  912 bytes of it.
- `0x1C`: it can be read, but the app does not need it, because the factory table is known.
- A lighting block as it was read, see "Lighting".
- Any command that is not in the table above.
- Anything to the Bluetooth service `FEE0`: the example of the chip's maker uses
  this service for firmware updates [S4], and the notes on a related keyboard
  come to the same result [S5].

## Open questions

- Does anything tell that the light was switched off with Fn+Print Screen?
- With a function of the light on another key, brightness and speed moved by 2 or 3 levels where
  one press was asked for. Does a held key repeat it?
- How fast may writes follow? Light writes 0.6 s apart were all answered.
- Which write of the key colors blinks: that of the table, that of the light that shows them,
  or both? About 3 blinks came with 3 writes of the table and 5 of the light.
- Does a write of the settings blink too?
- Is Fn+S reported on the cable, and do pairs stay switched off when the battery was empty?
- What does byte `18` of the device info say when the battery is full?
- What do the settings bytes `1`, `2`, `5..55` do?
- `Fn+B` lights the keys 1, 2 and 3 at 35 %. Is that one key for every 10 %?
- How long may a reply take? With a request every 20 seconds, 3 of 9 replies came
  later than 500 ms, so the wait must be longer than that of the configurator.
- When does the receiver report that the keyboard fell asleep or woke up, and when not?
- Does it ever fall asleep on the cable?
- Do writes of the table of keys with Fn work on the cable? The driver sends them there like the
  macros and the table of keys without Fn, which work.
- Does the keyboard keep a write whose last-packet mark never came, also when it is switched off?
- Can the 3072 bytes for macros be used? Does the keyboard fall asleep while a macro
  holds a key?
- What does a key do whose macro has a number above 99?

## Sources

- [C] our own [recording](captures/sonix-alu104-onionite.md), 2026-12-26
- [O] observed on the same keyboard on the same day: what it showed, what did not come,
  and the checks on the cable, whose raw packets were not kept; the modes `1` to `19`,
  the video of them, Bluetooth and the change of key colors on 2026-12-27; the macros and
  the color of the light on 2026-12-28
- [S1] the vendor's web configurator, app.darkproject.eu, read on 2026-12-26;
  facts only. Confirmed only where [C] or [O] is named too.
- [S2] [ajazz-mk87](https://github.com/w32394045-dotcom/ajazz-mk87): notes and code
  for a related keyboard; the writes are confirmed: our recording
- [S3] the vendor's manual of the Onionite 87;
  the charging part is confirmed for the 104 [O]
- [S4] [openwch/ch583](https://github.com/openwch/ch583), example
  `BackupUpgrade_OTA`
- [S5] [ak35i-v3-max-macos-control-center](https://github.com/Ike-li/ak35i-v3-max-macos-control-center),
  `docs/STATIC_REVERSING.md`
- [S6] [AJAZZ-AK820-Pro-Driver](https://github.com/igordev96/AJAZZ-AK820-Pro-Driver),
  `docs/01-protocol.md`: the lighting block and mode numbers of the AK820 Pro
- [S7] [ak820-rs](https://github.com/deddroid/ak820-rs): the same, and the directions,
  which it says it checked on its keyboard
- [S8] [ak820pro-modder](https://github.com/wsclx/ak820pro-modder): the same block and
  mode numbers
- [S9] [keymotion](https://github.com/cebersaban44-rgb/keymotion) and
  [battery-hub](https://github.com/battery-hub/battery-hub): the report of the lost link
