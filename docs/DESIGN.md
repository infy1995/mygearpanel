# Design system

> For: people and agents who add or change UI. Contains: the look and layout rules, what each color, text role and widget is for, states, sizes, accessibility, wording and the values of the tokens.

The tokens are defined in `crates/mygearpanel-ui/src/theme.rs`. The rules
below name them; their values are in the table [Values](#values) alone, which a
test compares with the code. The visual reference is the gallery
(`cargo run -p mygearpanel-app -- --gallery`) and the screenshots from
`scripts/screenshots.ps1`. The code rules (widgets, theme tokens, no literal
looks) are in
[CONTRIBUTING.md](../CONTRIBUTING.md#ui-reuse-elements).

## Character

MyGearPanel is dark, flat and calm, and feels at home on Windows 11. Its own
look comes from the layout and the palette, not from decoration:

- a narrow bar with the devices on the left, Settings pinned at its bottom;
- one column of borderless cards on a slightly lighter surface, each with its
  semibold title inside;
- the values of a choice joined into one control, capsules for tabs;
- neutral surfaces and controls, with a nearly white accent for what is chosen.
  Strong color belongs to the devices and to success, warning and failure.

What we avoid, so the app does not look like other tools:

- device pills along the top of the window;
- a header with a ring gauge and a big name with the percentage on the right;
- tabs underlined with a line;
- cards with a thin border, and two columns of cards side by side.

Show less, not more: one idea per card, no ornament, no second accent color.

## Colors

Colors are roles in `Colors`; pick by meaning, never by look. Which of them a
control has in which state is in [States](#states).

| Purpose | Token | Use for |
| ------- | ----- | ------- |
| Surfaces | `background` | the window, also behind the bar with the devices: the two are one, without a line between them |
| | `surface`, `surface_hover` | a card, and a clickable card under the mouse. Content sits on a card; nothing deeper than a card inside a card. Only a popup lies above the page: `control` with a thin `text_muted` outline |
| Controls | `control`, `control_hover`, `control_pressed` | what the user operates on a card. `control` also: a `Banner` that is a note or a warning, the bubble of a chart, the cap of a key in a line. `control_pressed` also: the trough of joined choices, of a `ProgressBar` and of the rows of a `TimeLine` |
| | `control_outline` | the outline of a control without a fill; cards never have one |
| | `track` | the unfilled part of sliders, gauges and equalizer bands |
| | `scroll_bar` | the scroll bar at rest |
| Lines | `line` | thin lines that are no control: the grid of a chart, the edge of a swatch, of a small screen, of a key cap and of the window; the outline of a disabled control |
| Text | `text`, `text_muted`, `text_on_accent` | normal text, secondary text, text on an accent fill |
| Chosen | `accent`, `accent_hover`, `accent_pressed` | the chosen value, a switch that is on, a filled primary button, the filled part of a slider, a picked key without a light |
| | `selected_disabled` | a chosen value, or a switch that is on, that cannot be changed now |
| In use | `key_assigned`, `key_assigned_hover` | a key of a drawing that has a function (`PartTone::Tinted`), a held key of a `PairScene` that does not arrive. Close to `control`: a sign, bright `text` or a shape carries the meaning |
| | `mark_quiet` | a mark that stays behind the others: a `LevelChart` while the battery was not used, what is held in a `SpanRow`, the thumb and filled part of a disabled slider or equalizer |
| Meaning | `success`, `warning`, `danger` | charging or applied; needs attention soon; failed or critical. `warning` also: the fill of a `Badge::warning` |
| | `failure_surface` | the background of a banner about a failure, the only colored one |
| | `taskbar_level` | the level in the badge on the taskbar while the battery is neither low nor charging; a neutral level would hide the percent |
| Focus | `focus` | the ring of the keyboard focus, and the ring or outline of what is picked and shows a color of a device |

Rules: the accent marks *chosen values and actions*, never decoration, and
never a state such as "good" (that is `success`). Do not tint text with the
accent. The selected tab is a place, not a value, so it is not in the accent
color. A state is never shown by color alone: add an icon or a word. Disabled
is made with tokens, not with opacity. Where no token fits, two are mixed: the
bars of a disabled `TimeLine`, and disabled `Steps` without a value. A color
of a device is faded instead.

## States

A state changes the look like this; "-" means that there is no such state.

| Element | Rest | Hover | Pressed | Chosen | Disabled | Disabled and chosen |
| ------- | ---- | ----- | ------- | ------ | -------- | ------------------- |
| Value of joined `Choices`, in a trough of `control_pressed` | no fill, `text` | `control_hover` | `control` | `accent`, `text_on_accent`, semibold; `accent_hover`, `accent_pressed` | no fill, `text_muted` | `selected_disabled`, `text`, semibold |
| Separate choice (`ChoiceButton`, `Toggles`, `Choices` with icons or in columns) | `control`, `text` | `control_hover` | `control_pressed` | as in joined | `control`, `text_muted` | as in joined |
| Tile, choice with a picture of colors | `control_pressed`, `text` | `control_hover` | `control` | `control`, `accent` ring inside, semibold; hover `control_hover`, pressed `control_pressed` | `control_pressed`, `text_muted` | `control`, `text_muted` ring inside, `text_muted`, semibold |
| Tab | no fill, `text_muted` | `surface_hover`, `text` | `surface`, `text` | `control`, `text`, semibold | - | - |
| Item of the bar with the devices | no fill, `text_muted` | `surface` | `control_pressed` | `control`, `text`, also under the mouse and pressed; regular weight, no stripe | - | - |
| Item of a menu | no fill, `text` | `control_hover` | `control_pressed` | semibold | `text_muted` | `text_muted`, semibold |
| Switch off | no fill, `control_outline`, thumb `text_muted` | `control_hover`, thumb `text` | `control_pressed`, thumb `text` | - | outline `line`, thumb `text_muted` | - |
| Switch on | `accent`, thumb `text_on_accent` | `accent_hover` | `accent_pressed` | - | - | `selected_disabled`, thumb `text_muted` |
| Primary button | `accent`, `text_on_accent` | `accent_hover` | `accent_pressed` | - | `control`, `text_muted` | - |
| Secondary button, field | no fill, `control_outline` | `control_hover` | `control_pressed` | field being typed in: outline `accent` | outline `line`, `text_muted` | - |
| Link | no fill, `text`, underlined | `control_hover` | `control_pressed` | - | `text_muted`, not underlined | - |
| Help button | no fill, `text_muted` | `control_hover`, `text` | `control_pressed` | open: `control`, `text` | - | - |
| Thumb and filled part of a slider or an equalizer | `accent` | thumb `accent_hover` | thumb `accent_pressed` | - | `mark_quiet` | - |
| Filled bars of `Steps` | `accent` | `accent_hover` | `accent_pressed` | - | `text_muted` | - |
| Key of a drawing (`PartTone::Plain`) | `control`, `text` | `control_hover` | `background` | picked key | `control`, `text_muted` | - |
| Quiet key (`PartTone::Dim`) | `surface` mixed with `control` by 0.4, `text_muted` | `control_hover` | `background` | picked key | the face of rest, `text_muted` | - |
| Key with a function | `key_assigned`, `text` | `key_assigned_hover` | `background` | picked key | `control`, `text_muted` | - |
| Picked key without a light | `accent`, `text_on_accent` | `accent_hover` | `accent_pressed` | - | - | `control`, `text_muted` outline inside |
| Key with a light | dark face tinted by the light | lighter face, `text_muted` outline inside | `background` | `focus` outline inside | face `control`, `text_muted` | `text_muted` outline inside |
| Light strip or ring of a drawing | its light | `text_muted` ring outside | - | `focus` ring outside | light faded | `text_muted` ring outside |
| `ColorSwatch` | the color with a `line` edge (`text_muted` where the card would hide it) | `text_muted` outline inside | as hover | smaller, `focus` ring outside, check mark | color faded | smaller, color faded, `text_muted` ring outside |
| Handle of a `GradientBar` | its color, white ring with a dark edge | and `text_muted` ring outside | - | and `focus` ring outside | faded, `text_muted` in place of the white | faded, and `text_muted` ring outside |

Rings and outlines are `focus_width` wide. A ring outside has a gap of the same
width: the gap of a swatch, handle or light strip is painted in `background`, or
the ring would melt into a white light. On a drawing all gaps are painted
first, then all rings, then all lights. A key with a light has its outline
inside its edge, without a gap, because keys lie too close for one. A color
field and its strip mark their color like a handle at rest.

The **keyboard focus** is a `focus` ring outside the element, with a gap that
shows what is behind; in joined choices the gap is `control_pressed`, so the
ring does not melt into the chosen value beside it; on a drawing it is
`surface`, and the ring lies outside every outline of the part; on a link it
lies around the face that the link has under the mouse; on an item of a menu it
lies inside the edge, because the items touch each other and nearly the outline.

Also: the rows of a `TimeLine` have bars in `text_muted`, `text` under the
mouse and `focus` when picked; the fill of a `ProgressBar` is flat,
`text_muted` or `warning`; the scroll bar is `text_muted` on a `track` under
the mouse.

## Shapes and sizes

- `radii.medium`: controls, tiles, banners and focus rings. `radii.large`:
  cards, items of the bar with the devices, popups and the badge on the taskbar.
  `radii.small`: values inside a trough, keys and other small parts.
  `radii.full`: round ends (tabs, progress bars, switches, tracks).
- Buttons, choices, tabs, fields and swatches are `control_height` high, with
  `control_padding` left and right of their text.
- Constants for the proportions of one widget stay in its file; a size that two
  widgets share is a token.

## Typography

Text is chosen by purpose with `TextRole`; sizes, weights and families are
tokens. `PageTitle` and `Display` use the display cut of the Windows font
(`Fonts::display`: "Segoe UI Variable Display"), every other role the text cut
(`Fonts::text`: "Segoe UI Variable Text"); where Windows has neither
(Windows 10), both are "Segoe UI". A style built by hand starts from a role, so
it keeps the family, and is measured and painted in it.

| Role | Where |
| ---- | ----- |
| `PageTitle` | the title in the head of a page: the device name, "Settings", "Devices" |
| `SectionTitle` | the semibold title at the top of a card (body size) |
| `CardTitle` | what the picked key does, at the top of its card |
| `Body` | normal text and values |
| `Muted` | explanations and notes, the state of a device beside its name |
| `Warning` | a short warning about the chosen value, next to a warning icon |
| `Caption` | the name and the state of a device in the bar (centred), group captions |
| `Display` | one large number, e.g. a DPI value in a tile |
| `Control`, `ControlSelected` | text inside buttons, choices and tabs (the selected one is semibold) |
| `Link` | clickable text: as neutral as other text, always underlined, with a face under the mouse like a button without a fill, `spacing.xs` wider than the text on each side |

A text that must stay on one line (a device name in the bar) is drawn
trimmed with an ellipsis (`Canvas::text_trimmed`); everything else wraps.

## Layout and spacing

- **Window**: the bar with the devices (`Sidebar`, `sidebar_width`) and
  the content panel. The page and the list in the bar
  scroll, each on its own (`Element::scrollable`): the mouse wheel moves the
  one under the pointer. The gallery page has no bar.
- **Head of a page**: the name of the device, "Settings" or "Devices" (`PageHead`), one
  line `head_height` high that stays in view while the page scrolls below it
  (`Element::under_head`). It begins and ends in line with the cards, and the wheel over it
  moves the page. After the name, `spacing.m` apart, stand the state in `Muted` and the
  badges; what belongs to the whole device (the profiles) stands at the right end. Where
  the room ends, the state gets an ellipsis first and then the name; the number of an equal
  name, the badges and the controls stay whole. A message never changes the head and never
  moves the tabs.
- **Two densities**: a part of the window whose height counts
  (`Element::tightens`) is roomy where all of it fits, and tight where it would be
  higher than its place; only below that it scrolls. Both have the same elements in
  the same order. Other gaps and paddings come from the theme
  (`Element::when_tight`).
- **Kept in view**: the chosen item of a list that scrolls
  (`Element::kept_in_view`) is in view, `spacing.xl` away from the ends, when the
  window opens or gets lower and when another one is chosen. Otherwise the list
  stays where the user scrolled it.
- **Popup beside**: a popup is above its owner, or below it without room there. In
  a narrow bar it is on the right with the tops in line (`Element::popup_beside`),
  so it covers no other item. It moves left or up to stay inside the window.
- **Menu**: a popup that takes clicks and keys (`Menu`, which uses
  `Element::popup_takes_input`). It is `spacing.s` below its button with their right
  edges in line, above it only without room below, and never leaves the window. It is
  `menu_min_width` to `popup_max_width` wide. Items are 36 high; the one in force is
  semibold, and a short note in `Caption` stands at the right, at least `spacing.xl` after
  the label. An item that can do nothing now is off, not hidden: the menu keeps its height
  and the others their places, and the note says why ("5 of 5"). A line parts groups. An
  item that asks shows the question in the menu, `popup_max_width` wide, in place of the
  items (`Menu::question`). The answer that changes nothing comes first and has the focus; the
  one that does it is a secondary button at the right of it. Its right end may lie where the
  item was, so a double click on the item must not reach it: `Menu::question` sees to that.
- **Scroll bar**: while something does not fit, a slim bar at its right edge
  shows that and where one is, and what goes on below ends in a soft fade.
  Every region gets both by itself. The bar is always seen then, not only under
  the mouse, and lies in the margin (`Element::scroll_at_edge` where the content comes
  close to the edge), so nothing moves when it comes or goes. It can be
  dragged, and a click beside the thumb scrolls by a page. It is no stop for
  the Tab key: the focus scrolls by itself.
- **Bar with the devices**: one `NavItem` per device, everything in it centred: its
  picture, its short name and its state, one short line each. Settings is at the bottom,
  with a glyph instead of a picture and without a state. The name is the short one of the
  model (`Device::short_name`), or the kind ("Mouse") where the driver tells none. Devices
  with the same name there get a number in the order of the bar, "Onionite (2)", which also
  stands after the whole name in the hint, in the title of the page and in a message about
  the device; the name is cut, never the number. What the bar has no room for is in the hint
  beside it, also where nothing is cut: the whole name, the connection and the battery (the
  last level while the device is away), then a line for each thing that needs attention.
  The names have regular weight, chosen or not, because they just fit. The pictures of the
  devices are outlines (`DevicePicture`), one for each kind, in the color of the name.
  The state is the first of these that applies (`bar_state` in `app.rs` alone decides it):

  | State | Text | Sign and tone |
  | ----- | ---- | ------------- |
  | the program of its vendor has it | "In use" | - |
  | it restarts | "Restarting" | - |
  | it is not connected | "Offline" | - |
  | it has a failure (see below) | "Error" | `BarTone::Danger`; while its battery is low, `BATTERY_LOW` before it, in `warning` |
  | its battery is low | "15%" | `BATTERY_LOW` before it, `BarTone::Warning` |
  | it charges | "85%" | `CHARGING` before it |
  | its battery is known | "85%" | - |
  | nothing of these | "Cable", "Wireless", "Bluetooth" | - |

  A device has a failure when a change the user asked for failed (also saving it into the
  device), or reading, restoring or taking control of it did; those three count as none
  while the device is only asleep or silent. It is kept while the device is away: "Error"
  returns with the device, and the message about it stays on the page all along.

  A muted microphone adds `MIC_OFF` after the text while the headset is connected. Each sign
  keeps its own color, whatever the color of the text. Texts and
  short names are at most 76 wide with their signs; a test in `mygearpanel-win` measures them.

  The bar is roomy, or tight in a low window (`nav_margin_tight`, `nav_gap_tight`,
  `nav_padding_tight`, no gap below the picture). Only where it does not fit tight
  either the list scrolls, while Settings stays in place; the chosen device is kept in view.
  Without devices the list has the item "Devices" ("Searching" at the start), which
  leads back to the main page.
- **Device page**: the device name (`PageTitle`), a muted line with the level
  of the battery, or with the connection where there is no battery ("not
  connected · last 85%" while the device is away); then the tabs, then the
  sections. A low battery stands there as a badge in place of the level, and a
  muted microphone as a badge beside it. The tab row
  appears only when the device has two or more tabs; a page with one tab has
  no row. A tab stands for the part of the device whose behaviour is changed there.
  "Device" comes last and is the same for every kind of device (`device_tab.rs`): who
  controls it, then what belongs to no part of it, such as the polling rate and the
  sleep time, then the backup. Every device has it, because its last card is always there:
  "Firmware and connection", with a row for the connection, one for where the settings are
  kept ("Settings", only for a device that stores them itself, and not while MyGearPanel
  controls it), then one for the version of the device and one for that of its receiver, as muted text. A
  version that is not known has no row and no explanation. One that was read stays while the
  device is away, and also on a connection that tells none (Bluetooth), with the same title.
  A device whose driver tells no version, and of which none is known, has the same card as
  "Connection and settings" if it has the row "Settings", else the card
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
  (`content_slack`), so the content does not move at once where a window gets a little wider.
- **Cards**: one column, all as wide as the content. A page of a device is
  put together in `device_page.rs` alone, from cards that are built with the helpers in
  `setting_rows.rs` (both in `crates/mygearpanel-app/src`), so all devices look the same.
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
  nothing now is not shown, except as an item of a menu; where buttons
  come and go, the one that is clicked again and again keeps its place.
  A button that asks for confirmation never has the confirming button at its
  own place: a double click must not answer the question. The exception is a
  menu, where the question keeps a double click away (`Menu::question`).
- **A drawing is the menu**: on the page of a keyboard one picks a key, the
  wheel or the lock on the drawing, and the one card below it belongs to the
  picked part: names in a column on the left, controls beside them. A part with
  a common sign (play, mute, a padlock) shows the glyph instead of its word; the
  word stands in the card below and is its accessible name. On a lit drawing
  what is on a key shines in the color of the key over a dark face, lightened
  as far as it needs to be read; a picked part has an outline (see [States](#states)), so its color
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
  `Xs` between lines of one text block and between the items of the bar; `S`
  between a title and its controls and between separate buttons of a choice; `M`
  between controls inside a card and between cards; `L` inside a card
  (padding) and between the tabs and the cards; `Xxl` and `Xl`
  for the page margin (the head brings the space above the page). Use the same step for the same job on every page.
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
| a ready color | `ColorSwatch`. One without a color to see has a sign and a name (`ColorSwatch::sign`: black is "Off"); `ColorSwatch::sample` only shows a color. A picked one gets smaller. A row of them stands `Space::Xs` apart, so nine fit in one half of a wide card |
| any color | `ColorField` (hue across, white at the top) with `ColorStrip` (full color to black) beside it; the field marks the color with a white ring with a dark edge, the strip with a handle across it, both filled with the color they point at. The device gets one change per drag |
| several colors that pass into each other | `GradientBar`: the blend itself, with an upright handle for each color, a little taller than the bar: a handle is for one direction, a ring for a field. A handle is dragged, a click between them adds a color there, and the card for one color below the bar changes it. For keys use the shared card `KeysCard` in `blend_card.rs`, which has the choice between one color and a blend, ready themes and directions. A theme or a direction is marked only while the keys show it |
| an exact color as its code, `#rrggbb` | `HexField` |
| more tiles than three rows | the first three rows and a button below them that shows all, with a filter by the sign on the tiles and a search by the name in one row above, as for the effects of a keyboard (`EffectsBox` in `effects_box.rs`). Only the page scrolls, never a box inside it: such a box catches the wheel. The chosen tile is always among the first rows. While only they are shown the filter moves nothing below, and all of it starts anew when the page, tab or device changes |
| a short text to search for | `TextField` with a sign before the text and a hint while it is empty. It works with every letter; Escape or its cross empties it |
| picking parts of a drawing, such as the keys of a keyboard | `PartMap`; a click, a dragged frame or the arrow keys pick. A part under the mouse shows it; it is painted again only when another part gets there. `PartTone` and `MapSign` make it a map of what the parts do |
| what a small screen of dots on a device shows | `PixelScreen` |
| a value from a range | `Slider` plus `NumberField` for the exact value. Its thumb is a dot in a ring; between them the card is seen, because the track ends at the ring |
| an exact time in milliseconds, for which a slider is too coarse | `NumberField` alone with the unit in it, beside its name |
| one of a few levels whose number says nothing to the user, such as how fast an effect moves | `Steps`: rising bars, filled up to the chosen one; none is filled while the level is not known (`Steps::chosen`) |
| the bands of an equalizer | `Equalizer`; its values are in the unit of the card title |
| on or off | `Switch` |
| an action | `Button` (one filled primary per card at most; others secondary) |
| a problem that concerns the whole app (another program is running, a file was not saved), or a device | `Banner`, below the tabs (below the head where there are none), with a way to dismiss it: the tabs never move. Also above the cards of a device that is not connected. `Banner::note` is the calm one, without a warning sign, for what is usual: a wireless keyboard that sleeps, or one that does not tell its color. `Banner::button` gives it the one thing to do about it as a filled button, e.g. "Turn on". A failure of a device (see [Layout and spacing](#layout-and-spacing)) shows on the page of that device alone, so it moves nothing on the others (the bar says "Error" on every page while that device is connected); the one of a device that left shows, with its name, on the pages of all devices and on the page without devices |
| actions that are seldom needed, or a choice that has no room as joined values | `Menu` with a `MenuItem` for each, on `Button::square` with `MORE`, or on a button that names what is in force, with an arrow (`Button::chevron`) |
| pages of one device | `Tabs`, hidden below two |
| moving between devices and Settings | `NavItem` in the `Sidebar`, the bar at the left |
| what the page is about, its state and the controls of the whole device | `PageHead`, given to `Element::under_head` |
| a small sign of what kind a device is | `DevicePicture`; the glyphs of devices are for the taskbar and for text |
| a group of related controls | `Card` with a title |
| a level over time, such as that of a battery | `LevelChart`: the line in use has the accent color, a charge is green with a bolt, a time without use thin, grey and without an area below it, and below the low level it is red; nothing is drawn where nobody knows. What is expected after "Now" is a dashed grey line. The mouse shows the time and the level; dragging moves the chart in time, Ctrl and the wheel (or plus and minus) zoom it. Once it shows another time than the usual one, the period and a "Now" button stand beside the ranges |
| what is held one after another, such as the keys of a macro | `TimeLine`: a row for each key in the order of first use, a bar from down to up, the whole length below. The names stand in the column of the names of a card, the time in that of its controls. It always has the height of five rows, also while it is empty; the last row stands for all keys beyond them, in a quieter color. With `TimeLine::on_pick` a click or the arrow keys pick a bar, which turns white and gets a ring (only above and below while another bar of the row is so near that the ring would hide it); what can be changed of it stands below, in a place that is always kept free. During a replay (`Element::replay`) a line moves through it. Both show what was recorded, also of a macro that keeps its keys down until it is pressed again |
| which of two keys works, now and in an example | `PairScene`: two big keys and a ball on a line below them, which rolls to the one that works; one line says the same in words. It shows what arrives from the keyboard, so it needs no message of the app. The key that works is filled with the accent color, held or in the example; one that is held in vain is only a little lighter |
| one measured value | `StatTile`, `ProgressBar`, `RingGauge`. A bar that shows how much room is taken has the warning color (`ProgressBar::warning`) while something does not fit, and a line beside it says what helps |
| a state that needs attention but is no failure (the microphone is muted, the battery is low) | `Badge`, beside the title with `Card::badge`, or beside the name of the device with `PageHead::badge`: `Badge::warning`, filled with `warning`, without a sign, for a low battery; `Badge::quiet`, a sign in `warning` on `control`, for what else there is (the microphone is muted). When it matters on every page, also a sign in the bar with the devices: `BarState::sign` before the state for what the state is about (the battery is low, with `BarTone::Warning`), `BarState::warning_sign_before` there for a warning that the text does not tell (the battery is low beside "Error"), `BarState::warning_sign` after it for something else (the microphone is muted) |
| a state that only the device can change (Snap Tap is on or off) | `Icon` and `Label` at the end of the row of the title, without a background, so that nobody takes it for a switch; the line below says which key changes it |
| the explanation of a card or a tile | `HelpButton`, with `Card::help` or `Tile::help` |
| a glyph next to text | `Icon` |
| a key named in a line, or keys pressed together | `KeyCaps` |
| one device's battery level on the taskbar | `BatteryBadge` |

If nothing fits, make a new widget with a gallery entry (see CONTRIBUTING),
not a one-off drawing in the app. A device that is not connected still shows
its page, with the controls disabled and a note why.

## Accessibility

- Text contrast is at least 4.5:1 (WCAG AA) on every surface it appears on,
  and the outline or mark that tells a control or its state is at least 3:1
  against what is round it. The theme tests hold the pairs that they list to
  these; a new token, or a token on a new surface, is added to their lists.
  Below 3:1: what only a disabled control shows (`line`, and `mark_quiet` on
  `track`, which the tests hold to 2.3:1); `control_outline` on
  `control_hover`, where the face shows the state; `mark_quiet` on
  `control_hover`, a tile under the mouse (2.8:1); and `key_assigned`, which
  is close to `control` and whose sign carries the meaning. Never put `danger`
  text on `control_hover`, or `text_muted` text on `track`.
- Everything that can be clicked can be reached with the keyboard: Tab and
  Shift+Tab move between the items of the bar, choices, tabs and buttons, Enter or
  Space activates. Arrow keys adjust sliders and move on a color field and
  strip (the strip also takes the Page keys), Up and Down step a number
  field; a held key goes on, except for a value whose every change costs the
  device something (`once_per_press`). In a text field Escape empties it first
  and leaves it when it is empty. The focused element shows the `focus`
  ring; after a click on something to pick on (a drawing, a color field or strip) only
  once a key is pressed. It keeps the focus when the page changes around it; when the element
  itself goes away, no other element gets the focus, except in a menu. Choices and tabs take no arrow keys: each
  button or tab is a stop of its own. The signs that explain tiles are no stops,
  except that of the chosen one: the right arrow key goes from a tile to its sign, the
  left one back. A menu that a key opened has the focus at once, on the item in force or the
  first that is on; one opened by the mouse gets it with the first arrow key. Up, Down, Home and End
  move on past what is off, Enter or Space clicks, Escape closes it and the button has
  the focus again. Tab closes it too and goes on from the button. A held Enter or
  Space clicks nothing in a menu, and a held Escape counts once everywhere. In a question
  Left and Right move between the answers as Up and Down do; in a list of items they do
  nothing. A `PartMap` to pick on is one stop: the arrow
  keys move inside it, Space picks and Escape drops the selection.
- Meaning is never carried by color alone (see [Colors](#colors)).

## Wording

- Short and factual: "Could not change the polling rate. The device did not
  answer in time." No exclamation marks, no jokes, no "please".
- One term per concept, everywhere: the same words in the page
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
corners of `radii.large`. The badge itself is
the battery: a see-through fill grows from the left edge with the level, under
the device glyph on the left and the right-aligned percent. Nothing bright
marks the end of the fill, because it would cross the text. It shows only the
battery, no name; the name and level are in the widget's native tooltip on
hover.
States: normal, a `taskbar_level` fill; low (not charging, percent at or below the level
the user chose for the device, at first `LOW_BATTERY_PERCENT`), danger fill and percent; charging, success fill and
bolt; not connected, no fill and no bolt, the glyph and the last percent muted,
never red.

## Values

Every color token (`RRGGBB`, or `RRGGBBAA` with an opacity) and every size of
the look, in DIPs. A change in `theme.rs` changes its row here.

| Token | Value |
| ----- | ----- |
| `background` | `181B1F` |
| `surface` | `25292E` |
| `surface_hover` | `2D3238` |
| `control` | `343A41` |
| `control_hover` | `3E454D` |
| `control_pressed` | `2B3036` |
| `control_outline` | `838D98` |
| `line` | `4A525B` |
| `text` | `F1F3F5` |
| `text_muted` | `B4BCC5` |
| `text_on_accent` | `1A1D21` |
| `accent` | `E3E7EB` |
| `accent_hover` | `F4F6F8` |
| `accent_pressed` | `C3CAD1` |
| `selected_disabled` | `4A525B` |
| `key_assigned` | `4A525B` |
| `key_assigned_hover` | `5C656F` |
| `success` | `7CCB5C` |
| `warning` | `F0B840` |
| `danger` | `FF8078` |
| `failure_surface` | `483639` |
| `track` | `4A525B` |
| `scroll_bar` | `7F8994` |
| `focus` | `FFFFFF` |
| `mark_quiet` | `838D98` |
| `taskbar_level` | `2BC4C4` |
| `spacing.xs` | `4` |
| `spacing.s` | `8` |
| `spacing.m` | `12` |
| `spacing.l` | `16` |
| `spacing.xl` | `24` |
| `spacing.xxl` | `32` |
| `radii.small` | `4` |
| `radii.medium` | `6` |
| `radii.large` | `8` |
| `radii.full` | `1000` |
| `font_sizes.caption` | `12` |
| `font_sizes.body` | `14` |
| `font_sizes.card_title` | `16` |
| `font_sizes.page_title` | `20` |
| `font_sizes.display` | `28` |
| `metrics.border_width` | `1` |
| `metrics.focus_width` | `2` |
| `metrics.trough_room` | `2` |
| `metrics.control_height` | `32` |
| `metrics.control_padding` | `14` |
| `metrics.head_height` | `56` |
| `metrics.menu_min_width` | `200` |
| `metrics.sidebar_width` | `88` |
| `metrics.nav_margin_tight` | `6` |
| `metrics.nav_gap_tight` | `2` |
| `metrics.nav_padding_tight` | `3` |
| `metrics.nav_picture_height` | `26` |
| `metrics.nav_picture_width` | `26` |
| `metrics.nav_keyboard_width` | `34` |
| `metrics.picture_line` | `1.6` |
| `metrics.progress_height` | `6` |
| `metrics.slider_track` | `4` |
| `metrics.slider_thumb` | `18` |
| `metrics.slider_dot` | `10` |
| `metrics.slider_gap` | `4` |
| `metrics.slider_ring` | `1.5` |
| `metrics.ring_width` | `6` |
| `metrics.icon_size_small` | `14` |
| `metrics.icon_size` | `16` |
| `metrics.icon_size_large` | `20` |
| `metrics.ring_diameter` | `64` |
| `metrics.switch_width` | `40` |
| `metrics.switch_height` | `20` |
| `metrics.scroll_bar_width` | `6` |
| `metrics.scroll_bar_width_active` | `8` |
| `metrics.scroll_bar_area` | `12` |
| `metrics.scroll_thumb_min` | `40` |
