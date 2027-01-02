//! The named states of the pages. A new device state or page gets a line in
//! [`states`] or `settings_states`; every check of `layout` then covers it.

use std::collections::{BTreeMap, HashSet};
use std::io::ErrorKind;

use mygearpanel_app::app::{self, HelpTopic, LevelChange, Model, Msg, Page, UpdateState};
use mygearpanel_app::battery_chart::BatteryRange;
use mygearpanel_app::battery_view::Look;
use mygearpanel_app::control::{ControlChange, Source};
use mygearpanel_app::data_file::FileProblem;
use mygearpanel_app::devices::{
    DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure, VendorApp,
};
use mygearpanel_app::effects::{EdgeLight, EffectKind};
use mygearpanel_app::key_actions::{KeyAction, key_parts, parse_action};
use mygearpanel_app::key_editor::{ActionKind, KeysMsg};
use mygearpanel_app::key_test::KeyTestMsg;
use mygearpanel_app::keyboard_page::LightsView;
use mygearpanel_app::macros::{Macro, Pauses, PlayMode};
use mygearpanel_app::pair_pick::PairsMsg;
use mygearpanel_app::preferences::Preferences;
use mygearpanel_app::profiles::{MAX_PROFILES, ProfileMsg};
use mygearpanel_app::sample::{
    BarSample, SCREEN_WIDTH, SampleState, devices_in, sample_mouse, steps_in,
};
use mygearpanel_app::settings_store::DeviceKey;
use mygearpanel_app::updates::{UpdateResult, UpdateStatus};
use mygearpanel_core::{
    Battery, Brightness, BrightnessControl, Capabilities, Connection, ControlCapabilities,
    DeviceInfo, DeviceKind, DeviceParts, Equalizer, GamePreset, HalfPair, HeadsetSetting, KeyLayer,
    KeyPair, KeyPairs, LiftOff, Lighting, LightingCapabilities, MouseAction, OledSpec, PairRule,
    PartId, PlayCount, RgbColor, ScrollGuard, Setting, SettingKind, SleepTime, StoredEffect,
    StoredWork,
};
use mygearpanel_devices::ALU104_LAYOUT;
use mygearpanel_i18n::Language;
use mygearpanel_ui::Zoom;
use mygearpanel_ui::element::Adjust;
use mygearpanel_ui::widget::MapPick;

/// Returns the states of a mouse that works with its own memory, one for each of its tabs with
/// settings.
fn mouse_memory_states(language: Language) -> Vec<(&'static str, Model)> {
    let on_tab = |index| {
        let found = Msg::DevicesChanged(devices_in(SampleState::MouseMemory));
        let steps = steps_in(SampleState::MouseMemory);
        let msgs = [found].into_iter().chain(steps);
        model(Page::Main, language, msgs.chain([Msg::SelectTab(index)]))
    };
    vec![
        ("mouse-memory", on_tab(0)),
        ("mouse-memory-buttons", on_tab(1)),
        ("mouse-memory-device", on_tab(3)),
    ]
}

/// How many mice the state `many-devices` has: more than the bar has
/// room for.
const MANY: u16 = 12;

/// The length of the technical text in the state `settings-error`.
const ERROR_LENGTH: usize = 120;

/// The app in one situation.
pub struct State {
    /// Name for messages of failing tests.
    pub name: &'static str,
    /// The model, made with messages as in the running app.
    pub model: Model,
}

/// Returns the page of a device with a failure of its own, below a message of the app and
/// above the failures of two devices that left.
fn two_left(language: Language) -> Model {
    let devices = devices_in(SampleState::Several);
    let failed = |view: &DeviceView| {
        Msg::ApplyFailed(DeviceFailure {
            device: view.key,
            action: FailedAction::Apply,
            setting: Some(SettingKind::PollingRate),
            reason: FailureReason::TimedOut,
        })
    };
    let msgs = std::iter::once(Msg::DevicesChanged(devices.clone()))
        .chain(devices.iter().map(failed))
        .chain([
            Msg::DevicesChanged(devices[..1].to_vec()),
            Msg::SaveFailed(SaveFailure::NoLocation),
        ]);
    model(Page::Main, language, msgs)
}

/// Returns every state, with the texts in `language`.
pub fn states(language: Language) -> Vec<State> {
    let main = |devices: Vec<DeviceView>, msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::DevicesChanged(devices)).chain(msgs);
        model(Page::Main, language, msgs)
    };
    let battery = |percent| main(vec![mouse_with_battery(percent)], Vec::new());
    let failure = Msg::ApplyFailed(DeviceFailure {
        device: mouse().key,
        action: FailedAction::Apply,
        setting: Some(SettingKind::DpiXy),
        reason: FailureReason::TimedOut,
    });
    let g_hub = Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]);

    vec![
        ("battery-0", battery(0)),
        ("battery-20", battery(20)),
        ("battery-21", battery(21)),
        ("battery-100", battery(100)),
        (
            "charging",
            main(devices_in(SampleState::Charging), Vec::new()),
        ),
        (
            "no-battery",
            main(vec![mouse_without_battery()], Vec::new()),
        ),
        (
            "not-connected",
            main(devices_in(SampleState::NotConnected), Vec::new()),
        ),
        ("device-failure", main(vec![mouse()], vec![failure.clone()])),
        ("mouse-undo", main(vec![mouse()], changed_lift_off())),
        ("failures-of-devices-that-left", two_left(language)),
        (
            "save-failure",
            main(
                vec![mouse()],
                vec![Msg::SaveFailed(SaveFailure::Io(
                    ErrorKind::PermissionDenied,
                ))],
            ),
        ),
        (
            "file-damaged",
            main(
                vec![mouse()],
                vec![Msg::FileProblem(FileProblem::Damaged), failure.clone()],
            ),
        ),
        (
            "file-unreadable",
            main(
                vec![mouse()],
                vec![Msg::FileProblem(FileProblem::Unreadable)],
            ),
        ),
        (
            "worker-failure",
            model(
                Page::Main,
                language,
                [Msg::DeviceWorkerFailed(ErrorKind::OutOfMemory)],
            ),
        ),
        ("g-hub", main(vec![mouse()], vec![g_hub.clone()])),
        (
            "g-hub-and-failure",
            main(vec![mouse()], vec![g_hub, failure]),
        ),
        (
            "separate-xy",
            main(vec![mouse()], vec![Msg::SetSeparateXy(mouse().key, true)]),
        ),
        (
            "several",
            main(devices_in(SampleState::Several), Vec::new()),
        ),
        ("many-devices", main(many_mice(), Vec::new())),
        ("long-name", main(vec![mouse_with_long_name()], Vec::new())),
        ("gallery", model(Page::Gallery, language, [])),
    ]
    .into_iter()
    .chain(bar_states(language))
    .chain(desk_states(language))
    .chain(mouse_states(language))
    .chain(mouse_memory_states(language))
    .chain(keyboard_states(language))
    .chain(one_color_states(language))
    .chain(controlled_keyboard_states(language))
    .chain(profile_states(language))
    .chain(key_states(language))
    .chain(key_test_states(language))
    .chain(effect_states(language))
    .chain(effect_help_states(language))
    .chain(macro_states(language))
    .chain(headset_states(language))
    .chain(battery_states(language))
    .chain(settings_states(language))
    .map(|(name, model)| State { name, model })
    .collect()
}

