//! State, messages and screens of the app (the Elm-style core).
//!
//! [`update`] changes the [`Model`] for a [`Msg`] and returns the
//! [`Effect`] the caller must start (e.g. an update check on a worker
//! thread). [`view`] describes the screen; it only composes widgets of
//! `omnigear_ui::widget`. Neither touches the OS, so both are unit tested.

use omnigear_core::{DeviceInfo, DeviceKind, Dpi, Setting, SettingKind};
use omnigear_i18n::{Language, Strings};
use omnigear_ui::widget::{Banner, Button, Card, Icon, IconTone, Label, Pill, SegmentedControl};
use omnigear_ui::{Element, Glyph, Length, Space, TextRole};

use crate::devices::{DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure};
use crate::gallery::{self, Gallery, GalleryMsg};
use crate::mouse_page;
use crate::settings_store::DeviceKey;
use crate::updates::{self, UpdateResult};

/// The name of the app, the same in every language.
pub const APP_NAME: &str = "OmniGear";

/// The version shown in the app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Which page the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    /// The devices and their settings.
    #[default]
    Main,
    /// Language, update check and app information (the gear button).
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
    /// Devices whose X and Y sensitivity the user chose to set separately.
    pub separate_xy: Vec<DeviceKey>,
    /// X and Y sensitivity asked of a device that the device worker has not
    /// reported back yet. It is shown, and steps start from it, so the page
    /// follows the user at once (a released slider does not jump back, quick
    /// arrow presses do not repeat a value). It goes when the worker reports
    /// it, when the request fails (the device keeps its value, and the page
    /// shows that value again), or when the device goes away.
    pub pending_dpi: Vec<(DeviceKey, Dpi, Dpi)>,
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

/// Which axes a DPI value is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpiAxis {
    /// Both axes: plain DPI.
    Both,
    /// Only the horizontal axis.
    X,
    /// Only the vertical axis.
    Y,
}

/// Something that happened in the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// The user asked for an update check.
    CheckForUpdates,
    /// The update check finished with this result.
    UpdateChecked(UpdateResult),
    /// The user opened a page (the gear button, Back or Escape).
    ShowPage(Page),
    /// The user picked the device at this index.
    SelectDevice(usize),
    /// The user picked a language.
    SetLanguage(Language),
    /// Something happened on the gallery page.
    Gallery(GalleryMsg),
    /// The user changed a setting of a device.
    ApplySetting(DeviceKey, Setting),
    /// The user picked a DPI (from a slider or a preset) for some axes of
    /// a device.
    SetDpi(DeviceKey, DpiAxis, u32),
    /// The user switched separate X and Y sensitivity on (`true`) or off.
    SetSeparateXy(DeviceKey, bool),
    /// The user hid the shown device problem.
    DismissProblem,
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
        Msg::ShowPage(page) => {
            model.page = page;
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
        Msg::SetDpi(device, axis, value) => set_dpi(model, device, axis, value),
        Msg::SetSeparateXy(device, separate) => set_separate_xy(model, device, separate),
        Msg::DismissProblem => {
            model.device_problem = None;
            Effect::None
        }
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
            // A request is done once the device reports its value; a device
            // that went away or is not connected shows what it has.
            model.pending_dpi.retain(|&(key, x, y)| {
                views.iter().any(|view| {
                    view.key == key
                        && view.connection.is_some()
                        && mouse_page::dpi_xy(view) != Some((x, y))
                })
            });
            model.device_views = views;
            Effect::None
        }
        Msg::ApplyFailed(failure) => {
            let dpi_failed = matches!(
                failure.setting,
                Some(SettingKind::Dpi | SettingKind::DpiXy) | None
            );
            if dpi_failed {
                model.pending_dpi.retain(|&(key, ..)| key != failure.device);
            }
            if !is_link_failure_of_worker(failure) {
                model.device_problem = Some(DeviceProblem::Failed(failure));
            }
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
        Page::Settings => settings_page(model),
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
}

