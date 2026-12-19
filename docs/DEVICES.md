# Supported devices

> For: users who want to know what works, and contributors adding a model. Contains: the tested devices and what is untested.

## Tested

These models were used with OmniGear on real hardware. The table is
generated from `MODELS` in `crates/omnigear-logitech/src/models.rs`; a test
fails when the two differ. After changing `MODELS`, regenerate it with
`OMNIGEAR_BLESS=1 cargo test -p omnigear-logitech --test devices_doc` and
commit the file.

<!-- devices:start -->
| Model | Kind | Connections | Settings |
| ----- | ---- | ----------- | -------- |
| PRO X SUPERLIGHT 2 | mouse | wireless through a receiver (wireless PID `0x40A9`); cable (USB `046D:C09B`) | DPI (X and Y), polling rate, lift-off distance, battery |
<!-- devices:end -->

How to read and change these settings: [CLI.md](CLI.md). The protocol
behind them: [protocols/logitech.md](protocols/logitech.md).

## Untested

Any other Logitech mouse that speaks HID++ 2.0 and has the features
"Extended adjustable DPI" (`0x2202`) and "Extended adjustable report rate"
(`0x8061`) should work. OmniGear finds it, reads its limits from the mouse
itself and lists it as an untested "Logitech HID++ mouse" with the name the
mouse gives. Nobody has tried one yet, so expect surprises.

Older Logitech mice that have the earlier DPI and report rate features
(`0x2201` and `0x8060`) do not work yet: the driver does not know those
features.

Keyboards and headsets are not supported yet. To add a device, see
[ADDING_A_DEVICE.md](ADDING_A_DEVICE.md).
