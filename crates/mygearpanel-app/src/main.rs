//! MyGearPanel desktop app.
//!
//! `main` starts Velopack, reads the options and opens the window (or
//! renders a screenshot). The app itself (model, update, view) lives in the
//! library part of this crate and is tested without a window. When the
//! window is shown, the device worker starts; it finds the devices and keeps
//! their saved settings applied. Device batteries show on the taskbar and
//! in the tray; with "Keep running when the window is closed" on, closing
//! the window only hides it, and Exit in the tray menu ends the app. On
//! exit nothing is restored: the settings
//! stay in the mouse. A keyboard that MyGearPanel controls gets the control
//! back. The threads are waited for at most two seconds, so that is done, a
//! settings change still waiting to be saved is written, and closing stays
//! quick. The same is done when Windows signs out or shuts down.
//!
//! Options (for development):
//!
//! - `--gallery`: show every reusable widget with sample values,
//! - `--settings`: start on the settings page,
//! - `--desk`: start on the page with all devices,
//! - `--screenshot <path>`: render the page to a PNG file and exit,
//! - `--sample-devices [state]`: with `--screenshot`, show sample devices
//!   (`connected` by default; all states: docs/ARCHITECTURE.md, "UI") instead of the
//!   connected devices;
//!   without it, run the app with simulated devices (below),
//! - `--tab <number>`: with `--screenshot`, show this tab of the device,
//!   counted from 0,
//! - `--size <width>x<height>` and `--scale <percent>`: with `--screenshot`,
//!   the size of the page in DIPs and the scale of the screen; a large size makes
//!   the content larger, as in a window,
//! - `--window`: with `--screenshot`, draw only what a window of that size
//!   shows, with its scroll bars, instead of the whole page,
//! - `--hidden`: start without a window (the taskbar widgets or the tray
//!   icon show); Windows starts the app this way at sign-in,
//! - `--updated-to <version>`: start on the settings page and say whether
//!   this version was installed; the updater starts the app this way,
//! - `--lang <en|pl>`: use this language instead of the language of
//!   Windows.
//!
//! `cargo run -p mygearpanel-app -- --sample-devices` runs the app with one
//! simulated mouse, to test it without hardware. Lines typed into the
//! terminal change the devices: `add` (one more mouse), `add keyboard`,
//! `add headset`, `1 15` (device 1 has 15 %), `1 80 charging`, `1 off` and
//! `1 on`. A release build has no console, so a script redirects its standard
//! input; without any input the mouse stays as it is. This mode opens no
//! device, leaves the start with Windows alone and keeps its files in
//! `%TEMP%\MyGearPanel-sample`. It runs next to MyGearPanel, but refuses to
//! start while another copy with simulated devices runs.

// Release builds are GUI programs on Windows: no console window opens next
// to the app. Debug builds keep the console for `eprintln!` output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::process::ExitCode;

use mygearpanel_app::options::Options;
#[cfg(windows)]
use mygearpanel_app::wake::{CommandInbox, CommandSender};
use velopack::VelopackApp;

/// The threads that work beside the window, and what the app sends them.
#[cfg(windows)]
#[derive(Default)]
struct Background {
    /// To the device worker; `None` if it could not start or was stopped.
    commands: std::cell::RefCell<Option<CommandSender>>,
    /// To the thread that writes the preferences; `None` once it was stopped.
    preferences: std::cell::RefCell<
        Option<std::sync::mpsc::Sender<mygearpanel_app::preferences::Preferences>>,
    >,
    threads: std::cell::RefCell<Vec<std::thread::JoinHandle<()>>>,
}

#[cfg(windows)]
impl Background {
    /// Sends `command` to the device worker. Without the worker, which was
    /// reported, nothing happens.
    fn send(&self, command: mygearpanel_app::devices::Command) {
        if let Some(commands) = &*self.commands.borrow() {
            let _ = commands.send(command);
        }
    }

