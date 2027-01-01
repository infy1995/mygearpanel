//! The picker that chooses one color: a field with a strip, the color as numbers
//! and ready colors. Every page that asks for a color shows this one.
//!
//! While the user drags, only the pictures of the color follow ([`ColorPick`]). The
//! device gets the color once, when the mouse is let go.

use std::collections::BTreeSet;
use std::sync::Arc;

use mygearpanel_core::{PartId, RgbColor};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    ChoiceButton, ColorField, ColorStrip, ColorSwatch, HexField, Label, NumberField, Picking,
};
use mygearpanel_ui::{Align, Color, Element, Hsv, Length, Space, TextRole};

use crate::app::Msg;
use crate::keyboard_page::ui_color;
use crate::preferences::MAX_LAST_COLORS;
use crate::setting_rows::{HeldKey, centered, row_name};
use crate::settings_store::DeviceKey;

/// Ready colors, before the one for no light.
const PRESETS: [RgbColor; 8] = [
    RgbColor::new(0xFF, 0x00, 0x00),
    RgbColor::new(0xFF, 0x66, 0x00),
    RgbColor::new(0xFF, 0xCC, 0x00),
    RgbColor::new(0x00, 0xCC, 0x44),
    RgbColor::new(0x00, 0xCC, 0xFF),
    RgbColor::new(0x00, 0x55, 0xFF),
    RgbColor::new(0x99, 0x33, 0xFF),
    RgbColor::new(0xFF, 0xFF, 0xFF),
];

/// The color of a light that is off.
pub(crate) const BLACK: RgbColor = RgbColor::new(0, 0, 0);

/// Tells whether the picker offers `color` by itself: a ready color, or the one
/// for no light.
pub(crate) fn is_ready_color(color: RgbColor) -> bool {
    color == BLACK || PRESETS.contains(&color)
}

/// Returns what a screen reader is told for `color`: the word of a ready color or of no
/// light, else its code as the picker shows it.
pub(crate) fn color_name(color: RgbColor, strings: &Strings) -> String {
    let ready = PRESETS.iter().position(|&preset| preset == color);
    match ready {
        Some(at) => strings.color_names[at].to_owned(),
        None if color == BLACK => strings.color_off.to_owned(),
        None => format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b),
    }
}

/// The names of the parts of a color, the same in every language.
const CHANNELS: [&str; 3] = ["R", "G", "B"];

/// What a color is for. The picker has it as its key, so a drag ends when the picker
/// is for something else.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ColorTarget {
    /// The device whose color it is.
    pub device: DeviceKey,
    /// What has the color.
    pub place: ColorPlace,
}

/// What has a color on a device.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ColorPlace {
    /// These parts of a keyboard that MyGearPanel controls, or all of them if
    /// there are none, in the profile with this number.
    /// Every control of the picker has a copy, so they are shared.
    Parts(usize, Arc<BTreeSet<PartId>>),
    /// The first (0) or second color of the lighting effect of such a keyboard, in
    /// the profile with this number.
    Effect(usize, usize),
    /// Every light of a keyboard with one color.
    Static,
    /// The light that a keyboard stores and computes itself.
    StoredLight,
    /// These keys of a keyboard that stores their colors, or all of them if there are
    /// none. Shared like [`Self::Parts`].
    StoredKeys(Arc<BTreeSet<PartId>>),
    /// The color with this number of the blend over these keys, which are
    /// [`Self::Parts`] or [`Self::StoredKeys`].
    Blend(Arc<Self>, usize),
}

impl ColorPlace {
    /// Returns the keys that a blend is over; anything else as it is.
    pub(crate) fn over_keys(&self) -> &Self {
        match self {
            Self::Blend(keys, _) => keys,
            other => other,
        }
    }

