//! What a keyboard that stores its light does not tell of it: the color, and
//! while the light is off also the effect.
//!
//! Such a keyboard keeps its settings itself and is read, but its [`StoredLight`]
//! goes into the settings file too, once the keyboard has taken it. Every light
//! that is read is completed from there ([`complete`]). The saved light is never
//! sent on its own, also not on connect.
//!
//! The completed color may be wrong: when it was changed with Fn on the keyboard
//! or by another program, nothing tells.

use mygearpanel_core::{Setting, SettingKind, StoredColor, StoredLight};

use super::{Environment, Msg, Worker};
use crate::settings_store::{DeviceKey, SettingsStore};

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Saves the light in `setting` that was sent to the device in slot `index`, if
    /// it keeps its settings, once it was taken.
    ///
    /// If it failed, the device may have it all the same. The saved color is then
    /// unknown, unless the new one is the same.
    pub(super) fn save_light(&mut self, index: usize, setting: Setting, was_taken: bool) {
        let slot = &mut self.slots[index];
        let (Setting::StoredLight(sent), Some(kept)) = (setting, slot.kept.as_mut()) else {
            return;
        };
        let saved = saved_light(&self.store, slot.key);
        let light = if was_taken {
            complete(sent, saved)
        } else {
            let Some(saved) = saved.filter(|saved| is_other_color(sent.color, saved.color)) else {
                return;
            };
            for setting in kept {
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
        self.schedule_save();
    }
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
fn complete(read: StoredLight, saved: Option<StoredLight>) -> StoredLight {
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
fn saved_light(store: &SettingsStore, key: DeviceKey) -> Option<StoredLight> {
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
