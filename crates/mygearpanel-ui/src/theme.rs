//! Design tokens: every color, size, radius, font and icon the UI uses.
//!
//! Widgets never contain literal colors or sizes; they ask the [`Theme`].
//! A new look is a change here, not in a widget. Text looks are named by
//! purpose ([`TextRole`]) and turned into a concrete [`TextStyle`] by
//! [`Theme::text_style`].

use crate::canvas::{FontFamily, FontWeight, TextAlign, TextStyle};

/// A color with straight (not premultiplied) alpha, 8 bits per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity: 0 is transparent, 255 is opaque.
    pub a: u8,
}

impl Color {
    /// Fully transparent black.
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    /// Creates an opaque color from a `0xRRGGBB` value.
    #[must_use]
    pub const fn from_hex(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes();
        Self::rgba(r, g, b, 255)
    }

    /// Creates a color from its four channels.
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Returns the same color with opacity `a`.
    #[must_use]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Returns the opaque color between this one (`share` 0.0) and `other`
    /// (1.0).
    #[must_use]
    pub fn mix(self, other: Self, share: f32) -> Self {
        let share = share.clamp(0.0, 1.0);
        let mix = |from: u8, to: u8| {
            let (from, to) = (f32::from(from), f32::from(to));
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "between two bytes, so it is one"
            )]
            {
                (from + (to - from) * share).round() as u8
            }
        };
        Self::rgba(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
            255,
        )
    }

    /// Returns the WCAG 2 contrast ratio of two opaque colors (1 to 21).
    #[must_use]
    pub fn contrast(self, other: Self) -> f32 {
        let (first, second) = (self.luminance(), other.luminance());
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }

    /// Returns the WCAG 2 relative luminance of an opaque color.
    fn luminance(self) -> f32 {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    /// Returns this color as text on `background`: as it is when that can be
    /// read, otherwise with as much of `text` in it as it needs.
    #[must_use]
    pub fn readable_on(self, background: Self, text: Self) -> Self {
        const STEPS: u8 = 8;
        (0..STEPS)
            .map(|step| self.mix(text, f32::from(step) / f32::from(STEPS)))
            .find(|color| color.contrast(background) >= MIN_CONTRAST)
            .unwrap_or(text)
    }
}

/// The sizes of the theme.
const METRICS: Metrics = Metrics {
    border_width: 1.0,
    focus_width: 2.0,
    trough_room: 2.0,
    control_height: 32.0,
    control_padding: 14.0,
    head_height: 56.0,
    label_min_size: 11.0,
    tab_height: 38.0,
    tab_gap: 2.0,
    tab_padding: 12.0,
    panel_top: 20.0,
    panel_end: 16.0,
    group_gap: 28.0,
    head_end: 20.0,
    options_width: 500.0,
    options_width_narrow: 444.0,
    options_width_wide: 560.0,
    options_narrow_below: 1000.0,
    options_wide_from: 1500.0,
    options_max_width: 808.0,
    drawing_width_beside: 900.0,
    drawing_width_beside_low: 642.0,
    drawing_low_window: 760.0,
    drawing_min_width: 602.0,
    drawing_max_width: 1160.0,
    drawing_height_share: 0.36,
    drawing_gap_beside: 28.0,
    drawing_gap_below: 10.0,
    content_max_width: 760.0,
    settings_width: 600.0,
    settings_start_up_to: 1900.0,
    popup_max_width: 360.0,
    menu_min_width: 200.0,
    row_label_width: 152.0,
    head_slider_width: 160.0,
    pick_button_width: 134.0,
    row_label_width_narrow: 96.0,
    kind_tile_width: 73.0,
    wheel_tile_width: 96.0,
    blend_tile_width: 87.0,
    pair_tile_width: 128.0,
    key_sample_width: 52.0,
    sidebar_width: 88.0,
    nav_margin_tight: 6.0,
    nav_gap_tight: 2.0,
    nav_padding_tight: 3.0,
    nav_picture_height: 26.0,
    nav_picture_width: 26.0,
    nav_keyboard_width: 34.0,
    picture_line: 1.6,
    drawing_line: 1.5,
    progress_height: 6.0,
    color_field_height: 160.0,
    color_strip_width: 24.0,
    color_numbers_width: 148.0,
    half_min_width: 356.0,
    slider_track: 4.0,
    slider_thumb: 18.0,
    slider_dot: 10.0,
    slider_gap: 4.0,
    slider_ring: 1.5,
    equalizer_height: 136.0,
    bar_name_width: 96.0,
    bar_value_width: 128.0,
    chart_height: 184.0,
    ring_width: 6.0,
    icon_size_small: 14.0,
    icon_size: 16.0,
    icon_size_large: 20.0,
    ring_diameter: 64.0,
    switch_width: 40.0,
    switch_height: 20.0,
    scroll_bar_width: 6.0,
    scroll_bar_width_active: 8.0,
    scroll_bar_area: 12.0,
    scroll_thumb_min: 40.0,
};

/// The contrast every text needs (WCAG AA).
const MIN_CONTRAST: f32 = 4.5;

/// A character of the system icon font, e.g. [`Glyph::MOUSE`].
///
/// The code points exist in both "Segoe Fluent Icons" (Windows 11) and
/// "Segoe MDL2 Assets" (Windows 10), see [`Fonts::icon`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Glyph(char);

