//! State, messages and screens of the app (the Elm-style core).
//!
//! [`update`] changes the [`Model`] for a [`Msg`] and returns the
//! [`Effect`] the caller must start (e.g. an update check on a worker
//! thread). [`view`] describes the screen; it only composes widgets of
//! `mygearpanel_ui::widget`. Neither touches the OS, so both are unit tested.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::Hash;

use mygearpanel_core::{
    Battery, Brightness, Connection, DebounceLevel, DeviceInfo, DeviceKind, Dpi, DpiLevels,
    Equalizer, HeadsetSetting, KeyChange, KeyColors, KeyLayer, KeyPair, KeyboardLayout, Lighting,
    Modifiers, PartId, RgbColor, ScrollGuard, Setting, SettingKind, SleepTime, StoredColor,
    StoredEffect, StoredLight,
};
use mygearpanel_i18n::{Language, Strings};
use mygearpanel_ui::canvas::TextAlign;
use mygearpanel_ui::shell::{
    MenuItem, SessionState, ShellState, TaskbarWidget, TrayLine, WidgetId,
};
use mygearpanel_ui::tell::Tone;
use mygearpanel_ui::widget::{
    BarState, BarTone, BatteryBadge, Button, Choices, DeviceLine, DevicePicture, Group, Groups,
    Label, MapPick, NavItem, PageHead, Picking, PictureKind, PlugPicture, ProgressBar, Sidebar,
    Switch, is_low,
};
use mygearpanel_ui::{Align, Element, Glyph, Length, RawKey, Size, Space, TextRole};

use crate::asked_keys::AskedChanges;
use crate::battery_chart::BatteryRange;
use crate::battery_view::{BatteryView, Bounds, Look};
use crate::blend_picker::{self, BlendEdit, FillMsg, UsedBlend};
use crate::charged::{ChargeNotice, ChargedWatch};
use crate::color_from_key;
use crate::color_picker::{BLACK, ColorPick, ColorPlace, ColorTarget, CurrentColor, Picked};
use crate::control::{ControlChange, ControlConfig, Source};
use crate::data_file::FileProblem;
use crate::device_page;
use crate::device_tab::SleepState;
pub use crate::device_tabs::DeviceTab;
use crate::device_tabs::tabs_of;
use crate::devices::curve::equalizer_of_custom;
use crate::devices::{
    BatteryPast, DeviceFailure, DeviceView, FailedAction, FailureReason, MacroTask, PairChange,
    RestoreTask, SaveFailure, Shown, VendorApp,
};
use crate::effects::{EffectKind, LightsPicture};
use crate::effects_box::{EffectFilter, EffectsMsg};
use crate::gallery::{self, Gallery, GalleryMsg};
use crate::headset_page;
use crate::home_page;
use crate::indicators::IndicatorStates;
use crate::key_actions::{KeyAction, code_of, usage_of_code};
use crate::key_editor::{ActionKind, KeyEditor, KeysMsg};
use crate::key_recording::{self, KeyRecording, MacroKey, RecordedMacro};
use crate::key_test::{self, KeyTest, KeyTestMsg, LONGEST_TEST};
use crate::keyboard_page::{self, ControlledLights, LightsView};
use crate::light_preview::Presses;
use crate::links::Link;
use crate::low_battery::LowBatteryWatch;
use crate::macro_drafts::{self, MacroDrafts, MacroRequest, can_change_keys};
use crate::macros::{MAX_RECORDING, Macro, MacroReplay, PressChange};
use crate::mouse_page::{self, ScrollGuardState};
use crate::oled::{OledConfig, OledInterval, OledMetric, OledPicture};
use crate::own_keys::{
    BaseFill, LastFills, blend_of, fill_after, layout_of, own_keys_of, place_of,
};
use crate::pair_pick::{PairPick, PairReplay, PairsMsg, ShownPair, ShownPairs};
use crate::preferences::{Preferences, remember_color};
use crate::profiles::ProfileMsg;
use crate::programmed_keys::press_with;
use crate::selection::{DrawingMsg, Selection, StepsOf};
use crate::setting_rows::warning;
use crate::setting_undo::{self, SettingUndo, undoable};
use crate::settings_store::DeviceKey;
use crate::snap_tap_page;
use crate::stored_keys::{PendingKeyColors, ShownKeys};
use crate::stored_light_page::{self, ShownLight};
use crate::stored_works::{ShownWorks, stored_keys_of, usage_of};
use crate::updates::{self, UpdateResult, UpdateStatus};

/// The name of the app, the same in every language.
pub const APP_NAME: &str = "MyGearPanel";

/// The version shown in the app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The size the window starts with, in DIPs.
pub const WINDOW_SIZE: Size = Size::new(1100.0, 760.0);

/// The smallest size the window can have, in DIPs.
pub const WINDOW_MIN_SIZE: Size = Size::new(880.0, 520.0);

/// Which page the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Page {
    /// The selected device and its settings.
    #[default]
    Main,
    /// All devices at once ("Desk" in the bar).
    Home,
    /// Language, updates and app information (Settings in the bar).
    Settings,
    /// Every reusable widget with sample values (`--gallery`).
    Gallery,
}

/// How a connected device is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSummary {
    /// Name, e.g. "PRO X SUPERLIGHT 2".
    pub name: String,
    /// Mouse, keyboard or headset.
    pub kind: DeviceKind,
    /// USB IDs as `vvvv:pppp`.
    pub ids: String,
}

impl DeviceSummary {
    /// Creates the summary of a device.
    #[must_use]
    pub fn from_info(info: &DeviceInfo) -> Self {
        Self {
            name: info.name.clone(),
            kind: info.kind,
            ids: format!("{:04x}:{:04x}", info.vendor_id, info.product_id),
        }
    }
}

/// The state of checking for and installing an update.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    /// Not started yet.
    #[default]
    Idle,
    /// Waiting for GitHub.
    Checking,
    /// The check finished with this result.
    Done(UpdateResult),
    /// Downloading a newer version.
    Downloading {
        /// The version being downloaded, e.g. "0.2.0".
        version: String,
        /// How much is downloaded, 0 to 100.
        percent: u8,
    },
    /// The newer version was not downloaded, or its installation did not
    /// start.
    Failed {
        /// The version that was wanted.
        version: String,
        /// Technical text from Velopack or the OS (in English).
        reason: String,
    },
    /// The app was restarted by the updater and runs the new version.
    Installed {
        /// The version now running.
        version: String,
    },
    /// The app was restarted by the updater, but still runs another version.
    NotInstalled {
        /// The version that was wanted.
        version: String,
    },
}

impl UpdateState {
    /// Returns the state after the updater, asked to install `wanted`,
    /// started the version `running`.
    #[must_use]
    pub fn after_restart(wanted: String, running: &str) -> Self {
        if wanted == running {
            Self::Installed { version: wanted }
        } else {
            Self::NotInstalled { version: wanted }
        }
    }
}

/// What the menu of the profiles of a keyboard shows while it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileMenu {
    /// What can be done with the profiles.
    List,
    /// The question before the profile in force is deleted.
    AskDelete,
}

/// Everything the app shows.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own"
)]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    /// The page shown.
    pub page: Page,
    /// The page that the settings were opened from and go back to.
    pub page_before_settings: Page,
    /// Whether the window is on the screen: not hidden and not minimized.
    pub window_visible: bool,
    /// Whether the window has the keyboard focus.
    pub window_focused: bool,
    /// Whether Windows shows no animations, as it was when the window last came into
    /// view or got the focus. Then the page offers nothing that only moves.
    pub without_animations: bool,
    /// The width in pixels of the monitor of the window, as it was when the window last came
    /// into view or got the focus.
    // shortcut: a window moved to another monitor is right only from its next focus; listen
    // for the change of monitor if the old percent is ever noticed.
    pub screen_width: Option<u32>,
    /// Whether the desktop is locked or the computer asleep.
    pub session: SessionState,
    /// The language of every text.
    pub language: Language,
    /// Connected devices, in the order found.
    pub devices: Vec<DeviceSummary>,
    /// The devices as the device worker last reported them.
    pub device_views: Vec<DeviceView>,
    /// The last problem of the app itself, until the next one.
    pub app_problem: Option<AppProblem>,
    /// What devices did not do, at most the last failure of each, in the order the devices
    /// failed first.
    pub failures: Vec<ShownFailure>,
    /// The full name, with its number in the bar, that each device had when it last left
    /// the list: a failure can be told after its device has left. At most one for each
    /// device seen in this run.
    pub names_of_left_devices: Vec<(DeviceKey, String)>,
    /// The mice whose buttons had assignments in their memory that were not taken over, until
    /// the user hides the note about it.
    pub buttons_left_out: BTreeSet<DeviceKey>,
    /// The keyboard whose note that it is controlled now was answered by a change of its
    /// settings. The note stays until the tab or the page changes, so nothing moves meanwhile.
    pub answered_note: Option<DeviceKey>,
    /// The device whose source of settings the user just chose, until the tab or the page
    /// changes, so that it is told by itself only then.
    pub told_source: Option<DeviceKey>,
    /// A saved file that was damaged or unreadable at start, until the user
    /// hides the message.
    pub file_problem: Option<FileProblem>,
    /// Whether the device worker is still looking for the devices at start;
    /// the page shows that instead of "no devices".
    pub searching: bool,
    /// Whether this is the portable copy, which never starts with Windows.
    pub portable: bool,
    /// Whether the user switched the start with Windows off in Windows itself, as it was
    /// when the settings page came into view.
    pub start_blocked: bool,
    /// Running vendor apps that may overwrite settings or OLED output.
    pub running_vendor_apps: Vec<VendorApp>,
    /// Devices whose X and Y sensitivity the user chose to set separately.
    pub separate_xy: Vec<DeviceKey>,
    /// What MyGearPanel drew last on the OLED display the page draws.
    pub oled_picture: Option<OledPicture>,
    /// The past of the battery whose tab is or was open last.
    pub battery_past: Option<BatteryPast>,
    /// The time the chart of a battery shows.
    pub battery_view: BatteryView,
    /// Sensitivities asked of a device, with the one in use, that the device worker has not
    /// reported back yet. It is shown, and steps start from it, so the page
    /// follows the user at once (a released slider does not jump back, quick
    /// arrow presses do not repeat a value). It goes when the worker reports
    /// it, when the request fails (the device keeps its value, and the page
    /// shows that value again), or when the device goes away.
    pub pending_dpi: Vec<(DeviceKey, DpiLevels)>,
    /// The sensitivity under the thumb of a slider that is being dragged, which the device is
    /// not asked for yet. The drawing of the mouse shows it.
    pub dragged_dpi: Option<(DeviceKey, DpiAxis, Dpi)>,
    /// Lighting mode asked of a device that the worker has not reported yet.
    pub pending_lighting: Vec<(DeviceKey, Lighting)>,
    /// Brightness asked of a device that the worker has not reported yet.
    pub pending_brightness: Vec<(DeviceKey, Brightness)>,
    /// Sleep time asked of a device that the worker has not reported yet.
    pub pending_sleep: Vec<(DeviceKey, SleepTime)>,
    /// Filters for a single scroll step the user asked for that a mouse has not
    /// reported yet.
    pub pending_scroll_guard: Vec<(DeviceKey, ScrollGuard)>,
    /// Debounce level asked of a keyboard that the worker has not reported yet.
    pub pending_debounce: Vec<(DeviceKey, DebounceLevel)>,
    /// What was asked of keyboards to do with the keys they store, in pairs and alone, and
    /// is not answered yet.
    pub asked_keys: AskedChanges,
    /// Light asked of a keyboard that stores it, and not reported yet.
    pub pending_stored_light: Vec<(DeviceKey, StoredLight)>,
    /// Colors of single keys asked of a keyboard that stores them, and not taken
    /// yet, with the light that shows them.
    pub pending_key_colors: Vec<(DeviceKey, PendingKeyColors)>,
    /// Settings asked of a headset that it has not taken yet.
    pub pending_headset: Vec<(DeviceKey, HeadsetSetting)>,
    /// The value before the last change of a simple setting, for one step back. It goes with
    /// another tab, device, page or profile, and is never saved.
    pub setting_undo: Option<SettingUndo>,
    /// Last static RGB color chosen or reported for a device, recalled when
    /// switching back from onboard to static lighting, or from the rainbow to one
    /// color.
    pub last_static_color: Vec<(DeviceKey, RgbColor)>,
    /// Last time in minutes that a device reported, recalled when it may sleep
    /// again.
    pub last_sleep: Vec<(DeviceKey, SleepTime)>,
    /// Last filter with a time that a mouse reported, recalled when it is switched on
    /// again.
    pub scroll_guard_times: Vec<(DeviceKey, ScrollGuard)>,
    /// Index of the selected device in `devices`.
    pub selected_device: usize,
    /// Index of the selected tab for the selected device.
    pub selected_tab: usize,
    /// The explanation that is open on the page of the selected device.
    pub open_help: Option<HelpTopic>,
    /// The parts picked on the drawing of the selected keyboard.
    pub selection: Selection,
    /// Which controls of the lights of the selected keyboard the user asked
    /// for.
    pub lights_view: Option<LightsView>,
    /// Which color of an effect with two the user changes: the first (0) or the
    /// second one. An effect with fewer shows its last one.
    pub color_slot: usize,
    /// Where the user is on the picker for a color. It stays after the color was
    /// sent, because only it knows the hue of black.
    pub color_pick: Option<ColorPick>,
    /// What the color of the next key that the user clicks on the drawing is for.
    pub takes_color: Option<ColorTarget>,
    /// Where the user is on the blend of colors over the keys.
    pub blend: BlendEdit,
    /// How the user filled whole keyboards last; it goes when the app is closed.
    pub last_fills: LastFills,
    /// The keyboard and the effect in view whose samples ended, because the user
    /// pressed a key or something was played. It goes when something else is in view.
    pub pressed_effect: Option<(DeviceKey, EffectKind)>,
    /// The lights that the keyboard shows after the last key or sound. They may
    /// tell what the user typed, so they go as soon as the effect is not in view
    /// or the window loses the keyboard focus.
    pub lights_picture: Option<LightsPicture>,
    /// What the indicators of the keyboard shown last show.
    pub indicators: Option<(DeviceKey, IndicatorStates)>,
    /// The key being changed on the drawing of the selected keyboard.
    pub key_editor: KeyEditor,
    /// The pair of keys of the selected keyboard that is shown, or what is picked on the
    /// drawing for a new one.
    pub pair_pick: PairPick,
    /// Which lighting effects are in view.
    pub effect_filter: EffectFilter,
    /// The key whose macro is being recorded. Only the device worker knows
    /// when that ends, so this stays until it says so.
    pub recording: Option<(DeviceKey, PartId)>,
    /// The same key once its macro is not wanted any more: it was for a profile
    /// that is not in force now.
    pub dropped_recording: Option<(DeviceKey, PartId)>,
    /// The macro that is recorded from the keys that this window gets, for a key that a
    /// keyboard stores. Meanwhile they do nothing else.
    pub key_recording: Option<KeyRecording>,
    /// What the last one of these recorded, until the next one starts, or the user corrects
    /// or saves it.
    pub recorded_macro: Option<RecordedMacro>,
    /// The test of the keys that runs, or its result, until its tab is left.
    pub key_test: Option<KeyTest>,
    /// The macros for keyboards that store them, until they are saved there.
    pub macro_drafts: MacroDrafts,
    /// What was asked of the macros in keyboards and is not over yet: at most one thing for
    /// each keyboard.
    pub asked_macros: Vec<(DeviceKey, MacroRequest)>,
    /// Whether the page asks before all macros are removed from the keyboard.
    pub asks_remove_macros: bool,
    /// The last replay of a macro that the user asked for. The page shows it only
    /// while the same macro is in view.
    pub macro_replay: Option<MacroReplay>,
    /// The last example of a pair of keys that the user asked for. The page shows it only
    /// while the same pair with the same rule is in view.
    pub pair_example: Option<PairReplay>,
    /// The last pair of which both keys arrived although one should not. Only a hint, never
    /// saved: it is dropped when the keyboard tells whether the pairs are switched on, when
    /// the pair is changed or left.
    pub both_arrive: Option<(DeviceKey, KeyPair)>,
    /// How often a keyboard has told whether its pairs are switched on. Keys that were down
    /// before the last time say nothing about it.
    pub pairs_switched: u64,
    /// The keyboard whose menu of the profiles is open, and what it shows.
    pub profile_menu: Option<(DeviceKey, ProfileMenu)>,
    /// Checking for and installing an update.
    pub update: UpdateState,
    /// Sample state of the gallery page.
    pub gallery: Gallery,
    /// The options of the app (taskbar widgets, closing to the tray).
    pub preferences: Preferences,
    /// Which devices were already reported as low on battery.
    pub low_battery: LowBatteryWatch,
    /// Which devices charge and were already reported as charged.
    pub charged: ChargedWatch,
}

impl Model {
    /// Creates the model for `page` in `language` with `devices` and
    /// `preferences`.
    #[must_use]
    pub fn new(
        page: Page,
        language: Language,
        devices: Vec<DeviceSummary>,
        preferences: Preferences,
    ) -> Self {
        Self {
            page,
            language,
            devices,
            preferences,
            ..Self::default()
        }
    }

    /// Returns every text in the current language.
    #[must_use]
    pub fn strings(&self) -> &'static Strings {
        self.language.strings()
    }
}

/// A failure of a device that the app tells of, until it is dismissed or over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownFailure {
    /// What failed, and of which device.
    pub failure: DeviceFailure,
    /// The name of the device, with its number in the bar. It stays when the device leaves
    /// the list.
    pub name: Option<String>,
    /// How many failures came before this one in its place, so the same one again is news.
    pub times: u32,
}

/// A problem of the app itself, not of a device, for the page to word. It shows on every
/// page but Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppProblem {
    /// The settings file was not saved.
    NotSaved(SaveFailure),
    /// The device worker could not start.
    WorkerNotStarted(std::io::ErrorKind),
}

/// Which axes a DPI value is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DpiAxis {
    /// Both axes: plain DPI.
    Both,
    /// Only the horizontal axis.
    X,
    /// Only the vertical axis.
    Y,
}

/// What the user does with the sensitivities of a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LevelChange {
    /// Use the one with this number, counted from 0.
    Choose(usize),
    /// Add one above the one in use, and use it.
    Add,
    /// Remove the one in use.
    Remove,
}

/// Something that happened in the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    /// The user asked for an update check.
    CheckForUpdates,
    /// The update check finished with this result.
    UpdateChecked(UpdateResult),
    /// The user asked to install the version found and restart.
    InstallUpdate,
    /// The download of a newer version got further.
    UpdateProgress {
        /// The version being downloaded.
        version: String,
        /// How much is downloaded, 0 to 100.
        percent: u8,
    },
    /// The newer version was not downloaded, or its installation did not
    /// start, for this reason.
    UpdateInstallFailed(String),
    /// The updater waits for the app to exit, to install the newer version.
    UpdateReady,
    /// The user opened a page (e.g. Settings in the bar).
    ShowPage(Page),
    /// The user picked the device at this index.
    SelectDevice(usize),
    /// The user picked the tab at this index for the selected device.
    SelectTab(usize),
    /// The user clicked the help button of a group.
    ToggleHelp(HelpTopic),
    /// The user picked a language.
    SetLanguage(Language),
    /// Something happened on the gallery page.
    Gallery(GalleryMsg),
    /// The user changed a setting of a device.
    ApplySetting(DeviceKey, Setting),
    /// The user takes back the last change of a simple setting of a device.
    UndoSetting(DeviceKey),
    /// The user chose this light of a keyboard that stores it. If the page shows
    /// it already, nothing is sent: every change makes the keyboard blink.
    ChooseLight(DeviceKey, StoredLight),
    /// The user wants a keyboard to show the colors of single keys that it stores.
    TurnKeyColorsOn(DeviceKey),
    /// The user is choosing a color. The device gets it once the user is done with
    /// it, unless it has it already.
    PickColor {
        /// What the color is for.
        target: ColorTarget,
        /// The color.
        color: Picked,
        /// Whether the user drags, is done or gave up.
        how: Picking,
    },
    /// The next click on the drawing takes the color of a key for this; `None` ends that.
    TakeColor(Option<ColorTarget>),
    /// The user changes the blend that fills the keys.
    Fill(FillMsg),
    /// The user chose which color of an effect with two to change.
    ChooseColorSlot(usize),
    /// The user picked a DPI with a slider for some axes of the sensitivity in use.
    SetDpi(DeviceKey, DpiAxis, u32),
    /// The user chose, added or removed a sensitivity of a mouse.
    DpiLevel(DeviceKey, LevelChange),
    /// The user drags a slider for the DPI, which is here now; `None` ends a drag that
    /// changed nothing.
    DragDpi(Option<(DeviceKey, DpiAxis, Dpi)>),
    /// The user switched separate X and Y sensitivity on (`true`) or off.
    SetSeparateXy(DeviceKey, bool),
    /// The user hid the shown problem of the app.
    DismissProblem,
    /// Hides the message about the failure of this device.
    DismissFailure(DeviceKey),
    /// The app controls this mouse now, and its buttons had assignments in its memory that were
    /// not taken over (`true`), or the user hid the note about that (`false`).
    ButtonsLeftOut(DeviceKey, bool),
    /// A saved file was damaged or could not be read at start.
    FileProblem(FileProblem),
    /// The user hid the message about a saved file.
    DismissFileProblem,
    /// The device worker started looking for the devices.
    SearchingDevices,
    /// The device worker reports the devices it knows.
    DevicesChanged(Vec<DeviceView>),
    /// All pairs of keys of this keyboard were switched on or off with its shortcut, or it told
    /// the same again. [`DeviceView::pairs_on`] has which of them.
    PairsSwitched(DeviceKey),
    /// A device that keeps its settings itself took this one; the value it
    /// has now was reported before.
    SettingTaken(DeviceKey, Setting),
    /// A keyboard has these colors of single keys now, as the user asked
    /// ([`Command::ChangeKeyColors`](crate::devices::Command::ChangeKeyColors)).
    /// Whether it shows them is told with its light.
    KeyColorsTaken(DeviceKey, KeyColors),
    /// A keyboard did not take these colors of single keys. What was asked for after
    /// them still waits. [`Self::ApplyFailed`] with the reason follows.
    KeyColorsRefused(DeviceKey, KeyColors),
    /// A keyboard has done this with its pairs of keys, as the user asked
    /// ([`Command::ChangeKeyPair`](crate::devices::Command::ChangeKeyPair)). The pairs
    /// it has now were reported before.
    KeyPairTaken(DeviceKey, PairChange),
    /// A keyboard did not do this with its pairs of keys. [`Self::ApplyFailed`] with the
    /// reason follows.
    KeyPairRefused(DeviceKey, PairChange),
    /// A key of a keyboard does this now, as the user asked
    /// ([`Command::ChangeStoredKey`](crate::devices::Command::ChangeStoredKey)). What the
    /// keys of its layer do now was reported before, also if the page does not show them.
    /// The [`KeyChange::seen`] can be that of an older change whose place this one took.
    StoredKeyTaken(DeviceKey, KeyChange),
    /// A key of a keyboard was not changed like this. [`Self::ApplyFailed`] with the reason
    /// follows.
    StoredKeyRefused(DeviceKey, KeyChange),
    /// What the user asked of the macros in this keyboard
    /// ([`Command::ChangeMacros`](crate::devices::Command::ChangeMacros)) is over, whether it
    /// worked or not. [`DeviceView::macros`] was reported before.
    MacroTaskOver(DeviceKey),
    /// Do something with the backup of this device: a button of its group.
    Restore(DeviceKey, RestoreTask),
    /// Save the changed preset of this equalizer as the curve of the user's own.
    SaveCurve(DeviceKey, Equalizer),
    /// A device did not take or give a setting.
    ApplyFailed(DeviceFailure),
    /// What was reported with [`Self::ApplyFailed`] has worked since then.
    FailureOver(DeviceFailure),
    /// The settings or the preferences were not saved; the values stay in
    /// memory.
    SaveFailed(SaveFailure),
    /// The device worker thread could not start.
    DeviceWorkerFailed(std::io::ErrorKind),
    /// Running vendor apps changed.
    VendorAppsRunning(Vec<VendorApp>),
    /// The user clicked the taskbar widget of this device: show its page.
    OpenDevice(DeviceKey),
    /// The user asked for the window (tray icon or its menu).
    ShowWindow,
    /// The user chose Exit in the tray menu.
    Exit,
    /// The user switched the taskbar widget of a device on (`true`) or off.
    SetShowOnTaskbar(DeviceKey, bool),
    /// The user chose the level in percent from which down the battery of a
    /// device is low.
    SetLowBattery(DeviceKey, u8),
    /// The user chose when to be told that a device is charged.
    SetChargeNotice(DeviceKey, ChargeNotice),
    /// The user chose how far back the chart of a battery goes.
    ShowBatteryRange(BatteryRange),
    /// The user moves or zooms the chart of the battery.
    LookAtBattery(Look),
    /// The user chose whether closing the window keeps the app running.
    SetCloseToTray(bool),
    /// The user switched "Start with Windows" on or off.
    SetStartWithWindows(bool),
    /// Whether Windows blocks the start with Windows ([`Effect::ReadStartBlock`]).
    StartBlocked(bool),
    /// The user asked for the folder of the diagnostic log.
    OpenLogFolder,
    /// The user asked for this page outside the app.
    OpenLink(Link),
    /// The user turned OLED live stats on (`true`) or off for a device.
    SetOledEnabled(DeviceKey, bool),
    /// The user picked an OLED refresh interval for a device.
    SetOledInterval(DeviceKey, OledInterval),
    /// The user toggled one OLED metric on or off for a device.
    ToggleOledMetric(DeviceKey, OledMetric),
    /// MyGearPanel drew this last on the OLED display the page draws; `None`
    /// if it draws nothing on it.
    OledChanged(Option<OledPicture>),
    /// The past of the battery that the page shows.
    BatteryPast(BatteryPast),
    /// A keyboard shows this after a key was pressed, or with the music after
    /// something was played, while its effect is in view; `None` if that does
    /// not follow them any more.
    LightsChanged(Option<LightsPicture>),
    /// The indicators of the keyboard whose page is shown show this now.
    IndicatorsChanged(DeviceKey, IndicatorStates),
    /// The user changed whether or how MyGearPanel controls a keyboard.
    ChangeControl(DeviceKey, ControlChange),
    /// The user did something with the profiles of a keyboard, on the page or
    /// with a key of it.
    Profile(DeviceKey, ProfileMsg),
    /// The user did something on the drawing of the selected keyboard.
    Drawing(DrawingMsg),
    /// The user asked for these controls of the lights of a keyboard.
    ShowLights(LightsView),
    /// Picked a key to change on the drawing of the selected keyboard.
    Keys(KeysMsg),
    /// The user picked something among the pairs of keys of the selected keyboard.
    Pairs(PairsMsg),
    /// The user filters the lighting effects.
    Effects(EffectsMsg),
    /// Asks a keyboard to change what one key does; `seen` is what the page showed.
    ChangeStoredKey(DeviceKey, KeyChange),
    /// The user asked a keyboard to do this with its pairs of keys.
    ChangeKeyPair(DeviceKey, PairChange),
    /// The recording of the macro of this key ended, for whatever reason. The
    /// macro is empty if no key was pressed.
    MacroRecorded(DeviceKey, PartId, Macro),
    /// A key went down or came up while a macro is recorded from the keys that this window
    /// gets.
    KeyTaken(RawKey),
    /// That recording took as long as one can take.
    RecordingTimeOver,
    /// The user tests the keys of the keyboard in view.
    KeyTest(KeyTestMsg),
    /// The desktop was locked or unlocked, or the computer went to sleep or woke.
    SessionChanged(SessionState),
    /// The window came on the screen (`true`), or was hidden or minimized.
    WindowVisible(bool),
    /// Whether Windows shows animations; sent before the window comes into view or gets
    /// the focus.
    AnimationsShown(bool),
    /// The width in pixels of the monitor of the window, `None` if Windows does not tell;
    /// sent before the window comes into view or gets the focus.
    ScreenWidth(Option<u32>),
    /// The window got the keyboard focus (`true`) or lost it.
    WindowFocused(bool),
}

/// Work that [`update`] asks the caller to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Nothing to do.
    None,
    /// Check for updates on a worker thread and send
    /// [`Msg::UpdateChecked`] when done.
    CheckForUpdates,
    /// Download the newer version on a worker thread and start the updater;
    /// send [`Msg::UpdateProgress`] meanwhile and [`Msg::UpdateReady`],
    /// [`Msg::UpdateInstallFailed`] or [`Msg::UpdateChecked`] when done.
    InstallUpdate,
    /// Send [`Command::Apply`](crate::devices::Command::Apply) to the
    /// device worker.
    ApplySetting(DeviceKey, Setting),
    /// Save preferences and send [`Command::Apply`](crate::devices::Command::Apply)
    /// to the device worker: its color is new among the colors used last.
    SaveAndApply(DeviceKey, Setting),
    /// Do what [`UpdateControl`](Self::UpdateControl) does, then send
    /// [`Command::Apply`](crate::devices::Command::Apply): the light was chosen without the
    /// control and counts for it too.
    ApplyLight(DeviceKey, Setting, ControlConfig),
    /// Send
    /// [`Command::ChangeKeyColors`](crate::devices::Command::ChangeKeyColors) to the
    /// device worker.
    ChangeKeyColors {
        /// The keyboard that stores them.
        device: DeviceKey,
        /// The colors to change; none only switches the light.
        colors: KeyColors,
        /// Whether the keyboard shows them then.
        turns_on: bool,
        /// Whether to save preferences first: the color is new among the colors
        /// used last.
        saves: bool,
    },
    /// Send [`Command::ChangeKeyPair`](crate::devices::Command::ChangeKeyPair) to the
    /// device worker.
    ChangeKeyPair(DeviceKey, PairChange),
    /// Send [`Command::ChangeStoredKey`](crate::devices::Command::ChangeStoredKey) to the
    /// device worker.
    ChangeStoredKey(DeviceKey, KeyChange),
    /// Send [`Command::ChangeMacros`](crate::devices::Command::ChangeMacros) to the device
    /// worker.
    ChangeMacros(DeviceKey, MacroTask),
    /// Send [`Command::Restore`](crate::devices::Command::Restore) to the device worker.
    Restore(DeviceKey, RestoreTask),
    /// Send [`Command::SaveCurve`](crate::devices::Command::SaveCurve) to the device worker.
    SaveCurve(DeviceKey, Equalizer),
    /// Send
    /// [`Command::SetStoredKeysInView`](crate::devices::Command::SetStoredKeysInView) with
    /// [`stored_keys_in_view`] to the device worker once more: what could not be read is then
    /// read again.
    ReadStoredKeysAgain,
    /// Save preferences and send [`Command::SetOled`](crate::devices::Command::SetOled)
    /// to the device worker.
    UpdateOled(DeviceKey, OledConfig),
    /// Save preferences and send
    /// [`Command::SetControl`](crate::devices::Command::SetControl) to the
    /// device worker.
    UpdateControl(DeviceKey, ControlConfig),
    /// Save preferences and send
    /// [`Command::SwitchProfile`](crate::devices::Command::SwitchProfile) to
    /// the device worker.
    SwitchProfile(DeviceKey, ControlConfig),
    /// Send
    /// [`Command::StartRecording`](crate::devices::Command::StartRecording) to
    /// the device worker.
    StartRecording(DeviceKey, PartId),
    /// Send
    /// [`Command::StopRecording`](crate::devices::Command::StopRecording) to the
    /// device worker.
    StopRecording,
    /// Tell the device worker whether the desktop is locked or the computer asleep.
    SetSession(SessionState),
    /// Show the window (also when it is hidden) and bring it to the front.
    ShowWindow,
    /// Hide the window if the user works in it, otherwise show it like
    /// [`Effect::ShowWindow`].
    ToggleWindow,
    /// Close the window for good and end the app.
    Exit,
    /// Show a notification with `title` and `body`.
    Notify {
        /// First line, e.g. "Low battery".
        title: String,
        /// The text below it, e.g. "PRO X SUPERLIGHT 2 15%".
        body: String,
    },
    /// Write [`Model::preferences`] to their file.
    SavePreferences,
    /// Write the preferences, then register the app to start at sign-in
    /// (`true`) or remove that registration (`false`).
    SetStartWithWindows(bool),
    /// Read whether Windows blocks the start with Windows and send
    /// [`Msg::StartBlocked`].
    ReadStartBlock,
    /// Open the folder of the diagnostic log
    /// ([`log_path`](crate::devices::log_path)) in File Explorer.
    OpenLogFolder,
    /// Open this page in the browser or the Windows settings.
    OpenLink(Link),
}

/// What an explanation behind the help button of a group is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpTopic {
    /// The sensitivity of a mouse.
    Sensitivity,
    /// The polling rate.
    PollingRate,
    /// How a mouse adapts to the surface.
    Surface,
    /// How the main buttons of a mouse notice a click.
    Switches,
    /// The filter for a single scroll step.
    ScrollGuard,
    /// The lighting of a keyboard.
    Lighting,
    /// When a keyboard sleeps.
    Sleep,
    /// Who controls a keyboard.
    Control,
    /// What the keys of a keyboard do.
    Keys,
    /// The lock of the Windows shortcuts.
    ShortcutLock,
    /// How a macro plays.
    Macro,
    /// The pairs of keys of a keyboard.
    SnapTap,
    /// How a keyboard filters double presses.
    Debounce,
    /// The test of the keys of a keyboard.
    KeyTest,
    /// What the backup of a device is.
    Backup,
    /// Picking keys on the drawing of a keyboard.
    KeyColors,
    /// The indicators of a keyboard.
    Indicators,
    /// The level from which down a battery is low.
    LowBattery,
    /// What the signs on the lighting effects of a keyboard mean.
    Effects,
    /// One lighting effect of a keyboard.
    Effect(EffectKind),
    /// The lighting effects that a keyboard stores.
    StoredEffects,
    /// One of these effects.
    StoredEffect(StoredEffect),
    /// The display of a keyboard.
    Oled,
    /// Noise cancellation.
    NoiseCancellation,
    /// The boost of quiet sounds.
    HearingBoost,
    /// The levels of the microphone.
    Microphone,
    /// The noise gate of the microphone.
    NoiseGate,
    /// What the wheel of a headset changes.
    Wheel,
    /// What the button of a headset does.
    Button,
    /// Why a device does not answer.
    Away,
}

