# Turtle Beach Stealth Pro II: recorded traffic

> For: driver authors who need real bytes. Contains: requests and answers recorded from a Stealth Pro II.

Requests and answers recorded from the owner's Stealth Pro II. Meaning and
sources: [turtle-beach.md](../turtle-beach.md). Tests copy bytes from here as
arrays, with a `// capture:` comment naming the entry.

- Date: 2026-12-25; "Firmware versions" 2026-12-31.
- Tool: USBPcap 1.5.4.0, only the port of the transmitter.
- Connection: USB transmitter (`10F5:2287`), interface 3, collection `FF13`
  usage `0x0001`.
- Firmware: not recorded on 2026-12-25; headset and transmitter 4.107.703 on 2026-12-31
  ("Firmware versions").
- Software running alongside: Swarm II; it sent every request below.
- Requests sent on 2026-12-25: reads, and writes of the settings named below. Every value
  was put back afterwards. On 2026-12-31: see "Firmware versions".
- Left out: the name of the headset (`xx`), and the records `Inf`, `BT` and
  `TX1` to `TX4` except for `control` and what "Firmware versions" shows, because they hold
  device addresses.

## Bytes

62-byte output reports; the padding with `00` is left out. The replies are
the CoAP messages without the report and the frame around them.

Read of `GSI`:

```text
> 06 18 00 05 5a 14 00 02 99 48 01 f6 04 23 00 00 00 00 00 00 00 61 00 53 47 53 49
```

Answer to a read of `3DT`:

```text
< 68 45 fb d6 0a 00 00 00 00 00 00 00 61 03 62 32 1f 21 01 ff 7b 22 4f 52 22 3a 22 33 44 54 22 2c 22 4b 56 50 22 3a 7b 22 35 30 30 22 3a 22 31 22 2c 22 35 31 30 22 3a 22 30 22 2c 22 35 32 30 22 3a 22 30 22 2c 22 35 33 30 22 3a 22 30 22 7d 7d
```

Notification, microphone muted by moving it:

```text
< 58 45 00 3b 0b 00 00 00 00 00 00 00 61 03 62 32 ef 21 01 ff 7b 22 55 50 22 3a 22 4d 69 63 22 2c 22 4b 56 50 22 3a 7b 22 36 30 30 22 3a 22 31 22 7d 7d
```

Microphone sensitivity, `610` = 70, and its reply:

```text
> 06 29 00 05 5a 25 00 02 99 48 03 fb e8 1c 00 00 00 00 00 00 00 b7 73 65 74 5f 6b 76 70 ff 7b 22 30 78 36 31 30 22 3a 22 37 30 22 7d
< 68 43 fb e8 1c 00 00 00 00 00 00 00
```

Microphone monitoring, `620` = 30:

```text
> 06 29 00 05 5a 25 00 02 99 48 03 fb ea 1e 00 00 00 00 00 00 00 b7 73 65 74 5f 6b 76 70 ff 7b 22 30 78 36 32 30 22 3a 22 33 30 22 7d
```

Microphone monitoring, `620` = 0:

```text
> 06 28 00 05 5a 24 00 02 99 48 03 fb eb 1f 00 00 00 00 00 00 00 b7 73 65 74 5f 6b 76 70 ff 7b 22 30 78 36 32 30 22 3a 22 30 22 7d
```

Game equalizer preset, `1210` = 2:

```text
> 06 29 00 05 5a 25 00 02 99 48 03 fb fd 31 00 00 00 00 00 00 00 b7 73 65 74 5f 6b 76 70 ff 7b 22 30 78 31 32 31 30 22 3a 22 32 22 7d
```

Game equalizer band 125 Hz, `1240` = 51:

```text
> 06 2a 00 05 5a 26 00 02 99 48 03 fc 03 37 00 00 00 00 00 00 00 b7 73 65 74 5f 6b 76 70 ff 7b 22 30 78 31 32 34 30 22 3a 22 35 31 22 7d
```

Charging hub LED 1, `401` = 51:

```text
> 06 29 00 05 5a 25 00 02 99 48 03 fc 25 59 00 00 00 00 00 00 00 b7 73 65 74 5f 6b 76 70 ff 7b 22 30 78 34 30 31 22 3a 22 35 31 22 7d
```

Auto shut-off, `280` = 0:

