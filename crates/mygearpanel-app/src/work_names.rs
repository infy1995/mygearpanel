//! What the work of a stored key is called, and its sign on the drawing.

use mygearpanel_core::{
    KeyUsage, KeyWork, KeyboardFunction, KeyboardLayout, KeyboardPart, MediaKey, Modifiers,
    MouseAction, PartId, PartLabel,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::MapSign;

use crate::key_actions::Modifier;
use crate::key_names::{full_name, key_part, name_after, told_name};
use crate::keyboard_page::part_label;

/// Every modifier in the order of the page, with that of a stored key.
pub(crate) const MODIFIERS: [(Modifier, Modifiers); 4] = [
    (Modifier::Ctrl, Modifiers::CTRL),
    (Modifier::Shift, Modifiers::SHIFT),
    (Modifier::Alt, Modifiers::ALT),
    (Modifier::Win, Modifiers::WIN),
];

/// Returns what `work` is called on a keyboard with `layout`.
pub(crate) fn work_name(work: KeyWork, layout: &KeyboardLayout, strings: &Strings) -> String {
    match work {
        KeyWork::Press { modifiers, key } => {
            let held = MODIFIERS
                .iter()
                .filter(|(_, modifier)| modifiers.has(*modifier));
            let mut names: Vec<_> = held.map(|(held, _)| held.name().to_owned()).collect();
            let part = key_part(layout, PartId(key.0));
            names.extend(part.map(|part| {
                if names.is_empty() {
                    full_name(layout, part, strings)
                } else {
                    name_after(layout, part, strings)
                }
            }));
            names.join(" + ")
        }
        KeyWork::Media(key) => media_name(key, strings).to_owned(),
        KeyWork::Mouse(action) => (strings.mouse_work)(mouse_name(action, strings)),
        KeyWork::Keyboard(function) => function_name(function, strings).to_owned(),
        KeyWork::Macro { .. } => strings.key_macro.to_owned(),
        KeyWork::Nothing => strings.wheel_nothing.to_owned(),
    }
}

/// Returns [`work_name`] as a screen reader is told: a key that is a punctuation mark in
/// words.
pub(crate) fn told_work_name(work: KeyWork, layout: &KeyboardLayout, strings: &Strings) -> String {
    let name = work_name(work, layout, strings);
    let KeyWork::Press { key, .. } = work else {
        return name;
    };
    let Some(part) = key_part(layout, PartId(key.0)) else {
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
    }
}

/// Returns the sign of a media key.
pub(crate) const fn media_icon(key: MediaKey) -> Glyph {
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
pub(crate) fn work_sign(work: KeyWork, layout: &KeyboardLayout, strings: &Strings) -> MapSign {
    match work {
        KeyWork::Press { modifiers, key } => press_sign(modifiers, key, layout, strings),
        KeyWork::Media(key) => MapSign::Icon(media_icon(key)),
        KeyWork::Mouse(_) => MapSign::Icon(Glyph::MOUSE),
        KeyWork::Keyboard(function) => function_sign(function),
        KeyWork::Macro { .. } => MapSign::Icon(Glyph::RECORD),
        KeyWork::Nothing => MapSign::Icon(Glyph::CROSS),
    }
}

/// Returns the picture beside the name of `work`, also where a few letters stand for
/// it on a key.
pub(crate) const fn work_glyph(work: KeyWork) -> Glyph {
    match work {
        KeyWork::Press { .. } => Glyph::SHORTCUT,
        KeyWork::Media(key) => media_icon(key),
        KeyWork::Mouse(_) => Glyph::MOUSE,
        KeyWork::Keyboard(function) => function_glyph(function),
        KeyWork::Macro { .. } => Glyph::RECORD,
        KeyWork::Nothing => Glyph::CROSS,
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
    match key_part(layout, PartId(key.0)) {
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
        KeyboardFunction::LockWindowsKey | KeyboardFunction::LockCommandKey => Glyph::LOCK,
        KeyboardFunction::SwitchPairs => Glyph::PAIR,
        KeyboardFunction::OpenMakerPage => Glyph::OPEN,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;
    use mygearpanel_i18n::Language;

    use super::*;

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
