//! In which order a keyboard gets another macro, or one less.
//!
//! Pure rules, no I/O. A key that plays a macro which the keyboard does not hold plays all of
//! them, so every change keeps this order, whatever breaks off in between:
//!
//! 1. the [`Journal`] is written to the file ([`crate::keyboard_macros`]),
//! 2. the key plays no macro any more,
//! 3. the keyboard gets all macros anew,
//! 4. the key gets its macro,
//! 5. the journal is closed.
//!
//! A macro of another program is never read or changed here. While there are any, only the
//! work of a key can be changed.

use std::collections::{BTreeMap, BTreeSet};

use mygearpanel_core::{
    KeyChange, KeyLayer, KeyMacro, KeyUsage, KeyWork, MacroId, MacroPlay, MacroSpec, MacroState,
    Modifiers, PartId, StoredKeys, StoredKeysSpec, StoredMacro, StoredMacros, StoredWork,
};

use crate::keyboard_macros::{Journal, OwnMacro, to_slots};
use crate::macros::{Macro, NotStorable, PlayMode};

/// What a keyboard holds, as it was read right before a change.
#[derive(Debug, Clone, Copy)]
pub struct Held<'a> {
    /// What its keys do on every layer that it has.
    pub layers: &'a BTreeMap<KeyLayer, StoredKeys>,
    /// Whose macros it holds.
    pub macros: &'a StoredMacros,
}

/// A change of one key that plays a macro, or is to play one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The layer of the key.
    pub layer: KeyLayer,
    /// The key.
    pub part: PartId,
    /// What it did when the user chose.
    pub seen: StoredWork,
    /// What it is to do.
    pub wanted: Wanted,
}

/// What a key is to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// Play this macro.
    Macro(Macro),
    /// This work, which is no macro, or `None` for its default.
    Work(Option<KeyWork>),
}

/// One call of the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A key gets other work. It names no macro that the keyboard does not hold.
    Key(KeyChange),
    /// The keyboard gets the macros after the change in place of those before it.
    Macros,
}

/// How a change is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// What is written to the file before the first step. `None` if no macro of ours is
    /// touched.
    pub journal: Option<Journal>,
    /// The steps in their order.
    pub steps: Vec<Step>,
}

/// Why a change of the macros is not begun. Nothing was written then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The keyboard cannot store this macro.
    NotStorable(NotStorable),
    /// There is no room for it.
    Full,
    /// The keyboard holds macros of another program.
    OtherProgram,
    /// The key does not do any more what the user saw.
    KeyChanged,
    /// A change before this one is not finished.
    Unfinished,
    /// This key cannot be changed, or not to this work.
    Unsupported,
}

impl Plan {
    /// Tells whether only the way changes in which a key plays its macro. If that breaks off,
    /// the key plays the macro in one of both ways, and nothing is left to finish.
    #[must_use]
    pub fn is_only_playback(&self) -> bool {
        matches!(
            self.steps[..],
            [Step::Key(KeyChange {
                wanted: Some(KeyWork::Macro { .. }),
                ..
            })]
        )
    }
}

impl Held<'_> {
    /// Returns what the key does.
    fn work(&self, layer: KeyLayer, part: PartId) -> Option<StoredWork> {
        self.layers.get(&layer)?.works.get(&part).copied()
    }

    /// Returns `work` of a key as it is read from the keyboard: its default can be named as
    /// a work too.
    fn as_read(&self, layer: KeyLayer, part: PartId, work: StoredWork) -> StoredWork {
        // With Fn a key without a shortcut does what it does without Fn from the factory.
        let default = [layer, KeyLayer::Plain]
            .iter()
            .filter_map(|layer| self.layers.get(layer))
            .find_map(|keys| keys.defaults.get(&part));
        let itself = KeyWork::Press {
            modifiers: Modifiers::NONE,
            key: KeyUsage(part.0),
        };
        if work == StoredWork::Set(default.copied().unwrap_or(itself)) {
            StoredWork::Default
        } else {
            work
        }
    }

    /// Returns the macros that any other key than this one names.
    fn named_by_others(&self, layer: KeyLayer, part: PartId) -> BTreeSet<MacroId> {
        let mut named = BTreeSet::new();
        for (&other, keys) in self.layers {
            let works = keys.works.iter();
            let others = works.filter(|&(&key, _)| (other, key) != (layer, part));
            named.extend(others.filter_map(|(_, work)| macro_of(*work)));
            named.extend(&keys.other_macros);
        }
        named
    }
}

