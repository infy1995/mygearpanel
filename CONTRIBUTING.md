# Contributing to MyGearPanel

> For: everyone who writes code or docs for MyGearPanel. Contains: the coding standard, the guardrails, the issue format and the rules for commits.

This file is the coding standard. Code that does not follow it does not get
merged. The goal: every file reads as if one person wrote it. When in doubt,
imitate the reference file `crates/mygearpanel-core/src/setting.rs`.

Adding support for a new device? Follow
[docs/ADDING_A_DEVICE.md](docs/ADDING_A_DEVICE.md) step by step.

## Stay light

MyGearPanel exists because vendor suites are heavy. It runs all day, so it must
cost next to nothing while nobody uses it. When a feature and lightness
conflict, lightness wins or the owner decides.

- **Idle means asleep.** Wait for an event (a device report, a Windows
  notification, a command). A delay or a retry is fine when an event started
  it and it ends by itself after a few steps.
- **Ask on a timer only a device that never reports on its own.** Its protocol
  notes must show that with a measurement. Ask at most twice a second while
  its page is visible, and at most once a minute otherwise, only for a value
  shown elsewhere (the battery). A device that reports everything but its battery
  level is asked for that alone: at most once a minute, every 20 seconds while
  the window is shown (or the taskbar shows it, if its report that it fell asleep can be
  missing), or every 5 seconds while its page is visible, and only if
  the notes show that this does not keep it awake. A setting that can be changed on the
  device without a report may be read with it while the page shows that setting,
  but only for a short while if that keeps the device awake.
  Away from its page a question may
  come up to a quarter of that time early, to share a wakeup with another device.
  Where its receiver keeps the changes until they are fetched, they may be fetched twice
  a second while the window is shown, if that sends the device nothing. Do none of this
  while the device is absent or asleep (one that cannot report that it is back may be
  asked on, with one try at a time; one whose report can be missing may be asked
  every 10 seconds whether it is back, while the user sees it, with one request that
  waits for no answer and is left out while nobody uses the computer), the session is locked, the computer sleeps or the
  vendor application runs. The only other timers are the refresh of an OLED display that
  the user turned on, a macro while it plays (not while it only holds its
  keys down), its replay on the page or the example of a pair of
  keys (at most 1.5 seconds each), a lighting effect that the
  user chose while it moves (at most 20 pictures a second), the same effect on the drawing
  of the keyboard while the tab Lighting has it in view in the active window, the preview of an effect on its
  small tile there while the user points at it (the mouse, or the ring of the focus; at most 20
  pictures a second), the sign of life for a
  keyboard that the user gave to MyGearPanel, if it needs one (the K100 RGB every 50
  seconds; without it the keyboard takes the control back), and a clicked or shortly
  pressed key of a drawing until it comes back or the ball beside a pair of keys until it
  lies still (150 ms each). Only the replay, the example and the ball get about 60 pictures a second,
  because they end by themselves; what is in view with them is painted along until then.
- **Pay only for what is used.** No work for a hidden window, an absent
  device or a feature that is off.
- **One small process.** No helper services, no web engine, no account, no
  telemetry.
- **Every dependency has a price.** Prefer a little code of our own to a big
  crate.
- **Measure, don't guess.** A change to background work states its idle
  wakeups before and after in the pull request. Measure with the window hidden, open
  and hidden again: `scripts/usage-check.ps1` does it, and fails when a window that
  was closed still costs more than 20 MiB or 5 wakeups per second. Run it after a
  change to background work, the window or drawing, and before a release; after a
  change to what a screen reader is told also with `-Reader`. CI measures
  every pull request too, with the limits for a machine without a graphics card (in the
  script): that finds a timer, a leak or a heavy dependency in our own code, but not what
  the driver of a card costs.
  The size of the executable has no limit; CI only prints it.

## Workspace layout

