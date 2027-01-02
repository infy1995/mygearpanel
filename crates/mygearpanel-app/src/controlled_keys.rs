//! What the tab "Keys" shows of a keyboard that MyGearPanel controls: the
//! [`KeysView`] of the choices in a [`ControlConfig`].

use std::collections::BTreeMap;

use mygearpanel_core::{
    KeyboardFunction, KeyboardLayout, KeyboardPart, MouseAction, PartId, PartKind, Shortcut,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;

use crate::action_picker::ActionPicker;
use crate::app::Msg;
use crate::control::{ControlChange, ControlConfig, WheelAction};
use crate::devices::DeviceView;
use crate::key_actions::{FUNCTIONS, KINDS, KeyAction, key_parts};
use crate::key_editor::{ActionKind, KeyEditor};
use crate::key_names::full_name;
use crate::keys_page::{KeyOption, KeyRow, KeysView, NothingPicked, PickedKey, WideTiles};
use crate::macro_rows::{macro_line, picked_press};
use crate::macros::{MacroReplay, PlayMode};
use crate::work_names::{self, told_work_name, wheel_action_name, wheel_action_sign, work_glyph};

/// Everything the view of the keys is made from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ControlledKeys<'a> {
    /// The keyboard.
    pub device: &'a DeviceView,
    /// The drawing of its keys.
    pub layout: &'static KeyboardLayout,
    /// The choices of the user.
    pub control: &'a ControlConfig,
    /// The key being changed.
    pub editor: &'a KeyEditor,
    /// Whether a macro is being recorded.
    pub is_recording: bool,
    /// The last replay of a macro that the user asked for.
    pub replay: Option<&'a MacroReplay>,
    /// The texts.
    pub strings: &'static Strings,
}

