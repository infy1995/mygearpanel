//! State, messages and screens of the app (the Elm-style core).
//!
//! [`update`] changes the [`Model`] for a [`Msg`] and returns the
//! [`Effect`] the caller must start (e.g. an update check on a worker
//! thread). [`view`] describes the screen; it only composes widgets of
//! `omnigear_ui::widget`. Neither touches the OS, so both are unit tested.

use omnigear_core::{DeviceInfo, DeviceKind, Setting};
use omnigear_i18n::{Language, Strings};
use omnigear_ui::widget::{Button, Card, Icon, IconTone, Label, Pill, SegmentedControl};
use omnigear_ui::{Align, Element, Glyph, Length, Space, TextRole};

use crate::devices::{DeviceFailure, DeviceView, SaveFailure};
use crate::gallery::{self, Gallery, GalleryMsg};
use crate::settings_store::DeviceKey;
use crate::updates::{self, UpdateResult};

/// The name of the app, the same in every language.
pub const APP_NAME: &str = "OmniGear";

/// The version shown in the app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Which page the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    /// Devices and app information.
    #[default]
    Main,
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

/// The state of the update check.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateCheck {
    /// Not started yet.
    #[default]
    Idle,
    /// Waiting for GitHub.
    Checking,
    /// Finished with this result.
    Done(UpdateResult),
}

/// Everything the app shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    /// The page shown.
    pub page: Page,
    /// The language of every text.
    pub language: Language,
    /// Connected devices, in the order found.
    pub devices: Vec<DeviceSummary>,
    /// The devices as the device worker last reported them.
    pub device_views: Vec<DeviceView>,
    /// The last problem of the device worker, until the next one.
    pub device_problem: Option<DeviceProblem>,
    /// Whether the device worker is still looking for the devices at start;
    /// the page shows that instead of "no devices".
    pub searching: bool,
    /// Whether G HUB runs and may overwrite the settings.
    pub g_hub_running: bool,
    /// Index of the selected device in `devices`.
    pub selected_device: usize,
    /// The update check.
    pub update_check: UpdateCheck,
    /// Sample state of the gallery page.
    pub gallery: Gallery,
}

impl Model {
    /// Creates the model for `page` in `language` with `devices`.
    #[must_use]
    pub fn new(page: Page, language: Language, devices: Vec<DeviceSummary>) -> Self {
        Self {
            page,
            language,
            devices,
            ..Self::default()
        }
    }

    /// Returns every text in the current language.
    #[must_use]
    pub fn strings(&self) -> &'static Strings {
        self.language.strings()
    }
}

/// A problem of the device worker, for the page to word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceProblem {
    /// A device did not take or give a setting.
    Failed(DeviceFailure),
    /// The settings file was not saved.
    NotSaved(SaveFailure),
    /// The device worker could not start.
    WorkerNotStarted(std::io::ErrorKind),
}

/// Something that happened in the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// The user asked for an update check.
    CheckForUpdates,
    /// The update check finished with this result.
    UpdateChecked(UpdateResult),
    /// The user picked the device at this index.
    SelectDevice(usize),
    /// The user picked a language.
    SetLanguage(Language),
    /// Something happened on the gallery page.
    Gallery(GalleryMsg),
    /// The user changed a setting of a device.
    ApplySetting(DeviceKey, Setting),
    /// The device worker started looking for the devices.
    SearchingDevices,
    /// The device worker reports the devices it knows.
    DevicesChanged(Vec<DeviceView>),
    /// A device did not take or give a setting.
    ApplyFailed(DeviceFailure),
    /// The settings file was not saved; the values stay in memory.
    SaveFailed(SaveFailure),
    /// The device worker thread could not start.
    DeviceWorkerFailed(std::io::ErrorKind),
    /// G HUB started (`true`) or stopped (`false`).
    GHubRunning(bool),
}

/// Work that [`update`] asks the caller to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing to do.
    None,
    /// Check for updates on a worker thread and send
    /// [`Msg::UpdateChecked`] when done.
    CheckForUpdates,
    /// Send [`Command::Apply`](crate::devices::Command::Apply) to the
    /// device worker.
    ApplySetting(DeviceKey, Setting),
}

