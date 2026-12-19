# Logitech PRO X Superlight 2: recorded traffic

Raw request and reply bytes recorded from the owner's PRO X Superlight 2.
Meaning and sources: [logitech.md](../logitech.md). Tests copy bytes from
here as arrays, with a `// capture:` comment naming the entry.

- Date: 2026-12-19.
- Tool: a throwaway script outside the repository that wrote short
  requests to the receiver's collection `FF00` usage `0x0001` (interface 2,
  Col01), long requests to usage `0x0002` (Col02), and read both. Entries
  marked "(hid send)" were made with `omnigear hid send`, which writes and
  reads usage `0x0001` only.
- Connection: LIGHTSPEED receiver `046D:C54D`, receiver slot 1 (device
  index `0x01`).
- Firmware: mouse 32.5.29, receiver 7.2.11 (as given by the owner from
  G HUB; not read by us).
- Software running alongside: G HUB. Its requests and replies (other
  software IDs) arrived on the same collections and are left out.
- Requests sent: read only. Software ID `0xA` or `0xB` unless noted.

## Receiver

Receiver ping, 2.0 request to index `0xFF` (hid send,
request typed by hand with software ID 0):

```text
> 10 ff 00 10 00 00 00
< 10 ff 8f 00 10 01 00
```

Ping to slot 1 while the mouse was asleep (hid send):

```text
> 10 01 00 1a 00 00 5a
< 10 01 8f 00 1a 08 00
```

## Root (0x0000)

Ping, short request:

```text
> 10 01 00 1a 00 00 5a
< 11 01 00 1a 04 02 5a 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Ping, long request:

```text
> 11 01 00 1b 00 00 5b 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 1b 04 02 5b 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x0001`:

```text
> 10 01 00 0a 00 01 00
< 11 01 00 0a 01 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x1004`:

```text
> 10 01 00 0a 10 04 00
< 11 01 00 0a 06 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x2202`, short and long request:

```text
> 10 01 00 0a 22 02 00
< 11 01 00 0a 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 11 01 00 0b 22 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
< 11 01 00 0b 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x8061`:

```text
> 10 01 00 0a 80 61 00
< 11 01 00 0a 0c 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeature `0x8100`:

```text
> 10 01 00 0a 81 00 00
< 11 01 00 0a 0d 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Feature set (0x0001, index 0x01)

getCount:

```text
> 10 01 01 0a 00 00 00
< 11 01 01 0a 20 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

getFeatureId of index `0x09`:

```text
> 10 01 01 1a 09 00 00
< 11 01 01 1a 22 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Unified battery (0x1004, index 0x06)

getStatus (function 1):

```text
> 10 01 06 1a 00 00 00
< 11 01 06 1a 5b 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Extended adjustable DPI (0x2202, index 0x09)

Function 0 (sensor count):

```text
> 10 01 09 0a 00 00 00
< 11 01 09 0a 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 1 (capabilities), sensor 0:

```text
> 10 01 09 1a 00 00 00
< 11 01 09 1a 00 05 0f 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 2 (DPI list), sensor 0, axis X, pages 0 to 3:

```text
> 10 01 09 2a 00 00 00
< 11 01 09 2a 00 00 00 00 64 e0 01 00 c8 e0 02 01 f4 e0 05 03
> 10 01 09 2b 00 00 01
< 11 01 09 2b 00 00 01 e8 e0 0a 07 d0 e0 14 13 88 e0 32 27 10
> 10 01 09 2b 00 00 02
< 11 01 09 2b 00 00 02 e0 64 4e 20 e0 7d 7d 00 e0 c8 ab e0 00
> 10 01 09 2b 00 00 03
< 11 01 09 2b 00 00 03 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 2 (DPI list), sensor 0, axis Y, pages 0 to 3:

```text
> 10 01 09 2a 00 01 00
< 11 01 09 2a 00 01 00 00 64 e0 01 00 c8 e0 02 01 f4 e0 05 03
> 10 01 09 2b 00 01 01
< 11 01 09 2b 00 01 01 e8 e0 0a 07 d0 e0 14 13 88 e0 32 27 10
> 10 01 09 2b 00 01 02
< 11 01 09 2b 00 01 02 e0 64 4e 20 e0 7d 7d 00 e0 c8 ab e0 00
> 10 01 09 2b 00 01 03
< 11 01 09 2b 00 01 03 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 5 (get DPI), sensor 0:

```text
> 10 01 09 5a 00 00 00
< 11 01 09 5a 00 03 20 03 20 03 20 03 20 02 00 00 00 00 00 00
```

## Extended adjustable report rate (0x8061, index 0x0C)

Function 1 (rate list), parameter 0 and parameter 1:

```text
> 10 01 0c 1a 00 00 00
< 11 01 0c 1a 00 7f 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0c 1a 01 00 00
< 11 01 0c 1a 00 7f 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Function 2 (current rate), parameter 0 and parameter 1:

```text
> 10 01 0c 2a 00 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
> 10 01 0c 2a 01 00 00
< 11 01 0c 2a 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

## Onboard profiles (0x8100, index 0x0D)

Function 2 (onboard mode):

```text
> 10 01 0d 2a 00 00 00
< 11 01 0d 2a 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```