    /// Sends the preferences of `model` to the thread that writes them.
    fn save_preferences(&self, model: &mygearpanel_app::app::Model) {
        if let Some(sender) = &*self.preferences.borrow() {
            // Without the thread nobody listens; the page said so at start.
            let _ = sender.send(model.preferences.clone());
        }
    }

    /// Saves the preferences and has the worker take `setting`, a light chosen without the control, and `control`, which
    /// follows it.
    fn apply_light(
        &self,
        model: &mygearpanel_app::app::Model,
        device: mygearpanel_app::settings_store::DeviceKey,
        setting: mygearpanel_core::Setting,
        control: mygearpanel_app::control::ControlConfig,
    ) {
        use mygearpanel_app::devices::Command;

        self.save_preferences(model);
        self.send(Command::SetControl(device, control));
        self.send(Command::Apply(device, setting));
    }

    /// Lets the threads finish, as they do once their senders are gone, and waits
    /// for them. Does nothing the second time.
    fn stop(&self) {
        let end = std::time::Instant::now() + mygearpanel_app::devices::EXIT_WAIT;
        self.send(mygearpanel_app::devices::Command::ExitBy(end));
        drop(self.commands.take());
        drop(self.preferences.take());
        wait_for_threads(self.threads.take().into_iter(), end);
    }
}

/// Name of the mutex that keeps one copy of the app per Windows session.
#[cfg(windows)]
const INSTANCE_NAME: &str = "Local\\MyGearPanel-single-instance";

/// Returns the name of the mutex of this run. The app with simulated devices has its own:
/// it opens no device, so it may run next to the app in use.
#[cfg(windows)]
const fn instance_name(simulated: bool) -> &'static str {
    if simulated {
        "Local\\MyGearPanel-sample-instance"
    } else {
        INSTANCE_NAME
    }
}

/// Returns the title of the window of this run. The one with simulated devices has
/// another, so that a second copy of the app in use does not find and show it.
#[cfg(windows)]
fn window_title(simulated: bool) -> String {
    let name = mygearpanel_app::app::APP_NAME;
    if simulated {
        format!("{name} (sample devices)")
    } else {
        name.to_owned()
    }
}

fn main() -> ExitCode {
    // Velopack must run first: the installer and updater start the app with
    // special arguments, and Velopack then does its work and may exit or
    // restart the process.
    velopack_app().run();

    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            #[cfg(windows)]
            tell_failure(&options, &err.to_string());
            ExitCode::FAILURE
        }
    }
}

/// Writes to the log why the app cannot run, and shows it. A build without a
/// console would end without a word otherwise. Only a start by the user shows it:
/// not one at sign-in, and not one for development, which a script may wait for.
#[cfg(windows)]
fn tell_failure(options: &Options, reason: &str) {
    if options.screenshot.is_some() || options.sample_devices.is_some() {
        return;
    }
    mygearpanel_app::crash_log::note_failure(reason);
    if !options.hidden {
        let text = (language(options).strings().cannot_run)(reason);
        mygearpanel_win::show_error(mygearpanel_app::app::APP_NAME, &text);
    }
}

