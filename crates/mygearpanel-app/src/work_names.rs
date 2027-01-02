//! What the work of a key is called, and its sign: the same on every keyboard.

use mygearpanel_core::{
    Action, KeyUsage, KeyboardFunction, KeyboardLayout, KeyboardPart, MediaKey, Modifiers,
    MouseAction, PartLabel,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::MapSign;

use crate::control::WheelAction;
use crate::key_actions::{ModifierKey, code_name, code_of_usage};
use crate::key_editor::ActionKind;
use crate::key_names::{full_name, key_with_usage, name_after, told_name};
use crate::keyboard_page::part_label;

/// Returns what `work` is called on a keyboard with `layout`.
pub(crate) fn work_name<M: Copy>(
    work: Action<M>,
    layout: &KeyboardLayout,
    strings: &Strings,
) -> String {
    match work {
        Action::Press { modifiers, key } => {
            let held = ModifierKey::among(modifiers);
            let mut names: Vec<_> = held.map(|held| held.name.to_owned()).collect();
            names.push(match key_with_usage(layout, key) {
                Some(part) if names.is_empty() => full_name(layout, part, strings),
                Some(part) => name_after(layout, part, strings),
                // No drawing has F13 to F24.
                None => code_name(code_of_usage(key).unwrap_or_default(), layout),
            });
            names.join(" + ")
        }
        Action::Media(key) => media_name(key, strings).to_owned(),
        Action::Mouse(action) => (strings.mouse_work)(mouse_name(action, strings)),
        Action::Keyboard(function) => function_name(function, strings).to_owned(),
        Action::Macro(_) => strings.key_macro.to_owned(),
        Action::Nothing => strings.wheel_nothing.to_owned(),
    }
}

/// Returns [`work_name`] as a screen reader is told: a key that is a punctuation mark in
/// words.
pub(crate) fn told_work_name<M: Copy>(
    work: Action<M>,
    layout: &KeyboardLayout,
    strings: &Strings,
) -> String {
    let name = work_name(work, layout, strings);
    let Action::Press { key, .. } = work else {
        return name;
    };
    let Some(part) = key_with_usage(layout, key) else {
        return name;
    };
    match name.strip_suffix(&full_name(layout, part, strings)) {
        Some(held) => format!("{held}{}", told_name(layout, part, strings)),
        None => name,
    }
}

/// Returns what a media key is called.
pub(crate) const fn media_name(key: MediaKey, strings: &Strings) -> &'static str {
    match key {
        MediaKey::VolumeDown => strings.volume_down,
        MediaKey::VolumeUp => strings.volume_up,
        MediaKey::Mute => strings.part_mute,
        MediaKey::PreviousTrack => strings.previous_track,
        MediaKey::PlayPause => strings.play_pause,
        MediaKey::NextTrack => strings.next_track,
        MediaKey::Calculator => strings.part_calculator,
    }
}

/// Returns what a button or the wheel of a mouse is called.
pub(crate) const fn mouse_name(action: MouseAction, strings: &Strings) -> &'static str {
    match action {
        MouseAction::Left => strings.mouse_left,
        MouseAction::Right => strings.mouse_right,
        MouseAction::Middle => strings.mouse_middle,
        MouseAction::Back => strings.mouse_back,
        MouseAction::Forward => strings.mouse_forward,
        MouseAction::WheelUp => strings.mouse_wheel_up,
        MouseAction::WheelDown => strings.mouse_wheel_down,
        MouseAction::WheelLeft => strings.mouse_wheel_left,
        MouseAction::WheelRight => strings.mouse_wheel_right,
        MouseAction::DoubleClick => strings.mouse_double_click,
    }
}

