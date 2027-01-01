//! What a key of a keyboard does instead of its own work.
//!
//! Pure rules: which key of Windows a key of the drawing is, how an action
//! is written in `app.ini` and what it sends.

use std::time::Duration;

use mygearpanel_core::{
    Action, KeyUsage, KeyWorkKind, KeyboardFunction, KeyboardLayout, KeyboardPart, MediaKey,
    Modifiers, PartId, PartKind, PartLabel, Shortcut,
};
use mygearpanel_i18n::Strings;

use crate::key_names::told_name;
use crate::keyboard_macros::{MEDIA_KEYS, name_in, named_in};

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

/// Virtual-key codes of the left and the right Windows key.
pub(crate) const WINDOWS_KEYS: [u16; 2] = [0x5B, 0x5C];

/// Virtual-key codes of the keys on the number pad.
const NUMBER_PAD: std::ops::RangeInclusive<u16> = 0x60..=0x6F;

/// The kinds of work that MyGearPanel can do for a key.
pub const KINDS: [KeyWorkKind; 5] = [
    KeyWorkKind::Press,
    KeyWorkKind::Macro,
    KeyWorkKind::Media,
    KeyWorkKind::Keyboard,
    KeyWorkKind::Nothing,
];

/// The functions that MyGearPanel can do for a key, the lock only where the keyboard has it
/// (`ControlCapabilities::shortcut_lock`).
pub const FUNCTIONS: [KeyboardFunction; 4] = [
    KeyboardFunction::Dimmer,
    KeyboardFunction::Brighter,
    KeyboardFunction::ShortcutLock,
    KeyboardFunction::NextProfile,
];

/// What they are called in `app.ini`.
const FUNCTION_WORDS: [(KeyboardFunction, &str); 4] = [
    (KeyboardFunction::Dimmer, "dimmer_keys"),
    (KeyboardFunction::Brighter, "brighter_keys"),
    (KeyboardFunction::ShortcutLock, "shortcut_lock"),
    (KeyboardFunction::NextProfile, "next_profile"),
];

/// Every modifier in the order they are pressed and shown.
pub(crate) const MODIFIERS: [ModifierKey; 4] = [
    ModifierKey {
        modifier: Modifiers::CTRL,
        name: "Ctrl",
        word: "ctrl",
        codes: [0xA2, 0xA3],
    },
    ModifierKey {
        modifier: Modifiers::SHIFT,
        name: "Shift",
        word: "shift",
        codes: [0xA0, 0xA1],
    },
    ModifierKey {
        modifier: Modifiers::ALT,
        name: "Alt",
        word: "alt",
        codes: [0xA4, 0xA5],
    },
    ModifierKey {
        modifier: Modifiers::WIN,
        name: "Win",
        word: "win",
        codes: WINDOWS_KEYS,
    },
];

/// A key that is held together with another one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModifierKey {
    /// What stands for it in an action.
    pub modifier: Modifiers,
    /// What is printed on the key, the same in every language.
    pub name: &'static str,
    /// What it is called in `app.ini`.
    word: &'static str,
    /// The virtual-key codes of the one on the left and of the one on the right.
    codes: [u16; 2],
}

impl ModifierKey {
    /// Returns those of `modifiers` in the order they are pressed and shown.
    pub fn among(modifiers: Modifiers) -> impl Iterator<Item = Self> {
        let all = MODIFIERS.into_iter();
        all.filter(move |key| modifiers.has(key.modifier))
    }
}

/// What MyGearPanel does for a key instead of its own work. Its macro is the one recorded
/// for the key (`ControlConfig::macros`).
pub type KeyAction = Action<()>;

/// Returns how often `action` repeats while the key is held, as a real key does; `None` if
/// it does not.
#[must_use]
pub const fn repeats_every(action: KeyAction) -> Option<Duration> {
    match action {
        KeyAction::Press { .. } | KeyAction::Media(MediaKey::VolumeUp | MediaKey::VolumeDown) => {
            Some(REPEAT_EVERY)
        }
        KeyAction::Keyboard(KeyboardFunction::Brighter | KeyboardFunction::Dimmer) => {
            Some(BRIGHTNESS_REPEAT_EVERY)
        }
        _ => None,
    }
}

/// Tells whether `action` sends something to Windows, which takes nothing on a locked
/// desktop.
#[must_use]
pub const fn needs_windows(action: KeyAction) -> bool {
    !matches!(action, KeyAction::Keyboard(_) | KeyAction::Nothing)
}

