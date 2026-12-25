//! Which key the user changes on the drawing of a keyboard.

use mygearpanel_core::{KeyboardLayout, PartId};
use mygearpanel_ui::widget::MapPick;

use crate::key_actions::{code_of, key_parts};

/// Something the user did on the drawing of the keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeysMsg {
    /// Picked something on the drawing.
    Pick(MapPick),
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
    /// Whether the last click while choosing was on no key of Windows.
    has_missed: bool,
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

    /// Starts or gives up choosing the key to press.
    pub const fn choose(&mut self, is_choosing: bool) {
        self.has_missed = false;
        self.is_choosing = is_choosing && self.part.is_some();
    }

    /// Follows the user on the drawing of `layout`. Returns the key being
    /// changed and the virtual-key code it shall press, once chosen.
    pub fn pick(&mut self, layout: &KeyboardLayout, pick: &MapPick) -> Option<(PartId, u16)> {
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
            let chosen = self.part.zip(code_of(picked));
            self.has_missed = chosen.is_none();
            self.is_choosing = self.has_missed;
            return chosen;
        }
        self.part = Some(picked);
        None
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::K100_LAYOUT as LAYOUT;

    use super::*;

    fn click(id: u8) -> MapPick {
        let index = key_parts(&LAYOUT).position(|part| part.id == PartId(id));
        MapPick::Part(index.unwrap())
    }

    #[test]
    fn key_editor_chooses_the_key_to_press_with_the_next_click() {
        let mut editor = KeyEditor::default();
        editor.choose(true);
        assert!(!editor.is_choosing(), "there is no key to change yet");

        assert_eq!(editor.pick(&LAYOUT, &click(131)), None);
        editor.choose(true);
        // The wheel is no key of Windows.
        assert_eq!(editor.pick(&LAYOUT, &click(137)), None);
        assert!(editor.is_choosing());
        assert!(editor.has_missed());
        let chosen = editor.pick(&LAYOUT, &click(6));

        assert_eq!(chosen, Some((PartId(131), 0x43)));
        assert_eq!(editor.part(), Some(PartId(131)));
        assert!(!editor.is_choosing());
        assert!(!editor.has_missed());
    }

    #[test]
    fn key_editor_escape_gives_up_choosing_first() {
        let mut editor = KeyEditor::default();
        editor.pick(&LAYOUT, &click(131));
        editor.choose(true);

        editor.pick(&LAYOUT, &MapPick::Clear);
        assert_eq!(
            (editor.part(), editor.is_choosing()),
            (Some(PartId(131)), false)
        );
        editor.pick(&LAYOUT, &MapPick::Clear);
        assert_eq!(editor.part(), None);
    }
}