/// Changes `model` for `msg`.
pub fn update(model: &mut Model, msg: Msg) -> Effect {
    let effect = change(model, msg);
    forget_pressed_keys(model);
    color_from_key::follow(model);
    key_recording::follow(model);
    key_test::follow(model);
    effect
}

/// Drops what tells of pressed keys and may not be shown any more.
fn forget_pressed_keys(model: &mut Model) {
    if model.pressed_effect.is_none() && model.lights_picture.is_none() {
        return;
    }
    let in_view = effect_in_view(model);
    model
        .pressed_effect
        .take_if(|pressed| Some(*pressed) != in_view);
    let is_typed_here = is_typed_here(model);
    model
        .lights_picture
        .take_if(|picture| !is_typed_here || Some((picture.device, picture.kind)) != in_view);
}

fn change(model: &mut Model, msg: Msg) -> Effect {
    match msg {
        Msg::CheckForUpdates => check_for_updates(model),
        Msg::UpdateChecked(result) => update_checked(model, result),
        Msg::InstallUpdate => install_update(model),
        Msg::UpdateProgress { version, percent } => update_progress(model, version, percent),
        Msg::UpdateInstallFailed(reason) => update_install_failed(model, reason),
        Msg::SetLanguage(language) => set_language(model, language),
        Msg::ShowPage(page) => show_page(model, page),
        Msg::StartBlocked(blocked) => start_blocked(model, blocked),
        Msg::OpenLogFolder => Effect::OpenLogFolder,
        Msg::OpenLink(link) => Effect::OpenLink(link),
        Msg::SelectDevice(index) => {
            select_device(model, index);
            Effect::None
        }
        Msg::SelectTab(index) => select_tab(model, index),
        Msg::ToggleHelp(topic) => toggle_help(model, topic),
        Msg::Gallery(msg) => {
            gallery::update(&mut model.gallery, msg);
            Effect::None
        }
        Msg::ApplySetting(device, setting) => apply_setting(model, device, setting),
        Msg::UndoSetting(device) => undo_setting(model, device),
        Msg::ChooseLight(device, light) => choose_light(model, device, light),
        Msg::TurnKeyColorsOn(device) => turn_key_colors_on(model, device),
        Msg::PickColor { target, color, how } => pick_color(model, &target, color, how),
        Msg::TakeColor(target) => color_from_key::ask(model, target),
        Msg::Fill(msg) => blend_picker::update(model, &msg),
        Msg::ChooseColorSlot(slot) => choose_color_slot(model, slot),
        Msg::SetDpi(device, axis, value) => set_dpi(model, device, axis, value),
        Msg::DpiLevel(device, change) => change_level(model, device, change),
        Msg::DragDpi(dragged) => drag_dpi(model, dragged),
        Msg::SetSeparateXy(device, separate) => set_separate_xy(model, device, separate),
        Msg::DismissProblem => dismiss_problem(model),
        Msg::DismissFailure(device) => dismiss_failure(model, device),
        Msg::ButtonsLeftOut(device, is_told) => buttons_left_out(model, device, is_told),
        Msg::FileProblem(problem) => show_file_problem(model, Some(problem)),
        Msg::DismissFileProblem => show_file_problem(model, None),
        Msg::SearchingDevices => searching_devices(model),
        Msg::DevicesChanged(views) => devices_changed(model, views),
        Msg::SettingTaken(device, setting) => setting_taken(model, device, setting),
        Msg::KeyColorsTaken(device, colors) => key_colors_taken(model, device, &colors),
        Msg::KeyColorsRefused(device, colors) => key_colors_refused(model, device, &colors),
        Msg::KeyPairTaken(device, change) => key_pair_answered(model, device, change),
        Msg::KeyPairRefused(device, change) => key_pair_refused(model, device, change),
        Msg::StoredKeyTaken(device, change) => stored_key_taken(model, device, change),
        Msg::StoredKeyRefused(device, change) => stored_key_refused(model, device, change),
        Msg::ChangeStoredKey(device, change) => change_stored_key(model, device, change),
        Msg::PairsSwitched(device) => pairs_switched(model, device),
        Msg::Pairs(msg) => pick_pair(model, &msg),
        Msg::Effects(msg) => filter_effects(model, msg),
        Msg::ChangeKeyPair(device, change) => change_key_pair(model, device, change),
        Msg::MacroTaskOver(device) => macro_task_over(model, device),
        Msg::Restore(device, task) => Effect::Restore(device, task),
        Msg::SaveCurve(device, equalizer) => Effect::SaveCurve(device, equalizer),
        Msg::ApplyFailed(failure) => apply_failed(model, failure),
        Msg::FailureOver(failure) => failure_over(model, failure),
        Msg::SaveFailed(failure) => save_failed(model, failure),
        Msg::DeviceWorkerFailed(kind) => worker_failed(model, kind),
        Msg::VendorAppsRunning(apps) => vendor_apps_running(model, apps),
        Msg::OpenDevice(device) => open_device(model, device),
        Msg::ShowWindow => Effect::ShowWindow,
        // For an update too: exiting the normal way writes waiting changes
        // before the updater replaces the files.
        Msg::Exit | Msg::UpdateReady => Effect::Exit,
        Msg::SetShowOnTaskbar(device, on) => set_show_on_taskbar(model, device, on),
        Msg::SetLowBattery(device, percent) => set_low_battery(model, device, percent),
        Msg::SetChargeNotice(device, notice) => set_charge_notice(model, device, notice),
        Msg::SetCloseToTray(on) => set_close_to_tray(model, on),
        Msg::SetStartWithWindows(on) => set_start_with_windows(model, on),
        Msg::SetOledEnabled(device, enabled) => update_oled(model, device, |cfg| {
            cfg.enabled = enabled;
            true
        }),
        Msg::SetOledInterval(device, interval) => update_oled(model, device, |cfg| {
            cfg.interval = interval;
            true
        }),
        Msg::ToggleOledMetric(device, metric) => {
            update_oled(model, device, |cfg| cfg.toggle_metric(metric))
        }
        Msg::OledChanged(picture) => show_oled(model, picture),
        Msg::BatteryPast(past) => show_battery_past(model, past),
        Msg::ShowBatteryRange(range) => show_battery_range(model, range),
        Msg::LookAtBattery(look) => look_at_battery(model, look),
        Msg::LightsChanged(picture) => show_pressed_keys(model, picture),
        Msg::IndicatorsChanged(device, states) => show_indicators(model, device, states),
        Msg::ChangeControl(device, change) => change_control(model, device, &change),
        Msg::Profile(device, msg) => change_profile(model, device, msg),
        Msg::Drawing(msg) => change_drawing(model, &msg),
        Msg::ShowLights(shown) => show_lights(model, shown),
        Msg::Keys(msg) => change_keys(model, &msg),
        Msg::MacroRecorded(device, part, recorded) => macro_recorded(model, device, part, recorded),
        Msg::KeyTaken(key) => take_key(model, key),
        Msg::RecordingTimeOver => recording_time_over(model),
        Msg::KeyTest(msg) => test_keys(model, msg),
        Msg::SessionChanged(session) => session_changed(model, session),
        Msg::WindowFocused(focused) => window_focused(model, focused),
        Msg::WindowVisible(visible) => window_visible(model, visible),
        Msg::AnimationsShown(are_shown) => animations_shown(model, are_shown),
        Msg::ScreenWidth(width) => screen_measured(model, width),
    }
}

fn set_show_on_taskbar(model: &mut Model, device: DeviceKey, on: bool) -> Effect {
    model.preferences.set_show_on_taskbar(device, on);
    Effect::SavePreferences
}

fn set_language(model: &mut Model, language: Language) -> Effect {
    model.language = language;
    Effect::None
}

const fn set_close_to_tray(model: &mut Model, on: bool) -> Effect {
    model.preferences.close_to_tray = on;
    Effect::SavePreferences
}

const fn set_start_with_windows(model: &mut Model, on: bool) -> Effect {
    model.preferences.start_with_windows = on;
    Effect::SetStartWithWindows(on)
}

fn vendor_apps_running(model: &mut Model, apps: Vec<VendorApp>) -> Effect {
    model.running_vendor_apps = apps;
    // A device may be in use now and not silent any more.
    close_reason(model);
    Effect::None
}

fn dismiss_problem(model: &mut Model) -> Effect {
    model.app_problem = None;
    Effect::None
}

fn dismiss_failure(model: &mut Model, device: DeviceKey) -> Effect {
    model
        .failures
        .retain(|shown| shown.failure.device != device);
    Effect::None
}

fn buttons_left_out(model: &mut Model, device: DeviceKey, is_told: bool) -> Effect {
    if is_told {
        model.buttons_left_out.insert(device);
    } else {
        model.buttons_left_out.remove(&device);
    }
    Effect::None
}

const fn start_blocked(model: &mut Model, blocked: bool) -> Effect {
    model.start_blocked = blocked;
    Effect::None
}

/// Says that no device can be used, for this reason.
fn worker_failed(model: &mut Model, kind: std::io::ErrorKind) -> Effect {
    model.searching = false;
    model.app_problem = Some(AppProblem::WorkerNotStarted(kind));
    Effect::None
}

/// Takes the past of a battery. The time that the user went to on the chart was one of
/// the battery shown before.
fn show_battery_past(model: &mut Model, past: BatteryPast) -> Effect {
    let before = model.battery_past.as_ref();
    if before.is_some_and(|before| before.device != past.device) {
        model.battery_view = BatteryView::new(model.battery_view.range());
    }
    model.battery_past = Some(past);
    Effect::None
}

/// Shows `range` up to now on the chart of the battery.
fn show_battery_range(model: &mut Model, range: BatteryRange) -> Effect {
    model.battery_view = BatteryView::new(range);
    Effect::None
}

fn look_at_battery(model: &mut Model, look: Look) -> Effect {
    if let Some(past) = &model.battery_past {
        let bounds = Bounds::of(past, model.battery_view.range());
        model.battery_view.look(bounds, look);
    }
    Effect::None
}

/// Shows the controls of `shown` below the drawing of the lights.
fn show_lights(model: &mut Model, shown: LightsView) -> Effect {
    model.lights_view = Some(shown);
    model.effect_filter = EffectFilter::default();
    close_help_of_lights(model);
    Effect::None
}

/// Changes which lighting effects are in view. The help of one of them closes.
fn filter_effects(model: &mut Model, msg: EffectsMsg) -> Effect {
    model.effect_filter.update(msg);
    close_help_of_lights(model);
    Effect::None
}

/// Closes an explanation that stands by the controls of the lights, because
/// others take their place.
fn close_help_of_lights(model: &mut Model) {
    model.open_help.take_if(|topic| {
        matches!(
            topic,
            HelpTopic::Indicators
                | HelpTopic::Effects
                | HelpTopic::Effect(_)
                | HelpTopic::StoredEffects
                | HelpTopic::StoredEffect(_)
        )
    });
}

fn take_key(model: &mut Model, key: RawKey) -> Effect {
    key_recording::record(model, key);
    Effect::None
}

fn test_keys(model: &mut Model, msg: KeyTestMsg) -> Effect {
    match msg {
        KeyTestMsg::Start => key_test::start(model),
        KeyTestMsg::Key(key) => key_test::take(model, key),
        KeyTestMsg::Heard(device, input, at) => key_test::hear(model, device, input, at),
        KeyTestMsg::Stop => key_test::stop(model),
    }
    Effect::None
}

fn recording_time_over(model: &mut Model) -> Effect {
    key_recording::time_over(model);
    Effect::None
}

/// Notes whether the window is `visible`.
fn window_visible(model: &mut Model, visible: bool) -> Effect {
    model.window_visible = visible;
    close_what_is_open(model);
    if visible {
        return read_start_block(model);
    }
    Effect::None
}

/// Notes whether Windows shows animations.
const fn animations_shown(model: &mut Model, are_shown: bool) -> Effect {
    model.without_animations = !are_shown;
    Effect::None
}

/// Notes how wide the monitor of the window is.
const fn screen_measured(model: &mut Model, width: Option<u32>) -> Effect {
    model.screen_width = width;
    Effect::None
}

/// Asks whether Windows blocks the start with Windows, if the settings page is shown.
/// Nothing tells when the user changes that, but the user leaves the window to do it.
const fn read_start_block(model: &Model) -> Effect {
    if matches!(model.page, Page::Settings) && !model.portable {
        return Effect::ReadStartBlock;
    }
    Effect::None
}

/// Follows whether the desktop is locked or the computer asleep.
const fn session_changed(model: &mut Model, session: SessionState) -> Effect {
    model.session = session;
    Effect::SetSession(session)
}

/// Notes whether the window is `focused`. What is typed elsewhere must not be
/// recorded.
const fn window_focused(model: &mut Model, focused: bool) -> Effect {
    model.window_focused = focused;
    if !focused && model.recording.is_some() {
        return Effect::StopRecording;
    }
    if focused {
        return read_start_block(model);
    }
    Effect::None
}

/// Shows `picture`, the lights of a keyboard after a key was pressed or a sound
/// was heard, unless something else came into view meanwhile.
fn show_pressed_keys(model: &mut Model, picture: Option<LightsPicture>) -> Effect {
    let in_view = effect_in_view(model).filter(|_| is_typed_here(model));
    let picture = picture.filter(|picture| Some((picture.device, picture.kind)) == in_view);
    if picture.is_some() {
        model.pressed_effect = in_view;
    }
    model.lights_picture = picture;
    Effect::None
}

/// Shows `states` on the indicators of the drawing of `device`.
const fn show_indicators(model: &mut Model, device: DeviceKey, states: IndicatorStates) -> Effect {
    model.indicators = Some((device, states));
    Effect::None
}

/// Shows what `device` reported in place of the `setting` asked of it.
fn setting_taken(model: &mut Model, device: DeviceKey, setting: Setting) -> Effect {
    model
        .pending_headset
        .retain(|&(key, asked)| key != device || Setting::Headset(asked) != setting);
    model
        .pending_brightness
        .retain(|&(key, asked)| key != device || Setting::Brightness(asked) != setting);
    model
        .pending_sleep
        .retain(|&(key, asked)| key != device || Setting::Sleep(asked) != setting);
    model
        .pending_debounce
        .retain(|&(key, asked)| key != device || Setting::Debounce(asked) != setting);
    model
        .pending_stored_light
        .retain(|&(key, asked)| key != device || Setting::StoredLight(asked) != setting);
    change_pending_key_colors(model, device, |pending| pending.setting_taken(setting));
    Effect::None
}

/// Shows the `colors` that the keyboard `device` has now in place of those asked of
/// it.
fn key_colors_taken(model: &mut Model, device: DeviceKey, colors: &KeyColors) -> Effect {
    change_pending_key_colors(model, device, |pending| pending.colors_taken(colors));
    if is_selected(model, device) {
        model.selection.stored_taken(colors);
    }
    Effect::None
}

/// Drops the `colors` that the keyboard `device` did not take. The page shows the ones
/// from before, or those that were asked for later.
fn key_colors_refused(model: &mut Model, device: DeviceKey, colors: &KeyColors) -> Effect {
    change_pending_key_colors(model, device, |pending| pending.colors_refused(colors));
    if is_selected(model, device) {
        model.selection.stored_refused(colors);
    }
    // What was remembered may never have been there.
    forget_fills(model, device);
    Effect::None
}

/// Forgets that `device` was asked for this `change` of its pairs of keys: it has done
/// it, or not. What was asked for after it still waits.
fn key_pair_answered(model: &mut Model, device: DeviceKey, change: PairChange) -> Effect {
    model.asked_keys.answered(device, change);
    follow_pairs(model);
    Effect::None
}

/// Forgets this `change` like [`key_pair_answered`], and takes up again the new pair that
/// the keyboard did not store, so another try is one click.
fn key_pair_refused(model: &mut Model, device: DeviceKey, change: PairChange) -> Effect {
    let effect = key_pair_answered(model, device, change);
    let view = model.device_views.get(model.selected_device);
    let view = view.filter(|view| view.key == device);
    if matches!(change, PairChange::Set(_))
        && let Some(pairs) = view.and_then(|view| shown_key_pairs(model, view))
    {
        model.pair_pick.refused(change.keys(), &pairs);
    }
    effect
}

/// Keeps the pick true to the pairs of keys that the selected keyboard shows now.
fn follow_pairs(model: &mut Model) {
    let view = model.device_views.get(model.selected_device);
    if let Some(pairs) = view.and_then(|view| shown_key_pairs(model, view)) {
        model.pair_pick.follow(&pairs);
    }
}

/// Tells whether the page of `device` is the one that is or was open last.
fn is_selected(model: &Model, device: DeviceKey) -> bool {
    let selected = model.device_views.get(model.selected_device);
    selected.is_some_and(|view| view.key == device)
}

/// Lets `change` drop what is answered of the key colors asked of `device`.
fn change_pending_key_colors(
    model: &mut Model,
    device: DeviceKey,
    change: impl FnOnce(&mut PendingKeyColors),
) {
    let mut pending = model.pending_key_colors.iter_mut();
    if let Some((_, pending)) = pending.find(|(key, _)| *key == device) {
        change(pending);
    }
    model
        .pending_key_colors
        .retain(|(_, pending)| !pending.is_empty());
}

/// Opens the explanation of `topic`, or closes it.
fn toggle_help(model: &mut Model, topic: HelpTopic) -> Effect {
    model.open_help = (model.open_help != Some(topic)).then_some(topic);
    // Never two popups at once.
    model.profile_menu = None;
    Effect::None
}

/// Closes the reason why a device does not answer, so it does not open by itself the next
/// time.
fn close_reason(model: &mut Model) {
    model.open_help.take_if(|topic| *topic == HelpTopic::Away);
}

/// Closes the explanation and the question that are open on the page, and drops the hint about
/// the pair on it, the filter of the effects and the step back to an old value.
fn close_what_is_open(model: &mut Model) {
    model.effect_filter = EffectFilter::default();
    model.open_help = None;
    model.profile_menu = None;
    model.asks_remove_macros = false;
    model.both_arrive = None;
    model.setting_undo = None;
    model.answered_note = None;
    model.told_source = None;
}

/// Forgets where the user was on the picker for a color, for another device or profile.
fn forget_color(model: &mut Model) {
    model.color_slot = 0;
    model.color_pick = None;
    model.takes_color = None;
    model.blend = BlendEdit::default();
}

/// Shows `page` without what was open on the last one. Another page gives up a key that is
/// being chosen and a begun pair of keys, as another tab does.
fn show_page(model: &mut Model, page: Page) -> Effect {
    if model.page != page {
        model.key_editor.choose(false);
        model.pair_pick.give_up();
        if page == Page::Settings {
            model.page_before_settings = model.page;
        }
    }
    model.page = page;
    close_what_is_open(model);
    read_start_block(model)
}

/// Shows the page of the device at `index`, on its first tab if another one
/// was selected.
fn select_device(model: &mut Model, index: usize) {
    if index < model.devices.len() {
        if model.page != Page::Main {
            close_what_is_open(model);
        }
        model.page = Page::Main;
        if model.selected_device != index {
            model.selected_device = index;
            model.selected_tab = 0;
            model.selection = Selection::default();
            model.lights_view = None;
            forget_color(model);
            model.key_editor = KeyEditor::default();
            model.pair_pick = PairPick::default();
            close_what_is_open(model);
        }
    }
}

/// Shows the tab at `index` of the selected device. A recording ends when its
/// tab is left or the window loses the focus ([`Msg::WindowFocused`]); the device
/// worker sees itself when the page is left or the window hidden. Another tab also gives
/// up a begun pair of keys.
fn select_tab(model: &mut Model, index: usize) -> Effect {
    if index >= selected_device_tab_count(model) {
        return Effect::None;
    }
    let is_left = model.selected_tab != index;
    let undo = model.setting_undo.filter(|_| !is_left);
    let answered = model.answered_note.filter(|_| !is_left);
    model.selected_tab = index;
    close_what_is_open(model);
    model.setting_undo = undo;
    model.answered_note = answered;
    model.key_editor.choose(false);
    if is_left {
        model.pair_pick.give_up();
    }
    if is_left && model.recording.is_some() {
        return Effect::StopRecording;
    }
    Effect::None
}

/// Returns what the user sees, for the device worker.
#[must_use]
pub fn shown(model: &Model) -> Shown {
    if !model.window_visible {
        return Shown::Nothing;
    }
    match model.device_views.get(model.selected_device) {
        Some(view) if model.page == Page::Main => Shown::Device(view.key),
        _ => Shown::Window,
    }
}

/// Returns the selected device if the user sees its tab `tab`.
pub(crate) fn tab_in_view(model: &Model, tab: DeviceTab) -> Option<&DeviceView> {
    let is_seen = matches!(shown(model), Shown::Device(_)) && open_tab(model) == Some(tab);
    let view = model.device_views.get(model.selected_device);
    view.filter(|_| is_seen)
}

/// Returns the devices that the user wants on the taskbar, for the device worker. One
/// without a level yet has no widget, but gets one as soon as it is found.
#[must_use]
pub fn on_taskbar(model: &Model) -> BTreeSet<DeviceKey> {
    let keys = model.device_views.iter().map(|view| view.key);
    keys.filter(|&key| model.preferences.show_on_taskbar(key))
        .collect()
}

/// Returns the device whose OLED display is drawn on the page the user sees,
/// for the device worker: its tab is open and its layout is known.
#[must_use]
pub fn oled_in_view(model: &Model) -> Option<DeviceKey> {
    let view = tab_in_view(model, DeviceTab::Display)?;
    view.layout.map(|_| view.key)
}

/// Returns the device whose battery the page shows, for the device worker.
#[must_use]
pub fn battery_in_view(model: &Model) -> Option<DeviceKey> {
    tab_in_view(model, DeviceTab::Battery).map(|view| view.key)
}

/// Returns the keyboard whose stored light the page shows, for the device worker, if
/// the user is at this window: reading it keeps the keyboard awake.
#[must_use]
pub fn stored_light_in_view(model: &Model) -> Option<DeviceKey> {
    let view = tab_in_view(model, DeviceTab::Lighting)?;
    let is_light = |setting: &Setting| setting.kind() == SettingKind::StoredLight;
    let has_light = view.settings.iter().any(is_light);
    (has_light && is_typed_here(model)).then_some(view.key)
}

/// Returns the keyboard whose pairs of keys the page shows, for the device worker, if
/// the user is at this window: reading them keeps the keyboard awake.
#[must_use]
pub fn key_pairs_in_view(model: &Model) -> Option<DeviceKey> {
    let view = tab_in_view(model, DeviceTab::SnapTap)?;
    (snap_tap_page::pairs_layout(view).is_some() && is_typed_here(model)).then_some(view.key)
}

/// Returns the keyboard whose stored keys the page shows, and their layer, for the device
/// worker, if the user is at this window: reading them keeps the keyboard awake.
#[must_use]
pub fn stored_keys_in_view(model: &Model) -> Option<(DeviceKey, KeyLayer)> {
    let view = tab_in_view(model, DeviceTab::Keys)?;
    let has_keys = stored_keys_of(view).is_some() && is_typed_here(model);
    has_keys.then_some((view.key, model.key_editor.layer()))
}

/// Returns the keyboard whose effect the user sees on its page, and the effect.
fn effect_in_view(model: &Model) -> Option<(DeviceKey, EffectKind)> {
    let view = tab_in_view(model, DeviceTab::Lighting)?;
    view.connection.and(view.controlled_layout())?;
    let control = control_in_use(model, view.key);
    let is_shown =
        control.source == Source::App && controlled_lights(model, &control).shows_effect();
    is_shown.then_some((view.key, control.effect.kind))
}

/// Returns the keyboard whose lights the page may show as they follow the
/// pressed keys or the sound, for the device worker: its effect is in view, and what the user
/// types goes to this window anyway.
#[must_use]
pub fn lights_in_view(model: &Model) -> Option<DeviceKey> {
    let (key, _) = effect_in_view(model).filter(|_| is_typed_here(model))?;
    Some(key)
}

/// Returns the keyboard whose keys are tested now, for the device worker: it hands the keys
/// that Windows does not hear of to the page, and lets them do nothing else.
#[must_use]
pub fn key_test_in_view(model: &Model) -> Option<DeviceKey> {
    let test = model.key_test.as_ref();
    test.filter(|_| key_test::listens(model))
        .map(KeyTest::device)
}

/// Tells whether what the user types goes to this window, and not to another
/// one or the lock screen.
pub(crate) const fn is_typed_here(model: &Model) -> bool {
    model.window_focused && model.session.is_active()
}

/// Describes what the app shows outside its window: one taskbar widget per
/// device with a battery whose widget is switched on, in the order of the bar, and
/// the tray icon with a line per device with a battery.
#[must_use]
pub fn shell_state(model: &Model) -> ShellState<Msg> {
    let strings = model.strings();
    let mut widgets = Vec::new();
    let mut tray_lines = Vec::new();
    for view in &model.device_views {
        let Some(battery) = view.battery else {
            continue;
        };
        // From the device, not its place in the list: a click that was on
        // its way when another device went away still opens the right one.
        let id: WidgetId = view.key.as_u32();
        let text = battery_line(view, battery.percent, strings);
        let shown = model.preferences.show_on_taskbar(view.key);
        if shown {
            widgets.push(TaskbarWidget {
                id,
                badge: battery_badge(view, battery).low_at(model.preferences.low_battery(view.key)),
                tooltip: text.clone(),
                on_click: Msg::OpenDevice(view.key),
            });
        }
        tray_lines.push(TrayLine {
            widget: shown.then_some(id),
            text,
        });
    }
    let tray_more = (1..=tray_lines.len()).map(strings.tray_more).collect();
    ShellState {
        widgets,
        tray_title: APP_NAME.to_owned(),
        tray_lines,
        tray_more,
        on_tray_click: Msg::ShowWindow,
        // Through `update`, so the device worker hears the window was shown.
        on_shown_by_another_copy: Msg::ShowWindow,
        on_session_locked: Some(Msg::SessionChanged(SessionState::Locked)),
        on_session_asleep: Some(Msg::SessionChanged(SessionState::Asleep)),
        on_session_resumed: Some(Msg::SessionChanged(SessionState::Active)),
        on_window_visible: Some(Msg::WindowVisible(true)),
        on_window_hidden: Some(Msg::WindowVisible(false)),
        on_focus_gained: Some(Msg::WindowFocused(true)),
        on_focus_lost: Some(Msg::WindowFocused(false)),
        menu: vec![
            MenuItem {
                label: strings.tray_open.to_owned(),
                msg: Msg::ShowWindow,
            },
            MenuItem {
                label: strings.tray_exit.to_owned(),
                msg: Msg::Exit,
            },
        ],
    }
}

fn update_checked(model: &mut Model, result: UpdateResult) -> Effect {
    model.update = UpdateState::Done(result);
    Effect::None
}

/// Asks for an update check, unless a check or a download runs.
fn check_for_updates(model: &mut Model) -> Effect {
    if matches!(
        model.update,
        UpdateState::Checking | UpdateState::Downloading { .. }
    ) {
        return Effect::None;
    }
    model.update = UpdateState::Checking;
    Effect::CheckForUpdates
}

/// Asks for the install of the version a check found, or of the one that
/// failed. In any other state (e.g. while downloading) it does nothing.
fn install_update(model: &mut Model) -> Effect {
    let (UpdateState::Done(Ok(UpdateStatus::Available { version }))
    | UpdateState::Failed { version, .. }) = &model.update
    else {
        return Effect::None;
    };
    model.update = UpdateState::Downloading {
        version: version.clone(),
        percent: 0,
    };
    Effect::InstallUpdate
}

/// Shows how far the running download is; a message that comes too late is
/// ignored.
fn update_progress(model: &mut Model, version: String, percent: u8) -> Effect {
    if matches!(model.update, UpdateState::Downloading { .. }) {
        model.update = UpdateState::Downloading { version, percent };
    }
    Effect::None
}

/// Shows why the running download or its installation failed.
fn update_install_failed(model: &mut Model, reason: String) -> Effect {
    if let UpdateState::Downloading { version, .. } = &model.update {
        model.update = UpdateState::Failed {
            version: version.clone(),
            reason,
        };
    }
    Effect::None
}

/// Opens the page of `device`, or toggles the window when that page is
/// already open. For a device that went away meanwhile it only shows the
/// window.
fn open_device(model: &mut Model, device: DeviceKey) -> Effect {
    let Some(index) = model
        .device_views
        .iter()
        .position(|view| view.key == device)
    else {
        return Effect::ShowWindow;
    };
    if model.page == Page::Main && model.selected_device == index {
        return Effect::ToggleWindow;
    }
    update(model, Msg::SelectDevice(index));
    Effect::ShowWindow
}

/// Returns the name of `view` with its battery `percent`, e.g. "PRO X
/// SUPERLIGHT 2 85%", or, for a device that is not connected, what it said
/// last.
fn battery_line(view: &DeviceView, percent: u8, strings: &Strings) -> String {
    if view.connection.is_none() {
        return (strings.battery_not_connected)(&view.info.name, percent);
    }
    battery_line_plain(view, percent)
}

/// Returns the name of `view` with its battery `percent`, e.g. "PRO X
/// SUPERLIGHT 2 85%", whether it is connected or not.
fn battery_line_plain(view: &DeviceView, percent: u8) -> String {
    format!("{} {percent}%", view.info.name)
}

/// Returns the badge of `view`; a device that is not connected shows its
/// last level, never as charging.
fn battery_badge(view: &DeviceView, battery: Battery) -> BatteryBadge {
    let glyph = device_glyph(view.info.kind);
    if view.connection.is_none() {
        return BatteryBadge::not_connected(glyph, battery.percent);
    }
    BatteryBadge::new(glyph, battery.percent, battery.charging)
}

/// Describes the page of `model`.
#[must_use]
pub fn view(model: &Model) -> Element<Msg> {
    let page = match model.page {
        Page::Main => main_page(model),
        Page::Home if model.device_views.is_empty() => no_devices_page(model),
        Page::Home => beside_bar(model, home_page::view(model)),
        Page::Settings => settings_page(model),
        Page::Gallery => gallery::view(&model.gallery, model.strings()),
    };
    if model.key_recording.is_some() {
        page.on_raw_key(Msg::KeyTaken, MAX_RECORDING, Msg::RecordingTimeOver)
    } else if key_test::listens(model) {
        let taken = |key| Msg::KeyTest(KeyTestMsg::Key(key));
        page.on_raw_key(taken, LONGEST_TEST, Msg::KeyTest(KeyTestMsg::Stop))
    } else {
        page
    }
}

/// Returns the icon of a device kind.
#[must_use]
pub fn device_glyph(kind: DeviceKind) -> Glyph {
    match kind {
        DeviceKind::Mouse => Glyph::MOUSE,
        DeviceKind::Keyboard => Glyph::KEYBOARD,
        DeviceKind::Headset => Glyph::HEADSET,
    }
}

/// Returns a page with `title` above `sections`; all of it scrolls.
pub(crate) fn page(title: &str, subtitle: &str, sections: Vec<Element<Msg>>) -> Element<Msg> {
    let header = vec![
        Label::new(title).role(TextRole::PageTitle).into(),
        Element::spacer(),
        Label::new(subtitle).role(TextRole::Caption).into(),
    ];
    frame(header, sections)
}

/// Returns a page with the `header` row above `sections`.
fn frame(header: Vec<Element<Msg>>, sections: Vec<Element<Msg>>) -> Element<Msg> {
    let header = Element::row(header).spacing(Space::M);
    let children = std::iter::once(header).chain(sections).collect();
    Element::column(children)
        .padding(Space::Xxl, Space::Xl)
        .spacing(Space::L)
        .height(Length::Fill)
        .scrollable()
}

/// Notes that the device worker looks for the devices.
const fn searching_devices(model: &mut Model) -> Effect {
    model.searching = true;
    Effect::None
}

/// Goes from the page of a device to the one with all devices, if the new list `views` asks for
/// it: the first one with several devices, or one without that device. The settings go back to
/// such a page.
fn follow_page(model: &mut Model, views: &[DeviceView]) {
    let shown = model.device_views.get(model.selected_device);
    let has_left = shown.is_some_and(|shown| views.iter().all(|view| view.key != shown.key));
    let page = if model.page == Page::Settings {
        &mut model.page_before_settings
    } else {
        &mut model.page
    };
    if *page == Page::Main && views.len() > 1 && (model.searching || has_left) {
        *page = Page::Home;
    }
}

/// Replaces the device list with `views`; the selection follows the device
/// that was selected (and keeps its tab) to its new place, or goes to the
/// first device that is no headset, and its first tab, when that device is
/// gone. A headset that was the only device, switched off, gives way too once
/// another device comes: it is listed as long as its transmitter is plugged in.
///
/// The page with all devices opens by itself in two cases alone: several devices are found at
/// the start, and the one whose page is open leaves several others. A page that the user chose
/// stays.
///
/// Returns a notification when devices just ran low on battery: one for
/// all of them, naming each with its level.
fn devices_changed(model: &mut Model, views: Vec<DeviceView>) -> Effect {
    forget_fills_changed_outside(model, &views);
    let selected = model
        .device_views
        .get(model.selected_device)
        .filter(|view| {
            view.info.kind != DeviceKind::Headset
                || view.connection.is_some()
                || model.device_views.len() > 1
                || views.len() == 1
        })
        .map(|view| view.key);
    let open_tab = open_tab(model);
    follow_page(model, &views);
    remember_names_of_leaving(model, &views);
    model.searching = false;
    model.devices = views
        .iter()
        .map(|view| DeviceSummary::from_info(&view.info))
        .collect();
    if let Some(index) = selected.and_then(|key| views.iter().position(|view| view.key == key)) {
        model.selected_device = index;
    } else {
        model.selected_device = views
            .iter()
            .position(|view| view.info.kind != DeviceKind::Headset)
            .unwrap_or(0);
        model.selected_tab = 0;
        // The page with all devices offers the step back of any device that is still there.
        let is_desk = model.page == Page::Home;
        let undo = model.setting_undo.filter(|undo| {
            let mut keys = views.iter().map(|view| view.key);
            is_desk && keys.any(|key| key == undo.device())
        });
        close_what_is_open(model);
        model.setting_undo = undo;
        model.selection = Selection::default();
        model.lights_view = None;
        forget_color(model);
        model.key_editor = KeyEditor::default();
        model.pair_pick = PairPick::default();
    }
    if views
        .get(model.selected_device)
        .is_some_and(|view| view.connection.is_some())
    {
        close_reason(model);
    }
    // Without the keyboard or the control over it nothing can be answered.
    model
        .profile_menu
        .take_if(|(key, _)| !can_use_profiles(&views, *key));
    forget_answered_requests(model, &views);
    for view in &views {
        if let Some(Lighting::Static(color)) = keyboard_page::lighting(view) {
            remember_static_color(model, view.key, color);
        }
        // A report that is older than what was asked does not tell the last color.
        let is_asked = model
            .pending_stored_light
            .iter()
            .any(|(key, _)| *key == view.key);
        if let Some(StoredColor::One(color)) =
            stored_light_page::stored_light(view).map(|light| light.color)
            && !is_asked
        {
            remember_static_color(model, view.key, color);
        }
        if let Some(guard) = mouse_page::scroll_guard(view).filter(|guard| guard.ms().is_some()) {
            let times = &mut model.scroll_guard_times;
            times.retain(|&(key, _)| key != view.key);
            times.push((view.key, guard));
        }
        // Only a reported time: one that was asked for can still be refused.
        if let Some(time) = keyboard_page::sleep(view).filter(|time| time.minutes().is_some()) {
            remember_sleep(model, view.key, time);
        }
    }
    let notification = battery_notification(model, &views);
    let tabs = views.get(model.selected_device).map(tabs_of);
    let is_same_device = views.get(model.selected_device).map(|view| view.key) == selected;
    model.device_views = views;
    name_failed_devices(model);
    follow_pairs(model);
    macro_drafts::follow(model);
    // A device can get or lose a tab before the open one, so its place changes.
    if let Some(open_tab) = open_tab.filter(|_| is_same_device) {
        let place = tabs.and_then(|tabs| tabs.into_iter().position(|tab| tab == open_tab));
        if place.is_none() {
            model.open_help = None;
            model.setting_undo = None;
            model.effect_filter = EffectFilter::default();
        }
        model.selected_tab = place.unwrap_or(0);
    } else if model.selected_tab >= selected_device_tab_count(model) {
        model.selected_tab = 0;
        model.open_help = None;
        model.effect_filter = EffectFilter::default();
    }
    notification
}

