//! The settings of the selected headset on the main page.
//!
//! The headset keeps its settings itself: the page shows what it reported,
//! and until it reports a change, the value the user asked for. A setting
//! that was not read yet (the headset is off) is left out.

use mygearpanel_core::{
    AutoShutOff, BluetoothCallAttenuation, ButtonFunction, Capabilities, DeviceKind, Equalizer,
    EqualizerPresets, Gain, GamePreset, HeadsetSetting, HeadsetSettingKind, HearingBoostMode,
    HubLight, Level, MicPreset, MuteLedBrightness, Setting, SettingKind, WheelFunction,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::theme::{Glyph, TextRole};
use mygearpanel_ui::widget::{self, Badge, Banner, Card, Choices, Label, Switch};

use crate::app::{DeviceTab, HelpTopic, Msg};
use crate::devices::DeviceView;
use crate::restore_card::restore_card;
use crate::setting_rows::{
    HeldKey, PercentSteps, device_page, named_row, percent_of_step, percent_row, step_of_percent,
    stepped_percent_row, with_help,
};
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

/// Four discrete steps of mic monitoring (Off, Low, Medium, High).
const MIC_MONITORING_STEPS: [u8; 4] = [0, 1, 2, 3];

/// Brightness levels of the microphone mute light, in the order shown.
const MUTE_LED_LEVELS: [MuteLedBrightness; 4] = [
    MuteLedBrightness::Off,
    MuteLedBrightness::Low,
    MuteLedBrightness::Medium,
    MuteLedBrightness::High,
];

/// Game audio behaviour during Bluetooth voice calls, in the order shown.
const BLUETOOTH_CALL_ATTENUATIONS: [BluetoothCallAttenuation; 3] = [
    BluetoothCallAttenuation::DoNothing,
    BluetoothCallAttenuation::Lower12Db,
    BluetoothCallAttenuation::MuteGame,
];

/// Returns the tabs of the headset `view`: those with a setting it supports.
pub(crate) fn tabs(view: &DeviceView) -> impl Iterator<Item = DeviceTab> {
    let has_backup = view.info.kind == DeviceKind::Headset && view.restore.is_some();
    [
        DeviceTab::Sound,
        DeviceTab::Microphone,
        DeviceTab::Controls,
        DeviceTab::Device,
    ]
    .into_iter()
    .filter(move |&tab| {
        let has_setting = view.supported.iter().any(|kind| match kind {
            SettingKind::Headset(kind) => tab_of(*kind) == tab,
            _ => false,
        });
        has_setting || (has_backup && tab == DeviceTab::Device)
    })
}

/// Returns the tab that shows `kind`.
pub(crate) const fn tab_of(kind: HeadsetSettingKind) -> DeviceTab {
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

/// Returns why the settings of the headset `view` cannot be changed, if it is away. While its
/// vendor application runs (`app_runs`), the banner about that says it.
pub(crate) fn away_text(
    view: &DeviceView,
    app_runs: bool,
    strings: &Strings,
) -> Option<&'static str> {
    let text = if view.answers_one_computer {
        strings.headset_silent
    } else {
        strings.turn_on_headset
    };
    (view.connection.is_none() && !app_runs).then_some(text)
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
        capabilities: &view.capabilities,
        custom_curves: &view.custom_curves,
        settings,
        help,
        strings,
    };
    let cards = match tab {
        DeviceTab::Sound => vec![
            page.noise_cancellation(),
            page.hearing_boost(),
            page.volume_limiter(),
            page.equalizer(Equalizer::Game),
        ],
        DeviceTab::Microphone => vec![
            page.microphone(),
            page.noise_gate(),
            page.equalizer(Equalizer::Mic),
        ],
        DeviceTab::Controls => vec![page.wheel(), page.button()],
        DeviceTab::Device => vec![
            page.power(),
            page.mute_led(),
            page.bluetooth(),
            page.hub_lights(),
            restore_card(view, help, strings),
        ],
        DeviceTab::Sensor
        | DeviceTab::Lighting
        | DeviceTab::Keys
        | DeviceTab::SnapTap
        | DeviceTab::Display
        | DeviceTab::Battery => Vec::new(),
    };
    device_page(
        cards.into_iter().flatten().collect(),
        notice.map(Banner::warning),
    )
}

