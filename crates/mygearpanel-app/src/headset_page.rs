//! The settings of the selected headset on the main page.
//!
//! The headset keeps its settings itself: the page shows what it reported,
//! and until it reports a change, the value the user asked for. A setting
//! that was not read yet (the headset is off) is left out.

use mygearpanel_core::{
    AutoShutOff, ButtonFunction, Equalizer, Gain, GamePreset, HeadsetSetting, HeadsetSettingKind,
    HearingBoostMode, HubLight, Level, MicPreset, Setting, SettingKind, WheelFunction,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{self, Badge, Card, Choices, Switch};

use crate::app::{DeviceTab, HelpTopic, Msg};
use crate::devices::DeviceView;
use crate::setting_rows::{device_page, percent_row, with_help};
use crate::settings_store::DeviceKey;

/// Which quiet game sounds are amplified, in the order shown.
const HEARING_BOOST_MODES: [HearingBoostMode; 3] = [
    HearingBoostMode::Footsteps,
    HearingBoostMode::Gunshots,
    HearingBoostMode::Legacy,
];

/// What the wheel can change, in the order shown.
const WHEEL_FUNCTIONS: [WheelFunction; 5] = [
    WheelFunction::MicMonitoring,
    WheelFunction::GameChatMix,
    WheelFunction::Bass,
    WheelFunction::Treble,
    WheelFunction::NoiseGate,
];

/// What the button can do, in the order shown.
const BUTTON_FUNCTIONS: [ButtonFunction; 3] = [
    ButtonFunction::NoiseCancellation,
    ButtonFunction::NextPreset,
    ButtonFunction::NoiseGate,
];

/// Presets for the game sound, in the order shown.
const GAME_PRESETS: [GamePreset; 4] = [
    GamePreset::Signature,
    GamePreset::Bass,
    GamePreset::BassAndTreble,
    GamePreset::Vocal,
];

/// Presets for the microphone, in the order shown.
const MIC_PRESETS: [MicPreset; 4] = [
    MicPreset::Signature,
    MicPreset::Full,
    MicPreset::Clarity,
    MicPreset::Smooth,
];

/// Frequencies of the bands of the game equalizer, in hertz.
const GAME_FREQUENCIES: [u16; 10] = [32, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Frequencies of the bands of the microphone equalizer, in hertz.
const MIC_FREQUENCIES: [u16; 10] = [100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300];

/// Distance between two gains a band can be set to, in tenths of a decibel.
const GAIN_STEP: i32 = 5;

/// When the headset can switch itself off, in the order shown.
const AUTO_SHUT_OFFS: [AutoShutOff; 5] = [
    AutoShutOff::Never,
    AutoShutOff::After5Minutes,
    AutoShutOff::After10Minutes,
    AutoShutOff::After20Minutes,
    AutoShutOff::After30Minutes,
];

/// Returns the tabs of the headset `view`: those with a setting it supports.
pub(crate) fn tabs(view: &DeviceView) -> impl Iterator<Item = DeviceTab> {
    [
        DeviceTab::Sound,
        DeviceTab::Microphone,
        DeviceTab::Controls,
        DeviceTab::Device,
    ]
    .into_iter()
    .filter(|&tab| {
        view.supported.iter().any(|kind| match kind {
            SettingKind::Headset(kind) => tab_of(*kind) == tab,
            _ => false,
        })
    })
}

/// Returns the tab that shows `kind`.
const fn tab_of(kind: HeadsetSettingKind) -> DeviceTab {
    use HeadsetSettingKind as Kind;

    match kind {
        Kind::NoiseCancellation
        | Kind::NoiseCancellationBalance
        | Kind::HearingBoost
        | Kind::HearingBoostMode
        | Kind::HearingBoostLevel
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
        Kind::AutoShutOff | Kind::WakeOnMotion | Kind::HubLight(_) => DeviceTab::Device,
    }
}

/// Returns the settings of `view` with those in `asked`, which the headset
/// has not reported yet, in place of the reported ones.
pub(crate) fn shown_settings(view: &DeviceView, asked: &[HeadsetSetting]) -> Vec<HeadsetSetting> {
    reported(view)
        .map(|setting| {
            asked
                .iter()
                .copied()
                .find(|asked| asked.kind() == setting.kind())
                .unwrap_or(setting)
        })
        .collect()
}

/// Returns the settings the headset `view` reported.
pub(crate) fn reported(view: &DeviceView) -> impl Iterator<Item = HeadsetSetting> {
    view.settings.iter().filter_map(|setting| match setting {
        Setting::Headset(setting) => Some(*setting),
        _ => None,
    })
}

/// Returns whether the microphone of the headset `view` is muted. While the
/// headset is off that is not known.
pub(crate) fn is_mic_muted(view: &DeviceView) -> bool {
    view.connection.is_some() && reported(view).any(|it| it == HeadsetSetting::MicMuted(true))
}

/// Returns the content of `tab` of the headset `view`, showing `settings`.
/// `notice` says why the controls are disabled, `help` which explanation is
/// open.
pub(crate) fn tab(
    tab: DeviceTab,
    view: &DeviceView,
    settings: Vec<HeadsetSetting>,
    notice: Option<&str>,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let page = Page {
        key: view.key,
        enabled: view.connection.is_some(),
        is_mic_muted: is_mic_muted(view),
        settings,
        help,
        strings,
    };
    let cards = match tab {
        DeviceTab::Sound => vec![
            page.noise_cancellation(),
            page.hearing_boost(),
            page.equalizer(Equalizer::Game),
        ],
        DeviceTab::Microphone => vec![
            page.microphone(),
            page.noise_gate(),
            page.equalizer(Equalizer::Mic),
        ],
        DeviceTab::Controls => vec![page.wheel(), page.button()],
        DeviceTab::Device => vec![page.power(), page.hub_lights()],
        DeviceTab::Sensor
        | DeviceTab::Lighting
        | DeviceTab::Keys
        | DeviceTab::Oled
        | DeviceTab::Battery => Vec::new(),
    };
    device_page(cards.into_iter().flatten().collect(), notice)
}

/// What the cards of a headset need.
struct Page<'a> {
    key: DeviceKey,
    enabled: bool,
    is_mic_muted: bool,
    settings: Vec<HeadsetSetting>,
    help: Option<HelpTopic>,
    strings: &'a Strings,
}

impl Page<'_> {
    fn find<T>(&self, value: impl Fn(HeadsetSetting) -> Option<T>) -> Option<T> {
        self.settings.iter().copied().find_map(value)
    }

    /// Returns a switch that sends `setting` with the other state.
    fn switch(
        &self,
        name: &str,
        on: bool,
        setting: impl Fn(bool) -> HeadsetSetting,
    ) -> Switch<Msg> {
        let switch = Switch::new(name, on);
        if self.enabled {
            switch.on_toggle(change(self.key, setting(!on)))
        } else {
            switch
        }
    }

    /// Returns buttons for `values`, with `current` chosen.
    fn choices<T: Copy + PartialEq>(
        &self,
        values: &[T],
        current: T,
        enabled: bool,
        label: impl Fn(T) -> &'static str,
        setting: impl Fn(T) -> HeadsetSetting,
    ) -> Choices<Msg> {
        let selected = values.iter().position(|&value| value == current);
        Choices::new(
            values
                .iter()
                .map(|&value| (label(value).to_owned(), change(self.key, setting(value)))),
            selected.unwrap_or(values.len()),
        )
        .enabled(self.enabled && enabled)
    }

    /// Returns a slider for `level`, usable while `enabled`.
    fn level(
        &self,
        name: &str,
        level: Level,
        enabled: bool,
        setting: impl Fn(Level) -> HeadsetSetting + Copy + 'static,
    ) -> Element<Msg> {
        let key = self.key;
        percent_row(name, level.get(), self.enabled && enabled, move |percent| {
            // The slider ends at the highest level.
            change(key, setting(Level::new(percent).unwrap_or(level)))
        })
    }

    fn noise_cancellation(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let on = self.find(|setting| match setting {
            HeadsetSetting::NoiseCancellation(on) => Some(on),
            _ => None,
        })?;
        let mut card = Card::new().switch(self.switch(
            strings.noise_cancellation,
            on,
            HeadsetSetting::NoiseCancellation,
        ));
        if let Some(balance) = self.find(|setting| match setting {
            HeadsetSetting::NoiseCancellationBalance(level) => Some(level),
            _ => None,
        }) {
            card = card.child(self.level(
                strings.noise_cancellation_level,
                balance,
                on,
                HeadsetSetting::NoiseCancellationBalance,
            ));
            let hint = strings.noise_cancellation_hint;
            card = with_help(card, HelpTopic::NoiseCancellation, hint, self.help);
        }
        Some(card.into())
    }

    fn hearing_boost(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let on = self.find(|setting| match setting {
            HeadsetSetting::HearingBoost(on) => Some(on),
            _ => None,
        })?;
        let mut card = Card::new().switch(self.switch(
            strings.hearing_boost,
            on,
            HeadsetSetting::HearingBoost,
        ));
        if let Some(mode) = self.find(|setting| match setting {
            HeadsetSetting::HearingBoostMode(mode) => Some(mode),
            _ => None,
        }) {
            let label = |mode| match mode {
                HearingBoostMode::Footsteps => strings.hearing_boost_footsteps,
                HearingBoostMode::Gunshots => strings.hearing_boost_gunshots,
                HearingBoostMode::Legacy => strings.hearing_boost_legacy,
            };
            card = card.child(self.choices(
                &HEARING_BOOST_MODES,
                mode,
                on,
                label,
                HeadsetSetting::HearingBoostMode,
            ));
        }
        if let Some(level) = self.find(|setting| match setting {
            HeadsetSetting::HearingBoostLevel(level) => Some(level),
            _ => None,
        }) {
            card = card.child(self.level(
                strings.hearing_boost_level,
                level,
                on,
                HeadsetSetting::HearingBoostLevel,
            ));
        }
        let hint = strings.hearing_boost_hint;
        Some(with_help(card, HelpTopic::HearingBoost, hint, self.help).into())
    }

    fn microphone(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let sensitivity = self.find(|setting| match setting {
            HeadsetSetting::MicSensitivity(level) => Some(level),
            _ => None,
        });
        let monitoring = self.find(|setting| match setting {
            HeadsetSetting::MicMonitoring(level) => Some(level),
            _ => None,
        });
        if sensitivity.is_none() && monitoring.is_none() {
            return None;
        }
        let mut card = Card::new().title(strings.microphone);
        if self.is_mic_muted {
            card = card.badge(Badge::new(Glyph::MIC_OFF, strings.mic_muted));
        }
        if let Some(level) = sensitivity {
            card = card.child(self.level(
                strings.mic_sensitivity,
                level,
                true,
                HeadsetSetting::MicSensitivity,
            ));
        }
        if let Some(level) = monitoring {
            card = card.child(self.level(
                strings.mic_monitoring,
                level,
                true,
                HeadsetSetting::MicMonitoring,
            ));
            let hint = strings.mic_monitoring_hint;
            card = with_help(card, HelpTopic::Microphone, hint, self.help);
        }
        Some(card.into())
    }

    fn noise_gate(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let on = self.find(|setting| match setting {
            HeadsetSetting::NoiseGate(on) => Some(on),
            _ => None,
        })?;
        let mut card =
            Card::new().switch(self.switch(strings.noise_gate, on, HeadsetSetting::NoiseGate));
        if let Some(level) = self.find(|setting| match setting {
            HeadsetSetting::NoiseGateLevel(level) => Some(level),
            _ => None,
        }) {
            card = card.child(self.level(
                strings.noise_gate_level,
                level,
                on,
                HeadsetSetting::NoiseGateLevel,
            ));
        }
        let hint = strings.noise_gate_hint;
        Some(with_help(card, HelpTopic::NoiseGate, hint, self.help).into())
    }

    fn equalizer(&self, equalizer: Equalizer) -> Option<Element<Msg>> {
        let strings = self.strings;
        let (presets, frequencies) = match equalizer {
            Equalizer::Game => (self.game_presets(), GAME_FREQUENCIES),
            Equalizer::Mic => (self.mic_presets(), MIC_FREQUENCIES),
        };
        let gain = strings.gain;
        let mut bands =
            widget::Equalizer::new(i32::from(Gain::MAX), GAIN_STEP, gain).enabled(self.enabled);
        let mut found = false;
        for setting in &self.settings {
            let HeadsetSetting::EqualizerBand {
                equalizer: of,
                band,
                gain,
            } = *setting
            else {
                continue;
            };
            if of != equalizer {
                continue;
            }
            let Some(&hertz) = frequencies.get(usize::from(band.index())) else {
                continue;
            };
            found = true;
            let key = self.key;
            let name = (strings.frequency)(hertz);
            bands = bands.band(name, i32::from(gain.get()), move |tenths| {
                // The widget stays within the highest and the lowest gain.
                let gain = i8::try_from(tenths)
                    .ok()
                    .and_then(Gain::new)
                    .unwrap_or(gain);
                change(
                    key,
                    HeadsetSetting::EqualizerBand {
                        equalizer,
                        band,
                        gain,
                    },
                )
            });
        }
        if !found && presets.is_none() {
            return None;
        }
        let mut card = Card::new().title(strings.equalizer);
        if let Some(presets) = presets {
            card = card.child(presets);
        }
        if found {
            card = card.child(bands);
        }
        Some(card.into())
    }

    fn game_presets(&self) -> Option<Choices<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::GamePreset(preset) => Some(preset),
            _ => None,
        })?;
        let label = |preset| match preset {
            GamePreset::Custom => strings.preset_custom,
            GamePreset::Signature => strings.preset_signature,
            GamePreset::Bass => strings.preset_bass,
            GamePreset::BassAndTreble => strings.preset_bass_and_treble,
            GamePreset::Vocal => strings.preset_vocal,
        };
        let presets = with_custom(&GAME_PRESETS, current, GamePreset::Custom);
        Some(self.choices(&presets, current, true, label, HeadsetSetting::GamePreset))
    }

    fn mic_presets(&self) -> Option<Choices<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::MicPreset(preset) => Some(preset),
            _ => None,
        })?;
        let label = |preset| match preset {
            MicPreset::Custom => strings.preset_custom,
            MicPreset::Signature => strings.preset_signature,
            MicPreset::Full => strings.preset_full,
            MicPreset::Clarity => strings.preset_clear,
            MicPreset::Smooth => strings.preset_smooth,
        };
        let presets = with_custom(&MIC_PRESETS, current, MicPreset::Custom);
        Some(self.choices(&presets, current, true, label, HeadsetSetting::MicPreset))
    }

    fn wheel(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::Wheel(function) => Some(function),
            _ => None,
        })?;
        let label = |function| match function {
            WheelFunction::MicMonitoring => strings.mic_monitoring,
            WheelFunction::GameChatMix => strings.wheel_game_chat,
            WheelFunction::Bass => strings.wheel_bass,
            WheelFunction::Treble => strings.wheel_treble,
            WheelFunction::NoiseGate => strings.noise_gate,
        };
        let choices = self.choices(
            &WHEEL_FUNCTIONS,
            current,
            true,
            label,
            HeadsetSetting::Wheel,
        );
        Some(Card::new().title(strings.wheel).child(choices).into())
    }

    fn button(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::Button(function) => Some(function),
            _ => None,
        })?;
        let label = |function| match function {
            ButtonFunction::NoiseCancellation => strings.noise_cancellation,
            ButtonFunction::NextPreset => strings.button_next_preset,
            ButtonFunction::NoiseGate => strings.noise_gate,
        };
        let choices = self.choices(
            &BUTTON_FUNCTIONS,
            current,
            true,
            label,
            HeadsetSetting::Button,
        );
        Some(Card::new().title(strings.button).child(choices).into())
    }

    fn power(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let shut_off = self.find(|setting| match setting {
            HeadsetSetting::AutoShutOff(after) => Some(after),
            _ => None,
        })?;
        // Minutes are written the same in every language.
        let label = |after| match after {
            AutoShutOff::Never => strings.auto_shut_off_never,
            AutoShutOff::After5Minutes => "5 min",
            AutoShutOff::After10Minutes => "10 min",
            AutoShutOff::After20Minutes => "20 min",
            AutoShutOff::After30Minutes => "30 min",
        };
        let mut card = Card::new().title(strings.auto_shut_off).child(self.choices(
            &AUTO_SHUT_OFFS,
            shut_off,
            true,
            label,
            HeadsetSetting::AutoShutOff,
        ));
        if let Some(on) = self.find(|setting| match setting {
            HeadsetSetting::WakeOnMotion(on) => Some(on),
            _ => None,
        }) {
            card =
                card.child(self.switch(strings.wake_on_motion, on, HeadsetSetting::WakeOnMotion));
        }
        Some(card.into())
    }

    fn hub_lights(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let mut card = Card::new().title(strings.hub_lights);
        let mut found = false;
        for (wanted, name) in [
            (HubLight::First, strings.hub_light_first),
            (HubLight::Second, strings.hub_light_second),
        ] {
            if let Some(level) = self.find(|setting| match setting {
                HeadsetSetting::HubLight { light, level } if light == wanted => Some(level),
                _ => None,
            }) {
                found = true;
                card = card.child(self.level(name, level, true, move |level| {
                    HeadsetSetting::HubLight {
                        light: wanted,
                        level,
                    }
                }));
            }
        }
        found.then(|| card.into())
    }
}

