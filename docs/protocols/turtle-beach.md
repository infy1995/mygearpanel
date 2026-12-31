# Turtle Beach headset protocol

> For: driver authors. Contains: how the settings of the Stealth Pro II are read and changed, with sources, and open questions.

The protocol of the Turtle Beach Stealth Pro II headset, spoken with its USB
transmitter. The headset stores its settings itself and confirms a change.
Every row below was seen in the USB traffic of one real headset.

## Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |
| Stealth Pro II | charging hub, a transmitter too | `0x10F5` | `0x2287` | interface 3, usage page `0xFF13`, usage `0x0001` |
| Stealth Pro II | small USB transmitter | `0x10F5` | `0x2288` | the same usage page and usage |

Both transmitters speak the same protocol, and the USB product name of both is
`Stealth Pro II PC`. `0x2289` is the headset itself (`Inf`, `110`). Source: [S8].

### Several transmitters

The headset can be paired with several transmitters, in one computer or in
several.

- **It answers through only one of them**, seen each time: the one that it
  connected to first after it was switched on. Neither switching the sound to
  the other nor unplugging the first changes that; switching the headset off
  and on does.
- The other transmitter takes the requests and stays silent, with flag `00`,
  as with a headset that is switched off. So a program there cannot tell the
  two apart. With both in one computer the vendor application did not find the
  headset at all.
- `TX1` describes the transmitter that answers, `TX2` another one. `TX3` and
  `TX4` were empty, and so was `TX2` after the headset was switched off and on
  without the hub.

Each of these records has one key: `400`, `420`, `440` or `460`. Its value is
`{"info":[...],"control":[...]}`. What is known of `info`:

| Value | What it is |
| ----- | ---------- |
| 1 | 0 for an empty place, 2 if the sound was switched to this transmitter, else 1 |
| 4 | the spare battery of the hub in %, 255 without one; the small transmitter has 0 |
| 6 | the vendor ID of the transmitter in hexadecimal digits [S9] |
| 7 | the product ID of the transmitter in hexadecimal digits |
| 8 | the version of its firmware (see "Firmware versions"), empty for an empty place [S9] |

`control` has the lights of the hub as values 2 and 3. The small
transmitter has them too, at 100, but no lights. Source: [S8].

Vendor application process names observed on Windows (Swarm II):
`Turtle Beach Swarm II.exe`, `Turtle Beach Device Service.exe`,
`Turtle Beach Swarm II Session Monitor.exe`,
`Turtle Beach Global System Media Control.exe`. The session monitor keeps
running after Swarm II is closed and takes no reports [S3]; which of the others
talk to the headset is not known.

## Report format

Reports carry frames, a frame carries one CoAP message, and the message
carries JSON.

| Direction | Report | Layout |
| --------- | ------ | ------ |
| to the headset | output report `0x06`, 62 bytes, padded with `00` | `06 <length A> 05 5A <length B> 02 99 <CoAP message>` |
| from the headset | input report `0x07`, 62 bytes | `07 <payload length> <flag> <payload>` |

- Lengths A and B are 16 bits, little endian. B counts the bytes from
  `02 99` to the end of the message; A is B + 4.
- The payloads of the input reports form one stream. A frame in it is
  `05 5B <length B> 02 99 <CoAP message>`. A frame can span several reports,
  and a report can hold the end of one frame and the start of the next, so
  join the payloads and cut them by length B.
- The flag is `00`. From the moment the headset is switched on until the
  computer sends something it is `80`, also in empty reports.
- Frames with other bytes in place of `02 99` exist (see "Open questions").
  Skip them by their length.
- **The headset never sends a report on its own.** Ask for each one with
  GET_REPORT; an empty one has payload length 0. The transmitter keeps the
  reports until somebody asks: an answer was still complete after 5 s. So
  after a request, ask about every 10 ms until the answer is complete (0.15 to
  0.2 s, 15 to 16 requests).
