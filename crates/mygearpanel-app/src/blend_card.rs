//! The card for the colors of the picked keys, or of all: one color, or a blend of
//! several ([`Gradient`]).
//!
//! Every keyboard whose keys have colors of their own shows it, whoever keeps the
//! colors. Looking at the blend changes nothing; a theme, a direction or a change of
//! one of its colors gives the keys the colors of the blend.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mygearpanel_core::{KeyboardLayout, PartId, RgbColor};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{BarChange, Button, Choices, GradientBar, GradientStop, Picking};
use mygearpanel_ui::{Color, Element, Length, Space};

use crate::app::{self, Effect, Model, Msg};
use crate::color_card::{ColorCard, ColorPlace, ColorTarget, CurrentColor};
use crate::control::ControlChange;
use crate::gradient::{Gradient, GradientDirection, GradientTheme};
use crate::keyboard_page::ui_color;
use crate::part_colors::{color_spread, picked_head_end};
use crate::selection::StepsOf;
use crate::setting_rows::{HeldKey, muted, named_row, titled_row};
use crate::stored_light_page::key_colors_layout;

/// How many columns and rows of colors a small picture of a blend has. Both are odd, so one
/// is in the middle, and twice as many columns, as it is twice as wide.
const PICTURE: (u8, u8) = (21, 11);

/// What the keys are filled with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysFill {
    /// One color.
    OneColor,
    /// A blend of several.
    Blend,
}

/// A change of the blend over the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendChange {
    /// The colors of a theme.
    Theme(GradientTheme),
    /// Where it goes.
    Direction(GradientDirection),
    /// Something the user did on the bar.
    Bar(BarChange),
    /// One more color where there is most room.
    Add,
    /// The chosen color goes.
    Remove,
}

/// What the user does on the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillMsg {
    /// Fill the keys with one color or a blend. That alone changes no color.
    Show(KeysFill),
    /// Change the blend. The device gets it like in [`Msg::PickColor`].
    Blend {
        /// The keys, [`ColorPlace::Parts`] or [`ColorPlace::StoredKeys`].
        target: ColorTarget,
        /// What changes.
        change: BlendChange,
        /// Whether the user is done with it.
        how: Picking,
    },
}

/// Where the user is on the card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlendEdit {
    /// What the card shows, once that is decided: it then stays, whatever happens to
    /// the colors of the keys. Before, it is what the keyboard shows.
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

/// Returns `gradient` with `change`, and the number of the color that is chosen then,
/// now `chosen`. Returns `None` if that cannot be.
fn changed(gradient: &Gradient, chosen: usize, change: BlendChange) -> Option<(Gradient, usize)> {
    let same = || gradient.clone();
    match change {
        BlendChange::Theme(theme) => Some((theme.gradient(gradient.direction()), chosen)),
        BlendChange::Direction(direction) => Some((same().directed(direction), chosen)),
        BlendChange::Bar(BarChange::Choose(index)) => Some((same(), index)),
        BlendChange::Bar(BarChange::Move(index, at)) => Some((gradient.moved(index, at)?, index)),
        BlendChange::Bar(BarChange::Add(at)) => gradient.added(at),
        BlendChange::Add => gradient.added_in_gap(),
        BlendChange::Remove => Some((gradient.removed(chosen)?, chosen.saturating_sub(1))),
    }
}

/// Changes `model` for `msg`.
pub(crate) fn update(model: &mut Model, msg: FillMsg) -> Effect {
    model.takes_color = None;
    match msg {
        FillMsg::Show(fill) => {
            model.blend.fill = Some(fill);
            Effect::None
        }
        FillMsg::Blend {
            target,
            change,
            how,
        } => change_blend(model, &target, change, how),
    }
}

/// Follows the user on the blend over the keys of `target`. While they drag, only the
/// pictures follow; the keyboard gets the colors once.
fn change_blend(
    model: &mut Model,
    target: &ColorTarget,
    change: BlendChange,
    how: Picking,
) -> Effect {
    // Also when the keyboard is gone: nothing is dragged any more.
    model.blend.dragged = None;
    if how == Picking::Cancelled || app::current_color(model, target).is_none() {
        return Effect::None;
    }
    if how == Picking::Preview {
        if let BlendChange::Bar(change) = change {
            model.blend.dragged = Some(change);
        }
        return Effect::None;
    }
    let before = &model.preferences.gradient;
    let chosen = model.blend.chosen_of(before);
    let Some((gradient, chosen)) = changed(before, chosen, change) else {
        return Effect::None;
    };
    model.blend.chosen = chosen;
    if matches!(change, BlendChange::Bar(BarChange::Choose(_))) {
        return Effect::None;
    }
    let steps = (how == Picking::Stepped).then_some(StepsOf::BlendPlace(chosen));
    fill_keys(model, target, gradient, steps)
}

