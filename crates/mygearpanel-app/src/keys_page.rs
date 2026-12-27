//! The tab with what the keys and the control wheel of a keyboard do.
//!
//! The drawing is the menu: the card below it shows only what belongs to the
//! part picked there. It is always as tall as its tallest content.

use mygearpanel_core::{
    KeyboardLayout, KeyboardPart, PartId, PartKind, PartLabel, PartName, Shortcut,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::canvas::TextAlign;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    Button, Card, Choices, HelpButton, Label, MapPick, Switch, Tile, Tiles,
};
use mygearpanel_ui::{Element, Length, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::control::{ControlChange, ControlConfig, WheelAction};
use crate::devices::DeviceView;
use crate::key_actions::{KeyAction, KeyFunction, KeyPress, Modifier, key_parts};
use crate::key_editor::{ActionKind, KeyEditor, KeysMsg};
use crate::keyboard_page::{
    TabState, button_when, keyboard_map, map_part, part_label, tab_section,
};
use crate::macros::{Macro, PlayMode};
use crate::setting_rows::{named_row, short_row, titled_row};

/// Most keys of a macro that the page names.
const NAMED_KEYS: usize = 8;

/// How many functions of the wheel or of a key stand in one row.
const WHEEL_COLUMNS: usize = 4;
const MEDIA_COLUMNS: usize = 3;
const KEYBOARD_COLUMNS: usize = 2;

/// What the tab shows of the keys.
#[derive(Debug, Clone, Copy)]
pub(crate) struct KeysState<'a> {
    /// The choices of the user.
    pub control: &'a ControlConfig,
    /// The key being changed.
    pub editor: &'a KeyEditor,
    /// Whether a macro is being recorded.
    pub is_recording: bool,
}

/// Returns the tab with the keys and the control wheel of a keyboard that
/// MyGearPanel controls.
pub(crate) fn keys_tab(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    keys: KeysState<'_>,
    state: TabState<'_>,
    strings: &'static Strings,
) -> Element<Msg> {
    let page = KeysPage {
        view,
        layout,
        control: keys.control,
        editor: keys.editor,
        is_recording: keys.is_recording,
        help: state.help,
        strings,
    };
    let cards = [page.drawing_card(), page.key_card()];
    tab_section(view, cards, state, strings)
}

/// Everything the cards of the tab are made from.
#[derive(Clone, Copy)]
struct KeysPage<'a> {
    view: &'a DeviceView,
    layout: &'static KeyboardLayout,
    control: &'a ControlConfig,
    editor: &'a KeyEditor,
    is_recording: bool,
    help: Option<HelpTopic>,
    strings: &'static Strings,
}