- A change notification waits in the transmitter in the same way. It is there
  soon after the change (the microphone was muted within 1 to 2 s of a signal
  to the person, with their reaction), and one GET_REPORT without a request
  picks it up [S3].
- **A headset that is switched off answers nothing.** The transmitter still
  takes the requests. After switching on it answers the next request within
  0.4 s.
- When nobody asks for a long time, the oldest reports are lost, and the stream
  can start in the middle of a frame. Look for the next `05 5B`.
- **Only one program should read at a time.** A report is handed out once, so
  two readers would take parts of each other's answers.

- Send at most a few requests before their answers came: with two or four
  reads at once every answer arrived (15 of 15 rounds of all 8 records), with
  eight one was missing in 3 of 15 rounds.

Source: [S1]; the output frame also [S2]; how reports are fetched, and the
headset switched off and on, [S3].

### Messages

Standard CoAP (RFC 7252, observe: RFC 7641), version 1 with an 8-byte token.
`mm mm` is the message ID, `tt` the token; both count up by one per request.

| Message | Bytes |
| ------- | ----- |
| read a record and observe it | `48 01 mm mm <token> 61 00 53 <name>`: GET, Observe 0, Uri-Path = the name |
| read a record once | `48 01 mm mm <token> B2 42 54` for `BT`: the same without Observe; the driver does not use it |
| write | `48 03 mm mm <token> B7 73 65 74 5F 6B 76 70 FF <JSON>`: PUT, Uri-Path `set_kvp` |
| reply to a read | `68 45 mm mm <token> <options> FF <JSON>`: message ID and token of the request |
| reply to a write | `68 43 mm mm <token>`: no payload, after 0.10 to 0.24 s |
| change notification | `58 45 mm mm <token> 61 <sequence> <options> FF <JSON>`: non-confirmable |
| notification refused by the computer | `70 00 mm mm`: reset, sent for a token the program does not know |

The path byte is not a letter of the name: its lower half is the length of the name, and its
upper half the distance to the option before it, as the path is option 11 and Observe
option 6. So `53` is a name of 3 letters after Observe, and `B2` one of 2 letters without it.
Source: [S1]; the read request also [S2], the one without Observe [S8].

## Commands

### Read a record

- Request: a GET for the name of the record, e.g. `GSI`.
- Response: `{"OR":"GSI","KVP":{"240":"100","250":"0", ...}}`, with every key
  of the record. Keys are lower case hexadecimal without `0x`, and all values
  are text.
- After a read with Observe the headset sends changes of the record as
  `{"UP":"Mic","KVP":{"620":"0"}}`, with only the keys that changed.
- A GET for `index` answers with the names of all 26 records.
- Source: [S1], [S2]

### Write a value

- Request: a PUT with one key, e.g. `{"0x620":"30"}`. Here the key starts with
  `0x`, unlike in the answers.
- Response: an empty reply, and a change notification with the value the
  headset took. It can differ from the one sent: an equalizer band set to
  `51` came back as `50`, and `-52` as `-50`.
- Source: [S1]

### Status

Read only.

| Record | Key | Meaning | Values |
| ------ | --- | ------- | ------ |
| `GSI` | `240` | battery | 0 to 100 % |
| `GSI` | `250` | charging cable connected | 0, 1 |
| `Mic` | `600` | microphone muted by moving it on the headset | 0, 1 |

Source: [S1], the battery and charging also [S2].

### Settings