/// Gives the keys of `target` the colors of `gradient` and remembers it as the one used
/// last. With `steps` it is a step with a key.
pub(crate) fn fill_keys(
    model: &mut Model,
    target: &ColorTarget,
    gradient: Gradient,
    steps: Option<StepsOf>,
) -> Effect {
    let mut views = model.device_views.iter();
    let Some(view) = views.find(|view| view.key == target.device) else {
        return Effect::None;
    };
    let device = view.key;
    let layout = view.controlled_layout().or_else(|| key_colors_layout(view));
    let (Some(layout), Some(picked)) = (layout, target.place.keys()) else {
        return Effect::None;
    };
    let colors = gradient.colors(layout, picked);
    let is_new = model.preferences.gradient != gradient;
    model.preferences.gradient = gradient;
    model.blend.fill = Some(KeysFill::Blend);
    let effect = if matches!(target.place, ColorPlace::StoredKeys(_)) {
        app::color_keys(model, device, colors, steps)
    } else {
        let change = ControlChange::PaintEach(colors);
        app::change_control_by(model, device, &change, steps)
    };
    match effect {
        Effect::ChangeKeyColors {
            device,
            colors,
            turns_on,
            saves,
        } => Effect::ChangeKeyColors {
            device,
            colors,
            turns_on,
            saves: saves || is_new,
        },
        Effect::None if is_new => Effect::SavePreferences,
        // A change of what MyGearPanel controls writes the preferences already.
        other => other,
    }
}

/// The colors that the picked keys show now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlendShown {
    /// Whether the picked keys show the blend used last.
    pub in_keys: bool,
    /// Whether the whole keyboard does.
    pub everywhere: bool,
}

impl BlendShown {
    /// Compares `gradient` with the colors of a keyboard with `layout` and the keys of
    /// `picked`; `color_of` tells the color of one part. Keys of one color show no
    /// blend.
    pub fn of(
        gradient: &Gradient,
        layout: &KeyboardLayout,
        picked: &BTreeSet<PartId>,
        color_of: impl Fn(PartId) -> RgbColor,
    ) -> Self {
        let shows = |picked: &BTreeSet<PartId>| {
            let colors = gradient.colors(layout, picked);
            color_spread(colors.values().copied()) > 1
                && colors.iter().all(|(&part, &color)| color_of(part) == color)
        };
        Self {
            in_keys: shows(picked),
            everywhere: shows(&BTreeSet::new()),
        }
    }
}

/// The card for the colors of the picked keys.
#[derive(Debug, Clone)]
pub(crate) struct KeysCard<'a> {
    /// The card for one color of these keys.
    pub one_color: ColorCard<'a>,
    /// The blend used last.
    pub gradient: &'a Gradient,
    /// Where the user is on the blend.
    pub edit: &'a BlendEdit,
    /// What of it the keys show.
    pub shown: BlendShown,
}

impl<'a> KeysCard<'a> {
    /// Returns what the card shows.
    pub fn fill(&self) -> KeysFill {
        self.edit.fill.unwrap_or(if self.shown.everywhere {
            KeysFill::Blend
        } else {
            KeysFill::OneColor
        })
    }

    /// Returns the card for the chosen color of the blend.
    fn chosen_card(&self) -> ColorCard<'a> {
        let chosen = self.edit.chosen_of(self.gradient);
        let color = self.gradient.stops()[chosen].1;
        let keys = Arc::new(self.one_color.target.place.clone());
        ColorCard {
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
        let chosen = self.edit.chosen_of(self.gradient);
        if let Some(color) = self.chosen_card().preview() {
            return Some((self.gradient.clone().recolored(chosen, color), chosen));
        }
        let change = BlendChange::Bar(self.edit.dragged?);
        changed(self.gradient, chosen, change)
    }

    /// Returns the colors to show on the picked keys of `layout` while the user drags.
    /// They go only to the drawing.
    pub fn preview(&self, layout: &KeyboardLayout) -> Option<BTreeMap<PartId, RgbColor>> {
        let picked = self.one_color.target.place.keys()?;
        if self.fill() == KeysFill::Blend {
            let (gradient, _) = self.dragged()?;
            // A color that is only grabbed changes nothing yet.
            return (gradient != *self.gradient).then(|| gradient.colors(layout, picked));
        }
        let color = self.one_color.preview()?;
        let parts = layout.parts().map(|part| part.id);
        let parts = parts.filter(|part| picked.is_empty() || picked.contains(part));
        Some(parts.map(|part| (part, color)).collect())
    }

    /// Returns what stands at the end of the first line of the card: what the colors are for,
    /// or what the user is asked for.
    pub fn head_end(
        &self,
        layout: &KeyboardLayout,
        has_several_colors: bool,
        strings: &Strings,
    ) -> Vec<Element<Msg>> {
        if self.one_color.from_key == Some(true) {
            return vec![muted(strings.take_color_hint)];
        }
        let picked = self.one_color.target.place.keys();
        picked.map_or(Vec::new(), |picked| {
            picked_head_end(layout, picked, has_several_colors, strings)
        })
    }

    /// Returns the message for `change`.
    fn msg(&self, change: BlendChange) -> Msg {
        Msg::Fill(FillMsg::Blend {
            target: self.one_color.target.clone(),
            change,
            how: Picking::Released,
        })
    }

