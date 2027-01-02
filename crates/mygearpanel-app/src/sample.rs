//! Sample devices for screenshots and tests: a mouse in several named
//! states, and a small set of different devices. The values are samples,
//! not real device data. The app run with simulated devices keeps its files in
//! [`folder`].

mod backups;
mod bar;
mod stored_macros;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use mygearpanel_core::{
    AutoShutOff, Band, Battery, BluetoothCallAttenuation, Brightness, BrightnessControl,
    ButtonFunction, Capabilities, Connection, ControlCapabilities, DebounceLevel, DeviceInfo,
    DeviceKind, DeviceParts, Dpi, DpiLevels, DpiRange, DpiSegment, Equalizer, FirmwarePart,
    FirmwareVersion, Gain, GamePreset, HeadsetSetting, HeadsetSettingKind, HearingBoostMode,
    HubLight, InputEvent, KeyColors, KeyLayer, KeyPair, KeyPairs, KeyUsage, KeyWork,
    KeyboardFunction, KeyboardLayout, Level, LiftOff, Lighting, LightingCapabilities, MediaKey,
    MicPreset, Modifiers, MuteLedBrightness, OledSpec, PairRule, PartId, PartKind, PartLabel,
    PlayCount, PollingRate, RgbColor, ScrollGuard, Setting, SettingKind, SleepTime, SpareBattery,
    StoredKeys, StoredWork, SurfaceMode, SwitchMode, WheelFunction,
};
use mygearpanel_ui::widget::{MapPick, Picking};
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode, Typing};

use crate::app::{HelpTopic, Msg, Page};
use crate::battery_history::{Load, PowerState, Reading};
use crate::blend_picker::{BlendChange, FillMsg};
use crate::color_picker::{ColorPlace, ColorTarget, Picked};
use crate::control::{ControlChange, Source};
use crate::data_file::FileProblem;
use crate::devices::{
    BatteryPast, DeviceFailure, DeviceView, FailedAction, FailureReason, MacrosState, MacrosView,
    VendorApp,
};
use crate::effects::{EffectKind, LightEffect, WaveColors};
use crate::effects_box::{EffectGroup, EffectsMsg};
use crate::gradient::GradientTheme;
use crate::indicators::{Indicator, IndicatorStates};
use crate::key_actions::{KeyAction, key_parts};
use crate::key_editor::KeysMsg;
use crate::key_test::{KeyTestMsg, TOO_SOON};
use crate::keyboard_page::LightsView;
use crate::macros::{Macro, PlayMode};
use crate::oled::{
    OledBattery, OledConfig, OledMetric, OledNowPlaying, OledPicture, OledPlaybackState,
    OledSnapshot, render_oled_frame_shifted,
};
use crate::pair_pick::PairsMsg;
use crate::profiles::ProfileMsg;
use crate::scan_codes::{scan_code_of, scan_code_of_work};
use crate::selection::{DrawingMsg, PartGroup};
use crate::settings_store::DeviceKey;

pub use backups::BackupSample;
pub use bar::BarSample;
pub use stored_macros::StoredMacroState;

/// The width of the screen of simulated devices and pictures of samples, in pixels.
pub const SCREEN_WIDTH: u32 = 2560;

/// Name of the sample mouse.
const MOUSE_NAME: &str = "PRO X SUPERLIGHT 2";
/// Center frequency of each equalizer band of the sample headset, in hertz.
const NOVA7_FREQUENCIES: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// The highest gain of each band, in tenths of a decibel.
const NOVA7_MAX_GAIN: i8 = 120;

/// The keys of the pairs of the wireless keyboard, and one that does something else.
const KEY_A: PartId = PartId(4);
const KEY_D: PartId = PartId(7);
const KEY_S: PartId = PartId(22);
const KEY_W: PartId = PartId(26);
const KEY_PAUSE: PartId = PartId(72);

/// Two free keys of that keyboard.
const ARROW_RIGHT: PartId = PartId(79);
const ARROW_LEFT: PartId = PartId(80);

/// Other keys of that keyboard, to change what they do.
const KEY_G: PartId = PartId(10);
const KEY_CAPS: PartId = PartId(57);
const KEY_F9: PartId = PartId(66);
const KEY_DELETE: PartId = PartId(76);
const KEY_WIN: PartId = PartId(0xE3);

/// The places of the tabs "Keys" and "Snap Tap" of that keyboard, after its light.
const KEYS_TAB: usize = 1;
const SNAP_TAP_TAB: usize = 2;

/// A macro of Ctrl + C, as `app.ini` keeps it.
const SHORT_MACRO: &str = "once quick a2+0 43+80 43-60 a2-40";

/// A macro of Ctrl + C, the arrow down and V.
const LONGER_MACRO: &str = "once recorded a2+0 43+60 43-140 a2-100 28+30 28-60 56+50 56-130";

/// What the keys of that keyboard do with Fn from the factory.
const SHORTCUTS: [(PartId, KeyboardFunction); 17] = [
    (PartId(30), KeyboardFunction::Bluetooth1),
    (PartId(31), KeyboardFunction::Bluetooth2),
    (PartId(32), KeyboardFunction::Bluetooth3),
    (PartId(33), KeyboardFunction::ConnectAgain),
    (PartId(19), KeyboardFunction::OpenMakerPage),
    (KEY_S, KeyboardFunction::SwitchPairs),
    (PartId(5), KeyboardFunction::ShowBattery),
    (PartId(44), KeyboardFunction::ShowBattery),
    (PartId(0xE5), KeyboardFunction::NextEffect),
    (PartId(40), KeyboardFunction::NextColor),
    (KEY_WIN, KeyboardFunction::LockWindowsKey),
    (PartId(0xE2), KeyboardFunction::LockCommandKey),
    (ARROW_LEFT, KeyboardFunction::Slower),
    (ARROW_RIGHT, KeyboardFunction::Faster),
    (PartId(81), KeyboardFunction::Dimmer),
    (PartId(82), KeyboardFunction::Brighter),
    (PartId(70), KeyboardFunction::LightOff),
];

/// What the sample devices look like (`--sample-devices <state>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SampleState {
    /// The sample mouse on its receiver with 85 %.
    #[default]
    Connected,
    /// No device: the page that is there then, without looking for real ones.
    NoDevices,
    /// The sample mouse with 15 %, not charging.
    LowBattery,
    /// The sample mouse with 60 %, charging.
    Charging,
    /// The sample mouse that is not connected; it keeps its last 85 %.
    NotConnected,
    /// The sample mouse after its settings were taken over from its memory, but not its buttons.
    MouseButtonsLeftOut,
    /// The sample mouse with five levels of the DPI that need the widest row, the one in use
    /// with different axes.
    MouseLevels,
    /// The sample mouse after the user chose its own memory, with the values of that.
    MouseMemory,
    /// A mouse, a keyboard and a headset.
    Several,
    /// The same devices after the headset did not take a value.
    Failure,
    /// The settings page when Windows blocks the start with Windows.
    StartBlocked,
    /// A headset with every setting.
    Headset,
    /// The same headset with a muted microphone and a low battery.
    HeadsetAttention,
    /// The same headset with a spare battery in its hub.
    HeadsetSpareBattery,
    /// The same headset with no battery in its hub.
    HeadsetNoSpareBattery,
    /// The same headset, switched off.
    HeadsetOff,
    /// A headset with microphone, auto shut-off and battery settings.
    HeadsetSimple,
    /// The same headset, switched off.
    HeadsetSimpleOff,
    /// The same headset, connected, with changed presets and saved curves of the user's own.
    HeadsetChangedPreset,
    /// A keyboard that keeps its settings itself.
    Keyboard,
    /// The same keyboard, controlled by MyGearPanel, with W, A, S and D
    /// picked and red, and Caps Lock as Ctrl + C.
    KeyboardControlled,
    /// The keyboard, controlled by MyGearPanel, with nothing chosen yet.
    KeyboardUsual,
    /// The keyboard with a blend of colors over all keys.
    KeyboardBlend,
    /// The keyboard with a blend of cold colors and W, A, S and D red.
    KeyboardOwnKeys,
    /// The keyboard with a blend that the user made, so there are colors used last too.
    KeyboardOwnBlend,
    /// The keyboard with another color on every key.
    KeyboardMixedColors,
    /// The keyboard with a blend while a click takes the color of a key for it.
    KeyboardTakeColor,
    /// The keyboard with a wave in two colors.
    KeyboardEffect,
    /// The keyboard with keys that glow in one color when they are pressed.
    KeyboardGlow,
    /// The keyboard with the wave and the explanation of another effect open.
    KeyboardEffectHelp,
    /// The keyboard with the effect that follows the sound.
    KeyboardMusic,
    /// The keyboard with that wave and both indicators, while Caps Lock
    /// is on.
    KeyboardIndicators,
    /// The keyboard with G1 picked, which plays a macro.
    KeyboardMacro,
    /// The keyboard with G1 picked, whose longer macro is just replayed.
    KeyboardMacroReplay,
    /// The same macro, with one press picked to correct it.
    KeyboardMacroPress,
    /// The keyboard with G1 picked, whose macro plays several times.
    KeyboardMacroTimes,
    /// The keyboard with the wheel picked.
    KeyboardWheel,
    /// The keyboard with the lock button picked.
    KeyboardLock,
    /// The keyboard, controlled by MyGearPanel, that is not connected.
    KeyboardAway,
    /// The same keyboard while it restarts for another polling rate.
    KeyboardRestarting,
    /// The same keyboard, away while the application of its vendor runs.
    KeyboardInUse,
    /// A keyboard with one color for all keys and a small screen, both in use.
    KeyboardOneColor,
    /// The same keyboard showing a playing track on its OLED display.
    KeyboardNowPlaying,
    /// A keyboard whose lights alone MyGearPanel controls, with a small screen.
    KeyboardLights,
    /// The same keyboard before the user chose who controls it: with the note about that.
    KeyboardLightsFirst,
    /// The same keyboard after the user chose its own memory.
    KeyboardMemory,
    /// The same keyboard, never chosen, while it waits for the application of its vendor to end.
    KeyboardHeldBack,
    /// A wireless keyboard on its receiver with 36 % and still light in one color.
    KeyboardWireless,
    /// The same keyboard on its cable with 64 %, charging.
    KeyboardWirelessCharging,
    /// The same keyboard asleep; it keeps its last 36 %.
    KeyboardAsleep,
    /// The same keyboard asleep, below the messages about a file and about a change that failed.
    KeyboardMessages,
    /// The same keyboard with a wave in the rainbow.
    KeyboardLight,
    /// The same keyboard with slanted stripes in one color.
    KeyboardLightColor,
    /// The same keyboard with a color that it does not tell.
    KeyboardLightUnknown,
    /// The same keyboard with its light off.
    KeyboardLightOff,
    /// The same keyboard with colors of single keys.
    KeyboardLightKeys,
    /// The same keyboard with those colors in view, while it shows a wave.
    KeyboardLightKeysNote,
    /// The keyboard with only the effects that follow the keys in view.
    KeyboardEffectFilter,
    /// The keyboard with all of its effects in view.
    KeyboardEffectsAll,
    /// The keyboard of the stored light, with a part of a name to search for.
    KeyboardLightSearch,
    /// The same keyboard, with a search that finds nothing.
    KeyboardLightNotFound,
    /// The same keyboard with colors of single keys on, and W, A, S and D picked.
    KeyboardLightKeysPicked,
    /// The same keyboard with a blend of colors over all keys.
    KeyboardLightKeysBlend,
    /// The same keyboard asleep, with a color that it did not tell.
    KeyboardLightAsleep,
    /// The same keyboard on Bluetooth, where its settings cannot be changed.
    KeyboardLightBluetooth,
    /// The same keyboard with two pairs of keys, the first of them shown.
    KeyboardSnapTap,
    /// The same keyboard with the first key of that pair held.
    KeyboardSnapTapHeld,
    /// The same keyboard with both keys of the pair held, and both arrive.
    KeyboardSnapTapBoth,
    /// The same keyboard in the middle of the example of that pair.
    KeyboardSnapTapExample,
    /// The same keyboard without a pair.
    KeyboardSnapTapNone,
    /// The same keyboard with two arrow keys picked for a new pair.
    KeyboardSnapTapNewPair,
    /// The same keyboard asleep, before its pairs of keys were read.
    KeyboardSnapTapNotRead,
    /// The keyboard of `KeyboardSnapTap` with its pairs switched on by Fn+S.
    KeyboardSnapTapOn,
    /// The same keyboard with its pairs switched off by Fn+S.
    KeyboardSnapTapOff,
    /// The same keyboard with Caps Lock picked, which presses Ctrl + Shift + Esc.
    KeyboardKeys,
    /// The same keyboard while the key for Caps Lock is chosen on the drawing.
    KeyboardKeysChoosing,
    /// The same keyboard with a key of a pair picked.
    KeyboardKeysPair,
    /// The same keyboard with F9 picked, which does something that the app does not know.
    KeyboardKeysUnknown,
    /// The same keyboard with what its keys do with Fn.
    KeyboardKeysFn,
    /// The same keyboard with a new shortcut on Fn+G, picked.
    KeyboardKeysFnKey,
    /// The same keyboard with the only key picked that locks the Windows key.
    KeyboardKeysFnLock,
    /// The same keyboard with the shortcut picked that resets it.
    KeyboardKeysReset,
    /// The same keyboard while several of its keys are held down.
    KeyboardKeysHeld,
    /// The same keyboard in the middle of a test of its keys: some were pressed, two of them typed
    /// twice, and one is held.
    KeyboardKeyTest,
    /// The same keyboard after that test.
    KeyboardKeyTestOver,
    /// A keyboard that MyGearPanel controls, in the middle of such a test: some of the keys were
    /// pressed that only the driver hears of, and the wheel was turned one way just now.
    KeyboardKeyTestControlled,
    /// The same keyboard with Pause picked and its macro in this state.
    KeyboardStoredMacro(StoredMacroState),
    /// The headset with a backup that differs, whose curve replaces a kept one and whose
    /// charging hub is not there; or after a restore of which one part was not kept.
    HeadsetBackup(BackupSample),
    /// The keyboard of `KeyboardSnapTap` with a backup of its settings.
    KeyboardBackup(BackupSample),
    /// Several devices, for the bar with them.
    Bar(BarSample),
}

