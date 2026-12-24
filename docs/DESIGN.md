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
- borderless cards on a slightly lighter surface, with a muted semibold title
  *above* the card;
- capsule shapes for segmented controls and tabs;
- graphite with a teal tint, and teal as the only brand color.

What we avoid, so the app does not look like other tools:

- device pills along the top of the window;
- a header with a ring gauge and a big name with the percentage on the right;
- tabs underlined with a line;
- cards with a thin border and the title inside.

Show less, not more: one idea per card, no ornament, no second accent color.

## Colors

Colors are roles in `Colors`; pick by meaning, never by look.

| Token | Use for |
| ----- | ------- |
| `sidebar`, `background`, `surface` | three steps of depth: the sidebar rail, the window, cards. Content sits on `surface`; nothing deeper than a card inside a card |
| `surface_hover` | a clickable card under the mouse. Sidebar items go the same way (hovered lighter, pressed darker): `surface` under the mouse, `background` pressed |
| `control`, `control_hover`, `control_pressed` | things the user operates on a card: segmented controls, secondary buttons, number fields |
| `track` | the unfilled part of sliders, progress bars and gauges |
| `border` | a rare thin outline (a focusable control that needs an edge); cards never use it |
| `accent` and its states | the brand color: the selected segment or tab, a filled primary button, the filled part of a slider, the selected sidebar item's bar |
| `accent_subtle` | a faint tint behind a selected or connected item |
| `text`, `text_muted`, `text_on_accent` | normal text, secondary text, text on an accent fill |
| `success`, `warning`, `danger` (and `warning_subtle`, `danger_subtle`) | states with a meaning: charging or applied; needs attention soon; failed or critical |
| `link` | clickable text |
| `focus` | the keyboard focus ring only |

Rules: the accent marks *selection and action*, never decoration, and never
a state such as "good" (that is `success`). Do not tint text with the accent.
A state is never shown by color alone: add an icon or a word.

## Typography

Text is chosen by purpose with `TextRole`; sizes and weights are tokens.

| Role | Where |
| ---- | ----- |
| `PageTitle` | the page title: the device name, "Settings" |
| `SectionTitle` | the muted semibold title above a card (body size) |
| `CardTitle` | the app name at the top of the sidebar; not inside cards |
| `Body` | normal text and values |
| `Muted` | explanations, notes, hints under controls |
| `Caption` | the muted line under the device name, the second line of a sidebar item, group captions such as "Devices" |
| `Display` | one large number, e.g. a DPI value in a tile |
| `Control`, `ControlSelected` | text inside buttons, segments and tabs (the selected one is semibold) |
| `Link` | clickable text |

A text that must stay on one line (a device name in the sidebar) is drawn
trimmed with an ellipsis (`Canvas::text_trimmed`); everything else wraps.

## Layout and spacing

- **Window**: the sidebar (fixed width, a step darker than the content) and
  the content panel. The content panel and the device list in the sidebar
  scroll, each on its own (`Element::scrollable`): the mouse wheel moves the
  one under the pointer. The gallery page has no sidebar.
- **Sidebar**: app name, the "Devices" caption, one `NavItem` per device
  (glyph, name, and a muted line with battery or state), Settings at the
  bottom. With more devices than fit, the list scrolls between the caption
  and Settings, which stay in place. The selected item has the subtle accent fill and an accent bar on
  its left edge.
  Without devices a clickable line in the device list (search or devices
  icon) leads back to the main page.
- **Device page**: the device name (`PageTitle`), a muted line with the
  connection and battery, then the tabs, then the sections. The tab row
  appears only when the device has two or more tabs; a page with one tab has
  no row.
- **Sections**: a `Card` with a `SectionTitle` above it. Cards that sit side
  by side keep their own heights; do not stretch them to match.
- **Spacing** comes from the `Space` scale, never from numbers:
  `Xs` between lines of one text block and between sidebar items; `S`
  between a title and its card; `M` between controls inside a card; `L`
  inside a card (padding); `Xl` between sections of a page, between
  stacked cards and between columns; `Xxl` and `Xl` for the page margin. Use the
  same step for the same job on every page.
- The window has a minimum size; a page must stay readable at it in both
  languages (check with screenshots, Polish texts are longer).

## Which widget for which input

| Need | Widget |
| ---- | ------ |
| one of a few fixed values (DPI presets, polling rates, lift-off) | `SegmentedControl` |
| a preset RGB color | `ColorSwatch` |
| a value from a range | `Slider` plus `NumberField` for the exact value |
| on or off | `Switch` |
| an action | `Button` (one filled primary per card at most; others secondary) |
| a problem that concerns the whole app (another program is running, a device failed) | `Banner`, at the top of the page, with a way to dismiss it |
| pages of one device | `Tabs`, hidden below two |
| moving between devices and Settings | `NavItem` in the sidebar |
| a group of related controls | `Card` with a section title |
| one measured value | `StatTile`, `ProgressBar`, `RingGauge` |
| a glyph next to text | `Icon` |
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
  Shift+Tab move between sidebar items, segments, tabs and buttons, Enter or
  Space activates. Arrow keys adjust sliders, Up and Down step a number
  field. The focused element shows the `focus` ring. It keeps the focus when
  the page changes around it; when the element itself goes away, no other
  element gets the focus. Segmented controls and tabs take no arrow keys: each
  segment or tab is a stop of its own.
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
- Units and product names are not translated; units follow the value
  ("1600 DPI", "1000 Hz").
- Section titles are nouns ("Sensitivity"), buttons are verbs ("Check for
  updates"), states are plain words ("Not connected", "Charging").

## Battery badge

`BatteryBadge` is the taskbar widget: 72 × 32 dip (wide enough for "100%"),
8 dip corners (like other parts of Windows 11). The badge itself is
the battery: a see-through fill grows from the left edge with the level, under
the device glyph on the left and the right-aligned percent. Nothing bright
marks the end of the fill, because it would cross the text. It shows only the
battery, no name; the name and level are in the widget's native tooltip on
hover.
States: normal, accent fill; low (percent at or below 20 and not charging,
`LOW_BATTERY_PERCENT`), danger fill and percent; charging, success fill and
bolt; not connected, no fill and no bolt, the glyph and the last percent muted,
never red.