    /// Returns the keys that it is for, none for all; `None` if it is not about single
    /// keys.
    pub(crate) fn keys(&self) -> Option<&BTreeSet<PartId>> {
        match self {
            Self::Parts(_, parts) | Self::StoredKeys(parts) => Some(parts),
            Self::Blend(keys, _) => keys.keys(),
            Self::Effect(..) | Self::Static | Self::StoredLight => None,
        }
    }
}

/// A color that the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    /// On the field or the strip.
    Hsv(Hsv),
    /// By its code, its parts or as a ready color: it is taken as it is.
    Exact(RgbColor),
}

/// The color of a [`ColorTarget`] as its device has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CurrentColor {
    /// The chosen color; `None` if there are several or nobody knows it.
    pub selected: Option<RgbColor>,
    /// The color that the picker starts from.
    pub start: RgbColor,
}

impl CurrentColor {
    /// Creates the one `color` that is chosen.
    pub const fn one(color: RgbColor) -> Self {
        Self {
            selected: Some(color),
            start: color,
        }
    }
}

/// Where the user is on the picker for a color.
///
/// The hue of black and the like is only known here, so it stays after the color
/// was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorPick {
    target: ColorTarget,
    /// Where the ring and the strip are without a drag, before the color of the
    /// device is followed.
    at: Hsv,
    /// Where they are while the user drags.
    dragged: Option<Hsv>,
}

impl ColorPick {
    /// Starts at the color `start` of `target`.
    pub(crate) fn new(target: ColorTarget, start: RgbColor) -> Self {
        Self {
            target,
            at: Hsv::of(ui_color(start)),
            dragged: None,
        }
    }

    /// Tells whether it is for `target`.
    pub(crate) fn is_for(&self, target: &ColorTarget) -> bool {
        self.target == *target
    }

    /// Follows the user to `picked` on a picker that starts from `start`. Returns the
    /// color to send, if the user is done with it.
    pub(crate) fn follow(
        &mut self,
        start: RgbColor,
        picked: Picked,
        how: Picking,
    ) -> Option<RgbColor> {
        let at = self.shown_at(start);
        match (picked, how) {
            (_, Picking::Cancelled) => {
                self.dragged = None;
                None
            }
            (Picked::Hsv(hsv), Picking::Preview) => {
                self.dragged = Some(hsv);
                None
            }
            // A color that is taken as it is has no drag.
            (Picked::Exact(_), Picking::Preview) => None,
            (Picked::Hsv(hsv), Picking::Released | Picking::Stepped) => {
                self.dragged = None;
                self.at = hsv;
                Some(color_at(hsv, at, start))
            }
            (Picked::Exact(color), Picking::Released | Picking::Stepped) => {
                self.dragged = None;
                self.at = at.keeping(ui_color(color));
                Some(color)
            }
        }
    }

    /// Returns the color to show for `target` while the user drags. It goes only to
    /// what draws a color, never to a control that sends one.
    pub(crate) fn preview(&self, target: &ColorTarget, start: RgbColor) -> Option<RgbColor> {
        let hsv = self.dragged.filter(|_| self.is_for(target))?;
        Some(color_at(hsv, self.shown_at(start), start))
    }

    /// Returns where the ring and the strip are without a drag for the color
    /// `start`.
    fn shown_at(&self, start: RgbColor) -> Hsv {
        self.at.keeping(ui_color(start))
    }
}

/// Returns the color at `hsv` for a picker whose ring stands at `at` for the color
/// `start`: many colors have their ring there, so `start` stays as it is.
fn color_at(hsv: Hsv, at: Hsv, start: RgbColor) -> RgbColor {
    if hsv == at { start } else { rgb(hsv.color()) }
}

/// Returns `color` without its opacity.
const fn rgb(color: Color) -> RgbColor {
    RgbColor::new(color.r, color.g, color.b)
}

