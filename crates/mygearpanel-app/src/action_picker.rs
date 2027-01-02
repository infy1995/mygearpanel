//! What can be chosen for a key, or for another part that does something: the kinds of work
//! as tiles, and the options of the one that is open. The same for every device.

use std::collections::HashSet;

use mygearpanel_core::{
    Action, KeyUsage, KeyWorkKind, KeyboardFunction, KeyboardLayout, MediaKey, Modifiers,
    MouseAction,
};
use mygearpanel_i18n::Strings;

use crate::app::Msg;
use crate::key_actions::MODIFIERS;
use crate::key_editor::{ActionKind, KeysMsg};
use crate::keys_page::{KeyOption, KeyRow, WideTiles};
use crate::work_names::{
    function_name, kind_name_and_sign, media_name, mouse_name, work_glyph, work_name,
};

/// Every kind of work in the order of the page, after the usual work.
const KINDS: [KeyWorkKind; 6] = [
    KeyWorkKind::Press,
    KeyWorkKind::Macro,
    KeyWorkKind::Media,
    KeyWorkKind::Mouse,
    KeyWorkKind::Keyboard,
    KeyWorkKind::Nothing,
];

/// What can be chosen for one part, and what it does now.
pub(crate) struct ActionPicker<'a, M> {
    /// The kinds of work that it can get.
    pub kinds: &'a [KeyWorkKind],
    /// The functions of the keyboard that it can get, in the order of the page.
    pub functions: &'a [KeyboardFunction],
    /// What it can do as a mouse, in the order of the page.
    pub mouse: &'a [MouseAction],
    /// What it does now, whose button is marked.
    pub action: Option<Action<M>>,
    /// The kind whose options are shown; `None` if what it does is not known.
    pub open: Option<ActionKind>,
    /// The key it presses, once there is one that can be held together with others.
    pub press: Option<(Modifiers, KeyUsage)>,
    /// What a click on the tile of the macro sends.
    pub macro_tile: Msg,
    /// Returns what gives it this work, or its usual work back.
    pub change: &'a dyn Fn(Option<Action<M>>) -> Msg,
    /// The drawing of the keys.
    pub layout: &'static KeyboardLayout,
    /// The texts.
    pub strings: &'static Strings,
}

