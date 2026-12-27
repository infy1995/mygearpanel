//! Which parts of a keyboard the user picked on its drawing, and the colors
//! that can be taken back.

use std::collections::{BTreeMap, BTreeSet};

use mygearpanel_core::{KeyboardLayout, PartId, PartKind, RgbColor};
use mygearpanel_ui::widget::{MapPick, Picking};

use crate::control::{ControlChange, ControlConfig};

/// How many color changes can be taken back.
const UNDO_LIMIT: usize = 50;

/// Something the user did on the drawing of the selected keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawingMsg {
    /// Picked or dropped parts.
    Pick(MapPick),
    /// Picked the parts of a group.
    PickGroup(PartGroup),
    /// Took back the last color change.
    UndoColor,
}

/// Parts that are often picked together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartGroup {
    /// W, A, S and D.
    Wasd,
    /// The letters A to Z.
    Letters,
    /// The arrow keys.
    Arrows,
    /// The keys F1 to F12.
    FunctionKeys,
    /// The digits 1 to 9 and 0 above the letters.
    Digits,
    /// The G keys.
    GKeys,
    /// The lights on the edge.
    Edge,
}

impl PartGroup {
    /// Every group in the order of the page.
    pub const ALL: [Self; 7] = [
        Self::Wasd,
        Self::Letters,
        Self::Arrows,
        Self::FunctionKeys,
        Self::Digits,
        Self::GKeys,
        Self::Edge,
    ];

    /// Returns the groups that have parts in `layout`.
    pub fn of(layout: &KeyboardLayout) -> impl Iterator<Item = Self> {
        let all = Self::ALL.into_iter();
        all.filter(|group| !group.parts(layout).is_empty())
    }

    /// Returns the parts of `layout` in the group.
    #[must_use]
    pub fn parts(self, layout: &KeyboardLayout) -> BTreeSet<PartId> {
        layout
            .parts()
            .filter(|part| match self {
                Self::Wasd => matches!(part.id.0, 4 | 7 | 22 | 26),
                Self::Letters => matches!(part.id.0, 4..=29),
                Self::Arrows => matches!(part.id.0, 79..=82),
                Self::FunctionKeys => matches!(part.id.0, 58..=69),
                Self::Digits => matches!(part.id.0, 30..=39),
                Self::GKeys => layout.macro_keys.contains(&part.id),
                Self::Edge => part.kind == PartKind::Edge,
            })
            .map(|part| part.id)
            .collect()
    }
}

/// The colors of a keyboard before a change.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Colors {
    base: RgbColor,
    own: BTreeMap<PartId, RgbColor>,
}

/// What the user picked on the drawing of the selected keyboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    parts: BTreeSet<PartId>,
    cursor: Option<usize>,
    undo: Vec<Colors>,
    /// What the last change colored if it was a step with a key: these parts, none
    /// for the whole keyboard.
    stepped: Option<BTreeSet<PartId>>,
}

impl Selection {
    /// Returns the parts picked; none means the whole keyboard.
    #[must_use]
    pub const fn parts(&self) -> &BTreeSet<PartId> {
        &self.parts
    }

    /// Returns where the arrow keys are on the drawing.
    #[must_use]
    pub const fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Returns whether a color change can be taken back.
    #[must_use]
    pub const fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Follows the user on the drawing of `layout`.
    pub fn pick(&mut self, layout: &KeyboardLayout, pick: &MapPick) {
        let id = |index: usize| layout.parts().nth(index).map(|part| part.id);
        match pick {
            MapPick::Part(index) => {
                self.cursor = Some(*index);
                if let Some(part) = id(*index)
                    && !self.parts.remove(&part)
                {
                    self.parts.insert(part);
                }
            }
            MapPick::Frame { start, parts } => {
                // A frame that starts on a picked part drops what it touches.
                let start = start.and_then(id);
                let drops = start.is_some_and(|part| self.parts.contains(&part));
                for part in parts.iter().copied().filter_map(id) {
                    if drops {
                        self.parts.remove(&part);
                    } else {
                        self.parts.insert(part);
                    }
                }
            }
            MapPick::Cursor(index) => self.cursor = Some(*index),
            MapPick::Clear => self.parts.clear(),
        }
    }

    /// Picks `group` and nothing else.
    pub fn pick_group(&mut self, layout: &KeyboardLayout, group: PartGroup) {
        self.parts = group.parts(layout);
    }

