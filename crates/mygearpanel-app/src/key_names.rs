//! What the keys on the drawing of a keyboard are called in a sentence.

use mygearpanel_core::{
    KeyUsage, KeyboardLayout, KeyboardPart, PartId, PartKind, PartLabel, PartName,
};
use mygearpanel_i18n::Strings;

use crate::key_actions::{key_parts, usage_of_part};
use crate::keyboard_page::part_label;

/// The keys of the number pad, whose labels are on other keys too.
const NUMBER_PAD: std::ops::RangeInclusive<u8> = 84..=99;

/// Which of several keys with the same label a key is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    NumberPad,
}

/// Tells whether `key` is on the number pad.
pub(crate) fn is_on_number_pad(key: PartId) -> bool {
    NUMBER_PAD.contains(&key.0)
}

/// Returns the key `part` on the drawing of `layout`.
pub(crate) fn key_part(layout: &KeyboardLayout, part: PartId) -> Option<&'static KeyboardPart> {
    key_parts(layout).find(|it| it.id == part)
}

/// Returns the key on the drawing of `layout` that types the key `usage`.
pub(crate) fn key_with_usage(
    layout: &KeyboardLayout,
    usage: KeyUsage,
) -> Option<&'static KeyboardPart> {
    key_parts(layout).find(|part| is_typing_key(part) && usage_of_part(part.id) == usage)
}

/// Tells whether `part` types something. Fn does not, nor do the media keys, which
/// have a sign on them.
pub(crate) fn is_typing_key(part: &KeyboardPart) -> bool {
    part.kind == PartKind::Key && matches!(part.label, PartLabel::Printed(_))
}

/// Returns the name of `part` in a sentence: a label that is short to fit on a key is
/// spelled out, and one that is on two keys says which of them it is.
pub(crate) fn full_name(layout: &KeyboardLayout, part: &KeyboardPart, strings: &Strings) -> String {
    let label = long_label(part, strings);
    match side_of(layout, part) {
        Some(Side::Left) => (strings.left_key)(label),
        Some(Side::Right) => (strings.right_key)(label),
        Some(Side::NumberPad) => format!("Num {label}"),
        None => label.to_owned(),
    }
}

/// Returns the [name](full_name) of `part` for a screen reader, which reads a punctuation
/// mark wrongly or not at all: its name in words.
pub(crate) fn told_name(layout: &KeyboardLayout, part: &KeyboardPart, strings: &Strings) -> String {
    let PartLabel::Printed(label) = part.label else {
        return full_name(layout, part, strings);
    };
    let Some(index) = PUNCTUATION.iter().position(|&mark| mark == label) else {
        return full_name(layout, part, strings);
    };
    let name = strings.punctuation_names[index];
    if is_on_number_pad(part.id) {
        format!("Num {}", name.to_lowercase())
    } else {
        name.to_owned()
    }
}

/// The marks that [`told_name`] spells out, in the order of their names.
const PUNCTUATION: [&str; 13] = [
    "`", "-", "=", "[", "]", "\\", ";", "'", ",", ".", "/", "*", "+",
];

/// Returns the [name](full_name) of `part` where it stands after another key, such as
/// "Fn + left Shift".
pub(crate) fn name_after(
    layout: &KeyboardLayout,
    part: &KeyboardPart,
    strings: &Strings,
) -> String {
    let name = full_name(layout, part, strings);
    if !matches!(side_of(layout, part), Some(Side::Left | Side::Right)) {
        return name;
    }
    let mut letters = name.chars();
    let first = letters.next();
    first
        .into_iter()
        .flat_map(char::to_lowercase)
        .chain(letters)
        .collect()
}

/// Returns the arrow on `part`, if it is an arrow key. It stands for the key where the
/// name in words does not do: in a list of keys, where two take three lines, and in a
/// sentence that does not take the nominative.
pub(crate) fn arrow_of(part: &KeyboardPart) -> Option<&'static str> {
    match part.label {
        PartLabel::Printed(sign @ ("↑" | "↓" | "←" | "→")) => Some(sign),
        _ => None,
    }
}

/// Returns what `part` is called in words: its label, unless that is a sign or short
/// to fit on the drawing.
fn long_label(part: &KeyboardPart, strings: &Strings) -> &'static str {
    // These three have the name of what they do, not of the word on the drawing.
    match part.label {
        PartLabel::Named(PartName::Previous) => return strings.previous_track,
        PartLabel::Named(PartName::Play) => return strings.play_pause,
        PartLabel::Named(PartName::Next) => return strings.next_track,
        _ => {}
    }
    match part_label(part.label, strings) {
        "↑" => strings.up_arrow_key,
        "↓" => strings.down_arrow_key,
        "←" => strings.left_arrow_key,
        "→" => strings.right_arrow_key,
        "≡" => "Menu",
        // The key with the logo of the maker on it.
        "SS" => "SteelSeries",
        "Ins" => "Insert",
        "Del" => "Delete",
        "PgUp" => "Page Up",
        "PgDn" => "Page Down",
        "Prt" => "Print Screen",
        "Scr" => "Scroll Lock",
        "Pau" => "Pause",
        "Caps" => "Caps Lock",
        "Back" => "Backspace",
        "Num" => "Num Lock",
        "Ent" => "Enter",
        label => label,
    }
}

