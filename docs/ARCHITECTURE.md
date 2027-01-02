# Architecture

> For: contributors and agents who need the big picture. Contains: the layers, how they depend on each other, and updates.

MyGearPanel is split into layers. Each layer only depends on the layers below it.

```text
+-----------------------------------------------+
|  frontends      mygearpanel-app  (desktop app)   |  user input, output
|                 mygearpanel-cli                  |
+-----------------------------------------------+
|  discovery      mygearpanel-devices              |  which devices are
|                                               |  connected
+-----------------------------------------------+
|  UI             mygearpanel-win  (Windows only)  |  window, Direct2D,
|                 mygearpanel-ui   (any OS)        |  widgets, layout,
|                 mygearpanel-i18n (any OS)        |  texts (en, pl)
+-----------------------------------------------+
|  drivers        mygearpanel-logitech, ...        |  vendor protocols
|                 (one crate per protocol)      |  bytes <-> Settings
+-----------------------------------------------+
|  transports     mygearpanel-win (Windows HID)    |  the ONLY code that
|                 MockTransport (tests)         |  talks to devices
+-----------------------------------------------+
|  core           mygearpanel-core                 |  types and traits,
|                 Setting, Device, Transport    |  no I/O
+-----------------------------------------------+
```

The UI crates sit beside the device stack rather than on top of it: they
know nothing about devices, and the drivers know nothing about windows. Only
`mygearpanel-app` uses both.

## Layers

- **core** (`mygearpanel-core`): the vocabulary. `Setting` and validated value
  types (`Dpi`, `PollingRate`), the `Device` trait every driver implements,
  the `Transport` trait every connection implements, and the shared `Error`.
  No OS calls, no vendor knowledge.
- **discovery** (`mygearpanel-devices`): `connected_devices`, the one list of
  devices every frontend shows. The only crate whose code knows every driver: it
  lists the HID interfaces (through `mygearpanel-win`), opens a transport to
  each one a driver claims and asks that driver which devices answer
  behind it (Logitech: `mygearpanel_logitech::find_mice`). A headset is
  listed without asking it, also when it is switched off. A mouse that is
  asleep is left out (only `connected_devices_noting`, for the app's worker,
  returns it, as a waiting device); a mouse on cable and receiver is listed
  once, on the cable. On other systems the list is empty.
- **transports**: implementations of `Transport`. `mygearpanel-win` holds the
  Windows HID transports and is the only place that opens devices:
  `HidTransport` for one HID collection, `HidInterfaceTransport` for all
  collections of one interface, `BluetoothBattery` for the battery level that a
  device on Bluetooth LE notifies. A separate `mygearpanel-hid` crate comes only if
  a second platform needs it. `MockTransport` (in core, behind the `testing`
  feature) records writes and replays answers for tests.
- **drivers**: one crate per vendor protocol (e.g. Logitech HID++ 2.0,
  Corsair Bragi). A driver turns a `Setting` into reports and sends them
  through a `Transport` it is given. Drivers are generic over `Transport`, so
  they are fully testable without hardware. Every driver crate has the same
  layout (`protocol.rs`, `models.rs`, `driver.rs`, see CONTRIBUTING.md);
  [ADDING_A_DEVICE.md](ADDING_A_DEVICE.md) is the recipe for a new device.