```text
> 06 28 00 05 5a 24 00 02 99 48 03 fc 2b 5f 00 00 00 00 00 00 00 b7 73 65 74 5f 6b 76 70 ff 7b 22 30 78 32 38 30 22 3a 22 30 22 7d
```

Frame before the first read, and its answer:

```text
> 06 07 00 05 5a 03 00 07 1c 00
< 05 5b 03 00 07 1c 00
```

## Microphone sensitivity

A USB audio request came about 0.25 s before each notification, and the write
about 0.25 s after it. Setup packet and data of the audio request:

```text
> 21 01 00 02 00 06 02 00 | a1 fa
< {"UP":"Mic","KVP":{"610":"70"}}
> {"0x610":"70"}
> 21 01 00 02 00 06 02 00 | 00 00
< {"UP":"Mic","KVP":{"610":"100"}}
> {"0x610":"100"}
```

## Writes and notifications

The JSON of every other write, in the order they were made, and the
notification that came with it.

```text
> {"0x620":"30"}
< {"UP":"Mic","KVP":{"620":"30"}}
> {"0x620":"0"}
< {"UP":"Mic","KVP":{"620":"0"}}
> {"0x700":"1"}
< {"UP":"SAF","KVP":{"700":"1"}}
> {"0x710":"30"}
< {"UP":"SAF","KVP":{"710":"30"}}
> {"0x710":"0"}
< {"UP":"SAF","KVP":{"710":"0"}}
> {"0x700":"0"}
< {"UP":"SAF","KVP":{"700":"0"}}
> {"0x750":"1"}
< {"UP":"SAF","KVP":{"750":"1"}}
> {"0x760":"30"}
< {"UP":"SAF","KVP":{"760":"30"}}
> {"0x760":"100"}
< {"UP":"SAF","KVP":{"760":"100"}}
> {"0x750":"0"}
< {"UP":"SAF","KVP":{"750":"0"}}
> {"0x720":"1"}
< {"UP":"SAF","KVP":{"720":"1"}}
> {"0x730":"1"}
< {"UP":"SAF","KVP":{"730":"1"}}
> {"0x730":"2"}
< {"UP":"SAF","KVP":{"730":"2"}}
> {"0x730":"0"}
< {"UP":"SAF","KVP":{"730":"0"}}
> {"0x740":"30"}
< {"UP":"SAF","KVP":{"740":"30"}}
> {"0x740":"70"}
< {"UP":"SAF","KVP":{"740":"70"}}
> {"0x720":"0"}
< {"UP":"SAF","KVP":{"720":"0"}}
> {"0x1210":"2"}
< {"UP":"AQG","KVP":{"1210":"2","1220":"50","1230":"50","1240":"35","12c0":"Bass Boost"}}
> {"0x1210":"3"}
< {"UP":"AQG","KVP":{"1210":"3","1280":"30","1290":"50","12a0":"50","12b0":"50","12c0":"Bass & Treble Boost"}}
> {"0x1210":"4"}
< {"UP":"AQG","KVP":{"1210":"4","1220":"0","1230":"0","1240":"20","1250":"35","1260":"35","1270":"35","1280":"20","1290":"0","12a0":"0","12b0":"0","12c0":"Vocal Boost"}}
> {"0x1210":"1"}
< {"UP":"AQG","KVP":{"1210":"1","1240":"0","1250":"0","1260":"0","1270":"0","1280":"0","12c0":"Signature Sound"}}
> {"0x1220":"51"}
< {"UP":"AQG","KVP":{"1210":"0","1220":"50","12c0":""}}
> {"0x1230":"51"}
< {"UP":"AQG","KVP":{"1230":"50"}}
> {"0x1240":"51"}
< {"UP":"AQG","KVP":{"1240":"50"}}
> {"0x1250":"51"}
< {"UP":"AQG","KVP":{"1250":"50"}}
> {"0x1260":"51"}
< {"UP":"AQG","KVP":{"1260":"50"}}
> {"0x1270":"-52"}
< {"UP":"AQG","KVP":{"1270":"-50"}}
> {"0x1280":"-52"}
< {"UP":"AQG","KVP":{"1280":"-50"}}
> {"0x1290":"-52"}
< {"UP":"AQG","KVP":{"1290":"-50"}}
> {"0x12a0":"-52"}
< {"UP":"AQG","KVP":{"12a0":"-50"}}
> {"0x12b0":"-52"}
< {"UP":"AQG","KVP":{"12b0":"-50"}}
> {"0x1210":"2"}
< {"UP":"AQG","KVP":{"1210":"2","1240":"35","1250":"0","1260":"0","1270":"0","1280":"0","1290":"0","12a0":"0","12b0":"0","12c0":"Bass Boost"}}
> {"0x1210":"1"}
< {"UP":"AQG","KVP":{"1210":"1","1220":"0","1230":"0","1240":"0","12c0":"Signature Sound"}}
> {"0x1310":"2"}
< {"UP":"AQM","KVP":{"1310":"2","1320":"-30","1330":"50","1340":"50","1350":"30","1370":"-11","13c0":"Full"}}
> {"0x1310":"3"}
< {"UP":"AQM","KVP":{"1310":"3","1330":"-30","1340":"-20","1350":"0","1370":"0","1380":"30","1390":"40","13a0":"40","13c0":"Clarity"}}
> {"0x1310":"4"}
< {"UP":"AQM","KVP":{"1310":"4","1320":"0","1330":"0","1340":"0","1360":"-20","1370":"-20","1380":"0","1390":"20","13a0":"20","13c0":"Smooth"}}
> {"0x1310":"1"}
< {"UP":"AQM","KVP":{"1310":"1","1360":"0","1370":"0","1390":"0","13a0":"0","13c0":"Signature Sound"}}
> {"0x1320":"51"}
< {"UP":"AQM","KVP":{"1310":"0","1320":"50","13c0":""}}
> {"0x1330":"51"}
< {"UP":"AQM","KVP":{"1330":"50"}}
> {"0x1340":"51"}
< {"UP":"AQM","KVP":{"1340":"50"}}
> {"0x1350":"51"}
< {"UP":"AQM","KVP":{"1350":"50"}}
> {"0x1360":"51"}
< {"UP":"AQM","KVP":{"1360":"50"}}
> {"0x1370":"-52"}
< {"UP":"AQM","KVP":{"1370":"-50"}}
> {"0x1380":"-52"}
< {"UP":"AQM","KVP":{"1380":"-50"}}
> {"0x1390":"-52"}
< {"UP":"AQM","KVP":{"1390":"-50"}}
> {"0x13a0":"-52"}
< {"UP":"AQM","KVP":{"13a0":"-50"}}
> {"0x13b0":"-52"}
< {"UP":"AQM","KVP":{"13b0":"-50"}}
> {"0x1310":"2"}
< {"UP":"AQM","KVP":{"1310":"2","1320":"-30","1350":"30","1360":"0","1370":"-11","1380":"0","1390":"0","13a0":"0","13b0":"0","13c0":"Full"}}
> {"0x1310":"1"}
< {"UP":"AQM","KVP":{"1310":"1","1320":"0","1330":"0","1340":"0","1350":"0","1370":"0","13c0":"Signature Sound"}}
> {"0xb20":"1"}
< {"UP":"Btn","KVP":{"b20":"1"}}
> {"0xb20":"2"}
< {"UP":"Btn","KVP":{"b20":"2"}}
> {"0xb20":"0"}
< {"UP":"Btn","KVP":{"b20":"0"}}
> {"0xa20":"1"}
< {"UP":"Enc","KVP":{"a20":"1"}}
> {"0xa20":"3"}
< {"UP":"Enc","KVP":{"a20":"3"}}
> {"0xa20":"4"}
< {"UP":"Enc","KVP":{"a20":"4"}}
> {"0xa20":"5"}
< {"UP":"Enc","KVP":{"a20":"5"}}
> {"0xa20":"2"}
< {"UP":"Enc","KVP":{"a20":"2"}}
> {"0x401":"51"}
< {"UP":"TX1","KVP":{"400":{"info":[left out],"control":["0","51","100"]}}}
> {"0x402":"26"}
< {"UP":"TX1","KVP":{"400":{"info":[left out],"control":["0","51","26"]}}}
> {"0x401":"100"}
< {"UP":"TX1","KVP":{"400":{"info":[left out],"control":["0","100","26"]}}}
> {"0x402":"100"}
< {"UP":"TX1","KVP":{"400":{"info":[left out],"control":["0","100","100"]}}}
> {"0x2e0":"0"}
< {"UP":"GSI","KVP":{"2e0":"0"}}
> {"0x2e0":"1"}
< {"UP":"GSI","KVP":{"2e0":"1"}}
> {"0x280":"0"}
< {"UP":"GSI","KVP":{"280":"0"}}
> {"0x280":"2"}
< {"UP":"GSI","KVP":{"280":"2"}}
> {"0x280":"1"}
< {"UP":"GSI","KVP":{"280":"1"}}
> {"0x280":"4"}
< {"UP":"GSI","KVP":{"280":"4"}}
> {"0x280":"3"}
< {"UP":"GSI","KVP":{"280":"3"}}
> {"0x280":"1"}
< {"UP":"GSI","KVP":{"280":"1"}}
> {"0x500":"0"}
< {"UP":"3DT","KVP":{"500":"0"}}
> {"0x500":"2"}
< {"UP":"3DT","KVP":{"500":"2"}}
> {"0x500":"1"}
< {"UP":"3DT","KVP":{"500":"1"}}
```