impl Glyph {
    /// A computer mouse.
    pub const MOUSE: Self = Self('\u{E962}');
    /// A keyboard.
    pub const KEYBOARD: Self = Self('\u{E765}');
    /// A headset with microphone.
    pub const HEADSET: Self = Self('\u{E95B}');
    /// A full battery.
    pub const BATTERY: Self = Self('\u{E83F}');
    /// A battery that is almost empty.
    pub const BATTERY_LOW: Self = Self('\u{E851}');
    /// A light bulb, for lighting.
    pub const LIGHTING: Self = Self('\u{EA80}');
    /// A gauge, for speed and polling rate.
    pub const SPEED: Self = Self('\u{EC4A}');
    /// A crosshair-like target, for sensitivity (DPI).
    pub const TARGET: Self = Self('\u{E81D}');
    /// A speaker, for volume.
    pub const VOLUME: Self = Self('\u{E767}');
    /// A magnifying glass, for searching.
    pub const SEARCH: Self = Self('\u{E721}');
    /// Two arrows in a circle, for refreshing.
    pub const REFRESH: Self = Self('\u{E72C}');
    /// A download arrow, for updates.
    pub const DOWNLOAD: Self = Self('\u{E896}');
    /// A house, for the start page.
    pub const HOME: Self = Self('\u{E80F}');
    /// A gear, for settings.
    pub const SETTINGS: Self = Self('\u{E713}');
    /// An "i" in a circle, for information.
    pub const INFO: Self = Self('\u{E946}');
    /// A check mark.
    pub const CHECK: Self = Self('\u{E73E}');
    /// A lightning bolt, for charging: "Lightning" (U+E945) of Segoe Fluent
    /// Icons and Segoe MDL2 Assets.
    pub const CHARGING: Self = Self('\u{E945}');
    /// A USB plug, for wired connections.
    pub const USB: Self = Self('\u{E88E}');
    /// A device pair, for "no devices".
    pub const DEVICES: Self = Self('\u{E772}');
    /// An arrow pointing right, for "more".
    pub const CHEVRON_RIGHT: Self = Self('\u{E76C}');
    /// An arrow pointing down, for a button that opens a list.
    pub const CHEVRON_DOWN: Self = Self('\u{E70D}');
    /// Three dots, for more actions.
    pub const MORE: Self = Self('\u{E712}');
    /// An arrow pointing left, for going back a page.
    pub const BACK: Self = Self('\u{E72B}');
    /// Microphone.
    pub const MIC: Self = Self('\u{E720}');
    /// A crossed-out microphone.
    pub const MIC_OFF: Self = Self('\u{F781}');
    /// A calculator.
    pub const CALCULATOR: Self = Self('\u{E8EF}');
    /// A crossed-out speaker.
    pub const MUTE: Self = Self('\u{E74F}');
    /// A speaker with one wave, for a lower volume.
    pub const VOLUME_DOWN: Self = Self('\u{E993}');
    /// A speaker with every wave, for a higher volume.
    pub const VOLUME_UP: Self = Self('\u{E995}');
    /// A square, for stopping what plays.
    pub const STOP: Self = Self('\u{E71A}');
    /// A triangle, for playing.
    pub const PLAY: Self = Self('\u{E768}');
    /// An arrow to a line on the left, for the previous track.
    pub const PREVIOUS: Self = Self('\u{E892}');
    /// An arrow to a line on the right, for the next track.
    pub const NEXT: Self = Self('\u{E893}');
    /// A note, for music.
    pub const MUSIC: Self = Self('\u{EC4F}');
    /// A closed padlock.
    pub const LOCK: Self = Self('\u{E72E}');
    /// Head and shoulders, for a profile.
    pub const PROFILE: Self = Self('\u{E77B}');
    /// An arrow round in a circle, for something that is turned.
    pub const TURN: Self = Self('\u{E7AD}');
    /// A sun with long rays, for more light.
    pub const BRIGHTER: Self = Self('\u{E706}');
    /// A sun with short rays, for less light.
    pub const DIMMER: Self = Self('\u{EC8A}');
    /// A keyboard with one key marked, for a shortcut.
    pub const SHORTCUT: Self = Self('\u{EDA7}');
    /// A dot in a circle, for recording.
    pub const RECORD: Self = Self('\u{E7C8}');
    /// A disk, for what is stored.
    pub const SAVE: Self = Self('\u{E74E}');
    /// A bin, for what is removed.
    pub const DELETE: Self = Self('\u{E74D}');
    /// An arrow that turns back, for what was there before.
    pub const UNDO: Self = Self('\u{E7A7}');
    /// A plus, for what can be added.
    pub const ADD: Self = Self('\u{E710}');
    /// A cross, for nothing.
    pub const CROSS: Self = Self('\u{E711}');
    /// The sign of a power button, for a light that is off.
    pub const OFF: Self = Self('\u{E7E8}');
    /// The sign of Bluetooth.
    pub const BLUETOOTH: Self = Self('\u{E702}');
    /// Two arrows in opposite directions, for keys that work as a pair.
    pub const PAIR: Self = Self('\u{E8AB}');
    /// Two arrows up and down, for a wheel that scrolls.
    pub const SCROLL: Self = Self('\u{E8CB}');
    /// Two arrows left and right, for a wheel that scrolls sideways.
    pub const SIDEWAYS: Self = Self('\u{E8AB}');
    /// A magnifying glass with a plus, for zooming.
    pub const ZOOM: Self = Self('\u{E8A3}');
    /// Sparkles, for a lighting effect.
    pub const EFFECT: Self = Self('\u{F4A5}');
    /// A palette, for a color.
    pub const COLOR: Self = Self('\u{E790}');
    /// Two triangles pointing right, for an effect that moves faster.
    pub const FASTER: Self = Self('\u{EB9D}');
    /// Two triangles pointing left, for an effect that moves slower.
    pub const SLOWER: Self = Self('\u{EB9E}');
    /// An arrow out of a frame, for a page that opens elsewhere.
    pub const OPEN: Self = Self('\u{E8A7}');
    /// A triangle with an exclamation mark, for warnings.
    pub const WARNING: Self = Self('\u{E7BA}');
    /// A circle with an exclamation mark, for failures.
    pub const ERROR: Self = Self('\u{E783}');