/// Shows the page chosen by `options` in a window, or renders it to PNG.
///
/// # Errors
///
/// Returns an error if the window or the screenshot cannot be created, or if
/// simulated devices are asked for while another copy with them runs or that
/// cannot be checked.
#[cfg(windows)]
fn run(options: &Options) -> Result<(), Box<dyn std::error::Error>> {
    use mygearpanel_app::app::{self, APP_NAME};
    use mygearpanel_app::preferences::Preferences;
    use mygearpanel_app::wake;
    use mygearpanel_ui::Theme;
    use mygearpanel_win::WindowConfig;

    let mut model = starting_model(options);
    let config = WindowConfig {
        title: window_title(options.sample_devices.is_some()),
        size: app::WINDOW_SIZE,
        min_size: app::WINDOW_MIN_SIZE,
        theme: Theme::dark(),
        icon: Some(mygearpanel_app::ICON_RESOURCE_ID),
        start_hidden: options.hidden,
    };

    if let Some(path) = &options.screenshot {
        return Ok(render_screenshot(options, model, &config, path)?);
    }
    let simulated = options.sample_devices.is_some();
    if !simulated {
        mygearpanel_app::crash_log::note_crashes();
    }
    // One window at a time: a second copy would talk to the same mouse and
    // write the same settings file. It shows the first copy instead.
    let _instance = match mygearpanel_win::SingleInstance::acquire(instance_name(simulated)) {
        Ok(Some(instance)) => Some(instance),
        // The running copy may be in another state, so it is no replacement.
        Ok(None) if simulated => {
            return Err("a sample MyGearPanel is already running; close it first".into());
        }
        Ok(None) => {
            // Windows starting a second copy at sign-in must stay quiet.
            if !options.hidden
                && mygearpanel_win::show_running_window(APP_NAME)
                    == mygearpanel_win::RunningWindow::Refused
            {
                let text = language(options).strings().runs_as_administrator;
                mygearpanel_win::show_error(APP_NAME, text);
            }
            return Ok(());
        }
        // Without this check two copies with simulated devices could write the
        // same files.
        Err(err) if simulated => {
            return Err(format!("cannot check for another running MyGearPanel: {err}").into());
        }
        Err(err) => {
            eprintln!("warning: cannot check for another running MyGearPanel: {err}");
            None
        }
    };
    // Read only here: a screenshot must not depend on this machine.
    let preferences_file = preferences_path(simulated).map(|path| {
        let loaded = Preferences::load(&path, autostart_registered);
        model.preferences = loaded.content;
        model.file_problem = loaded.problem;
        loaded.file
    });
    model.portable =
        std::env::current_exe().is_ok_and(|exe| mygearpanel_app::autostart::is_portable(&exe));
    if !simulated {
        set_autostart(model.preferences.start_with_windows);
    }
    // Without a place for the file, or without the thread, the choices last
    // until exit.
    let background = std::rc::Rc::new(Background::default());
    let (preferences_sender, saver_input) = std::sync::mpsc::channel();
    background.preferences.replace(Some(preferences_sender));
    // The worker reports its first list soon; until then the page says
    // it is searching instead of "no devices".
    model.searching = true;
    let (commands, worker_input) = split_channel(wake::channel());
    background.commands.replace(commands);
    // Windows does not let `run_app` return when it shuts down.
    let at_session_end = std::rc::Rc::clone(&background);
    mygearpanel_win::on_session_end(move || at_session_end.stop());
    let while_running = std::rc::Rc::clone(&background);
    let mut told = ToldView::default();
    let at_start = Saved::load(simulated, &mut model.preferences);
    let settings_problem = at_start.settings.as_ref().and_then(|it| it.problem);
    if mygearpanel_app::preferences::is_saved_at_start(model.file_problem, settings_problem) {
        // Writing the file anew keeps a copy of a damaged one, and tells the next start that
        // choices were lost.
        background.save_preferences(&model);
    }
    let result = mygearpanel_win::run_app(
        &config,
        model,
        |proxy| {
            let worker = start_worker(proxy, worker_input, simulated, at_start);
            let saver = preferences_file.and_then(|file| start_saver(proxy, file, saver_input));
            background
                .threads
                .borrow_mut()
                .extend(worker.into_iter().chain(saver));
        },
        move |model, msg, proxy, shell| {
            read_surroundings(model, &msg, shell, simulated);
            let effect = app::update(model, msg);
            handle_effect(effect, model, proxy, shell, &while_running, simulated);
            report_view(model, &while_running, &mut told);
        },
        app::view,
        app::shell_state,
        |model| model.preferences.close_to_tray,
    );
    background.stop();
    Ok(result?)
}

