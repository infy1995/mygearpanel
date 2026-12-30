//! What a keyboard that stores its light does not tell of it: the color, and
//! while the light is off also the effect.
//!
//! Such a keyboard keeps its settings itself and is read, but its [`StoredLight`]
//! goes into the settings file too, once the keyboard has taken it. Every light
//! that is read is completed from there ([`complete`]). The saved light is never
//! sent on its own, also not on connect.
//!
//! A color that the keyboard does tell, because it was changed with Fn, replaces the
//! saved one ([`remember_color`]). The completed color may still be wrong: when another
//! program changed it, nothing tells.

use std::time::Duration;

use mygearpanel_core::{Setting, SettingKind, StoredColor, StoredEffect, StoredLight};

use super::stored_tables::Table;
use super::{Environment, Msg, SettingsAccess, Worker};
use crate::settings_store::{DeviceKey, SettingsStore};

/// How long the light that the page shows is read again after the user came to it,
/// or after it changed. Not for longer: each read starts the sleep time of the
/// ALU104 Onionite anew (sonix.md, "Decisions").
const FOLLOW_LIGHT_FOR: Duration = Duration::from_secs(30);

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Takes over which stored light the page shows now, and follows it for a while.
    /// The key colors are read once.
    pub(super) fn set_stored_light_in_view(&mut self, device: Option<DeviceKey>) {
        self.stored_light_in_view = device;
        self.follow_table_view(Table::KeyColors);
        self.follow_light_on();
    }

    /// Follows the light that the page shows for [`FOLLOW_LIGHT_FOR`] from now.
    fn follow_light_on(&mut self) {
        self.follows_light_until = self
            .stored_light_in_view
            .map(|_| self.now + FOLLOW_LIGHT_FOR);
    }

    /// Reads the light of the device in slot `index` again if the page shows it and
    /// it is followed: it can be changed with Fn, which nothing reports.
    ///
    /// Called right after the device answered. If it does not answer now, its light
    /// stays as it was, and the next question for its level tells what is wrong.
    pub(super) fn follow_stored_light(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        if self.stored_light_in_view != Some(slot.key)
            || slot.access == SettingsAccess::Closed
            || self
                .follows_light_until
                .is_none_or(|until| self.now > until)
            || !slot.kept_kinds.contains(&SettingKind::StoredLight)
        {
            return;
        }
        let Some(device) = slot.device.as_mut() else {
            return;
        };
        let result = device.read(SettingKind::StoredLight);
        let name = &slot.info.name;
        self.log.note(|| {
            let result = result.as_ref().map(|_| ()).map_err(ToString::to_string);
            format!("asked {name} for its light: {result:?}")
        });
        let Ok(Some(read)) = result else {
            return;
        };
        let is_new_color = remember_color(&mut self.store, slot.key, read);
        if !slot
            .kept
            .contains(&complete_setting(&self.store, slot.key, read))
        {
            self.keep(index, read);
            self.follow_light_on();
            self.publish();
        }
        if is_new_color {
            self.schedule_save();
        }
    }

    /// Returns the light `asked` for the device in slot `index` with the color that the
    /// keyboard tells now, if the user changed something else: the page may not show a
    /// color yet that was just chosen with Fn. Everything else is returned as it is.
    pub(super) fn with_told_color(&mut self, index: usize, asked: Setting) -> Setting {
        let Setting::StoredLight(wanted) = asked else {
            return asked;
        };
        let kept = self.slots[index].kept.iter().copied();
        let shown = kept.into_iter().find_map(|setting| match setting {
            Setting::StoredLight(light) => Some(light),
            _ => None,
        });
        let changes_something_else =
            shown.is_some_and(|shown| shown.color == wanted.color && shown != wanted);
        // Nobody sees that color while the keys have their own, and before these are
        // turned on the light was read.
        let hides_color = wanted.effect == Some(StoredEffect::KeyColors);
        if !changes_something_else || hides_color || self.check_change(index, asked).is_err() {
            return asked;
        }
        let device = self.slots[index].device.as_mut();
        let read = device.map(|device| device.read(SettingKind::StoredLight));
        // Without an answer the change fails too, and tells why.
        match read {
            Some(Ok(Some(Setting::StoredLight(StoredLight {
                color: color @ StoredColor::One(_),
                ..
            })))) => Setting::StoredLight(StoredLight { color, ..wanted }),
            _ => asked,
        }
    }

    /// Saves the light in `setting` that was sent to the device in slot `index`, if
    /// it keeps its settings, once it was taken.
    ///
    /// If it failed, the device may have it all the same. The saved color is then
    /// unknown, unless the new one is the same.
    pub(super) fn save_light(&mut self, index: usize, setting: Setting, was_taken: bool) {
        let slot = &mut self.slots[index];
        let Setting::StoredLight(sent) = setting else {
            return;
        };
        if !slot.keeps(SettingKind::StoredLight) {
            return;
        }
        let saved = saved_light(&self.store, slot.key);
        let light = if was_taken {
            complete(sent, saved)
        } else {
            let Some(saved) = saved.filter(|saved| is_other_color(sent.color, saved.color)) else {
                return;
            };
            for setting in &mut slot.kept {
                if let Setting::StoredLight(light) = setting
                    && light.color == saved.color
                {
                    light.color = StoredColor::Unknown;
                }
            }
            StoredLight {
                color: StoredColor::Unknown,
                ..saved
            }
        };
        self.store.set(slot.key, Setting::StoredLight(light), None);
        self.follow_light_on();
        self.schedule_save();
    }
}

