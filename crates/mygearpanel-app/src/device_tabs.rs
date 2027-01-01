//! The tabs on the page of a device: which there are, and which one shows a setting.
//!
//! This is the only place that decides it. A tab stands for the part of the device whose
//! behaviour is changed there, and it is there when the device declares something for it.
//! The kind of the device does not matter, so a new one gets its tabs from its driver;
//! only a mouse always has its tab "Sensor", also before it told what it can do. Every device
//! has the tab "Device", from the start.

use mygearpanel_core::{DeviceKind, Equalizer, HeadsetSettingKind, SettingKind};
use mygearpanel_i18n::Strings;

use crate::devices::DeviceView;
use crate::snap_tap_page::pairs_layout;
use crate::stored_light_page::stored_effects;
use crate::stored_works::stored_keys_of;

/// A tab shown for the selected device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DeviceTab {
    /// Sensitivity and lift-off distance of a mouse.
    #[default]
    Sensor,
    /// The buttons and the wheel of a mouse.
    Buttons,
    /// RGB lighting and brightness.
    Lighting,
    /// What the keys and the control wheel of a keyboard do, and how all of them react.
    Keys,
    /// The pairs of keys of a keyboard of which not both work.
    SnapTap,
    /// Monochrome OLED display.
    Display,
    /// What the wearer of a headset hears.
    Sound,
    /// The microphone of a headset.
    Microphone,
    /// The wheel and the button of a headset.
    Controls,
    /// The battery and what the app does with its level.
    Battery,
    /// Who controls the device, what belongs to no part of it, and how it is connected.
    Device,
}

impl DeviceTab {
    /// Every tab, in the order on the page.
    pub const ALL: [Self; 11] = [
        Self::Sensor,
        Self::Buttons,
        Self::Lighting,
        Self::Keys,
        Self::SnapTap,
        Self::Display,
        Self::Sound,
        Self::Microphone,
        Self::Controls,
        Self::Battery,
        Self::Device,
    ];
}

/// Returns the name of `tab`.
pub(crate) const fn tab_name(tab: DeviceTab, strings: &Strings) -> &'static str {
    match tab {
        DeviceTab::Sensor => strings.sensor,
        DeviceTab::Buttons => strings.buttons,
        DeviceTab::Lighting => strings.lighting,
        DeviceTab::Keys => strings.keys,
        DeviceTab::SnapTap => strings.snap_tap,
        DeviceTab::Display => strings.display,
        DeviceTab::Sound => strings.sound,
        DeviceTab::Microphone => strings.microphone,
        DeviceTab::Controls => strings.controls,
        DeviceTab::Battery => strings.battery,
        DeviceTab::Device => strings.device,
    }
}

/// Returns the tab that shows the setting `kind`.
pub(crate) const fn tab_of(kind: SettingKind) -> DeviceTab {
    match kind {
        SettingKind::Dpi
        | SettingKind::DpiXy
        | SettingKind::DpiLevels
        | SettingKind::LiftOff
        | SettingKind::Surface => DeviceTab::Sensor,
        SettingKind::Switches | SettingKind::ScrollGuard => DeviceTab::Buttons,
        SettingKind::Lighting | SettingKind::Brightness | SettingKind::StoredLight => {
            DeviceTab::Lighting
        }
        SettingKind::Debounce => DeviceTab::Keys,
        SettingKind::PollingRate | SettingKind::Sleep => DeviceTab::Device,
        SettingKind::Headset(kind) => tab_of_headset(kind),
    }
}

const fn tab_of_headset(kind: HeadsetSettingKind) -> DeviceTab {
    use HeadsetSettingKind as Kind;

    match kind {
        Kind::NoiseCancellation
        | Kind::NoiseCancellationBalance
        | Kind::HearingBoost
        | Kind::HearingBoostMode
        | Kind::HearingBoostLevel
        | Kind::VolumeLimiter
        | Kind::GamePreset
        | Kind::EqualizerBand(Equalizer::Game, _) => DeviceTab::Sound,
        Kind::MicMuted
        | Kind::MicSensitivity
        | Kind::MicMonitoring
        | Kind::NoiseGate
        | Kind::NoiseGateLevel
        | Kind::MicPreset
        | Kind::EqualizerBand(Equalizer::Mic, _) => DeviceTab::Microphone,
        Kind::Wheel | Kind::Button => DeviceTab::Controls,
        Kind::AutoShutOff
        | Kind::WakeOnMotion
        | Kind::HubLight(_)
        | Kind::MuteLedBrightness
        | Kind::BluetoothOnPowerUp
        | Kind::BluetoothCallAttenuation => DeviceTab::Device,
    }
}

/// Returns the tabs of `view`, in the order on the page.
pub(crate) fn tabs_of(view: &DeviceView) -> Vec<DeviceTab> {
    let all = DeviceTab::ALL.into_iter();
    all.filter(|&tab| has_tab(view, tab)).collect()
}