impl SampleState {
    /// Every state, in the order of the documentation.
    pub const ALL: [Self; 129] = [
        Self::Connected,
        Self::NoDevices,
        Self::LowBattery,
        Self::Charging,
        Self::NotConnected,
        Self::MouseButtonsLeftOut,
        Self::MouseLevels,
        Self::MouseMemory,
        Self::Several,
        Self::Failure,
        Self::StartBlocked,
        Self::Headset,
        Self::HeadsetAttention,
        Self::HeadsetSpareBattery,
        Self::HeadsetNoSpareBattery,
        Self::HeadsetOff,
        Self::HeadsetSimple,
        Self::HeadsetSimpleOff,
        Self::HeadsetChangedPreset,
        Self::Keyboard,
        Self::KeyboardControlled,
        Self::KeyboardUsual,
        Self::KeyboardBlend,
        Self::KeyboardOwnKeys,
        Self::KeyboardOwnBlend,
        Self::KeyboardMixedColors,
        Self::KeyboardTakeColor,
        Self::KeyboardEffect,
        Self::KeyboardGlow,
        Self::KeyboardEffectHelp,
        Self::KeyboardMusic,
        Self::KeyboardIndicators,
        Self::KeyboardMacro,
        Self::KeyboardMacroReplay,
        Self::KeyboardMacroPress,
        Self::KeyboardMacroTimes,
        Self::KeyboardWheel,
        Self::KeyboardLock,
        Self::KeyboardAway,
        Self::KeyboardRestarting,
        Self::KeyboardInUse,
        Self::KeyboardOneColor,
        Self::KeyboardNowPlaying,
        Self::KeyboardLights,
        Self::KeyboardLightsFirst,
        Self::KeyboardMemory,
        Self::KeyboardHeldBack,
        Self::KeyboardWireless,
        Self::KeyboardWirelessCharging,
        Self::KeyboardAsleep,
        Self::KeyboardMessages,
        Self::KeyboardLight,
        Self::KeyboardLightColor,
        Self::KeyboardLightUnknown,
        Self::KeyboardLightOff,
        Self::KeyboardLightKeys,
        Self::KeyboardLightKeysNote,
        Self::KeyboardEffectFilter,
        Self::KeyboardEffectsAll,
        Self::KeyboardLightSearch,
        Self::KeyboardLightNotFound,
        Self::KeyboardLightKeysPicked,
        Self::KeyboardLightKeysBlend,
        Self::KeyboardLightAsleep,
        Self::KeyboardLightBluetooth,
        Self::KeyboardSnapTap,
        Self::KeyboardSnapTapHeld,
        Self::KeyboardSnapTapBoth,
        Self::KeyboardSnapTapExample,
        Self::KeyboardSnapTapNone,
        Self::KeyboardSnapTapNewPair,
        Self::KeyboardSnapTapNotRead,
        Self::KeyboardSnapTapOn,
        Self::KeyboardSnapTapOff,
        Self::KeyboardKeys,
        Self::KeyboardKeysChoosing,
        Self::KeyboardKeysPair,
        Self::KeyboardKeysUnknown,
        Self::KeyboardKeysFn,
        Self::KeyboardKeysFnKey,
        Self::KeyboardKeysFnLock,
        Self::KeyboardKeysReset,
        Self::KeyboardKeysHeld,
        Self::KeyboardKeyTest,
        Self::KeyboardKeyTestOver,
        Self::KeyboardKeyTestControlled,
        Self::KeyboardStoredMacro(StoredMacroState::Empty),
        Self::KeyboardStoredMacro(StoredMacroState::Saved),
        Self::KeyboardStoredMacro(StoredMacroState::Press),
        Self::KeyboardStoredMacro(StoredMacroState::Help),
        Self::KeyboardStoredMacro(StoredMacroState::Recording),
        Self::KeyboardStoredMacro(StoredMacroState::Draft),
        Self::KeyboardStoredMacro(StoredMacroState::Left),
        Self::KeyboardStoredMacro(StoredMacroState::Full),
        Self::KeyboardStoredMacro(StoredMacroState::TooLong),
        Self::KeyboardStoredMacro(StoredMacroState::NoRoom),
        Self::KeyboardStoredMacro(StoredMacroState::Saving),
        Self::KeyboardStoredMacro(StoredMacroState::Failed),
        Self::KeyboardStoredMacro(StoredMacroState::Away),
        Self::KeyboardStoredMacro(StoredMacroState::Missing),
        Self::KeyboardStoredMacro(StoredMacroState::MissingUnknown),
        Self::KeyboardStoredMacro(StoredMacroState::Unreadable),
        Self::KeyboardStoredMacro(StoredMacroState::Foreign),
        Self::KeyboardStoredMacro(StoredMacroState::ForeignAsk),
        Self::KeyboardStoredMacro(StoredMacroState::Unfinished),
        Self::KeyboardStoredMacro(StoredMacroState::UnfinishedAsk),
        Self::KeyboardStoredMacro(StoredMacroState::Finishing),
        Self::KeyboardStoredMacro(StoredMacroState::UnfinishedRemoval),
        Self::KeyboardStoredMacro(StoredMacroState::Unclear),
        Self::HeadsetBackup(BackupSample::Differs),
        Self::HeadsetBackup(BackupSample::Failed),
        Self::KeyboardBackup(BackupSample::None),
        Self::KeyboardBackup(BackupSample::Damaged),
        Self::KeyboardBackup(BackupSample::Saved),
        Self::KeyboardBackup(BackupSample::Help),
        Self::KeyboardBackup(BackupSample::Comparing),
        Self::KeyboardBackup(BackupSample::Differs),
        Self::KeyboardBackup(BackupSample::LeftOut),
        Self::KeyboardBackup(BackupSample::Same),
        Self::KeyboardBackup(BackupSample::NotCompared),
        Self::KeyboardBackup(BackupSample::Restoring),
        Self::KeyboardBackup(BackupSample::Restored),
        Self::KeyboardBackup(BackupSample::Failed),
        Self::Bar(BarSample::One),
        Self::Bar(BarSample::Two),
        Self::Bar(BarSample::Four),
        Self::Bar(BarSample::Six),
        Self::Bar(BarSample::Ten),
        Self::Bar(BarSample::AllStates),
    ];

