//! What a key of a keyboard does instead of its own work.
//!
//! Pure rules: which key of Windows a key of the drawing is, how an action
//! is written in `app.ini` and what it sends.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use mygearpanel_core::{
    KeyUsage, KeyboardLayout, KeyboardPart, PartId, PartKind, PartLabel, Shortcut,
};
use mygearpanel_i18n::Strings;

use crate::key_names::told_name;

/// How long a key is held before it repeats.
pub const REPEAT_AFTER: Duration = Duration::from_millis(500);

/// How often a held key repeats.
const REPEAT_EVERY: Duration = Duration::from_millis(33);

/// The same for the brightness of the keyboard: each change is several
/// requests to it.
const BRIGHTNESS_REPEAT_EVERY: Duration = Duration::from_millis(250);

/// Virtual-key code of Caps Lock.
pub(crate) const CAPS_LOCK: u16 = 0x14;

/// Virtual-key codes of F13 and F24. G1 sends the first, G2 the next.
const F13: u16 = 0x7C;
const F24: u16 = 0x87;

/// USB HID usage of F13; the others up to F24 follow.
const F13_USAGE: u16 = 0x68;

/// The number that some keyboards give left Ctrl in [`code_of`], and its USB HID usage,
/// which is its number on the others. The other modifiers follow in the same order.
const LEFT_CTRL_PART: u8 = 105;
const LEFT_CTRL_USAGE: u8 = 0xE0;

/// Virtual-key codes of the keys in the shortcuts that can be locked.
const TAB: u16 = 0x09;
const F4: u16 = 0x73;

/// Virtual-key codes of the keys on the number pad.
const NUMBER_PAD: std::ops::RangeInclusive<u16> = 0x60..=0x6F;

/// A key that is held together with another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    /// Ctrl.
    Ctrl,
    /// Shift.
    Shift,
    /// Alt.
    Alt,
    /// The Windows key.
    Win,
}

impl Modifier {
    /// Every modifier in the order they are pressed and shown.
    pub const ALL: [Self; 4] = [Self::Ctrl, Self::Shift, Self::Alt, Self::Win];

    /// Returns what is printed on the key, the same in every language.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::Shift => "Shift",
            Self::Alt => "Alt",
            Self::Win => "Win",
        }
    }

    const fn as_key(self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::Shift => "shift",
            Self::Alt => "alt",
            Self::Win => "win",
        }
    }

    /// Returns the virtual-key code of the one on the left.
    const fn code(self) -> u16 {
        match self {
            Self::Ctrl => 0xA2,
            Self::Shift => 0xA0,
            Self::Alt => 0xA4,
            Self::Win => 0x5B,
        }
    }

    /// Returns the modifier with the virtual-key `code`, on either side.
    const fn from_code(code: u16) -> Option<Self> {
        match code {
            0xA2 | 0xA3 => Some(Self::Ctrl),
            0xA0 | 0xA1 => Some(Self::Shift),
            0xA4 | 0xA5 => Some(Self::Alt),
            0x5B | 0x5C => Some(Self::Win),
            _ => None,
        }
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A key, alone or with modifiers: a shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    /// Bits of [`Modifier`].
    modifiers: u8,
    /// Virtual-key code.
    code: u16,
}

impl KeyPress {
    /// Creates a press of the key with the virtual-key `code` alone.
    #[must_use]
    pub const fn new(code: u16) -> Self {
        Self { modifiers: 0, code }
    }

    /// Returns the same press with `modifier` added, or removed if it was
    /// there.
    #[must_use]
    pub const fn toggled(mut self, modifier: Modifier) -> Self {
        self.modifiers ^= modifier.bit();
        self
    }

    /// Returns the same modifiers with another key.
    #[must_use]
    pub const fn with_code(mut self, code: u16) -> Self {
        self.code = code;
        self
    }

    /// Returns the virtual-key code of the key without its modifiers.
    #[must_use]
    pub const fn code(self) -> u16 {
        self.code
    }

