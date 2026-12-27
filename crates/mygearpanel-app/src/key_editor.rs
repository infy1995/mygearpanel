//! Which key the user changes on the drawing of a keyboard.

use mygearpanel_core::{KeyboardLayout, PartId};
use mygearpanel_ui::widget::MapPick;

use crate::key_actions::{KeyAction, KeyFunction, key_parts};

/// The kinds of work a key can do. Some need one more choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    /// Its own work.
    Usual,
    /// Another key or a shortcut.
    Press,
    /// The macro recorded for it.
    Macro,
    /// A function for the sound or the music.
    Media,
    /// A function for the keyboard itself.
    Keyboard,
    /// Nothing.
    Nothing,
}

impl ActionKind {
    /// Every kind in the order of the page.
    pub const ALL: [Self; 6] = [
        Self::Usual,
        Self::Press,
        Self::Macro,
        Self::Media,
        Self::Keyboard,
        Self::Nothing,
    ];

    /// Returns the kind of what the user chose for a key, if anything.
    #[must_use]
    pub fn of(own: Option<KeyAction>) -> Self {
        match own {
            None => Self::Usual,
            Some(KeyAction::Press(_)) => Self::Press,
            Some(KeyAction::Macro) => Self::Macro,
            Some(KeyAction::Function(function)) if KeyFunction::MEDIA.contains(&function) => {
                Self::Media
            }
            Some(KeyAction::Function(_)) => Self::Keyboard,
            Some(KeyAction::Nothing) => Self::Nothing,
        }
    }
}

/// Something the user did on the drawing of the keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeysMsg {
    /// Picked something on the drawing.
    Pick(MapPick),
    /// Shows the options of a kind of work. The key keeps its work until one
    /// of them is chosen.
    Open(ActionKind),
    /// Shows what pressing the wheel does (`true`), or what turning it does.
    ShowPressing(bool),
    /// Starts (`true`) or gives up choosing the key to press.
    Choose(bool),
    /// Starts recording the macro of the key being changed.
    Record,
    /// Ends the recording.
    StopRecording,
}

/// The key being changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyEditor {
    part: Option<PartId>,
    cursor: Option<usize>,
    /// Whether the next click says which key it presses.
    is_choosing: bool,
    /// Whether the last click while choosing was on no key that can be pressed.
    has_missed: bool,
    /// The kind of work whose options are shown before one is chosen.
    opened: Option<ActionKind>,
    /// Whether the page shows what pressing the wheel does.
    is_pressing: bool,
}

impl KeyEditor {
    /// Returns the key being changed.
    #[must_use]
    pub const fn part(&self) -> Option<PartId> {
        self.part
    }

    /// Returns where the arrow keys are on the drawing.
    #[must_use]
    pub const fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Returns whether the next click says which key it presses.
    #[must_use]
    pub const fn is_choosing(&self) -> bool {
        self.is_choosing
    }

    /// Returns whether the key clicked last cannot be chosen.
    #[must_use]
    pub const fn has_missed(&self) -> bool {
        self.has_missed
    }

    /// Returns the kind of work whose options are shown in place of that of the
    /// key, if the user opened one.
    #[must_use]
    pub const fn opened(&self) -> Option<ActionKind> {
        if self.is_choosing {
            return Some(ActionKind::Press);
        }
        self.opened
    }

    /// Returns whether the page shows what pressing the wheel does.
    #[must_use]
    pub const fn is_pressing(&self) -> bool {
        self.is_pressing
    }

    /// Shows the options of `kind`.
    pub const fn open(&mut self, kind: ActionKind) {
        self.choose(false);
        self.opened = Some(kind);
    }

    /// Shows what pressing the wheel does, or what turning it does.
    pub const fn show_pressing(&mut self, is_pressing: bool) {
        self.choose(false);
        self.is_pressing = is_pressing;
    }