/// Returns what a function of the keyboard is called.
pub(crate) const fn function_name(function: KeyboardFunction, strings: &Strings) -> &'static str {
    match function {
        KeyboardFunction::Brighter => strings.function_brighter,
        KeyboardFunction::Dimmer => strings.function_dimmer,
        KeyboardFunction::NextEffect => strings.function_next_effect,
        KeyboardFunction::NextColor => strings.function_next_color,
        KeyboardFunction::Faster => strings.function_faster,
        KeyboardFunction::Slower => strings.function_slower,
        KeyboardFunction::LightOff => strings.function_light_off,
        KeyboardFunction::ShowBattery => strings.function_battery,
        KeyboardFunction::Bluetooth1 => "Bluetooth 1",
        KeyboardFunction::Bluetooth2 => "Bluetooth 2",
        KeyboardFunction::Bluetooth3 => "Bluetooth 3",
        KeyboardFunction::ConnectAgain => strings.function_connect_again,
        KeyboardFunction::LockWindowsKey => strings.function_lock_windows,
        KeyboardFunction::LockCommandKey => strings.function_lock_command,
        KeyboardFunction::SwitchPairs => strings.function_snap_tap,
        KeyboardFunction::OpenMakerPage => strings.function_maker_page,
        KeyboardFunction::ShortcutLock => strings.shortcut_lock,
        KeyboardFunction::NextProfile => strings.next_profile,
    }
}

/// Returns what a kind of work is called, and its sign.
pub(crate) const fn kind_name_and_sign(
    kind: ActionKind,
    strings: &Strings,
) -> (&'static str, Glyph) {
    match kind {
        ActionKind::Usual => (strings.key_default, Glyph::UNDO),
        ActionKind::Press => (strings.key_or_shortcut, Glyph::SHORTCUT),
        ActionKind::Macro => (strings.key_macro, Glyph::RECORD),
        ActionKind::Media => (strings.key_media, Glyph::MUSIC),
        ActionKind::Mouse => (strings.key_mouse, Glyph::MOUSE),
        ActionKind::Keyboard => (strings.key_keyboard, Glyph::KEYBOARD),
        ActionKind::Nothing => (strings.wheel_nothing, Glyph::CROSS),
    }
}

/// Returns what the work of the control wheel of a keyboard is called.
pub(crate) const fn wheel_action_name(action: WheelAction, strings: &Strings) -> &'static str {
    match action {
        WheelAction::KeyBrightness => strings.lighting_brightness,
        WheelAction::Volume => strings.wheel_volume,
        WheelAction::Tracks => strings.wheel_tracks,
        WheelAction::Scroll => strings.wheel_scroll,
        WheelAction::ScrollSideways => strings.wheel_scroll_sideways,
        WheelAction::Zoom => strings.wheel_zoom,
        WheelAction::Nothing => strings.wheel_nothing,
    }
}

/// Returns the sign of the work of the control wheel of a keyboard.
pub(crate) const fn wheel_action_sign(action: WheelAction) -> Glyph {
    match action {
        WheelAction::KeyBrightness => Glyph::BRIGHTER,
        WheelAction::Volume => Glyph::VOLUME,
        WheelAction::Tracks => Glyph::NEXT,
        WheelAction::Scroll => Glyph::SCROLL,
        WheelAction::ScrollSideways => Glyph::SIDEWAYS,
        WheelAction::Zoom => Glyph::ZOOM,
        WheelAction::Nothing => Glyph::CROSS,
    }
}

/// Returns the sign of a media key.
const fn media_icon(key: MediaKey) -> Glyph {
    match key {
        MediaKey::VolumeDown => Glyph::VOLUME_DOWN,
        MediaKey::VolumeUp => Glyph::VOLUME_UP,
        MediaKey::Mute => Glyph::MUTE,
        MediaKey::PreviousTrack => Glyph::PREVIOUS,
        MediaKey::PlayPause => Glyph::PLAY,
        MediaKey::NextTrack => Glyph::NEXT,
        MediaKey::Calculator => Glyph::CALCULATOR,
    }
}

/// Returns what stands for `work` on a key of a drawing.
pub(crate) fn work_sign<M: Copy>(
    work: Action<M>,
    layout: &KeyboardLayout,
    strings: &Strings,
) -> MapSign {
    match work {
        Action::Press { modifiers, key } => press_sign(modifiers, key, layout, strings),
        Action::Keyboard(function) => function_sign(function),
        _ => MapSign::Icon(work_glyph(work)),
    }
}