    /// Returns the character to draw with the icon font.
    #[must_use]
    pub const fn as_char(self) -> char {
        self.0
    }
}

/// A step of the spacing scale, resolved by [`Spacing::get`].
///
/// Layout code names gaps by step, so they follow the theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Space {
    /// No gap.
    #[default]
    None,
    /// [`Spacing::xs`].
    Xs,
    /// [`Spacing::s`].
    S,
    /// [`Spacing::m`].
    M,
    /// [`Spacing::l`].
    L,
    /// [`Spacing::xl`].
    Xl,
    /// [`Spacing::xxl`].
    Xxl,
}

/// What a piece of text is for; the theme decides how it looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextRole {
    /// Normal text.
    #[default]
    Body,
    /// Normal text with less contrast, for explanations and notes.
    Muted,
    /// A short warning about the value chosen above it; always next to an
    /// icon.
    Warning,
    /// Small muted text, e.g. above a value.
    Caption,
    /// What the picked key does, at the top of its group.
    Heading,
    /// The title of a group with settings: as large as normal text, semibold.
    SectionTitle,
    /// The title of a page or of the app.
    PageTitle,
    /// A large number, e.g. "1600".
    Display,
    /// Text of a button or other control.
    Control,
    /// Text of a control in its selected state.
    ControlSelected,
    /// Clickable text; the line below it says so.
    Link,
}

/// All colors of the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colors {
    /// Background of the window, also behind the bar with the devices.
    pub background: Color,
    /// The panel, cards and other raised surfaces.
    pub surface: Color,
    /// A card or row under the mouse.
    pub surface_hover: Color,
    /// The body of a drawing of a device: the dark ground its keys lie on.
    pub drawing_ground: Color,
    /// The shell of a drawn device, where nothing is clicked.
    pub drawing_shell: Color,
    /// The light end of what carries the rest of a drawn device, such as the band of a headset,
    /// and of a small button that cannot be set.
    pub drawing_raised: Color,
    /// Controls on a surface: secondary buttons, choices, the selected tab.
    pub control: Color,
    /// A control under the mouse.
    pub control_hover: Color,
    /// A control being pressed.
    pub control_pressed: Color,
    /// The outline of a control, e.g. a secondary button or a field.
    pub control_outline: Color,
    /// A thin line that is no control: the grid of a chart, the edge of a swatch,
    /// a small screen or the window, and the outline of a disabled control.
    pub line: Color,
    /// Normal text and icons.
    pub text: Color,
    /// Secondary text and icons.
    pub text_muted: Color,
    /// Text and icons drawn on the accent color.
    pub text_on_accent: Color,
    /// Nearly white: chosen values, actions and the value of a gauge.
    ///
    /// It carries no meaning such as "good" or "charging"; states with a
    /// meaning use [`Colors::success`], [`Colors::warning`] and
    /// [`Colors::danger`].
    pub accent: Color,
    /// Accent under the mouse.
    pub accent_hover: Color,
    /// Accent being pressed.
    pub accent_pressed: Color,
    /// A chosen value that cannot be changed now.
    pub selected_disabled: Color,
    /// What is in use without being chosen: a key of a drawing that has a function, one
    /// that is held but does not work.
    ///
    /// It is close to [`Colors::control`], so a sign or bright text on it, or its shape,
    /// carries the meaning.
    pub key_assigned: Color,
    /// A key with a function under the mouse.
    pub key_assigned_hover: Color,
    /// A good state: charging, fully charged, a setting applied.
    pub success: Color,
    /// A state that needs attention soon, e.g. a low battery.
    pub warning: Color,
    /// A failure or a critical state, e.g. an empty battery.
    pub danger: Color,
    /// Behind a message about a failure.
    pub failure_surface: Color,
    /// Unfilled part of sliders and gauges.
    pub track: Color,
    /// The scroll bar while the mouse is elsewhere.
    pub scroll_bar: Color,
    /// The keyboard focus ring.
    pub focus: Color,
    /// A mark that says something and stays behind the others: the line of a chart while
    /// the battery is not used, a stretch of time in which a key is held, the filled part and
    /// the thumb of a disabled slider or equalizer.
    pub mark_quiet: Color,
    /// The battery level in the badge on the taskbar.
    pub taskbar_level: Color,
}

