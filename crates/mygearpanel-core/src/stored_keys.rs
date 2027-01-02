//! [`StoredKeys`]: what single keys do, stored by a keyboard.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::{
    Action, KeyWorkKind, KeyboardFunction, MacroId, MacroPlay, MacroSpec, MouseAction, PartId,
};

/// Which presses of a key something is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyLayer {
    /// Those of the key alone.
    #[default]
    Plain,
    /// Those while Fn is held.
    WithFn,
}

/// A macro in the memory of the keyboard, and how it is played. If the keyboard has none
/// with this number, the key may play all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StoredMacro {
    /// The number of the macro.
    pub id: MacroId,
    /// How it is played.
    pub play: MacroPlay,
}

/// What the user can choose for a key that the keyboard stores.
pub type KeyWork = Action<StoredMacro>;

/// What a key does, as the keyboard stores it.
///
/// [`fmt::Debug`] tells only the kind of work, like that of [`KeyWork`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoredWork {
    /// What it does from the factory ([`StoredKeys::defaults`]). A key that has the
    /// [reset](Self::Reset) from there types itself instead.
    Default,
    /// Something else that is known.
    Set(KeyWork),
    /// It is one of a [pair](crate::KeyPairs) with this key, or half of one.
    Paired(PartId),
    /// It resets the whole keyboard to its factory settings. No change can put that on a
    /// key, so once it is replaced it does not come back by one.
    Reset,
    /// Something that is not known, as the keyboard holds it. Once it is replaced it
    /// cannot be brought back.
    Other([u8; 4]),
}

impl fmt::Debug for StoredWork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("Default"),
            Self::Set(work) => f.debug_tuple("Set").field(work).finish(),
            Self::Paired(_) => f.write_str("Paired"),
            Self::Reset => f.write_str("Reset"),
            Self::Other(_) => f.write_str("Other"),
        }
    }
}

/// What all keys of a keyboard do on one [`KeyLayer`].
///
/// It lives in the keyboard and is not a [`Setting`](crate::Setting): the app never
/// saves it or sends it on its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredKeys {
    /// What each part of the [layout](crate::Device::keyboard_layout) does.
    pub works: BTreeMap<PartId, StoredWork>,
    /// What [`StoredWork::Default`] stands for. With Fn these are the shortcuts from the
    /// factory, and without it the keys that type nothing, such as those for the volume.
    /// A part that is missing without Fn types itself. One that is missing with Fn does its
    /// factory work of the layer without Fn, whatever that layer holds now.
    pub defaults: BTreeMap<PartId, KeyWork>,
    /// The macros that the layer names besides those in [`Self::works`]: for a key that
    /// is not in the layout, or to be played in a way that is not known.
    pub other_macros: BTreeSet<MacroId>,
}

/// A change of what one key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChange {
    /// Which presses of the key are changed.
    pub layer: KeyLayer,
    /// The key.
    pub part: PartId,
    /// What the key did when the user chose. If it does something else by the time of
    /// the change, that is not replaced. The [default](StoredWork::Default) of the key may
    /// be named as [`StoredWork::Set`] with that work too.
    pub seen: StoredWork,
    /// What it is to do, or `None` for [`StoredWork::Default`].
    pub wanted: Option<KeyWork>,
}

/// What a keyboard that stores [what its keys do](StoredKeys) can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredKeysSpec {
    /// The kinds of work that can be chosen.
    pub kinds: &'static [KeyWorkKind],
    /// The functions that can be chosen, for [`KeyWorkKind::Keyboard`]. A key can have
    /// others from the factory; they come back only as its default.
    pub functions: &'static [KeyboardFunction],
    /// What a key can do as a mouse, for [`KeyWorkKind::Mouse`].
    pub mouse: &'static [MouseAction],
    /// Whether it has [`KeyLayer::WithFn`] too.
    pub has_fn_layer: bool,
    /// The keys that cannot be changed.
    pub fixed: &'static [(KeyLayer, PartId)],
    /// How much room it has for macros, for [`KeyWorkKind::Macro`]; `None` if none can be
    /// stored.
    pub macros: Option<MacroSpec>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyUsage, MediaKey, Modifiers};

    #[test]
    fn debug_of_a_change_tells_the_kinds_of_work_and_not_what_is_typed() {
        let change = KeyChange {
            layer: KeyLayer::WithFn,
            part: PartId(9),
            seen: StoredWork::Other([0x06, 0x51, 0x52, 0x53]),
            wanted: Some(KeyWork::Press {
                modifiers: Modifiers::CTRL,
                key: KeyUsage(77),
            }),
        };
        let seen = StoredWork::Set(KeyWork::Media(MediaKey::Mute));

        assert_eq!(
            format!("{change:?}"),
            "KeyChange { layer: WithFn, part: PartId(9), seen: Other, wanted: Some(Press) }"
        );
        assert_eq!(format!("{seen:?}"), "Set(Media)");
        assert_eq!(format!("{:?}", StoredWork::Paired(PartId(7))), "Paired");
        assert_eq!(format!("{:?}", KeyUsage(77)), "KeyUsage");
        assert_eq!(format!("{:?}", Modifiers::CTRL), "Modifiers");
    }
}