    /// Starts or gives up choosing the key to press. The options of another
    /// kind of work are closed.
    pub const fn choose(&mut self, is_choosing: bool) {
        self.has_missed = false;
        self.opened = None;
        self.is_choosing = is_choosing && self.part.is_some();
    }

    /// Follows the user on the drawing of `layout`. Returns the key being
    /// changed and what it shall press, once chosen: what `key_of` makes of the
    /// chosen part, or `None` if that cannot be pressed.
    pub fn pick<Key>(
        &mut self,
        layout: &KeyboardLayout,
        pick: &MapPick,
        key_of: impl FnOnce(PartId) -> Option<Key>,
    ) -> Option<(PartId, Key)> {
        let index = match pick {
            // One key at a time: a frame is a click that slipped.
            MapPick::Part(index)
            | MapPick::Frame {
                start: Some(index), ..
            } => *index,
            MapPick::Frame { start: None, .. } => return None,
            MapPick::Cursor(index) => {
                self.cursor = Some(*index);
                return None;
            }
            MapPick::Clear => {
                if !self.is_choosing {
                    self.part = None;
                }
                self.choose(false);
                return None;
            }
        };
        let picked = key_parts(layout).nth(index)?.id;
        self.cursor = Some(index);
        if self.is_choosing {
            let chosen = self.part.zip(key_of(picked));
            self.has_missed = chosen.is_none();
            self.is_choosing = self.has_missed;
            return chosen;
        }
        if self.part != Some(picked) {
            self.choose(false);
            self.is_pressing = false;
        }
        self.part = Some(picked);
        None
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::K100_LAYOUT as LAYOUT;

    use super::*;
    use crate::key_actions::code_of;

    fn click(id: u8) -> MapPick {
        let index = key_parts(&LAYOUT).position(|part| part.id == PartId(id));
        MapPick::Part(index.unwrap())
    }

    #[test]
    fn key_editor_chooses_the_key_to_press_with_the_next_click() {
        let mut editor = KeyEditor::default();
        editor.choose(true);
        assert!(!editor.is_choosing(), "there is no key to change yet");

        assert_eq!(editor.pick(&LAYOUT, &click(131), code_of), None);
        editor.choose(true);
        // The wheel is no key of Windows.
        assert_eq!(editor.pick(&LAYOUT, &click(137), code_of), None);
        assert!(editor.is_choosing());
        assert!(editor.has_missed());
        let chosen = editor.pick(&LAYOUT, &click(6), code_of);

        assert_eq!(chosen, Some((PartId(131), 0x43)));
        assert_eq!(editor.part(), Some(PartId(131)));
        assert!(!editor.is_choosing());
        assert!(!editor.has_missed());
    }

    #[test]
    fn key_editor_shows_an_opened_kind_until_another_key_is_picked() {
        let mut editor = KeyEditor::default();
        editor.pick(&LAYOUT, &click(137), code_of);
        editor.show_pressing(true);
        assert_eq!(editor.opened(), None);

        editor.open(ActionKind::Keyboard);
        assert_eq!(editor.opened(), Some(ActionKind::Keyboard));
        editor.pick(&LAYOUT, &click(137), code_of);
        assert!(editor.is_pressing(), "the same key again changes nothing");
        assert_eq!(editor.opened(), Some(ActionKind::Keyboard));
        editor.pick(&LAYOUT, &click(6), code_of);

        assert_eq!(editor.opened(), None);
        assert!(!editor.is_pressing());
        editor.choose(true);
        assert_eq!(editor.opened(), Some(ActionKind::Press));
    }

    #[test]
    fn key_editor_escape_gives_up_choosing_first() {
        let mut editor = KeyEditor::default();
        editor.pick(&LAYOUT, &click(131), code_of);
        editor.choose(true);

        editor.pick(&LAYOUT, &MapPick::Clear, code_of);
        assert_eq!(
            (editor.part(), editor.is_choosing()),
            (Some(PartId(131)), false)
        );
        editor.pick(&LAYOUT, &MapPick::Clear, code_of);
        assert_eq!(editor.part(), None);
    }
}