/// The spacing scale: gaps and paddings come only from here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// 4 DIPs.
    pub xs: f32,
    /// 8 DIPs.
    pub s: f32,
    /// 12 DIPs.
    pub m: f32,
    /// 16 DIPs.
    pub l: f32,
    /// 24 DIPs.
    pub xl: f32,
    /// 32 DIPs.
    pub xxl: f32,
}

impl Spacing {
    /// Returns the size of `step` in DIPs.
    #[must_use]
    pub const fn get(&self, step: Space) -> f32 {
        match step {
            Space::None => 0.0,
            Space::Xs => self.xs,
            Space::S => self.s,
            Space::M => self.m,
            Space::L => self.l,
            Space::Xl => self.xl,
            Space::Xxl => self.xxl,
        }
    }
}

/// Corner radii.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    /// Small elements.
    pub small: f32,
    /// Controls, tiles, banners and focus rings.
    pub medium: f32,
    /// Cards, items of the bar with the devices, popups and the badge on the taskbar.
    pub large: f32,
    /// The body of a drawing of a device.
    pub drawing: f32,
    /// Fully round ends (pills, capsules, progress bars); larger than any element.
    pub full: f32,
}

/// Font sizes in DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontSizes {
    /// Captions.
    pub caption: f32,
    /// Body text and controls.
    pub body: f32,
    /// What the picked key does.
    pub heading: f32,
    /// Page titles.
    pub page_title: f32,
    /// Big numbers.
    pub display: f32,
    /// The one number on a drawing.
    pub drawing_number: f32,
}

/// Stroke widths and fixed sizes of controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Borders of cards and controls.
    pub border_width: f32,
    /// The keyboard focus ring.
    pub focus_width: f32,
    /// Room of the trough around the values of joined choices.
    pub trough_room: f32,
    /// Height of buttons, segments and tabs.
    pub control_height: f32,
    /// Horizontal padding inside buttons, segments and tabs.
    pub control_padding: f32,
    /// Height of the head of a page, which stays in view.
    pub head_height: f32,
    /// Smallest text of a label on a drawing; a smaller one could not be read.
    pub label_min_size: f32,
    /// Height of the row of the tabs of a device, down to the panel with the options.
    pub tab_height: f32,
    /// Gap between tabs that are glued to a panel.
    pub tab_gap: f32,
    /// Horizontal padding inside such a tab. The first tab begins `spacing.m` from the edge of
    /// the panel, so with this its text stands over the content of the panel.
    pub tab_padding: f32,
    /// Room above the first group on the panel with the options.
    pub panel_top: f32,
    /// Room below the last group on that panel.
    pub panel_end: f32,
    /// Gap between two groups on that panel.
    pub group_gap: f32,
    /// Free space right of the head of a page with that panel.
    pub head_end: f32,
    /// Width of the options beside a drawing.
    pub options_width: f32,
    /// The same in a window narrower than `options_narrow_below`.
    pub options_width_narrow: f32,
    /// The same in a window at least `options_wide_from` wide, where the drawing still gets
    /// `drawing_width_beside`.
    pub options_width_wide: f32,
    /// See `options_width_narrow`.
    pub options_narrow_below: f32,
    /// See `options_width_wide`.
    pub options_wide_from: f32,
    /// Largest width of the options without a drawing.
    pub options_max_width: f32,
    /// A wide drawing stands beside the options where they leave it this width.
    pub drawing_width_beside: f32,
    /// The same in a window lower than `drawing_low_window`, where there is little room below
    /// a drawing.
    pub drawing_width_beside_low: f32,
    /// See `drawing_width_beside_low`.
    pub drawing_low_window: f32,
    /// Smallest width of a drawing above the options; with a smaller one its keys could not
    /// be read.
    pub drawing_min_width: f32,
    /// Largest width of a wide drawing.
    pub drawing_max_width: f32,
    /// How much of the height of the window a drawing above the options takes, unless it gets
    /// narrower than `drawing_min_width`.
    pub drawing_height_share: f32,
    /// Free space between a drawing and the options beside it.
    pub drawing_gap_beside: f32,
    /// Free space between a drawing and the tabs below it.
    pub drawing_gap_below: f32,
    /// Largest width of the content of a page, so a switch stays near its
    /// label in a wide window.
    pub content_max_width: f32,
    /// Width of the column of the settings, with `spacing.m` before its content and
    /// `spacing.xl` after it.
    pub settings_width: f32,
    /// The settings stand at the left while the room beside the bar is at most this wide,
    /// and in the middle of a wider one.
    pub settings_start_up_to: f32,
    /// Largest width of a popup.
    pub popup_max_width: f32,
    /// Smallest width of a menu.
    pub menu_min_width: f32,
    /// Width of the labels before sliders, so all sliders start in one line.
    pub row_label_width: f32,
    /// The longest slider in the first row of the lights of a keyboard.
    pub head_slider_width: f32,
    /// The room for the button that says how many keys are picked, and for the text that
    /// stands there while none is.
    pub pick_button_width: f32,
    /// Width of the names of rows whose controls need more room: those of a macro, and the
    /// colors used last.
    pub row_label_width_narrow: f32,
    /// Least width of the tile of a kind of work, for all of them to stand in one row.
    pub kind_tile_width: f32,
    /// Least width of the tile of what a wheel can do, for all of them to stand in one row.
    pub wheel_tile_width: f32,
    /// Least width of the picture of what fills the keys of a keyboard, for four of them to
    /// stand in one row: the longest name in it is whole.
    pub blend_tile_width: f32,
    /// Width of a tile of what works while both keys of a pair are held: every bar of its
    /// picture has room for the name of a letter or an arrow.
    pub pair_tile_width: f32,
    /// Width of the sample of one key of a keyboard; it is as large as on the
    /// drawing of the keyboard.
    pub key_sample_width: f32,
    /// Width of the bar with the devices.
    pub sidebar_width: f32,
    /// Margin above and below the items of a tight bar.
    pub nav_margin_tight: f32,
    /// Gap between the items of a tight bar.
    pub nav_gap_tight: f32,
    /// Room above and below what is in an item of a tight bar.
    pub nav_padding_tight: f32,
    /// Height of the picture of a device in the bar.
    pub nav_picture_height: f32,
    /// Width of the picture of a mouse or a headset there.
    pub nav_picture_width: f32,
    /// Width of the picture of a keyboard there.
    pub nav_keyboard_width: f32,
    /// Thickness of the lines of these pictures.
    pub picture_line: f32,
    /// Outlines of the shapes of a drawing, whatever its scale.
    pub drawing_line: f32,
    /// Thickness of progress bars.
    pub progress_height: f32,
    /// Height of a field to choose a color on, and of the strip beside it.
    pub color_field_height: f32,
    /// Width of the strip of the values of a color.
    pub color_strip_width: f32,
    /// Width of the column beside them with the color as numbers.
    pub color_numbers_width: f32,
    /// Least width of a half of the options of the lights, for two to stand side by side: the
    /// field in it is as wide as it is high.
    pub half_min_width: f32,
    /// Thickness of the tracks of sliders.
    pub slider_track: f32,
    /// Diameter of the thumb of the sliders of an equalizer, and of the ring on a field
    /// to choose a color on.
    pub slider_thumb: f32,
    /// Diameter of the dot in the thumb of a slider.
    pub slider_dot: f32,
    /// Gap between that dot and the ring around it.
    pub slider_gap: f32,
    /// Thickness of that ring.
    pub slider_ring: f32,
    /// Height of the sliders of an equalizer.
    pub equalizer_height: f32,
    /// Width of the names before bars that are compared, and of the values after
    /// them.
    pub bar_name_width: f32,
    /// See `bar_name_width`.
    pub bar_value_width: f32,
    /// Height of a chart, with the names below it.
    pub chart_height: f32,
    /// Thickness of ring gauges.
    pub ring_width: f32,
    /// Size of signs next to the smallest text.
    pub icon_size_small: f32,
    /// Size of icons next to text.
    pub icon_size: f32,
    /// Size of icons that stand alone, e.g. in a stat tile.
    pub icon_size_large: f32,
    /// Outer diameter of ring gauges.
    pub ring_diameter: f32,
    /// Width of the track of switches.
    pub switch_width: f32,
    /// Height of the track of switches.
    pub switch_height: f32,
    /// Width of scroll bars.
    pub scroll_bar_width: f32,
    /// Width of a scroll bar under the mouse.
    pub scroll_bar_width_active: f32,
    /// Width of the strip where a scroll bar takes the mouse. It lies in the
    /// margin, so it is at most as wide as the smallest one.
    pub scroll_bar_area: f32,
    /// Smallest length of the thumb of a scroll bar.
    pub scroll_thumb_min: f32,
}