    /// Returns the name used on the command line, e.g. `low-battery`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::NoDevices => "no-devices",
            Self::LowBattery => "low-battery",
            Self::Charging => "charging",
            Self::NotConnected => "not-connected",
            Self::MouseButtonsLeftOut => "mouse-buttons-left-out",
            Self::MouseLevels => "mouse-levels",
            Self::MouseMemory => "mouse-memory",
            Self::Several => "several",
            Self::Failure => "failure",
            Self::StartBlocked => "start-blocked",
            Self::Headset => "headset",
            Self::HeadsetAttention => "headset-attention",
            Self::HeadsetSpareBattery => "headset-spare-battery",
            Self::HeadsetNoSpareBattery => "headset-no-spare-battery",
            Self::HeadsetOff => "headset-off",
            Self::HeadsetSimple => "headset-simple",
            Self::HeadsetSimpleOff => "headset-simple-off",
            Self::HeadsetChangedPreset => "headset-changed-preset",
            Self::Keyboard => "keyboard",
            Self::KeyboardControlled => "keyboard-controlled",
            Self::KeyboardUsual => "keyboard-usual",
            Self::KeyboardBlend => "keyboard-blend",
            Self::KeyboardOwnKeys => "keyboard-own-keys",
            Self::KeyboardOwnBlend => "keyboard-own-blend",
            Self::KeyboardMixedColors => "keyboard-mixed-colors",
            Self::KeyboardTakeColor => "keyboard-take-color",
            Self::KeyboardEffect => "keyboard-effect",
            Self::KeyboardGlow => "keyboard-glow",
            Self::KeyboardEffectHelp => "keyboard-effect-help",
            Self::KeyboardMusic => "keyboard-music",
            Self::KeyboardIndicators => "keyboard-indicators",
            Self::KeyboardMacro => "keyboard-macro",
            Self::KeyboardMacroReplay => "keyboard-macro-replay",
            Self::KeyboardMacroPress => "keyboard-macro-press",
            Self::KeyboardMacroTimes => "keyboard-macro-times",
            Self::KeyboardWheel => "keyboard-wheel",
            Self::KeyboardLock => "keyboard-lock",
            Self::KeyboardAway => "keyboard-away",
            Self::KeyboardRestarting => "keyboard-restarting",
            Self::KeyboardInUse => "keyboard-in-use",
            Self::KeyboardOneColor => "keyboard-one-color",
            Self::KeyboardNowPlaying => "keyboard-now-playing",
            Self::KeyboardLights => "keyboard-lights",
            Self::KeyboardLightsFirst => "keyboard-lights-first",
            Self::KeyboardMemory => "keyboard-memory",
            Self::KeyboardHeldBack => "keyboard-held-back",
            Self::KeyboardWireless => "keyboard-wireless",
            Self::KeyboardWirelessCharging => "keyboard-wireless-charging",
            Self::KeyboardAsleep => "keyboard-asleep",
            Self::KeyboardMessages => "keyboard-messages",
            Self::KeyboardLight => "keyboard-light",
            Self::KeyboardLightColor => "keyboard-light-color",
            Self::KeyboardLightUnknown => "keyboard-light-unknown",
            Self::KeyboardLightOff => "keyboard-light-off",
            Self::KeyboardLightKeys => "keyboard-light-keys",
            Self::KeyboardLightKeysNote => "keyboard-light-keys-note",
            Self::KeyboardEffectFilter => "keyboard-effect-filter",
            Self::KeyboardEffectsAll => "keyboard-effects-all",
            Self::KeyboardLightSearch => "keyboard-light-search",
            Self::KeyboardLightNotFound => "keyboard-light-not-found",
            Self::KeyboardLightKeysPicked => "keyboard-light-keys-picked",
            Self::KeyboardLightKeysBlend => "keyboard-light-keys-blend",
            Self::KeyboardLightAsleep => "keyboard-light-asleep",
            Self::KeyboardLightBluetooth => "keyboard-light-bluetooth",
            Self::KeyboardSnapTap => "keyboard-snap-tap",
            Self::KeyboardSnapTapHeld => "keyboard-snap-tap-held",
            Self::KeyboardSnapTapBoth => "keyboard-snap-tap-both",
            Self::KeyboardSnapTapExample => "keyboard-snap-tap-example",
            Self::KeyboardSnapTapNone => "keyboard-snap-tap-none",
            Self::KeyboardSnapTapNewPair => "keyboard-snap-tap-new-pair",
            Self::KeyboardSnapTapNotRead => "keyboard-snap-tap-not-read",
            Self::KeyboardSnapTapOn => "keyboard-snap-tap-on",
            Self::KeyboardSnapTapOff => "keyboard-snap-tap-off",
            Self::KeyboardKeys => "keyboard-keys",
            Self::KeyboardKeysChoosing => "keyboard-keys-choosing",
            Self::KeyboardKeysPair => "keyboard-keys-pair",
            Self::KeyboardKeysUnknown => "keyboard-keys-unknown",
            Self::KeyboardKeysFn => "keyboard-keys-fn",
            Self::KeyboardKeysFnKey => "keyboard-keys-fn-key",
            Self::KeyboardKeysFnLock => "keyboard-keys-fn-lock",
            Self::KeyboardKeysReset => "keyboard-keys-reset",
            Self::KeyboardKeysHeld => "keyboard-keys-held",
            Self::KeyboardKeyTest => "keyboard-key-test",
            Self::KeyboardKeyTestOver => "keyboard-key-test-over",
            Self::KeyboardKeyTestControlled => "keyboard-key-test-controlled",
            Self::KeyboardStoredMacro(state) => state.name(),
            Self::HeadsetBackup(BackupSample::Failed) => "headset-backup-failed",
            Self::HeadsetBackup(_) => "headset-backup-differs",
            Self::KeyboardBackup(sample) => sample.name(),
            Self::Bar(sample) => sample.name(),
        }
    }

    /// Returns the state called `name`, if there is one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.name() == name)
    }
}

/// Returns the sample mouse as the device worker reports it, connected and
/// with every setting.
#[must_use]
pub fn sample_mouse() -> DeviceView {
    let dpi = Dpi::new(1600).ok();
    let settings = [
        dpi.map(Setting::Dpi),
        dpi.map(|dpi| Setting::DpiXy { x: dpi, y: dpi }),
        "400 800 [1600] 3200".parse().ok().map(Setting::DpiLevels),
        Some(Setting::PollingRate(PollingRate::Hz2000)),
        Some(Setting::LiftOff(LiftOff::Low)),
        Some(Setting::Surface(SurfaceMode::Auto)),
        Some(Setting::Switches(SwitchMode::Hybrid)),
        ScrollGuard::after_ms(300).ok().map(Setting::ScrollGuard),
    ];
    DeviceView {
        key: DeviceKey::new(0x046d, 0x40a9),
        info: DeviceInfo {
            vendor_id: 0x046d,
            product_id: 0x40a9,
            name: MOUSE_NAME.to_owned(),
            kind: DeviceKind::Mouse,
        },
        short_name: Some("Superlight 2"),
        connection: Some(Connection::Wireless),
        last_connection: Connection::Wireless,
        keeps_settings: false,
        answers_one_computer: false,
        spare_battery: None,
        takes_settings: true,
        custom_curves: Vec::new(),
        unfinished_curves: Vec::new(),
        changed_presets: Vec::new(),
        restarts: false,
        layout: None,
        parts: DeviceParts {
            left_buttons: 2,
            right_buttons: 0,
            dpi_button: false,
        },
        control: None,
        is_controlled: false,
        has_memory: true,
        capabilities: Capabilities {
            dpi: sample_dpi(),
            // The receiver of the Superlight 2 reports every rate, 125 to
            // 8000 Hz (0x007F, docs/protocols/logitech.md, "Extended
            // adjustable report rate"); the cable only up to 1000 Hz.
            polling_rates: PollingRate::ALL.to_vec(),
            battery: true,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: Vec::new(),
        },
        supported: vec![
            SettingKind::Dpi,
            SettingKind::DpiXy,
            SettingKind::DpiLevels,
            SettingKind::PollingRate,
            SettingKind::LiftOff,
            SettingKind::Surface,
            SettingKind::Switches,
            SettingKind::ScrollGuard,
        ],
        settings: settings.into_iter().flatten().collect(),
        battery: Battery::new(85, false).ok(),
        key_colors: None,
        key_pairs: None,
        pairs_on: None,
        stored_keys: BTreeMap::new(),
        macros: None,
        restore: None,
        tells_firmware: true,
        firmware: vec![
            firmware(FirmwarePart::Device, "32.5.29"),
            firmware(FirmwarePart::Receiver, "7.2.11"),
        ],
    }
}

/// Gives `mouse` the levels of `text`, and the DPI of the one in use.
fn set_levels(mouse: &mut DeviceView, text: &str) {
    let Ok(levels) = text.parse::<DpiLevels>() else {
        return;
    };
    let (x, y) = levels.in_use();
    for setting in &mut mouse.settings {
        match setting {
            Setting::Dpi(dpi) => *dpi = x,
            Setting::DpiXy { .. } => *setting = Setting::DpiXy { x, y },
            Setting::DpiLevels(shown) => *shown = levels,
            _ => {}
        }
    }
}

/// Gives `mouse` the levels of `state`: the widest ones, or those in its own memory.
fn use_levels(mouse: &mut DeviceView, state: SampleState) {
    if state == SampleState::MouseLevels {
        set_levels(mouse, "12000 16000 [20000,32000] 32000 44000");
    } else {
        use_memory(mouse);
    }
}

/// Lets `mouse` work with its own memory, as the worker tells of it then: with other
/// values.
fn use_memory(mouse: &mut DeviceView) {
    mouse.takes_settings = false;
    set_levels(mouse, "800 1200 [2400]");
    for setting in &mut mouse.settings {
        if let Setting::PollingRate(rate) = setting {
            *rate = PollingRate::Hz1000;
        }
    }
}

fn firmware(part: FirmwarePart, version: &str) -> FirmwareVersion {
    FirmwareVersion {
        part,
        version: version.to_owned(),
    }
}

/// Makes `view` tell this `version` of its own firmware.
fn tell_firmware(view: &mut DeviceView, version: &str) {
    view.tells_firmware = true;
    view.firmware = vec![firmware(FirmwarePart::Device, version)];
}

/// Returns the sample devices of `--sample-devices`: one connected mouse.
#[must_use]
pub fn sample_devices() -> Vec<DeviceView> {
    vec![sample_mouse()]
}

