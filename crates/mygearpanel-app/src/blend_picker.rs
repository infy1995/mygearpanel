//! The picker for the colors of the picked keys, or of all: one color, or a blend of
//! several ([`Gradient`]).
//!
//! Every keyboard whose keys have colors of their own shows it, whoever keeps the
//! colors. A click on a picture fills the keys at once with what it shows; so does a
//! direction or a change of one of the colors of the blend.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mygearpanel_core::{KeyboardLayout, PartId, RgbColor};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    BarChange, Button, Choices, GradientBar, GradientStop, Picking, Tile, Tiles,
};
use mygearpanel_ui::{Color, Element, Space};

use crate::app::{self, Effect, Model, Msg};
use crate::color_picker::{ColorPicker, ColorPlace, ColorTarget, CurrentColor, color_name};
use crate::control::ControlChange;
use crate::gradient::{Gradient, GradientDirection, GradientTheme};
use crate::keyboard_page::ui_color;
use crate::light_preview::tile_map;
use crate::own_keys::{
    BaseFill, FillPlace, WholeFill, blend_of, blends_of_user, fill_after, layout_of, own_keys_of,
    place_of, shown_fill, whole_fill_of,
};
use crate::part_colors::{color_spread, gets_color};
use crate::selection::StepsOf;
use crate::setting_rows::{HeldKey, halves, muted, named_row, titled_row};
use crate::settings_store::DeviceKey;

/// How many columns and rows of colors the small picture of a direction has. Both are odd, so
/// one is in the middle, and their ratio is that of the picture.
const PICTURE: (u8, u8) = (15, 11);

/// How many pictures of what fills the keys stand in one row, and how many where each is as
/// wide as `blend_tile_width`.
const PICTURE_COLUMNS: usize = 3;
const WIDE_PICTURE_COLUMNS: usize = 4;

/// What the keys are filled with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysFill {
    /// One color.
    OneColor,
    /// A blend of several.
    Blend,
}

/// A change of what fills the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendChange {
    /// This one color in place of a blend.
    OneColor(RgbColor),
    /// The colors of a theme.
    Theme(GradientTheme),
    /// The colors of the last blend that the user made.
    Own,
    /// Where it goes.
    Direction(GradientDirection),
    /// Something the user did on the bar.
    Bar(BarChange),
    /// One more color where there is most room.
    Add,
    /// The chosen color goes.
    Remove,
    /// The keys with a color of their own get what the rest of the keyboard is filled with.
    ClearOwnKeys,
}

/// The user changes what fills keys. The device gets it like in [`Msg::PickColor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FillMsg {
    /// The keys, [`ColorPlace::Parts`] or [`ColorPlace::StoredKeys`].
    pub target: ColorTarget,
    /// What changes.
    pub change: BlendChange,
    /// Whether the user is done with it.
    pub how: Picking,
}

/// Where the user is on the picker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlendEdit {
    /// The picture that the user chose last, also with a change of the blend. It decides what
    /// the picker is for where the keys do not.
    pub fill: Option<KeysFill>,
    /// The number of the chosen color of the blend.
    chosen: usize,
    /// What the user drags on the bar.
    dragged: Option<BarChange>,
}

impl BlendEdit {
    /// Returns the number of the chosen color of `gradient`.
    pub(crate) fn chosen_of(&self, gradient: &Gradient) -> usize {
        self.chosen.min(gradient.stops().len().saturating_sub(1))
    }
}

/// The blends of the user, where they are on the one used last and how they filled the whole
/// keyboard last, as a change of the colors finds them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UsedBlend {
    gradient: Gradient,
    own_gradient: Option<Gradient>,
    edit: BlendEdit,
    place: FillPlace,
    last_fill: Option<WholeFill>,
}

impl UsedBlend {
    /// Forgets how the whole keyboard was filled.
    pub fn forget_fill(&mut self) {
        self.last_fill = None;
    }