    /// Remembers the colors of `config` before `change`.
    ///
    /// The steps of a key on the card for a color ([`Picking::Stepped`]) are many
    /// small changes; those of the same parts are taken back together.
    pub fn remember(&mut self, config: &ControlConfig, change: &ControlChange, how: Picking) {
        let parts = match change {
            ControlChange::Color(_) => BTreeSet::new(),
            ControlChange::Paint(parts, _) => parts.clone(),
            ControlChange::Enabled(_)
            | ControlChange::Effect(_)
            | ControlChange::Edge(_)
            | ControlChange::Wheel(_)
            | ControlChange::Key(..)
            | ControlChange::MacroKeys(..)
            | ControlChange::MacroMode(..)
            | ControlChange::MacroPauses(..)
            | ControlChange::Indicator(..)
            | ControlChange::Shortcut(..) => return,
        };
        let stepped = (how == Picking::Stepped).then_some(parts);
        let goes_on = stepped.is_some() && self.stepped == stepped;
        self.stepped = stepped;
        if goes_on {
            return;
        }
        if self.undo.len() == UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(Colors {
            base: config.color,
            own: config.colors.clone(),
        });
    }

    /// Returns `config` with the colors before the last change, if there was
    /// one.
    pub fn undo(&mut self, config: &ControlConfig) -> Option<ControlConfig> {
        let colors = self.undo.pop()?;
        self.stepped = None;
        Some(ControlConfig {
            color: colors.base,
            colors: colors.own,
            ..config.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::PartLabel;
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT as LAYOUT};
    use mygearpanel_ui::widget::{MapPart, PartMap};
    use mygearpanel_ui::{Pick, Rect, Size};

    use super::*;

    fn index_of(id: u8) -> usize {
        LAYOUT.parts().position(|part| part.id.0 == id).unwrap()
    }

    fn picked(selection: &Selection) -> Vec<u8> {
        selection.parts().iter().map(|part| part.0).collect()
    }

    #[test]
    fn selection_click_picks_and_drops_a_part() {
        let mut selection = Selection::default();
        let a = MapPick::Part(index_of(4));

        selection.pick(&LAYOUT, &a);
        assert_eq!(picked(&selection), [4]);
        selection.pick(&LAYOUT, &a);

        assert_eq!(picked(&selection), [0; 0]);
        assert_eq!(selection.cursor(), Some(index_of(4)));
    }

    #[test]
    fn selection_frame_adds_or_drops_by_where_it_starts() {
        let mut selection = Selection::default();
        let frame = |ids: &[u8]| MapPick::Frame {
            start: Some(index_of(ids[0])),
            parts: ids.iter().map(|&id| index_of(id)).collect(),
        };

        selection.pick(&LAYOUT, &frame(&[4, 22, 7]));
        assert_eq!(picked(&selection), [4, 7, 22]);
        selection.pick(&LAYOUT, &frame(&[22, 7, 9]));

        assert_eq!(picked(&selection), [4]);
    }

    #[test]
    fn part_groups_of_the_k100_are_complete() {
        let counts = PartGroup::ALL.map(|group| group.parts(&LAYOUT).len());

        assert_eq!(counts, [4, 26, 4, 12, 10, 6, 44]);
    }

    #[test]
    fn part_groups_of_f_keys_and_digits_have_the_keys_with_these_names() {
        let names = |group: PartGroup, layout: &KeyboardLayout| -> Vec<&str> {
            let picked = group.parts(layout);
            let parts = layout.parts().filter(|part| picked.contains(&part.id));
            parts
                .filter_map(|part| match part.label {
                    PartLabel::Printed(text) => Some(text),
                    PartLabel::Named(_) => None,
                })
                .collect()
        };
        let f_keys = [
            "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
        ];
        // Those of the number pad are no part of it.
        let digits = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];

        for layout in [&LAYOUT, &ALU104_LAYOUT, &APEX_PRO_LAYOUT] {
            assert_eq!(names(PartGroup::FunctionKeys, layout), f_keys);
            assert_eq!(names(PartGroup::Digits, layout), digits);
        }
    }

    #[test]
    fn part_groups_of_a_keyboard_are_those_it_has_parts_in() {
        let groups: Vec<_> = PartGroup::of(&ALU104_LAYOUT).collect();

        assert_eq!(PartGroup::of(&LAYOUT).count(), PartGroup::ALL.len());
        assert_eq!(
            groups,
            [
                PartGroup::Wasd,
                PartGroup::Letters,
                PartGroup::Arrows,
                PartGroup::FunctionKeys,
                PartGroup::Digits,
            ]
        );
    }

    #[test]
    fn selection_takes_the_steps_of_a_key_back_at_once() {
        let mut selection = Selection::default();
        let start = ControlConfig::default();
        let mut config = start.clone();
        // However far apart the colors are.
        for level in [0, 250, 7, 130] {
            let change = ControlChange::Color(RgbColor::new(level, 255 - level, level));
            selection.remember(&config, &change, Picking::Stepped);
            config = config.with(change);
        }

        let back = selection.undo(&config).unwrap();

        assert_eq!(back, start);
        assert!(!selection.can_undo());
    }

    #[test]
    fn selection_takes_steps_for_other_parts_and_other_changes_back_alone() {
        let mut selection = Selection::default();
        let config = ControlConfig::default();
        let red = RgbColor::new(255, 0, 0);
        let whole = ControlChange::Color(red);
        let part = ControlChange::Paint([PartId(4)].into(), red);
        for (change, how, count) in [
            (&whole, Picking::Stepped, 1),
            (&part, Picking::Stepped, 2),
            (&part, Picking::Stepped, 2),
            (&part, Picking::Released, 3),
            (&part, Picking::Released, 4),
            (&part, Picking::Stepped, 5),
        ] {
            selection.remember(&config, change, how);

            assert_eq!(selection.undo.len(), count, "{change:?}, {how:?}");
        }
    }

    #[test]
    fn selection_forgets_the_oldest_change_past_the_limit() {
        let mut selection = Selection::default();
        let config = ControlConfig::default();
        for turn in 0..=UNDO_LIMIT {
            let level = if turn % 2 == 0 { 0 } else { 255 };
            let color = RgbColor::new(level, level, level);
            selection.remember(&config, &ControlChange::Color(color), Picking::Released);
        }

        let steps = std::iter::from_fn(|| selection.undo(&config)).count();

        assert_eq!(steps, UNDO_LIMIT);
    }

    /// Returns where an arrow key goes from part `id`.
    fn arrow(id: u8, right: i8, down: i8) -> Option<u8> {
        let parts = LAYOUT.parts().map(|part| {
            let place = part.place;
            MapPart::new(
                Rect::new(
                    f32::from(place.x),
                    f32::from(place.y),
                    f32::from(place.width),
                    f32::from(place.height),
                ),
                "",
            )
        });
        let map = PartMap::new(Size::new(2465.0, 800.0), parts.collect())
            .cursor(Some(index_of(id)))
            .on_pick(Some);
        match map.pick(map.clickable_ids()[0], Pick::Move(right, down)) {
            Some(MapPick::Cursor(index)) => LAYOUT.parts().nth(index).map(|part| part.id.0),
            _ => None,
        }
    }

    #[test]
    fn arrow_keys_follow_the_rows_of_the_k100() {
        // Left Alt, Space, right Alt.
        assert_eq!(arrow(107, 1, 0), Some(44));
        assert_eq!(arrow(44, 1, 0), Some(111));
        assert_eq!(arrow(111, -1, 0), Some(44));
        // S to a key of the row below, F5 to the digits.
        assert!(matches!(arrow(22, 0, 1), Some(27 | 29)));
        assert!(matches!(arrow(62, 0, 1), Some(30..=39 | 45 | 46)));
        // Along the strip at the top and down to the keys below it.
        assert_eq!(arrow(114, 1, 0), Some(190));
        assert_eq!(arrow(190, 1, 0), Some(102));
        assert_eq!(arrow(59, 0, -1), Some(114));
        assert_eq!(arrow(72, 0, -1), Some(102));
        // From Pause along the media keys, and down to the number pad.
        assert_eq!(arrow(72, 1, 0), Some(123));
        assert_eq!(arrow(125, 1, 0), Some(126));
        assert_eq!(arrow(125, 0, 1), Some(85));
        // Below Space there is nothing.
        assert_eq!(arrow(44, 0, 1), None);
    }

    #[test]
    fn arrow_keys_reach_every_part_of_the_k100() {
        let mut reached = BTreeSet::from([41]);
        let mut open = vec![41];
        while let Some(id) = open.pop() {
            for (right, down) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(next) = arrow(id, right, down)
                    && reached.insert(next)
                {
                    open.push(next);
                }
            }
        }

        let all: BTreeSet<u8> = LAYOUT.parts().map(|part| part.id.0).collect();
        assert_eq!(
            all.difference(&reached).count(),
            0,
            "{:?}",
            all.difference(&reached)
        );
    }

    #[test]
    fn selection_undo_goes_back_step_by_step_and_keeps_the_rest() {
        let mut selection = Selection::default();
        let red = RgbColor::new(255, 0, 0);
        let first = ControlConfig::default();
        let second = ControlConfig {
            enabled: true,
            color: red,
            ..first.clone()
        };
        selection.remember(&first, &ControlChange::Color(red), Picking::Released);

        let back = selection.undo(&second).unwrap();

        assert_eq!(back.color, first.color);
        assert!(back.enabled, "only the colors go back");
        assert!(!selection.can_undo());
        assert_eq!(selection.undo(&back), None);
    }
}