/// Returns `presets`, and `custom` after them while it is the `current` one:
/// the headset chooses it when a band is moved.
fn with_custom<T: Copy + PartialEq>(presets: &[T], current: T, custom: T) -> Vec<T> {
    let custom = (current == custom).then_some(custom);
    presets.iter().copied().chain(custom).collect()
}

/// Returns the message that asks the headset `key` to take `setting`.
const fn change(key: DeviceKey, setting: HeadsetSetting) -> Msg {
    Msg::ApplySetting(key, Setting::Headset(setting))
}

/// Returns the name of `kind` in a message about a failure.
pub(crate) const fn failure_name(kind: HeadsetSettingKind, strings: &Strings) -> &'static str {
    use HeadsetSettingKind as Kind;

    match kind {
        Kind::AutoShutOff => strings.setting_auto_shut_off,
        Kind::WakeOnMotion => strings.setting_wake_on_motion,
        // Never applied, so this message never comes.
        Kind::MicMuted => strings.microphone,
        Kind::MicSensitivity => strings.setting_mic_sensitivity,
        Kind::MicMonitoring => strings.setting_mic_monitoring,
        Kind::NoiseGate | Kind::NoiseGateLevel => strings.setting_noise_gate,
        Kind::HearingBoost | Kind::HearingBoostMode | Kind::HearingBoostLevel => {
            strings.setting_hearing_boost
        }
        Kind::NoiseCancellation | Kind::NoiseCancellationBalance => {
            strings.setting_noise_cancellation
        }
        Kind::Wheel => strings.setting_wheel,
        Kind::Button => strings.setting_button,
        Kind::GamePreset | Kind::MicPreset | Kind::EqualizerBand(..) => strings.setting_equalizer,
        Kind::HubLight(_) => strings.setting_hub_lights,
    }
}