/// Returns the states of the bar with the devices, by name.
fn bar_states(language: Language) -> [(&'static str, Model); 4] {
    [
        BarSample::One,
        BarSample::Four,
        BarSample::Ten,
        BarSample::AllStates,
    ]
    .map(|sample| {
        let state = SampleState::Bar(sample);
        let found = Msg::DevicesChanged(devices_in(state));
        let msgs = std::iter::once(found).chain(steps_in(state));
        (state.name(), model(Page::Main, language, msgs))
    })
}

/// Returns the page with all devices, from none to ten of them, also with a message and a step
/// back, and the page that stands for it without devices.
fn desk_states(language: Language) -> Vec<(&'static str, Model)> {
    let desk = |state, msgs: Vec<Msg>| {
        let found = Msg::DevicesChanged(devices_in(state));
        let msgs = [found].into_iter().chain(steps_in(state)).chain(msgs);
        model(Page::Home, language, msgs)
    };
    let in_bar = |sample| desk(SampleState::Bar(sample), Vec::new());
    let changed = vec![
        Msg::DpiLevel(mouse().key, LevelChange::Choose(0)),
        Msg::SaveFailed(SaveFailure::NoLocation),
    ];
    let g_hub = vec![Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub])];
    let main = |msg| model(Page::Main, language, [msg]);
    vec![
        ("no-device", main(Msg::DevicesChanged(Vec::new()))),
        ("searching", main(Msg::SearchingDevices)),
        ("desk-no-device", desk(SampleState::NoDevices, Vec::new())),
        (
            "desk-mouse-levels",
            desk(SampleState::MouseLevels, Vec::new()),
        ),
        ("desk-one", in_bar(BarSample::One)),
        ("desk-two", in_bar(BarSample::Two)),
        ("desk-several", desk(SampleState::Several, changed)),
        ("desk-four", in_bar(BarSample::Four)),
        ("desk-six", desk(SampleState::Bar(BarSample::Six), g_hub)),
        ("desk-ten", in_bar(BarSample::Ten)),
        (
            "desk-undo",
            model(
                Page::Home,
                language,
                std::iter::once(Msg::DevicesChanged(vec![mouse()])).chain(changed_lift_off()),
            ),
        ),
        ("desk-all-states", in_bar(BarSample::AllStates)),
    ]
}

/// Returns the tabs of a mouse, also with an open explanation.
fn mouse_states(language: Language) -> Vec<(&'static str, Model)> {
    let remove = Msg::DpiLevel(mouse().key, LevelChange::Remove);
    let main = |devices: Vec<DeviceView>, msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::DevicesChanged(devices)).chain(msgs);
        model(Page::Main, language, msgs)
    };
    vec![
        (
            "mouse-help",
            main(vec![mouse()], vec![Msg::ToggleHelp(HelpTopic::Sensitivity)]),
        ),
        (
            "mouse-surface-help",
            main(vec![mouse()], vec![Msg::ToggleHelp(HelpTopic::Surface)]),
        ),
        (
            "mouse-buttons",
            main(vec![mouse()], vec![Msg::SelectTab(1)]),
        ),
        (
            "mouse-buttons-scroll-guard-off",
            main(
                vec![mouse_with_scroll_guard(None)],
                vec![Msg::SelectTab(1), Msg::ToggleHelp(HelpTopic::ScrollGuard)],
            ),
        ),
        (
            "mouse-buttons-help",
            main(
                vec![mouse()],
                vec![Msg::SelectTab(1), Msg::ToggleHelp(HelpTopic::Switches)],
            ),
        ),
        (
            "mouse-buttons-away",
            main(
                devices_in(SampleState::NotConnected),
                vec![Msg::SelectTab(1)],
            ),
        ),
        (
            "mouse-buttons-left-out",
            main(
                devices_in(SampleState::MouseButtonsLeftOut),
                steps_in(SampleState::MouseButtonsLeftOut),
            ),
        ),
        (
            "mouse-levels",
            main(devices_in(SampleState::MouseLevels), Vec::new()),
        ),
        (
            "mouse-levels-away",
            main(
                vec![DeviceView {
                    connection: None,
                    ..devices_in(SampleState::MouseLevels).remove(0)
                }],
                Vec::new(),
            ),
        ),
        (
            "mouse-one-level",
            main(vec![mouse()], vec![remove.clone(), remove.clone(), remove]),
        ),
        ("mouse-device", main(vec![mouse()], vec![Msg::SelectTab(3)])),
        (
            "mouse-device-help",
            main(
                vec![mouse()],
                vec![Msg::SelectTab(3), Msg::ToggleHelp(HelpTopic::PollingRate)],
            ),
        ),
        (
            "mouse-device-away",
            main(
                devices_in(SampleState::NotConnected),
                vec![Msg::SelectTab(3)],
            ),
        ),
        (
            "mouse-device-never-read",
            main(
                vec![DeviceView {
                    connection: None,
                    firmware: Vec::new(),
                    ..mouse()
                }],
                vec![Msg::SelectTab(3)],
            ),
        ),
    ]
}

/// Moves the chart of the battery in `model` back, and closer to a place on it.
fn moved_battery(mut model: Model) -> Model {
    let zoom = Zoom {
        notches: 2.0,
        at: 0.3,
    };
    for look in [Look::Move(Adjust::Step(-4)), Look::Zoom(zoom)] {
        app::update(&mut model, Msg::LookAtBattery(look));
    }
    model
}

/// Returns the states of a test of the keys, by name.
fn key_test_states(language: Language) -> Vec<(&'static str, Model)> {
    let sample = |view: DeviceView, msgs: Vec<Msg>| {
        let steps = steps_in(SampleState::KeyboardKeyTest);
        let msgs = on_its_memory(view).into_iter().chain(steps).chain(msgs);
        model(Page::Main, language, msgs)
    };
    let onionite = || devices_in(SampleState::KeyboardKeyTest).remove(0);
    let k100 = || devices_in(SampleState::Keyboard).remove(0);
    let stop = || Msg::KeyTest(KeyTestMsg::Stop);
    let help = || Msg::ToggleHelp(HelpTopic::KeyTest);
    let over = {
        let steps = steps_in(SampleState::KeyboardKeyTestOver);
        let first = Msg::DevicesChanged(vec![onionite()]);
        model(Page::Main, language, std::iter::once(first).chain(steps))
    };
    let controlled = |msgs: Vec<Msg>| {
        let state = SampleState::KeyboardKeyTestControlled;
        let first = Msg::DevicesChanged(devices_in(state));
        let msgs = std::iter::once(first).chain(steps_in(state)).chain(msgs);
        model(Page::Main, language, msgs)
    };
    vec![
        ("keyboard-key-test-controlled", controlled(Vec::new())),
        (
            "keyboard-key-test-controlled-over",
            controlled(vec![stop()]),
        ),
        (
            "keyboard-key-test-controlled-help",
            controlled(vec![help()]),
        ),
        ("keyboard-key-test", sample(onionite(), Vec::new())),
        ("keyboard-key-test-over", over),
        (
            "keyboard-key-test-paused",
            sample(onionite(), vec![Msg::WindowFocused(false)]),
        ),
        ("keyboard-key-test-help", sample(onionite(), vec![help()])),
        ("keyboard-key-test-k100", sample(k100(), Vec::new())),
        ("keyboard-key-test-k100-over", sample(k100(), vec![stop()])),
        ("keyboard-key-test-k100-help", sample(k100(), vec![help()])),
        ("keyboard-key-test-alone", sample(apex_pro(), vec![stop()])),
    ]
}

/// Returns the states of the Battery tab, by name.
fn battery_states(language: Language) -> Vec<(&'static str, Model)> {
    let battery_tab = |state, tab, range| {
        let mut msgs = vec![Msg::DevicesChanged(devices_in(state))];
        msgs.extend(steps_in(state));
        msgs.push(Msg::SelectTab(tab));
        msgs.push(Msg::ShowBatteryRange(range));
        model(Page::Main, language, msgs)
    };
    let (day, week, month) = (BatteryRange::Day, BatteryRange::Week, BatteryRange::Month);
    vec![
        (
            "battery-mouse",
            battery_tab(SampleState::Connected, 2, week),
        ),
        (
            "battery-mouse-day",
            battery_tab(SampleState::Connected, 2, day),
        ),
        (
            "battery-mouse-month",
            battery_tab(SampleState::Connected, 2, month),
        ),
        (
            "battery-mouse-moved",
            moved_battery(battery_tab(SampleState::Connected, 2, week)),
        ),
        (
            "battery-mouse-low",
            battery_tab(SampleState::LowBattery, 2, week),
        ),
        (
            "battery-mouse-charging",
            battery_tab(SampleState::Charging, 2, week),
        ),
        (
            "battery-mouse-off",
            battery_tab(SampleState::NotConnected, 2, week),
        ),
        (
            "battery-headset",
            battery_tab(SampleState::Headset, 3, week),
        ),
        ("battery-mouse-first-days", first_days(language)),
        (
            "battery-mouse-new",
            model(
                Page::Main,
                language,
                [Msg::DevicesChanged(vec![mouse()]), Msg::SelectTab(2)],
            ),
        ),
    ]
}

