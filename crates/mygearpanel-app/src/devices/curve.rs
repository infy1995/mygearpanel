//! The equalizer curves of the user's own, kept while a preset is in use.
//!
//! The headsets have one curve per equalizer, and a preset overwrites it. So the
//! curve is asked for right before a preset is sent and written to the settings
//! file first; only then, because a driver may not be able to tell a preset of
//! another program from a curve of the user. It goes back to the headset only when
//! the user chooses "Custom", never on a connect.
//!
//! A curve can take a second to write. The file says while it is written that the
//! headset may have a part of it, so that such a part never replaces the whole one,
//! also after a crash or a lost link.
//!
//! A file that cannot be written does not stop the change: the curve is still in
//! memory, and the file is tried again.

use mygearpanel_core::{
    Equalizer, Error, GamePreset, HeadsetSetting, HeadsetSettingKind, MicPreset, Setting,
    SettingKind,
};

use super::{Environment, Msg, Worker, check};

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Gets ready for `setting`, a preset or "Custom" of an equalizer of the headset
    /// in slot `index`: writes the user's own curve that it uses now to the file, or
    /// that a curve is on its way. Does nothing for another setting.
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
        let kind = setting.kind();
        let mut equalizers = Equalizer::ALL.into_iter();
        let Some(equalizer) = equalizers.find(|it| it.preset_kind() == kind) else {
            return Ok(());
        };
        let slot = &mut self.slots[index];
        let key = slot.key;
        let is_tried_once = slot.reports_waking();
        let device = slot.device.as_mut().ok_or(Error::Disconnected)?;
        let curve = match device.custom_curve(equalizer) {
            Err(Error::Timeout) if !is_tried_once => device.custom_curve(equalizer)?,
            result => result?,
        };
        let mut is_changed = false;
        if let Some(curve) = curve
            && !self.store.is_curve_unfinished(key, equalizer)
        {
            is_changed |= self.store.set_custom_curve(key, equalizer, curve);
        }
        if self.chosen_curve(index, setting).is_some() {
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
            self.schedule_save();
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

/// Returns the equalizer that `setting` switches to the user's own curve.
pub(crate) const fn equalizer_of_custom(setting: Setting) -> Option<Equalizer> {
    match setting {
        Setting::Headset(HeadsetSetting::GamePreset(GamePreset::Custom)) => Some(Equalizer::Game),
        Setting::Headset(HeadsetSetting::MicPreset(MicPreset::Custom)) => Some(Equalizer::Mic),
        _ => None,
    }
}