    /// Tells whether `modifier` is held.
    #[must_use]
    pub const fn has(self, modifier: Modifier) -> bool {
        self.modifiers & modifier.bit() != 0
    }

    /// Returns the virtual-key codes in the order they go down.
    #[must_use]
    pub fn codes(self) -> Vec<u16> {
        let held = Modifier::ALL.into_iter().filter(|&key| self.has(key));
        let mut codes: Vec<u16> = held
            .map(Modifier::code)
            .filter(|&code| code != self.code)
            .collect();
        codes.push(self.code);
        codes
    }

    /// Tells whether the press makes one of the `locked` shortcuts, together
    /// with the keys that other buttons hold (`held`, virtual-key codes).
    /// More modifiers make another shortcut.
    #[must_use]
    pub fn is_locked(self, held: &[u16], locked: &[Shortcut]) -> bool {
        let of_others = held.iter().filter_map(|&code| Modifier::from_code(code));
        let modifiers = of_others.fold(self.modifiers, |bits, key| bits | key.bit());
        locked.iter().any(|shortcut| match shortcut {
            Shortcut::WindowsKey => {
                self.has(Modifier::Win) || Modifier::from_code(self.code) == Some(Modifier::Win)
            }
            Shortcut::AltTab => self.code == TAB && modifiers == Modifier::Alt.bit(),
            Shortcut::AltF4 => self.code == F4 && modifiers == Modifier::Alt.bit(),
            Shortcut::ShiftTab => self.code == TAB && modifiers == Modifier::Shift.bit(),
        })
    }

    /// Returns the name to show, e.g. `Ctrl + Shift + C`, with the keys as
    /// they are printed on `layout`.
    #[must_use]
    pub fn name(self, layout: &KeyboardLayout) -> String {
        let held = Modifier::ALL.into_iter().filter(|&key| self.has(key));
        let mut names: Vec<String> = held.map(|key| key.name().to_owned()).collect();
        names.push(code_name(self.code, layout));
        names.join(" + ")
    }

    /// Returns [`name`](Self::name) as a screen reader is told: the key as it is called on
    /// the drawing, where a punctuation mark is a word.
    #[must_use]
    pub(crate) fn told_name(self, layout: &KeyboardLayout, strings: &Strings) -> String {
        let name = self.name(layout);
        let part = layout
            .parts()
            .find(|part| code_of(part.id) == Some(self.code));
        match (part, name.strip_suffix(&code_name(self.code, layout))) {
            (Some(part), Some(held)) => format!("{held}{}", told_name(layout, part, strings)),
            _ => name,
        }
    }
}

/// Something a key does that is not a key of its own on every keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyFunction {
    /// Switches the lock of the Windows shortcuts.
    ShortcutLock,
    /// Makes Windows louder.
    VolumeUp,
    /// Makes Windows quieter.
    VolumeDown,
    /// Mutes Windows.
    Mute,
    /// Starts or pauses the music.
    PlayPause,
    /// Goes to the previous track.
    PreviousTrack,
    /// Goes to the next track.
    NextTrack,
    /// Makes the lights of the keyboard brighter.
    BrighterKeys,
    /// Makes the lights of the keyboard dimmer.
    DimmerKeys,
    /// Goes to the next profile, after the last one to the first.
    NextProfile,
}

impl KeyFunction {
    /// Every function.
    pub const ALL: [Self; 10] = [
        Self::VolumeUp,
        Self::VolumeDown,
        Self::BrighterKeys,
        Self::DimmerKeys,
        Self::Mute,
        Self::PlayPause,
        Self::PreviousTrack,
        Self::NextTrack,
        Self::ShortcutLock,
        Self::NextProfile,
    ];

    /// The functions for the sound and the music.
    pub const MEDIA: [Self; 6] = [
        Self::VolumeDown,
        Self::VolumeUp,
        Self::Mute,
        Self::PreviousTrack,
        Self::PlayPause,
        Self::NextTrack,
    ];