/// Asks Windows whether it shows animations and how wide the monitor of the window is, if
/// `msg` says that the window comes into view or gets the focus. Nothing listens for a
/// change of either, but the user leaves the window to make one. With simulated devices the
/// width is a fixed one, so pages look the same on every computer.
#[cfg(windows)]
fn read_surroundings(
    model: &mut mygearpanel_app::app::Model,
    msg: &mygearpanel_app::app::Msg,
    shell: &mygearpanel_win::Shell,
    simulated: bool,
) {
    use mygearpanel_app::app::{self, Msg};
    use mygearpanel_app::sample;

    if matches!(msg, Msg::WindowVisible(true) | Msg::WindowFocused(true)) {
        let are_shown = mygearpanel_win::shows_animations();
        app::update(model, Msg::AnimationsShown(are_shown));
        let width = if simulated {
            Some(sample::SCREEN_WIDTH)
        } else {
            shell.screen_width()
        };
        app::update(model, Msg::ScreenWidth(width));
    }
}

/// What the device worker was told last of what the user sees.
#[cfg(windows)]
#[derive(Default)]
struct ToldView {
    shown: mygearpanel_app::devices::Shown,
    on_taskbar: std::collections::BTreeSet<mygearpanel_app::settings_store::DeviceKey>,
    oled: Option<mygearpanel_app::settings_store::DeviceKey>,
    lights: Option<mygearpanel_app::settings_store::DeviceKey>,
    key_test: Option<mygearpanel_app::settings_store::DeviceKey>,
    battery: Option<mygearpanel_app::settings_store::DeviceKey>,
    stored_light: Option<mygearpanel_app::settings_store::DeviceKey>,
    key_pairs: Option<mygearpanel_app::settings_store::DeviceKey>,
    stored_keys: Option<(
        mygearpanel_app::settings_store::DeviceKey,
        mygearpanel_core::KeyLayer,
    )>,
}

/// Tells the device worker what the user sees when that is no longer what it
/// was `told` last.
#[cfg(windows)]
fn report_view(model: &mygearpanel_app::app::Model, background: &Background, told: &mut ToldView) {
    use mygearpanel_app::app;
    use mygearpanel_app::devices::Command;

    let now_shown = app::shown(model);
    if now_shown != told.shown {
        told.shown = now_shown;
        background.send(Command::SetShown(now_shown));
    }
    let now_there = app::on_taskbar(model);
    if now_there != told.on_taskbar {
        told.on_taskbar.clone_from(&now_there);
        background.send(Command::SetOnTaskbar(now_there));
    }
    let now_in_view = app::oled_in_view(model);
    if now_in_view != told.oled {
        told.oled = now_in_view;
        background.send(Command::SetOledInView(now_in_view));
    }
    let now_in_view = app::lights_in_view(model);
    if now_in_view != told.lights {
        told.lights = now_in_view;
        background.send(Command::SetLightsInView(now_in_view));
    }
    let now_in_view = app::key_test_in_view(model);
    if now_in_view != told.key_test {
        told.key_test = now_in_view;
        background.send(Command::SetKeyTest(now_in_view));
    }
    let now_in_view = app::battery_in_view(model);
    if now_in_view != told.battery {
        told.battery = now_in_view;
        background.send(Command::SetBatteryInView(now_in_view));
    }
    let now_in_view = app::stored_light_in_view(model);
    if now_in_view != told.stored_light {
        told.stored_light = now_in_view;
        background.send(Command::SetStoredLightInView(now_in_view));
    }
    let now_in_view = app::key_pairs_in_view(model);
    if now_in_view != told.key_pairs {
        told.key_pairs = now_in_view;
        background.send(Command::SetKeyPairsInView(now_in_view));
    }
    let now_in_view = app::stored_keys_in_view(model);
    if now_in_view != told.stored_keys {
        told.stored_keys = now_in_view;
        background.send(Command::SetStoredKeysInView(now_in_view));
    }
}

/// Returns the language of the texts: `--lang` wins over the language of Windows,
/// and a language without translation falls back to English.
#[cfg(windows)]
fn language(options: &Options) -> mygearpanel_i18n::Language {
    options.language.unwrap_or_else(|| {
        mygearpanel_win::user_language()
            .as_deref()
            .and_then(mygearpanel_i18n::Language::from_tag)
            .unwrap_or_default()
    })
}

