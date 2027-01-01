//! The settings of the selected headset on the main page.
//!
//! The headset keeps its settings itself: the page shows what it reported,
//! and until it reports a change, the value the user asked for. A setting
//! that was not read yet (the headset is off) is left out.

use mygearpanel_core::{
    AutoShutOff, BluetoothCallAttenuation, ButtonFunction, Capabilities, Equalizer,
    EqualizerPresets, Gain, GamePreset, HeadsetSetting, HeadsetSettingKind, HearingBoostMode,
    HubLight, Level, MicPreset, MuteLedBrightness, Setting, SettingKind, WheelFunction,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::theme::{Glyph, TextRole};
use mygearpanel_ui::widget::{self, Badge, Button, Choices, Group, Label, Note, Shape, Switch};

use crate::app::{DeviceTab, HelpTopic, Model, Msg, asked_of_headset};
use crate::device_page::TabContent;
use crate::devices::{DeviceView, RestoreState};
use crate::drawings::{self, HeadsetShapes, PartNote, headset};
use crate::keyboard_page::Drawing;
use crate::setting_rows::{
    HeldKey, PercentSteps, named_row, percent_of_step, percent_row, step_of_percent,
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

/// Tells whether `equalizer` of the headset `view` shows a changed preset that is not saved,
/// with the settings `asked` of it. It does not once a preset or the saved curve is asked for.
fn is_changed_preset(view: &DeviceView, asked: &[HeadsetSetting], equalizer: Equalizer) -> bool {
    let mut asked = asked.iter().map(|&setting| Setting::Headset(setting));
    view.changed_presets.contains(&equalizer)
        && !asked.any(|setting| setting.kind() == equalizer.preset_kind())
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

/// Returns the drawing of the headset `view`, the same on each of its tabs: what it is set to
/// stands between its cups.
pub(crate) fn drawing(model: &Model, view: &DeviceView) -> Drawing {
    let strings = model.strings();
    let rows = rows(view, &asked_of_headset(model, view.key), strings);
    let cups = rows.first().map(|row| row.part);
    let sign = is_mic_muted(view).then_some(PartNote {
        part: headset::MICROPHONE,
        tab: DeviceTab::Microphone,
        note: Note::Sign {
            at: headset::ON_MICROPHONE,
            glyph: Glyph::MIC_OFF,
        },
    });
    let notes = rows.into_iter().chain(sign).collect();
    headset::SHEET.drawing(view, shapes(view, cups), notes)
}

/// Returns the shapes of the headset `view` without texts, the plates of its cups a part of
/// `cups`.
pub(crate) fn shapes(view: &DeviceView, cups: Option<usize>) -> Vec<Shape> {
    let supports = |kind| view.supported.contains(&SettingKind::Headset(kind));
    let has_microphone =
        supports(HeadsetSettingKind::MicMuted) || supports(HeadsetSettingKind::MicSensitivity);
    drawings::headset(HeadsetShapes {
        microphone: has_microphone.then_some(is_mic_muted(view)),
        wheel: supports(HeadsetSettingKind::Wheel),
        button: supports(HeadsetSettingKind::Button),
        cups,
    })
}

/// Returns the rows between the cups of the headset `view`, at most four, for what it
/// has told, with the settings `asked` of it.
fn rows(view: &DeviceView, asked: &[HeadsetSetting], strings: &Strings) -> Vec<PartNote> {
    let settings = shown_settings(view, asked);
    let supports = |kind| view.supported.contains(&SettingKind::Headset(kind));
    let has_noise_cancellation = supports(HeadsetSettingKind::NoiseCancellation);
    // The limiter gives way to them.
    let has_controls = supports(HeadsetSettingKind::Wheel) || supports(HeadsetSettingKind::Button);
    let balance = settings.iter().find_map(|setting| match setting {
        HeadsetSetting::NoiseCancellationBalance(level) => Some(format!("{}%", level.get())),
        _ => None,
    });
    let row = |setting: &HeadsetSetting| {
        let (part, tab, name, value) = match *setting {
            HeadsetSetting::NoiseCancellation(on) => {
                let value = if on {
                    balance.clone()?
                } else {
                    strings.mute_led_off.to_owned()
                };
                let name = strings.noise_cancellation;
                (headset::CUPS, DeviceTab::Sound, name, value)
            }
            HeadsetSetting::GamePreset(preset) if !has_noise_cancellation => {
                let value = if is_changed_preset(view, asked, Equalizer::Game) {
                    strings.preset_not_saved
                } else {
                    game_preset_name(preset, strings)
                };
                let name = strings.equalizer_short;
                (headset::CUPS, DeviceTab::Sound, name, value.to_owned())
            }
            HeadsetSetting::VolumeLimiter(on) if !has_noise_cancellation && !has_controls => {
                let value = if on {
                    strings.snap_tap_on
                } else {
                    strings.snap_tap_off
                };
                let (part, name) = (headset::LIMITER, strings.volume_limiter);
                (part, DeviceTab::Sound, name, value.to_owned())
            }
            HeadsetSetting::Wheel(function) => {
                let value = wheel_name(function, strings).to_owned();
                (headset::WHEEL, DeviceTab::Controls, strings.wheel, value)
            }
            HeadsetSetting::Button(function) => {
                let value = button_name(function, strings).to_owned();
                (headset::BUTTON, DeviceTab::Controls, strings.button, value)
            }
            // While the headset is off nobody knows it.
            HeadsetSetting::MicMuted(is_muted) if view.connection.is_some() => {
                let value = if is_muted {
                    strings.mic_muted
                } else {
                    strings.snap_tap_on
                };
                let (part, tab) = (headset::MICROPHONE, DeviceTab::Microphone);
                (part, tab, strings.microphone, value.to_owned())
            }
            _ => return None,
        };
        let note = Note::Row {
            name: name.to_owned(),
            value,
            warns: *setting == HeadsetSetting::MicMuted(true),
            only_if_low_and_warns: false,
        };
        Some(PartNote { part, tab, note })
    };
    let mut rows: Vec<PartNote> = settings.iter().filter_map(row).collect();
    // The parts are numbered from top to bottom.
    rows.sort_by_key(|row| row.part);
    if let Some(PartNote {
        part: headset::MICROPHONE,
        note: Note::Row {
            only_if_low_and_warns,
            ..
        },
        ..
    }) = rows.get_mut(3)
    {
        *only_if_low_and_warns = true;
    }
    rows
}

const fn game_preset_name(preset: GamePreset, strings: &Strings) -> &'static str {
    match preset {
        GamePreset::Custom => strings.preset_custom,
        GamePreset::Signature => strings.preset_signature,
        GamePreset::Flat => strings.preset_flat,
        GamePreset::Bass => strings.preset_bass,
        GamePreset::BassAndTreble => strings.preset_bass_and_treble,
        GamePreset::Smiley => strings.preset_smiley,
        GamePreset::Vocal => strings.preset_vocal,
        GamePreset::Focus => strings.preset_focus,
    }
}

const fn wheel_name(function: WheelFunction, strings: &Strings) -> &'static str {
    match function {
        WheelFunction::MicMonitoring => strings.mic_monitoring_short,
        WheelFunction::GameChatMix => strings.wheel_game_chat,
        WheelFunction::Bass => strings.wheel_bass,
        WheelFunction::Treble => strings.wheel_treble,
        WheelFunction::NoiseGate => strings.noise_gate_short,
    }
}

const fn button_name(function: ButtonFunction, strings: &Strings) -> &'static str {
    match function {
        ButtonFunction::NoiseCancellation => strings.noise_cancellation,
        ButtonFunction::NextPreset => strings.equalizer_short,
        ButtonFunction::NoiseGate => strings.noise_gate_short,
    }
}

