//! The equalizer curves of the user's own, kept while a preset is in use.
//!
//! The headsets have one curve per equalizer, and a preset overwrites it. So the
//! curve is asked for right before a preset is sent and written to the settings
//! file first; only then, because a driver may not be able to tell a preset of
//! another program from a curve of the user. It goes back to the headset only when
//! the user chooses "Custom", never on a connect.
//!
//! A preset whose bands were moved looks like a curve of the user's own. So the file says
//! whether the headset used a preset since the saved curve was last in use: what it has then
//! never replaces the saved one, unless the user saves it ("Save as Custom").
//!
//! A curve can take a second to write. The file says while it is written that the
//! headset may have a part of it, so that such a part never replaces the whole one,
//! also after a crash or a lost link.
//!
//! A file that cannot be written does not stop the change: the curve is still in
//! memory, and the file is tried again.

use mygearpanel_core::{
    Equalizer, GamePreset, HeadsetSetting, HeadsetSettingKind, MicPreset, Setting, SettingKind,
};

use super::{
    ChangeError, DeviceFailure, Environment, FailedAction, Msg, Slot, Worker, check, outcome,
};
use crate::settings_store::DeviceKey;

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Gets ready for `setting`, a preset or "Custom" of an equalizer of the headset
    /// in slot `index`: writes the user's own curve that it uses now to the file, or
    /// that a curve is on its way. Does nothing for another setting. A curve that
    /// is not in use stays as it is saved. Before "Custom" the headset is asked all the same:
    /// without an answer no curve is on its way.
    ///
    /// # Errors
    ///
    /// Returns the error if the headset does not tell its curve: `setting` must
    /// not be sent then.
    pub(super) fn save_custom_curve(
        &mut self,
        index: usize,
        setting: Setting,
    ) -> mygearpanel_core::Result<()> {
        let Some(equalizer) = equalizer_of_preset(setting) else {
            return Ok(());
        };
        let key = self.slots[index].key;
        let brings_back = self.chosen_curve(index, setting).is_some();
        let is_in_use = self.store.is_curve_in_use(key, equalizer);
        let mut is_changed = false;
        if (is_in_use || brings_back)
            && let Some(curve) = self.ask_patiently(index, |it| it.custom_curve(equalizer))?
            && is_in_use
            && !self.store.is_curve_unfinished(key, equalizer)
        {
            is_changed |= self.store.set_custom_curve(key, equalizer, curve);
        }
        if brings_back {
            is_changed |= self.store.set_curve_unfinished(key, equalizer, true);
        }
        // Now and not in a moment: the headset is about to forget it.
        if is_changed {
            self.save_now();
        }
        Ok(())
    }

    /// Notes that the headset in slot `index` has a whole curve again, if `setting`,
    /// which it took, gave it one: a preset, the saved curve or a band that the user
    /// moved.
    pub(super) fn finish_curve(&mut self, index: usize, setting: Setting) {
        let equalizer = match setting.kind() {
            SettingKind::Headset(HeadsetSettingKind::GamePreset) => Equalizer::Game,
            SettingKind::Headset(HeadsetSettingKind::MicPreset) => Equalizer::Mic,
            SettingKind::Headset(HeadsetSettingKind::EqualizerBand(equalizer, _)) => equalizer,
            _ => return,
        };
        let key = self.slots[index].key;
        if self.store.set_curve_unfinished(key, equalizer, false) {
            // A band over a part of the curve does not make it the user's own.
            if matches!(
                setting,
                Setting::Headset(HeadsetSetting::EqualizerBand { .. })
            ) {
                self.store.set_curve_in_use(key, equalizer, false);
            }
            self.schedule_save();
        }
    }

    /// Notes that the headset in slot `index` uses `setting`, if that is a preset or "Custom":
    /// whether the saved curve is in use.
    pub(super) fn follow_preset(&mut self, index: usize, setting: Setting) {
        let Some(equalizer) = equalizer_of_preset(setting) else {
            return;
        };
        let key = self.slots[index].key;
        let is_custom = setting == custom_of(equalizer);
        if self.store.custom_curve(key, equalizer).is_some()
            && self.store.set_curve_in_use(key, equalizer, is_custom)
        {
            self.schedule_save();
        }
    }

    /// Follows the presets that the headsets reported, e.g. one that another program chose.
    /// "Custom" says nothing: it can be a changed preset.
    pub(super) fn follow_reported_presets(&mut self) {
        for index in 0..self.slots.len() {
            for equalizer in Equalizer::ALL {
                let preset = self.slots[index].kept_value(equalizer.preset_kind());
                if let Some(preset) = preset.filter(|&it| it != custom_of(equalizer)) {
                    self.follow_preset(index, preset);
                }
            }
        }
    }

    /// Tells whether `equalizer` of the device in `slot` has a changed preset and not the
    /// saved curve.
    pub(super) fn is_changed_preset(&self, slot: &Slot, equalizer: Equalizer) -> bool {
        self.store.custom_curve(slot.key, equalizer).is_some()
            && !self.store.is_curve_in_use(slot.key, equalizer)
            && !self.store.is_curve_unfinished(slot.key, equalizer)
            && slot.kept_value(equalizer.preset_kind()) == Some(custom_of(equalizer))
    }

    /// Saves the changed preset that `equalizer` of the headset `key` has as the user's own
    /// curve, which is in use then. Nothing is written to the headset. Does nothing if
    /// it has no changed preset any more, e.g. after a backup was put back.
    pub(super) fn save_changed_preset(&mut self, key: DeviceKey, equalizer: Equalizer) {
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            return;
        };
        if !self.is_changed_preset(&self.slots[index], equalizer) {
            return;
        }
        let kind = equalizer.preset_kind();
        let curve = self
            .check_access(index, kind)
            .and_then(|()| self.ask_patiently(index, |device| device.custom_curve(equalizer)));
        let result = curve.as_ref().map(|_| ());
        self.log
            .note(|| format!("save the curve of {kind}: {}", outcome(&result)));
        match curve {
            Ok(Some(curve)) => {
                self.store.set_custom_curve(key, equalizer, curve);
                self.store.set_curve_in_use(key, equalizer, true);
                self.save_now();
                self.publish();
                self.note_success(key, FailedAction::Apply, Some(kind));
            }
            // It is a preset by now: the page has to show that one.
            Ok(None) => {
                self.read_after_change(index);
                self.publish();
            }
            Err(error) => {
                let error = ChangeError::from(error);
                self.report_failure(DeviceFailure {
                    device: key,
                    action: FailedAction::Apply,
                    setting: Some(kind),
                    reason: error.reason(),
                });
                if let ChangeError::Device(error) = error {
                    self.follow_failed_setting(index, kind, &error);
                }
            }
        }
    }

    /// Returns the saved curve that `setting` brings back to the device in slot
    /// `index`, if it asks for one.
    pub(super) fn chosen_curve(&self, index: usize, setting: Setting) -> Option<(Equalizer, &str)> {
        let equalizer = equalizer_of_custom(setting)?;
        let curve = self.store.custom_curve(self.slots[index].key, equalizer)?;
        Some((equalizer, curve))
    }

    /// Checks `setting` against what the device in slot `index` reported. "Custom"
    /// is no preset of its own, but it can be chosen when a curve is saved.
    pub(super) fn check_setting(
        &self,
        index: usize,
        setting: Setting,
    ) -> mygearpanel_core::Result<()> {
        let slot = &self.slots[index];
        if self.chosen_curve(index, setting).is_some() && slot.supported.contains(&setting.kind()) {
            return Ok(());
        }
        check(setting, &slot.capabilities, &slot.supported)
    }
}

/// Returns the setting that switches `equalizer` to the user's own curve.
pub(super) const fn custom_of(equalizer: Equalizer) -> Setting {
    Setting::Headset(match equalizer {
        Equalizer::Game => HeadsetSetting::GamePreset(GamePreset::Custom),
        Equalizer::Mic => HeadsetSetting::MicPreset(MicPreset::Custom),
    })
}

/// Returns the equalizer whose preset, or "Custom", is `setting`.
fn equalizer_of_preset(setting: Setting) -> Option<Equalizer> {
    let mut equalizers = Equalizer::ALL.into_iter();
    equalizers.find(|it| it.preset_kind() == setting.kind())
}

/// Returns the equalizer that `setting` switches to the user's own curve.
pub(crate) const fn equalizer_of_custom(setting: Setting) -> Option<Equalizer> {
    match setting {
        Setting::Headset(HeadsetSetting::GamePreset(GamePreset::Custom)) => Some(Equalizer::Game),
        Setting::Headset(HeadsetSetting::MicPreset(MicPreset::Custom)) => Some(Equalizer::Mic),
        _ => None,
    }
}
