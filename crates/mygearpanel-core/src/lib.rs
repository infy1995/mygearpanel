//! Core types and traits of MyGearPanel.
//!
//! This crate knows nothing about specific vendors or the operating system.
//! It defines the shared vocabulary every other crate speaks:
//!
//! - [`Setting`] and its validated value types ([`Dpi`], [`DpiLevels`], [`PollingRate`],
//!   [`LiftOff`], [`SurfaceMode`], [`SwitchMode`], [`ScrollGuard`], [`Lighting`],
//!   [`RgbColor`], [`Brightness`], [`Direction`], [`SleepTime`], [`DebounceLevel`]): *what* can be changed on a device,
//! - [`StoredLight`]: the light that a keyboard computes itself, changed as one
//!   setting,
//! - [`KeyColors`]: the colors of single keys that a keyboard stores,
//! - [`KeyPairs`]: the pairs of keys that cancel each other, which a keyboard stores,
//! - [`Action`]: what a key does, whoever does it,
//! - [`StoredKeys`]: what single keys do, which a keyboard stores,
//! - [`FirmwareVersion`]: the version of the firmware that a device tells,
//! - [`DeviceParts`]: what a device has on it that none of its settings tells,
//! - [`Device`]: a driver for one physical device,
//! - [`ComputerControl`]: the part of a driver that runs the lights of a device,
//!   and its keys where it hands them over,
//! - [`Transport`]: the only way a driver may send and receive bytes,
//! - [`Error`] and [`Result`]: the error type used across the project.
//!
//! # Examples
//!
//! ```
//! use mygearpanel_core::{Dpi, Setting, SettingKind};
//!
//! let setting = Setting::Dpi(Dpi::new(1600)?);
//! assert_eq!(setting.kind(), SettingKind::Dpi);
//! # Ok::<(), mygearpanel_core::Error>(())
//! ```

#![forbid(unsafe_code)]

mod action;
mod backup;
mod battery;
mod capabilities;
mod control;
mod device;
mod error;
mod firmware;
mod headset;
mod key_colors;
mod key_macros;
mod key_pairs;
mod keyboard;
mod parts;
mod setting;
mod stored_keys;
mod stored_light;
mod transport;

pub use action::{
    Action, KeyUsage, KeyWorkKind, KeyboardFunction, MediaKey, Modifiers, MouseAction,
    PointerButton,
};
pub use backup::{Backup, BackupContents, KeyTable, KeyTableChanges, backup_text, is_whole_backup};
pub use battery::Battery;
pub use capabilities::{
    BrightnessControl, Capabilities, DpiRange, DpiSegment, EqualizerPresets, EqualizerSpec,
    LightingCapabilities, OledSpec,
};
pub use control::{ComputerControl, ControlCapabilities, InputEvent, LightFrame, PartId, Shortcut};
pub use device::{
    AskSchedule, Connection, Device, DeviceEvent, DeviceInfo, DeviceKind, OwnSettings, TableOutcome,
};
pub use error::{Error, Result};
pub use firmware::{FirmwarePart, FirmwareVersion};
pub use headset::{
    AutoShutOff, Band, BluetoothCallAttenuation, ButtonFunction, Equalizer, Gain, GamePreset,
    HeadsetSetting, HeadsetSettingKind, HearingBoostMode, HubLight, Level, MicPreset,
    MuteLedBrightness, SpareBattery, WheelFunction,
};
pub use key_colors::KeyColors;
pub use key_macros::{
    KeyMacro, MacroEvent, MacroId, MacroMode, MacroPlay, MacroSlot, MacroSpec, MacroState,
    MacroWriteError, PlayCount, StoredMacros,
};
pub use key_pairs::{HalfPair, KeyPair, KeyPairs, PairRule};
pub use keyboard::{
    FullSizeKeys, KeyboardLayout, KeyboardPart, PartKind, PartLabel, PartName, Place,
};
pub use parts::DeviceParts;
pub use setting::{
    Brightness, DebounceLevel, Direction, Dpi, DpiLevels, LiftOff, Lighting, PollingRate, RgbColor,
    ScrollGuard, Setting, SettingKind, SleepTime, SurfaceMode, SwitchMode,
};
pub use stored_keys::{
    KeyChange, KeyLayer, KeyWork, StoredKeys, StoredKeysSpec, StoredMacro, StoredWork,
};
pub use stored_light::{
    EffectOptions, LightSpeed, StoredColor, StoredEffect, StoredEffects, StoredLight,
};
#[cfg(any(test, feature = "testing"))]
pub use transport::MockTransport;
pub use transport::{Transport, WaitHandle};
