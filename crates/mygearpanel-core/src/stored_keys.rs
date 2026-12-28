//! [`StoredKeys`]: what single keys do, stored by a keyboard.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::{MacroId, MacroPlay, MacroSpec, PartId};

/// Which presses of a key something is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyLayer {
    /// Those of the key alone.
    #[default]
    Plain,
    /// Those while Fn is held.
    WithFn,
}

/// A key by its HID usage on the keyboard page (`4` is A), which tells the Enter of
/// the number pad from the other one.
///
/// [`fmt::Debug`] leaves the usage out, see [`KeyWork`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyUsage(pub u8);

impl fmt::Debug for KeyUsage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyUsage")
    }
}

/// The modifiers that are held together with a key, those on the left.
///
/// [`fmt::Debug`] leaves them out, see [`KeyWork`].
///
/// # Examples
///
/// ```
/// use mygearpanel_core::Modifiers;
///
/// let both = Modifiers::CTRL.toggled(Modifiers::SHIFT);
///
/// assert!(both.has(Modifiers::CTRL));
/// assert_eq!(both.toggled(Modifiers::CTRL), Modifiers::SHIFT);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    /// No modifier.
    pub const NONE: Self = Self(0);
    /// Ctrl.
    pub const CTRL: Self = Self(0x01);
    /// Shift.
    pub const SHIFT: Self = Self(0x02);
    /// Alt.
    pub const ALT: Self = Self(0x04);
    /// The Windows key.
    pub const WIN: Self = Self(0x08);

    /// Returns the modifiers with these bits, those of a HID keyboard report, or
    /// `None` if one of them stands for a modifier on the right.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits <= 0x0F { Some(Self(bits)) } else { None }
    }

    /// Returns the bits, those of a HID keyboard report.
    #[must_use]
    pub const fn as_bits(self) -> u8 {
        self.0
    }

    /// Tells whether all of `modifiers` are among them.
    #[must_use]
    pub const fn has(self, modifiers: Self) -> bool {
        self.0 & modifiers.0 == modifiers.0
    }

    /// Returns the same modifiers with each of `modifiers` added, or removed if it was
    /// there.
    #[must_use]
    pub const fn toggled(self, modifiers: Self) -> Self {
        Self(self.0 ^ modifiers.0)
    }
}

impl fmt::Debug for Modifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Modifiers")
    }
}

/// A key for the sound, the music or the calculator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    /// Makes the computer quieter.
    VolumeDown,
    /// Makes the computer louder.
    VolumeUp,
    /// Mutes the computer.
    Mute,
    /// Goes to the previous track.
    PreviousTrack,
    /// Starts or pauses the music.
    PlayPause,
    /// Goes to the next track.
    NextTrack,
    /// Opens the calculator.
    Calculator,
}

impl MediaKey {
    /// Every one of them.
    pub const ALL: [Self; 7] = [
        Self::VolumeDown,
        Self::VolumeUp,
        Self::Mute,
        Self::PreviousTrack,
        Self::PlayPause,
        Self::NextTrack,
        Self::Calculator,
    ];
}

/// What a key does as if it were a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseAction {
    /// The left button.
    Left,
    /// The right button.
    Right,
    /// The middle button.
    Middle,
    /// The button that goes back.
    Back,
    /// The button that goes forward.
    Forward,
    /// One step of the wheel up.
    WheelUp,
    /// One step of the wheel down.
    WheelDown,
}

impl MouseAction {
    /// Every one of them.
    pub const ALL: [Self; 7] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
        Self::WheelUp,
        Self::WheelDown,
    ];
}