    /// Returns those of `model` for the keyboard `device`.
    pub fn of(model: &Model, device: DeviceKey) -> Self {
        let place = (device, app::active_profile(model, device));
        Self {
            gradient: model.preferences.gradient.clone(),
            own_gradient: model.preferences.own_gradient.clone(),
            edit: model.blend.clone(),
            place,
            last_fill: model.last_fills.get(place).cloned(),
        }
    }

    /// Gives them back to `model`. Returns whether that changes the preferences.
    pub fn restore(self, model: &mut Model) -> bool {
        model.blend = self.edit;
        model.last_fills.set(self.place, self.last_fill);
        use_blends(model, self.gradient, self.own_gradient)
    }
}

/// Makes these the blend used last and the `own` one. Returns whether that changes the
/// preferences.
fn use_blends(model: &mut Model, last: Gradient, own: Option<Gradient>) -> bool {
    let preferences = &mut model.preferences;
    let is_new = preferences.gradient != last || preferences.own_gradient != own;
    preferences.gradient = last;
    preferences.own_gradient = own;
    is_new
}

/// Returns `gradient` with `change`, and the number of the color that is chosen then,
/// now `chosen`. Returns `None` if that cannot be.
fn changed(gradient: &Gradient, chosen: usize, change: BlendChange) -> Option<(Gradient, usize)> {
    let same = || gradient.clone();
    match change {
        BlendChange::OneColor(_) | BlendChange::Own | BlendChange::ClearOwnKeys => None,
        BlendChange::Theme(theme) => Some((theme.gradient(gradient.direction()), chosen)),
        BlendChange::Direction(direction) => Some((same().directed(direction), chosen)),
        BlendChange::Bar(BarChange::Choose(index)) => Some((same(), index)),
        BlendChange::Bar(BarChange::Move(index, at)) => Some((gradient.moved(index, at)?, index)),
        BlendChange::Bar(BarChange::Add(at)) => gradient.added(at),
        BlendChange::Add => gradient.added_in_gap(),
        BlendChange::Remove => Some((gradient.removed(chosen)?, chosen.saturating_sub(1))),
    }
}

/// Follows the user on the blend as `msg` says. While they drag, only the pictures follow;
/// the keyboard gets the colors once.
pub(crate) fn update(model: &mut Model, msg: &FillMsg) -> Effect {
    let FillMsg {
        ref target,
        change,
        how,
    } = *msg;
    model.takes_color = None;
    // Also when the keyboard is gone: nothing is dragged any more.
    model.blend.dragged = None;
    let Some(current) = app::current_color(model, target).filter(|_| how != Picking::Cancelled)
    else {
        return Effect::None;
    };
    if let BlendChange::OneColor(color) = change {
        let effect = if current.selected == Some(color) {
            // They may have it from a blend of equal colors, which is no blend any more.
            if target.place.keys().is_some_and(BTreeSet::is_empty) {
                let fill = fill_after(model, target, BaseFill::One(color));
                model.last_fills.set(place_of(target), fill);
            }
            Effect::None
        } else {
            // Nobody chose this color, so it is none of those used last.
            app::give_color(model, target, color, None)
        };
        // Only now, "Undo" keeps what was there before.
        model.blend.fill = Some(KeysFill::OneColor);
        return effect;
    }
    if how == Picking::Preview {
        if let BlendChange::Bar(change) = change {
            model.blend.dragged = Some(change);
        }
        return Effect::None;
    }
    if change == BlendChange::ClearOwnKeys {
        let fill = whole_fill_of(model, target).zip(layout_of(model, target));
        return fill.map_or(Effect::None, |(mut fill, layout)| {
            let blend = UsedBlend::of(model, target.device);
            let undo = model.selection.clone();
            let effect = give_colors(model, target, fill.colors_below(layout), None);
            if model.selection == undo {
                model.selection.before_clear = Some(blend);
            }
            fill.own.clear();
            model.last_fills.set(place_of(target), Some(fill));
            effect
        });
    }
    let before = blend_of(model, target);
    let chosen = model.blend.chosen_of(&before);
    let changed = if change == BlendChange::Own {
        let own = model.preferences.own_gradient.clone();
        own.map(|own| (own.directed(before.direction()), chosen))
    } else {
        changed(&before, chosen, change)
    };
    let Some((gradient, chosen)) = changed else {
        return Effect::None;
    };
    if matches!(change, BlendChange::Bar(BarChange::Choose(_))) {
        model.blend.chosen = chosen;
        return Effect::None;
    }
    let steps = (how == Picking::Stepped).then_some(StepsOf::BlendPlace(chosen));
    let effect = fill_keys(model, target, gradient, steps);
    model.blend.chosen = chosen;
    effect
}