impl<M: Copy + PartialEq> ActionPicker<'_, M> {
    /// Returns the tiles and the options of the open one, which are `macro_rows` for a
    /// macro.
    pub fn rows(&self, macro_rows: impl FnOnce() -> Vec<KeyRow>) -> Vec<KeyRow> {
        let strings = self.strings;
        let kinds = KINDS.into_iter().filter(|kind| self.kinds.contains(kind));
        let kinds = [ActionKind::Usual]
            .into_iter()
            .chain(kinds.map(ActionKind::from));
        let tiles: Vec<KeyOption> = kinds.map(|kind| self.tile(kind)).collect();
        let is_offered = tiles.iter().any(|tile| tile.is_chosen);
        let mut rows = vec![KeyRow::Tiles {
            options: tiles,
            wide: WideTiles::Kinds,
        }];
        match self.open.filter(|_| is_offered) {
            Some(ActionKind::Press) => rows.push(self.press_row()),
            Some(ActionKind::Macro) => rows.extend(macro_rows()),
            Some(ActionKind::Media) => {
                let keys = MediaKey::ALL.iter();
                rows.push(
                    self.buttons(keys.map(|&it| (Action::Media(it), media_name(it, strings)))),
                );
            }
            Some(ActionKind::Mouse) => {
                let actions = self.mouse.iter();
                rows.push(
                    self.buttons(actions.map(|&it| (Action::Mouse(it), mouse_name(it, strings)))),
                );
            }
            Some(ActionKind::Keyboard) => {
                let functions = self.functions.iter();
                rows.push(self.buttons(
                    functions.map(|&it| (Action::Keyboard(it), function_name(it, strings))),
                ));
            }
            Some(ActionKind::Usual | ActionKind::Nothing) | None => {}
        }
        rows
    }

    fn tile(&self, kind: ActionKind) -> KeyOption {
        let (name, icon) = kind_name_and_sign(kind, self.strings);
        KeyOption {
            name,
            icon: Some(icon),
            is_chosen: self.open == Some(kind),
            msg: match kind {
                ActionKind::Usual => (self.change)(None),
                ActionKind::Press => Msg::Keys(KeysMsg::Choose(true)),
                ActionKind::Macro => self.macro_tile.clone(),
                ActionKind::Media | ActionKind::Mouse | ActionKind::Keyboard => {
                    Msg::Keys(KeysMsg::Open(kind))
                }
                ActionKind::Nothing => (self.change)(Some(Action::Nothing)),
            },
        }
    }

    /// Returns a button for each of these actions with its name. They have signs only if
    /// each has its own: ten times a mouse would say nothing.
    fn buttons(&self, actions: impl Iterator<Item = (Action<M>, &'static str)>) -> KeyRow {
        let actions: Vec<_> = actions.collect();
        let signs: HashSet<_> = actions.iter().map(|&(it, _)| work_glyph(it)).collect();
        let has_signs = signs.len() == actions.len();
        let options = actions.into_iter().map(|(action, name)| KeyOption {
            name,
            icon: has_signs.then(|| work_glyph(action)),
            is_chosen: self.action == Some(action),
            msg: (self.change)(Some(action)),
        });
        KeyRow::Buttons(options.collect())
    }

    /// Returns the modifiers and the key that are pressed.
    fn press_row(&self) -> KeyRow {
        let Some((modifiers, key)) = self.press else {
            return KeyRow::Press {
                modifiers: Vec::new(),
                key: None,
            };
        };
        let press = |modifiers| Action::Press { modifiers, key };
        let options = MODIFIERS.map(|held| KeyOption {
            name: held.name,
            icon: None,
            is_chosen: modifiers.has(held.modifier),
            msg: (self.change)(Some(press(modifiers.toggled(held.modifier)))),
        });
        KeyRow::Press {
            modifiers: options.into(),
            key: Some(work_name(press(Modifiers::NONE), self.layout, self.strings)),
        }
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;
    use mygearpanel_i18n::Language;

    use super::*;

    const LOUDER: Action<()> = Action::Media(MediaKey::VolumeUp);

    /// Returns the rows of a part that does `action`, with the kind `open`.
    fn rows(
        kinds: &[KeyWorkKind],
        action: Option<Action<()>>,
        open: Option<ActionKind>,
    ) -> Vec<KeyRow> {
        let picker = ActionPicker {
            kinds,
            functions: &[KeyboardFunction::Dimmer, KeyboardFunction::Brighter],
            mouse: &MouseAction::ALL,
            action,
            open,
            press: None,
            macro_tile: Msg::Keys(KeysMsg::Record),
            change: &|_| Msg::Keys(KeysMsg::Play),
            layout: &LAYOUT,
            strings: Language::English.strings(),
        };
        picker.rows(|| vec![KeyRow::Note("the macro")])
    }

    fn marked(options: &[KeyOption]) -> Vec<&'static str> {
        let marked = options.iter().filter(|option| option.is_chosen);
        marked.map(|option| option.name).collect()
    }

    #[test]
    fn tiles_are_those_that_are_offered_in_one_order() {
        let mut jumbled = KINDS;
        jumbled.reverse();
        for (kinds, expected) in [
            (
                &jumbled[..],
                &[
                    "Default", "Key", "Macro", "Media", "Mouse", "Keyboard", "Nothing",
                ][..],
            ),
            (
                &[KeyWorkKind::Nothing, KeyWorkKind::Media],
                &["Default", "Media", "Nothing"],
            ),
        ] {
            let rows = rows(kinds, None, Some(ActionKind::Usual));

            let [KeyRow::Tiles { options: tiles, .. }] = &rows[..] else {
                panic!("{rows:?}");
            };
            let names: Vec<_> = tiles.iter().map(|tile| tile.name).collect();
            assert_eq!(names, expected);
            assert_eq!(marked(tiles), ["Default"]);
        }
    }

    #[test]
    fn open_tile_shows_only_its_options() {
        for (open, first) in [
            (ActionKind::Media, "Quieter"),
            (ActionKind::Mouse, "Left"),
            (ActionKind::Keyboard, "Dimmer"),
        ] {
            let all = rows(&KINDS, Some(LOUDER), Some(open));
            let [_, KeyRow::Buttons(options)] = &all[..] else {
                panic!("{all:?}");
            };
            assert_eq!(options[0].name, first);
            // Each button of a mouse would have the same sign.
            let has_signs = options.iter().all(|option| option.icon.is_some());
            assert_eq!(has_signs, open != ActionKind::Mouse);
        }
        let all = rows(&KINDS, None, Some(ActionKind::Macro));
        assert_eq!(all[1..], [KeyRow::Note("the macro")]);
        let all = rows(&KINDS, None, Some(ActionKind::Press));
        assert!(matches!(&all[1..], [KeyRow::Press { key: None, .. }]));
        // What is not offered has no options either.
        let all = rows(&[KeyWorkKind::Media], None, Some(ActionKind::Mouse));
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn button_of_the_present_work_is_marked() {
        for (action, expected) in [(Some(LOUDER), &["Louder"][..]), (None, &[])] {
            let rows = rows(&KINDS, action, Some(ActionKind::Media));

            let [
                KeyRow::Tiles { options: tiles, .. },
                KeyRow::Buttons(options),
            ] = &rows[..]
            else {
                panic!("{rows:?}");
            };
            assert_eq!(marked(tiles), ["Media"]);
            assert_eq!(marked(options), expected);
        }
    }

    #[test]
    fn unknown_work_marks_no_tile() {
        let rows = rows(&KINDS, None, None);

        let [KeyRow::Tiles { options: tiles, .. }] = &rows[..] else {
            panic!("{rows:?}");
        };
        assert_eq!(marked(tiles), [""; 0]);
    }
}