/// What the cards of a headset need.
struct Page<'a> {
    key: DeviceKey,
    enabled: bool,
    is_mic_muted: bool,
    capabilities: &'a Capabilities,
    /// The equalizers for which a curve of the user's own is saved.
    custom_curves: &'a [Equalizer],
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
    fn choices<T: Copy + PartialEq, L: Into<String>>(
        &self,
        values: &[T],
        current: T,
        enabled: bool,
        label: impl Fn(T) -> L,
        setting: impl Fn(T) -> HeadsetSetting,
    ) -> Choices<Msg> {
        let selected = values.iter().position(|&value| value == current);
        Choices::new(
            values
                .iter()
                .map(|&value| (label(value).into(), change(self.key, setting(value)))),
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
        let enabled = self.enabled && enabled;
        let key = self.key;
        let on_set = move |percent| {
            // The slider ends at the highest level.
            change(key, setting(Level::new(percent).unwrap_or(level)))
        };
        if let Some(max_step) = self.capabilities.level_max_step(setting(level).kind()) {
            stepped_percent_row(
                name,
                level.get(),
                PercentSteps {
                    last: max_step,
                    zero_is_off: false,
                },
                enabled,
                HeldKey::Repeats,
                on_set,
            )
        } else {
            percent_row(name, level.get(), enabled, on_set)
        }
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
            if self
                .capabilities
                .level_max_step(HeadsetSettingKind::MicMonitoring)
                == Some(3)
            {
                let step = step_of_percent(level.get(), 3);
                let label = |step| match step {
                    0 => strings.mic_monitoring_off,
                    1 => strings.mic_monitoring_low,
                    2 => strings.mic_monitoring_medium,
                    _ => strings.mic_monitoring_high,
                };
                let choices = self.choices(&MIC_MONITORING_STEPS, step, true, label, |step| {
                    HeadsetSetting::MicMonitoring(
                        Level::new(percent_of_step(step, 3)).unwrap_or(Level::ZERO),
                    )
                });
                card = card.child(named_row(strings.mic_monitoring, choices.into()));
            } else {
                card = card.child(self.level(
                    strings.mic_monitoring,
                    level,
                    true,
                    HeadsetSetting::MicMonitoring,
                ));
            }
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
        let presets = match equalizer {
            Equalizer::Game => self.game_presets(),
            Equalizer::Mic => self.mic_presets(),
        };
        let spec = self.capabilities.equalizer(equalizer);
        let max_gain = spec.map_or(Gain::MAX, |spec| spec.max_gain);
        let gain = strings.gain;
        let mut bands =
            widget::Equalizer::new(i32::from(max_gain), GAIN_STEP, gain).enabled(self.enabled);
        let mut found = false;
        for setting in &self.settings {
            let HeadsetSetting::EqualizerBand {
                equalizer: of,
                band,
                gain,
                frequency_hz,
            } = *setting
            else {
                continue;
            };
            if of != equalizer {
                continue;
            }
            let Some(hertz) = frequency_hz.or_else(|| {
                spec.and_then(|spec| spec.frequencies.get(usize::from(band.index())).copied())
            }) else {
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
                        frequency_hz,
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

    /// Returns `presets` of `equalizer`, and `custom` after them if a curve is saved
    /// for it, or while it is the `current` one: the headset chooses it when a band
    /// is moved.
    fn with_custom<T: Copy + PartialEq>(
        &self,
        equalizer: Equalizer,
        presets: &[T],
        current: T,
        custom: T,
    ) -> Vec<T> {
        let is_shown = current == custom || self.custom_curves.contains(&equalizer);
        presets
            .iter()
            .copied()
            .chain(is_shown.then_some(custom))
            .collect()
    }

    fn game_presets(&self) -> Option<Choices<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::GamePreset(preset) => Some(preset),
            _ => None,
        })?;
        let EqualizerPresets::Game(offered) =
            &self.capabilities.equalizer(Equalizer::Game)?.presets
        else {
            return None;
        };
        if offered.is_empty() {
            return None;
        }
        let label = |preset| match preset {
            GamePreset::Custom => strings.preset_custom,
            GamePreset::Signature => strings.preset_signature,
            GamePreset::Flat => strings.preset_flat,
            GamePreset::Bass => strings.preset_bass,
            GamePreset::BassAndTreble => strings.preset_bass_and_treble,
            GamePreset::Smiley => strings.preset_smiley,
            GamePreset::Vocal => strings.preset_vocal,
            GamePreset::Focus => strings.preset_focus,
        };
        let presets = self.with_custom(Equalizer::Game, offered, current, GamePreset::Custom);
        Some(self.choices(&presets, current, true, label, HeadsetSetting::GamePreset))
    }

    fn mic_presets(&self) -> Option<Choices<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::MicPreset(preset) => Some(preset),
            _ => None,
        })?;
        let EqualizerPresets::Mic(offered) = &self.capabilities.equalizer(Equalizer::Mic)?.presets
        else {
            return None;
        };
        if offered.is_empty() {
            return None;
        }
        let label = |preset| match preset {
            MicPreset::Custom => strings.preset_custom,
            MicPreset::Signature => strings.preset_signature,
            MicPreset::Flat => strings.preset_flat,
            MicPreset::Full => strings.preset_full,
            MicPreset::Clarity => strings.preset_clear,
            MicPreset::Smooth => strings.preset_smooth,
            MicPreset::Balanced => strings.preset_balanced,
        };
        let presets = self.with_custom(Equalizer::Mic, offered, current, MicPreset::Custom);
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
            AutoShutOff::Never => strings.auto_shut_off_never.to_owned(),
            AutoShutOff::After5Minutes => "5 min".to_owned(),
            AutoShutOff::After10Minutes => "10 min".to_owned(),
            AutoShutOff::After20Minutes => "20 min".to_owned(),
            AutoShutOff::After30Minutes => "30 min".to_owned(),
            AutoShutOff::Other(minutes) => format!("{minutes} min"),
        };
        let mut choices = AUTO_SHUT_OFFS.to_vec();
        if matches!(shut_off, AutoShutOff::Other(_)) {
            let pos = choices
                .iter()
                .position(|after| after.minutes() > shut_off.minutes())
                .unwrap_or(choices.len());
            choices.insert(pos, shut_off);
        }
        let mut card = Card::new().title(strings.auto_shut_off).child(self.choices(
            &choices,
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

    fn volume_limiter(&self) -> Option<Element<Msg>> {
        let on = self.find(|setting| match setting {
            HeadsetSetting::VolumeLimiter(on) => Some(on),
            _ => None,
        })?;
        Some(
            Card::new()
                .switch(self.switch(
                    self.strings.volume_limiter,
                    on,
                    HeadsetSetting::VolumeLimiter,
                ))
                .into(),
        )
    }

    fn mute_led(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::MuteLedBrightness(level) => Some(level),
            _ => None,
        })?;
        let label = |level| match level {
            MuteLedBrightness::Off => strings.mute_led_off,
            MuteLedBrightness::Low => strings.mute_led_low,
            MuteLedBrightness::Medium => strings.mute_led_medium,
            MuteLedBrightness::High => strings.mute_led_high,
        };
        let choices = self.choices(
            &MUTE_LED_LEVELS,
            current,
            true,
            label,
            HeadsetSetting::MuteLedBrightness,
        );
        Some(Card::new().title(strings.mute_led).child(choices).into())
    }

    fn bluetooth(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let on_power_up = self.find(|setting| match setting {
            HeadsetSetting::BluetoothOnPowerUp(on) => Some(on),
            _ => None,
        });
        let attenuation = self.find(|setting| match setting {
            HeadsetSetting::BluetoothCallAttenuation(mode) => Some(mode),
            _ => None,
        });
        if on_power_up.is_none() && attenuation.is_none() {
            return None;
        }
        let mut card = Card::new().title(strings.bluetooth);
        if let Some(on) = on_power_up {
            card = card.child(self.switch(
                strings.bluetooth_on_power_up,
                on,
                HeadsetSetting::BluetoothOnPowerUp,
            ));
        }
        if let Some(mode) = attenuation {
            let label = |mode| match mode {
                BluetoothCallAttenuation::DoNothing => strings.bluetooth_call_do_nothing,
                BluetoothCallAttenuation::Lower12Db => strings.bluetooth_call_lower_12db,
                BluetoothCallAttenuation::MuteGame => strings.bluetooth_call_mute_game,
            };
            card = card
                .child(Label::new(strings.bluetooth_call_audio).role(TextRole::Caption))
                .child(self.choices(
                    &BLUETOOTH_CALL_ATTENUATIONS,
                    mode,
                    true,
                    label,
                    HeadsetSetting::BluetoothCallAttenuation,
                ));
        }
        Some(card.into())
    }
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
        Kind::VolumeLimiter => strings.setting_volume_limiter,
        Kind::MuteLedBrightness => strings.setting_mute_led,
        Kind::BluetoothOnPowerUp => strings.setting_bluetooth_on_power_up,
        Kind::BluetoothCallAttenuation => strings.setting_bluetooth_call_attenuation,
    }
}
