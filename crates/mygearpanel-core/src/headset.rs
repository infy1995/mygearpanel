//! The settings of a headset: [`HeadsetSetting`] and its value types.

use std::fmt;

use crate::SettingKind;

/// One change to a headset, together with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadsetSetting {
    /// When the headset switches itself off.
    AutoShutOff(AutoShutOff),
    /// Whether the headset wakes up when it is moved.
    WakeOnMotion(bool),
    /// Whether the microphone is muted, by moving it on the headset. Only the
    /// headset changes it, so it can be read but not applied.
    MicMuted(bool),
    /// Microphone sensitivity.
    MicSensitivity(Level),
    /// How loud the wearer hears their own microphone.
    MicMonitoring(Level),
    /// Whether the microphone is silent below the noise gate level.
    NoiseGate(bool),
    /// How loud a sound must be to pass the noise gate.
    NoiseGateLevel(Level),
    /// Whether quiet game sounds are amplified.
    HearingBoost(bool),
    /// Which game sounds are amplified.
    HearingBoostMode(HearingBoostMode),
    /// How much they are amplified.
    HearingBoostLevel(Level),
    /// Whether active noise cancellation is on.
    NoiseCancellation(bool),
    /// Balance from ambient sound (0) to noise cancellation (100).
    NoiseCancellationBalance(Level),
    /// What the wheel on the headset changes.
    Wheel(WheelFunction),
    /// What the button on the headset does.
    Button(ButtonFunction),
    /// Equalizer preset for the game sound.
    GamePreset(GamePreset),
    /// Equalizer preset for the microphone.
    MicPreset(MicPreset),
    /// Gain of one equalizer band.
    EqualizerBand {
        /// Equalizer the band belongs to.
        equalizer: Equalizer,
        /// Which band.
        band: Band,
        /// Its gain.
        gain: Gain,
        /// Center frequency reported by the headset, in hertz, when a device
        /// stores per-band frequencies that can change with the active preset.
        frequency_hz: Option<u16>,
    },
    /// Brightness of a light on the charging hub.
    HubLight {
        /// Which light.
        light: HubLight,
        /// Its brightness.
        level: Level,
    },
    /// Whether the maximum output volume is limited.
    VolumeLimiter(bool),
    /// Brightness of the microphone mute light on the headset.
    MuteLedBrightness(MuteLedBrightness),
    /// Whether Bluetooth turns on automatically with the headset.
    BluetoothOnPowerUp(bool),
    /// What happens to game audio during a Bluetooth voice call.
    BluetoothCallAttenuation(BluetoothCallAttenuation),
}

impl HeadsetSetting {
    /// Returns the kind of this setting, without the value.
    #[must_use]
    pub const fn kind(&self) -> HeadsetSettingKind {
        match self {
            Self::AutoShutOff(_) => HeadsetSettingKind::AutoShutOff,
            Self::WakeOnMotion(_) => HeadsetSettingKind::WakeOnMotion,
            Self::MicMuted(_) => HeadsetSettingKind::MicMuted,
            Self::MicSensitivity(_) => HeadsetSettingKind::MicSensitivity,
            Self::MicMonitoring(_) => HeadsetSettingKind::MicMonitoring,
            Self::NoiseGate(_) => HeadsetSettingKind::NoiseGate,
            Self::NoiseGateLevel(_) => HeadsetSettingKind::NoiseGateLevel,
            Self::HearingBoost(_) => HeadsetSettingKind::HearingBoost,
            Self::HearingBoostMode(_) => HeadsetSettingKind::HearingBoostMode,
            Self::HearingBoostLevel(_) => HeadsetSettingKind::HearingBoostLevel,
            Self::NoiseCancellation(_) => HeadsetSettingKind::NoiseCancellation,
            Self::NoiseCancellationBalance(_) => HeadsetSettingKind::NoiseCancellationBalance,
            Self::Wheel(_) => HeadsetSettingKind::Wheel,
            Self::Button(_) => HeadsetSettingKind::Button,
            Self::GamePreset(_) => HeadsetSettingKind::GamePreset,
            Self::MicPreset(_) => HeadsetSettingKind::MicPreset,
            Self::EqualizerBand {
                equalizer, band, ..
            } => HeadsetSettingKind::EqualizerBand(*equalizer, *band),
            Self::HubLight { light, .. } => HeadsetSettingKind::HubLight(*light),
            Self::VolumeLimiter(_) => HeadsetSettingKind::VolumeLimiter,
            Self::MuteLedBrightness(_) => HeadsetSettingKind::MuteLedBrightness,
            Self::BluetoothOnPowerUp(_) => HeadsetSettingKind::BluetoothOnPowerUp,
            Self::BluetoothCallAttenuation(_) => HeadsetSettingKind::BluetoothCallAttenuation,
        }
    }
}

