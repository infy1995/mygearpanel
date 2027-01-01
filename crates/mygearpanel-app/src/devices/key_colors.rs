//! The colors of single keys that a keyboard stores
//! ([`StoredEffects::key_colors`](mygearpanel_core::StoredEffects::key_colors)): how
//! they are changed, and how waiting changes of them and of the light are merged. When
//! they are read: see the `stored_tables` module.
//!
//! The keyboard shows its key colors or an effect. A change that also turns the key
//! colors on sends the colors first, so that the old ones never show, and then the
//! light, if the keyboard does not show them already. It is read for that, because
//! it can be changed with Fn, which nothing tells.

use std::fmt;

use mygearpanel_core::{
    Brightness, Equalizer, Error, KeyChange, KeyColors, KeyLayer, Setting, SettingKind,
    StoredColor, StoredEffect, StoredLight,
};

use super::backup::ChangeError;
use super::key_macros::MacroTask;
use super::key_pairs::PairChange;
use super::stored_keys::work_after;
use super::stored_light::{complete_setting, remember_color};
use super::stored_tables::Table;
use super::{
    DeviceFailure, Environment, FailedAction, FailureReason, Msg, Slot, Worker, is_link_error,
    outcome, replaces,
};
use crate::pair_pick::ShownPairs;
use crate::settings_store::DeviceKey;

/// A change the user asked for that was not sent yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    /// A new value of a setting.
    Setting(Setting),
    /// New colors of single keys.
    KeyColors(KeyColorChange),
    /// Another pair of keys, or one less.
    KeyPair(PairChange),
    /// Other work of a single key.
    StoredKey(KeyChange),
    /// Something to do with the macros that the keyboard stores.
    Macros(MacroTask),
    /// A changed preset of this equalizer to save as the curve of the user's own. It is
    /// saved with the changes that were asked before it, and with no later one.
    SaveCurve(Equalizer),
}

impl Slot {
    /// Tells whether the device is known to have made `change`, as it was read last.
    pub(super) fn has_already(&self, change: &Change) -> bool {
        match change {
            Change::Setting(setting) => self.kept.contains(setting),
            Change::KeyColors(change) => self.key_colors.as_ref().is_some_and(|known| {
                let mut colors = change.colors.iter();
                colors.all(|(part, color)| known.color(part) == Some(color))
            }),
            Change::KeyPair(change) => self
                .capabilities
                .key_pairs
                .zip(self.key_pairs.as_ref())
                .is_some_and(|(most, pairs)| ShownPairs::new(pairs, most, []).has_already(*change)),
            Change::StoredKey(change) => self.stored_keys.get(&change.layer).is_some_and(|keys| {
                // The work it has from the factory is read as the default. With Fn a key
                // without a shortcut has the one it has without Fn.
                let layers = [change.layer, KeyLayer::Plain];
                let mut known = layers.iter().filter_map(|it| self.stored_keys.get(it));
                let usual = known.find_map(|keys| keys.defaults.get(&change.part));
                let wanted = change.wanted.filter(|work| usual != Some(work));
                keys.works.get(&change.part) == Some(&work_after(wanted))
            }),
            Change::Macros(_) | Change::SaveCurve(_) => false,
        }
    }
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setting(setting) => write!(f, "{setting:?}"),
            Self::KeyColors(change) => {
                let count = change.colors.iter().count();
                write!(f, "{count} key colors, turn on: {}", change.turns_on)
            }
            Self::KeyPair(change) => write!(f, "key pair {change:?}"),
            Self::StoredKey(change) => write!(f, "key {change:?}"),
            Self::Macros(task) => write!(f, "macros {task:?}"),
            Self::SaveCurve(equalizer) => write!(f, "save curve {equalizer:?}"),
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
    pub(super) fn has_colors(&self) -> bool {
        self.colors.iter().next().is_some()
    }