const fn hearing_boost_mode_name(mode: HearingBoostMode, strings: &Strings) -> &'static str {
    match mode {
        HearingBoostMode::Footsteps => strings.hearing_boost_footsteps,
        HearingBoostMode::Gunshots => strings.hearing_boost_gunshots,
        HearingBoostMode::Legacy => strings.hearing_boost_legacy,
    }
}

/// Returns the name of a step of `MIC_MONITORING_STEPS`.
const fn mic_monitoring_name(step: u8, strings: &Strings) -> &'static str {
    match step {
        0 => strings.mic_monitoring_off,
        1 => strings.mic_monitoring_low,
        2 => strings.mic_monitoring_medium,
        _ => strings.mic_monitoring_high,
    }
}

/// Tells whether a headset with `capabilities` has names for the levels of its mic monitoring
/// in place of a percentage.
fn offers_monitoring_steps(capabilities: &Capabilities) -> bool {
    capabilities.level_max_step(HeadsetSettingKind::MicMonitoring) == Some(3)
}

fn auto_shut_off_name(after: AutoShutOff, strings: &Strings) -> String {
    match after {
        AutoShutOff::Never => strings.auto_shut_off_never.to_owned(),
        // Minutes are written the same in every language.
        _ => format!("{} min", after.minutes()),
    }
}