/// Notifies the user about the devices in `views` that just ran low or are charged.
fn battery_notification(model: &mut Model, views: &[DeviceView]) -> Effect {
    let preferences = &model.preferences;
    let low = model
        .low_battery
        .check(views, |key| preferences.low_battery(key));
    let charged = model
        .charged
        .check(views, |key| preferences.charge_notice(key));
    let strings = model.strings();
    let lines = |keys: &[DeviceKey], line: &dyn Fn(&DeviceView, u8) -> String| {
        let views = keys
            .iter()
            .filter_map(|key| views.iter().find(|view| view.key == *key));
        views
            .filter_map(|view| Some(line(view, view.battery?.percent)))
            .collect::<Vec<_>>()
    };
    let (title, lines) = match (low.is_empty(), charged.is_empty()) {
        (true, true) => return Effect::None,
        (true, false) => (strings.charged_title, lines(&charged, &battery_line_plain)),
        (false, _) => {
            // Under this title a bare level would read as a low one.
            let named = |view: &DeviceView, _| (strings.charged_line)(&view.info.name);
            let mut all = lines(&low, &battery_line_plain);
            all.extend(lines(&charged, &named));
            (strings.low_battery_title, all)
        }
    };
    Effect::Notify {
        title: title.to_owned(),
        body: lines.join(", "),
    }
}

/// Forgets how the whole keyboard `device` was filled, also for "Undo".
fn forget_fills(model: &mut Model, device: DeviceKey) {
    model.last_fills.forget(device);
    if is_selected(model, device) {
        model.selection.forget_fills();
    }
}

/// Forgets how a whole keyboard was filled, also for "Undo", if `views` report colors on it
/// that nobody asked for. Ask before what was asked for is dropped.
fn forget_fills_changed_outside(model: &mut Model, views: &[DeviceView]) {
    for view in views {
        if has_colors_from_outside(model, view) {
            forget_fills(model, view.key);
        }
    }
}

/// Tells whether `view` reports a color of a key that is neither the last one known nor one
/// that was asked for. A key that is missing is dark.
fn has_colors_from_outside(model: &Model, view: &DeviceView) -> bool {
    let Some(now) = &view.key_colors else {
        return false;
    };
    let mut known = model.device_views.iter();
    let known = known.find(|known| known.key == view.key);
    let none = KeyColors::from_iter([]);
    let before = known.and_then(|known| known.key_colors.as_ref());
    let before = before.unwrap_or(&none);
    let pending = pending_key_colors(model, view.key);
    let color_in = |colors: &KeyColors, part| colors.color(part).unwrap_or(BLACK);
    let mut parts = before.iter().chain(now.iter()).map(|(part, _)| part);
    parts.any(|part| {
        let color = color_in(now, part);
        let is_asked = pending.is_some_and(|pending| pending.asks_for(part, color));
        color != color_in(before, part) && !is_asked
    })
}

/// Drops what was asked of the devices in `views` and is answered.
fn forget_answered_requests(model: &mut Model, views: &[DeviceView]) {
    // A request is done once the device reports its value; a device
    // that went away or is not connected shows what it has.
    model.pending_dpi.retain(|&(key, expected)| {
        views.iter().any(|view| {
            view.key == key && view.can_change() && mouse_page::dpi_levels(view) != Some(expected)
        })
    });
    model.pending_lighting.retain(|&(key, expected)| {
        views.iter().any(|view| {
            view.key == key
                && view.connection.is_some()
                && keyboard_page::lighting(view) != Some(expected)
        })
    });
    model.pending_brightness.retain(|&(key, expected)| {
        views.iter().any(|view| {
            view.key == key
                && view.connection.is_some()
                && keyboard_page::brightness(view) != Some(expected)
        })
    });
    model.pending_sleep.retain(|&(key, expected)| {
        views.iter().any(|view| {
            view.key == key
                && view.connection.is_some()
                && keyboard_page::sleep(view) != Some(expected)
        })
    });
    model.pending_scroll_guard.retain(|&(key, expected)| {
        views.iter().any(|view| {
            view.key == key && view.can_change() && mouse_page::scroll_guard(view) != Some(expected)
        })
    });
    model.pending_debounce.retain(|&(key, expected)| {
        views.iter().any(|view| {
            view.key == key
                && view.connection.is_some()
                && keyboard_page::debounce(view) != Some(expected)
        })
    });
    model.pending_stored_light.retain(|&(key, expected)| {
        views.iter().any(|view| {
            view.key == key
                && view.connection.is_some()
                && stored_light_page::stored_light(view) != Some(expected)
        })
    });
    // What it took goes with `Msg::KeyColorsTaken` and `Msg::SettingTaken`.
    model.pending_key_colors.retain(|(key, _)| {
        let mut views = views.iter();
        views.any(|view| view.key == *key && view.can_change())
    });
    // What it did goes with `Msg::KeyPairTaken` and `Msg::StoredKeyTaken`.
    model.asked_keys.retain(|key| {
        let mut views = views.iter();
        views.any(|view| view.key == key && view.can_change())
    });
    // What it took goes with `Msg::SettingTaken`: the headset may round it.
    model.pending_headset.retain(|&(key, _)| {
        views
            .iter()
            .any(|view| view.key == key && view.connection.is_some())
    });
}

/// Changes the level from which down the battery of `device` is low. That is no
/// reason for a notification: the user looks at the level.
fn set_low_battery(model: &mut Model, device: DeviceKey, percent: u8) -> Effect {
    model.preferences.set_low_battery(device, percent);
    let preferences = &model.preferences;
    let _ = model
        .low_battery
        .check(&model.device_views, |key| preferences.low_battery(key));
    Effect::SavePreferences
}

/// Changes when the user is told that `device` is charged; like above, the choice
/// itself is no reason for it.
fn set_charge_notice(model: &mut Model, device: DeviceKey, notice: ChargeNotice) -> Effect {
    model.preferences.set_charge_notice(device, notice);
    model.charged.forget(device);
    let preferences = &model.preferences;
    let _ = model
        .charged
        .check(&model.device_views, |key| preferences.charge_notice(key));
    Effect::SavePreferences
}

/// Returns whether `failure` only says that a device the worker talked to
/// on its own (reading, restoring, taking control) is asleep or did not
/// answer. The bar already says that it is away and the values are sent
/// again on the next connect, so no banner is shown; a value the user chose
/// is always reported.
fn is_link_failure_of_worker(failure: DeviceFailure) -> bool {
    !matches!(
        failure.action,
        FailedAction::Apply
            | FailedAction::Save
            | FailedAction::ChangeKeyColors
            | FailedAction::ChangeKeyPair
            | FailedAction::ChangeStoredKey
    ) && matches!(
        failure.reason,
        FailureReason::NotConnected | FailureReason::TimedOut
    )
}

/// Notes the sensitivity under the thumb of a slider, for the drawing of the mouse.
const fn drag_dpi(model: &mut Model, dragged: Option<(DeviceKey, DpiAxis, Dpi)>) -> Effect {
    model.dragged_dpi = dragged;
    Effect::None
}

/// Sends the DPI `value` for `axis` of the level in use; the other axis keeps its value.
fn set_dpi(model: &mut Model, device: DeviceKey, axis: DpiAxis, value: u32) -> Effect {
    model.dragged_dpi = None;
    // The sliders only offer values in the range of the device, which lies
    // within the range of `Dpi`.
    let (Ok(dpi), Some(levels)) = (Dpi::new(value), levels_of(model, device)) else {
        return Effect::None;
    };
    let (x, y) = levels.in_use();
    let levels = match axis {
        DpiAxis::Both => levels.change(dpi, dpi),
        DpiAxis::X => levels.change(dpi, y),
        DpiAxis::Y => levels.change(x, dpi),
    };
    request_dpi(model, device, levels)
}

/// Chooses, adds or removes a level of `device`. Its page then shows the axes of the other
/// level, apart only where they differ.
fn change_level(model: &mut Model, device: DeviceKey, change: LevelChange) -> Effect {
    let mut views = model.device_views.iter();
    let changed = views.find(|view| view.key == device).and_then(|view| {
        let levels = shown_dpi_levels(model, view)?;
        mouse_page::changed_levels(view, levels, change)
    });
    let Some(levels) = changed else {
        return Effect::None;
    };
    model.separate_xy.retain(|key| *key != device);
    request_dpi_step(model, device, levels)
}

/// Returns the levels that the page shows for `device`.
fn levels_of(model: &Model, device: DeviceKey) -> Option<DpiLevels> {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == device)?;
    shown_dpi_levels(model, view)
}

/// Like [`request_dpi`], as one step of "Undo" with no change before or after it.
fn request_dpi_step(model: &mut Model, device: DeviceKey, levels: DpiLevels) -> Effect {
    setting_undo::end_step(model);
    let effect = request_dpi(model, device, levels);
    setting_undo::end_step(model);
    effect
}

/// Asks the device worker for `levels` and shows them until the worker reports them (see
/// [`Model::pending_dpi`]). A mouse without levels gets the DPI alone.
fn request_dpi(model: &mut Model, device: DeviceKey, levels: DpiLevels) -> Effect {
    let setting = Setting::DpiLevels(levels);
    setting_undo::note_change(model, device, setting);
    model.pending_dpi.retain(|&(key, _)| key != device);
    model.pending_dpi.push((device, levels));
    let mut views = model.device_views.iter();
    let supported = views
        .find(|view| view.key == device)
        .map(|view| &view.supported);
    let takes = |kind| supported.is_some_and(|supported| supported.contains(&kind));
    let (x, y) = levels.in_use();
    let setting = if takes(SettingKind::DpiLevels) {
        setting
    } else if takes(SettingKind::DpiXy) {
        Setting::DpiXy { x, y }
    } else {
        Setting::Dpi(x)
    };
    Effect::ApplySetting(device, setting)
}

/// Returns the levels of the DPI to show for `view`: those asked for and not reported yet, else
/// the reported ones.
pub(crate) fn shown_dpi_levels(model: &Model, view: &DeviceView) -> Option<DpiLevels> {
    let mut pending = model.pending_dpi.iter();
    let pending = pending.find(|(key, _)| *key == view.key);
    pending.map_or_else(|| mouse_page::dpi_levels(view), |&(_, levels)| Some(levels))
}

/// Returns the X and Y sensitivity to show for `view`, see [`shown_dpi_levels`].
pub(crate) fn shown_dpi_xy(model: &Model, view: &DeviceView) -> Option<(Dpi, Dpi)> {
    shown_dpi_levels(model, view).map(|levels| levels.in_use())
}

/// Records optimistic UI state for light, brightness and sleep time requests
/// and forwards `setting` to the device worker.
fn apply_setting(model: &mut Model, device: DeviceKey, setting: Setting) -> Effect {
    // Without a saved curve there is nothing to send.
    if equalizer_of_custom(setting).is_some() && !brings_curve_back(model, device, setting) {
        return Effect::None;
    }
    setting_undo::note_change(model, device, setting);
    match setting {
        Setting::Lighting(lighting) => {
            model.pending_lighting.retain(|&(key, _)| key != device);
            model.pending_lighting.push((device, lighting));
            if let Lighting::Static(color) = lighting {
                remember_static_color(model, device, color);
            }
            let before = model.preferences.control_config(device);
            let mut views = model.device_views.iter();
            if views.any(|view| view.key == device && view.control.is_some()) {
                model.preferences.follow_light(device, lighting);
            }
            let config = model.preferences.control_config(device);
            if config != before {
                return Effect::ApplyLight(device, setting, config);
            }
        }
        Setting::Brightness(brightness) => {
            model.pending_brightness.retain(|&(key, _)| key != device);
            model.pending_brightness.push((device, brightness));
        }
        Setting::Sleep(time) => {
            model.pending_sleep.retain(|&(key, _)| key != device);
            model.pending_sleep.push((device, time));
        }
        Setting::ScrollGuard(guard) => {
            model.pending_scroll_guard.retain(|&(key, _)| key != device);
            model.pending_scroll_guard.push((device, guard));
        }
        Setting::Debounce(level) => {
            let mut views = model.device_views.iter();
            let view = views.find(|view| view.key == device);
            // A click on the chosen level.
            if view.and_then(|view| shown_debounce(model, view)) == Some(level) {
                return Effect::None;
            }
            model.pending_debounce.retain(|&(key, _)| key != device);
            model.pending_debounce.push((device, level));
        }
        Setting::StoredLight(light) => {
            model.pending_stored_light.retain(|&(key, _)| key != device);
            model.pending_stored_light.push((device, light));
            change_pending_key_colors(model, device, PendingKeyColors::drop_light);
            if let StoredColor::One(color) = light.color {
                remember_static_color(model, device, color);
            }
        }
        Setting::Headset(setting) => {
            model
                .pending_headset
                .retain(|&(key, pending)| key != device || pending.kind() != setting.kind());
            model.pending_headset.push((device, setting));
        }
        Setting::Dpi(_)
        | Setting::DpiXy { .. }
        | Setting::DpiLevels(_)
        | Setting::PollingRate(_)
        | Setting::LiftOff(_)
        | Setting::Surface(_)
        | Setting::Switches(_) => {}
    }
    Effect::ApplySetting(device, setting)
}

/// Gives `device` the value back that it had before the last change of a simple setting, as
/// one ordinary change that cannot be taken back itself.
fn undo_setting(model: &mut Model, device: DeviceKey) -> Effect {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == device);
    let Some(before) = view.and_then(|view| undoable(model, view)) else {
        return Effect::None;
    };
    let effect = match before {
        Setting::DpiLevels(levels) => request_dpi(model, device, levels),
        _ => apply_setting(model, device, before),
    };
    model.setting_undo = None;
    effect
}

/// Tells whether `setting`, "Custom" of an equalizer, changes what the page of
/// `device` shows, or the headset has only a part of the curve or a changed preset, and one
/// is saved.
fn brings_curve_back(model: &Model, device: DeviceKey, setting: Setting) -> bool {
    let mut views = model.device_views.iter();
    views.find(|view| view.key == device).is_some_and(|view| {
        let asked = asked_of_headset(model, device);
        let Some(equalizer) = equalizer_of_custom(setting) else {
            return false;
        };
        // It reports "Custom" then too, but the curve can be sent.
        let is_other = view.unfinished_curves.contains(&equalizer)
            || view.changed_presets.contains(&equalizer);
        let shown = if is_other {
            asked
        } else {
            headset_page::shown_settings(view, &asked)
        };
        view.custom_curves.contains(&equalizer)
            && !shown.into_iter().any(|it| Setting::Headset(it) == setting)
    })
}

/// Returns the settings asked of the headset `device` that it has not reported yet.
pub(crate) fn asked_of_headset(model: &Model, device: DeviceKey) -> Vec<HeadsetSetting> {
    let pending = model.pending_headset.iter();
    let asked = pending.filter(|(key, _)| *key == device);
    asked.map(|&(_, setting)| setting).collect()
}

/// Asks for the `light` of a keyboard that stores it, unless its page shows it
/// already.
fn choose_light(model: &mut Model, device: DeviceKey, light: StoredLight) -> Effect {
    let mut views = model.device_views.iter();
    let shown = views
        .find(|view| view.key == device)
        .and_then(|view| shown_light(model, view));
    if shown.is_some_and(|shown| !shown.is_changed_by(light)) {
        return Effect::None;
    }
    apply_setting(model, device, Setting::StoredLight(light))
}

/// Gives keys of a keyboard that stores their colors the `colors`, and turns the colors
/// on. Nothing is written if the keys have them already.
pub(crate) fn color_keys(
    model: &mut Model,
    device: DeviceKey,
    colors: BTreeMap<PartId, RgbColor>,
    steps: Option<StepsOf>,
) -> Effect {
    let Some((keys, light)) = changeable_keys(model, device) else {
        return Effect::None;
    };
    let colors = match keys.change(colors) {
        Some(change) => {
            let colors = change.colors.clone();
            let blend = UsedBlend::of(model, device);
            model.selection.remember_stored(change, steps, blend);
            colors
        }
        // Turning dark keys on would only end the light that is shown.
        None if light.has_key_colors() || !keys.has_light() => return Effect::None,
        None => KeyColors::from_iter([]),
    };
    change_key_colors(model, device, colors, Some(light.with_key_colors()))
}

/// Lets the keyboard `device` show the colors that it stores, if it does not yet and
/// there are any.
fn turn_key_colors_on(model: &mut Model, device: DeviceKey) -> Effect {
    match changeable_keys(model, device) {
        Some((keys, light)) if keys.has_light() && !light.has_key_colors() => {
            let light = Some(light.with_key_colors());
            change_key_colors(model, device, KeyColors::from_iter([]), light)
        }
        _ => Effect::None,
    }
}

/// Gives the keys of `device` the colors before the last change that still makes a
/// difference. The light stays as it is.
fn undo_key_colors(model: &mut Model, device: DeviceKey) -> Effect {
    let Some((keys, _)) = changeable_keys(model, device) else {
        return Effect::None;
    };
    let Some((colors, blend)) = model.selection.undo_stored(&keys) else {
        return Effect::None;
    };
    let effect = change_key_colors(model, device, colors, None);
    if blend.restore(model) {
        with_preferences(effect)
    } else {
        effect
    }
}

/// Asks the keyboard `device` for `colors` and shows them until it answers. With
/// `light`, the one that shows them, it turns them on.
fn change_key_colors(
    model: &mut Model,
    device: DeviceKey,
    colors: KeyColors,
    light: Option<StoredLight>,
) -> Effect {
    if light.is_some() {
        // The device worker drops a light that waits, without an answer.
        model.pending_stored_light.retain(|&(key, _)| key != device);
    }
    let pending = &mut model.pending_key_colors;
    if !pending.iter().any(|(key, _)| *key == device) {
        pending.push((device, PendingKeyColors::default()));
    }
    change_pending_key_colors(model, device, |pending| pending.ask(&colors, light));
    Effect::ChangeKeyColors {
        device,
        colors,
        turns_on: light.is_some(),
        saves: false,
    }
}

/// Returns the colors of the keys and the light that the page of `device` shows, if
/// it stores such colors and they can be changed now.
pub(crate) fn changeable_keys(model: &Model, device: DeviceKey) -> Option<(ShownKeys, ShownLight)> {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == device && view.can_change())?;
    Some((shown_keys(model, view)?, shown_light(model, view)?))
}

/// Returns the colors of the keys that the page of `view` shows, once they are read.
pub(crate) fn shown_keys(model: &Model, view: &DeviceView) -> Option<ShownKeys> {
    let layout = stored_light_page::key_colors_layout(view)?;
    let asked = pending_key_colors(model, view.key);
    Some(ShownKeys::new(layout, view.key_colors.as_ref()?, asked))
}

/// Returns the key colors asked of `device` that wait for an answer.
fn pending_key_colors(model: &Model, device: DeviceKey) -> Option<&PendingKeyColors> {
    let mut pending = model.pending_key_colors.iter();
    pending
        .find(|(key, _)| *key == device)
        .map(|(_, pending)| pending)
}

/// Shows the color `slot` of the effect on the picker.
const fn choose_color_slot(model: &mut Model, slot: usize) -> Effect {
    model.color_slot = slot;
    Effect::None
}

/// Follows the user on the picker for the color of `target`: `color` is only shown
/// while the user drags and goes to the device once, unless it has that color.
pub(crate) fn pick_color(
    model: &mut Model,
    target: &ColorTarget,
    color: Picked,
    how: Picking,
) -> Effect {
    // The color is there.
    model.takes_color = None;
    let Some(current) = current_color(model, target) else {
        model.color_pick = None;
        return Effect::None;
    };
    let pick = model.color_pick.take().filter(|pick| pick.is_for(target));
    let mut pick = pick.unwrap_or_else(|| ColorPick::new(target.clone(), current.start));
    let done = pick.follow(current.start, color, how);
    model.color_pick = Some(pick);
    let Some(color) = done.filter(|&color| current.selected != Some(color)) else {
        return Effect::None;
    };
    let steps = (how == Picking::Stepped).then_some(StepsOf::Color);
    let effect = give_color(model, target, color, steps);
    let is_sent = how == Picking::Released && effect != Effect::None;
    if !(is_sent && remember_color(&mut model.preferences.last_colors, color)) {
        return effect;
    }
    with_preferences(effect)
}

/// Returns `effect` so that it also writes the preferences.
pub(crate) fn with_preferences(effect: Effect) -> Effect {
    match effect {
        Effect::None => Effect::SavePreferences,
        Effect::ApplySetting(device, setting) => Effect::SaveAndApply(device, setting),
        Effect::ChangeKeyColors {
            device,
            colors,
            turns_on,
            ..
        } => Effect::ChangeKeyColors {
            device,
            colors,
            turns_on,
            saves: true,
        },
        // A change of what MyGearPanel controls writes the preferences already.
        other => other,
    }
}

/// Gives `target` the `color`; the whole keyboard but the keys with a color of their own.
/// With `steps` it is a step with a key.
pub(crate) fn give_color(
    model: &mut Model,
    target: &ColorTarget,
    color: RgbColor,
    steps: Option<StepsOf>,
) -> Effect {
    let device = target.device;
    match &target.place {
        ColorPlace::Parts(_, parts) => {
            let own = own_keys_of(model, target);
            let change = if !parts.is_empty() {
                ControlChange::Paint(BTreeSet::clone(parts), color)
            } else if own.is_empty() {
                ControlChange::Color(color)
            } else {
                let layout = layout_of(model, target).into_iter();
                let all = layout.flat_map(KeyboardLayout::parts).map(|part| part.id);
                let others = all.filter(|part| !own.contains(part)).collect();
                ControlChange::Paint(others, color)
            };
            let fill = fill_after(model, target, BaseFill::One(color));
            let effect = change_control_by(model, device, &change, steps);
            // Only now, "Undo" keeps what was there before.
            model.last_fills.set(place_of(target), fill);
            effect
        }
        ColorPlace::Effect(_, slot) => {
            let mut effect = model.preferences.control_config(device).effect;
            if let Some(chosen) = effect.colors.get_mut(*slot) {
                *chosen = Some(color);
            }
            change_control_by(model, device, &ControlChange::Effect(effect), steps)
        }
        ColorPlace::Static => {
            let lighting = Lighting::Static(color);
            apply_setting(model, device, Setting::Lighting(lighting))
        }
        ColorPlace::StoredLight => {
            let mut views = model.device_views.iter();
            let view = views.find(|view| view.key == device);
            let light = view.and_then(|view| shown_light(model, view));
            light.map_or(Effect::None, |light| {
                let light = light.with_color(StoredColor::One(color));
                choose_light(model, device, light)
            })
        }
        ColorPlace::Blend(keys, number) => {
            let keys = ColorTarget {
                device,
                place: ColorPlace::clone(keys),
            };
            let gradient = blend_of(model, &keys);
            let steps = steps.map(|_| StepsOf::BlendColor(*number));
            blend_picker::fill_keys(model, &keys, gradient.recolored(*number, color), steps)
        }
        ColorPlace::StoredKeys(picked) => {
            let own = own_keys_of(model, target);
            let fill = fill_after(model, target, BaseFill::One(color));
            let keys = changeable_keys(model, device);
            keys.map_or(Effect::None, |(keys, _)| {
                let colors = keys.one_color(picked, &own, color);
                let effect = color_keys(model, device, colors, steps);
                model.last_fills.set(place_of(target), fill);
                effect
            })
        }
    }
}

/// Returns the color that `target` has now; `None` if it has none that can be
/// changed.
pub(crate) fn current_color(model: &Model, target: &ColorTarget) -> Option<CurrentColor> {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == target.device && view.can_change())?;
    let control = |profile| {
        let is_active = active_profile(model, view.key) == profile;
        is_active.then(|| model.preferences.control_config(view.key))
    };
    match &target.place {
        ColorPlace::Parts(profile, parts) => {
            let layout = view.controlled_layout()?;
            let control = control(*profile)?;
            let own = own_keys_of(model, target);
            Some(keyboard_page::color_of_parts(layout, &control, parts, &own))
        }
        ColorPlace::Effect(profile, slot) => {
            let colors = control(*profile)?.effect.shown_colors();
            colors.get(*slot).copied().map(CurrentColor::one)
        }
        ColorPlace::Static => match shown_lighting(model, view).mode {
            Lighting::Static(color) => Some(CurrentColor::one(color)),
            Lighting::Onboard => None,
        },
        ColorPlace::StoredLight => {
            let last = last_static_color(model, view.key);
            Some(shown_light(model, view)?.current_color(last))
        }
        ColorPlace::Blend(keys, number) => {
            let keys = ColorTarget {
                device: target.device,
                place: ColorPlace::clone(keys),
            };
            current_color(model, &keys)?;
            let gradient = blend_of(model, &keys);
            // The keys may show something else: also the color that it has gives them the
            // blend then.
            gradient
                .stops()
                .get(*number)
                .map(|&(_, start)| CurrentColor {
                    selected: None,
                    start,
                })
        }
        ColorPlace::StoredKeys(picked) => {
            let (keys, light) = changeable_keys(model, view.key)?;
            let last = last_static_color(model, view.key);
            let own = own_keys_of(model, target);
            Some(light.color_of_keys(&keys, picked, &own, last))
        }
    }
}

/// Returns the number of the profile in force of the keyboard `device`.
pub(crate) fn active_profile(model: &Model, device: DeviceKey) -> usize {
    model.preferences.control_profiles(device).active()
}

/// Returns the light that the page of `view` shows, if the keyboard stores one.
pub(crate) fn shown_light(model: &Model, view: &DeviceView) -> Option<ShownLight> {
    let effects = stored_light_page::stored_effects(view)?;
    let light = shown_stored_light(model, view)?;
    Some(ShownLight::new(light, effects))
}

/// Returns the light to display for a keyboard that stores it.
pub(crate) fn shown_stored_light(model: &Model, view: &DeviceView) -> Option<StoredLight> {
    let mut pending = model.pending_stored_light.iter();
    pending_key_colors(model, view.key)
        .and_then(PendingKeyColors::light)
        .or_else(|| {
            let pending = pending.find(|(key, _)| *key == view.key);
            pending.map(|&(_, light)| light)
        })
        .or_else(|| stored_light_page::stored_light(view))
}

/// Returns the last color of the device `key`, or the one to start with.
pub(crate) fn last_static_color(model: &Model, key: DeviceKey) -> RgbColor {
    let mut colors = model.last_static_color.iter();
    colors
        .find(|(device, _)| *device == key)
        .map_or(keyboard_page::DEFAULT_STATIC_COLOR, |&(_, color)| color)
}

/// Remembers `color` as the last static color chosen for `device`.
fn remember_static_color(model: &mut Model, device: DeviceKey, color: RgbColor) {
    model.last_static_color.retain(|&(key, _)| key != device);
    model.last_static_color.push((device, color));
}

/// Returns the lighting state to display for `view`.
pub(crate) fn shown_lighting(model: &Model, view: &DeviceView) -> keyboard_page::LightingState {
    let mode = model
        .pending_lighting
        .iter()
        .find(|&&(key, _)| key == view.key)
        .map(|&(_, lighting)| lighting)
        .or_else(|| keyboard_page::lighting(view))
        .unwrap_or(Lighting::Onboard);
    let color = match mode {
        Lighting::Static(color) => color,
        Lighting::Onboard => last_static_color(model, view.key),
    };
    let brightness = model
        .pending_brightness
        .iter()
        .find(|&&(key, _)| key == view.key)
        .map(|&(_, brightness)| brightness)
        .or_else(|| keyboard_page::brightness(view))
        .unwrap_or(Brightness::FULL);
    keyboard_page::LightingState {
        mode,
        color,
        brightness,
    }
}

/// Remembers `time` as the last one after which `device` slept.
fn remember_sleep(model: &mut Model, device: DeviceKey, time: SleepTime) {
    model.last_sleep.retain(|&(key, _)| key != device);
    model.last_sleep.push((device, time));
}

/// Returns the sleep time to display for `view`, once it is known.
pub(crate) fn shown_sleep(model: &Model, view: &DeviceView) -> Option<SleepState> {
    let find = |times: &[(DeviceKey, SleepTime)]| {
        let mut times = times.iter();
        times
            .find(|(key, _)| *key == view.key)
            .map(|&(_, time)| time)
    };
    let time = find(&model.pending_sleep).or_else(|| keyboard_page::sleep(view))?;
    let last = find(&model.last_sleep).unwrap_or(SleepTime::DEFAULT);
    Some(SleepState { time, last })
}

/// Returns the filter for a single scroll step to display for `view`. The mouse cannot
/// tell it, so without a saved one it is shown off, as in the profiles from the factory.
pub(crate) fn shown_scroll_guard(model: &Model, view: &DeviceView) -> ScrollGuardState {
    let find = |guards: &[(DeviceKey, ScrollGuard)]| {
        let mut guards = guards.iter();
        let found = guards.find(|(key, _)| *key == view.key);
        found.map(|&(_, guard)| guard)
    };
    let guard = find(&model.pending_scroll_guard).or_else(|| mouse_page::scroll_guard(view));
    ScrollGuardState {
        guard: guard.unwrap_or(ScrollGuard::OFF),
        last: find(&model.scroll_guard_times).unwrap_or(ScrollGuard::DEFAULT),
    }
}

/// Returns the debounce level to display for `view`, once it is known.
pub(crate) fn shown_debounce(model: &Model, view: &DeviceView) -> Option<DebounceLevel> {
    let mut asked = model.pending_debounce.iter();
    let asked = asked.find(|(key, _)| *key == view.key);
    asked
        .map(|&(_, level)| level)
        .or_else(|| keyboard_page::debounce(view))
}

/// Shows `picture` as what MyGearPanel drew last on the OLED display.
fn show_oled(model: &mut Model, picture: Option<OledPicture>) -> Effect {
    model.oled_picture = picture;
    Effect::None
}

/// Shows that a file of the settings could not be written.
fn save_failed(model: &mut Model, failure: SaveFailure) -> Effect {
    model.app_problem = Some(AppProblem::NotSaved(failure));
    Effect::None
}

/// Records a failed device action, clearing stale pending values.
fn apply_failed(model: &mut Model, failure: DeviceFailure) -> Effect {
    // A failed change of keys names no setting, but is about none of those that wait
    // either. The change itself went with `Msg::KeyColorsRefused`, `Msg::KeyPairRefused`
    // or `Msg::StoredKeyRefused`.
    if !matches!(
        failure.action,
        FailedAction::ChangeKeyColors | FailedAction::ChangeKeyPair | FailedAction::ChangeStoredKey
    ) {
        drop_asked(model, failure);
        setting_undo::forget_failed(model, failure);
    }
    if !is_link_failure_of_worker(failure) {
        keep_failure(model, failure);
    }
    Effect::None
}

/// Drops what was asked of a device and is not coming after `failure`.
fn drop_asked(model: &mut Model, failure: DeviceFailure) {
    let dpi_failed = matches!(
        failure.setting,
        Some(SettingKind::Dpi | SettingKind::DpiXy | SettingKind::DpiLevels) | None
    );
    if dpi_failed {
        model.pending_dpi.retain(|&(key, ..)| key != failure.device);
    }
    if matches!(failure.setting, Some(SettingKind::Lighting) | None) {
        model
            .pending_lighting
            .retain(|&(key, _)| key != failure.device);
    }
    if matches!(failure.setting, Some(SettingKind::Brightness) | None) {
        model
            .pending_brightness
            .retain(|&(key, _)| key != failure.device);
    }
    if matches!(failure.setting, Some(SettingKind::Sleep) | None) {
        model
            .pending_sleep
            .retain(|&(key, _)| key != failure.device);
    }
    if matches!(failure.setting, Some(SettingKind::ScrollGuard) | None) {
        model
            .pending_scroll_guard
            .retain(|&(key, _)| key != failure.device);
    }
    if matches!(failure.setting, Some(SettingKind::Debounce) | None) {
        model
            .pending_debounce
            .retain(|&(key, _)| key != failure.device);
    }
    if matches!(failure.setting, Some(SettingKind::StoredLight) | None) {
        model
            .pending_stored_light
            .retain(|&(key, _)| key != failure.device);
        change_pending_key_colors(model, failure.device, PendingKeyColors::drop_light);
    }
    model.pending_headset.retain(|&(key, setting)| {
        key != failure.device
            || failure
                .setting
                .is_some_and(|kind| kind != SettingKind::Headset(setting.kind()))
    });
}

/// Keeps `failure` as the last one of its device, in the place of the one before it.
fn keep_failure(model: &mut Model, failure: DeviceFailure) {
    let mut shown = model.failures.iter_mut();
    if let Some(shown) = shown.find(|shown| shown.failure.device == failure.device) {
        shown.failure = failure;
        shown.times = shown.times.wrapping_add(1);
    } else {
        let name = None;
        model.failures.push(ShownFailure {
            failure,
            name,
            times: 0,
        });
    }
    name_failed_devices(model);
}

