//! What the keys of a keyboard do on one layer, as its page shows it: what the keyboard
//! has stored, with what was asked of it and is not answered yet.

use mygearpanel_core::{
    KeyChange, KeyLayer, KeyUsage, KeyWork, KeyboardLayout, KeyboardPart, Modifiers, PartId,
    StoredKeys, StoredKeysSpec, StoredWork,
};

use crate::asked_keys::AskedChange;
use crate::devices::{DeviceView, PairChange};
use crate::key_actions::key_parts;
use crate::key_names::{is_typing_key, key_part};

/// Returns what can be chosen for the keys that the keyboard `view` stores, and their
/// drawing, if it stores any.
pub(crate) fn stored_keys_of(
    view: &DeviceView,
) -> Option<(StoredKeysSpec, &'static KeyboardLayout)> {
    view.capabilities.stored_keys.zip(view.layout)
}

/// Returns the key that `part` of `layout` types, so that another key can type it too;
/// `None` if it types nothing, as Fn and the media keys. The number of a part is the
/// usage of its key.
pub(crate) fn usage_of(layout: &KeyboardLayout, part: PartId) -> Option<KeyUsage> {
    let part = key_part(layout, part).filter(|part| is_typing_key(part))?;
    Some(KeyUsage(part.id.0))
}

/// Returns the work of typing `key` alone.
const fn typing(key: KeyUsage) -> KeyWork {
    KeyWork::Press {
        modifiers: Modifiers::NONE,
        key,
    }
}

/// What every key does on one layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownWorks {
    layout: &'static KeyboardLayout,
    layer: KeyLayer,
    keys: StoredKeys,
}

impl ShownWorks {
    /// Creates what the keys of `layout` do on `layer`: what is `stored`, with what was
    /// `asked` for in its place, the oldest first.
    pub fn new(
        layout: &'static KeyboardLayout,
        layer: KeyLayer,
        stored: &StoredKeys,
        asked: impl IntoIterator<Item = AskedChange>,
    ) -> Self {
        let mut shown = Self {
            layout,
            layer,
            keys: stored.clone(),
        };
        for change in asked {
            shown.apply(change);
        }
        shown
    }

    /// Shows `change` as done, if it is about this layer.
    fn apply(&mut self, change: AskedChange) {
        let works = &mut self.keys.works;
        match change {
            AskedChange::Key(change) if change.layer == self.layer => {
                let work = self.stored_as(change.part, change.wanted);
                self.keys.works.insert(change.part, work);
            }
            // A pair is stored without Fn.
            AskedChange::Pair(change) if self.layer == KeyLayer::Plain => {
                let [first, second] = change.keys();
                let [one, other] = match change {
                    PairChange::Set(_) => [second, first].map(StoredWork::Paired),
                    PairChange::Separate(..) => [StoredWork::Default; 2],
                };
                works.extend([(first, one), (second, other)]);
            }
            AskedChange::Key(_) | AskedChange::Pair(_) => {}
        }
    }