    /// The functions for the keyboard itself.
    pub const KEYBOARD: [Self; 4] = [
        Self::DimmerKeys,
        Self::BrighterKeys,
        Self::ShortcutLock,
        Self::NextProfile,
    ];

    const fn as_key(self) -> &'static str {
        match self {
            Self::ShortcutLock => "shortcut_lock",
            Self::VolumeUp => "volume_up",
            Self::VolumeDown => "volume_down",
            Self::Mute => "mute",
            Self::PlayPause => "play_pause",
            Self::PreviousTrack => "previous_track",
            Self::NextTrack => "next_track",
            Self::BrighterKeys => "brighter_keys",
            Self::DimmerKeys => "dimmer_keys",
            Self::NextProfile => "next_profile",
        }
    }

    /// Returns the virtual-key code that does it in Windows; `None` for what
    /// is a matter of the keyboard or of MyGearPanel.
    #[must_use]
    pub const fn code(self) -> Option<u16> {
        match self {
            Self::VolumeUp => Some(0xAF),
            Self::VolumeDown => Some(0xAE),
            Self::Mute => Some(0xAD),
            Self::PlayPause => Some(0xB3),
            Self::PreviousTrack => Some(0xB1),
            Self::NextTrack => Some(0xB0),
            Self::ShortcutLock | Self::BrighterKeys | Self::DimmerKeys | Self::NextProfile => None,
        }
    }
}

/// What a key does instead of its own work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Nothing.
    Nothing,
    /// Another key or a shortcut, held as long as the key.
    Press(KeyPress),
    /// A function.
    Function(KeyFunction),
    /// The macro recorded for the key (`ControlConfig::macros`).
    Macro,
}

impl KeyAction {
    /// Returns how often it repeats while the key is held, as a real key
    /// does; `None` if it does not.
    #[must_use]
    pub const fn repeats_every(self) -> Option<Duration> {
        match self {
            Self::Press(_) | Self::Function(KeyFunction::VolumeUp | KeyFunction::VolumeDown) => {
                Some(REPEAT_EVERY)
            }
            Self::Function(KeyFunction::BrighterKeys | KeyFunction::DimmerKeys) => {
                Some(BRIGHTNESS_REPEAT_EVERY)
            }
            Self::Nothing | Self::Function(_) | Self::Macro => None,
        }
    }

    /// Tells whether it sends keys to Windows, which takes none on a locked desktop.
    #[must_use]
    pub const fn needs_windows(self) -> bool {
        match self {
            Self::Press(_) | Self::Macro => true,
            Self::Function(function) => function.code().is_some(),
            Self::Nothing => false,
        }
    }
}

/// As in `app.ini`: `nothing`, `mute`, `macro`, `key:ctrl+shift+43`; the last part is
/// a virtual-key code in hexadecimal.
impl fmt::Display for KeyAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("nothing"),
            Self::Macro => f.write_str("macro"),
            Self::Function(function) => f.write_str(function.as_key()),
            Self::Press(press) => {
                f.write_str("key:")?;
                for modifier in Modifier::ALL {
                    if press.has(modifier) {
                        write!(f, "{}+", modifier.as_key())?;
                    }
                }
                write!(f, "{:02x}", press.code)
            }
        }
    }
}

impl FromStr for KeyAction {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "nothing" {
            return Ok(Self::Nothing);
        }
        if text == "macro" {
            return Ok(Self::Macro);
        }
        let Some(keys) = text.strip_prefix("key:") else {
            return KeyFunction::ALL
                .into_iter()
                .find(|function| function.as_key() == text)
                .map(Self::Function)
                .ok_or(());
        };
        let (modifiers, code) = keys.rsplit_once('+').unwrap_or(("", keys));
        let code = u16::from_str_radix(code, 16).map_err(|_| ())?;
        if !is_key(code) {
            return Err(());
        }
        let mut press = KeyPress::new(code);
        for name in modifiers.split('+').filter(|name| !name.is_empty()) {
            let modifier = Modifier::ALL.into_iter().find(|key| key.as_key() == name);
            let modifier = modifier.ok_or(())?;
            if !press.has(modifier) {
                press = press.toggled(modifier);
            }
        }
        Ok(Self::Press(press))
    }
}

