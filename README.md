<p align="center">
  <img src="assets/icon/mygearpanel-256.png" alt="MyGearPanel icon" width="112">
</p>

<h1 align="center">MyGearPanel</h1>

<p align="center">
  One lightweight Windows app for the settings of your mouse, keyboard and headset,<br>
  whatever the brand.
</p>

![The lighting page of a Corsair K100 RGB keyboard in MyGearPanel: a drawing of the keyboard with colors going from orange to purple, and ready color themes below it](assets/screenshots/keyboard.png)

Each vendor has its own app for this: SteelSeries GG, Logitech G HUB, Corsair
iCUE, Turtle Beach Swarm II and more. With gear from different brands you need
several of them. MyGearPanel is one small app for what they change: DPI, polling
rate, lighting, macros, equalizers and more.

|  |  |
| --- | --- |
| ![The page of a Logitech PRO X SUPERLIGHT 2 mouse: sensitivity, surface and lift-off distance](assets/screenshots/mouse.png) | ![The sound page of a Turtle Beach Stealth Pro II headset: noise cancellation, game sound boost and equalizer](assets/screenshots/headset.png) |
| **Mouse**: sensitivity, surface, main buttons, polling rate | **Headset**: noise cancellation, equalizer, microphone |
| ![The keys page of a Corsair K100 RGB keyboard: a recorded macro on a time line](assets/screenshots/macro.png) | ![The battery page of a mouse: a chart of the last days and how long each charge lasted](assets/screenshots/battery.png) |
| **Keys**: other keys, shortcuts and macros | **Battery**: its last days, and how long it will last |

What a page offers depends on the device.

## Features

- **Small and fast**: a native Rust app, no web engine, no background
  services.
- **Private**: no accounts, no telemetry, nothing sent anywhere except the
  optional update check against GitHub Releases, and an update is downloaded
  from there only when you click.
- **Battery on the taskbar**: each device with a battery gets a small widget next
  to the notification area. When it does not fit, or is off, a tray icon takes
  over; you may need to pin that icon from the taskbar overflow ("^") to see it.
- **Out of the way**: MyGearPanel starts with Windows without a window and keeps
  running when you close its window, so your devices keep their settings. Both
  can be switched off in Settings.
- **Works with a screen reader**: Narrator and others read and use every page,
  also the keys of a keyboard.
- **In English and Polish**: adding a language is described in
  [CONTRIBUTING.md](CONTRIBUTING.md#translations).
- **Open source**: GPL-3.0-or-later.

## Supported devices

| Kind | Models |
| ---- | ------ |
| Mice | Logitech PRO X SUPERLIGHT 2 |
| Keyboards | Corsair K100 RGB, Dark Project ALU104 Onionite, SteelSeries Apex Pro |
| Headsets | SteelSeries Arctis Nova 7 Wireless, Turtle Beach Stealth Pro II |

What MyGearPanel can change on each, and which other models may work, is in
[docs/DEVICES.md](docs/DEVICES.md). Your device is missing? See
[docs/ADDING_A_DEVICE.md](docs/ADDING_A_DEVICE.md).

For scripts there is also a command line tool, `mygearpanel-cli`, which you
build yourself: [docs/CLI.md](docs/CLI.md).

## Install and update

1. Download `MyGearPanel-Setup.exe` from
   [GitHub Releases](../../releases) and run it. It asks no questions: it
   installs MyGearPanel for your Windows account and starts it.
2. The installer is not code-signed yet, so Windows SmartScreen may show
   "Windows protected your PC". Check that the file comes from the page
   above, then choose "More info" → "Run anyway".
3. Quit the vendor's app (Logitech G HUB, SteelSeries GG, Corsair iCUE, Turtle
   Beach Swarm II) completely, not only its window: it keeps running in the
   background and may overwrite your settings or the keyboard's display. Also
   stop it from starting with Windows.

To update, open Settings and click "Check for updates". When there is a newer
version, click "Update and restart": MyGearPanel downloads it, installs it and
starts again with your settings kept. Nothing is downloaded without that click.

To uninstall, use "Installed apps" in the Windows settings. Your settings, the
log, and the backups and macros of your devices stay in `%APPDATA%\MyGearPanel`;
delete that folder to remove them too.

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
