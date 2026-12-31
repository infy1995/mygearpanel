# Design system

> For: people and agents who add or change UI. Contains: the look and layout rules, what each color, text role and widget is for, accessibility and wording.

This file says *what to use when*. The values (colors, sizes, radii) live
only in `crates/mygearpanel-ui/src/theme.rs`; this file names the tokens and
never repeats their values. The visual reference is the gallery
(`cargo run -p mygearpanel-app -- --gallery`) and the screenshots from
`scripts/screenshots.ps1`. The code rules (widgets, theme tokens, no literal
colors in the app) are in
[CONTRIBUTING.md](../CONTRIBUTING.md#ui-reuse-elements).

## Character

MyGearPanel is dark, flat and calm, and feels at home on Windows 11. Its own
look comes from the layout and the palette, not from decoration:

- a sidebar with the devices on the left, Settings pinned at its bottom;
- one column of borderless cards on a slightly lighter surface, each with its
  semibold title inside;
- the values of a choice joined into one control, capsules for tabs;
- neutral greys, with a nearly white accent for what is chosen. Strong color belongs to
  the lights of the devices and to states with a meaning.

What we avoid, so the app does not look like other tools:

- device pills along the top of the window;
- a header with a ring gauge and a big name with the percentage on the right;
- tabs underlined with a line;
- cards with a thin border, and two columns of cards side by side.

Show less, not more: one idea per card, no ornament, no second accent color.

## Colors

Colors are roles in `Colors`; pick by meaning, never by look.

| Token | Use for |
| ----- | ------- |
| `sidebar`, `background`, `surface` | the sidebar rail and the window in one tone, with a `line` between them, and cards a step lighter. Content sits on `surface`; nothing deeper than a card inside a card. Only a popup lies above the page: `control` with a thin `text_muted` outline |
| `surface_hover` | a clickable card under the mouse. Sidebar items go the same way (hovered lighter, pressed darker): `surface` under the mouse, `control_pressed` pressed |
| `control`, `control_hover`, `control_pressed` | things the user operates on a card. A separate button of a choice rests on `control`, and so does a primary button that is disabled. The values of joined `Choices` lie in a trough of `control_pressed`, have no fill until the mouse is on them (`control_hover`) and are `control` while pressed. A `Banner` has the same color, and only its icon tells a warning from a note. Tiles, and choices with a picture of colors, rest on `control_pressed` and are lighter (`control`) while chosen. Secondary buttons, fields, links and a switch that is off have no fill until the mouse is on them. `control` is also the selected tab and the selected sidebar item, and the cap of a key in a line. `control_pressed` is also the trough of a `ProgressBar` and of the rows of a `TimeLine`; what fills them is `text_muted` |
| `track` | the unfilled part of sliders and gauges |
| `scroll_bar` | the scroll bar at rest; `text_muted` on a `track` under the mouse |
| `control_outline` | the thin outline of a control without a fill: secondary buttons, fields and a switch that is off; cards never use it. While such a control is disabled the outline is `line` |
| `line` | thin lines that are no control: the grid of a chart, the edge of the sidebar, of a swatch, of a small screen, of a key cap and of the window; also the outline of a disabled control |
| `accent` and its states | nearly white: the chosen value, a switch that is on, a filled primary button, the filled part of a slider, a picked key without a light |
| `selected_disabled` | the chosen value of a choice, or a switch that is on, that cannot be changed now |
| `key_assigned`, `key_assigned_hover` | the face of a key of a drawing that has a function (`PartTone::Tinted`), a held key of a `PairScene` that does not arrive. They are close to `control`: a sign or bright `text` on them, or their shape, carries the meaning |
| `text`, `text_muted`, `text_on_accent` | normal text, secondary text, text on an accent fill |
| `success`, `warning`, `danger` | states with a meaning: charging or applied; needs attention soon; failed or critical |
| `warning_subtle` | the background of a `Badge`, nothing else |
| `failure_surface` | the background of a banner about a failure, the only colored one |
| `mark_quiet` | a mark that stays behind the others: the line of a `LevelChart` while the battery was not used, what is held in a `SpanRow` (`track` while its tile is disabled) |
| `taskbar_level` | the level in the badge on the taskbar while the battery is neither low nor charging |
| `focus` | the keyboard focus ring, and the outline of something picked that shows a color of a device: a lit key, a light, a swatch, a handle, and of the picked bar of a `TimeLine` |

Rules: the accent marks *chosen values and actions*, never decoration, and
never a state such as "good" (that is `success`). Do not tint text with the accent.
The selected tab is a place, not a value, so it is not in the accent color.
A tile, or a choice with a picture of colors, is never filled with the accent when it is chosen: it
stays dark, gets a ring of 2 DIPs in `accent` inside its edge (`text_muted` while it is disabled) and a
semibold name.
What shows a color of a device is never filled when it is picked either. It gets a ring of 2 DIPs in
`focus`, `text_muted` while it is disabled: inside the edge of a lit key, otherwise outside with
a gap of 2 DIPs in `background`, or the ring would melt into a white light. The ring of the
keyboard focus has such a gap too and lies outside all of them. Its gap shows what is behind; a value of joined choices paints it in `control_pressed`, so the ring does not melt into the chosen value beside it.
A state is never shown by color alone: add an icon or a word.

## Typography

Text is chosen by purpose with `TextRole`; sizes and weights are tokens.

| Role | Where |
| ---- | ----- |
| `PageTitle` | the page title: the device name, "Settings" |
| `SectionTitle` | the semibold title at the top of a card (body size) |
| `CardTitle` | the app name at the top of the sidebar; not inside cards |
| `Body` | normal text and values |
| `Muted` | explanations and notes |
| `Warning` | a short warning about the chosen value, next to a warning icon |
| `Caption` | the muted line under the device name, the second line of a sidebar item, group captions such as "Devices" |
| `Display` | one large number, e.g. a DPI value in a tile |
| `Control`, `ControlSelected` | text inside buttons, choices and tabs (the selected one is semibold) |
| `Link` | clickable text: as neutral as other text, always underlined, with a face under the mouse like a button without a fill |

A text that must stay on one line (a device name in the sidebar) is drawn
trimmed with an ellipsis (`Canvas::text_trimmed`); everything else wraps.

## Layout and spacing

- **Window**: the sidebar (fixed width, a thin line between it and the content) and
  the content panel. The content panel and the device list in the sidebar
  scroll, each on its own (`Element::scrollable`): the mouse wheel moves the
  one under the pointer. The gallery page has no sidebar.
- **Scroll bar**: while something does not fit, a slim bar at its right edge
  shows that and where one is, and what goes on below ends in a soft fade.
  Every region gets both by itself. The bar is always seen then, not only under
  the mouse, and lies in the margin (`Element::scroll_beside` for a region
  without one of its own), so nothing moves when it comes or goes. It can be
  dragged, and a click beside the thumb scrolls by a page. It is no stop for
  the Tab key: the focus scrolls by itself.
- **Sidebar**: app name, the "Devices" caption, one `NavItem` per device
  (glyph, name, and a muted line with battery or state), Settings at the
  bottom. With more devices than fit, the list scrolls between the caption
  and Settings, which stay in place. The selected item has the `control` fill and `text`, the
  others `text_muted`.
  Without devices a clickable line in the device list (search or devices
  icon) leads back to the main page.
- **Device page**: the device name (`PageTitle`), a muted line with the
  connection, the battery and, for a device that stores its settings itself,
  where they are; then the tabs, then the sections. The tab row
  appears only when the device has two or more tabs; a page with one tab has
  no row. A tab stands for the part of the device whose behaviour is changed there.
  "Device" comes last and is the same for every kind of device (`device_tab.rs`): who
  controls it, then what belongs to no part of it, such as the polling rate and the
  sleep time, then the backup. Every device has it, because its last card is always there:
  "Firmware and connection", with a row for the connection in the words of the header, then
  one for the version of the device and one for that of its receiver, as muted text. A
  version that is not known has no row and no explanation. One that was read stays while the
  device is away, and also on a connection that tells none (Bluetooth), with the same title.
  A device whose driver tells no version, and of which none is known, has the card
  "Connection": the title and the value alone, without the name of a row. The order of the
  tabs and the tab of every setting are in `device_tabs.rs` alone.
- **Wide windows**: the content stops growing and stands in the middle of the
  panel (`Element::content_width`); room beside it stays empty. The settings
  and a page without a device stop at `content_max_width`. The pages of all devices
  get wider, all of them equally, so nothing moves when another device or tab is
  chosen. A keyboard with a drawing decides where: only where the effects and the
  options below the drawing then need fewer rows (`device_page_width`); a larger
  drawing alone would push them down. From there the width follows the window, its
  height too
  (`Theme::drawing_page_width`). The first free space stays on the right
  (`content_slack`): a new window looks like a narrow one.
- **Cards**: one column, all as wide as the content. A page of a device is
  built with the helpers in `crates/mygearpanel-app/src/setting_rows.rs`, so
  all devices look the same.
- **Inside a card**: the title (with the unit, "Polling rate (Hz)"), the
  controls. A choice goes *below* its name, or beside it (`named_row`) in a card with
  several of them. A `Switch` has its
  name on the left and the track at the right edge; as the only setting of a
  card it takes the place of the title (`Card::switch`). A `Slider` has its name on
  the left (`slider_row`) and its value in a field on the right. The current
  value is not repeated in the title.
- **Inside a wide card** the title stands on the left and its controls beside it, so
  the controls of all cards begin in one line and end at the right edge
  (`Element::titled`, which `Card` uses). A `Switch` keeps its track at the right
  edge, under the other tracks and the fields; what belongs to it begins below in
  the line of the controls. Nothing stands alone in the middle of a card. In a card
  without a title, groups of rows stand side by side (`row_groups` in
  `setting_rows.rs`), or a row keeps the width of a narrow page (`short_row`). All
  this follows from the width alone, never from the device, and keeps the order of
  the controls, so the focus is not lost while the window is resized.
- **Only what applies**: a card shows the controls that belong to what is
  chosen now, never greyed out ones for something else (the options of a
  lighting effect, the kinds of work of a key). Its height is that of its
  tallest content at the current width (`Element::room_for`), so nothing moves
  when something else is chosen. A choice between whole views, like the colors, the
  effect and the indicators of a keyboard, keeps no room for the others. The
  last card of a page may end below its last row instead, with that room kept under it. A button that can do
  nothing now (one profile more than there can be) is not shown; where buttons
  come and go, the one that is clicked again and again keeps its place.
  A button that asks for confirmation never has the confirming button at its
  own place: a double click must not answer the question.
- **A drawing is the menu**: on the page of a keyboard one picks a key, the
  wheel or the lock on the drawing, and the one card below it belongs to the
  picked part: names in a column on the left, controls beside them. A part with
  a common sign (play, mute, a padlock) shows the glyph instead of its word; the
  word stands in the card below and is its accessible name. On a lit drawing
  what is on a key shines in the color of the key over a dark face, lightened
  as far as it needs to be read; a picked part has an outline (see Colors), so its color
  stays visible. The glow round a light stays inside the drawing.
- **A map of what the keys do**: when only some keys of a drawing have a function,
  those are lighter (`PartTone::Tinted`) and show its sign in place of their label
  (`MapPart::sign`); the others are dim (`PartTone::Dim`), but can be read and
  picked like any key. A picked key is filled with the accent, whatever it was before,
  and, when it is the only one, a little larger than the others, over their edges. The head of the card draws it
  as a cap (`KeyCaps`), with an arrow to the sign and the name of what it does. The Fn key stays plain with its own label: it is
  held, and has no function of its own. The sign is a glyph
  that says it at a glance, or two or three characters where there is none ("B1").
  The card below says it in words, together with the real name of the key.
- **A drawing without choices**: a keyboard with one color for all keys has the same
  drawing in that color, as bright as it looks at the chosen brightness. Nothing on
  it can be picked, so it is no stop for the Tab key. It is not lit while the
  keyboard shows lighting of its own, which the app does not know. A keyboard whose
  layout is not known has no drawing; the cards stay in their order.
- **A small screen** on a device is a dark shape with its name on the drawing of the
  device, where its picture would be too small to read. Its own tab starts with
  the picture that the app drew last, and is dark when the app draws nothing on it.
- **Movement** is for what moves on the device too (a lighting effect on the
  drawing), and for a short answer to what the user just did: at most 400 ms,
  a replay the user asked for at most 1.5 s, and no timer runs afterwards.
  A small preview, such as that of a lighting effect on its tile, may move as long as the
  mouse is on it or the ring of the focus around it.
  A key of a drawing to pick on sinks for a moment when it is clicked or picked
  with Space or Enter. While the window is active, a key that the user holds on the
  keyboard looks the same for as long, on every drawing of a keyboard. Both also get a
  darker face, because sinking alone is hardly seen on a small drawing. They never get
  the accent color: that is for a picked key and for a replay.
  An element that shows a state of its own, such as the ball of a `PairScene`, may glide to
  the next one for at most 150 ms, without swinging; without animations it jumps.
  Such a glide and a replay get about 60 pictures a second, or they stutter; lights get at
  most 20.
  A macro is replayed on its time line and on the drawing, where its keys sink and are
  filled; it presses nothing.
  Never decoration that runs on its own. All of it stops when the page is not
  in view or the window is not active, and there is none when Windows shows no
  animations. A held key is a state and no movement, so it is shown then too, exactly as
  long as it is held.
- **Explanations** are hidden: a card shows its name and its controls, and
  a help button beside the name (`Card::help`) opens the text in a popup, so
  nothing on the page moves. One is open at a time; a click elsewhere, Escape,
  Tab or scrolling closes it. The sign of a tile also opens it while the mouse
  rests there; a click keeps it open. Never put a grey sentence under a control.
- **Warnings** show only while they apply: one line with an icon under the
  control (`warning` in `setting_rows.rs`) that says what the choice costs,
  e.g. while a high polling rate is chosen.
- **The Battery tab** of every device with a battery holds all about it, also
  what the app does with the level (when it is low, when it is charged, the taskbar). It works the
  same while the device is not connected. It stands last, only before the "Device"
  tab. Its first card always has the same lines (a large text, a note, the chart, two
  facts), so nothing moves when the battery starts to charge or the device goes away.
  There are two exceptions, both for a keyboard that is not connected: a notice above
  the cards says why and moves them down, and one whose battery was never read has no
  first card. Every number was measured on this computer; until then the card says how
  much of it is done. The card with the last charges is there once one of them is over.
- **Spacing** comes from the `Space` scale, never from numbers:
  `Xs` between lines of one text block and between sidebar items; `S`
  between a title and its controls and between separate buttons of a choice; `M`
  between controls inside a card and between cards; `L` inside a card
  (padding) and between the header, the tabs and the cards; `Xxl` and `Xl`
  for the page margin. Use the same step for the same job on every page.
- **Large windows** show everything larger, text and controls alike, on top of the scale
  of the screen: 8/7 from 2200x1200 on, 9/7 from 3200x1800 on (DIPs of the screen, both
  width and height). The rule is `content_dpi` in `mygearpanel-ui/src/growth.rs`; the window
  applies it, so a page or a widget never asks for it and never makes text larger itself.
  A page has less room then than the window suggests: 2234x1222 at 2560x1400. The taskbar
  widgets do not grow.
- The window has a minimum size; a page must stay readable at it in both
  languages (check with screenshots, Polish texts are longer).

## Which widget for which input

| Need | Widget |
| ---- | ------ |
| one of a few fixed values (DPI presets, polling rates, lift-off) | `Choices`: the values joined into one control, side by side in a shared trough that does not wrap, so all labels must fit the smallest window in every language. Icons (`Choices::icons`) make them separate buttons, in one line. A choice whose values need more than one line is made of separate `ChoiceButton`s, never of several troughs, which would look like several settings. `Choices::samples` puts a small smooth picture of colors before each label, for ready colors, the direction of a blend and which color of an effect is changed; those wrap. More than one row of them, such as the functions of a keyboard: `Choices::columns`, all equally wide. In a row that a page puts together by itself (keys held together with another one, pairs of keys): `ChoiceButton`, never a `Button` that is primary while chosen |
| parts that are often picked together, such as the digits of a keyboard | a row of `Button`s that goes on in a next line where the room ends (`Element::wrapping_row`). What stands at its right end keeps its place, so no button moves when it comes |
| several of a few things, such as the values on a small display | `Toggles`: like `Choices`, with a check mark or a plus before each label; `Switch` stays for a setting of its own |
| what kind of thing something is, where a picture helps to find it | `Tiles`: equally wide, the glyph or a small drawing (`Tile::map`) over a short name. The drawing of a lighting effect is the whole keyboard in the colors of the effect, not a strip of colors; it moves only while the user points at its tile. Colors that pass into each other are one shape (`Canvas::fill_blend`), never single squares. `Tile::spans` draws rows of spans along one time instead, for choices that differ in what happens one thing after another: the rows of what is held are quiet, the result stands apart in the accent color. Still, never moving. `Tile::help` puts a small sign in the upper right corner that explains the tile without choosing it: an "i", or another glyph that also tells what some tiles have in common (a keyboard: answers the keys; a note: follows the sound). All tiles of a group have one or none. `Tiles::widens` puts half as many again in a row where they stay readable |
| a color of a device | the shared card `ColorCard` in `color_card.rs`: the field with the strip, a big sample, the color as numbers, for keys "From a key" (the next click on the drawing takes the color of a key; Escape gives up), then ready colors and, once there are any, the colors used last in rows of their own. That last row comes with the first color, so nothing stands below it: a brightness goes between the numbers and the ready colors |
| a ready color | `ColorSwatch`. One without a color to see has a sign and a name (`ColorSwatch::sign`: black is "Off"); `ColorSwatch::sample` only shows a color. A color that the card would hide gets a thin `text_muted` outline. A picked one gets a little smaller, so its ring stays in its place. A row of them stands `Space::Xs` apart, so nine fit in one half of a wide card |
| any color | `ColorField` (hue across, white at the top) with `ColorStrip` (full color to black) beside it; the field marks the color with a white ring with a dark edge, the strip with a handle across it, both filled with the color they point at. The device gets one change per drag |
| several colors that pass into each other | `GradientBar`: the blend itself, with an upright handle for each color, a little taller than the bar: a handle is for one direction, a ring for a field. A handle is dragged, a click between them adds a color there; the chosen one has a ring, the one under the mouse a `text_muted` one, and the card for one color below the bar changes it. For keys use the shared card `KeysCard` in `blend_card.rs`, which has the choice between one color and a blend, ready themes and directions. A theme or a direction is marked only while the keys show it |
| an exact color as its code, `#rrggbb` | `HexField` |
| more tiles than three rows | the first three rows and a button below them that shows all, with a filter by the sign on the tiles and a search by the name in one row above, as for the effects of a keyboard (`EffectsBox` in `effects_box.rs`). Only the page scrolls, never a box inside it: such a box catches the wheel. The chosen tile is always among the first rows. While only they are shown the filter moves nothing below, and all of it starts anew when the page, tab or device changes |
| a short text to search for | `TextField` with a sign before the text and a hint while it is empty. It works with every letter; Escape or its cross empties it |
| picking parts of a drawing, such as the keys of a keyboard | `PartMap`; a click, a dragged frame or the arrow keys pick. The part under the mouse is lighter, or has a `text_muted` outline when it shows a color of a device; it is painted again only when another part gets there. `PartTone` and `MapSign` make it a map of what the parts do |
| what a small screen of dots on a device shows | `PixelScreen` |
| a value from a range | `Slider` plus `NumberField` for the exact value. Its thumb is a dot in a ring; between them the card is seen, because the track ends at the ring |
| an exact time in milliseconds, for which a slider is too coarse | `NumberField` alone with the unit in it, beside its name |
| one of a few levels whose number says nothing to the user, such as how fast an effect moves | `Steps`: rising bars, filled up to the chosen one; none is filled while the level is not known (`Steps::chosen`) |
| the bands of an equalizer | `Equalizer`; its values are in the unit of the card title |
| on or off | `Switch` |
| an action | `Button` (one filled primary per card at most; others secondary) |
| a problem that concerns the whole app (another program is running, a device failed) | `Banner`, at the top of the page, with a way to dismiss it. Also above the cards of a device that is not connected. `Banner::note` is the calm one, without a warning sign, for what is usual: a wireless keyboard that sleeps, or one that does not tell its color. `Banner::button` gives it the one thing to do about it as a filled button, e.g. "Turn on" |
| pages of one device | `Tabs`, hidden below two |
| moving between devices and Settings | `NavItem` in the sidebar |
| a group of related controls | `Card` with a title |
| a level over time, such as that of a battery | `LevelChart`: the line in use has the accent color, a charge is green with a bolt, a time without use thin, grey and without an area below it, and below the low level it is red; nothing is drawn where nobody knows. What is expected after "Now" is a dashed grey line. The mouse shows the time and the level; dragging moves the chart in time, Ctrl and the wheel (or plus and minus) zoom it. Once it shows another time than the usual one, the period and a "Now" button stand beside the ranges |
| what is held one after another, such as the keys of a macro | `TimeLine`: a row for each key in the order of first use, a bar from down to up, the whole length below. The names stand in the column of the names of a card, the time in that of its controls. It always has the height of five rows, also while it is empty; the last row stands for all keys beyond them, in a quieter color. With `TimeLine::on_pick` a click or the arrow keys pick a bar, which turns white and gets a ring (only above and below while another bar of the row is so near that the ring would hide it); what can be changed of it stands below, in a place that is always kept free. During a replay (`Element::replay`) a line moves through it. Both show what was recorded, also of a macro that keeps its keys down until it is pressed again |
| which of two keys works, now and in an example | `PairScene`: two big keys and a ball on a line below them, which rolls to the one that works; one line says the same in words. It shows what arrives from the keyboard, so it needs no message of the app. The key that works is filled with the accent color, held or in the example; one that is held in vain is only a little lighter |
| one measured value | `StatTile`, `ProgressBar`, `RingGauge`. A bar that shows how much room is taken has the warning color (`ProgressBar::warning`) while something does not fit, and a line beside it says what helps |
| a state that needs attention but is no failure (the microphone is muted, the battery is low) | `Badge`, beside the title with `Card::badge`, or in the line under the name of the device; when it matters on every page, also `NavItem::note` in the sidebar |
| a state that only the device can change (Snap Tap is on or off) | `Icon` and `Label` at the end of the row of the title, without a background, so that nobody takes it for a switch; the line below says which key changes it |
| the explanation of a card or a tile | `HelpButton`, with `Card::help` or `Tile::help` |
| a glyph next to text | `Icon` |
| a key named in a line, or keys pressed together | `KeyCaps` |
| one device's battery level on the taskbar | `BatteryBadge` |

If nothing fits, make a new widget with a gallery entry (see CONTRIBUTING),
not a one-off drawing in the app. A device that is not connected still shows
its page, with the controls disabled and a note why.

## Accessibility

- Text contrast is at least 4.5:1 (WCAG AA) on every surface it appears on:
  `text_muted` on the sidebar, background, surfaces and controls, and
  `text_on_accent` on the accent states. The theme tests enforce this; a new
  color token or a text on a new surface is added to those tests.
- Everything that can be clicked can be reached with the keyboard: Tab and
  Shift+Tab move between sidebar items, choices, tabs and buttons, Enter or
  Space activates. Arrow keys adjust sliders and move on a color field and
  strip (the strip also takes the Page keys), Up and Down step a number
  field; a held key goes on, except for a value whose every change costs the
  device something (`once_per_press`). In a text field Escape empties it first
  and leaves it when it is empty. The focused element shows the `focus`
  ring; after a click on something to pick on (a drawing, a color field or strip) only
  once a key is pressed. It keeps the focus when the page changes around it; when the element
  itself goes away, no other element gets the focus. Choices and tabs take no arrow keys: each
  button or tab is a stop of its own. The signs that explain tiles are no stops,
  except that of the chosen one: the right arrow key goes from a tile to its sign, the
  left one back. A `PartMap` to pick on is one stop: the arrow
  keys move inside it, Space picks and Escape drops the selection.
- Meaning is never carried by color alone (see Colors).

## Wording

- Short and factual: "Could not change the polling rate. The device did not
  answer in time." No exclamation marks, no jokes, no "please".
- One term per concept, everywhere: the same words in the sidebar, the page
  title, the card title and the messages. Example: "Lift-off distance (LOD)"
  / "Odległość od powierzchni (LOD)"; do not mix it with "lift-off height".
- Every text is a field of `Strings` with an English and a Polish value, and
  the Polish reads like a Polish app (see
  [CONTRIBUTING.md](../CONTRIBUTING.md#translations)).
- Units and product names are not translated. In a sentence the unit follows
  the value ("1600 DPI"); above controls it is in the name ("Sensitivity
  (DPI)").
- Section titles are nouns ("Sensitivity"), buttons are verbs ("Check for
  updates"), states are plain words ("Not connected", "Charging").

## Battery badge

`BatteryBadge` is the taskbar widget: 72 × 32 dip (wide enough for "100%"),
8 dip corners (`large`, like cards). The badge itself is
the battery: a see-through fill grows from the left edge with the level, under
the device glyph on the left and the right-aligned percent. Nothing bright
marks the end of the fill, because it would cross the text. It shows only the
battery, no name; the name and level are in the widget's native tooltip on
hover.
States: normal, a teal fill (`taskbar_level`); low (not charging, percent at or below the level
the user chose for the device, at first `LOW_BATTERY_PERCENT`), danger fill and percent; charging, success fill and
bolt; not connected, no fill and no bolt, the glyph and the last percent muted,
never red.
