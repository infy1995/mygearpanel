//! The named states of the pages. A new device state or page gets a line in
//! [`states`] or `settings_states`; every check of `layout` then covers it.

use std::collections::HashSet;
use std::io::ErrorKind;

use omnigear_app::app::{self, Model, Msg, Page, UpdateState};
use omnigear_app::devices::{
    DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure, VendorApp,
};
use omnigear_app::preferences::Preferences;
use omnigear_app::sample::{SampleState, devices_in, sample_mouse};
use omnigear_app::settings_store::DeviceKey;
use omnigear_app::updates::{UpdateResult, UpdateStatus};
use omnigear_core::{
    Battery, Capabilities, Connection, DeviceInfo, DeviceKind, OledSpec, SettingKind,
};
use omnigear_i18n::Language;

/// How many mice the state `many-devices` has: more than the sidebar has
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
    let gg = Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]);

    [
        ("no-device", main(Vec::new(), Vec::new())),
        (
            "searching",
            model(Page::Main, language, [Msg::SearchingDevices]),
        ),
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
            "steelseries-gg",
            main(vec![steelseries_keyboard()], vec![gg]),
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
    .chain(settings_states(language))
    .map(|(name, model)| State { name, model })
    .collect()
}

/// Returns the sample mouse, connected and with every setting.
pub fn mouse() -> DeviceView {
    sample_mouse()
}

/// Returns a sample wired SteelSeries Apex Pro keyboard.
fn steelseries_keyboard() -> DeviceView {
    DeviceView {
        key: DeviceKey::new(0x1038, 0x1610),
        info: DeviceInfo {
            vendor_id: 0x1038,
            product_id: 0x1610,
            name: "Apex Pro".to_owned(),
            kind: DeviceKind::Keyboard,
        },
        connection: Some(Connection::Wired),
        last_connection: Connection::Wired,
        capabilities: Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            lift_off: false,
            dpi_xy: false,
            battery: false,
            oled: Some(OledSpec {
                width: 128,
                height: 40,
            }),
        },
        supported: Vec::new(),
        settings: Vec::new(),
        battery: None,
    }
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

/// Returns a model showing `page` after `msgs`.
fn model(page: Page, language: Language, msgs: impl IntoIterator<Item = Msg>) -> Model {
    let mut model = Model::new(page, language, Vec::new(), Preferences::default());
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

fn mouse_with_long_name() -> DeviceView {
    let mut view = mouse();
    "Turtle Beach Stealth Pro Wireless Gaming Headset with a very long name"
        .clone_into(&mut view.info.name);
    view
}

/// Returns more mice than the sidebar has room for, "Mouse 1" at the top.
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
