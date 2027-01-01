//! What the pages of keyboards with colors of single keys share: the drawing to pick keys on,
//! the first line of the options, and the row with the groups of keys, which ends with what is
//! picked.
//!
//! Nothing here knows who keeps the colors. A page passes what it shows as plain
//! values and draws the lights itself.

use std::collections::BTreeSet;

use mygearpanel_core::{KeyboardLayout, PartId, RgbColor};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{Button, ChoiceButton, Choices, MapPick, PartMap};
use mygearpanel_ui::{Align, Element, Length, Space};

use crate::app::Msg;
use crate::color_picker::CurrentColor;
use crate::keyboard_page::{Drawing, LightsView, PickingMap};
use crate::selection::{DrawingMsg, PartGroup, Selection};
use crate::setting_rows::{centered, muted, titled_row};

/// What is picked on the drawing of the lights, and what helps to pick.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Picking<'a> {
    /// The keyboard on the drawing.
    pub layout: &'static KeyboardLayout,
    /// What is picked on it.
    pub selection: &'a Selection,
    /// Whether the last color can be taken back here.
    pub shows_undo: bool,
    /// Whether the next click takes the color of a key.
    pub takes_color: bool,
    /// Whether parts can be picked now.
    pub enabled: bool,
}

impl Picking<'_> {
    /// Returns `map`, lit and with the picked parts outlined, as the drawing to pick on.
    pub fn drawing(self, map: PartMap) -> Drawing {
        let map = PickingMap {
            map: map.several(),
            cursor: self.selection.cursor(),
            // Escape first gives up taking a color.
            has_pick: !self.selection.parts().is_empty() && !self.takes_color,
            enabled: self.enabled,
            clicked_only: self.takes_color,
        };
        map.view("keyboard", |pick| Msg::Drawing(DrawingMsg::Pick(pick)))
    }

    /// Returns the row with the parts that are often picked together, and at its end what is
    /// picked and the button that takes back the last color. With nothing picked, the place
    /// of the first says what a color is for. Both keep their places, so nothing moves with a
    /// pick.
    pub fn groups(self, has_several_colors: bool, strings: &Strings) -> Element<Msg> {
        let picked = self.selection.parts();
        let mut row = group_buttons(self.layout, picked, self.enabled, strings);
        row.push(self.end(has_several_colors, strings));
        Element::wrapping_row(row).spacing(Space::Xs)
    }

    /// Returns the end of the row of [`Self::groups`].
    fn end(self, has_several_colors: bool, strings: &Strings) -> Element<Msg> {
        let count = self.selection.parts().len();
        let pick = if count == 0 {
            centered(vec![muted(purpose_text(has_several_colors, strings))])
        } else {
            let button = Button::secondary((strings.parts_selected)(count)).hint(strings.deselect);
            let clear = Msg::Drawing(DrawingMsg::Pick(MapPick::Clear));
            let button = if self.enabled {
                button.on_click(clear)
            } else {
                button
            };
            // One key for every number, so the keyboard focus stays on it.
            let button = Element::from(button).told((strings.deselect_count)(count));
            button.key("deselect")
        };
        let undo = Button::square(Glyph::UNDO).hint(strings.undo);
        let undo = if self.enabled {
            undo.on_click(Msg::Drawing(DrawingMsg::UndoColor))
        } else {
            undo
        };
        // It goes with the click that takes back the last color: the focus stays near it.
        let undo = Element::from(undo).key("undo").leaves_focus_near();
        let undo = if self.shows_undo {
            undo
        } else {
            undo.only_place()
        };
        let pick = pick.width_from_theme(|theme| theme.metrics.pick_button_width);
        let both = Element::row(vec![pick, undo])
            .spacing(Space::S)
            .align(Align::Center);
        // The spacer brings them to the right end, without a gap of its own.
        Element::row(vec![Element::spacer(), both])
            .spacing(Space::None)
            .width(Length::Fill)
    }
}

/// Returns a button for each group of parts of `layout` that are often picked
/// together. The one whose parts are exactly the `picked` ones is marked, and drops them.
fn group_buttons(
    layout: &KeyboardLayout,
    picked: &BTreeSet<PartId>,
    enabled: bool,
    strings: &Strings,
) -> Vec<Element<Msg>> {
    let button = |group| {
        let name = match group {
            PartGroup::Wasd => "WASD",
            PartGroup::Letters => strings.group_letters,
            PartGroup::Arrows => strings.group_arrows,
            PartGroup::FunctionKeys => strings.group_function_keys,
            PartGroup::Digits => strings.group_digits,
            PartGroup::GKeys => strings.g_keys,
            PartGroup::Edge => strings.group_edge,
        };
        let is_marked = group.parts(layout) == *picked;
        let msg = if is_marked {
            DrawingMsg::Pick(MapPick::Clear)
        } else {
            DrawingMsg::PickGroup(group)
        };
        let button = ChoiceButton::new(name, is_marked);
        if enabled {
            // The next click takes the pick back, so a repeat must not.
            Element::from(button.on_click(Msg::Drawing(msg))).once_per_press()
        } else {
            button.into()
        }
    };
    PartGroup::of(layout).map(button).collect()
}

/// Tells whether a color for the parts of `picked` goes to `part`. With nothing picked it is
/// for all but the `own` keys, which have a color of their own.
pub(crate) fn gets_color(part: PartId, picked: &BTreeSet<PartId>, own: &BTreeSet<PartId>) -> bool {
    if picked.is_empty() {
        !own.contains(&part)
    } else {
        picked.contains(&part)
    }
}