/// Returns the model the app starts with, before the preferences are read
/// and the devices are found.
#[cfg(windows)]
fn starting_model(options: &Options) -> mygearpanel_app::app::Model {
    use mygearpanel_app::app::{self, Model, UpdateState};
    use mygearpanel_app::preferences::Preferences;

    let mut model = Model::new(
        options.page,
        language(options),
        Vec::new(),
        Preferences::default(),
    );
    if let Some(wanted) = &options.updated_to {
        model.update = UpdateState::after_restart(wanted.clone(), app::VERSION);
    }
    model
}

/// Renders the page of `model` to the PNG file at `path`.
///
/// # Errors
///
/// Returns an error if the page cannot be drawn or the file not written.
#[cfg(windows)]
fn render_screenshot(
    options: &Options,
    mut model: mygearpanel_app::app::Model,
    config: &mygearpanel_win::WindowConfig,
    path: &std::path::Path,
) -> Result<(), mygearpanel_win::Error> {
    use mygearpanel_app::app::{self, DeviceSummary};
    use mygearpanel_app::sample;
    use mygearpanel_devices::connected_devices;

    // A screenshot has no worker: the devices are listed once, only for
    // the page that shows them, or replaced by a sample.
    if let Some(state) = options.sample_devices {
        app::update(
            &mut model,
            app::Msg::DevicesChanged(sample::devices_in(state)),
        );
        app::update(
            &mut model,
            app::Msg::ScreenWidth(Some(sample::SCREEN_WIDTH)),
        );
        // Another tab closes an explanation that a step opens.
        app::update(&mut model, app::Msg::SelectTab(options.tab));
        for step in sample::steps_in(state) {
            app::update(&mut model, step);
        }
    } else if options.page == app::Page::Main {
        model.devices = connected_devices()
            .iter()
            .map(|device| DeviceSummary::from_info(device.info()))
            .collect();
    }
    let picture = if options.window {
        mygearpanel_win::PictureHeight::Window
    } else {
        mygearpanel_win::PictureHeight::Content
    };
    let mut page = app::view(&model);
    if let Some(state) = options.sample_devices {
        page.show_held_keys(&sample::held_in(state));
    }
    if let Some(at) = options.sample_devices.and_then(sample::replay_in) {
        page.show_replay(Some(at));
    }
    mygearpanel_win::render_to_png(
        page,
        &config.theme,
        (options.size.unwrap_or(config.size), picture),
        options.scale,
        path,
    )?;
    Ok(())
}

/// Opens the folder of the diagnostic log in File Explorer, creating it first
/// when the log was never written. A failure is reported on stderr.
#[cfg(windows)]
fn open_log_folder() {
    let Some(folder) = mygearpanel_app::devices::log_path()
        .and_then(|path| path.parent().map(std::path::Path::to_owned))
    else {
        eprintln!("error: cannot open the log folder: APPDATA is not set");
        return;
    };
    if let Err(err) = std::fs::create_dir_all(&folder) {
        eprintln!(
            "error: cannot create the log folder {}: {err}",
            folder.display()
        );
        return;
    }
    if let Err(err) = mygearpanel_win::open_folder(&folder) {
        eprintln!(
            "error: cannot open the log folder {}: {err}",
            folder.display()
        );
    }
}

/// Returns the path of the preferences file; the app with simulated devices
/// has its own.
#[cfg(windows)]
fn preferences_path(simulated: bool) -> Option<std::path::PathBuf> {
    if simulated {
        Some(mygearpanel_app::sample::folder().join("app.ini"))
    } else {
        mygearpanel_app::preferences::Preferences::default_path()
    }
}

/// What the device worker starts with.
#[cfg(windows)]
struct Saved {
    /// The settings of the devices; `None` for the simulated ones, which have a folder of their
    /// own.
    settings:
        Option<mygearpanel_app::data_file::Loaded<mygearpanel_app::settings_store::SettingsStore>>,
    oled: std::collections::BTreeMap<
        mygearpanel_app::settings_store::DeviceKey,
        mygearpanel_app::oled::OledConfig,
    >,
    control: std::collections::BTreeMap<
        mygearpanel_app::settings_store::DeviceKey,
        mygearpanel_app::control::ControlConfig,
    >,
    are_choices_lost: bool,
}