/// Something that the keyboard does itself.
///
/// The factory reset is not among them, so that no change can ask for it:
/// [`StoredWork::Reset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyboardFunction {
    /// Makes the light brighter.
    Brighter,
    /// Makes the light dimmer.
    Dimmer,
    /// Goes to the next effect of the light.
    NextEffect,
    /// Goes to the next color of the effect.
    NextColor,
    /// Makes the effect faster.
    Faster,
    /// Makes the effect slower.
    Slower,
    /// Switches the light off, and on again.
    LightOff,
    /// Shows the charge of the battery on the keys.
    ShowBattery,
    /// Connects to the first computer on Bluetooth.
    Bluetooth1,
    /// Connects to the second computer on Bluetooth.
    Bluetooth2,
    /// Connects to the third computer on Bluetooth.
    Bluetooth3,
    /// Connects again.
    ConnectAgain,
    /// Locks the Windows key, and unlocks it again.
    LockWindowsKey,
    /// Locks the Command key of a Mac, and unlocks it again.
    LockCommandKey,
    /// Switches all [pairs of keys](crate::KeyPairs) off, and on again.
    SwitchPairs,
    /// Opens the page of the maker where the keyboard is set up.
    OpenMakerPage,
}

/// The kinds of [`KeyWork`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyWorkKind {
    /// [`KeyWork::Press`].
    Press,
    /// [`KeyWork::Media`].
    Media,
    /// [`KeyWork::Mouse`].
    Mouse,
    /// [`KeyWork::Keyboard`].
    Keyboard,
    /// [`KeyWork::Macro`].
    Macro,
    /// [`KeyWork::Nothing`].
    Nothing,
}

/// What the user can choose for a key.
///
/// What a key types must never reach a log: [`fmt::Debug`] therefore tells only the
/// [kind](Self::kind).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyWork {
    /// It types a key, alone or as a shortcut.
    Press {
        /// The modifiers that are held with it.
        modifiers: Modifiers,
        /// The key.
        key: KeyUsage,
    },
    /// It is a media key.
    Media(MediaKey),
    /// It works like a mouse.
    Mouse(MouseAction),
    /// It is for the keyboard itself.
    Keyboard(KeyboardFunction),
    /// It plays a macro that the keyboard stores. If the keyboard has none with this
    /// number, the key may play all of them.
    Macro {
        /// The number of the macro.
        id: MacroId,
        /// How it is played.
        play: MacroPlay,
    },
    /// It does nothing.
    Nothing,
}

impl KeyWork {
    /// Returns what kind of work it is.
    #[must_use]
    pub const fn kind(self) -> KeyWorkKind {
        match self {
            Self::Press { .. } => KeyWorkKind::Press,
            Self::Media(_) => KeyWorkKind::Media,
            Self::Mouse(_) => KeyWorkKind::Mouse,
            Self::Keyboard(_) => KeyWorkKind::Keyboard,
            Self::Macro { .. } => KeyWorkKind::Macro,
            Self::Nothing => KeyWorkKind::Nothing,
        }
    }
}

impl fmt::Debug for KeyWork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.kind(), f)
    }
}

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

impl StoredKeys {
    /// Returns the number of every macro that the layer names, in no order and maybe more
    /// than once.
    pub fn macro_ids(&self) -> impl Iterator<Item = MacroId> + '_ {
        let played = self.works.values().filter_map(|work| match work {
            StoredWork::Set(KeyWork::Macro { id, .. }) => Some(*id),
            _ => None,
        });
        played.chain(self.other_macros.iter().copied())
    }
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

    #[test]
    fn modifiers_on_the_right_are_not_known() {
        let all = [
            Modifiers::CTRL,
            Modifiers::SHIFT,
            Modifiers::ALT,
            Modifiers::WIN,
        ];
        let all = all.into_iter().fold(Modifiers::NONE, Modifiers::toggled);

        assert_eq!(all.as_bits(), 0x0F);
        assert_eq!(Modifiers::from_bits(0x0F), Some(all));
        for bit in [0x10, 0x20, 0x40, 0x80] {
            assert_eq!(Modifiers::from_bits(bit), None);
            assert_eq!(Modifiers::from_bits(bit | 0x01), None);
        }
    }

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