/// Returns the sample devices in `state`.
#[must_use]
pub fn devices_in(state: SampleState) -> Vec<DeviceView> {
    let mut mouse = sample_mouse();
    match state {
        SampleState::Connected | SampleState::MouseButtonsLeftOut | SampleState::StartBlocked => {}
        SampleState::NoDevices => return Vec::new(),
        SampleState::LowBattery => mouse.battery = Battery::new(15, false).ok(),
        SampleState::Charging => mouse.battery = Battery::new(60, true).ok(),
        SampleState::NotConnected => mouse.connection = None,
        SampleState::MouseMemory | SampleState::MouseLevels => use_levels(&mut mouse, state),
        SampleState::Several | SampleState::Failure => return vec![mouse, keyboard(), headset()],
        SampleState::Headset => return vec![headset_with_settings()],
        SampleState::HeadsetAttention => return vec![headset_that_needs_attention()],
        SampleState::HeadsetSpareBattery
        | SampleState::HeadsetNoSpareBattery
        | SampleState::HeadsetOff => return vec![headset_in(state)],
        SampleState::HeadsetSimple => return vec![headset_simple(Some(Connection::Wireless))],
        SampleState::HeadsetSimpleOff => return vec![headset_simple(None)],
        SampleState::HeadsetChangedPreset => return vec![headset_with_changed_presets()],
        SampleState::Keyboard
        | SampleState::KeyboardControlled
        | SampleState::KeyboardUsual
        | SampleState::KeyboardBlend
        | SampleState::KeyboardOwnKeys
        | SampleState::KeyboardOwnBlend
        | SampleState::KeyboardMixedColors
        | SampleState::KeyboardTakeColor
        | SampleState::KeyboardEffect
        | SampleState::KeyboardEffectFilter
        | SampleState::KeyboardEffectsAll
        | SampleState::KeyboardGlow
        | SampleState::KeyboardEffectHelp
        | SampleState::KeyboardMusic
        | SampleState::KeyboardIndicators
        | SampleState::KeyboardMacro
        | SampleState::KeyboardMacroReplay
        | SampleState::KeyboardMacroPress
        | SampleState::KeyboardMacroTimes
        | SampleState::KeyboardWheel
        | SampleState::KeyboardKeyTestControlled
        | SampleState::KeyboardLock => {
            return vec![keyboard_with_settings()];
        }
        SampleState::KeyboardAway
        | SampleState::KeyboardInUse
        | SampleState::KeyboardRestarting => return vec![keyboard_away(state)],
        SampleState::KeyboardOneColor | SampleState::KeyboardNowPlaying => {
            return vec![keyboard_of_one_color()];
        }
        SampleState::KeyboardLights
        | SampleState::KeyboardLightsFirst
        | SampleState::KeyboardMemory
        | SampleState::KeyboardHeldBack => return vec![keyboard_with_lights_in(state)],
        SampleState::KeyboardWireless => return vec![wireless_keyboard()],
        SampleState::KeyboardWirelessCharging => return vec![charging_keyboard()],
        SampleState::KeyboardAsleep | SampleState::KeyboardSnapTapNotRead => {
            return vec![asleep(wireless_keyboard())];
        }
        SampleState::KeyboardMessages => return vec![asleep(keyboard_with_stored_keys())],
        SampleState::KeyboardLight
        | SampleState::KeyboardLightKeysNote
        | SampleState::KeyboardLightSearch
        | SampleState::KeyboardLightNotFound => {
            return vec![keyboard_with_light("on wave 100 3 right rainbow")];
        }
        SampleState::KeyboardLightColor
        | SampleState::KeyboardLightUnknown
        | SampleState::KeyboardLightOff => return vec![keyboard_with_light(light_in(state))],
        SampleState::KeyboardLightKeys
        | SampleState::KeyboardLightKeysPicked
        | SampleState::KeyboardLightKeysBlend => {
            return vec![keyboard_with_light("on key_colors 75 3 - unknown")];
        }
        SampleState::KeyboardLightAsleep => {
            return vec![asleep(keyboard_with_light("on fountain 100 3 - unknown"))];
        }
        SampleState::KeyboardLightBluetooth => return vec![keyboard_on_bluetooth()],
        SampleState::KeyboardSnapTap
        | SampleState::KeyboardSnapTapHeld
        | SampleState::KeyboardSnapTapBoth
        | SampleState::KeyboardSnapTapExample
        | SampleState::KeyboardSnapTapNewPair => return vec![keyboard_with_pairs(None)],
        SampleState::KeyboardSnapTapNone => return vec![keyboard_without_pairs()],
        SampleState::KeyboardSnapTapOn => return vec![keyboard_with_pairs(Some(true))],
        SampleState::KeyboardSnapTapOff => return vec![keyboard_with_pairs(Some(false))],
        SampleState::KeyboardKeys
        | SampleState::KeyboardKeysChoosing
        | SampleState::KeyboardKeysPair
        | SampleState::KeyboardKeysUnknown
        | SampleState::KeyboardKeysFn
        | SampleState::KeyboardKeysFnLock
        | SampleState::KeyboardKeysReset
        | SampleState::KeyboardKeysHeld
        | SampleState::KeyboardKeyTest
        | SampleState::KeyboardKeyTestOver => return vec![keyboard_with_stored_keys()],
        SampleState::KeyboardKeysFnKey => return vec![keyboard_with_own_shortcut()],
        SampleState::KeyboardStoredMacro(state) => return vec![stored_macros::keyboard(state)],
        SampleState::HeadsetBackup(sample) => return vec![backups::headset(sample)],
        SampleState::KeyboardBackup(sample) => return vec![backups::keyboard(sample)],
        SampleState::Bar(sample) => return bar::devices(sample),
    }
    vec![mouse]
}

/// Returns the stored light of `state` with a color of its own, an unknown one, or off.
const fn light_in(state: SampleState) -> &'static str {
    match state {
        SampleState::KeyboardLightColor => "on tilt 75 4 right 9933ff",
        SampleState::KeyboardLightUnknown => "on breathing 100 3 - unknown",
        _ => "off wave 50 3 right rainbow",
    }
}

/// Returns `device` while it is not connected.
fn asleep(device: DeviceView) -> DeviceView {
    DeviceView {
        connection: None,
        is_controlled: false,
        has_memory: false,
        ..device
    }
}

/// Returns the keyboard with settings while it is not connected, as `state` has it.
fn keyboard_away(state: SampleState) -> DeviceView {
    DeviceView {
        restarts: state == SampleState::KeyboardRestarting,
        ..asleep(keyboard_with_settings())
    }
}

/// Returns the keyboard with a wave in the rainbow on Bluetooth.
fn keyboard_on_bluetooth() -> DeviceView {
    let mut keyboard = keyboard_with_light("on wave 100 3 right rainbow");
    keyboard.connection = Some(Connection::Bluetooth);
    keyboard.last_connection = Connection::Bluetooth;
    keyboard.takes_settings = false;
    // There it tells none; this one was read on its receiver.
    keyboard.tells_firmware = false;
    keyboard
}

/// Returns the wireless keyboard while it charges on its cable.
fn charging_keyboard() -> DeviceView {
    let mut keyboard = wireless_keyboard();
    keyboard.connection = Some(Connection::Wired);
    keyboard.last_connection = Connection::Wired;
    keyboard.battery = Battery::new(64, true).ok();
    keyboard
}

/// Returns the headset with a low battery and its microphone muted.
fn headset_that_needs_attention() -> DeviceView {
    let mut headset = headset_with_settings();
    headset.battery = Battery::new(15, false).ok();
    for setting in &mut headset.settings {
        if *setting == Setting::Headset(HeadsetSetting::MicMuted(false)) {
            *setting = Setting::Headset(HeadsetSetting::MicMuted(true));
        }
    }
    headset
}

/// Returns the keyboard that stores its keys, with a shortcut of the user on Fn+G.
fn keyboard_with_own_shortcut() -> DeviceView {
    let mut keyboard = keyboard_with_stored_keys();
    let light_off = StoredWork::Set(KeyWork::Keyboard(KeyboardFunction::LightOff));
    if let Some(with_fn) = keyboard.stored_keys.get_mut(&KeyLayer::WithFn) {
        with_fn.works.insert(KEY_G, light_off);
    }
    keyboard
}

/// Returns the sample Apex Pro keyboard with lights-only computer control.
fn keyboard_with_lights() -> DeviceView {
    let mut keyboard = keyboard_of_one_color();
    keyboard.control = Some(ControlCapabilities::default());
    keyboard.is_controlled = true;
    keyboard
}

/// Returns that keyboard in `state`: nothing controls it while it works from its own memory.
fn keyboard_with_lights_in(state: SampleState) -> DeviceView {
    DeviceView {
        is_controlled: !matches!(
            state,
            SampleState::KeyboardMemory | SampleState::KeyboardHeldBack
        ),
        ..keyboard_with_lights()
    }
}

/// Returns the steps that show a lights-only controlled keyboard with WASD highlighted.
fn lights_only_steps() -> Vec<Msg> {
    let key = keyboard_of_one_color().key;
    let wasd = PartGroup::Wasd
        .parts(&mygearpanel_devices::APEX_PRO_LAYOUT)
        .into_iter()
        .collect();
    let mut steps = oled_steps();
    steps.extend([
        Msg::ChangeControl(key, ControlChange::Source(Source::App)),
        Msg::ChangeControl(key, ControlChange::Color(RgbColor::new(0x00, 0xCC, 0xFF))),
        Msg::Drawing(DrawingMsg::PickGroup(PartGroup::Wasd)),
        Msg::ChangeControl(
            key,
            ControlChange::Paint(wasd, RgbColor::new(0xFF, 0x40, 0x00)),
        ),
    ]);
    steps
}

/// Returns steps for sample states that do not use the controlled keyboard.
fn standalone_steps(state: SampleState) -> Option<Vec<Msg>> {
    Some(match state {
        SampleState::KeyboardOneColor | SampleState::KeyboardLightsFirst => oled_steps(),
        SampleState::KeyboardNowPlaying => now_playing_steps(),
        SampleState::MouseMemory => {
            let memory = ControlChange::Source(Source::Device);
            vec![Msg::ChangeControl(sample_mouse().key, memory)]
        }
        SampleState::KeyboardMemory => {
            let memory = ControlChange::Source(Source::Device);
            vec![Msg::ChangeControl(keyboard_with_lights().key, memory)]
        }
        SampleState::KeyboardHeldBack => {
            vec![Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg])]
        }
        SampleState::KeyboardLights => lights_only_steps(),
        SampleState::StartBlocked => blocked_start_steps(),
        SampleState::MouseButtonsLeftOut => vec![Msg::ButtonsLeftOut(sample_mouse().key, true)],
        SampleState::Failure => vec![failed_change()],
        SampleState::KeyboardKeyTest | SampleState::KeyboardKeyTestOver => key_test_steps(state),
        SampleState::KeyboardKeyTestControlled => controlled_key_test_steps(),
        SampleState::KeyboardInUse => vec![
            Msg::ChangeControl(keyboard().key, ControlChange::Source(Source::App)),
            Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]),
        ],
        SampleState::KeyboardMessages => vec![
            Msg::FileProblem(FileProblem::Damaged),
            Msg::ApplyFailed(DeviceFailure {
                device: wireless_keyboard().key,
                action: FailedAction::Apply,
                setting: Some(SettingKind::StoredLight),
                reason: FailureReason::TimedOut,
            }),
        ],
        SampleState::KeyboardBackup(it) | SampleState::HeadsetBackup(it) => backups::steps(it),
        SampleState::Bar(it) => bar::steps(it),
        _ => return None,
    })
}