const fn mute_led_name(level: MuteLedBrightness, strings: &Strings) -> &'static str {
    match level {
        MuteLedBrightness::Off => strings.mute_led_off,
        MuteLedBrightness::Low => strings.mute_led_low,
        MuteLedBrightness::Medium => strings.mute_led_medium,
        MuteLedBrightness::High => strings.mute_led_high,
    }
}

const fn call_attenuation_name(mode: BluetoothCallAttenuation, strings: &Strings) -> &'static str {
    match mode {
        BluetoothCallAttenuation::DoNothing => strings.bluetooth_call_do_nothing,
        BluetoothCallAttenuation::Lower12Db => strings.bluetooth_call_lower_12db,
        BluetoothCallAttenuation::MuteGame => strings.bluetooth_call_mute_game,
    }
}

/// Returns the content of `tab` of the headset `view` with the settings `asked` of it.
/// `help` says which explanation is open.
pub(crate) fn tab(
    tab: DeviceTab,
    view: &DeviceView,
    asked: &[HeadsetSetting],
    help: Option<HelpTopic>,
    strings: &Strings,
) -> TabContent {
    let page = Page::new(view, asked, help, strings);
    let groups = match tab {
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
        DeviceTab::Sensor
        | DeviceTab::Buttons
        | DeviceTab::Lighting
        | DeviceTab::Keys
        | DeviceTab::SnapTap
        | DeviceTab::Display
        | DeviceTab::Battery
        | DeviceTab::Device => Vec::new(),
    };
    TabContent::new(groups.into_iter().flatten())
}

/// Returns the groups of the headset `view` for the tab "Device", with the
/// settings `asked` of it.
/// A device of another kind has none.
pub(crate) fn device_groups(
    view: &DeviceView,
    asked: &[HeadsetSetting],
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Vec<Element<Msg>> {
    let page = Page::new(view, asked, help, strings);
    let groups = [
        page.power(),
        page.mute_led(),
        page.bluetooth(),
        page.hub_lights(),
    ];
    groups.into_iter().flatten().collect()
}

/// What the groups of a headset need.
pub(crate) struct Page<'a> {
    key: DeviceKey,
    enabled: bool,
    is_mic_muted: bool,
    capabilities: &'a Capabilities,
    /// The equalizers for which a curve of the user's own is saved.
    custom_curves: &'a [Equalizer],
    /// Whether a changed preset can be saved now: not while the headset is away or its
    /// backup is compared or goes back.
    can_save_curve: bool,
    /// Those of them that show a changed preset.
    changed_presets: Vec<Equalizer>,
    settings: Vec<HeadsetSetting>,
    help: Option<HelpTopic>,
    strings: &'a Strings,
}