/// Returns whether `view` has anything for `tab`.
fn has_tab(view: &DeviceView, tab: DeviceTab) -> bool {
    match tab {
        // A mouse that was asleep when it was found has told no settings yet.
        DeviceTab::Sensor => has_setting_on(view, tab) || view.info.kind == DeviceKind::Mouse,
        DeviceTab::Lighting => has_lighting(view),
        DeviceTab::Keys => {
            view.control.is_some_and(|can| can.keys)
                || stored_keys_of(view).is_some()
                || has_setting_on(view, tab)
                // Its keys can be tested.
                || view.layout.is_some()
        }
        DeviceTab::SnapTap => pairs_layout(view).is_some(),
        DeviceTab::Display => view.capabilities.oled.is_some(),
        DeviceTab::Buttons | DeviceTab::Sound | DeviceTab::Microphone | DeviceTab::Controls => {
            has_setting_on(view, tab)
        }
        DeviceTab::Battery => view.capabilities.battery,
        // How it is connected is always known.
        DeviceTab::Device => true,
    }
}

/// Returns whether `view` supports a setting that `tab` shows.
fn has_setting_on(view: &DeviceView, tab: DeviceTab) -> bool {
    view.supported.iter().any(|&kind| tab_of(kind) == tab)
}

/// Returns whether `view` has lights that can be changed, by itself or by
/// MyGearPanel.
fn has_lighting(view: &DeviceView) -> bool {
    view.control.is_some()
        || stored_effects(view).is_some()
        || view.capabilities.lighting.is_some_and(|caps| {
            view.supported.contains(&SettingKind::Lighting)
                || (caps.brightness.is_independent()
                    && view.supported.contains(&SettingKind::Brightness))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{SampleState, devices_in};

    #[test]
    fn tabs_of_every_sample_device_follow_what_it_declares() {
        use DeviceTab as Tab;

        let cases = [
            (
                SampleState::Connected,
                vec![Tab::Sensor, Tab::Buttons, Tab::Battery, Tab::Device],
            ),
            (
                SampleState::Keyboard,
                vec![Tab::Lighting, Tab::Keys, Tab::Device],
            ),
            (
                SampleState::KeyboardControlled,
                vec![Tab::Lighting, Tab::Keys, Tab::Device],
            ),
            (
                SampleState::KeyboardOneColor,
                vec![Tab::Lighting, Tab::Keys, Tab::Display, Tab::Device],
            ),
            (
                SampleState::KeyboardLights,
                vec![Tab::Lighting, Tab::Keys, Tab::Display, Tab::Device],
            ),
            (
                SampleState::KeyboardWireless,
                vec![
                    Tab::Lighting,
                    Tab::Keys,
                    Tab::SnapTap,
                    Tab::Battery,
                    Tab::Device,
                ],
            ),
            (
                SampleState::Headset,
                vec![
                    Tab::Sound,
                    Tab::Microphone,
                    Tab::Controls,
                    Tab::Battery,
                    Tab::Device,
                ],
            ),
            (
                SampleState::HeadsetSimple,
                vec![Tab::Sound, Tab::Microphone, Tab::Battery, Tab::Device],
            ),
        ];

        for (state, tabs) in cases {
            assert_eq!(tabs_of(&devices_in(state)[0]), tabs, "{state:?}");
        }
    }

    #[test]
    fn device_that_declares_nothing_has_the_tab_device_alone() {
        for mut view in devices_in(SampleState::Several).split_off(1) {
            view.capabilities.battery = false;
            for connection in [view.connection, None] {
                view.connection = connection;
                assert_eq!(tabs_of(&view), [DeviceTab::Device], "{}", view.info.name);
            }
        }
    }

    #[test]
    fn tabs_do_not_depend_on_a_version_that_was_read() {
        for state in [SampleState::Connected, SampleState::KeyboardOneColor] {
            let mut view = devices_in(state).remove(0);
            let before = tabs_of(&view);
            view.firmware.clear();
            assert_eq!(tabs_of(&view), before, "{state:?}");
        }
    }

    #[test]
    fn mouse_without_buttons_options_has_no_buttons_tab() {
        let mut mouse = devices_in(SampleState::Connected).remove(0);
        mouse
            .supported
            .retain(|&kind| tab_of(kind) != DeviceTab::Buttons);

        assert_eq!(
            tabs_of(&mouse),
            [DeviceTab::Sensor, DeviceTab::Battery, DeviceTab::Device]
        );
    }

    #[test]
    fn mouse_that_told_no_settings_yet_has_its_sensor_tab() {
        let mut mouse = devices_in(SampleState::NotConnected).remove(0);
        mouse.supported.clear();

        assert_eq!(tabs_of(&mouse)[0], DeviceTab::Sensor);
    }
}