/// The kind of a [`HeadsetSetting`], without a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeadsetSettingKind {
    /// See [`HeadsetSetting::AutoShutOff`].
    AutoShutOff,
    /// See [`HeadsetSetting::WakeOnMotion`].
    WakeOnMotion,
    /// See [`HeadsetSetting::MicMuted`].
    MicMuted,
    /// See [`HeadsetSetting::MicSensitivity`].
    MicSensitivity,
    /// See [`HeadsetSetting::MicMonitoring`].
    MicMonitoring,
    /// See [`HeadsetSetting::NoiseGate`].
    NoiseGate,
    /// See [`HeadsetSetting::NoiseGateLevel`].
    NoiseGateLevel,
    /// See [`HeadsetSetting::HearingBoost`].
    HearingBoost,
    /// See [`HeadsetSetting::HearingBoostMode`].
    HearingBoostMode,
    /// See [`HeadsetSetting::HearingBoostLevel`].
    HearingBoostLevel,
    /// See [`HeadsetSetting::NoiseCancellation`].
    NoiseCancellation,
    /// See [`HeadsetSetting::NoiseCancellationBalance`].
    NoiseCancellationBalance,
    /// See [`HeadsetSetting::Wheel`].
    Wheel,
    /// See [`HeadsetSetting::Button`].
    Button,
    /// See [`HeadsetSetting::GamePreset`].
    GamePreset,
    /// See [`HeadsetSetting::MicPreset`].
    MicPreset,
    /// See [`HeadsetSetting::EqualizerBand`].
    EqualizerBand(Equalizer, Band),
    /// See [`HeadsetSetting::HubLight`].
    HubLight(HubLight),
    /// See [`HeadsetSetting::VolumeLimiter`].
    VolumeLimiter,
    /// See [`HeadsetSetting::MuteLedBrightness`].
    MuteLedBrightness,
    /// See [`HeadsetSetting::BluetoothOnPowerUp`].
    BluetoothOnPowerUp,
    /// See [`HeadsetSetting::BluetoothCallAttenuation`].
    BluetoothCallAttenuation,
}

impl fmt::Display for HeadsetSettingKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::AutoShutOff => "auto shut-off",
            Self::WakeOnMotion => "wake on motion",
            Self::MicMuted => "microphone mute",
            Self::MicSensitivity => "microphone sensitivity",
            Self::MicMonitoring => "microphone monitoring",
            Self::NoiseGate => "noise gate",
            Self::NoiseGateLevel => "noise gate level",
            Self::HearingBoost => "hearing boost",
            Self::HearingBoostMode => "hearing boost mode",
            Self::HearingBoostLevel => "hearing boost level",
            Self::NoiseCancellation => "noise cancellation",
            Self::NoiseCancellationBalance => "noise cancellation balance",
            Self::Wheel => "wheel function",
            Self::Button => "button function",
            Self::GamePreset => "game equalizer preset",
            Self::MicPreset => "microphone equalizer preset",
            Self::EqualizerBand(Equalizer::Game, _) => "game equalizer band",
            Self::EqualizerBand(Equalizer::Mic, _) => "microphone equalizer band",
            Self::HubLight(_) => "charging hub light",
            Self::VolumeLimiter => "volume limiter",
            Self::MuteLedBrightness => "mute light",
            Self::BluetoothOnPowerUp => "Bluetooth on power-up",
            Self::BluetoothCallAttenuation => "Bluetooth call audio",
        };
        f.write_str(name)
    }
}