/// Returns the Battery tab before the first charge.
fn first_days(language: Language) -> Model {
    let mut msgs = vec![Msg::DevicesChanged(devices_in(SampleState::Connected))];
    msgs.extend(steps_in(SampleState::Connected));
    for msg in &mut msgs {
        if let Msg::BatteryPast(past) = msg {
            past.readings.drain(..past.readings.len() - 10);
        }
    }
    msgs.push(Msg::SelectTab(2));
    model(Page::Main, language, msgs)
}

/// Returns the states of the keyboard page, by name.
fn keyboard_states(language: Language) -> Vec<(&'static str, Model)> {
    let keyboard = |view: DeviceView, msgs: Vec<Msg>| {
        let msgs = on_its_memory(view).into_iter().chain(msgs);
        model(Page::Main, language, msgs)
    };
    let gg = Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]);
    vec![
        ("steelseries-gg", keyboard(steelseries_keyboard(), vec![gg])),
        (
            "keyboard-oled-off",
            keyboard(steelseries_keyboard(), vec![Msg::SelectTab(1)]),
        ),
        (
            "keyboard-oled-on",
            keyboard(
                steelseries_keyboard(),
                vec![
                    Msg::SelectTab(1),
                    Msg::SetOledEnabled(steelseries_keyboard().key, true),
                ],
            ),
        ),
        (
            "keyboard-lighting-static",
            keyboard(steelseries_keyboard_static_lighting(), Vec::new()),
        ),
        (
            "keyboard-not-connected",
            keyboard(disconnected_keyboard(), Vec::new()),
        ),
        (
            "keyboard-brightness",
            keyboard(corsair_keyboard(), Vec::new()),
        ),
        (
            "keyboard-device",
            keyboard(corsair_keyboard(), vec![Msg::SelectTab(2)]),
        ),
        (
            "keyboard-device-alone",
            keyboard(devices_in(SampleState::Several).remove(1), Vec::new()),
        ),
        (
            "keyboard-device-no-version-yet",
            keyboard(steelseries_keyboard(), vec![Msg::SelectTab(2)]),
        ),
        (
            "keyboard-device-one-color",
            keyboard(apex_pro(), vec![Msg::SelectTab(3)]),
        ),
        (
            "keyboard-help",
            keyboard(
                corsair_keyboard(),
                vec![Msg::SelectTab(2), Msg::ToggleHelp(HelpTopic::PollingRate)],
            ),
        ),
        (
            "keyboard-restarts",
            keyboard(
                DeviceView {
                    connection: None,
                    restarts: true,
                    ..corsair_keyboard()
                },
                vec![Msg::SelectTab(2)],
            ),
        ),
        (
            "keyboard-oled-help",
            keyboard(
                steelseries_keyboard(),
                vec![Msg::SelectTab(1), Msg::ToggleHelp(HelpTopic::Oled)],
            ),
        ),
        (
            "keyboard-icue",
            keyboard(
                DeviceView {
                    connection: None,
                    ..corsair_keyboard()
                },
                vec![
                    Msg::SelectTab(2),
                    Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]),
                ],
            ),
        ),
        (
            "keyboard-oled-not-connected",
            keyboard(disconnected_keyboard(), vec![Msg::SelectTab(1)]),
        ),
    ]
    .into_iter()
    .chain(sleep_states(language))
    .chain(stored_light_states(language))
    .chain(key_color_states(language))
    .chain(snap_tap_states(language))
    .chain(programmed_keys_states(language))
    .chain(last_color_states(language))
    .collect()
}

/// Returns the states of a keyboard that computes its light itself, by name.
fn stored_light_states(language: Language) -> Vec<(&'static str, Model)> {
    let shown = |view: DeviceView, msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::DevicesChanged(vec![view])).chain(msgs);
        model(Page::Main, language, msgs)
    };
    let sample = |state| shown(devices_in(state).remove(0), steps_in(state));
    let light = |light, msgs| shown(keyboard_with_light(light), msgs);
    let help = |effect| vec![Msg::ToggleHelp(HelpTopic::StoredEffect(effect))];
    let mut never_read = devices_in(SampleState::KeyboardLightAsleep).remove(0);
    never_read.settings = Vec::new();
    never_read.key_colors = None;
    let mut new_on_bluetooth = devices_in(SampleState::KeyboardLightBluetooth).remove(0);
    new_on_bluetooth.settings = Vec::new();
    new_on_bluetooth.key_colors = None;
    new_on_bluetooth.battery = None;
    vec![
        ("keyboard-light", sample(SampleState::KeyboardLight)),
        (
            "keyboard-light-color",
            sample(SampleState::KeyboardLightColor),
        ),
        (
            "keyboard-light-unknown",
            sample(SampleState::KeyboardLightUnknown),
        ),
        ("keyboard-light-off", sample(SampleState::KeyboardLightOff)),
        (
            "keyboard-light-keys",
            sample(SampleState::KeyboardLightKeys),
        ),
        (
            "keyboard-light-keys-note",
            sample(SampleState::KeyboardLightKeysNote),
        ),
        (
            "keyboard-effect-filter",
            sample(SampleState::KeyboardEffectFilter),
        ),
        (
            "keyboard-effects-all",
            sample(SampleState::KeyboardEffectsAll),
        ),
        (
            "keyboard-light-search",
            sample(SampleState::KeyboardLightSearch),
        ),
        (
            "keyboard-light-not-found",
            sample(SampleState::KeyboardLightNotFound),
        ),
        (
            "keyboard-light-keys-picked",
            sample(SampleState::KeyboardLightKeysPicked),
        ),
        (
            "keyboard-light-keys-blend",
            sample(SampleState::KeyboardLightKeysBlend),
        ),
        (
            "keyboard-light-asleep",
            sample(SampleState::KeyboardLightAsleep),
        ),
        ("keyboard-light-never-read", shown(never_read, Vec::new())),
        (
            "keyboard-light-bluetooth",
            sample(SampleState::KeyboardLightBluetooth),
        ),
        (
            "keyboard-light-bluetooth-new",
            shown(new_on_bluetooth, Vec::new()),
        ),
        (
            "keyboard-light-of-another-kind",
            light("on - 50 3 - 00ccff", Vec::new()),
        ),
        (
            "keyboard-light-rotating",
            light("on rotating 100 3 right 00ccff", Vec::new()),
        ),
        (
            "keyboard-light-help",
            light(
                "on wave 100 3 right rainbow",
                vec![Msg::ToggleHelp(HelpTopic::StoredEffects)],
            ),
        ),
        (
            "keyboard-light-effect-help",
            light("on wave 100 3 right rainbow", help(StoredEffect::Shuttle)),
        ),
        (
            "keyboard-light-key-effect-help",
            light("on launch 100 3 - rainbow", help(StoredEffect::Launch)),
        ),
    ]
}