impl KeysPage<'_> {
    /// Returns whether something can be chosen. During a recording only its
    /// end can be.
    const fn is_enabled(&self) -> bool {
        self.view.connection.is_some() && !self.is_recording
    }

    fn change(&self, part: PartId, action: Option<KeyAction>) -> Msg {
        Msg::ChangeControl(self.view.key, ControlChange::Key(part, action))
    }

    /// Returns the card with the drawing of the keys, with a dot on those the
    /// user changed.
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
                    .marked(self.is_changed(part.id))
                    .selected(editor.part() == Some(part.id))
            })
            .collect();
        let enabled = self.is_enabled();
        let map = keyboard_map(self.layout, parts).enabled(enabled);
        let map = if enabled {
            let is_empty = editor.part().is_none();
            map.cursor(editor.cursor())
                .on_pick(move |pick| {
                    (pick != MapPick::Clear || !is_empty).then_some(Msg::Keys(KeysMsg::Pick(pick)))
                })
                .key("keys")
        } else {
            map.into()
        };
        Card::new().child(map).into()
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
        self.view.control.is_some_and(|can| can.shortcut_lock)
    }

    /// Returns whether `part` locks the shortcuts.
    fn is_lock(&self, part: PartId) -> bool {
        let lock = KeyAction::Function(KeyFunction::ShortcutLock);
        self.can_lock() && self.control.action_of(self.layout, part) == Some(lock)
    }

    /// Returns the card with what the picked part does.
    fn key_card(&self) -> Element<Msg> {
        let picked = key_parts(self.layout).find(|part| Some(part.id) == self.editor.part());
        let shown = picked.map_or_else(|| self.nothing_picked(), |part| self.editor_of(part));
        // The tallest options of a key are among these.
        let sample = PartId(0);
        let others = [ActionKind::Press, ActionKind::Macro, ActionKind::Keyboard]
            .map(|kind| self.key_choices(sample, kind, self.can_lock()));
        let others = others
            .into_iter()
            .map(|choices| Self::card_body(self.title_row("", String::new(), None), choices));
        Card::new().child(shown.room_for(others.collect())).into()
    }

    fn card_body(title: Element<Msg>, rest: Element<Msg>) -> Element<Msg> {
        Element::column(vec![title, rest]).spacing(Space::M)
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

    fn editor_of(&self, part: &KeyboardPart) -> Element<Msg> {
        let name = part_label(part.label, self.strings);
        // Fn can be picked to read why it cannot be changed.
        if part.kind == PartKind::Fixed {
            let title = self.title_row(name, String::new(), None);
            return Self::card_body(title, Label::new(self.strings.key_is_fixed).into());
        }
        let is_wheel = self.is_wheel(part.id);
        if is_wheel && !self.editor.is_pressing() {
            // The chosen button below says what it does.
            let title = self.title_row(name, String::new(), Some(false));
            return Self::card_body(title, self.wheel_choices());
        }
        let title = self.title_row(name, self.action_name(part.id), is_wheel.then_some(true));
        let own = self.control.keys.get(&part.id).copied();
        let kind = self.editor.kind(own);
        Self::card_body(
            title,
            self.key_choices(part.id, kind, self.is_lock(part.id)),
        )
    }

    /// Returns the line with the `name` of the picked part and what it does
    /// now. For the wheel it chooses between turning and pressing (`true`).
    fn title_row(&self, name: &str, action: String, pressing: Option<bool>) -> Element<Msg> {
        let strings = self.strings;
        let sides = |is_pressing| {
            let sides = [
                (strings.wheel_turning, false),
                (strings.wheel_pressing, true),
            ]
            .map(|(name, side)| (name.to_owned(), Msg::Keys(KeysMsg::ShowPressing(side))));
            Element::from(Choices::new(sides, usize::from(is_pressing)).enabled(!self.is_recording))
        };
        let mut row = vec![
            Label::new(name).role(TextRole::SectionTitle).into(),
            self.help_button(),
            Element::from(
                Label::new(action)
                    .role(TextRole::Muted)
                    .align(TextAlign::End),
            )
            .width(Length::Fill),
        ];
        row.extend(pressing.map(sides));
        titled_row(row).room_for(vec![sides(false)])
    }

    /// Returns what turning the wheel can do. The names do not fit in one
    /// row.
    fn wheel_choices(&self) -> Element<Msg> {
        let options = WheelAction::ALL.map(|action| {
            (
                wheel_action_name(action, self.strings),
                Msg::ChangeControl(self.view.key, ControlChange::Wheel(action)),
                self.control.wheel == action,
                None,
            )
        });
        choice_rows(&options, WHEEL_COLUMNS, self.is_enabled())
    }

    /// Returns the kinds of work for `part`, with `kind` chosen, over the
    /// options it has.
    fn key_choices(&self, part: PartId, kind: ActionKind, is_lock: bool) -> Element<Msg> {
        let strings = self.strings;
        let tiles = ActionKind::ALL.map(|kind| {
            let (icon, name, msg) = match kind {
                ActionKind::Usual => (Glyph::UNDO, strings.key_default, self.change(part, None)),
                ActionKind::Press => (
                    Glyph::SHORTCUT,
                    strings.key_or_shortcut,
                    Msg::Keys(KeysMsg::Choose(true)),
                ),
                ActionKind::Macro => (
                    Glyph::RECORD,
                    strings.key_macro,
                    self.change(part, Some(KeyAction::Macro)),
                ),
                ActionKind::Media => (
                    Glyph::MUSIC,
                    strings.key_media,
                    Msg::Keys(KeysMsg::Open(kind)),
                ),
                ActionKind::Keyboard => (
                    Glyph::KEYBOARD,
                    strings.key_keyboard,
                    Msg::Keys(KeysMsg::Open(kind)),
                ),
                ActionKind::Nothing => (
                    Glyph::CROSS,
                    strings.wheel_nothing,
                    self.change(part, Some(KeyAction::Nothing)),
                ),
            };
            (Tile::new(icon, name), msg)
        });
        let chosen = ActionKind::ALL.iter().position(|&one| one == kind);
        let tiles = Tiles::new(tiles, ActionKind::ALL.len(), chosen.unwrap_or(usize::MAX))
            .enabled(self.is_enabled());
        let mut rows = vec![tiles.into()];
        match kind {
            ActionKind::Press => rows.extend(self.press_rows(part)),
            ActionKind::Macro => rows.extend(self.macro_rows(part)),
            ActionKind::Media => {
                rows.push(self.functions(part, &KeyFunction::MEDIA, MEDIA_COLUMNS));
            }
            ActionKind::Keyboard => {
                rows.push(self.functions(part, &KeyFunction::KEYBOARD, KEYBOARD_COLUMNS));
            }
            ActionKind::Usual | ActionKind::Nothing => {}
        }
        if is_lock && matches!(kind, ActionKind::Usual | ActionKind::Keyboard) {
            rows.push(self.lock_row());
        }
        Element::column(rows).spacing(Space::M)
    }

    /// Returns the name of what `part` does now.
    fn action_name(&self, part: PartId) -> String {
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

    /// Returns the buttons with those of `functions` that work on the keyboard,
    /// for `part`.
    fn functions(&self, part: PartId, functions: &[KeyFunction], columns: usize) -> Element<Msg> {
        let own = self.control.keys.get(&part);
        let works =
            |function: &&KeyFunction| **function != KeyFunction::ShortcutLock || self.can_lock();
        let options: Vec<_> = functions
            .iter()
            .filter(works)
            .map(|&function| {
                let action = KeyAction::Function(function);
                (
                    function_name(function, self.strings),
                    self.change(part, Some(action)),
                    own == Some(&action),
                    Some(function_glyph(function)),
                )
            })
            .collect();
        choice_rows(&options, columns, self.is_enabled())
    }

    /// Returns the rows with the modifiers and the key of the shortcut of
    /// `part`, and what to do while its key is chosen.
    fn press_rows(&self, part: PartId) -> Vec<Element<Msg>> {
        let strings = self.strings;
        let editor = self.editor;
        let press = match self.control.keys.get(&part) {
            Some(KeyAction::Press(press)) => Some(*press),
            _ => None,
        };
        let mut rows = Vec::new();
        // Without a key there is nothing to hold them with.
        if let Some(press) = press {
            let modifiers = Modifier::ALL.map(|modifier| {
                let button = if press.has(modifier) {
                    Button::primary(modifier.name())
                } else {
                    Button::secondary(modifier.name())
                };
                if self.is_enabled() {
                    let action = KeyAction::Press(press.toggled(modifier));
                    button.on_click(self.change(part, Some(action)))
                } else {
                    button
                }
                .into()
            });
            let modifiers = Element::row(modifiers.into()).spacing(Space::S);
            rows.push(named_row(strings.press_modifiers, modifiers));
        }
        let mut key: Vec<Element<Msg>> = Vec::new();
        if let Some(press) = press {
            let name = KeyPress::new(press.code()).name(self.layout);
            key.push(Label::new(name).role(TextRole::SectionTitle).into());
        }
        key.push(if editor.is_choosing() {
            button_when(true, strings.cancel, Msg::Keys(KeysMsg::Choose(false)))
        } else {
            let msg = Msg::Keys(KeysMsg::Choose(true));
            button_when(self.is_enabled(), strings.choose_key, msg)
        });
        let key = Element::row(key).spacing(Space::M);
        rows.push(named_row(strings.press_key, key));
        if editor.is_choosing() {
            let hint = if editor.has_missed() {
                strings.key_cannot_be_chosen
            } else {
                strings.choose_key_hint
            };
            rows.push(Label::new(hint).into());
        }
        rows
    }

    /// Returns the rows that record the macro of `part` and choose how it
    /// plays.
    fn macro_rows(&self, part: PartId) -> Vec<Element<Msg>> {
        let strings = self.strings;
        let played = self.control.macros.get(&part);
        let keys = played.map_or_else(String::new, |played| macro_keys(played, self.layout));
        let keys = if self.is_recording {
            strings.recording_hint.to_owned()
        } else if keys.is_empty() {
            strings.macro_is_empty.to_owned()
        } else {
            keys
        };
        let button = if self.is_recording {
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

        let key = self.view.key;
        let options = PlayMode::ALL.map(|mode| {
            let name = match mode {
                PlayMode::Once => strings.macro_once,
                PlayMode::WhileHeld => strings.macro_while_held,
                PlayMode::UntilPressed => strings.macro_until_pressed,
            };
            let msg = Msg::ChangeControl(key, ControlChange::MacroMode(part, mode));
            (name.to_owned(), msg)
        });
        let current = played.map_or_default(|played| played.mode);
        let selected = PlayMode::ALL.iter().position(|&mode| mode == current);
        let modes =
            Choices::new(options, selected.unwrap_or(usize::MAX)).enabled(self.is_enabled());

        let has_pauses = played.is_some_and(|played| played.has_pauses);
        let pauses = Switch::new(strings.macro_pauses, has_pauses);
        let pauses = if self.is_enabled() {
            let change = ControlChange::MacroPauses(part, !has_pauses);
            pauses.on_toggle(Msg::ChangeControl(key, change))
        } else {
            pauses
        };
        vec![
            short_row(named_row(strings.macro_recording, recording)),
            named_row(strings.macro_playback, modes.into()),
            short_row(pauses),
        ]
    }

    /// Returns the switches for the shortcuts that the lock is for.
    fn lock_row(&self) -> Element<Msg> {
        let strings = self.strings;
        let switches = Shortcut::ALL.map(|shortcut| {
            let name = match shortcut {
                Shortcut::WindowsKey => strings.windows_key,
                Shortcut::AltTab => "Alt + Tab",
                Shortcut::AltF4 => "Alt + F4",
                Shortcut::ShiftTab => "Shift + Tab",
            };
            let is_on = self.control.shortcuts.contains(&shortcut);
            let switch = Switch::new(name, is_on);
            let switch = if self.is_enabled() {
                let change = ControlChange::Shortcut(shortcut, !is_on);
                switch.on_toggle(Msg::ChangeControl(self.view.key, change))
            } else {
                switch
            };
            Element::from(switch).width(Length::Fill)
        });
        let mut switches = switches.into_iter();
        let rows = [2, 2].map(|count| {
            Element::row(switches.by_ref().take(count).collect())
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

/// Returns buttons in rows of `columns`: their name, what they send, whether
/// they are chosen and their icon.
fn choice_rows(
    options: &[(&'static str, Msg, bool, Option<Glyph>)],
    columns: usize,
    enabled: bool,
) -> Element<Msg> {
    let rows = options.chunks(columns).map(|options| {
        let selected = options.iter().position(|&(_, _, is_chosen, _)| is_chosen);
        let names = options
            .iter()
            .map(|(name, msg, ..)| ((*name).to_owned(), msg.clone()));
        Choices::new(names, selected.unwrap_or(usize::MAX))
            .icons(options.iter().filter_map(|option| option.3))
            .enabled(enabled)
            .into()
    });
    Element::column(rows.collect()).spacing(Space::S)
}

/// Returns the names of the first keys of `recorded`, e.g. `Ctrl · C`.
fn macro_keys(recorded: &Macro, layout: &KeyboardLayout) -> String {
    let mut pressed = recorded
        .pressed()
        .map(|code| KeyPress::new(code).name(layout));
    let mut names: Vec<String> = pressed.by_ref().take(NAMED_KEYS).collect();
    if pressed.next().is_some() {
        names.push("...".to_owned());
    }
    names.join(" · ")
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