```text
Cargo.toml              workspace: shared versions, dependencies and lints
crates/
  mygearpanel-core/     types and traits only; no OS calls, no vendor code
  mygearpanel-ui/       platform independent UI: theme, layout, widgets, input
    src/theme.rs        design tokens: colors, spacing, radii, fonts, icons
    src/canvas.rs       the drawing API (`Canvas`) + `RecordingCanvas` for tests
    src/element.rs      the element tree: layout, paint, hit testing
    src/program.rs      the Elm-style loop: model, update, view, input
    src/widget/*.rs     the reusable widgets, one file each
  mygearpanel-i18n/     every user-visible text, in every language
    src/strings.rs      `Strings`: one field per text
    src/en.rs, pl.rs    `const EN`, `const PL`: the texts of one language
  mygearpanel-win/      Windows backend: window, Direct2D, DirectWrite, taskbar
                        widgets and tray, HID transports, PNG screenshots,
                        native telemetry (`telemetry.rs`), the
                        Windows language; the only crate with `unsafe`
  mygearpanel-app/      the desktop app `mygearpanel-app` (Velopack updates)
    build.rs, mygearpanel-app.rc  embed the app icon into the exe
    src/app.rs          model, messages, update and the main page
    src/settings_store.rs, preferences.rs  the saved device settings and the
                        choices of the app
    src/gallery.rs      the `--gallery` page: every widget with sample values
    src/devices.rs      the device worker: the thread that talks to devices
    src/device_page.rs  the page of the selected device, the same for every kind: head,
                        tabs, and what the open tab shows
    src/device_tabs.rs  which tabs a device has, and which one shows a setting
    src/device_tab.rs   the Device tab, the same for every kind of device
    src/home_page.rs    the page with all devices, each with its state and one setting
    src/mouse_page.rs   the settings of the selected mouse on the main page
    src/keyboard_page.rs  the settings of the selected keyboard (Lighting and
                        Display tabs)
    src/stored_light_page.rs  the Lighting tab of a keyboard that computes its
                        effects itself
    src/keys_page.rs    the Keys tab, drawn from a view of the keys; programmed_keys.rs
                        makes it for a keyboard that stores what they do,
                        controlled_keys.rs for one that MyGearPanel controls
    src/snap_tap_page.rs  the Snap Tap tab: pairs of keys of which not both work
    src/oled.rs         128×40 monochrome OLED configuration and bitmap renderer
    src/sample.rs       sample devices in named states: screenshots and tests
    src/simulated.rs    simulated devices for the device worker (`--sample-devices`)
    src/main.rs         starts Velopack and the window (or a screenshot)
    tests/pages/        whole pages without a window: named states, layout
                        checks, flows by mouse and keyboard
  mygearpanel-devices/  `connected_devices`: the one list of connected devices,
                        the only crate that knows every driver
  mygearpanel-cli/      the `mygearpanel-cli` binary (documented in docs/CLI.md)
  mygearpanel-<vendor>/ one driver crate per vendor protocol
                        (`mygearpanel-corsair`: K100 RGB polling rate and
                        brightness; `mygearpanel-logitech`: HID++ 2.0;
                        `mygearpanel-sonix`: Dark Project ALU104 Onionite
                        keyboard; `mygearpanel-steelseries`: Apex OLED, RGB
                        lighting and Arctis Nova 7 headset;
                        `mygearpanel-turtlebeach`: Stealth Pro II headset)
assets/icon/            the app icon: SVG sources and the generated ICO and PNG
assets/licenses/        license texts of crates that ship none, notices of Velopack
assets/screenshots/     the pictures in README.md
docs/
  README.md             the map: which doc to read for which task
  DEVICES.md            the supported devices (table generated from the code)
  ARCHITECTURE.md       layers and updates
  DESIGN.md             the look and layout rules of the UI
  CLI.md                the `mygearpanel-cli` command: every command, exit codes, errors
  ADDING_A_DEVICE.md    the recipe for supporting a new device
  REVIEWING.md          how to review a pull request or your own branch
  RELEASING.md          how to publish a release
  protocols/            protocol research (layout: protocols/README.md)
    README.md           rules and templates
    <vendor>.md         the protocol: facts, byte layouts, sources
    captures/<vendor>-<model>.md  recorded request/reply bytes
.github/workflows/
  ci.yml                checks on pull requests and main (Linux) + Windows build
                        + guardrails (see "Guardrails")
  release.yml           tag v* -> Velopack installer on GitHub Releases
  security-audit.yml    weekly check for RustSec advisories
  workflow-lint.yml     zizmor + actionlint on every pull request
.github/dependabot.yml  weekly dependency update pull requests
.github/pull_request_template.md  what a pull request description asks for
.github/ISSUE_TEMPLATE/ bug report, feature request, new device support
.agents/skills/, .claude/skills/  the skills for agents: review, add a device (same files)
.githooks/              git hooks: commit-msg, pre-commit, pre-push
scripts/check.{sh,ps1}  the checks CI and you run
scripts/check-commit-msg.sh  the commit message rule (hook + CI)
scripts/setup-hooks.ps1 enables .githooks/ (once after cloning)
scripts/size-check.ps1  prints the size of mygearpanel.exe
scripts/licenses.ps1    collects the license texts shipped with the app
scripts/license-texts.ps1  what licenses.ps1 and velopack-licenses.ps1 share
scripts/velopack-licenses.ps1  writes the notices of Velopack's own programs
scripts/screenshots.ps1 renders every page in every language to PNG
scripts/readme-screenshots.ps1  renders the pictures in README.md
scripts/ui-check.ps1    checks the running app on a real desktop (optional)
scripts/window-check.ps1  uses the real window by the names of its controls
scripts/usage-check.ps1 measures memory and wakeups of the running app
scripts/test-summary.ps1  writes the test results of a CI job as Markdown
scripts/usage-summary.ps1  writes memory and wakeups of a CI job as Markdown
scripts/summaries-check.ps1  checks the scripts that write CI summaries
scripts/changelog.ps1   adds a release's section to CHANGELOG.md
scripts/release-changes.ps1  lists a release's contributors and pull requests
scripts/icon.ps1        renders the app icon (ICO, PNG) from its SVGs
cliff.toml              how git-cliff turns commits into CHANGELOG.md
deny.toml               cargo-deny: licenses, advisories, sources
```

What goes where:

