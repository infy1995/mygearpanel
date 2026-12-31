# Adding a device

> For: anyone adding support for a new device. Contains: the step-by-step recipe from identifying the device to merged code.

The recipe from "I have a new device" to merged code. Follow the steps in
order; each one produces something the next one needs. The coding rules are
in [CONTRIBUTING.md](../CONTRIBUTING.md), the layers in
[ARCHITECTURE.md](ARCHITECTURE.md). Agents can start this with the
`mygearpanel-add-device` skill.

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
  probably **one new row in that crate's `models.rs`** plus a test. Write
  its IDs into the protocol notes (step 5), add the row (step 7) and the test
  (step 9), then go on with step 12.
- If the protocol exists but the device needs a new command, extend that
  driver; do not start a second driver for the same protocol.

## 3. Research (read only)

- Read what others found out: HeadsetControl, Solaar, OpenRGB, libratbag,
  rivalcfg, ckb-next, vendor documentation, forum posts.
- **Read to understand, never copy** (see "Licensing and other projects" in
  CONTRIBUTING.md). Take notes in your own words and keep the links for the
  sources section.

## 4. Capture real traffic

Two rules come before everything else: **ask the device only questions
whose effect you know** (read requests), and **never send anything that
writes firmware** (see "Firmware" in [CONTRIBUTING.md](../CONTRIBUTING.md)).
Writing settings into the memory of a device has rules of its own, see
"Settings stored in the device" below.

### Read requests only

- Before you send a request, confirm that it is a getter (it reads, it does
  not change anything). Confirm it from **two sources**: for example the
  vendor's own feature list and another project's notes, or the protocol
  notes in `docs/protocols/`. If only one source says so, treat the request
  as unknown and do not send it.
- A function you cannot name is not a getter because its number is "close
  to" one. Look up every feature and every function you send.

### The tools

- Start with `mygearpanel-cli hid list`: it shows every HID collection (IDs,
  usage page, usage). Write down the collections of every connection
  before you send anything, and send only to those.
- `mygearpanel-cli hid send <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES> --yes-write-raw` writes
  one report and prints what comes back within 500 ms ([CLI.md](CLI.md)). Give
  the usage when a usage page has several collections (a Logitech receiver
  has `ff00:0001` for short and `ff00:0002` for long reports), because only
  the chosen collection is read.
- `mygearpanel-cli hid listen` prints what a device sends on its own, from several
  collections at once, for example while a person plugs a cable in.
- A throwaway script is fine when these are not enough: for example to walk a
  whole feature list. Keep it in a scratch folder
  outside the repository and never commit it. Only the bytes and a
  description of the method go into the capture file.
- Wireshark with USBPcap (Windows) or `usbmon` (Linux) shows what the vendor
  app sends. Use them to learn, then reproduce the requests yourself.

### What to record

- **Every connection type** the device has: receiver or Bluetooth, and the
  cable. The IDs, the device index and some answers differ between them.
- **The full feature or command list** the device reports, with every entry
  (also the ones you do not understand), and the answers to every getter
  you will use.
- **Connect and disconnect**: switch the device off and on, plug the cable
  in and out, and note what the host sees each time (notifications, errors,
  the handles that close). The driver must resend the settings after a
  reconnect, so this is part of the protocol.
- **A sleeping device**: what a request gets while the device is asleep,
  switched off or on the cable. That is the error your driver will see.

### Other software on the same channel

The vendor app (G HUB, iCUE, SteelSeries GG, ...) sends its own requests on
the same collections, and the replies to them arrive where you read. It can
also change the device: for example the Superlight 2 was found in onboard
mode after G HUB was closed. So write down which software ran during each capture
(the capture file has a line for it), and leave out the foreign requests
and replies or label them as the vendor app's.

### Privacy

Serial numbers and unit IDs identify one device. Never record them and never
commit them: print the reply with those bytes masked as `xx` (mask them
before they are written anywhere), and say so in the capture file.

### Set checks

Changing a setting on the real device is the last step, not the first.

- Only with the owner's OK, and only when the vendor app is closed (check
  that no process of it is left running, apart from an updater).
- Read the current values first and write them down. Change one value at a
  time, read it back, and **always restore the values you read first**.
- Never set anything you cannot restore.

### Settings stored in the device