| Record | Key | Setting | Values |
| ------ | --- | ------- | ------ |
| `GSI` | `280` | auto shut-off | 0 never, 1 after 5 min, 2 after 10 min, 3 after 20 min, 4 after 30 min |
| `GSI` | `2e0` | wake on motion | 0, 1 |
| `3DT` | `500` | audio driver mode | 0 Turtle Beach, 1 Waves, 2 Dolby |
| `Mic` | `610` | microphone sensitivity | 0 to 100 |
| `Mic` | `620` | microphone monitoring (sidetone) | 0 to 100 |
| `SAF` | `700` | noise gate | 0, 1 |
| `SAF` | `710` | noise gate level | 0 to 100 |
| `SAF` | `720` | Superhuman Hearing | 0, 1 |
| `SAF` | `730` | Superhuman Hearing mode | 0 Legacy, 1 Footsteps, 2 Gunshots |
| `SAF` | `740` | Superhuman Hearing level | 0 to 100 |
| `SAF` | `750` | noise cancellation | 0, 1 |
| `SAF` | `760` | balance | 0 ambient sound to 100 noise cancellation |
| `Enc` | `a20` | function of the wheel | 1 microphone monitoring, 2 game/chat mix, 3 bass, 4 treble, 5 noise gate |
| `Btn` | `b20` | function of the button | 0 noise cancellation, 1 next game preset, 2 noise gate |
| `AQG` | `1210` | game equalizer preset | 0 custom, 1 Signature, 2 Bass, 3 Bass & Treble, 4 Vocal |
| `AQG` | `1220` to `1290`, `12a0`, `12b0` | game equalizer bands: 32, 63, 125, 250, 500 Hz, 1, 2, 4, 8, 16 kHz | tenths of a dB, -90 to 90 |
| `AQM` | `1310` | microphone equalizer preset | 0 custom, 1 Signature, 2 Full, 3 Clarity, 4 Smooth |
| `AQM` | `1320` to `1390`, `13a0`, `13b0` | microphone equalizer bands: 100, 160, 250, 400, 630 Hz, 1, 1.6, 2.5, 4, 6.3 kHz | tenths of a dB, -90 to 90 |
| `TX1` | `401`, `402` | brightness of charging hub LED 1 and 2, only if `TX1` is the hub | 0 to 100 |

- Moving a band makes the preset 0 (custom) and clears its name (`12c0`,
  `13c0`); choosing a preset sets the bands. Everything that changed arrives
  in one notification.
- Every write to the game equalizer, a preset or a band, switches Superhuman Hearing (`720`)
  off. Switching it on changes nothing in the equalizer [S7].
- The levels `710`, `740` and `760` are taken and kept while their switch is off. `760` came
  back as 40 after 42, and `710` and `740` as sent [S7].
- The headset rounds the gain of a band to the nearest 5 (0.5 dB): `4` and `6`
  came back as `5`, `14` as `15`, `-11` as `-10` [S3]. The bands of a preset
  can lie between the steps, e.g. -11.
- A preset overwrites the bands, and we know no way to get the user's own back
  from the headset. The driver writes them again one by one, only those that
  differ: ten took 1.1 to 1.4 s, and all came back as sent [S5].
- `610` follows the microphone level of Windows. The vendor application first
  sets that level (USB audio request SET_CUR), the headset reports the new
  `610`, and only then the application writes `0x610` with the same value.
  Writing `0x610` alone works too: 100 to 70 was confirmed and read back [S3].
- The headset was switched off in the middle of a loop that wrote a preset and then ten
  bands. Afterwards it had the whole preset and none of the bands [S7]. We do not know
  whether bands are stored only later, or the first one was not taken yet.
- `401` and `402` are only for writing. They are read as the second and third
  value of `control` in record `TX1`:
  `{"OR":"TX1","KVP":{"400":{"info":[...],"control":["0","51","100"]}}}`.
- The ends of the ranges are the ends of the sliders in the vendor
  application. The values we saw are in the capture file.
- The other values of `control`, `info` and the keys that are not listed here
  are not understood.
- Source: [S1]

### Own presets

Each of the two equalizers has five places for presets of the user's own in the headset. We
only read them.

- `1210` or `1310` is 16 while the first place of its equalizer is in use [S6]. The numbers
  17 to 20 are probably the other four; we did not try them.
