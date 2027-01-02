//! Picking on a drawing, the same way for every tab: a click on a picked part drops it, and
//! one on another part picks that.

use std::collections::BTreeSet;

use mygearpanel_core::PartId;
use mygearpanel_ui::widget::MapPick;

/// How many parts can be picked at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HowMany {
    /// One: a click on another part changes to it.
    One,
    /// Two: a click on a third part starts anew with it.
    Two,
    /// Any number, also with a frame.
    Many,
}

/// What is picked on a drawing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Picked {
    parts: BTreeSet<PartId>,
    cursor: Option<usize>,
}

impl Picked {
    /// Returns the picked parts.
    pub const fn parts(&self) -> &BTreeSet<PartId> {
        &self.parts
    }

    /// Returns where the arrow keys are on the drawing.
    pub const fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Picks `parts` and nothing else.
    pub fn pick_only(&mut self, parts: impl IntoIterator<Item = PartId>) {
        self.parts = parts.into_iter().collect();
    }

    /// Follows the user on a drawing where `how_many` parts can be picked and `part_of`
    /// tells the part of an index. Returns whether the picked parts changed.
    pub fn follow(
        &mut self,
        pick: &MapPick,
        how_many: HowMany,
        part_of: impl Fn(usize) -> Option<PartId>,
    ) -> bool {
        let index = match (pick, how_many) {
            (MapPick::Cursor(index), _) => {
                self.cursor = Some(*index);
                return false;
            }
            (MapPick::Clear, _) => {
                let had_parts = !self.parts.is_empty();
                self.parts.clear();
                return had_parts;
            }
            (MapPick::Frame { start, parts }, HowMany::Many) => {
                let before = self.parts.len();
                // A frame that starts on a picked part drops what it touches.
                let start = start.and_then(&part_of);
                let drops = start.is_some_and(|part| self.parts.contains(&part));
                for part in parts.iter().copied().filter_map(part_of) {
                    if drops {
                        self.parts.remove(&part);
                    } else {
                        self.parts.insert(part);
                    }
                }
                return self.parts.len() != before;
            }
            _ => clicked(pick),
        };
        let Some((index, part)) = index.and_then(|index| Some((index, part_of(index)?))) else {
            return false;
        };
        self.cursor = Some(index);
        if !self.parts.remove(&part) {
            let is_full = match how_many {
                HowMany::One => !self.parts.is_empty(),
                HowMany::Two => self.parts.len() >= 2,
                HowMany::Many => false,
            };
            if is_full {
                self.parts.clear();
            }
            self.parts.insert(part);
        }
        true
    }
}

/// Returns the part that `pick` clicks where a frame picks nothing: there it is a click that
/// slipped.
pub(crate) const fn clicked(pick: &MapPick) -> Option<usize> {
    match pick {
        MapPick::Part(index) => Some(*index),
        MapPick::Frame { start, .. } => *start,
        MapPick::Cursor(_) | MapPick::Clear => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [HowMany; 3] = [HowMany::One, HowMany::Two, HowMany::Many];

    /// Follows `picks` on a drawing of ten parts. Returns what is picked then, and whether
    /// the last one changed it.
    fn after(how_many: HowMany, picks: &[MapPick]) -> (Vec<u8>, bool) {
        let part_of = |index| u8::try_from(index).ok().filter(|&id| id < 10).map(PartId);
        let mut picked = Picked::default();
        let mut has_changed = false;
        for pick in picks {
            has_changed = picked.follow(pick, how_many, part_of);
        }
        let parts = picked.parts().iter().map(|part| part.0);
        (parts.collect(), has_changed)
    }

    fn clicks(how_many: HowMany, parts: &[usize]) -> (Vec<u8>, bool) {
        let clicks: Vec<_> = parts.iter().copied().map(MapPick::Part).collect();
        after(how_many, &clicks)
    }

    fn frame(start: Option<usize>, parts: &[usize]) -> MapPick {
        MapPick::Frame {
            start,
            parts: parts.to_vec(),
        }
    }

    #[test]
    fn a_second_click_drops_the_part() {
        for how_many in ALL {
            assert_eq!(clicks(how_many, &[3]), (vec![3], true), "{how_many:?}");
            assert_eq!(clicks(how_many, &[3, 3]), (vec![], true), "{how_many:?}");
        }
        for how_many in [HowMany::Two, HowMany::Many] {
            assert_eq!(clicks(how_many, &[3, 5, 3]), (vec![5], true));
            assert_eq!(clicks(how_many, &[3, 5, 5]), (vec![3], true));
        }
    }

    #[test]
    fn one_changes_to_the_next() {
        assert_eq!(clicks(HowMany::One, &[3, 5]), (vec![5], true));
    }

    #[test]
    fn two_start_anew_when_full() {
        assert_eq!(clicks(HowMany::Two, &[3, 5]), (vec![3, 5], true));
        assert_eq!(clicks(HowMany::Two, &[3, 5, 7]), (vec![7], true));
    }

    #[test]
    fn a_frame_is_a_click_for_one_and_two() {
        for how_many in [HowMany::One, HowMany::Two] {
            let slipped = frame(Some(5), &[4, 5]);
            assert_eq!(
                after(how_many, std::slice::from_ref(&slipped)),
                (vec![5], true)
            );
            assert_eq!(after(how_many, &[slipped.clone(), slipped]), (vec![], true));
            // It began between the parts.
            let outside = [MapPick::Part(3), frame(None, &[4, 5])];
            assert_eq!(after(how_many, &outside), (vec![3], false));
        }
    }

    #[test]
    fn many_follow_a_frame() {
        let adds = frame(None, &[3, 4, 5]);
        let drops = frame(Some(4), &[4, 5, 6]);

        let added = after(HowMany::Many, &[MapPick::Part(3), adds.clone()]);
        assert_eq!(added, (vec![3, 4, 5], true));
        let dropped = after(HowMany::Many, &[adds.clone(), drops]);
        assert_eq!(dropped, (vec![3], true));
        let again = after(HowMany::Many, &[adds.clone(), adds]);
        assert_eq!(again, (vec![3, 4, 5], false));
    }

    #[test]
    fn clear_drops_all() {
        for how_many in ALL {
            let picks = [MapPick::Part(3), MapPick::Part(5), MapPick::Clear];
            assert_eq!(after(how_many, &picks), (vec![], true));
            assert_eq!(after(how_many, &[MapPick::Clear]), (vec![], false));
        }
    }

    #[test]
    fn cursor_follows_clicks_and_arrows_and_picks_nothing() {
        let mut picked = Picked::default();
        let part_of = |index| (index == 3).then_some(PartId(3));

        picked.follow(&MapPick::Part(3), HowMany::One, part_of);
        assert_eq!(picked.cursor(), Some(3));
        assert!(!picked.follow(&MapPick::Part(4), HowMany::One, part_of));
        assert_eq!(picked.cursor(), Some(3), "there is no such part");
        assert!(!picked.follow(&MapPick::Cursor(4), HowMany::One, part_of));

        assert_eq!(picked.cursor(), Some(4));
        assert_eq!(picked.parts(), &BTreeSet::from([PartId(3)]));
    }
}