/// Gives the keys of `target` the colors of `gradient` and remembers it as the one used
/// last. If they are all keys, those with a color of their own keep it. With `steps` it is a
/// step with a key.
pub(crate) fn fill_keys(
    model: &mut Model,
    target: &ColorTarget,
    gradient: Gradient,
    steps: Option<StepsOf>,
) -> Effect {
    let (Some(layout), Some(picked)) = (layout_of(model, target), target.place.keys()) else {
        return Effect::None;
    };
    let own = own_keys_of(model, target);
    let mut colors = gradient.colors(layout, picked);
    colors.retain(|&part, _| gets_color(part, picked, &own));
    let fill = fill_after(model, target, BaseFill::Blend(gradient.clone()));
    let effect = give_colors(model, target, colors, steps);
    // Only now, "Undo" keeps what was there before.
    model.last_fills.set(place_of(target), fill);
    model.blend.fill = Some(KeysFill::Blend);
    let own = if gradient.is_theme() {
        model.preferences.own_gradient.clone()
    } else {
        Some(gradient.clone())
    };
    if use_blends(model, gradient, own) {
        app::with_preferences(effect)
    } else {
        effect
    }
}

/// Gives keys of the keyboard of `target` these `colors`. With `steps` it is a step with a
/// key.
fn give_colors(
    model: &mut Model,
    target: &ColorTarget,
    colors: BTreeMap<PartId, RgbColor>,
    steps: Option<StepsOf>,
) -> Effect {
    if matches!(target.place, ColorPlace::StoredKeys(_)) {
        app::color_keys(model, target.device, colors, steps)
    } else {
        let change = ControlChange::PaintEach(colors);
        app::change_control_by(model, target.device, &change, steps)
    }
}

/// The colors that the picked keys show now, or all keys if there are none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BlendShown {
    /// Whether they show the blend that the picker is about.
    pub in_keys: bool,
    /// How the whole keyboard is filled; `None` while keys are picked, or while nobody knows
    /// the colors.
    pub whole: Option<WholeFill>,
    /// Whether nothing is picked and the keys have several colors, unless they are those of a
    /// blend. Own keys can have the color of the others.
    pub has_several_colors: bool,
}

impl BlendShown {
    /// Compares `gradient`, the one used last, with the colors of a keyboard with `layout` and
    /// the keys of `picked`; `color_of` tells the color of one part. Keys of one color show no
    /// blend. With nothing picked it finds what the whole keyboard is filled with: the `last`
    /// fill, or also `own_gradient`.
    pub fn of(
        gradient: &Gradient,
        own_gradient: Option<&Gradient>,
        last: Option<&WholeFill>,
        layout: &KeyboardLayout,
        picked: &BTreeSet<PartId>,
        color_of: impl Fn(PartId) -> RgbColor,
    ) -> Self {
        if picked.is_empty() {
            let blends = blends_of_user(gradient, own_gradient);
            let whole = shown_fill(last, layout, &blends, &color_of);
            let below = whole.colors_below(layout);
            let differs = below.iter().any(|(&part, &color)| color_of(part) != color);
            return Self {
                has_several_colors: whole.base.is_none() || differs,
                in_keys: whole.blend().is_some(),
                whole: Some(whole),
            };
        }
        let colors = gradient.colors(layout, picked);
        let in_keys = color_spread(colors.values().copied()) > 1
            && colors.iter().all(|(&part, &color)| color_of(part) == color);
        Self {
            in_keys,
            whole: None,
            has_several_colors: false,
        }
    }

    /// Returns the keys that a color for the whole keyboard leaves as they are.
    pub fn own(&self) -> &BTreeSet<PartId> {
        const NONE: &BTreeSet<PartId> = &BTreeSet::new();
        self.whole.as_ref().map_or(NONE, |whole| &whole.own)
    }
}

