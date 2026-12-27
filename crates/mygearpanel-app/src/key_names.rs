//! What the keys on the drawing of a keyboard are called in a sentence.

use mygearpanel_core::{KeyboardLayout, KeyboardPart, PartId, PartKind, PartLabel};
use mygearpanel_i18n::Strings;

use crate::key_actions::key_parts;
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

/// Returns the key `part` on the drawing of `layout`.
pub(crate) fn key_part(layout: &KeyboardLayout, part: PartId) -> Option<&'static KeyboardPart> {
    key_parts(layout).find(|it| it.id == part)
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

/// Returns the label of `part`, spelled out if it is short to fit on the key.
fn long_label(part: &KeyboardPart, strings: &Strings) -> &'static str {
    match part_label(part.label, strings) {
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
    if NUMBER_PAD.contains(&part.id.0) {
        return Some(Side::NumberPad);
    }
    let mut parts = key_parts(layout);
    let twin = parts.find(|other| {
        other.id != part.id && other.label == part.label && !NUMBER_PAD.contains(&other.id.0)
    })?;
    Some(if part.place.x < twin.place.x {
        Side::Left
    } else {
        Side::Right
    })
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::PartName;
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;
    use mygearpanel_i18n::Language;

    use super::*;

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
