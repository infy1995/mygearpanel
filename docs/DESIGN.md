# Design system

> For: people and agents who add or change UI. Contains: the look and layout rules, what each color and text role is for, states, sizes, accessibility, wording and the values of the tokens. Which widget to take and how to build a page: [BUILDING_A_PAGE.md](BUILDING_A_PAGE.md).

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
- the name of the device, its drawing and its tabs, which stay, and one panel on a slightly lighter
  surface with one column of groups, each under its semibold title; only the panel scrolls;
- all devices at once on "Desk": large drawings on the window, each with one setting, no cards;
- Settings: one column of groups on the window; the page without a device: one drawing and
  what to do, in the middle of the window, no cards;
- the values of a choice joined into one control; tabs glued to the panel whose content
  they switch;
- neutral surfaces and controls, with a nearly white accent for what is chosen.
  Strong color belongs to the devices and to success, warning and failure.

A page or a widget looks finished, not only correct: one main visual, icons where a
common sign exists, a live preview instead of words, only the options that apply, and
the same group, order and words as on every other device. Look at its screenshot
critically before you call it done.

What we avoid, so the app does not look like other tools:

- device pills along the top of the window;
- a header with a ring gauge and a big name with the percentage on the right;
- tabs underlined with a line: a tab is a piece of its panel, not a word with a mark;
- cards on the page of a device, cards with a thin border, and two columns of them.

Show less, not more: one idea per group, no ornament, no second accent color.

## Colors

