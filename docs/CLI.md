# The `mygearpanel-cli` command

> For: users and developers of the `mygearpanel-cli` command. Contains: every command, exit codes and errors.

`mygearpanel-cli` is MyGearPanel's command line tool. It reads and changes the
settings of the connected devices, for scripts and for checking a driver
without the app, and it has two developer commands for protocol work.

Build and run it from the repository:

```powershell
cargo run -p mygearpanel-cli -- list
```

`mygearpanel-cli --help` prints the same commands as this page; a unit test
(`crates/mygearpanel-cli/src/main.rs`) checks that every command of the help
is described here. A new or changed command updates this page.

## Device settings

`list`, `get` and `set` look for the connected devices first (Windows
only; elsewhere none are found). When the one that the command needs is missing,
they look once more after a second, because Windows needs a moment after a cable
was plugged in or pulled out. A mouse or a wireless keyboard that is asleep or
switched off is not found: move the mouse or press a key and run the command
again. When a known model is connected by cable and through its receiver, it is
listed once, on the cable; an unknown model may be listed twice.

A Turtle Beach headset is found as long as its transmitter is plugged in; when
it is switched off, `list` shows `battery unknown`. While Turtle Beach Swarm II
runs, its headset is left out, because only one program can get its answers.
A SteelSeries Arctis Nova 7 Wireless headset is only listed while it is
switched on; when it is switched off, `list` leaves it out, like a sleeping
mouse. A Corsair keyboard is left out while Corsair iCUE runs.

A keyboard on Bluetooth is not listed: there it cannot be asked, it only tells its
level from time to time, and its settings can be neither read nor changed. Connect
its cable or its receiver, or use the app, which shows its level.

`get` and `set` work on the first device in `list` that supports the
requested setting. With several devices, `--device <VID:PID>` picks one by the IDs that
`list` shows, e.g. `mygearpanel-cli set dpi 1600 --device 046d:40a9`; no other device is
used then. Two devices of the same model cannot be told apart: only one of them is found.
Without `--device`, `get battery` reads only the battery of a mouse, so that the
level of another device never passes for it; `list` shows the battery of
keyboards and headsets too. The live stats on a
keyboard's OLED display are set only in the app.

### `mygearpanel-cli list`

Lists the supported devices that are connected: vendor and product ID
(for a mouse behind a receiver, its wireless PID), kind, name, connection
(`wired` or `wireless`) and battery. A known model shows its product
name; any other mouse shows the name it gives itself.

```text
> mygearpanel-cli list
046d:40a9  Mouse  PRO X SUPERLIGHT 2  wireless  battery 92%
```

Without a device it prints `No supported devices found.`

### `mygearpanel-cli get <SETTING> [--device <VID:PID>]`

Reads one setting: `dpi`, `dpi-xy`, `lift-off`, `surface`, `switches`, `polling-rate`,
`lighting`, `brightness`, `sleep`, `debounce` or `battery`. `scroll-guard` can only be
set: no mouse tells it, so `get` exits with code 1 (`this device cannot report its
single scroll step filter`).

```text
> mygearpanel-cli get dpi
800 DPI
> mygearpanel-cli get dpi-xy
X 800 DPI, Y 800 DPI
> mygearpanel-cli get lift-off
medium
> mygearpanel-cli get surface
auto
> mygearpanel-cli get switches
hybrid
> mygearpanel-cli get polling-rate
1000 Hz
> mygearpanel-cli get battery
92%
```

`sleep` is the time without typing after which a keyboard sleeps: `3 min`, or
`never`. `debounce` is the level of a keyboard's filter for bouncing switches, a number
from 1 to 5. A charging battery shows as `92%, charging`. A mouse that
only tells whether its battery is low, good or full shows `unknown`. Write-only settings (such as
lighting and brightness on the Apex Pro) cannot be read back from the
hardware and exit with code 1 (`this device cannot report its lighting`).

`lighting` of a keyboard that computes its effects itself (the ALU104 Onionite) is its
whole light: on or off, the effect, the brightness in percent, the speed from 1 to 5, the
direction, and `rainbow`, a hex color like `ff8000` that was chosen with Fn, or
`unknown` for one that a program has set, which the keyboard does not tell. A
`-` stands for what it does not have or does not tell, such as the effect while the light
is off.

