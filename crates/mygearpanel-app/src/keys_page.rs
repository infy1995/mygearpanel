//! The tab with what the keys and the control wheel of a keyboard do.
//!
//! It draws a [`KeysView`] and does not know who keeps what the keys do. The
//! drawing is the menu: the card below it shows only what belongs to the part
//! picked there. It is always as tall as its tallest content.

use std::collections::BTreeSet;

use mygearpanel_core::{KeyboardLayout, KeyboardPart, PartId, PartLabel, PartName};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::canvas::TextAlign;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{Button, Card, Choices, HelpButton, Label, Switch, Tile, Tiles};
use mygearpanel_ui::{Element, Length, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::devices::DeviceView;
use crate::key_actions::key_parts;
use crate::key_editor::{ActionKind, KeyEditor, KeysMsg};
use crate::keyboard_page::{
    PickingMap, TabState, button_when, keyboard_map, map_part, tab_section,
};
use crate::setting_rows::{named_row, short_row, titled_row};

/// What the tab shows of the keys. Whoever keeps what they do makes one, so
/// that the tab is the same for every keyboard.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeysView {
    /// Whether the keyboard takes a change now.
    pub can_change: bool,
    /// Whether a macro is being recorded. Then only its end can be chosen.
    pub is_recording: bool,
    /// The parts with a dot: those with work of their own.
    pub marked: BTreeSet<PartId>,
    /// What is told of the picked part.
    pub picked: Option<PickedKey>,
    /// The rows of the tallest cards, which always have room.
    pub tallest: Vec<Vec<KeyRow>>,
}

/// What the tab tells of the picked part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PickedKey {
    /// Its name.
    pub name: String,
    /// What it does now, in words; empty if the rows say it.
    pub work: String,
    /// For a wheel, whether this is about pressing it (`true`) or turning it.
    pub is_pressing: Option<bool>,
    /// What can be chosen for it, from top to bottom.
    pub rows: Vec<KeyRow>,
}

/// One group of choices for the picked part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum KeyRow {
    /// A line that says why there is no choice.
    Note(&'static str),
    /// The kinds of work, each with what it sends.
    Kinds {
        /// Those that can be chosen, from left to right.
        kinds: Vec<(ActionKind, Msg)>,
        /// The one whose options are below.
        chosen: ActionKind,
    },
    /// Buttons of which one is chosen, in rows of `columns`.
    Buttons {
        /// The buttons.
        options: Vec<KeyOption>,
        /// How many stand in one row.
        columns: usize,
    },
    /// The shortcut that is pressed.
    Press {
        /// What can be held with the key; empty while there is none to hold it
        /// with.
        modifiers: Vec<KeyOption>,
        /// The name of the key, once it is chosen.
        key: Option<String>,
    },
    /// The macro that is played.
    Macro {
        /// The names of its keys; empty before it is recorded.
        keys: String,
        /// How long it plays.
        modes: Vec<KeyOption>,
        /// Whether it keeps its recorded pauses.
        pauses: KeyOption,
    },
    /// The shortcuts that the lock on this key is for.
    LockedShortcuts(Vec<KeyOption>),
}

/// One choice for the picked part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeyOption {
    /// Its name.
    pub name: &'static str,
    /// Its sign, if a common one exists.
    pub icon: Option<Glyph>,
    /// Whether it is chosen now.
    pub is_chosen: bool,
    /// What a click on it sends.
    pub msg: Msg,
}

/// Returns the tab with the `keys` of the keyboard `view`. `editor` says where
/// the user is on their drawing, `layout`.
pub(crate) fn keys_tab(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    keys: &KeysView,
    editor: &KeyEditor,
    state: TabState<'_>,
    strings: &'static Strings,
) -> Element<Msg> {
    let page = KeysPage {
        layout,
        keys,
        editor,
        help: state.help,
        strings,
    };
    let cards = [page.drawing_card(), page.key_card()];
    tab_section(view, cards, state, strings)
}

/// Everything the cards of the tab are made from.
#[derive(Clone, Copy)]
struct KeysPage<'a> {
    layout: &'static KeyboardLayout,
    keys: &'a KeysView,
    editor: &'a KeyEditor,
    help: Option<HelpTopic>,
    strings: &'static Strings,
}