/// Returns the states of the colors of single keys on a keyboard that MyGearPanel controls, by
/// name.
fn key_color_states(language: Language) -> Vec<(&'static str, Model)> {
    let sample = |state| {
        let first = Msg::DevicesChanged(devices_in(state));
        let msgs = std::iter::once(first).chain(steps_in(state));
        model(Page::Main, language, msgs)
    };
    vec![
        ("keyboard-blend", sample(SampleState::KeyboardBlend)),
        ("keyboard-own-keys", sample(SampleState::KeyboardOwnKeys)),
        ("keyboard-own-blend", sample(SampleState::KeyboardOwnBlend)),
        (
            "keyboard-mixed-colors",
            sample(SampleState::KeyboardMixedColors),
        ),
        (
            "keyboard-take-color",
            sample(SampleState::KeyboardTakeColor),
        ),
    ]
}
/// Returns the states of the pairs of keys and the debounce of a keyboard, by name.
fn snap_tap_states(language: Language) -> Vec<(&'static str, Model)> {
    let shown = |view: DeviceView, msgs: Vec<Msg>| {
        let first = [
            Msg::DevicesChanged(vec![view]),
            Msg::SelectTab(SNAP_TAP_TAB),
        ];
        model(Page::Main, language, first.into_iter().chain(msgs))
    };
    let sample = |state| shown(devices_in(state).remove(0), steps_in(state));
    let keyboard = || devices_in(SampleState::KeyboardSnapTap).remove(0);
    let changed = |change: fn(&mut DeviceView), msgs| {
        let mut view = keyboard();
        change(&mut view);
        shown(view, msgs)
    };
    let click = |key| {
        let mut parts = key_parts(&ALU104_LAYOUT);
        let index = parts.position(|part| part.id == PartId(key)).unwrap();
        Msg::Pairs(PairsMsg::Pick(MapPick::Part(index)))
    };
    let picked = |keys: &[u8]| {
        let clicks = keys.iter().map(|&key| click(key));
        let new = std::iter::once(Msg::Pairs(PairsMsg::New));
        shown(keyboard(), new.chain(clicks).collect())
    };
    let help = |topic| shown(keyboard(), vec![Msg::ToggleHelp(topic)]);
    vec![
        ("keyboard-snap-tap", sample(SampleState::KeyboardSnapTap)),
        (
            "keyboard-snap-tap-new-pair",
            sample(SampleState::KeyboardSnapTapNewPair),
        ),
        (
            "keyboard-snap-tap-not-read",
            sample(SampleState::KeyboardSnapTapNotRead),
        ),
        (
            "keyboard-snap-tap-both",
            sample(SampleState::KeyboardSnapTapBoth),
        ),
        (
            "keyboard-snap-tap-on",
            sample(SampleState::KeyboardSnapTapOn),
        ),
        (
            "keyboard-snap-tap-off",
            sample(SampleState::KeyboardSnapTapOff),
        ),
        (
            "keyboard-snap-tap-none",
            sample(SampleState::KeyboardSnapTapNone),
        ),
        ("keyboard-snap-tap-choosing", picked(&[])),
        // Q, and the two Shift keys, whose names are the longest on the tiles.
        ("keyboard-snap-tap-one-key", picked(&[20])),
        ("keyboard-snap-tap-long-names", picked(&[0xE1, 0xE5])),
        ("keyboard-snap-tap-taken", picked(&[72])),
        ("keyboard-snap-tap-in-pair", picked(&[20, 4])),
        (
            "keyboard-snap-tap-asleep",
            changed(|view| view.connection = None, Vec::new()),
        ),
        (
            "keyboard-snap-tap-half",
            changed(
                |view| {
                    let pairs = view.key_pairs.as_mut().unwrap();
                    pairs.pairs.clear();
                    pairs.halves = vec![HalfPair {
                        key: PartId(4),
                        partner: PartId(7),
                    }];
                },
                Vec::new(),
            ),
        ),
        ("keyboard-snap-tap-full", changed(fill_pairs, Vec::new())),
        (
            "keyboard-snap-tap-empty",
            changed(
                |view| {
                    view.key_pairs = Some(KeyPairs::default());
                    view.settings.clear();
                },
                Vec::new(),
            ),
        ),
        (
            "keyboard-snap-tap-bluetooth",
            changed(
                |view| {
                    view.connection = Some(Connection::Bluetooth);
                    view.takes_settings = false;
                },
                vec![Msg::Pairs(PairsMsg::PickPair([PartId(4), PartId(7)]))],
            ),
        ),
        ("keyboard-snap-tap-help", help(HelpTopic::SnapTap)),
        ("keyboard-snap-tap-debounce-help", help(HelpTopic::Debounce)),
    ]
}

/// Returns the states of the keys that a keyboard stores, by name.
fn programmed_keys_states(language: Language) -> Vec<(&'static str, Model)> {
    let shown = |view: DeviceView, msgs: Vec<Msg>| {
        let first = [Msg::DevicesChanged(vec![view]), Msg::SelectTab(KEYS_TAB)];
        model(Page::Main, language, first.into_iter().chain(msgs))
    };
    let sample = |state| shown(devices_in(state).remove(0), steps_in(state));
    let opened = |state, kind| {
        let mut msgs = steps_in(state);
        msgs.push(Msg::Keys(KeysMsg::Open(kind)));
        shown(devices_in(state).remove(0), msgs)
    };
    let picked = |view, layer, part| {
        let index = key_parts(&ALU104_LAYOUT).position(|key| key.id == part);
        let pick = KeysMsg::Pick(MapPick::Part(index.unwrap()));
        let msgs = [KeysMsg::ShowLayer(layer), pick].map(Msg::Keys);
        shown(view, msgs.into())
    };
    let mut reset = devices_in(SampleState::KeyboardKeys).remove(0);
    let keys = reset.stored_keys.get_mut(&KeyLayer::Plain).unwrap();
    keys.works.insert(PartId(10), StoredWork::Reset);
    let usual_reset = picked(reset, KeyLayer::Plain, PartId(10));
    let keyboard = devices_in(SampleState::KeyboardKeys).remove(0);
    let mac_lock = picked(keyboard, KeyLayer::WithFn, PartId(0xE2));
    let not_read = devices_in(SampleState::KeyboardAsleep).remove(0);
    let mut bluetooth = devices_in(SampleState::KeyboardKeys).remove(0);
    bluetooth.connection = Some(Connection::Bluetooth);
    bluetooth.takes_settings = false;
    vec![
        ("keyboard-stored-keys", sample(SampleState::KeyboardKeys)),
        (
            "keyboard-stored-keys-choosing",
            sample(SampleState::KeyboardKeysChoosing),
        ),
        (
            "keyboard-stored-keys-pair",
            sample(SampleState::KeyboardKeysPair),
        ),
        (
            "keyboard-stored-keys-unknown",
            sample(SampleState::KeyboardKeysUnknown),
        ),
        (
            "keyboard-stored-keys-fn",
            sample(SampleState::KeyboardKeysFn),
        ),
        (
            "keyboard-stored-keys-fn-key",
            sample(SampleState::KeyboardKeysFnKey),
        ),
        (
            "keyboard-stored-keys-fn-lock",
            sample(SampleState::KeyboardKeysFnLock),
        ),
        (
            "keyboard-stored-keys-fn-lock-functions",
            opened(SampleState::KeyboardKeysFnLock, ActionKind::Keyboard),
        ),
        (
            "keyboard-stored-keys-media",
            opened(SampleState::KeyboardKeys, ActionKind::Media),
        ),
        (
            "keyboard-stored-keys-mouse",
            opened(SampleState::KeyboardKeys, ActionKind::Mouse),
        ),
        (
            "keyboard-stored-keys-reset",
            sample(SampleState::KeyboardKeysReset),
        ),
        ("keyboard-stored-keys-usual-reset", usual_reset),
        ("keyboard-stored-keys-mac-lock", mac_lock),
        (
            "keyboard-stored-keys-no-pick",
            shown(devices_in(SampleState::KeyboardKeys).remove(0), Vec::new()),
        ),
        ("keyboard-stored-keys-not-read", shown(not_read, Vec::new())),
        (
            "keyboard-stored-keys-bluetooth",
            shown(bluetooth, steps_in(SampleState::KeyboardKeys)),
        ),
        (
            "keyboard-stored-keys-help",
            shown(
                devices_in(SampleState::KeyboardKeys).remove(0),
                vec![Msg::ToggleHelp(HelpTopic::Keys)],
            ),
        ),
    ]
}

/// Gives the keyboard `view` as many pairs as it stores.
fn fill_pairs(view: &mut DeviceView) {
    let most = usize::from(view.capabilities.key_pairs.unwrap());
    let stored = view.key_pairs.as_mut().unwrap();
    let free = key_parts(&ALU104_LAYOUT).filter(|part| !stored.taken.contains(&part.id));
    let free: Vec<_> = free.map(|part| part.id).collect();
    let pairs = free
        .as_chunks()
        .0
        .iter()
        .take(most)
        .map(|&[first, second]| KeyPair {
            first,
            second,
            rule: PairRule::Latest,
        });
    stored.pairs = pairs.collect();
}

/// The tabs of the wireless keyboard after the one with its light.
const KEYS_TAB: usize = 1;
const SNAP_TAP_TAB: usize = 2;
const BATTERY_TAB: usize = 3;
const DEVICE_TAB: usize = 4;