    /// Tells whether there is anything to do for it.
    fn is_needed(&self) -> bool {
        self.turns_on || self.has_colors()
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Queues `setting`; it takes the place of the waiting ones it [`replaces`], but
    /// not of those that a curve is saved with.
    ///
    /// A light is newer than the wish to turn the key colors on, so that goes. The
    /// waiting colors themselves stay.
    pub(super) fn queue_setting(&mut self, key: DeviceKey, setting: Setting) {
        let is_save = |(other, waiting): &(DeviceKey, Change)| {
            *other == key && matches!(waiting, Change::SaveCurve(_))
        };
        let mut saves = self.pending.iter().filter(|it| is_save(it)).count();
        self.pending.retain_mut(|(other, waiting)| match waiting {
            _ if *other != key => true,
            Change::SaveCurve(_) => {
                saves -= 1;
                true
            }
            _ if saves > 0 => true,
            Change::Setting(old) => !replaces(setting.kind(), old.kind()),
            Change::KeyPair(_) | Change::StoredKey(_) | Change::Macros(_) => true,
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
            Change::Setting(_)
            | Change::KeyPair(_)
            | Change::StoredKey(_)
            | Change::Macros(_)
            | Change::SaveCurve(_) => true,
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
                self.report_failure(light_failed(key, reason));
            }
            return;
        };
        if change.has_colors() {
            let result = self.send_key_colors(index, &change.colors);
            self.log
                .note(|| format!("change key colors: {}", outcome(&result)));
            if let Err(error) = result {
                self.report_refused_colors(key, change.colors, error.reason());
                self.follow_failed_table(index, Table::KeyColors, &error);
                return;
            }
            // Without a read before, only these are known.
            let known = &mut self.slots[index].key_colors;
            known
                .get_or_insert_with(|| KeyColors::from_iter([]))
                .merge(change.colors.clone());
            self.publish();
            self.report(Msg::KeyColorsTaken(key, change.colors));
            self.note_success(key, FailedAction::ChangeKeyColors, None);
        }
        if change.turns_on {
            self.turn_key_colors_on(index, change.brightness);
        }
    }

    /// Reports that the keyboard `key` did not take `colors`, and why.
    fn report_refused_colors(&mut self, key: DeviceKey, colors: KeyColors, reason: FailureReason) {
        self.report(Msg::KeyColorsRefused(key, colors.clone()));
        let change = KeyColorChange {
            colors,
            turns_on: false,
            brightness: None,
        };
        self.report_failed_change(colors_failed(key, reason), Change::KeyColors(change));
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

    /// Checks that the device in slot `index` stores key colors, is there and may be
    /// talked to.
    fn check_key_colors(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        // They belong to the light that it stores.
        let kind = SettingKind::StoredLight;
        if !self.slots[index].stores(Table::KeyColors) {
            return Err(Error::UnsupportedSetting(kind));
        }
        self.check_access(index, kind)
    }

    /// Sends `colors` once, after a backup if there is one to make. The driver repeats
    /// what needs it.
    pub(super) fn send_key_colors(
        &mut self,
        index: usize,
        colors: &KeyColors,
    ) -> Result<(), ChangeError> {
        self.check_key_colors(index)?;
        self.save_backup(index)?;
        let device = self.slots[index].device.as_mut();
        Ok(device
            .ok_or(Error::Disconnected)?
            .change_key_colors(colors)?)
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
                self.note_success(key, FailedAction::Apply, Some(setting.kind()));
            }
            Err(error) => {
                self.log
                    .note(|| format!("read the light to turn the key colors on: {error}"));
                self.report_failure(light_failed(key, FailureReason::from_error(&error)));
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
        if let Some(read) = read
            && remember_color(&mut self.store, key, read)
        {
            self.keep(index, read);
            self.schedule_save();
        }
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

/// Returns the failure of `device` to take new key colors.
const fn colors_failed(device: DeviceKey, reason: FailureReason) -> DeviceFailure {
    DeviceFailure {
        device,
        action: FailedAction::ChangeKeyColors,
        setting: None,
        reason,
    }
}

/// Returns the failure of `device` to turn its key colors on.
const fn light_failed(device: DeviceKey, reason: FailureReason) -> DeviceFailure {
    DeviceFailure {
        device,
        action: FailedAction::Apply,
        setting: Some(SettingKind::StoredLight),
        reason,
    }
}
