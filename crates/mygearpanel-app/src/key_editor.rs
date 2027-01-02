//! Which key the user changes on the drawing of a keyboard.

use mygearpanel_core::{KeyLayer, KeyWorkKind, KeyboardLayout, PartId};
use mygearpanel_ui::widget::MapPick;

use crate::key_actions::key_parts;
use crate::macros::{Pauses, PlayMode, PressChange};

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
    /// A button or the wheel of a mouse.
    Mouse,
    /// A function for the keyboard itself.
    Keyboard,
    /// Nothing.
    Nothing,
}

impl From<KeyWorkKind> for ActionKind {
    fn from(kind: KeyWorkKind) -> Self {
        match kind {
            KeyWorkKind::Press => Self::Press,
            KeyWorkKind::Macro => Self::Macro,
            KeyWorkKind::Media => Self::Media,
            KeyWorkKind::Mouse => Self::Mouse,
            KeyWorkKind::Keyboard => Self::Keyboard,
            KeyWorkKind::Nothing => Self::Nothing,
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
    /// Shows what the keys do on this layer.
    ShowLayer(KeyLayer),
    /// Shows this pair of keys on its own tab.
    OpenPair([PartId; 2]),
    /// Shows what pressing the wheel does (`true`), or what turning it does.
    ShowPressing(bool),
    /// Starts (`true`) or gives up choosing the key to press.
    Choose(bool),
    /// Starts recording the macro of the key being changed.
    Record,
    /// Ends the recording.
    StopRecording,
    /// Replays the macro of the key being changed on the page. It presses nothing.
    Play,
    /// Picks a press of that macro to correct it, counted from 0, or lets go of it.
    PickPress(Option<usize>),
    /// Corrects the picked press.
    ChangePress(PressChange),
    /// Chooses how that macro plays.
    SetMode(PlayMode),
    /// Chooses the pauses of that macro.
    SetPauses(Pauses),
    /// Stores that macro in the keyboard.
    SaveMacro,
    /// Finishes the change of the macros in the keyboard that broke off.
    FinishMacros,
    /// Asks (`true`) before all macros are removed from the keyboard, or takes the question
    /// back.
    AskRemoveMacros(bool),
    /// Removes them all, whoever stored them: the answer to that question.
    RemoveAllMacros,
    /// Reads the macros in the keyboard again.
    ReadMacrosAgain,
}

/// The key being changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyEditor {
    part: Option<PartId>,
    cursor: Option<usize>,
    /// The layer in view, of a keyboard that has more than one.
    layer: KeyLayer,
    /// Whether the next click says which key it presses.
    is_choosing: bool,
    /// Whether the last click while choosing was on no key that can be pressed.
    has_missed: bool,
    /// The kind of work whose options are shown before one is chosen.
    opened: Option<ActionKind>,
    /// Whether the page shows what pressing the wheel does.
    is_pressing: bool,
    /// The press of its macro that is corrected.
    press: Option<usize>,
}

impl KeyEditor {
    /// Returns the key being changed.
    #[must_use]
    pub const fn part(&self) -> Option<PartId> {
        self.part
    }

    /// Returns the layer in view.
    #[must_use]
    pub const fn layer(&self) -> KeyLayer {
        self.layer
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

    /// Returns the press of the macro of the key that is corrected, counted from 0.
    #[must_use]
    pub const fn press(&self) -> Option<usize> {
        self.press
    }

    /// Picks the `press` to correct, or lets go of it.
    pub const fn pick_press(&mut self, press: Option<usize>) {
        self.press = press;
    }

    /// Shows the options of `kind`.
    pub const fn open(&mut self, kind: ActionKind) {
        self.choose(false);
        self.opened = Some(kind);
    }

    /// Shows what all the keys do on `layer`: no key is picked.
    pub const fn show_layer(&mut self, layer: KeyLayer) {
        self.part = None;
        self.choose(false);
        self.layer = layer;
    }

    /// Picks the key `part` of `layout` on `layer`, from another page.
    pub(crate) fn show_key(&mut self, layout: &KeyboardLayout, layer: KeyLayer, part: PartId) {
        if let Some(index) = key_parts(layout).position(|key| key.id == part) {
            *self = Self {
                part: Some(part),
                cursor: Some(index),
                layer,
                ..Self::default()
            };
        }
    }

    /// Shows what pressing the wheel does, or what turning it does.
    pub const fn show_pressing(&mut self, is_pressing: bool) {
        self.choose(false);
        self.is_pressing = is_pressing;
    }

    /// Starts or gives up choosing the key to press. The options of another
    /// kind of work are closed, and no press of a macro is picked any more.
    pub const fn choose(&mut self, is_choosing: bool) {
        self.has_missed = false;
        self.opened = None;
        self.press = None;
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
        self.choose(false);
        self.is_pressing = false;
        // A second click drops the key.
        self.part = (self.part != Some(picked)).then_some(picked);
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
        editor.pick(&LAYOUT, &click(6), code_of);

        assert_eq!(editor.opened(), None);
        assert!(!editor.is_pressing());
        editor.choose(true);
        assert_eq!(editor.opened(), Some(ActionKind::Press));
    }

    #[test]
    fn key_editor_lets_go_of_the_picked_press_with_its_key_and_its_kind_of_work() {
        let away: [fn(&mut KeyEditor); 5] = [
            |editor| _ = editor.pick(&LAYOUT, &click(6), code_of),
            |editor| _ = editor.pick(&LAYOUT, &MapPick::Clear, code_of),
            |editor| editor.open(ActionKind::Media),
            |editor| editor.choose(false),
            |editor| editor.show_layer(KeyLayer::WithFn),
        ];
        for go in away {
            let mut editor = KeyEditor::default();
            editor.pick(&LAYOUT, &click(131), code_of);
            editor.pick_press(Some(2));
            assert_eq!(editor.press(), Some(2));

            go(&mut editor);

            assert_eq!(editor.press(), None);
        }
    }

    #[test]
    fn key_editor_drops_the_picked_key_with_a_second_click() {
        let MapPick::Part(index) = click(137) else {
            unreachable!();
        };
        let slipped = MapPick::Frame {
            start: Some(index),
            parts: vec![index, 0],
        };
        for second in [click(137), slipped] {
            let mut editor = KeyEditor::default();
            editor.pick(&LAYOUT, &click(137), code_of);
            editor.show_pressing(true);
            editor.open(ActionKind::Macro);
            editor.pick_press(Some(2));

            assert_eq!(editor.pick(&LAYOUT, &second, code_of), None);

            let dropped = KeyEditor {
                cursor: Some(index),
                ..KeyEditor::default()
            };
            assert_eq!(editor, dropped);
        }
        // While a key to press is chosen it is one like any other.
        let mut editor = KeyEditor::default();
        editor.pick(&LAYOUT, &click(6), code_of);
        editor.choose(true);
        let chosen = editor.pick(&LAYOUT, &click(6), code_of);
        assert_eq!(chosen, Some((PartId(6), 0x43)));
        assert_eq!(editor.part(), Some(PartId(6)));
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