    /// Returns the rows of the card, with the row for the `brightness` if there is one.
    pub fn view(&self, brightness: Option<Element<Msg>>, strings: &Strings) -> Element<Msg> {
        let fill = self.fill();
        let fills = [
            (strings.stored_one_color, KeysFill::OneColor),
            (strings.blend, KeysFill::Blend),
        ];
        let at = fills.iter().position(|&(_, one)| one == fill);
        let fills = fills.map(|(name, fill)| (name.to_owned(), Msg::Fill(FillMsg::Show(fill))));
        let fills = Choices::new(fills, at.unwrap_or_default());
        let fills = named_row(strings.fill, fills.into());
        if fill == KeysFill::OneColor {
            let rows = self.one_color.groups(brightness, strings);
            return Element::column(vec![fills, rows]).spacing(Space::M);
        }
        let chosen = self.edit.chosen_of(self.gradient);
        let button = |name: &str, change| {
            let button = Button::secondary(name);
            let can = self.one_color.enabled && changed(self.gradient, chosen, change).is_some();
            let button = if can {
                button.on_click(self.msg(change))
            } else {
                button
            };
            // On every keyboard: a held key would add all colors there can be.
            Element::from(button).once_per_press()
        };
        let chosen_card = self.chosen_card();
        let buttons = titled_row(vec![
            button(strings.blend_add, BlendChange::Add),
            // With two colors left it is off, and the one before it is not.
            button(strings.blend_remove, BlendChange::Remove).leaves_focus_near(),
        ]);
        // The bar stands by the field that changes its chosen color, and is as long as it can
        // be.
        let bar = Element::column(vec![named_row(strings.effect_colors, buttons), self.bar()]);
        let rows = vec![
            fills,
            named_row(strings.themes, self.themes(strings)),
            named_row(strings.effect_direction, self.directions(strings)),
            bar.spacing(Space::S),
            chosen_card.groups(brightness, strings),
        ];
        Element::column(rows)
            .key(&self.one_color.target)
            .spacing(Space::M)
    }

    /// Returns the bar with the colors.
    fn bar(&self) -> Element<Msg> {
        let stops = |gradient: &Gradient| {
            let stops = gradient.stops().iter();
            stops
                .map(|&(at, color)| GradientStop {
                    at,
                    color: ui_color(color),
                })
                .collect()
        };
        let chosen = self.edit.chosen_of(self.gradient);
        let target = self.one_color.target.clone();
        let bar = GradientBar::new(stops(self.gradient), chosen)
            .can_add(self.gradient.can_add())
            .enabled(self.one_color.enabled)
            .on_change(move |change, how| {
                Msg::Fill(FillMsg::Blend {
                    target: target.clone(),
                    change: BlendChange::Bar(change),
                    how,
                })
            });
        let bar = match self.dragged() {
            Some((gradient, chosen)) => bar.looks(stops(&gradient), chosen),
            None => bar,
        };
        match self.one_color.held {
            HeldKey::Repeats => bar,
            HeldKey::MovesOnce => bar.once_per_press(),
        }
        .into()
    }

    /// Returns the choice of a theme. One is marked while the keys show it.
    fn themes(&self, strings: &Strings) -> Element<Msg> {
        let direction = self.gradient.direction();
        let themes = GradientTheme::ALL.map(|theme| {
            let gradient = theme.gradient(direction);
            let picture = gradient.directed(GradientDirection::Across);
            let is_shown = theme.gradient(direction) == *self.gradient;
            let name = theme_name(theme, strings);
            (name, picture, BlendChange::Theme(theme), is_shown)
        });
        self.choice(themes)
    }

    /// Returns the choice of the direction. One is marked while the keys show it.
    fn directions(&self, strings: &Strings) -> Element<Msg> {
        let directions = GradientDirection::ALL.map(|direction| {
            let picture = self.gradient.clone().directed(direction);
            let is_shown = direction == self.gradient.direction();
            let name = direction_name(direction, strings);
            (name, picture, BlendChange::Direction(direction), is_shown)
        });
        self.choice(directions)
    }

    /// Returns buttons with a name, a picture of a blend, what changes with a click, and
    /// whether it is that of the blend now.
    fn choice<const COUNT: usize>(
        &self,
        options: [(&str, Gradient, BlendChange, bool); COUNT],
    ) -> Element<Msg> {
        let chosen = options.iter().position(|(.., is_shown)| *is_shown);
        let chosen = chosen.filter(|_| self.shown.in_keys);
        let samples = options
            .each_ref()
            .map(|(_, gradient, ..)| picture(gradient));
        let options = options.map(|(name, _, change, _)| (name.to_owned(), self.msg(change)));
        let choices = Choices::new(options, chosen.unwrap_or(usize::MAX));
        let choices = choices.samples(samples).enabled(self.one_color.enabled);
        Element::from(self.one_color.held.choices(choices)).width(Length::Fill)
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