/// Changes `model` for `msg`.
pub fn update(model: &mut Model, msg: Msg) -> Effect {
    match msg {
        Msg::CheckForUpdates => {
            if model.update_check == UpdateCheck::Checking {
                return Effect::None;
            }
            model.update_check = UpdateCheck::Checking;
            Effect::CheckForUpdates
        }
        Msg::UpdateChecked(result) => {
            model.update_check = UpdateCheck::Done(result);
            Effect::None
        }
        Msg::SetLanguage(language) => {
            model.language = language;
            Effect::None
        }
        Msg::SelectDevice(index) => {
            if index < model.devices.len() {
                model.selected_device = index;
            }
            Effect::None
        }
        Msg::Gallery(msg) => {
            gallery::update(&mut model.gallery, msg);
            Effect::None
        }
        Msg::ApplySetting(device, setting) => Effect::ApplySetting(device, setting),
        Msg::SearchingDevices => {
            model.searching = true;
            Effect::None
        }
        Msg::DevicesChanged(views) => {
            model.searching = false;
            model.devices = views
                .iter()
                .map(|view| DeviceSummary::from_info(&view.info))
                .collect();
            if model.selected_device >= model.devices.len() {
                model.selected_device = 0;
            }
            model.device_views = views;
            Effect::None
        }
        Msg::ApplyFailed(failure) => {
            model.device_problem = Some(DeviceProblem::Failed(failure));
            Effect::None
        }
        Msg::SaveFailed(failure) => {
            model.device_problem = Some(DeviceProblem::NotSaved(failure));
            Effect::None
        }
        Msg::DeviceWorkerFailed(kind) => {
            model.searching = false;
            model.device_problem = Some(DeviceProblem::WorkerNotStarted(kind));
            Effect::None
        }
        Msg::GHubRunning(running) => {
            model.g_hub_running = running;
            Effect::None
        }
    }
}