impl KeysPage<'_> {
    /// Returns whether something can be chosen.
    const fn is_enabled(&self) -> bool {
        self.keys.can_change && !self.keys.is_recording
    }

    /// Returns the card with the drawing of the keys.
    fn drawing_card(&self) -> Element<Msg> {
        let editor = self.editor;
        // The ring is no key: here the wheel is as large as with it.
        let mut all = self.layout.parts();
        let ring = all.find(|part| part.label == PartLabel::Named(PartName::WheelRing));
        let parts = key_parts(self.layout)
            .map(|part| {
                let is_wheel = self.layout.wheel_button == Some(part.id);
                let place = ring
                    .filter(|_| is_wheel)
                    .map_or(part.place, |ring| ring.place);
                map_part(&KeyboardPart { place, ..*part }, self.strings)
                    .marked(self.keys.marked.contains(&part.id))
                    .selected(editor.part() == Some(part.id))
            })
            .collect();
        let map = PickingMap {
            map: keyboard_map(self.layout, parts),
            cursor: editor.cursor(),
            has_pick: editor.part().is_some(),
            enabled: self.is_enabled(),
        };
        let map = map.view("keys", |pick| Msg::Keys(KeysMsg::Pick(pick)));
        Card::new().child(map).into()
    }

    /// Returns the card with what the picked part does.
    fn key_card(&self) -> Element<Msg> {
        let picked = self.keys.picked.as_ref();
        let shown = picked.map_or_else(
            || self.nothing_picked(),
            |picked| {
                let title = self.title_row(&picked.name, &picked.work, picked.is_pressing);
                self.card_body(title, &picked.rows)
            },
        );
        let tallest = self.keys.tallest.iter();
        let others = tallest.map(|rows| self.card_body(self.title_row("", "", None), rows));
        Card::new().child(shown.room_for(others.collect())).into()
    }

    fn card_body(&self, title: Element<Msg>, rows: &[KeyRow]) -> Element<Msg> {
        let mut all = vec![title];
        all.extend(rows.iter().flat_map(|row| self.elements_of(row)));
        Element::column(all).spacing(Space::M)
    }

    /// Returns the line that says what can be picked.
    fn nothing_picked(&self) -> Element<Msg> {
        titled_row(vec![
            Element::spacer(),
            Label::new(self.strings.pick_a_key)
                .role(TextRole::Muted)
                .into(),
            self.help_button(),
            Element::spacer(),
        ])
    }

    fn help_button(&self) -> Element<Msg> {
        let topic = HelpTopic::Keys;
        let is_open = self.help == Some(topic);
        HelpButton::new(self.strings.keys_hint, is_open, Msg::ToggleHelp(topic)).into()
    }

    /// Returns the line with the `name` of the picked part and its `work` of
    /// now. For a wheel it chooses between turning and pressing (`true`).
    fn title_row(&self, name: &str, work: &str, is_pressing: Option<bool>) -> Element<Msg> {
        let strings = self.strings;
        let sides = |is_pressing| {
            let sides = [
                (strings.wheel_turning, false),
                (strings.wheel_pressing, true),
            ]
            .map(|(name, side)| (name.to_owned(), Msg::Keys(KeysMsg::ShowPressing(side))));
            let sides = Choices::new(sides, usize::from(is_pressing));
            Element::from(sides.enabled(!self.keys.is_recording))
        };
        let mut row = vec![
            Label::new(name).role(TextRole::SectionTitle).into(),
            self.help_button(),
            Element::from(Label::new(work).role(TextRole::Muted).align(TextAlign::End))
                .width(Length::Fill),
        ];
        row.extend(is_pressing.map(sides));
        titled_row(row).room_for(vec![sides(false)])
    }

    /// Returns the lines of `row`.
    fn elements_of(&self, row: &KeyRow) -> Vec<Element<Msg>> {
        match row {
            KeyRow::Note(text) => vec![Label::new(*text).into()],
            KeyRow::Kinds { kinds, chosen } => vec![self.kind_tiles(kinds, *chosen)],
            KeyRow::Buttons { options, columns } => {
                let rows = options.chunks(*columns);
                let rows = rows.map(|options| self.choices(options)).collect();
                vec![Element::column(rows).spacing(Space::S)]
            }
            KeyRow::Press { modifiers, key } => self.press_lines(modifiers, key.as_deref()),
            KeyRow::Macro {
                keys,
                modes,
                pauses,
            } => vec![
                self.recording_line(keys),
                named_row(self.strings.macro_playback, self.choices(modes)),
                short_row(self.switch(pauses)),
            ],
            KeyRow::LockedShortcuts(shortcuts) => vec![self.locked_shortcuts(shortcuts)],
        }
    }

    /// Returns `options` side by side, of which one is chosen.
    fn choices(&self, options: &[KeyOption]) -> Element<Msg> {
        let selected = options.iter().position(|option| option.is_chosen);
        let names = options
            .iter()
            .map(|option| (option.name.to_owned(), option.msg.clone()));
        Choices::new(names, selected.unwrap_or(usize::MAX))
            .icons(options.iter().filter_map(|option| option.icon))
            .enabled(self.is_enabled())
            .into()
    }

    fn switch(&self, option: &KeyOption) -> Switch<Msg> {
        let switch = Switch::new(option.name, option.is_chosen);
        if self.is_enabled() {
            switch.on_toggle(option.msg.clone())
        } else {
            switch
        }
    }

    /// Returns one tile for each of `kinds`, with `chosen` filled.
    fn kind_tiles(&self, kinds: &[(ActionKind, Msg)], chosen: ActionKind) -> Element<Msg> {
        let strings = self.strings;
        let tiles = kinds.iter().map(|(kind, msg)| {
            let (icon, name) = match kind {
                ActionKind::Usual => (Glyph::UNDO, strings.key_default),
                ActionKind::Press => (Glyph::SHORTCUT, strings.key_or_shortcut),
                ActionKind::Macro => (Glyph::RECORD, strings.key_macro),
                ActionKind::Media => (Glyph::MUSIC, strings.key_media),
                ActionKind::Keyboard => (Glyph::KEYBOARD, strings.key_keyboard),
                ActionKind::Nothing => (Glyph::CROSS, strings.wheel_nothing),
            };
            (Tile::new(icon, name), msg.clone())
        });
        let chosen = kinds.iter().position(|(kind, _)| *kind == chosen);
        Tiles::new(tiles, kinds.len(), chosen.unwrap_or(usize::MAX))
            .enabled(self.is_enabled())
            .into()
    }

    /// Returns the lines with the `modifiers` and the `key` of a shortcut, and
    /// what to do while its key is chosen.
    fn press_lines(&self, modifiers: &[KeyOption], key: Option<&str>) -> Vec<Element<Msg>> {
        let strings = self.strings;
        let editor = self.editor;
        let mut lines = Vec::new();
        if !modifiers.is_empty() {
            let modifiers = modifiers.iter().map(|option| {
                let button = if option.is_chosen {
                    Button::primary(option.name)
                } else {
                    Button::secondary(option.name)
                };
                if self.is_enabled() {
                    button.on_click(option.msg.clone())
                } else {
                    button
                }
                .into()
            });
            let modifiers = Element::row(modifiers.collect()).spacing(Space::S);
            lines.push(named_row(strings.press_modifiers, modifiers));
        }
        let name = key.map(|name| Label::new(name).role(TextRole::SectionTitle).into());
        let mut key: Vec<Element<Msg>> = name.into_iter().collect();
        key.push(if editor.is_choosing() {
            button_when(true, strings.cancel, Msg::Keys(KeysMsg::Choose(false)))
        } else {
            let msg = Msg::Keys(KeysMsg::Choose(true));
            button_when(self.is_enabled(), strings.choose_key, msg)
        });
        let key = Element::row(key).spacing(Space::M);
        lines.push(named_row(strings.press_key, key));
        if editor.is_choosing() {
            let hint = if editor.has_missed() {
                strings.key_cannot_be_chosen
            } else {
                strings.choose_key_hint
            };
            lines.push(Label::new(hint).into());
        }
        lines
    }

    /// Returns the line with the `keys` of a macro that records them again.
    fn recording_line(&self, keys: &str) -> Element<Msg> {
        let strings = self.strings;
        let keys = if self.keys.is_recording {
            strings.recording_hint
        } else if keys.is_empty() {
            strings.macro_is_empty
        } else {
            keys
        };
        let button = if self.keys.is_recording {
            Button::primary(strings.stop_recording)
                .icon(Glyph::STOP)
                .on_click(Msg::Keys(KeysMsg::StopRecording))
        } else {
            let button = Button::secondary(strings.record).icon(Glyph::RECORD);
            if self.is_enabled() {
                button.on_click(Msg::Keys(KeysMsg::Record))
            } else {
                button
            }
        };
        let recording = Element::row(vec![
            Element::from(Label::new(keys)).width(Length::Fill),
            button.into(),
        ])
        .spacing(Space::M)
        .width(Length::Fill);
        short_row(named_row(strings.macro_recording, recording))
    }

    /// Returns the switches for the `shortcuts` that the lock is for.
    fn locked_shortcuts(&self, shortcuts: &[KeyOption]) -> Element<Msg> {
        let strings = self.strings;
        let rows = shortcuts.chunks(2).map(|shortcuts| {
            let switches = shortcuts.iter();
            let switches =
                switches.map(|shortcut| Element::from(self.switch(shortcut)).width(Length::Fill));
            Element::row(switches.collect())
                .spacing(Space::Xl)
                .width(Length::Fill)
        });
        let topic = HelpTopic::ShortcutLock;
        let help = HelpButton::new(
            strings.shortcut_lock_hint,
            self.help == Some(topic),
            Msg::ToggleHelp(topic),
        );
        let title = titled_row(vec![
            Label::new(strings.shortcut_lock_what)
                .role(TextRole::SectionTitle)
                .into(),
            help.into(),
        ]);
        let mut parts = vec![title];
        parts.extend(rows);
        Element::column(parts)
            .spacing(Space::Xs)
            .key(strings.shortcut_lock_what)
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::canvas::DrawCall;
    use mygearpanel_ui::theme::Theme;
    use mygearpanel_ui::{Program, RecordingCanvas, Size};

    use super::*;
    use crate::sample::{SampleState, devices_in};

    #[test]
    fn tab_shows_only_the_kinds_and_options_of_the_view() {
        let option = |name| KeyOption {
            name,
            icon: None,
            is_chosen: false,
            msg: Msg::Keys(KeysMsg::StopRecording),
        };
        let kinds = [ActionKind::Usual, ActionKind::Media];
        let rows = vec![
            KeyRow::Kinds {
                kinds: kinds
                    .map(|kind| (kind, Msg::Keys(KeysMsg::Open(kind))))
                    .into(),
                chosen: ActionKind::Media,
            },
            KeyRow::Buttons {
                options: vec![option("one"), option("two")],
                columns: 1,
            },
        ];
        let keys = KeysView {
            can_change: true,
            is_recording: false,
            marked: BTreeSet::new(),
            picked: Some(PickedKey {
                name: "Fn + G".to_owned(),
                work: "work of now".to_owned(),
                is_pressing: None,
                rows,
            }),
            tallest: Vec::new(),
        };
        let strings = Language::English.strings();

        let show = move |(): &()| {
            // Any keyboard with a drawing will do.
            let device = devices_in(SampleState::Keyboard).remove(0);
            let state = TabState {
                app_runs: false,
                help: None,
                pick: None,
                last_colors: &[],
            };
            let layout = &mygearpanel_devices::ALU104_LAYOUT;
            keys_tab(
                &device,
                layout,
                &keys,
                &KeyEditor::default(),
                state,
                strings,
            )
        };
        let mut program = Program::new((), |(), _: Msg| {}, show, Theme::dark());
        let mut canvas = RecordingCanvas::new();
        program.resize(Size::new(1200.0, 900.0), &mut canvas);
        program.paint(&mut canvas);

        let texts: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Text { text, .. } => Some(&**text),
                _ => None,
            })
            .collect();
        for shown in [
            "Fn + G",
            "work of now",
            strings.key_default,
            strings.key_media,
            "one",
            "two",
        ] {
            assert!(texts.contains(&shown), "{shown}: {texts:?}");
        }
        for hidden in [
            strings.key_macro,
            strings.wheel_nothing,
            strings.wheel_pressing,
        ] {
            assert!(!texts.contains(&hidden), "{hidden}: {texts:?}");
        }
    }
}