/// Returns the states of a wireless keyboard that sleeps when it is not used,
/// by name.
fn sleep_states(language: Language) -> Vec<(&'static str, Model)> {
    let keyboard = |view: DeviceView, msgs: Vec<Msg>| {
        let first = [Msg::DevicesChanged(vec![view]), Msg::SelectTab(DEVICE_TAB)];
        model(Page::Main, language, first.into_iter().chain(msgs))
    };
    let sample = |state| {
        let devices = Msg::DevicesChanged(devices_in(state));
        let battery = Msg::SelectTab(BATTERY_TAB);
        let msgs = [devices, battery].into_iter().chain(steps_in(state));
        model(Page::Main, language, msgs)
    };
    vec![
        ("keyboard-wireless", sample(SampleState::KeyboardWireless)),
        (
            "keyboard-wireless-charging",
            sample(SampleState::KeyboardWirelessCharging),
        ),
        ("keyboard-asleep", sample(SampleState::KeyboardAsleep)),
        (
            "keyboard-never-read",
            keyboard(keyboard_never_read(), vec![Msg::SelectTab(BATTERY_TAB)]),
        ),
        (
            "keyboard-never-read-device",
            keyboard(keyboard_never_read(), Vec::new()),
        ),
        (
            "keyboard-sleep",
            keyboard(keyboard_that_sleeps(sleep_after(30)), Vec::new()),
        ),
        (
            "keyboard-sleep-never",
            keyboard(keyboard_that_sleeps(SleepTime::NEVER), Vec::new()),
        ),
        (
            "keyboard-sleep-help",
            keyboard(
                keyboard_that_sleeps(sleep_after(30)),
                vec![Msg::ToggleHelp(HelpTopic::Sleep)],
            ),
        ),
        (
            "keyboard-sleep-not-connected",
            keyboard(
                DeviceView {
                    connection: None,
                    ..keyboard_that_sleeps(sleep_after(30))
                },
                Vec::new(),
            ),
        ),
    ]
}

/// Returns the states of a keyboard with one color and a small screen, by name.
fn one_color_states(language: Language) -> Vec<(&'static str, Model)> {
    let controlled = || {
        let change = ControlChange::Source(Source::App);
        Msg::ChangeControl(apex_pro_controlled().key, change)
    };
    vec![
        (
            "keyboard-one-color",
            one_color_keyboard(language, Vec::new()),
        ),
        (
            "keyboard-one-color-onboard",
            one_color_keyboard(
                language,
                vec![
                    Msg::ApplySetting(
                        DeviceKey::new(0x1038, 0x1610),
                        Setting::Lighting(Lighting::Onboard),
                    ),
                    Msg::ToggleHelp(HelpTopic::Lighting),
                ],
            ),
        ),
        (
            "keyboard-one-color-not-connected",
            one_color_keyboard(
                language,
                vec![Msg::DevicesChanged(vec![DeviceView {
                    connection: None,
                    ..apex_pro()
                }])],
            ),
        ),
        (
            "keyboard-screen",
            one_color_keyboard(language, vec![Msg::SelectTab(2)]),
        ),
        (
            "keyboard-screen-dark",
            one_color_keyboard(language, vec![Msg::SelectTab(2), Msg::OledChanged(None)]),
        ),
        (
            "keyboard-now-playing",
            model(
                Page::Main,
                language,
                std::iter::once(Msg::DevicesChanged(devices_in(
                    SampleState::KeyboardNowPlaying,
                )))
                .chain(steps_in(SampleState::KeyboardNowPlaying))
                .chain([Msg::SelectTab(2)]),
            ),
        ),
        (
            "apex-pro-uncontrolled-static",
            lights_only_keyboard(language, Vec::new()),
        ),
        (
            "apex-pro-uncontrolled-onboard",
            lights_only_keyboard(
                language,
                vec![Msg::ApplySetting(
                    apex_pro_controlled().key,
                    Setting::Lighting(Lighting::Onboard),
                )],
            ),
        ),
        (
            "apex-pro-colors",
            lights_only_keyboard(language, vec![controlled()]),
        ),
        (
            "apex-pro-effect",
            lights_only_keyboard(
                language,
                vec![
                    controlled(),
                    Msg::ShowLights(LightsView::Effect),
                    Msg::ToggleHelp(HelpTopic::Effects),
                ],
            ),
        ),
        (
            "apex-pro-device",
            lights_only_keyboard(
                language,
                vec![
                    controlled(),
                    Msg::SelectTab(3),
                    Msg::ToggleHelp(HelpTopic::Control),
                ],
            ),
        ),
    ]
}

/// Returns the states of a keyboard with a moving lighting effect, by name.
fn effect_states(language: Language) -> [(&'static str, Model); 8] {
    [
        ("keyboard-effect-wave", "wave two right 2"),
        ("keyboard-effect-glow", "glow 3"),
        ("keyboard-effect-spiral", "spiral rainbow 1"),
        ("keyboard-effect-twinkle", "twinkle #ff0000 #0000ff 2"),
        ("keyboard-effect-aurora", "aurora two 1"),
        ("keyboard-effect-gradient", "gradient left"),
        ("keyboard-effect-heat-map", "heat"),
        ("keyboard-effect-music", "music"),
    ]
    .map(|(name, effect)| {
        let devices = Msg::DevicesChanged(vec![corsair_keyboard()]);
        let msgs = std::iter::once(devices).chain(effect_steps(effect));
        (name, model(Page::Main, language, msgs))
    })
}

/// Returns the states of a keyboard with an explanation of its lighting effects,
/// by name.
fn effect_help_states(language: Language) -> Vec<(&'static str, Model)> {
    let controlled = |msgs| controlled_keyboard(language, msgs);
    vec![
        (
            "keyboard-music-help",
            controlled(
                steps_in(SampleState::KeyboardMusic)
                    .into_iter()
                    .chain([Msg::ToggleHelp(HelpTopic::Effect(EffectKind::Music))])
                    .collect(),
            ),
        ),
        (
            "keyboard-effects-help",
            controlled(vec![
                Msg::ShowLights(LightsView::Effect),
                Msg::ToggleHelp(HelpTopic::Effects),
            ]),
        ),
        (
            "keyboard-effect-help",
            controlled(steps_in(SampleState::KeyboardEffectHelp)),
        ),
    ]
}

/// Returns the states of the profiles of a keyboard and of their menu, by name.
fn profile_states(language: Language) -> Vec<(&'static str, Model)> {
    let keyboard = |view: DeviceView, msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::DevicesChanged(vec![view])).chain(msgs);
        model(Page::Main, language, msgs)
    };
    vec![
        (
            "keyboard-profiles-all",
            keyboard(corsair_keyboard(), profile_steps(Vec::new())),
        ),
        (
            "keyboard-profile-delete",
            keyboard(
                corsair_keyboard(),
                profile_steps(vec![ProfileMsg::AskDelete(true)]),
            ),
        ),
        (
            "keyboard-profile-menu",
            keyboard(
                corsair_keyboard(),
                profile_steps(vec![ProfileMsg::Open(true)]),
            ),
        ),
        (
            "keyboard-profile-menu-one",
            keyboard(corsair_keyboard(), few_profiles(1, ProfileMsg::Open(true))),
        ),
        (
            "keyboard-profile-menu-three",
            keyboard(corsair_keyboard(), few_profiles(3, ProfileMsg::Open(true))),
        ),
        (
            "keyboard-profiles-away",
            keyboard(corsair_keyboard(), {
                let mut away = corsair_keyboard();
                away.connection = None;
                let mut steps = profile_steps(Vec::new());
                steps.push(Msg::DevicesChanged(vec![away]));
                steps
            }),
        ),
    ]
}

