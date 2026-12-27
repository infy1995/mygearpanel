//! The colors of single keys that a keyboard stores
//! ([`StoredEffects::key_colors`](mygearpanel_core::StoredEffects::key_colors)): when
//! they are read, how they are changed, and how waiting changes of them and of the
//! light are merged.
//!
//! They are many requests, on the thread that serves all devices. So they are read
//! only when the page that shows them comes into view, when the keyboard is back
//! while it is in view, and after a change that failed; never on a timer. They live
//! in the keyboard: the app never saves them or sends them on its own.
//!
//! The keyboard shows its key colors or an effect. A change that also turns the key
//! colors on sends the colors first, so that the old ones never show, and then the
//! light, if the keyboard does not show them already. It is read for that, because
//! it can be changed with Fn, which nothing tells.

use std::fmt;
use std::mem;

use mygearpanel_core::{
    Brightness, Error, KeyColors, Setting, SettingKind, StoredColor, StoredEffect, StoredLight,
};

use super::backup::ChangeError;
use super::stored_light::complete_setting;
use super::{
    DeviceFailure, Environment, FailedAction, FailureReason, Msg, SettingsAccess, Slot, Worker,
    is_link_error, outcome, replaces,
};
use crate::settings_store::DeviceKey;

/// How many reads of the key colors in a row may fail until a keyboard that is only
/// found to be awake gets no more. The first may have failed because it slept.
const TABLE_TRIES: usize = 2;

/// A change the user asked for that was not sent yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    /// A new value of a setting.
    Setting(Setting),
    /// New colors of single keys.
    KeyColors(KeyColorChange),
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setting(setting) => write!(f, "{setting:?}"),
            Self::KeyColors(change) => {
                let count = change.colors.iter().count();
                write!(f, "{count} key colors, turn on: {}", change.turns_on)
            }
        }
    }
}

/// New colors of single keys, and whether the keyboard should show them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KeyColorChange {
    /// The keys to change; none if the key colors are only turned on.
    pub(super) colors: KeyColors,
    /// Whether the keyboard shows its key colors after it, whatever it shows now.
    pub(super) turns_on: bool,
    /// The brightness for that, if the user chose one with a light that this change
    /// took the place of. Otherwise the brightness stays.
    pub(super) brightness: Option<Brightness>,
}

impl KeyColorChange {
    fn has_colors(&self) -> bool {
        self.colors.iter().next().is_some()
    }

    /// Tells whether there is anything to do for it.
    fn is_needed(&self) -> bool {
        self.turns_on || self.has_colors()
    }
}

impl Slot {
    /// Tells whether the device stores colors of single keys.
    fn has_key_colors(&self) -> bool {
        let stored = self.capabilities.lighting.and_then(|caps| caps.stored);
        stored.is_some_and(|stored| stored.key_colors)
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Queues `setting`; it takes the place of the waiting ones it [`replaces`].
    ///
    /// A light is newer than the wish to turn the key colors on, so that goes. The
    /// waiting colors themselves stay.
    pub(super) fn queue_setting(&mut self, key: DeviceKey, setting: Setting) {
        self.pending.retain_mut(|(other, waiting)| match waiting {
            _ if *other != key => true,
            Change::Setting(old) => !replaces(setting.kind(), old.kind()),
            Change::KeyColors(old) => {
                if setting.kind() == SettingKind::StoredLight {
                    old.turns_on = false;
                    old.brightness = None;
                }
                old.is_needed()
            }
        });
        self.pending.push((key, Change::Setting(setting)));
    }

    /// Queues new key colors, merged with the waiting ones: for the same key the newer
    /// color counts, and a wish to turn them on stays. If they are turned on, a waiting
    /// light has no use any more but for its brightness.
    pub(super) fn queue_key_colors(&mut self, key: DeviceKey, colors: KeyColors, turns_on: bool) {
        let mut change = KeyColorChange {
            colors: KeyColors::from_iter([]),
            turns_on,
            brightness: None,
        };
        self.pending.retain(|(other, waiting)| match waiting {
            _ if *other != key => true,
            Change::Setting(Setting::StoredLight(light)) if turns_on => {
                change.brightness = Some(light.brightness);
                false
            }
            Change::Setting(_) => true,
            Change::KeyColors(old) => {
                change.colors.merge(old.colors.clone());
                change.turns_on |= old.turns_on;
                change.brightness = change.brightness.or(old.brightness);
                false
            }
        });
        change.colors.merge(colors);
        if change.is_needed() {
            self.pending.push((key, Change::KeyColors(change)));
        }
    }

    /// Makes a change the user asked for: the colors, then the light. Without the
    /// colors no light is sent.
    pub(super) fn change_key_colors(&mut self, key: DeviceKey, change: KeyColorChange) {
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            let reason = FailureReason::NotConnected;
            if change.has_colors() {
                self.report_refused_colors(key, change.colors, reason);
            } else {
                self.report(light_failed(key, reason));
            }
            return;
        };
        if change.has_colors() {
            let result = self.send_key_colors(index, &change.colors);
            self.log
                .note(|| format!("change key colors: {}", outcome(&result)));
            if let Err(error) = result {
                self.report_refused_colors(key, change.colors, error.reason());
                self.follow_failed_colors(index, &error);
                return;
            }
            // Without a read before, only these are known.
            let known = &mut self.slots[index].key_colors;
            known
                .get_or_insert_with(|| KeyColors::from_iter([]))
                .merge(change.colors.clone());
            self.publish();
            self.report(Msg::KeyColorsTaken(key, change.colors));
        }
        if change.turns_on {
            self.turn_key_colors_on(index, change.brightness);
        }
    }