/// Returns whether `failure` only says that a device the worker talked to
/// on its own (reading, restoring, taking control) is asleep or did not
/// answer. The pill already says "Not connected" and the values are sent
/// again on the next connect, so no banner is shown; a value the user chose
/// is always reported.
fn is_link_failure_of_worker(failure: DeviceFailure) -> bool {
    failure.action != FailedAction::Apply
        && matches!(
            failure.reason,
            FailureReason::NotConnected | FailureReason::TimedOut
        )
}

/// Sends the DPI `value` for `axis`; the other axis keeps its value.
///
/// A preset (both axes) picked while the X and Y sliders are shown keeps
/// them shown.
fn set_dpi(model: &mut Model, device: DeviceKey, axis: DpiAxis, value: u32) -> Effect {
    // The sliders only offer values in the range of the device, which lies
    // within the range of `Dpi`.
    let Ok(dpi) = Dpi::new(value) else {
        return Effect::None;
    };
    let current = model
        .device_views
        .iter()
        .find(|view| view.key == device)
        .and_then(|view| shown_dpi_xy(model, view))
        .unwrap_or((dpi, dpi));
    // The X and Y sliders are shown while the axes differ, even without the
    // switch turned on; a preset makes them equal, so it is recorded here.
    if axis == DpiAxis::Both && current.0 != current.1 && !model.separate_xy.contains(&device) {
        model.separate_xy.push(device);
    }
    let setting = match axis {
        DpiAxis::Both => Setting::Dpi(dpi),
        DpiAxis::X => Setting::DpiXy {
            x: dpi,
            y: current.1,
        },
        DpiAxis::Y => Setting::DpiXy {
            x: current.0,
            y: dpi,
        },
    };
    request_dpi(model, device, setting)
}

/// Asks the device worker for the DPI `setting` and shows it until the
/// worker reports it (see [`Model::pending_dpi`]).
fn request_dpi(model: &mut Model, device: DeviceKey, setting: Setting) -> Effect {
    let (x, y) = match setting {
        Setting::Dpi(dpi) => (dpi, dpi),
        Setting::DpiXy { x, y } => (x, y),
        Setting::PollingRate(_) | Setting::LiftOff(_) => {
            return Effect::ApplySetting(device, setting);
        }
    };
    model.pending_dpi.retain(|&(key, ..)| key != device);
    model.pending_dpi.push((device, x, y));
    Effect::ApplySetting(device, setting)
}

/// Returns the X and Y sensitivity to show for `view`: the one asked for
/// and not reported yet, else the reported one.
fn shown_dpi_xy(model: &Model, view: &DeviceView) -> Option<(Dpi, Dpi)> {
    model
        .pending_dpi
        .iter()
        .find(|(key, ..)| *key == view.key)
        .map(|&(_, x, y)| (x, y))
        .or_else(|| mouse_page::dpi_xy(view))
}

/// Shows one slider per axis, or one for both; going back to one slider
/// sets Y to X, so the mouse matches the screen.
fn set_separate_xy(model: &mut Model, device: DeviceKey, separate: bool) -> Effect {
    model.separate_xy.retain(|key| *key != device);
    if separate {
        model.separate_xy.push(device);
        return Effect::None;
    }
    let current = model
        .device_views
        .iter()
        .find(|view| view.key == device)
        .and_then(|view| shown_dpi_xy(model, view));
    match current {
        Some((x, y)) if x != y => request_dpi(model, device, Setting::Dpi(x)),
        _ => Effect::None,
    }
}