/// Returns the states of a keyboard that MyGearPanel can control, by name.
fn controlled_keyboard_states(language: Language) -> Vec<(&'static str, Model)> {
    let keyboard = |view: DeviceView, msgs: Vec<Msg>| {
        let msgs = on_its_memory(view).into_iter().chain(msgs);
        model(Page::Main, language, msgs)
    };
    let controlled = |msgs| controlled_keyboard(language, msgs);
    vec![
        (
            "keyboard-controlled",
            keyboard(
                corsair_keyboard(),
                vec![Msg::ChangeControl(
                    corsair_keyboard().key,
                    ControlChange::Source(Source::App),
                )],
            ),
        ),
        (
            "keyboard-key-colors",
            keyboard(
                corsair_keyboard(),
                steps_in(SampleState::KeyboardControlled),
            ),
        ),
        (
            "keyboard-key-colors-help",
            controlled(vec![Msg::ToggleHelp(HelpTopic::KeyColors)]),
        ),
        (
            "keyboard-control-help",
            keyboard(
                corsair_keyboard(),
                vec![Msg::SelectTab(2), Msg::ToggleHelp(HelpTopic::Control)],
            ),
        ),
        (
            "keyboard-memory-lights",
            keyboard(corsair_keyboard(), Vec::new()),
        ),
        (
            "keyboard-memory-one-color",
            lights_only_keyboard(language, Vec::new()),
        ),
        (
            "keyboard-held-back",
            model(
                Page::Main,
                language,
                [
                    Msg::DevicesChanged(vec![apex_pro_controlled()]),
                    Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]),
                ],
            ),
        ),
        (
            "keyboard-memory-keys",
            keyboard(corsair_keyboard(), vec![Msg::SelectTab(1)]),
        ),
        (
            "keyboard-controlled-not-connected",
            controlled(vec![Msg::DevicesChanged(vec![DeviceView {
                connection: None,
                ..corsair_keyboard()
            }])]),
        ),
        (
            "keyboard-effect-edge-rainbow",
            controlled(vec![Msg::ChangeControl(
                corsair_keyboard().key,
                ControlChange::Edge(EdgeLight::Rainbow),
            )]),
        ),
        (
            "keyboard-indicators-help",
            controlled(vec![
                Msg::ShowLights(LightsView::Indicators),
                Msg::ToggleHelp(HelpTopic::Indicators),
            ]),
        ),
        (
            "keyboard-indicators-not-connected",
            controlled(vec![
                Msg::ShowLights(LightsView::Indicators),
                Msg::DevicesChanged(vec![DeviceView {
                    connection: None,
                    ..corsair_keyboard()
                }]),
            ]),
        ),
        (
            "keyboard-effect-still",
            controlled(vec![Msg::ShowLights(LightsView::Effect)]),
        ),
    ]
}

/// Returns a keyboard that MyGearPanel controls, after `msgs`.
fn controlled_keyboard(language: Language, msgs: Vec<Msg>) -> Model {
    let start = [
        Msg::DevicesChanged(vec![corsair_keyboard()]),
        Msg::ChangeControl(corsair_keyboard().key, ControlChange::Source(Source::App)),
    ];
    model(Page::Main, language, start.into_iter().chain(msgs))
}

/// Returns the states of the keys, the wheel and the lock button, by name.
fn key_states(language: Language) -> Vec<(&'static str, Model)> {
    let keyboard = |view: DeviceView, msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::DevicesChanged(vec![view])).chain(msgs);
        model(Page::Main, language, msgs)
    };
    let controlled = |msgs| controlled_keyboard(language, msgs);
    vec![
        (
            "keyboard-keys",
            keyboard(
                corsair_keyboard(),
                vec![
                    Msg::SelectTab(1),
                    Msg::ChangeControl(corsair_keyboard().key, ControlChange::Source(Source::App)),
                ],
            ),
        ),
        (
            "keyboard-keys-changed",
            keyboard(
                corsair_keyboard(),
                steps_in(SampleState::KeyboardControlled)
                    .into_iter()
                    .chain([Msg::SelectTab(1)])
                    .collect(),
            ),
        ),
        (
            "keyboard-key-not-chosen",
            keyboard(
                corsair_keyboard(),
                steps_in(SampleState::KeyboardControlled)
                    .into_iter()
                    .chain([
                        Msg::SelectTab(1),
                        // Caps Lock, which shall press Fn.
                        pick_key(57),
                        Msg::Keys(KeysMsg::Choose(true)),
                        pick_key(122),
                    ])
                    .collect(),
            ),
        ),
        (
            "keyboard-lock-help",
            controlled(vec![
                Msg::SelectTab(1),
                pick_key(114),
                Msg::ToggleHelp(HelpTopic::ShortcutLock),
            ]),
        ),
        (
            "keyboard-keys-help",
            controlled(vec![Msg::SelectTab(1), Msg::ToggleHelp(HelpTopic::Keys)]),
        ),
        (
            "keyboard-wheel",
            controlled(vec![Msg::SelectTab(1), pick_key(137)]),
        ),
        (
            "keyboard-wheel-pressing",
            controlled(vec![
                Msg::SelectTab(1),
                pick_key(137),
                Msg::Keys(KeysMsg::ShowPressing(true)),
                Msg::Keys(KeysMsg::Open(ActionKind::Media)),
            ]),
        ),
        (
            "keyboard-key-is-lock",
            controlled(vec![
                Msg::SelectTab(1),
                pick_key(57),
                Msg::ChangeControl(
                    corsair_keyboard().key,
                    ControlChange::Key(PartId(57), Some(parse_action("shortcut_lock").unwrap())),
                ),
            ]),
        ),
        (
            "keyboard-key-is-fixed",
            controlled(vec![Msg::SelectTab(1), pick_key(122)]),
        ),
    ]
}

/// Returns the states of the macro of a key, by name.
fn macro_states(language: Language) -> Vec<(&'static str, Model)> {
    let keyboard = |view: DeviceView, msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::DevicesChanged(vec![view])).chain(msgs);
        model(Page::Main, language, msgs)
    };
    let click_twice = Some(KeyAction::Mouse(MouseAction::DoubleClick));
    let work = ControlChange::Key(G1, click_twice);
    let mouse = vec![Msg::ChangeControl(corsair_keyboard().key, work)];
    vec![
        (
            "keyboard-controlled-mouse",
            keyboard(corsair_keyboard(), macro_steps(mouse)),
        ),
        (
            "keyboard-macro-empty",
            keyboard(corsair_keyboard(), macro_steps(Vec::new())),
        ),
        (
            "keyboard-macro-recording",
            keyboard(
                corsair_keyboard(),
                macro_steps(vec![Msg::Keys(KeysMsg::Record)]),
            ),
        ),
        (
            "keyboard-macro-replay",
            keyboard(
                corsair_keyboard(),
                macro_steps(vec![
                    Msg::MacroRecorded(corsair_keyboard().key, G1, long_macro()),
                    Msg::Keys(KeysMsg::Play),
                ]),
            ),
        ),
        (
            "keyboard-macro-press",
            keyboard(
                corsair_keyboard(),
                macro_steps(vec![
                    Msg::MacroRecorded(corsair_keyboard().key, G1, long_macro()),
                    Msg::Keys(KeysMsg::SetPauses(Pauses::Recorded)),
                    Msg::Keys(KeysMsg::PickPress(Some(0))),
                ]),
            ),
        ),
        (
            "keyboard-macro-times",
            keyboard(
                corsair_keyboard(),
                macro_steps(vec![
                    Msg::MacroRecorded(corsair_keyboard().key, G1, long_macro()),
                    Msg::Keys(KeysMsg::SetMode(PlayMode::Times(PlayCount::MAX))),
                ]),
            ),
        ),
        (
            "keyboard-macro-help",
            keyboard(
                corsair_keyboard(),
                macro_steps(vec![Msg::ToggleHelp(HelpTopic::Macro)]),
            ),
        ),
        (
            "keyboard-macro-recorded",
            keyboard(
                corsair_keyboard(),
                macro_steps(vec![
                    Msg::Keys(KeysMsg::Record),
                    Msg::MacroRecorded(corsair_keyboard().key, G1, long_macro()),
                ]),
            ),
        ),
    ]
}