    /// Returns the drawing of the keys.
    pub const fn layout(&self) -> &'static KeyboardLayout {
        self.layout
    }

    /// Returns the layer.
    pub const fn layer(&self) -> KeyLayer {
        self.layer
    }

    /// Returns what `part` has stored.
    pub fn stored(&self, part: PartId) -> StoredWork {
        let work = self.keys.works.get(&part).copied();
        work.unwrap_or(StoredWork::Default)
    }

    /// Returns the work of `part` if it is known and more than what stands on the key,
    /// also when it has that from the factory.
    pub fn work(&self, part: PartId) -> Option<KeyWork> {
        match self.stored(part) {
            StoredWork::Default => self.keys.defaults.get(&part).copied(),
            StoredWork::Set(work) => Some(work),
            StoredWork::Paired(_) | StoredWork::Reset | StoredWork::Other(_) => None,
        }
    }

    /// Tells whether `part` does more from the factory than what stands on the key.
    pub fn has_factory_work(&self, part: PartId) -> bool {
        self.keys.defaults.contains_key(&part)
    }

    /// Returns what `part` presses, to make a shortcut of it: the key and modifiers it
    /// was given, or else the key itself, if that types something.
    pub fn press(&self, part: PartId) -> Option<(Modifiers, KeyUsage)> {
        let own = || usage_of(self.layout, part).map(typing);
        let is_default = self.stored(part) == StoredWork::Default;
        match self.work(part).or_else(|| own().filter(|_| is_default))? {
            KeyWork::Press { modifiers, key } => Some((modifiers, key)),
            _ => None,
        }
    }

    /// Returns the keys that do something known with Fn or by themselves, in the order
    /// of the drawing.
    pub fn working(&self) -> impl Iterator<Item = (&'static KeyboardPart, KeyWork)> + '_ {
        key_parts(self.layout).filter_map(|part| Some((part, self.work(part.id)?)))
    }

    /// Returns the keys that do not do what they do from the factory, in the order of
    /// the drawing, but for those in a pair.
    pub fn changed(&self) -> impl Iterator<Item = PartId> + '_ {
        let parts = key_parts(self.layout).map(|part| part.id);
        parts.filter(|&part| {
            let work = self.stored(part);
            !matches!(work, StoredWork::Default | StoredWork::Paired(_))
        })
    }

    /// Returns the keys whose stored work is `work`, in the order of the drawing.
    pub fn having(&self, work: impl Fn(StoredWork) -> bool) -> Vec<&'static KeyboardPart> {
        let parts = key_parts(self.layout);
        parts.filter(|part| work(self.stored(part.id))).collect()
    }

    /// Returns the change that lets `part` do what is `wanted`, or its default. It names
    /// what is shown now, so that nothing else is replaced. `None` if nothing would
    /// change, or if that cannot be asked: a key of a pair first has to leave it, and
    /// the reset of the keyboard can only be turned off.
    pub fn change(&self, part: PartId, wanted: Option<KeyWork>) -> Option<KeyChange> {
        let seen = self.stored(part);
        let then = self.stored_as(part, wanted);
        let is_possible = match seen {
            StoredWork::Paired(_) => false,
            StoredWork::Reset => then == StoredWork::Default,
            _ => then != seen,
        };
        is_possible.then_some(KeyChange {
            layer: self.layer,
            part,
            seen,
            wanted: wanted.filter(|_| then != StoredWork::Default),
        })
    }

    /// Returns what `part` has stored after a change to `wanted`. The keyboard tells its
    /// factory work as the default, however it was asked for.
    fn stored_as(&self, part: PartId, wanted: Option<KeyWork>) -> StoredWork {
        let from_factory = self.keys.defaults.get(&part).copied();
        let from_factory = from_factory.or_else(|| usage_of(self.layout, part).map(typing));
        match wanted {
            Some(work) if Some(work) != from_factory => StoredWork::Set(work),
            _ => StoredWork::Default,
        }
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{KeyboardFunction, MediaKey};
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;

    use super::*;

    const A: PartId = PartId(4);
    const D: PartId = PartId(7);
    const G: PartId = PartId(10);
    const S: PartId = PartId(22);
    const DELETE: PartId = PartId(76);
    const FN: PartId = PartId(0xF0);
    const MUTE: PartId = PartId(0xF2);
    const PAIRS: KeyWork = KeyWork::Keyboard(KeyboardFunction::SwitchPairs);
    const NEXT: KeyWork = KeyWork::Media(MediaKey::NextTrack);

    const fn press(modifiers: Modifiers, key: PartId) -> KeyWork {
        KeyWork::Press {
            modifiers,
            key: KeyUsage(key.0),
        }
    }

    /// Returns the keys with Fn of which S switches the pairs and `works` are stored.
    fn shown(works: &[(PartId, StoredWork)], asked: &[KeyChange]) -> ShownWorks {
        let stored = StoredKeys {
            works: works.iter().copied().collect(),
            defaults: [(S, PAIRS)].into(),
            ..StoredKeys::default()
        };
        let asked = asked.iter().copied().map(AskedChange::Key);
        ShownWorks::new(&LAYOUT, KeyLayer::WithFn, &stored, asked)
    }

    #[test]
    fn usage_is_only_that_of_keys_that_type() {
        assert_eq!(usage_of(&LAYOUT, G), Some(KeyUsage(10)));
        for part in [FN, PartId(0xF1), MUTE, PartId(0xF3), PartId(0xF4)] {
            assert_eq!(usage_of(&LAYOUT, part), None, "{part:?}");
        }
    }

    #[test]
    fn change_names_what_is_shown_with_what_still_waits() {
        let first = shown(&[], &[]).change(G, Some(NEXT)).unwrap();
        assert_eq!(
            (first.seen, first.wanted),
            (StoredWork::Default, Some(NEXT))
        );

        let waiting = shown(&[], &[first]);
        assert_eq!(waiting.work(G), Some(NEXT));
        assert_eq!(waiting.change(G, Some(NEXT)), None, "it is asked already");
        let second = waiting.change(G, Some(PAIRS)).unwrap();

        assert_eq!(second.seen, StoredWork::Set(NEXT));
        assert_eq!(second.layer, KeyLayer::WithFn);
    }

    #[test]
    fn change_to_the_factory_work_is_one_to_the_default() {
        let shown = shown(
            &[(S, StoredWork::Set(NEXT)), (G, StoredWork::Set(NEXT))],
            &[],
        );

        for (part, work) in [(S, PAIRS), (G, press(Modifiers::NONE, G))] {
            let change = shown.change(part, Some(work)).unwrap();
            assert_eq!(change.wanted, None);
            assert_eq!(shown.change(part, None), Some(change));
        }
        let other = shown.change(G, Some(press(Modifiers::CTRL, G))).unwrap();
        assert!(other.wanted.is_some());
    }

    #[test]
    fn change_never_touches_a_pair_and_only_turns_the_reset_off() {
        let shown = shown(
            &[
                (A, StoredWork::Paired(D)),
                (DELETE, StoredWork::Reset),
                (G, StoredWork::Other([6, 0, 0, 1])),
            ],
            &[],
        );

        assert_eq!(shown.change(A, None), None);
        assert_eq!(shown.change(A, Some(NEXT)), None);
        assert_eq!(shown.change(DELETE, Some(NEXT)), None);
        assert_eq!(shown.change(DELETE, None).unwrap().seen, StoredWork::Reset);
        let unknown = StoredWork::Other([6, 0, 0, 1]);
        assert_eq!(shown.change(G, None).unwrap().seen, unknown);
        assert_eq!(shown.changed().collect::<Vec<_>>(), [DELETE, G]);
    }

    #[test]
    fn press_is_what_a_key_was_given_or_the_key_itself() {
        let copy = press(Modifiers::CTRL, D);
        let shown = shown(
            &[
                (A, StoredWork::Set(copy)),
                (D, StoredWork::Other([6, 0, 0, 1])),
            ],
            &[],
        );

        assert_eq!(shown.press(A), Some((Modifiers::CTRL, KeyUsage(D.0))));
        assert_eq!(shown.press(G), Some((Modifiers::NONE, KeyUsage(G.0))));
        for part in [D, S, MUTE] {
            assert_eq!(shown.press(part), None, "{part:?}");
        }
    }
}