- A type or trait used by more than one crate → `mygearpanel-core`.
- Anything vendor specific (report IDs, byte layouts, quirks) → that vendor's
  driver crate, never `mygearpanel-core`.
- Anything that opens or talks to devices (USB/HID) → `mygearpanel-win` only
  (its HID transports); drivers get a `Transport`.
- Finding which devices are connected → `mygearpanel-devices`, which asks each
  driver crate.
- Frontends (`mygearpanel-app`, `mygearpanel-cli`) contain no protocol logic.
  They take user input, call drivers and show results. Something both of them
  need moves to `mygearpanel-core` (rule of two, see "Reuse").
- Every text the user reads → a field of `mygearpanel_i18n::Strings` (see
  "Translations").
- Everything visual → `mygearpanel-ui` (see "UI: reuse elements"). Calls to the
  Windows API (windows, drawing, text, input) → `mygearpanel-win` only.
  `mygearpanel-app` holds the app's model, `update` and `view` functions, all
  plain safe Rust with unit tests. Blocking work (network, devices) runs on a
  worker thread and reports back with a message through `mygearpanel_ui::Proxy`.

Every crate's `Cargo.toml` inherits shared fields (`version.workspace = true`,
`license.workspace = true`, ...) and has `[lints] workspace = true`.

## Driver crate structure

Every driver crate has the same files, so knowing one driver means knowing
all of them:

```text
crates/mygearpanel-<vendor>/
  src/
    lib.rs          crate docs and `pub use` re-exports, nothing else
    protocol.rs     pure functions that build and parse reports
                    (or protocol.rs + protocol/ when it grows)
    models.rs       const table of supported models
    layout.rs       only keyboards the app draws: where their keys are
    keys.rs         only keyboards whose keys can stop typing: which do
    driver.rs       the `Device` impl, generic over `T: Transport`
    discovery.rs    which devices answer behind one interface, generic over
                    `T: Transport` (called by mygearpanel-devices)
  tests/
    driver.rs       driver tests with `MockTransport`
```

- **`protocol.rs`**: `encode_<command>` builds report bytes,
  `decode_<answer>` parses them. No I/O, no state, no `Transport`. Every
  function is unit tested with captured bytes, in the same file.
- **`models.rs`**: data, not code. One row per model: vendor ID, product ID,
  name, `DeviceKind`, supported settings, limits (e.g. maximum DPI). Adding a
  model that speaks a protocol we already support means adding one row.

  ```rust
  // Illustration only; real rows come from docs/protocols/<vendor>.md.
  pub const MODELS: &[Model] = &[
      Model {
          vendor_id: 0x1234,
          product_id: 0x5678,
          name: "Example Mouse",
          kind: DeviceKind::Mouse,
          settings: &[SettingKind::Dpi, SettingKind::PollingRate],
          max_dpi: 32_000,
      },
  ];
  ```

- **`driver.rs`**: `struct <Vendor>Device<T: Transport>`. It looks up its
  model row, calls `encode_*`, writes through the transport, reads and calls
  `decode_*`. It contains no byte layouts and no per-model `match`.
- **`discovery.rs`**: one public function, `find_<devices>(product_id, open)`,
  that probes one HID interface through transports it opens with `open` and
  returns the connected devices behind it. Not finding a device is not an
  error. `mygearpanel-devices` calls it for every interface of the vendor.

## Reuse

- **No copy-paste between drivers.** When a second driver needs a helper that
  already exists in another driver, move it to `mygearpanel-core` (or a shared
  crate) in the same change ("rule of two").
- **Data tables over `match`.** Differences between models belong in
  `models.rs`, not in branches spread over the driver.
- **Generic inside, dynamic at the edge.** Drivers are generic over
  `T: Transport`; frontends hold `Box<dyn Device>`.
- **One concept, one type.** DPI is always `Dpi`, never a bare `u32` in one
  place and a `u16` in another. Convert to wire format only in `encode_*`.
