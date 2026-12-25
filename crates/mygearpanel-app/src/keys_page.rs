//! The tab with what the keys and the control wheel of a keyboard do.

use mygearpanel_core::{KeyboardLayout, PartId, PartKind, Shortcut};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Button, Card, Choices, Label, MapPick, PartMap, Switch};
use mygearpanel_ui::{Align, Element, Size, Space};

use crate::app::{HelpTopic, Msg};
use crate::control::{ControlChange, ControlConfig};
use crate::devices::DeviceView;
use crate::key_actions::{KeyAction, KeyFunction, KeyPress, Modifier, key_parts};
use crate::key_editor::{KeyEditor, KeysMsg};
use crate::keyboard_page::{TabState, button_when, map_part, part_label, tab_section, wheel_card};
use crate::setting_rows::with_help;

/// Returns the tab with the keys and the control wheel. They can be changed
/// only while MyGearPanel controls the keyboard.
pub(crate) fn keys_tab(
    view: &DeviceView,
    control: &ControlConfig,
    editor: &KeyEditor,
    state: TabState,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some() && control.enabled;
    let mut cards = Vec::new();
    if let Some(layout) = view.layout {
        // Without the control the drawing shows no key being changed.
        let nothing = KeyEditor::default();
        let editor = if enabled { editor } else { &nothing };
        cards.push(keys_card(
            view,
            layout,
            (control, editor),
            state.help,
            strings,
        ));
        if layout.has_wheel {
            cards.push(wheel_card(view, control.wheel, enabled, strings));
        }
        if layout.lock_button.is_some() {
            cards.push(lock_card(view, control, enabled, state.help, strings));
        }
    }
    tab_section(view, cards, state, strings)
}

/// Returns the card with the drawing and what the key picked on it does.
/// Everything stays in its place while no key is picked.
fn keys_card(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    (control, editor): (&ControlConfig, &KeyEditor),
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some() && control.enabled;
    // Fn can be picked to read why it cannot be changed.
    let is_fixed = key_parts(layout)
        .any(|part| editor.part() == Some(part.id) && part.kind == PartKind::Fixed);
    let part = editor.part().filter(|_| !is_fixed);
    let own = part.and_then(|part| control.keys.get(&part).copied());
    let status = if editor.has_missed() {
        strings.key_cannot_be_chosen.to_owned()
    } else if editor.is_choosing() {
        strings.choose_key_hint.to_owned()
    } else if is_fixed {
        strings.key_is_fixed.to_owned()
    } else if let Some(part) = part {
        key_status(layout, control, part, strings)
    } else {
        strings.pick_a_key.to_owned()
    };
    let card = Card::new()
        .title(strings.keys)
        .child(keys_map(layout, control, editor, enabled, strings))
        .child(Label::new(status))
        .child(action_choices(view, part, own, strings))
        .child(press_row(view, part, own, editor.is_choosing(), strings));
    with_help(card, HelpTopic::Keys, strings.keys_hint, help).into()
}

/// Returns the drawing of the keys, with a dot on those the user changed.
fn keys_map(
    layout: &'static KeyboardLayout,
    control: &ControlConfig,
    editor: &KeyEditor,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let parts = key_parts(layout)
        .map(|part| {
            map_part(part, strings)
                .marked(control.keys.contains_key(&part.id))
                .selected(editor.part() == Some(part.id))
        })
        .collect();
    let (width, height) = layout.size;
    let map = PartMap::new(Size::new(f32::from(width), f32::from(height)), parts).enabled(enabled);
    if !enabled {
        return map.into();
    }
    let is_empty = editor.part().is_none();
    map.cursor(editor.cursor())
        .on_pick(move |pick| {
            (pick != MapPick::Clear || !is_empty).then_some(Msg::Keys(KeysMsg::Pick(pick)))
        })
        .key("keys")
}

/// Returns the line that says what `part` does now.
fn key_status(
    layout: &KeyboardLayout,
    control: &ControlConfig,
    part: PartId,
    strings: &Strings,
) -> String {
    let name = key_parts(layout)
        .find(|key| key.id == part)
        .map_or("", |key| part_label(key.label, strings));
    let action = match control.action_of(layout, part) {
        Some(KeyAction::Press(press)) => press.name(layout),
        Some(KeyAction::Function(function)) => function_name(function, strings).to_owned(),
        Some(KeyAction::Nothing) => strings.wheel_nothing.to_owned(),
        None if layout.is_silent(part) => strings.wheel_nothing.to_owned(),
        None => strings.key_as_usual.to_owned(),
    };
    format!("{name}: {action}")
}

