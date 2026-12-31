//! What the pages of keyboards with colors of single keys share: the drawing to pick keys on,
//! the first line of the options, and the row with the groups of keys, which says what a color
//! is for.
//!
//! Nothing here knows who keeps the colors. A page passes what it shows as plain
//! values and draws the lights itself.

use std::collections::BTreeSet;

use mygearpanel_core::{KeyboardLayout, PartId, PartKind, RgbColor};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Choices, MapPick, PartMap};
use mygearpanel_ui::{Element, Space};

use crate::app::Msg;
use crate::color_picker::CurrentColor;
use crate::keyboard_page::{Drawing, LightsView, PickingMap, button_when, part_label};
use crate::selection::{DrawingMsg, PartGroup, Selection};
use crate::setting_rows::{muted, titled_row};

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
            map,
            cursor: self.selection.cursor(),
            // Escape first gives up taking a color.
            has_pick: !self.selection.parts().is_empty() && !self.takes_color,
            enabled: self.enabled,
        };
        map.view("keyboard", |pick| Msg::Drawing(DrawingMsg::Pick(pick)))
    }

    /// Returns the buttons that drop what is picked and take back the last color, for the end
    /// of [`views_head`]. Both keep their place, so nothing goes to another line when one
    /// comes.
    pub fn buttons(self, strings: &Strings) -> [Element<Msg>; 2] {
        let button = |is_shown: bool, name, msg| {
            let button = button_when(self.enabled, name, Msg::Drawing(msg));
            if is_shown {
                button
            } else {
                button.only_place()
            }
        };
        let has_picked = !self.selection.parts().is_empty();
        let clear = DrawingMsg::Pick(MapPick::Clear);
        [
            button(has_picked, strings.deselect, clear),
            button(self.shows_undo, strings.undo, DrawingMsg::UndoColor),
        ]
    }

    /// Returns the row with the parts that are often picked together, and after them the
    /// `purpose` of a color ([`purpose_text`]). It has room for every other one, so nothing
    /// below it moves with a pick.
    pub fn groups(self, purpose: &str, strings: &Strings) -> Element<Msg> {
        let row = |text: &str| {
            let mut row = group_buttons(self.layout, self.enabled, strings);
            row.push(muted(text));
            Element::wrapping_row(row).spacing(Space::S)
        };
        let all = self.layout.parts().map(|part| part.id).collect();
        let several = |parts| purpose_text(self.layout, parts, true, strings);
        let names = self
            .layout
            .parts()
            .map(|part| part_label(part.label, strings));
        let longest = [
            strings.take_color_hint.to_owned(),
            several(&BTreeSet::new()),
            several(&all),
            names.max_by_key(|name| name.len()).unwrap_or("").to_owned(),
        ];
        row(purpose).room_for(longest.iter().map(|text| row(text)).collect())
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
/// are none. `color_of` tells the color of one part. The group starts from the first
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

/// Returns the first line of the options: the choice between `views`,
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

/// Returns the text that says what a color is for. All of them are short, so they stand beside
/// the groups of keys.
pub(crate) fn purpose_text(
    layout: &KeyboardLayout,
    picked: &BTreeSet<PartId>,
    has_several_colors: bool,
    strings: &Strings,
) -> String {
    if has_several_colors {
        let several = strings.several_colors;
        return match picked.len() {
            0 => several.to_owned(),
            count => format!("{several} ({count})"),
        };
    }
    let name = layout.parts().find(|part| picked.contains(&part.id));
    match (picked.len(), name) {
        (0, _) | (_, None) => strings.whole_keyboard.to_owned(),
        (1, Some(part)) if part.kind == PartKind::Edge => strings.group_edge.to_owned(),
        (1, Some(part)) => part_label(part.label, strings).to_owned(),
        (count, _) => (strings.parts_selected)(count),
    }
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