/// Returns what the user did before the page looks like `state`, after the
/// devices of [`devices_in`] were found.
#[must_use]
pub fn steps_in(state: SampleState) -> Vec<Msg> {
    if let Some(steps) = standalone_steps(state) {
        return steps;
    }
    let key = keyboard_with_settings().key;
    let mut steps = vec![Msg::ChangeControl(key, ControlChange::Source(Source::App))];
    match state {
        SampleState::KeyboardControlled => steps.extend(colors_and_shortcut(key)),
        SampleState::KeyboardUsual
        | SampleState::KeyboardAway
        | SampleState::KeyboardRestarting => {}
        SampleState::KeyboardMixedColors => steps.push(mixed_colors(key)),
        SampleState::KeyboardBlend
        | SampleState::KeyboardOwnKeys
        | SampleState::KeyboardOwnBlend
        | SampleState::KeyboardTakeColor => {
            steps.extend(blend_steps(key, state));
        }
        SampleState::KeyboardEffect
        | SampleState::KeyboardEffectHelp
        | SampleState::KeyboardIndicators => {
            let wave = LightEffect {
                kind: EffectKind::Wave,
                wave: Some(WaveColors::Two),
                ..LightEffect::default()
            };
            steps.push(Msg::ChangeControl(key, ControlChange::Effect(wave)));
            if state == SampleState::KeyboardEffectHelp {
                let topic = HelpTopic::Effect(EffectKind::KeyGlow);
                steps.push(Msg::ToggleHelp(topic));
            }
            if state == SampleState::KeyboardIndicators {
                let caps_lock = ControlChange::Indicator(Indicator::CapsLock, true);
                steps.push(Msg::ChangeControl(key, caps_lock));
                let states = IndicatorStates {
                    caps_lock: true,
                    shortcut_lock: false,
                };
                steps.push(Msg::IndicatorsChanged(key, states));
                steps.push(Msg::ShowLights(LightsView::Indicators));
            }
        }
        SampleState::KeyboardGlow => steps.push(effect_step(key, EffectKind::KeyGlow)),
        SampleState::KeyboardMusic => steps.push(effect_step(key, EffectKind::Music)),
        SampleState::KeyboardMacro
        | SampleState::KeyboardMacroReplay
        | SampleState::KeyboardMacroPress
        | SampleState::KeyboardMacroTimes => steps.extend(macro_steps(key, state)),
        SampleState::KeyboardEffectFilter => {
            steps.extend(ripple_steps(key, EffectsMsg::Show(Some(EffectGroup::Keys))));
        }
        SampleState::KeyboardEffectsAll => {
            steps.extend(ripple_steps(key, EffectsMsg::ShowAll(true)));
        }
        SampleState::KeyboardLightSearch => return search_steps("st"),
        SampleState::KeyboardLightNotFound => return search_steps("xyz"),
        SampleState::KeyboardLightKeysNote => {
            return vec![Msg::ShowLights(LightsView::Colors)];
        }
        SampleState::KeyboardLightKeysPicked => {
            return vec![Msg::Drawing(DrawingMsg::PickGroup(PartGroup::Wasd))];
        }
        SampleState::KeyboardLightKeysBlend => return stored_blend_steps(),
        SampleState::KeyboardSnapTapNewPair => return new_pair_steps(),
        SampleState::KeyboardSnapTapBoth => {
            return vec![
                Msg::SelectTab(SNAP_TAP_TAB),
                Msg::Pairs(PairsMsg::BothArrive),
            ];
        }
        SampleState::KeyboardSnapTap
        | SampleState::KeyboardSnapTapHeld
        | SampleState::KeyboardSnapTapExample
        | SampleState::KeyboardSnapTapNone
        | SampleState::KeyboardSnapTapOn
        | SampleState::KeyboardSnapTapOff
        | SampleState::KeyboardSnapTapNotRead => return vec![Msg::SelectTab(SNAP_TAP_TAB)],
        SampleState::KeyboardKeys | SampleState::KeyboardKeysHeld => {
            return keys_steps(KeyLayer::Plain, Some(KEY_CAPS));
        }
        SampleState::KeyboardKeysChoosing => {
            let mut steps = keys_steps(KeyLayer::Plain, Some(KEY_CAPS));
            steps.push(Msg::Keys(KeysMsg::Choose(true)));
            return steps;
        }
        SampleState::KeyboardKeysPair => return keys_steps(KeyLayer::Plain, Some(KEY_A)),
        SampleState::KeyboardKeysUnknown => return keys_steps(KeyLayer::Plain, Some(KEY_F9)),
        SampleState::KeyboardKeysFn => return keys_steps(KeyLayer::WithFn, None),
        SampleState::KeyboardKeysFnKey => return keys_steps(KeyLayer::WithFn, Some(KEY_G)),
        SampleState::KeyboardKeysFnLock => return keys_steps(KeyLayer::WithFn, Some(KEY_WIN)),
        SampleState::KeyboardKeysReset => return keys_steps(KeyLayer::WithFn, Some(KEY_DELETE)),
        SampleState::KeyboardStoredMacro(state) => return stored_macros::steps(state),
        SampleState::KeyboardWheel => steps.extend(pick(PartId(137))),
        SampleState::KeyboardLock => steps.extend(pick(PartId(114))),
        _ => {
            let devices = devices_in(state);
            return devices.iter().find_map(battery_past).into_iter().collect();
        }
    }
    steps
}

/// Returns how far the replay is that `state` shows, from 0.0 to 1.0: nothing moves in a
/// picture of it.
#[must_use]
pub fn replay_in(state: SampleState) -> Option<f32> {
    match state {
        SampleState::KeyboardMacroReplay => Some(0.25),
        SampleState::KeyboardSnapTapExample => Some(0.45),
        _ => None,
    }
}

/// Returns the keys that the user holds in `state`: one or both keys of a pair; or Shift, Caps Lock,
/// W, A, Space, the right arrow and 5 on the number pad.
#[must_use]
pub fn held_in(state: SampleState) -> Vec<ScanCode> {
    if state == SampleState::KeyboardSnapTapHeld {
        return vec![ScanCode::new(0x1E)];
    }
    if state == SampleState::KeyboardSnapTapBoth {
        return vec![ScanCode::new(0x1E), ScanCode::new(0x20)];
    }
    if state != SampleState::KeyboardKeysHeld {
        return Vec::new();
    }
    let mut keys = [0x2A, 0x3A, 0x11, 0x1E, 0x39, 0x4C]
        .map(ScanCode::new)
        .to_vec();
    keys.push(ScanCode::extended(0x4D));
    keys
}

/// Returns the steps to a new pair of two arrow keys.
fn new_pair_steps() -> Vec<Msg> {
    let first = [Msg::SelectTab(SNAP_TAP_TAB), Msg::Pairs(PairsMsg::New)];
    let arrows = [ARROW_LEFT, ARROW_RIGHT].into_iter().filter_map(|arrow| {
        let mut parts = key_parts(&mygearpanel_devices::ALU104_LAYOUT);
        let index = parts.position(|part| part.id == arrow)?;
        Some(Msg::Pairs(PairsMsg::Pick(MapPick::Part(index))))
    });
    first.into_iter().chain(arrows).collect()
}

/// Returns the steps to G1 of the keyboard `key`, which plays the macro of `state`.
fn macro_steps(key: DeviceKey, state: SampleState) -> Vec<Msg> {
    let g1 = PartId(131);
    let (recorded, last) = match state {
        SampleState::KeyboardMacroReplay => (LONGER_MACRO, Some(KeysMsg::Play)),
        SampleState::KeyboardMacroPress => (LONGER_MACRO, Some(KeysMsg::PickPress(Some(1)))),
        SampleState::KeyboardMacroTimes => (
            LONGER_MACRO,
            PlayCount::new(3).map(|count| KeysMsg::SetMode(PlayMode::Times(count))),
        ),
        _ => (SHORT_MACRO, None),
    };
    let work = Some(KeyAction::Macro(()));
    let changes = [ControlChange::Key(g1, work)].into_iter();
    let recorded = recorded.parse().ok();
    let pauses = recorded.as_ref().map(|recorded: &Macro| recorded.pauses);
    let changes = changes
        .chain(recorded.map(|recorded| ControlChange::MacroKeys(g1, recorded)))
        .chain(pauses.map(|pauses| ControlChange::MacroPauses(g1, pauses)));
    let changes = changes.map(|change| Msg::ChangeControl(key, change));
    let last = last.map(Msg::Keys);
    changes.chain(pick(g1)).chain(last).collect()
}

/// Returns the message about a setting that the headset did not take.
fn failed_change() -> Msg {
    Msg::ApplyFailed(DeviceFailure {
        device: headset().key,
        action: FailedAction::Apply,
        setting: Some(SettingKind::Headset(HeadsetSettingKind::MicMonitoring)),
        reason: FailureReason::TimedOut,
    })
}

/// Returns 30 days of the battery of `view`, up to its level now: in use every
/// afternoon and evening, and charged when it was nearly empty.
fn battery_past(view: &DeviceView) -> Option<Msg> {
    const HOUR: u64 = 3600;
    /// 2026-12-29, a Tuesday, 20:00.
    const NOW: u64 = 20_816 * 24 * HOUR + 20 * HOUR;

    let battery = view.battery?;
    let mut load = Load::default();
    for setting in &view.settings {
        match setting {
            Setting::PollingRate(rate) => load.rate = Some(*rate),
            Setting::StoredLight(light) => load.light = Some(light.brightness.get()),
            _ => {}
        }
    }
    let mut readings = Vec::new();
    let mut time = NOW;
    let mut percent = battery.percent;
    let mut is_charge = battery.charging;
    let power = |is_charge| {
        if is_charge {
            PowerState::Charging
        } else {
            PowerState::Battery
        }
    };
    let mut power_after = power(is_charge);
    // From now back, so the last level is that of the device.
    while time > NOW - 30 * 24 * HOUR {
        let hour = time / HOUR % 24;
        let drain = if hour.is_multiple_of(3) { 3 } else { 2 };
        is_charge |= percent + drain > 100;
        let (passed, used, before) = if is_charge {
            (HOUR / 2, HOUR / 2, percent - 20)
        } else if hour > 15 {
            (HOUR, HOUR, percent + drain)
        } else {
            ((hour + 1) * HOUR, 0, percent)
        };
        readings.push(Reading {
            time,
            percent,
            power: power_after,
            used: Some(used),
            load,
        });
        time -= passed;
        percent = before;
        power_after = power(is_charge);
        is_charge &= percent > 30;
    }
    readings.reverse();
    // One that is not connected was measured last some hours ago.
    let since = if view.connection.is_some() { 0 } else { 14 };
    Some(Msg::BatteryPast(BatteryPast {
        device: view.key,
        now: NOW + since * HOUR,
        readings,
    }))
}

/// Opens the settings after Windows refused to start the app with it.
fn blocked_start_steps() -> Vec<Msg> {
    vec![Msg::ShowPage(Page::Settings), Msg::StartBlocked(true)]
}

/// Returns the steps to live stats on the screen of the keyboard with one color.
fn oled_steps() -> Vec<Msg> {
    let device = keyboard_of_one_color().key;
    let snapshot = OledSnapshot {
        clock: Some((21, 30)),
        device_battery: Some(OledBattery {
            kind: DeviceKind::Mouse,
            same_kind_index: None,
            percent: 85,
        }),
        cpu_load_percent: Some(24),
        cpu_temp_c: Some(58),
        ram_percent: Some(48),
        gpu_load_percent: Some(71),
        gpu_temp_c: Some(62),
        now_playing: None,
    };
    let dots = render_oled_frame_shifted(&OledConfig::default(), &snapshot, 0);
    let picture = OledPicture {
        device,
        dots: Box::new(dots),
    };
    vec![
        Msg::SetOledEnabled(device, true),
        Msg::OledChanged(Some(picture)),
    ]
}

/// Returns the steps to a playing track on the OLED display of the keyboard
/// with one color.
fn now_playing_steps() -> Vec<Msg> {
    let device = keyboard_of_one_color().key;
    let mut config = OledConfig::default();
    config.enabled = true;
    config.toggle_metric(OledMetric::NowPlaying);
    let snapshot = OledSnapshot {
        now_playing: Some(OledNowPlaying {
            title: "Długość dźwięku samotności".to_owned(),
            artist: "Myslovitz".to_owned(),
            state: OledPlaybackState::Playing,
        }),
        ..OledSnapshot::default()
    };
    let dots = render_oled_frame_shifted(&config, &snapshot, 0);
    let picture = OledPicture {
        device,
        dots: Box::new(dots),
    };
    vec![
        Msg::SetOledEnabled(device, true),
        Msg::ToggleOledMetric(device, OledMetric::NowPlaying),
        Msg::OledChanged(Some(picture)),
    ]
}

