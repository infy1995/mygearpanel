//! Design tokens: every color, size, radius, font and icon the UI uses.
//!
//! Widgets never contain literal colors or sizes; they ask the [`Theme`].
//! A new look is a change here, not in a widget. Text looks are named by
//! purpose ([`TextRole`]) and turned into a concrete [`TextStyle`] by
//! [`Theme::text_style`].

use crate::canvas::{FontWeight, TextAlign, TextStyle};
use crate::geometry::Size;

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
    /// The name of the app in the sidebar.
    CardTitle,
    /// The title of a card with settings: as large as normal text, semibold.
    SectionTitle,
    /// The title of a page or of the app.
    PageTitle,
    /// A large bold number, e.g. "1600".
    Display,
    /// Text of a button or other control.
    Control,
    /// Text of a control in its selected state.
    ControlSelected,
    /// Clickable text.
    Link,
}

/// All colors of the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colors {
    /// Sidebar navigation background.
    pub sidebar: Color,
    /// Window background.
    pub background: Color,
    /// Cards and other raised surfaces.
    pub surface: Color,
    /// A card or row under the mouse.
    pub surface_hover: Color,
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
    /// The brand color: active state, selection and progress.
    ///
    /// It carries no meaning such as "good" or "charging"; states with a
    /// meaning use [`Colors::success`], [`Colors::warning`] and
    /// [`Colors::danger`].
    pub accent: Color,
    /// Accent under the mouse.
    pub accent_hover: Color,
    /// Accent being pressed; also the start of accent gradients.
    pub accent_pressed: Color,
    /// A chosen value that cannot be changed now.
    pub selected_disabled: Color,
    /// A key of a drawing that has a function, over the face of the key.
    pub key_assigned: Color,
    /// Such a key under the mouse.
    pub key_assigned_hover: Color,
    /// A good state: charging, fully charged, a setting applied.
    pub success: Color,
    /// A state that needs attention soon, e.g. a low battery.
    pub warning: Color,
    /// A failure or a critical state, e.g. an empty battery.
    pub danger: Color,
    /// A faint warning tint behind a message that needs attention.
    pub warning_subtle: Color,
    /// A faint danger tint behind a message about a failure.
    pub danger_subtle: Color,
    /// Clickable text.
    pub link: Color,
    /// Clickable text under the mouse.
    pub link_hover: Color,
    /// Behind a message about a failure.
    pub failure_surface: Color,
    /// Unfilled part of progress bars and gauges.
    pub track: Color,
    /// The scroll bar while the mouse is elsewhere.
    pub scroll_bar: Color,
    /// The keyboard focus ring.
    pub focus: Color,
    /// The line of a chart while the battery is not used.
    pub chart_rested: Color,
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
    /// Buttons, banners and focus rings.
    pub medium: f32,
    /// Cards.
    pub large: f32,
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
    /// Card titles.
    pub card_title: f32,
    /// Page titles.
    pub page_title: f32,
    /// Big numbers.
    pub display: f32,
}