- **Every device is built like the others.** What devices share goes into shared
  code; what only one has, only that one shows. The parts that exist, for every
  kind of device: [docs/BUILDING_A_PAGE.md](docs/BUILDING_A_PAGE.md#elements).

## UI: reuse elements

Every visual element is built once and reused everywhere. Nothing is drawn
ad hoc in the app. Before a change of the UI read
[docs/BUILDING_A_PAGE.md](docs/BUILDING_A_PAGE.md) and
[docs/DESIGN.md](docs/DESIGN.md).

- **Every visual element is a widget in `mygearpanel-ui`** (`src/widget/`, one
  file per widget). A widget is a small builder that turns into an
  `Element`: either a leaf that paints itself through the `Canvas` trait, or
  a stack composed of other widgets (`StatTile` is a `Card` with `Icon`s and
  `Label`s). Widgets only draw through `Canvas`; they never call the OS.
- **The app only composes.** `mygearpanel-app` builds its pages from widgets,
  rows, columns and spacers (`Element::row`, `Element::column`,
  `Element::spacer`). It contains no colors, no font sizes, no drawing
  code and no texts (those come from `Strings`, see "Translations"). A
  page frame or a section used twice becomes a function (rule of two), and
  a function the second page needs too becomes a widget.
- **New looks are theme tokens.** Colors, spacing (`Space::S`, `Space::L`,
  ...), radii, font sizes, stroke widths and icon glyphs live in
  `mygearpanel-ui/src/theme.rs`. Widgets take every look from the `Theme`;
  text looks are chosen by purpose (`TextRole::Caption`, `TextRole::Display`,
  ...), e.g. `TextRole::SectionTitle` for the semibold title of a group. A
  literal color in a widget or in the app, or a literal size in the app, is a
  bug; the constants for the proportions of one widget stay in its file. A test
  (`mygearpanel-app/tests/literal_looks.rs`) reads the app's sources without
  their tests for `Color::from_hex`, `Color::rgba` and `Length::Fixed(<number>`;
  it does not look into widgets, and an exception is listed there with its
  reason. Another (`mygearpanel-ui/tests/design_values.rs`) compares the values
  in [docs/DESIGN.md](docs/DESIGN.md#values) with the theme. A text that must
  stay on one line (a device name in the bar) is drawn with
  `Canvas::text_trimmed`.
- **A new element is a new widget file** with tests (at least one paint test
  with `RecordingCanvas` and one hit test, see the existing widgets) **and an
  entry in the `--gallery` page** (`mygearpanel-app/src/gallery.rs`), the living
  catalogue of all widgets. It also gets a row in the table of
  [docs/BUILDING_A_PAGE.md](docs/BUILDING_A_PAGE.md#elements), which a test
  (`mygearpanel-ui/tests/page_guide.rs`) checks. Check the look with
  `cargo run -p mygearpanel-app -- --screenshot target\screenshots\gallery.png --gallery`.
- **Rule of two applies to widgets**: when a second widget needs the same
  drawing (e.g. the card background `Surface`), it moves into its own
  widget that both use.
- **The design rules** (what each color and text role is for) are in
  [docs/DESIGN.md](docs/DESIGN.md); which widget to take is in
  [docs/BUILDING_A_PAGE.md](docs/BUILDING_A_PAGE.md#elements).

## Icon

The app icon is drawn in two SVGs in `assets/icon/`, the only source:
`mygearpanel.svg` (32 px and above) and `mygearpanel-small.svg` (a simpler
variant for 16 to 24 px, so the tray and the title bar stay crisp). To
change it, edit the SVGs, run `.\scripts\icon.ps1` (needs
`cargo install --locked resvg`) and commit the SVGs together with the
regenerated `mygearpanel.ico` and `mygearpanel-256.png`. Never edit the ICO or
the PNG by hand. The ICO is embedded into `mygearpanel.exe`
(`crates/mygearpanel-app/build.rs`) and given to the Velopack installer
(`release.yml`); the PNG is shown in README.md.

## Translations

MyGearPanel speaks English and Polish from the start. English is the source
of every text and the fallback for any other language.

- **Every text the user reads is a field of `Strings`**
  (`crates/mygearpanel-i18n/src/strings.rs`), never a string literal in the
  app. Widgets take their texts from the app; the app takes them from
  `model.strings()`. Names that are the same in every language (the app
  name, device names, units of numbers) are not texts.
- **A new text is one change in three files**: the field in `Strings` with a
  doc comment for translators (where it appears, the English original), and
  its value in `en.rs` and `pl.rs`. A language without the field does not
  compile, so nothing ships half translated.
- **Texts with values are functions** (`fn(u32) -> String`), so every
  language puts the value where its grammar wants it. Words that follow a
  number pick their form with `Language::plural` (Polish has three: 1
  godzina, 2 godziny, 5 godzin); decimal numbers use the language's
  separator (0.5 / 0,5).
- **Translate the meaning, not the words.** Polish texts read like a Polish
  app (correct diacritics, natural word order); they are often longer, so
  check both languages with `--lang en` and `--lang pl` screenshots.
- **The language** comes from `--lang <tag>`, otherwise from the Windows
  display language (`mygearpanel_win::user_language`), otherwise English. The
  user can switch it live in the "Language" group of the Settings page.

Adding a language (e.g. German):

1. add a variant to `Language` and to `Language::ALL`, with its `tag`
   (`de`), its own `name` ("Deutsch") and its plural rule in
   `Language::plural` (with a test),
2. add `src/de.rs` with `pub(crate) const DE: Strings` (copy `en.rs`,
   translate every value) and return it from `Language::strings`,
3. check every page with `--lang de` screenshots.

## Code style (one voice)

`setting.rs` is the reference file; new code imitates it.

**Item order** in every module file:

1. module doc `//!`
2. `use` imports, then `mod` declarations and `pub use` re-exports
3. `const`s and `static`s
4. types, each followed directly by its inherent `impl`, then its trait
   impls: our own traits first, then std traits (`Display`, `From`, ...)
5. public free functions, then private helper functions
   (in `main.rs`, `fn main` is the first function)
6. `#[cfg(test)] mod tests` last (inside it, the same order)

**Imports**: three groups separated by a blank line: `std`/`core`, external
crates, crate-local (`crate::`, `super::`). rustfmt sorts within a group, but
the grouping is manual (`group_imports` is a nightly-only option). No glob
imports, except `use super::*;` in tests.

```rust
use std::time::Duration;

use thiserror::Error;

use crate::{Result, Setting};
```

**Naming verbs**, the same everywhere:

| Purpose                       | Name                    | Example                    |
| ----------------------------- | ----------------------- | -------------------------- |
| Constructor (validating)      | `new`, returns `Result` if it can fail | `Dpi::new(800)` |
| Conversions                   | `from_*`, `as_*` (cheap), `to_*` (costly), `into_*` (consumes) | `PollingRate::from_hz`, `as_hz` |
| Build report bytes            | `encode_<command>`      | `encode_set_dpi`           |
| Parse report bytes            | `decode_<answer>`       | `decode_ack`               |
| Getter                        | field name, no `get_`   | `info()`, `written()`      |
| Inner value of a single-field newtype | `get()` (like `NonZeroU32::get`) | `Dpi::get` |

**Doc comments**: the first line is one sentence ending with a period.
Functions start with a verb in the third person ("Returns the rate in
hertz."); types, fields and constants with a noun phrase ("Mouse sensitivity
in dots per inch."). Then a blank line and details. Sections in this order:
`# Errors`, `# Panics`, `# Examples`.

**Comments**: full sentences that explain *why*, not *what*. Byte layouts use
one fixed format, on the line(s) right above the function that builds or
parses the report: `[offset] meaning`, ranges half-open like Rust slices,
two spaces between fields, multi-byte values say their byte order.

```rust
/// Builds the report that sets the DPI.
// [0] report id 0x10  [1] command 0x01  [2..4] DPI / 50 (big endian)
fn encode_set_dpi(dpi: Dpi) -> Result<[u8; 4]> {
```

**Error messages**: lower case, no trailing period, include the offending
value (see "Errors").

**Tests**: named `<subject>_<condition>_<expected>` as a snake_case sentence
(the condition may be left out when there is none):
`dpi_below_minimum_is_rejected`, `mock_read_without_queued_response_fails`.
Arrange, act and assert are separated by blank lines:

```rust
#[test]
fn polling_rate_with_unknown_hz_is_rejected() {
    let result = PollingRate::from_hz(300);

    assert!(matches!(result, Err(Error::InvalidValue { .. })));
}
```

## Modern Rust

We write Rust for the latest stable toolchain (`rust-toolchain.toml` follows
`stable`), edition 2024.

- **MSRV**: `rust-version` in the root `Cargo.toml` is the stable version that
  was current when it was last bumped. Bump it deliberately, in its own
  `chore:` commit, when we want newer features; never lower it. CI builds
  with exactly that version (the `msrv` job).
- `#[expect(lint, reason = "...")]`, never `#[allow]` (see "No warnings").
- No `unsafe`, with exactly one exception. The workspace denies
  `unsafe_code`, and every crate root has `#![forbid(unsafe_code)]`, which
  nothing inside the crate can override. Only `mygearpanel-win`, the thin layer
  over the Windows API, opts out with a crate-level
  `#![expect(unsafe_code, reason = "...")]` (written as
  `cfg_attr(windows, ...)`, because the crate is empty elsewhere). There,
  every `unsafe` block does one unsafe operation and starts with a
  `// SAFETY:` comment saying why it is sound; clippy enforces both
  (`multiple_unsafe_ops_per_block`, `undocumented_unsafe_blocks`). A new
  crate never gets this exception: it asks `mygearpanel-win` (or a future
  `mygearpanel-hid`) for a safe API instead.
- Inline format arguments: `format!("{value} Hz")`, not `format!("{} Hz", value)`.
- `let`-`else` and let-chains (`if let Some(x) = a && x > 0`) where they read
  better than nested `if`s.
- `std::sync::LazyLock` / `OnceLock`, not `lazy_static` or `once_cell`.
- Module files as `foo.rs` + `foo/bar.rs`, never `foo/mod.rs`.
- No `anyhow` in library crates; they return `mygearpanel_core::Result`.
- `impl Trait` arguments and iterators instead of manual index loops.
- `#[must_use]` where ignoring a return value is a bug (clippy pedantic
  points out most of them).

## Errors

- Library crates define errors with a `thiserror` enum and return
  `crate::Result<T>` (an alias for `Result<T, Error>`). Use the error type of
  `mygearpanel-core` unless a crate really needs its own.
- No `unwrap()`, `expect()`, `panic!()`, `todo!()` or `dbg!()` outside tests.
  Clippy enforces this. If something "cannot fail", return an error anyway or
  explain in a comment why a different construct is safe.
- Error messages are lower case, without a trailing period, and say what
  went wrong with which value: `invalid value for DPI: 10 is outside 50..=50000`.
- The CLI turns errors into a message on stderr and a non-zero exit code
  (2 for wrong usage, 1 for everything else). `main` only does I/O; logic
  lives in a function that returns `Result` and is unit tested.

## Parse, don't validate

Check values once, where they enter the program, and encode the result in a
type. Example: `Dpi::new(800)` returns `Result<Dpi>`; once you hold a `Dpi`,
it is in range, and no other code checks it again.

- Use newtypes (`struct Dpi(u32)`) with a private field and a validating
  constructor, or enums (`PollingRate`) when the set of values is small.
- Driver-specific limits (e.g. a mouse that only goes to 32 000 DPI) are
  checked by the driver and reported as `Error::InvalidValue`.

## Hardware I/O only through `Transport`

Drivers never open devices, call hidapi or touch the OS. They receive
something that implements `mygearpanel_core::Transport` (`write` a report,
`read` a report) and do everything through it. Why:

- drivers can be unit tested with `MockTransport`, without hardware,
- tests can assert the exact bytes a driver sends.

How to test a driver:

1. Capture the real exchange with the device (e.g. Wireshark + USBPcap while
   the vendor app changes a setting).
2. Write the captured reports into
   `docs/protocols/captures/<vendor>-<model>.md` (template in
   [docs/protocols/README.md](docs/protocols/README.md)). Tests keep the
   bytes they use as arrays in the test code, with a comment
   `// capture: docs/protocols/captures/<file>.md, <entry label>`.
3. Queue the device's answers with `MockTransport::push_response`, apply the
   setting, compare `MockTransport::written()` with the expected reports.

See `crates/mygearpanel-core/tests/example_driver.rs` for the pattern. Driver
crates get `MockTransport` through the `testing` feature:

```toml
[dev-dependencies]
mygearpanel-core = { path = "../mygearpanel-core", features = ["testing"] }
```

## Protocol notes

Every protocol fact used by a driver is written down in
`docs/protocols/<vendor>.md` with its source (capture, documentation, another
project). See [docs/protocols/README.md](docs/protocols/README.md) for the
template.

A fact may come from the USB traffic of a device we own, the answers of that
device, and public sources (documentation, other open source projects).
Recording the USB traffic while the vendor application runs is fine.

Whether the vendor application or web configurator itself may be read depends on
its license. Read that first, and write what it says into the protocol notes:

- **It forbids analysis**: do not. Only our own measurements and the public sources
  above count.
- **It does not forbid it**: read to understand the protocol. Take plain facts
  only, never code, tables or graphics.

Either way, confirm every fact on the real device before a driver uses it.

## Licensing and other projects

MyGearPanel is licensed under GPL-3.0-or-later (see [LICENSE](LICENSE)).

**We write all code ourselves.** Projects like HeadsetControl, Solaar,
OpenRGB, libratbag, rivalcfg, ckb-next and BatteryHub are valuable sources of
knowledge about how devices work, and most of them would even be
license-compatible. We still never take code from them, because we want one
consistent design and full understanding of every line.

Allowed:

- reading their code and docs to understand a protocol,
- citing them as a source in `docs/protocols/<vendor>.md`.

Not allowed:

- copying their code, or translating it line by line into Rust,
- pasting their data structures or large tables wholesale.

Plain facts are fine to use: a device's VID/PID, a command number, the
meaning of a byte. Write each one down in the protocol notes with its
source, in our own words and in our own format, and confirm it with our own
capture where possible.

Read, understand, close the other project, then design the implementation
that fits our architecture.

## Documentation

- Every `pub` item has a `///` doc comment (the `missing_docs` lint warns).
  Form and section order: see "Code style".
- Functions returning `Result` have an `# Errors` section; add `# Panics` if
  something can panic (it should not).
- Add an example (it becomes a doc-test) where usage is not obvious.
- A new or changed command of `mygearpanel-cli` updates
  [docs/CLI.md](docs/CLI.md) in the same commit (a test checks that every
  command of `mygearpanel-cli --help` has a section there).

## Tests

- Unit tests live next to the code, in `#[cfg(test)] mod tests` at the end of
  the same file.
- Integration tests (public API only, or running the binary) live in
  `crates/<crate>/tests/`.
- A new device state or page goes into `states()` in
  `crates/mygearpanel-app/tests/pages/states.rs`: its layout is then checked in
  every language and window size.
- A new control or flow gets a test in
  `crates/mygearpanel-app/tests/pages/flows.rs`: it drives the real page by
  mouse and keyboard and checks what is shown and the effects asked for.
- From a click to the changed page in the real window: `scripts/window-check.ps1`
  (a new case only for a new way through the app, not for each setting). Logic
  and layout of a page are for the page tests above, how it looks for the
  screenshots.
- Taskbar, tray icon and Explorer are a case in the optional
  `scripts/ui-check.ps1`: a new case is one `Add-Case` block there. How to run
  either script: the comment at its top.
- Every bug fix comes with a test that fails without the fix.
- Tests may use `unwrap()`/`expect()`; prefer `assert_eq!` over `assert!` so
  failures show both values.
- Naming and layout: see "Code style".

## Naming

Standard Rust naming (`snake_case` functions and modules, `CamelCase` types,
`SCREAMING_SNAKE_CASE` constants). Additionally:

- Crates: `mygearpanel-<name>`.
- Units in names when a plain number is used: `timeout_ms`, `as_hz()`.
- Prefer full words: `polling_rate`, not `pr`.
- Verbs for constructors, conversions and protocol functions: see "Code
  style".

## Files of the app

What is there now: the map in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#files-of-the-app). For a new file:

- It lies in `%APPDATA%\MyGearPanel`, never in `%LOCALAPPDATA%\MyGearPanel`: that is the
  install folder (the reason is in docs/ARCHITECTURE.md, "UI flow").
- Directly in it are only files of which there is one for the whole app, such as `app.ini`.
- A file per device, or a kind of which there can be several, goes into a folder named after
  what is in it: `backups`, `logs`, `macros`. The file of a device is named by its kind,
  vendor ID and product ID, `keyboard-0c45-80cc` (`DeviceKey::file_stem`).
- The ending tells what it is: `.ini` for settings that a person may read and change, `.dat`
  for data of the app, `.bak` for backups, `.log` for logs. No `.txt`.
- Add it to the map in the same commit. A file that moves or gets another name takes the old
  one along at the start of the app.

## No warnings

`cargo clippy --workspace --all-targets -- -D warnings` must be clean, with the
pedantic group on. If a lint is wrong for a specific spot, add
`#[expect(clippy::lint_name, reason = "...")]` on the smallest possible item.
`#[allow]` is itself a warning (`clippy::allow_attributes`): unlike `allow`,
`expect` warns when the lint stops firing, so stale exceptions get removed.
Never disable lints for a whole crate without discussion.

## Dependencies

New dependencies are added only in the root `[workspace.dependencies]` and
used with `dep.workspace = true`. The commit or PR that adds one explains why
it is needed and why the standard library is not enough. Keep the list short.
Its license must be allowed by `deny.toml` (`cargo deny check`, see
"Guardrails").
Check the crate's current documentation for the exact version in
`Cargo.toml` before using its API; do not rely on memory.

## Language

Everything in the repository and on GitHub is in English: code, comments,
docs, commit messages, branch names, issues, pull requests (title and
description), reviews and comments. The only exception is the text of the app
in other languages (see "Translations"). An issue somebody reported in
another language stays as it is; we answer in English.

## Issues and milestones

Every piece of work is a GitHub issue; work planned for a release is in
that release's milestone. Before opening a new issue, search the open ones:
extend an issue that already covers the topic instead of opening another.

Small changes found while working on something else need no issue: a fix
to the docs or the agent rules, a typo, a comment, a small refactor that
changes no behaviour. Put each into the current pull request as its own
commit (`docs:`, `chore:`, `refactor:`) and name it in one line of the pull
request's description. A change users would notice, one that needs the
owner's decision, and anything deferred for later always get an issue.

People reporting a problem use the forms (bug report, feature request, new
device support) and describe it in their own words. When we take an issue
up, it gets our format: a title `Area: what` and the sections below. Areas:
`App`, `UI`, `Devices`, `Logitech`, `CLI`, `Translations`, `Tests`, `CI`,
`Docs`, `Release`. A new device vendor gets its own area, like `Logitech`.

```markdown
## Problem
Why: what is missing or broken today.

## Proposal
How it should work, from the user's side.

## Tasks
- [ ] concrete steps to tick off

## Notes
Dependencies (#N), limits, links. Optional.
```

In our own issues the body is written this way from the start. In an issue
someone else reported, their text stays as it is; Tasks and Notes are added
below it. Labels: one type (`enhancement`, `bug`, `documentation`), plus
`good first issue` where it fits. A pull request closes its issue with
`Closes #N`.

Triage, before anyone works on an issue:

| Label | Means | Set by |
|-------|-------|--------|
| `triage` | new, not analysed yet | the forms |
| `needs info` | waiting for the reporter's answer | us, with a comment asking for it |
| `ready` | analysed, has our format, can be picked up | us |

1. Analyse the report (reproduce it, read the log, search for an existing
   issue) and write a comment with what was found and what happens next.
2. Then one of:
   - a duplicate: close it with a link to the existing issue and add what
     is new there;
   - something is missing: `needs info` and the question in the comment;
   - clear: our title, Tasks and Notes, `triage` replaced by `ready`, and
     the milestone if it belongs to a planned release.
3. Only issues labelled `ready` are picked up. Our own issues are written
   after this analysis, so they get `ready` when they are opened.

## Commits

- [Conventional Commits](https://www.conventionalcommits.org/):
  `feat(cli): set the polling rate`, `fix(cli): exit with code 2 on an unknown command`,
  `docs: ...`, `test: ...`, `refactor: ...`, `chore: ...`.
- **`feat`, `fix` and `perf` descriptions are written for users**: they
  become the changelog and the release notes ([cliff.toml](cliff.toml),
  [docs/RELEASING.md](docs/RELEASING.md)). Imperative mood, the effect a
  user notices, no internal names (types, crates, functions). The scope is
  fine; it is shown in bold.

  ```text
  good: fix(app): keep the battery level visible after the headset sleeps
  bad:  fix(app): reset BatteryCache in on_suspend
  ```

  Every other type (`refactor`, `test`, `chore`, `docs`, `ci`, `style`,
  `build`) stays out of the changelog, so write those for developers.
- **Breaking changes** get a `!` after the type or scope
  (`feat(cli)!: rename the --dev option to --device`), optionally with a
  `BREAKING CHANGE: <what the user has to do>` footer. They are listed first
  in the changelog, whatever their type.
- Allowed types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `chore`,
  `ci`, `build`, `style`, `revert`. Scopes are lowercase
  (`fix(app): ...`). Merge, `git revert` and `fixup!`/`squash!` messages
  are accepted too. The commit-msg hook and CI check this (see
  "Guardrails").
- One logical change per commit.
- **Fixes to a branch that is not merged yet go into the commit they fix**,
  not into a commit of their own: `git commit --fixup <commit>`, then
  `git rebase --autosquash main` before the pull request is merged. `fix`
  is only for bugs that reached `main` or a release; a "fix" of code no
  user ever ran would show up in the changelog as a change that never
  happened.
- Pull requests are merged with **Rebase and merge** (the only option the
  repository allows): every commit lands on `main` as it is, so a pull
  request with three features gives three changelog entries. Make the
  commits tidy before merging.
- Every commit passes fmt and clippy (the pre-commit hook:
  `scripts/check.ps1 --quick`), every push passes every step (the pre-push
  hook: `scripts/check.ps1`; on Linux run `scripts/check.sh`). Run the tests
  of the crates you changed before you commit.

## Guardrails

Automatic checks that keep the project from drifting. Enable the local hooks
once after cloning: `.\scripts\setup-hooks.ps1` (sets `core.hooksPath` to
`.githooks`). Never bypass a hook (`git commit --no-verify`): fix the
problem instead.

| Check | Where it runs | Run it locally |
|-------|---------------|----------------|
| fmt, clippy | pre-commit and pre-push hooks; CI `checks` (Linux) and `windows` | `.\scripts\check.ps1 --quick` |
| test, doc, docs (links, DEVICES.md) | pre-push hook; CI `checks` (Linux) and `windows` | `.\scripts\check.ps1` |
| The summaries of CI (numbers of tests, memory and wakeups) are right | pre-push hook; CI `windows` | `.\scripts\summaries-check.ps1` |
| Commit messages (Conventional Commits) | commit-msg hook; CI `commit messages` (every commit of a pull request) | `sh scripts/check-commit-msg.sh <file>` or `--range main..HEAD` |
| Size of `mygearpanel.exe`, only printed | CI `build` | `cargo build --release --locked -p mygearpanel-app`, then `.\scripts\size-check.ps1` |
| Memory and wakeups of the app with its window hidden, open and hidden again | CI `usage` (Windows), without a graphics card; with one only locally | `cargo build --release --locked -p mygearpanel-app`, then `.\scripts\usage-check.ps1` |
| The real window can be used by the names of its controls: pages, a setting, a profile, a mouse asleep, quit | CI `usage` (Windows) | `cargo build --release --locked -p mygearpanel-app`, then `.\scripts\window-check.ps1` |
| Executables start without the Visual C++ runtime | CI `build`, release workflow | `cargo build --release --locked -p mygearpanel-app -p mygearpanel-cli`, then `.\scripts\runtime-check.ps1 <path-to-exe>` for each |
| License texts of every crate in the app | CI `build`, release workflow | `.\scripts\licenses.ps1` (texts in `target/licenses`) |
| `VPK_VERSION` and the notices of Velopack's programs match the `velopack` crate | pre-push hook; CI `checks` (Linux) and `windows` | `cargo test --locked -p mygearpanel-app --test velopack_version` |
| Screenshots (main page, every sample device state, settings and gallery, en and pl) | CI `build`, artifact `screenshots` | `.\scripts\screenshots.ps1` (PNGs in `target/screenshots`) |
| MSRV (`rust-version` in `Cargo.toml`) | CI `msrv` (Windows) | `cargo +<rust-version> check --workspace --all-targets --locked` |
| Licenses, RustSec advisories, duplicate crates, sources | CI `cargo-deny` (Linux); advisories also weekly (`security-audit.yml`) | `cargo install --locked cargo-deny`, then `cargo deny check` |
| Workflow security and mistakes (zizmor, actionlint) | CI `Workflow lint` (every pull request) | in WSL: `uvx zizmor .github`, `uvx --from actionlint-py actionlint` |
| Dependency updates | Dependabot, weekly pull requests | - |

Where each rule lives, so it is defined only once:

- **Commit messages**: `scripts/check-commit-msg.sh` (the types and the
  pattern). The hook `.githooks/commit-msg` and the CI job both call it.
- **Dependencies**: `deny.toml`. Allowed licenses must be compatible with
  GPL-3.0-or-later. A license that only one crate needs goes into
  `[[licenses.exceptions]]` for that crate, and every ignored advisory has a
  reason and an expiry date.
- **MSRV**: `rust-version` in the root `Cargo.toml`; CI reads it from there.
- **Dependabot**: `.github/dependabot.yml`. Its commits are `build(deps)`
  (crates) and `ci(deps)` (actions), so they pass the commit check and stay
  out of the changelog.

## Firmware

Never write code that flashes, writes or modifies device firmware, and never
send commands whose effect you do not understand. If a protocol command is
unknown, document it and leave it alone.