/// Returns the steps to what the keys of the wireless keyboard do on `layer`, with
/// `picked` picked.
fn keys_steps(layer: KeyLayer, picked: Option<PartId>) -> Vec<Msg> {
    let layout = &mygearpanel_devices::ALU104_LAYOUT;
    let steps = [
        Msg::SelectTab(KEYS_TAB),
        Msg::Keys(KeysMsg::ShowLayer(layer)),
    ];
    let picked = picked.and_then(|part| pick_on(layout, part));
    steps.into_iter().chain(picked).collect()
}

/// Returns the steps through a test of the keys of the wireless keyboard, to its middle or its
/// end, as `state` has it. Two keys type twice. In the middle one is held, at the end two were
/// not pressed.
fn key_test_steps(state: SampleState) -> Vec<Msg> {
    const FROM_A_TO_F12: std::ops::RangeInclusive<u8> = 4..=69;
    const NEVER_PRESSED: [PartId; 2] = [PartId(64), PartId(93)];
    const DOUBLES: [(PartId, usize); 2] = [(PartId(8), 2), (PartId(44), 1)];
    /// One for all, so that the same state is made twice alike.
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);

    let is_over = state == SampleState::KeyboardKeyTestOver;
    let mut steps = vec![
        Msg::SelectTab(KEYS_TAB),
        Msg::WindowVisible(true),
        Msg::WindowFocused(true),
        Msg::KeyTest(KeyTestMsg::Start),
    ];
    let mut at = *START;
    let mut send = |key, change, after| {
        at += after;
        steps.push(Msg::KeyTest(KeyTestMsg::Key(RawKey { key, change, at })));
    };
    let held = Duration::from_millis(100);
    for part in key_parts(&mygearpanel_devices::ALU104_LAYOUT) {
        let is_pressed = if is_over {
            !NEVER_PRESSED.contains(&part.id)
        } else {
            FROM_A_TO_F12.contains(&part.id.0)
        };
        let Some(key) = scan_code_of(part).filter(|_| is_pressed) else {
            continue;
        };
        let doubles = DOUBLES.iter().find(|(double, _)| *double == part.id);
        send(key, RawKeyChange::Down, 2 * TOO_SOON);
        for _ in 0..doubles.map_or(0, |(_, count)| *count) {
            send(key, RawKeyChange::Up, held);
            send(key, RawKeyChange::Down, TOO_SOON);
        }
        if is_over || part.id != KEY_W {
            send(key, RawKeyChange::Up, held);
        }
    }
    if is_over {
        steps.push(Msg::KeyTest(KeyTestMsg::Stop));
    }
    steps
}

/// Returns the steps to the middle of a test of the keys of the K100, whose Caps Lock copies.
fn controlled_key_test_steps() -> Vec<Msg> {
    /// Caps Lock, G1 and G2.
    const TOLD_BY_DRIVER: [PartId; 3] = [KEY_CAPS, PartId(131), PartId(132)];
    static AT: LazyLock<Instant> = LazyLock::new(Instant::now);

    let key = keyboard_with_settings().key;
    let copy = KeyAction::Press {
        modifiers: Modifiers::CTRL,
        key: KeyUsage(0x06),
    };
    let heard = |input| Msg::KeyTest(KeyTestMsg::Heard(key, input, Some(*AT)));
    let mut steps = vec![
        Msg::ChangeControl(key, ControlChange::Source(Source::App)),
        Msg::ChangeControl(key, ControlChange::Key(KEY_CAPS, Some(copy))),
    ];
    steps.extend(key_test_steps(SampleState::KeyboardKeyTest));
    for part in TOLD_BY_DRIVER {
        steps.extend([InputEvent::Down(part), InputEvent::Up(part)].map(heard));
    }
    steps.push(heard(InputEvent::Wheel(1)));
    // The roller, one way.
    let louder = scan_code_of_work(KeyWork::Media(MediaKey::VolumeUp));
    let turn = louder.map(|key| RawKey {
        key,
        change: RawKeyChange::Down,
        at: *AT,
    });
    steps.extend(turn.map(|key| Msg::KeyTest(KeyTestMsg::Key(key))));
    steps
}

/// Returns the message that picks `part` on the drawing of the K100.
fn pick(part: PartId) -> Option<Msg> {
    pick_on(&mygearpanel_devices::K100_LAYOUT, part)
}

/// Returns the message that picks `part` on the drawing of `layout`.
fn pick_on(layout: &KeyboardLayout, part: PartId) -> Option<Msg> {
    key_parts(layout)
        .position(|key| key.id == part)
        .map(|index| Msg::Keys(KeysMsg::Pick(MapPick::Part(index))))
}

/// Returns the message that starts the effect `kind` on the keyboard `device`.
fn effect_step(device: DeviceKey, kind: EffectKind) -> Msg {
    let effect = LightEffect {
        kind,
        ..LightEffect::default()
    };
    Msg::ChangeControl(device, ControlChange::Effect(effect))
}

/// Returns the steps to `state`, a blend over all keys of `device`, which MyGearPanel
/// controls.
fn blend_steps(device: DeviceKey, state: SampleState) -> Vec<Msg> {
    let keys = ColorPlace::Parts(0, Arc::default());
    if state == SampleState::KeyboardOwnKeys {
        let ocean = blend_over_all(device, keys, GradientTheme::Ocean);
        return vec![ocean, red_wasd(device)];
    }
    let mut steps = vec![blend_over_all(device, keys.clone(), GradientTheme::Sunset)];
    if state == SampleState::KeyboardOwnBlend {
        let colors = [(0x1E, 0xC8, 0xFF), (0x7A, 0x00, 0xFF), (0xFF, 0x2E, 0x88)];
        let keys = Arc::new(keys.clone());
        steps.extend((0..).zip(colors).map(|(number, (r, g, b))| Msg::PickColor {
            target: ColorTarget {
                device,
                place: ColorPlace::Blend(Arc::clone(&keys), number),
            },
            color: Picked::Exact(RgbColor::new(r, g, b)),
            how: Picking::Released,
        }));
    }
    if state == SampleState::KeyboardTakeColor {
        let place = ColorPlace::Blend(Arc::new(keys), 0);
        steps.push(Msg::TakeColor(Some(ColorTarget { device, place })));
    }
    steps
}

/// Returns the steps that choose the ripple and then change which effects are in view.
fn ripple_steps(key: DeviceKey, msg: EffectsMsg) -> [Msg; 2] {
    [effect_step(key, EffectKind::Ripple), Msg::Effects(msg)]
}

/// Returns the steps that type `text` into the search of the effects.
fn search_steps(text: &str) -> Vec<Msg> {
    let typed = text.chars().map(Typing::Character);
    typed
        .map(|typing| Msg::Effects(EffectsMsg::Type(typing)))
        .collect()
}

/// Returns the steps to a blend over all keys of a keyboard that stores their colors.
fn stored_blend_steps() -> Vec<Msg> {
    let device = devices_in(SampleState::KeyboardLightKeys).remove(0).key;
    vec![blend_over_all(
        device,
        ColorPlace::StoredKeys(Arc::default()),
        GradientTheme::Sunset,
    )]
}

/// Returns the message that gives all keys of `device`, which `place` stands for, the
/// colors of `theme`.
fn blend_over_all(device: DeviceKey, place: ColorPlace, theme: GradientTheme) -> Msg {
    Msg::Fill(FillMsg {
        target: ColorTarget { device, place },
        change: BlendChange::Theme(theme),
        how: Picking::Released,
    })
}

/// Returns the message that gives every part of the keyboard `key` another color.
fn mixed_colors(key: DeviceKey) -> Msg {
    let parts = mygearpanel_devices::K100_LAYOUT.parts().zip(0_u8..);
    let level = |number: u8, step: u8| number.wrapping_mul(step);
    let colors = parts.map(|(part, number)| {
        let color = RgbColor::new(level(number, 37), level(number, 91), level(number, 53));
        (part.id, color)
    });
    Msg::ChangeControl(key, ControlChange::PaintEach(colors.collect()))
}

/// Returns the message that makes W, A, S and D of the keyboard `key` red.
fn red_wasd(key: DeviceKey) -> Msg {
    let wasd = PartGroup::Wasd.parts(&mygearpanel_devices::K100_LAYOUT);
    let red = ControlChange::Paint(wasd, RgbColor::new(0xE8, 0x3B, 0x3B));
    Msg::ChangeControl(key, red)
}

/// Returns the steps to red W, A, S and D in a second profile, and Caps Lock
/// as Ctrl + C.
fn colors_and_shortcut(key: DeviceKey) -> Vec<Msg> {
    let group = PartGroup::Wasd;
    let caps_lock = PartId(57);
    let copy = KeyAction::Press {
        modifiers: Modifiers::CTRL,
        key: KeyUsage(0x06),
    };
    let mut steps = vec![
        Msg::Profile(key, ProfileMsg::Add),
        Msg::Drawing(DrawingMsg::PickGroup(group)),
        red_wasd(key),
        Msg::ChangeControl(key, ControlChange::Key(caps_lock, Some(copy))),
    ];
    steps.extend(pick(caps_lock));
    steps
}

/// Returns the folder for the files of the app run with simulated devices
/// (`--sample-devices` without `--screenshot`), so it never touches the
/// saved settings of the user.
#[must_use]
pub fn folder() -> PathBuf {
    std::env::temp_dir().join("MyGearPanel-sample")
}

/// A wired keyboard without a battery and without settings.
fn keyboard() -> DeviceView {
    let mut view = other_device(
        0x1b7d,
        "K100 RGB",
        DeviceKind::Keyboard,
        Connection::Wired,
        false,
    );
    view.short_name = Some("K100");
    tell_firmware(&mut view, "0.32.262");
    view
}

/// A keyboard that keeps its polling rate and brightness itself.
fn keyboard_with_settings() -> DeviceView {
    let mut view = keyboard();
    view.keeps_settings = true;
    view.layout = Some(&mygearpanel_devices::K100_LAYOUT);
    view.control = Some(ControlCapabilities {
        typing: true,
        keys: true,
        fixed_keys: true,
        shortcut_lock: true,
    });
    view.is_controlled = true;
    view.capabilities.polling_rates = PollingRate::ALL.to_vec();
    view.capabilities.lighting = Some(LightingCapabilities {
        static_color: false,
        onboard: false,
        brightness: BrightnessControl::Independent,
        stored: None,
    });
    view.supported = vec![SettingKind::PollingRate, SettingKind::Brightness];
    view.settings = std::iter::once(Setting::PollingRate(PollingRate::Hz8000))
        .chain(Brightness::new(75).ok().map(Setting::Brightness))
        .collect();
    view
}