#[cfg(windows)]
impl Saved {
    /// Loads the settings of the devices and takes the rest from `preferences`, after those
    /// learned which keyboards start with a light of the settings.
    fn load(simulated: bool, preferences: &mut mygearpanel_app::preferences::Preferences) -> Self {
        use mygearpanel_app::settings_store::SettingsStore;

        let path = SettingsStore::default_path().filter(|_| !simulated);
        let settings = path.map(|path| SettingsStore::load(&path));
        if let Some(settings) = &settings {
            preferences.start_sources(settings);
        }
        Self {
            settings,
            oled: preferences.oled_configs().clone(),
            control: preferences.control_configs(),
            are_choices_lost: preferences.are_choices_lost(),
        }
    }
}

/// Starts the device worker, over the connected or simulated devices.
/// A failure is reported on stderr and to the page.
#[cfg(windows)]
fn start_worker(
    proxy: &mygearpanel_ui::Proxy<mygearpanel_app::app::Msg>,
    input: std::io::Result<CommandInbox>,
    simulated: bool,
    saved: Saved,
) -> Option<std::thread::JoinHandle<()>> {
    input
        .and_then(|inbox| {
            if simulated {
                spawn_simulated(proxy.clone(), inbox)
            } else {
                mygearpanel_app::devices::spawn(
                    proxy.clone(),
                    inbox,
                    saved.settings,
                    saved.oled,
                    (saved.control, saved.are_choices_lost),
                )
            }
        })
        .inspect_err(|err| {
            eprintln!("error: cannot start the device worker: {err}");
            let _ = proxy.send(mygearpanel_app::app::Msg::DeviceWorkerFailed(err.kind()));
        })
        .ok()
}

/// Starts the device worker over simulated devices, and the thread that changes
/// them by the lines of standard input.
///
/// That thread is not joined: it may wait for a line when the app ends.
///
/// # Errors
///
/// Returns the I/O error if the worker cannot be started. Without the other
/// thread the devices only stay as they are, so that is just reported.
#[cfg(windows)]
fn spawn_simulated(
    proxy: mygearpanel_ui::Proxy<mygearpanel_app::app::Msg>,
    inbox: CommandInbox,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    use std::io;
    use std::sync::Arc;

    use mygearpanel_app::simulated::{SimulatedDevices, read_commands};
    use mygearpanel_app::{devices, sample};

    let devices = SimulatedDevices::new();
    let wake = Arc::clone(&inbox.wake);
    let worker = devices::spawn_simulated(proxy, inbox, devices.clone(), &sample::folder())?;
    let reader = std::thread::Builder::new()
        .name("sample-commands".to_owned())
        .spawn(move || read_commands(io::stdin().lock(), &devices, &wake, io::stderr()));
    if let Err(err) = reader {
        eprintln!("error: cannot read the commands for the simulated devices: {err}");
    }
    Ok(worker)
}