/// Remembers the full name of each device of the list that is not in `views`, the next list.
fn remember_names_of_leaving(model: &mut Model, views: &[DeviceView]) {
    for (index, view) in model.device_views.iter().enumerate() {
        if views.iter().all(|next| next.key != view.key) {
            let name = full_name(model, index);
            let names = &mut model.names_of_left_devices;
            names.retain(|&(key, _)| key != view.key);
            names.push((view.key, name));
        }
    }
}

/// Gives each failure the name of its device: the one it has in the list, or the one it left
/// with.
fn name_failed_devices(model: &mut Model) {
    let names: Vec<Option<String>> = model
        .failures
        .iter()
        .map(|shown| {
            let mut views = model.device_views.iter();
            let device = shown.failure.device;
            let index = views.position(|view| view.key == device);
            let mut left = model.names_of_left_devices.iter();
            index.map(|index| full_name(model, index)).or_else(|| {
                left.find(|(key, _)| *key == device)
                    .map(|(_, name)| name.clone())
            })
        })
        .collect();
    for (shown, name) in model.failures.iter_mut().zip(names) {
        if name.is_some() {
            shown.name = name;
        }
    }
}

/// Hides the message about `over`, which has worked by now. The reason may differ: the
/// page leaves out some failures, so it can show an earlier one of the same thing.
fn failure_over(model: &mut Model, over: DeviceFailure) -> Effect {
    model
        .failures
        .retain(|shown| !shown.failure.is_same_as(&over));
    Effect::None
}

/// Returns the message about `shown`. It starts with the name of the device once that one
/// has left: then it shows on the pages of the others. Before, it shows on its own page.
pub(crate) fn failure_message(model: &Model, shown: &ShownFailure) -> String {
    let strings = model.strings();
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == shown.failure.device);
    let text = mouse_page::failure_text(shown.failure, view, strings);
    match &shown.name {
        Some(name) if view.is_none() => (strings.failure_of_device)(name, &text),
        _ => text,
    }
}

/// Shows `problem` of a saved file, unless a worse one is shown; `None` hides
/// the message.
fn show_file_problem(model: &mut Model, problem: Option<FileProblem>) -> Effect {
    model.file_problem = problem.and(model.file_problem.max(problem));
    Effect::None
}

/// Applies `change` to the OLED config of `device`; saves and notifies the
/// worker when `change` returns `true`.
fn update_oled(
    model: &mut Model,
    device: DeviceKey,
    change: impl FnOnce(&mut OledConfig) -> bool,
) -> Effect {
    let mut config = model.preferences.oled_config(device);
    if !change(&mut config) {
        return Effect::None;
    }
    model.preferences.set_oled_config(device, config.clone());
    Effect::UpdateOled(device, config)
}

/// Applies `change` to how `device` is controlled; saves and notifies the
/// worker if that changed something.
fn change_control(model: &mut Model, device: DeviceKey, change: &ControlChange) -> Effect {
    change_control_by(model, device, change, None)
}

/// Like [`change_control`]; with `steps` it is a step with a key.
pub(crate) fn change_control_by(
    model: &mut Model,
    device: DeviceKey,
    change: &ControlChange,
    steps: Option<StepsOf>,
) -> Effect {
    if matches!(change, ControlChange::Key(..)) {
        // The next click on the drawing must not change the key again.
        model.key_editor.choose(false);
    }
    let is_choice = matches!(change, ControlChange::Source(_));
    if is_choice {
        model.profile_menu = None;
        model.answered_note.take_if(|note| *note == device);
    }
    let before = model.preferences.control_config(device);
    let mut config = before.clone().with(change.clone());
    // A click on the source that only stands in for a lost choice is a choice.
    let is_new = is_choice && config.source != model.preferences.stored_source(device);
    if config == before && !is_new {
        return Effect::None;
    }
    if !is_choice {
        answer_note(model, device, &mut config.source);
    }
    if config.effect.kind != before.effect.kind {
        close_help_of_lights(model);
        model.color_slot = 0;
    }
    if config.effect.colors != before.effect.colors {
        // It has the color from before; the worker sends the next one.
        model.lights_picture = None;
    }
    let blend = UsedBlend::of(model, device);
    model.selection.remember(&before, change, steps, blend);
    if is_choice {
        model.told_source = Some(device);
    }
    let source = source_in_use(model, device);
    model.preferences.set_control_config(device, config.clone());
    if source_in_use(model, device) != source {
        forget_undo(model, device);
    }
    Effect::UpdateControl(device, config)
}

/// Takes a change of the settings of `device` for the choice of MyGearPanel if its `source`
/// was never chosen: who works with the control wants it.
fn answer_note(model: &mut Model, device: DeviceKey, source: &mut Source) {
    if *source == Source::Unchosen {
        *source = Source::App;
        model.answered_note = Some(device);
    }
}

/// Forgets how to take back the last changes of `device`, whose settings come from elsewhere
/// now.
fn forget_undo(model: &mut Model, device: DeviceKey) {
    model.setting_undo.take_if(|undo| undo.device() == device);
    if is_selected(model, device) {
        model.selection.forget_undo();
    }
}

/// Returns whether the profiles of `device` can be used: it is there, and MyGearPanel can
/// control it, so its page shows them.
fn can_use_profiles(views: &[DeviceView], device: DeviceKey) -> bool {
    views
        .iter()
        .any(|view| view.key == device && view.connection.is_some() && view.control.is_some())
}

/// Does what the user wants with the profiles of `device`; saves and notifies
/// the worker if another one is in force then.
///
/// What was picked on the page and the colors to take back belong to the
/// profile that was left, like a macro that is just being recorded.
fn change_profile(model: &mut Model, device: DeviceKey, msg: ProfileMsg) -> Effect {
    let mut profiles = model.preferences.control_profiles(device);
    let is_selected = is_selected(model, device);
    let is_there = can_use_profiles(&model.device_views, device);
    let is_controlled = source_in_use(model, device) == Source::App;
    // Whatever is done with the profiles ends the menu. What it showed is read before.
    let shown = model.profile_menu.take_if(|(key, _)| *key == device);
    let opens = match msg {
        ProfileMsg::Open(true) => Some(ProfileMenu::List),
        ProfileMsg::AskDelete(true) if profiles.can_delete() => Some(ProfileMenu::AskDelete),
        _ => None,
    };
    if let Some(menu) = opens
        && is_selected
        && is_there
        && is_controlled
    {
        model.profile_menu = Some((device, menu));
        // Never two popups at once.
        model.open_help = None;
        return Effect::None;
    }
    let is_switched = is_controlled
        && match msg {
            ProfileMsg::Choose(index) => profiles.choose(index),
            ProfileMsg::Next => profiles.go_to_next(),
            ProfileMsg::Add => {
                let fill = model.last_fills.get((device, profiles.active())).cloned();
                let is_added = profiles.add();
                if is_added {
                    model.last_fills.set((device, profiles.active()), fill);
                }
                is_added
            }
            ProfileMsg::Open(_) | ProfileMsg::AskDelete(_) => false,
            // Only the answer to the question, about the profile that it named. The
            // lines kept for the profile go with it.
            ProfileMsg::Delete(index) => {
                let is_answer = shown == Some((device, ProfileMenu::AskDelete))
                    && is_there
                    && index == profiles.active();
                let is_deleted = is_answer && model.preferences.delete_control_profile(device);
                if is_deleted {
                    // The profiles after it have other numbers now.
                    model.last_fills.forget(device);
                    profiles = model.preferences.control_profiles(device);
                }
                is_deleted
            }
        };
    if !is_switched {
        return Effect::None;
    }
    if is_selected {
        model.selection = Selection::default();
        model.key_editor = KeyEditor::default();
        forget_color(model);
        close_help_of_lights(model);
    }
    model.setting_undo.take_if(|undo| undo.device() == device);
    if model.recording.is_some_and(|(key, _)| key == device) {
        model.dropped_recording = model.recording;
    }
    let mut config = profiles.current();
    // The key for the next profile is no answer: the note may not have been seen.
    if msg != ProfileMsg::Next {
        answer_note(model, device, &mut config.source);
        profiles.set_current(config.clone());
    }
    model.preferences.set_control_profiles(device, profiles);
    Effect::SwitchProfile(device, config)
}

/// Changes which parts of the selected keyboard are picked, or takes back
/// its last color change.
fn change_drawing(model: &mut Model, msg: &DrawingMsg) -> Effect {
    let Some(view) = model.device_views.get(model.selected_device) else {
        return Effect::None;
    };
    let device = view.key;
    let controlled = view.controlled_layout();
    let Some(layout) = controlled.or_else(|| stored_light_page::key_colors_layout(view)) else {
        return Effect::None;
    };
    if let Some(effect) = color_from_key::click(model, layout, msg) {
        return effect;
    }
    match msg {
        DrawingMsg::Pick(pick) => {
            // A part is picked to give it a color.
            if matches!(pick, MapPick::Part(_) | MapPick::Frame { .. }) {
                model.lights_view = Some(LightsView::Colors);
            }
            model.selection.pick(layout, pick);
        }
        DrawingMsg::PickGroup(group) => {
            model.lights_view = Some(LightsView::Colors);
            model.selection.pick_group(layout, *group);
        }
        DrawingMsg::UndoColor if model.selection.before_clear.is_some() => {
            let blend = model.selection.before_clear.take();
            if blend.is_some_and(|blend| blend.restore(model)) {
                return Effect::SavePreferences;
            }
        }
        DrawingMsg::UndoColor if controlled.is_none() => return undo_key_colors(model, device),
        DrawingMsg::UndoColor => {
            let config = model.preferences.control_config(device);
            if let Some((config, blend)) = model.selection.undo(&config) {
                blend.restore(model);
                model.preferences.set_control_config(device, config.clone());
                return Effect::UpdateControl(device, config);
            }
        }
    }
    Effect::None
}

/// Changes which key of the selected keyboard is being changed, or gives it
/// the key it shall press.
fn change_keys(model: &mut Model, msg: &KeysMsg) -> Effect {
    if let KeysMsg::OpenPair(keys) = msg {
        return open_pair(model, *keys);
    }
    let Some(view) = model.device_views.get(model.selected_device) else {
        return Effect::None;
    };
    let device = view.key;
    let (stored, controlled) = (stored_keys_of(view), view.controlled_layout());
    let Some(layout) = stored.map(|(_, layout)| layout).or(controlled) else {
        return Effect::None;
    };
    if stored.is_some() {
        return change_stored_keys(model, device, layout, msg);
    }
    let pick = match msg {
        KeysMsg::ShowLayer(layer) => {
            model.key_editor.show_layer(*layer);
            return Effect::None;
        }
        KeysMsg::Choose(is_choosing) => {
            model.key_editor.choose(*is_choosing);
            return Effect::None;
        }
        KeysMsg::Open(kind) => {
            model.key_editor.open(*kind);
            return Effect::None;
        }
        KeysMsg::ShowPressing(is_pressing) => {
            model.key_editor.show_pressing(*is_pressing);
            return Effect::None;
        }
        KeysMsg::Record
        | KeysMsg::Play
        | KeysMsg::PickPress(_)
        | KeysMsg::ChangePress(_)
        | KeysMsg::SetMode(_)
        | KeysMsg::SetPauses(_) => {
            let part = macro_to_change(model, device, layout);
            return part.map_or(Effect::None, |part| change_macro(model, device, part, msg));
        }
        // It stores no pairs and no macros.
        KeysMsg::OpenPair(_)
        | KeysMsg::SaveMacro
        | KeysMsg::FinishMacros
        | KeysMsg::AskRemoveMacros(_)
        | KeysMsg::RemoveAllMacros
        | KeysMsg::ReadMacrosAgain => return Effect::None,
        KeysMsg::StopRecording => return Effect::StopRecording,
        KeysMsg::Pick(pick) => pick,
    };
    // What Windows takes for one key is one key here, such as the two Enter keys.
    let key_of = |part| code_of(part).and_then(usage_of_code);
    let Some((part, key)) = model.key_editor.pick(layout, pick, key_of) else {
        return Effect::None;
    };
    let before = model.preferences.control_config(device);
    let modifiers = match before.action_of(layout, part) {
        // The modifiers were chosen for the shortcut, not for its key.
        Some(KeyAction::Press { modifiers, .. }) => modifiers,
        _ => Modifiers::NONE,
    };
    let change = ControlChange::Key(part, Some(KeyAction::Press { modifiers, key }));
    change_control(model, device, &change)
}

/// Does what the user wants on the tab with the keys that the keyboard `device` stores.
fn change_stored_keys(
    model: &mut Model,
    device: DeviceKey,
    layout: &'static KeyboardLayout,
    msg: &KeysMsg,
) -> Effect {
    // Only its own buttons answer the question.
    if !matches!(msg, KeysMsg::RemoveAllMacros) {
        model.asks_remove_macros = false;
    }
    match msg {
        KeysMsg::Pick(pick) => return pick_stored_key(model, device, layout, pick),
        KeysMsg::Open(kind) => model.key_editor.open(*kind),
        KeysMsg::ShowLayer(layer) => model.key_editor.show_layer(*layer),
        KeysMsg::ShowPressing(is_pressing) => model.key_editor.show_pressing(*is_pressing),
        KeysMsg::Choose(is_choosing) => model.key_editor.choose(*is_choosing),
        _ => return macro_drafts::change(model, msg),
    }
    Effect::None
}

/// Changes which stored key of the keyboard `device` is being changed, or gives it the key
/// it shall press.
fn pick_stored_key(
    model: &mut Model,
    device: DeviceKey,
    layout: &'static KeyboardLayout,
    pick: &MapPick,
) -> Effect {
    let key_of = |part| usage_of(layout, part);
    let layer = model.key_editor.layer();
    let before = model.key_editor.part();
    let Some((part, key)) = model.key_editor.pick(layout, pick, key_of) else {
        if model.key_editor.part() != before && macro_drafts::has_draft(model, layer) {
            // The user goes on where they left it.
            model.key_editor.open(ActionKind::Macro);
        }
        return Effect::None;
    };
    let view = model.device_views.get(model.selected_device);
    let Some(works) = view.and_then(|view| shown_works(model, view, layer)) else {
        return Effect::None;
    };
    let change = KeyChange {
        layer,
        part,
        seen: works.stored(part),
        wanted: Some(press_with(&works, part, key)),
    };
    let effect = change_stored_key(model, device, change);
    if effect == Effect::None {
        // It types that already. Its modifiers can still be chosen.
        model.key_editor.open(ActionKind::Press);
    }
    effect
}

/// Asks the keyboard `device` for a `change` of what one key does, and shows it at once.
fn change_stored_key(model: &mut Model, device: DeviceKey, change: KeyChange) -> Effect {
    if is_selected(model, device) {
        // The next click on the drawing must not change the key again.
        model.key_editor.choose(false);
    }
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == device && can_change_keys(model, view));
    let works = view.and_then(|view| shown_works(model, view, change.layer));
    let wanted = works.and_then(|works| works.change(change.part, change.wanted));
    // The user chose it in place of what the page showed, and of nothing else.
    let Some(change) = wanted.filter(|wanted| wanted.seen == change.seen) else {
        return Effect::None;
    };
    let key = MacroKey {
        device,
        layer: change.layer,
        part: change.part,
    };
    macro_drafts::put_aside(model, key);
    model.asked_keys.ask(device, change);
    Effect::ChangeStoredKey(device, change)
}

/// Forgets what the user has asked of the macros in `device`: it is over.
fn macro_task_over(model: &mut Model, device: DeviceKey) -> Effect {
    model.asked_macros.retain(|(of, _)| *of != device);
    Effect::None
}

/// Forgets that `device` was asked for this `change`, which it stores now.
fn stored_key_taken(model: &mut Model, device: DeviceKey, change: KeyChange) -> Effect {
    model.asked_keys.answered(device, change);
    Effect::None
}

/// Forgets the refused `change`, so the page shows again what the key does.
fn stored_key_refused(model: &mut Model, device: DeviceKey, change: KeyChange) -> Effect {
    model.asked_keys.answered(device, change);
    if is_selected(model, device) {
        model.key_editor.choose(false);
    }
    Effect::None
}

/// Returns what the keys of `view` do on `layer` as its page shows it, once it is read.
pub(crate) fn shown_works(model: &Model, view: &DeviceView, layer: KeyLayer) -> Option<ShownWorks> {
    let (_, layout) = stored_keys_of(view)?;
    let stored = view.stored_keys.get(&layer)?;
    let asked = model.asked_keys.of(view.key);
    Some(ShownWorks::new(layout, layer, stored, asked))
}

/// Returns the layer that is not `layer`.
pub(crate) const fn other_layer(layer: KeyLayer) -> KeyLayer {
    match layer {
        KeyLayer::Plain => KeyLayer::WithFn,
        KeyLayer::WithFn => KeyLayer::Plain,
    }
}

/// Opens `tab` of the selected device, if it has that.
fn open_device_tab(model: &mut Model, tab: DeviceTab) -> Effect {
    let view = model.device_views.get(model.selected_device);
    let tabs = view.map_or_default(tabs_of);
    match tabs.iter().position(|&it| it == tab) {
        Some(index) => select_tab(model, index),
        None => Effect::None,
    }
}

/// Shows the pair of `keys` on its tab.
fn open_pair(model: &mut Model, keys: [PartId; 2]) -> Effect {
    let effect = open_device_tab(model, DeviceTab::SnapTap);
    model.pair_pick.show(keys);
    effect
}

/// Shows what the key `part` does by itself on the tab with the keys.
fn open_key(model: &mut Model, part: PartId) -> Effect {
    let effect = open_device_tab(model, DeviceTab::Keys);
    let view = model.device_views.get(model.selected_device);
    if let Some((_, layout)) = view.and_then(stored_keys_of) {
        model.key_editor.show_key(layout, KeyLayer::Plain, part);
    }
    effect
}

/// Changes which pair of keys of the selected keyboard is shown, or what is picked for a
/// new one.
fn pick_pair(model: &mut Model, msg: &PairsMsg) -> Effect {
    if let PairsMsg::OpenKey(part) = msg {
        return open_key(model, *part);
    }
    let Some(view) = model.device_views.get(model.selected_device) else {
        return Effect::None;
    };
    let (Some(layout), Some(pairs)) = (
        snap_tap_page::pairs_layout(view),
        shown_key_pairs(model, view),
    ) else {
        return Effect::None;
    };
    let shown = model.pair_pick.shown_in(&pairs);
    model.both_arrive = None;
    match msg {
        PairsMsg::Pick(pick) => model.pair_pick.pick(layout, &pairs, pick),
        PairsMsg::New => model.pair_pick.start(&pairs),
        PairsMsg::GiveUp => model.pair_pick.give_up(),
        PairsMsg::PickPair(keys) => model.pair_pick.show(*keys),
        PairsMsg::BothArrive => {
            let pair = shown.and_then(ShownPair::stored);
            model.both_arrive = pair.map(|pair| (view.key, pair));
        }
        PairsMsg::OpenKey(_) => {}
    }
    Effect::None
}

/// Drops the hint about a pair of `device`, which knows better, and lets keys that are down
/// now give no new one.
fn pairs_switched(model: &mut Model, device: DeviceKey) -> Effect {
    model.pairs_switched += 1;
    model
        .both_arrive
        .take_if(|(keyboard, _)| *keyboard == device);
    Effect::None
}

/// Asks the keyboard `device` for a `change` of its pairs of keys, and shows it at
/// once. A pair that is chosen, also again, plays its example.
fn change_key_pair(model: &mut Model, device: DeviceKey, change: PairChange) -> Effect {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == device && can_change_keys(model, view));
    let Some(pairs) = view.and_then(|view| shown_key_pairs(model, view)) else {
        return Effect::None;
    };
    model.both_arrive = None;
    if let PairChange::Set(pair) = change
        && is_selected(model, device)
    {
        model.pair_pick.show(change.keys());
        let number = next_replay(model);
        model.macro_replay = None;
        model.pair_example = Some(PairReplay {
            number,
            device,
            pair,
        });
    }
    if pairs.has_already(change) {
        return Effect::None;
    }
    model.asked_keys.ask(device, change);
    Effect::ChangeKeyPair(device, change)
}

/// Returns the pairs of keys that the page of `view` shows, once they are read.
pub(crate) fn shown_key_pairs(model: &Model, view: &DeviceView) -> Option<ShownPairs> {
    let most = view.capabilities.key_pairs?;
    let asked = model.asked_keys.of(view.key);
    Some(ShownPairs::new(view.key_pairs.as_ref()?, most, asked))
}

/// Returns the picked key of `device` if it plays a macro and none is being recorded: the
/// end of that is still to come.
fn macro_to_change(
    model: &Model,
    device: DeviceKey,
    layout: &'static KeyboardLayout,
) -> Option<PartId> {
    let config = control_in_use(model, device);
    let part = model.key_editor.part()?;
    let plays = config.source == Source::App
        && config.action_of(layout, part) == Some(KeyAction::Macro(()));
    (plays && model.recording.is_none()).then_some(part)
}

/// Does what the user wants with the macro of `part` of `device`.
fn change_macro(model: &mut Model, device: DeviceKey, part: PartId, msg: &KeysMsg) -> Effect {
    let change = match msg {
        KeysMsg::Record => {
            model.key_editor.pick_press(None);
            model.recording = Some((device, part));
            return Effect::StartRecording(device, part);
        }
        KeysMsg::Play => {
            replay_macro(model, device, part);
            return Effect::None;
        }
        KeysMsg::PickPress(press) => {
            model.key_editor.pick_press(*press);
            return Effect::None;
        }
        KeysMsg::ChangePress(change) => {
            let Some(press) = model.key_editor.press() else {
                return Effect::None;
            };
            if *change == PressChange::Remove {
                // The next one gets its number; after the last one there is only the one
                // before.
                let config = model.preferences.control_config(device);
                let played = config.macros.get(&part);
                let left = played.map_or(0, |played| played.presses().len().saturating_sub(1));
                let last = left.checked_sub(1);
                model
                    .key_editor
                    .pick_press(last.map(|last| press.min(last)));
            }
            ControlChange::MacroPress(part, press, *change)
        }
        KeysMsg::SetMode(mode) => ControlChange::MacroMode(part, *mode),
        KeysMsg::SetPauses(pauses) => ControlChange::MacroPauses(part, *pauses),
        _ => return Effect::None,
    };
    change_control(model, device, &change)
}

/// Shows on the page what the macro of `part` of `device` does, from its start.
fn replay_macro(model: &mut Model, device: DeviceKey, part: PartId) {
    let mut control = model.preferences.control_config(device);
    let Some(played) = control.macros.remove(&part) else {
        return;
    };
    let number = next_replay(model);
    model.pair_example = None;
    model.macro_replay = Some(MacroReplay {
        number,
        device,
        layer: KeyLayer::Plain,
        part,
        played,
    });
}

/// Returns a number that no replay on any page had before. Whoever takes it drops the
/// last replay of the other kind: only the last one is known to be over.
pub(crate) fn next_replay(model: &Model) -> u64 {
    let of_macro = model.macro_replay.as_ref().map(|last| last.number);
    let of_pair = model.pair_example.map(|last| last.number);
    of_macro.max(of_pair).unwrap_or_default() + 1
}

/// Keeps the macro `recorded` for `part` of `device`, unless no key was
/// pressed or it was for another profile.
fn macro_recorded(model: &mut Model, device: DeviceKey, part: PartId, recorded: Macro) -> Effect {
    model.recording.take_if(|asked| *asked == (device, part));
    let dropped = model
        .dropped_recording
        .take_if(|asked| *asked == (device, part));
    if recorded.is_empty() || dropped.is_some() {
        return Effect::None;
    }
    if is_selected(model, device) && model.key_editor.part() == Some(part) {
        // It was picked in the macro from before.
        model.key_editor.pick_press(None);
    }
    change_control(model, device, &ControlChange::MacroKeys(part, recorded))
}

/// Shows one slider per axis, or one for both; going back to one slider
/// sets Y to X, so the mouse matches the screen.
fn set_separate_xy(model: &mut Model, device: DeviceKey, separate: bool) -> Effect {
    setting_undo::end_step(model);
    model.separate_xy.retain(|key| *key != device);
    if separate {
        model.separate_xy.push(device);
        return Effect::None;
    }
    let Some(levels) = levels_of(model, device) else {
        return Effect::None;
    };
    let (x, y) = levels.in_use();
    if x == y {
        Effect::None
    } else {
        request_dpi_step(model, device, levels.change(x, x))
    }
}

/// Returns the tab that is open on the page of the selected device.
pub(crate) fn open_tab(model: &Model) -> Option<DeviceTab> {
    let view = model.device_views.get(model.selected_device)?;
    tabs_of(view).get(model.selected_tab).copied()
}

fn selected_device_tab_count(model: &Model) -> usize {
    model
        .device_views
        .get(model.selected_device)
        .map_or(0, |view| tabs_of(view).len())
}

/// Returns whether `device` is one that MyGearPanel leaves alone when in doubt: a keyboard that
/// it can control, and not a mouse.
fn is_cautious_with(model: &Model, device: DeviceKey) -> bool {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == device);
    view.is_none_or(|view| view.control.is_some())
}

/// Returns where the settings of `device` come from, as the user chose it. Only for a keyboard a
/// choice that may be lost counts as its memory.
fn chosen_source(model: &Model, device: DeviceKey) -> Source {
    if is_cautious_with(model, device) {
        model.preferences.control_source(device)
    } else {
        model.preferences.stored_source(device)
    }
}

/// Returns where the settings of `device` come from now. Only a keyboard waits for the
/// application of its vendor while the user never chose.
pub(crate) fn source_in_use(model: &Model, device: DeviceKey) -> Source {
    let waits = is_cautious_with(model, device);
    let mut apps = model.running_vendor_apps.iter();
    let is_running = apps.any(|app| app.vendor_id() == device.vendor_id());
    chosen_source(model, device).in_use(waits && is_running)
}

/// Returns the choices in force for the keyboard `device`, with who controls it now as their
/// source. Only for showing them: what is saved is the choice of the user.
pub(crate) fn control_in_use(model: &Model, device: DeviceKey) -> ControlConfig {
    ControlConfig {
        source: source_in_use(model, device),
        ..model.preferences.control_config(device)
    }
}

/// Returns whether the worker leaves `view` alone because its vendor
/// application runs.
pub(crate) fn is_left_alone(model: &Model, view: &DeviceView) -> bool {
    model
        .running_vendor_apps
        .iter()
        .any(|app| app.leaves_device_alone() && app.vendor_id() == view.info.vendor_id)
}

/// Returns whether `view` is away because the worker leaves it alone. It may work all the
/// same, so "not connected" would be wrong.
pub(crate) fn is_in_use(model: &Model, view: &DeviceView) -> bool {
    view.keeps_settings && view.connection.is_none() && is_left_alone(model, view)
}

/// Returns the line about how `view` is and how full its battery is: `otherwise`, or the
/// same with what keeps the device away in place of its connection.
pub(crate) fn device_line(
    model: &Model,
    view: &DeviceView,
    otherwise: fn(&DeviceView, &Strings) -> String,
) -> String {
    let strings = model.strings();
    if is_in_use(model, view) {
        mouse_page::with_battery(strings.in_use, view, strings)
    } else {
        otherwise(view, strings)
    }
}

/// Tells whether the battery of `view` is at the level the user chose as low, or below.
/// While the device is not connected or charges, that needs no attention.
pub(crate) fn has_low_battery(model: &Model, view: &DeviceView) -> bool {
    let low_at = model.preferences.low_battery(view.key);
    view.connection.is_some()
        && view
            .battery
            .is_some_and(|battery| is_low(battery.percent, battery.charging, low_at))
}

/// Returns the failure the app tells of for `device`: of a change the user asked for, also
/// of saving it into the device, or of reading, restoring or taking control, unless the
/// device was then only asleep or silent. Whoever wants to know whether a device has one
/// asks here.
fn failure_of(model: &Model, device: DeviceKey) -> Option<DeviceFailure> {
    let mut failures = model.failures.iter().map(|shown| shown.failure);
    failures.find(|failure| failure.device == device)
}

/// Returns the line below the name of the device at `index` in the bar: one short text for
/// what counts most now. Nothing else decides it. The [hint](bar_hint) has all of it.
fn bar_state(model: &Model, index: usize) -> BarState {
    let strings = model.strings();
    let Some(view) = model.device_views.get(index) else {
        // Without a report of the worker (a screenshot), the IDs.
        let ids = model.devices.get(index).map(|device| device.ids.as_str());
        return BarState::new(ids.unwrap_or_default());
    };
    let state = match (view.connection, view.battery) {
        _ if is_in_use(model, view) => BarState::new(strings.bar_in_use),
        (None, _) if view.restarts => BarState::new(strings.bar_restarting),
        (None, _) => BarState::new(strings.bar_offline),
        // The failure is kept while the device is away, and said again once it is back.
        _ if failure_of(model, view.key).is_some() => {
            let state = BarState::new(strings.bar_error).tone(BarTone::Danger);
            if has_low_battery(model, view) {
                state.warning_sign_before(Glyph::BATTERY_LOW)
            } else {
                state
            }
        }
        (Some(_), Some(battery)) => {
            let state = BarState::new((strings.battery_level)(battery.percent, false));
            if has_low_battery(model, view) {
                state.tone(BarTone::Warning).sign(Glyph::BATTERY_LOW)
            } else if battery.charging {
                state.sign(Glyph::CHARGING)
            } else {
                state
            }
        }
        (Some(Connection::Wired), None) => BarState::new(strings.connection_cable),
        (Some(Connection::Wireless), None) => BarState::new(strings.bar_wireless),
        (Some(Connection::Bluetooth), None) => BarState::new(strings.connection_bluetooth),
    };
    if headset_page::is_mic_muted(view) {
        state.warning_sign(Glyph::MIC_OFF)
    } else {
        state
    }
}

/// Returns what the bar has no room for about the device at `index`: its whole name, its
/// connection and battery, then a line for everything that needs attention.
fn bar_hint(model: &Model, index: usize) -> String {
    let mut lines = vec![full_name(model, index)];
    lines.extend(bar_state_lines(model, index));
    lines.join("\n")
}

/// Returns the lines of [`bar_hint`] below the name: what the bar shows of the state of the
/// device at `index` as a sign or not at all.
fn bar_state_lines(model: &Model, index: usize) -> Vec<String> {
    let strings = model.strings();
    let mut lines = Vec::new();
    if let Some(view) = model.device_views.get(index) {
        lines.push(device_line(model, view, mouse_page::state_line));
        lines.extend(
            failure_of(model, view.key)
                .map(|failure| mouse_page::failure_text(failure, Some(view), strings)),
        );
        if has_low_battery(model, view) {
            lines.push(strings.low_battery_title.to_owned());
        }
        if headset_page::is_mic_muted(view) {
            lines.push(strings.microphone_is_muted.to_owned());
        }
    } else if let Some(device) = model.devices.get(index) {
        lines.push(device.ids.clone());
    }
    lines
}

/// Returns [`bar_state_lines`] as a screen reader is told.
pub(crate) fn told_state_lines(model: &Model, index: usize) -> String {
    let lines = bar_state_lines(model, index).join("\n");
    match model.device_views.get(index) {
        Some(view) => mouse_page::told_state(&lines, view, model.strings()),
        None => lines,
    }
}

/// Returns the picture of a device of `kind` in the bar.
const fn device_picture(kind: DeviceKind) -> DevicePicture {
    DevicePicture::new(match kind {
        DeviceKind::Mouse => PictureKind::Mouse,
        DeviceKind::Keyboard => PictureKind::Keyboard,
        DeviceKind::Headset => PictureKind::Headset,
    })
}

/// Returns the name of a device in the bar: the short one of its model, or else its kind.
fn bar_name(model: &Model, index: usize, device: &DeviceSummary) -> &'static str {
    let strings = model.strings();
    let view = model.device_views.get(index);
    view.and_then(|view| view.short_name)
        .unwrap_or(match device.kind {
            DeviceKind::Mouse => strings.mouse,
            DeviceKind::Keyboard => strings.keyboard,
            DeviceKind::Headset => strings.headset,
        })
}

/// Returns the number of the device at `index` among those with the same name in the bar, in
/// their order there; `None` if no other one has it.
pub(crate) fn bar_number(model: &Model, index: usize) -> Option<usize> {
    let name = |(index, device)| bar_name(model, index, device);
    let own = name((index, model.devices.get(index)?));
    let devices = model.devices.iter().enumerate();
    let same = devices.filter(|&device| name(device) == own);
    let (before, all) = same.fold((0, 0), |(before, all), (other, _)| {
        (before + usize::from(other < index), all + 1)
    });
    (all > 1).then_some(before + 1)
}

/// Returns the whole name of the device at `index`, with the number that it has in the bar.
pub(crate) fn full_name(model: &Model, index: usize) -> String {
    let device = model.devices.get(index);
    let name = device.map_or("", |device| device.name.as_str());
    bar_number(model, index).map_or_else(|| name.to_owned(), |number| format!("{name} ({number})"))
}

/// Returns the name of the device at `index` as in the bar, with its state beside it.
pub(crate) fn bar_line(model: &Model, index: usize) -> DeviceLine {
    let device = model.devices.get(index);
    let name = device.map_or("", |device| bar_name(model, index, device));
    let line = DeviceLine::new(name, bar_state(model, index));
    match bar_number(model, index) {
        Some(number) => line.number(number),
        None => line,
    }
}

/// Returns the item of the device at `index` in the bar.
fn device_item(model: &Model, index: usize, device: &DeviceSummary) -> Element<Msg> {
    let mut item = NavItem::device(device_picture(device.kind), bar_name(model, index, device));
    if let Some(number) = bar_number(model, index) {
        item = item.number(number);
    }
    let is_selected = model.page == Page::Main && index == model.selected_device;
    let item = item
        .state(bar_state(model, index))
        .selected(is_selected)
        .hint(bar_hint(model, index))
        .on_click(Msg::SelectDevice(index));
    let item = Element::from(item).told_value(told_state_lines(model, index));
    // Two devices can have the same name.
    let item = item.key(&device.ids);
    // A page keeps one element in view. That is another one while a key is chosen on the drawing
    // and while the result of a test is new.
    let has_result = model.key_test.as_ref();
    let has_result = has_result.is_some_and(KeyTest::has_new_result);
    if is_selected && !model.key_editor.is_choosing() && !has_result {
        item.kept_in_view()
    } else {
        item
    }
}