/// A keyboard whose keys all have one color, with a small screen.
fn keyboard_of_one_color() -> DeviceView {
    let mut view = keyboard();
    view.key = DeviceKey::new(0x1038, 0x1610);
    view.info.vendor_id = 0x1038;
    view.info.product_id = 0x1610;
    "Apex Pro".clone_into(&mut view.info.name);
    view.short_name = Some("Apex Pro");
    tell_firmware(&mut view, "4.16.8");
    view.layout = Some(&mygearpanel_devices::APEX_PRO_LAYOUT);
    view.capabilities.lighting = Some(LightingCapabilities {
        static_color: true,
        onboard: true,
        brightness: BrightnessControl::StaticColorOnly,
        stored: None,
    });
    view.capabilities.oled = Some(OledSpec {
        width: 128,
        height: 40,
    });
    view.supported = vec![SettingKind::Brightness, SettingKind::Lighting];
    let color = RgbColor::new(0x99, 0x33, 0xFF);
    view.settings = std::iter::once(Setting::Lighting(Lighting::Static(color)))
        .chain(Brightness::new(80).ok().map(Setting::Brightness))
        .collect();
    view
}

/// A wireless keyboard with a battery that keeps its sleep time and its debounce level
/// itself and computes the `light` itself.
fn keyboard_with_light(light: &str) -> DeviceView {
    let mut view = other_device(
        0x80cc,
        "ALU104 Onionite",
        DeviceKind::Keyboard,
        Connection::Wireless,
        true,
    );
    view.short_name = Some("Onionite");
    view.key = DeviceKey::new(0x0c45, 0x80cc);
    view.info.vendor_id = 0x0c45;
    view.keeps_settings = true;
    view.battery = Battery::new(36, false).ok();
    tell_firmware(&mut view, "1.25");
    view.layout = Some(&mygearpanel_devices::ALU104_LAYOUT);
    view.capabilities.lighting = Some(LightingCapabilities {
        static_color: false,
        onboard: false,
        brightness: BrightnessControl::None,
        stored: Some(mygearpanel_devices::ONIONITE_LIGHT),
    });
    view.capabilities.key_pairs = Some(40);
    view.capabilities.stored_keys = Some(mygearpanel_devices::ONIONITE_KEYS);
    view.capabilities.debounce_levels = Some(DebounceLevel::MAX);
    view.supported = vec![
        SettingKind::Sleep,
        SettingKind::Debounce,
        SettingKind::StoredLight,
    ];
    view.settings = vec![Setting::Sleep(SleepTime::DEFAULT)];
    let level = DebounceLevel::new(2).ok().map(Setting::Debounce);
    view.settings.extend(level);
    let light = light.parse().ok().map(Setting::StoredLight);
    view.settings.extend(light);
    view.key_colors = Some(sample_key_colors());
    view
}

/// The same keyboard with still light, A and D as a pair, and W and S as another one;
/// `pairs_on` tells whether they are switched on. The keys that can never be in a pair
/// are taken, and so is Pause, which does something else.
fn keyboard_with_pairs(pairs_on: Option<bool>) -> DeviceView {
    let mut view = wireless_keyboard();
    let layout = &mygearpanel_devices::ALU104_LAYOUT;
    let never = key_parts(layout)
        .filter(|part| part.kind != PartKind::Key || matches!(part.label, PartLabel::Named(_)));
    let pair = |first, second, rule| KeyPair {
        first,
        second,
        rule,
    };
    view.key_pairs = Some(KeyPairs {
        pairs: vec![
            pair(KEY_A, KEY_D, PairRule::Latest),
            pair(KEY_W, KEY_S, PairRule::First),
        ],
        halves: Vec::new(),
        taken: never.map(|part| part.id).chain([KEY_PAUSE]).collect(),
    });
    view.pairs_on = pairs_on;
    view
}

/// The same keyboard without a pair.
fn keyboard_without_pairs() -> DeviceView {
    let mut view = keyboard_with_pairs(None);
    if let Some(stored) = &mut view.key_pairs {
        stored.pairs.clear();
    }
    view
}

/// The same keyboard with what its keys do on both layers: two pairs, Caps Lock as
/// Ctrl + Shift + Esc, something unknown on F9 and Pause as mute. With Fn it has the
/// shortcuts of the factory.
fn keyboard_with_stored_keys() -> DeviceView {
    let mut view = keyboard_with_pairs(None);
    if let Some(pairs) = &mut view.key_pairs {
        pairs.taken.extend([KEY_CAPS, KEY_F9]);
    }
    let mut works = BTreeMap::new();
    for [first, second] in [[KEY_A, KEY_D], [KEY_W, KEY_S]] {
        works.insert(first, StoredWork::Paired(second));
        works.insert(second, StoredWork::Paired(first));
    }
    let task_manager = KeyWork::Press {
        modifiers: Modifiers::CTRL.toggled(Modifiers::SHIFT),
        key: KeyUsage(0x29),
    };
    works.insert(KEY_CAPS, StoredWork::Set(task_manager));
    works.insert(KEY_F9, StoredWork::Other([6, 0, 0, 1]));
    works.insert(KEY_PAUSE, StoredWork::Set(KeyWork::Media(MediaKey::Mute)));
    let media = [
        (0xF1, MediaKey::Calculator),
        (0xF2, MediaKey::Mute),
        (0xF3, MediaKey::VolumeDown),
        (0xF4, MediaKey::VolumeUp),
    ];
    let plain = StoredKeys {
        works,
        defaults: media
            .map(|(part, key)| (PartId(part), KeyWork::Media(key)))
            .into(),
        ..StoredKeys::default()
    };
    let with_fn = StoredKeys {
        works: [(KEY_DELETE, StoredWork::Reset)].into(),
        defaults: SHORTCUTS
            .map(|(part, function)| (part, KeyWork::Keyboard(function)))
            .into(),
        ..StoredKeys::default()
    };
    view.stored_keys = [(KeyLayer::Plain, plain), (KeyLayer::WithFn, with_fn)].into();
    view.macros = Some(MacrosView {
        state: MacrosState::None,
        ..MacrosView::default()
    });
    view
}

/// Returns a color for each key of the wireless keyboard, by groups.
fn sample_key_colors() -> KeyColors {
    let layout = &mygearpanel_devices::ALU104_LAYOUT;
    let all = layout.parts().map(|part| part.id);
    let mut colors: KeyColors = all
        .map(|part| (part, RgbColor::new(0x00, 0xCC, 0xFF)))
        .collect();
    for (group, color) in [
        (PartGroup::FunctionKeys, RgbColor::new(0x99, 0x33, 0xFF)),
        (PartGroup::Arrows, RgbColor::new(0xFF, 0xCC, 0x00)),
        (PartGroup::Wasd, RgbColor::new(0xE8, 0x3B, 0x3B)),
    ] {
        let parts = group.parts(layout).into_iter();
        colors.merge(parts.map(|part| (part, color)).collect());
    }
    colors
}

/// The same keyboard with still light in one color.
fn wireless_keyboard() -> DeviceView {
    keyboard_with_light("on static 100 3 - 00ccff")
}

/// A wireless headset with 62 % and without settings.
fn headset() -> DeviceView {
    let mut view = other_device(
        0x0a64,
        "Virtuoso",
        DeviceKind::Headset,
        Connection::Wireless,
        true,
    );
    view.battery = Battery::new(62, false).ok();
    view
}

/// A headset that keeps its settings itself, with one value for each.
fn headset_with_settings() -> DeviceView {
    const STEALTH_MAX_GAIN: i8 = 90;
    let mut view = headset();
    view.keeps_settings = true;
    view.answers_one_computer = true;
    view.key = DeviceKey::new(0x10f5, 0x2287);
    view.info.vendor_id = 0x10f5;
    view.info.product_id = 0x2287;
    "Stealth Pro II".clone_into(&mut view.info.name);
    view.short_name = Some("Stealth Pro II");
    view.battery = Battery::new(99, false).ok();
    let level = |percent| Level::new(percent).unwrap_or(Level::ZERO);
    let settings = [
        HeadsetSetting::AutoShutOff(AutoShutOff::After10Minutes),
        HeadsetSetting::WakeOnMotion(true),
        HeadsetSetting::MicMuted(false),
        HeadsetSetting::MicSensitivity(level(100)),
        HeadsetSetting::MicMonitoring(level(30)),
        HeadsetSetting::NoiseGate(true),
        HeadsetSetting::NoiseGateLevel(level(40)),
        HeadsetSetting::HearingBoost(true),
        HeadsetSetting::HearingBoostMode(HearingBoostMode::Footsteps),
        HeadsetSetting::HearingBoostLevel(level(50)),
        HeadsetSetting::NoiseCancellation(true),
        HeadsetSetting::NoiseCancellationBalance(level(70)),
        HeadsetSetting::GamePreset(GamePreset::Bass),
        HeadsetSetting::MicPreset(MicPreset::Custom),
        HeadsetSetting::Wheel(WheelFunction::GameChatMix),
        HeadsetSetting::Button(ButtonFunction::NoiseCancellation),
        HeadsetSetting::HubLight {
            light: HubLight::First,
            level: level(60),
        },
        HeadsetSetting::HubLight {
            light: HubLight::Second,
            level: level(60),
        },
        HeadsetSetting::VolumeLimiter(true),
        HeadsetSetting::MuteLedBrightness(MuteLedBrightness::Medium),
        HeadsetSetting::BluetoothOnPowerUp(false),
        HeadsetSetting::BluetoothCallAttenuation(BluetoothCallAttenuation::Lower12Db),
    ];
    let bands = |equalizer, gains: [i8; 10]| {
        Band::all().zip(gains).filter_map(move |(band, tenths)| {
            let gain = Gain::new(tenths)?;
            Some(HeadsetSetting::EqualizerBand {
                equalizer,
                band,
                gain,
                frequency_hz: None,
            })
        })
    };
    view.capabilities.equalizers = vec![
        mygearpanel_core::EqualizerSpec {
            equalizer: Equalizer::Game,
            frequencies: [32, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000],
            max_gain: STEALTH_MAX_GAIN,
            presets: mygearpanel_core::EqualizerPresets::Game(vec![
                GamePreset::Signature,
                GamePreset::Bass,
                GamePreset::BassAndTreble,
                GamePreset::Vocal,
            ]),
        },
        mygearpanel_core::EqualizerSpec {
            equalizer: Equalizer::Mic,
            frequencies: [100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300],
            max_gain: STEALTH_MAX_GAIN,
            presets: mygearpanel_core::EqualizerPresets::Mic(vec![
                MicPreset::Signature,
                MicPreset::Full,
                MicPreset::Clarity,
                MicPreset::Smooth,
            ]),
        },
    ];
    view.settings = settings
        .into_iter()
        .chain(bands(Equalizer::Game, [60, 50, 40, 20, 0, 0, 0, 0, 0, 0]))
        .chain(bands(
            Equalizer::Mic,
            [-40, -35, -11, 0, 10, 20, 40, 50, 40, 20],
        ))
        .map(Setting::Headset)
        .collect();
    view.supported = view.settings.iter().map(Setting::kind).collect();
    tell_firmware(&mut view, "4.107.703");
    let receiver = firmware(FirmwarePart::Receiver, "4.107.703");
    view.firmware.push(receiver);
    view
}