- To save one, the vendor application writes 16 to the preset, then the ten bands and the
  name (`12c0`, `13c0`). The headset copies the bands and the name to the record `CG1` or
  `CM1`, which belongs to that place. To choose it later, one write of 16 is enough. To
  delete it, the application writes its name to `1610` or `1630`, and then preset 1 [S6].

### Values that we only read

| Record | Key | What it is |
| ------ | --- | ---------- |
| `TX1` to `TX4` | the place of the hub, fourth value of `info` | charge of the spare battery in the hub in %, 255 without one |
| `3DT` | `510` | mix of the wheel: 0 only chat to 100 only game |
| `GSI` | `2a0` | volume, the one of Windows |
| `BT` | `340` | volume of the Bluetooth device, 0 to 100; the driver does not read it |
| `BT` | `320` | strength of its signal in dBm, sent by itself every 10 s |

- A changed spare battery is told by itself, also while the small transmitter answers: taken
  out and put back, `UP` of `TX2` came with 255 and then with 100 [S8].
- `BT` read without observe is answered once and nothing follows. With observe `320` comes
  every 10 s, until the record is read with observe 1 [S8].
- `340` followed the volume of a phone while the hub answered [S6]. Through the small
  transmitter it was 47 with a phone connected [S8]. Without a phone it is 0. It
  followed the phone only while music played there.
- The wheel changed `510`, but the sound only while the vendor application ran with the
  audio driver mode 1 (Waves).
- Source: [S6]

### Firmware versions

| Record | Key | Version of |
| ------ | --- | ---------- |
| `Inf` | `130` | the headset |
| `TX1` | `400`, eighth value of `info` | the transmitter that answers |

- Read both records with the usual request. `Inf` was seen only with Observe, so the driver
  reads it that way too.
- A version is a text of four numbers. The vendor application leaves out a fourth number
  that is 0: `4.107.703.0` is its V4.107.703. We do the same, and nothing else is left out.
- **Which version belongs to which part is inferred from the record**: both were the same on
  our device. `Inf` describes the headset (`110` is its product ID), and in `TX1` the
  product ID of the transmitter stands beside the version.
- `TX2` to `TX4` were empty places with an empty text there. The version of a paired
  transmitter that does not answer was not seen.
- `120` of `Inf` identifies the device. It is never decoded, shown, logged or kept. The driver takes
  `130` and nothing else from the record.
- The vendor application also shows a version of its Waves software. That is a program on the
  computer, and its number was not in the traffic.
- Source: [S9]

### Backup

Before its first change, the app saves every setting of the table above that it can write,
in `headset-10f5-2287.bak`: one block for each key, with the number as two bytes, big endian.

- Not in it: the microphone sensitivity (`610`), which follows Windows, the audio driver
  mode (`500`), whether the microphone is muted (`600`), the presets of the user's own in
  `CG1` to `CG5` and `CM1` to `CM5`, and the name and the addresses of the devices.
- The lights of the charging hub are missing if the headset is not connected through it, and so is a setting that the
  headset does not give although it gives the record. A refused record, no answer or a
  missing value of an equalizer means that there is no backup, and then the headset is not
  changed.
- A preset goes back as a preset, without its bands. Without a preset the bands go back, in
  steps of 0.5 dB. A preset of the user's own (16 to 20) goes back as its bands too, so the
  headset then shows preset 0: its place may hold something else by now. While such a preset
  is chosen, the comparison says that the equalizer differs.
- A curve is never written while such a preset is chosen, as that is how the vendor
  application changes the stored one. The driver chooses preset 1 first. What the headset
  does with the stored preset when a single band is moved, we did not try.

## Privacy

The records `Inf`, `BT` and `TX1` to `TX4` hold device addresses, and `GSI`
holds the name of the headset (`220`). Never log or commit their raw text.

## Open questions

Observed but not understood. Never send these to a device.

- What a refused write answers, and a headset that is asleep.
- A frame that starts with `05 5D` instead of `05 5B` comes when the headset is
  switched on.