/// Stroke widths and fixed sizes of controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Borders of cards and controls.
    pub border_width: f32,
    /// The keyboard focus ring.
    pub focus_width: f32,
    /// Height of buttons, segments and tabs.
    pub control_height: f32,
    /// Horizontal padding inside buttons, segments and tabs.
    pub control_padding: f32,
    /// Largest width of the content of a page, so a switch stays near its
    /// label in a wide window.
    pub content_max_width: f32,
    /// Largest width of the content of a page of a device, see
    /// [`Theme::drawing_page_width`].
    pub drawing_page_max_width: f32,
    /// How much wider such a page may be than the window is high, so what is
    /// below the drawing stays in view.
    pub drawing_page_ratio: f32,
    /// Free space that stays right of the content of a page before the content
    /// moves to the middle: in a window that is hardly wider than the content
    /// it begins where it does in a narrow one.
    pub content_slack: f32,
    /// Smallest width of a tile when half as many again stand side by side.
    pub tile_min_width: f32,
    /// Smallest width of a group of names and controls beside another group.
    pub group_min_width: f32,
    /// Width of the title of a card that has its controls beside it.
    pub title_width: f32,
    /// Largest width of a popup.
    pub popup_max_width: f32,
    /// Width of the labels before sliders, so all sliders start in one line.
    pub row_label_width: f32,
    /// Width of the sample of one key of a keyboard; it is as large as on the
    /// drawing of the keyboard.
    pub key_sample_width: f32,
    /// Width of the sidebar navigation rail.
    pub sidebar_width: f32,
    /// Height of navigation items in the sidebar.
    pub nav_item_height: f32,
    /// Width of the accent bar on the left edge of the selected item.
    pub nav_bar_width: f32,
    /// Thickness of progress bars.
    pub progress_height: f32,
    /// Height of a field to choose a color on, and of the strip beside it.
    pub color_field_height: f32,
    /// Width of the strip of the values of a color.
    pub color_strip_width: f32,
    /// Diameter of the thumb of sliders.
    pub slider_thumb: f32,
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
                sidebar: Color::from_hex(0x0e_14_15),
                background: Color::from_hex(0x14_1b_1c),
                surface: Color::from_hex(0x1d_26_27),
                surface_hover: Color::from_hex(0x25_30_31),
                control: Color::from_hex(0x29_36_37),
                control_hover: Color::from_hex(0x2e_3c_3d),
                control_pressed: Color::from_hex(0x22_2e_2f),
                control_outline: Color::rgba(255, 255, 255, 0x17),
                line: Color::rgba(255, 255, 255, 0x17),
                text: Color::from_hex(0xf2_f2_f2),
                text_muted: Color::from_hex(0x9c_a7_a7),
                // Dark teal text: about 7.6:1 on the accent, well above the
                // 4.5:1 that WCAG asks for (white text would reach only 2:1).
                text_on_accent: Color::from_hex(0x06_24_24),
                // Teal, MyGearPanel's own brand color. Hover is lighter and
                // pressed darker, both with the same hue.
                accent: Color::from_hex(0x2b_c4_c4),
                accent_hover: Color::from_hex(0x4f_d3_d3),
                accent_pressed: Color::from_hex(0x22_a7_a7),
                selected_disabled: Color::rgba(0x2b, 0xc4, 0xc4, 0x2a),
                key_assigned: Color::rgba(0x2b, 0xc4, 0xc4, 0x2a),
                key_assigned_hover: Color::rgba(0x2b, 0xc4, 0xc4, 0x2a),
                success: Color::from_hex(0x6c_c2_4a),
                warning: Color::from_hex(0xe8_b3_39),
                danger: Color::from_hex(0xef_64_61),
                warning_subtle: Color::rgba(0xe8, 0xb3, 0x39, 0x24),
                danger_subtle: Color::rgba(0xef, 0x64, 0x61, 0x24),
                failure_surface: Color::rgba(0xef, 0x64, 0x61, 0x24),
                link: Color::from_hex(0x5e_b1_ff),
                link_hover: Color::from_hex(0x8c_c8_ff),
                track: Color::from_hex(0x2f_3d_3e),
                // About 3.4:1 on the window: seen, but quieter than a text.
                scroll_bar: Color::from_hex(0x65_73_74),
                focus: Color::from_hex(0xff_ff_ff),
                chart_rested: Color::from_hex(0x9c_a7_a7),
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
                medium: 8.0,
                large: 12.0,
                full: 1000.0,
            },
            font_sizes: FontSizes {
                caption: 12.0,
                body: 14.0,
                card_title: 16.0,
                page_title: 26.0,
                display: 32.0,
            },
            metrics: Metrics {
                border_width: 1.0,
                focus_width: 2.0,
                control_height: 32.0,
                control_padding: 14.0,
                content_max_width: 760.0,
                drawing_page_max_width: 1240.0,
                drawing_page_ratio: 1.2,
                content_slack: 48.0,
                tile_min_width: 160.0,
                group_min_width: 500.0,
                title_width: 280.0,
                popup_max_width: 360.0,
                row_label_width: 160.0,
                key_sample_width: 52.0,
                sidebar_width: 232.0,
                nav_item_height: 40.0,
                nav_bar_width: 3.0,
                progress_height: 6.0,
                color_field_height: 160.0,
                color_strip_width: 24.0,
                slider_thumb: 18.0,
                equalizer_height: 136.0,
                bar_name_width: 96.0,
                bar_value_width: 128.0,
                chart_height: 184.0,
                ring_width: 6.0,
                icon_size: 16.0,
                icon_size_large: 20.0,
                ring_diameter: 64.0,
                switch_width: 40.0,
                switch_height: 20.0,
                scroll_bar_width: 6.0,
                scroll_bar_width_active: 8.0,
                scroll_bar_area: 12.0,
                scroll_thumb_min: 40.0,
            },
            fonts: Fonts {
                text: &["Segoe UI Variable Text", "Segoe UI"],
                icon: &["Segoe Fluent Icons", "Segoe MDL2 Assets"],
            },
        }
    }

    /// Returns the largest width of a page with a drawing of a keyboard; the pages
    /// of other devices are as wide. `room` is as wide as the place for the content
    /// and as high as the window.
    ///
    /// The larger drawing pushes down what is below it. That pays only where the
    /// controls there need fewer rows, from a page of `useful` on: with less room
    /// the page is as wide as one without a device. From there it grows with the window
    /// up to [`Metrics::drawing_page_max_width`].
    #[must_use]
    pub fn drawing_page_width(&self, room: Size, useful: f32) -> f32 {
        let metrics = &self.metrics;
        if room.width < useful {
            return metrics.content_max_width;
        }
        let beside = room.width - 2.0 * metrics.content_slack;
        let width = beside.min(room.height * metrics.drawing_page_ratio);
        width.min(metrics.drawing_page_max_width).max(useful)
    }

    /// Returns how wide `columns` columns of `width` are with `gap` between them.
    #[must_use]
    pub fn columns_width(&self, columns: usize, width: f32, gap: Space) -> f32 {
        let count = f32::from(u16::try_from(columns).unwrap_or(u16::MAX));
        count * width + (count - 1.0).max(0.0) * self.spacing.get(gap)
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
            TextRole::Body | TextRole::Control => (sizes.body, FontWeight::Regular, colors.text),
            TextRole::Muted => (sizes.body, FontWeight::Regular, colors.text_muted),
            TextRole::Warning => (sizes.body, FontWeight::Regular, colors.warning),
            TextRole::Caption => (sizes.caption, FontWeight::Regular, colors.text_muted),
            TextRole::CardTitle => (sizes.card_title, FontWeight::Semibold, colors.text),
            TextRole::PageTitle => (sizes.page_title, FontWeight::Semibold, colors.text),
            TextRole::Display => (sizes.display, FontWeight::Bold, colors.text),
            TextRole::SectionTitle | TextRole::ControlSelected => {
                (sizes.body, FontWeight::Semibold, colors.text)
            }
            TextRole::Link => (sizes.body, FontWeight::Regular, colors.link),
        };
        TextStyle {
            size,
            weight,
            color,
            align: TextAlign::Start,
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
    fn theme_display_text_is_largest_and_bold() {
        let theme = Theme::dark();

        let display = theme.text_style(TextRole::Display);
        let body = theme.text_style(TextRole::Body);

        assert!(display.size > body.size);
        assert_eq!(display.weight, FontWeight::Bold);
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
    fn theme_surfaces_step_from_sidebar_to_controls() {
        let colors = Theme::dark().colors;
        let level = |color: Color| u32::from(color.r) + u32::from(color.g) + u32::from(color.b);

        assert!(level(colors.sidebar) < level(colors.background));
        assert!(level(colors.background) < level(colors.surface));
        assert!(level(colors.surface) < level(colors.control));
        assert!(colors.background.g > colors.background.r + 6, "teal tint");
    }

    #[test]
    fn theme_muted_text_has_enough_contrast() {
        let colors = Theme::dark().colors;

        for background in [
            colors.sidebar,
            colors.background,
            colors.surface,
            colors.surface_hover,
            // Also the detail line of a selected sidebar item.
            colors.control,
            colors.control_hover,
            colors.control_pressed,
        ] {
            let ratio = colors.text_muted.contrast(background);

            assert!(ratio >= 4.5, "contrast {ratio:.2} on {background:?}");
        }
    }

    #[test]
    fn theme_text_on_accent_has_enough_contrast() {
        let colors = Theme::dark().colors;

        for background in [colors.accent, colors.accent_hover, colors.accent_pressed] {
            let ratio = colors.text_on_accent.contrast(background);

            assert!(ratio >= 4.5, "contrast {ratio:.2} on {background:?}");
        }
    }

    #[test]
    fn theme_warning_text_on_a_card_has_enough_contrast() {
        let colors = Theme::dark().colors;

        let ratio = colors.warning.contrast(colors.surface);

        assert!(ratio >= 4.5, "contrast {ratio:.2}");
    }

    #[test]
    fn theme_page_with_a_drawing_grows_with_the_window_between_two_widths() {
        let theme = Theme::dark();
        let width = |width, height| theme.drawing_page_width(Size::new(width, height), 1000.0);

        assert_eq!(width(804.0, 760.0), 760.0, "a new window");
        assert_eq!(width(999.0, 1400.0), 760.0, "too little for a gain");
        assert_eq!(width(1000.0, 1400.0), 1000.0);
        assert_eq!(width(1200.0, 1400.0), 1104.0, "room beside it");
        assert_eq!(width(1624.0, 700.0), 1000.0, "a low window");
        assert_eq!(width(2264.0, 1400.0), 1240.0);
    }

    #[test]
    fn theme_width_of_columns_counts_the_gaps_between_them() {
        let theme = Theme::dark();

        assert_eq!(theme.columns_width(1, 100.0, Space::S), 100.0);
        assert_eq!(theme.columns_width(3, 100.0, Space::S), 316.0);
    }

    /// WCAG asks for 3:1 where a control is told from what is round it.
    #[test]
    fn theme_scroll_bar_is_seen_where_it_lies() {
        let colors = Theme::dark().colors;
        for behind in [colors.background, colors.sidebar] {
            let ratio = colors.scroll_bar.contrast(behind);
            assert!(ratio >= 3.0, "contrast {ratio:.2}");
        }
        assert!(Theme::dark().metrics.scroll_bar_area <= Theme::dark().spacing.m);
    }

    #[test]
    fn theme_text_of_a_badge_on_a_card_has_enough_contrast() {
        let colors = Theme::dark().colors;
        let background = blend(colors.warning_subtle, colors.surface);

        let ratio = colors.text.contrast(background);

        assert!(ratio >= 4.5, "contrast {ratio:.2}");
    }

    #[test]
    fn theme_success_is_not_the_accent() {
        let colors = Theme::dark().colors;

        assert_ne!(colors.success, colors.accent);
    }

    #[test]
    fn theme_lists_fallback_fonts() {
        let fonts = Theme::dark().fonts;

        assert_eq!(fonts.text.last(), Some(&"Segoe UI"));
        assert_eq!(fonts.icon.last(), Some(&"Segoe MDL2 Assets"));
    }

    #[test]
    fn blend_of_transparent_keeps_under_and_of_opaque_gives_top() {
        let under = Color::from_hex(0x10_20_30);
        let top = Color::from_hex(0xa0_b0_c0);

        assert_eq!(blend(top.with_alpha(0), under), under);
        assert_eq!(blend(top, under), top);
    }

    /// Returns `top` painted over the opaque color `under`.
    fn blend(top: Color, under: Color) -> Color {
        let alpha = u16::from(top.a);
        let mix = |top: u8, under: u8| {
            let sum = u16::from(top) * alpha + u16::from(under) * (255 - alpha);
            u8::try_from((sum + 127) / 255).unwrap_or(u8::MAX)
        };
        Color::rgba(
            mix(top.r, under.r),
            mix(top.g, under.g),
            mix(top.b, under.b),
            255,
        )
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
