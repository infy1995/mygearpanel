//! The list of what the keys of a keyboard do with Fn, in words. It is made from what
//! the keyboard has stored, so it is right for every keyboard and after every change.

use mygearpanel_core::{KeyWork, KeyboardFunction, KeyboardPart, StoredWork};
use mygearpanel_i18n::Strings;

use crate::key_names::{arrow_of, name_after};
use crate::stored_works::ShownWorks;
use crate::work_names::{function_name, work_name};

/// The functions of the keyboard in the order of the list. Those of one group stand in
/// one line.
const FUNCTIONS: [&[KeyboardFunction]; 12] = [
    &[
        KeyboardFunction::Bluetooth1,
        KeyboardFunction::Bluetooth2,
        KeyboardFunction::Bluetooth3,
    ],
    &[KeyboardFunction::ConnectAgain],
    &[KeyboardFunction::ShowBattery],
    &[KeyboardFunction::Brighter, KeyboardFunction::Dimmer],
    &[KeyboardFunction::Slower, KeyboardFunction::Faster],
    &[KeyboardFunction::NextEffect],
    &[KeyboardFunction::NextColor],
    &[KeyboardFunction::LightOff],
    &[KeyboardFunction::LockWindowsKey],
    &[KeyboardFunction::LockCommandKey],
    &[KeyboardFunction::SwitchPairs],
    &[KeyboardFunction::OpenMakerPage],
];

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShortcutLine {
    /// The keys, such as `Fn+1, 2, 3`.
    pub keys: String,
    /// What they do.
    pub work: String,
    /// Whether that is something to be careful with.
    pub is_warning: bool,
}

/// A work with the keys that do it, in the order of the drawing.
type Keys = Vec<&'static KeyboardPart>;

/// Returns a line for each thing that the keys of `works` do: first the functions of the
/// keyboard, then the rest in the order of the drawing, and the reset last.
pub(crate) fn shortcut_lines(works: &ShownWorks, strings: &Strings) -> Vec<ShortcutLine> {
    let mut found: Vec<(KeyWork, Keys)> = Vec::new();
    for (part, work) in works.working() {
        match found.iter_mut().find(|(other, _)| *other == work) {
            Some((_, keys)) => keys.push(part),
            None => found.push((work, vec![part])),
        }
    }
    let line = |keys: &[&KeyboardPart], work: String, is_warning| {
        let names = keys.iter().map(|&part| {
            arrow_of(part).map_or_else(|| name_after(works.layout(), part, strings), str::to_owned)
        });
        let names: Vec<_> = names.collect();
        ShortcutLine {
            keys: format!("Fn+{}", names.join(", ")),
            work,
            is_warning,
        }
    };
    let mut lines = Vec::new();
    for group in FUNCTIONS {
        let is_in_group = |work: KeyWork| {
            group
                .iter()
                .any(|&function| work == KeyWork::Keyboard(function))
        };
        let mut members: Vec<(KeyWork, Keys)> = found
            .extract_if(.., |(work, _)| is_in_group(*work))
            .collect();
        // The order of the group, not that of the keys.
        members.sort_by_key(|(work, _)| {
            let mut functions = group.iter();
            functions.position(|&function| *work == KeyWork::Keyboard(function))
        });
        if let Some(name) = group_name(&members, strings) {
            let keys: Keys = members.iter().flat_map(|(_, keys)| keys).copied().collect();
            lines.push(line(&keys, name, false));
        } else {
            let own = members.iter();
            lines.extend(
                own.map(|(work, keys)| {
                    line(keys, work_name(*work, works.layout(), strings), false)
                }),
            );
        }
    }
    let others = found.iter();
    lines.extend(
        others.map(|(work, keys)| line(keys, work_name(*work, works.layout(), strings), false)),
    );
    let unknown = works.having(|work| matches!(work, StoredWork::Other(_)));
    if !unknown.is_empty() {
        lines.push(line(&unknown, strings.work_unknown.to_owned(), false));
    }
    let resets = works.having(|work| work == StoredWork::Reset);
    if !resets.is_empty() {
        lines.push(line(&resets, strings.keyboard_reset.to_owned(), true));
    }
    lines
}