/// Font family names, in order of preference.
///
/// The backend uses the first family that is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fonts {
    /// Families for text.
    pub text: &'static [&'static str],
    /// Families for titles and large numbers.
    pub display: &'static [&'static str],
    /// Families for [`Glyph`]s.
    pub icon: &'static [&'static str],
}

/// The complete set of design tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Colors.
    pub colors: Colors,
    /// Gaps and paddings.
    pub spacing: Spacing,
    /// Corner radii.
    pub radii: Radii,
    /// Font sizes.
    pub font_sizes: FontSizes,
    /// Stroke widths and control sizes.
    pub metrics: Metrics,
    /// Font families.
    pub fonts: Fonts,
}

impl Theme {
    /// Returns the dark theme, the default look of MyGearPanel.
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            colors: Colors {
                // Greys with a little blue: strong color belongs to the lights of the
                // devices and to states with a meaning.
                background: Color::from_hex(0x18_1b_1f),
                surface: Color::from_hex(0x25_29_2e),
                surface_hover: Color::from_hex(0x2d_32_38),
                drawing_ground: Color::from_hex(0x10_12_15),
                drawing_shell: Color::from_hex(0x1e_23_28),
                drawing_raised: Color::from_hex(0x5c_65_6f),
                control: Color::from_hex(0x34_3a_41),
                control_hover: Color::from_hex(0x3e_45_4d),
                control_pressed: Color::from_hex(0x2b_30_36),
                control_outline: Color::from_hex(0x83_8d_98),
                line: Color::from_hex(0x4a_52_5b),
                text: Color::from_hex(0xf1_f3_f5),
                text_muted: Color::from_hex(0xb4_bc_c5),
                text_on_accent: Color::from_hex(0x1a_1d_21),
                accent: Color::from_hex(0xe3_e7_eb),
                accent_hover: Color::from_hex(0xf4_f6_f8),
                accent_pressed: Color::from_hex(0xc3_ca_d1),
                selected_disabled: Color::from_hex(0x4a_52_5b),
                key_assigned: Color::from_hex(0x4a_52_5b),
                key_assigned_hover: Color::from_hex(0x5c_65_6f),
                success: Color::from_hex(0x7c_cb_5c),
                warning: Color::from_hex(0xf0_b8_40),
                danger: Color::from_hex(0xff_80_78),
                failure_surface: Color::from_hex(0x48_36_39),
                track: Color::from_hex(0x4a_52_5b),
                // About 4.9:1 on the window: seen, but quieter than a text.
                scroll_bar: Color::from_hex(0x7f_89_94),
                focus: Color::from_hex(0xff_ff_ff),
                mark_quiet: Color::from_hex(0x83_8d_98),
                // Teal: with a neutral level the percent on it could not be read.
                taskbar_level: Color::from_hex(0x2b_c4_c4),
            },
            spacing: Spacing {
                xs: 4.0,
                s: 8.0,
                m: 12.0,
                l: 16.0,
                xl: 24.0,
                xxl: 32.0,
            },
            radii: Radii {
                small: 4.0,
                medium: 6.0,
                large: 8.0,
                drawing: 12.0,
                full: 1000.0,
            },
            font_sizes: FontSizes {
                caption: 12.0,
                body: 14.0,
                heading: 16.0,
                page_title: 20.0,
                display: 28.0,
                drawing_number: 30.0,
            },
            metrics: METRICS,
            fonts: Fonts {
                text: &["Segoe UI Variable Text", "Segoe UI"],
                display: &["Segoe UI Variable Display", "Segoe UI"],
                icon: &["Segoe Fluent Icons", "Segoe MDL2 Assets"],
            },
        }
    }

    /// Returns how text of `role` looks: size, weight and color.
    ///
    /// The style is left aligned and wraps; widgets change the alignment
    /// where they need to.
    #[must_use]
    pub fn text_style(&self, role: TextRole) -> TextStyle {
        let sizes = &self.font_sizes;
        let colors = &self.colors;
        let (size, weight, color) = match role {
            TextRole::Body | TextRole::Control | TextRole::Link => {
                (sizes.body, FontWeight::Regular, colors.text)
            }
            TextRole::Muted => (sizes.body, FontWeight::Regular, colors.text_muted),
            TextRole::Warning => (sizes.body, FontWeight::Regular, colors.warning),
            TextRole::Caption => (sizes.caption, FontWeight::Regular, colors.text_muted),
            TextRole::Heading => (sizes.heading, FontWeight::Semibold, colors.text),
            TextRole::PageTitle => (sizes.page_title, FontWeight::Semibold, colors.text),
            TextRole::Display => (sizes.display, FontWeight::Semibold, colors.text),
            TextRole::SectionTitle | TextRole::ControlSelected => {
                (sizes.body, FontWeight::Semibold, colors.text)
            }
        };
        let family = match role {
            TextRole::PageTitle | TextRole::Display => FontFamily::Display,
            _ => FontFamily::Text,
        };
        TextStyle {
            family,
            size,
            weight,
            color,
            align: TextAlign::Start,
            is_underlined: role == TextRole::Link,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_from_hex_splits_channels() {
        let color = Color::from_hex(0x12_34_56);

        assert_eq!(color, Color::rgba(0x12, 0x34, 0x56, 255));
    }

    #[test]
    fn color_with_alpha_keeps_rgb() {
        let color = Color::from_hex(0x6c_c2_4a).with_alpha(10);

        assert_eq!(color, Color::rgba(0x6c, 0xc2, 0x4a, 10));
    }

    #[test]
    fn theme_default_is_dark() {
        assert_eq!(Theme::default(), Theme::dark());
    }

    #[test]
    fn theme_display_text_is_largest_and_semibold() {
        let theme = Theme::dark();

        let [display, page_title, body] = [TextRole::Display, TextRole::PageTitle, TextRole::Body]
            .map(|role| theme.text_style(role));

        assert_eq!(
            [display.size, page_title.size, body.size],
            [28.0, 20.0, 14.0]
        );
        assert_eq!(display.weight, FontWeight::Semibold);
    }

    #[test]
    fn theme_only_a_link_is_underlined_and_it_is_as_neutral_as_other_text() {
        let theme = Theme::dark();

        let link = theme.text_style(TextRole::Link);

        assert!(link.is_underlined);
        assert_eq!(link.color, theme.colors.text);
        for role in [TextRole::Body, TextRole::Control, TextRole::Muted] {
            assert!(!theme.text_style(role).is_underlined, "{role:?}");
        }
    }

    #[test]
    fn theme_muted_text_uses_muted_color() {
        let theme = Theme::dark();

        let style = theme.text_style(TextRole::Muted);

        assert_eq!(style.color, theme.colors.text_muted);
    }

    #[test]
    fn theme_section_title_is_semibold_body_text() {
        let theme = Theme::dark();

        let style = theme.text_style(TextRole::SectionTitle);

        assert_eq!(style.size, 14.0);
        assert_eq!(style.weight, FontWeight::Semibold);
        assert_eq!(style.color, theme.colors.text);
    }

    #[test]
    fn theme_surfaces_step_from_the_window_to_controls() {
        let colors = Theme::dark().colors;
        let steps = [
            colors.drawing_ground,
            colors.background,
            colors.drawing_shell,
            colors.surface,
            colors.surface_hover,
            colors.control,
            colors.control_hover,
            colors.key_assigned,
            colors.key_assigned_hover,
        ];

        for pair in steps.windows(2) {
            assert!(pair[0].luminance() < pair[1].luminance(), "{pair:?}");
        }
    }

    #[test]
    fn theme_has_strong_colors_only_for_states_with_a_meaning() {
        let colors = Theme::dark().colors;
        let strength = |color: Color| {
            let channels = [color.r, color.g, color.b];
            channels.iter().max().unwrap() - channels.iter().min().unwrap()
        };

        for neutral in [
            colors.background,
            colors.surface,
            colors.surface_hover,
            colors.drawing_ground,
            colors.drawing_shell,
            colors.drawing_raised,
            colors.control,
            colors.control_hover,
            colors.control_pressed,
            colors.control_outline,
            colors.line,
            colors.text,
            colors.text_muted,
            colors.text_on_accent,
            colors.accent,
            colors.accent_hover,
            colors.accent_pressed,
            colors.selected_disabled,
            colors.key_assigned,
            colors.key_assigned_hover,
            colors.track,
            colors.scroll_bar,
            colors.focus,
            colors.mark_quiet,
        ] {
            assert!(strength(neutral) <= 24, "{neutral:?}");
        }
        for strong in [colors.success, colors.warning, colors.danger] {
            assert!(strength(strong) >= 96, "{strong:?}");
        }
    }

    /// What lies over something else must hide it, and Windows takes no opacity for the
    /// frame of the window.
    #[test]
    fn theme_lines_and_faces_are_opaque() {
        let colors = Theme::dark().colors;

        for color in [
            colors.drawing_ground,
            colors.drawing_shell,
            colors.drawing_raised,
            colors.control_outline,
            colors.line,
            colors.selected_disabled,
            colors.key_assigned,
            colors.key_assigned_hover,
            colors.failure_surface,
        ] {
            assert_eq!(color.a, 255, "{color:?}");
        }
    }

    #[test]
    fn theme_text_has_enough_contrast_where_it_occurs() {
        let colors = Theme::dark().colors;
        let page = [
            colors.background,
            colors.surface,
            colors.surface_hover,
            colors.control,
            colors.control_hover,
            colors.control_pressed,
            colors.drawing_ground,
            colors.drawing_shell,
        ];
        let filled = [
            colors.selected_disabled,
            colors.key_assigned,
            colors.key_assigned_hover,
            colors.failure_surface,
        ];
        let accents = [
            colors.accent,
            colors.accent_hover,
            colors.accent_pressed,
            // The result of a disabled row of spans.
            colors.text_muted,
        ];
        let messages = [colors.failure_surface];
        // A sign or a state beside its text, also on an item of the bar in each of its states,
        // but never on a control under the mouse.
        let still = [
            colors.background,
            colors.surface,
            colors.control,
            colors.control_pressed,
        ];

        for (name, color, surfaces) in [
            ("text", colors.text, &page[..]),
            ("text", colors.text, &filled[..]),
            ("text_muted", colors.text_muted, &page[..]),
            ("text_muted", colors.text_muted, &messages[..]),
            ("text_on_accent", colors.text_on_accent, &accents[..]),
            ("success", colors.success, &still[..]),
            ("warning", colors.warning, &still[..]),
            // The sign on a part of a drawing under the mouse.
            ("warning", colors.warning, &[colors.control_hover][..]),
            // The text of a badge of a warning.
            (
                "text_on_accent",
                colors.text_on_accent,
                &[colors.warning][..],
            ),
            ("danger", colors.danger, &still[..]),
            ("danger", colors.danger, &messages[..]),
        ] {
            for surface in surfaces {
                let ratio = color.contrast(*surface);

                assert!(ratio >= 4.5, "{name}: {ratio:.2} on {surface:?}");
            }
        }
    }

    /// WCAG asks for 3:1 where a control or its state is told from what is round it. Not
    /// asked for on `control_hover`: `control_outline` (2.9:1), where the face already
    /// shows the state, and `mark_quiet`: on a tile under the mouse (2.88:1), and on `track`
    /// behind a disabled slider or equalizer (2.35:1).
    #[test]
    fn theme_outlines_and_marks_are_seen_where_they_lie() {
        let colors = Theme::dark().colors;
        let faces = [
            colors.background,
            colors.surface,
            colors.control,
            colors.control_pressed,
        ];

        for (name, color, surfaces) in [
            ("control_outline", colors.control_outline, &faces[..]),
            (
                "control_outline",
                colors.control_outline,
                &[colors.failure_surface][..],
            ),
            ("accent", colors.accent, &faces[..]),
            (
                "accent",
                colors.accent,
                &[colors.control_hover, colors.track][..],
            ),
            // The knob of a switch that is off, under the mouse.
            (
                "text",
                colors.text,
                &[colors.control_hover, colors.control_pressed][..],
            ),
            (
                "text_on_accent",
                colors.text_on_accent,
                &[colors.accent, colors.accent_hover, colors.accent_pressed][..],
            ),
            ("focus", colors.focus, &faces[..]),
            // The ring round a key of a drawing and the outline of the name over it.
            ("focus", colors.focus, &[colors.drawing_ground][..]),
            (
                "text_muted",
                colors.text_muted,
                &[colors.drawing_ground][..],
            ),
            (
                "mark_quiet",
                colors.mark_quiet,
                &[colors.surface, colors.control, colors.control_pressed][..],
            ),
            (
                "scroll_bar",
                colors.scroll_bar,
                &[colors.background, colors.surface][..],
            ),
            (
                "text_muted",
                colors.text_muted,
                &[
                    colors.surface,
                    colors.control,
                    colors.control_pressed,
                    colors.track,
                    colors.selected_disabled,
                ][..],
            ),
        ] {
            for surface in surfaces {
                let ratio = color.contrast(*surface);

                assert!(ratio >= 3.0, "{name}: {ratio:.2} on {surface:?}");
            }
        }
        let on_hover = colors.mark_quiet.contrast(colors.control_hover);
        assert!(on_hover >= 2.8, "{on_hover:.2}");
        let on_track = colors.mark_quiet.contrast(colors.track);
        assert!(on_track >= 2.3, "{on_track:.2}");
        assert!(Theme::dark().metrics.scroll_bar_area <= Theme::dark().spacing.m);
    }

    #[test]
    fn theme_neighboring_states_differ() {
        /// The two nearest, a card and the trough in it, have 1.0997.
        const LEAST: f32 = 1.09;
        let colors = Theme::dark().colors;

        for (name, states) in [
            (
                "control",
                &[
                    colors.control,
                    colors.control_hover,
                    colors.control_pressed,
                    colors.surface,
                ][..],
            ),
            (
                "accent",
                &[colors.accent, colors.accent_hover, colors.accent_pressed],
            ),
            (
                "key",
                &[
                    colors.control,
                    colors.key_assigned,
                    colors.key_assigned_hover,
                    colors.background,
                    colors.accent,
                ],
            ),
            (
                "choice",
                &[colors.accent, colors.selected_disabled, colors.control],
            ),
            ("outline", &[colors.control_outline, colors.line]),
            (
                "switch",
                &[colors.surface, colors.accent, colors.selected_disabled],
            ),
            (
                "link on a message",
                &[
                    colors.failure_surface,
                    colors.control_hover,
                    colors.control_pressed,
                ],
            ),
            (
                "item of the bar",
                &[
                    colors.background,
                    colors.surface,
                    colors.control_pressed,
                    colors.control,
                ],
            ),
            (
                "bar of a time line",
                &[
                    colors.control_pressed,
                    colors.text_muted,
                    colors.text,
                    colors.focus,
                ],
            ),
            (
                "progress bar on a card",
                &[colors.surface, colors.control_pressed, colors.text_muted],
            ),
        ] {
            for (index, state) in states.iter().enumerate() {
                for other in &states[..index] {
                    let ratio = state.contrast(*other);

                    assert!(
                        ratio >= LEAST,
                        "{name}: {ratio:.3} between {other:?} and {state:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn theme_success_is_not_the_accent() {
        let colors = Theme::dark().colors;

        assert_ne!(colors.success, colors.accent);
    }

    #[test]
    fn text_roles_use_the_display_family_for_large_text_only() {
        let theme = Theme::dark();
        let family = |role| theme.text_style(role).family;

        for role in [TextRole::PageTitle, TextRole::Display] {
            assert_eq!(family(role), FontFamily::Display, "{role:?}");
        }
        for role in [
            TextRole::Body,
            TextRole::Muted,
            TextRole::Warning,
            TextRole::Caption,
            TextRole::Heading,
            TextRole::SectionTitle,
            TextRole::Control,
            TextRole::ControlSelected,
            TextRole::Link,
        ] {
            assert_eq!(family(role), FontFamily::Text, "{role:?}");
        }
    }

    #[test]
    fn fonts_fall_back_to_segoe_ui() {
        let fonts = Theme::dark().fonts;

        assert_eq!(fonts.text.last(), Some(&"Segoe UI"));
        assert_eq!(fonts.display, ["Segoe UI Variable Display", "Segoe UI"]);
        assert_eq!(fonts.icon.last(), Some(&"Segoe MDL2 Assets"));
    }

    #[test]
    fn color_contrast_goes_from_1_to_21() {
        let (black, white) = (Color::from_hex(0), Color::from_hex(0xFF_FF_FF));

        assert!((black.contrast(white) - 21.0).abs() < 0.01);
        assert!((white.contrast(white) - 1.0).abs() < 0.01);
    }

    #[test]
    fn color_readable_on_keeps_a_readable_color_and_lightens_a_dark_one() {
        let (black, white) = (Color::from_hex(0), Color::from_hex(0xFF_FF_FF));
        let (yellow, blue) = (Color::from_hex(0xFF_FF_00), Color::from_hex(0x00_00_FF));

        assert_eq!(yellow.readable_on(black, white), yellow);
        let light_blue = blue.readable_on(black, white);
        assert!(light_blue.contrast(black) >= 4.5);
        assert!(light_blue.b > light_blue.r, "still blue: {light_blue:?}");
        assert!(white.readable_on(white, black).contrast(white) >= 4.5);
    }
}