/// Describes the page of `model`.
#[must_use]
pub fn view(model: &Model) -> Element<Msg> {
    match model.page {
        Page::Main => main_page(model),
        Page::Gallery => gallery::view(&model.gallery, model.strings()),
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

/// Returns a page with `title` above `sections`, the frame of every page.
pub(crate) fn page(title: &str, subtitle: &str, sections: Vec<Element<Msg>>) -> Element<Msg> {
    let header = Element::row(vec![
        Label::new(title).role(TextRole::PageTitle).into(),
        Element::spacer(),
        Label::new(subtitle).role(TextRole::Caption).into(),
    ])
    .spacing(Space::M);
    let children = std::iter::once(header).chain(sections).collect();
    Element::column(children)
        .padding(Space::Xxl, Space::Xl)
        .spacing(Space::L)
}

fn main_page(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    page(
        APP_NAME,
        &(strings.version)(VERSION),
        vec![
            Label::new(strings.devices).role(TextRole::Caption).into(),
            devices(model),
            about(model),
        ],
    )
}

fn devices(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    if model.devices.is_empty() {
        let text = Element::column(vec![
            Label::new(strings.no_devices).into(),
            Label::new(strings.no_devices_hint)
                .role(TextRole::Muted)
                .into(),
        ])
        .spacing(Space::Xs)
        .width(Length::Fill);
        let content = Element::row(vec![
            Icon::new(Glyph::DEVICES)
                .large()
                .tone(IconTone::Muted)
                .into(),
            text,
        ])
        .spacing(Space::L);
        return Card::new().child(content).into();
    }
    let pills = model
        .devices
        .iter()
        .enumerate()
        .map(|(index, device)| {
            Pill::new(device_glyph(device.kind), device.name.as_str())
                .detail(device.ids.as_str())
                .selected(index == model.selected_device)
                .on_click(Msg::SelectDevice(index))
                .into()
        })
        .collect();
    Element::row(pills).spacing(Space::S)
}

fn about(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    let (button, status) = match &model.update_check {
        UpdateCheck::Idle => (
            Button::primary(strings.check_for_updates).on_click(Msg::CheckForUpdates),
            String::new(),
        ),
        UpdateCheck::Checking => (
            Button::primary(strings.checking_for_updates),
            strings.asking_github.to_owned(),
        ),
        UpdateCheck::Done(result) => (
            Button::primary(strings.check_again).on_click(Msg::CheckForUpdates),
            updates::status_text(result, strings),
        ),
    };
    let actions = Element::row(vec![
        button.icon(Glyph::REFRESH).into(),
        Label::new(status).role(TextRole::Muted).into(),
    ])
    .spacing(Space::M);
    Card::new()
        .title(strings.about)
        .child(Label::new(format!("{APP_NAME} {VERSION}")))
        .child(Label::new(strings.about_description).role(TextRole::Muted))
        .child(language_picker(model.language, strings))
        .child(actions)
        .into()
}

/// Returns the language picker: a label and one segment per language.
fn language_picker(current: Language, strings: &Strings) -> Element<Msg> {
    let selected = Language::ALL
        .iter()
        .position(|language| *language == current)
        .unwrap_or_default();
    let languages = SegmentedControl::new(
        Language::ALL
            .into_iter()
            .map(|language| (language.name().to_owned(), Msg::SetLanguage(language))),
        selected,
    );
    Element::row(vec![
        Label::new(strings.language).role(TextRole::Muted).into(),
        languages.into(),
    ])
    .spacing(Space::M)
    .align(Align::Center)
}
#[cfg(test)]
mod tests {
    use omnigear_ui::{RecordingCanvas, Theme};

    use super::*;
    use crate::devices::{FailedAction, FailureReason};
    use crate::updates::UpdateStatus;

    fn device(name: &str, kind: DeviceKind) -> DeviceSummary {
        DeviceSummary {
            name: name.to_owned(),
            kind,
            ids: "046d:c547".to_owned(),
        }
    }

    /// Returns every text `view` draws for `model`.
    fn texts(model: &Model) -> Vec<String> {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let mut root = view(model);
        root.layout(
            omnigear_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
            &mut canvas,
            &theme,
        );
        root.paint(
            &mut canvas,
            &theme,
            &omnigear_ui::element::Interaction::default(),
        );
        canvas.texts().into_iter().map(str::to_owned).collect()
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
        assert_eq!(model.update_check, UpdateCheck::Checking);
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

        assert_eq!(
            model.update_check,
            UpdateCheck::Done(Ok(UpdateStatus::UpToDate))
        );
    }

    #[test]
    fn update_set_language_changes_language() {
        let mut model = Model::default();

        update(&mut model, Msg::SetLanguage(Language::Polish));

        assert_eq!(model.language, Language::Polish);
    }

    #[test]
    fn view_in_polish_shows_polish_texts() {
        let mut model = Model::default();
        update(&mut model, Msg::CheckForUpdates);
        update(&mut model, Msg::UpdateChecked(Ok(UpdateStatus::UpToDate)));

        update(&mut model, Msg::SetLanguage(Language::Polish));

        let texts = texts(&model);
        let strings = Language::Polish.strings();
        for expected in [
            strings.no_devices,
            strings.check_again,
            strings.update_up_to_date,
        ] {
            assert!(
                texts.contains(&expected.to_owned()),
                "{expected} missing in {texts:?}"
            );
        }
    }

    #[test]
    fn view_language_picker_offers_every_language() {
        let texts = texts(&Model::default());

        for language in Language::ALL {
            assert!(texts.contains(&language.name().to_owned()), "{texts:?}");
        }
    }

    #[test]
    fn update_select_device_out_of_range_is_ignored() {
        let mut model = Model::new(
            Page::Main,
            Language::English,
            vec![device("A", DeviceKind::Mouse)],
        );

        update(&mut model, Msg::SelectDevice(3));

        assert_eq!(model.selected_device, 0);
    }

    #[test]
    fn view_without_devices_shows_empty_state() {
        let texts = texts(&Model::default());

        assert!(
            texts.contains(&"No supported devices found.".to_owned()),
            "{texts:?}"
        );
        assert!(texts.contains(&"Check for updates".to_owned()), "{texts:?}");
    }

    #[test]
    fn view_with_devices_shows_one_pill_each() {
        let model = Model::new(
            Page::Main,
            Language::English,
            vec![
                device("Mouse A", DeviceKind::Mouse),
                device("Headset B", DeviceKind::Headset),
            ],
        );

        let texts = texts(&model);

        assert!(texts.contains(&"Mouse A".to_owned()), "{texts:?}");
        assert!(texts.contains(&"Headset B".to_owned()), "{texts:?}");
        assert!(!texts.contains(&"No supported devices found.".to_owned()));
    }

    #[test]
    fn view_while_checking_disables_button() {
        let mut model = Model::default();
        update(&mut model, Msg::CheckForUpdates);
        let mut root = view(&model);
        root.layout(
            omnigear_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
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
            key: DeviceKey::new(0x046d, 0xc547),
            info: DeviceInfo {
                vendor_id: 0x046d,
                product_id: 0xc547,
                name: "Test Mouse".to_owned(),
                kind: DeviceKind::Mouse,
            },
            connection: None,
            capabilities: omnigear_core::Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                lift_off: false,
                dpi_xy: false,
                battery: false,
            },
            supported: Vec::new(),
            settings: Vec::new(),
            battery: None,
        };
        let mut model = Model::new(
            Page::Main,
            Language::English,
            vec![
                device("A", DeviceKind::Mouse),
                device("B", DeviceKind::Mouse),
            ],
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
        let setting = Setting::LiftOff(omnigear_core::LiftOff::Low);

        let effect = update(&mut Model::default(), Msg::ApplySetting(key, setting));

        assert_eq!(effect, Effect::ApplySetting(key, setting));
    }

    #[test]
    fn update_worker_reports_are_kept_in_model() {
        let mut model = Model::default();

        let failure = DeviceFailure {
            device: DeviceKey::new(0x046d, 0x40a9),
            action: FailedAction::Apply,
            setting: Some(omnigear_core::SettingKind::Dpi),
            reason: FailureReason::TimedOut,
        };

        update(&mut model, Msg::GHubRunning(true));
        update(&mut model, Msg::ApplyFailed(failure));

        assert!(model.g_hub_running);
        assert_eq!(model.device_problem, Some(DeviceProblem::Failed(failure)));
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
            model.device_problem,
            Some(DeviceProblem::WorkerNotStarted(
                std::io::ErrorKind::OutOfMemory
            ))
        );
    }

    #[test]
    fn device_glyph_differs_per_kind() {
        assert_ne!(
            device_glyph(DeviceKind::Mouse),
            device_glyph(DeviceKind::Headset)
        );
    }
}