/// The picker for the colors of the picked keys.
#[derive(Debug, Clone)]
pub(crate) struct KeysPicker<'a> {
    /// The keyboard.
    pub layout: &'static KeyboardLayout,
    /// The picker for one color of these keys.
    pub one_color: ColorPicker<'a>,
    /// The blend used last.
    pub gradient: &'a Gradient,
    /// The last blend that is no theme, if there was one.
    pub own_gradient: Option<&'a Gradient>,
    /// Where the user is on the blend.
    pub edit: &'a BlendEdit,
    /// What of it the keys show.
    pub shown: BlendShown,
}

impl<'a> KeysPicker<'a> {
    /// Returns the blend that the picker is about: with nothing picked the one that the
    /// keyboard shows, if it shows one, else the one used last.
    fn blend(&self) -> &Gradient {
        let whole = self.shown.whole.as_ref();
        whole.and_then(WholeFill::blend).unwrap_or(self.gradient)
    }

    /// Returns what the picker is for. One key has one color. With nothing picked it is what the
    /// keyboard shows, if that is one of the pictures; else the one that the user chose last.
    fn fill(&self) -> KeysFill {
        let picked = self.one_color.target.place.keys().map_or(0, BTreeSet::len);
        // A blend of equal colors is still one.
        let is_flat = |color| self.blend().stops().iter().all(|stop| stop.1 == color);
        let one_color = self.one_color.current.selected;
        let whole = self.shown.whole.as_ref();
        let shown = match picked {
            0 if whole.is_some_and(|whole| whole.blend().is_some()) => return KeysFill::Blend,
            0 if one_color.is_some_and(|color| !is_flat(color)) => return KeysFill::OneColor,
            1 => return KeysFill::OneColor,
            _ if self.shown.in_keys => KeysFill::Blend,
            _ => KeysFill::OneColor,
        };
        self.edit.fill.unwrap_or(shown)
    }

