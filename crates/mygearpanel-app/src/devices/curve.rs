//! The equalizer curves of the user's own, kept while a preset is in use.
//!
//! A headset such as the Arctis Nova 7 has one curve per equalizer, and a preset
//! overwrites it. So the curve is asked for right before a preset is sent and
//! saved with the settings; only then, because the driver cannot tell a preset
//! of another program from a curve of the user. It goes back to the headset only
//! when the user chooses "Custom", never on a connect.

use mygearpanel_core::{Equalizer, Error, GamePreset, HeadsetSetting, MicPreset, Setting};

use super::{Environment, Msg, Worker, check};

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Saves the user's own curve that the headset in slot `index` uses, if
    /// `setting` is a preset for the same equalizer.
    ///
    /// # Errors
    ///
    /// Returns the error if the headset does not tell its curve: the preset must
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
        let device = slot.device.as_mut().ok_or(Error::Disconnected)?;
        if let Some(curve) = device.custom_curve(equalizer)?
            && self.store.set_custom_curve(slot.key, equalizer, curve)
        {
            self.schedule_save();
        }
        Ok(())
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

/// Returns the equalizer that `setting` switches to the user's own curve.
pub(crate) const fn equalizer_of_custom(setting: Setting) -> Option<Equalizer> {
    match setting {
        Setting::Headset(HeadsetSetting::GamePreset(GamePreset::Custom)) => Some(Equalizer::Game),
        Setting::Headset(HeadsetSetting::MicPreset(MicPreset::Custom)) => Some(Equalizer::Mic),
        _ => None,
    }
}