/// Returns the bar with the page of all devices, the devices, and Settings below them.
fn sidebar(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    // Without devices their page says so too.
    let is_desk =
        model.page == Page::Home || (model.page == Page::Main && model.devices.is_empty());
    let desk = NavItem::glyph(Glyph::HOME, strings.desk)
        .selected(is_desk)
        .on_click(Msg::ShowPage(Page::Home));
    let mut desk = Element::from(desk);
    if is_desk {
        desk = desk.kept_in_view();
    }
    let devices = model.devices.iter().enumerate();
    let devices = devices.map(|(index, device)| device_item(model, index, device));
    let items = std::iter::once(desk).chain(devices).collect();
    let settings = NavItem::glyph(Glyph::SETTINGS, strings.settings)
        .selected(model.page == Page::Settings)
        .on_click(Msg::ShowPage(Page::Settings));
    Sidebar::new(items, settings).into()
}

/// Returns `sections` as what scrolls below the head of a page beside the bar with the
/// devices. A device has a page of its own ([`device_page::view`]).
fn scrolled(model: &Model, sections: Element<Msg>) -> Element<Msg> {
    // The page begins right below the head; only its end has a margin.
    let end = Element::column(Vec::new()).padding(Space::None, Space::Xs);
    // The margin scrolls too, so the mouse wheel works all over the content.
    Element::column(vec![sections, end])
        .width(Length::Fill)
        .scrollable()
        .scroll_name(shown_on_page(model))
}

/// Returns the window with `page` beside the bar with the devices.
fn beside_bar(model: &Model, page: Element<Msg>) -> Element<Msg> {
    Element::row(vec![sidebar(model), page.key(model.page)]).align(Align::Stretch)
}

/// Returns what the page shows: the page and, on that of a device, the device, its open tab
/// and there the picked key and its layer, or the test of the keys or its result. Something
/// else opens at its top.
pub(crate) fn shown_on_page(model: &Model) -> impl Hash + use<> {
    let is_device = model.page == Page::Main;
    let view = model.device_views.get(model.selected_device);
    let device = view.filter(|_| is_device).map(|view| view.key);
    let tab = open_tab(model).filter(|_| is_device);
    let editor = &model.key_editor;
    let key = (tab == Some(DeviceTab::Keys)).then(|| (editor.layer(), editor.part()));
    let test = model.key_test.as_ref().map(KeyTest::is_over);
    (model.page, device, tab, key, test)
}

/// Returns the messages about the running applications of vendors that concern the selected
/// device. The page with all devices names those that may overwrite what is changed there; the
/// devices of the others are left alone, and their states say so. There is no text for an
/// application that keeps every keyboard waiting that it concerns
/// ([`device_page::held_back_by`]).
pub(crate) fn vendor_app_texts(model: &Model) -> Vec<(VendorApp, Option<&'static str>)> {
    let strings = model.strings();
    let mut texts = Vec::new();
    let selected = model.device_views.get(model.selected_device);
    for &app in &model.running_vendor_apps {
        let concerns = |view: Option<&DeviceView>| match app {
            VendorApp::LogitechGHub => {
                let is_logitech = |view: &DeviceView| view.info.vendor_id == app.vendor_id();
                // A headset is listed also when G HUB keeps the mouse away.
                view.is_none_or(|view| {
                    is_logitech(view)
                        || (view.info.kind == DeviceKind::Headset
                            && !model.device_views.iter().any(is_logitech))
                })
            }
            VendorApp::SteelSeriesGg => view.is_some_and(|view| {
                view.info.vendor_id == app.vendor_id() && view.info.kind == DeviceKind::Keyboard
            }),
            VendorApp::TurtleBeachSwarm | VendorApp::CorsairIcue => {
                view.is_some_and(|view| view.info.vendor_id == app.vendor_id())
            }
        };
        let waits = |view: &DeviceView| device_page::held_back_by(model, view) == Some(app);
        let (show, is_held) = if device_page::shows_all_devices(model) {
            let views = model.device_views.iter();
            let mut views = views.filter(|view| concerns(Some(view))).peekable();
            let show = !app.leaves_device_alone() && views.peek().is_some();
            (show, views.all(waits))
        } else {
            (concerns(selected), selected.is_some_and(waits))
        };
        if show {
            let text = match app {
                VendorApp::LogitechGHub => strings.g_hub_running,
                VendorApp::SteelSeriesGg => strings.steelseries_gg_running,
                VendorApp::TurtleBeachSwarm => strings.turtle_beach_swarm_running,
                VendorApp::CorsairIcue => strings.icue_running,
            };
            texts.push((app, (!is_held).then_some(text)));
        }
    }
    texts
}

/// Returns the page that says that there is no device.
fn no_devices_page(model: &Model) -> Element<Msg> {
    let mut parts = device_page::banners(model, Element::from);
    parts.push(empty_devices(model));
    let sections = Element::column(parts)
        .spacing(Space::M)
        .height(Length::Fill);
    let page = scrolled(model, sections)
        .spacing(Space::L)
        .padding(Space::M, Space::None)
        .under_head(PageHead::new(model.strings().desk).into());
    beside_bar(model, page)
}

/// Returns the page of the selected device.
fn main_page(model: &Model) -> Element<Msg> {
    let Some(device) = model.devices.get(model.selected_device) else {
        return no_devices_page(model);
    };
    let page = beside_bar(model, device_page::view(model, device));
    let is_choosing = model.pair_pick.new_pair().is_some();
    if model.takes_color.is_some() {
        return page.on_escape(Msg::TakeColor(None));
    }
    if is_choosing && open_tab(model) == Some(DeviceTab::SnapTap) {
        return page.on_escape(Msg::Pairs(PairsMsg::GiveUp));
    }
    page
}

/// Returns what the page shows of the lights of the selected keyboard, which
/// `control` is for.
pub(crate) fn controlled_lights<'a>(
    model: &'a Model,
    control: &'a ControlConfig,
) -> ControlledLights<'a> {
    let presses = match &model.lights_picture {
        Some(picture) => Presses::Real(picture),
        None if model.pressed_effect.is_some() => Presses::Over,
        None => Presses::Samples,
    };
    let shown = model.device_views.get(model.selected_device);
    let states = model
        .indicators
        .filter(|(key, _)| shown.is_some_and(|view| view.key == *key))
        .map(|(_, states)| states);
    let has_edge = shown
        .and_then(|view| view.layout)
        .is_some_and(crate::effects::has_edge_lights);
    ControlledLights {
        control,
        selection: &model.selection,
        shown: model.lights_view,
        presses,
        states: states.unwrap_or_default(),
        slot: model.color_slot,
        profile: shown.map_or(0, |view| active_profile(model, view.key)),
        has_edge,
    }
}

/// Returns the settings page: language, running in the background, update
/// check, app information and the log folder.
fn settings_page(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    let language = Group::new()
        .title(strings.language)
        .child(language_picker(model.language));
    let close_to_tray = model.preferences.close_to_tray;
    let start_with_windows = model.preferences.start_with_windows;
    let mut background = Group::new().title(strings.background).child(
        Switch::new(strings.close_to_tray, close_to_tray)
            .on_toggle(Msg::SetCloseToTray(!close_to_tray)),
    );
    if close_to_tray {
        background = background.child(Label::new(strings.close_to_tray_hint).role(TextRole::Muted));
    }
    if !model.portable {
        background = background.child(
            Switch::new(strings.start_with_windows, start_with_windows)
                .on_toggle(Msg::SetStartWithWindows(!start_with_windows)),
        );
        if start_with_windows && model.start_blocked {
            background = background
                .child(warning(strings.start_blocked))
                // In a row, so the button keeps the width of its label.
                .child(Element::row(vec![
                    Button::secondary(strings.open_startup_apps)
                        .on_click(Msg::OpenLink(Link::StartupApps))
                        .into(),
                ]));
        }
    }
    let about = Group::new()
        .title(strings.about)
        .child(Label::new(format!("{APP_NAME} {VERSION}")))
        .child(Label::new(strings.about_description).role(TextRole::Muted))
        // In a row, so the button keeps the width of its label.
        .child(Element::row(vec![
            Button::secondary(strings.open_log_folder)
                .on_click(Msg::OpenLogFolder)
                .into(),
        ]));
    let groups = Groups::new(vec![
        // Not by its title, which changes with the language just picked.
        Element::from(language).key("language"),
        background.into(),
        updates_group(model),
        about.into(),
    ]);
    let sections = Element::from(groups).max_width_from_theme(|theme| {
        theme.metrics.settings_width - theme.spacing.m - theme.spacing.xl
    });
    // 4 above the groups and 24 below them.
    let page = scrolled(model, sections)
        .spacing(Space::M)
        .padding(Space::M, Space::Xs)
        .content_width(|theme| theme.metrics.settings_width - 2.0 * theme.spacing.m)
        .content_at_start(|theme| theme.metrics.settings_start_up_to)
        .under_head(PageHead::new(strings.settings).into());
    beside_bar(model, page).on_escape(Msg::ShowPage(model.page_before_settings))
}

/// Returns what the page without a device says: a plug, what to do and the list of devices,
/// or that the search runs. Both take the same place, so nothing moves when the search ends.
fn empty_devices(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    let line = |text: &str, role| Label::new(text).role(role).align(TextAlign::Center);
    let block = |title, rest: Vec<Element<Msg>>| {
        let top = [PlugPicture.into(), line(title, TextRole::PageTitle).into()];
        Element::column(top.into_iter().chain(rest).collect())
            .spacing(Space::S)
            .align(Align::Center)
    };
    let found = || {
        let hint = line(strings.no_devices_hint, TextRole::Muted);
        let list = Button::secondary(strings.supported_devices)
            .on_click(Msg::OpenLink(Link::SupportedDevices));
        let rest = Element::column(vec![hint.into(), list.into()])
            .spacing(Space::L)
            .align(Align::Center);
        block(strings.connect_device, vec![rest])
    };
    let content = if model.searching {
        block(strings.searching_devices, Vec::new()).room_for(vec![found()])
    } else {
        found()
    };
    Element::column(vec![Element::spacer(), content, Element::spacer()])
        .align(Align::Center)
        .height(Length::Fill)
}

/// Returns the group that checks for updates and installs them.
fn updates_group(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    let (button, status) = match &model.update {
        UpdateState::Idle => (
            Button::secondary(strings.check_for_updates).on_click(Msg::CheckForUpdates),
            String::new(),
        ),
        UpdateState::Checking => (
            Button::secondary(strings.checking_for_updates),
            strings.asking_github.to_owned(),
        ),
        UpdateState::Done(Ok(status @ UpdateStatus::Available { .. })) => (
            Button::primary(strings.update_and_restart).on_click(Msg::InstallUpdate),
            status.message(strings),
        ),
        UpdateState::Done(result) => (
            Button::secondary(strings.check_again).on_click(Msg::CheckForUpdates),
            updates::status_text(result, strings),
        ),
        UpdateState::Downloading { version, percent } => (
            Button::primary(strings.downloading_update),
            (strings.update_progress)(version, *percent),
        ),
        UpdateState::Failed { reason, .. } => (
            Button::primary(strings.update_try_again).on_click(Msg::InstallUpdate),
            (strings.update_install_failed)(reason),
        ),
        UpdateState::Installed { version } => (
            Button::secondary(strings.check_again).on_click(Msg::CheckForUpdates),
            (strings.update_installed)(version),
        ),
        UpdateState::NotInstalled { version } => (
            Button::secondary(strings.check_again).on_click(Msg::CheckForUpdates),
            (strings.update_not_installed)(version),
        ),
    };
    // As wide as the space left, so a long error wraps.
    let status = Element::from(Label::new(status).role(TextRole::Muted)).width(Length::Fill);
    let is_error = matches!(
        model.update,
        UpdateState::Done(Err(_)) | UpdateState::Failed { .. } | UpdateState::NotInstalled { .. }
    );
    let status = if is_error {
        status.announced(Tone::Urgent, None)
    } else {
        status
    };
    let actions = Element::row(vec![button.icon(Glyph::REFRESH).into(), status]).spacing(Space::M);
    let mut group = Group::new().title(strings.updates).child(actions);
    if let UpdateState::Downloading { percent, .. } = model.update {
        group = group.child(ProgressBar::new(f32::from(percent) / 100.0));
    }
    group.into()
}