/// Returns the number of the macro that a key with `work` plays.
#[must_use]
pub const fn macro_of(work: StoredWork) -> Option<MacroId> {
    match work {
        StoredWork::Set(KeyWork::Macro(StoredMacro { id, .. })) => Some(id),
        _ => None,
    }
}

/// Tells whether a key with `work` may name a macro. It may also name one in a way that we do
/// not know, and nothing tells which, so a change of it is made with the same care.
#[must_use]
pub const fn may_name_macro(work: StoredWork) -> bool {
    macro_of(work).is_some() || matches!(work, StoredWork::Other(_))
}

/// Returns how the change that the user `asked` for is made, in a keyboard with `spec` that
/// was `held` right before and in which we have stored `slots`.
///
/// Macros that no key plays any more are left out whenever the macros are written. If the
/// keyboard was cleared by somebody, those that a key still names come back with it.
///
/// # Errors
///
/// Returns why it is not made.
pub fn plan_change(
    spec: &StoredKeysSpec,
    held: Held<'_>,
    slots: &[OwnMacro],
    asked: &Asked,
) -> Result<Plan, Refusal> {
    let (layer, part) = (asked.layer, asked.part);
    let room = spec.macros.ok_or(Refusal::Unsupported)?;
    let now = held.work(layer, part).ok_or(Refusal::Unsupported)?;
    if spec.fixed.contains(&(layer, part)) {
        return Err(Refusal::Unsupported);
    }
    let is_paired = matches!(now, StoredWork::Paired(_));
    if is_paired || held.as_read(layer, part, asked.seen) != now {
        return Err(Refusal::KeyChanged);
    }
    let is_foreign = matches!(held.macros.state, MacroState::Foreign | MacroState::Mixed);
    let was_cleared = held.macros.state == MacroState::Empty && !slots.is_empty();
    let others = held.named_by_others(layer, part);
    let kept = slots.iter().filter(|slot| others.contains(&slot.id));
    let kept: Vec<OwnMacro> = kept.cloned().collect();
    let begun = |wanted| KeyChange {
        layer,
        part,
        seen: now,
        wanted,
    };
    let change = |wanted| Step::Key(begun(wanted));
    let journal = |after, wanted| {
        Some(Journal {
            after,
            was_cleared,
            layer,
            part,
            seen: now,
            wanted,
        })
    };

    let played = match &asked.wanted {
        Wanted::Work(Some(KeyWork::Macro { .. })) => return Err(Refusal::Unsupported),
        Wanted::Work(wanted) => {
            let wanted = *wanted;
            let only_key = vec![change(wanted)];
            if is_foreign {
                return Ok(Plan {
                    journal: None,
                    steps: only_key,
                });
            }
            let is_written = if was_cleared {
                !kept.is_empty()
            } else {
                kept.len() != slots.len()
            };
            let steps = if is_written {
                steps_with_macros(spec, held, slots, &kept, &begun(wanted))
            } else {
                only_key
            };
            return Ok(Plan {
                journal: journal(kept, wanted),
                steps,
            });
        }
        Wanted::Macro(_) if is_foreign => return Err(Refusal::OtherProgram),
        Wanted::Macro(played) => played,
    };

    let (contents, play) = played.to_stored(&room).map_err(Refusal::NotStorable)?;
    if !was_cleared && let Some(after) = with_same_events(&room, slots, now, played, &contents) {
        let wanted = macro_of(now).map(|id| KeyWork::Macro(StoredMacro { id, play }));
        return Ok(Plan {
            journal: journal(after, wanted),
            steps: vec![change(wanted)],
        });
    }
    let taken: BTreeSet<MacroId> = others.union(&held.macros.ids).copied().collect();
    let id = (0..room.count).map(MacroId).find(|id| !taken.contains(id));
    let id = id.ok_or(Refusal::Full)?;
    let (mut after, offset) = make_room(&room, kept, room.len_of(&contents))?;
    after.push(OwnMacro {
        id,
        offset,
        layer,
        part,
        played: played.clone(),
    });
    let wanted = Some(KeyWork::Macro(StoredMacro { id, play }));
    let steps = steps_with_macros(spec, held, slots, &after, &begun(wanted));
    Ok(Plan {
        journal: journal(after, wanted),
        steps,
    })
}