/// The picker for the color of one target.
#[derive(Debug, Clone)]
pub(crate) struct ColorPicker<'a> {
    /// What the color is for.
    pub target: ColorTarget,
    /// The color it has.
    pub current: CurrentColor,
    /// The colors used last, newest first, on all devices.
    pub last_colors: &'a [RgbColor],
    /// Where the user is on a picker, maybe on another one.
    pub pick: Option<&'a ColorPick>,
    /// Whether the color can be changed now.
    pub enabled: bool,
    /// What a held key does.
    pub held: HeldKey,
    /// Whether the user is asked for a key whose color it gets; `None` where there are
    /// no keys with colors.
    pub from_key: Option<bool>,
}

impl ColorPicker<'_> {
    /// Returns the color to show for the target while the user drags.
    pub fn preview(&self) -> Option<RgbColor> {
        self.pick?.preview(&self.target, self.current.start)
    }

    /// Returns the message for `color`, chosen as `how` says.
    pub fn msg(&self, color: Picked, how: Picking) -> Msg {
        Msg::PickColor {
            target: self.target.clone(),
            color,
            how,
        }
    }

    /// Returns the field, the strip beside it and the color as numbers.
    fn picker(&self, strings: &Strings) -> Element<Msg> {
        let start = self.current.start;
        let pick = self.pick.filter(|pick| pick.is_for(&self.target));
        let hsv = pick.map_or_else(
            || Hsv::of(ui_color(start)),
            |pick| pick.dragged.unwrap_or(pick.shown_at(start)),
        );
        let on_pick = || {
            let target = self.target.clone();
            move |hsv, how| Msg::PickColor {
                target: target.clone(),
                color: Picked::Hsv(hsv),
                how,
            }
        };
        let field = ColorField::new(hsv).enabled(self.enabled);
        let strip = ColorStrip::new(hsv).enabled(self.enabled);
        let (field, strip) = match self.held {
            HeldKey::Repeats => (field, strip),
            HeldKey::MovesOnce => (field.once_per_press(), strip.once_per_press()),
        };
        let field = Element::from(field.on_pick(on_pick())).told(strings.color);
        let strip = Element::from(strip.on_pick(on_pick())).told(strings.color_brightness);
        // The rings reach over the edges, so the gap is wider than that.
        Element::row(vec![
            field,
            strip,
            self.numbers(self.preview().unwrap_or(start), strings),
        ])
        .key(&self.target)
        .spacing(Space::M)
        .align(Align::Stretch)
    }

    /// Returns a sample of `color` with its code, its red, green and blue part, and for keys
    /// the button that takes the color of one.
    fn numbers(&self, color: RgbColor, strings: &Strings) -> Element<Msg> {
        let sample = ColorSwatch::sample(ui_color(color)).enabled(self.enabled);
        let sample = Element::from(sample).told(color_name(color, strings));
        let target = self.target.clone();
        let code = HexField::new(ui_color(color))
            .enabled(self.enabled)
            .on_commit(move |color| {
                Some(Msg::PickColor {
                    target: target.clone(),
                    color: Picked::Exact(rgb(color)),
                    how: Picking::Released,
                })
            });
        let channels = CHANNELS.into_iter().enumerate().map(|(at, name)| {
            let name = Label::new(name).role(TextRole::Muted);
            // The ready colors red, green and blue name the parts of a color.
            let told = strings.color_names[[0, 3, 5][at]];
            let field = Element::from(self.channel(color, at)).told(told);
            let field = field.width(Length::Fill);
            let column = Element::column(vec![centered(vec![name.into()]), field]);
            column.spacing(Space::Xs).key(at).width(Length::Fill)
        });
        let channels = Element::row(channels.collect()).spacing(Space::S);
        let code = Element::from(code).told(strings.color).width(Length::Fill);
        let first = Element::row(vec![sample, code]).spacing(Space::S);
        let mut column = vec![first, channels];
        // Over the whole column, so it keeps its width whichever of its two texts it says.
        column.extend(
            self.from_key
                .map(|is_asked| self.key_button(is_asked, strings)),
        );
        Element::column(column)
            .spacing(Space::M)
            .width_from_theme(|theme| theme.metrics.color_numbers_width)
    }

    /// Returns the button that takes the color of a key on the drawing, or ends that.
    fn key_button(&self, is_asked: bool, strings: &Strings) -> Element<Msg> {
        // While it waits, it says what the user does next.
        let label = if is_asked {
            strings.take_color_hint
        } else {
            strings.take_color
        };
        let button = ChoiceButton::new(label, is_asked);
        let target = (!is_asked).then(|| self.target.clone());
        let button = if self.enabled {
            button.on_click(Msg::TakeColor(target))
        } else {
            button
        };
        Element::from(button).key("from key").width(Length::Fill)
    }

    /// Returns the field for the part `at` of `color`: 0 is red, 1 green, 2 blue.
    fn channel(&self, color: RgbColor, at: usize) -> NumberField<Msg> {
        let parts = [color.r, color.g, color.b];
        let value = parts[at];
        let with = move |value: u8| {
            let mut parts = parts;
            parts[at] = value;
            Picked::Exact(RgbColor::new(parts[0], parts[1], parts[2]))
        };
        let (typed, stepped) = (self.target.clone(), self.target.clone());
        let field = NumberField::new(u32::from(value))
            .digits(3)
            .enabled(self.enabled)
            .on_commit(move |number| {
                Some(Msg::PickColor {
                    target: typed.clone(),
                    color: with(u8::try_from(number).unwrap_or(u8::MAX)),
                    how: Picking::Released,
                })
            })
            .on_step(move |steps| {
                let next = (i32::from(value) + steps).clamp(0, i32::from(u8::MAX));
                let next = u8::try_from(next).ok().filter(|&next| next != value)?;
                Some(Msg::PickColor {
                    target: stepped.clone(),
                    color: with(next),
                    how: Picking::Stepped,
                })
            });
        self.held.field(field)
    }

    /// Returns the ready colors in one line, and the row of the colors used last, which has
    /// its place also while there are none.
    fn swatches(&self, strings: &Strings) -> [Element<Msg>; 2] {
        let swatch = |color: RgbColor| {
            let name = color_name(color, strings);
            let swatch = ColorSwatch::new(ui_color(color));
            let swatch = if color == BLACK {
                swatch.sign(Glyph::OFF, strings.color_off)
            } else {
                swatch
            };
            let swatch = swatch.selected(self.current.selected == Some(color));
            let swatch = if self.enabled {
                swatch.on_click(self.msg(Picked::Exact(color), Picking::Released))
            } else {
                swatch
            };
            self.held.element(Element::from(swatch).told(name))
        };
        let presets = PRESETS.into_iter().chain([BLACK]).map(swatch);
        // Close together, so nine of them fit in a half.
        let row = |swatches| Element::row(swatches).spacing(Space::Xs);
        let ready = row(presets.collect()).key(strings.lighting_presets);
        let ready = ready.told_group(strings.lighting_presets);
        // As wide as with all colors, so the row never moves to another line than its name.
        let last = self.last_colors.iter().copied().map(swatch);
        let free = (self.last_colors.len()..MAX_LAST_COLORS).map(|_| swatch(BLACK).only_place());
        let name = strings.lighting_last_colors;
        let label = row_name(name, self.enabled);
        let label = label.width_from_theme(|theme| theme.metrics.row_label_width_narrow);
        let last = Element::named(label, row(last.chain(free).collect())).key(name);
        let last = if self.last_colors.is_empty() {
            last.only_place()
        } else {
            last
        };
        [ready, last]
    }

    /// Returns the whole picker: the field with its strip and the numbers, the ready colors
    /// and the colors used last.
    pub fn view(&self, strings: &Strings) -> Element<Msg> {
        let [ready, last] = self.swatches(strings);
        Element::column(vec![self.picker(strings), ready, last]).spacing(Space::M)
    }
}