/// Returns the states of the headset page, by name: every tab, with the
/// headset on and off.
fn headset_states(language: Language) -> Vec<(&'static str, Model)> {
    let tab = |state, index| {
        let msgs = [
            Msg::DevicesChanged(devices_in(state)),
            Msg::SelectTab(index),
        ];
        model(Page::Main, language, msgs)
    };
    let muted = |state| {
        let mut devices = devices_in(state);
        for setting in devices.iter_mut().flat_map(|device| &mut device.settings) {
            if *setting == Setting::Headset(HeadsetSetting::MicMuted(false)) {
                *setting = Setting::Headset(HeadsetSetting::MicMuted(true));
            }
        }
        let msgs = [Msg::DevicesChanged(devices), Msg::SelectTab(1)];
        model(Page::Main, language, msgs)
    };
    // The widest row of presets.
    let mut custom = devices_in(SampleState::Headset);
    for setting in custom.iter_mut().flat_map(|device| &mut device.settings) {
        if let Setting::Headset(HeadsetSetting::GamePreset(preset)) = setting {
            *preset = GamePreset::Custom;
        }
    }
    let custom = [Msg::DevicesChanged(custom), Msg::SelectTab(0)];
    // A preset is chosen, and a curve of the user's own is saved.
    let mut saved_curve = devices_in(SampleState::HeadsetSimple);
    for device in &mut saved_curve {
        device.custom_curves = vec![Equalizer::Game];
    }
    let saved_curve = [Msg::DevicesChanged(saved_curve), Msg::SelectTab(0)];
    let help = |index, topic| {
        let msgs = [
            Msg::DevicesChanged(devices_in(SampleState::Headset)),
            Msg::SelectTab(index),
            Msg::ToggleHelp(topic),
        ];
        model(Page::Main, language, msgs)
    };
    vec![
        ("headset-help-switch", help(0, HelpTopic::HearingBoost)),
        ("headset-help-title", help(1, HelpTopic::Microphone)),
        ("headset-help-wheel", help(2, HelpTopic::Wheel)),
        ("headset-help-button", help(2, HelpTopic::Button)),
        ("headset-sound-custom", model(Page::Main, language, custom)),
        ("headset-microphone-muted", muted(SampleState::Headset)),
        ("headset-sound", tab(SampleState::Headset, 0)),
        ("headset-microphone", tab(SampleState::Headset, 1)),
        ("headset-controls", tab(SampleState::Headset, 2)),
        ("headset-battery", tab(SampleState::Headset, 3)),
        ("headset-device", tab(SampleState::Headset, 4)),
        ("headset-attention", tab(SampleState::HeadsetAttention, 0)),
        (
            "headset-spare-battery",
            tab(SampleState::HeadsetSpareBattery, 3),
        ),
        (
            "headset-no-spare-battery",
            tab(SampleState::HeadsetNoSpareBattery, 3),
        ),
        ("headset-off-sound", tab(SampleState::HeadsetOff, 0)),
        ("headset-off-microphone", tab(SampleState::HeadsetOff, 1)),
        ("headset-off-controls", tab(SampleState::HeadsetOff, 2)),
        ("headset-off-battery", tab(SampleState::HeadsetOff, 3)),
        ("headset-off-device", tab(SampleState::HeadsetOff, 4)),
        ("headset-simple-sound", tab(SampleState::HeadsetSimple, 0)),
        (
            "headset-simple-sound-saved-curve",
            model(Page::Main, language, saved_curve),
        ),
        (
            "headset-changed-preset-sound",
            tab(SampleState::HeadsetChangedPreset, 0),
        ),
        (
            "headset-changed-preset-microphone",
            tab(SampleState::HeadsetChangedPreset, 1),
        ),
        (
            "headset-simple-microphone",
            tab(SampleState::HeadsetSimple, 1),
        ),
        (
            "headset-simple-microphone-muted",
            muted(SampleState::HeadsetSimple),
        ),
        ("headset-simple-battery", tab(SampleState::HeadsetSimple, 2)),
        ("headset-simple-device", tab(SampleState::HeadsetSimple, 3)),
        (
            "headset-simple-off",
            model(
                Page::Main,
                language,
                [Msg::DevicesChanged(devices_in(
                    SampleState::HeadsetSimpleOff,
                ))],
            ),
        ),
    ]
}

/// Returns the sample mouse, connected and with every setting.
pub fn mouse() -> DeviceView {
    sample_mouse()
}

/// Returns the click on the key `id` of the sample keyboard.
pub fn pick_key(id: u8) -> Msg {
    let mut keys = corsair_keyboard().layout.into_iter().flat_map(key_parts);
    let index = keys.position(|key| key.id == PartId(id));
    Msg::Keys(KeysMsg::Pick(MapPick::Part(index.unwrap())))
}

/// Returns the steps to a keyboard whose lights show `effect`.
fn effect_steps(effect: &str) -> Vec<Msg> {
    let effect = ControlChange::Effect(effect.parse().unwrap());
    [ControlChange::Source(Source::App), effect]
        .map(|change| Msg::ChangeControl(corsair_keyboard().key, change))
        .into()
}

/// Returns the steps to a keyboard with as many profiles as it can have, and
/// then `msgs`.
fn profile_steps(msgs: Vec<ProfileMsg>) -> Vec<Msg> {
    let key = corsair_keyboard().key;
    let add = std::iter::repeat_n(ProfileMsg::Add, MAX_PROFILES - 1);
    let msgs = add.chain(msgs).map(|msg| Msg::Profile(key, msg));
    std::iter::once(Msg::ChangeControl(key, ControlChange::Source(Source::App)))
        .chain(msgs)
        .collect()
}

/// Returns the steps to a keyboard with `count` profiles, and then `msg`.
fn few_profiles(count: usize, msg: ProfileMsg) -> Vec<Msg> {
    let key = corsair_keyboard().key;
    let add = std::iter::repeat_n(ProfileMsg::Add, count - 1);
    let msgs = add.chain([msg]).map(|msg| Msg::Profile(key, msg));
    std::iter::once(Msg::ChangeControl(key, ControlChange::Source(Source::App)))
        .chain(msgs)
        .collect()
}

/// The first G key.
const G1: PartId = PartId(131);

/// Returns the steps to the page of G1, which plays a macro, and then `steps`.
fn macro_steps(steps: Vec<Msg>) -> Vec<Msg> {
    let key = corsair_keyboard().key;
    let plays = ControlChange::Key(G1, Some(KeyAction::Macro(())));
    let mut all = vec![
        Msg::ChangeControl(key, ControlChange::Source(Source::App)),
        Msg::SelectTab(1),
        pick_key(G1.0),
        Msg::ChangeControl(key, plays),
    ];
    all.extend(steps);
    all
}

/// Returns a macro of more and longer names than the page shows: Backspace,
/// the number pad and more, one after the other.
fn long_macro() -> Macro {
    let codes = ["08", "a0", "5b", "6b", "14", "2e", "61", "62", "63"];
    let steps = codes.map(|code| format!("{code}+0 {code}-50"));
    format!("until_pressed recorded {}", steps.join(" "))
        .parse()
        .unwrap()
}

/// Returns the sample keyboard that keeps its settings itself.
fn corsair_keyboard() -> DeviceView {
    devices_in(SampleState::Keyboard).remove(0)
}