    /// Reports that the keyboard `key` did not take `colors`, and why.
    fn report_refused_colors(&mut self, key: DeviceKey, colors: KeyColors, reason: FailureReason) {
        self.report(Msg::KeyColorsRefused(key, colors));
        self.report(colors_failed(key, reason));
    }

    /// Sends `change` like [`Self::change_key_colors`], but reports and reads nothing
    /// afterwards: the app exits.
    pub(super) fn send_key_color_change(
        &mut self,
        index: usize,
        change: &KeyColorChange,
    ) -> Result<(), ChangeError> {
        if change.has_colors() {
            self.send_key_colors(index, &change.colors)?;
        }
        if change.turns_on {
            let (light, is_shown) = self.light_with_key_colors(index, change.brightness)?;
            if is_shown {
                self.save_shown_light(index, light);
            } else {
                self.send_change(index, Setting::StoredLight(light))?;
            }
        }
        Ok(())
    }

    /// Plans to read the key colors of the device in slot `index`, which is back. Not if
    /// they could not be read [`TABLE_TRIES`] times in a row: a keyboard that answers
    /// everything else would count as silent and as back again and again.
    pub(super) fn plan_key_colors_on_connect(&mut self, index: usize) {
        if self.slots[index].key_colors_misses < TABLE_TRIES {
            self.plan_key_colors(index);
        }
    }

    /// Plans to read the key colors of the device in slot `index` in this turn, if
    /// the page shows them.
    fn plan_key_colors(&mut self, index: usize) {
        self.key_colors_due |= self.stored_light_in_view == Some(self.slots[index].key);
    }

    /// Reads the key colors that the page shows, if that is planned. Where they cannot
    /// be read, those that were read last stay.
    pub(super) fn read_due_key_colors(&mut self) {
        if !mem::take(&mut self.key_colors_due) {
            return;
        }
        let in_view = self.stored_light_in_view;
        let mut slots = self.slots.iter();
        let Some(index) = slots.position(|slot| Some(slot.key) == in_view) else {
            return;
        };
        let slot = &mut self.slots[index];
        if !slot.connected || slot.access == SettingsAccess::Closed || !slot.has_key_colors() {
            return;
        }
        let Some(device) = slot.device.as_mut() else {
            return;
        };
        let result = device.key_colors();
        let name = &slot.info.name;
        self.log.note(|| {
            let result = result.as_ref().map(|_| ()).map_err(ToString::to_string);
            format!("asked {name} for its key colors: {result:?}")
        });
        if result.is_err() {
            slot.key_colors_misses += 1;
        }
        match result {
            Ok(colors) => {
                slot.key_colors_misses = 0;
                slot.key_colors = Some(colors);
            }
            Err(error) if is_link_error(&error) => self.lose_link(index, &error),
            Err(_) => {}
        }
        // Events that came with the answers wake nobody.
        self.events_waiting = true;
        self.publish();
    }

    /// Checks that the device in slot `index` stores key colors, is there and may be
    /// talked to.
    fn check_key_colors(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        // They belong to the light that it stores.
        let kind = SettingKind::StoredLight;
        if !self.slots[index].has_key_colors() {
            return Err(Error::UnsupportedSetting(kind));
        }
        self.check_access(index, kind)
    }

