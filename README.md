<img src="assets/icon/mygearpanel-256.png" alt="MyGearPanel icon" width="96" align="left">

# MyGearPanel

> For: users and newcomers to the project. Contains: what MyGearPanel is, where the supported devices are listed, how to install, update, build and contribute.

One lightweight app for the settings of your mouse, keyboard and headset,
whatever the brand.

![The page of a Logitech PRO X SUPERLIGHT 2 mouse in MyGearPanel: sensitivity, polling rate and lift-off distance](assets/screenshots/mouse.png)

Each vendor has its own app for this: SteelSeries GG, Logitech G HUB, Corsair
iCUE, Turtle Beach Swarm II and more. With gear from different brands you need
several of them. The goal of MyGearPanel is one small app for what they change:
DPI, polling rate, lighting, EQ and other device settings, across brands.

- **Small and fast**: a native Rust app, no web engine, no background
  services.
- **Private**: no accounts, no telemetry, nothing sent anywhere except the
  optional update check against GitHub Releases, and an update is downloaded
  from there only when you click.
- **Battery on the taskbar**: on Windows each device with a battery gets a small
  widget (glyph and percent) next to the notification area. When it does not
  fit, or is off, a tray icon takes over; on Windows 11 you may need to pin
  that icon from the taskbar overflow ("^") to see it. Closing the window keeps
  MyGearPanel running in the background (switchable in Settings).
- **Starts with Windows**: quietly, without a window, so your mouse has its
  saved settings after sign-in (switchable in Settings).
- **Open source**: GPL-3.0-or-later.

Windows first; the core is OS-independent. In English and Polish; adding a
language is described in [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## Supported devices

The list of supported devices, with the settings MyGearPanel can change on each,
is in [docs/DEVICES.md](docs/DEVICES.md). A device can be supported in part: of the
Dark Project ALU104 Onionite keyboard the light with the colors of its keys, what the keys do,
also with Fn, macros that the keyboard plays itself, Snap Tap (pairs of keys, also called SOCD),
the debounce level, the sleep time and the battery work.

For scripts there is also a command line tool, `mygearpanel-cli`, which you
build yourself: [docs/CLI.md](docs/CLI.md).

## Install and update

1. Download `MyGearPanel-Setup.exe` from
   [GitHub Releases](../../releases) and run it. It asks no questions: it
   installs MyGearPanel for your Windows account and starts it.
2. The installer is not code-signed yet, so Windows SmartScreen may show
   "Windows protected your PC". Check that the file comes from the page
   above, then choose "More info" → "Run anyway".
3. Quit the vendor's app (Logitech G HUB, SteelSeries GG, Corsair iCUE)
   completely, not only its window: it keeps running in the background and may
   overwrite your settings or the keyboard's display. Also stop it from starting
   with Windows.

To update, open Settings and click "Check for updates". When there is a newer
version, click "Update and restart": MyGearPanel downloads it, installs it and
starts again with your settings kept. Nothing is downloaded without that click.

To uninstall, use "Installed apps" in the Windows settings. Your MyGearPanel
settings, the log, a backup of what a keyboard had stored and a copy of the macros
that MyGearPanel stored in it stay in `%APPDATA%\MyGearPanel`; delete that folder to
remove them too. There is one
backup and one copy of the macros per keyboard model. A second keyboard of the same
model on the same computer gets no backup of its own, and once you store or remove a
macro in one of them, MyGearPanel takes those in the other for macros of another program.

## Building and checking

MyGearPanel is developed on Windows: install
[rustup](https://rustup.rs/) and Visual Studio Build Tools with the
"Desktop development with C++" workload, then:

```powershell
.\scripts\setup-hooks.ps1    # once after cloning: enables the git hooks
.\scripts\check.ps1          # fmt check, clippy, tests, docs
.\scripts\check.ps1 --fix    # apply rustfmt to the code
cargo run -p mygearpanel-app    # start the app
cargo run -p mygearpanel-app -- --gallery    # every UI widget with sample values
cargo run -p mygearpanel-app -- --settings   # start on the settings page
cargo run -p mygearpanel-app -- --screenshot target\screenshots\gallery.png --gallery
cargo run -p mygearpanel-app -- --lang pl    # Polish (default: the Windows language)
```

`--screenshot <path>` renders the page to a PNG file and exits, so the look
can be checked without opening a window.

Everything except the window also builds and is tested on Linux
(`scripts/check.sh`).

GitHub Actions run the same checks on every pull request and every push to
`main`, and also build the Windows executables. The other automatic checks
(commit messages, licenses, ...) are listed in
[CONTRIBUTING.md](CONTRIBUTING.md#guardrails). All the documentation, by
task: [docs/README.md](docs/README.md).

## Safety

- The MyGearPanel app **never writes firmware**. It only sends the settings and
  display commands described in [docs/protocols](docs/protocols/README.md).
- The command line tool can also send raw bytes that you type yourself
  (`mygearpanel-cli hid`). It is meant for protocol work; nothing checks those
  bytes.
- Vendor apps talk to the same devices and may overwrite or conflict with
  MyGearPanel's changes. Close them while testing.
- Use at your own risk.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it is the coding standard of
the project. To add support for a device, follow
[docs/ADDING_A_DEVICE.md](docs/ADDING_A_DEVICE.md).

MyGearPanel is built with the help of Claude AI.

## Trademarks

MyGearPanel is an independent project. It is not affiliated with, endorsed by or
sponsored by Logitech, SteelSeries, Corsair, Turtle Beach, Dark Project or any
other device maker.

Product and company names are trademarks of their owners. MyGearPanel uses them
only to name the devices and apps it is about.

## Security

Please report security problems privately, see [SECURITY.md](SECURITY.md).

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).

The licenses of the third-party software in MyGearPanel are in
`THIRD-PARTY-NOTICES.txt`, `VELOPACK-NOTICES.txt` and
`RUST-LIBRARY-NOTICES.html`, next to the installed app. The source code of
every release is on its page in [GitHub Releases](../../releases).