/// Runs one [`Effect`](mygearpanel_app::app::Effect) returned by `app::update`.
#[cfg(windows)]
fn handle_effect(
    effect: mygearpanel_app::app::Effect,
    model: &mygearpanel_app::app::Model,
    proxy: &mygearpanel_ui::Proxy<mygearpanel_app::app::Msg>,
    shell: &mygearpanel_win::Shell,
    background: &Background,
    simulated: bool,
) {
    use mygearpanel_app::app::Effect;
    use mygearpanel_app::devices::Command;

    match effect {
        Effect::None => {}
        Effect::CheckForUpdates => mygearpanel_app::start_update_check(proxy),
        Effect::InstallUpdate => mygearpanel_app::start_update_install(proxy),
        Effect::ApplySetting(device, setting) => {
            background.send(Command::Apply(device, setting));
        }
        Effect::ApplyLight(device, setting, control) => {
            background.apply_light(model, device, setting, control);
        }
        Effect::SaveAndApply(device, setting) => {
            background.save_preferences(model);
            background.send(Command::Apply(device, setting));
        }
        Effect::ChangeKeyPair(device, change) => {
            background.send(Command::ChangeKeyPair { device, change });
        }
        Effect::ChangeStoredKey(device, change) => {
            background.send(Command::ChangeStoredKey { device, change });
        }
        Effect::ChangeMacros(device, task) => {
            background.send(Command::ChangeMacros { device, task });
        }
        Effect::Restore(device, task) => {
            background.send(Command::Restore { device, task });
        }
        Effect::SaveCurve(device, equalizer) => {
            background.send(Command::SaveCurve(device, equalizer));
        }
        Effect::ReadStoredKeysAgain => {
            let shown = mygearpanel_app::app::stored_keys_in_view(model);
            background.send(Command::SetStoredKeysInView(shown));
        }
        Effect::ChangeKeyColors {
            device,
            colors,
            turns_on,
            saves,
        } => {
            if saves {
                background.save_preferences(model);
            }
            background.send(Command::ChangeKeyColors {
                device,
                colors,
                turns_on,
            });
        }
        Effect::UpdateOled(device, oled) => {
            background.save_preferences(model);
            background.send(Command::SetOled(device, oled));
        }
        Effect::UpdateControl(device, control) => {
            background.save_preferences(model);
            background.send(Command::SetControl(device, control));
        }
        Effect::SwitchProfile(device, control) => {
            background.save_preferences(model);
            background.send(Command::SwitchProfile(device, control));
        }
        Effect::StartRecording(device, part) => {
            background.send(Command::StartRecording(device, part));
        }
        Effect::StopRecording => {
            background.send(Command::StopRecording);
        }
        Effect::SetSession(session) => {
            background.send(Command::SetSession(session));
        }
        Effect::ShowWindow => show_window(shell, background, false),
        Effect::ToggleWindow => show_window(shell, background, true),
        Effect::Exit => shell.quit(),
        Effect::Notify { title, body } => shell.notify(&title, &body),
        Effect::SetStartWithWindows(on) => {
            if !simulated {
                set_autostart(on);
            }
            background.save_preferences(model);
        }
        Effect::SavePreferences => background.save_preferences(model),
        // Simulated devices write no log, so there is nothing to show.
        Effect::OpenLogFolder => {
            if !simulated {
                open_log_folder();
            }
        }
        Effect::ReadStartBlock => {
            if !simulated {
                let name = mygearpanel_app::autostart::AUTOSTART_NAME;
                let blocked = mygearpanel_win::autostart_blocked(name);
                let _ = proxy.send(mygearpanel_app::app::Msg::StartBlocked(blocked));
            }
        }
        Effect::OpenLink(link) => {
            if !simulated && let Err(err) = mygearpanel_win::open_link(link.uri()) {
                eprintln!("error: cannot open {}: {err}", link.uri());
            }
        }
    }
}

/// Shows the window (`toggle`: or hides it, see `Shell::toggle_window`) and
/// tells the device worker when it shows it, so it looks for G HUB and for
/// devices that are not connected: it does not look on a timer. A window
/// shown at start needs no message: the worker looks when it starts. A
/// window a second copy brought up comes here too, as the shell state's
/// `on_shown_by_another_copy`.
#[cfg(windows)]
fn show_window(shell: &mygearpanel_win::Shell, background: &Background, toggle: bool) {
    if toggle {
        if !shell.toggle_window() {
            return;
        }
    } else {
        shell.show_window();
    }
    background.send(mygearpanel_app::devices::Command::WindowShown);
}

/// Splits the command channel into the UI's sender and the device worker's
/// end. Without a wake event there is neither; the error is reported when
/// the worker should start.
#[cfg(windows)]
fn split_channel(
    channel: std::io::Result<(CommandSender, CommandInbox)>,
) -> (Option<CommandSender>, std::io::Result<CommandInbox>) {
    match channel {
        Ok((sender, inbox)) => (Some(sender), Ok(inbox)),
        Err(error) => (None, Err(error)),
    }
}