/// Returns the language picker: one button per language.
fn language_picker(current: Language) -> Element<Msg> {
    let selected = Language::ALL
        .iter()
        .position(|language| *language == current)
        .unwrap_or_default();
    Choices::new(
        Language::ALL
            .into_iter()
            .map(|language| (language.name().to_owned(), Msg::SetLanguage(language))),
        selected,
    )
    .into()
}
#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use mygearpanel_core::{Band, ControlCapabilities, DeviceParts, Gain, GamePreset};
    use mygearpanel_ui::canvas::DrawCall;
    use mygearpanel_ui::{RecordingCanvas, Theme};

    use super::*;
    use crate::sample::SampleState;

    fn device(name: &str, kind: DeviceKind) -> DeviceSummary {
        DeviceSummary {
            name: name.to_owned(),
            kind,
            ids: "046d:c547".to_owned(),
        }
    }

    /// Returns every text `view` draws for `model`.
    fn texts(model: &Model) -> Vec<String> {
        painted(model)
            .texts()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// Returns what the window with `model` draws.
    fn painted(model: &Model) -> RecordingCanvas {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let mut root = view(model);
        root.layout(
            mygearpanel_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
            &mut canvas,
            &theme,
        );
        let untouched = mygearpanel_ui::element::Interaction::default();
        root.paint(&mut canvas, &theme, &untouched);
        root.paint_popup(&mut canvas, &theme, &untouched);
        canvas
    }

    /// Returns the texts the content panel paints (not the bar), in
    /// order.
    fn content_texts(model: &Model) -> Vec<String> {
        let theme = Theme::dark();
        painted(model)
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Text { text, rect, .. } if rect.x >= theme.metrics.sidebar_width => {
                    Some(text.clone())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn device_summary_shows_name_kind_and_ids() {
        let info = DeviceInfo {
            vendor_id: 0x046d,
            product_id: 0xc547,
            name: "Test Mouse".to_owned(),
            kind: DeviceKind::Mouse,
        };

        let summary = DeviceSummary::from_info(&info);

        assert_eq!(summary, device("Test Mouse", DeviceKind::Mouse));
    }

    #[test]
    fn update_check_for_updates_starts_check() {
        let mut model = Model::default();

        let effect = update(&mut model, Msg::CheckForUpdates);

        assert_eq!(effect, Effect::CheckForUpdates);
        assert_eq!(model.update, UpdateState::Checking);
    }

    #[test]
    fn update_check_while_checking_does_nothing() {
        let mut model = Model::default();
        update(&mut model, Msg::CheckForUpdates);

        let effect = update(&mut model, Msg::CheckForUpdates);

        assert_eq!(effect, Effect::None);
    }

    #[test]
    fn update_checked_stores_result_text() {
        let mut model = Model::default();
        update(&mut model, Msg::CheckForUpdates);

        update(&mut model, Msg::UpdateChecked(Ok(UpdateStatus::UpToDate)));

        assert_eq!(model.update, UpdateState::Done(Ok(UpdateStatus::UpToDate)));
    }

    /// Returns a model that found version 0.2.0.
    fn model_with_available_update() -> Model {
        let mut model = Model::default();
        let available = UpdateStatus::Available {
            version: "0.2.0".to_owned(),
        };
        update(&mut model, Msg::UpdateChecked(Ok(available)));
        model
    }

    #[test]
    fn install_update_with_available_version_starts_download() {
        let mut model = model_with_available_update();

        let effect = update(&mut model, Msg::InstallUpdate);

        assert_eq!(effect, Effect::InstallUpdate);
        assert_eq!(
            model.update,
            UpdateState::Downloading {
                version: "0.2.0".to_owned(),
                percent: 0,
            }
        );
    }

    #[test]
    fn install_update_without_available_version_does_nothing() {
        for state in [
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::Done(Ok(UpdateStatus::UpToDate)),
        ] {
            let mut model = Model {
                update: state.clone(),
                ..Model::default()
            };

            let effect = update(&mut model, Msg::InstallUpdate);

            assert_eq!(effect, Effect::None);
            assert_eq!(model.update, state);
        }
    }

    #[test]
    fn install_update_while_downloading_does_nothing() {
        let mut model = model_with_available_update();
        update(&mut model, Msg::InstallUpdate);
        let downloading = model.update.clone();

        let effects = [Msg::InstallUpdate, Msg::CheckForUpdates].map(|msg| update(&mut model, msg));

        assert_eq!(effects, [Effect::None, Effect::None]);
        assert_eq!(model.update, downloading);
    }

    #[test]
    fn update_progress_after_failure_is_ignored() {
        let mut model = model_with_available_update();
        update(&mut model, Msg::InstallUpdate);
        update(&mut model, Msg::UpdateInstallFailed("no disk".to_owned()));

        update(
            &mut model,
            Msg::UpdateProgress {
                version: "0.2.0".to_owned(),
                percent: 45,
            },
        );

        assert_eq!(
            model.update,
            UpdateState::Failed {
                version: "0.2.0".to_owned(),
                reason: "no disk".to_owned(),
            }
        );
    }

    #[test]
    fn update_install_failure_without_download_is_ignored() {
        let mut model = Model::default();

        update(&mut model, Msg::UpdateInstallFailed("no disk".to_owned()));

        assert_eq!(model.update, UpdateState::Idle);
    }

    #[test]
    fn update_ready_exits_the_app() {
        let mut model = model_with_available_update();
        update(&mut model, Msg::InstallUpdate);

        assert_eq!(update(&mut model, Msg::UpdateReady), Effect::Exit);
    }

    #[test]
    fn update_after_restart_with_wanted_version_is_installed() {
        let state = UpdateState::after_restart("0.2.0".to_owned(), "0.2.0");

        assert_eq!(
            state,
            UpdateState::Installed {
                version: "0.2.0".to_owned(),
            }
        );
    }

    #[test]
    fn update_after_restart_with_other_version_is_not_installed() {
        let state = UpdateState::after_restart("0.2.0".to_owned(), "0.1.0");

        assert_eq!(
            state,
            UpdateState::NotInstalled {
                version: "0.2.0".to_owned(),
            }
        );
    }

    #[test]
    fn update_set_language_changes_language() {
        let mut model = Model::default();

        update(&mut model, Msg::SetLanguage(Language::Polish));

        assert_eq!(model.language, Language::Polish);
    }

    /// Returns the default model showing the settings page.
    fn settings_model() -> Model {
        Model::new(
            Page::Settings,
            Language::English,
            Vec::new(),
            Preferences::default(),
        )
    }

    #[test]
    fn view_in_polish_shows_polish_texts() {
        let mut model = Model::default();
        update(&mut model, Msg::CheckForUpdates);
        update(&mut model, Msg::UpdateChecked(Ok(UpdateStatus::UpToDate)));

        update(&mut model, Msg::SetLanguage(Language::Polish));

        let strings = Language::Polish.strings();
        let main = texts(&model);
        update(&mut model, Msg::ShowPage(Page::Settings));
        let settings = texts(&model);
        for (texts, expected) in [
            (&main, strings.connect_device),
            (&main, strings.settings),
            (&settings, strings.settings),
            (&settings, strings.check_again),
            (&settings, strings.update_up_to_date),
        ] {
            assert!(
                texts.contains(&expected.to_owned()),
                "{expected} missing in {texts:?}"
            );
        }
    }

    #[test]
    fn view_language_picker_offers_every_language() {
        let texts = texts(&settings_model());

        for language in Language::ALL {
            assert!(texts.contains(&language.name().to_owned()), "{texts:?}");
        }
    }

    #[test]
    fn view_bar_switches_between_settings_and_selected_device() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wireless)));

        assert!(messages(&model).contains(&Msg::ShowPage(Page::Settings)));
        update(&mut model, Msg::ShowPage(Page::Settings));
        assert_eq!(model.page, Page::Settings);

        assert!(messages(&model).contains(&Msg::SelectDevice(0)));
        update(&mut model, Msg::SelectDevice(0));
        assert_eq!(model.page, Page::Main);
        assert_eq!(model.selected_device, 0);
    }

    #[test]
    fn program_tab_to_settings_in_the_bar_and_enter_opens_settings() {
        use mygearpanel_ui::{InputEvent, Key, Program, Size};

        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            Model::default(),
            |model: &mut Model, msg| {
                update(model, msg);
            },
            view,
            Theme::dark(),
        );
        program.resize(Size::new(1000.0, 800.0), &mut text);
        // How many Tab presses reach Settings in the bar, in Tab order.
        let root = program.root();
        let settings = root
            .clickable_ids()
            .iter()
            .position(|&id| root.message(id) == Some(&Msg::ShowPage(Page::Settings)))
            .unwrap();

        for _ in 0..=settings {
            program.handle(InputEvent::Key(Key::Tab), &mut text);
        }
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(program.model().page, Page::Settings);
    }

    #[test]
    fn view_settings_escape_goes_back_to_the_main_page() {
        let settings = view(&settings_model());
        let main = view(&Model::default());

        assert_eq!(settings.escape_message(), Some(&Msg::ShowPage(Page::Main)));
        assert_eq!(main.escape_message(), None);
    }

    #[test]
    fn view_main_page_has_no_about_card() {
        let model = Model::default();
        let strings = model.strings();

        let texts = texts(&model);

        for gone in [
            strings.about,
            strings.about_description,
            strings.check_for_updates,
            strings.language,
        ] {
            assert!(!texts.contains(&gone.to_owned()), "{gone} in {texts:?}");
        }
        assert!(!messages(&model).contains(&Msg::CheckForUpdates));
    }

    #[test]
    fn view_settings_page_has_language_updates_and_about() {
        let model = settings_model();
        let strings = model.strings();

        let texts = texts(&model);

        for expected in [
            strings.settings,
            strings.language,
            strings.updates,
            strings.check_for_updates,
            strings.about,
            strings.about_description,
            strings.open_log_folder,
        ] {
            assert!(texts.contains(&expected.to_owned()), "{expected} missing");
        }
        assert!(
            texts.contains(&format!("{APP_NAME} {VERSION}")),
            "{texts:?}"
        );
    }

    #[test]
    fn update_page_switch_is_kept_in_model() {
        let mut model = Model::default();

        let effect = update(&mut model, Msg::ShowPage(Page::Settings));

        assert_eq!(effect, Effect::ReadStartBlock);
        assert_eq!(model.page, Page::Settings);
    }

    #[test]
    fn update_select_device_out_of_range_is_ignored() {
        let mut model = Model::new(
            Page::Main,
            Language::English,
            vec![device("A", DeviceKind::Mouse)],
            Preferences::default(),
        );

        update(&mut model, Msg::SelectDevice(3));

        assert_eq!(model.selected_device, 0);
    }

    #[test]
    fn view_without_devices_shows_empty_state() {
        let texts = texts(&Model::default());

        assert!(texts.contains(&"Connect a device".to_owned()), "{texts:?}");
    }

    #[test]
    fn view_with_devices_shows_one_item_of_the_bar_each() {
        let model = Model::new(
            Page::Main,
            Language::English,
            vec![
                device("Mouse A", DeviceKind::Mouse),
                device("Headset B", DeviceKind::Headset),
            ],
            Preferences::default(),
        );

        let texts = texts(&model);

        let strings = model.strings();
        // Without a report of the worker the kind and the IDs, in the order of the list.
        let items = [strings.mouse, "046d:c547", strings.headset, "046d:c547"];
        let items = [&[strings.desk], &items[..], &[strings.settings]].concat();
        assert_eq!(texts[..6], items);
        assert!(!texts.contains(&strings.connect_device.to_owned()));
    }

    #[test]
    fn view_while_checking_disables_button() {
        let mut model = settings_model();
        assert!(messages(&model).contains(&Msg::CheckForUpdates));
        update(&mut model, Msg::CheckForUpdates);
        let mut root = view(&model);
        root.layout(
            mygearpanel_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );

        let messages: Vec<Msg> = root
            .clickable_ids()
            .into_iter()
            .filter_map(|id| root.message(id).cloned())
            .collect();

        assert!(!messages.contains(&Msg::CheckForUpdates), "{messages:?}");
        assert!(texts(&model).contains(&"Checking for updates...".to_owned()));
    }

    #[test]
    fn update_devices_changed_lists_the_workers_devices() {
        let view = DeviceView {
            short_name: None,
            key: DeviceKey::new(0x046d, 0xc547),
            info: DeviceInfo {
                vendor_id: 0x046d,
                product_id: 0xc547,
                name: "Test Mouse".to_owned(),
                kind: DeviceKind::Mouse,
            },
            connection: None,
            last_connection: mygearpanel_core::Connection::Wireless,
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
            capabilities: mygearpanel_core::Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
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
        };
        let mut model = Model::new(
            Page::Main,
            Language::English,
            vec![
                device("A", DeviceKind::Mouse),
                device("B", DeviceKind::Mouse),
            ],
            Preferences::default(),
        );
        model.selected_device = 1;

        update(&mut model, Msg::DevicesChanged(vec![view.clone()]));

        assert_eq!(model.devices, [device("Test Mouse", DeviceKind::Mouse)]);
        assert_eq!(model.device_views, [view]);
        assert_eq!(model.selected_device, 0);
    }

    #[test]
    fn update_apply_setting_asks_for_the_worker() {
        let key = DeviceKey::new(0x046d, 0x40a9);
        let setting = Setting::LiftOff(mygearpanel_core::LiftOff::Low);

        let effect = update(&mut Model::default(), Msg::ApplySetting(key, setting));

        assert_eq!(effect, Effect::ApplySetting(key, setting));
    }

    #[test]
    fn update_worker_reports_are_kept_in_model() {
        let mut model = Model::default();

        let failure = DeviceFailure {
            device: DeviceKey::new(0x046d, 0x40a9),
            action: FailedAction::Apply,
            setting: Some(mygearpanel_core::SettingKind::Dpi),
            reason: FailureReason::TimedOut,
        };

        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]),
        );
        update(&mut model, Msg::ApplyFailed(failure));

        assert_eq!(model.running_vendor_apps, [VendorApp::LogitechGHub]);
        assert_eq!(failures(&model), [failure]);
    }

    #[test]
    fn update_searching_lasts_until_the_first_device_list() {
        let mut model = Model::default();

        update(&mut model, Msg::SearchingDevices);
        let searching = model.searching;
        update(&mut model, Msg::DevicesChanged(Vec::new()));

        assert!(searching);
        assert!(!model.searching);
    }

    #[test]
    fn update_worker_start_failure_ends_searching_and_is_kept() {
        let mut model = Model {
            searching: true,
            ..Model::default()
        };

        update(
            &mut model,
            Msg::DeviceWorkerFailed(std::io::ErrorKind::OutOfMemory),
        );

        assert!(!model.searching);
        assert_eq!(
            model.app_problem,
            Some(AppProblem::WorkerNotStarted(
                std::io::ErrorKind::OutOfMemory
            ))
        );
    }

    /// Returns a mouse at 1600 DPI that reported 1000, 2000 and 4000 Hz on
    /// `connection` (`None`: not connected).
    fn mouse(connection: Option<mygearpanel_core::Connection>) -> DeviceView {
        use mygearpanel_core::{
            Battery, Capabilities, Dpi, DpiRange, DpiSegment, LiftOff, PollingRate,
        };

        let dpi = Dpi::new(1600).unwrap();
        DeviceView {
            short_name: None,
            key: DeviceKey::new(0x046d, 0xc547),
            info: DeviceInfo {
                vendor_id: 0x046d,
                product_id: 0xc547,
                name: "Test Mouse".to_owned(),
                kind: DeviceKind::Mouse,
            },
            connection,
            last_connection: connection.unwrap_or(mygearpanel_core::Connection::Wireless),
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
                dpi: Some(
                    DpiRange::new(vec![DpiSegment {
                        from: 100,
                        to: 44_000,
                        step: 50,
                    }])
                    .unwrap(),
                ),
                polling_rates: vec![
                    PollingRate::Hz1000,
                    PollingRate::Hz2000,
                    PollingRate::Hz4000,
                ],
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
                mygearpanel_core::SettingKind::Dpi,
                mygearpanel_core::SettingKind::DpiXy,
                mygearpanel_core::SettingKind::DpiLevels,
                mygearpanel_core::SettingKind::PollingRate,
                mygearpanel_core::SettingKind::LiftOff,
            ],
            settings: vec![
                Setting::Dpi(dpi),
                Setting::DpiXy { x: dpi, y: dpi },
                Setting::PollingRate(PollingRate::Hz2000),
                Setting::LiftOff(LiftOff::Low),
            ],
            battery: Some(Battery::new(85, false).unwrap()),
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

    fn model_with(view: DeviceView) -> Model {
        let mut model = Model::default();
        update(&mut model, Msg::DevicesChanged(vec![view]));
        model
    }

    /// Returns the messages of every clickable, adjustable or editable
    /// element (a step up for the last two).
    fn messages(model: &Model) -> Vec<Msg> {
        use mygearpanel_ui::element::{Adjust, Edit};

        let mut root = view(model);
        root.layout(
            mygearpanel_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );
        root.clickable_ids()
            .into_iter()
            .filter_map(|id| {
                root.message(id)
                    .cloned()
                    .or_else(|| root.adjustment(id, Adjust::Step(1)))
                    .or_else(|| root.edit(id, Edit::Step(1)))
            })
            .collect()
    }

    fn changes_a_setting(msg: &Msg) -> bool {
        matches!(
            msg,
            Msg::ApplySetting(..) | Msg::SetDpi(..) | Msg::DpiLevel(..) | Msg::SetSeparateXy(..)
        )
    }

    /// Opens the tab "Device" of the selected device.
    fn click_the_tab_device(model: &mut Model) {
        let tabs = tabs_of(&model.device_views[model.selected_device]);
        let device = tabs.iter().position(|&tab| tab == DeviceTab::Device);
        update(model, Msg::SelectTab(device.expect("the tab Device")));
    }

    #[test]
    fn view_shows_only_reported_rates() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wireless)));
        click_the_tab_device(&mut model);

        let texts = texts(&model);

        for rate in ["1000", "2000", "4000"] {
            assert!(
                texts.contains(&rate.to_owned()),
                "{rate} missing in {texts:?}"
            );
        }
        for rate in ["125", "250", "500", "8000"] {
            assert!(
                !texts.contains(&rate.to_owned()),
                "{rate} shown in {texts:?}"
            );
        }
    }

    #[test]
    fn keyboard_page_renders_oled_controls_and_disables_when_disconnected() {
        let make = |connection| DeviceView {
            short_name: None,
            key: DeviceKey::new(0x1038, 0x1610),
            info: DeviceInfo {
                vendor_id: 0x1038,
                product_id: 0x1610,
                name: "Apex Pro".to_owned(),
                kind: DeviceKind::Keyboard,
            },
            connection,
            last_connection: mygearpanel_core::Connection::Wired,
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
            capabilities: mygearpanel_core::Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: Some(mygearpanel_core::OledSpec {
                    width: 128,
                    height: 40,
                }),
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
        };
        let connected = model_with(make(Some(mygearpanel_core::Connection::Wired)));
        let disconnected = model_with(make(None));
        let strings = connected.strings();

        assert!(texts(&connected).contains(&strings.oled_live_stats.to_owned()));
        assert!(
            messages(&connected)
                .iter()
                .any(|msg| matches!(msg, Msg::SetOledEnabled(..)))
        );
        assert!(
            !messages(&disconnected)
                .iter()
                .any(|msg| matches!(msg, Msg::SetOledEnabled(..)))
        );
    }

    #[test]
    fn toggle_fifth_oled_metric_is_ignored_and_saves_nothing() {
        let key = DeviceKey::new(0x1038, 0x1610);
        let mut model = Model::default();

        // Default already has 4 metrics: Clock, DeviceBattery, CpuLoad, RamUsage.
        let effect = update(
            &mut model,
            Msg::ToggleOledMetric(key, crate::oled::OledMetric::GpuTemp),
        );

        assert_eq!(effect, Effect::None);
        assert_eq!(model.preferences.oled_config(key).metrics().len(), 4);

        let remove = update(
            &mut model,
            Msg::ToggleOledMetric(key, crate::oled::OledMetric::Clock),
        );
        assert!(matches!(remove, Effect::UpdateOled(..)));
        let add = update(
            &mut model,
            Msg::ToggleOledMetric(key, crate::oled::OledMetric::GpuTemp),
        );
        assert!(matches!(add, Effect::UpdateOled(..)));
        assert!(
            model
                .preferences
                .oled_config(key)
                .contains(crate::oled::OledMetric::GpuTemp)
        );
    }

    #[test]
    fn vendor_app_banner_shows_only_on_matching_vendor_device() {
        let logitech = mouse(Some(mygearpanel_core::Connection::Wired));
        let steelseries = DeviceView {
            short_name: None,
            key: DeviceKey::new(0x1038, 0x1610),
            info: DeviceInfo {
                vendor_id: 0x1038,
                product_id: 0x1610,
                name: "Apex Pro".to_owned(),
                kind: DeviceKind::Keyboard,
            },
            connection: Some(mygearpanel_core::Connection::Wired),
            last_connection: mygearpanel_core::Connection::Wired,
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
            capabilities: mygearpanel_core::Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: Some(mygearpanel_core::OledSpec {
                    width: 128,
                    height: 40,
                }),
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
        };
        let mut model = Model::default();
        update(&mut model, Msg::DevicesChanged(vec![logitech, steelseries]));
        update(
            &mut model,
            Msg::VendorAppsRunning(vec![crate::devices::VendorApp::SteelSeriesGg]),
        );

        let mouse_texts = texts(&model);
        update(&mut model, Msg::SelectDevice(1));
        let keyboard_texts = texts(&model);
        let gg_warning = model.strings().steelseries_gg_running.to_owned();

        assert!(!mouse_texts.contains(&gg_warning), "{mouse_texts:?}");
        assert!(keyboard_texts.contains(&gg_warning), "{keyboard_texts:?}");
    }

    #[test]
    fn view_hides_steelseries_gg_warning_when_no_device_is_connected() {
        let mut model = Model::default();
        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]),
        );
        let gg_warning = model.strings().steelseries_gg_running.to_owned();
        let shown = texts(&model);

        assert!(!shown.contains(&gg_warning), "{shown:?}");
    }

    #[test]
    fn view_of_headset_has_its_own_tabs_and_warns_about_swarm() {
        let mut headset = mouse(None);
        headset.key = DeviceKey::new(0x10F5, 0x2287);
        headset.info.vendor_id = 0x10F5;
        headset.info.kind = DeviceKind::Headset;
        headset.supported = vec![SettingKind::Headset(
            mygearpanel_core::HeadsetSettingKind::MicMonitoring,
        )];
        assert_eq!(
            tabs_of(&headset),
            [DeviceTab::Microphone, DeviceTab::Battery, DeviceTab::Device]
        );
        let mut model = model_with(headset);
        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::TurtleBeachSwarm]),
        );
        let warning = model.strings().turtle_beach_swarm_running.to_owned();

        assert!(texts(&model).contains(&warning));
        // Switching it on would not help.
        let turn_on = model.strings().switch_on_headset;
        assert!(!texts(&model).iter().any(|text| text.ends_with(turn_on)));
        // No mouse is listed that could show it.
        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]),
        );
        let g_hub = model.strings().g_hub_running.to_owned();
        assert!(texts(&model).contains(&g_hub));
    }

    #[test]
    fn view_of_keyboard_that_keeps_its_settings_says_so() {
        let keyboard = crate::sample::devices_in(crate::sample::SampleState::Keyboard).remove(0);
        assert_eq!(
            tabs_of(&keyboard),
            [DeviceTab::Lighting, DeviceTab::Keys, DeviceTab::Device]
        );
        let key = keyboard.key;
        let mut model = model_with(keyboard);
        let memory = ControlChange::Source(Source::Device);
        update(&mut model, Msg::ChangeControl(key, memory));
        let strings = model.strings();

        let lighting = texts(&model);
        update(&mut model, Msg::SelectTab(2));
        let device = texts(&model);

        let brightness = format!("{} (%)", strings.lighting_brightness);
        assert!(lighting.contains(&brightness), "{lighting:?}");
        // It has no color that could be chosen.
        assert!(!lighting.contains(&strings.lighting_static.to_owned()));
        assert!(device.contains(&"8000".to_owned()), "{device:?}");
        assert!(device.contains(&strings.high_rate_hint.to_owned()));
    }

    #[test]
    fn view_of_keyboard_while_icue_runs_shows_only_the_banner_about_it() {
        let mut keyboard =
            crate::sample::devices_in(crate::sample::SampleState::Keyboard).remove(0);
        keyboard.connection = None;
        let mut model = model_with(keyboard);
        let strings = model.strings();
        let unplugged = texts(&model);

        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]),
        );
        let running = texts(&model);

        assert!(unplugged.contains(&strings.not_connected.to_owned()));
        assert!(running.contains(&strings.in_use.to_owned()));
        assert!(!running.contains(&strings.not_connected.to_owned()));
        assert!(unplugged.contains(&strings.connect_keyboard.to_owned()));
        assert!(running.contains(&strings.icue_running.to_owned()));
        assert!(!running.contains(&strings.connect_keyboard.to_owned()));
    }

    #[test]
    fn view_of_switched_off_steelseries_headset_while_gg_runs_says_what_helps() {
        let headset =
            crate::sample::devices_in(crate::sample::SampleState::HeadsetSimpleOff).remove(0);
        let mut model = model_with(headset);
        let strings = model.strings();

        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]),
        );
        let running = texts(&model);

        let (state, helps) = (strings.not_answering, strings.switch_on_headset);
        assert!(
            running.contains(&format!("{state} · {helps}")),
            "{running:?}"
        );
        assert!(!running.contains(&strings.in_use.to_owned()));
    }

    #[test]
    fn view_of_switched_off_turtle_beach_headset_while_swarm_runs_shows_in_use() {
        let headset = crate::sample::devices_in(crate::sample::SampleState::HeadsetOff).remove(0);
        let mut model = model_with(headset);
        let strings = model.strings();

        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::TurtleBeachSwarm]),
        );
        let running = texts(&model);

        // With the last level of its battery after it.
        let in_use = |text: &String| text.starts_with(strings.in_use);
        assert!(running.iter().any(in_use), "{running:?}");
        assert!(!running.contains(&strings.not_connected.to_owned()));
    }

    #[test]
    fn taken_brightness_is_no_longer_shown_as_asked() {
        let keyboard = crate::sample::devices_in(crate::sample::SampleState::Keyboard).remove(0);
        let key = keyboard.key;
        let mut model = model_with(keyboard);
        let brightness = Brightness::new(50).unwrap();

        update(
            &mut model,
            Msg::ApplySetting(key, Setting::Brightness(brightness)),
        );
        let asked = model.pending_brightness.clone();
        update(
            &mut model,
            Msg::SettingTaken(key, Setting::Brightness(brightness)),
        );

        assert_eq!(asked, [(key, brightness)]);
        assert_eq!(model.pending_brightness, []);
    }

    #[test]
    fn sleep_time_to_go_back_to_is_the_last_one_reported() {
        let minutes = |minutes| SleepTime::after_minutes(minutes).unwrap();
        let mut keyboard =
            crate::sample::devices_in(crate::sample::SampleState::Keyboard).remove(0);
        let key = keyboard.key;
        keyboard.supported = vec![SettingKind::Sleep];
        keyboard.settings = vec![Setting::Sleep(minutes(10))];
        let mut model = model_with(keyboard.clone());
        let ask = |model: &mut Model, time| {
            update(model, Msg::ApplySetting(key, Setting::Sleep(time)));
        };
        let refuse = |model: &mut Model| {
            let failure = DeviceFailure {
                device: key,
                action: FailedAction::Apply,
                setting: Some(SettingKind::Sleep),
                reason: crate::devices::FailureReason::TimedOut,
            };
            update(model, Msg::ApplyFailed(failure));
        };
        let state = |model: &Model| {
            let state = shown_sleep(model, &model.device_views[0]).unwrap();
            (state.time, state.last)
        };
        assert_eq!(state(&model), (minutes(10), minutes(10)));

        // A time that the keyboard did not take is none to go back to.
        ask(&mut model, minutes(20));
        assert_eq!(state(&model).0, minutes(20));
        refuse(&mut model);
        assert_eq!(state(&model).0, minutes(10));
        ask(&mut model, SleepTime::NEVER);
        assert_eq!(state(&model), (SleepTime::NEVER, minutes(10)));

        // Nor is it when a report arrives before the keyboard refuses it, or
        // when the switch comes first.
        update(&mut model, Msg::DevicesChanged(vec![keyboard.clone()]));
        ask(&mut model, minutes(20));
        update(&mut model, Msg::DevicesChanged(vec![keyboard.clone()]));
        refuse(&mut model);
        assert_eq!(state(&model), (minutes(10), minutes(10)));
        ask(&mut model, minutes(20));
        ask(&mut model, SleepTime::NEVER);
        assert_eq!(state(&model), (SleepTime::NEVER, minutes(10)));

        // An older report does not undo what was asked, and the answer ends it.
        update(&mut model, Msg::DevicesChanged(vec![keyboard.clone()]));
        assert_eq!(state(&model), (SleepTime::NEVER, minutes(10)));
        keyboard.settings = vec![Setting::Sleep(SleepTime::NEVER)];
        update(&mut model, Msg::DevicesChanged(vec![keyboard]));
        assert_eq!(model.pending_sleep, []);
        assert_eq!(state(&model), (SleepTime::NEVER, minutes(10)));

        ask(&mut model, minutes(7));
        update(
            &mut model,
            Msg::SettingTaken(key, Setting::Sleep(minutes(7))),
        );
        assert_eq!(model.pending_sleep, []);
    }

    #[test]
    fn every_keyboard_goes_back_to_its_own_sleep_time() {
        let keyboard = |product, time| {
            let sample = crate::sample::SampleState::Keyboard;
            let mut view = crate::sample::devices_in(sample).remove(0);
            view.key = DeviceKey::new(0x1b1c, product);
            view.settings = vec![Setting::Sleep(time)];
            view
        };
        let minutes = |minutes| SleepTime::after_minutes(minutes).unwrap();
        let mut model = model_with(keyboard(1, minutes(5)));
        let both =
            |first, second| Msg::DevicesChanged(vec![keyboard(1, first), keyboard(2, second)]);
        let last = |model: &Model| {
            let mut views = model.device_views.iter();
            [views.next(), views.next()].map(|view| shown_sleep(model, view.unwrap()).unwrap().last)
        };

        update(&mut model, both(minutes(5), minutes(20)));
        update(&mut model, both(SleepTime::NEVER, SleepTime::NEVER));
        assert_eq!(last(&model), [minutes(5), minutes(20)]);

        update(&mut model, both(minutes(8), SleepTime::NEVER));
        assert_eq!(last(&model), [minutes(8), minutes(20)]);
    }

    #[test]
    fn no_sample_has_a_tab_twice() {
        for state in crate::sample::SampleState::ALL {
            for view in crate::sample::devices_in(state) {
                let tabs = tabs_of(&view);
                let is_twice = |(place, tab)| tabs[..place].contains(tab);
                assert!(
                    !tabs.iter().enumerate().any(is_twice),
                    "{state:?}: {tabs:?}"
                );
            }
        }
    }

    #[test]
    fn key_pairs_are_in_view_only_while_their_tab_is_seen() {
        let state = crate::sample::SampleState::KeyboardSnapTap;
        let keyboard = crate::sample::devices_in(state).remove(0);
        let key = keyboard.key;
        let tabs = tabs_of(&keyboard);
        let tab = |tab| tabs.iter().position(|&shown| shown == tab).unwrap();
        let mut model = model_with(keyboard.clone());
        model.selected_tab = tab(DeviceTab::SnapTap);
        assert_eq!(key_pairs_in_view(&model), None, "the window starts hidden");

        update(&mut model, Msg::WindowVisible(true));
        assert_eq!(key_pairs_in_view(&model), None, "another window is used");
        update(&mut model, Msg::WindowFocused(true));
        assert_eq!(key_pairs_in_view(&model), Some(key));
        update(&mut model, Msg::SelectTab(tab(DeviceTab::Lighting)));
        assert_eq!(key_pairs_in_view(&model), None);

        // A keyboard with only a debounce level has nothing to read there.
        let mut without = keyboard;
        without.capabilities.key_pairs = None;
        update(&mut model, Msg::SelectTab(tab(DeviceTab::SnapTap)));
        update(&mut model, Msg::DevicesChanged(vec![without]));
        assert_eq!(key_pairs_in_view(&model), None);
    }

    #[test]
    fn stored_light_is_in_view_only_while_its_tab_is_seen() {
        let states = crate::sample::SampleState::ALL.into_iter();
        let mut views = states.flat_map(crate::sample::devices_in);
        let is_onionite = |view: &DeviceView| view.info.name == "ALU104 Onionite";
        let onionite = views.find(is_onionite).unwrap();
        let key = onionite.key;
        let tabs = tabs_of(&onionite);
        let tab = |tab| tabs.iter().position(|&shown| shown == tab).unwrap();
        let mut model = model_with(onionite.clone());
        model.selected_tab = tab(DeviceTab::Lighting);
        assert_eq!(
            stored_light_in_view(&model),
            None,
            "the window starts hidden"
        );

        update(&mut model, Msg::WindowVisible(true));
        assert_eq!(stored_light_in_view(&model), None, "another window is used");
        update(&mut model, Msg::WindowFocused(true));
        assert_eq!(stored_light_in_view(&model), Some(key));
        update(&mut model, Msg::SelectTab(tab(DeviceTab::Battery)));
        assert_eq!(stored_light_in_view(&model), None);
        update(&mut model, Msg::SelectTab(tab(DeviceTab::Lighting)));
        update(&mut model, Msg::ShowPage(Page::Settings));
        assert_eq!(stored_light_in_view(&model), None);
    }

    #[test]
    fn oled_is_in_view_only_while_its_tab_with_a_drawing_is_seen() {
        let state = crate::sample::SampleState::KeyboardOneColor;
        let keyboard = crate::sample::devices_in(state).remove(0);
        let key = keyboard.key;
        let tabs = tabs_of(&keyboard);
        let tab = |tab| tabs.iter().position(|&shown| shown == tab).unwrap();
        let mut model = model_with(keyboard.clone());
        model.selected_tab = tab(DeviceTab::Display);
        assert_eq!(oled_in_view(&model), None, "the window starts hidden");

        update(&mut model, Msg::WindowVisible(true));
        assert_eq!(oled_in_view(&model), Some(key));
        update(&mut model, Msg::SelectTab(tab(DeviceTab::Lighting)));
        assert_eq!(oled_in_view(&model), None);
        assert_eq!(shown(&model), Shown::Device(key), "the page is still shown");
        update(&mut model, Msg::SelectTab(tab(DeviceTab::Display)));
        assert_eq!(oled_in_view(&model), Some(key));
        update(&mut model, Msg::ShowPage(Page::Settings));
        assert_eq!(oled_in_view(&model), None);
        update(&mut model, Msg::SelectDevice(0));
        model.selected_tab = tab(DeviceTab::Display);
        assert_eq!(oled_in_view(&model), Some(key));

        // Without a layout the tab has no drawing.
        model.device_views[0].layout = None;
        assert_eq!(oled_in_view(&model), None);
    }

    /// Returns a model with the sample headset, showing the tab `tab`.
    fn model_with_headset(tab: DeviceTab) -> (Model, DeviceView) {
        let headset = crate::sample::devices_in(crate::sample::SampleState::Headset).remove(0);
        let mut model = model_with(headset.clone());
        let tabs = tabs_of(&headset);
        model.selected_tab = tabs.iter().position(|&shown| shown == tab).unwrap();
        (model, headset)
    }

    fn mic_monitoring(percent: u8) -> Setting {
        Setting::Headset(HeadsetSetting::MicMonitoring(
            mygearpanel_core::Level::new(percent).unwrap(),
        ))
    }

    /// Returns the text of the number field after the slider `name`.
    fn field_after(model: &Model, name: &str) -> String {
        let texts = content_texts(model);
        let index = texts
            .iter()
            .position(|text| text.starts_with(name))
            .unwrap();
        texts[index + 1].clone()
    }

    #[test]
    fn view_headset_change_is_shown_until_reported_or_failed() {
        let (mut model, headset) = model_with_headset(DeviceTab::Microphone);
        let name = model.strings().mic_monitoring;
        assert_eq!(field_after(&model, name), "30");

        let effect = update(
            &mut model,
            Msg::ApplySetting(headset.key, mic_monitoring(55)),
        );
        assert_eq!(
            effect,
            Effect::ApplySetting(headset.key, mic_monitoring(55))
        );
        // A report of something else, e.g. the battery, comes first.
        update(&mut model, Msg::DevicesChanged(vec![headset.clone()]));
        assert_eq!(field_after(&model, name), "55");

        let failure = DeviceFailure {
            device: headset.key,
            action: FailedAction::Apply,
            setting: Some(mic_monitoring(55).kind()),
            reason: FailureReason::TimedOut,
        };
        update(&mut model, Msg::ApplyFailed(failure));
        assert_eq!(field_after(&model, name), "30");
        let message = (model.strings().failure_apply)(model.strings().setting_mic_monitoring);
        assert!(texts(&model).iter().any(|text| text.starts_with(&message)));

        update(
            &mut model,
            Msg::ApplySetting(headset.key, mic_monitoring(60)),
        );
        let mut reported = headset.clone();
        for setting in &mut reported.settings {
            if setting.kind() == mic_monitoring(0).kind() {
                *setting = mic_monitoring(60);
            }
        }
        update(&mut model, Msg::DevicesChanged(vec![reported]));
        update(
            &mut model,
            Msg::SettingTaken(headset.key, mic_monitoring(60)),
        );
        assert_eq!(model.pending_headset, []);
        assert_eq!(field_after(&model, name), "60");
    }

    #[test]
    fn view_headset_band_shows_the_value_the_headset_took() {
        let (mut model, mut headset) = model_with_headset(DeviceTab::Sound);
        let band = |tenths| {
            Setting::Headset(HeadsetSetting::EqualizerBand {
                equalizer: Equalizer::Game,
                band: Band::all().last().unwrap(),
                gain: Gain::new(tenths).unwrap(),
                frequency_hz: None,
            })
        };
        let has =
            |model: &Model, text: &str| content_texts(model).iter().any(|shown| shown == text);

        update(&mut model, Msg::ApplySetting(headset.key, band(-35)));
        assert!(has(&model, "-3.5"));
        for setting in &mut headset.settings {
            if setting.kind() == band(0).kind() {
                *setting = band(-30);
            }
        }
        update(&mut model, Msg::DevicesChanged(vec![headset.clone()]));
        update(&mut model, Msg::SettingTaken(headset.key, band(-35)));

        assert!(!has(&model, "-3.5"));
        assert!(has(&model, "-3"));
    }

    #[test]
    fn headset_page_shows_only_the_presets_declared_by_each_headset() {
        let mut stealth = Model::new(
            Page::Main,
            Language::English,
            Vec::new(),
            Preferences::default(),
        );
        update(
            &mut stealth,
            Msg::DevicesChanged(crate::sample::devices_in(SampleState::Headset)),
        );
        let stealth_texts = content_texts(&stealth);
        assert!(stealth_texts.iter().any(|text| text == "Signature"));
        assert!(stealth_texts.iter().any(|text| text == "Voices"));
        assert!(!stealth_texts.iter().any(|text| text == "Flat"));
        assert!(!stealth_texts.iter().any(|text| text == "Focus"));

        let mut nova = Model::new(
            Page::Main,
            Language::English,
            Vec::new(),
            Preferences::default(),
        );
        update(
            &mut nova,
            Msg::DevicesChanged(crate::sample::devices_in(SampleState::HeadsetSimple)),
        );
        let nova_texts = content_texts(&nova);
        assert!(nova_texts.iter().any(|text| text == "Flat"));
        assert!(nova_texts.iter().any(|text| text == "Smiley"));
        assert!(nova_texts.iter().any(|text| text == "Focus"));
        assert!(!nova_texts.iter().any(|text| text == "Signature"));
        assert!(!nova_texts.iter().any(|text| text == "Voices"));
    }

    #[test]
    fn view_headset_custom_preset_without_a_saved_curve_shows_only_while_chosen() {
        let (mut model, mut headset) = model_with_headset(DeviceTab::Sound);
        let custom = Setting::Headset(HeadsetSetting::GamePreset(GamePreset::Custom));
        let text = model.strings().preset_custom.to_owned();
        assert!(!content_texts(&model).contains(&text));
        for setting in &mut headset.settings {
            if setting.kind() == custom.kind() {
                *setting = custom;
            }
        }
        update(&mut model, Msg::DevicesChanged(vec![headset.clone()]));

        assert!(content_texts(&model).contains(&text));
        let effect = update(&mut model, Msg::ApplySetting(headset.key, custom));
        assert_eq!(effect, Effect::None);
        assert_eq!(model.pending_headset, []);
    }

    #[test]
    fn view_headset_custom_preset_with_a_saved_curve_can_be_chosen() {
        let (mut model, headset) = model_with_headset(DeviceTab::Sound);
        let custom = HeadsetSetting::GamePreset(GamePreset::Custom);
        let text = model.strings().preset_custom.to_owned();
        let choose = |model: &mut Model| {
            update(
                model,
                Msg::ApplySetting(headset.key, Setting::Headset(custom)),
            )
        };
        // The curve of the microphone is not the one of the game sound.
        let mut other = headset.clone();
        other.custom_curves = vec![Equalizer::Mic];
        update(&mut model, Msg::DevicesChanged(vec![other]));
        assert!(!content_texts(&model).contains(&text));
        assert_eq!(choose(&mut model), Effect::None);

        let mut saved = headset.clone();
        saved.custom_curves = vec![Equalizer::Game];
        update(&mut model, Msg::DevicesChanged(vec![saved]));

        assert!(content_texts(&model).contains(&text));
        assert_eq!(
            choose(&mut model),
            Effect::ApplySetting(headset.key, Setting::Headset(custom))
        );
        assert_eq!(model.pending_headset, [(headset.key, custom)]);
        // It is shown as chosen already.
        assert_eq!(choose(&mut model), Effect::None);

        // The headset uses a part of the curve: it can be sent again, but not twice.
        let mut partly = headset.clone();
        partly.custom_curves = vec![Equalizer::Game];
        partly.unfinished_curves = vec![Equalizer::Game];
        for setting in &mut partly.settings {
            if setting.kind() == Setting::Headset(custom).kind() {
                *setting = Setting::Headset(custom);
            }
        }
        model.pending_headset.clear();
        update(&mut model, Msg::DevicesChanged(vec![partly]));
        assert_ne!(choose(&mut model), Effect::None);
        assert_eq!(choose(&mut model), Effect::None);
    }

    /// Returns a model with the sample headset with changed presets on `tab`.
    fn model_with_changed_presets(tab: DeviceTab) -> (Model, DeviceView) {
        let headset = crate::sample::devices_in(SampleState::HeadsetChangedPreset).remove(0);
        let mut model = model_with(headset.clone());
        let tabs = tabs_of(&headset);
        model.selected_tab = tabs.iter().position(|&shown| shown == tab).unwrap();
        (model, headset)
    }

    #[test]
    fn custom_is_sent_from_a_changed_preset_and_selected_at_once() {
        let (mut model, headset) = model_with_changed_presets(DeviceTab::Sound);
        let custom = Setting::Headset(HeadsetSetting::GamePreset(GamePreset::Custom));
        let strings = model.strings();
        // Between the cups of the drawing.
        assert!(content_texts(&model).contains(&strings.preset_not_saved.to_owned()));

        let effect = update(&mut model, Msg::ApplySetting(headset.key, custom));

        assert_eq!(effect, Effect::ApplySetting(headset.key, custom));
        assert!(!content_texts(&model).contains(&strings.preset_not_saved.to_owned()));
        let save = Msg::SaveCurve(headset.key, Equalizer::Game);
        assert!(!messages(&model).contains(&save));
        let again = update(&mut model, Msg::ApplySetting(headset.key, custom));
        assert_eq!(again, Effect::None);
    }

    #[test]
    fn save_as_custom_asks_the_worker_for_its_own_equalizer() {
        for (tab, equalizer) in [
            (DeviceTab::Sound, Equalizer::Game),
            (DeviceTab::Microphone, Equalizer::Mic),
        ] {
            let (mut model, headset) = model_with_changed_presets(tab);
            let save = Msg::SaveCurve(headset.key, equalizer);
            assert!(messages(&model).contains(&save), "{tab:?}");

            let effect = update(&mut model, save);

            assert_eq!(effect, Effect::SaveCurve(headset.key, equalizer));
        }
    }

    #[test]
    fn view_marks_a_low_battery_in_the_bar_and_beside_the_name() {
        let is_mark = |call: &&DrawCall| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::BATTERY_LOW);
        for (percent, charging, connected, is_marked) in [
            (31, false, true, false),
            (30, false, true, true),
            (25, true, true, false),
            (25, false, false, false),
        ] {
            let mut device = battery_mouse("Mouse", 1, None);
            device.battery = Battery::new(percent, charging).ok();
            if !connected {
                device.connection = None;
            }
            let mut model = Model::default();
            update(&mut model, Msg::DevicesChanged(vec![device.clone()]));
            update(&mut model, Msg::SetLowBattery(device.key, 30));

            let marks = painted(&model).calls().iter().filter(is_mark).count();
            let badge = (model.strings().low_battery_badge)(percent);
            let is_named = texts(&model).contains(&badge);

            // The sign stands in the bar alone: the badge beside the name has none.
            assert_eq!(marks, usize::from(is_marked), "{percent} {charging}");
            assert_eq!(is_named, is_marked, "{percent} {charging}");
        }
    }

    #[test]
    fn view_headset_says_that_the_microphone_is_muted() {
        let (mut model, mut headset) = model_with_headset(DeviceTab::Microphone);
        let text = model.strings().mic_muted.to_owned();
        // Beside the headset in the bar, beside its name, on its drawing and on the group of the
        // microphone.
        let is_mark = |call: &&DrawCall| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::MIC_OFF);
        let marks = |model: &Model| painted(model).calls().iter().filter(is_mark).count();
        assert_eq!(marks(&model), 0);
        assert!(!content_texts(&model).contains(&text));
        for setting in &mut headset.settings {
            if *setting == Setting::Headset(HeadsetSetting::MicMuted(false)) {
                *setting = Setting::Headset(HeadsetSetting::MicMuted(true));
            }
        }

        update(&mut model, Msg::DevicesChanged(vec![headset.clone()]));
        assert!(content_texts(&model).contains(&text));
        assert_eq!(marks(&model), 4);
        update(&mut model, Msg::SelectTab(0));
        assert_eq!(marks(&model), 3);

        update(&mut model, Msg::SelectTab(1));
        headset.connection = None;
        update(&mut model, Msg::DevicesChanged(vec![headset]));
        assert!(!content_texts(&model).contains(&text));
        assert_eq!(marks(&model), 0);
    }

    #[test]
    fn view_headset_has_the_taskbar_switch_only_on_the_battery_tab() {
        for tab in [
            DeviceTab::Sound,
            DeviceTab::Microphone,
            DeviceTab::Controls,
            DeviceTab::Battery,
            DeviceTab::Device,
        ] {
            let (model, _) = model_with_headset(tab);
            let switch = model.strings().show_on_taskbar.to_owned();

            let shown = content_texts(&model).contains(&switch);

            assert_eq!(shown, tab == DeviceTab::Battery, "{tab:?}");
        }
    }

    #[test]
    fn view_headset_that_is_off_says_so_and_changes_nothing() {
        let (mut model, mut headset) = model_with_headset(DeviceTab::Sound);
        assert!(messages(&model).iter().any(changes_a_setting));
        headset.connection = None;
        headset.answers_one_computer = false;
        update(&mut model, Msg::DevicesChanged(vec![headset]));

        let texts = content_texts(&model);

        let strings = model.strings();
        let (state, helps) = (strings.not_answering, strings.switch_on_headset);
        assert_eq!(texts[1], format!("{state} · last 99% · {helps}"));
        assert!(!messages(&model).iter().any(changes_a_setting));
    }

    #[test]
    fn view_headset_shows_the_spare_battery_it_tells() {
        use crate::sample::{SampleState, devices_in};

        let shown = |state, tab| {
            let (mut model, _) = model_with_headset(tab);
            update(&mut model, Msg::DevicesChanged(devices_in(state)));
            content_texts(&model)
        };
        let strings = Language::English.strings();
        let has = |texts: &[String], text: &str| texts.iter().any(|it| it == text);

        let charged = shown(SampleState::HeadsetSpareBattery, DeviceTab::Battery);
        assert!(has(&charged, strings.spare_battery) && has(&charged, "85%"));
        let empty = shown(SampleState::HeadsetNoSpareBattery, DeviceTab::Battery);
        assert!(has(&empty, strings.no_spare_battery));
        let unknown = shown(SampleState::Headset, DeviceTab::Battery);
        assert!(!has(&unknown, strings.spare_battery));
    }

    #[test]
    fn failure_of_a_silent_headset_names_the_other_computer() {
        let (mut model, mut headset) = model_with_headset(DeviceTab::Sound);
        let failed = DeviceFailure {
            device: headset.key,
            ..failure(FailedAction::Apply, FailureReason::NotConnected)
        };
        headset.answers_one_computer = false;
        update(&mut model, Msg::DevicesChanged(vec![headset.clone()]));
        let shown = ShownFailure {
            failure: failed,
            times: 0,
            name: None,
        };
        let usual = failure_message(&model, &shown);
        assert!(usual.ends_with(model.strings().reason_not_connected));
        headset.answers_one_computer = true;
        update(&mut model, Msg::DevicesChanged(vec![headset]));

        let text = failure_message(&model, &shown);

        assert!(text.ends_with(model.strings().headset_silent));
    }

    #[test]
    fn view_headset_level_is_disabled_while_its_switch_is_off() {
        let (mut model, mut headset) = model_with_headset(DeviceTab::Sound);
        let levels = |model: &Model| {
            let messages = messages(model);
            messages.iter().filter(|msg| changes_a_setting(msg)).count()
        };
        let before = levels(&model);
        for setting in &mut headset.settings {
            if let Setting::Headset(HeadsetSetting::NoiseCancellation(on)) = setting {
                *on = false;
            }
        }
        update(&mut model, Msg::DevicesChanged(vec![headset]));

        assert!(levels(&model) < before);
        assert!(levels(&model) > 0);
    }

    #[test]
    fn mouse_is_selected_before_a_headset_that_is_off() {
        let mut headset = mouse(None);
        headset.key = DeviceKey::new(0x10F5, 0x2287);
        headset.info.kind = DeviceKind::Headset;
        let mut model = model_with(headset.clone());

        let views = vec![headset, mouse(None)];
        update(&mut model, Msg::DevicesChanged(views.clone()));
        assert_eq!(model.selected_device, 1);

        // Picked by the user, it stays.
        update(&mut model, Msg::SelectDevice(0));
        update(&mut model, Msg::DevicesChanged(views));
        assert_eq!(model.selected_device, 0);
    }

    #[test]
    fn view_shows_ghub_warning_when_running() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wired)));
        let warning = model.strings().g_hub_running.to_owned();
        let before = texts(&model);

        update(
            &mut model,
            Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]),
        );

        assert!(!before.contains(&warning), "{before:?}");
        assert!(texts(&model).contains(&warning));
    }

    #[test]
    fn view_disconnected_disables_controls() {
        let connected = model_with(mouse(Some(mygearpanel_core::Connection::Wireless)));
        let asleep = model_with(mouse(None));

        let texts = texts(&asleep);
        let asleep_messages = messages(&asleep);

        assert!(messages(&connected).iter().any(changes_a_setting));
        assert!(
            !asleep_messages.iter().any(changes_a_setting),
            "{asleep_messages:?}"
        );
        let strings = asleep.strings();
        let line = format!(
            "{} · last 85% · {}",
            strings.not_answering, strings.move_mouse
        );
        assert!(texts.contains(&line), "{texts:?}");
        let row = [strings.exact_value, "1600"].map(str::to_owned);
        assert!(texts.windows(2).any(|pair| pair == row), "{texts:?}");
    }

    #[test]
    fn update_set_dpi_on_one_axis_keeps_the_other() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wired)));
        let key = model.device_views[0].key;

        let both = update(&mut model, Msg::SetDpi(key, DpiAxis::Both, 800));
        let y = update(&mut model, Msg::SetDpi(key, DpiAxis::Y, 3200));
        let invalid = update(&mut model, Msg::SetDpi(key, DpiAxis::X, 1));

        assert_eq!(
            both,
            Effect::ApplySetting(key, levels("400 800 [800] 3200"))
        );
        // X is the 800 just asked for, not the 1600 last reported.
        assert_eq!(
            y,
            Effect::ApplySetting(key, levels("400 800 [800,3200] 3200"))
        );
        assert_eq!(invalid, Effect::None);
    }

    #[test]
    fn update_separate_xy_off_sets_y_to_x() {
        let mut view = mouse(Some(mygearpanel_core::Connection::Wired));
        let (x, y) = (
            mygearpanel_core::Dpi::new(1600).unwrap(),
            mygearpanel_core::Dpi::new(800).unwrap(),
        );
        view.settings[1] = Setting::DpiXy { x, y };
        let key = view.key;
        let mut model = model_with(view);

        let on = update(&mut model, Msg::SetSeparateXy(key, true));
        let separate = model.separate_xy.clone();
        let off = update(&mut model, Msg::SetSeparateXy(key, false));

        assert_eq!(on, Effect::None);
        assert_eq!(separate, [key]);
        assert_eq!(
            off,
            Effect::ApplySetting(key, levels("400 800 [1600] 1600 3200"))
        );
        assert_eq!(model.separate_xy, []);
    }

    #[test]
    fn view_separate_xy_shows_a_slider_per_axis() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wired)));
        let key = model.device_views[0].key;

        update(&mut model, Msg::SetSeparateXy(key, true));

        let texts = texts(&model);
        assert!(texts.contains(&"X".to_owned()), "{texts:?}");
        assert!(texts.contains(&"Y".to_owned()), "{texts:?}");
        assert_eq!(
            messages(&model)
                .iter()
                .filter(|msg| matches!(msg, Msg::SetDpi(_, DpiAxis::X | DpiAxis::Y, _)))
                .count(),
            // A slider and a number field per axis.
            4
        );
    }

    /// Returns the mouse of [`mouse`] with the DPI list of the Superlight 2
    /// (docs/protocols/logitech.md, getDpiList).
    fn superlight(dpi: u32) -> DeviceView {
        use mygearpanel_core::{Dpi, DpiRange, DpiSegment};

        let mut view = mouse(Some(mygearpanel_core::Connection::Wireless));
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
        view.capabilities.dpi = Some(DpiRange::new(segments.to_vec()).unwrap());
        let dpi = Dpi::new(dpi).unwrap();
        view.settings[0] = Setting::Dpi(dpi);
        view.settings[1] = Setting::DpiXy { x: dpi, y: dpi };
        view
    }

    /// Returns the DPI slider and number field of the page: their numbers
    /// and the laid-out tree.
    fn dpi_controls(
        model: &Model,
    ) -> (
        mygearpanel_ui::Element<Msg>,
        mygearpanel_ui::element::WidgetId,
        mygearpanel_ui::element::WidgetId,
    ) {
        let mut root = view(model);
        root.layout(
            mygearpanel_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );
        let ids = root.clickable_ids();
        let at = ids
            .iter()
            .position(|&id| root.is_editable(id))
            .expect("a number field");
        // The slider comes right before its field.
        let (slider, field) = (ids[at - 1], ids[at]);
        (root, slider, field)
    }

    fn set_dpi(model: &Model, value: u32) -> Msg {
        Msg::SetDpi(model.device_views[0].key, DpiAxis::Both, value)
    }

    #[test]
    fn view_dpi_slider_positions_are_the_values_of_the_device() {
        use mygearpanel_ui::element::Adjust;

        let model = model_with(superlight(800));
        let (root, slider, _) = dpi_controls(&model);

        // 800 is value 310; ten values on (Page Up) is 850, one back 795.
        assert_eq!(
            root.adjustment(slider, Adjust::Page(1)),
            Some(set_dpi(&model, 850))
        );
        assert_eq!(
            root.adjustment(slider, Adjust::Step(-1)),
            Some(set_dpi(&model, 795))
        );
        assert_eq!(
            root.adjustment(slider, Adjust::Last),
            Some(set_dpi(&model, 44_000))
        );
        // The middle of the track is value 478 of 957: 2560, not 22 050.
        assert_eq!(
            root.adjustment(slider, Adjust::To(0.5)),
            Some(set_dpi(&model, 2560))
        );
    }

    #[test]
    fn view_dpi_field_snaps_typed_value_to_the_nearest_the_device_takes() {
        use mygearpanel_ui::element::Edit;

        let model = model_with(superlight(800));
        let (root, _, field) = dpi_controls(&model);

        assert_eq!(
            root.edit(field, Edit::Commit(11_131)),
            Some(set_dpi(&model, 11_100))
        );
        assert_eq!(
            root.edit(field, Edit::Commit(0)),
            Some(set_dpi(&model, 100))
        );
        assert_eq!(
            root.edit(field, Edit::Commit(99_999)),
            Some(set_dpi(&model, 44_000))
        );
        // A typed value that snaps to the current one sends nothing.
        assert_eq!(root.edit(field, Edit::Commit(802)), None);
    }

    #[test]
    fn view_dpi_field_arrows_go_to_the_next_value_the_device_takes() {
        use mygearpanel_ui::element::Edit;

        let model = model_with(superlight(20_000));
        let (root, _, field) = dpi_controls(&model);

        assert_eq!(
            root.edit(field, Edit::Step(1)),
            Some(set_dpi(&model, 20_125))
        );
        assert_eq!(
            root.edit(field, Edit::Step(-1)),
            Some(set_dpi(&model, 19_900))
        );
    }

    fn levels(text: &str) -> Setting {
        Setting::DpiLevels(text.parse().unwrap())
    }

    /// Returns the levels that the page shows for the first device.
    fn shown_levels(model: &Model) -> String {
        let levels = shown_dpi_levels(model, &model.device_views[0]);
        levels.expect("levels").to_string()
    }

    fn change(model: &mut Model, change: LevelChange) -> Effect {
        let key = model.device_views[0].key;
        update(model, Msg::DpiLevel(key, change))
    }

    /// Returns a model with [`superlight`], which has `saved` levels.
    fn model_with_levels(saved: &str) -> Model {
        let mut view = superlight(1600);
        let all: DpiLevels = saved.parse().unwrap();
        let (x, y) = all.in_use();
        view.settings[0] = Setting::Dpi(x);
        view.settings[1] = Setting::DpiXy { x, y };
        view.settings.push(Setting::DpiLevels(all));
        model_with(view)
    }

    #[test]
    fn slider_changes_the_level_in_use_alone() {
        let mut model = model_with_levels("400 [800] 1600,1700 3200");
        let key = model.device_views[0].key;

        let inside = set_dpi(&model, 1000);
        let inside = update(&mut model, inside);
        let past_another = set_dpi(&model, 2000);
        let past_another = update(&mut model, past_another);

        let sent = |text| Effect::ApplySetting(key, levels(text));
        assert_eq!(inside, sent("400 [1000] 1600,1700 3200"));
        assert_eq!(past_another, sent("400 1600,1700 [2000] 3200"));
    }

    #[test]
    fn add_is_off_with_five_levels_and_remove_with_one() {
        for (saved, can_add, can_remove) in [
            ("400 [800] 1600 3200", true, true),
            ("400 [800] 1600 3200 6400", false, true),
            ("[800]", true, false),
            // Nothing above the highest value.
            ("800 [44000]", false, true),
        ] {
            let mut model = model_with_levels(saved);
            let key = model.device_views[0].key;
            let offered = messages(&model);
            let has = |change| offered.contains(&Msg::DpiLevel(key, change));

            assert_eq!(has(LevelChange::Add), can_add, "{saved}");
            assert_eq!(has(LevelChange::Remove), can_remove, "{saved}");
            for (can, asked) in [
                (can_add, LevelChange::Add),
                (can_remove, LevelChange::Remove),
            ] {
                if !can {
                    assert_eq!(change(&mut model, asked), Effect::None, "{saved}");
                }
            }
        }
    }

    #[test]
    fn added_and_removed_levels_are_sent() {
        let mut model = model_with_levels("400 [800] 1600");
        let key = model.device_views[0].key;
        let sent = |text| Effect::ApplySetting(key, levels(text));

        let added = change(&mut model, LevelChange::Add);
        let removed = change(&mut model, LevelChange::Remove);

        assert_eq!(added, sent("400 800 [1200] 1600"));
        assert_eq!(removed, sent("400 [800] 1600"));
    }

    #[test]
    fn quick_choices_send_the_last_level() {
        let mut model = model_with_levels("400 800 [1600] 3200");
        let key = model.device_views[0].key;
        let before = model.device_views.clone();

        change(&mut model, LevelChange::Choose(0));
        let last = change(&mut model, LevelChange::Choose(3));
        update(&mut model, Msg::DevicesChanged(before));

        let chosen = "400 800 1600 [3200]";
        assert_eq!(last, Effect::ApplySetting(key, levels(chosen)));
        assert_eq!(shown_levels(&model), chosen, "an old report");
        let taken = model_with_levels(chosen).device_views;
        update(&mut model, Msg::DevicesChanged(taken));
        assert_eq!(model.pending_dpi, []);
        assert_eq!(shown_levels(&model), chosen);
    }

    #[test]
    fn click_on_the_level_in_use_changes_nothing() {
        let mut model = model_with(superlight(1600));

        assert_eq!(change(&mut model, LevelChange::Choose(2)), Effect::None);
        assert_eq!(model.pending_dpi, []);
    }

    #[test]
    fn failed_choice_shows_the_old_level() {
        let mut model = model_with_levels("400 800 [1600] 3200");
        change(&mut model, LevelChange::Choose(0));
        assert_eq!(shown_levels(&model), "[400] 800 1600 3200");

        let failed = DeviceFailure {
            device: model.device_views[0].key,
            setting: Some(SettingKind::DpiLevels),
            ..failure(FailedAction::Apply, FailureReason::TimedOut)
        };
        update(&mut model, Msg::ApplyFailed(failed));

        assert_eq!(shown_levels(&model), "400 800 [1600] 3200");
        assert_eq!(undoable(&model, &model.device_views[0]), None);
    }

    #[test]
    fn separate_axes_belong_to_the_level() {
        let mut model = model_with_levels("400 [800,900] 1600");
        let key = model.device_views[0].key;
        let sliders = |model: &Model| {
            let changes = messages(model).into_iter();
            let axes = changes.filter_map(|msg| match msg {
                Msg::SetDpi(_, axis, _) => Some(axis),
                _ => None,
            });
            axes.collect::<std::collections::HashSet<_>>().len()
        };
        assert_eq!(sliders(&model), 2);

        change(&mut model, LevelChange::Choose(0));
        assert_eq!(sliders(&model), 1);
        // The switch is turned on for this level alone.
        update(&mut model, Msg::SetSeparateXy(key, true));
        assert_eq!(sliders(&model), 2);
        change(&mut model, LevelChange::Choose(2));
        assert_eq!(sliders(&model), 1);
        change(&mut model, LevelChange::Choose(1));
        assert_eq!(sliders(&model), 2);

        let off = update(&mut model, Msg::SetSeparateXy(key, false));
        assert_eq!(off, Effect::ApplySetting(key, levels("400 [800] 1600")));
    }

    #[test]
    fn mouse_that_keeps_its_dpi_has_the_slider_alone() {
        let mut view = superlight(1600);
        view.supported
            .retain(|kind| *kind != SettingKind::DpiLevels);
        let mut model = model_with(view);
        let key = model.device_views[0].key;
        let dpi = Dpi::new(800).unwrap();

        let offered = messages(&model);
        let to_800 = set_dpi(&model, 800);
        let sent = update(&mut model, to_800);

        assert!(offered.iter().all(|msg| !matches!(msg, Msg::DpiLevel(..))));
        assert!(offered.iter().any(|msg| matches!(msg, Msg::SetDpi(..))));
        let both = Setting::DpiXy { x: dpi, y: dpi };
        assert_eq!(sent, Effect::ApplySetting(key, both));
    }

    #[test]
    fn view_app_problem_is_worded_in_language_and_dismissable() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wireless)));
        model.language = Language::Polish;
        update(
            &mut model,
            Msg::SaveFailed(crate::devices::SaveFailure::NoLocation),
        );

        let shown = texts(&model);
        let can_dismiss = messages(&model).contains(&Msg::DismissProblem);
        update(&mut model, Msg::DismissProblem);

        let strings = Language::Polish.strings();
        assert!(
            shown.contains(&strings.save_no_location.to_owned()),
            "{shown:?}"
        );
        assert!(can_dismiss);
        assert!(!texts(&model).contains(&strings.save_no_location.to_owned()));
    }

    #[test]
    fn view_while_searching_shows_searching_not_what_to_connect() {
        let mut model = Model::default();

        update(&mut model, Msg::SearchingDevices);

        let texts = texts(&model);
        let strings = model.strings();
        assert!(
            texts.contains(&strings.searching_devices.to_owned()),
            "{texts:?}"
        );
        assert!(
            !texts.contains(&strings.connect_device.to_owned()),
            "{texts:?}"
        );
    }

    /// Returns a model with the first sample device of `sample`, changed by `change`.
    fn model_with_changed(sample: SampleState, change: impl FnOnce(&mut DeviceView)) -> Model {
        let mut view = crate::sample::devices_in(sample).remove(0);
        change(&mut view);
        model_with(view)
    }

    fn mute(headset: &mut DeviceView) {
        for setting in &mut headset.settings {
            if let Setting::Headset(HeadsetSetting::MicMuted(is_muted)) = setting {
                *is_muted = true;
            }
        }
    }

    /// Shows that the last change of the first device failed.
    fn fail_a_change(model: &mut Model) {
        let failed = DeviceFailure {
            device: model.device_views[0].key,
            ..failure(FailedAction::Apply, FailureReason::TimedOut)
        };
        update(model, Msg::ApplyFailed(failed));
    }

    #[test]
    fn bar_state_without_a_report_of_the_worker_is_the_ids() {
        let model = Model {
            devices: vec![device("Test Mouse", DeviceKind::Mouse)],
            ..Model::default()
        };

        assert_eq!(bar_state(&model, 0), BarState::new("046d:c547"));
    }

    #[test]
    fn bar_state_of_a_failed_change_is_an_error_until_it_is_over() {
        for (language, text) in [(Language::English, "Error"), (Language::Polish, "Błąd")] {
            let mut model = model_with_changed(SampleState::Several, |_| {});
            model.language = language;
            let before = bar_state(&model, 0);
            fail_a_change(&mut model);

            assert_eq!(
                bar_state(&model, 0),
                BarState::new(text).tone(BarTone::Danger)
            );
            let device = model.device_views[0].key;
            update(&mut model, Msg::DismissFailure(device));
            assert_eq!(bar_state(&model, 0), before);
        }
    }

    #[test]
    fn bar_state_is_no_error_when_another_device_or_a_file_failed() {
        let views = crate::sample::devices_in(SampleState::Several);
        let mut model = Model::default();
        update(&mut model, Msg::DevicesChanged(views));
        fail_a_change(&mut model);
        assert_eq!(bar_state(&model, 2), BarState::new("62%"));

        update(&mut model, Msg::SaveFailed(SaveFailure::NoLocation));

        assert_eq!(bar_state(&model, 2), BarState::new("62%"));
    }

    #[test]
    fn bar_state_of_a_device_that_the_program_of_its_vendor_has_is_in_use() {
        for (language, text) in [(Language::English, "In use"), (Language::Polish, "Zajęte")] {
            let mut model =
                model_with_changed(SampleState::Keyboard, |view| view.connection = None);
            model.language = language;
            update(
                &mut model,
                Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]),
            );

            assert_eq!(bar_state(&model, 0), BarState::new(text));
        }
    }

    #[test]
    fn line_of_a_device_in_use_has_the_last_level_in_its_hint_and_on_its_page() {
        for language in Language::ALL {
            let mut model = model_with_changed(SampleState::Keyboard, |view| {
                view.connection = None;
                view.battery = Battery::new(40, false).ok();
            });
            model.language = language;
            update(
                &mut model,
                Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]),
            );
            let strings = model.strings();
            let line = format!("{} · {}", strings.in_use, (strings.battery_last)(40));

            let hint = bar_hint(&model, 0);

            assert_eq!(hint.lines().nth(1), Some(&*line), "{hint}");
            assert!(content_texts(&model).contains(&line), "{line}");
        }
    }

    #[test]
    fn bar_state_of_a_device_that_restarts_or_is_away_is_one_short_word() {
        for (language, restarts, away) in [
            (Language::English, "Restarting", "Offline"),
            (Language::Polish, "Restart", "Rozłączone"),
        ] {
            for (is_restarting, text) in [(true, restarts), (false, away)] {
                // The last level of its battery is low.
                let mut model = model_with_changed(SampleState::KeyboardAsleep, |view| {
                    view.restarts = is_restarting;
                    view.battery = Battery::new(5, false).ok();
                });
                model.language = language;

                assert_eq!(bar_state(&model, 0), BarState::new(text));
            }
        }
    }

    #[test]
    fn bar_state_of_a_battery_is_its_level_with_a_sign_when_low_or_charging() {
        let state = |percent, is_charging| {
            let model = model_with_changed(SampleState::Connected, |view| {
                view.battery = Battery::new(percent, is_charging).ok();
            });
            bar_state(&model, 0)
        };
        let low = BarState::new("15%")
            .tone(BarTone::Warning)
            .sign(Glyph::BATTERY_LOW);

        assert_eq!(state(15, false), low);
        assert_eq!(state(85, true), BarState::new("85%").sign(Glyph::CHARGING));
        // It needs nothing any more.
        assert_eq!(state(15, true), BarState::new("15%").sign(Glyph::CHARGING));
        assert_eq!(state(85, false), BarState::new("85%"));
    }

    #[test]
    fn bar_state_without_a_known_battery_is_the_connection() {
        use mygearpanel_core::Connection;

        for (language, words) in [
            (Language::English, ["Cable", "Wireless", "Bluetooth"]),
            (Language::Polish, ["Kabel", "Radio", "Bluetooth"]),
        ] {
            let connections = [
                Connection::Wired,
                Connection::Wireless,
                Connection::Bluetooth,
            ];
            for (connection, word) in connections.into_iter().zip(words) {
                let mut model = model_with_changed(SampleState::Connected, |view| {
                    view.connection = Some(connection);
                    view.battery = None;
                });
                model.language = language;

                assert_eq!(bar_state(&model, 0), BarState::new(word));
            }
        }
    }

    #[test]
    fn bar_state_says_what_counts_most_first() {
        let mut model = model_with_changed(SampleState::Keyboard, |view| {
            view.connection = None;
            view.restarts = true;
            view.battery = Battery::new(5, false).ok();
        });
        let strings = model.strings();
        let icue = Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]);
        update(&mut model, icue);
        fail_a_change(&mut model);
        assert_eq!(bar_state(&model, 0), BarState::new(strings.bar_in_use));

        update(&mut model, Msg::VendorAppsRunning(Vec::new()));
        assert_eq!(bar_state(&model, 0), BarState::new(strings.bar_restarting));

        model.device_views[0].restarts = false;
        assert_eq!(bar_state(&model, 0), BarState::new(strings.bar_offline));

        // The low battery keeps its sign beside the error.
        model.device_views[0].connection = Some(mygearpanel_core::Connection::Wireless);
        let error = BarState::new(strings.bar_error).tone(BarTone::Danger);
        let with_low_battery = error.warning_sign_before(Glyph::BATTERY_LOW);
        assert_eq!(bar_state(&model, 0), with_low_battery);

        let device = model.device_views[0].key;
        update(&mut model, Msg::DismissFailure(device));
        let low = BarState::new("5%")
            .tone(BarTone::Warning)
            .sign(Glyph::BATTERY_LOW);
        assert_eq!(bar_state(&model, 0), low);
    }

    #[test]
    fn bar_state_of_an_error_stands_before_what_else_a_connected_device_tells() {
        for battery in [Some((15, true)), Some((85, false)), None] {
            let mut model = model_with_changed(SampleState::Connected, |view| {
                view.battery =
                    battery.and_then(|(percent, charging)| Battery::new(percent, charging).ok());
            });
            fail_a_change(&mut model);

            let error = BarState::new("Error").tone(BarTone::Danger);
            assert_eq!(bar_state(&model, 0), error, "{battery:?}");
        }
    }

    #[test]
    fn bar_state_of_a_failed_device_that_is_away_is_offline_until_it_is_back() {
        let mut model = model_with_changed(SampleState::Connected, |_| {});
        fail_a_change(&mut model);
        let back = model.device_views.clone();
        let mut away = back.clone();
        away[0].connection = None;
        let message = failure_message(&model, &model.failures[0]);

        update(&mut model, Msg::DevicesChanged(away));
        assert_eq!(bar_state(&model, 0), BarState::new("Offline"));
        assert!(texts(&model).contains(&message), "the banner stays");

        update(&mut model, Msg::DevicesChanged(back));
        let error = BarState::new("Error").tone(BarTone::Danger);
        assert_eq!(bar_state(&model, 0), error);
    }

    #[test]
    fn hint_of_a_failed_device_with_a_low_battery_has_the_percent() {
        let mut model = model_with_changed(SampleState::Connected, |view| {
            view.battery = Battery::new(15, false).ok();
        });
        fail_a_change(&mut model);

        let hint = bar_hint(&model, 0);

        let low = model.strings().low_battery_title;
        assert!(hint.contains("15%") && hint.contains(low), "{hint}");
    }

    #[test]
    fn bar_state_has_the_sign_of_a_muted_microphone_while_the_headset_is_connected() {
        type Change = fn(&mut DeviceView);
        let error = BarState::new("Error").tone(BarTone::Danger);
        let low_error = error.clone().warning_sign_before(Glyph::BATTERY_LOW);
        // The state, then the same once a change failed.
        let changes: [(Change, BarState, BarState); 5] = [
            (
                |view| view.battery = Battery::new(15, false).ok(),
                BarState::new("15%")
                    .tone(BarTone::Warning)
                    .sign(Glyph::BATTERY_LOW),
                low_error,
            ),
            (
                |view| view.battery = Battery::new(50, true).ok(),
                BarState::new("50%").sign(Glyph::CHARGING),
                error.clone(),
            ),
            (|_| {}, BarState::new("48%"), error.clone()),
            // Its battery is not known, and it shows all the same.
            (
                |view| view.battery = None,
                BarState::new("Wireless"),
                error.clone(),
            ),
            (
                |view| {
                    view.battery = None;
                    view.connection = Some(mygearpanel_core::Connection::Wired);
                },
                BarState::new("Cable"),
                error,
            ),
        ];
        for (change, expected, failed) in changes {
            let mut model = model_with_changed(SampleState::HeadsetSimple, |view| {
                mute(view);
                change(view);
            });
            let muted = |state: BarState| state.warning_sign(Glyph::MIC_OFF);
            assert_eq!(bar_state(&model, 0), muted(expected));

            fail_a_change(&mut model);
            assert_eq!(bar_state(&model, 0), muted(failed));

            // Nobody knows then whether it still is.
            model.device_views[0].connection = None;
            assert_eq!(bar_state(&model, 0), BarState::new("Offline"));
        }
    }

    #[test]
    fn view_header_says_the_battery_or_without_one_how_the_device_is_connected() {
        use mygearpanel_core::Connection::{Wired, Wireless};

        for language in Language::ALL {
            // The connection, the battery with whether it charges, and what stands beside
            // the name then. "low" stands for the badge in place of it.
            for (connection, battery, expected) in [
                (Some(Wireless), Some((85, false)), "85%"),
                (Some(Wired), Some((64, true)), "charging"),
                (Some(Wired), None, "cable"),
                (Some(Wireless), Some((15, false)), "low"),
                (None, Some((85, false)), "away"),
                // While it is away a low level needs no attention.
                (None, Some((15, false)), "away"),
                (None, None, "not connected"),
            ] {
                let mut view = mouse(connection);
                view.battery =
                    battery.map(|(percent, charging)| Battery::new(percent, charging).unwrap());
                view.capabilities.battery = battery.is_some();
                let mut model = model_with(view);
                model.language = language;
                let strings = model.strings();
                let percent = battery.map_or(0, |(percent, _)| percent);
                let expected = match expected {
                    "charging" => (strings.battery_level)(percent, true),
                    "cable" => strings.connection_cable.to_owned(),
                    "low" => (strings.low_battery_badge)(percent),
                    "away" => format!(
                        "{} · {} · {}",
                        strings.not_answering,
                        (strings.battery_last)(percent),
                        strings.move_mouse
                    ),
                    "not connected" => strings.not_connected.to_owned(),
                    level => level.to_owned(),
                };

                let texts = content_texts(&model);

                // The name, then what stands beside it.
                assert_eq!(texts[1], expected, "{connection:?} {battery:?}: {texts:?}");
            }
        }
    }

    #[test]
    fn view_says_in_the_tab_device_where_the_settings_are_kept() {
        use crate::sample::{SampleState, devices_in};

        for language in Language::ALL {
            // The sample, whether it is connected, and who keeps its settings.
            for (sample, connected, keeper) in [
                (SampleState::Keyboard, true, Some("keyboard")),
                // The group has nothing to change, so it is the same while it is away.
                (SampleState::Keyboard, false, Some("keyboard")),
                (SampleState::Headset, true, Some("headset")),
                // One that tells no version of its firmware.
                (SampleState::HeadsetSimple, true, Some("headset")),
                (SampleState::Connected, true, None),
            ] {
                let mut view = devices_in(sample).remove(0);
                if !connected {
                    view.connection = None;
                }
                let key = view.key;
                let tabs = tabs_of(&view);
                let mut model = model_with(view);
                let memory = ControlChange::Source(Source::Device);
                update(&mut model, Msg::ChangeControl(key, memory));
                model.language = language;
                let strings = model.strings();
                let kept = keeper.map(|keeper| match keeper {
                    "headset" => strings.values_kept_by_headset,
                    _ => strings.values_kept_by_keyboard,
                });
                let both = [
                    strings.values_kept_by_headset,
                    strings.values_kept_by_keyboard,
                ];

                for (index, tab) in tabs.into_iter().enumerate() {
                    model.selected_tab = index;
                    let texts = content_texts(&model);

                    let said: Vec<&str> = both
                        .into_iter()
                        .filter(|kept| texts.iter().any(|text| text.contains(kept)))
                        .collect();
                    let expected = kept.filter(|_| tab == DeviceTab::Device);
                    assert_eq!(said, Vec::from_iter(expected), "{sample:?} {tab:?}");
                    if expected.is_some() {
                        // The name of the row, then its value.
                        let row = texts.windows(2).any(|pair| {
                            pair[0] == strings.settings && Some(pair[1].as_str()) == expected
                        });
                        assert!(row, "{sample:?}: {texts:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn view_header_of_a_mouse_that_is_away_says_what_helps() {
        let model = model_with(mouse(None));

        let texts = content_texts(&model);

        let strings = model.strings();
        // The name, then what stands beside it.
        assert_eq!(texts[0], "Test Mouse", "{texts:?}");
        assert_eq!(
            texts[1],
            format!(
                "{} · last 85% · {}",
                strings.not_answering, strings.move_mouse
            ),
            "{texts:?}"
        );
    }

    /// Returns the value the DPI number field shows.
    fn shown_dpi(model: &Model) -> String {
        let (root, _, field) = dpi_controls(model);
        let shown = root.draft(field, true).expect("a number field");
        shown.as_str().to_owned()
    }

    #[test]
    fn view_dpi_released_slider_shows_the_new_value_at_once() {
        let mut model = model_with(superlight(800));
        let (root, slider, _) = dpi_controls(&model);
        let msg = root
            .adjustment(slider, mygearpanel_ui::element::Adjust::To(0.5))
            .unwrap();

        let effect = update(&mut model, msg);

        // The worker has not reported 2560 yet; the page shows it anyway.
        assert!(matches!(effect, Effect::ApplySetting(..)));
        assert_eq!(shown_dpi(&model), "2560");
    }

    #[test]
    fn view_dpi_two_quick_arrow_presses_give_two_values() {
        use mygearpanel_ui::element::Edit;

        let mut model = model_with(superlight(20_000));
        let mut sent = Vec::new();
        for _ in 0..2 {
            // No report from the worker between the presses.
            let (root, _, field) = dpi_controls(&model);
            let msg = root.edit(field, Edit::Step(1)).unwrap();
            sent.push(msg.clone());
            update(&mut model, msg);
        }

        assert_eq!(sent, [set_dpi(&model, 20_125), set_dpi(&model, 20_250)]);
        assert_eq!(shown_dpi(&model), "20250");
    }

    #[test]
    fn view_dpi_rejected_value_reverts_and_taken_one_stays() {
        let mut model = model_with(superlight(800));
        let views = model.device_views.clone();

        let to_1200 = set_dpi(&model, 1200);

        update(&mut model, to_1200.clone());
        let rejected = DeviceFailure {
            device: model.device_views[0].key,
            ..failure(FailedAction::Apply, FailureReason::InvalidValue)
        };
        update(&mut model, Msg::ApplyFailed(rejected));

        assert_eq!(shown_dpi(&model), "800");

        // Taken: shown until the report, then the report says the same.
        update(&mut model, to_1200);
        update(&mut model, Msg::DevicesChanged(views));
        assert_eq!(shown_dpi(&model), "1200", "a report from before the apply");
        let taken = model_with_levels("400 [1200] 1600 3200").device_views;
        update(&mut model, Msg::DevicesChanged(taken));
        assert_eq!(model.pending_dpi, Vec::new());
        assert_eq!(shown_dpi(&model), "1200");
    }

    fn failure(action: FailedAction, reason: FailureReason) -> DeviceFailure {
        DeviceFailure {
            device: DeviceKey::new(0x046d, 0x40a9),
            action,
            setting: Some(mygearpanel_core::SettingKind::Dpi),
            reason,
        }
    }

    /// Returns the failures that the app tells of.
    fn failures(model: &Model) -> Vec<DeviceFailure> {
        model.failures.iter().map(|shown| shown.failure).collect()
    }

    #[test]
    fn update_worker_link_failure_is_not_shown() {
        for (action, reason) in [
            (FailedAction::Read, FailureReason::NotConnected),
            (FailedAction::Restore, FailureReason::TimedOut),
            (FailedAction::TakeControl, FailureReason::NotConnected),
            (FailedAction::Restore, FailureReason::NotConnected),
        ] {
            let mut model = Model::default();

            update(&mut model, Msg::ApplyFailed(failure(action, reason)));

            assert_eq!(failures(&model), [], "{action:?} {reason:?}");
        }
    }

    #[test]
    fn update_user_apply_or_other_failure_is_shown() {
        for (action, reason) in [
            (FailedAction::Apply, FailureReason::NotConnected),
            (FailedAction::Apply, FailureReason::TimedOut),
            (FailedAction::Save, FailureReason::NotConnected),
            (FailedAction::ChangeKeyColors, FailureReason::TimedOut),
            (FailedAction::ChangeKeyPair, FailureReason::NotConnected),
            (FailedAction::ChangeStoredKey, FailureReason::NotConnected),
            (FailedAction::Restore, FailureReason::Protocol),
            (FailedAction::Read, FailureReason::Transport),
        ] {
            let mut model = Model::default();
            let failure = failure(action, reason);

            update(&mut model, Msg::ApplyFailed(failure));

            assert_eq!(failures(&model), [failure]);
        }
    }

    #[test]
    fn update_failure_over_hides_only_its_own_message() {
        let shown = failure(FailedAction::Restore, FailureReason::Protocol);
        let later = failure(FailedAction::Restore, FailureReason::TimedOut);
        let other = failure(FailedAction::Apply, FailureReason::Protocol);
        let mut model = Model::default();
        update(&mut model, Msg::ApplyFailed(shown));
        // Not shown: the worker tries it again.
        update(&mut model, Msg::ApplyFailed(later));

        update(&mut model, Msg::FailureOver(other));
        let after_other = failures(&model);
        update(&mut model, Msg::FailureOver(later));

        assert_eq!(after_other, [shown]);
        assert_eq!(failures(&model), []);
    }

    /// Returns a model with the sample devices of different kinds, and those.
    fn model_with_several() -> (Model, Vec<DeviceView>) {
        let views = crate::sample::devices_in(SampleState::Several);
        let mut model = Model::default();
        update(&mut model, Msg::DevicesChanged(views.clone()));
        (model, views)
    }

    /// Returns a failed change of the DPI of the device `view`.
    fn failure_on(view: &DeviceView, reason: FailureReason) -> DeviceFailure {
        DeviceFailure {
            device: view.key,
            ..failure(FailedAction::Apply, reason)
        }
    }

    /// Returns the message about `failure` on the page of its device, `view`.
    fn told(view: &DeviceView, failure: DeviceFailure) -> String {
        mouse_page::failure_text(failure, Some(view), Language::English.strings())
    }

    /// Returns what the page of the device at `index` shows beside the bar, each text
    /// with its place.
    fn page_of(model: &mut Model, index: usize) -> Vec<(String, mygearpanel_ui::Rect)> {
        update(model, Msg::SelectDevice(index));
        let bar = Theme::dark().metrics.sidebar_width;
        let canvas = painted(model);
        let texts = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Text { text, rect, .. } if rect.x >= bar => Some((text.clone(), *rect)),
            _ => None,
        });
        texts.collect()
    }

    /// Returns whether the page of the device at `index` shows `text`.
    fn tells(model: &mut Model, index: usize, text: &str) -> bool {
        page_of(model, index).iter().any(|(shown, _)| shown == text)
    }

    #[test]
    fn two_failed_devices_each_tell_their_own_on_their_own_page() {
        let (mut model, views) = model_with_several();
        let first = failure_on(&views[0], FailureReason::TimedOut);
        let second = failure_on(&views[1], FailureReason::Protocol);
        update(&mut model, Msg::ApplyFailed(first));
        update(&mut model, Msg::ApplyFailed(second));
        let [first, second] = [told(&views[0], first), told(&views[1], second)];

        let error = BarState::new("Error").tone(BarTone::Danger);
        assert_eq!(bar_state(&model, 0), error);
        assert_eq!(bar_state(&model, 1), error);
        assert!(tells(&mut model, 0, &first) && !tells(&mut model, 0, &second));
        assert!(tells(&mut model, 1, &second) && !tells(&mut model, 1, &first));
    }

    #[test]
    fn failure_moves_nothing_on_the_page_of_another_device() {
        let (mut model, views) = model_with_several();
        let before = page_of(&mut model, 0);

        let failed = failure_on(&views[1], FailureReason::TimedOut);
        update(&mut model, Msg::ApplyFailed(failed));

        assert_eq!(page_of(&mut model, 0), before);
    }

    #[test]
    fn failure_of_a_device_that_left_shows_on_every_page_until_it_is_back() {
        let (mut model, views) = model_with_several();
        let failed = failure_on(&views[1], FailureReason::TimedOut);
        update(&mut model, Msg::ApplyFailed(failed));
        let own = told(&views[1], failed);
        let failure_of_device = model.strings().failure_of_device;
        let text = failure_of_device(&views[1].info.name, &own);
        let others = vec![views[0].clone(), views[2].clone()];

        update(&mut model, Msg::DevicesChanged(others.clone()));
        assert!(tells(&mut model, 0, &text) && tells(&mut model, 1, &text));
        update(&mut model, Msg::ShowPage(Page::Settings));
        assert!(!texts(&model).contains(&text), "not in the settings");
        update(&mut model, Msg::ShowPage(Page::Main));
        update(&mut model, Msg::DevicesChanged(Vec::new()));
        assert!(texts(&model).contains(&text), "on the page without devices");

        update(&mut model, Msg::DevicesChanged(views.clone()));
        assert!(!tells(&mut model, 0, &text), "it has its own page again");
        assert!(tells(&mut model, 1, &own), "which needs no name");

        update(&mut model, Msg::DevicesChanged(others));
        update(&mut model, Msg::DismissFailure(views[1].key));
        assert!(!tells(&mut model, 0, &text));
    }

    #[test]
    fn failure_told_after_its_device_left_has_its_name_and_number() {
        let (mut model, mut views) = model_with_several();
        let mut twin = views[0].clone();
        twin.info.product_id += 1;
        twin.key = DeviceKey::new(twin.info.vendor_id, twin.info.product_id);
        views.push(twin.clone());
        update(&mut model, Msg::DevicesChanged(views.clone()));
        views.pop();
        update(&mut model, Msg::DevicesChanged(views.clone()));
        // Another report without it must not forget the name.
        update(&mut model, Msg::DevicesChanged(views));

        let failed = failure_on(&twin, FailureReason::TimedOut);
        update(&mut model, Msg::ApplyFailed(failed));

        let strings = Language::English.strings();
        let text = mouse_page::failure_text(failed, None, strings);
        let name = format!("{} (2)", twin.info.name);
        let told = (strings.failure_of_device)(&name, &text);
        assert!(tells(&mut model, 0, &told), "{told}");
    }

    #[test]
    fn failure_that_is_over_drops_that_of_its_device_only() {
        let (mut model, views) = model_with_several();
        let first = failure_on(&views[0], FailureReason::TimedOut);
        let second = failure_on(&views[1], FailureReason::Protocol);
        update(&mut model, Msg::ApplyFailed(first));
        update(&mut model, Msg::ApplyFailed(second));

        update(&mut model, Msg::FailureOver(second));

        assert!(tells(&mut model, 0, &told(&views[0], first)));
        assert!(!tells(&mut model, 1, &told(&views[1], second)));
    }

    #[test]
    fn second_failure_of_a_device_takes_the_place_of_the_first() {
        let (mut model, views) = model_with_several();
        let first = failure_on(&views[0], FailureReason::TimedOut);
        let second = failure_on(&views[0], FailureReason::Protocol);
        update(&mut model, Msg::ApplyFailed(first));
        update(&mut model, Msg::ApplyFailed(second));

        assert!(!tells(&mut model, 0, &told(&views[0], first)));
        assert!(tells(&mut model, 0, &told(&views[0], second)));
        update(&mut model, Msg::DismissFailure(views[0].key));
        assert!(!texts(&model).contains(&model.strings().dismiss.to_owned()));
    }

    #[test]
    fn refused_change_of_keys_names_its_own_device() {
        for action in [
            FailedAction::ChangeKeyColors,
            FailedAction::ChangeKeyPair,
            FailedAction::ChangeStoredKey,
        ] {
            let (mut model, views) = model_with_several();
            let earlier = failure_on(&views[0], FailureReason::TimedOut);
            update(&mut model, Msg::ApplyFailed(earlier));
            let refused = DeviceFailure {
                action,
                setting: None,
                ..failure_on(&views[1], FailureReason::Protocol)
            };

            update(&mut model, Msg::ApplyFailed(refused));

            let text = told(&views[1], refused);
            assert!(tells(&mut model, 1, &text), "{action:?}");
        }
    }

    #[test]
    fn message_about_a_file_not_saved_does_not_hide_a_failure() {
        let (mut model, views) = model_with_several();
        let failed = failure_on(&views[0], FailureReason::TimedOut);
        update(&mut model, Msg::ApplyFailed(failed));
        update(&mut model, Msg::SaveFailed(SaveFailure::NoLocation));
        let [failed, unsaved] = [
            told(&views[0], failed),
            model.strings().save_no_location.to_owned(),
        ];

        assert!(tells(&mut model, 0, &failed) && tells(&mut model, 0, &unsaved));
        assert!(tells(&mut model, 1, &unsaved), "on every page");
        update(&mut model, Msg::DismissProblem);
        assert!(tells(&mut model, 0, &failed) && !tells(&mut model, 0, &unsaved));
    }

    #[test]
    fn update_failed_change_of_keys_leaves_the_light_that_waits() {
        for action in [
            FailedAction::ChangeKeyColors,
            FailedAction::ChangeKeyPair,
            FailedAction::ChangeStoredKey,
        ] {
            let mut failure = failure(action, FailureReason::Protocol);
            failure.setting = None;
            let light = "on wave 100 3 right rainbow".parse().unwrap();
            let mut model = Model::default();
            model.pending_stored_light.push((failure.device, light));

            update(&mut model, Msg::ApplyFailed(failure));

            assert_eq!(model.pending_stored_light, [(failure.device, light)]);
        }
    }

    #[test]
    fn update_toggle_help_shows_one_explanation_at_a_time() {
        let mut model = model_with(mouse(None));
        let strings = model.strings();
        let shows = |model: &Model, text: &str| texts(model).iter().any(|t| t.contains(text));
        assert!(!shows(&model, strings.dpi_hint));

        update(&mut model, Msg::ToggleHelp(HelpTopic::Sensitivity));
        assert!(shows(&model, strings.dpi_hint));

        update(&mut model, Msg::ToggleHelp(HelpTopic::Surface));
        assert!(shows(&model, strings.lift_off_auto_hint));
        assert!(!shows(&model, strings.dpi_hint));

        update(&mut model, Msg::ToggleHelp(HelpTopic::Surface));
        assert!(!shows(&model, strings.lift_off_auto_hint));
    }

    #[test]
    fn view_sensitivity_help_tells_of_levels_only_with_them() {
        let shows_levels = |has_levels: bool| {
            let mut view = mouse(Some(mygearpanel_core::Connection::Wired));
            if !has_levels {
                view.supported
                    .retain(|kind| *kind != SettingKind::DpiLevels);
            }
            let mut model = model_with(view);
            update(&mut model, Msg::ToggleHelp(HelpTopic::Sensitivity));
            let help = model.strings().levels_help;
            texts(&model).iter().any(|text| text.contains(help))
        };

        assert!(shows_levels(true));
        assert!(!shows_levels(false));
    }

    #[test]
    fn view_rate_help_tells_of_the_battery_only_with_one() {
        let shows_battery = |battery| {
            let mut view = mouse(Some(mygearpanel_core::Connection::Wired));
            view.capabilities.battery = battery;
            let mut model = model_with(view);
            click_the_tab_device(&mut model);
            update(&mut model, Msg::ToggleHelp(HelpTopic::PollingRate));
            let hint = model.strings().polling_rate_battery_hint;
            texts(&model).iter().any(|text| text.contains(hint))
        };

        assert!(shows_battery(true));
        assert!(!shows_battery(false));
    }

    #[test]
    fn update_hiding_the_window_closes_the_explanation() {
        let mut model = model_with(mouse(None));
        update(&mut model, Msg::ToggleHelp(HelpTopic::PollingRate));

        update(&mut model, Msg::WindowVisible(false));

        assert_eq!(model.open_help, None);
    }

    #[test]
    fn update_leaving_a_tab_closes_the_explanation() {
        let keyboard = crate::sample::devices_in(crate::sample::SampleState::Keyboard).remove(0);
        let mut model = model_with(keyboard);
        update(&mut model, Msg::SelectTab(1));
        update(&mut model, Msg::ToggleHelp(HelpTopic::PollingRate));

        update(&mut model, Msg::SelectTab(0));

        assert_eq!(model.open_help, None);
    }

    #[test]
    fn view_of_keyboard_that_restarts_says_so() {
        let mut keyboard =
            crate::sample::devices_in(crate::sample::SampleState::Keyboard).remove(0);
        keyboard.connection = None;
        keyboard.restarts = true;
        let model = model_with(keyboard);

        let texts = texts(&model);

        let strings = model.strings();
        assert!(!texts.contains(&strings.connect_keyboard.to_owned()));
        assert!(texts.contains(&strings.bar_restarting.to_owned()));
        assert!(texts.contains(&strings.restarting.to_owned()), "the title");
        assert!(!texts.contains(&strings.bar_offline.to_owned()));
        assert!(!texts.contains(&strings.not_connected.to_owned()));
    }

    #[test]
    fn view_surface_help_tells_of_automatic_surface_mode() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wireless)));
        update(&mut model, Msg::ToggleHelp(HelpTopic::Surface));

        let texts = texts(&model);

        let hint = model.strings().lift_off_auto_hint;
        assert!(texts.iter().any(|text| text.contains(hint)), "{texts:?}");
    }

    #[test]
    fn update_select_device_resets_selected_tab() {
        let mut model = Model::new(
            Page::Settings,
            Language::English,
            vec![
                device("A", DeviceKind::Mouse),
                device("B", DeviceKind::Mouse),
            ],
            Preferences::default(),
        );
        model.selected_tab = 1;

        update(&mut model, Msg::SelectDevice(1));

        assert_eq!(model.page, Page::Main);
        assert_eq!(model.selected_device, 1);
        assert_eq!(model.selected_tab, 0);
    }

    #[test]
    fn update_devices_changed_clamps_selected_device_and_tab() {
        let mut model = Model::new(
            Page::Main,
            Language::English,
            vec![
                device("A", DeviceKind::Mouse),
                device("B", DeviceKind::Mouse),
            ],
            Preferences::default(),
        );
        model.selected_device = 1;
        model.selected_tab = 1;

        update(&mut model, Msg::DevicesChanged(Vec::new()));

        assert_eq!(model.selected_device, 0);
        assert_eq!(model.selected_tab, 0);
    }

    /// Returns a connected mouse with product ID `product`, so a list can
    /// hold several different devices.
    fn mouse_with_product(product: u16) -> DeviceView {
        let mut view = mouse(Some(mygearpanel_core::Connection::Wireless));
        view.key = DeviceKey::new(0x046d, product);
        view.info.product_id = product;
        view
    }

    #[test]
    fn update_devices_changed_selection_follows_the_device_when_one_before_it_goes() {
        let mut model = Model::default();
        update(
            &mut model,
            Msg::DevicesChanged(vec![
                mouse_with_product(1),
                mouse_with_product(2),
                mouse_with_product(3),
            ]),
        );
        update(&mut model, Msg::SelectDevice(2));

        update(
            &mut model,
            Msg::DevicesChanged(vec![mouse_with_product(2), mouse_with_product(3)]),
        );

        assert_eq!(model.selected_device, 1);
        assert_eq!(model.device_views[1].info.product_id, 3);
    }

    #[test]
    fn update_devices_changed_selected_device_gone_selects_the_first_and_its_tab() {
        let mut model = Model::default();
        update(
            &mut model,
            Msg::DevicesChanged(vec![mouse_with_product(1), mouse_with_product(2)]),
        );
        update(&mut model, Msg::SelectDevice(0));
        model.selected_tab = 1;

        // The selected one is gone and the other moves to its index.
        update(&mut model, Msg::DevicesChanged(vec![mouse_with_product(2)]));

        assert_eq!(model.selected_device, 0);
        assert_eq!(model.selected_tab, 0);
        assert_eq!(model.device_views[0].info.product_id, 2);
    }

    /// Returns the vertical places of the selected items of the bar, which alone are filled.
    fn selected_items(model: &Model) -> Vec<f32> {
        use mygearpanel_ui::canvas::{DrawCall, Fill};

        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let mut root = view(model);
        root.layout(
            mygearpanel_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
            &mut canvas,
            &theme,
        );
        root.paint(
            &mut canvas,
            &theme,
            &mygearpanel_ui::element::Interaction::default(),
        );
        canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. }
                    if *fill == Fill::Solid(theme.colors.control)
                        && rect.right() < theme.metrics.sidebar_width =>
                {
                    Some(rect.y)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn view_without_devices_the_first_item_of_the_bar_leads_to_the_desk() {
        for searching in [false, true] {
            let mut model = settings_model();
            model.searching = searching;

            let strings = model.strings();
            assert_eq!(texts(&model)[..2], [strings.desk, strings.settings]);

            let messages = messages(&model);

            assert!(
                messages.contains(&Msg::ShowPage(Page::Home)),
                "searching {searching}: {messages:?}"
            );
        }
    }

    #[test]
    fn view_without_devices_the_empty_line_is_selected_on_the_main_page_only() {
        let main = Model::default();
        let settings = settings_model();

        let on_main = selected_items(&main);
        let on_settings = selected_items(&settings);

        // The empty-state item is at the top of the bar, Settings at the
        // bottom.
        assert_eq!(on_main.len(), 1, "{on_main:?}");
        assert!(on_main[0] < 400.0, "{on_main:?}");
        assert_eq!(on_settings.len(), 1, "{on_settings:?}");
        assert!(on_settings[0] > 400.0, "{on_settings:?}");
    }

    #[test]
    fn update_devices_changed_keeps_the_open_tab_when_one_before_it_appears_or_goes() {
        let with_all = crate::sample::devices_in(crate::sample::SampleState::KeyboardOneColor);
        let mut without_lighting = with_all.clone();
        without_lighting[0].capabilities.lighting = None;
        without_lighting[0].supported.clear();
        let mut model = Model::default();
        update(&mut model, Msg::DevicesChanged(without_lighting.clone()));
        let oled = tabs_of(&without_lighting[0])
            .iter()
            .position(|&tab| tab == DeviceTab::Display);
        update(&mut model, Msg::SelectTab(oled.unwrap()));

        update(&mut model, Msg::DevicesChanged(with_all.clone()));

        assert_ne!(tabs_of(&with_all[0])[0], DeviceTab::Display);
        assert_eq!(open_tab(&model), Some(DeviceTab::Display));

        update(&mut model, Msg::DevicesChanged(without_lighting));

        assert_eq!(open_tab(&model), Some(DeviceTab::Display));
    }

    #[test]
    fn update_select_tab_out_of_range_is_ignored() {
        let mut model = model_with(mouse(Some(mygearpanel_core::Connection::Wireless)));

        update(&mut model, Msg::SelectTab(9));

        assert_eq!(model.selected_tab, 0);
    }

    #[test]
    fn view_of_a_device_with_one_tab_hides_tab_bar() {
        let mut headset = mouse(Some(mygearpanel_core::Connection::Wireless));
        headset.info.kind = DeviceKind::Headset;
        headset.capabilities.battery = false;
        headset.supported.clear();
        assert_eq!(tabs_of(&headset), [DeviceTab::Device]);
        let model = model_with(headset);

        assert!(
            !messages(&model)
                .iter()
                .any(|msg| matches!(msg, Msg::SelectTab(_)))
        );
    }

    #[test]
    fn device_tabs_follow_what_can_be_controlled() {
        let mut keyboard = crate::sample::devices_in(SampleState::Keyboard).remove(0);
        keyboard.supported.clear();
        keyboard.capabilities.lighting = None;
        let mut tabs_with = |control| {
            keyboard.control = control;
            tabs_of(&keyboard)
        };
        let lights_alone = ControlCapabilities::default();
        let with_keys = ControlCapabilities {
            keys: true,
            ..lights_alone
        };

        assert_eq!(tabs_with(None), [DeviceTab::Keys, DeviceTab::Device]);
        assert_eq!(
            tabs_with(Some(lights_alone)),
            [DeviceTab::Lighting, DeviceTab::Keys, DeviceTab::Device]
        );
        assert_eq!(
            tabs_with(Some(with_keys)),
            [DeviceTab::Lighting, DeviceTab::Keys, DeviceTab::Device]
        );
    }

    #[test]
    fn device_tabs_for_keyboard_follow_supported_domains() {
        let mut keyboard = DeviceView {
            short_name: None,
            key: DeviceKey::new(0x1038, 0x1610),
            info: DeviceInfo {
                vendor_id: 0x1038,
                product_id: 0x1610,
                name: "Apex Pro".to_owned(),
                kind: DeviceKind::Keyboard,
            },
            connection: Some(mygearpanel_core::Connection::Wired),
            last_connection: mygearpanel_core::Connection::Wired,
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
            capabilities: mygearpanel_core::Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: Some(mygearpanel_core::OledSpec {
                    width: 128,
                    height: 40,
                }),
                lighting: Some(mygearpanel_core::LightingCapabilities {
                    static_color: true,
                    onboard: true,
                    brightness: mygearpanel_core::BrightnessControl::StaticColorOnly,
                    stored: None,
                }),
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            },
            supported: vec![SettingKind::Brightness, SettingKind::Lighting],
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
        };

        assert_eq!(
            tabs_of(&keyboard),
            vec![DeviceTab::Lighting, DeviceTab::Display, DeviceTab::Device]
        );

        keyboard.supported.clear();
        keyboard.capabilities.lighting = None;
        assert_eq!(
            tabs_of(&keyboard),
            vec![DeviceTab::Display, DeviceTab::Device]
        );
    }

    #[test]
    fn view_keyboard_shows_title_and_status_without_settings_or_empty_state() {
        let keyboard = DeviceView {
            short_name: None,
            key: DeviceKey::new(0x046d, 0xc339),
            info: DeviceInfo {
                vendor_id: 0x046d,
                product_id: 0xc339,
                name: "Test Keyboard".to_owned(),
                kind: DeviceKind::Keyboard,
            },
            connection: Some(mygearpanel_core::Connection::Wired),
            last_connection: mygearpanel_core::Connection::Wired,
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
            capabilities: mygearpanel_core::Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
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
        };
        let model = model_with(keyboard);
        let strings = model.strings();

        let rendered = texts(&model);

        assert!(
            rendered.contains(&"Test Keyboard".to_owned()),
            "{rendered:?}"
        );
        assert!(
            rendered.contains(&strings.connection_cable.to_owned()),
            "{rendered:?}"
        );
        assert!(
            !rendered.contains(&strings.connect_device.to_owned()),
            "{rendered:?}"
        );
        assert!(
            !rendered.contains(&strings.sensitivity.to_owned()),
            "{rendered:?}"
        );
        assert!(
            !messages(&model)
                .iter()
                .any(|msg| matches!(msg, Msg::SelectTab(_)))
        );
    }

    #[test]
    fn device_glyph_differs_per_kind() {
        assert_ne!(
            device_glyph(DeviceKind::Mouse),
            device_glyph(DeviceKind::Headset)
        );
    }

    /// Returns a connected mouse named `name` with product ID `product` and
    /// `battery` percent, not charging (`None`: no battery).
    fn battery_mouse(name: &str, product: u16, battery: Option<u8>) -> DeviceView {
        let mut view = mouse_with_product(product);
        view.info.name = name.to_owned();
        view.battery =
            battery.map(|percent| mygearpanel_core::Battery::new(percent, false).unwrap());
        view.capabilities.battery = battery.is_some();
        view
    }

    #[test]
    fn worker_is_told_what_the_user_sees() {
        let mut model = model_with(superlight(800));
        assert_eq!(shown(&model), Shown::Nothing, "the window starts hidden");

        let effect = update(&mut model, Msg::WindowVisible(true));
        assert_eq!(effect, Effect::None);
        assert_eq!(shown(&model), Shown::Device(superlight(800).key));
        update(&mut model, Msg::ShowPage(Page::Settings));
        assert_eq!(shown(&model), Shown::Window);
        update(&mut model, Msg::WindowVisible(false));

        assert_eq!(shown(&model), Shown::Nothing);
    }

    #[test]
    fn shell_state_has_widget_only_for_devices_with_battery_and_switch_on() {
        let hidden = battery_mouse("Hidden", 2, Some(60));
        let mut model = Model::default();
        update(
            &mut model,
            Msg::DevicesChanged(vec![
                battery_mouse("Shown", 1, Some(85)),
                hidden.clone(),
                battery_mouse("Wired", 3, None),
            ]),
        );
        update(&mut model, Msg::SetShowOnTaskbar(hidden.key, false));

        let state = shell_state(&model);

        assert_eq!(state.widgets.len(), 1, "{state:?}");
        let widget = &state.widgets[0];
        assert_eq!(widget.id, 0x046d_0001);
        assert_eq!(
            widget.badge,
            BatteryBadge::new(device_glyph(DeviceKind::Mouse), 85, false)
        );
        assert_eq!(widget.tooltip, "Shown 85%");
        assert_eq!(widget.on_click, Msg::OpenDevice(DeviceKey::new(0x046d, 1)));
    }

    #[test]
    fn shell_state_of_a_device_not_connected_shows_its_last_battery() {
        for (language, expected) in [
            (Language::English, "Mouse: not connected, last 85%"),
            (Language::Polish, "Mouse: brak połączenia, ostatnio 85%"),
        ] {
            let connected = battery_mouse("Mouse", 1, Some(85));
            let mut off = connected.clone();
            off.connection = None;
            let never_seen = {
                let mut view = battery_mouse("Unseen", 2, None);
                view.connection = None;
                view
            };
            let mut model = Model {
                language,
                ..Model::default()
            };
            update(&mut model, Msg::DevicesChanged(vec![connected]));
            let id = shell_state(&model).widgets[0].id;
            update(&mut model, Msg::DevicesChanged(vec![off, never_seen]));

            let state = shell_state(&model);

            assert_eq!(state.widgets.len(), 1, "{state:?}");
            let widget = &state.widgets[0];
            assert_eq!(widget.id, id);
            assert_eq!(
                widget.badge,
                BatteryBadge::not_connected(device_glyph(DeviceKind::Mouse), 85)
            );
            assert_eq!(widget.tooltip, expected);
            assert_eq!(
                state.tray_lines,
                vec![TrayLine {
                    widget: Some(id),
                    text: expected.to_owned(),
                }]
            );
        }
    }

    #[test]
    fn shell_state_keeps_the_order_of_the_bar() {
        let mut model = Model::default();
        update(
            &mut model,
            Msg::DevicesChanged(vec![
                battery_mouse("B", 7, Some(40)),
                battery_mouse("A", 3, Some(90)),
                battery_mouse("C", 5, Some(10)),
            ]),
        );

        let state = shell_state(&model);

        let ids: Vec<WidgetId> = state.widgets.iter().map(|widget| widget.id).collect();
        let tooltips: Vec<&str> = state
            .widgets
            .iter()
            .map(|widget| widget.tooltip.as_str())
            .collect();
        assert_eq!(ids, vec![0x046d_0007, 0x046d_0003, 0x046d_0005]);
        assert_eq!(tooltips, vec!["B 40%", "A 90%", "C 10%"]);
    }

    #[test]
    fn shell_state_tray_lines_cover_every_battery_device() {
        let hidden = battery_mouse("Hidden", 2, Some(60));
        let mut model = Model::default();
        update(
            &mut model,
            Msg::DevicesChanged(vec![
                battery_mouse("Shown", 1, Some(85)),
                battery_mouse("Wired", 3, None),
                hidden.clone(),
            ]),
        );
        update(&mut model, Msg::SetShowOnTaskbar(hidden.key, false));
        let strings = model.strings();

        let state = shell_state(&model);

        assert_eq!(
            state.tray_lines,
            vec![
                TrayLine {
                    widget: Some(0x046d_0001),
                    text: "Shown 85%".to_owned(),
                },
                TrayLine {
                    widget: None,
                    text: "Hidden 60%".to_owned(),
                },
            ]
        );
        assert_eq!(state.tray_more, vec!["+1 more", "+2 more"]);
        assert_eq!(state.tray_title, APP_NAME);
        assert_eq!(state.on_tray_click, Msg::ShowWindow);
        assert_eq!(state.on_shown_by_another_copy, Msg::ShowWindow);
        assert_eq!(
            state.menu,
            vec![
                MenuItem {
                    label: strings.tray_open.to_owned(),
                    msg: Msg::ShowWindow,
                },
                MenuItem {
                    label: strings.tray_exit.to_owned(),
                    msg: Msg::Exit,
                },
            ]
        );
    }

    #[test]
    fn set_show_on_taskbar_updates_preferences_and_saves() {
        let device = battery_mouse("Mouse", 1, Some(85));
        let mut model = model_with(device.clone());

        let off = update(&mut model, Msg::SetShowOnTaskbar(device.key, false));
        assert_eq!(off, Effect::SavePreferences);
        assert!(!model.preferences.show_on_taskbar(device.key));
        assert_eq!(shell_state(&model).widgets, Vec::new());

        let on = update(&mut model, Msg::SetShowOnTaskbar(device.key, true));
        assert_eq!(on, Effect::SavePreferences);
        assert!(model.preferences.show_on_taskbar(device.key));
    }

    #[test]
    fn device_whose_widget_is_switched_off_is_not_on_the_taskbar() {
        let device = battery_mouse("Mouse", 1, None);
        let mut model = model_with(device.clone());
        assert_eq!(on_taskbar(&model), BTreeSet::from([device.key]));

        update(&mut model, Msg::SetShowOnTaskbar(device.key, false));

        assert_eq!(on_taskbar(&model), BTreeSet::new());
    }

    #[test]
    fn set_low_battery_changes_the_badge_and_the_notification_but_notifies_later() {
        let device = battery_mouse("Mouse", 1, Some(25));
        let mut model = model_with(device.clone());

        let effect = update(&mut model, Msg::SetLowBattery(device.key, 30));

        assert_eq!(effect, Effect::SavePreferences);
        assert_eq!(model.preferences.low_battery(device.key), 30);
        let badge = BatteryBadge::new(Glyph::MOUSE, 25, false).low_at(30);
        assert_eq!(shell_state(&model).widgets[0].badge, badge);
        // The user has just seen the level, so nothing more is said about it.
        let next = battery_mouse("Mouse", 1, Some(24));
        let effect = update(&mut model, Msg::DevicesChanged(vec![next]));
        assert_eq!(effect, Effect::None);

        update(&mut model, Msg::SetLowBattery(device.key, 10));
        let low = battery_mouse("Mouse", 1, Some(10));
        let effect = update(&mut model, Msg::DevicesChanged(vec![low]));

        assert!(matches!(effect, Effect::Notify { .. }), "{effect:?}");
    }

    #[test]
    fn set_close_to_tray_updates_preferences_and_saves() {
        let mut model = Model::default();

        let effect = update(&mut model, Msg::SetCloseToTray(false));

        assert_eq!(effect, Effect::SavePreferences);
        assert!(!model.preferences.close_to_tray);
    }

    #[test]
    fn set_start_with_windows_updates_preferences_and_asks_to_apply() {
        let mut model = Model::default();

        let effect = update(&mut model, Msg::SetStartWithWindows(false));

        assert_eq!(effect, Effect::SetStartWithWindows(false));
        assert!(!model.preferences.start_with_windows);
    }

    #[test]
    fn open_device_selects_it_and_shows_window() {
        let second = battery_mouse("Second", 2, Some(50));
        let mut model = Model::new(
            Page::Settings,
            Language::English,
            Vec::new(),
            Preferences::default(),
        );
        update(
            &mut model,
            Msg::DevicesChanged(vec![battery_mouse("First", 1, Some(80)), second.clone()]),
        );

        let effect = update(&mut model, Msg::OpenDevice(second.key));

        assert_eq!(effect, Effect::ShowWindow);
        assert_eq!(model.page, Page::Main);
        assert_eq!(model.selected_device, 1);
    }

    #[test]
    fn open_device_already_on_its_page_toggles_window() {
        let mut model = Model::default();
        let mouse = battery_mouse("First", 1, Some(80));
        update(&mut model, Msg::DevicesChanged(vec![mouse.clone()]));
        model.page = Page::Main;

        assert_eq!(
            update(&mut model, Msg::OpenDevice(mouse.key)),
            Effect::ToggleWindow
        );

        model.page = Page::Settings;
        assert_eq!(
            update(&mut model, Msg::OpenDevice(mouse.key)),
            Effect::ShowWindow
        );
    }

    #[test]
    fn open_unknown_device_only_shows_window() {
        let mut model = settings_model();

        let effect = update(&mut model, Msg::OpenDevice(DeviceKey::new(0x046d, 9)));

        assert_eq!(effect, Effect::ShowWindow);
        assert_eq!(model.page, Page::Settings);
    }

    #[test]
    fn show_window_and_exit_ask_the_caller() {
        let mut model = Model::default();

        assert_eq!(update(&mut model, Msg::ShowWindow), Effect::ShowWindow);
        assert_eq!(update(&mut model, Msg::Exit), Effect::Exit);
    }

    #[test]
    fn devices_changed_to_low_battery_notifies_once() {
        let mut model = Model::default();
        let strings = model.strings();
        let high = vec![
            battery_mouse("A", 1, Some(50)),
            battery_mouse("B", 2, Some(60)),
        ];
        let low = vec![
            battery_mouse("A", 1, Some(15)),
            battery_mouse("B", 2, Some(20)),
        ];

        let first = update(&mut model, Msg::DevicesChanged(high));
        let dropped = update(&mut model, Msg::DevicesChanged(low.clone()));
        let again = update(&mut model, Msg::DevicesChanged(low));

        assert_eq!(first, Effect::None);
        assert_eq!(
            dropped,
            Effect::Notify {
                title: strings.low_battery_title.to_owned(),
                body: "A 15%, B 20%".to_owned(),
            }
        );
        assert_eq!(again, Effect::None);
    }

    /// Returns the mouse "A" that charges at `percent`.
    fn charging_mouse(percent: u8) -> DeviceView {
        let mut view = battery_mouse("A", 1, None);
        view.battery = Battery::new(percent, true).ok();
        view
    }

    #[test]
    fn devices_changed_to_charged_notifies_once() {
        let mut model = model_with(charging_mouse(90));
        let mut change = |views| update(&mut model, Msg::DevicesChanged(views));

        assert_eq!(change(vec![charging_mouse(99)]), Effect::None);
        assert_eq!(
            change(vec![charging_mouse(100)]),
            Effect::Notify {
                title: "You can unplug it now".to_owned(),
                body: "A 100%".to_owned(),
            }
        );
        assert_eq!(change(vec![charging_mouse(100)]), Effect::None);
    }

    #[test]
    fn low_and_charged_device_at_once_are_in_one_notification() {
        let mut model = Model::default();
        let mut change = |views| update(&mut model, Msg::DevicesChanged(views));
        change(vec![charging_mouse(99), battery_mouse("B", 2, Some(50))]);

        let both = change(vec![charging_mouse(100), battery_mouse("B", 2, Some(15))]);

        assert_eq!(
            both,
            Effect::Notify {
                title: "Low battery".to_owned(),
                body: "B 15%, A: charged".to_owned(),
            }
        );
    }

    #[test]
    fn set_charge_notice_is_saved_and_never_notifies_by_itself() {
        let device = charging_mouse(85);
        let mut model = Model::default();
        update(&mut model, Msg::DevicesChanged(vec![charging_mouse(70)]));
        update(&mut model, Msg::DevicesChanged(vec![device.clone()]));

        let effect = update(
            &mut model,
            Msg::SetChargeNotice(device.key, ChargeNotice::At80),
        );

        assert_eq!(effect, Effect::SavePreferences);
        let notice = model.preferences.charge_notice(device.key);
        assert_eq!(notice, ChargeNotice::At80);
        let next = update(&mut model, Msg::DevicesChanged(vec![charging_mouse(99)]));
        assert_eq!(next, Effect::None);

        // Chosen just before it is full.
        update(
            &mut model,
            Msg::SetChargeNotice(device.key, ChargeNotice::Full),
        );
        let full = update(&mut model, Msg::DevicesChanged(vec![charging_mouse(100)]));

        assert!(matches!(full, Effect::Notify { .. }), "{full:?}");
    }

    #[test]
    fn low_battery_notification_names_a_device_that_is_not_connected_plainly() {
        let mut model = Model::default();
        let strings = model.strings();
        update(
            &mut model,
            Msg::DevicesChanged(vec![battery_mouse("A", 1, Some(50))]),
        );
        let mut low = battery_mouse("A", 1, Some(15));
        low.connection = None;

        let dropped = update(&mut model, Msg::DevicesChanged(vec![low]));

        assert_eq!(
            dropped,
            Effect::Notify {
                title: strings.low_battery_title.to_owned(),
                body: "A 15%".to_owned(),
            }
        );
    }

    #[test]
    fn device_page_shows_taskbar_switch_only_with_battery() {
        let mut with_battery = model_with(battery_mouse("Mouse", 1, Some(85)));
        let mut tabs = tabs_of(&with_battery.device_views[0]).into_iter();
        with_battery.selected_tab = tabs.position(|tab| tab == DeviceTab::Battery).unwrap();
        let without = model_with(battery_mouse("Mouse", 1, None));
        let label = with_battery.strings().show_on_taskbar.to_owned();

        assert!(texts(&with_battery).contains(&label));
        assert!(
            messages(&with_battery)
                .contains(&Msg::SetShowOnTaskbar(DeviceKey::new(0x046d, 1), false))
        );
        assert!(!texts(&without).contains(&label));
    }

    #[test]
    fn settings_page_wraps_a_long_update_error_inside_the_window() {
        let mut model = settings_model();
        let reason = "no answer from the server ".repeat(5);
        update(&mut model, Msg::UpdateChecked(Err(reason.clone())));
        let shown = updates::status_text(&Err(reason), model.strings());

        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let mut root = view(&model);
        root.layout(
            mygearpanel_ui::Rect::from_origin_size(
                mygearpanel_ui::Point::default(),
                WINDOW_MIN_SIZE,
            ),
            &mut canvas,
            &theme,
        );
        root.paint(
            &mut canvas,
            &theme,
            &mygearpanel_ui::element::Interaction::default(),
        );

        let rect = canvas
            .calls()
            .iter()
            .find_map(|call| match call {
                DrawCall::Text { text, rect, .. } if *text == shown => Some(*rect),
                _ => None,
            })
            .expect("the update error is shown");
        assert!(rect.right() <= WINDOW_MIN_SIZE.width, "{rect:?}");
    }

    #[test]
    fn settings_page_shows_close_to_tray_switch() {
        let model = settings_model();
        let strings = model.strings();

        let rendered = texts(&model);

        assert!(
            rendered.contains(&strings.background.to_owned()),
            "{rendered:?}"
        );
        assert!(
            rendered.contains(&strings.close_to_tray.to_owned()),
            "{rendered:?}"
        );
        assert!(messages(&model).contains(&Msg::SetCloseToTray(false)));
    }

    #[test]
    fn settings_page_shows_start_with_windows_switch() {
        let model = settings_model();
        let strings = model.strings();

        let rendered = texts(&model);

        assert!(
            rendered.contains(&strings.start_with_windows.to_owned()),
            "{rendered:?}"
        );
        assert!(messages(&model).contains(&Msg::SetStartWithWindows(false)));
    }

    #[test]
    fn settings_page_of_portable_copy_hides_start_with_windows() {
        let model = Model {
            portable: true,
            ..settings_model()
        };
        let strings = model.strings();

        let rendered = texts(&model);

        assert!(
            !rendered.contains(&strings.start_with_windows.to_owned()),
            "{rendered:?}"
        );
        assert!(rendered.contains(&strings.close_to_tray.to_owned()));
    }

    #[test]
    fn settings_page_says_where_the_app_stays_only_while_it_does() {
        let mut model = settings_model();
        let hint = model.strings().close_to_tray_hint.to_owned();
        update(&mut model, Msg::SetCloseToTray(true));
        let stays = texts(&model);

        update(&mut model, Msg::SetCloseToTray(false));

        assert!(stays.contains(&hint), "{stays:?}");
        assert!(!texts(&model).contains(&hint));
    }

    #[test]
    fn empty_page_links_the_supported_devices_once_the_search_is_over() {
        let mut model = Model::default();
        let link = Msg::OpenLink(Link::SupportedDevices);
        update(&mut model, Msg::SearchingDevices);
        let while_searching = messages(&model);

        update(&mut model, Msg::DevicesChanged(Vec::new()));
        let effect = update(&mut model, link.clone());

        assert!(!while_searching.contains(&link));
        assert!(messages(&model).contains(&link));
        assert_eq!(effect, Effect::OpenLink(Link::SupportedDevices));
    }

    #[test]
    fn settings_page_tells_that_windows_blocks_the_start() {
        for (is_on, is_blocked, portable, is_told) in [
            (true, true, false, true),
            (true, false, false, false),
            (false, true, false, false),
            (true, true, true, false),
        ] {
            let mut model = settings_model();
            model.portable = portable;
            update(&mut model, Msg::SetStartWithWindows(is_on));
            update(&mut model, Msg::StartBlocked(is_blocked));

            let text = model.strings().start_blocked.to_owned();
            let case = (is_on, is_blocked, portable);
            assert_eq!(texts(&model).contains(&text), is_told, "{case:?}");
            let link = Msg::OpenLink(Link::StartupApps);
            assert_eq!(messages(&model).contains(&link), is_told, "{case:?}");
            assert_eq!(model.preferences.start_with_windows, is_on);
        }
    }

    #[test]
    fn start_block_is_read_when_the_settings_come_into_view() {
        let mut model = Model::default();
        for msg in [Msg::WindowVisible(true), Msg::WindowFocused(true)] {
            assert_eq!(update(&mut model, msg), Effect::None, "another page");
        }

        for msg in [
            Msg::ShowPage(Page::Settings),
            Msg::WindowVisible(true),
            Msg::WindowFocused(true),
        ] {
            let effect = update(&mut model, msg.clone());
            assert_eq!(effect, Effect::ReadStartBlock, "{msg:?}");
        }
        for msg in [Msg::WindowFocused(false), Msg::WindowVisible(false)] {
            assert_eq!(update(&mut model, msg), Effect::None);
        }
        assert_eq!(update(&mut model, Msg::ShowPage(Page::Main)), Effect::None);
    }

    #[test]
    fn settings_page_shows_open_log_folder() {
        let model = settings_model();
        let strings = model.strings();

        let rendered = texts(&model);

        assert!(
            rendered.contains(&strings.open_log_folder.to_owned()),
            "{rendered:?}"
        );
        assert!(messages(&model).contains(&Msg::OpenLogFolder));
    }

    #[test]
    fn update_open_log_folder_asks_to_open_it() {
        let mut model = settings_model();

        let effect = update(&mut model, Msg::OpenLogFolder);

        assert_eq!(effect, Effect::OpenLogFolder);
    }
}