impl ControlledKeys<'_> {
    /// Returns what the tab shows.
    pub fn view(&self) -> KeysView {
        let changed = key_parts(self.layout).filter(|part| self.is_changed(part.id));
        let picked = key_parts(self.layout).find(|part| Some(part.id) == self.editor.part());
        let is_connected = self.device.connection.is_some();
        let told = key_parts(self.layout).filter(|part| self.is_changed(part.id));
        let told = told
            .map(|part| (part.id, self.told_work(part.id)))
            .collect();
        KeysView {
            told,
            can_pick: is_connected,
            can_change: is_connected,
            is_recording: self.is_recording,
            marked: changed.map(|part| part.id).collect(),
            help: self.strings.keys_hint.to_owned(),
            nothing_picked: NothingPicked::Hint(self.strings.pick_a_key),
            layer: None,
            faces: BTreeMap::new(),
            picked: picked.map(|part| self.picked(part)),
            problem: None,
        }
    }

    /// Returns what a screen reader is told that the changed `part` does: what turning the
    /// wheel does if the user changed that, else its work.
    fn told_work(&self, part: PartId) -> String {
        let turns = self.control.wheel;
        if self.is_wheel(part) && turns != ControlConfig::default().wheel {
            wheel_action_name(turns, self.strings).to_owned()
        } else if let Some(press @ KeyAction::Press { .. }) =
            self.control.action_of(self.layout, part)
        {
            told_work_name(press, self.layout, self.strings)
        } else {
            self.work_name(part)
        }
    }

    fn change(&self, change: ControlChange) -> Msg {
        Msg::ChangeControl(self.device.key, change)
    }

    fn change_key(&self, part: PartId, action: Option<KeyAction>) -> Msg {
        self.change(ControlChange::Key(part, action))
    }

    /// Returns whether the user changed anything that is found at `part`.
    fn is_changed(&self, part: PartId) -> bool {
        let usual = ControlConfig::default();
        let control = self.control;
        control.keys.contains_key(&part)
            || (self.is_wheel(part) && control.wheel != usual.wheel)
            || (self.is_lock(part) && control.shortcuts != usual.shortcuts)
    }

    /// Returns whether `part` is the wheel, which is also turned.
    fn is_wheel(&self, part: PartId) -> bool {
        self.layout.has_wheel && self.layout.wheel_button == Some(part)
    }

    /// Returns whether the keyboard can lock the shortcuts.
    fn can_lock(&self) -> bool {
        self.device.control.is_some_and(|can| can.shortcut_lock)
    }

    /// Returns whether `part` locks the shortcuts.
    fn is_lock(&self, part: PartId) -> bool {
        let lock = KeyAction::Keyboard(KeyboardFunction::ShortcutLock);
        self.can_lock() && self.control.action_of(self.layout, part) == Some(lock)
    }

    /// Returns what is told of the picked `part`.
    fn picked(&self, part: &KeyboardPart) -> PickedKey {
        let names = vec![full_name(self.layout, part, self.strings)];
        // Fn and the roller can be picked to read why they cannot be changed.
        let why = match part.kind {
            PartKind::Fixed => Some(self.strings.key_is_fixed),
            PartKind::Roller => Some(self.strings.roller_is_fixed),
            PartKind::Key | PartKind::Light | PartKind::Edge => None,
        };
        if let Some(why) = why {
            return PickedKey {
                names,
                work: String::new(),
                sign: None,
                is_pressing: None,
                rows: vec![KeyRow::Note(why)],
            };
        }
        let is_wheel = self.is_wheel(part.id);
        if is_wheel && !self.editor.is_pressing() {
            return PickedKey {
                names,
                // The chosen tile says what it does.
                work: String::new(),
                sign: None,
                is_pressing: Some(false),
                rows: vec![self.wheel_row()],
            };
        }
        let own = self.control.keys.get(&part.id).copied();
        let opened = self.editor.opened();
        let kind =
            opened.unwrap_or_else(|| own.map_or(ActionKind::Usual, |action| action.kind().into()));
        PickedKey {
            names,
            work: self.work_name(part.id),
            sign: self.work_glyph(part.id),
            is_pressing: is_wheel.then_some(true),
            rows: self.key_rows(part.id, kind, self.is_lock(part.id)),
        }
    }

    /// Returns what turning the wheel can do.
    fn wheel_row(&self) -> KeyRow {
        let options = WheelAction::ALL.map(|action| KeyOption {
            name: wheel_action_name(action, self.strings),
            icon: Some(wheel_action_sign(action)),
            is_chosen: self.control.wheel == action,
            msg: self.change(ControlChange::Wheel(action)),
        });
        KeyRow::Tiles {
            options: options.into(),
            wide: WideTiles::Wheel,
        }
    }

    /// Returns the kinds of work for `part`, with `kind` chosen, and the
    /// options it has.
    fn key_rows(&self, part: PartId, kind: ActionKind, is_lock: bool) -> Vec<KeyRow> {
        let own = self.control.keys.get(&part).copied();
        let functions = FUNCTIONS
            .into_iter()
            .filter(|&function| function != KeyboardFunction::ShortcutLock || self.can_lock());
        let picker = ActionPicker {
            kinds: &KINDS,
            functions: &functions.collect::<Vec<_>>(),
            mouse: &MouseAction::ALL,
            action: own,
            open: Some(kind),
            press: match own {
                Some(KeyAction::Press { modifiers, key }) => Some((modifiers, key)),
                _ => None,
            },
            macro_tile: self.change_key(part, Some(KeyAction::Macro(()))),
            change: &|action| self.change_key(part, action),
            layout: self.layout,
            strings: self.strings,
        };
        let mut rows = picker.rows(|| vec![self.macro_row(part)]);
        if is_lock && matches!(kind, ActionKind::Usual | ActionKind::Keyboard) {
            rows.push(self.lock_row());
        }
        rows
    }

    /// Returns the sign beside what `part` does now.
    fn work_glyph(&self, part: PartId) -> Option<Glyph> {
        Some(match self.control.action_of(self.layout, part)? {
            KeyAction::Keyboard(KeyboardFunction::ShortcutLock) if !self.can_lock() => Glyph::CROSS,
            action => work_glyph(action),
        })
    }

    /// Returns what `part` does now, in words.
    fn work_name(&self, part: PartId) -> String {
        let strings = self.strings;
        match self.control.action_of(self.layout, part) {
            Some(KeyAction::Keyboard(KeyboardFunction::ShortcutLock)) if !self.can_lock() => {
                strings.wheel_nothing.to_owned()
            }
            Some(action) => work_names::work_name(action, self.layout, strings),
            None if self.layout.is_silent(part) => strings.wheel_nothing.to_owned(),
            None => strings.key_as_usual.to_owned(),
        }
    }

    /// Returns the number of the replay of the macro that `part` plays: `None` once the
    /// macro is another one or is being recorded.
    fn replay_of(&self, part: PartId) -> Option<u64> {
        let played = self.control.macros.get(&part);
        let replay = self.replay.filter(|replay| {
            !self.is_recording
                && (replay.device, replay.part) == (self.device.key, part)
                && Some(&replay.played) == played
        });
        replay.map(|replay| replay.number)
    }

    /// Returns the macro of `part` and how it plays.
    fn macro_row(&self, part: PartId) -> KeyRow {
        let played = self.control.macros.get(&part);
        // Only the device worker knows what is being recorded.
        let shown = played.filter(|_| !self.is_recording);
        let line = shown.map_or_default(|played| macro_line(played, self.layout));
        let picked = shown.and_then(|played| picked_press(played, &line, self.editor.press()));
        let strings = self.strings;
        KeyRow::Macro {
            line,
            replay: self.replay_of(part),
            picked,
            mode: played.map_or_default(|played| played.mode),
            modes: PlayMode::ALL.to_vec(),
            modes_help: [
                strings.macro_hold_help,
                strings.macro_times_help,
                strings.macro_games_help,
            ]
            .join("\n"),
            pauses: played.map_or_default(|played| played.pauses),
            can_record: true,
        }
    }

    /// Returns the shortcuts that the lock is for.
    fn lock_row(&self) -> KeyRow {
        let shortcuts = Shortcut::ALL.map(|shortcut| {
            let is_on = self.control.shortcuts.contains(&shortcut);
            KeyOption {
                name: match shortcut {
                    Shortcut::WindowsKey => self.strings.windows_key,
                    Shortcut::AltTab => "Alt + Tab",
                    Shortcut::AltF4 => "Alt + F4",
                    Shortcut::ShiftTab => "Shift + Tab",
                },
                icon: None,
                is_chosen: is_on,
                msg: self.change(ControlChange::Shortcut(shortcut, !is_on)),
            }
        });
        KeyRow::LockedShortcuts(shortcuts.into())
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::widget::MapPick;

    use std::collections::HashSet;

    use super::*;
    use crate::key_actions::parse_action;
    use crate::key_editor::KeysMsg;
    use crate::keyboard_page::part_label;
    use crate::macros::Pauses;
    use crate::sample::{SampleState, devices_in};

    const A: PartId = PartId(4);
    const FN: PartId = PartId(122);
    const LOCK: PartId = PartId(114);
    const WHEEL: PartId = PartId(137);

    /// Returns the view of the K100 with `control` and `part` picked.
    fn view_of(control: &ControlConfig, part: PartId, opened: Option<ActionKind>) -> KeysView {
        view_on(&devices_in(SampleState::Keyboard)[0], control, part, opened)
    }

    /// Returns the view of `device` with `control` and `part` picked.
    fn view_on(
        device: &DeviceView,
        control: &ControlConfig,
        part: PartId,
        opened: Option<ActionKind>,
    ) -> KeysView {
        let layout = device.controlled_layout().unwrap();
        let index = key_parts(layout).position(|key| key.id == part);
        let mut editor = KeyEditor::default();
        editor.pick(layout, &MapPick::Part(index.unwrap()), Some);
        if let Some(kind) = opened {
            editor.show_pressing(true);
            editor.open(kind);
        }
        let keys = ControlledKeys {
            device,
            layout,
            control,
            editor: &editor,
            is_recording: false,
            replay: None,
            strings: Language::English.strings(),
        };
        keys.view()
    }

    fn picked_of(control: &ControlConfig, part: PartId, opened: Option<ActionKind>) -> PickedKey {
        view_of(control, part, opened).picked.unwrap()
    }

    fn changed(part: PartId, action: &str) -> ControlConfig {
        let action = parse_action(action).unwrap();
        ControlConfig::default().with(ControlChange::Key(part, Some(action)))
    }

    fn chosen_in(options: &[KeyOption]) -> Vec<&'static str> {
        let chosen = options.iter().filter(|option| option.is_chosen);
        chosen.map(|option| option.name).collect()
    }

    /// Returns the change that `msg` asks for.
    fn change_in(msg: &Msg) -> &ControlChange {
        match msg {
            Msg::ChangeControl(_, change) => change,
            other => panic!("no change: {other:?}"),
        }
    }

    #[test]
    fn view_marks_what_the_user_changed() {
        let marked = |change| {
            let control = ControlConfig::default().with(change);
            view_of(&control, A, None).marked.into_iter().collect()
        };
        let none: Vec<PartId> = marked(ControlChange::Color(mygearpanel_core::RgbColor::new(
            1, 2, 3,
        )));

        assert_eq!(none, []);
        assert_eq!(marked(ControlChange::Key(A, Some(KeyAction::Nothing))), [A]);
        assert_eq!(marked(ControlChange::Wheel(WheelAction::Zoom)), [WHEEL]);
        assert_eq!(
            marked(ControlChange::Shortcut(Shortcut::AltTab, true)),
            [LOCK]
        );
    }

    #[test]
    fn head_of_a_picked_key_has_its_name_in_full() {
        let device = devices_in(SampleState::Keyboard).remove(0);
        let layout = device.layout.unwrap();
        let name_of = |label: &str| {
            let part = key_parts(layout)
                .find(|part| part_label(part.label, Language::English.strings()) == label)
                .unwrap();
            picked_of(&ControlConfig::default(), part.id, None).names[0].clone()
        };

        for (label, name) in [
            ("Del", "Delete"),
            ("Caps", "Caps Lock"),
            ("PgDn", "Page Down"),
            ("Ctrl", "Left Ctrl"),
            ("G1", "G1"),
            ("Play", "Play / pause"),
            ("Prev", "Previous track"),
        ] {
            assert_eq!(name_of(label), name);
        }
    }

    #[test]
    fn view_of_a_key_offers_every_kind_with_what_it_sends() {
        let picked = picked_of(&changed(A, "nothing"), A, None);

        assert_eq!((&*picked.names[0], &*picked.work), ("A", "Nothing"));
        assert_eq!(picked.is_pressing, None);
        let [KeyRow::Tiles { options: kinds, .. }] = &picked.rows[..] else {
            panic!("{:?}", picked.rows);
        };
        assert_eq!(chosen_in(kinds), ["Nothing"]);
        let names: Vec<_> = kinds.iter().map(|kind| kind.name).collect();
        let all = [
            "Default", "Key", "Macro", "Media", "Mouse", "Keyboard", "Nothing",
        ];
        assert_eq!(names, all);
        assert_eq!(change_in(&kinds[0].msg), &ControlChange::Key(A, None));
        assert_eq!(kinds[1].msg, Msg::Keys(KeysMsg::Choose(true)));
        // One click gives the key its macro.
        let plays = ControlChange::Key(A, Some(KeyAction::Macro(())));
        assert_eq!(change_in(&kinds[2].msg), &plays);
    }

    #[test]
    fn double_click_stands_beside_the_left_button() {
        let picked = picked_of(&changed(A, "mouse:left"), A, None);

        let [_, KeyRow::Buttons(options)] = &picked.rows[..] else {
            panic!("{:?}", picked.rows);
        };
        let names: Vec<_> = options.iter().map(|option| option.name).collect();
        let all = [
            "Left",
            "Double click",
            "Right",
            "Middle",
            "Back",
            "Forward",
            "Wheel up",
            "Wheel down",
            "Wheel left",
            "Wheel right",
        ];
        assert_eq!(names, all);
    }

    #[test]
    fn view_of_a_shortcut_names_its_key_and_toggles_its_modifiers() {
        let picked = picked_of(&changed(A, "key:ctrl+43"), A, None);

        assert_eq!(picked.work, "Ctrl + C");
        let [_, KeyRow::Press { modifiers, key }] = &picked.rows[..] else {
            panic!("{:?}", picked.rows);
        };
        assert_eq!(key.as_deref(), Some("C"));
        let chosen: Vec<_> = modifiers
            .iter()
            .map(|one| (one.name, one.is_chosen))
            .collect();
        assert_eq!(
            chosen,
            [
                ("Ctrl", true),
                ("Shift", false),
                ("Alt", false),
                ("Win", false)
            ]
        );
        for (option, action) in modifiers.iter().zip(["key:43", "key:ctrl+shift+43"]) {
            let action = parse_action(action).unwrap();
            assert_eq!(change_in(&option.msg), &ControlChange::Key(A, Some(action)));
        }
    }

    #[test]
    fn view_of_an_opened_kind_shows_its_options_and_the_work_of_now() {
        let picked = picked_of(&changed(A, "mute"), A, Some(ActionKind::Keyboard));

        assert_eq!(picked.work, "Mute sound");
        let [
            KeyRow::Tiles { options: kinds, .. },
            KeyRow::Buttons(options),
        ] = &picked.rows[..]
        else {
            panic!("{:?}", picked.rows);
        };
        assert_eq!(chosen_in(kinds), ["Keyboard"]);
        assert!(options.iter().all(|option| !option.is_chosen));
        assert_eq!(options.len(), FUNCTIONS.len());
    }

    #[test]
    fn lock_is_offered_only_where_the_keyboard_can_lock() {
        let mut device = devices_in(SampleState::Keyboard).remove(0);
        for can_lock in [true, false] {
            device.control.as_mut().unwrap().shortcut_lock = can_lock;
            let control = ControlConfig::default();
            let view = view_on(&device, &control, A, Some(ActionKind::Keyboard));

            let rows = view.picked.unwrap().rows;
            let [_, KeyRow::Buttons(options)] = &rows[..] else {
                panic!("{rows:?}");
            };
            let lock = Language::English.strings().shortcut_lock;
            assert_eq!(options.iter().any(|it| it.name == lock), can_lock);
        }
    }

    #[test]
    fn view_of_a_macro_names_its_keys_and_how_it_plays() {
        let recorded = "once recorded a2+0 43+80 43-60 a2-40".parse();
        let control = changed(A, "macro")
            .with(ControlChange::MacroKeys(A, recorded.unwrap()))
            .with(ControlChange::MacroMode(A, PlayMode::UntilPressed))
            .with(ControlChange::MacroPauses(A, Pauses::Recorded));
        let picked = picked_of(&control, A, None);

        let [
            _,
            KeyRow::Macro {
                line,
                mode,
                modes,
                pauses,
                ..
            },
        ] = &picked.rows[..]
        else {
            panic!("{:?}", picked.rows);
        };
        assert_eq!(line.keys(), "Ctrl · C");
        let index = |part: PartId| Some(usize::from(part.0));
        let sinking: Vec<usize> = line.sinking(index).map(|(part, _)| part).collect();
        assert_eq!(sinking, [105, 6], "left Ctrl and C");
        assert_eq!(*mode, PlayMode::UntilPressed);
        assert_eq!(*modes, PlayMode::ALL);
        assert_eq!(*pauses, Pauses::Recorded);
    }

    #[test]
    fn view_of_fn_only_says_that_it_cannot_be_changed() {
        let picked = picked_of(&ControlConfig::default(), FN, None);

        let note = Language::English.strings().key_is_fixed;
        assert_eq!(picked.rows, [KeyRow::Note(note)]);
    }

    #[test]
    fn view_of_the_volume_roller_only_says_that_it_cannot_be_changed() {
        let picked = picked_of(&ControlConfig::default(), PartId(103), None);

        let note = Language::English.strings().roller_is_fixed;
        assert_eq!(picked.names, ["Volume roller"]);
        assert_eq!(picked.rows, [KeyRow::Note(note)]);
    }

    #[test]
    fn view_of_the_wheel_is_about_turning_or_pressing_it() {
        let control = ControlConfig::default();
        let turning = picked_of(&control, WHEEL, None);
        let pressing = picked_of(&control, WHEEL, Some(ActionKind::Usual));

        assert_eq!(turning.is_pressing, Some(false));
        let [
            KeyRow::Tiles {
                options,
                wide: WideTiles::Wheel,
            },
        ] = &turning.rows[..]
        else {
            panic!("{:?}", turning.rows);
        };
        assert_eq!(options.iter().filter(|option| option.is_chosen).count(), 1);
        assert_eq!(pressing.is_pressing, Some(true));
        assert!(matches!(pressing.rows[..], [KeyRow::Tiles { .. }]));
    }

    #[test]
    fn wheel_tiles_have_a_sign_each_and_mark_the_one_in_use() {
        let control = ControlConfig::default().with(ControlChange::Wheel(WheelAction::Zoom));
        let picked = picked_of(&control, WHEEL, None);

        let [KeyRow::Tiles { options, .. }] = &picked.rows[..] else {
            panic!("{:?}", picked.rows);
        };
        let signs: HashSet<_> = options.iter().filter_map(|option| option.icon).collect();
        assert_eq!(signs.len(), WheelAction::ALL.len());
        assert_eq!(chosen_in(options), ["Zoom"]);
        assert_eq!(options[0].name, "Brightness");
    }

    #[test]
    fn view_of_the_lock_button_has_the_shortcuts_it_locks() {
        let picked = picked_of(&ControlConfig::default(), LOCK, None);

        let [_, KeyRow::LockedShortcuts(shortcuts)] = &picked.rows[..] else {
            panic!("{:?}", picked.rows);
        };
        assert!(shortcuts[0].is_chosen);
        assert_eq!(
            change_in(&shortcuts[0].msg),
            &ControlChange::Shortcut(Shortcut::WindowsKey, false)
        );
    }
}