/// Returns a sample wired SteelSeries Apex Pro keyboard.
pub fn steelseries_keyboard() -> DeviceView {
    DeviceView {
        key: DeviceKey::new(0x1038, 0x1610),
        short_name: Some("Apex Pro"),
        info: DeviceInfo {
            vendor_id: 0x1038,
            product_id: 0x1610,
            name: "Apex Pro".to_owned(),
            kind: DeviceKind::Keyboard,
        },
        connection: Some(Connection::Wired),
        last_connection: Connection::Wired,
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
            battery: false,
            oled: Some(OledSpec {
                width: 128,
                height: 40,
            }),
            lighting: Some(LightingCapabilities {
                static_color: true,
                onboard: true,
                brightness: BrightnessControl::StaticColorOnly,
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
        // Its page was opened just now.
        tells_firmware: true,
        firmware: Vec::new(),
    }
}

/// Returns the time of a keyboard that sleeps after `minutes`.
pub fn sleep_after(minutes: u8) -> SleepTime {
    SleepTime::after_minutes(minutes).unwrap()
}

/// Returns the sample wireless keyboard with the sleep `time`.
pub fn keyboard_that_sleeps(time: SleepTime) -> DeviceView {
    let mut keyboard = devices_in(SampleState::KeyboardWireless).remove(0);
    keyboard.settings[0] = Setting::Sleep(time);
    keyboard
}

/// Returns the sample wireless keyboard that sleeps since the app was started,
/// so nothing of it was read yet.
pub fn keyboard_never_read() -> DeviceView {
    let mut keyboard = devices_in(SampleState::KeyboardAsleep).remove(0);
    keyboard.settings = Vec::new();
    keyboard.battery = None;
    keyboard.firmware = Vec::new();
    keyboard
}

/// Returns the sample keyboard that computes its light itself, with `light`.
pub fn keyboard_with_light(light: &str) -> DeviceView {
    let mut keyboard = devices_in(SampleState::KeyboardLight).remove(0);
    let light = Setting::StoredLight(light.parse().unwrap());
    keyboard.settings = vec![Setting::Sleep(SleepTime::DEFAULT), light];
    keyboard
}

/// Returns the sample keyboard with one color, whose layout is known.
pub fn apex_pro() -> DeviceView {
    devices_in(SampleState::KeyboardOneColor).remove(0)
}

/// Returns the sample Apex Pro keyboard with lights-only computer control.
pub fn apex_pro_controlled() -> DeviceView {
    DeviceView {
        control: Some(ControlCapabilities::default()),
        is_controlled: true,
        has_memory: false,
        ..apex_pro()
    }
}

/// Returns the page of [`apex_pro`] after `msgs`, with live stats on its screen.
fn one_color_keyboard(language: Language, msgs: Vec<Msg>) -> Model {
    let first = Msg::DevicesChanged(vec![apex_pro()]);
    let steps = steps_in(SampleState::KeyboardOneColor);
    let all = std::iter::once(first).chain(steps).chain(msgs);
    model(Page::Main, language, all)
}

/// Returns the steps to a keyboard that works from its own memory.
fn on_its_memory(view: DeviceView) -> Vec<Msg> {
    let memory = Msg::ChangeControl(view.key, ControlChange::Source(Source::Device));
    let memory = view.control.is_some().then_some(memory);
    let first = Msg::DevicesChanged(vec![view]);
    std::iter::once(first).chain(memory).collect()
}

/// Returns the page of [`apex_pro_controlled`] after `msgs`.
fn lights_only_keyboard(language: Language, msgs: Vec<Msg>) -> Model {
    let first = on_its_memory(apex_pro_controlled());
    let steps = steps_in(SampleState::KeyboardOneColor);
    let all = first.into_iter().chain(steps).chain(msgs);
    model(Page::Main, language, all)
}

/// Returns the sample SteelSeries Apex Pro keyboard with static lighting and 75% brightness.
fn steelseries_keyboard_static_lighting() -> DeviceView {
    let mut keyboard = steelseries_keyboard();
    keyboard.settings = vec![
        Setting::Brightness(Brightness::new(75).unwrap()),
        Setting::Lighting(Lighting::Static(RgbColor::new(0x00, 0xCC, 0xFF))),
    ];
    keyboard
}

/// Returns the sample SteelSeries Apex Pro keyboard while not connected.
fn disconnected_keyboard() -> DeviceView {
    let mut keyboard = steelseries_keyboard();
    keyboard.connection = None;
    keyboard
}

/// Returns the states of the settings page, by name.
fn settings_states(language: Language) -> Vec<(&'static str, Model)> {
    let settings = |msgs: Vec<Msg>| {
        let opened = [
            Msg::DevicesChanged(vec![mouse()]),
            Msg::ShowPage(Page::Settings),
        ];
        model(Page::Main, language, opened.into_iter().chain(msgs))
    };
    let checked = |result: UpdateResult| settings(vec![Msg::UpdateChecked(result)]);
    let version = "0.2.0".to_owned();
    let available = UpdateStatus::Available {
        version: version.clone(),
    };
    let installing = |msg: Msg| {
        settings(vec![
            Msg::UpdateChecked(Ok(available.clone())),
            Msg::InstallUpdate,
            msg,
        ])
    };
    let restarted = |running: &str| Model {
        update: UpdateState::after_restart(version.clone(), running),
        ..settings(Vec::new())
    };

    vec![
        ("settings-idle", settings(Vec::new())),
        (
            "settings-start-blocked",
            settings(vec![Msg::StartBlocked(true)]),
        ),
        (
            "settings-portable",
            Model {
                portable: true,
                ..settings(Vec::new())
            },
        ),
        ("settings-checking", settings(vec![Msg::CheckForUpdates])),
        ("settings-up-to-date", checked(Ok(UpdateStatus::UpToDate))),
        (
            "settings-no-releases",
            checked(Ok(UpdateStatus::NoReleases)),
        ),
        ("settings-available", checked(Ok(available.clone()))),
        ("settings-error", checked(Err(long_error()))),
        (
            "settings-downloading",
            installing(Msg::UpdateProgress {
                version: version.clone(),
                percent: 45,
            }),
        ),
        (
            "settings-update-failed",
            installing(Msg::UpdateInstallFailed(long_error())),
        ),
        ("settings-updated", restarted("0.2.0")),
        ("settings-not-updated", restarted("0.1.0")),
    ]
}

/// Returns the states of a card with as many colors used last as there can be,
/// by name.
fn last_color_states(language: Language) -> [(&'static str, Model); 3] {
    let filled = |view: DeviceView, msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::DevicesChanged(vec![view])).chain(msgs);
        let mut model = model(Page::Main, language, msgs);
        // As many as there can be.
        let colors = (1..=7).map(|level| RgbColor::new(level * 30, 0x80, 0xC0));
        model.preferences.last_colors = colors.collect();
        model
    };
    let on = Msg::ChangeControl(corsair_keyboard().key, ControlChange::Source(Source::App));
    let stored = devices_in(SampleState::KeyboardLightColor).remove(0);
    [
        ("keyboard-last-colors", filled(corsair_keyboard(), vec![on])),
        (
            "keyboard-last-colors-effect",
            filled(corsair_keyboard(), effect_steps("wave two right 2")),
        ),
        (
            "keyboard-last-colors-stored",
            filled(stored, steps_in(SampleState::KeyboardLightColor)),
        ),
    ]
}

/// Returns a changed setting of the mouse that it took, so it can be undone.
fn changed_lift_off() -> Vec<Msg> {
    let setting = Setting::LiftOff(LiftOff::High);
    let mut mouse = mouse();
    mouse.settings.retain(|it| it.kind() != setting.kind());
    mouse.settings.push(setting);
    vec![
        Msg::ApplySetting(mouse.key, setting),
        Msg::DevicesChanged(vec![mouse.clone()]),
        Msg::SettingTaken(mouse.key, setting),
    ]
}

/// Returns a model showing `page` after `msgs`.
fn model(page: Page, language: Language, msgs: impl IntoIterator<Item = Msg>) -> Model {
    let mut model = Model::new(page, language, Vec::new(), Preferences::default());
    // As in the running app, which learns the width when its window comes into view.
    app::update(&mut model, Msg::ScreenWidth(Some(SCREEN_WIDTH)));
    for msg in msgs {
        // The effects are work for the running app; only the screen counts.
        app::update(&mut model, msg);
    }
    model
}

fn mouse_with_battery(percent: u8) -> DeviceView {
    DeviceView {
        battery: Battery::new(percent, false).ok(),
        ..mouse()
    }
}

fn mouse_without_battery() -> DeviceView {
    let mut view = mouse();
    view.capabilities.battery = false;
    view.battery = None;
    view
}

/// Returns the sample mouse with this filter for a single scroll step, or without a
/// known one.
pub fn mouse_with_scroll_guard(guard: Option<ScrollGuard>) -> DeviceView {
    let mut view = mouse();
    view.settings
        .retain(|setting| setting.kind() != SettingKind::ScrollGuard);
    view.settings.extend(guard.map(Setting::ScrollGuard));
    view
}

fn mouse_with_long_name() -> DeviceView {
    let mut view = mouse();
    "Turtle Beach Stealth Pro Wireless Gaming Headset with a very long name"
        .clone_into(&mut view.info.name);
    view
}

/// Returns more mice than the bar has room for, "Mouse 1" at the top.
pub fn many_mice() -> Vec<DeviceView> {
    (1..=MANY)
        .map(|number| {
            let mut view = mouse();
            view.info.product_id = number;
            view.info.name = format!("Mouse {number}");
            view.key = DeviceKey::new(view.info.vendor_id, number);
            view
        })
        .collect()
}

fn long_error() -> String {
    "the connection was closed before the answer arrived; "
        .chars()
        .cycle()
        .take(ERROR_LENGTH)
        .collect()
}

#[test]
fn state_names_are_unique() {
    let states = states(Language::English);

    let names: HashSet<_> = states.iter().map(|state| state.name).collect();

    assert_eq!(names.len(), states.len());
}
