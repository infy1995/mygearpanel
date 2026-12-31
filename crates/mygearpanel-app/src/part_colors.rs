//! What the pages of keyboards with colors of single keys share: the drawing to
//! pick keys on, and the head of the card below it that says what a color is for.
//!
//! Nothing here knows who keeps the colors. A page passes what it shows as plain
//! values and draws the lights itself.

use std::collections::BTreeSet;

use mygearpanel_core::{KeyboardLayout, PartId, PartKind, RgbColor};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Choices, Group, Label, MapPick, PartMap};
use mygearpanel_ui::{Align, Element, Length, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::color_card::CurrentColor;
use crate::keyboard_page::{LightsView, PickingMap, button_when, help_button, part_label};
use crate::selection::{DrawingMsg, PartGroup, Selection};
use crate::setting_rows::titled_row;

/// The card with the drawing and what helps to pick on it: the parts often picked
/// together, dropping what is picked, and the way back from a color.
#[derive(Debug)]
pub(crate) struct PickingCard<'a> {
    /// The keyboard on the drawing.
    pub layout: &'static KeyboardLayout,
    /// The drawing, lit and with the picked parts outlined.
    pub map: PartMap,
    /// What is picked on it.
    pub selection: &'a Selection,
    /// Whether the last color can be taken back here.
    pub shows_undo: bool,
    /// Whether the next click takes the color of a key.
    pub takes_color: bool,
    /// Whether parts can be picked now.
    pub enabled: bool,
    /// The explanation that is open.
    pub help: Option<HelpTopic>,
}

impl PickingCard<'_> {
    /// Returns the card.
    pub fn view(self, strings: &Strings) -> Element<Msg> {
        let enabled = self.enabled;
        let map = PickingMap {
            map: self.map,
            cursor: self.selection.cursor(),
            // Escape first gives up taking a color.
            has_pick: !self.selection.parts().is_empty() && !self.takes_color,
            enabled,
        };
        let map = map.view("keyboard", |pick| Msg::Drawing(DrawingMsg::Pick(pick)));
        // Both keep their place, so no group goes to another line when one comes.
        let button = |is_shown: bool, name, msg| {
            let button = button_when(enabled, name, Msg::Drawing(msg));
            if is_shown {
                button
            } else {
                button.only_place()
            }
        };
        let has_picked = !self.selection.parts().is_empty();
        let clear = DrawingMsg::Pick(MapPick::Clear);
        let deselect = button(has_picked, strings.deselect, clear);
        let undo = button(self.shows_undo, strings.undo, DrawingMsg::UndoColor);
        let help = help_button(HelpTopic::KeyColors, strings.key_colors_hint, self.help);
        let groups = Element::wrapping_row(group_buttons(self.layout, enabled, strings));
        let row = Element::row(vec![
            groups.spacing(Space::S).width(Length::Fill),
            titled_row(vec![deselect, undo, help.into()]),
        ]);
        // Wider than between the groups, so "Deselect" does not look like one of them.
        let row = row.spacing(Space::M).align(Align::Start);
        Group::new().child(map).child(row).into()
    }
}

/// Returns a button for each group of parts of `layout` that are often picked
/// together.
fn group_buttons(layout: &KeyboardLayout, enabled: bool, strings: &Strings) -> Vec<Element<Msg>> {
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
        button_when(enabled, name, Msg::Drawing(DrawingMsg::PickGroup(group)))
    };
    PartGroup::of(layout).map(button).collect()
}

/// Returns the color of the parts of `picked`, or of all parts of `layout` if there
/// are none. `color_of` tells the color of one part. The card starts from the first
/// of several colors, for all parts from `base`.
pub(crate) fn common_color(
    layout: &KeyboardLayout,
    picked: &BTreeSet<PartId>,
    base: RgbColor,
    color_of: impl Fn(PartId) -> RgbColor,
) -> CurrentColor {
    let mut colors = layout
        .parts()
        .filter(|part| picked.is_empty() || picked.contains(&part.id))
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

/// Returns the first line of the card below the drawing: the choice between `views`,
/// with `shown` chosen, and `end` at its right edge.
pub(crate) fn views_head(
    views: impl IntoIterator<Item = LightsView>,
    shown: LightsView,
    end: Vec<Element<Msg>>,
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
    let mut head = vec![choices.into(), Element::spacer()];
    head.extend(end);
    titled_row(head)
}

/// Returns what stands at the end of [`views_head`] for the colors: what a color is
/// for.
pub(crate) fn picked_head_end(
    layout: &KeyboardLayout,
    picked: &BTreeSet<PartId>,
    has_several_colors: bool,
    strings: &Strings,
) -> Vec<Element<Msg>> {
    let text = picked_text(layout, picked, has_several_colors, strings);
    vec![Label::new(text).role(TextRole::Muted).into()]
}

/// Returns the line that says what a color is for.
fn picked_text(
    layout: &KeyboardLayout,
    picked: &BTreeSet<PartId>,
    has_several_colors: bool,
    strings: &Strings,
) -> String {
    let name = layout.parts().find(|part| picked.contains(&part.id));
    let text = match (picked.len(), name) {
        (0, _) | (_, None) => strings.whole_keyboard.to_owned(),
        (1, Some(part)) if part.kind == PartKind::Edge => strings.group_edge.to_owned(),
        (1, Some(part)) => part_label(part.label, strings).to_owned(),
        (count, _) => (strings.parts_selected)(count),
    };
    if has_several_colors {
        return format!("{text} · {}", strings.several_colors);
    }
    text
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT as LAYOUT};
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::element::Interaction;
    use mygearpanel_ui::{RecordingCanvas, Rect, Theme};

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
            common_color(&LAYOUT, &picked, BASE, color_of)
        };
        let several = |start| CurrentColor {
            selected: None,
            start,
        };

        assert_eq!(color(&[4]), CurrentColor::one(RED));
        assert_eq!(color(&[7, 22]), CurrentColor::one(BLUE));
        assert_eq!(color(&[4, 7]), several(RED), "from the first part");
        assert_eq!(color(&[]), several(BASE), "from the base");
    }

    #[test]
    fn group_buttons_are_only_for_what_the_keyboard_has() {
        let texts = |layout| {
            let buttons = group_buttons(layout, true, Language::English.strings());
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