/// Returns which of the keys with its label `part` is, if there are several.
fn side_of(layout: &KeyboardLayout, part: &KeyboardPart) -> Option<Side> {
    if is_on_number_pad(part.id) {
        return Some(Side::NumberPad);
    }
    let mut parts = key_parts(layout);
    let twin = parts.find(|other| {
        other.id != part.id && other.label == part.label && !is_on_number_pad(other.id)
    })?;
    Some(if part.place.x < twin.place.x {
        Side::Left
    } else {
        Side::Right
    })
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::{ALU104_LAYOUT as LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT};
    use mygearpanel_i18n::Language;

    use super::*;

    #[test]
    fn full_name_is_in_words_for_every_part_of_every_drawing() {
        // What stands on a key to save room.
        const SHORT: [&str; 17] = [
            "Ins", "Del", "PgUp", "PgDn", "Prt", "Scr", "Pau", "Caps", "Back", "Num", "Ent",
            "Prev", "SS", "Spc", "Shf", "Ctl", "Hm",
        ];
        for layout in [&LAYOUT, &APEX_PRO_LAYOUT, &K100_LAYOUT] {
            for language in Language::ALL {
                let strings = language.strings();
                // A light on the edge has no name.
                let parts = layout.parts().chain(layout.unlit);
                for part in parts.filter(|part| part.kind != PartKind::Edge) {
                    let name = full_name(layout, part, strings);
                    // A character that a key types, such as "[", is its name.
                    let is_sign = name.chars().any(|c| !c.is_ascii() && !c.is_alphabetic());
                    assert!(!is_sign, "{language:?}: {name}");
                    assert!(!SHORT.contains(&name.as_str()), "{language:?}: {name}");
                }
            }
        }
    }

    #[test]
    fn full_name_spells_out_what_a_key_shows_as_a_sign_or_in_short() {
        let name = |layout: &KeyboardLayout, id, language: Language| {
            let part = layout.parts().find(|part| part.id == PartId(id));
            part.map(|part| full_name(layout, part, language.strings()))
        };
        for (layout, id, english, polish) in [
            (&LAYOUT, 0x65, "Menu", "Menu"),
            (&K100_LAYOUT, 101, "Menu", "Menu"),
            (&APEX_PRO_LAYOUT, 0xF0, "SteelSeries", "SteelSeries"),
            (&LAYOUT, 73, "Insert", "Insert"),
            (&LAYOUT, 76, "Delete", "Delete"),
            (&LAYOUT, 75, "Page Up", "Page Up"),
            (&LAYOUT, 78, "Page Down", "Page Down"),
            (&LAYOUT, 82, "Up arrow", "Strzałka w górę"),
            (&LAYOUT, 81, "Down arrow", "Strzałka w dół"),
            (&LAYOUT, 80, "Left arrow", "Strzałka w lewo"),
            (&LAYOUT, 79, "Right arrow", "Strzałka w prawo"),
            (&K100_LAYOUT, 124, "Previous track", "Poprzedni utwór"),
            (&K100_LAYOUT, 125, "Play / pause", "Graj / pauza"),
            (&K100_LAYOUT, 126, "Next track", "Następny utwór"),
        ] {
            let expected = |name: &str| Some(name.to_owned());
            assert_eq!(name(layout, id, Language::English), expected(english));
            assert_eq!(name(layout, id, Language::Polish), expected(polish));
        }
    }

    #[test]
    fn full_name_is_different_for_every_key() {
        let strings = Language::English.strings();
        let name = |part: &KeyboardPart| full_name(&LAYOUT, part, strings);
        let name_of = |key| key_parts(&LAYOUT).find(|it| it.id == PartId(key)).map(name);

        let mut names: Vec<_> = key_parts(&LAYOUT).map(name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
        for (key, expected) in [
            (0xE0, "Left Ctrl"),
            (0xE4, "Right Ctrl"),
            (0xE3, "Win"),
            (89, "Num 1"),
            (30, "1"),
            (72, "Pause"),
        ] {
            assert_eq!(name_of(key).as_deref(), Some(expected));
        }
        let shift = key_part(&LAYOUT, PartId(0xE5)).unwrap();
        assert_eq!(name_after(&LAYOUT, shift, strings), "right Shift");
        let mute = key_parts(&LAYOUT).find(|it| it.label == PartLabel::Named(PartName::Mute));
        assert_eq!(mute.map(name).as_deref(), Some(strings.part_mute));
    }
}
