//! Which parts of a keyboard the user picked on its drawing, and the colors
//! that can be taken back.

use std::collections::{BTreeMap, BTreeSet};

use mygearpanel_core::{KeyColors, KeyboardLayout, PartId, PartKind, RgbColor};
use mygearpanel_ui::widget::MapPick;

use crate::blend_picker::UsedBlend;
use crate::control::{ControlChange, ControlConfig};
use crate::stored_keys::{KeyChange, ShownKeys, is_answered};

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

/// What the steps of a held or repeated key change. Many small steps of the same thing are
/// taken back together, those of another one alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepsOf {
    /// The one color of the parts.
    Color,
    /// The color with this number of a blend.
    BlendColor(usize),
    /// The place of the color with this number of a blend.
    BlendPlace(usize),
}

/// What takes a color change back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Undo {
    /// The colors before it of a keyboard that MyGearPanel controls.
    Controlled {
        base: RgbColor,
        own: BTreeMap<PartId, RgbColor>,
        blend: UsedBlend,
    },
    /// A change of the colors that a keyboard stores.
    Stored(StoredChange),
}

/// A change of the colors that a keyboard stores. The keyboard can refuse it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StoredChange {
    /// The colors before it, only of the keys that it changed.
    before: BTreeMap<PartId, RgbColor>,
    /// What was asked for, while the keyboard has taken nothing of it.
    asked: Vec<KeyColors>,
    /// The blend before it.
    blend: UsedBlend,
}

impl StoredChange {
    /// Tells whether the keyboard has taken it, or a part of it.
    const fn is_taken(&self) -> bool {
        self.asked.is_empty()
    }

    /// Tells whether it waits to give `part` a color.
    fn asks_for(&self, part: PartId) -> bool {
        let mut asked = self.asked.iter();
        asked.any(|colors| colors.color(part).is_some())
    }

    /// Returns how many of the waiting colors `answered` belongs to.
    fn answered(&self, answered: &KeyColors) -> usize {
        let mut asked = self.asked.iter();
        let newest = asked.rposition(|asked| is_answered(asked, answered));
        newest.map_or(0, |at| at + 1)
    }
}

/// A change of stored colors that is being taken back. The keyboard can refuse that
/// too.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Undoing {
    /// The change, which goes back to its place then.
    change: StoredChange,
    /// How many changes were before it.
    place: usize,
    /// The colors sent.
    asked: KeyColors,
    /// The colors that these keys had until then.
    replaced: BTreeMap<PartId, RgbColor>,
}