    /// Returns the picker for the chosen color of the blend.
    fn chosen_picker(&self) -> ColorPicker<'a> {
        let chosen = self.edit.chosen_of(self.blend());
        let color = self.blend().stops()[chosen].1;
        let keys = Arc::new(self.one_color.target.place.clone());
        ColorPicker {
            target: ColorTarget {
                device: self.one_color.target.device,
                place: ColorPlace::Blend(keys, chosen),
            },
            current: CurrentColor::one(color),
            ..self.one_color.clone()
        }
    }

    /// Returns the blend as the user drags it, with the number of the color that is
    /// chosen; `None` without a drag.
    fn dragged(&self) -> Option<(Gradient, usize)> {
        let chosen = self.edit.chosen_of(self.blend());
        if let Some(color) = self.chosen_picker().preview() {
            return Some((self.blend().clone().recolored(chosen, color), chosen));
        }
        let change = BlendChange::Bar(self.edit.dragged?);
        changed(self.blend(), chosen, change)
    }

    /// Returns the colors to show on the picked keys while the user drags. They go only to
    /// the drawing.
    pub fn preview(&self) -> Option<BTreeMap<PartId, RgbColor>> {
        let layout = self.layout;
        let picked = self.one_color.target.place.keys()?;
        let is_filled = |part: &PartId| gets_color(*part, picked, self.shown.own());
        if self.fill() == KeysFill::Blend {
            let (gradient, _) = self.dragged()?;
            // A color that is only grabbed changes nothing yet.
            if gradient == *self.blend() {
                return None;
            }
            let mut colors = gradient.colors(layout, picked);
            colors.retain(|part, _| is_filled(part));
            return Some(colors);
        }
        let color = self.one_color.preview()?;
        let parts = layout.parts().map(|part| part.id);
        Some(parts.filter(is_filled).map(|part| (part, color)).collect())
    }

    /// Returns the message for `change`.
    fn msg(&self, change: BlendChange) -> Msg {
        Msg::Fill(FillMsg {
            target: self.one_color.target.clone(),
            change,
            how: Picking::Released,
        })
    }

    /// Returns the picker: the pictures with what a click on them means for the own keys and the
    /// direction of a blend, and beside or below them the field, for a blend under its bar.
    pub fn view(&self, strings: &Strings) -> Element<Msg> {
        let pictures = vec![self.pictures(strings), self.own_keys_line(strings)];
        let mut left = vec![Element::column(pictures).spacing(Space::S)];
        let right = match self.fill() {
            KeysFill::OneColor => self.one_color.view(strings),
            KeysFill::Blend => {
                let directions = self.directions(strings);
                left.push(named_row(
                    strings.effect_direction,
                    directions,
                    self.one_color.enabled,
                ));
                let field = self.chosen_picker().view(strings);
                Element::column(vec![self.bar_row(strings), field]).spacing(Space::M)
            }
        };
        // The ring on the field reaches over its edge, towards the row above.
        halves(Element::column(left).spacing(Space::M), right).padding(Space::None, Space::Xs)
    }

    /// Returns the pictures of what fills the keys with a click: the whole keyboard in one
    /// color, then in each theme and in the own blend, if there is one. The one that the keys
    /// show is marked.
    pub fn pictures(&self, strings: &Strings) -> Element<Msg> {
        let (layout, map) = (self.layout, tile_map(self.layout));
        let CurrentColor { selected, start } = self.one_color.current;
        let one_color = Tile::map(
            map.clone(),
            move || layout.parts().map(|_| ui_color(start)).collect(),
            strings.stored_one_color,
        );
        let paint = self.msg(BlendChange::OneColor(start));
        let direction = self.blend().direction();
        let themes = GradientTheme::ALL.into_iter().map(|theme| {
            let (name, change) = (theme_name(theme, strings), BlendChange::Theme(theme));
            (theme.gradient(direction), name, change)
        });
        let own = self.own_gradient.map(|own| {
            let own = own.clone().directed(direction);
            (own, strings.theme_own, BlendChange::Own)
        });
        let blends: Vec<_> = themes.chain(own).collect();
        // The mark is on what the picker beside the pictures is for.
        let marked = match self.fill() {
            KeysFill::OneColor => selected.map(|_| 0),
            KeysFill::Blend => {
                let mut all = blends.iter();
                let blend = all.position(|(gradient, ..)| gradient == self.blend());
                blend.filter(|_| self.shown.in_keys).map(|at| at + 1)
            }
        };
        let blends = blends.into_iter().map(|(gradient, name, change)| {
            let colors = move || {
                let colors = gradient.colors(layout, &BTreeSet::new());
                let parts = layout.parts();
                parts.map(|part| ui_color(colors[&part.id])).collect()
            };
            (Tile::map(map.clone(), colors, name), self.msg(change))
        });
        let tiles = std::iter::once((one_color, paint)).chain(blends);
        let tiles = Tiles::new(tiles, PICTURE_COLUMNS, marked.unwrap_or(usize::MAX));
        let tiles = self.one_color.held.tiles(tiles);
        Element::from(tiles.enabled(self.one_color.enabled))
            .widens_to(WIDE_PICTURE_COLUMNS, |theme| theme.metrics.blend_tile_width)
    }

    /// Returns the line below the pictures: the button that gives the own keys the colors
    /// around them, off while there are none or keys are picked. Where the keys have nothing in
    /// common it says in the same place what a click on a picture does.
    fn own_keys_line(&self, strings: &Strings) -> Element<Msg> {
        let button = Button::secondary(strings.clear_own_keys);
        let button = if self.one_color.enabled && !self.shown.own().is_empty() {
            button.on_click(self.msg(BlendChange::ClearOwnKeys))
        } else {
            button
        };
        let button = Element::from(button).key("clear own keys");
        // In a row it is only as wide as its text.
        let button = titled_row(vec![button.once_per_press()]);
        match &self.shown.whole {
            Some(whole) if whole.base.is_none() => {
                titled_row(vec![muted(strings.changes_all_keys)]).room_for(vec![button])
            }
            _ => button,
        }
    }

    /// Returns the bar with the buttons that add and remove a color behind it.
    fn bar_row(&self, strings: &Strings) -> Element<Msg> {
        let chosen = self.edit.chosen_of(self.blend());
        let button = |glyph, name: &str, change| {
            let button = Button::square(glyph).hint(name);
            let can = self.one_color.enabled && changed(self.blend(), chosen, change).is_some();
            let button = if can {
                button.on_click(self.msg(change))
            } else {
                button
            };
            // On every keyboard: a held key would add all colors there can be.
            Element::from(button).key(name).once_per_press()
        };
        titled_row(vec![
            self.bar(strings),
            button(Glyph::ADD, strings.blend_add, BlendChange::Add),
            // With two colors left it is off, and the one before it is not.
            button(Glyph::DELETE, strings.blend_remove, BlendChange::Remove).leaves_focus_near(),
        ])
        .key(&self.one_color.target)
    }

    /// Returns the bar with the colors.
    fn bar(&self, strings: &Strings) -> Element<Msg> {
        let stops = |gradient: &Gradient| {
            let stops = gradient.stops().iter();
            stops
                .map(|&(at, color)| GradientStop {
                    at,
                    color: ui_color(color),
                })
                .collect()
        };
        let chosen = self.edit.chosen_of(self.blend());
        let target = self.one_color.target.clone();
        let count = self.blend().stops().len();
        let names = self.blend().stops().iter().enumerate();
        let names = names.map(|(index, &(_, color))| {
            (strings.gradient_handle)(index + 1, count, &color_name(color, strings))
        });
        let bar = GradientBar::new(stops(self.blend()), chosen)
            .told_colors(names.collect())
            .can_add(self.blend().can_add())
            .enabled(self.one_color.enabled)
            .on_change(move |change, how| {
                Msg::Fill(FillMsg {
                    target: target.clone(),
                    change: BlendChange::Bar(change),
                    how,
                })
            });
        let bar = match self.dragged() {
            Some((gradient, chosen)) => bar.looks(stops(&gradient), chosen),
            None => bar,
        };
        let bar = Element::from(match self.one_color.held {
            HeldKey::Repeats => bar,
            HeldKey::MovesOnce => bar.once_per_press(),
        });
        bar.told(strings.gradient_colors)
    }

    /// Returns the choice of the direction. One is marked while the keys show it.
    fn directions(&self, strings: &Strings) -> Element<Msg> {
        let all = GradientDirection::ALL;
        let samples = all.map(|direction| picture(&self.blend().clone().directed(direction)));
        let options = all.map(|direction| {
            let name = direction_name(direction, strings).to_owned();
            (name, self.msg(BlendChange::Direction(direction)))
        });
        let mut all = all.into_iter();
        let chosen = all.position(|direction| direction == self.blend().direction());
        let chosen = chosen.filter(|_| self.shown.in_keys);
        let choices = Choices::new(options, chosen.unwrap_or(usize::MAX))
            .samples(samples)
            .samples_alone()
            .enabled(self.one_color.enabled);
        self.one_color.held.choices(choices).into()
    }
}

/// Returns the colors of a small picture of `gradient`.
fn picture(gradient: &Gradient) -> Vec<Vec<Color>> {
    let (columns, rows) = PICTURE;
    let rows = gradient.picture(columns, rows).into_iter();
    rows.map(|row| row.into_iter().map(ui_color).collect())
        .collect()
}

const fn theme_name(theme: GradientTheme, strings: &Strings) -> &'static str {
    match theme {
        GradientTheme::Sunset => strings.theme_sunset,
        GradientTheme::Ocean => strings.theme_ocean,
        GradientTheme::Forest => strings.theme_forest,
        GradientTheme::Lava => strings.theme_lava,
        GradientTheme::Neon => strings.theme_neon,
    }
}

const fn direction_name(direction: GradientDirection, strings: &Strings) -> &'static str {
    match direction {
        GradientDirection::Across => strings.blend_across,
        GradientDirection::Down => strings.blend_down,
        GradientDirection::Diagonal => strings.blend_diagonal,
        GradientDirection::FromMiddle => strings.blend_from_middle,
    }
}