```text
> mygearpanel-cli get lighting
on wave 100 3 right rainbow
```

### `mygearpanel-cli set <SETTING> <VALUE> [--device <VID:PID>]`

Changes one setting and prints the name of the device it changed. The value is checked before anything is sent: DPI
must be in the mouse's range and on its step, the polling rate must be one
the connection in use offers, lift-off is `low`, `medium` or `high`
(lower case; `Low` is refused), surface is `auto`, `gaming` or `standard`,
switches is `hybrid` or `optical`, scroll-guard is `off` or a time of `100` to
`1000` ms in steps of 10, lighting is `onboard` or a 6-digit hex
color like `00aaff` (a leading `#` also works when quoted in PowerShell,
and a static color may be followed by a brightness percentage `0` to `100`),
and brightness is `0` to `100` on devices with separate hardware brightness.

```text
> mygearpanel-cli set dpi 1600
PRO X SUPERLIGHT 2: DPI set to 1600 DPI
> mygearpanel-cli set dpi-xy 1600 800
PRO X SUPERLIGHT 2: DPI (X/Y) set to X 1600 DPI, Y 800 DPI
> mygearpanel-cli set lift-off low
PRO X SUPERLIGHT 2: lift-off distance set to low
> mygearpanel-cli set surface gaming
PRO X SUPERLIGHT 2: surface mode set to gaming
> mygearpanel-cli set switches optical
PRO X SUPERLIGHT 2: switch mode set to optical
> mygearpanel-cli set scroll-guard 300
PRO X SUPERLIGHT 2: single scroll step filter set to 300 ms
> mygearpanel-cli set polling-rate 2000
PRO X SUPERLIGHT 2: polling rate set to 2000 Hz
> mygearpanel-cli set lighting 00aaff
Apex Pro: lighting set to #00aaff
> mygearpanel-cli set lighting 00aaff 80
Apex Pro: lighting set to #00aaff at 80%
> mygearpanel-cli set lighting onboard
Apex Pro: lighting set to onboard
```

`brightness` works on a keyboard with separate hardware brightness (the K100
RGB). With several devices, `get` and `set brightness` use such a keyboard if
there is one; every other setting uses the first device that has it. On the Gen 1
Apex Pro, where brightness scales static RGB colors in software,
`mygearpanel-cli set brightness 80` exits with code 1 and asks you to pass color
and brightness together with `mygearpanel-cli set lighting rrggbb <percent>`.

The sleep time and the debounce level of a keyboard can be read but not set:
`mygearpanel-cli set sleep 5` exits with code 2. The keyboard stores them, and only
the app saves a backup of the stored settings before it changes them. For the same
reason `set lighting` leaves out a keyboard that stores its light (the ALU104
Onionite); without another device it exits with code 1.

`list` and `get` change nothing. `set` switches a mouse to host mode
(see [protocols/logitech.md](protocols/logitech.md), "Decisions"). The mouse stores
`surface` and `switches` for good. It does not store the other values: they last until
it is switched off or another program changes them. The app does not learn a
`scroll-guard` that was set here, because no mouse tells it.

## Protocol work

Developer commands for reading a device's protocol (Windows only). How
protocol notes and captures are written: [protocols/README.md](protocols/README.md).

### `mygearpanel-cli hid list`

Lists every HID collection: vendor and product ID, usage page and usage,
and the path Windows gives it.

```text
> mygearpanel-cli hid list
046d:c54d ff00:0001 \\?\HID#VID_046D&PID_C54D&MI_02&Col01#7&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}
046d:c54d ff00:0002 \\?\HID#VID_046D&PID_C54D&MI_02&Col02#7&1a2b3c4d&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}
```

### `mygearpanel-cli hid caps <VID:PID> <USAGE_PAGE[:USAGE]>`

Opens the matching collection without sending any report and prints its
declared input, output and feature report lengths in bytes.

```text
> mygearpanel-cli hid caps 1038:1610 ffc0:0001
using \\?\HID#VID_1038&PID_1610&MI_01#...
input=65 output=65 feature=643
```

### `mygearpanel-cli hid send <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES> --yes-write-raw`