/// Returns the steps that finish the change in `journal`, or `None` if the keyboard, as it
/// was `held` right before, cannot come from it. `slots` are those before it.
///
/// Every step is made again, also one whose outcome is there already: the end of a write that
/// broke off cannot be read, and the keyboard may forget what came before it.
#[must_use]
pub fn plan_finish(
    spec: &StoredKeysSpec,
    held: Held<'_>,
    slots: &[OwnMacro],
    journal: &Journal,
) -> Option<Vec<Step>> {
    let (layer, part) = (journal.layer, journal.part);
    let has_none = slots.is_empty() || journal.was_cleared || journal.after.is_empty();
    let is_from_it = match held.macros.state {
        MacroState::Before | MacroState::After | MacroState::Mixed => true,
        MacroState::Empty => has_none,
        MacroState::Foreign => false,
    };
    let now = held.work(layer, part)?;
    let wanted = journal.wanted.map_or(StoredWork::Default, StoredWork::Set);
    let expected = [
        journal.seen,
        StoredWork::Set(KeyWork::Nothing),
        held.as_read(layer, part, wanted),
    ];
    let is_expected = is_from_it && expected.contains(&now);
    is_expected.then(|| {
        let begun = KeyChange {
            layer,
            part,
            seen: journal.seen,
            wanted: journal.wanted,
        };
        steps_with_macros(spec, held, slots, &journal.after, &begun)
    })
}

/// Returns the steps of the change that `begun` names and that replaces the macros `slots` by
/// those `after`. The key can do something else by now than when it began.
fn steps_with_macros(
    spec: &StoredKeysSpec,
    held: Held<'_>,
    slots: &[OwnMacro],
    after: &[OwnMacro],
    begun: &KeyChange,
) -> Vec<Step> {
    let (layer, part) = (begun.layer, begun.part);
    let now = held.work(layer, part).unwrap_or(begun.seen);
    let gets_macro = matches!(begun.wanted, Some(KeyWork::Macro { .. }));
    let is_freed = may_name_macro(begun.seen) || may_name_macro(now);
    let mut steps = Vec::with_capacity(3);
    let mut seen = now;
    // The layers whose keys are written before the macros.
    let mut settled = BTreeSet::new();
    if is_freed {
        let wanted = if gets_macro {
            Some(KeyWork::Nothing)
        } else {
            begun.wanted
        };
        let freed = wanted.map_or(StoredWork::Default, StoredWork::Set);
        let is_done = now == held.as_read(layer, part, freed);
        steps.push(Step::Key(KeyChange {
            // Only a change that names a macro is written although it reads as done.
            seen: if is_done { begun.seen } else { now },
            wanted,
            ..*begun
        }));
        settled.insert(layer);
        seen = freed;
    }
    // A key that does not play its macro any more may have lost it in a write that broke off.
    // The keyboard could forget such a write and name the macro again, so the keys are
    // written once more before it goes.
    for slot in slots {
        let is_lost = after.iter().all(|kept| kept.id != slot.id);
        let work = held.work(slot.layer, slot.part);
        if is_lost
            && let Some(change) = work.and_then(|work| write_again(spec, slot, work))
            && settled.insert(slot.layer)
        {
            steps.push(Step::Key(change));
        }
    }
    steps.push(Step::Macros);
    if gets_macro || !is_freed {
        steps.push(Step::Key(KeyChange { seen, ..*begun }));
    }
    steps
}