/// A strength in percent, from 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Level(u8);

impl Level {
    /// Highest level.
    pub const MAX: u8 = 100;
    /// The lowest level.
    pub const ZERO: Self = Self(0);

    /// Creates a level, or returns `None` above [`Level::MAX`].
    ///
    /// # Examples
    ///
    /// ```
    /// use mygearpanel_core::Level;
    ///
    /// assert_eq!(Level::new(30).map(Level::get), Some(30));
    /// assert_eq!(Level::new(101), None);
    /// ```
    #[must_use]
    pub const fn new(percent: u8) -> Option<Self> {
        if percent <= Self::MAX {
            Some(Self(percent))
        } else {
            None
        }
    }

    /// Returns the level in percent.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// The gain of an equalizer band in tenths of a decibel, from -12 to 12 dB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Gain(i8);

impl Gain {
    /// Zero gain (0.0 dB).
    pub const ZERO: Self = Self(0);

    /// Highest gain in tenths of a decibel; the lowest is `-MAX`.
    pub const MAX: i8 = 120;

    /// Creates a gain from tenths of a decibel, or returns `None` outside
    /// `-120..=120`.
    ///
    /// # Examples
    ///
    /// ```
    /// use mygearpanel_core::Gain;
    ///
    /// assert_eq!(Gain::new(-35).map(Gain::get), Some(-35));
    /// assert_eq!(Gain::new(121), None);
    /// ```
    #[must_use]
    pub const fn new(tenths: i8) -> Option<Self> {
        if tenths >= -Self::MAX && tenths <= Self::MAX {
            Some(Self(tenths))
        } else {
            None
        }
    }

    /// Returns the gain in tenths of a decibel.
    #[must_use]
    pub const fn get(self) -> i8 {
        self.0
    }
}

/// One of the ten bands of an equalizer, counted from the lowest frequency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Band(u8);

impl Band {
    /// Number of bands.
    pub const COUNT: u8 = 10;

    /// Returns every band, the lowest frequency first.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT).map(Self)
    }

    /// Returns the position of the band, from 0.
    #[must_use]
    pub const fn index(self) -> u8 {
        self.0
    }
}

/// An equalizer of a headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Equalizer {
    /// What the wearer hears.
    Game,
    /// What the microphone records.
    Mic,
}

impl Equalizer {
    /// Both equalizers.
    pub const ALL: [Self; 2] = [Self::Game, Self::Mic];

    /// Returns the kind of the setting that holds the chosen preset.
    #[must_use]
    pub const fn preset_kind(self) -> SettingKind {
        SettingKind::Headset(match self {
            Self::Game => HeadsetSettingKind::GamePreset,
            Self::Mic => HeadsetSettingKind::MicPreset,
        })
    }
}

/// A light on the charging hub of a headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HubLight {
    /// The first light.
    First,
    /// The second light.
    Second,
}

/// How long a headset stays on when it is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoShutOff {
    /// It never switches itself off.
    Never,
    /// After 5 minutes.
    After5Minutes,
    /// After 10 minutes.
    After10Minutes,
    /// After 20 minutes.
    After20Minutes,
    /// After 30 minutes.
    After30Minutes,
    /// After another number of minutes (for example 15 or 60 set in the
    /// vendor application).
    Other(u8),
}

impl AutoShutOff {
    /// Creates an auto shut-off interval from a number of minutes (`0` is
    /// [`Self::Never`]).
    #[must_use]
    pub const fn from_minutes(minutes: u8) -> Self {
        match minutes {
            0 => Self::Never,
            5 => Self::After5Minutes,
            10 => Self::After10Minutes,
            20 => Self::After20Minutes,
            30 => Self::After30Minutes,
            other => Self::Other(other),
        }
    }