fn main_page(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    let mut sections = Vec::new();
    if model.g_hub_running {
        sections.push(Banner::warning(strings.g_hub_running).into());
    }
    if let Some(problem) = model.device_problem {
        sections.push(
            Banner::danger(mouse_page::problem_text(problem, strings))
                .action(strings.dismiss, Msg::DismissProblem)
                .into(),
        );
    }
    sections.push(Label::new(strings.devices).role(TextRole::Caption).into());
    sections.push(devices(model));
    let selected = model
        .device_views
        .get(model.selected_device)
        .filter(|view| view.info.kind == DeviceKind::Mouse);
    if let Some(view) = selected {
        let separate = model.separate_xy.contains(&view.key);
        let dpi = shown_dpi_xy(model, view);
        sections.push(mouse_page::settings(view, dpi, separate, strings));
    }
    let header = vec![
        Label::new(APP_NAME).role(TextRole::PageTitle).into(),
        Element::spacer(),
        Label::new((strings.version)(VERSION))
            .role(TextRole::Caption)
            .into(),
        Button::secondary(strings.settings)
            .icon(Glyph::SETTINGS)
            .on_click(Msg::ShowPage(Page::Settings))
            .into(),
    ];
    frame(header, sections)
}

/// Returns the settings page: language, update check and app information.
/// Back and Escape return to the main page.
fn settings_page(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    let header = vec![
        Button::link(strings.back)
            .icon(Glyph::BACK)
            .on_click(Msg::ShowPage(Page::Main))
            .into(),
        Label::new(strings.settings)
            .role(TextRole::PageTitle)
            .into(),
    ];
    let language = Card::new()
        .title(strings.language)
        .child(language_picker(model.language));
    let about = Card::new()
        .title(strings.about)
        .child(Label::new(format!("{APP_NAME} {VERSION}")))
        .child(Label::new(strings.about_description).role(TextRole::Muted));
    let sections = vec![language.into(), updates_card(model), about.into()];
    frame(header, sections).on_escape(Msg::ShowPage(Page::Main))
}

