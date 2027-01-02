# Building a page

> For: agents who change the UI of the app. Contains: the frame of a page, the steps for a new tab, setting or page, the element for each need with its model file, the states of a page, do and do not, a checklist and the commands for pictures.

Read this file and [DESIGN.md](DESIGN.md) (colors, states of a control, sizes,
layout, wording) before a change of the UI. The code rules are in
[CONTRIBUTING.md](../CONTRIBUTING.md#ui-reuse-elements).

A file named here without a folder is in `crates/mygearpanel-app/src`. A test
(`crates/mygearpanel-ui/tests/page_guide.rs`) checks that every path and name
here exists, that the table [Elements](#elements) has every widget, and that each
name in a "Use" cell is in a model file of its row, outside comments.

## Frame of a page

The page of a device has the head, the drawing, the tabs and one panel, in which the
banners, the notice and the groups stand in this order. Only the panel scrolls, so a
message never moves the head, the drawing or the tabs. Where the four stand, beside or
above each other, and how it looks: [DESIGN.md](DESIGN.md#layout-and-spacing).
`view` in `app.rs` picks the page by `Page`; `main_page` is the one of the selected device.

The page with all devices (`Page::Home`, "Desk") is built by `home_page.rs`. Everything on it
belongs to the device that it stands at: use nothing there that acts on the selected device
(`Msg::SelectTab`, `Selection`, `controlled_lights`), and read nothing from a device for it
(its lights stand still). The setting of a kind of device there comes from
`home_page::control`; a device without one shows none. Use `Element::desk` only to show
several devices at once; one device has its page (`Element::workbench`).

| Part | Built by |
| ---- | -------- |
| bar with the devices | `sidebar` in `app.rs`: `device_item`, `bar_state`, `bar_hint` |
| window of a device: the bar and the page | `main_page` in `app.rs`, `device_page::view`: `Element::workbench` |
| window of another page: the bar, the head, the part that scrolls | `scrolled`, `Element::under_head` and `beside_bar` in `app.rs` |
| page with all devices: the head and the devices | `home_page::view`: `Element::desk` and `Element::under_head` |
| head | `device_page::head`: `PageHead`, at its end `undo_button` and `profile_menu::view` |
| tabs | `device_page::view`; which: `tabs_of` and `tab_of` in `device_tabs.rs` |
| banners | `device_page::banners` |
| notice | `device_page::notice`, else `device_page::buttons_note`, else the `notice` of the `TabContent` |
| drawing | the `drawing` of the `TabContent`; without one, the drawing of its kind (`device_page::still_drawing`): the still lights of a keyboard, or `mouse_page::drawing` and `headset_page::drawing` with the shapes of `drawings.rs` |
| groups | `device_page::tab_content` calls the function of the tab, which returns a `TabContent` |

A tab builds no head, no tabs and no page margins.

Model pages, by what a tab has:

| The tab has | Model |
| ----------- | ----- |
| a drawing to pick on, and options about what is picked | "Keys": `keys_tab` in `keys_page.rs` |
| options alone | "Device": `device_tab` in `device_tab.rs` |
| a chart | "Battery": `battery_tab` in `battery_page.rs` |

## Steps

Look at the finished pages first ([Pictures](#pictures)). Before any step: the work
has an issue ([AGENTS.md](../AGENTS.md)). Where new states and controls are tested:
[CONTRIBUTING.md](../CONTRIBUTING.md#tests), in
`crates/mygearpanel-app/tests/pages/states.rs` and
`crates/mygearpanel-app/tests/pages/flows.rs`.

### Page of a new device

It needs no page code: its tabs and groups follow from what its driver declares
([ADDING_A_DEVICE.md](ADDING_A_DEVICE.md#11-build-its-pages-from-what-exists)).

1. Add a sample of the device ([New sample state](#new-sample-state)).
2. Test its states, and add its lines to `NOTICES` in
   `crates/mygearpanel-app/tests/pages/notices.rs`.
3. Add its pages to `scripts/screenshots.ps1`.

### New tab

A tab stands for the part of the device whose behaviour is changed there. A
setting of a part that has a tab goes on that tab: then follow
[New setting](#new-setting-on-a-tab) alone. How many tabs a device may have:
[DESIGN.md](DESIGN.md#layout-and-spacing).

1. `device_tabs.rs`: add the variant to `DeviceTab` at its place, add it to
   `DeviceTab::ALL` (the order on the page; the Battery tab is the last one
   before "Device"), name it in `tab_name`, say in `has_tab` when a device has
   it (for one that shows settings: `has_setting_on`), and give its settings to
   it in `tab_of`. A tab is there for what the device declares, never for its
   kind (the tab "Sensor" of a mouse is the one exception).
2. Add its name to `Strings` (`crates/mygearpanel-i18n/src/strings.rs`,
   `crates/mygearpanel-i18n/src/en.rs`,
   `crates/mygearpanel-i18n/src/pl.rs`).
3. Write the function that returns its `TabContent` in the module of its kind,
   like `mouse_page::buttons_tab`, and call it from `tab_content` in
   `device_page.rs`.
   It hands over a `drawing` in its `TabContent` only when its options are about one: a
   `Drawing` in `keyboard_page.rs`, which `plain_drawing` makes where nothing can be picked.
   Without one the page puts the still lights of a keyboard there.
   A group for what the device does not support is left out.
   Build its groups as in [New setting](#new-setting-on-a-tab).
   For a tab of a headset: add it to the headset arm of `tab_content` and give it an
   arm in `headset_page::tab`. A tab of another kind stands there among those that
   return nothing.
4. Update what counts or numbers the tabs. A stale index can pass and test another
   tab.
   - the length of `DeviceTab::ALL`,
   - `TABS` in `crates/mygearpanel-app/tests/pages/layout.rs`,
   - `tab_names` and `NOTICES` in
     `crates/mygearpanel-app/tests/pages/notices.rs`,
   - the expected tabs in the tests of `device_tabs.rs` and `app.rs`,
   - every number that means a later tab: `Msg::SelectTab`, `--tab` and each
     constant whose name ends in "_TAB" (in the app and its tests),
     `scripts/screenshots.ps1`, `scripts/readme-screenshots.ps1`, and the numbers in
     `headset_states` (`crates/mygearpanel-app/tests/pages/states.rs`).
5. Add a page for it to `scripts/screenshots.ps1`.

What the page of a device that is away says needs nothing: `silence` and `notice` cover
every tab. Check that the text is true for the new one.

### New setting on a tab

A setting that no device takes (the app keeps it) is a field of `Model`, or of
`Preferences` if it is saved, with its own `Msg`, on the tab of its subject, which
is there for what the device declares (as `battery_tab`). Steps 1, 2, 7, 8, 9 and
10 do not apply; its control sends its own `Msg`.

1. The driver offers it: a `Setting` with its `SettingKind`
   (`crates/mygearpanel-core/src/setting.rs`), listed in
   `Device::supported_settings` and changed by `Device::apply`
   ([ADDING_A_DEVICE.md](ADDING_A_DEVICE.md)). A setting of a headset is a
   `HeadsetSetting`, and its page is `headset_page.rs`. A failure that names no
   `SettingKind` needs a `FailedAction`: add it to `failure_text` (`mouse_page.rs`),
   to `is_link_failure_of_worker` (else no banner after a timeout) and to the match
   in `apply_failed` (else every pending value is dropped), both in `app.rs`.
2. Give it its tab in `tab_of` (`device_tabs.rs`).
3. Build its group. Models in `mouse_page.rs`: `scroll_guard_group` (a switch and
   a slider), `surface_group` (one of a few values,
   `setting_choices`). Add it to the list of groups of its tab (`settings` or
   `buttons_tab`); what it needs beyond the `DeviceView` comes through
   `device_page::tab_content`.
   - A control sends `Msg::ApplySetting`.
   - It is disabled while it cannot be changed: without a `connection`, or for
     a keyboard that takes no settings on this one (`DeviceView::can_change`).
   - A change that costs the device something is made `once_per_press`.
4. Only if the control must show the new value before the device reports it (a
   switch, a slider): `apply_setting` in `app.rs` keeps it in a pending value of
   `Model`, a function returns the value to show (`shown_scroll_guard`), and it
   is dropped on a failure (`drop_asked`) and once the device reports it
   (`forget_answered_requests`). A value that a switch turns off is remembered
   for the next time (`Model::scroll_guard_times`). Groups that show
   `DeviceView::settings` as it is (`surface_group`) have none; a
   headset setting has it already.
5. Add its explanation: a `HelpTopic` (`app.rs`) and `with_help`
   (`setting_rows.rs`).
6. Add its texts to `Strings`, also its name in the message of a failure
   (`failure_text` in `mouse_page.rs`; for a headset `failure_name` in
   `headset_page.rs` and `name_of` in `restore_group.rs`).
7. A setting that the app saves: the compiler asks in `settings_store.rs` for its
   name (`setting_names`), `value_text` and `parse_value`. Add its case to
   `every_new_setting_survives_a_round_trip` there.
8. Decide whether its last change can be taken back: the compiler asks in `has_undo` and for the
   words of the button in `back_to` (`setting_undo.rs`; for a headset `value_text` in
   `headset_page.rs`). Yes for one value of a slider, a number, a switch or a choice; no for
   lights, equalizers and whatever makes the device restart. A yes needs nothing else, unless the
   setting has a pending value of its own (step 4): then add it to `asked`, so that the button
   follows what the page shows.
9. Follow the compiler for every other match. It does not ask for the words of
   the command line app: add them to `parse_get` and `parse_set` in
   `crates/mygearpanel-cli/src/main.rs`, and to [CLI.md](CLI.md).
10. Add it to the sample: `supported` and `settings` of `sample_mouse` in
   `sample.rs`, or the sample of its device.
11. Test it. Its states: on, off, device away, explanation open.

### New sample state

1. In `sample.rs`: a variant of `SampleState`, also in `SampleState::ALL` (and its
   length) and `SampleState::name`; its devices in `devices_in`; what the user did
   before the page looks so in `steps_in`.
2. Add the name to the list that `options_unknown_sample_state_is_rejected`
   expects (`options.rs`).

A state whose steps send `Msg::ApplyFailed` must show its banner
(`crates/mygearpanel-app/tests/pages/flows/notices.rs`).

### New widget

1. One file in `crates/mygearpanel-ui/src/widget`, with at least one paint test with
   `RecordingCanvas` and one hit test (see the existing widgets), declared and
   exported in `crates/mygearpanel-ui/src/widget.rs`.
2. Add it to the `--gallery` page (`gallery.rs`), the catalogue of all widgets, and
   look at it ([Pictures](#pictures)).
3. Add its row to [Elements](#elements) (`crates/mygearpanel-ui/tests/page_guide.rs`
   checks it).
4. A new token gets a row in [DESIGN.md](DESIGN.md#values) and its name in
   `crates/mygearpanel-ui/tests/design_values.rs`.
5. Say what it is to a screen reader with `Draw::tell` (see [Elements](#elements)).

### Page that is not of a device (like Settings)

Model: `settings_page` in `app.rs`.

1. Add a variant to `Page` and its arm in `view`.
2. Head: `PageHead` with the name of the page. No tabs, no notice.
3. `Group`s in `Groups`, given to `scrolled`; then `Element::under_head` and `beside_bar`.
4. Escape leads back: `Element::on_escape` with `Msg::ShowPage`.
5. How the user gets there is the owner's decision: the bar has the devices and
   Settings.
6. Test its states (like `settings_states`), add an option for its picture in
   `options.rs` and a page in `scripts/screenshots.ps1`.

## Elements

Take the element of the row that fits the need. If none fits, extend the one that
nearly fits, for all devices; only then make a new widget
([CONTRIBUTING.md](../CONTRIBUTING.md#ui-reuse-elements)). How an element behaves
inside is in its doc comment.

A screen reader is told what each element is (`Draw::tell`); what it must be told:
[DESIGN.md](DESIGN.md#accessibility). The test
`crates/mygearpanel-app/tests/pages/told.rs` checks all states. A name comes from
the text of the control, else from the texts inside it, the name of its row
(`Element::named`) or its hint, so most need nothing. Where that says nothing or
too little, add: `Element::told` (a sign, a drawing, a short or cut text, a unit
such as "(DPI)"), `Element::told_value` ("Level 4 of 5"), `Element::told_group`
before the name of each choice (`Group` does it with its title),
`Element::told_of` for each control of one device among several (a choice is told
as group, device, own name; every other control as own name, device),
`HelpButton::named` (`Group::help` and `PageHead::help` take the name first),
`Slider::named` for a slider after a sign, and `Equalizer::told` for the names and
values of its bands.

A drawing or a chart says its own words. `PartMap` tells each part that can be
picked by its name: add what the open tab is about with `MapPart::says`, and
light colors with `PartMap::told_colors`. `PartMap::told_parts` tells them also while
none can be picked. `ShapeMap` names a part by its notes,
so each part that takes a click needs a note with words. `GradientBar` needs
`GradientBar::told_colors` and `Element::told`, a `LevelChart` `LevelChart::spoken`
and `Element::told`, a `TimeLine` `Element::told` and `Element::told_value`. A new
widget with parts of its own puts them in `Telling::parts` and takes
`Pick::Part`. `PartMap::several` says that several can be picked,
`PartMap::clicked_only` that a click does something else than pick one,
`MapPart::called` gives a sign a name in words, and `Element::untold` leaves out
a text that something else says better.

The news of a failure: `Element::announced` with `Tone::Urgent`; where the same one
can happen again, `Banner::announced_times` tells it again.

| Need | Use | Model file |
| ---- | --- | ---------- |
| a group of related controls of a device | `Group` with a title, which lies on the panel without a surface; its explanation with `Group::help` (`with_help`), a switch as its title with `Group::switch`, a text at the right end with `Group::note`. `device_page.rs` puts them into `Groups`, which knows how far apart they stand; a banner above them is `Banner::in_panel` | `mouse_page.rs`, `setting_rows.rs`, `device_page.rs`, `gallery.rs` |
| a group of related controls on the settings | `Group` with a title, in `Groups` | `app.rs` |
| what a page without a device says | `PlugPicture` above `Label`s and a `Button`, centred | `empty_devices` in `app.rs` |
| a text | `Label` with a `TextRole` ([DESIGN.md](DESIGN.md#typography)) | `setting_rows.rs` |
| a glyph next to text | `Icon` | `setting_rows.rs` |
| a control after its name | `named_row`, `slider_row`: a control that does not fit beside its name stands below it (`Element::named`) | `setting_rows.rs` |
| one of a few values (DPI levels, polling rates, lift-off) | `Choices`: the values joined into one control, side by side in a shared trough. It goes on in a next line only where even the whole width is too narrow, which a page must not come to: all labels must fit the smallest window in every language (only the presets of a headset with "Custom" and its times until it switches off take two lines, in windows narrower than 1000, and [long DPI levels](DESIGN.md#layout-and-spacing)). `Choices::told` gives a screen reader longer names than the labels. `Choices::samples` puts a small smooth picture of colors before each label (which color of an effect is changed); those wrap. `Choices::samples_alone` leaves the labels to the hints (the direction of a blend). | `mouse_page.rs`, `keys_page.rs`, `blend_picker.rs` |
| a choice whose values need more than one line (the functions of a keyboard), or one in a row that a page puts together by itself (keys held with another one, pairs of keys) | separate `ChoiceButton`s, in an `Element::wrapping_row` where they need more lines: never several troughs, which would look like several settings, and never a `Button` that is primary while chosen | `keys_page.rs` |
| several of a few things, such as the values on a small display | `Toggles`: like `Choices`, with a check mark or a plus before each label | `keyboard_page.rs` |
| on or off | `Switch`, for a setting of its own | `mouse_page.rs` |
| a value from a range | `Slider` plus `NumberField` for the exact value; `Slider::on_drag` where the value is also shown elsewhere; `percent_row`, `stepped_percent_row`, or `steps_row` for a number in steps (a time, for example). The thumb is a dot in a ring; between them the ground is seen, because the track ends at the ring. The brightness of the lights of a keyboard stands in the first row of their options: `brightness_element` with `short_percent_slider` (a sun, then `Slider::at_most`) | `mouse_page.rs`, `setting_rows.rs` |
| an exact time in milliseconds, for which a slider is too coarse | `NumberField` alone with the unit in it, beside its name | `keys_page.rs` |
| one of a few levels whose number says nothing to the user, such as how fast an effect moves | `Steps`: rising bars, filled up to the chosen one; none is filled while the level is not known (`Steps::chosen`) | `stored_light_page.rs`, `keys_page.rs` |
| the bands of an equalizer | `Equalizer`; its values are in the unit of the title | `headset_page.rs` |
| an action | `Button`: one filled primary per group at most, the others secondary. A square one, or one whose text does not say what it does, has a hint (`Button::hint`) | `restore_group.rs`, `part_colors.rs` |
| picking on a drawing | `Picked::follow` with `HowMany` (one, two or many parts): a click on a picked part drops it. Each tab keeps its own `Picked` and asks before the pick what only it knows, such as whether a key can be in a pair | `picking.rs`, `key_editor.rs` |
| parts that are often picked together, such as the digits of a keyboard | a row of `ChoiceButton`s that goes on in a next line where the room ends (`Element::wrapping_row`); the one whose parts are exactly the picked ones is marked. Its end stays at the right and keeps its places: the button that says how many are picked and drops them, or with nothing picked a muted text, then "Undo" | `part_colors.rs` |
| actions that are seldom needed, or a choice that has no room as joined values | `Menu` with a `MenuItem` for each, on `Button::square` with `Glyph::MORE`, or on a button that names what is in force, with an arrow (`Button::chevron`). An item that asks has its question in the menu (`Menu::question`), the one place where the confirming button may lie where the item was | `profile_menu.rs` |
| a short text to search for | `TextField` with a sign before the text and a hint while it is empty. It takes every letter; Escape or its cross empties it. In an `Element::wrapping_row` with `Length::Fill` it takes the rest of its line, and goes to the next one where it would get narrower than 120 | `effects_box.rs` |
| the explanation of a group or a tile | `HelpButton`, with `Group::help` (`with_help`) or `Tile::help` | `effects_box.rs`, `setting_rows.rs`, `keyboard_page.rs` |
| what a choice costs, under its control | `warning`: one line with an icon, only while it applies | `setting_rows.rs`, `device_tab.rs` |
| what kind of thing something is, where a picture helps to find it | `Tiles`: the glyph or a small drawing (`Tile::map`) over a short name; `Tile::spans` for choices that differ in what happens one thing after another. `Tile::help` explains a tile: an "i", or a sign that tells what some tiles have in common (a keyboard: answers the keys; a note: follows the sound); all tiles of a group have one or none. | `effects_box.rs`, `snap_tap_page.rs` |
| more tiles than three rows | `EffectsBox`, made for lighting effects: give it each effect with its explanation, what drives it (`EffectGroup`) and the chosen one. It brings the filter, the search and the button that shows all | `effects_box.rs` |
| a color of a device | `ColorPicker`, with a `ColorPlace` for what has the color and `HeldKey` if the device may be asked again while a key is held. `ColorPicker::view` has the field with the strip, the color as numbers after a sample, for keys "From a key" (the next click on the drawing takes the color of a key; Escape gives up), then the ready colors in one line and the colors used last, whose place is kept, so nothing moves when the first comes. It stands in the right one of two `halves` (`effect_options` for an effect; one without rows for its movement gives the colors the whole width). It has no brightness | `color_picker.rs`, `setting_rows.rs`, `keyboard_page.rs` |
| a ready color | `ColorSwatch`. One without a color to see has a sign and a name (`ColorSwatch::sign`: black is "Off"); `ColorSwatch::sample` only shows a color. A picked one gets smaller. A row of them stands `Space::Xs` apart, so nine fit in a half | `color_picker.rs` |
| any color | `ColorField` (hue across, white at the top) with `ColorStrip` (full color to black) beside it; the field marks the color with a white ring with a dark edge, the strip with a handle across it, both filled with the color they point at. The device gets one change per drag | `color_picker.rs` |
| an exact color as its code, #rrggbb | `HexField` | `color_picker.rs` |
| several colors that pass into each other | `GradientBar`: the blend with an upright handle for each color, a little taller than the bar: a handle is for one direction, a ring for a field. A handle is dragged, a click between them adds a color, and the rows below change it. For keys: `KeysPicker`: `Tiles` with the keyboard in one color, in each theme and in the own blend, whose click fills the keys at once, then for a blend its direction; beside or below them the field, for a blend under the bar with "Add" and "Remove"; a picture is marked only while the keys show it and the picker is for it (`KeysPicker::fill`) | `blend_picker.rs` |
| colors of single keys | `Picking` (the drawing and the groups of keys, with what is picked and "Undo" at the end of their row), `views_head`, `purpose_text`, `common_color`; they do not know who keeps the colors. A keyboard that stores them needs only `StoredEffects::key_colors`, `Device::key_colors` and `Device::change_key_colors` for its view in `stored_light_tab`. `KeysPicker` colors the picked keys, or the whole keyboard but the keys with a color of their own: one color or a blend. Ask `own_keys_of` for those keys, never compare colors yourself; whatever fills keys hands `Model::last_fills` what `fill_after` returns | `own_keys.rs`, `part_colors.rs`, `blend_picker.rs`, `stored_light_page.rs`, `crates/mygearpanel-core/src/device.rs` |
| light, colors and effects of a keyboard | `lighting_tab`; for effects that the device stores itself `stored_light_tab`, listed in `StoredEffects` | `keyboard_page.rs`, `stored_light_page.rs` |
| picking parts of a drawing, such as keys | `PartMap`: a click, a dragged frame or the arrow keys pick. A part under the mouse shows it, and is painted again only when another part gets there. `PartTone` and `MapSign` make it a map of what the parts do. `PartMap::body` puts the parts on the dark body of the device, which has no labels where it is too small to read; `PartMap::glyph` stands for parts that are not known; `MapPart::shorter` says what stands on a key that is too small for its label, `MapPart::round_ends` is the shape of a roller, `MapPart::titled` the name that shows under the mouse | `keyboard_page.rs`, `programmed_keys.rs`, `home_page.rs` |
| a drawing of a device that is no keyboard, whose parts open something | `ShapeMap` of `Shape`s in units of its own: `Outline` and `ShapeLook` say what each one is. `Note` puts the name and value of a part beside the drawing, between its shapes or on it; a part and its texts light up together. `ShapeMap::on_part` takes the click and Tab passes the drawing, so what it opens must also be reached in another way. It is for a few parts of any shape that open something; for many equal parts that are picked or lit, such as keys, take `PartMap`. In the app build it with `Sheet::drawing`: a part gets its tab and its text from a `PartNote`. Shapes are constants, one table each, in units with x = 0 in the middle | `drawings.rs`, `gallery.rs` |
| a drawing of the keys | `KeyboardLayout` and `FullSizeKeys`, shown by `keyboard_map` | `keyboard_page.rs`, `crates/mygearpanel-core/src/keyboard/full_size.rs` |
| a key named in a line, or keys pressed together | `KeyCaps` | `keys_page.rs` |
| what the keys do, and macros | `keys_tab`, which draws a `KeysView` and does not know who keeps the work of the keys; for a keyboard that MyGearPanel controls it is made from `KeyAction` and `Macro` | `keys_page.rs`, `controlled_keys.rs` |
| what a key or another part can do | `ActionPicker`, never rows of your own: give it the kinds of work, the functions and the actions of a mouse that the part can get, what it does now and what a click sends, and it returns the rows of the tab "Keys": the kinds as `KeyRow::Tiles`, then the options of the open one. What else is one of a few things with signs is the same row, as the turned wheel (`WideTiles::Wheel`). All names and signs come from `work_names.rs`. Buttons have signs only where each has its own | `action_picker.rs`, `controlled_keys.rs`, `programmed_keys.rs` |
| keys whose work the keyboard stores itself, also with Fn | the same `keys_tab`, with the `KeysView` of `ProgrammedKeys`. Set `Capabilities::stored_keys` (`StoredKeysSpec`: the kinds of work, the functions, the actions of a mouse, whether there is a layer with Fn, the fixed keys) and a layout whose parts have the numbers of their USB HID usages; implement `Device::stored_keys` and `Device::change_key`. A new `KeyboardFunction` needs its name and sign in `work_names.rs` and its place in `shortcut_list.rs` | `programmed_keys.rs`, `keys_page.rs`, `crates/mygearpanel-core/src/device.rs` |
| a macro to show and to replay on the page | `KeyRow::Macro`, filled with a `MacroLine`: every press with its time, and the name and the place on the drawing of each key. The time line, the "Play" button and the keys that sink come from it. For corrections: the press of `KeyEditor::press`, `Macro::press_times` and `Pauses`; the page answers with `KeysMsg::ChangePress` and `KeysMsg::SetPauses`. List the ways to play that the keyboard has (`PlayMode`); the page answers with `KeysMsg::SetMode` | `keys_page.rs`, `macro_line.rs`, `macro_rows.rs` |
| macros that the keyboard stores itself | nothing to build: the rows come from `StoredKeysSpec::macros` and `MacrosView`, among them `KeyRow::Stored` (the room and "Save in the keyboard") and `KeyRow::Problem` (what is wrong and the buttons that settle it); the drafts do what the user wants. Try the states with the samples from `keyboard-stored-macro` on | `macro_rows.rs`, `macro_drafts.rs` |
| what is held one after another, such as the keys of a macro | `TimeLine`: a name for each key in the order of first use, and the bars; `TimeLine::others` names the keys beyond its rows. With `TimeLine::on_pick` the page shows what can be changed of the picked bar below it, in a place that is always kept free. `Element::replay` moves a line through it | `macro_line.rs`, `keys_page.rs` |
| which of two keys works, now and in an example | `PairScene`: the short names of two keys and the `PairTexts` below them; `PairScene::pressed_by` with their `ScanCode`s, `PairScene::example` for a replay, and an `Element::key` of its own for the pair | `snap_tap_page.rs` |
| pairs of keys of which only one works while both are held | the tab "Snap Tap": set `Capabilities::key_pairs` and a layout, implement `Device::key_pairs` and its changes. Its header shows whether the pairs are on, from `DeviceEvent::PairsSwitched`. While a new pair is chosen on the drawing, what to do and "Cancel" stand in place of the pairs; another tab gives up a begun pair. The scene needs the names of two keys, their `ScanCode`s and a `PairExample` | `snap_tap_page.rs`, `app.rs` |
| a state that only the device can change (Snap Tap is on or off) | `Icon` and `Label` at the end of the row of the title, without a background, so nobody takes them for a switch; the line below says which key changes it | `snap_tap_page.rs` |
| what a small screen of dots on a device shows | `PixelScreen`, at most 380 wide, first in the group of its settings; its tab is `oled_tab` | `keyboard_page.rs` |
| a level over time, such as that of a battery | `LevelChart`: give it what was (`LevelChart::line`), what is expected (`LevelChart::expected`), `LevelChart::now`, `LevelChart::low` and what the mouse reads (`LevelChart::on_hover`). The page moves and zooms it (`Element::on_drag`, `Element::on_zoom`) and, once it shows another time, says the period and offers the way back | `battery_chart.rs`, `battery_page.rs` |
| a level that can only be seen | `ProgressBar`, in `level_row` after its name. A bar of how much room is taken is `ProgressBar::warning` while something does not fit, with a line beside it that says what helps | `setting_rows.rs`, `keys_page.rs` |
| a value that is calculated from a setting | the bar about the movement of the hand (`reach_row`): a `ProgressBar` and its text after a name. It takes the value under the thumb, and its text has the room of the widest one (`Label::room_for`), so the bar keeps its width | `mouse_page.rs` |
| one measured value as a tile or a ring | `StatTile`, `RingGauge`; no page uses them now | `gallery.rs` |
| a battery | the Battery tab: nothing to build once the driver declares `Capabilities::battery` | `battery_page.rs` |
| a polling rate, a sleep time, another setting of no part of the device | the tab "Device", for all kinds. The first two need no group of their own: offer the setting; a polling rate also needs `Capabilities::polling_rates` | `device_tab.rs` |
| where the settings of a keyboard come from | nothing to build: implement `Device::computer_control`, and the tab "Device" offers MyGearPanel or the keyboard's memory | `device_tab.rs`, `crates/mygearpanel-app/src/devices/controlled.rs` |
| a debounce level | the last group on the tab "Keys", nothing to build: offer the setting and set `Capabilities::debounce_levels`. A keyboard with nothing else about its keys gets the tab for it | `keys_page.rs`, `device_page.rs` |
| a test of the keys | the group above the debounce level on the tab "Keys", nothing to build: every keyboard with a layout has it, and gets the tab for it. Which of its keys Windows tells is in `scan_codes.rs`; the others come from the driver (ADDING_A_DEVICE.md). After the end every drawing of the tab keeps its looks until a key is picked (`TabState::tested`) | `key_test.rs`, `key_test_page.rs` |
| DPI, or one of a few values of a mouse | `dpi_group`; a group with `setting_choices`, on the tab "Sensor" for how it tracks, "Buttons" for its buttons and wheel | `mouse_page.rs` |
| sound, a microphone, an equalizer of a headset | the tabs of the headset. The equalizer offers only the presets of `EqualizerSpec::presets`, in their order, plus "Custom" while it is active or a curve is saved. A changed preset beside a saved curve (`DeviceView::changed_presets`) selects none and has the button "Save as Custom" in the last row | `headset_page.rs` |
| a firmware version that can be read | nothing to build: implement `Device::tells_firmware` and `Device::firmware`. Read the version only, never a unit ID or a serial number | `device_tab.rs` |
| a backup to put back | nothing to build once `Device::can_restore` is true; a new kind of setting needs its sign and name in `name_of` | `restore_group.rs`, `crates/mygearpanel-core/src/device.rs` |
| profiles | nothing to build for a keyboard that MyGearPanel controls: `ControlProfiles` keeps them, the menu gets their names alone | `profiles.rs`, `profile_menu.rs` |
| pages of one device | `Tabs`, hidden below two, on top of the panel of `Element::workbench` | `device_page.rs` |
| what the page is about, its state and the controls of the whole device | `PageHead`, given to `Element::workbench` by `device_page::view` and to `Element::under_head` by the other pages | `device_page.rs`, `app.rs` |
| one step back after the last change of a simple setting | nothing to build: `undo_button` stands at the end of the head ([DESIGN.md](DESIGN.md#layout-and-spacing)); which settings have it: step 8 of [New setting](#new-setting-on-a-tab) | `setting_undo.rs`, `device_page.rs` |
| moving between all devices, one device and Settings | `NavItem` in the `Sidebar` | `app.rs` |
| several devices at once, each with its drawing and one control | `Element::desk`, with a `DeskItem` for what each drawing needs. The drawing is one `DrawingButton` that opens the device, made without messages of its own; below it `DeviceLine` (the name and the `BarState` that the bar shows) and the control, disabled while it cannot be changed | `home_page.rs`, `gallery.rs` |
| a small sign of what kind a device is | `DevicePicture`; the glyphs of devices are for the taskbar and for text | `app.rs` |
| a rounded panel around the parts of another widget | `Card`; no page has one of its own | `gallery.rs` |
| a problem that concerns the whole app or a device | `Banner`, with a way to dismiss it. It stands where [Frame of a page](#frame-of-a-page) says. A failure of a device shows on the page of that device alone, so it moves nothing on the others (the bar says "Error" on every page while that device is connected); the one of a device that left shows, with its name, on the pages of all devices, on the one with all of them and on the page without devices | `device_page.rs` |
| why the settings cannot be changed now | `Banner::warning`, or the calm `Banner::note` for what is usual (a keyboard on Bluetooth, or one that does not tell its color). What happens many times a day stands in the head in place of a notice ([DESIGN.md](DESIGN.md#layout-and-spacing)): `PageHead::state` with its `shorter` forms, and the whole reason behind `PageHead::help` | `device_page.rs`, `stored_light_page.rs` |
| something in view that the device does not do now | `Banner::note` that says what it does, with `Banner::button` to turn it on | `stored_light_page.rs` |
| a state that needs attention but is no failure | `Badge`: beside the title with `Group::badge`, or beside the name of the device with `PageHead::badge`: `Badge::warning` for a low battery, `Badge::quiet` for what else there is. When it matters on every page, also a sign in the bar: `BarState::sign` before the state for what the state is about (with `BarTone::Warning`), `BarState::warning_sign_before` there for a warning that the text does not tell, `BarState::warning_sign` after it for something else | `device_page.rs`, `headset_page.rs`, `app.rs` |

## States every page has

A page shows every state that its device can be in. None of them hides the page.

| State | What the page does | Where it comes from | Sample |
| ----- | ------------------ | ------------------- | ------ |
| connected | everything works | - | `connected` |
| not connected | keeps the last values, controls disabled, a notice says why in one line; a wireless keyboard or mouse or a headset says it in the head, with the whole reason behind its help button; a tab without groups, because nothing was read yet, shows the reason too | `notice` and `silence` in `device_page.rs` | `not-connected`, `keyboard-away`; `keyboard-asleep`, `headset-off` |
| restarting | as not connected, but only the head and the bar say it | `connection_text` in `mouse_page.rs` | `keyboard-restarting` |
| the buttons of a mouse have assignments in its memory that are not taken over | a note with "Dismiss" on every tab, until it is hidden or the app ends; one that can go back to its memory has a link for that too | `buttons_note` in `device_page.rs` | `mouse-buttons-left-out` |
| no settings on this connection | values stay, controls disabled, a note says why | `DeviceView::can_change`, `notice` | `keyboard-light-bluetooth` |
| a keyboard that MyGearPanel controls although the user never chose | a note with both answers above every tab, once the control started | `source_note` in `device_page.rs` | `keyboard-lights-first` |
| a keyboard works from its own memory | a note with "Control from MyGearPanel" on "Lighting" and "Keys"; one that says the keyboard is away, or the banner about the program of its vendor, takes its place | `memory_bar` in `device_tab.rs` | `keyboard-memory` |
| a mouse works from its own memory | the same with "Sensor" and "Buttons"; the values of its memory, controls disabled, and a value that the mouse does not tell is left out; while G HUB runs, a note on every tab says that the mouse goes back later, and a failed release takes the place of the note | `memory_bar`, `DeviceView::shows_memory` | `mouse-memory` |
| it waits because its vendor program runs and the user never chose | the same button in a note on every tab, in place of the banner about the program; the page with all devices says it without the button | `held_back_by` in `device_page.rs` | `keyboard-held-back` |
| the program of its vendor runs | a banner, on the page with all devices only if it may overwrite what is changed there; "In use" for a device that stores its settings itself and is away | `vendor_app_texts`, `is_in_use` in `app.rs` | `keyboard-in-use` |
| a change failed | a banner with "Dismiss" on its page, "Error" in the bar | `device_page::banners` | `failure` |
| a file is damaged or was not saved | a banner with "Dismiss" | `device_page::banners` | `keyboard-messages` (with a failure) |
| a value is not known | nothing is chosen, or the row or group is left out; never a made-up value | the group | `keyboard-light-unknown` |
| not supported | the group or tab is left out | `has_tab` in `device_tabs.rs`, the group | `headset-simple` |
| no device, or the search runs | the head "Desk", a plug and what to do, or that it searches, at the same place | `empty_devices` in `app.rs` | `no-devices` |

## Do and do not

The rules of the look are in [DESIGN.md](DESIGN.md), those of the code in
[CONTRIBUTING.md](../CONTRIBUTING.md). Beside them:

| Do | Do not |
| -- | ------ |
| give a control a key that stays when the page changes (`Element::key`) | let two controls have one key |

## Checklist

- [ ] Every element comes from [Elements](#elements) or is a new widget.
- [ ] No literal color or size in the app (`crates/mygearpanel-app/tests/literal_looks.rs`);
      a new size is a token with a row in [DESIGN.md](DESIGN.md#values).
- [ ] Every state of [States every page has](#states-every-page-has) that the
      device can be in was tested and looked at.
- [ ] Every new control works by mouse and by keyboard, and its flow is tested.
- [ ] Every text is in English and Polish, and nothing is cut in either.
- [ ] Every new control has a name that can be heard ([Elements](#elements)).
- [ ] Pictures were looked at, also in the smallest window.
- [ ] A new rule of the look is in [DESIGN.md](DESIGN.md), a new element or step
      is here.

## Pictures

```powershell
cargo run -p mygearpanel-app -- --screenshot target\screenshots\page.png --sample-devices connected --tab 1
cargo run -p mygearpanel-app -- --screenshot target\screenshots\small.png --sample-devices connected --window --size 880x520 --lang pl
cargo run -p mygearpanel-app -- --screenshot target\screenshots\settings.png --settings
cargo run -p mygearpanel-app -- --screenshot target\screenshots\gallery.png --gallery
cargo build --release --locked -p mygearpanel-app
.\scripts\screenshots.ps1
.\scripts\readme-screenshots.ps1
```

`--tab` counts from 0. All states of `--sample-devices` are in `sample.rs`. Look at a
changed page with `--window` and `--size` 880x520, 1280x800 and 2560x1360, in both
`--lang`. The tests of `crates/mygearpanel-app/tests/pages/layout.rs` check every state of
`crates/mygearpanel-app/tests/pages/states.rs` in every window of the design: `WINDOWS` in
`crates/mygearpanel-app/tests/pages/sizes.rs`, from the smallest to 3840x2100.