/// What the user picked on the drawing of the selected keyboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    parts: BTreeSet<PartId>,
    cursor: Option<usize>,
    undo: Vec<Undo>,
    /// The changes of stored colors that are being taken back, the oldest wish first.
    undoing: Vec<Undoing>,
    /// What the last change was if it was a step with a key: of what, and the parts
    /// colored, none for the whole keyboard.
    stepped: Option<(StepsOf, BTreeSet<PartId>)>,
    /// The blend before own keys were cleared that had the color of the others already. The
    /// next change of a color drops it.
    pub(crate) before_clear: Option<UsedBlend>,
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

    /// Forgets the changes that can be taken back.
    pub(crate) fn forget_undo(&mut self) {
        self.undo.clear();
        self.stepped = None;
        self.before_clear = None;
    }

    /// Returns whether a color change can be taken back.
    #[must_use]
    pub const fn can_undo(&self) -> bool {
        self.before_clear.is_some() || !self.undo.is_empty()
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

    /// Remembers the colors of `config` and the `blend` before `change`.
    ///
    /// With `steps` it is one step of a key; those of the same parts are taken back
    /// together.
    pub(crate) fn remember(
        &mut self,
        config: &ControlConfig,
        change: &ControlChange,
        steps: Option<StepsOf>,
        blend: UsedBlend,
    ) {
        let parts = match change {
            ControlChange::Color(_) => BTreeSet::new(),
            ControlChange::Paint(parts, _) => parts.clone(),
            ControlChange::PaintEach(colors) => colors.keys().copied().collect(),
            ControlChange::Source(_)
            | ControlChange::Effect(_)
            | ControlChange::Edge(_)
            | ControlChange::Wheel(_)
            | ControlChange::Key(..)
            | ControlChange::MacroKeys(..)
            | ControlChange::MacroMode(..)
            | ControlChange::MacroPauses(..)
            | ControlChange::MacroPress(..)
            | ControlChange::Indicator(..)
            | ControlChange::Shortcut(..) => return,
        };
        if !self.goes_on(parts, steps) {
            self.push(Undo::Controlled {
                base: config.color,
                own: config.colors.clone(),
                blend,
            });
        }
    }

    /// Remembers `change` of the colors that a keyboard stores, and the `blend` before it.
    ///
    /// The `steps` of a key are taken back together, like in [`Self::remember`].
    pub(crate) fn remember_stored(
        &mut self,
        change: KeyChange,
        steps: Option<StepsOf>,
        blend: UsedBlend,
    ) {
        let KeyChange { colors, before } = change;
        let parts = colors.iter().map(|(part, _)| part).collect();
        if self.goes_on(parts, steps)
            && let Some(Undo::Stored(last)) = self.undo.last_mut()
        {
            for (part, color) in before {
                last.before.entry(part).or_insert(color);
            }
            if !last.is_taken() {
                last.asked.push(colors);
            }
            return;
        }
        self.push(Undo::Stored(StoredChange {
            before,
            asked: vec![colors],
            blend,
        }));
    }

    /// Tells whether a change of `parts` is one more step of the last one.
    fn goes_on(&mut self, parts: BTreeSet<PartId>, steps: Option<StepsOf>) -> bool {
        self.before_clear = None;
        let stepped = steps.map(|steps| (steps, parts));
        let goes_on = stepped.is_some() && self.stepped == stepped;
        self.stepped = stepped;
        goes_on
    }

    fn push(&mut self, undo: Undo) {
        if self.undo.len() >= UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(undo);
    }

    /// Notes that the keyboard has `taken` these colors, and with them every change
    /// before: a waiting change goes out together with the next one.
    pub(crate) fn stored_taken(&mut self, taken: &KeyColors) {
        self.undoing.drain(..self.answered_undoing(taken));
        for undoing in &mut self.undoing {
            if undoing.change.answered(taken) > 0 {
                undoing.change.asked.clear();
            }
        }
        let newest = self.newest_answered(taken);
        for undo in self.undo.iter_mut().take(newest.map_or(0, |at| at + 1)) {
            if let Undo::Stored(change) = undo {
                change.asked.clear();
            }
        }
    }

    /// Forgets the changes of stored colors that the keyboard has `refused`, and puts
    /// back those that it did not take back. Later ones still wait.
    pub(crate) fn stored_refused(&mut self, refused: &KeyColors) {
        self.stepped = None;
        // A change that is being taken back, but was refused itself, never was.
        self.undoing.retain_mut(|undoing| {
            let change = &mut undoing.change;
            let answered = change.answered(refused);
            change.asked.drain(..answered);
            answered == 0 || !change.asked.is_empty()
        });
        let newest = self.newest_answered(refused);
        for at in (0..newest.map_or(0, |at| at + 1)).rev() {
            let Undo::Stored(change) = &mut self.undo[at] else {
                continue;
            };
            if change.is_taken() {
                continue;
            }
            change.asked.drain(..change.answered(refused));
            if change.asked.is_empty() || newest != Some(at) {
                let before = change.before.clone();
                self.undo.remove(at);
                self.go_on_from(at, &before);
            }
        }
        let answered = self.answered_undoing(refused);
        let back: Vec<_> = self.undoing.drain(..answered).collect();
        for undoing in back.into_iter().rev() {
            // One that the keyboard never took is no step.
            if undoing.change.is_taken() {
                let at = undoing.place.min(self.undo.len());
                self.undo.insert(at, Undo::Stored(undoing.change));
                self.go_on_from(at + 1, &undoing.replaced);
            }
        }
    }

    /// Forgets how the whole keyboard was filled at every change.
    pub(crate) fn forget_fills(&mut self) {
        self.before_clear = None;
        for undo in &mut self.undo {
            let (Undo::Controlled { blend, .. } | Undo::Stored(StoredChange { blend, .. })) = undo;
            blend.forget_fill();
        }
        for undoing in &mut self.undoing {
            undoing.change.blend.forget_fill();
        }
    }

    /// Returns the place of the newest change of stored colors that `colors` answer.
    fn newest_answered(&self, colors: &KeyColors) -> Option<usize> {
        self.undo
            .iter()
            .rposition(|undo| matches!(undo, Undo::Stored(change) if change.answered(colors) > 0))
    }

    /// Returns how many of the changes being taken back `colors` answer.
    fn answered_undoing(&self, colors: &KeyColors) -> usize {
        let mut undoing = self.undoing.iter();
        let newest = undoing.rposition(|undoing| is_answered(&undoing.asked, colors));
        newest.map_or(0, |at| at + 1)
    }

    /// Lets the waiting changes from the place `at` on start from `colors`: what was
    /// asked for before them did not come.
    fn go_on_from(&mut self, at: usize, colors: &BTreeMap<PartId, RgbColor>) {
        for (&part, &color) in colors {
            let mut later = self.undo[at..].iter_mut();
            let next = later.find_map(|undo| match undo {
                Undo::Stored(change) if change.asks_for(part) => Some(change),
                _ => None,
            });
            if let Some(change) = next {
                change.before.insert(part, color);
            }
        }
    }

    /// Returns `config` with the colors before the last change, if there was
    /// one, and the blend from then.
    pub(crate) fn undo(&mut self, config: &ControlConfig) -> Option<(ControlConfig, UsedBlend)> {
        self.stepped = None;
        let Undo::Controlled { base, own, blend } = self.undo.pop()? else {
            return None;
        };
        let config = ControlConfig {
            color: base,
            colors: own,
            ..config.clone()
        };
        Some((config, blend))
    }

    /// Takes back the last change of the colors that a keyboard stores, if one still
    /// makes a difference to the shown `keys`. Returns the colors to send and
    /// the blend from before it.
    pub(crate) fn undo_stored(&mut self, keys: &ShownKeys) -> Option<(KeyColors, UsedBlend)> {
        self.stepped = None;
        while let Some(undo) = self.undo.pop() {
            let Undo::Stored(change) = undo else {
                continue;
            };
            if let Some(back) = keys.back_to(&change.before) {
                let blend = change.blend.clone();
                self.undoing.push(Undoing {
                    change,
                    place: self.undo.len(),
                    asked: back.colors.clone(),
                    replaced: back.before,
                });
                return Some((back.colors, blend));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::PartLabel;
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT as LAYOUT};
    use mygearpanel_ui::widget::{MapPart, PartMap};
    use mygearpanel_ui::{Pick, Rect, Size};

    use super::*;
    use crate::app::Model;
    use crate::control::Source;
    use crate::settings_store::DeviceKey;

    fn blend() -> UsedBlend {
        UsedBlend::of(&Model::default(), DeviceKey::new(1, 2))
    }

    fn index_of(id: u8) -> usize {
        LAYOUT.parts().position(|part| part.id.0 == id).unwrap()
    }

    fn picked(selection: &Selection) -> Vec<u8> {
        selection.parts().iter().map(|part| part.0).collect()
    }

    #[test]
    fn selection_of_any_group_holds_no_volume_roller() {
        let mut groups = PartGroup::ALL.iter();

        assert!(groups.all(|group| !group.parts(&LAYOUT).contains(&PartId(103))));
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
            selection.remember(&config, &change, Some(StepsOf::Color), blend());
            config = config.with(change);
        }

        let (back, _) = selection.undo(&config).unwrap();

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
        let each = ControlChange::PaintEach([(PartId(4), red)].into());
        let (color, first, second) = (
            Some(StepsOf::Color),
            Some(StepsOf::BlendColor(0)),
            Some(StepsOf::BlendColor(1)),
        );
        for (change, steps, count) in [
            (&whole, color, 1),
            (&part, color, 2),
            (&part, color, 2),
            (&part, None, 3),
            (&part, None, 4),
            (&part, color, 5),
            (&each, first, 6),
            (&each, first, 6),
            (&each, second, 7),
            (&each, Some(StepsOf::BlendPlace(1)), 8),
        ] {
            selection.remember(&config, change, steps, blend());

            assert_eq!(selection.undo.len(), count, "{change:?}, {steps:?}");
        }
    }

    #[test]
    fn selection_forgets_the_oldest_change_past_the_limit() {
        let mut selection = Selection::default();
        let config = ControlConfig::default();
        for turn in 0..=UNDO_LIMIT {
            let level = if turn % 2 == 0 { 0 } else { 255 };
            let color = RgbColor::new(level, level, level);
            selection.remember(&config, &ControlChange::Color(color), None, blend());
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
            source: Source::App,
            color: red,
            ..first.clone()
        };
        selection.remember(&first, &ControlChange::Color(red), None, blend());

        let (back, _) = selection.undo(&second).unwrap();

        assert_eq!(back.color, first.color);
        assert_eq!(back.source, Source::App, "only the colors go back");
        assert!(!selection.can_undo());
        assert_eq!(selection.undo(&back), None);
    }
}
