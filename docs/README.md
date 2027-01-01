# Documentation map

> For: people and AI agents working on MyGearPanel. Contains: where to read for each kind of task.

Start with the row that matches what you want to do.

| I want to ... | Read |
| ------------- | ---- |
| understand what MyGearPanel is, install or update it | [README.md](../README.md) |
| see which devices work | [DEVICES.md](DEVICES.md) |
| build, run and check the code | [README.md](../README.md#building-and-checking) |
| understand the layers and how updates work | [ARCHITECTURE.md](ARCHITECTURE.md) |
| add a device | [ADDING_A_DEVICE.md](ADDING_A_DEVICE.md) |
| record traffic from a device | [ADDING_A_DEVICE.md](ADDING_A_DEVICE.md#4-capture-real-traffic) |
| write protocol notes or a capture file | [protocols/README.md](protocols/README.md) |
| learn how Logitech HID++ 2.0 works | [protocols/logitech.md](protocols/logitech.md) |
| learn how the Corsair K100 RGB keyboard is read and controlled | [protocols/corsair.md](protocols/corsair.md) |
| learn how the Dark Project ALU104 Onionite keyboard is read and changed | [protocols/sonix.md](protocols/sonix.md) |
| learn how SteelSeries Apex keyboards and Arctis Nova 7 headsets work | [protocols/steelseries.md](protocols/steelseries.md) |
| learn how the settings of a Turtle Beach headset are read and changed | [protocols/turtle-beach.md](protocols/turtle-beach.md) |
| use the `mygearpanel-cli` command | [CLI.md](CLI.md) |
| see how something must look (colors, text, sizes) | [DESIGN.md](DESIGN.md) |
| add a widget | [BUILDING_A_PAGE.md](BUILDING_A_PAGE.md#new-widget) |
| test a page | [CONTRIBUTING.md](../CONTRIBUTING.md#tests) |
| take pictures of the pages | [BUILDING_A_PAGE.md](BUILDING_A_PAGE.md#pictures) |
| build or change a page, a tab or a setting; find the widget for a need | [BUILDING_A_PAGE.md](BUILDING_A_PAGE.md) |
| check the running app by hand before a release | [RELEASING.md](RELEASING.md#checks-by-hand) |
| change the UI | [BUILDING_A_PAGE.md](BUILDING_A_PAGE.md) and [DESIGN.md](DESIGN.md), then [CONTRIBUTING.md](../CONTRIBUTING.md#ui-reuse-elements) and [ARCHITECTURE.md](ARCHITECTURE.md) |
| add a translation or a text | [CONTRIBUTING.md](../CONTRIBUTING.md#translations) |
| write code that fits the project | [CONTRIBUTING.md](../CONTRIBUTING.md) |
| review a pull request or my own branch | [REVIEWING.md](REVIEWING.md) |
| report a security problem | [SECURITY.md](../SECURITY.md) |
| make a release | [RELEASING.md](RELEASING.md) |
| see what changed between releases | [CHANGELOG.md](../CHANGELOG.md) |

Rules for AI coding agents are in [AGENTS.md](../AGENTS.md) (`CLAUDE.md`
only imports it); they point back here.

## Keeping the docs true

- Every doc in the table starts with one line under its title: who it is
  for and what it contains. Only the main README, whose first lines are for
  visitors, and CHANGELOG.md, which is generated, have none.
  Keep that form when you add a file.
- Relative links and `#anchors` are checked by a test
  (`crates/mygearpanel-core/tests/markdown_links.rs`), run by
  `scripts/check.ps1`.
- [DEVICES.md](DEVICES.md) is generated from the code and checked by a test;
  the way to regenerate it is written there.
- The pictures in the main README are in `assets/screenshots/`. When a page in
  them changes, build the app
  (`cargo build --release --locked -p mygearpanel-app`) and run
  `scripts/readme-screenshots.ps1`, which renders all of them again.
- A change to a command updates [CLI.md](CLI.md); a change to a protocol fact
  updates the notes in `protocols/` in the same commit.