/// Returns the color of the parts of `layout` that a color for `picked` goes to
/// ([`gets_color`]). `color_of` tells the color of one part. The group starts from the first
/// of several colors, for the whole keyboard from `base`.
pub(crate) fn common_color(
    layout: &KeyboardLayout,
    picked: &BTreeSet<PartId>,
    own: &BTreeSet<PartId>,
    base: RgbColor,
    color_of: impl Fn(PartId) -> RgbColor,
) -> CurrentColor {
    let mut colors = layout
        .parts()
        .filter(|part| gets_color(part.id, picked, own))
        .map(|part| color_of(part.id));
    let first = colors.next();
    let selected = first.filter(|first| colors.all(|color| color == *first));
    let start = selected.unwrap_or_else(|| picked.first().map_or(base, |&part| color_of(part)));
    CurrentColor { selected, start }
}

/// Returns how many different colors there are.
pub(crate) fn color_spread(colors: impl Iterator<Item = RgbColor>) -> usize {
    colors
        .map(|color| [color.r, color.g, color.b])
        .collect::<BTreeSet<_>>()
        .len()
}

/// Returns the first line of the options: the choice between `views`, with `shown` chosen,
/// the `brightness` ([`brightness_element`](crate::setting_rows::brightness_element)), if the
/// keyboard has one, and `help` at its right edge.
pub(crate) fn views_head(
    views: impl IntoIterator<Item = LightsView>,
    shown: LightsView,
    brightness: Option<Element<Msg>>,
    help: Option<Element<Msg>>,
    strings: &Strings,
) -> Element<Msg> {
    let views: Vec<_> = views.into_iter().collect();
    let selected = views.iter().position(|&view| view == shown);
    let options = views.into_iter().map(|view| {
        let name = match view {
            LightsView::Colors => strings.effect_colors,
            LightsView::Effect => strings.effect,
            LightsView::Indicators => strings.indicators,
        };
        (name.to_owned(), Msg::ShowLights(view))
    });
    let choices = Choices::new(options, selected.unwrap_or(usize::MAX));
    let brightness = brightness.unwrap_or_else(Element::spacer);
    let mut head = vec![choices.into(), brightness];
    head.extend(help);
    titled_row(head)
}

/// Returns what a color is for while no key is picked.
pub(crate) const fn purpose_text(has_several_colors: bool, strings: &Strings) -> &'static str {
    if has_several_colors {
        strings.several_colors
    } else {
        strings.whole_keyboard
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT as LAYOUT};
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::element::Interaction;
    use mygearpanel_ui::{RecordingCanvas, Rect, Size, Theme};

    use super::*;

    const RED: RgbColor = RgbColor::new(255, 0, 0);
    const BLUE: RgbColor = RgbColor::new(0, 0, 255);
    const BASE: RgbColor = RgbColor::new(1, 2, 3);

    #[test]
    fn common_color_is_chosen_only_when_every_picked_part_has_it() {
        // A is red, every other part blue.
        let color_of = |part| if part == PartId(4) { RED } else { BLUE };
        let color = |picked: &[u8]| {
            let picked = picked.iter().copied().map(PartId).collect();
            common_color(&LAYOUT, &picked, &BTreeSet::new(), BASE, color_of)
        };
        let several = |start| CurrentColor {
            selected: None,
            start,
        };

        assert_eq!(color(&[4]), CurrentColor::one(RED));
        assert_eq!(color(&[7, 22]), CurrentColor::one(BLUE));
        assert_eq!(color(&[4, 7]), several(RED), "from the first part");
        assert_eq!(color(&[]), several(BASE), "from the base");
        let (all, own) = (BTreeSet::new(), [PartId(4)].into());
        let without_own = common_color(&LAYOUT, &all, &own, BASE, color_of);
        assert_eq!(without_own, CurrentColor::one(BLUE));
    }

    #[test]
    fn end_of_the_groups_is_as_wide_as_what_stands_in_it() {
        let mut selection = Selection::default();
        selection.pick(&LAYOUT, &MapPick::Part(0));
        let picking = Picking {
            layout: &LAYOUT,
            selection: &selection,
            shows_undo: true,
            takes_color: false,
            enabled: true,
        };
        let (mut canvas, theme) = (RecordingCanvas::new(), Theme::dark());
        let end = picking.end(false, Language::English.strings());

        let size = end.measure(Size::new(1000.0, 40.0), &mut canvas, &theme);

        let metrics = &theme.metrics;
        let parts = metrics.pick_button_width + theme.spacing.s + metrics.control_height;
        assert_eq!(size.width.to_bits(), parts.to_bits());
    }

    #[test]
    fn group_buttons_are_only_for_what_the_keyboard_has() {
        let texts = |layout| {
            let picked = BTreeSet::new();
            let buttons = group_buttons(layout, &picked, true, Language::English.strings());
            let mut row = Element::row(buttons);
            let (mut canvas, theme) = (RecordingCanvas::new(), Theme::dark());
            row.layout(Rect::new(0.0, 0.0, 1000.0, 40.0), &mut canvas, &theme);
            row.paint(&mut canvas, &theme, &Interaction::default());
            canvas.texts().join(", ")
        };

        let common = "WASD, Letters, Arrows, F keys, Digits";
        assert_eq!(texts(&LAYOUT), format!("{common}, G keys, Edge"));
        assert_eq!(texts(&ALU104_LAYOUT), common);
        assert_eq!(texts(&APEX_PRO_LAYOUT), common);
    }
}