/// The same headset switched off, or with the spare battery of `state`.
fn headset_in(state: SampleState) -> DeviceView {
    let mut view = headset_with_settings();
    match state {
        SampleState::HeadsetSpareBattery => {
            view.spare_battery = Level::new(85).map(SpareBattery::Charge);
        }
        SampleState::HeadsetNoSpareBattery => {
            view.spare_battery = Some(SpareBattery::Empty);
        }
        _ => view.connection = None,
    }
    view
}

/// A wireless headset with volume limiter, microphone, auto shut-off, mute
/// light, Bluetooth and battery settings.
fn headset_simple(connection: Option<Connection>) -> DeviceView {
    let mut settings = vec![
        Setting::Headset(HeadsetSetting::VolumeLimiter(true)),
        Setting::Headset(HeadsetSetting::MicMuted(false)),
        Setting::Headset(HeadsetSetting::MicSensitivity(
            Level::new(57).unwrap_or(Level::ZERO),
        )),
        Setting::Headset(HeadsetSetting::MicMonitoring(
            Level::new(67).unwrap_or(Level::ZERO),
        )),
        Setting::Headset(HeadsetSetting::AutoShutOff(AutoShutOff::Other(15))),
        Setting::Headset(HeadsetSetting::MuteLedBrightness(MuteLedBrightness::Medium)),
        Setting::Headset(HeadsetSetting::BluetoothOnPowerUp(false)),
        Setting::Headset(HeadsetSetting::BluetoothCallAttenuation(
            BluetoothCallAttenuation::Lower12Db,
        )),
        Setting::Headset(HeadsetSetting::GamePreset(GamePreset::Bass)),
        Setting::Headset(HeadsetSetting::MicPreset(MicPreset::Balanced)),
    ];
    for (equalizer, gains) in [
        (
            Equalizer::Game,
            [35_i8, 55, 40, 10, -15, -15, -10, -10, -10, -10],
        ),
        (Equalizer::Mic, [-120_i8, 0, 0, -30, -20, 0, 20, 30, 10, 0]),
    ] {
        for (band, tenths) in Band::all().zip(gains) {
            if let Some(gain) = Gain::new(tenths) {
                settings.push(Setting::Headset(HeadsetSetting::EqualizerBand {
                    equalizer,
                    band,
                    gain,
                    frequency_hz: Some(NOVA7_FREQUENCIES[usize::from(band.index())]),
                }));
            }
        }
    }
    let supported = settings.iter().map(Setting::kind).collect();
    DeviceView {
        key: DeviceKey::new(0x1038, 0x22A1),
        info: DeviceInfo {
            vendor_id: 0x1038,
            product_id: 0x22A1,
            name: "Arctis Nova 7 Wireless".to_owned(),
            kind: DeviceKind::Headset,
        },
        short_name: Some("Nova 7"),
        connection,
        last_connection: Connection::Wireless,
        keeps_settings: true,
        answers_one_computer: false,
        spare_battery: None,
        takes_settings: true,
        custom_curves: Vec::new(),
        unfinished_curves: Vec::new(),
        changed_presets: Vec::new(),
        restarts: false,
        layout: None,
        parts: DeviceParts::default(),
        control: None,
        is_controlled: false,
        has_memory: false,
        capabilities: Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery: true,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: vec![
                (HeadsetSettingKind::MicSensitivity, 7),
                (HeadsetSettingKind::MicMonitoring, 3),
            ],
            equalizers: nova7_equalizers(),
        },
        supported,
        settings: if connection.is_some() {
            settings
        } else {
            Vec::new()
        },
        battery: connection.and_then(|_| Battery::new(48, false).ok()),
        key_colors: None,
        key_pairs: None,
        pairs_on: None,
        stored_keys: BTreeMap::new(),
        macros: None,
        restore: None,
        tells_firmware: false,
        firmware: Vec::new(),
    }
}

/// Returns the same headset with a changed preset in both equalizers.
fn headset_with_changed_presets() -> DeviceView {
    let mut headset = headset_simple(Some(Connection::Wireless));
    headset.custom_curves = Equalizer::ALL.to_vec();
    headset.changed_presets = Equalizer::ALL.to_vec();
    for setting in &mut headset.settings {
        match setting {
            Setting::Headset(HeadsetSetting::GamePreset(preset)) => *preset = GamePreset::Custom,
            Setting::Headset(HeadsetSetting::MicPreset(preset)) => *preset = MicPreset::Custom,
            _ => {}
        }
    }
    headset
}

/// The equalizers of the sample headset.
fn nova7_equalizers() -> Vec<mygearpanel_core::EqualizerSpec> {
    vec![
        mygearpanel_core::EqualizerSpec {
            equalizer: Equalizer::Game,
            frequencies: NOVA7_FREQUENCIES,
            max_gain: NOVA7_MAX_GAIN,
            presets: mygearpanel_core::EqualizerPresets::Game(vec![
                GamePreset::Flat,
                GamePreset::Bass,
                GamePreset::Smiley,
                GamePreset::Focus,
            ]),
        },
        mygearpanel_core::EqualizerSpec {
            equalizer: Equalizer::Mic,
            frequencies: NOVA7_FREQUENCIES,
            max_gain: NOVA7_MAX_GAIN,
            presets: mygearpanel_core::EqualizerPresets::Mic(vec![
                MicPreset::Flat,
                MicPreset::Full,
                MicPreset::Clarity,
                MicPreset::Balanced,
            ]),
        },
    ]
}

/// A connected device of another kind: it has no settings, and no battery
/// unless the caller sets one.
fn other_device(
    product_id: u16,
    name: &str,
    kind: DeviceKind,
    connection: Connection,
    battery: bool,
) -> DeviceView {
    DeviceView {
        key: DeviceKey::new(0x1b1c, product_id),
        info: DeviceInfo {
            vendor_id: 0x1b1c,
            product_id,
            name: name.to_owned(),
            kind,
        },
        short_name: None,
        connection: Some(connection),
        last_connection: connection,
        keeps_settings: false,
        answers_one_computer: false,
        spare_battery: None,
        takes_settings: true,
        custom_curves: Vec::new(),
        unfinished_curves: Vec::new(),
        changed_presets: Vec::new(),
        restarts: false,
        layout: None,
        parts: DeviceParts::default(),
        control: None,
        is_controlled: false,
        has_memory: false,
        capabilities: Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: Vec::new(),
        },
        supported: Vec::new(),
        settings: Vec::new(),
        battery: None,
        key_colors: None,
        key_pairs: None,
        pairs_on: None,
        stored_keys: BTreeMap::new(),
        macros: None,
        restore: None,
        tells_firmware: false,
        firmware: Vec::new(),
    }
}

/// The DPI values of the Superlight 2 (docs/protocols/logitech.md,
/// getDpiList): finer steps at low DPI.
pub(crate) fn sample_dpi() -> Option<DpiRange> {
    let segments = [
        (100, 200, 1),
        (200, 500, 2),
        (500, 1000, 5),
        (1000, 2000, 10),
        (2000, 5000, 20),
        (5000, 10_000, 50),
        (10_000, 20_000, 100),
        (20_000, 32_000, 125),
        (32_000, 44_000, 200),
    ]
    .map(|(from, to, step)| DpiSegment { from, to, step });
    DpiRange::new(segments.to_vec()).ok()
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{Battery, DeviceKind};

    use super::*;

    #[test]
    fn sample_devices_is_one_connected_mouse_with_settings() {
        let devices = sample_devices();

        assert_eq!(devices.len(), 1);
        assert!(devices[0].connection.is_some());
        assert_eq!(devices[0].settings.len(), devices[0].supported.len());
    }

    #[test]
    fn devices_in_low_battery_is_15_percent_not_charging() {
        assert_eq!(
            devices_in(SampleState::LowBattery)[0].battery,
            Battery::new(15, false).ok()
        );
    }

    #[test]
    fn devices_in_charging_is_60_percent_charging() {
        assert_eq!(
            devices_in(SampleState::Charging)[0].battery,
            Battery::new(60, true).ok()
        );
    }

    #[test]
    fn devices_in_not_connected_keeps_the_battery() {
        let devices = devices_in(SampleState::NotConnected);

        assert_eq!(devices[0].connection, None);
        assert_eq!(devices[0].battery, Battery::new(85, false).ok());
    }

    #[test]
    fn devices_in_connected_is_the_sample_devices() {
        assert_eq!(devices_in(SampleState::Connected), sample_devices());
    }

    #[test]
    fn devices_of_six_are_three_keyboards_two_mice_and_a_muted_headset() {
        let devices = devices_in(SampleState::Bar(BarSample::Six));

        let of = |kind| devices.iter().filter(move |it| it.info.kind == kind);
        assert_eq!(of(DeviceKind::Keyboard).count(), 3);
        assert_eq!(of(DeviceKind::Mouse).count(), 2);
        let away = of(DeviceKind::Mouse).filter(|it| it.connection.is_none());
        assert_eq!(away.count(), 1);
        let muted = Setting::Headset(HeadsetSetting::MicMuted(true));
        assert!(of(DeviceKind::Headset).all(|it| it.settings.contains(&muted)));
        let keys: Vec<_> = devices.iter().map(|it| it.key).collect();
        assert!((0..keys.len()).all(|at| !keys[..at].contains(&keys[at])));
        assert_eq!(devices.len(), 6);
    }

    #[test]
    fn devices_in_several_has_three_kinds_with_different_keys() {
        let devices = devices_in(SampleState::Several);

        let kinds: Vec<_> = devices.iter().map(|device| device.info.kind).collect();
        assert_eq!(
            kinds,
            [DeviceKind::Mouse, DeviceKind::Keyboard, DeviceKind::Headset]
        );
        assert_ne!(devices[0].key, devices[1].key);
        assert_ne!(devices[1].key, devices[2].key);
        assert_ne!(devices[0].key, devices[2].key);
        assert_eq!(devices[1].battery, None);
        assert_eq!(devices[2].battery, Battery::new(62, false).ok());
        assert!(devices[1].settings.is_empty() && devices[2].settings.is_empty());
        assert!(devices[1].supported.is_empty() && devices[2].supported.is_empty());
    }

    #[test]
    fn folder_is_not_the_app_data_folder() {
        assert!(folder().ends_with("MyGearPanel-sample"));
    }

    #[test]
    fn keyboards_that_compute_their_light_have_one() {
        for (state, keyboard) in SampleState::ALL
            .into_iter()
            .filter_map(|state| Some((state, devices_in(state).into_iter().next()?)))
        {
            if keyboard.supported.contains(&SettingKind::StoredLight) {
                let mut kinds = keyboard.settings.iter().map(Setting::kind);
                assert!(kinds.any(|kind| kind == SettingKind::StoredLight));
            } else {
                assert_ne!(keyboard.info.name, "ALU104 Onionite", "{}", state.name());
            }
        }
    }

    #[test]
    fn sample_state_names_round_trip() {
        for state in SampleState::ALL {
            assert_eq!(SampleState::from_name(state.name()), Some(state));
        }
        assert_eq!(SampleState::from_name("nope"), None);
    }
}
