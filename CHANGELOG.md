# Changelog

All notable changes to MyGearPanel, newest first. Generated from commits with
[git-cliff](https://git-cliff.org), then edited by hand before each release
(see [docs/RELEASING.md](docs/RELEASING.md)).

## [Unreleased]

## [0.1.0] - 2026-12-30

The first release of MyGearPanel: one small Windows app for the settings of mice, keyboards and headsets of different brands. It supports six devices; what works on each is in the [list of supported devices](https://github.com/infy1995/mygearpanel/blob/main/docs/DEVICES.md).

### Devices

- **Logitech PRO X SUPERLIGHT 2** (mouse): sensitivity, also separate for X and Y, polling rate and lift-off distance.
- **Corsair K100 RGB** (keyboard): a color for each key, lighting effects, also ones that react to keys and music, key remapping, macros, wheel functions and profiles.
- **SteelSeries Apex Pro** (keyboard): a color for each key, effects, profiles, and live information on its display: clock, batteries, system load and the current track.
- **Dark Project ALU104 Onionite** (keyboard): lighting effects, a color for each key, key remapping, also with Fn, macros, Snap Tap (SOCD), debounce and sleep time. The keyboard stores them, so they work without MyGearPanel too.
- **Turtle Beach Stealth Pro II** (headset): noise cancellation, equalizers, microphone, what the wheel and the button do, the lights of the charging hub, and the charge of both batteries.
- **SteelSeries Arctis Nova 7 Wireless** (headset): equalizers, microphone, volume limiter, Bluetooth and auto shut-off.

### Everywhere in the app

- **Battery**: the level on the taskbar or in the tray, a warning at a level of your choice, a chart of the last days and an estimate of how long the battery will last.
- **Backups**: before MyGearPanel changes the ALU104 Onionite or the Stealth Pro II for the first time, it saves most of the settings stored in them, and can put them back. Macros, for example, are not included.
- **Out of the way**: the installed app starts with Windows without a window and uses very little in the background. You can switch both off.
- **Updates**: check for a new version and install it in Settings, with one click each. Your settings are kept.
- **Languages**: English and Polish.

### Good to know

- The installer is not code-signed yet, so Windows may warn about it.
- Keep MyGearPanel running for the PRO X SUPERLIGHT 2, the K100 RGB and the Apex Pro: it sends the mouse its settings each time it connects, and controls the lights, keys and display of the keyboards.
- Quit the app of the vendor (G HUB, SteelSeries GG, iCUE, Swarm II) first: two apps that control the same device get in each other's way.