impl<'a> Page<'a> {
    /// Creates the options of the headset `view` with the settings `asked` of it.
    pub fn new(
        view: &'a DeviceView,
        asked: &[HeadsetSetting],
        help: Option<HelpTopic>,
        strings: &'a Strings,
    ) -> Self {
        let is_restoring = view.restore.as_ref().is_some_and(|restore| {
            matches!(
                restore.state,
                RestoreState::Comparing | RestoreState::Restoring { .. }
            )
        });
        let mut changed_presets = Equalizer::ALL.to_vec();
        changed_presets.retain(|&equalizer| is_changed_preset(view, asked, equalizer));
        Self {
            key: view.key,
            enabled: view.connection.is_some(),
            is_mic_muted: is_mic_muted(view),
            capabilities: &view.capabilities,
            custom_curves: &view.custom_curves,
            can_save_curve: view.connection.is_some() && !is_restoring,
            changed_presets,
            settings: shown_settings(view, asked),
            help,
            strings,
        }
    }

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

    /// Returns buttons for `values`, with `current` chosen, or none.
    fn choices<T: Copy + PartialEq, L: Into<String>>(
        &self,
        values: &[T],
        current: impl Into<Option<T>>,
        enabled: bool,
        label: impl Fn(T) -> L,
        setting: impl Fn(T) -> HeadsetSetting,
    ) -> Choices<Msg> {
        let current = current.into();
        let selected = values.iter().position(|&value| Some(value) == current);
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

    /// Returns the switch of noise cancellation, if the headset told its state.
    pub fn noise_cancellation_switch(&self) -> Option<Switch<Msg>> {
        let on = self.find(|setting| match setting {
            HeadsetSetting::NoiseCancellation(on) => Some(on),
            _ => None,
        })?;
        Some(self.switch(
            self.strings.noise_cancellation,
            on,
            HeadsetSetting::NoiseCancellation,
        ))
    }

    fn noise_cancellation(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let switch = self.noise_cancellation_switch()?;
        let on = self
            .settings
            .contains(&HeadsetSetting::NoiseCancellation(true));
        let mut group = Group::new().switch(switch);
        if let Some(balance) = self.find(|setting| match setting {
            HeadsetSetting::NoiseCancellationBalance(level) => Some(level),
            _ => None,
        }) {
            group = group.child(self.level(
                strings.noise_cancellation_level,
                balance,
                on,
                HeadsetSetting::NoiseCancellationBalance,
            ));
            let hint = strings.noise_cancellation_hint;
            group = with_help(
                group,
                HelpTopic::NoiseCancellation,
                (self.strings.help_for)(self.strings.noise_cancellation),
                hint,
                self.help,
            );
        }
        Some(group.into())
    }

    fn hearing_boost(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let on = self.find(|setting| match setting {
            HeadsetSetting::HearingBoost(on) => Some(on),
            _ => None,
        })?;
        let mut group = Group::new().switch(self.switch(
            strings.hearing_boost,
            on,
            HeadsetSetting::HearingBoost,
        ));
        if let Some(mode) = self.find(|setting| match setting {
            HeadsetSetting::HearingBoostMode(mode) => Some(mode),
            _ => None,
        }) {
            let label = |mode| hearing_boost_mode_name(mode, strings);
            group = group.child(self.choices(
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
            group = group.child(self.level(
                strings.hearing_boost_level,
                level,
                on,
                HeadsetSetting::HearingBoostLevel,
            ));
        }
        let hint = strings.hearing_boost_hint;
        Some(
            with_help(
                group,
                HelpTopic::HearingBoost,
                (self.strings.help_for)(self.strings.hearing_boost),
                hint,
                self.help,
            )
            .into(),
        )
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
        let mut group = Group::new().title(strings.microphone);
        if self.is_mic_muted {
            group = group.badge(Badge::quiet(Glyph::MIC_OFF, strings.mic_muted));
        }
        if let Some(level) = sensitivity {
            group = group.child(self.level(
                strings.mic_sensitivity,
                level,
                true,
                HeadsetSetting::MicSensitivity,
            ));
        }
        if let Some(level) = monitoring {
            if offers_monitoring_steps(self.capabilities) {
                let step = step_of_percent(level.get(), 3);
                let label = |step| mic_monitoring_name(step, strings);
                let choices = self.choices(&MIC_MONITORING_STEPS, step, true, label, |step| {
                    HeadsetSetting::MicMonitoring(
                        Level::new(percent_of_step(step, 3)).unwrap_or(Level::ZERO),
                    )
                });
                group = group.child(named_row(
                    strings.mic_monitoring,
                    choices.into(),
                    self.enabled,
                ));
            } else {
                group = group.child(self.level(
                    strings.mic_monitoring,
                    level,
                    true,
                    HeadsetSetting::MicMonitoring,
                ));
            }
            let hint = strings.mic_monitoring_hint;
            group = with_help(
                group,
                HelpTopic::Microphone,
                (self.strings.help_for)(self.strings.microphone),
                hint,
                self.help,
            );
        }
        Some(group.into())
    }

    fn noise_gate(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let on = self.find(|setting| match setting {
            HeadsetSetting::NoiseGate(on) => Some(on),
            _ => None,
        })?;
        let mut group =
            Group::new().switch(self.switch(strings.noise_gate, on, HeadsetSetting::NoiseGate));
        if let Some(level) = self.find(|setting| match setting {
            HeadsetSetting::NoiseGateLevel(level) => Some(level),
            _ => None,
        }) {
            group = group.child(self.level(
                strings.noise_gate_level,
                level,
                on,
                HeadsetSetting::NoiseGateLevel,
            ));
        }
        let hint = strings.noise_gate_hint;
        Some(
            with_help(
                group,
                HelpTopic::NoiseGate,
                (self.strings.help_for)(self.strings.noise_gate),
                hint,
                self.help,
            )
            .into(),
        )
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
        let mut bands = widget::Equalizer::new(i32::from(max_gain), GAIN_STEP, gain)
            .per_decibel(10)
            .told(
                |name| match name.strip_suffix('k') {
                    Some(thousands) => format!("{thousands} kHz"),
                    None => format!("{name} Hz"),
                },
                move |tenths| format!("{} dB", gain(tenths)),
            )
            .enabled(self.enabled);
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
        let mut group = Group::new().title(strings.equalizer);
        if let Some(presets) = presets {
            group = group.child(presets);
        }
        if found {
            group = group.child(bands);
        }
        if self.custom_curves.contains(&equalizer) {
            group = group.child(self.save_as_custom(equalizer));
        }
        Some(group.into())
    }

    /// Returns the button that saves the changed preset of `equalizer` as the user's own
    /// curve. Without one only its place is there, so nothing moves when it comes or goes.
    fn save_as_custom(&self, equalizer: Equalizer) -> Element<Msg> {
        let button = Button::secondary(self.strings.save_as_custom);
        let button = button.hint(self.strings.save_as_custom_hint);
        let button = Element::from(if self.can_save_curve {
            button.on_click(Msg::SaveCurve(self.key, equalizer))
        } else {
            button
        });
        // In a row it keeps its width.
        Element::row(vec![if self.changed_presets.contains(&equalizer) {
            button.once_per_press()
        } else {
            button.only_place()
        }])
    }

    /// Returns `current`, the preset of `equalizer`, unless the user changed it.
    fn unchanged<T>(&self, equalizer: Equalizer, current: T) -> Option<T> {
        (!self.changed_presets.contains(&equalizer)).then_some(current)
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
        let label = |preset| game_preset_name(preset, strings);
        let presets = self.with_custom(Equalizer::Game, offered, current, GamePreset::Custom);
        let chosen = self.unchanged(Equalizer::Game, current);
        Some(self.choices(&presets, chosen, true, label, HeadsetSetting::GamePreset))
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
        let chosen = self.unchanged(Equalizer::Mic, current);
        Some(self.choices(&presets, chosen, true, label, HeadsetSetting::MicPreset))
    }

    fn wheel(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::Wheel(function) => Some(function),
            _ => None,
        })?;
        let label = |function| wheel_name(function, strings);
        let choices = self.choices(
            &WHEEL_FUNCTIONS,
            current,
            true,
            label,
            HeadsetSetting::Wheel,
        );
        let group = Group::new().title(strings.wheel).child(choices);
        Some(
            with_help(
                group,
                HelpTopic::Wheel,
                (self.strings.help_for)(self.strings.wheel),
                strings.wheel_help,
                self.help,
            )
            .into(),
        )
    }

    fn button(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::Button(function) => Some(function),
            _ => None,
        })?;
        let label = |function| button_name(function, strings);
        let choices = self.choices(
            &BUTTON_FUNCTIONS,
            current,
            true,
            label,
            HeadsetSetting::Button,
        );
        let group = Group::new().title(strings.button).child(choices);
        Some(
            with_help(
                group,
                HelpTopic::Button,
                (self.strings.help_for)(self.strings.button),
                strings.button_help,
                self.help,
            )
            .into(),
        )
    }

    fn power(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let shut_off = self.find(|setting| match setting {
            HeadsetSetting::AutoShutOff(after) => Some(after),
            _ => None,
        })?;
        let label = |after| auto_shut_off_name(after, strings);
        let mut choices = AUTO_SHUT_OFFS.to_vec();
        if matches!(shut_off, AutoShutOff::Other(_)) {
            let pos = choices
                .iter()
                .position(|after| after.minutes() > shut_off.minutes())
                .unwrap_or(choices.len());
            choices.insert(pos, shut_off);
        }
        let mut group = Group::new()
            .title(strings.auto_shut_off)
            .child(self.choices(&choices, shut_off, true, label, HeadsetSetting::AutoShutOff));
        if let Some(on) = self.find(|setting| match setting {
            HeadsetSetting::WakeOnMotion(on) => Some(on),
            _ => None,
        }) {
            group =
                group.child(self.switch(strings.wake_on_motion, on, HeadsetSetting::WakeOnMotion));
        }
        Some(group.into())
    }

    fn hub_lights(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let mut group = Group::new().title(strings.hub_lights);
        let mut found = false;
        for wanted in [HubLight::First, HubLight::Second] {
            let name = hub_light_name(wanted, strings);
            if let Some(level) = self.find(|setting| match setting {
                HeadsetSetting::HubLight { light, level } if light == wanted => Some(level),
                _ => None,
            }) {
                found = true;
                group = group.child(self.level(name, level, true, move |level| {
                    HeadsetSetting::HubLight {
                        light: wanted,
                        level,
                    }
                }));
            }
        }
        found.then(|| group.into())
    }

    /// Returns the switch of the volume limiter, if the headset told its state.
    pub fn volume_limiter_switch(&self) -> Option<Switch<Msg>> {
        let on = self.find(|setting| match setting {
            HeadsetSetting::VolumeLimiter(on) => Some(on),
            _ => None,
        })?;
        Some(self.switch(
            self.strings.volume_limiter,
            on,
            HeadsetSetting::VolumeLimiter,
        ))
    }

    fn volume_limiter(&self) -> Option<Element<Msg>> {
        let switch = self.volume_limiter_switch()?;
        Some(Group::new().switch(switch).into())
    }

    fn mute_led(&self) -> Option<Element<Msg>> {
        let strings = self.strings;
        let current = self.find(|setting| match setting {
            HeadsetSetting::MuteLedBrightness(level) => Some(level),
            _ => None,
        })?;
        let label = |level| mute_led_name(level, strings);
        let choices = self.choices(
            &MUTE_LED_LEVELS,
            current,
            true,
            label,
            HeadsetSetting::MuteLedBrightness,
        );
        Some(Group::new().title(strings.mute_led).child(choices).into())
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
        let mut group = Group::new().title(strings.bluetooth);
        if let Some(on) = on_power_up {
            group = group.child(self.switch(
                strings.bluetooth_on_power_up,
                on,
                HeadsetSetting::BluetoothOnPowerUp,
            ));
        }
        if let Some(mode) = attenuation {
            let label = |mode| call_attenuation_name(mode, strings);
            group = group
                .child(Label::new(strings.bluetooth_call_audio).role(TextRole::Caption))
                .child(self.choices(
                    &BLUETOOTH_CALL_ATTENUATIONS,
                    mode,
                    true,
                    label,
                    HeadsetSetting::BluetoothCallAttenuation,
                ));
        }
        Some(group.into())
    }
}