fn devices(model: &Model) -> Element<Msg> {
    let strings = model.strings();
    if model.devices.is_empty() {
        let (glyph, lines) = if model.searching {
            (
                Glyph::REFRESH,
                vec![Label::new(strings.searching_devices).into()],
            )
        } else {
            (
                Glyph::DEVICES,
                vec![
                    Label::new(strings.no_devices).into(),
                    Label::new(strings.no_devices_hint)
                        .role(TextRole::Muted)
                        .into(),
                ],
            )
        };
        let text = Element::column(lines)
            .spacing(Space::Xs)
            .width(Length::Fill);
        let content = Element::row(vec![
            Icon::new(glyph).large().tone(IconTone::Muted).into(),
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
            // Without a report of the worker (a screenshot), the IDs.
            let detail = model.device_views.get(index).map_or_else(
                || Some(device.ids.clone()),
                |view| mouse_page::status(view, strings),
            );
            let pill = Pill::new(device_glyph(device.kind), device.name.as_str());
            let pill = match detail {
                Some(detail) => pill.detail(detail),
                None => pill,
            };
            pill.selected(index == model.selected_device)
                .on_click(Msg::SelectDevice(index))
                .into()
        })
        .collect();
    Element::row(pills).spacing(Space::S)
}

/// Returns the card with the update check and its result.
fn updates_card(model: &Model) -> Element<Msg> {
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
    Card::new().title(strings.updates).child(actions).into()
}

/// Returns the language picker: one segment per language.
fn language_picker(current: Language) -> Element<Msg> {
    let selected = Language::ALL
        .iter()
        .position(|language| *language == current)
        .unwrap_or_default();
    SegmentedControl::new(
        Language::ALL
            .into_iter()
            .map(|language| (language.name().to_owned(), Msg::SetLanguage(language))),
        selected,
    )
    .into()
}
#[cfg(test)]
mod tests {
    use omnigear_ui::{RecordingCanvas, Theme};

    use super::*;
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

    /// Returns the default model showing the settings page.
    fn settings_model() -> Model {
        Model::new(Page::Settings, Language::English, Vec::new())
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
            (&main, strings.no_devices),
            (&main, strings.settings),
            (&settings, strings.settings),
            (&settings, strings.back),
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
    fn view_gear_opens_settings_and_back_returns() {
        let mut model = Model::default();

        assert!(messages(&model).contains(&Msg::ShowPage(Page::Settings)));
        update(&mut model, Msg::ShowPage(Page::Settings));
        assert_eq!(model.page, Page::Settings);

        assert!(messages(&model).contains(&Msg::ShowPage(Page::Main)));
        update(&mut model, Msg::ShowPage(Page::Main));
        assert_eq!(model.page, Page::Main);
    }

    #[test]
    fn program_tab_to_the_gear_and_enter_opens_settings() {
        use omnigear_ui::{InputEvent, Key, Program, Size};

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
        // How many Tab presses reach the gear, in the order Tab walks.
        let root = program.root();
        let gear = root
            .clickable_ids()
            .iter()
            .position(|&id| root.message(id) == Some(&Msg::ShowPage(Page::Settings)))
            .unwrap();

        for _ in 0..=gear {
            program.handle(InputEvent::Key(Key::Tab), &mut text);
        }
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(program.model().page, Page::Settings);
    }

    #[test]
    fn view_escape_on_settings_goes_back_and_on_main_does_nothing() {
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

        assert_eq!(effect, Effect::None);
        assert_eq!(model.page, Page::Settings);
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
        let mut model = settings_model();
        assert!(messages(&model).contains(&Msg::CheckForUpdates));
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
            last_connection: omnigear_core::Connection::Wireless,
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

    /// Returns a mouse at 1600 DPI that reported 1000, 2000 and 4000 Hz on
    /// `connection` (`None`: not connected).
    fn mouse(connection: Option<omnigear_core::Connection>) -> DeviceView {
        use omnigear_core::{
            Battery, Capabilities, Dpi, DpiRange, DpiSegment, LiftOff, PollingRate,
        };

        let dpi = Dpi::new(1600).unwrap();
        DeviceView {
            key: DeviceKey::new(0x046d, 0xc547),
            info: DeviceInfo {
                vendor_id: 0x046d,
                product_id: 0xc547,
                name: "Test Mouse".to_owned(),
                kind: DeviceKind::Mouse,
            },
            connection,
            last_connection: connection.unwrap_or(omnigear_core::Connection::Wireless),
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
                lift_off: true,
                dpi_xy: true,
                battery: true,
            },
            supported: vec![
                omnigear_core::SettingKind::Dpi,
                omnigear_core::SettingKind::DpiXy,
                omnigear_core::SettingKind::PollingRate,
                omnigear_core::SettingKind::LiftOff,
            ],
            settings: vec![
                Setting::Dpi(dpi),
                Setting::DpiXy { x: dpi, y: dpi },
                Setting::PollingRate(PollingRate::Hz2000),
                Setting::LiftOff(LiftOff::Low),
            ],
            battery: Some(Battery::new(85, false).unwrap()),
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
        use omnigear_ui::element::{Adjust, Edit};

        let mut root = view(model);
        root.layout(
            omnigear_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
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
            Msg::ApplySetting(..) | Msg::SetDpi(..) | Msg::SetSeparateXy(..)
        )
    }

    #[test]
    fn view_shows_only_reported_rates() {
        let model = model_with(mouse(Some(omnigear_core::Connection::Wireless)));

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
        let strings = model.strings();
        assert!(
            texts.contains(&strings.rates_wireless.to_owned()),
            "{texts:?}"
        );
        assert!(
            !texts.contains(&strings.rates_wired.to_owned()),
            "{texts:?}"
        );
    }

    #[test]
    fn view_shows_ghub_warning_when_running() {
        let mut model = model_with(mouse(Some(omnigear_core::Connection::Wired)));
        let warning = model.strings().g_hub_running.to_owned();
        let before = texts(&model);

        update(&mut model, Msg::GHubRunning(true));

        assert!(!before.contains(&warning), "{before:?}");
        assert!(texts(&model).contains(&warning));
    }

    #[test]
    fn view_disconnected_disables_controls() {
        let connected = model_with(mouse(Some(omnigear_core::Connection::Wireless)));
        let asleep = model_with(mouse(None));

        let texts = texts(&asleep);
        let asleep_messages = messages(&asleep);

        assert!(messages(&connected).iter().any(changes_a_setting));
        assert!(
            !asleep_messages.iter().any(changes_a_setting),
            "{asleep_messages:?}"
        );
        let strings = asleep.strings();
        assert!(
            texts.contains(&strings.not_connected.to_owned()),
            "{texts:?}"
        );
        let field = ["1600", "DPI"].map(str::to_owned);
        assert!(texts.windows(2).any(|pair| pair == field), "{texts:?}");
    }

    #[test]
    fn update_set_dpi_on_one_axis_keeps_the_other() {
        let mut model = model_with(mouse(Some(omnigear_core::Connection::Wired)));
        let key = model.device_views[0].key;
        let dpi = |value| omnigear_core::Dpi::new(value).unwrap();

        let both = update(&mut model, Msg::SetDpi(key, DpiAxis::Both, 800));
        let y = update(&mut model, Msg::SetDpi(key, DpiAxis::Y, 3200));
        let invalid = update(&mut model, Msg::SetDpi(key, DpiAxis::X, 1));

        assert_eq!(both, Effect::ApplySetting(key, Setting::Dpi(dpi(800))));
        // X is the 800 just asked for, not the 1600 last reported.
        assert_eq!(
            y,
            Effect::ApplySetting(
                key,
                Setting::DpiXy {
                    x: dpi(800),
                    y: dpi(3200)
                }
            )
        );
        assert_eq!(invalid, Effect::None);
    }

    #[test]
    fn update_separate_xy_off_sets_y_to_x() {
        let mut view = mouse(Some(omnigear_core::Connection::Wired));
        let (x, y) = (
            omnigear_core::Dpi::new(1600).unwrap(),
            omnigear_core::Dpi::new(800).unwrap(),
        );
        view.settings[1] = Setting::DpiXy { x, y };
        let key = view.key;
        let mut model = model_with(view);

        let on = update(&mut model, Msg::SetSeparateXy(key, true));
        let separate = model.separate_xy.clone();
        let off = update(&mut model, Msg::SetSeparateXy(key, false));

        assert_eq!(on, Effect::None);
        assert_eq!(separate, [key]);
        assert_eq!(off, Effect::ApplySetting(key, Setting::Dpi(x)));
        assert_eq!(model.separate_xy, []);
    }

    #[test]
    fn view_separate_xy_shows_a_slider_per_axis() {
        let mut model = model_with(mouse(Some(omnigear_core::Connection::Wired)));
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
        use omnigear_core::{Dpi, DpiRange, DpiSegment};

        let mut view = mouse(Some(omnigear_core::Connection::Wireless));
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
        omnigear_ui::Element<Msg>,
        omnigear_ui::element::WidgetId,
        omnigear_ui::element::WidgetId,
    ) {
        let mut root = view(model);
        root.layout(
            omnigear_ui::Rect::new(0.0, 0.0, 1000.0, 800.0),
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
        use omnigear_ui::element::Adjust;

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
        use omnigear_ui::element::Edit;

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
        use omnigear_ui::element::Edit;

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

    #[test]
    fn view_dpi_presets_are_shown_only_when_the_device_takes_them() {
        use omnigear_core::{DpiRange, DpiSegment};

        let mut view = mouse(Some(omnigear_core::Connection::Wireless));
        view.capabilities.dpi = Some(
            DpiRange::new(vec![DpiSegment {
                from: 800,
                to: 2000,
                step: 400,
            }])
            .unwrap(),
        );
        let model = model_with(view);

        let presets: Vec<Msg> = messages(&model)
            .into_iter()
            .filter(|msg| {
                matches!(msg, Msg::SetDpi(_, DpiAxis::Both, value)
                    if [400, 800, 1600, 3200].contains(value))
            })
            .collect();

        assert_eq!(presets, [set_dpi(&model, 800), set_dpi(&model, 1600)]);
    }

    #[test]
    fn view_device_problem_is_worded_in_language_and_dismissable() {
        let mut model = model_with(mouse(Some(omnigear_core::Connection::Wireless)));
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
    fn view_while_searching_shows_searching_not_no_devices() {
        let mut model = Model::default();

        update(&mut model, Msg::SearchingDevices);

        let texts = texts(&model);
        let strings = model.strings();
        assert!(
            texts.contains(&strings.searching_devices.to_owned()),
            "{texts:?}"
        );
        assert!(!texts.contains(&strings.no_devices.to_owned()), "{texts:?}");
    }

    #[test]
    fn view_pill_shows_battery_level() {
        let model = model_with(mouse(Some(omnigear_core::Connection::Wireless)));

        let texts = texts(&model);

        assert!(texts.contains(&"85%".to_owned()), "{texts:?}");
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
            .adjustment(slider, omnigear_ui::element::Adjust::To(0.5))
            .unwrap();

        let effect = update(&mut model, msg);

        // The worker has not reported 2560 yet; the page shows it anyway.
        assert!(matches!(effect, Effect::ApplySetting(..)));
        assert_eq!(shown_dpi(&model), "2560");
    }

    #[test]
    fn view_dpi_two_quick_arrow_presses_give_two_values() {
        use omnigear_ui::element::Edit;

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
        update(&mut model, Msg::DevicesChanged(vec![superlight(1200)]));
        assert_eq!(model.pending_dpi, Vec::new());
        assert_eq!(shown_dpi(&model), "1200");
    }

    fn failure(action: FailedAction, reason: FailureReason) -> DeviceFailure {
        DeviceFailure {
            device: DeviceKey::new(0x046d, 0x40a9),
            action,
            setting: Some(omnigear_core::SettingKind::Dpi),
            reason,
        }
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

            assert_eq!(model.device_problem, None, "{action:?} {reason:?}");
        }
    }

    #[test]
    fn update_user_apply_or_other_failure_is_shown() {
        for (action, reason) in [
            (FailedAction::Apply, FailureReason::NotConnected),
            (FailedAction::Apply, FailureReason::TimedOut),
            (FailedAction::Restore, FailureReason::Protocol),
            (FailedAction::Read, FailureReason::Transport),
        ] {
            let mut model = Model::default();
            let failure = failure(action, reason);

            update(&mut model, Msg::ApplyFailed(failure));

            assert_eq!(model.device_problem, Some(DeviceProblem::Failed(failure)));
        }
    }

    #[test]
    fn update_preset_while_axes_differ_keeps_switch_on() {
        let mut view = mouse(Some(omnigear_core::Connection::Wired));
        let (x, y) = (
            omnigear_core::Dpi::new(1600).unwrap(),
            omnigear_core::Dpi::new(800).unwrap(),
        );
        view.settings[1] = Setting::DpiXy { x, y };
        let key = view.key;
        let mut model = model_with(view);

        let effect = update(&mut model, Msg::SetDpi(key, DpiAxis::Both, 400));

        assert_eq!(
            effect,
            Effect::ApplySetting(key, Setting::Dpi(omnigear_core::Dpi::new(400).unwrap()))
        );
        assert_eq!(model.separate_xy, [key]);
    }

    #[test]
    fn view_disconnected_still_names_last_connection_of_rates() {
        let model = model_with(mouse(None));

        let texts = texts(&model);

        assert!(
            texts.contains(&model.strings().rates_wireless.to_owned()),
            "{texts:?}"
        );
    }

    #[test]
    fn view_lift_off_notes_automatic_surface_mode() {
        let model = model_with(mouse(Some(omnigear_core::Connection::Wireless)));

        let texts = texts(&model);

        assert!(
            texts.contains(&model.strings().lift_off_auto_hint.to_owned()),
            "{texts:?}"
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