- **UI**: the app's own lightweight native UI, no toolkit and no web engine.
  - `mygearpanel-ui`: platform independent, safe Rust, tested on any OS. Design
    tokens (`theme`), geometry in DIPs, the drawing API (`Canvas`, with
    single-line text that ends with an ellipsis, `text_trimmed`, and
    clipping), the element tree with layout, scrolling regions and hit
    testing (`element`), the Elm-style loop
    with hover, press, drag, keyboard focus and scrolling (`program`; a popup that opens
    for a resting mouse takes one timer of the window, which fires once), and the
    reusable widgets (`widget`; the list: [Elements](BUILDING_A_PAGE.md#elements)). An element that follows the
    mouse (`Element::follow_pointer`, the readout of `LevelChart`) is painted anew
    with every move over it, and not otherwise. What only has parts to click
    (`Draw::clicked_part`) gets the one under the mouse as `State::part`, and is
    painted again only when that is another one. `Element::on_zoom` takes Ctrl and
    the wheel over an element; where nothing can be zoomed they scroll the page.
    What moves (`Draw::advance`, e.g. `PartMap::moving`) is told the time by
    `Program::advance` and answers when its next picture is due; without an
    answer no timer runs. The window keeps to that answer: lights ask for at most 20
    pictures a second, and only what ends by itself after a moment for about 60
    (`SMOOTH_PICTURE`). Its time runs from the event through the paint, so an uneven
    picture makes no uneven speed. How long a clicked part of a drawing stays down is timed by
    `Program` itself, and so is a replay that the page asks for (`Element::replay`);
    a key that the user presses and a drawing in view has ends it. Where no timer would
    run on, what glides is put in its place (`Draw::stop_moving`). A glide goes on when the
    page is built again: the element with the same key gets it (`Draw::movement`,
    `Draw::go_on`).
    A part of the page can have two densities (`Element::tightens`): every layout
    measures it roomy, with all that its regions hold, and passes down whether that is
    too high for its place (`Element::when_tight` for stacks, `Draw::show_tight` for
    leaves). It is one tree with the same numbers, keys and regions in both, so the focus,
    an open popup and the scroll offsets outlive the change. `Program` scrolls to the
    element with `Element::kept_in_view` at the first layout in a window with a size, when
    that is another element than before and when its region gets lower, and on no other
    rebuild; a picture without a `Program` (`render_to_png`) does not scroll to it.
    How far a region is scrolled belongs to its number in the tree and to its name
    (`Element::scroll_name`): with another name it starts at its top. The name alone is
    no cause to scroll to the element kept in view. The page of the app names its open tab
    and device (`shown_on_page`). The name is no key, so the focus outlives it. Only where
    another name puts its element out of view it is dropped: Enter must not act on something
    that the user has not seen on this page. A resize that does so leaves the focus.
    The page of a device is a workbench (`Element::workbench`): one stack
    with the head, the drawing, the tabs and the options, always in this order. The pure
    function `arrange` holds every rule about where they stand, beside or above each other,
    from the room, the proportion of the drawing and whether there are tabs; the stack only
    uses its rectangles. So the numbers, the focus, an open popup and the offset outlive a
    resize. A drawing or tabs that are missing are empty children. Only the options scroll;
    the element around a region tells it where else the wheel scrolls it (the head, the
    drawing, the tabs). The pure function `desk` beside it does the same for several drawings
    at once (`Element::desk`).
    `Draw::show_pointed` tells an element whether the user points at its control, so the
    preview on a tile (`Tile::moving`) needs a timer only then.
    A popup is no child of its element, so walks through `Element::children` do not see it. One
    that takes input (`Element::popup_takes_input`, the widget `Menu`) is found by
    `hit_test`, `find`, `find_identity` (its keys count inside that of its element) and
    `clickable_ids`, but belongs to no region and no control around its element, and is no
    stop for Tab. `Program` gives it the keys before anything else. After every
    rebuild a focus that was in it and lost its item goes to the marked one, or to the first that
    is on; if the menu is closed, to its element. A press on an item holds only while the
    item with the same key is there, on and in the same place. So the key says what an item
    or an answer does, and to what. The key of an item is its label (no two in one menu are
    the same), and an answer often has the label of the item that asked ("Delete"). With
    equal keys in one scope they would be one control: the focus would stay on it, and a
    double click would count for both. `Menu::question` therefore gives the question a scope
    of its own, with its subject in the key, and puts the focus on the harmless answer. Ask
    only with it, never with a popup built by hand. A held Escape counts once
    (`Program::ignores_repeat`), so it closes the menu and not the page too.
    A press of the mouse button that is the second one of a double click does nothing
    when another element is under the mouse than for the first one, because the page
    changed (`Program::set_double_click`, with the time and distance of Windows). So
    every control needs a key of its own (`Element::key`), also one that takes the place
    of another with the same label. No timer runs for it: the window says how late it is
    at every press (`Program::catch_up`).
    `Program` also keeps the keys that the user holds on the keyboard (`held_key`: a
    `ScanCode` each, so the place of a key and not its letter) and shows them on every
    `PartMap` in view whose parts know their key (`MapPart::pressed_by`) and on a
    `PairScene`. They never reach the model, a message of the app, a log or `Debug`. A page can
    only ask to be told, without the keys, that two keys which it names arrived together for a
    while (`Element::on_held_together`). That is judged when one is let go, from the times of
    the messages, without a timer, and only for keys that went down since the page asks. A held
    key needs no timer, so it is shown without animations in Windows too; then a short tap is
    not made longer.
    A page can take every key for a while (`Element::on_raw_key`, `raw_key.rs`), to record
    them. Then no key does anything else, and the app gets a message for each with its place
    and its time.
  - `mygearpanel-win`: the Windows backend and the only crate with `unsafe`.
    It creates a per-monitor-DPI-aware Win32 window with a dark title bar
    (Mica on Windows 11), makes the content of a large window larger (`growth.rs` in
    `mygearpanel-ui`: `content_dpi` is the scale of layout, mouse and paint, `dpi` that of
    the frame, the icons and the smallest size; a press ends when `content_dpi` changes),
    implements `Canvas` with Direct2D and DirectWrite
    (recreating the render target when the graphics device is lost or, a few times,
    after another error, and holding nothing of the graphics while the window is
    hidden or minimized), turns mouse and keyboard messages into `InputEvent`s,
    reads from the key messages of its own window alone which keys go down and come up
    (`held_keys.rs`; no hook, no raw input; a key whose release Windows does not tell
    comes up with the next key, movement of the mouse or loss of the focus),
    hands these keys to a page that takes every key and keeps them from everything else but
    Alt+F4, with one timer that ends it,
    renders a tree to a PNG file through WIC for `--screenshot`, and tells the Windows display
    language (`user_language`). It also keeps one copy of the app running per
    Windows session (`SingleInstance`, a named mutex): a second copy brings
    the window of the first to the front (`show_running_window`) and exits;
    started with `--hidden` it only exits. When the first runs as administrator,
    Windows lets nothing through to its window, and the second says so in a message
    box (`show_error`), as the app also does when it cannot run. On other systems the crate is
    empty. Its tests have the driver crates and `mygearpanel-i18n` as dev-dependencies, to
    measure that every text of the bar with the devices, the short names of all models among
    them, fits in it.
  - `mygearpanel-i18n`: every user-visible text, English and Polish. One
    `Strings` struct with a field per text and one `const` per language, so
    a missing translation is a compile error; no files are loaded at run
    time and there are no dependencies. Plural forms come from
    `Language::plural`. The app picks the language from `--lang`, then
    the Windows display language, then English, and keeps it in its
    `Model`, so switching it in the "Language" group of the Settings page
    redraws every text at once.
- **frontends**: they find devices, ask the user what to change, call
  `Device::apply`, and show results or errors. No protocol logic.
  - `mygearpanel-app`: the desktop app users install. Its model, messages,
    `update` and `view` (`app.rs`) live in the crate's library part and are unit
    tested; `main.rs` hands them to `mygearpanel_win::run_app`. A narrow bar
    has a picture, a short name and the state of each connected device (the selected one is
    filled; a hint has the whole texts) with Settings pinned at the bottom. A page
    has a head that stays in view (`PageHead`). On Settings and the page without a device
    it is in `Element::under_head`, which lays out the head and the scrolling page below it
    from one width, so both keep the same sides, and gives the wheel over the head to the
    page. The page of a device is a workbench. Its head has
    the name, muted beside it the level of the battery or else the connection, badges for a
    low battery and a muted microphone, the step back after the last change of a simple
    setting (`setting_undo.rs`) and the profiles of a keyboard (`profile_menu.rs`). With it
    stand the drawing of the device (not of a keyboard whose layout is not known), the
    per-device tabs (shown from two tabs on; `device_tabs.rs` alone decides which there are,
    from what the device declares) and one panel with the options, which alone scrolls.
    `device_page.rs` alone builds it, for every kind of device: the head, the drawing, the
    tabs, the messages, one notice and the groups of options. A tab hands over a
    `TabContent`: its groups, its drawing if its options are about one, what it plays once and what it
    alone has to say. Beside every other tab of a keyboard stand its still lights,
    beside all of a mouse or a headset its one drawing (`drawings.rs`,
    `device_page::still_drawing`); `device_page::notice` says why the settings cannot be changed;
    its message then stands in place of the tab's own. A wireless keyboard or mouse or a headset
    that does not answer says it in the head (`device_page::silence`).
    `home_page.rs` is the page with all devices (`Page::Home`). It opens when the first search
    ends with several devices and no page was chosen, and when the device whose page is open
    leaves several others; no other arrival changes the page. While it is open the worker is told
    `Shown::Window`, so nothing is asked more often for it.
    `device_tab.rs` (the tab "Device", the same for every device), `mouse_page.rs`, `keyboard_page.rs`,
    `stored_light_page.rs` (light that a keyboard computes itself),
    `effects_box.rs` (the effects of both, at first in at most three rows, with a filter and a search),
    `keys_page.rs` (what the keys do),
    `snap_tap_page.rs` (pairs of keys of which not both work), `headset_page.rs` and
    `battery_page.rs` build the groups from the parts in `setting_rows.rs`.
    `--gallery` (`gallery.rs`) shows every widget with sample values, `--settings` starts on the
    settings page (language, background, updates, about), `--desk` on the page with all devices,
    `--screenshot <path>` renders the page to a PNG file instead of opening a
    window (with `--sample-devices [state]`, the main page with
    sample devices instead of the connected ones (`sample.rs`; states: `SampleState::name`);
    `--tab <number>` picks the tab, `--size 880x520` and
    `--scale 125` give the page another size and scale; a large size makes the content
    larger, as in a window).
    `--sample-devices` without `--screenshot` runs the app with simulated
    devices, to test it without hardware: the real `Worker` over a
    `SimulatedEnvironment` (`simulated.rs`), which opens no device. Lines on
    standard input change them (`add`, `add keyboard`, `add headset`, `1 15`,
    `1 80 charging`, `1 off`, `1 on`). This mode keeps its files in
    `%TEMP%\MyGearPanel-sample`, never changes the start with Windows and has a
    lock of its own: it runs next to MyGearPanel, and does not start (exit code
    1) while another copy with simulated devices runs.
  - The shell (Windows): after every update `mygearpanel-app` describes it as a
    `ShellState` (`mygearpanel-ui/src/shell.rs`: the widgets, the tray menu and
    lines, `fit_widgets`, `tray_needed`, `tray_tooltip`) and `mygearpanel-win`
    turns it into windows. `taskbar.rs` makes one child window of
    `Shell_TrayWnd` per widget, so it slides and hides with the taskbar. It
    must be a layered window (`layered.rs`), or Windows 11 does not show it;
    that needs the `supportedOS` entry in `mygearpanel-app.manifest`. The
    widgets are placed left of the notification area and of other programs'
    items there (the widgets keep off the left 65 % of the taskbar width,
    reserved for the task buttons), with a native hover tooltip (`tooltip.rs`),
    and re-created on `TaskbarCreated`. While there are widgets,
    `taskbar_watch.rs` listens for two Windows events: the taskbar's thread
    reports a change, or another app comes to the front. The widgets are then
    placed again, at once and once more a second later, when the taskbar has
    settled; they stay where they are while nothing covers them. A new item of
    another program is noticed at the next such event. A click opens the
    device's page, or hides the window when it is in front with that page open.
    `tray.rs` owns the fallback icon (hidden while every widget fits), its
    Open/Exit menu and the notifications (a click on one acts as a click on the
    icon). When the shell does not take the icon or a change of it (Explorer
    is busy after sign-in), it tries again after 1, 5, 15 and 60 seconds,
    then stops until there is a new taskbar or something new to show; a
    notification waits for these tries and is dropped after the last;
    `paint.rs` paints the main window; `window.rs` (`Shell`) hides the
    window instead of closing it, and removes the tray icon before the window is
    destroyed on exit; at the end of the Windows session the app does its exit work
    before the window answers (`on_session_end`). `mygearpanel-app` keeps `preferences.rs`
    (`%APPDATA%\MyGearPanel\app.ini`: `close_to_tray`, `start_with_windows`,
    `taskbar.<vid:pid>`, `low_battery.<vid:pid>`, `charged.<vid:pid>`, `oled.<vid:pid>.*`,
    `control.<vid:pid>.*` and `last_colors`, written by a small thread of its own)
    and `data_file.rs` (`app.ini` and `settings.ini` never stop the app from
    starting: readable lines are used, and a damaged or unreadable file is
    copied to `.bad` before it is written over; a known setting of
    a device with a value of a newer version stays in `settings.ini` until the
    user changes it)
    and `low_battery.rs` (one notification per drop, also with the widget off) and
    `charged.rs` (one per charge that was seen, at the level chosen for the device).
    `battery_history.rs` keeps `battery.dat` beside them: one line per change of a
    battery (time, device, percent, power, seconds in use since the line before,
    polling rate, brightness of its light if it has one), only appended while the app
    runs and shortened at the start. From these lines it works out how fast a battery
    drains with the settings it has now, in use and by the calendar, how fast it
    charges, and how long each charge lasted. `battery_page.rs` words that,
    `battery_chart.rs` draws it with the level that is expected, and
    `battery_view.rs` keeps which time the user moved or zoomed the chart to. Until enough was
    measured the page says how much is missing; no number comes from a test or the maker.
    A device that has a backup to make (`Device::backup`) gets one file more in
    the folder `backups` beside them, `keyboard-<vid>-<pid>.bak` or `headset-...`: what
    it had stored before the app changed it for the first time (`devices/backup.rs`). It is
    written whole or not at all, and without it the change is refused. The first line
    names the format and the device, the last one is `end`, and each line between is a block and its contents in
    hexadecimal digits, with no serial number or address (`backup.rs` in `mygearpanel-core`).
    Only a file with the right first and last line counts. Another one is left alone, and
    the backup goes under the next free name (`-2`, `-3`, ... before `.bak`). There is one
    backup per model, so a second device of the same model on the same computer gets
    none of its own. At the exit there is no time for a backup: a change that still needs
    one is left out, and so is one of a whole table (key colors, pairs of keys) that would
    not be done when the app ends (`EXIT_WAIT`, `Command::ExitBy`).
    A driver that can put its backup back says so (`Device::can_restore`), takes the file
    apart (`Device::decode_backup`) and decides what of a table goes back
    (`Device::compare_keys`, `Device::restore_keys`). The worker (`devices/restore.rs`) does
    the rest for every such device: one part per turn, first only to compare, then to write
    what differs, through the same functions as a change that the user makes. Other changes
    of that device wait meanwhile. A part that fails leaves the later ones for "Try again";
    one that only the device refused does not stop them. A device that must be asked is read
    anew before the comparison and after the last write, and what it did not keep is written once more and then told.
    "Try again" compares it anew first, so that nothing newer is replaced without a word.
    A curve of an equalizer (`BackupContents::curves`) goes back last, and first into
    `settings.ini`, marked as unfinished. When the app exits, no further part
    begins. The file is only read. `restore_group.rs` shows it on the tab "Device", the same
    for all devices.
    The curve that a user made on a headset without room for one goes into `settings.ini`
    right before a preset overwrites it (`Device::custom_curve`, `devices/curve.rs`), and
    goes back only when the user chooses "Custom". While it is written to the headset, the
    file marks it as `unfinished`, so that a part of it never replaces the whole.
    Once the headset reports a preset, the file marks the saved curve as not `in_use`: what
    the headset has then is that preset, also with moved bands, and it is not read and never
    replaces the saved one. "Custom", or a curve of a backup, makes it used again once the
    headset took all of it. Until then such a changed preset is in `DeviceView::changed_presets`, and
    `Command::SaveCurve` reads it and saves it as the user's own, without a write to the headset.
    The macros that the app stored in a keyboard are also in the folder `macros` beside them,
    one file per keyboard, `keyboard-<vid>-<pid>.dat` (`keyboard_macros.rs`): a keyboard does
    not tell whose macros it holds, so only those of this file count as ours. The file is
    written before the keyboard gets the first packet of a change, and says how to finish one
    that broke off (`macro_plan.rs`). It holds what the user typed, so a damaged one is removed
    without a `.bad` copy, and it goes with the last macro. Two keyboards of one model share
    the file; only a change writes it, so looking at the other one forgets nothing. If another
    program holds the file, the macros count as unreadable and not as foreign, and it is read
    again when the page is opened or something is changed.
    What lies where: see "Files of the app".
  - `mygearpanel-cli`: the command line tool, for scripting and debugging.

## Files of the app

All of them are in `%APPDATA%\MyGearPanel`. Where a new one belongs, and what it is called:
[CONTRIBUTING.md](../CONTRIBUTING.md#files-of-the-app). Simulated devices have a folder of their
own instead.

| File | What is in it | Written by |
| --- | --- | --- |
| `app.ini` | the choices for the app itself | `preferences.rs` |
| `settings.ini` | the settings of the devices | `settings_store.rs` |
| `battery.dat` | the history of the batteries | `battery_history.rs` |
| `backups\keyboard-<vid>-<pid>.bak`, `backups\headset-<vid>-<pid>.bak` | what a device had stored before the first change | `devices/backup.rs` |
| `macros\keyboard-<vid>-<pid>.dat` | the macros that the app stored in a keyboard | `keyboard_macros.rs` |
| `logs\mygearpanel.log`, `logs\mygearpanel.old.log` | the diagnostic log and the one before it | `devices.rs`, `crash_log.rs` |

Beside a file can lie `<name>.bad`, the copy of a damaged one, and for a moment
`<name>.<pid>.<number>.tmp`, a save on its way (`data_file.rs`).

### Profiles in `settings.ini`

The app has one profile of these settings now, and its lines are profile 1. The lines of more
profiles are decided but not coded: no version writes them yet, and every version keeps them
word for word. Do not use these names for anything else.

```text
046d:40a9.dpi = 800                       profile 1, and every profile without a line of its own
046d:40a9.dpi_levels = 400 [800] 1600,1700 3200   the one in use in brackets; X,Y where they differ
046d:40a9.polling_rate.wireless = 1000
046d:40a9.scroll_guard = off
046d:40a9.p2.dpi = 3200                   only profile 2
046d:40a9.p2.polling_rate.wireless = 4000
046d:40a9.profile = 2                     the profile in force; no line = 1
046d:40a9.profiles = 1,2                  the profiles that exist; no line = only 1
```

(The notes on the right are not part of the file.)

`dpi` and `dpi_xy` are what is in force and what is sent on a connect; `dpi_levels` is never
sent. Choosing a level writes all three, and the device gets the level in use as a DPI. If they
disagree, for example because an older version changed `dpi`, `dpi` and `dpi_xy` win: the level
with their value is shown as the one in use, and if there is none, the level in use takes it.

- **Shared or own**: a setting without a `p<N>` line is shared, and the line without a number,
  the base line, holds for all profiles. An own setting has a `p<N>` line in every profile after
  the first, so a change in profile 1 does not reach them.
- **The scope belongs to a group** of the page: its button changes all settings of the group.
- A shared value that is changed in any profile goes into the base line.
- "All profiles" makes the value in view the base line and removes the `p<N>` lines.
- A new profile copies the own values of the open one. One that shares everything has no line
  of its own, therefore the list `profiles`.
- A `p<N>` line that is missing or damaged costs only itself: the base line holds.
- **Settings of the device** (`Device::keeps_setting`, such as the surface mode of a mouse) have no
  line at all, in no profile.
- A keyboard that the app controls has its profiles in `app.ini` (`control.<vid:pid>.*`, also with
  `p<N>` and `profile`: `preferences.rs`). They stay there.

## UI flow (Elm architecture)

The app keeps all state in one `Model`. The screen is a pure function of it,
rebuilt after every change; nothing in the element tree is mutated by hand.

```text
             Win32 message (WM_LBUTTONUP, WM_KEYDOWN, ...)
                              |
                mygearpanel-win  v  pixels -> DIPs
                       InputEvent
                              |
   mygearpanel-ui  Program::handle: hit test -> WidgetId -> Msg
                              |
   mygearpanel-app  update(&mut Model, Msg) -> Effect
                   |                         |
                   |          Effect::CheckForUpdates: worker thread
                   |                         |  ... network ...
                   |          Proxy::send(Msg::UpdateChecked) -> WM_APP
                   v                         |
   mygearpanel-app  view(&Model) -> Element<Msg>  <---- (same loop)
                              |
   mygearpanel-ui  measure + layout (Theme, TextMeasure)
                              |
   mygearpanel-win  WM_PAINT: Element::paint -> Canvas (Direct2D)
```

- Widgets only describe; they take every color and size from the `Theme`
  and draw only through `Canvas`, so a `RecordingCanvas` can check in a test
  exactly what they draw.
- Every `Draw` also says what it is (`Draw::tell`). `Program::describe` makes a
  flat description of the page from that, only when somebody asks, for a program
  that reads it to the user; `Program::act` uses a control of it by its id.
- Such a program (a screen reader) asks the window with `WM_GETOBJECT`, and
  `mygearpanel-win/src/told.rs` answers with UI Automation providers of our own, one for the
  window and one for each node. They hold only numbers. The description that they read
  lies in `told/shown.rs`: made at a question if `Program::revision` or the scale changed,
  and dropped with the last provider or the window. Nothing of it is made before the first
  question. While the state of the window is borrowed, the last description answers and a
  click is refused. Windows can call a provider inside any of its functions, so none runs
  while the description is borrowed: only `shown.rs` can borrow it, and it calls nothing.
- The page also tells such a program by itself about news, the keyboard focus and a changed
  value, once the program asked and while the user works in the window. After a message with
  a new `Program::revision` the window posts itself one `WM_APP_TOLD`; if anybody listens then,
  `told/heard.rs` compares the page with what the user heard already.
- Blocking work never runs on the UI thread. `update` returns an `Effect`;
  the caller starts it on a worker thread, which reports back with a message
  through a `Proxy` (a channel plus a posted window message that wakes the
  UI thread).
- The devices belong to one long-lived thread, the device worker
  (`mygearpanel-app/src/devices.rs`), started when the window is shown. It takes
  `devices::Command`s (`Effect::ApplySetting` becomes `Command::Apply`) and
  reports `Msg::SearchingDevices`, `Msg::DevicesChanged` (only when the list
  changed), `Msg::ApplyFailed`, `Msg::SaveFailed` and `Msg::VendorAppsRunning`.
  It remembers what it reported as failed and sends `Msg::FailureOver` once the same
  thing has worked, so the page removes the message. The page keeps one such failure
  for each device, its last one. Failures are data (`DeviceFailure`, `SaveFailure`)
  that the page words in its language. It sends the saved settings again on every connect (start,
  `DeviceEvent::Connected`, a rescan that finds the device, G HUB closed) and
  lists the HID devices again when told to (a device of a supported vendor
  arrived, a link went down within 5 s of that, a keyboard that reports waking fell
  silent and has not answered since an arrival, a handle was lost or failed,
  a waiting mouse woke up, the window was shown while there is no device, one
  is not connected and will not report when it wakes up, or the last scan failed),
  skipping connected devices before anything is sent to them. Only the cable of a
  Dark Project keyboard that is connected through its receiver is not skipped: it is there
  only while the keyboard uses it, and takes the place of the receiver. A
  failure (a lost handle, a rescan that leaves a slot without a handle or
  notes a failed probe step) plans the next rescan from one budget: at once,
  then after 1, 2 and 4 s (`RETRY_DELAYS`), then none. Every rescan uses a
  step of it, so a failure soon after a rescan starts with the 1 s step; one
  over 60 s after the last rescan starts a new budget (a comparison, never a
  wakeup). An arrival, the exit of G HUB or such a showing of the window
  refills the budget, and so does a device's `Connected` when the last rescan was at least 10 s ago
  (`REFILL_AFTER`): a rescan may itself make the receiver report a link up. A
  `Connected` sooner than that takes the next step; with none left it gets one
  last rescan 10 s after the previous one, once per budget. A rescan that
  succeeds does not refill it (a device that fails again would loop). This is
  not periodic scanning: with nothing failed the worker sleeps. When it finds a
  device and on a reconnect it first calls `Device::take_control` (Logitech: to
  host mode, the mouse wakes in onboard mode), then sends the values. Before that, while no
  setting of the device is saved, it asks for what the device uses on its own
  (`Device::own_settings`) and saves it to disk, so this happens once. A save that fails is
  tried again later and does not stop the control. If the device
  stops answering meanwhile, nothing is saved and it is not taken over; the usual retries or
  the next `Connected` try again. If the user chose the device's own memory
  (`Device::can_release_control`, `devices/memory.rs`), the same place calls
  `Device::release_control` instead. The device then gets no setting on any path
  (`Slot::is_closed`); what its memory holds is read on each connect, shown and never saved.
  While its vendor app runs it is only read, and the exit of that app releases it. A failed
  release is tried again at the next connect. A memory chosen right before the exit gets its
  release as the last step of `finish`, unless the time is up. Only a keyboard never chosen waits for the app of its
  vendor; a mouse is taken over anyway. Requests for the same
  setting are merged, so only the latest value is sent. Between turns the
  worker sleeps until a device's HID read event (`Device::wait_handles`), a
  command (the UI's `wake::CommandSender` sets an event after every send and
  when dropped), the exit of a running vendor app, the arrival of a device of
  any supported vendor (`Environment::arrival_handle`,
  `mygearpanel_win::DeviceArrivals`) or the deadline of the settings file, a
  retry, a lost device (forgotten after 10 minutes, `FORGET_AFTER`), an OLED
  display that is on or a device that must be asked, if only for its battery; with
  none of these it sleeps without a time limit. Vendor apps are looked for in one process snapshot
  (`Environment::watch_vendor_apps`, using each driver crate's
  `VENDOR_APP_PROCESSES`) at start, on every rescan, on
  `DeviceEvent::Connected`, on `DeviceEvent::OtherProgram` (at most every 5
  seconds), before every question or change for a device that must be asked or
  keeps its settings and on `Command::WindowShown` (the UI sends it when
  it shows its window, also when a second copy of the app brought it up);
  while a vendor app runs, the worker holds its process open
  (`mygearpanel_win::ProcessWatch`) and waits on it with the devices. The worker
  always appends a diagnostic log to
  `%APPDATA%\MyGearPanel\logs\mygearpanel.log` (`devices::log_path`: raw
  bytes of the notifications of features MyGearPanel uses, once per connection
  the index of each other feature that sends some, device events, rescans,
  once per run why a device that answered is not supported, every value sent
  or read, each new firmware version; no reports of buttons or keys, though a DPI
  change made with a button may show as a DPI event; no serial numbers), renamed to
  `mygearpanel.old.log` past 1 MiB (`LOG_LIMIT`); simulated devices write none. It
  stays out of `%LOCALAPPDATA%\MyGearPanel`, the
  install folder: any file there makes the installer say that MyGearPanel is
  already installed.
  `crash_log.rs` adds why the app cannot run and the place of a crash, also when
  the worker does not run; quoted text of a crash is left out, as the user may have
  typed it.
  The versions of its firmware (`Device::firmware`) are read once after a device was found or
  connected, only while its page is shown and late in the turn, because a rested mouse can
  take seconds to answer (`devices/firmware.rs`). A failure is only logged. The next opening
  of the page asks again for one that is missing, also of the receiver, and when the settings
  are read again after another program was heard, so are the versions.
  Some devices are the other way round, wholly or for single settings. A setting that
  the device keeps while the app saves the others (`Device::keeps_setting`) is read on
  every connect and after a change, and never sent on its own. One that stores its settings itself
  (`Device::keeps_settings`, the Turtle Beach and SteelSeries headsets and the
  Corsair and Dark Project keyboards)
  is read on connect, when the window is shown or its page opened, after a
  change and when the session is unlocked; nothing of it is saved, except the light
  that a keyboard stores (`Setting::StoredLight`). A keyboard may not tell all of that: not a
  color that was written, nor the effect while it is off. The light it took last is therefore
  saved, with a newer color if the keyboard tells one, fills
  these gaps whenever it is read (`devices/stored_light.rs`), and is never sent on connect.
  After a failed change to another color the saved color is unknown, because the keyboard
  may have taken it.
  Colors of single keys that a keyboard stores (`Device::key_colors`) are never saved here.
  They cost many requests, so they are not read with the settings, but only when the page
  that shows them comes into view, when the keyboard is back meanwhile, and after a failed
  change (`devices/stored_tables.rs`). A change of them (`Command::ChangeKeyColors`,
  `devices/key_colors.rs`) waits in the same queue as the settings: colors of several
  changes are merged, and of the light and the
  key colors the keyboard shows what was asked for last. Pairs of keys (`Device::key_pairs`,
  `devices/key_pairs.rs`) are read at the same times and never saved here either. They are read
  again after every change of one (`Command::ChangeKeyPair`); a waiting change is replaced only
  by a newer one for the same two keys. The page (`snap_tap_page.rs`) shows what was read with the
  changes that wait for an answer (`ShownPairs` in `pair_pick.rs`), and the pair on the page follows
  that. Whether all pairs are switched on is only told when that changes
  (`DeviceEvent::PairsSwitched`), so the last report is remembered in `settings.ini` (`pairs_on`)
  for the keyboard on every connection. It is shown and never sent. When both keys of the shown
  pair arrive together the page says that Snap Tap seems to be off, but remembers nothing of
  that; keys that were down before the pair worked or before the last report do not count. The
  page names the key that switches the pairs if what the keys do with Fn was read already, and
  reads nothing for it. What single keys do (`Device::stored_keys`, `devices/stored_keys.rs`) is one table for each
  layer, without Fn and with it, and only the layer that the page shows is read; after a taken change
  (`Command::ChangeStoredKey`) its layer is read once, also if it is hidden by then. A waiting change
  is replaced only by a newer one of the same key and layer, if no pair with that key waits between
  them; the newer one then has what was seen before the older one. The pairs are stored in the table
  without Fn: a change of one makes the app forget the other, which is read when its page is opened.
  Both pages show what was read with the changes that wait for an answer. These stand in one order
  (`asked_keys.rs`), which drops a replaced change by the same rule as the worker, because that never
  answers it. `keys_page.rs` draws a `KeysView`, which `programmed_keys.rs` makes from the
  `StoredKeysSpec` and these works (`ShownWorks` in `stored_works.rs`), and `controlled_keys.rs` for a
  keyboard that MyGearPanel controls. What can be chosen for a key comes from one builder for both
  (`action_picker.rs`). Both say what a key does with one type,
  `Action` in `mygearpanel-core`: `KeyWork` for stored keys names a macro in the memory of the
  keyboard, `KeyAction` (`key_actions.rs`) plays the one recorded for the key. The macros that stored
  keys play (`Command::ChangeMacros`,
  `devices/key_macros.rs`) are changed in up to eight calls of the driver, one in each turn of the
  worker, so that other devices are served in between; the other changes of the keys of that
  keyboard wait until the last one. A key that plays a macro is always changed this way. No call
  starts once the app exits. After a change of the macros that broke off once something was written,
  no key is changed until the user finishes it or removes all macros. A removal that broke off is
  finished only if no other program has stored macros meanwhile. Finishing never removes what nobody
  asked to remove: if somebody has cleared the keyboard since a change broke off, only the user can
  end it, by removing all. On the page such a macro is a draft for its device, layer and key
  (`macro_drafts.rs`) until the user clicks "Save in the keyboard": a write takes seconds, so there is
  one for all corrections, and a failure loses nothing. The drafts live until the app ends and are
  never written to a file. A draft that is the same as what the key plays is dropped. Before a key
  gets other work, its macro becomes its draft (`put_aside`), because the
  keyboard and our file lose it with that change. Until a change
  is over the page shows the macros as they were before it; then the worker sends `Msg::MacroTaskOver`,
  whether it succeeded or not, and until that the page asks for nothing else. `macro_rows.rs` makes
  what the page says about every state, and takes the ways to play from `MacroSpec::modes`. Reading
  stops a macro that plays, so the macros are read only when the page is opened, when the keyboard is
  back while it is open, and after a change that failed. If that did not work, they are read again on
  the same occasions, but no more on its own after two failures in a row, or when the user asks
  (`Effect::ReadStoredKeysAgain`). Never on a timer. While the keyboard is gone after a change that
  may have been written, the page says that they are read when it is back.
  The Corsair keyboard is also read half a second after another program, such as
  `mygearpanel-cli`, last got an answer from it (`DeviceEvent::OtherProgram`), only
  while its page is shown and at most every 5 seconds. With the settings the worker reads
  the battery (`Device::battery`), but not after a change and not for a device that must be asked.
  One that promises to report when it wakes up (`Device::reports_waking`) answers
  nothing while it sleeps, and every
  request would hold up the other devices for seconds. Without an answer it is
  therefore listed as not connected, a change is not sent a second time, and it is
  asked nothing until it reports `DeviceEvent::Connected`, which reads it again, also
  when it was not known to sleep. Its handle belongs to the receiver and stays. Because
  that report may be lost, it is looked for once and without a retry when the window is
  shown, its page opened or the session unlocked (also after the computer slept), and 5
  seconds after it was found asleep (`LOOK_AGAIN_AFTER`), when it may only have missed its one
  try. One that was asleep when it was found is
  also looked for when it reports waking; if it misses that look, the retries after a failed
  rescan follow, and no more. A rescan for another reason still probes
  it, because it may be on its cable now. When the receiver is gone, the handle is dropped as usual.
  A keyboard that MyGearPanel can control (`Device::computer_control`,
  `ControlConfig` in `control.rs`) is controlled by the worker
  (`devices/controlled.rs`) unless the user chose its own memory. `Source::in_use`
  alone decides that, for the worker and the pages: one for which the user never
  chose (no line `enabled` in `app.ini`) is left alone while its vendor app runs, and
  nobody but the user stores a choice. When `app.ini`
  or `settings.ini` is damaged or cannot be read, a choice may be lost with it, and so it is when its
  line (`enabled`) is not understood:
  `app.ini` then gets the line `choices_lost = true` (`Preferences::are_choices_lost`), and from
  then on, in later starts too, a keyboard never chosen counts as one on its memory
  (`Source::or_memory_if`); a mouse is sent to its memory only by a click. The file that could not be read is kept as `.bad`, unless another program
  holds it at that moment: then it is not replaced (`DataFile::write`). A light picked without the control counts
  for it too (`Preferences::follow_light`, also at the start). Not every keyboard shows that a vendor app
  started. So while one is connected for which the user never chose, the worker looks
  for them once more, a minute after its start (`LATE_VENDOR_CHECK`): they may start at the same
  sign-in. One that starts later than that is found only by the checks above, and until
  then both programs light such a keyboard. Nothing is painted over a vendor app: a saved
  light of one color is sent on a connect, and after the control was given back, only if the
  user chose the memory (`Source::Device`). The pages offer the two sources on the tab
  "Device" ("Settings source"). On its memory a keyboard has a bar above "Lighting" and
  "Keys" with a button back (`memory_bar`); while its vendor app keeps one waiting, that
  message stands on every tab instead, and in place of the one that says MyGearPanel still
  works. Until the user chose, a note says that MyGearPanel controls it (`source_note`),
  with both answers. A change of what only the control does counts as choosing MyGearPanel
  (`answer_note` in `app.rs`): colors, effects, keys, macros, the wheel, the shortcut lock, and in the menu
  another, a new or a deleted profile. Brightness, polling rate, the profile button and a light picked
  while the keyboard waits for its vendor app do not.
  In control, the worker shows a
  `LightFrame` when that changes, turns the G keys, the keys the user changed
  (`key_actions.rs`; the keyboard stops typing these itself) and the wheel into input for Windows
  (`mygearpanel_win::send_input`). An action names a key by its USB usage; that
  becomes a Windows code only in `app.ini` and when it is sent. The worker also
  gives the keyboard a sign of life every 50
  seconds while it is in control; one that needs none
  (`ComputerControl::keep_alive_every`) gets no timer. It asks a keyboard only for
  what its driver says it can do (`ComputerControl::control_capabilities`). The
  worker knows only the choices in force. The
  app owns the profiles (`ControlProfiles` in `profiles.rs`): a key for the next
  profile is only reported (`Msg::Profile`), and the app switches, saves and sends
  the new choices back (`Command::SwitchProfile`), also while the window is closed
  to the tray. The worker then lets go of everything that a key holds (`PartWork` in
  `devices/part_work.rs`: keys and mouse buttons of Windows), stops the
  macros, forgets the wheel steps gathered so far and ends a recording, which the
  app throws away. Other timers run only for a moment after the user did
  something: the steps of the wheel are gathered for 30 ms after a turn
  (`WheelFilter`; 100 ms for the brightness), and a changed key repeats while it
  is held. A macro (`macros.rs`) is recorded in the worker: meanwhile the keyboard
  types nothing at all, and the app hears only that it ended and what was
  recorded (`Msg::MacroRecorded`), whether by the user, after a minute, or because
  the page was left, the window lost the focus or the control was lost. A keyboard
  that stores its macros itself keeps its keys, so there the app records what
  Windows gives its own window (`key_recording.rs`), by the place of each key,
  without the Windows keys, with the same `Recorder`: until the user stops it, the
  room in the keyboard is used up, a minute is over, or the window or the key is
  left. The test of the keys takes the same keys (`key_test.rs`), for 10 minutes at most,
  and never while a macro is recorded; it keeps nothing and sends nothing. What only the driver
  hears (the keys without a place in Windows, the wheel, keys with other work) the worker hands
  to it (`KeyTestMsg::Heard`) instead of doing the work of these keys, and only while the test is
  in view (`Command::SetKeyTest`), the window is in front and the press is not old; that a key came up is always told. At the start
  held keys and macros are let go; after it the work goes on with the next press. If the keyboard
  refuses a change of its keys while some do not type, or may not after a lost reply,
  the control starts anew. If the refusal lasts, it ends after the usual tries and the
  user is told: a keyboard that could not give its keys back
  (`ComputerControl::may_have_silent_keys`) is not controlled without them, until it
  accepts a set of keys or was unplugged. A macro is played from a
  copy with a timer that ends with it, and stops when it is changed meanwhile. One that
  plays several times or until its key is pressed again stops with the next press. One that
  holds its keys down has no timer once they are down (Windows repeats no key that a
  program holds) and ends with the next press of its key. All keys
  that are down are counted together, so it does not let go of one that another button
  holds. A moving lighting effect (`effects.rs`, pure: the layout, the user's colors,
  the time since its start and the last pressed keys give a `LightFrame` and when the
  next one is due) has a timer while it moves: 5 to 20 pictures a second, sent one at a
  time and after everything else in a turn, and never an unchanged one. A slow keyboard
  gets as much time between two pictures as it needed for one. "Static" and "Gradient"
  have no timer, "Key glow", "Ripple", "Sparks" and "Heat map" only until the last key
  has faded or is cold; for these four the driver also
  reports the keys that type (`ComputerControl::watch_typing`,
  `InputEvent::Typed`), which do nothing else. "Heat map" keeps one number for each
  warm key (`Press`), not when it was pressed before, and drops them with the
  effect; a profile that has a heat map too goes on with them. A key that is hit again
  and again stays lit for a moment before it fades ("Key glow"), and a light that
  several rings reach within a second keeps some of their color ("Ripple"), so neither
  flashes. "Rain", "Twinkle", "Fire" and "Aurora" look random but follow from fixed
  numbers and the time, so nothing is remembered between pictures. "Music" follows no
  clock but the sound levels (below). `Bars` (`effects/music.rs`) remembers how bright
  each light is: it brightens in 0.2 s and dims in 0.8 s at the fastest, and it begins
  to brighten again only 350 ms after it last began. So no light flashes more than three
  times in a second by at least half the way between dark and bright, whatever is
  played, not even at the end of a bar, which crosses a key much faster than the level
  itself changes; smaller changes may come a little more often. It has a timer only
  while a bar is not yet where the levels want it. A color or a choice that the user did
  not make is saved as the usual one of that effect, and each effect has its own usual
  ones; one that the user picked and that is the usual one anyway has a "!" after it in
  `app.ini`, so other effects keep it. The rainbow around the edge (`EdgeLight`) has a
  clock of its own, so it does not jump with another effect or speed; it needs a timer
  (10 pictures a second) also around keys that stand still. Over all of that lie the
  indicators (`indicators.rs`, pure): `ControlConfig::picture` paints them last, so the
  keyboard and the pictures for the page have them, and the page paints them over the
  pictures it makes itself. Whether Caps Lock is on is read from Windows
  (`Environment::is_caps_lock_on`, `mygearpanel_win::is_caps_lock_on`) only while its
  indicator is chosen: when the control starts, so also after an unlock or a wake, once
  more 50 ms later, and once 50 ms after Caps Lock went up on the keyboard or was sent
  by another key or a macro. For that the driver reports the release of this one key
  also while it types (`ComputerControl::watch_releases`). A change made by anything
  else, such as another keyboard or program, is noticed with the next such event. The
  states go to the page whose keyboard is shown (`Msg::IndicatorsChanged`), whoever has
  the keyboard focus: they tell nothing of what is typed. The drawing of the tab
  "Lighting" shows them, whichever controls are open; without the control all of them are off. They
  are never logged. The sign of life goes on as usual during an effect. A control that
  fails is tried twice more, then the user is told; the failures are forgotten after a
  sign of life, ten seconds of answered pictures or a new choice of the user. A key-up
  that Windows does not take, as on a locked desktop, is sent again after the unlock and
  before the next output. The worker gives the control back when the user chooses the
  keyboard's memory, when the vendor app of one never chosen starts, on sleep and at the exit; after a crash the keyboard takes it back itself. On a
  locked desktop (`SessionState::Locked`) it keeps the control and the lights, but gives
  all keys back to the keyboard, so that a password can be typed: Windows takes no
  output of a program there. The driver then reports no typed keys, no light follows
  them, and the indicator of Caps Lock is off. Only work that needs no output, such as
  the brightness, goes on. The events of such a keyboard contain every key press. They stay in the driver
  and the worker, except for a recorded macro, are never logged, and their `Debug`
  output does not show the key. A macro does not show its keys there either. For an
  effect that follows the keys the page gets the colors that the worker sent to the
  keyboard (`Msg::LightsChanged`), which tell of the keys too, so the worker sends them
  only while the user types on that page: MyGearPanel controls the keyboard, its effect
  is in view in the window with the keyboard focus (`app::lights_in_view`,
  `Command::SetLightsInView`), the desktop is not locked, and Windows says that the
  window in front is ours (`Environment::is_app_in_front`), because the report of a lost
  focus may come late. On Windows that also asks whether the user's input goes to our
  desktop, because an administrator prompt has one of its own and Windows does not
  document what is in front then. An event does not tell when it happened, so the events
  that wait when the effect comes into view, or after the worker was busy for more than
  `LATE_EVENTS`, count as typed elsewhere until the keyboard was drained once. The view
  starts with the first key pressed there and waits while a key pressed elsewhere may
  still change a picture, even when it does not show itself (`LightEffect::press_time`:
  up to 5 seconds, with a heat map about a minute). With animations off in Windows it
  does not start, and the drawing stands still. The app drops the last picture
  (`Model::lights_picture`) as soon as the focus or the view is lost, takes none that
  comes later, and `Debug` output hides the colors. That needs no timer, no second run
  of the engine and nothing more sent to the keyboard: the drawing gets a picture only
  when the keyboard got one. Until the first key it plays sample presses itself
  (`light_preview.rs`). The same message carries the pictures of "Music" from the first
  sound on. They tell nothing of the keys, so what is typed elsewhere does not hold them
  back, but the page moves only in the window with the keyboard focus, like every
  drawing. The Corsair keyboard is closed while iCUE runs
  (`VendorApp::needs_device_alone`): every open handle would get the replies to
  iCUE, up to 25 a second. If iCUE or SteelSeries GG runs as administrator or for another user,
  it counts as running (`VendorApp::counts_unwatched`), but nothing tells when it exits; only the
  next check finds that, such as when the window is shown. Of the other vendors such a program counts as not running. The
  headset may take another value than the one sent (it rounds the gains of its
  equalizers), so the page shows the asked value only until `Msg::SettingTaken`, and
  then what the device has. One that never reports on its own (`Device::must_be_asked`,
  the same headset) is asked by the worker (`devices/asked.rs`): for everything when it
  is found, when the window is shown or its page opened, after unlocking or waking the
  computer and when its vendor app stopped; for the battery, which also tells whether it
  is on, every 3 seconds while its page is shown (`ASK_SHOWN_DEVICE_EVERY`),
  every minute on the other pages (`ASK_WHILE_WINDOW_SHOWN_EVERY`) and every
  5 minutes while the window is hidden or minimized (`ASK_BATTERY_EVERY`).
  Only while its page is shown, its spare battery is read after the battery
  (`Device::spare_battery`).
  Its transmitter keeps its changes until they are fetched. While the window
  is shown and it is on, the worker does so twice a second
  (`COLLECT_CHANGES_EVERY`, `Device::take_changes`), which sends nothing to it.
  When it finds an answer to another program, a gap or a headset that was just
  switched on, it takes nothing more until it has looked for the vendor app and
  read everything again, at most every 3 seconds.
  The window tells the app when it comes on the screen or leaves it, and
  `app::shown` tells the worker what the user sees (`Command::SetShown`).
  While the session is locked, the computer sleeps or the vendor app runs it
  is not asked, and no timer runs for it. Without an answer it is listed as
  not connected, but its handle stays, because that belongs to the
  transmitter.
  The times are those of the headset, and a device can have its own
  (`Device::ask_schedule`). A question that would be due within 10 seconds, but
  not more than a quarter of its own time, is asked together with one that is due, so
  both share a wakeup; not for the device whose page is shown.
  The Dark Project keyboard follows the same schedule, with one minute while the
  window is hidden, 20 seconds while it is shown and 5 seconds while its page is.
  On its receiver the taskbar counts as the window for that.
  It does not report its level, and not always that it falls asleep or wakes up, so it is only asked for its level (`Question::Level`), and only while it is connected;
  any other read of the battery starts that time anew. Each question is one request
  (`Device::try_battery`). For 30 seconds after the user came to the tab with
  its light, or after that changed, the light is read right after the level, because
  changes with Fn are not reported; not for longer, because that keeps it awake.
  A miss is followed by another 5 seconds later (2 on the receiver), so the
  other devices never wait for three at once, and three misses in a row mean that it
  sleeps. On its receiver it is then asked every 10 seconds whether it is awake, with a
  request that nothing waits for (`Device::ask_if_awake`), while the window or the taskbar
  shows it and somebody uses the computer; otherwise no timer runs until it reports waking. On the cable, where
  it reports nothing, its handle stays and it is asked on at the same times, but at most
  every 20 seconds and once each, until it answers; the handle is dropped only when the
  cable is pulled out. A reply that comes too late for its question, or that answers another program, proves that it is
  awake (`DeviceEvent::Heard`, once until it answers a question again): it clears the misses and
  connects a silent keyboard. The same times without questions apply as above.
  A mouse that the receiver reports as paired but asleep at start is a waiting
  slot: discovery hands the worker a device that holds the receiver handle and
  nothing else (`Device::is_waiting`). The worker lists it as disconnected and
  sends it nothing. A rescan skips only connected slots, so it probes a
  waiting or sleeping slot again and the result replaces the slot (the old
  handle is dropped); a mouse that is still asleep replaces only the handle,
  so its values stay listed. When its link-up report arrives
  (`DeviceEvent::Connected`), the worker rescans, which connects the real
  mouse and sends the saved settings: at once, or with the next retry step
  when the last rescan was less than 10 s ago. The waiting handle stays until
  the rescan replaces it. A link error that breaks a handle (apply, take
  control, sync) drops it.
- **Battery history (`devices/batteries.rs`):** at the end of a turn that something
  else began, the worker compares the level, the power and the polling rate of each
  battery with what it wrote down last, and writes a line when they differ. It never
  wakes up or asks a device for this. The time in use stands still while a mouse is not
  connected and while the computer sleeps; the measurement of a headset that must be
  asked ends when it is off or the session is locked, because nobody knows what it does
  then. Of a keyboard that is only asked for its battery, use counts up to the last answer
  or report: what came after that and before a missed answer or an unexpected waking is left
  out, or, when it was more than two minutes, the use is not known. Its measurement ends
  when the session is locked too. While the tab "Battery" is in view (`Command::SetBatteryInView`) the page gets
  the readings of its device (`Msg::BatteryPast`), again when there is a new one, and in a turn that runs
  anyway when the last time was more than a minute ago.
- **OLED live stats (`oled.rs`, `keyboard_page.rs`, `mygearpanel-win/src/telemetry.rs`,
  `mygearpanel-win/src/media.rs`):**
  off by default, stored per device under `oled.<vid:pid>.enabled`,
  `oled.<vid:pid>.interval_ms` (`2000`, `5000`, `10000`) and
  `oled.<vid:pid>.metrics` in `app.ini` (`preferences.rs`). The device worker
  renders 128×40 monochrome bitmaps in `oled.rs` (each value labelled with a
  built-in 7-pixel-tall icon — clock, battery or device kind, CPU chip, RAM
  stick or graphics card — scaled 2× when shown alone; CPU and GPU show both
  load and temperature side by side when both are available, with `°C` only when
  two metrics are shown, so even `100% 105°` fits in a 60-pixel column and at 2×) and
  sends them through `Device::write_oled` only when the pixel buffer changes,
  shifting the image by 1–2 pixels inside the free margins every 5 minutes
  (`OLED_SHIFT_INTERVAL`) to protect against burn-in. Native OS telemetry lives
  in `mygearpanel-win/src/telemetry.rs` with zero extra crates (`GetSystemTimes`
  for CPU load, Windows PDH `Thermal Zone Information` counters for CPU
  temperature when ACPI exposes a thermal zone named after the CPU (other zones can
  be the mainboard or a fixed value and are ignored),
  `GlobalMemoryStatusEx` for RAM usage, `GetLocalTime` for the clock, and
  dynamically loaded `System32\nvml.dll` for NVIDIA GPU load via
  `nvmlDeviceGetUtilizationRates` and temperature via
  `nvmlDeviceGetTemperature`; on dual-GPU laptops, querying NVML may wake or
  keep the discrete NVIDIA GPU awake). "Now playing" (`OledMetric::NowPlaying`) is purely event-driven:
  `mygearpanel-win/src/media.rs` (`MediaWatcher`) subscribes to Windows
  Global System Media Transport Controls
  (`GlobalSystemMediaTransportControlsSessionManager`) on a dedicated thread
  with zero polling and wakes the worker only on session, track or playback-state
  changes. While media is playing or paused, the OLED shows the track title,
  artist (with common non-ASCII Latin characters folded to ASCII for the 5×7
  font and clean ellipsis truncation; when a playing track's title or artist
  overflows the 19-character viewport, a bounded one-shot scroll pass runs
  once at 10 FPS after a 1.5 s pause and then stops with zero further wakeups)
  and a play/pause glyph, pausing OS
  telemetry polling until media stops; when idle, the display falls back to the
  other selected metrics (or stays blank if none are selected). Track titles and
  artist names stay in memory and are omitted from logs and `Debug` output.
  Only enabled metrics are read: clock-only wakes once per minute,
  battery-only or now-playing-only redraws on events plus the 5-minute burn-in
  shift without re-sampling CPU/RAM/GPU. When two or more connected devices
  report a battery level and `OledMetric::DeviceBattery` is visible on an OLED
  display (excluding displays currently showing a media track), the worker
  cycles through them (`OLED_BATTERY_CYCLE_INTERVAL`, 5 s), drawing a compact
  device icon (mouse, headset or keyboard, plus a 1-based index when multiple
  known battery devices share a kind), skipping disconnected devices, reusing
  the existing OLED poll wakeup when polled metrics are enabled, and keeping
  the icon and number stable even when another known battery device sleeps
  (the generic battery icon is shown only when no connected device reports a level).
  Locking the desktop (`WM_WTSSESSION_CHANGE`) or sleeping (`WM_POWERBROADCAST`)
  clears the OLED to black, pauses all updates, releases telemetry and stops
  the media watcher until unlock/resume.
  While the tab "Display" with the drawing of the display is in view
  (`Command::SetOledInView`), the worker also sends the page the picture it drew last
  (`Msg::OledChanged`), only when it is another one. That causes no telemetry, no
  timer and nothing sent to the keyboard; on every other tab a new picture does not
  reach the window.
- **Own colors of keys (`own_keys.rs`):** the own keys are every key that differs
  from the last fill of the whole keyboard, and those that a new fill only happens to
  match; the app remembers that for each keyboard and profile (`LastFills`). After a
  start of the app, after a change that the keyboard refused, or when something else
  changed its colors, it is told from the colors alone. The color on the picture "One
  color" does not go to "Last used", because nobody chose it.
- **Sound levels (`sound_levels.rs`, `mygearpanel-win/src/output_sound.rs`):** how
  loud 20 groups of tones are in what the computer plays, for lights that follow
  the music. The worker listens (`Environment::start_listening`) only while it controls
  a keyboard whose profile in force has the effect "Music". So the capture is closed,
  not only ignored, with another effect or profile, without the control, on sleep and
  at the exit. If it cannot start, it is tried again only when the effect or a
  profile is chosen or the control starts, and after an unlock or a wake;
  a change of profile also starts it anew if nothing is heard. The levels go to the
  worker through `NewestLevels`: they wake it only while no bar moves, otherwise its
  timer for the pictures looks at them. `OutputSound` copies the default output through
  WASAPI (never a microphone) on a thread of its own, which ends when the handle
  drops. Windows wakes it when something is played; sound then gathers for 50 ms,
  or for 250 ms after two seconds without any light. In silence no timer runs,
  except until the levels have fallen. Another default output is opened when
  Windows reports it, and the end of a stream (format changed, output taken by one
  program) is reported too. An output that is lost or not ready is tried again
  after 250 ms, 1 s and 3 s more; then the thread waits for a report without a
  timer. A stream that was open for five seconds gives these tries back. Windows
  sends no notice when its audio service crashes: if that happens in silence, the
  levels stay dark until the output changes or listening is started again.
  `SoundLevels` is pure and needs no device: levels rise in 0.2 s and fall in
  0.9 s at the fastest, so none changes between nearly dark (0.1) and nearly
  bright (0.9) more than three times in a second; what shows them steeper must
  limit each light itself, as `Bars` does. Samples and levels stay in memory and have no
  `Debug` output.
- **Drawing of a keyboard:** `Device::keyboard_layout` says where the keys are,
  `DeviceView::control` whether MyGearPanel can run the keyboard
  (`Device::computer_control`). Only the second one brings profiles and the effects that
  MyGearPanel computes; a layout alone brings a drawing that is only looked at. It is on every
  tab, but moves only on "Lighting": the others get the same pictures of `light_preview.rs`
  at one fixed time (`still_lights`, `still_stored_lights`), so no light follows what the user
  types. A keyboard that computes its effects itself (`LightingCapabilities::stored`) gets another tab
  "Lighting" (`stored_light_page.rs`). It does not tell what its keys show, so the
  drawing moves by our own pictures of these effects (`effects/stored.rs`, pure: the layout,
  the light and the time give a picture), always with sample keys for those that follow the
  keys. A control previews there and sends the whole light once, when it is let go, and
  only if something differs, because the keyboard blinks at every write; only a click on a
  color always sends, because it may have been changed elsewhere. If such a keyboard stores a
  color for each key too (`StoredEffects::key_colors`), keys can be picked on its drawing and the
  tab has the views "Colors" and "Effect". The model keeps what was asked for until the keyboard
  answers (`stored_keys.rs`); a failed change goes back and takes its step of "Undo" with it,
  and a failed "Undo" can be done again (`Msg::KeyColorsRefused` tells which colors failed;
  later ones still wait). What
  the keyboard has besides lights is told by `ControlCapabilities`: `typing` brings
  the effects that follow the keys and the indicator of Caps Lock, `keys` the tab
  "Keys" with the macros, `shortcut_lock` the lock and its indicator, and `fixed_keys` Fn in the
  test of the keys.

## Updates

The app installs and updates itself with [Velopack](https://velopack.io):

```text
git tag v0.2.0 + push
  -> .github/workflows/release.yml (Windows runner)
     checks tag == workspace version, tests, builds mygearpanel.exe
  -> vpk pack: Setup.exe, full package, delta from the previous release
  -> attestation: signs that this workflow built the files
  -> vpk upload: a draft of GitHub Release v0.2.0
  -> gh api: renames the installer to MyGearPanel-Setup.exe, then publishes
  -> installed app: "Check for updates" (updates.rs) asks GitHub Releases
  -> "Update and restart": downloads the package, starts Update.exe, exits
  -> Update.exe: waits for the exit, replaces the files, starts the app with
     --updated-to 0.2.0
  -> Settings: "MyGearPanel was updated to 0.2.0."
```

- `VelopackApp::build().run()` is the first call in `main`: during install,
  update and uninstall Velopack starts the app with special arguments and
  handles them before any window opens.
- The app starts with Windows through a value in the `Run` key of the current
  user (`mygearpanel-win/src/autostart.rs`): `"<exe>" --hidden`. `--hidden`
  starts without a window. The Velopack hooks register it after an install or
  update (when "Start with Windows" is on) and remove it before an uninstall;
  every start of the installed app also makes the value match the preference.
  A build outside `current\` next to `Update.exe` never registers. Neither does
  the portable copy (marked by Velopack with a `.portable` file), which has no
  uninstaller to remove the value; its settings page leaves the switch out.
- `updates::check_for_updates` asks GitHub Releases (the repository in
  `updates::REPOSITORY_URL`) and runs on a worker thread, so the window never
  freezes. Errors are shown as text. A build started with `cargo run` is not
  installed, so its check reports exactly that.
- A test version (a hyphen in the version, such as `0.2.0-rc.1`) is also
  offered GitHub pre-releases: the next test version, then the final one. A
  normal version never is (`updates::is_prerelease`).
- `updates::install_update` runs on a worker thread too, started by
  `Effect::InstallUpdate`. It asks GitHub again (a release withdrawn meanwhile
  is not installed), downloads the package and reports the percent with
  `Msg::UpdateProgress`. Velopack verifies the checksum of what it downloads;
  a package that is already on the disk after a failed install is used again
  without a new download. When the download or the start of the updater
  fails, the page says why and offers "Try again"; the running version is not
  touched.
- Velopack waits for the network without a limit, so `WatchedSource`
  (`watched_source.rs`) wraps its GitHub source: a check that takes
  longer than `updates::ANSWER_LIMIT` (30 s, all its requests together) fails,
  and so does a download without new data for that long; a slow download that
  moves goes on. The network call runs on a thread of its
  own. After giving up, that thread sleeps until the connection breaks or the
  app exits; it writes to a file of its own, so the next try can start at once.
  A silent delta package is followed by a try of the full package, with a
  limit of its own.
- The updater waits up to 60 s for the app to end. `Msg::UpdateReady` ends it
  the normal way (`Effect::Exit`), so waiting changes of the settings and
  preferences are written before the files are replaced.
- The updater starts the app with `--updated-to <version>`
  (`updates::UPDATED_TO_ARGUMENT`): it opens Settings and compares that version
  with its own, to say whether the update worked. The version before passes the
  argument to the version after it, so every later version must keep
  understanding it.
- Velopack would install a downloaded package at the next start by itself.
  That is off (`set_auto_apply_on_startup(false)`): nothing is installed
  without a click, and a failed install must not repeat at every sign-in.

Cutting a release: [RELEASING.md](RELEASING.md).