/// Returns the change that writes the keys of the layer of `slot` once more, whose key does
/// `work` and not play it any more. `None` if no change of ours can have put that work there.
fn write_again(spec: &StoredKeysSpec, slot: &OwnMacro, work: StoredWork) -> Option<KeyChange> {
    let wanted = match work {
        StoredWork::Default => None,
        StoredWork::Set(KeyWork::Keyboard(function)) if spec.functions.contains(&function) => {
            Some(KeyWork::Keyboard(function))
        }
        StoredWork::Set(KeyWork::Keyboard(_) | KeyWork::Macro { .. }) => return None,
        StoredWork::Set(work) if spec.kinds.contains(&work.kind()) => Some(work),
        _ => return None,
    };
    let play = MacroPlay::Once;
    Some(KeyChange {
        layer: slot.layer,
        part: slot.part,
        // It is written although it reads as wanted only if it names a macro.
        seen: StoredWork::Set(KeyWork::Macro(StoredMacro { id: slot.id, play })),
        wanted,
    })
}

/// Returns `slots` with `played` in place of the macro of a key that does `now`, if the
/// keyboard with this `room` stores the same `contents` for both: then only the way it is
/// played changes.
fn with_same_events(
    room: &MacroSpec,
    slots: &[OwnMacro],
    now: StoredWork,
    played: &Macro,
    contents: &KeyMacro,
) -> Option<Vec<OwnMacro>> {
    let id = macro_of(now)?;
    let mut after = slots.to_vec();
    let slot = after.iter_mut().find(|slot| slot.id == id)?;
    let (stored, _) = slot.played.to_stored(room).ok()?;
    slot.played = played.clone();
    (stored == *contents).then_some(after)
}

/// Returns `kept` and the place for one more macro of `len` bytes: the first gap that is long
/// enough. Only if there is none all of them are moved together.
fn make_room(
    room: &MacroSpec,
    mut kept: Vec<OwnMacro>,
    len: usize,
) -> Result<(Vec<OwnMacro>, usize), Refusal> {
    let lens: BTreeMap<MacroId, usize> = to_slots(&kept, room)
        .iter()
        .map(|slot| (slot.id, room.len_of(&slot.contents)))
        .collect();
    let len_of = |slot: &OwnMacro| lens.get(&slot.id).copied().unwrap_or_default();
    let used: usize = lens.values().sum();
    if used + len > room.bytes {
        return Err(Refusal::Full);
    }
    kept.sort_by_key(|slot| slot.offset);
    let mut end = 0;
    for slot in &kept {
        if slot.offset >= end + len {
            return Ok((kept, end));
        }
        end = end.max(slot.offset + len_of(slot));
    }
    if end + len <= room.bytes {
        return Ok((kept, end));
    }
    let mut end = 0;
    for slot in &mut kept {
        slot.offset = end;
        end += len_of(slot);
    }
    Ok((kept, end))
}