    /// Returns the interval in minutes (`0` for [`Self::Never`]).
    #[must_use]
    pub const fn minutes(self) -> u8 {
        match self {
            Self::Never => 0,
            Self::After5Minutes => 5,
            Self::After10Minutes => 10,
            Self::After20Minutes => 20,
            Self::After30Minutes => 30,
            Self::Other(minutes) => minutes,
        }
    }
}

/// Brightness of the microphone mute light on a headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MuteLedBrightness {
    /// Light off.
    Off,
    /// Low brightness.
    Low,
    /// Medium brightness.
    Medium,
    /// High brightness.
    High,
}

/// What happens to game audio during a Bluetooth voice call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothCallAttenuation {
    /// Keep game audio unchanged.
    DoNothing,
    /// Lower game audio by 12 dB.
    Lower12Db,
    /// Mute game audio.
    MuteGame,
}

/// Which quiet game sounds a headset amplifies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HearingBoostMode {
    /// The mode of older headsets.
    Legacy,
    /// Footsteps.
    Footsteps,
    /// Gunshots.
    Gunshots,
}

/// What the wheel on a headset changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelFunction {
    /// Microphone monitoring.
    MicMonitoring,
    /// Balance between game and chat sound.
    GameChatMix,
    /// Bass.
    Bass,
    /// Treble.
    Treble,
    /// Noise gate.
    NoiseGate,
}

/// What the button on a headset does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonFunction {
    /// Switches noise cancellation.
    NoiseCancellation,
    /// Chooses the next game equalizer preset.
    NextPreset,
    /// Switches the noise gate.
    NoiseGate,
}

/// Equalizer preset for the game sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamePreset {
    /// Bands set one by one. Only read: a headset chooses it when a band is
    /// changed.
    Custom,
    /// The sound the maker tuned.
    Signature,
    /// All bands at 0 dB.
    Flat,
    /// More bass.
    Bass,
    /// More bass and treble.
    BassAndTreble,
    /// Boosted bass and treble with scooped midrange ("Smiley").
    Smiley,
    /// Clearer voices.
    Vocal,
    /// Highlighted midrange for voices and footsteps ("Focus").
    Focus,
}

/// Equalizer preset for the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicPreset {
    /// Bands set one by one. Only read: a headset chooses it when a band is
    /// changed.
    Custom,
    /// The sound the maker tuned.
    Signature,
    /// All bands at 0 dB.
    Flat,
    /// A fuller voice.
    Full,
    /// A clearer voice.
    Clarity,
    /// A softer voice.
    Smooth,
    /// A balanced voice response.
    Balanced,
}

/// The place for a spare battery in the charging hub of a headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpareBattery {
    /// There is no battery in it.
    Empty,
    /// The charge of the battery in it.
    Charge(Level),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_outside_range_is_rejected() {
        assert_eq!(Gain::new(-120).map(Gain::get), Some(-120));
        assert_eq!(Gain::new(-121), None);
        assert_eq!(Gain::new(i8::MIN), None);
    }

    #[test]
    fn band_all_lists_ten_bands_in_order() {
        let indexes: Vec<u8> = Band::all().map(Band::index).collect();

        assert_eq!(indexes, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn band_setting_kind_tells_equalizer_and_band() {
        let band = Band::all().last().unwrap();
        let setting = HeadsetSetting::EqualizerBand {
            equalizer: Equalizer::Mic,
            band,
            gain: Gain::new(5).unwrap(),
            frequency_hz: None,
        };

        assert_eq!(
            setting.kind(),
            HeadsetSettingKind::EqualizerBand(Equalizer::Mic, band)
        );
        assert_eq!(setting.kind().to_string(), "microphone equalizer band");
    }
}