- Whether the subscriptions to changes survive switching the headset off. The
  driver reads everything again when a report has the flag `80`.
- Whether a session needs a first message. The vendor application starts with
  a frame that has `07 1c` in place of `02 99` and the single byte `00`, and
  the headset answers with the same bytes.
- What `500` does while the vendor application is not running. It was 0 then, and 1 in the
  capture. Opening the page of the headset in the application sets it to 1, and it stays 1
  when the application is closed [S6].
- `Ver` has the key `0` with `2.0.0`, which the vendor application does not show [S9].
- `140`, `150` and `160` of `Inf` were 1, 1 and 2 [S9].
- `290` goes from 3 to 5 while the charging cable is connected. It was 2 with the Bluetooth of
  the phone off and 3 with it on [S8].
- The record `CEC`: `1600` and `1620` became 1 with the first preset of the user's own for
  the game and for the microphone.
- Whether the computer can mute the microphone (`600`).
- How the lights of the hub are changed while it is `TX2`.

## Battery life

Not part of the protocol: a full battery of the Stealth Pro II lasts about
40 hours [S4]. MyGearPanel does not use this: the Battery tab shows only
what it measured itself.

## Decisions

- We use only our own USB recordings, the answers of the headset and public
  facts. The vendor application was not decompiled, and nothing was taken
  from its code or its files.
- The headset keeps its settings, and it can be used with two computers. So
  the driver reads them on connect and writes a value only when the user
  changes it. The app saves a backup before its first
  change, and the user's own curve of an equalizer right before a preset overwrites it.

## Sources

Knowledge, not code: we cite where a fact comes from; we never copy code
from it.

- [S1] Own USB capture of a Stealth Pro II, 2026-12-25:
  [captures/turtle-beach-stealth-pro-ii.md](captures/turtle-beach-stealth-pro-ii.md).
- [S2] BatteryHub, <https://github.com/ferloom/Wireless-Device-Battery-Monitor>:
  the read request, `240` and `250`. Confirmed by [S1].
- [S3] Own test with the vendor application closed, 2026-12-25: reads of `GSI`,
  `Mic` and `SAF`, first waiting for reports for 45 s, then asking for them at
  intervals from 0 to 100 ms and after pauses of 0.5 to 5 s; one write of
  `0x610`; writes of `0x1240` with 21 gains from -52 to 51, each read back;
  reads of one to eight records at once; and a read of `GSI` every 4 s while
  the headset was switched off and on.
- [S4] Notebookcheck, news about the Stealth Pro II,
  <https://www.notebookcheck.net/Turtle-Beach-unveils-the-Stealth-Pro-II-ANC-wireless-gaming-headset-with-longer-battery-life.1274874.0.html>,
  read 2026-12-26: battery life of one pack.
- [S5] Own test with the vendor application closed, 2026-12-27: for each equalizer, ten
  bands written, a preset chosen, the bands written again, each step read back.
- [S6] Own test, 2026-12-28: the vendor application was clicked through and its messages
  recorded, with a preset of the user's own saved and deleted for each equalizer; the wheel
  turned and the volume of a phone on Bluetooth changed while the records were read.
- [S7] Own test with the vendor application closed, 2026-12-29: levels written with their
  switches off; 16 settings written one after another, about 0.1 s each, and read back;
  with Superhuman Hearing on, nine other settings written, all values read after each;
  and the headset switched off while the game equalizer was written.
- [S8] Own test, 2026-12-29: both transmitters in one computer, read; the sound switched
  between them, each unplugged, the headset switched off and on, the spare battery taken out
  and put back, and Bluetooth of a phone switched off and on. Then only the small one, with
  the monitoring of the microphone written five times and read back.
- [S9] Own USB capture, 2026-12-31: Swarm II started and connected to the headset through the
  charging hub, about 80 s:
  [captures/turtle-beach-stealth-pro-ii.md](captures/turtle-beach-stealth-pro-ii.md),
  "Firmware versions".
