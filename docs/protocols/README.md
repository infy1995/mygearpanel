# Protocol notes

> For: anyone researching or recording a device protocol. Contains: the rules, the file layout and the templates.

Everything we know about a device protocol lives here, in the same layout
for every vendor:

| File | What it is |
| ---- | ---------- |
| `docs/protocols/README.md` | these rules and the templates below |
| `docs/protocols/<vendor>.md` | the protocol: facts, byte layouts, sources, decisions, open questions; one file per vendor protocol family, e.g. `logitech.md`, `corsair.md` |
| `docs/protocols/captures/<vendor>-<model>.md` | raw request and reply bytes recorded from one real device, e.g. `logitech-pro-x-superlight-2.md`; no interpretation beyond a one-line label per pair |

Drivers must only use facts that are written down in `<vendor>.md`, with a
source. A fact confirmed by our own recording links to the capture file.
Other projects give us **knowledge, not code**: the notes are written in
our own words, and code or long text from other projects is never pasted
here (see "Licensing and other projects" in CONTRIBUTING.md).

Tests do not read capture files. A test keeps the bytes it needs as an
array in the test code, with a comment that names the entry:
`// capture: docs/protocols/captures/<file>.md, <entry label>`.

## Protocol template

Copy this into `docs/protocols/<vendor>.md` and fill it in.

```markdown
# <Vendor> <protocol name>

Short summary: which devices use it, how mature our knowledge is.

## Device IDs

| Device | Connection | Vendor ID | Product ID | Interface / usage page |
| ------ | ---------- | --------- | ---------- | ---------------------- |

## Report format

Byte layout of requests and responses, as a table or diagram:

| Offset | Size | Meaning |
| ------ | ---- | ------- |

Report IDs, lengths, endianness, how errors are signalled.

## Commands

One subsection per command:

### <Command name>

- Request: `xx xx xx ...` with field meanings
- Response: `xx xx ...`
- Notes: value ranges, quirks, differences between devices
- Source: [S1]

## Open questions

Things observed but not understood. Never send these to a device.

## Sources

Knowledge, not code: we cite where a fact comes from; we never copy code
from it. Prefer facts confirmed by our own capture.

- [S1] project / document / capture, with a link or the capture file name and
  date, firmware version of the device
- For a fact taken from another project: also say whether we confirmed it
  with our own capture (`confirmed: <capture file>` / `not yet confirmed`)
```

## Capture template

Copy this into `docs/protocols/captures/<vendor>-<model>.md`. Record only
what was sent and received; what it means goes into `<vendor>.md`.

````markdown
# <Vendor> <model>: recorded traffic

Raw request and reply bytes recorded from one real <model>. Meaning and
sources: [<vendor>.md](../<vendor>.md). Tests copy bytes from here as
arrays, with a `// capture:` comment naming the entry.

- Date:
- Tool: (program, interface / usage page written and read)
- Connection: (cable, receiver slot, Bluetooth)
- Firmware: device, receiver (and where the versions come from)
- Software running alongside: (vendor app, other tools)
- Requests sent: (read only / which writes)

## <Feature or command>

<Entry label>: one line, no interpretation beyond it.

```text
> request bytes
< reply bytes
```
````
