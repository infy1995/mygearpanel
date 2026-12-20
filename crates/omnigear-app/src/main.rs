//! OmniGear desktop app.
//!
//! `main` starts Velopack, reads the options and opens the window (or
//! renders a screenshot). The app itself (model, update, view) lives in the
//! library part of this crate and is tested without a window. When the
//! window is shown, the device worker starts; it finds the devices and keeps
//! their saved settings applied. On exit nothing is restored: the settings
//! stay in the mouse. The worker is waited for at most one second,
//! so a settings change still waiting to be saved is written, and closing
//! stays quick.
//!
//! Options (for development):
//!
//! - `--gallery`: show every reusable widget with sample values,
//! - `--settings`: start on the settings page,
//! - `--screenshot <path>`: render the page to a PNG file and exit,
//! - `--sample-devices`: with `--screenshot`, show a sample mouse instead of
//!   the connected devices,
//! - `--lang <en|pl>`: use this language instead of the language of
//!   Windows.

// Release builds are GUI programs on Windows: no console window opens next
// to the app. Debug builds keep the console for `eprintln!` output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::process::ExitCode;

use omnigear_app::options::Options;
use velopack::VelopackApp;

/// Longest time the app waits for the device worker after the window
/// closed (it writes a waiting settings change when it stops).
#[cfg(windows)]
const WORKER_EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

/// Name of the mutex that keeps one copy of the app per Windows session.
#[cfg(windows)]
const INSTANCE_NAME: &str = "Local\\OmniGear-single-instance";

fn main() -> ExitCode {
    // Velopack must run first: the installer and updater start the app with
    // special arguments, and Velopack then does its work and may exit or
    // restart the process.
    VelopackApp::build().run();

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
            ExitCode::FAILURE
        }
    }
}

/// Shows the page chosen by `options` in a window, or renders it to PNG.
///
/// # Errors
///
/// Returns an error if the window or the screenshot cannot be created.
#[cfg(windows)]
fn run(options: &Options) -> Result<(), omnigear_win::Error> {
    use std::sync::mpsc;

    use omnigear_app::app::{self, APP_NAME, DeviceSummary, Effect, Model};
    use omnigear_app::devices::{self, Command};
    use omnigear_devices::connected_devices;
    use omnigear_i18n::Language;
    use omnigear_ui::shell::ShellState;
    use omnigear_ui::{Size, Theme};
    use omnigear_win::WindowConfig;

    // `--lang` wins over the language of Windows; a language without
    // translation falls back to English.
    let language = options.language.unwrap_or_else(|| {
        omnigear_win::user_language()
            .as_deref()
            .and_then(Language::from_tag)
            .unwrap_or_default()
    });
    let mut model = Model::new(options.page, language, Vec::new());
    let config = WindowConfig {
        title: APP_NAME.to_owned(),
        size: Size::new(1100.0, 760.0),
        min_size: Size::new(880.0, 520.0),
        theme: Theme::dark(),
        icon: Some(omnigear_app::ICON_RESOURCE_ID),
    };

    if let Some(path) = &options.screenshot {
        // A screenshot has no worker: the devices are listed once, only for
        // the page that shows them, or replaced by a sample.
        if options.sample_devices {
            app::update(
                &mut model,
                app::Msg::DevicesChanged(omnigear_app::gallery::sample_devices()),
            );
        } else if options.page == app::Page::Main {
            model.devices = connected_devices()
                .iter()
                .map(|device| DeviceSummary::from_info(device.info()))
                .collect();
        }
        omnigear_win::render_to_png(app::view(&model), &config.theme, config.size, path)?;
        return Ok(());
    }
    // One window at a time: a second copy would talk to the same mouse and
    // write the same settings file. It shows the first copy instead.
    let _instance = match omnigear_win::SingleInstance::acquire(INSTANCE_NAME) {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => {
            let _ = omnigear_win::show_running_window();
            return Ok(());
        }
        Err(err) => {
            eprintln!("warning: cannot check for another running OmniGear: {err}");
            None
        }
    };
    // The worker reports its first list soon; until then the page says
    // it is searching instead of "no devices".
    model.searching = true;
    let (commands, receiver) = mpsc::channel();
    let mut worker = None;
    let result = omnigear_win::run_app(
        &config,
        model,
        |proxy| match devices::spawn(proxy.clone(), receiver) {
            Ok(handle) => worker = Some(handle),
            Err(err) => {
                eprintln!("error: cannot start the device worker: {err}");
                let _ = proxy.send(app::Msg::DeviceWorkerFailed(err.kind()));
            }
        },
        move |model, msg, proxy, _shell| match app::update(model, msg) {
            Effect::None => {}
            Effect::CheckForUpdates => omnigear_app::start_update_check(proxy),
            Effect::ApplySetting(device, setting) => {
                // Fails only if the worker could not start; that was
                // reported then.
                let _ = commands.send(Command::Apply(device, setting));
            }
        },
        app::view,
        // Nothing on the taskbar or in the tray yet (issue #1).
        |_| ShellState {
            widgets: Vec::new(),
            tray_title: APP_NAME.to_owned(),
            tray_lines: Vec::new(),
            on_tray_click: app::Msg::ShowPage(app::Page::Main),
            menu: Vec::new(),
        },
        |_| false,
    );
    // The window and its command sender are gone, so the worker stops at
    // its next turn.
    if let Some(worker) = worker {
        let waited = std::time::Instant::now();
        while !worker.is_finished() && waited.elapsed() < WORKER_EXIT_WAIT {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if worker.is_finished() {
            let _ = worker.join();
        }
    }
    result
}

/// Explains that the window needs Windows.
///
/// # Errors
///
/// Always: other systems have no window backend yet.
#[cfg(not(windows))]
fn run(_options: &Options) -> Result<(), &'static str> {
    Err("the OmniGear window is only available on Windows for now")
}