/// Returns `action` as in `app.ini`: `nothing`, `mute`, `macro`, `key:ctrl+shift+43`; the
/// last part is a virtual-key code in hexadecimal. What MyGearPanel cannot do gets a text
/// that [`parse_action`] does not know.
#[must_use]
pub fn action_text(action: KeyAction) -> String {
    match action {
        KeyAction::Nothing => "nothing".to_owned(),
        KeyAction::Macro(()) => "macro".to_owned(),
        KeyAction::Media(key) => name_in(&MEDIA_KEYS, &key).to_owned(),
        KeyAction::Keyboard(function) => name_in(&FUNCTION_WORDS, &function).to_owned(),
        KeyAction::Mouse(_) => "unknown".to_owned(),
        KeyAction::Press { modifiers, key } => {
            let held = ModifierKey::among(modifiers).flat_map(|held| [held.word, "+"]);
            let code = code_of_usage(key).unwrap_or_default();
            format!("key:{}{code:02x}", held.collect::<String>())
        }
    }
}

/// Returns the action with this [`action_text`]; `None` if MyGearPanel cannot do it.
#[must_use]
pub fn parse_action(text: &str) -> Option<KeyAction> {
    let Some(keys) = text.strip_prefix("key:") else {
        return match text {
            "nothing" => Some(KeyAction::Nothing),
            "macro" => Some(KeyAction::Macro(())),
            _ => named_in(&MEDIA_KEYS, text)
                .map(KeyAction::Media)
                .or_else(|| named_in(&FUNCTION_WORDS, text).map(KeyAction::Keyboard)),
        };
    };
    let (words, code) = keys.rsplit_once('+').unwrap_or(("", keys));
    let key = usage_of_code(u16::from_str_radix(code, 16).ok()?)?;
    let mut modifiers = Modifiers::NONE;
    for word in words.split('+').filter(|word| !word.is_empty()) {
        let held = MODIFIERS.into_iter().find(|held| held.word == word)?;
        if !modifiers.has(held.modifier) {
            modifiers = modifiers.toggled(held.modifier);
        }
    }
    Some(KeyAction::Press { modifiers, key })
}

/// Returns the virtual-key codes of `key` with `modifiers` in the order they go down; none
/// if Windows does not know the key.
#[must_use]
pub fn codes(modifiers: Modifiers, key: KeyUsage) -> Vec<u16> {
    let Some(code) = code_of_usage(key) else {
        return Vec::new();
    };
    let held = ModifierKey::among(modifiers).map(|held| held.codes[0]);
    held.filter(|&held| held != code).chain([code]).collect()
}

/// Tells whether the keys with these virtual-key `codes`, the last one with the others held,
/// make one of the `locked` shortcuts, together with the keys that other buttons hold
/// (`held`). More modifiers make another shortcut.
#[must_use]
pub fn is_locked(codes: &[u16], held: &[u16], locked: &[Shortcut]) -> bool {
    let is_held = |key: &ModifierKey, by: &[u16]| key.codes.iter().any(|code| by.contains(code));
    let all = MODIFIERS.iter();
    let all = all.filter(|key| is_held(key, codes) || is_held(key, held));
    let modifiers = all.fold(Modifiers::NONE, |all, key| all.toggled(key.modifier));
    let has_windows_key = WINDOWS_KEYS.iter().any(|code| codes.contains(code));
    let is = |key, modifier| codes.last() == Some(&key) && modifiers == modifier;
    locked.iter().any(|shortcut| match shortcut {
        Shortcut::WindowsKey => has_windows_key,
        Shortcut::AltTab => is(TAB, Modifiers::ALT),
        Shortcut::AltF4 => is(F4, Modifiers::ALT),
        Shortcut::ShiftTab => is(TAB, Modifiers::SHIFT),
    })
}

/// Returns what `key` with `modifiers` is called, e.g. `Ctrl + Shift + C`, with the keys as
/// they are printed on `layout`.
pub(crate) fn press_name(modifiers: Modifiers, key: KeyUsage, layout: &KeyboardLayout) -> String {
    let held = ModifierKey::among(modifiers).map(|held| held.name.to_owned());
    let key = code_name(code_of_usage(key).unwrap_or_default(), layout);
    held.chain([key]).collect::<Vec<_>>().join(" + ")
}