/// Returns the message that asks the headset `key` to take `setting`.
const fn change(key: DeviceKey, setting: HeadsetSetting) -> Msg {
    Msg::ApplySetting(key, Setting::Headset(setting))
}

/// Returns the value of `setting` as a headset with `capabilities` shows it on its page, for the
/// step back; `None` for a setting that has none.
pub(crate) fn value_text(
    setting: HeadsetSetting,
    capabilities: &Capabilities,
    strings: &Strings,
) -> Option<String> {
    let percent = |level: Level| {
        let percent = match capabilities.level_max_step(setting.kind()) {
            Some(last) => percent_of_step(step_of_percent(level.get(), last), last),
            None => level.get(),
        };
        format!("{percent}%")
    };
    Some(match setting {
        HeadsetSetting::WakeOnMotion(on)
        | HeadsetSetting::NoiseGate(on)
        | HeadsetSetting::HearingBoost(on)
        | HeadsetSetting::NoiseCancellation(on)
        | HeadsetSetting::VolumeLimiter(on)
        | HeadsetSetting::BluetoothOnPowerUp(on) => {
            let state = if on {
                strings.switch_on
            } else {
                strings.switch_off
            };
            state.to_owned()
        }
        HeadsetSetting::MicMonitoring(level) if offers_monitoring_steps(capabilities) => {
            mic_monitoring_name(step_of_percent(level.get(), 3), strings).to_owned()
        }
        HeadsetSetting::MicSensitivity(level)
        | HeadsetSetting::MicMonitoring(level)
        | HeadsetSetting::NoiseGateLevel(level)
        | HeadsetSetting::HearingBoostLevel(level)
        | HeadsetSetting::NoiseCancellationBalance(level)
        | HeadsetSetting::HubLight { level, .. } => percent(level),
        HeadsetSetting::AutoShutOff(after) => auto_shut_off_name(after, strings),
        HeadsetSetting::HearingBoostMode(mode) => hearing_boost_mode_name(mode, strings).to_owned(),
        HeadsetSetting::Wheel(function) => wheel_name(function, strings).to_owned(),
        HeadsetSetting::Button(function) => button_name(function, strings).to_owned(),
        HeadsetSetting::MuteLedBrightness(level) => mute_led_name(level, strings).to_owned(),
        HeadsetSetting::BluetoothCallAttenuation(mode) => {
            call_attenuation_name(mode, strings).to_owned()
        }
        HeadsetSetting::MicMuted(_)
        | HeadsetSetting::GamePreset(_)
        | HeadsetSetting::MicPreset(_)
        | HeadsetSetting::EqualizerBand { .. } => return None,
    })
}

/// Returns the name of `light` on its page.
pub(crate) const fn hub_light_name(light: HubLight, strings: &Strings) -> &'static str {
    match light {
        HubLight::First => strings.hub_light_first,
        HubLight::Second => strings.hub_light_second,
    }
}

/// Returns the name of `kind` in a message about a failure and in the hint of the step back.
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

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::sample::{SampleState, devices_in};

    #[test]
    fn a_headset_has_the_switches_of_what_it_told() {
        let mut view = devices_in(SampleState::Headset).remove(0);
        let cancellation = HeadsetSetting::NoiseCancellation(true);
        let limiter = HeadsetSetting::VolumeLimiter(true);

        for (settings, expected) in [
            (vec![cancellation, limiter], (true, true)),
            (vec![limiter], (false, true)),
            (Vec::new(), (false, false)),
        ] {
            view.settings = settings.into_iter().map(Setting::Headset).collect();
            let page = Page::new(&view, &[], None, Language::English.strings());

            let switches = (
                page.noise_cancellation_switch().is_some(),
                page.volume_limiter_switch().is_some(),
            );

            assert_eq!(switches, expected);
        }
    }
}
