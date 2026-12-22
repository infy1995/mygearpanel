<img src="assets/icon/omnigear-256.png" alt="OmniGear icon" width="96" align="left">

# OmniGear

> For: users and newcomers to the project. Contains: what OmniGear is, what works today, how to install, update, build and contribute.

One lightweight app for the settings of your mouse, keyboard and headset,
whatever the brand.

![The page of a Logitech PRO X SUPERLIGHT 2 mouse in OmniGear: sensitivity, lift-off distance and polling rate](assets/screenshots/mouse.png)

Today every vendor ships its own heavy suite: SteelSeries GG, Logitech G HUB,
Corsair iCUE, Turtle Beach Swarm II and more. They are large, run in
the background, often ask for an account, and you need several of them as
soon as your gear comes from different brands. The goal of OmniGear is to
replace them with a single small app for what those suites change: DPI,
polling rate, lighting, EQ and other device settings, across brands.

- **Small and fast**: a native Rust app, no web engine, no background
  services.
- **Private**: no accounts, no telemetry, nothing sent anywhere except the
  optional update check against GitHub Releases, and an update is downloaded
  from there only when you click.
- **Battery on the taskbar**: on Windows each device with a battery gets a small
  widget (glyph and percent) next to the notification area. When it does not
  fit, or is off, a tray icon takes over; on Windows 11 you may need to pin
  that icon from the taskbar overflow ("^") to see it. Closing the window keeps
  OmniGear running in the background (switchable in Settings).
- **Starts with Windows**: quietly, without a window, so your mouse has its
  saved settings after sign-in (switchable in Settings).
- **Open source**: GPL-3.0-or-later.

Windows first; the core is OS-independent. In English and Polish; adding a
language is described in [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## What works today

OmniGear is young: so far it supports two devices.

**Logitech PRO X SUPERLIGHT 2** (mouse), through its receiver or on the cable:

- Sensitivity (DPI, also separate for X and Y), polling rate and lift-off
  distance.
- Your settings are saved and sent again every time the mouse connects. The
  mouse does not store them, so keep OmniGear running.
- The battery level on the taskbar or in the tray, and a notification when
  it is low.

**SteelSeries Apex Pro** (keyboard), on the cable:

- Live stats on its OLED display, up to four at once: clock, battery of a
  connected device, CPU load, RAM usage and NVIDIA GPU temperature. They are
  off until you turn them on.
- Its other settings, such as lighting, are not supported yet, and neither are
  other Apex keyboards (for example the TKL or Gen 3 models).

Similar Logitech mice may work too, but nobody has tried one yet: see
[docs/DEVICES.md](docs/DEVICES.md). Headsets are planned; the roadmap is in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#roadmap).

For scripts there is also a command line tool, `omnigear`, which you build
yourself: [docs/CLI.md](docs/CLI.md).

## Install and update

1. Download the file ending in `Setup.exe` from
   [GitHub Releases](../../releases) and run it. It asks no questions: it
   installs OmniGear for your Windows account and starts it.
2. The installer is not code-signed yet, so Windows SmartScreen may show
   "Windows protected your PC". Check that the file comes from the page
   above, then choose "More info" → "Run anyway".
3. Quit the vendor's app (Logitech G HUB, SteelSeries GG) completely, not
   only its window: it keeps running in the background and may overwrite your
   settings or the keyboard's display. Also stop it from starting with Windows.

To update, open Settings and click "Check for updates". When there is a newer
version, click "Update and restart": OmniGear downloads it, installs it and
starts again with your settings kept. Nothing is downloaded without that click.

To uninstall, use "Installed apps" in the Windows settings. Your OmniGear
settings and the log stay in `%APPDATA%\OmniGear`; delete that folder to remove
them too.

## Building and checking

OmniGear is developed on Windows: install
[rustup](https://rustup.rs/) and Visual Studio Build Tools with the
"Desktop development with C++" workload, then:

```powershell
.\scripts\setup-hooks.ps1    # once after cloning: enables the git hooks
.\scripts\check.ps1          # fmt check, clippy, tests, docs
.\scripts\check.ps1 --fix    # apply rustfmt to the code
cargo run -p omnigear-app    # start the app
cargo run -p omnigear-app -- --gallery    # every UI widget with sample values
cargo run -p omnigear-app -- --settings   # start on the settings page
cargo run -p omnigear-app -- --screenshot target\screenshots\gallery.png --gallery
cargo run -p omnigear-app -- --lang pl    # Polish (default: the Windows language)
```

`--screenshot <path>` renders the page to a PNG file and exits, so the look
can be checked without opening a window.

Everything except the window also builds and is tested on Linux
(`scripts/check.sh`).

GitHub Actions run the same checks on every pull request and every push to
`main`, and also build the Windows executables. The other automatic checks
(commit messages, size budget, licenses, ...) are listed in
[CONTRIBUTING.md](CONTRIBUTING.md#guardrails). All the documentation, by
task: [docs/README.md](docs/README.md).

## Safety

- OmniGear **never writes firmware**. It only sends the same settings
  commands the vendor apps send.
- Vendor apps talk to the same devices and may overwrite or conflict with
  OmniGear's changes. Close them while testing.
- Use at your own risk: this project is not affiliated with any vendor.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it is the coding standard of
the project. To add support for a device, follow
[docs/ADDING_A_DEVICE.md](docs/ADDING_A_DEVICE.md).

OmniGear is built with the help of Claude AI.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