/// Returns [`press_name`] as a screen reader is told: the key as it is called on the
/// drawing, where a punctuation mark is a word.
pub(crate) fn told_press_name(
    modifiers: Modifiers,
    key: KeyUsage,
    layout: &KeyboardLayout,
    strings: &Strings,
) -> String {
    let name = press_name(modifiers, key, layout);
    let code = code_of_usage(key).unwrap_or_default();
    let part = layout.parts().find(|part| code_of(part.id) == Some(code));
    match (part, name.strip_suffix(&code_name(code, layout))) {
        (Some(part), Some(held)) => format!("{held}{}", told_name(layout, part, strings)),
        _ => name,
    }
}

/// Returns the virtual-key code of a media key.
pub(crate) const fn media_code(key: MediaKey) -> u16 {
    match key {
        MediaKey::VolumeDown => 0xAE,
        MediaKey::VolumeUp => 0xAF,
        MediaKey::Mute => 0xAD,
        MediaKey::PreviousTrack => 0xB1,
        MediaKey::PlayPause => 0xB3,
        MediaKey::NextTrack => 0xB0,
        // The key that starts an application of the user's choice, the calculator at first.
        MediaKey::Calculator => 0xB7,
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
        return Some(KeyAction::Keyboard(KeyboardFunction::ShortcutLock));
    }
    if layout.profile_button == Some(part) {
        return Some(KeyAction::Keyboard(KeyboardFunction::NextProfile));
    }
    let position = layout.macro_keys.iter().position(|&key| key == part)?;
    let code = F13.checked_add(u16::try_from(position).ok()?)?;
    (F13..=F24).contains(&code).then_some(KeyAction::Press {
        modifiers: Modifiers::NONE,
        key: usage_of_code(code)?,
    })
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

/// Returns the virtual-key code of the key `usage` of a USB keyboard; `None` for what is no
/// key of Windows.
pub(crate) fn code_of_usage(usage: KeyUsage) -> Option<u16> {
    // First, because some of these numbers are modifiers in `code_of`.
    let f_key = u16::from(usage.0)
        .checked_sub(F13_USAGE)
        .map(|nth| F13 + nth);
    f_key
        .filter(|code| (F13..=F24).contains(code))
        .or_else(|| code_of(PartId(usage.0)))
}

/// Tells whether `code` is a key that can be chosen.
pub(crate) fn is_key(code: u16) -> bool {
    (F13..=F24).contains(&code) || (0..=u8::MAX).any(|part| code_of(PartId(part)) == Some(code))
}

/// Returns the name of the key with the virtual-key `code`.
pub(crate) fn code_name(code: u16, layout: &KeyboardLayout) -> String {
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
    use std::ops::RangeInclusive;

    use mygearpanel_core::MouseAction;
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT as LAYOUT};

    use super::*;

    /// The virtual-key codes of every key that version 0.1.0 reads and writes.
    const SAVED_KEYS: [RangeInclusive<u16>; 14] = [
        0x08..=0x09,
        0x0D..=0x0D,
        0x13..=0x14,
        0x1B..=0x1B,
        0x20..=0x28,
        0x2C..=0x2E,
        0x30..=0x39,
        0x41..=0x5D,
        0x60..=0x6B,
        0x6D..=0x87,
        0x90..=0x91,
        0xA0..=0xA5,
        0xBA..=0xC0,
        0xDB..=0xDE,
    ];

    /// Returns the codes that an action with this `text` holds down.
    fn codes_of(text: &str) -> Vec<u16> {
        match parse_action(text) {
            Some(KeyAction::Press { modifiers, key }) => codes(modifiers, key),
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn saved_actions_of_older_versions_read_and_write_the_same_text() {
        for word in [
            "nothing",
            "macro",
            "volume_up",
            "volume_down",
            "brighter_keys",
            "dimmer_keys",
            "mute",
            "play_pause",
            "previous_track",
            "next_track",
            "shortcut_lock",
            "next_profile",
        ] {
            assert_eq!(parse_action(word).map(action_text).as_deref(), Some(word));
        }
        let keys = SAVED_KEYS.into_iter().flatten();
        assert!(keys.clone().eq((0..=u16::MAX).filter(|&code| is_key(code))));
        let modifiers = [
            ("ctrl+", 0xA2),
            ("shift+", 0xA0),
            ("alt+", 0xA4),
            ("win+", 0x5B),
        ];
        for (key, held) in keys.flat_map(|key| (0..16).map(move |held| (key, held))) {
            let held = modifiers
                .iter()
                .enumerate()
                .filter(|(bit, _)| held & (1 << bit) != 0);
            let (names, mut codes): (String, Vec<u16>) = held.map(|(_, &it)| it).unzip();
            let text = format!("key:{names}{key:02x}");
            // Ctrl with Ctrl is Ctrl.
            codes.retain(|&code| code != key);
            codes.push(key);

            assert_eq!(parse_action(&text).map(action_text), Some(text.clone()));
            assert_eq!(codes_of(&text), codes, "{text}");
        }
        for wrong in [
            "",
            "warp",
            "key:",
            "key:01",
            "key:hyper+43",
            "key:zz",
            "key:ad",
            "key:0143",
            "brighter",
            "next_effect",
            "left",
        ] {
            assert!(parse_action(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn everything_that_can_be_done_is_read_back_from_its_text() {
        let key = KeyUsage(0x06);
        let modifiers = Modifiers::WIN.toggled(Modifiers::CTRL);
        let shortcut = KeyAction::Press { modifiers, key };
        assert_eq!(action_text(shortcut), "key:ctrl+win+43");
        let mut actions = vec![KeyAction::Nothing, KeyAction::Macro(()), shortcut];
        actions.extend(MediaKey::ALL.map(KeyAction::Media));
        actions.extend(FUNCTIONS.map(KeyAction::Keyboard));
        for action in &actions {
            let text = action_text(*action);
            assert!(parse_action(&text) == Some(*action), "{text}");
            assert!(KINDS.contains(&action.kind()), "{text}");
        }
        let functions = KeyboardFunction::ALL.map(KeyAction::Keyboard);
        let others = functions.into_iter().filter(|it| !actions.contains(it));
        let others = others.chain(MouseAction::ALL.map(KeyAction::Mouse));
        for other in others {
            assert_eq!(parse_action(&action_text(other)), None, "{other:?}");
        }
    }

    #[test]
    fn calculator_is_read_and_sent() {
        let calculator = KeyAction::Media(MediaKey::Calculator);

        assert_eq!(parse_action("calculator"), Some(calculator));
        assert_eq!(media_code(MediaKey::Calculator), 0xB7);
        assert!(needs_windows(calculator));
        assert_eq!(repeats_every(calculator), None);
    }

    #[test]
    fn every_code_comes_back_from_its_usage() {
        for code in SAVED_KEYS.into_iter().flatten() {
            let usage = usage_of_code(code).unwrap();

            assert_eq!(code_of_usage(usage), Some(code), "{code:02x}");
        }
        assert_eq!(code_of_usage(KeyUsage(0x00)), None);
        assert_eq!(codes(Modifiers::CTRL, KeyUsage(0x00)), [0; 0]);
    }

    #[test]
    fn key_press_holds_the_modifiers_around_the_key() {
        let modifiers = Modifiers::SHIFT.toggled(Modifiers::CTRL);
        let key = KeyUsage(0x06);

        assert_eq!(codes(modifiers, key), [0xA2, 0xA0, 0x43]);
        assert_eq!(press_name(modifiers, key, &LAYOUT), "Ctrl + Shift + C");
        // Ctrl with Ctrl is Ctrl.
        assert_eq!(codes(Modifiers::CTRL, KeyUsage(0xE0)), [0xA2]);
    }

    #[test]
    fn locked_shortcuts_are_found_in_the_codes() {
        let locked = |text: &str, held: &[u16], shortcuts: &[Shortcut]| {
            is_locked(&codes_of(text), held, shortcuts)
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
        let name = |code| code_name(code, &LAYOUT);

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
        let press = |usage| {
            Some(KeyAction::Press {
                modifiers: Modifiers::NONE,
                key: KeyUsage(usage),
            })
        };

        assert_eq!(default_action(&LAYOUT, PartId(131)), press(0x68));
        assert_eq!(default_action(&LAYOUT, PartId(136)), press(0x6D));
        assert_eq!(
            default_action(&LAYOUT, PartId(114)),
            Some(KeyAction::Keyboard(KeyboardFunction::ShortcutLock))
        );
        assert_eq!(
            default_action(&LAYOUT, PartId(128)),
            Some(KeyAction::Keyboard(KeyboardFunction::NextProfile))
        );
        assert_eq!(default_action(&LAYOUT, PartId(4)), None);
        assert_eq!(default_action(&LAYOUT, PartId(137)), None);
    }
}