Writes one report to the collection with these IDs and usage page
(and usage, if given), then prints every report that collection receives
within 500 ms. The usage picks one of several collections with the same
usage page, e.g. `ff00:0002` for the long HID++ collection of a Logitech
receiver; without it, a usage page that fits several collections is refused
with their list. Only the chosen collection is read. The bytes go out unchecked, so the
command needs `--yes-write-raw`.

```text
> mygearpanel-cli hid send 046d:c54d ff00:0001 10 01 00 1a 00 00 5a --yes-write-raw
using \\?\HID#VID_046D&PID_C54D&MI_02&Col01#...
> 10 01 00 1a 00 00 5a
< 10 01 8f 00 1a 08 00
```

Send only requests whose effect is known: never anything that writes
firmware, and settings in device memory only as
[ADDING_A_DEVICE.md](ADDING_A_DEVICE.md#settings-stored-in-the-device) says.

### `mygearpanel-cli hid listen <VID:PID> <USAGE_PAGE[:USAGE]>... <SECONDS>`

Prints every report a device sends on its own, as it arrives, with the seconds
since the start. Several collections can be read at once. It sends nothing and
stops after 1 to 600 seconds. Replies to another program that talks to the device
are printed too, so look through the output before you share it: it can hold the
contents of macros. A line does not name its collection, and reports of two
collections that come at almost the same moment can be printed in either order.

```text
> mygearpanel-cli hid listen 046d:c54d ff00:0001 ff00:0002 30
listening for 30 s
+4.102 < 10 01 41 0c a9 40 00
1 report
```

Only collections with a vendor usage page (`ff00` and above) are read: the
others of a keyboard or mouse carry what the user types and clicks.

### `mygearpanel-cli hid feature <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES> --yes-write-raw`

Sends one HID feature report (`HidD_SetFeature`) to the matching collection,
padding shorter reports with zeros up to the declared feature report length.
The collection and `--yes-write-raw` work as for `hid send`.

```text
> mygearpanel-cli hid feature 1038:1610 ffc0:0001 00 61 00 --yes-write-raw
using \\?\HID#VID_1038&PID_1610&MI_01#...
> 00 61 00 (3 bytes)
```

Send only requests whose effect is known: never anything that writes
firmware, and settings in device memory only as
[ADDING_A_DEVICE.md](ADDING_A_DEVICE.md#settings-stored-in-the-device) says.

## Exit codes

| Code | Meaning |
| ---- | ------- |
| 0 | done; the output is on stdout |
| 1 | the arguments were fine, but talking to the device failed |
| 2 | wrong usage: unknown command or setting, a missing or extra argument, or a value the device does not accept |

Errors go to stderr, starting with `error:`.

## Errors you may see

| Message | Why | What to do |
| ------- | --- | ---------- |
| `no supported device found` | no device is connected, or the device is asleep or off; for `get battery`: no mouse was found | move or switch on the mouse, press a key on the keyboard, check the cable or receiver |
| `no supported device ... found` | the device chosen with `--device` is not connected, or it is asleep or off | compare the IDs with `mygearpanel-cli list` |
| `this device has no battery` | the device chosen with `--device` runs on its cable only | - |
| `device not connected` | the device went to sleep or out of range during the command, or its cable was unplugged | wake the device and run the command again |
| `timed out` | the device did not answer in time: one second, 2.5 seconds for every request while a mouse is changed, the ALU104 Onionite keyboard about five | run it again; check the connection |
| `invalid value for DPI: ...` | the value is outside the mouse's range or off its step | use a value the message names |
| `invalid value for polling rate: ... is not offered on this connection` | the receiver and the cable offer different rates | pick a listed rate |
| `setting not supported by this device: ...` | the device cannot change this setting, or only the app can (the light of the ALU104 Onionite) | - |
| `this device cannot report its ...` | the setting is write-only on this hardware | change it with `mygearpanel-cli set` instead |
| `this device has no separate hardware brightness; ...` | brightness only scales a static color in software on this hardware | pass color and brightness together with `mygearpanel-cli set lighting rrggbb <percent>` |
| `protocol error: ...` | the device refused the request; the message names the feature and the error code | report it with the message |

**G HUB running**: the commands still work, but G HUB talks to the same
mouse and may change the values back (for example when its profile is
applied again). Close G HUB before changing settings.

**The MyGearPanel app running**: it sends its own saved settings again every
time the mouse connects, so a value set here lasts only until then. To
keep a value, set it in the app.