/// Returns the parts of `layout` on the drawing of the keys: all but those
/// that are only lights.
pub fn key_parts(layout: &KeyboardLayout) -> impl Iterator<Item = &'static KeyboardPart> + use<> {
    layout
        .parts()
        .filter(|part| matches!(part.kind, PartKind::Key | PartKind::Fixed))
}

/// Returns what `part` of `layout` does until the user changes it; `None`
/// for a key that types and a button that does nothing.
#[must_use]
pub fn default_action(layout: &KeyboardLayout, part: PartId) -> Option<KeyAction> {
    if layout.lock_button == Some(part) {
        return Some(KeyAction::Function(KeyFunction::ShortcutLock));
    }
    if layout.profile_button == Some(part) {
        return Some(KeyAction::Function(KeyFunction::NextProfile));
    }
    let position = layout.macro_keys.iter().position(|&key| key == part)?;
    let code = F13.checked_add(u16::try_from(position).ok()?)?;
    (code <= F24).then_some(KeyAction::Press(KeyPress::new(code)))
}

/// Returns the virtual-key code of the key `part` of a drawing; `None` for
/// what is no key of Windows. Parts have the numbers of the USB HID usage
/// table, but some keyboards have the modifiers from 105 on.
#[must_use]
pub fn code_of(part: PartId) -> Option<u16> {
    let id = u16::from(part.0);
    let code = match id {
        // A to Z, 1 to 9.
        4..=29 => 0x41 + id - 4,
        30..=38 => 0x31 + id - 30,
        39 => 0x30,
        // Enter, Esc, Backspace, Tab, Space.
        40 | 88 => 0x0D,
        41 => 0x1B,
        42 => 0x08,
        43 => 0x09,
        44 => 0x20,
        // - = [ ] \ ; ' ` , . /
        45 => 0xBD,
        46 => 0xBB,
        47 => 0xDB,
        48 => 0xDD,
        49 => 0xDC,
        51 => 0xBA,
        52 => 0xDE,
        53 => 0xC0,
        54 => 0xBC,
        55 => 0xBE,
        56 => 0xBF,
        // Caps Lock, F1 to F12.
        57 => CAPS_LOCK,
        58..=69 => 0x70 + id - 58,
        // Print Screen, Scroll Lock, Pause.
        70 => 0x2C,
        71 => 0x91,
        72 => 0x13,
        // Insert, Home, Page Up, Delete, End, Page Down.
        73 => 0x2D,
        74 => 0x24,
        75 => 0x21,
        76 => 0x2E,
        77 => 0x23,
        78 => 0x22,
        // Right, left, down, up.
        79 => 0x27,
        80 => 0x25,
        81 => 0x28,
        82 => 0x26,
        // The number pad: Num Lock / * - + and its digits.
        83 => 0x90,
        84 => 0x6F,
        85 => 0x6A,
        86 => 0x6D,
        87 => 0x6B,
        89..=97 => 0x61 + id - 89,
        98 => 0x60,
        99 => 0x6E,
        // The menu key.
        101 => 0x5D,
        // Ctrl, Shift, Alt, Win on the left, then on the right.
        105 | 0xE0 => 0xA2,
        106 | 0xE1 => 0xA0,
        107 | 0xE2 => 0xA4,
        108 | 0xE3 => 0x5B,
        109 | 0xE4 => 0xA3,
        110 | 0xE5 => 0xA1,
        111 | 0xE6 => 0xA5,
        0xE7 => 0x5C,
        _ => return None,
    };
    Some(code)
}

/// Returns the key of a USB keyboard that Windows takes for the one with the virtual-key
/// `code`; `None` if there is none for it. For Enter it is not that of the number pad.
pub(crate) fn usage_of_code(code: u16) -> Option<KeyUsage> {
    if (F13..=F24).contains(&code) {
        return u8::try_from(F13_USAGE + code - F13).ok().map(KeyUsage);
    }
    let part = (0..=u8::MAX).find(|&part| code_of(PartId(part)) == Some(code))?;
    let is_own_number = (LEFT_CTRL_PART..LEFT_CTRL_USAGE).contains(&part);
    Some(KeyUsage(if is_own_number {
        part - LEFT_CTRL_PART + LEFT_CTRL_USAGE
    } else {
        part
    }))
}