    /// Sends `colors` once, after a backup if there is one to make. The driver repeats
    /// what needs it.
    fn send_key_colors(&mut self, index: usize, colors: &KeyColors) -> Result<(), ChangeError> {
        self.check_key_colors(index)?;
        self.save_backup(index)?;
        let device = self.slots[index].device.as_mut();
        Ok(device
            .ok_or(Error::Disconnected)?
            .change_key_colors(colors)?)
    }

    /// Follows the `error` of a change of key colors. The device may have taken them
    /// all the same.
    fn follow_failed_colors(&mut self, index: usize, error: &ChangeError) {
        let ChangeError::Device(error) = error else {
            return;
        };
        if !self.can_have_been_asked(index) {
            return;
        }
        if is_link_error(error) {
            self.lose_link(index, error);
        } else {
            self.plan_key_colors(index);
        }
    }

    /// Lets the keyboard in slot `index` show its key colors, with `brightness` or the
    /// one it has. That is answered like every change of its light, also when it shows
    /// them already.
    fn turn_key_colors_on(&mut self, index: usize, brightness: Option<Brightness>) {
        let key = self.slots[index].key;
        match self.light_with_key_colors(index, brightness) {
            Ok((light, false)) => self.apply_requested(key, Setting::StoredLight(light)),
            Ok((light, true)) => {
                self.save_shown_light(index, light);
                let setting = Setting::StoredLight(light);
                self.keep(index, setting);
                self.publish();
                self.report(Msg::SettingTaken(key, setting));
            }
            Err(error) => {
                self.log
                    .note(|| format!("read the light to turn the key colors on: {error}"));
                self.report(light_failed(key, FailureReason::from_error(&error)));
                if is_link_error(&error) && self.can_have_been_asked(index) {
                    self.lose_link(index, &error);
                }
            }
        }
    }

    /// Saves the `light` with key colors that the keyboard in slot `index` shows already,
    /// unless it is saved. They may have been turned on outside the app, and once the
    /// light is off the keyboard does not tell what it showed.
    fn save_shown_light(&mut self, index: usize, light: StoredLight) {
        let setting = Setting::StoredLight(light);
        let key = self.slots[index].key;
        if self.store.get(key, setting.kind(), None) != Some(setting) {
            self.save_light(index, setting, true);
        }
    }

    /// Reads the light of the keyboard in slot `index` and returns it with its key
    /// colors turned on, and whether it shows them like that already.
    ///
    /// Speed and color stay, and without a `brightness` that too. A color that nobody
    /// knows cannot be sent: it becomes the rainbow (sonix.md, "Decisions").
    fn light_with_key_colors(
        &mut self,
        index: usize,
        brightness: Option<Brightness>,
    ) -> mygearpanel_core::Result<(StoredLight, bool)> {
        self.check_key_colors(index)?;
        let read = self.read(index, SettingKind::StoredLight)?;
        let key = self.slots[index].key;
        let Some(Setting::StoredLight(light)) =
            read.map(|read| complete_setting(&self.store, key, read))
        else {
            return Err(Error::Protocol {
                message: "the keyboard does not tell its light".to_owned(),
            });
        };
        let brightness = brightness.unwrap_or(light.brightness);
        let shows_key_colors = light.is_on && light.effect == Some(StoredEffect::KeyColors);
        if shows_key_colors && light.brightness == brightness {
            return Ok((light, true));
        }
        let light = StoredLight {
            is_on: true,
            effect: Some(StoredEffect::KeyColors),
            brightness,
            direction: None,
            color: match light.color {
                StoredColor::Unknown => StoredColor::Rainbow,
                known => known,
            },
            ..light
        };
        Ok((light, false))
    }
}

/// Returns the message that `device` did not take new key colors.
const fn colors_failed(device: DeviceKey, reason: FailureReason) -> Msg {
    Msg::ApplyFailed(DeviceFailure {
        device,
        action: FailedAction::ChangeKeyColors,
        setting: None,
        reason,
    })
}

/// Returns the message that `device` did not turn its key colors on.
const fn light_failed(device: DeviceKey, reason: FailureReason) -> Msg {
    Msg::ApplyFailed(DeviceFailure {
        device,
        action: FailedAction::Apply,
        setting: Some(SettingKind::StoredLight),
        reason,
    })
}