Some devices keep their settings in their own memory. It wears out, and a
mistake stays after the cable is pulled. Write there only settings that the
vendor's own program lets the user store, and only when all of this is true:

1. Two sources confirm the command and what it overwrites.
2. Everything it overwrites was read and saved first. What the device does not let
   anyone read is named in the protocol notes, and the user is told before the write.
3. The owner of the device agreed to this write.
4. The result is read back and compared.
5. After the check the old values are restored, and compared again.

A table is always written whole, never in part. A driver writes only when the
user changes something: never on a timer, and never when nothing changed.

### Write it down

Put the relevant reports into `docs/protocols/captures/<vendor>-<model>.md`
(template in [protocols/README.md](protocols/README.md)): the date, the
tool, the connection, the firmware versions and the software that ran
alongside. Tests copy the bytes they use as arrays into the test code, with
a comment pointing to the capture entry. The Logitech example is
[the PRO X Superlight 2 capture](protocols/captures/logitech-pro-x-superlight-2.md);
what it taught is in the "Decisions" part of
[protocols/logitech.md](protocols/logitech.md#decisions).

## 5. Write the protocol notes

Create or extend `docs/protocols/<vendor>.md` from the template in
[protocols/README.md](protocols/README.md): device IDs, report format,
every command with request and response bytes, open questions, sources.
A driver may only use facts that are written down here.

For a new vendor the two-source rule of step 4 holds for every fact:
command numbers, byte layouts and value mappings need two independent
sources (another project, the vendor's notes, your own capture). A fact
with one source is marked **single source** in the notes, and a setter
with one source is not sent until your own capture confirms it.

## 6. Implement the protocol, test first

In `crates/mygearpanel-<vendor>/src/protocol.rs` (layout: "Driver crate
structure" in CONTRIBUTING.md):

1. Write a unit test with the captured bytes: `encode_<command>(value)` must
   produce the captured request, `decode_<answer>(bytes)` must parse the
   captured response.
2. Run it and watch it fail.
3. Write the pure function, with the byte layout comment above it.
4. Add tests for invalid input: wrong length, wrong report ID, error status.

## 7. Add the model row

Add the device to `models.rs`: vendor ID, product ID, name, kind, supported
settings and limits. No per-model code elsewhere. Then regenerate the
table in [DEVICES.md](DEVICES.md) (the way is written there); a test fails
while it is out of date. Add the name to the table in the main
[README.md](../README.md#supported-devices) by hand.

The row also has a short name, for the bar with the devices, where the full one does not fit:
as few words of the name as still tell the model, such as "K100" for "K100 RGB". In the small
text of the bar (12 DIP) it is at most as wide as an item there (76 DIP). A test measures it
(`crates/mygearpanel-win/src/text.rs`): a new driver crate is added to its `short_names()`,
and to the dev-dependencies of `mygearpanel-win`. The driver returns the name
from `Device::short_name`; for a model that it does not know by name it returns `None`, and the
kind of the device stands for it.

A device that stores its settings itself says so with `Device::keeps_settings`,
and one that never reports on its own with `Device::must_be_asked`; the notes
must show the latter with a measurement (CONTRIBUTING.md, "Stay light").
When changes take effect immediately in RAM and a separate command writes them
to flash, the driver leaves that save out of `Device::apply`, reports pending
changes with `Device::has_unsaved_changes`, and writes them in
`Device::save_changes`; the worker then saves once after changes pause, on
exit, before sleep, and before closing the device for a vendor app.
All questions follow one schedule (`devices/asked.rs`), and a device only states its
values in `Device::ask_schedule`: how often it is asked while the window is hidden, while
it is shown and while the page of the device is shown. One that must be asked has the
usual ones already. One that reports everything except its battery level returns some too
(the Dark Project keyboard); its `Device::try_battery` then sends no request twice, and
the notes must show that asking this often does not keep it awake.
A device that answers nothing while it sleeps, but surely reports
`DeviceEvent::Connected` every time it wakes up, says so with
`Device::reports_waking`: after a request without an answer the worker asks it nothing
until then, and looks for it once when the window is shown, its page opened or the
session unlocked. Without that promise, one with a schedule keeps its handle and is asked by
it until it answers, and one without is looked for again.
If the driver sees a reply after it gave up a request, it reports `DeviceEvent::Heard`: the
device is awake.

A device whose firmware version can be read (never written) returns `true` from
`Device::tells_firmware`, also while it waits, and the version from `Device::firmware`, as the
vendor's app writes it. A receiver has a version of its own (`FirmwarePart::Receiver`). A device
whose answer is not understood tells none.
The app reads it once after the device was found or connected, while its page is shown, after
the changes that the user asked for. An error is only logged, and the next opening of the page
tries again, also when a wireless device told its own version but none of a receiver. So do not
repeat a request for long: other devices wait meanwhile.

If a change of the first kind can overwrite something that the user cannot easily
set again, return it from `Device::backup` (and `true` from `Device::has_backup`): the
app saves it to a file before the first change. Write into the protocol notes what is
not in it. To let the user put it back, return `true` from `Device::can_restore` and
implement `Device::decode_backup`; for a device with tables of keys also
`Device::compare_keys` and `Device::restore_keys`. A curve of the user's own goes into
`BackupContents::curves`, in the form of `Device::custom_curve`. The card and the worker need nothing
more. Never write a block as it was read: what the user stored since then, such as macros,
must stay, and a factory reset must never come back.

A keyboard gets the drawing on its page from a `KeyboardLayout` in `layout.rs`,
returned by `Device::keyboard_layout`:

- Take the common keys from `FullSizeKeys` in `mygearpanel-core` and add what is
  different: the row of the space bar, extra keys and lights. A roller or another
  part without a light goes into `scenery`, a small screen into `screen`.
- Take the places as plain facts from photos or the manual of the maker, never
  from the table of another project. Write their sources and what was not
  compared with the real keyboard into the protocol notes.
- Test that no parts overlap and that the driver can light every part
  (`crates/mygearpanel-steelseries/src/layout.rs`).
- A key of the drawing goes down while the user holds it on the keyboard. The app
  finds it by the number of the part, which is that of the USB HID usage table, or by
  its `PartName` (`crates/mygearpanel-app/src/scan_codes.rs`). Add the layout to
  `LAYOUTS` in the tests there; a keyboard with other numbers needs an addition to the
  table. What Windows does not hear of, such as Fn, stays up.
- That is all for a keyboard with one color: its lighting card and drawing show
  what `Capabilities::lighting` says. Without a layout the page has no drawing.
- A keyboard that computes and stores its effects itself returns them as
  `LightingCapabilities::stored` (a `StoredEffects`: the effects in the order of the page,
  what each lets the user choose, and the step of the brightness), and lists
  `SettingKind::StoredLight` in `Device::supported_settings`. The rest of
  `LightingCapabilities` then says no (`static_color`, `onboard`, `BrightnessControl::None`),
  unless a program can also set such a light. It also needs `Device::keeps_settings`.
  - One that also stores a color for every key says so with `StoredEffects::key_colors` and
    implements `Device::key_colors` and `Device::change_key_colors`. Nothing is written
    if the asked keys hold their colors already, and what was written is read back. A key
    whose record holds no color is read as dark. Black is still written to it when asked, but
    the page takes it for dark already and does not ask for that alone.
  - `Device::read` returns the whole `StoredLight`. What the keyboard does not tell is
    `StoredColor::Unknown` or no effect, never a guess: the app fills it with what it set last. A
    color that the keyboard does tell replaces the remembered one.
  - `Device::apply` gets the whole light too. Check it with `StoredEffects::check`, send it
    once, read it back, and send nothing if the keyboard has it already. One color whose
    value cannot be read is always sent.
  - The page is there already (`stored_light_page.rs`). An effect that no keyboard had yet is a
    new `StoredEffect` with a picture in `effects/stored.rs`, drawn after the real keyboard, and a
    name and an explanation in `mygearpanel-i18n`.
  - Test the whole way from the page to the bytes, and that connecting writes nothing, like
    `crates/mygearpanel-app/tests/onionite_light/main.rs`.
- A keyboard that stores pairs of keys which cancel each other says how many in
  `Capabilities::key_pairs` and implements `Device::key_pairs`, `Device::set_key_pair` and
  `Device::separate_keys`. A key that does something else already is `KeyPairs::taken`, never
  overwritten. The keys are read again right before every write; if they are not what they were,
  they are not written and the outcome is `TableOutcome::ChangedMeanwhile`, not an error.
  When the user switches all pairs on or off on the keyboard, report `DeviceEvent::PairsSwitched`.
  The app remembers it and shows it on the tab "Snap Tap"; without that report it says "Not known
  yet" there.
- A keyboard that stores what its keys do says what can be chosen in `Capabilities::stored_keys` and
  implements `Device::stored_keys` and `Device::change_key`. A change touches one key and only if it
  still does what the page showed (`KeyChange::seen`). What the driver does not know is
  `StoredWork::Other` with its bytes, never a guess, and a factory reset is never written.
- A keyboard that also stores macros says so in `StoredKeysSpec::macros` (`MacroSpec`: how much room
  there is, the ways to play, the longest pause, how long the pause between two plays is, whether
  one that plays stops when the keyboard is read) and offers `KeyWorkKind::Macro`. It implements the
  calls of `Device` about macros; the order in which they are made, the file with our copy and what
  happens when a change breaks off are in the app already (`devices/key_macros.rs`, `macro_plan.rs`),
  and so is the page. What is different about your keyboard goes into its `MacroSpec`,
  never into a comparison with its name.
- A keyboard with a debounce level lists `SettingKind::Debounce` and says how many levels it has
  in `Capabilities::debounce_levels`. A level that is not known is read as `None`.
- Effects that MyGearPanel computes, other work for keys and profiles show only
  with a `Device::computer_control`; so do colors for single keys, unless the keyboard stores
  them itself (`StoredEffects::key_colors`). `ComputerControl::control_capabilities` says
  what the keyboard has besides lights, and the pages follow: the effects that follow
  the keys and the indicator of Caps Lock (`typing`), the tab "Keys" with the macros
  (`keys`), the shortcut lock (`shortcut_lock`). A keyboard with lights alone
  implements only `start`, `stop`, `show`, `keep_alive_every` and
  `control_capabilities`. Test the driver with everything that it reports: a
  forgotten method compiles, because it has a default.
- A sample state (`sample.rs`) and page states (`tests/pages/states.rs`) show the
  page without the keyboard.

A second vendor needs more than its rows:

- its own DEVICES.md drift test, like
  `crates/mygearpanel-logitech/tests/devices_doc.rs`, with its own markers in
  DEVICES.md;
- the process names of its vendor app, exported as `VENDOR_APP_PROCESSES`
  from the driver crate and registered as a `VendorApp` variant in
  `crates/mygearpanel-app/src/devices.rs`, so the app can warn while that app
  runs. The worker does not poll for vendor apps: it checks all of them in one
  process snapshot (`mygearpanel_win::ProcessWatch::find_groups`) at start, on
  rescans, on connects and when the window is shown, and holds each found
  process open until it exits. A matching process that cannot be opened with
  `SYNCHRONIZE` (another user, a higher integrity level) counts as not
  running;
- its vendor ID, added to `SUPPORTED_VENDOR_IDS` in `mygearpanel-devices`
  (`SystemEnvironment` passes the slice to `mygearpanel_win::DeviceArrivals::start`,
  which watches arrivals across all listed vendors). Without it a device
  plugged in while the app runs is not found.

## 8. Implement or extend the driver

In `driver.rs`: the `Device` impl, generic over `T: Transport`. It validates
model limits, calls `encode_*`, writes, reads, calls `decode_*`. No byte
layouts here.

Decide for every setting who keeps it:

- The app (default): it saves the value and sends it on every connect.
- The device: `Device::keeps_setting` returns `true` for it (`keeps_settings` for
  all of them). The app reads it on every connect, sends it only when the user
  changes it and saves nothing. Choose this for a value that stays in the device
  whatever controls it.
- The app, for a value that the device cannot tell: `read` returns `Ok(None)`. The
  app shows and sends only what the user chose.

When one setter carries several settings, the driver reads the ones it
does not change first and sends them back unchanged. Example: Logitech's
setDpi also carries the lift-off distance, so setting the DPI reads the
current lift-off distance first.

The driver forwards its transport's `wait_handles` (`Device::wait_handles`):
the app's device worker sleeps on them, so a driver that does not forward
them never wakes the worker for its reports (disconnects, battery).

For headset equalizers, the driver declares each equalizer's frequencies,
gain limit, and supported presets (in display order) in
`Capabilities::equalizers` (`EqualizerSpec::presets`). Only those presets
are offered on the page and accepted by `apply`.

## 9. Test the driver with a scripted transport

In `crates/mygearpanel-<vendor>/tests/driver.rs`: queue the captured answers,
call the driver, compare what it wrote with the captured requests. Cover the
success path, a device error answer and an unsupported setting (nothing may
be written).

If the driver waits for answers, the transport must be able to **time out**:
a sleeping device never answers, and so does a request the device ignores.
`MockTransport` from `mygearpanel-core` cannot model that, so write a small
scripted transport in the test file that returns `Error::Timeout` when its
queue is empty (and, when other software shares the channel, one that
keeps answering with reports meant for someone else). The Logitech driver tests are the example:
`ScriptedTransport` and `ChattyTransport` in
`crates/mygearpanel-logitech/tests/driver.rs`. Use `MockTransport` only when
every request has exactly one answer.

## 10. Wire it into the frontends

Write `discovery.rs` in the driver crate: `find_<devices>(product_id, open)`
probes one HID interface and returns the devices behind it (see
CONTRIBUTING.md, "Driver crate structure"). Then register it in
`mygearpanel-devices` (`connected_devices`, used by the app and the CLI): pick
the vendor's HID interfaces and open a transport from `mygearpanel-win` for
them. Check the result with `mygearpanel-cli list` and `mygearpanel-cli get`
([CLI.md](CLI.md)).

## 11. Build its pages from what exists

Every device, of any kind, is built like the ones before it. Somebody who knows
the page of one mouse, headset or keyboard finds their way on the page of the next.

- **Start from the finished pages, not from an empty one.** Look at them first:
  `cargo run -p mygearpanel-app -- --sample-devices keyboard --screenshot page.png`,
  other samples in `sample.rs`, all widgets with `--gallery`.
- **The same thing looks and works the same everywhere**: the same card, the same
  order, the same words. If an existing part nearly fits, extend it for all
  devices. Do not make a second one beside it.
- **What devices share goes into shared code**: types and rules about devices into
  `mygearpanel-core`, widgets into `mygearpanel-ui`, cards and texts into the shared
  pages of `mygearpanel-app` and into `mygearpanel-i18n`. A driver crate has only the
  protocol and the facts about its models.
- **What only one device has, only that device shows.** The driver says that the
  device has it (`Device::capabilities`, `Device::supported_settings` or an optional
  trait such as `ComputerControl`); a page never asks for a vendor or a model.
  Build it so that the next device with it needs no new page code.
  This holds for every kind of device: the driver says what the device can do
  (`Device::supported_settings`) and within which limits (`Capabilities`), and the
  pages follow. For headset equalizers, the page shows exactly the preset list
  that the driver reports in `EqualizerSpec::presets` (in that order, plus
  "Custom" when active); never hardcode a preset list in the page. Code in the
  app is needed only for a function that no device had before.

Which tabs a page has, and which one shows a setting, is decided in `device_tabs.rs`
alone. A new setting gets its tab in `tab_of`; no page asks for the kind of a device
to show a tab.

| The device has | Use |
|----------------|-----|
| settings of any kind | a tab that hands its cards over as `TabContent` (`device_page.rs` puts them below the head and the tabs, and says above them why nothing can be changed); `named_row`, `slider_row`, `percent_row`, `stepped_percent_row`, `steps_row` for a number in steps (a time, for example), `with_help`, and `level_row` for a level that can only be seen, in `setting_rows.rs` |
| a battery | the Battery tab, `battery_page.rs` |
| a polling rate, a sleep time | nothing to build: `device_tab.rs` shows them on the tab "Device" once the driver supports the setting |
| pairs of keys of which only one works while both are held | the tab "Snap Tap" in `snap_tap_page.rs`; set `Capabilities::key_pairs` and a layout, and implement `Device::key_pairs` and the changes of it. Its header shows whether the pairs are switched on, from `DeviceEvent::PairsSwitched`. The scene is a `PairScene`: it needs the names of two keys, their `ScanCode`s and a `PairExample` |
| a debounce level | nothing to build: `device_tab.rs`; set `Capabilities::debounce_levels` |
| another setting that belongs to no part of the device | a card in `device_tab.rs`, one place for all kinds of devices |
| DPI | the DPI card in `mouse_page.rs` |
| one of a few values of a mouse, such as its surface mode | a card with `setting_choices` in `mouse_page.rs`: on the tab "Sensor" for how it tracks, "Buttons" for its buttons and wheel |
| sound, a microphone, an equalizer | the tabs in `headset_page.rs` |
| a drawing of its keys | `KeyboardLayout` and `FullSizeKeys` in `mygearpanel-core`, shown by `keyboard_map` |
| light, colors, effects | `lighting_tab` in `keyboard_page.rs`; effects as tiles, each with its explanation, in the `EffectsBox` of `effects_box.rs`: say what drives each effect (`EffectGroup`), the filter offers only the groups there are |
| a color to choose | `ColorCard` in `color_card.rs`, with a `ColorPlace` for what has the color; say with `HeldKey` if the device may be asked again while a key is held |
| colors of single keys | `PickingCard`, `views_head`, `picked_head_end` and `common_color` in `part_colors.rs`; they do not know who keeps the colors. `KeysCard` in `blend_card.rs` is the card below the drawing: one color or a blend over the picked keys. A keyboard that stores them needs only `StoredEffects::key_colors`, `Device::key_colors` and `Device::change_key_colors` for the view "Colors" of `stored_light_tab` |
| light effects that the device computes and stores itself | `stored_light_tab` in `stored_light_page.rs`; list them in `StoredEffects` |
| something in view that the device does not do now | `Banner::note` that says what it does, with `Banner::button` to turn it on |
| other work for keys, macros | `keys_tab` in `keys_page.rs`, which draws a `KeysView` and does not know who keeps the work of the keys; `controlled_keys.rs` makes it for a keyboard that MyGearPanel controls, from `KeyAction` and `Macro` |
| a macro to show and to replay on the page | `KeyRow::Macro` in `keys_page.rs`, filled with a `MacroLine` (`macro_line.rs`): give it every press with its time, and the name and the place on the drawing of each key. The time line, the "Play" button and the keys that sink come from it. For the corrections give it the press of `KeyEditor::press` with its times (`Macro::press_times`) and the `Pauses`; the page answers with `KeysMsg::ChangePress` and `KeysMsg::SetPauses`. List the ways to play that the keyboard has (`PlayMode`); the page answers with `KeysMsg::SetMode` |
| macros that the keyboard stores itself | nothing to build: `macro_rows.rs` makes the rows from `StoredKeysSpec::macros` and the worker's `MacrosView`, among them `KeyRow::Stored` (the room and "Save in the keyboard") and `KeyRow::Problem` (what is wrong and the buttons that settle it), and `macro_drafts.rs` does what the user wants. Try every state with `--sample-devices keyboard-stored-macro-...` |
| keys whose work the keyboard stores itself, also with Fn | the same `keys_tab`; `programmed_keys.rs` makes its `KeysView` for every such keyboard. Set `Capabilities::stored_keys` (`StoredKeysSpec`: the kinds of work, the functions, whether there is a layer with Fn, the fixed keys) and a layout whose parts have the numbers of their USB HID usages, and implement `Device::stored_keys` and `Device::change_key`. A new `KeyboardFunction` needs its name and sign in `work_names.rs` and its place in `shortcut_list.rs` |
| a firmware version that can be read | nothing to build: implement `Device::tells_firmware` and `Device::firmware`, and `device_tab.rs` shows it on the last card of the tab "Device". Only read the version, never a unit ID or a serial number |
| a backup to put back | nothing to build: `restore_card.rs` shows it on the tab "Device" once `Device::can_restore` is true. A new kind of setting needs its sign and its name in `name_of` |
| profiles | nothing to build for a keyboard that MyGearPanel controls: `ControlProfiles` keeps them, and `profile_menu.rs` puts them in the head of the page, from their names alone |
| a small screen | `oled_tab` in `keyboard_page.rs` |

Some of these serve only one device so far. When yours is the second one and
something in the way is tied to the first, move it to the shared place in its own
`refactor:` commit first, then add your device.

## 12. Check and commit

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
- [ ] Driver tests with a scripted transport for success, device error, timeout and unsupported setting
- [ ] Code follows "Code style (one voice)" in CONTRIBUTING.md
- [ ] Tested on the real device; nothing firmware-related is sent
- [ ] `discovery.rs` written and registered in `mygearpanel-devices`
- [ ] Pages built from the shared elements (step 11); what is new is reusable too
- [ ] [DEVICES.md](DEVICES.md) regenerated
- [ ] Name added to the table in the main [README.md](../README.md#supported-devices)
- [ ] `scripts/check.ps1` passes every step