/// Returns the picture beside the name of `work`, also where a few letters stand for
/// it on a key.
pub(crate) const fn work_glyph<M: Copy>(work: Action<M>) -> Glyph {
    match work {
        Action::Press { .. } => Glyph::SHORTCUT,
        Action::Media(key) => media_icon(key),
        Action::Mouse(_) => Glyph::MOUSE,
        Action::Keyboard(function) => function_glyph(function),
        Action::Macro(_) => Glyph::RECORD,
        Action::Nothing => Glyph::CROSS,
    }
}

/// Returns the shorter forms of `sign` if it is the label of a key of `layout`.
pub(crate) fn sign_forms(layout: &KeyboardLayout, sign: &MapSign) -> &'static [&'static str] {
    let MapSign::Text(text) = sign else {
        return &[];
    };
    let is_text =
        |part: &&KeyboardPart| matches!(part.label, PartLabel::Printed(label) if label == text);
    layout.parts().find(is_text).map_or(&[], |part| part.short)
}

/// Returns the sign for a key that types another one: what stands on that. A shortcut
/// does not fit on a key.
fn press_sign(
    modifiers: Modifiers,
    key: KeyUsage,
    layout: &KeyboardLayout,
    strings: &Strings,
) -> MapSign {
    match key_with_usage(layout, key) {
        Some(part) if modifiers == Modifiers::NONE => {
            MapSign::Text(part_label(part.label, strings).to_owned())
        }
        _ => MapSign::Icon(Glyph::SHORTCUT),
    }
}

fn function_sign(function: KeyboardFunction) -> MapSign {
    let text = |text: &str| MapSign::Text(text.to_owned());
    match function {
        KeyboardFunction::Bluetooth1 => text("B1"),
        KeyboardFunction::Bluetooth2 => text("B2"),
        KeyboardFunction::Bluetooth3 => text("B3"),
        // Two padlocks side by side would look the same.
        KeyboardFunction::LockCommandKey => text("Cmd"),
        _ => MapSign::Icon(function_glyph(function)),
    }
}

