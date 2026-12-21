//! The named states of the pages. A new device state or page gets a line in
//! [`states`]; every check of `layout` then covers it.

use std::collections::HashSet;
use std::io::ErrorKind;

use omnigear_app::app::{self, Model, Msg, Page};
use omnigear_app::devices::{DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure};
use omnigear_app::preferences::Preferences;
use omnigear_app::sample::{SampleState, devices_in, sample_mouse};
use omnigear_app::settings_store::DeviceKey;
use omnigear_app::updates::{UpdateResult, UpdateStatus};
use omnigear_core::{Battery, SettingKind};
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
    let settings = |msgs: Vec<Msg>| {
        let msgs = std::iter::once(Msg::ShowPage(Page::Settings)).chain(msgs);
        main(vec![mouse()], msgs.collect())
    };
    let checked = |result: UpdateResult| settings(vec![Msg::UpdateChecked(result)]);
    let failure = Msg::ApplyFailed(DeviceFailure {
        device: mouse().key,
        action: FailedAction::Apply,
        setting: Some(SettingKind::DpiXy),
        reason: FailureReason::TimedOut,
    });
    let available = UpdateStatus::Available {
        version: "0.2.0".to_owned(),
    };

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
        ("g-hub", main(vec![mouse()], vec![Msg::GHubRunning(true)])),
        (
            "g-hub-and-failure",
            main(vec![mouse()], vec![Msg::GHubRunning(true), failure]),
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
        ("settings-idle", settings(Vec::new())),
        ("settings-checking", settings(vec![Msg::CheckForUpdates])),
        ("settings-up-to-date", checked(Ok(UpdateStatus::UpToDate))),
        (
            "settings-no-releases",
            checked(Ok(UpdateStatus::NoReleases)),
        ),
        ("settings-available", checked(Ok(available))),
        ("settings-error", checked(Err(long_error()))),
        ("gallery", model(Page::Gallery, language, [])),
    ]
    .into_iter()
    .map(|(name, model)| State { name, model })
    .collect()
}

/// Returns the sample mouse, connected and with every setting.
pub fn mouse() -> DeviceView {
    sample_mouse()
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

fn many_mice() -> Vec<DeviceView> {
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