/// Returns the one name for all of `members`, functions of one group with their keys;
/// `None` if each has to be told by itself.
fn group_name(members: &[(KeyWork, Keys)], strings: &Strings) -> Option<String> {
    let mut functions = Vec::new();
    for (work, _) in members {
        let KeyWork::Keyboard(function) = work else {
            return None;
        };
        functions.push(*function);
    }
    match functions[..] {
        [KeyboardFunction::Brighter, KeyboardFunction::Dimmer] => {
            Some(strings.lighting_brightness.to_owned())
        }
        [KeyboardFunction::Slower, KeyboardFunction::Faster] => {
            Some(strings.function_speed.to_owned())
        }
        // The keys and the numbers must be in step.
        [first, _, ..] if members.iter().all(|(_, keys)| keys.len() == 1) => {
            let mut name = function_name(first, strings).to_owned();
            for &function in &functions[1..] {
                let number = function_name(function, strings).rsplit(' ').next();
                name.push_str(", ");
                name.push_str(number.unwrap_or_default());
            }
            Some(name)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{KeyLayer, PartId, StoredKeys};
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;
    use mygearpanel_i18n::Language;

    use super::*;

    /// Returns the keys and the work of each line while these keys have this work.
    fn lines(works: &[(u8, StoredWork)]) -> Vec<(String, String)> {
        let works = works.iter().map(|&(part, work)| (PartId(part), work));
        let stored = StoredKeys {
            works: works.collect(),
            ..StoredKeys::default()
        };
        let works = ShownWorks::new(&LAYOUT, KeyLayer::WithFn, &stored, []);
        let lines = shortcut_lines(&works, Language::English.strings());
        lines
            .into_iter()
            .map(|line| (line.keys, line.work))
            .collect()
    }

    const fn does(function: KeyboardFunction) -> StoredWork {
        StoredWork::Set(KeyWork::Keyboard(function))
    }

    #[track_caller]
    fn assert_lines(works: &[(u8, StoredWork)], expected: &[(&str, &str)]) {
        let lines = lines(works);
        let lines: Vec<_> = lines
            .iter()
            .map(|(keys, work)| (&**keys, &**work))
            .collect();
        assert_eq!(lines, expected);
    }

    #[test]
    fn functions_that_belong_together_stand_in_one_line() {
        assert_lines(
            &[
                (30, does(KeyboardFunction::Bluetooth1)),
                (31, does(KeyboardFunction::Bluetooth2)),
                (32, does(KeyboardFunction::Bluetooth3)),
                (5, does(KeyboardFunction::ShowBattery)),
                (44, does(KeyboardFunction::ShowBattery)),
                (82, does(KeyboardFunction::Brighter)),
                (81, does(KeyboardFunction::Dimmer)),
                (76, StoredWork::Reset),
                (0xE5, does(KeyboardFunction::NextEffect)),
            ],
            &[
                ("Fn+1, 2, 3", "Bluetooth 1, 2, 3"),
                ("Fn+B, Space", "Show battery"),
                ("Fn+↑, ↓", "Brightness"),
                ("Fn+right Shift", "Next effect"),
                ("Fn+Delete", "Keyboard reset"),
            ],
        );
    }

    #[test]
    fn group_never_says_more_than_its_keys_do() {
        // Bluetooth 1 is on two keys, so the keys and the numbers would not be in step.
        assert_lines(
            &[
                (30, does(KeyboardFunction::Bluetooth1)),
                (10, does(KeyboardFunction::Bluetooth1)),
                (32, does(KeyboardFunction::Bluetooth3)),
                (82, does(KeyboardFunction::Brighter)),
            ],
            &[
                ("Fn+1, G", "Bluetooth 1"),
                ("Fn+3", "Bluetooth 3"),
                ("Fn+↑", "Brighter"),
            ],
        );
        assert_lines(
            &[
                (30, does(KeyboardFunction::Bluetooth3)),
                (32, does(KeyboardFunction::Bluetooth1)),
            ],
            &[("Fn+3, 1", "Bluetooth 1, 3")],
        );
    }

    #[test]
    fn other_works_stand_after_the_functions_in_the_order_of_the_keys() {
        assert_lines(
            &[
                (10, StoredWork::Set(KeyWork::Nothing)),
                (4, StoredWork::Other([6, 0, 0, 1])),
                (20, StoredWork::Set(KeyWork::Nothing)),
                (19, does(KeyboardFunction::OpenMakerPage)),
                (7, StoredWork::Default),
            ],
            &[
                ("Fn+P", "Maker\u{27}s page"),
                ("Fn+Q, G", "Nothing"),
                ("Fn+A", "Something set in another program"),
            ],
        );
    }
}