const fn function_glyph(function: KeyboardFunction) -> Glyph {
    match function {
        KeyboardFunction::Brighter => Glyph::BRIGHTER,
        KeyboardFunction::Dimmer => Glyph::DIMMER,
        KeyboardFunction::NextEffect => Glyph::EFFECT,
        KeyboardFunction::NextColor => Glyph::COLOR,
        KeyboardFunction::Faster => Glyph::FASTER,
        KeyboardFunction::Slower => Glyph::SLOWER,
        KeyboardFunction::LightOff => Glyph::OFF,
        KeyboardFunction::ShowBattery => Glyph::BATTERY,
        KeyboardFunction::Bluetooth1
        | KeyboardFunction::Bluetooth2
        | KeyboardFunction::Bluetooth3
        | KeyboardFunction::ConnectAgain => Glyph::BLUETOOTH,
        KeyboardFunction::LockWindowsKey
        | KeyboardFunction::LockCommandKey
        | KeyboardFunction::ShortcutLock => Glyph::LOCK,
        KeyboardFunction::NextProfile => Glyph::PROFILE,
        KeyboardFunction::SwitchPairs => Glyph::PAIR,
        KeyboardFunction::OpenMakerPage => Glyph::OPEN,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mygearpanel_core::KeyWork;
    use mygearpanel_devices::{ALU104_LAYOUT as LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT};
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::key_actions::{key_parts, usage_of_part};
    use crate::key_names::is_typing_key;

    #[test]
    fn every_action_has_one_name_and_one_sign_on_every_keyboard() {
        let others = MediaKey::ALL.map(Action::Media).into_iter();
        let others = others
            .chain(MouseAction::ALL.map(Action::Mouse))
            .chain(KeyboardFunction::ALL.map(Action::Keyboard))
            .chain([Action::Macro(()), Action::Nothing]);
        for layout in [&LAYOUT, &APEX_PRO_LAYOUT, &K100_LAYOUT] {
            let keys = key_parts(layout).filter(|part| is_typing_key(part));
            let presses = keys.flat_map(|part| {
                let key = usage_of_part(part.id);
                [Modifiers::NONE, Modifiers::CTRL].map(|modifiers| Action::Press { modifiers, key })
            });
            let works: Vec<Action<()>> = presses.chain(others.clone()).collect();
            for language in Language::ALL {
                let strings = language.strings();
                let mut names = BTreeSet::new();
                for &work in &works {
                    let name = work_name(work, layout, strings);
                    assert!(!name.is_empty() && !name.contains('?'), "{work:?}: {name}");
                    let sign = work_sign(work, layout, strings);
                    assert_ne!(sign, MapSign::Text(String::new()), "{name}");
                    assert!(names.insert(name.clone()), "two are called {name}");
                }
            }
        }
    }

    #[test]
    fn work_name_tells_every_modifier_and_which_key_it_is() {
        let name = |modifiers, key| {
            let key = KeyUsage(key);
            let work = KeyWork::Press { modifiers, key };
            work_name(work, &LAYOUT, Language::Polish.strings())
        };
        let ctrl_shift = Modifiers::CTRL.toggled(Modifiers::SHIFT);

        assert_eq!(name(ctrl_shift, 0x29), "Ctrl + Shift + Esc");
        assert_eq!(name(Modifiers::NONE, 0xE5), "Prawy Shift");
        assert_eq!(name(Modifiers::WIN, 0xE5), "Win + prawy Shift");
        assert_eq!(name(Modifiers::NONE, 89), "Num 1");
    }

    #[test]
    fn modifiers_of_the_k100_are_named_by_their_side() {
        let name = |modifiers, key| {
            let key = KeyUsage(key);
            let work = Action::<()>::Press { modifiers, key };
            work_name(work, &K100_LAYOUT, Language::English.strings())
        };

        for (key, expected) in [
            (0xE0, "Left Ctrl"),
            (0xE1, "Left Shift"),
            (0xE2, "Left Alt"),
            (0xE3, "Win"),
            (0xE4, "Right Ctrl"),
            (0xE5, "Right Shift"),
            (0xE6, "Right Alt"),
        ] {
            assert_eq!(name(Modifiers::NONE, key), expected);
        }
        assert_eq!(name(Modifiers::ALT, 0xE1), "Alt + left Shift");
        assert_eq!(name(Modifiers::CTRL, 0x4C), "Ctrl + Delete");
        // The drawing has only the one on the left.
        assert_eq!(name(Modifiers::NONE, 0xE7), "?");
    }

    #[test]
    fn f13_has_a_name() {
        for layout in [&LAYOUT, &APEX_PRO_LAYOUT, &K100_LAYOUT] {
            // The K100 has its modifiers and its lock at the numbers of some of them.
            for (number, usage) in (13..=24).zip(0x68..) {
                let key = KeyUsage(usage);
                let name = |modifiers| {
                    let work = KeyWork::Press { modifiers, key };
                    told_work_name(work, layout, Language::English.strings())
                };

                assert_eq!(name(Modifiers::NONE), format!("F{number}"));
                assert_eq!(name(Modifiers::CTRL), format!("Ctrl + F{number}"));
            }
        }
    }

    #[test]
    fn work_of_another_key_is_told_with_its_mark_in_words() {
        let key = KeyUsage(0x2F);
        let work = KeyWork::Press {
            modifiers: Modifiers::CTRL,
            key,
        };

        let told = told_work_name(work, &LAYOUT, Language::English.strings());

        assert_eq!(told, "Ctrl + Left bracket");
    }

    #[test]
    fn work_sign_is_the_label_of_another_key_or_the_sign_of_a_shortcut() {
        let sign = |modifiers| {
            let key = KeyUsage(0x46);
            let work = KeyWork::Press { modifiers, key };
            work_sign(work, &LAYOUT, Language::English.strings())
        };

        assert_eq!(sign(Modifiers::NONE), MapSign::Text("Prt".to_owned()));
        assert_eq!(sign(Modifiers::ALT), MapSign::Icon(Glyph::SHORTCUT));
    }
}
