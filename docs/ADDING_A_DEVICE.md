# Adding a device

The recipe from "I have a new device" to merged code. Follow the steps in
order; each one produces something the next one needs. The coding rules are
in [CONTRIBUTING.md](../CONTRIBUTING.md), the layers in
[ARCHITECTURE.md](ARCHITECTURE.md).

## 1. Identify the device

- Find its USB vendor ID and product ID, for every connection it has (cable,
  wireless receiver, Bluetooth). On Windows: Device Manager → device →
  Details → Hardware IDs (`VID_046D&PID_....`). On Linux: `lsusb`.
- Note which HID interfaces and usage pages it exposes; vendor settings
  usually live on a vendor-defined usage page (`0xFF00`..`0xFFFF`).
- Find out which protocol family it speaks (e.g. Logitech HID++ 2.0, Corsair
  Bragi). Other projects' device lists and the vendor's other products are
  good hints.

## 2. Check what already exists

- Search `crates/` for the protocol. If a driver for it exists, the device is
  probably **one new row in that crate's `models.rs`** plus a test. Skip to
  step 6, then step 8.
- If the protocol exists but the device needs a new command, extend that
  driver; do not start a second driver for the same protocol.

## 3. Research (read only)

- Read what others found out: HeadsetControl, Solaar, OpenRGB, libratbag,
  rivalcfg, ckb-next, vendor documentation, forum posts.
- **Read to understand, never copy** (see "Licensing and other projects" in
  CONTRIBUTING.md). Take notes in your own words and keep the links for the
  sources section.

## 4. Capture real traffic

- Install Wireshark with USBPcap (Windows) or use `usbmon` (Linux).
- Start the capture, then change **one** setting in the vendor app at a time
  (e.g. DPI 800 → 1600) and write down what you changed and when.
- Close every other app that talks to the device (G Hub, iCUE, Audio Hub,
  SteelSeries GG, ...) while testing our own code: they overwrite settings
  and fight over the device.
- Write the relevant reports into
  `docs/protocols/captures/<vendor>-<model>.md` (template in
  [protocols/README.md](protocols/README.md)) with the capture date, the
  tool, the connection, the firmware versions and the software that ran
  alongside. Tests copy the bytes they use as arrays into the test code,
  with a comment pointing to the capture entry.

## 5. Write the protocol notes

Create or extend `docs/protocols/<vendor>.md` from the template in
[protocols/README.md](protocols/README.md): device IDs, report format,
every command with request and response bytes, open questions, sources.
A driver may only use facts that are written down here.

## 6. Implement the protocol, test first

In `crates/omnigear-<vendor>/src/protocol.rs` (layout: "Driver crate
structure" in CONTRIBUTING.md):

1. Write a unit test with the captured bytes: `encode_<command>(value)` must
   produce the captured request, `decode_<answer>(bytes)` must parse the
   captured response.
2. Run it and watch it fail.
3. Write the pure function, with the byte layout comment above it.
4. Add tests for invalid input: wrong length, wrong report ID, error status.

## 7. Add the model row

Add the device to `models.rs`: vendor ID, product ID, name, kind, supported
settings and limits. No per-model code elsewhere.

## 8. Implement or extend the driver

In `driver.rs`: the `Device` impl, generic over `T: Transport`. It validates
model limits, calls `encode_*`, writes, reads, calls `decode_*`. No byte
layouts here.

## 9. Test the driver with `MockTransport`

In `crates/omnigear-<vendor>/tests/driver.rs`: queue the captured answers
with `push_response`, call `Device::apply`, compare `written()` with the
captured requests. Cover the success path, a device error answer and an
unsupported setting (nothing may be written).

## 10. Wire it into the frontends

Write `discovery.rs` in the driver crate: `find_<devices>(product_id, open)`
probes one HID interface and returns the devices behind it (see
CONTRIBUTING.md, "Driver crate structure"). Then register it in
`omnigear-devices` (`connected_devices`, used by the app and the CLI): pick
the vendor's HID interfaces and open a transport from `omnigear-win` for
them. Check the result with `omnigear list` and `omnigear get`
([CLI.md](CLI.md)).

## 11. Check and commit

- Run `scripts/check.ps1` (Windows) or `scripts/check.sh` (Linux): fmt,
  clippy, tests and docs must all pass.
- Try it on the real device, with the vendor app closed.
- Commit with Conventional Commits, one logical change per commit, e.g.
  `docs(logitech): document DPI commands`, `feat(logitech): set DPI`.

## Definition of done

- [ ] VID/PID and interface documented in `docs/protocols/<vendor>.md`
- [ ] Every protocol fact used by the code has a source in the notes
- [ ] No code copied from other projects (facts only, with sources)
- [ ] `encode_*`/`decode_*` functions are pure and unit tested with captured bytes
- [ ] Model added as a row in `models.rs`, not as special-case code
- [ ] Driver tests with `MockTransport` for success, device error and unsupported setting
- [ ] Code follows "Code style (one voice)" in CONTRIBUTING.md
- [ ] Tested on the real device; nothing firmware-related is sent
- [ ] `discovery.rs` written and registered in `omnigear-devices`
- [ ] `scripts/check.ps1` passes all four steps