/// Writes the color of the light `read` from the device `key` into `store`, if the
/// device tells one that is not the saved one. Returns whether it did.
///
/// Else the app would keep a color that it knows is old, and show and send that one as
/// soon as the device does not tell its color any more.
pub(super) fn remember_color(store: &mut SettingsStore, key: DeviceKey, read: Setting) -> bool {
    let Setting::StoredLight(read) = read else {
        return false;
    };
    let saved = saved_light(store, key).unwrap_or(read);
    let light = StoredLight {
        color: read.color,
        ..saved
    };
    let is_new =
        matches!(read.color, StoredColor::One(_)) && saved_light(store, key) != Some(light);
    if is_new {
        store.set_read(key, Setting::StoredLight(light), None);
    }
    is_new
}

/// Returns `setting` of the device `key`, a light [completed](complete) with the one
/// in `store`.
pub(super) fn complete_setting(store: &SettingsStore, key: DeviceKey, setting: Setting) -> Setting {
    match setting {
        Setting::StoredLight(light) => {
            Setting::StoredLight(complete(light, saved_light(store, key)))
        }
        other => other,
    }
}

/// Returns the light `read` with what the keyboard did not tell taken from the
/// light `saved` last.
///
/// An unknown color becomes the saved one, if that is one color: a rainbow would
/// have been read. The saved effect comes back only while the light is off. One
/// that is on without an effect shows something the app does not know.
pub(super) fn complete(read: StoredLight, saved: Option<StoredLight>) -> StoredLight {
    let Some(saved) = saved else {
        return read;
    };
    let mut light = read;
    if read.color == StoredColor::Unknown && matches!(saved.color, StoredColor::One(_)) {
        light.color = saved.color;
    }
    if !read.is_on && read.effect.is_none() {
        light.effect = saved.effect;
        light.direction = saved.direction;
    }
    light
}

/// Returns the light of the device `key` in `store`.
pub(super) fn saved_light(store: &SettingsStore, key: DeviceKey) -> Option<StoredLight> {
    match store.get(key, SettingKind::StoredLight, None)? {
        Setting::StoredLight(light) => Some(light),
        _ => None,
    }
}

/// Tells whether both are one color, but not the same.
fn is_other_color(sent: StoredColor, saved: StoredColor) -> bool {
    matches!((sent, saved), (StoredColor::One(sent), StoredColor::One(saved)) if sent != saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_fills_only_what_the_keyboard_does_not_tell() {
        let saved = "on wave 100 3 right 00ccff";
        for (read, saved, expected) in [
            // The color, and nothing else that differs.
            ("on snow 40 5 - unknown", saved, "on snow 40 5 - 00ccff"),
            ("on snow 40 5 - rainbow", saved, "on snow 40 5 - rainbow"),
            (
                "on snow 40 5 - unknown",
                "on wave 100 3 right rainbow",
                "on snow 40 5 - unknown",
            ),
            (
                "on snow 40 5 - unknown",
                "on wave 100 3 right unknown",
                "on snow 40 5 - unknown",
            ),
            // The effect of a light that is off.
            ("off - 40 5 - unknown", saved, "off wave 40 5 right 00ccff"),
            ("off - 40 5 - rainbow", saved, "off wave 40 5 right rainbow"),
            (
                "off - 40 5 - rainbow",
                "off - 100 3 - 00ccff",
                "off - 40 5 - rainbow",
            ),
            // One that is off, but tells its effect.
            ("off snow 20 5 - unknown", saved, "off snow 20 5 - 00ccff"),
            // An effect that the app does not know, and the key colors.
            ("on - 40 5 - unknown", saved, "on - 40 5 - 00ccff"),
            (
                "on key_colors 40 5 - unknown",
                saved,
                "on key_colors 40 5 - 00ccff",
            ),
        ] {
            let light = complete(read.parse().unwrap(), Some(saved.parse().unwrap()));

            assert_eq!(light.to_string(), expected, "{read} with {saved}");
        }
    }

    #[test]
    fn complete_without_a_saved_light_changes_nothing() {
        for read in ["on snow 40 5 - unknown", "off - 40 5 - rainbow"] {
            let light = complete(read.parse().unwrap(), None);

            assert_eq!(light.to_string(), read);
        }
    }
}