/// Returns the actions to choose from. The names do not fit in one row.
fn action_choices(
    view: &DeviceView,
    part: Option<PartId>,
    own: Option<KeyAction>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let change = |action| {
        // Disabled choices send nothing.
        let part = part.unwrap_or(PartId(0));
        Msg::ChangeControl(key, ControlChange::Key(part, action))
    };
    let mut options = vec![
        (strings.key_default, change(None), own.is_none()),
        (
            strings.wheel_nothing,
            change(Some(KeyAction::Nothing)),
            own == Some(KeyAction::Nothing),
        ),
        (
            strings.key_or_shortcut,
            Msg::Keys(KeysMsg::Choose(true)),
            matches!(own, Some(KeyAction::Press(_))),
        ),
    ];
    options.extend(KeyFunction::ALL.map(|function| {
        let action = Some(KeyAction::Function(function));
        (
            function_name(function, strings),
            change(action),
            own == action,
        )
    }));
    let rows = options
        .chunks(4)
        .map(|options| {
            let selected = options.iter().position(|&(_, _, is_current)| is_current);
            let selected = selected.filter(|_| part.is_some());
            let names = options
                .iter()
                .map(|(name, msg, _)| ((*name).to_owned(), msg.clone()));
            Choices::new(names, selected.unwrap_or(options.len()))
                .enabled(part.is_some())
                .into()
        })
        .collect();
    Element::column(rows).spacing(Space::S)
}

/// Returns the row with the modifiers of the shortcut `own` and the button
/// that chooses its key.
fn press_row(
    view: &DeviceView,
    part: Option<PartId>,
    own: Option<KeyAction>,
    is_choosing: bool,
    strings: &Strings,
) -> Element<Msg> {
    let press = match own {
        Some(KeyAction::Press(press)) => Some(press),
        _ => None,
    };
    let mut row: Vec<Element<Msg>> = Modifier::ALL
        .into_iter()
        .map(|modifier| modifier_button(view, part.zip(press), modifier))
        .collect();
    row.push(Element::spacer());
    row.push(if is_choosing {
        button_when(true, strings.cancel, Msg::Keys(KeysMsg::Choose(false)))
    } else {
        button_when(
            press.is_some(),
            strings.choose_key,
            Msg::Keys(KeysMsg::Choose(true)),
        )
    });
    Element::row(row).spacing(Space::S).align(Align::Center)
}

/// Returns the button that adds `modifier` to a shortcut or takes it away.
fn modifier_button(
    view: &DeviceView,
    shortcut: Option<(PartId, KeyPress)>,
    modifier: Modifier,
) -> Element<Msg> {
    let Some((part, press)) = shortcut else {
        return Button::secondary(modifier.name()).into();
    };
    let button = if press.has(modifier) {
        Button::primary(modifier.name())
    } else {
        Button::secondary(modifier.name())
    };
    let action = KeyAction::Press(press.toggled(modifier));
    button
        .on_click(Msg::ChangeControl(
            view.key,
            ControlChange::Key(part, Some(action)),
        ))
        .into()
}

const fn function_name(function: KeyFunction, strings: &Strings) -> &'static str {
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
    }
}

/// Returns the card with the shortcuts that the lock button is for.
fn lock_card(
    view: &DeviceView,
    control: &ControlConfig,
    enabled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let mut card = Card::new().title(strings.shortcut_lock);
    for shortcut in Shortcut::ALL {
        let name = match shortcut {
            Shortcut::WindowsKey => strings.windows_key,
            Shortcut::AltTab => "Alt + Tab",
            Shortcut::AltF4 => "Alt + F4",
            Shortcut::ShiftTab => "Shift + Tab",
        };
        let is_on = control.shortcuts.contains(&shortcut);
        let switch = Switch::new(name, is_on);
        card = card.child(if enabled {
            let change = ControlChange::Shortcut(shortcut, !is_on);
            switch.on_toggle(Msg::ChangeControl(view.key, change))
        } else {
            switch
        });
    }
    let hint = strings.shortcut_lock_hint;
    with_help(card, HelpTopic::ShortcutLock, hint, help).into()
}