/// Waits until `threads` end, but not longer than until `end`.
#[cfg(windows)]
fn wait_for_threads(
    threads: impl Iterator<Item = std::thread::JoinHandle<()>>,
    end: std::time::Instant,
) {
    for thread in threads {
        while !thread.is_finished() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

/// Explains that the window needs Windows.
///
/// # Errors
///
/// Always: other systems have no window backend yet.
#[cfg(not(windows))]
fn run(_options: &Options) -> Result<(), &'static str> {
    Err("the MyGearPanel window is only available on Windows for now")
}

/// Starts the thread that writes the preferences. A failure is reported on
/// stderr and to the page.
#[cfg(windows)]
fn start_saver(
    proxy: &mygearpanel_ui::Proxy<mygearpanel_app::app::Msg>,
    file: mygearpanel_app::data_file::DataFile,
    input: std::sync::mpsc::Receiver<mygearpanel_app::preferences::Preferences>,
) -> Option<std::thread::JoinHandle<()>> {
    use mygearpanel_app::app::Msg;
    use mygearpanel_app::devices::SaveFailure;

    let saver_proxy = proxy.clone();
    let failed = move |kind| {
        let _ = saver_proxy.send(Msg::SaveFailed(SaveFailure::Io(kind)));
    };
    mygearpanel_app::preferences::spawn_saver(file, input, failed)
        .inspect_err(|err| {
            eprintln!("error: cannot save preferences: {err}");
            let _ = proxy.send(Msg::SaveFailed(SaveFailure::Io(err.kind())));
        })
        .ok()
}

/// Whether the app is registered to start at sign-in.
#[cfg(windows)]
fn autostart_registered() -> bool {
    mygearpanel_win::autostart_registered(mygearpanel_app::autostart::AUTOSTART_NAME)
}

/// Registers the running app to start at sign-in (`on`), or removes the
/// registration. Only the installed app touches the registry: a build from
/// `cargo run` would write its own path, or remove the installed app's entry.
/// A failure is reported on stderr; the switch stays as chosen.
#[cfg(windows)]
fn set_autostart(on: bool) {
    use mygearpanel_app::autostart::{AUTOSTART_ARGUMENT, AUTOSTART_NAME, is_installed};

    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if !is_installed(&exe) {
        return;
    }

    let result = if on {
        mygearpanel_win::register_autostart(AUTOSTART_NAME, &exe, AUTOSTART_ARGUMENT)
    } else {
        mygearpanel_win::unregister_autostart(AUTOSTART_NAME)
    };
    if let Err(err) = result {
        eprintln!("warning: cannot change start with Windows: {err}");
    }
}

/// Velopack with the hooks that keep the registration right: after an
/// install or update the app registers itself (when the preference is on),
/// before an uninstall it removes the registration.
///
/// A downloaded update is not installed at start: nothing is installed
/// without a click, and an install that failed must not repeat at every
/// sign-in.
#[cfg(windows)]
fn velopack_app() -> VelopackApp<'static> {
    use mygearpanel_app::preferences::Preferences;

    let wanted = || {
        Preferences::default_path().is_none_or(|path| {
            Preferences::load(&path, autostart_registered)
                .content
                .start_with_windows
        })
    };
    VelopackApp::build()
        .set_auto_apply_on_startup(false)
        .on_after_install_fast_callback(move |_| set_autostart(wanted()))
        .on_after_update_fast_callback(move |_| set_autostart(wanted()))
        .on_before_uninstall_fast_callback(|_| set_autostart(false))
}

/// Velopack without hooks: there is nothing to register on other systems.
/// Like on Windows, a downloaded update is not installed at start.
#[cfg(not(windows))]
fn velopack_app() -> VelopackApp<'static> {
    VelopackApp::build().set_auto_apply_on_startup(false)
}
