<img src="assets/icon/omnigear-256.png" alt="OmniGear icon" width="96" align="left">

# OmniGear

> For: users and newcomers to the project. Contains: what OmniGear is, what works today, how to install, build and contribute.

One lightweight app for the settings of your mouse, keyboard and headset,
whatever the brand.

Today every vendor ships its own heavy suite: SteelSeries GG, Logitech G HUB,
Corsair iCUE, Turtle Beach Swarm II and more. They are large, run in
the background, often ask for an account, and you need several of them as
soon as your gear comes from different brands. OmniGear replaces them
with a single small app that changes what those suites change: DPI, polling
rate, lighting, EQ and other device settings, across brands.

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

## Status

**Early development.** The first device, the Logitech PRO X Superlight 2,
works from the command line. What exists:

- `omnigear-core`: shared types (`Setting`, `Dpi`, `PollingRate`), the
  `Device` and `Transport` traits and a `MockTransport` for tests,
- `omnigear-ui` and `omnigear-win`: a small native UI of our own (Win32,
  Direct2D, DirectWrite) with reusable widgets,
- `omnigear-i18n`: every text of the app in English and Polish,
- `omnigear-app`: the desktop app, which also installs its own updates,
- `omnigear-logitech`: the driver for Logitech HID++ 2.0 mice (PRO X
  Superlight 2),
- `omnigear-devices`: finds the connected devices for every frontend,
- `omnigear-cli`: the `omnigear` command (`list`, `get`, `set`, `hid`),
  described in [docs/CLI.md](docs/CLI.md).

Which devices work: [docs/DEVICES.md](docs/DEVICES.md). Design and
roadmap: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). All the
documentation, by task: [docs/README.md](docs/README.md).

## Install and update

Once releases exist, OmniGear is installed with a small `Setup.exe` from
[GitHub Releases](../../releases) (built with [Velopack](https://velopack.io)).
The app updates itself from the same place: in Settings click "Check for
updates", then "Update and restart". It downloads the new version, installs it
and starts again with your settings kept; no reinstalling. Nothing is
downloaded without that click. How releases are made:
[docs/RELEASING.md](docs/RELEASING.md).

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
`main`, and also build the Windows executables. The other automatic checks (commit messages, size budget,
licenses, ...) are listed in [CONTRIBUTING.md](CONTRIBUTING.md#guardrails).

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
