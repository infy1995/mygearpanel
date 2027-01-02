//! [`Action`]: what a key does, whoever does it.

use std::fmt;

/// A key by its HID usage on the keyboard page (`4` is A), which tells the Enter of
/// the number pad from the other one.
///
/// [`fmt::Debug`] leaves the usage out, see [`Action`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyUsage(pub u8);

impl fmt::Debug for KeyUsage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyUsage")
    }
}

/// The modifiers that are held together with a key, those on the left.
///
/// [`fmt::Debug`] leaves them out, see [`Action`].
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

/// A button of a mouse, which stays down until it is let go.
///
/// Left is the one on the left, also where the user swapped the two in Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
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
}

/// What a key does as if it were a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseAction {
    /// The left button.
    Left,
    /// Two clicks of the button that opens things, the left one unless the user swapped
    /// the two.
    DoubleClick,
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
    /// One step of the wheel to the left.
    WheelLeft,
    /// One step of the wheel to the right.
    WheelRight,
}

impl MouseAction {
    /// Every one of them in the order of the page.
    pub const ALL: [Self; 10] = [
        Self::Left,
        Self::DoubleClick,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
        Self::WheelUp,
        Self::WheelDown,
        Self::WheelLeft,
        Self::WheelRight,
    ];
}

/// Something for the keyboard itself. No keyboard can do all of them, and MyGearPanel does
/// some for the keyboards that it controls.
///
/// The factory reset is not among them, so that no change can ask for it:
/// [`StoredWork::Reset`](crate::StoredWork::Reset).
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
    /// Locks the chosen shortcuts of Windows, and unlocks them again.
    ShortcutLock,
    /// Goes to the next profile, after the last one to the first.
    NextProfile,
}

impl KeyboardFunction {
    /// Every one of them.
    pub const ALL: [Self; 18] = [
        Self::Brighter,
        Self::Dimmer,
        Self::NextEffect,
        Self::NextColor,
        Self::Faster,
        Self::Slower,
        Self::LightOff,
        Self::ShowBattery,
        Self::Bluetooth1,
        Self::Bluetooth2,
        Self::Bluetooth3,
        Self::ConnectAgain,
        Self::LockWindowsKey,
        Self::LockCommandKey,
        Self::SwitchPairs,
        Self::OpenMakerPage,
        Self::ShortcutLock,
        Self::NextProfile,
    ];
}

/// The kinds of [`Action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyWorkKind {
    /// [`Action::Press`].
    Press,
    /// [`Action::Media`].
    Media,
    /// [`Action::Mouse`].
    Mouse,
    /// [`Action::Keyboard`].
    Keyboard,
    /// [`Action::Macro`].
    Macro,
    /// [`Action::Nothing`].
    Nothing,
}

/// What a key does. `M` tells which macro it plays.
///
/// What a key types must never reach a log: [`fmt::Debug`] therefore tells only the
/// [kind](Self::kind).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action<M> {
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
    /// It plays a macro.
    Macro(M),
    /// It does nothing.
    Nothing,
}

impl<M> Action<M> {
    /// Returns what kind of work it is.
    #[must_use]
    pub const fn kind(&self) -> KeyWorkKind {
        match self {
            Self::Press { .. } => KeyWorkKind::Press,
            Self::Media(_) => KeyWorkKind::Media,
            Self::Mouse(_) => KeyWorkKind::Mouse,
            Self::Keyboard(_) => KeyWorkKind::Keyboard,
            Self::Macro(_) => KeyWorkKind::Macro,
            Self::Nothing => KeyWorkKind::Nothing,
        }
    }
}

impl<M> fmt::Debug for Action<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.kind(), f)
    }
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
    fn debug_of_an_action_tells_only_its_kind() {
        let press = Action::Press {
            modifiers: Modifiers::CTRL,
            key: KeyUsage(77),
        };

        for (action, told) in [
            (press, "Press"),
            (Action::Media(MediaKey::Mute), "Media"),
            (Action::Mouse(MouseAction::Left), "Mouse"),
            (Action::Keyboard(KeyboardFunction::NextProfile), "Keyboard"),
            (Action::Macro("typed"), "Macro"),
            (Action::Nothing, "Nothing"),
        ] {
            assert_eq!(format!("{action:?}"), told);
        }
    }
}