/// Tells whether `code` is a key that can be chosen.
pub(crate) fn is_key(code: u16) -> bool {
    (F13..=F24).contains(&code) || (0..=u8::MAX).any(|part| code_of(PartId(part)) == Some(code))
}

/// Returns the name of the key with the virtual-key `code`.
fn code_name(code: u16, layout: &KeyboardLayout) -> String {
    if (F13..=F24).contains(&code) {
        return format!("F{}", code - F13 + 13);
    }
    let label = layout
        .parts()
        .find(|part| code_of(part.id) == Some(code))
        .map_or("?", |part| match part.label {
            PartLabel::Printed("≡") => "Menu",
            PartLabel::Printed(label) => label,
            PartLabel::Named(_) => "?",
        });
    if NUMBER_PAD.contains(&code) {
        format!("Num {label}")
    } else {
        label.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT as LAYOUT};

    use super::*;

    #[test]
    fn key_functions_all_have_a_place_on_the_page() {
        for function in KeyFunction::ALL {
            let places = KeyFunction::MEDIA.iter().chain(&KeyFunction::KEYBOARD);
            assert_eq!(places.filter(|&&at| at == function).count(), 1);
        }
    }

    #[test]
    fn key_action_names_round_trip() {
        let shortcut = KeyPress::new(0x43)
            .toggled(Modifier::Win)
            .toggled(Modifier::Ctrl);
        assert_eq!(KeyAction::Press(shortcut).to_string(), "key:ctrl+win+43");
        let mut actions = vec![
            KeyAction::Nothing,
            KeyAction::Macro,
            KeyAction::Press(shortcut),
        ];
        actions.extend(KeyFunction::ALL.map(KeyAction::Function));
        for action in actions {
            assert_eq!(action.to_string().parse(), Ok(action));
        }
        for wrong in ["", "warp", "key:", "key:01", "key:hyper+43", "key:zz"] {
            assert_eq!(wrong.parse::<KeyAction>(), Err(()), "{wrong}");
        }
    }

    #[test]
    fn key_press_holds_the_modifiers_around_the_key() {
        let shortcut = KeyPress::new(0x43)
            .toggled(Modifier::Shift)
            .toggled(Modifier::Ctrl);

        assert_eq!(shortcut.codes(), [0xA2, 0xA0, 0x43]);
        assert_eq!(shortcut.name(&LAYOUT), "Ctrl + Shift + C");
        // Ctrl with Ctrl is Ctrl.
        let ctrl = KeyPress::new(0xA2).toggled(Modifier::Ctrl);
        assert_eq!(ctrl.codes(), [0xA2]);
    }

    #[test]
    fn key_press_is_locked_only_as_exactly_that_shortcut() {
        let locked = |text: &str, held: &[u16], shortcuts: &[Shortcut]| match text.parse() {
            Ok(KeyAction::Press(press)) => press.is_locked(held, shortcuts),
            other => panic!("{text}: {other:?}"),
        };

        for (text, shortcut) in [
            ("key:5b", Shortcut::WindowsKey),
            ("key:win+44", Shortcut::WindowsKey),
            ("key:ctrl+win+44", Shortcut::WindowsKey),
            ("key:alt+09", Shortcut::AltTab),
            ("key:alt+73", Shortcut::AltF4),
            ("key:shift+09", Shortcut::ShiftTab),
        ] {
            assert!(locked(text, &[], &[shortcut]), "{text}");
            let others: Vec<_> = Shortcut::ALL
                .into_iter()
                .filter(|&other| other != shortcut)
                .collect();
            assert!(!locked(text, &[], &others), "{text}");
        }
        for text in [
            "key:09",
            "key:73",
            "key:ctrl+alt+09",
            "key:alt+44",
            "key:a4",
        ] {
            assert!(!locked(text, &[], &Shortcut::ALL), "{text}");
        }
        // Another button holds the left or right modifier.
        for alt in [0xA4, 0xA5] {
            assert!(locked("key:09", &[alt], &[Shortcut::AltTab]));
        }
        for shift in [0xA0, 0xA1] {
            assert!(locked("key:09", &[shift], &[Shortcut::ShiftTab]));
            assert!(!locked("key:alt+09", &[shift], &Shortcut::ALL));
        }
    }

    #[test]
    fn key_names_tell_the_number_pad_from_the_digits() {
        let name = |code| KeyPress::new(code).name(&LAYOUT);

        assert_eq!(name(0x31), "1");
        assert_eq!(name(0x61), "Num 1");
        assert_eq!(name(0x5D), "Menu");
        assert_eq!(name(F24), "F24");
    }

    #[test]
    fn every_typing_key_of_every_keyboard_is_a_key_of_windows() {
        for layout in [&LAYOUT, &ALU104_LAYOUT, &APEX_PRO_LAYOUT] {
            let mut codes = BTreeSet::new();
            for part in key_parts(layout) {
                let types = part.kind == PartKind::Key
                    && matches!(part.label, PartLabel::Printed(_))
                    && !layout.is_silent(part.id);
                assert_eq!(code_of(part.id).is_some(), types, "{part:?}");
                if let Some(code) = code_of(part.id) {
                    // Only the two Enter keys are one key for Windows.
                    assert!(codes.insert(code) || code == 0x0D, "{part:?}");
                }
            }
        }
    }

    #[test]
    fn every_key_that_can_be_chosen_has_a_usage_of_its_own() {
        let codes = (0..=u16::MAX).filter(|&code| is_key(code));
        let usages: Vec<u8> = codes
            .map(|code| usage_of_code(code).expect("it has a usage").0)
            .collect();

        let different: BTreeSet<u8> = usages.iter().copied().collect();
        assert_eq!(different.len(), usages.len());
        // On the number pad only Enter is no key of its own.
        assert!(!different.contains(&0x58));
    }

    #[test]
    fn usage_of_a_code_is_that_of_the_usb_tables() {
        for (code, usage) in [
            (0x41, 0x04),
            (0x30, 0x27),
            (0x0D, 0x28),
            (0x7B, 0x45),
            (0x7C, 0x68),
            (0x87, 0x73),
            (0x26, 0x52),
            (0x60, 0x62),
            (0x5D, 0x65),
            (0xA2, 0xE0),
            (0xA0, 0xE1),
            (0xA4, 0xE2),
            (0x5B, 0xE3),
            (0xA3, 0xE4),
            (0xA1, 0xE5),
            (0xA5, 0xE6),
            (0x5C, 0xE7),
        ] {
            assert_eq!(usage_of_code(code), Some(KeyUsage(usage)), "{code:02x}");
        }
        // The left mouse button, louder, and no key at all.
        for code in [0x01, 0xAF, 0xFF, 0x0141] {
            assert_eq!(usage_of_code(code), None, "{code:02x}");
        }
    }

    #[test]
    fn default_actions_are_f13_and_up_the_shortcut_lock_and_the_next_profile() {
        let press = |code| Some(KeyAction::Press(KeyPress::new(code)));

        assert_eq!(default_action(&LAYOUT, PartId(131)), press(0x7C));
        assert_eq!(default_action(&LAYOUT, PartId(136)), press(0x81));
        assert_eq!(
            default_action(&LAYOUT, PartId(114)),
            Some(KeyAction::Function(KeyFunction::ShortcutLock))
        );
        assert_eq!(
            default_action(&LAYOUT, PartId(128)),
            Some(KeyAction::Function(KeyFunction::NextProfile))
        );
        assert_eq!(default_action(&LAYOUT, PartId(4)), None);
        assert_eq!(default_action(&LAYOUT, PartId(137)), None);
    }
}