There is one theme, dark. Colors are roles in `Colors`; pick by meaning, never by
look. Which of them a
control has in which state is in [States](#states).

| Purpose | Token | Use for |
| ------- | ----- | ------- |
| Surfaces | `background` | the window, also behind the bar with the devices: the two are one, without a line between them |
| | `surface`, `surface_hover` | the panel with the options of a device and the open tab; `surface_hover`: a clickable `Card` under the mouse. Only a popup lies above the page: `control` with a thin `text_muted` outline |
| | `drawing_ground` | the body of a drawing of a device, darker than the window, with a `line` outline; what a drawing leaves free between and beside its parts |
| | `drawing_shell`, `drawing_raised` | `drawing_shell` also: the ground around a drawing that is one button, under the mouse; a drawing made of shapes (`ShapeMap`): the shell of the device below, where nothing is clicked; the light end of what carries the rest (`Frame`) and of a small button that cannot be set (`Quiet`) |
| Controls | `control`, `control_hover`, `control_pressed` | what the user operates on the panel or the window. `control` also: a `Banner` that is a note or a warning, the bubble of a chart, the cap of a key in a line. `control_pressed` also: the trough of joined choices, of a `ProgressBar` and of the rows of a `TimeLine` |
| | `control_outline` | the outline of a control without a fill |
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
| Tab | no fill, `text_muted` | no fill, `text` | `surface`, `text` | `surface`, `text`, semibold, no gap to the panel | - | - |
| Item of the bar with the devices | no fill, `text_muted` | `surface` | `control_pressed` | `control`, `text`, also under the mouse and pressed; regular weight, no stripe | - | - |
| Drawing that is one button (`DrawingButton`) | no fill | `drawing_shell`, `spacing.s` around the drawing, `radii.large` | as hover | - | the drawing disabled, the button stays | - |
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
| Quiet key (`PartTone::Dim`) | `drawing_ground` mixed with `control` by 0.62, `text_muted` | `control_hover` | `background` | picked key | the face of rest, `text_muted` | - |
| Key with a function | `key_assigned`, `text` | `key_assigned_hover` | `background` | picked key | `control`, `text_muted` | - |
| Picked key without a light | `accent`, `text_on_accent` | `accent_hover` | `accent_pressed` | - | - | `control`, `text_muted` outline inside |
| Key with a light | `drawing_ground` mixed with `control` by 0.62, tinted by the light, no channel darker than without | lighter face, `text_muted` outline inside | `background` | `focus` outline inside | face `control`, `text_muted` | `text_muted` outline inside |
| Key with a light on a drawing narrower than `drawing_min_width` | its light; `control` where that is off | - | - | - | face `control` | - |
| Light strip or ring of a drawing | its light | `text_muted` ring outside | - | `focus` ring outside | light faded | `text_muted` ring outside |
| Large part of a `ShapeMap` (`ShapeLook::Part`, `Frame`) | `Part` `line` passing into `control`; `Frame` `drawing_raised` into `surface` | `line`, `text_muted` outline | - | - | `surface` | - |
| Wheel or small button of a `ShapeMap` (`ShapeLook::Raised`) | `mark_quiet` passing into `line` | `mark_quiet`, `text_muted` outline | - | - | `surface`, `line` outline if it is a part | - |
| Part of a `ShapeMap` that warns | `control`, `warning` outline | `control_hover`, `warning` outline | - | - | as without the warning | - |
| Row or number of a `ShapeMap` | no fill, `text` | `control_hover` | - | - | `text_muted` | - |
| The rest of a `ShapeMap`, the same under the mouse | `Body` `surface` passing into `drawing_ground`; `Shell` `control` into `drawing_shell`; `Cushion` `control` into `drawing_ground`; `Rim` `text_muted` into `line`; `Quiet` `drawing_raised` into `control`, `drawing_ground` outline of twice the width; `Groove` `drawing_ground` | - | - | - | `Body`, `Groove` `drawing_ground`; `Shell`, `Quiet` `surface`; `Cushion` `drawing_ground`, `line` outline; `Rim` `line` | - |
| `ColorSwatch` | the color with a `line` edge (`text_muted` where the ground would hide it) | `text_muted` outline inside | as hover | smaller, `focus` ring outside, check mark | color faded | smaller, color faded, `text_muted` ring outside |
| Handle of a `GradientBar` | its color, white ring with a dark edge | and `text_muted` ring outside | - | and `focus` ring outside | faded, `text_muted` in place of the white | faded, and `text_muted` ring outside |

Rings and outlines are `focus_width` wide. A ring outside has a gap of the same
width: the gap of a swatch or handle is painted in `background`, of a light strip
on a drawing in `drawing_ground`, or the ring would melt into a white light. On a
drawing all gaps are painted first, then all rings, then all lights. A key with a
light has its outline inside its edge, without a gap, because keys lie too close
for one. A color field and its strip mark their color like a handle at rest.

The **keyboard focus** is a `focus` ring outside the element, with a gap that
shows what is behind; in joined choices the gap is `control_pressed`, so the
ring does not melt into the chosen value beside it; on a drawing it is
`drawing_ground`, and the ring lies outside every outline of the part; on a link it
lies around the face that the link has under the mouse; on an item of a menu it
lies inside the edge, because the items touch each other and nearly the outline. On a tab
that is glued to a panel it lies inside the edge too: outside it would cover the tab beside
it and cross the joint with the panel.

Also: the rows of a `TimeLine` have bars in `text_muted`, `text` under the
mouse and `focus` when picked; the fill of a `ProgressBar` is flat,
`text_muted` or `warning`; the scroll bar is `text_muted` on a `track` under
the mouse.

## Shapes and sizes

- `radii.medium`: controls, tiles, banners and focus rings (but that of a tab,
  which has the shape of the tab). `radii.large`: items of the bar with
  the devices, popups and the badge on the taskbar. `radii.drawing`: the body of a
  drawing. `radii.small`: values inside a trough, keys and other small parts. A tab
  is round with `radii.large` at the top and straight down to the panel.
  `radii.full`: round ends (progress bars, switches, tracks, the volume roller of a
  drawing).
- Buttons, choices, fields and swatches are `control_height` high, with
  `control_padding` left and right of their text. Tabs are `tab_height`
  high with `tab_padding`, `tab_gap` apart. So the text of the first tab stands over the
  content of the panel.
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
| `PageTitle` | the title in the head of a page: the device name, "Settings", "Desk"; what the page without a device says |
| `SectionTitle` | the semibold title of a group (body size) |
| `Heading` | what the picked key does, at the top of its group |
| `Body` | normal text and values |
| `Muted` | explanations and notes, the state of a device beside its name |
| `Warning` | a short warning about the chosen value, next to a warning icon |
| `Caption` | the name and the state of a device in the bar (centred), group captions |
| `Display` | one large number: the outlook of the Battery tab, the sensitivity on the drawing of a mouse |
| `Control`, `ControlSelected` | text inside buttons, choices and tabs (the selected one is semibold) |
| `Link` | clickable text: as neutral as other text, always underlined, with a face under the mouse like a button without a fill, `spacing.xs` wider than the text on each side |

A text that must stay on one line (a device name in the bar) is drawn
trimmed with an ellipsis (`Canvas::text_trimmed`); everything else wraps.

## Layout and spacing

- **Window**: the bar with the devices (`Sidebar`, `sidebar_width`) and
  the content panel. The page and the list in the bar
  scroll, each on its own (`Element::scrollable`): the mouse wheel moves the
  one under the pointer. The gallery page has no bar.
  Another device, another tab and Settings open at their top, also when a message
  brings them (the open device went away); on "Keys" also another picked key and another
  layer, so the key and what it does are in view after every pick. A test of the keys opens at
  the top too. A choice, another size of
  the window and a message that changes none of these leave the page where it is
  (`Element::scroll_name`).
- **Head of a page**: the name of the device, "Settings" or "Desk" (`PageHead`), one
  line `head_height` high that stays in view while the page scrolls below it.
  On the page of a device it is a part of the workbench (see below); on another one it
  begins in line with the content below it and ends with it (`Element::under_head`; in the
  settings `spacing.m` after it). The wheel over it moves the page. After the name,
  `spacing.m` apart, stand the state in `Muted` and the badges; what belongs to the
  whole device (the square "Undo" of a simple setting, whose place is always kept on a device
  with such a setting, then the profiles) stands at the right end. Where the room ends, the
  state gets an ellipsis first and then the name; the number of an equal name, the badges and
  the controls stay whole. A message never changes the head and never moves the tabs.
- **"Undo"** of a simple setting (`setting_undo.rs`): on every tab of a device with such a
  setting. Its hint names the setting and the old value, on "Desk" also the device. It goes
  with another tab, device, page or profile, when the old value is set by hand, and while the
  device is away. It follows the value that the page shows, also one that the device has not
  reported yet. Changes of one setting in a row go back together; a DPI level that is chosen,
  added or removed, and axes that are split or joined, go back alone. The colors of keys have their own "Undo", on the tab "Lighting" alone.
- **Two densities**: a part of the window whose height counts
  (`Element::tightens`) is roomy where all of it fits, and tight where it would be
  higher than its place; only below that it scrolls. Both have the same elements in
  the same order. Other gaps and paddings come from the theme
  (`Element::when_tight`).
- **Kept in view**: the chosen item of a list that scrolls
  (`Element::kept_in_view`) is in view, `spacing.xl` away from the ends, when the
  window opens, when the list gets lower and when another one is chosen. Otherwise it
  stays where the user scrolled it. While a key is chosen on the drawing, the line that
  says so is kept in view instead, and after a test of the keys its result, until the next pick.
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
  shows that and where one is, and what goes on below ends in a soft fade to the
  tone of the ground (`Element::scroll_on_surface` where the region lies on a surface).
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
  devices are outlines (`DevicePicture`), one for each kind, in the color of the name. While
  the list scrolls, a name that would reach the scroll bar ends `spacing.xs` earlier.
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
  The first item, "Desk" with a house, leads to the page with all devices and is always there,
  also without devices, so nothing moves when one comes.
- **Device page**: the head, the drawing of the device, the tabs and the panel with the options
  ([parts](BUILDING_A_PAGE.md#frame-of-a-page)). The state beside the name is the
  level of the battery, or the connection where there is no battery ("not
  connected · last 85%" while the device is away). A wireless keyboard or mouse or a headset that
  does not answer, which happens many times a day, says so there with what helps ("Not answering ·
  last 36% · press any key") and has the whole reason behind a help button right after it
  (`PageHead::help`), so nothing below the head moves when it falls asleep or wakes. Where
  the room ends the level goes first, then what helps (`PageHead::shorter`). A low battery stands there as a
  badge in place of the level (filled, without a sign), and a muted microphone, like other
  things to know, as a sign in the warning color beside it. The tab row
  appears only when the device has two or more tabs; a page with one tab has
  no row. A tab stands for the part of the device whose behaviour is changed there. How
  strictly a keyboard filters double presses belongs to its keys: it is the last group on
  "Keys", whose title says that it is for the whole keyboard, and is not there on the layer
  with Fn. Right above it is the test of the keys, on every keyboard with a known layout,
  and it too is not there on the layer with Fn.
  "Device" comes last and is the same for every kind of device (`device_tab.rs`): where its
  settings come from, if it has both ways ("Settings source", MyGearPanel first), then what belongs to no part of it, such as the polling rate and the
  sleep time, then the backup. Every device has it, because its last group is always there:
  "Firmware and connection", with a row for the connection, one for where the settings are
  kept ("Settings", only for a device that stores them itself, and not while MyGearPanel
  controls it), then one for the version of the device and one for that of its receiver, as muted text. A
  version that is not known has no row and no explanation. One that was read stays while the
  device is away, and also on a connection that tells none (Bluetooth), with the same title.
  A device whose driver tells no version, and of which none is known, has the same group as
  "Connection and settings" if it has the row "Settings", else the group
  "Connection": the title and the value alone, without the name of a row. The order of the
  tabs and the tab of every setting are in `device_tabs.rs` alone.
- **Number of tabs**: a device has at most five tabs, and all of them fit the smallest window
  in every language. A new setting goes on the tab of its subject; the row never scrolls,
  shrinks or gets a "more" menu.
- **A drawing and its options** (`Element::workbench`, the page of every device): the head,
  the drawing of the device, the tabs and one panel with the options. Only the options
  scroll. `arrange` in `mygearpanel-ui/src/arrange.rs` places them, by the room and the shape
  of the drawing, never by the device. A wide drawing (its height is below half of its
  width) stands beside the options where they leave it `drawing_width_beside`, in a window
  lower than `drawing_low_window` from `drawing_width_beside_low` on, else above them. A tall
  drawing always stands beside them and gets the whole width of its place, in which it puts
  itself in the middle; what its texts need beside it (`DrawingRoom::beside`) is always kept,
  also without them, so it never changes its size. At one height that changes at most once over the width.
  The options beside it are `options_width` wide (`options_width_narrow` in a window narrower
  than `options_narrow_below`, `options_width_wide` from `options_wide_from` on, where the
  drawing still gets `drawing_width_beside`). A wide drawing is at most `drawing_max_width`
  wide. Above the options it takes at most `drawing_height_share` of the height of the window,
  but is never narrower than `drawing_min_width`; the other limits of a tall one are in
  `arrange.rs`. Without a drawing the
  panel stands alone in the middle, at most `options_max_width` wide, at one place for all
  tabs and all such devices. Without tabs the panel
  begins where they would, so no empty row is left. The name, the drawing
  and the tabs below it begin in one line, `spacing.m` from the left edge; beside the drawing
  the tabs begin as far from the edge of the panel. The panel is `surface` without a radius
  and reaches the lower edge of the window; inside it are `panel_top`, `spacing.xl` at the
  sides and `panel_end`.
- **The page with all devices** ("Desk", `home_page.rs`) opens at the start when several
  devices are found ([ARCHITECTURE.md](ARCHITECTURE.md) says when). Each device has its drawing
  and the setting that is changed most:
  the DPI levels of a mouse, noise cancellation of a headset or else its volume limiter, the
  brightness of a keyboard. One without it has no other in its place. A device that is away
  has its drawing off and the last value disabled. A failed change switches nothing off: it is in
  the words of the bar, and the page of the device says more. Keyboards come first, then mice,
  then headsets, each kind in the order of the bar. A keyboard with an unknown layout has a large
  glyph on an empty body. Escape in the settings goes back to the page they were opened
  from. "Undo" stands at the end of the head, as on the page of a device.
- **Several devices at once** (`Element::desk`): the drawings of all devices have one height,
  the largest with which they fit in one row, or in rows of keyboards and of everything else;
  where both are equally large, one row. `desk` in `arrange.rs` holds the limits. Below the
  lowest drawings the page scrolls. Keyboards are equally wide, and a lower one stands in the
  middle of the height. Below a drawing, `spacing.s` apart, are a line with the name and the
  state (`DeviceLine`) and one control. Devices are `spacing.xxl` apart, rows `spacing.xl`.
  The rows begin in one line; the group stands in the middle, with most of the free height
  below it. A drawing is one button: nothing in it is clicked on its own, and one made of shapes has
  no texts.
- **Groups on the panel** (`Group` in `Groups`): a page of a device is put together in
  `device_page.rs` alone, from groups that are built with the helpers in `setting_rows.rs`
  (both in `crates/mygearpanel-app/src`), so all devices look the same. The panel has no cards.
  A group is its title in `SectionTitle`, `spacing.s` above its controls at every width, the
  help button after the title and, at the right end of that line, a note in `Muted` and a
  badge; `spacing.s` between its controls. The line is as high as the help button, with or
  without one, so nothing below it moves when one comes. A `Switch` may take the place of
  the title. Groups are `group_gap` apart, whatever is in them, so nothing jumps
  when a switch gets an option below it. A group is at most `content_max_width` wide. Its rows have
  `spacing.s` between them, so a row with a control 32 high and the gap after it
  take 40. Short rows (`short_rows` in `setting_rows.rs`) stand in two columns, `spacing.xxl`
  apart, where the group is as wide as it can be.
- **The field that picks a color** stands in the right half of the options of the lights
  (`halves` in `setting_rows.rs`), beside what is chosen with the mouse on the left: the
  pictures and the direction, or how an effect moves. The halves are `spacing.xxl` apart and
  begin in one line. Where one would be narrower than `half_min_width`, so always beside the
  drawing, the right one stands below the left. The bar of a blend and the choice of the color
  of an effect stand above the field. Beside the field and its strip is a column of numbers
  (`color_numbers_width`), the field takes the rest. Below it, in one line without a name, the
  ready colors, then the colors used last, whose place is kept while there are none. An effect
  that has no colors, or nothing to set but its colors, has no halves: what it has takes the
  whole width.
- **A banner in the panel** (`Banner::in_panel`) has the fill of its tone and
  `radii.medium`, 10 inside above and below and `spacing.m` at the sides, 20 below it, and
  is at most `content_max_width` wide. Its action stands beside the text; where the text
  would get narrower than 180, below it, `spacing.s` apart.
- **A notice about the device** is for what is rare and needs the user: the cable or the
  receiver is missing, or the settings cannot be changed on Bluetooth. It takes one line in the
  smallest window, so the first control stays in view: what is wrong and what helps. One that the
  user can dismiss or answer, and one with a button that changes where the settings come from,
  may take two. There is never more than one of these notices.
- **Wide windows**: the content stops growing and stands in the middle of the room beside the
  bar; what is beside it stays empty. A device stops by the rules of its workbench.
- **Settings**: groups (`Group` in `Groups`) on `background`, without a panel, in a column
  `settings_width` wide with `spacing.m` before them and `spacing.xl` after, so 564 inside;
  `spacing.xs` above them and `spacing.xl` below. The head and the groups stand at the left
  while the room beside the bar is at most `settings_start_up_to` wide, and in the middle of a
  wider one (`Element::content_at_start`).
- **The page without a device**: a plug (`PlugPicture`), what to do, a hint and the button
  that opens the list of devices, centred, without a card. While the search runs, its text stands
  where the title will, and there is no hint and no button; nothing moves when it ends.
- **Cards**: `Card` is only a part of `StatTile`; no page uses either.
- **Inside a group**: the title (with the unit, "Polling rate (Hz)"), the
  controls. A choice goes *below* its name, or beside it (`named_row`) in a group with
  several of them. A `Switch` has its
  name on the left and the track at the right edge; as the only setting of a
  group it takes the place of the title (`Group::switch`). A `Slider` has its name on
  the left (`slider_row`) and its value in a field on the right. The name
  in such a row is `text_muted` while nothing of its control can be changed. The current
  value is not repeated in the title.
- **A row** (`Element::named`, which `named_row` uses) is a name,
  `row_label_width` wide (`row_label_width_narrow` in the editor of a macro and for "Last
  used" under a color field, whose controls need the room), with its control `spacing.m` after it. A control that is wider by
  itself than what is left stands below the name, `spacing.xs` apart, over the whole width,
  with `spacing.xs` free under it, so the next name does not look like its own;
  only what does not fit there either goes on in a next line, if it wraps by itself (as
  choices do). A plain row of swatches or buttons does not. A control that fills the row
  (a slider, a text beside its buttons) takes what is left and stays beside the name. This
  follows from the width alone and keeps the controls the same ones, so the focus and an
  open explanation outlive a resize.
- **What a picked key does**: its name and sign, then the kinds of work as `Tiles`, four in a
  row and eight where each gets `kind_tile_width`; their names are never cut. Below them only
  what belongs to the chosen kind, in the same order and with the same names on every keyboard:
  less before more (quieter, louder; dimmer, brighter), previous before next. A wheel that is
  turned shows what it can do as the same tiles, four in a row and seven where each gets
  `wheel_tile_width`. With nothing picked the hint stands at the top of the group.
- **Only what applies**: a group shows the controls that belong to what is
  chosen now, never greyed out ones for something else (the options of a
  lighting effect, the kinds of work of a key). It is as high as what it shows and
  keeps no room for another choice: the drawing and the tabs stand still whatever the
  options do, and what is chosen changes only what is below it. The room of the tallest
  content is kept only where something changes in place under the user's eyes or pointer: the
  hint on "Keys", the line of the switch on "Snap Tap" and the rows to come while a new pair
  is chosen, the sleep time, the picked press, the recording of a macro and the test of the
  keys. Inside one row
  the place is kept (`Element::room_for`, `Element::only_place`), so a text or a button that
  comes moves nothing. Only what went wrong gets no room kept: its text may make the row higher, and the
  button beside it stays where it is (the row that saves a macro). A button that can do
  nothing now is not shown, except as an item of a menu; some stay and are off: "Clear own
  keys", "Save in the keyboard" while it cannot save, an update button while it works, and
  a control of a device that is away, and the buttons that add and
  remove a DPI level. Where buttons come and go, the one that is clicked again and again keeps its place.
  A button that asks for confirmation never has the confirming button at its
  own place: a double click must not answer the question. The exception is a
  menu, where the question keeps a double click away (`Menu::question`).
- **The DPI levels of a mouse** (`levels_row` in `mouse_page.rs`): one to five, in rising order,
  one of them always in use. The slider, the fields and the switch for X and Y change that one
  alone. The buttons that add and remove a level stay at the right end of the first line, also
  where long levels (five digits, two axes) take two lines.
  Adding is off with five levels and its hint says why; removing is off with one.
- **The body of a drawing**: the parts lie on a body of `drawing_ground`
  (`PartMap::body`), as wide as the drawing. It reaches 45 units of the layout (a
  letter key is 100) beyond the keys, on a keyboard with lights on its edge 20
  beyond those. Units, not DIPs, so a drawing has one proportion at every width.
  The focus ring of a light on the edge is drawn closer to it, to stay on the body.
- **The volume roller** of a keyboard has round ends and is else like a key: face,
  outlines and dot; it is picked by that shape, and the drawings of lights show it
  as a quiet outline of the same shape. Its sign (the speaker) is left out where it
  does not fit whole; it is never shrunk or cut (`MapPart::round_ends`).
- **Labels** on the keys of a drawing are at least `label_min_size`. A word of more
  than three letters that has a shorter word stands only with 3 free at each side of
  its key; the short forms and every other label need 1. Where the
  label does not fit into its key at that size, a shorter form stands there, step
  by step ("Home", "Hom", "Hm"; "Num", "Nm"; "PgUp", "PgU"; "PgDn", "PgD"; "Menu",
  its sign), and where none fits the key has its light and face alone
  (`MapPart::shorter`). The forms are in the layouts. A key that does the work of
  another one shows that key's forms ("Spc", "Ent", "Shf"), and a sign of its
  work where none fits (`MapPart::or_icon`): it is never empty. A keyboard drawn
  narrower than `drawing_min_width`, as on the page with all devices, has no labels and
  signs at all, also on its logo and its screen: each lit key is filled with its full
  light, and one without a light stays `control`.
- **The name of a key**: on a drawing whose parts are picked, the part under the
  mouse shows its full name (`MapPart::titled`), in words and not as the sign or
  short form on it ("Page Up", "Up arrow"), in `Caption` on `control` with a thin
  `text_muted` outline, above the part, or below it where there is no room, always
  inside the drawing. It is painted by the drawing itself, not a popup, and is gone
  while a frame is drawn. A name that already stands on the part is not shown, and
  a drawing without choices shows no names.
- **The drawing of a keyboard** with a known layout is on every tab, so nothing jumps when
  another tab is chosen. The tab says what it shows:

  | Tab | Drawing | A click on a key |
  | --- | ------- | ---------------- |
  | Lighting | the lights, with a moving effect | picks it where each key has a color |
  | Keys | what the keys do; with Fn that layer | picks it |
  | Keys, while its keys are tested | which keys were pressed | nothing |
  | Snap Tap | a dot on the keys in a pair, the pair in view filled | picks it only while a new pair is chosen |
  | every other tab, and Keys while the keyboard works from its own memory | the lights, standing still | nothing |

  A tab that is not about the drawing hands over none, and `device_page.rs` puts the still
  lights there. They are the same at any time, and none follows what the user types; a light
  that would look off at that moment is brighter, in the color it has then, and a light that
  is off shows its color. One color at brightness 0 looks as at the least one. While the device is away the drawing
  shows the last values.
- **The drawing of a mouse and the one of a headset** (`drawings.rs`, a `ShapeMap`) are generic
  and the same on every tab. They show the parts that the device has, never a model, and what
  they are set to:

  | Drawing | Texts | A click |
  | --- | --- | --- |
  | mouse | the sensitivity on the palm, the wheel and the main buttons beside it | Sensor; Buttons |
  | headset | rows between the cups, at most four: noise cancellation, without it the equalizer and the volume limiter; then wheel, button, microphone | Sound; Controls; Microphone |

  A part and its text are one target and light up together; the cups belong to the first row. The
  limiter gives way to a wheel or a button. As the fourth row of a low drawing the microphone
  shows only while it is muted. A value that the device has not told has no row, and a part
  without a text or a tab is no target. A value shows at once when it is asked for, the
  sensitivity already while its slider is dragged. A muted microphone has a `warning` outline and
  `MIC_OFF`. While the device is away the values stay, muted, and nothing can be clicked; a
  headset then does not say whether its microphone is muted.
- **The first group of the lights of a keyboard** begins with the switch between the
  colors, the effect and the indicators, so it is in view in the smallest window. Behind
  them in that row stands the brightness of the lights, if the keyboard has one: a sun, a
  slider no longer than `head_slider_width` and its field. The help is at the right end.
  With the colors the groups of keys follow; the one whose keys are exactly the picked ones
  is marked, and drops them. At the right end of their row stand what is picked
  ("Selected: 4 ✕", which drops it) and a square "Undo", each at its own place also while
  it is not shown. With nothing picked, the place of the first says what a color is for, in
  two words, and never holds another button. Below them stand pictures of the keyboard in
  one color and in each theme, four in a row where each gets `blend_tile_width`, else three;
  their names are never cut. Last comes "Own", the last blend that the user made, once there
  is one. A click fills the picked keys at once, or the whole keyboard: then the keys with a
  color of their own keep it. Below the pictures always stands the button
  "Clear own keys", off while there are none, while keys are picked and while the keyboard is
  away. On a keyboard whose keys have nothing in common the words "Changes all keys" take its
  place; nothing below it moves. Of a blend
  follows its direction, as four pictures without words. The bar with its colors stands above
  the field. The marked picture and the picker always agree: with nothing picked both follow
  what the keyboard shows, with several keys the picture chosen last, and one key always has
  one color.
- **A drawing is the menu**: on the page of a keyboard one picks a key, the
  wheel or the lock on the drawing, and the options belong to the
  picked part: names in a column on the left, controls beside them. A second click on a picked
  part drops it, as Escape does. A part with
  a common sign (play, mute, a padlock) shows the glyph instead of its word; the
  word stands in the options and is its accessible name. On a lit drawing
  what is on a key shines in the color of the key over a dark face, lightened
  as far as it needs to be read; a picked part has an outline (see [States](#states)), so its color
  stays visible. The glow round a light stays inside the drawing.
- **A map of what the keys do**: when only some keys of a drawing have a function,
  those are lighter (`PartTone::Tinted`) and show its sign in place of their label
  (`MapPart::sign`); the others are dim (`PartTone::Dim`), but can be read and
  picked like any key. A picked key is filled with the accent, whatever it was before,
  and, when it is the only one, a little larger than the others, over their edges. The head of the group draws it
  as a cap (`KeyCaps`), with an arrow to the sign and the name of what it does. The Fn key stays plain with its own label: it is
  held, and has no function of its own. The sign is a glyph
  that says it at a glance, or two or three characters where there is none ("B1").
  The options say it in words, together with the real name of the key.
- **A test of the keys**: a key not pressed yet is plain, a pressed one is lighter and has a
  dot, one that is down has the look of a picked key, and one that typed twice shows
  `Glyph::WARNING` in place of its label. A key that cannot be tested is dim, without a dot.
  The result names these keys and why, so that the count never hides a gap. The wheel has its dot
  after a turn each way and a press, the volume roller after a turn each way; from the first use
  until the next key the line below the count says which ways came and which are missing, never
  the last step. Once only the roller is left, it says to turn it down first. That line keeps room
  for its longest text. One that jumps back and forth shows the warning sign too. After the end the drawing keeps
  these looks until a key is picked, and a line of keys without an answer that is cut short
  says that they have no dot on it. A screen reader hears "no press seen" on each of them.
- **A drawing without choices** has the same tones as any other, not those of a disabled
  control. Nothing on it can be picked, so it is no stop for the Tab key. A keyboard with one
  color for all keys is drawn in that color, as bright as it looks at the chosen brightness.
  A drawing is not lit while the
  keyboard shows lighting of its own, which the app does not know. Only a keyboard whose
  layout is not known has no drawing; the groups stay in their order.
- **A small screen** on a device is a dark shape with its name on the drawing of the
  device, where its picture would be too small to read. Its own tab starts with
  the picture that the app drew last, and is dark when the app draws nothing on it.
- **Movement** is for what moves on the device too (a lighting effect on the
  drawing, only on the tab "Lighting"), and for a short answer to what the user just did:
  at most 400 ms, a replay the user asked for at most 1.5 s, and no timer runs afterwards.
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
- **Explanations** are hidden: a group shows its name and its controls, and
  a help button beside the name (`Group::help`) opens the text in a popup, so
  nothing on the page moves. One is open at a time; a click elsewhere, Escape,
  Tab or scrolling closes it. The sign of a tile also opens it while the mouse
  rests there; a click keeps it open. Never put a grey sentence under a control. The one
  exception is on the settings page, under the switch that keeps the app running when its
  window is closed: do not copy it.
- **Warnings** show only while they apply: one line with an icon under the
  control (`warning` in `setting_rows.rs`) that says what the choice costs,
  e.g. while a high polling rate is chosen. The sign of a warning or notice, a banner's
  too, belongs to the first line of its text.
- **The Battery tab** of every device with a battery holds all about it, also
  what the app does with the level (when it is low, when it is charged, the taskbar). It works the
  same while the device is not connected. It stands last, only before the "Device"
  tab. Its first group always has the same lines (a large text, a note, the chart, two
  facts), so nothing moves when the battery starts to charge or the device goes away.
  The one exception is a keyboard on Bluetooth: a note above the groups, which moves them
  down, says that charging is not told there. Every number was measured on this computer; until then the group says how
  much of it is done. The group with the last charges is there once one of them is over.
- **Spacing** comes from the `Space` scale, never from numbers:
  `Xs` between lines of one text block and between the items of the bar; `S`
  between a title and its controls, between the rows of a group and between separate buttons
  of a choice; `M` between controls inside a group and between a name and its
  control; `L` between looser parts of one group; `Xxl` and `Xl`
  for the page margin (the head brings the space above the page). Use the same step for the same job on every page.
- **Large windows** show everything larger, text and controls alike, on top of the scale
  of the screen: 8/7 from 2200x1200 on, 9/7 from 3200x1800 on (DIPs of the screen, both
  width and height). The rule is `content_dpi` in `mygearpanel-ui/src/growth.rs`; the window
  applies it, so a page or a widget never asks for it and never makes text larger itself.
  A page has less room then than the window suggests: 2234x1222 at 2560x1400. The taskbar
  widgets do not grow.
- The window has a minimum size; a page must stay readable at it in both
  languages (check with screenshots, Polish texts are longer).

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
- A screen reader can say a name for every control, and no two of one kind have the same
  one. A failure that the page shows is told at once. No serial number, unit ID or address
  is ever told. How: [BUILDING_A_PAGE.md](BUILDING_A_PAGE.md#elements).

## Wording

- Short and factual: "Could not change the polling rate. The device did not
  answer in time." No exclamation marks, no jokes, no "please".
- One term per concept, everywhere: the same words in the page
  title, the group title and the messages. Example: "Sensitivity (DPI)"
  / "Czułość (DPI)"; do not mix it with "mouse speed". The exception is a row whose group already
  says what it is about: its name may be shorter than the one in messages ("Lift-off (LOD)" /
  "Odległość (LOD)" under "Surface", "lift-off distance (LOD)" / "odległość od powierzchni (LOD)"
  in a message).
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
| `drawing_ground` | `101215` |
| `drawing_shell` | `1E2328` |
| `drawing_raised` | `5C656F` |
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
| `radii.drawing` | `12` |
| `radii.full` | `1000` |
| `font_sizes.caption` | `12` |
| `font_sizes.body` | `14` |
| `font_sizes.heading` | `16` |
| `font_sizes.page_title` | `20` |
| `font_sizes.display` | `28` |
| `font_sizes.drawing_number` | `30` |
| `metrics.border_width` | `1` |
| `metrics.focus_width` | `2` |
| `metrics.trough_room` | `2` |
| `metrics.control_height` | `32` |
| `metrics.control_padding` | `14` |
| `metrics.head_height` | `56` |
| `metrics.label_min_size` | `11` |
| `metrics.tab_height` | `38` |
| `metrics.tab_gap` | `2` |
| `metrics.tab_padding` | `12` |
| `metrics.panel_top` | `20` |
| `metrics.panel_end` | `16` |
| `metrics.group_gap` | `28` |
| `metrics.head_end` | `20` |
| `metrics.options_width` | `500` |
| `metrics.options_width_narrow` | `444` |
| `metrics.options_width_wide` | `560` |
| `metrics.options_narrow_below` | `1000` |
| `metrics.options_wide_from` | `1500` |
| `metrics.options_max_width` | `808` |
| `metrics.drawing_width_beside` | `900` |
| `metrics.drawing_width_beside_low` | `642` |
| `metrics.drawing_low_window` | `760` |
| `metrics.drawing_min_width` | `602` |
| `metrics.drawing_max_width` | `1160` |
| `metrics.drawing_height_share` | `0.36` |
| `metrics.drawing_gap_beside` | `28` |
| `metrics.drawing_gap_below` | `10` |
| `metrics.settings_width` | `600` |
| `metrics.settings_start_up_to` | `1900` |
| `metrics.row_label_width` | `152` |
| `metrics.row_label_width_narrow` | `96` |
| `metrics.content_max_width` | `760` |
| `metrics.popup_max_width` | `360` |
| `metrics.key_sample_width` | `52` |
| `metrics.color_field_height` | `160` |
| `metrics.color_strip_width` | `24` |
| `metrics.color_numbers_width` | `148` |
| `metrics.head_slider_width` | `160` |
| `metrics.pick_button_width` | `134` |
| `metrics.kind_tile_width` | `73` |
| `metrics.wheel_tile_width` | `96` |
| `metrics.blend_tile_width` | `87` |
| `metrics.half_min_width` | `356` |
| `metrics.pair_tile_width` | `128` |
| `metrics.menu_min_width` | `200` |
| `metrics.sidebar_width` | `88` |
| `metrics.nav_margin_tight` | `6` |
| `metrics.nav_gap_tight` | `2` |
| `metrics.nav_padding_tight` | `3` |
| `metrics.nav_picture_height` | `26` |
| `metrics.nav_picture_width` | `26` |
| `metrics.nav_keyboard_width` | `34` |
| `metrics.picture_line` | `1.6` |
| `metrics.drawing_line` | `1.5` |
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
