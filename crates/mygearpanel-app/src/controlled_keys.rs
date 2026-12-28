//! What the tab "Keys" shows of a keyboard that MyGearPanel controls: the
//! [`KeysView`] of the choices in a [`ControlConfig`].

use std::collections::BTreeMap;

use mygearpanel_core::{KeyboardLayout, KeyboardPart, PartId, PartKind, Shortcut};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;

use crate::app::Msg;
use crate::control::{ControlChange, ControlConfig, WheelAction};
use crate::devices::DeviceView;
use crate::key_actions::{KeyAction, KeyFunction, KeyPress, Modifier, code_of, key_parts};
use crate::key_editor::{ActionKind, KeyEditor, KeysMsg};
use crate::keyboard_page::part_label;
use crate::keys_page::{KeyOption, KeyRow, KeysView, NothingPicked, PickedKey, PickedPress};
use crate::macro_line::MacroLine;
use crate::macros::{Macro, MacroReplay, PlayMode};

/// How many functions of the wheel or of a key stand in one row.
const WHEEL_COLUMNS: usize = 4;
const MEDIA_COLUMNS: usize = 3;
const KEYBOARD_COLUMNS: usize = 2;

/// The kinds of work that a key can get, in the order of the page.
const KINDS: [ActionKind; 6] = [
    ActionKind::Usual,
    ActionKind::Press,
    ActionKind::Macro,
    ActionKind::Media,
    ActionKind::Keyboard,
    ActionKind::Nothing,
];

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
        // The tallest options of a key are among these.
        let tallest = [ActionKind::Press, ActionKind::Macro, ActionKind::Keyboard]
            .map(|kind| self.key_rows(PartId(0), kind, self.can_lock()));
        KeysView {
            can_change: self.device.connection.is_some(),
            is_recording: self.is_recording,
            marked: changed.map(|part| part.id).collect(),
            help: self.strings.keys_hint.to_owned(),
            nothing_picked: NothingPicked::Line(self.strings.pick_a_key),
            layer: None,
            faces: BTreeMap::new(),
            picked: picked.map(|part| self.picked(part)),
            tallest: tallest.into(),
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
        let lock = KeyAction::Function(KeyFunction::ShortcutLock);
        self.can_lock() && self.control.action_of(self.layout, part) == Some(lock)
    }

    /// Returns what is told of the picked `part`.
    fn picked(&self, part: &KeyboardPart) -> PickedKey {
        let names = vec![part_label(part.label, self.strings).to_owned()];
        // Fn can be picked to read why it cannot be changed.
        if part.kind == PartKind::Fixed {
            return PickedKey {
                names,
                work: String::new(),
                sign: None,
                is_pressing: None,
                rows: vec![KeyRow::Note(self.strings.key_is_fixed)],
            };
        }
        let is_wheel = self.is_wheel(part.id);
        if is_wheel && !self.editor.is_pressing() {
            return PickedKey {
                names,
                // The chosen button says what it does.
                work: String::new(),
                sign: None,
                is_pressing: Some(false),
                rows: vec![self.wheel_row()],
            };
        }
        let own = self.control.keys.get(&part.id).copied();
        let opened = self.editor.opened();
        let kind = opened.unwrap_or_else(|| kind_of(own));
        PickedKey {
            names,
            work: self.work_name(part.id),
            sign: self.work_glyph(part.id),
            is_pressing: is_wheel.then_some(true),
            rows: self.key_rows(part.id, kind, self.is_lock(part.id)),
        }
    }

    /// Returns what turning the wheel can do. The names do not fit in one
    /// row.
    fn wheel_row(&self) -> KeyRow {
        let options = WheelAction::ALL.map(|action| KeyOption {
            name: wheel_action_name(action, self.strings),
            icon: None,
            is_chosen: self.control.wheel == action,
            msg: self.change(ControlChange::Wheel(action)),
        });
        KeyRow::Buttons {
            options: options.into(),
            columns: WHEEL_COLUMNS,
        }
    }

    /// Returns the kinds of work for `part`, with `kind` chosen, and the
    /// options it has.
    fn key_rows(&self, part: PartId, kind: ActionKind, is_lock: bool) -> Vec<KeyRow> {
        let kinds = KINDS.map(|kind| {
            let msg = match kind {
                ActionKind::Usual => self.change_key(part, None),
                ActionKind::Press => Msg::Keys(KeysMsg::Choose(true)),
                ActionKind::Macro => self.change_key(part, Some(KeyAction::Macro)),
                ActionKind::Media | ActionKind::Mouse | ActionKind::Keyboard => {
                    Msg::Keys(KeysMsg::Open(kind))
                }
                ActionKind::Nothing => self.change_key(part, Some(KeyAction::Nothing)),
            };
            (kind, msg)
        });
        let kinds = KeyRow::Kinds {
            kinds: kinds.into(),
            chosen: Some(kind),
        };
        let options = match kind {
            ActionKind::Press => Some(self.press_row(part)),
            ActionKind::Macro => Some(self.macro_row(part)),
            ActionKind::Media => Some(self.functions(part, &KeyFunction::MEDIA, MEDIA_COLUMNS)),
            ActionKind::Keyboard => {
                Some(self.functions(part, &KeyFunction::KEYBOARD, KEYBOARD_COLUMNS))
            }
            // It has no work of a mouse.
            ActionKind::Usual | ActionKind::Mouse | ActionKind::Nothing => None,
        };
        let has_lock = is_lock && matches!(kind, ActionKind::Usual | ActionKind::Keyboard);
        let lock = has_lock.then(|| self.lock_row());
        [Some(kinds), options, lock].into_iter().flatten().collect()
    }

    /// Returns the sign beside what `part` does now.
    fn work_glyph(&self, part: PartId) -> Option<Glyph> {
        Some(match self.control.action_of(self.layout, part)? {
            KeyAction::Press(_) => Glyph::SHORTCUT,
            KeyAction::Function(KeyFunction::ShortcutLock) if !self.can_lock() => Glyph::CROSS,
            KeyAction::Function(function) => function_glyph(function),
            KeyAction::Nothing => Glyph::CROSS,
            KeyAction::Macro => Glyph::RECORD,
        })
    }

    /// Returns what `part` does now, in words.
    fn work_name(&self, part: PartId) -> String {
        let strings = self.strings;
        match self.control.action_of(self.layout, part) {
            Some(KeyAction::Press(press)) => press.name(self.layout),
            Some(KeyAction::Function(KeyFunction::ShortcutLock)) if !self.can_lock() => {
                strings.wheel_nothing.to_owned()
            }
            Some(KeyAction::Function(function)) => function_name(function, strings).to_owned(),
            Some(KeyAction::Nothing) => strings.wheel_nothing.to_owned(),
            Some(KeyAction::Macro) => strings.key_macro.to_owned(),
            None if self.layout.is_silent(part) => strings.wheel_nothing.to_owned(),
            None => strings.key_as_usual.to_owned(),
        }
    }

    /// Returns those of `functions` that work on the keyboard, for `part`.
    fn functions(&self, part: PartId, functions: &[KeyFunction], columns: usize) -> KeyRow {
        let own = self.control.keys.get(&part);
        let works =
            |function: &&KeyFunction| **function != KeyFunction::ShortcutLock || self.can_lock();
        let options = functions.iter().filter(works).map(|&function| {
            let action = KeyAction::Function(function);
            KeyOption {
                name: function_name(function, self.strings),
                icon: Some(function_glyph(function)),
                is_chosen: own == Some(&action),
                msg: self.change_key(part, Some(action)),
            }
        });
        KeyRow::Buttons {
            options: options.collect(),
            columns,
        }
    }

    /// Returns the modifiers and the key of the shortcut of `part`.
    fn press_row(&self, part: PartId) -> KeyRow {
        let Some(&KeyAction::Press(press)) = self.control.keys.get(&part) else {
            return KeyRow::Press {
                modifiers: Vec::new(),
                key: None,
            };
        };
        let modifiers = Modifier::ALL.map(|modifier| {
            let toggled = KeyAction::Press(press.toggled(modifier));
            KeyOption {
                name: modifier.name(),
                icon: None,
                is_chosen: press.has(modifier),
                msg: self.change_key(part, Some(toggled)),
            }
        });
        KeyRow::Press {
            modifiers: modifiers.into(),
            key: Some(KeyPress::new(press.code()).name(self.layout)),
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
        let strings = self.strings;
        let played = self.control.macros.get(&part);
        let current = played.map_or_default(|played| played.mode);
        let modes = PlayMode::ALL.map(|mode| KeyOption {
            name: match mode {
                PlayMode::Once => strings.macro_once,
                PlayMode::WhileHeld => strings.macro_while_held,
                PlayMode::UntilPressed => strings.macro_until_pressed,
                PlayMode::HeldDown => strings.macro_hold,
            },
            icon: None,
            is_chosen: mode == current,
            msg: self.change(ControlChange::MacroMode(part, mode)),
        });
        let line = played.map_or_default(|played| macro_line(played, self.layout));
        let is_there = |press: &usize| line.key_of(*press).is_some();
        let press = self.editor.press().filter(is_there);
        let picked = press.map(|index| PickedPress {
            index,
            times: played.and_then(|played| played.press_times(index)),
        });
        KeyRow::Macro {
            line,
            replay: self.replay_of(part),
            picked,
            modes: modes.into(),
            modes_help: strings.macro_help,
            pauses: played.map_or_default(|played| played.pauses),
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

/// Returns the kind of what the user chose for a key, if anything.
fn kind_of(own: Option<KeyAction>) -> ActionKind {
    match own {
        None => ActionKind::Usual,
        Some(KeyAction::Press(_)) => ActionKind::Press,
        Some(KeyAction::Macro) => ActionKind::Macro,
        Some(KeyAction::Function(function)) if KeyFunction::MEDIA.contains(&function) => {
            ActionKind::Media
        }
        Some(KeyAction::Function(_)) => ActionKind::Keyboard,
        Some(KeyAction::Nothing) => ActionKind::Nothing,
    }
}

/// Returns what `recorded` presses and when, with the keys of `layout`.
fn macro_line(recorded: &Macro, layout: &KeyboardLayout) -> MacroLine {
    let presses = recorded.presses().into_iter();
    MacroLine::new(presses.map(|press| (press.code, press.time)), |&code| {
        let part = key_parts(layout).find(|part| code_of(part.id) == Some(code));
        (KeyPress::new(code).name(layout), part.map(|part| part.id))
    })
}

const fn wheel_action_name(action: WheelAction, strings: &'static Strings) -> &'static str {
    match action {
        WheelAction::KeyBrightness => strings.wheel_key_brightness,
        WheelAction::Volume => strings.wheel_volume,
        WheelAction::Tracks => strings.wheel_tracks,
        WheelAction::Scroll => strings.wheel_scroll,
        WheelAction::ScrollSideways => strings.wheel_scroll_sideways,
        WheelAction::Zoom => strings.wheel_zoom,
        WheelAction::Nothing => strings.wheel_nothing,
    }
}

const fn function_name(function: KeyFunction, strings: &'static Strings) -> &'static str {
    match function {
        KeyFunction::ShortcutLock => strings.shortcut_lock,
        KeyFunction::VolumeUp => strings.volume_up,
        KeyFunction::VolumeDown => strings.volume_down,
        KeyFunction::Mute => strings.part_mute,
        KeyFunction::PlayPause => strings.play_pause,
        KeyFunction::PreviousTrack => strings.previous_track,
        KeyFunction::NextTrack => strings.next_track,
        KeyFunction::BrighterKeys => strings.brighter_keys,
        KeyFunction::DimmerKeys => strings.dimmer_keys,
        KeyFunction::NextProfile => strings.next_profile,
    }
}

const fn function_glyph(function: KeyFunction) -> Glyph {
    match function {
        KeyFunction::ShortcutLock => Glyph::LOCK,
        KeyFunction::VolumeUp => Glyph::VOLUME_UP,
        KeyFunction::VolumeDown => Glyph::VOLUME_DOWN,
        KeyFunction::Mute => Glyph::MUTE,
        KeyFunction::PlayPause => Glyph::PLAY,
        KeyFunction::PreviousTrack => Glyph::PREVIOUS,
        KeyFunction::NextTrack => Glyph::NEXT,
        KeyFunction::BrighterKeys => Glyph::BRIGHTER,
        KeyFunction::DimmerKeys => Glyph::DIMMER,
        KeyFunction::NextProfile => Glyph::PROFILE,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::widget::MapPick;

    use super::*;
    use crate::macros::Pauses;
    use crate::sample::{SampleState, devices_in};

    const A: PartId = PartId(4);
    const FN: PartId = PartId(122);
    const LOCK: PartId = PartId(114);
    const WHEEL: PartId = PartId(137);

    /// Returns the view of the K100 with `control` and `part` picked.
    fn view_of(control: &ControlConfig, part: PartId, opened: Option<ActionKind>) -> KeysView {
        let device = devices_in(SampleState::Keyboard).remove(0);
        let layout = device.controlled_layout().unwrap();
        let index = key_parts(layout).position(|key| key.id == part);
        let mut editor = KeyEditor::default();
        editor.pick(layout, &MapPick::Part(index.unwrap()), Some);
        if let Some(kind) = opened {
            editor.show_pressing(true);
            editor.open(kind);
        }
        let keys = ControlledKeys {
            device: &device,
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
        let action = action.parse().unwrap();
        ControlConfig::default().with(ControlChange::Key(part, Some(action)))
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
    fn view_of_a_key_offers_every_kind_with_what_it_sends() {
        let picked = picked_of(&changed(A, "nothing"), A, None);

        assert_eq!((&*picked.names[0], &*picked.work), ("A", "Nothing"));
        assert_eq!(picked.is_pressing, None);
        let [KeyRow::Kinds { kinds, chosen }] = &picked.rows[..] else {
            panic!("{:?}", picked.rows);
        };
        assert_eq!(*chosen, Some(ActionKind::Nothing));
        assert!(kinds.iter().map(|(kind, _)| *kind).eq(KINDS));
        assert_eq!(change_in(&kinds[0].1), &ControlChange::Key(A, None));
        assert_eq!(kinds[1].1, Msg::Keys(KeysMsg::Choose(true)));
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
            let action = action.parse().unwrap();
            assert_eq!(change_in(&option.msg), &ControlChange::Key(A, Some(action)));
        }
    }

    #[test]
    fn view_of_an_opened_kind_shows_its_options_and_the_work_of_now() {
        let picked = picked_of(&changed(A, "mute"), A, Some(ActionKind::Keyboard));

        assert_eq!(picked.work, "Mute");
        let [
            KeyRow::Kinds { chosen, .. },
            KeyRow::Buttons { options, .. },
        ] = &picked.rows[..]
        else {
            panic!("{:?}", picked.rows);
        };
        assert_eq!(*chosen, Some(ActionKind::Keyboard));
        assert!(options.iter().all(|option| !option.is_chosen));
        assert_eq!(options.len(), KeyFunction::KEYBOARD.len());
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
        let chosen: Vec<_> = modes.iter().map(|mode| mode.is_chosen).collect();
        assert_eq!(chosen, [false, false, true, false]);
        let once = ControlChange::MacroMode(A, PlayMode::Once);
        assert_eq!(change_in(&modes[0].msg), &once);
        assert_eq!(*pauses, Pauses::Recorded);
    }

    #[test]
    fn view_of_fn_only_says_that_it_cannot_be_changed() {
        let picked = picked_of(&ControlConfig::default(), FN, None);

        let note = Language::English.strings().key_is_fixed;
        assert_eq!(picked.rows, [KeyRow::Note(note)]);
    }

    #[test]
    fn view_of_the_wheel_is_about_turning_or_pressing_it() {
        let control = ControlConfig::default();
        let turning = picked_of(&control, WHEEL, None);
        let pressing = picked_of(&control, WHEEL, Some(ActionKind::Usual));

        assert_eq!(turning.is_pressing, Some(false));
        let [KeyRow::Buttons { options, .. }] = &turning.rows[..] else {
            panic!("{:?}", turning.rows);
        };
        assert_eq!(options.iter().filter(|option| option.is_chosen).count(), 1);
        assert_eq!(pressing.is_pressing, Some(true));
        assert!(matches!(pressing.rows[..], [KeyRow::Kinds { .. }]));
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