## Other notifications

Charging cable connected, microphone muted and unmuted, cable disconnected,
battery level:

```text
{"UP":"GSI","KVP":{"250":"1"}}
{"UP":"GSI","KVP":{"290":"5"}}
{"UP":"Mic","KVP":{"600":"1"}}
{"UP":"Mic","KVP":{"600":"0"}}
{"UP":"GSI","KVP":{"290":"3"}}
{"UP":"GSI","KVP":{"250":"0"}}
{"UP":"GSI","KVP":{"240":"100"}}
```

## Records

Answer to a read of `index`:

```text
["Ver","Inf","GSI","BT","TX1","TX2","TX3","TX4","3DT","Mic","SAF","Enc","Btn","AQG","AQM","CEC","CG1","CG2","CG3","CG4","CG5","CM1","CM2","CM3","CM4","CM5"]
```

Answers to reads:

```text
{"OR":"GSI","KVP":{"200":"1","210":"0","220":"xx","230":"2","240":"99","250":"0","260":"100","270":"0","280":"1","290":"3","2a0":"20","2b0":"60","2c0":"50","2d0":"78","2e0":"1"}}
{"OR":"3DT","KVP":{"500":"1","510":"0","520":"0","530":"0"}}
{"OR":"Mic","KVP":{"600":"0","610":"100","620":"0","630":"1","640":"1","650":"0"}}
{"OR":"SAF","KVP":{"700":"0","710":"0","720":"0","730":"0","740":"70","750":"0","760":"100"}}
{"OR":"Enc","KVP":{"a00":"1","a10":"2","a20":"2","a30":"50"}}
{"OR":"Btn","KVP":{"b00":"0","b10":"0","b20":"0"}}
{"OR":"AQG","KVP":{"1200":"0","1210":"1","1220":"0","1230":"0","1240":"0","1250":"0","1260":"0","1270":"0","1280":"0","1290":"0","12a0":"0","12b0":"0","12c0":"Signature Sound"}}
{"OR":"AQM","KVP":{"1300":"0","1310":"1","1320":"0","1330":"0","1340":"0","1350":"0","1360":"0","1370":"0","1380":"0","1390":"0","13a0":"0","13b0":"0","13c0":"Signature Sound"}}
{"OR":"TX1","KVP":{"400":{"info":[left out],"control":["0","100","100"]}}}
```

## Firmware versions

Recorded 2026-12-31 while Swarm II started and connected to the headset. It shows V4.107.703
for the headset and for the transmitter. The recording was deleted afterwards, because it held
device addresses. On its start Swarm II read every record and wrote one setting, `500` from 0
to 1; this was not put back.

Read of `Inf`, with the message ID (`mm`) and the token (`tt`) left out:

```text
> 48 01 mm mm tt tt tt tt tt tt tt tt 61 00 53 49 6e 66
```

The answers to the reads of `Inf` and `TX1`. What is not needed for the versions is left out:

```text
{"OR":"Inf","KVP":{"100":[vendor ID],"110":"2289","120":[left out],"130":"4.107.703.0","140":[left out],"150":[left out],"160":[left out]}}
{"OR":"TX1","KVP":{"400":{"info":[[left out],[left out],[left out],[left out],[left out],"10F5","2287","4.107.703.0"],"control":[left out]}}}
```