/// Returns `played` as a key plays it that has `play` in the keyboard: another program can
/// have changed that. A macro that holds its keys is stored in a way of its own and stays.
#[must_use]
pub fn as_played(played: &Macro, play: MacroPlay) -> Macro {
    let mode = match (played.mode, play) {
        (PlayMode::HeldDown, _) => PlayMode::HeldDown,
        (_, MacroPlay::Once) => PlayMode::Once,
        (_, MacroPlay::Times(count)) => PlayMode::Times(count),
        (_, MacroPlay::UntilPressed) => PlayMode::UntilPressed,
    };
    let mut played = played.clone();
    played.mode = mode;
    played
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use mygearpanel_core::{KeyWorkKind, MacroMode, MediaKey, PlayCount};

    use super::*;

    const PAUSE: PartId = PartId(0x48);
    const HOME: PartId = PartId(0x4A);
    const END: PartId = PartId(0x4D);
    const DELETE: PartId = PartId(0x4C);

    const NOTHING: Option<KeyWork> = Some(KeyWork::Nothing);
    const MUTE: Option<KeyWork> = Some(KeyWork::Media(MediaKey::Mute));

    /// Room for three macros with one tap each.
    const SPEC: StoredKeysSpec = StoredKeysSpec {
        kinds: &[
            KeyWorkKind::Press,
            KeyWorkKind::Media,
            KeyWorkKind::Nothing,
            KeyWorkKind::Macro,
        ],
        functions: &[],
        mouse: &[],
        has_fn_layer: true,
        fixed: &[(KeyLayer::Plain, DELETE)],
        macros: Some(MacroSpec {
            bytes: 36,
            count: 5,
            bytes_per_macro: 4,
            bytes_per_event: 4,
            modes: &[
                MacroMode::Once,
                MacroMode::Times,
                MacroMode::UntilPressed,
                MacroMode::Held,
            ],
            longest_pause: Duration::from_secs(60),
            pause_between_plays: Duration::from_millis(12),
            stops_when_read: true,
        }),
    };

    /// Returns a macro with `taps` of F13.
    fn taps(mode: &str, taps: usize) -> Macro {
        let steps = " 7c+20 7c-20".repeat(taps);
        format!("{mode} recorded{steps}").parse().unwrap()
    }

    fn own(id: u8, offset: usize, part: PartId) -> OwnMacro {
        OwnMacro {
            id: MacroId(id),
            offset,
            layer: KeyLayer::Plain,
            part,
            played: taps("once", 1),
        }
    }

    const fn plays(id: u8) -> KeyWork {
        KeyWork::Macro(StoredMacro {
            id: MacroId(id),
            play: MacroPlay::Once,
        })
    }

    fn stored(wanted: Option<KeyWork>) -> StoredWork {
        wanted.map_or(StoredWork::Default, StoredWork::Set)
    }

    const fn key(part: PartId, seen: StoredWork, wanted: Option<KeyWork>) -> Step {
        Step::Key(KeyChange {
            layer: KeyLayer::Plain,
            part,
            seen,
            wanted,
        })
    }

    /// A keyboard without Fn, for the plans of a test.
    struct Keyboard {
        layers: BTreeMap<KeyLayer, StoredKeys>,
        macros: StoredMacros,
    }

    impl Keyboard {
        /// Returns one whose keys do `works` and whose macros have the numbers `ids`.
        fn new(works: &[(PartId, Option<KeyWork>)], state: MacroState, ids: &[u8]) -> Self {
            let usual = [PAUSE, HOME, END, DELETE].map(|part| (part, None));
            let works = usual.iter().chain(works);
            let keys = StoredKeys {
                works: works.map(|&(part, work)| (part, stored(work))).collect(),
                ..StoredKeys::default()
            };
            Self {
                layers: [(KeyLayer::Plain, keys)].into(),
                macros: StoredMacros {
                    state,
                    ids: ids.iter().copied().map(MacroId).collect(),
                },
            }
        }

        fn held(&self) -> Held<'_> {
            Held {
                layers: &self.layers,
                macros: &self.macros,
            }
        }

        /// Plans to give `part` what is `wanted`, as the user saw it now.
        fn plan(&self, slots: &[OwnMacro], part: PartId, wanted: Wanted) -> Result<Plan, Refusal> {
            let seen = self.held().work(KeyLayer::Plain, part).unwrap();
            let layer = KeyLayer::Plain;
            let asked = Asked {
                layer,
                part,
                seen,
                wanted,
            };
            plan_change(&SPEC, self.held(), slots, &asked)
        }
    }

    /// Returns the number, the place and the key of each macro after `plan`.
    fn places(plan: &Plan) -> Vec<(u8, usize, PartId)> {
        let after = &plan.journal.as_ref().unwrap().after;
        let places = after.iter().map(|slot| (slot.id.0, slot.offset, slot.part));
        places.collect()
    }

    #[test]
    fn first_macro_is_written_before_its_key_names_it() {
        let keyboard = Keyboard::new(&[(PAUSE, MUTE)], MacroState::Empty, &[]);

        let plan = keyboard.plan(&[], PAUSE, Wanted::Macro(taps("once", 1)));

        let plan = plan.unwrap();
        assert_eq!(places(&plan), [(0, 0, PAUSE)]);
        assert_eq!(
            plan.steps,
            [Step::Macros, key(PAUSE, stored(MUTE), Some(plays(0)))]
        );
    }

    #[test]
    fn key_is_free_while_its_macro_is_replaced_or_removed() {
        let slots = [own(0, 0, PAUSE), own(1, 12, HOME)];
        let works = [(PAUSE, Some(plays(0))), (HOME, Some(plays(1)))];
        let keyboard = Keyboard::new(&works, MacroState::After, &[0, 1]);

        let replaced = keyboard.plan(&slots, PAUSE, Wanted::Macro(taps("once", 2)));
        let removed = keyboard.plan(&slots, PAUSE, Wanted::Work(MUTE));

        let replaced = replaced.unwrap();
        assert_eq!(
            replaced.steps,
            [
                key(PAUSE, stored(Some(plays(0))), NOTHING),
                Step::Macros,
                // The old number still has an entry when the new one is chosen.
                key(PAUSE, stored(NOTHING), Some(plays(2))),
            ]
        );
        // No gap is long enough for it, so both are moved together.
        assert_eq!(places(&replaced), [(1, 0, HOME), (2, 12, PAUSE)]);
        let removed = removed.unwrap();
        assert_eq!(
            removed.steps,
            [key(PAUSE, stored(Some(plays(0))), MUTE), Step::Macros]
        );
        assert_eq!(places(&removed), [(1, 12, HOME)]);
    }

    #[test]
    fn new_macro_takes_the_first_gap_and_a_number_that_nothing_names() {
        let slots = [own(2, 24, HOME), own(4, 0, END)];
        let mut keyboard = Keyboard::new(
            &[
                (HOME, Some(plays(2))),
                (END, Some(plays(4))),
                (DELETE, Some(plays(0))),
            ],
            MacroState::After,
            &[2, 4],
        );
        let plan = |keyboard: &Keyboard, taps_of: usize| {
            let plan = keyboard.plan(&slots, PAUSE, Wanted::Macro(taps("once", taps_of)));
            plan.map(|plan| places(&plan))
        };

        // Nothing has the number 0, but a key names it.
        let expected = [(4, 0, END), (2, 24, HOME), (1, 12, PAUSE)];
        assert_eq!(plan(&keyboard, 1).unwrap(), expected);
        assert_eq!(plan(&keyboard, 2), Err(Refusal::Full));

        let keys = keyboard.layers.get_mut(&KeyLayer::Plain).unwrap();
        keys.other_macros = [MacroId(1)].into();
        assert_eq!(plan(&keyboard, 1).unwrap()[2].0, 3);
        let keys = keyboard.layers.get_mut(&KeyLayer::Plain).unwrap();
        keys.other_macros.insert(MacroId(3));
        assert_eq!(plan(&keyboard, 1), Err(Refusal::Full));
    }

    #[test]
    fn number_without_a_macro_is_free_once_its_only_key_is() {
        let mut keyboard = Keyboard::new(&[(PAUSE, Some(plays(0)))], MacroState::Empty, &[]);
        let id = |keyboard: &Keyboard| {
            let plan = keyboard.plan(&[], PAUSE, Wanted::Macro(taps("once", 1)));
            places(&plan.unwrap())[0].0
        };

        assert_eq!(id(&keyboard), 0);
        let keys = keyboard.layers.get_mut(&KeyLayer::Plain).unwrap();
        keys.works.insert(END, stored(Some(plays(0))));
        assert_eq!(id(&keyboard), 1);
    }

    #[test]
    fn macro_without_a_key_goes_after_its_keys_were_written_once_more() {
        let slots = [own(0, 0, PAUSE), own(1, 12, HOME)];
        let keyboard = Keyboard::new(&[(HOME, Some(plays(1)))], MacroState::After, &[0, 1]);

        let plan = keyboard.plan(&slots, END, Wanted::Macro(taps("once", 1)));

        let plan = plan.unwrap();
        assert_eq!(places(&plan), [(1, 12, HOME), (2, 0, END)]);
        assert_eq!(
            plan.steps,
            [
                key(PAUSE, stored(Some(plays(0))), None),
                Step::Macros,
                key(END, StoredWork::Default, Some(plays(2))),
            ]
        );
        // It stays if another program let another key play it.
        let works = [(HOME, Some(plays(1))), (DELETE, Some(plays(0)))];
        let keyboard = Keyboard::new(&works, MacroState::After, &[0, 1]);
        let plan = keyboard.plan(&slots, END, Wanted::Macro(taps("once", 1)));
        assert_eq!(places(&plan.unwrap()).len(), 3);
    }

    #[test]
    fn cleared_keyboard_gets_back_what_its_keys_still_name() {
        let slots = [own(0, 0, PAUSE), own(1, 12, HOME)];
        let keyboard = Keyboard::new(&[(HOME, Some(plays(1)))], MacroState::Empty, &[]);

        let saved = keyboard.plan(&slots, END, Wanted::Macro(taps("once", 1)));
        let freed = keyboard.plan(&slots, HOME, Wanted::Work(None));

        let saved = saved.unwrap();
        assert_eq!(places(&saved), [(1, 12, HOME), (0, 0, END)]);
        assert!(saved.journal.unwrap().was_cleared);
        // Nothing is left to be written.
        let freed = freed.unwrap();
        assert_eq!(freed.steps, [key(HOME, stored(Some(plays(1))), None)]);
        assert_eq!(places(&freed), []);
    }

    #[test]
    fn macros_of_another_program_leave_only_the_work_of_a_key() {
        let keyboard = Keyboard::new(&[(PAUSE, Some(plays(0)))], MacroState::Foreign, &[0]);

        let changed = keyboard.plan(&[], PAUSE, Wanted::Work(MUTE)).unwrap();
        let saved = keyboard.plan(&[], HOME, Wanted::Macro(taps("once", 1)));

        assert_eq!(changed.journal, None);
        assert_eq!(changed.steps, [key(PAUSE, stored(Some(plays(0))), MUTE)]);
        assert_eq!(saved, Err(Refusal::OtherProgram));
    }

    #[test]
    fn change_that_cannot_be_made_is_refused() {
        let works = [(PAUSE, Some(plays(0)))];
        let mut keyboard = Keyboard::new(&works, MacroState::Empty, &[]);
        let once = || Wanted::Macro(taps("once", 1));
        let ask = |keyboard: &Keyboard, part, seen, wanted| {
            let layer = KeyLayer::Plain;
            let asked = Asked {
                layer,
                part,
                seen,
                wanted,
            };
            let plan = plan_change(&SPEC, keyboard.held(), &[], &asked);
            plan.map(|_| ())
        };
        let default = StoredWork::Default;

        for (part, seen, wanted, refusal) in [
            (PAUSE, default, once(), Refusal::KeyChanged),
            (HOME, stored(MUTE), once(), Refusal::KeyChanged),
            (DELETE, default, once(), Refusal::Unsupported),
            (PartId(0x99), default, once(), Refusal::Unsupported),
            (
                HOME,
                default,
                Wanted::Work(Some(plays(0))),
                Refusal::Unsupported,
            ),
            (
                HOME,
                default,
                Wanted::Macro(taps("while_held", 1)),
                Refusal::NotStorable(NotStorable::Mode),
            ),
        ] {
            assert_eq!(ask(&keyboard, part, seen, wanted), Err(refusal), "{part:?}");
        }

        // The default of a key can be named as a work.
        let itself = StoredWork::Set(KeyWork::Press {
            modifiers: Modifiers::NONE,
            key: KeyUsage(HOME.0),
        });
        assert_eq!(ask(&keyboard, HOME, itself, once()), Ok(()));
        let keys = keyboard.layers.get_mut(&KeyLayer::Plain).unwrap();
        keys.defaults.insert(HOME, KeyWork::Media(MediaKey::Mute));
        assert_eq!(ask(&keyboard, HOME, stored(MUTE), once()), Ok(()));
        let paired = StoredWork::Paired(END);
        let keys = keyboard.layers.get_mut(&KeyLayer::Plain).unwrap();
        keys.works.insert(HOME, paired);
        let refusal = ask(&keyboard, HOME, paired, once());
        assert_eq!(refusal, Err(Refusal::KeyChanged));
    }

    #[test]
    fn finishing_makes_every_step_again_if_the_keyboard_can_come_from_the_change() {
        let slots = [own(0, 0, PAUSE)];
        let journal = |seen, wanted| Journal {
            after: vec![own(1, 0, PAUSE)],
            was_cleared: false,
            layer: KeyLayer::Plain,
            part: PAUSE,
            seen,
            wanted,
        };
        let steps = |now, state, journal: &Journal| {
            let keyboard = Keyboard::new(&[(PAUSE, now)], state, &[0]);
            plan_finish(&SPEC, keyboard.held(), &slots, journal)
        };
        let replaced = journal(stored(Some(plays(0))), Some(plays(1)));
        let first = journal(stored(MUTE), Some(plays(1)));
        let removed = journal(stored(Some(plays(0))), MUTE);
        let last = key(PAUSE, stored(NOTHING), Some(plays(1)));

        for state in [MacroState::Before, MacroState::Mixed, MacroState::After] {
            for (journal, now, expected) in [
                (
                    &replaced,
                    Some(plays(0)),
                    vec![
                        key(PAUSE, stored(Some(plays(0))), NOTHING),
                        Step::Macros,
                        last,
                    ],
                ),
                // It names the macro, so that it is written although it reads as done.
                (
                    &replaced,
                    NOTHING,
                    vec![
                        key(PAUSE, stored(Some(plays(0))), NOTHING),
                        Step::Macros,
                        last,
                    ],
                ),
                (
                    &replaced,
                    Some(plays(1)),
                    vec![
                        key(PAUSE, stored(Some(plays(1))), NOTHING),
                        Step::Macros,
                        last,
                    ],
                ),
                (
                    &first,
                    MUTE,
                    vec![Step::Macros, key(PAUSE, stored(MUTE), Some(plays(1)))],
                ),
                (
                    &removed,
                    MUTE,
                    vec![key(PAUSE, stored(Some(plays(0))), MUTE), Step::Macros],
                ),
                (
                    &removed,
                    NOTHING,
                    vec![key(PAUSE, stored(NOTHING), MUTE), Step::Macros],
                ),
            ] {
                // The macro before goes too, and is written once more only if its key is not.
                let mut steps = steps(now, state, journal).unwrap();
                if now == MUTE && *journal == first {
                    assert_eq!(steps.remove(0), key(PAUSE, stored(Some(plays(0))), MUTE));
                }
                assert_eq!(steps, expected, "{now:?}, {state:?}");
            }
            assert_eq!(steps(None, state, &replaced), None);
        }
        assert_eq!(steps(Some(plays(0)), MacroState::Foreign, &replaced), None);
        // Somebody cleared it: there were macros on both sides.
        assert_eq!(steps(Some(plays(0)), MacroState::Empty, &replaced), None);
        let to_none = Journal {
            after: Vec::new(),
            ..removed
        };
        assert!(steps(MUTE, MacroState::Empty, &to_none).is_some());
    }

    #[test]
    fn only_the_key_is_written_if_the_keyboard_stores_the_same_events() {
        let slots = [own(0, 0, PAUSE), own(3, 12, HOME)];
        let keyboard = Keyboard::new(&[(PAUSE, Some(plays(0)))], MacroState::After, &[0, 3]);

        let plan = keyboard.plan(&slots, PAUSE, Wanted::Macro(taps("times:3", 1)));

        let plan = plan.unwrap();
        let wanted = Some(KeyWork::Macro(StoredMacro {
            id: MacroId(0),
            play: MacroPlay::Times(PlayCount::new(3).unwrap()),
        }));
        assert_eq!(plan.steps, [key(PAUSE, stored(Some(plays(0))), wanted)]);
        // The other one is not played any more, but it stays while no macro is written.
        assert_eq!(places(&plan), [(0, 0, PAUSE), (3, 12, HOME)]);
        assert_eq!(plan.journal.unwrap().after[0].played, taps("times:3", 1));
    }
}
