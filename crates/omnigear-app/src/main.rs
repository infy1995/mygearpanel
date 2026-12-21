//! OmniGear desktop app.
//!
//! `main` starts Velopack, reads the options and opens the window (or
//! renders a screenshot). The app itself (model, update, view) lives in the
//! library part of this crate and is tested without a window. When the
//! window is shown, the device worker starts; it finds the devices and keeps
//! their saved settings applied. Device batteries show on the taskbar and
//! in the tray; with "Keep running when the window is closed" on, closing
//! the window only hides it, and Exit in the tray menu ends the app. On
//! exit nothing is restored: the settings
//! stay in the mouse. The worker is waited for at most one second,
//! so a settings change still waiting to be saved is written, and closing
//! stays quick.
//!
//! Options (for development):
//!
//! - `--gallery`: show every reusable widget with sample values,
//! - `--settings`: start on the settings page,
//! - `--screenshot <path>`: render the page to a PNG file and exit,
//! - `--sample-devices [state]`: with `--screenshot`, show sample devices
//!   (`connected` by default, `low-battery`, `charging`, `not-connected`,
//!   `several`) instead of the connected devices,
//! - `--hidden`: start without a window (the taskbar widgets or the tray
//!   icon show); Windows starts the app this way at sign-in,
//! - `--lang <en|pl>`: use this language instead of the language of
//!   Windows.

// Release builds are GUI programs on Windows: no console window opens next
// to the app. Debug builds keep the console for `eprintln!` output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::process::ExitCode;

use omnigear_app::options::Options;
#[cfg(windows)]
use omnigear_app::wake::{CommandInbox, CommandSender};
use velopack::VelopackApp;

/// Longest time the app waits for its threads after the window closed (they
/// write a waiting change of the settings or preferences when they stop).
#[cfg(windows)]
const THREADS_EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

/// Name of the mutex that keeps one copy of the app per Windows session.
#[cfg(windows)]
const INSTANCE_NAME: &str = "Local\\OmniGear-single-instance";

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
    use omnigear_app::app::{self, APP_NAME, DeviceSummary, Effect, Model};
    use omnigear_app::devices::{self, Command};
    use omnigear_app::preferences::{self, Preferences};
    use omnigear_app::wake;
    use omnigear_devices::connected_devices;
    use omnigear_i18n::Language;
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
    let mut model = Model::new(options.page, language, Vec::new(), Preferences::default());
    let config = WindowConfig {
        title: APP_NAME.to_owned(),
        size: Size::new(1100.0, 760.0),
        min_size: Size::new(880.0, 520.0),
        theme: Theme::dark(),
        icon: Some(omnigear_app::ICON_RESOURCE_ID),
        start_hidden: options.hidden,
    };

    if let Some(path) = &options.screenshot {
        // A screenshot has no worker: the devices are listed once, only for
        // the page that shows them, or replaced by a sample.
        if let Some(state) = options.sample_devices {
            app::update(
                &mut model,
                app::Msg::DevicesChanged(omnigear_app::sample::devices_in(state)),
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
            // Windows starting a second copy at sign-in must stay quiet.
            if !options.hidden {
                let _ = omnigear_win::show_running_window();
            }
            return Ok(());
        }
        Err(err) => {
            eprintln!("warning: cannot check for another running OmniGear: {err}");
            None
        }
    };
    // Read only here: a screenshot must not depend on this machine.
    let preferences_path = Preferences::default_path();
    if let Some(path) = &preferences_path {
        model.preferences = Preferences::load(path);
    }
    set_autostart(model.preferences.start_with_windows);
    // Without a place for the file, or without the thread, the choices last
    // until exit.
    let (preferences_sender, saver) = preferences_path
        .and_then(|path| {
            preferences::spawn_saver(path)
                .inspect_err(|err| eprintln!("error: cannot save preferences: {err}"))
                .ok()
        })
        .unzip();
    // The worker reports its first list soon; until then the page says
    // it is searching instead of "no devices".
    model.searching = true;
    let (commands, worker_input) = split_channel(wake::channel());
    let mut worker = None;
    let result = omnigear_win::run_app(
        &config,
        model,
        |proxy| match worker_input.and_then(|inbox| devices::spawn(proxy.clone(), inbox)) {
            Ok(handle) => worker = Some(handle),
            Err(err) => {
                eprintln!("error: cannot start the device worker: {err}");
                let _ = proxy.send(app::Msg::DeviceWorkerFailed(err.kind()));
            }
        },
        move |model, msg, proxy, shell| match app::update(model, msg) {
            Effect::None => {}
            Effect::CheckForUpdates => omnigear_app::start_update_check(proxy),
            Effect::ApplySetting(device, setting) => {
                // Fails only if the worker could not start, which was reported.
                if let Some(commands) = &commands {
                    let _ = commands.send(Command::Apply(device, setting));
                }
            }
            Effect::ShowWindow => show_window(shell, commands.as_ref(), false),
            Effect::ToggleWindow => show_window(shell, commands.as_ref(), true),
            Effect::Exit => shell.quit(),
            Effect::Notify { title, body } => shell.notify(&title, &body),
            Effect::SetStartWithWindows(on) => {
                set_autostart(on);
                save_preferences(preferences_sender.as_ref(), model);
            }
            Effect::SavePreferences => save_preferences(preferences_sender.as_ref(), model),
        },
        app::view,
        app::shell_state,
        |model| model.preferences.close_to_tray,
    );
    // The window and its senders are gone, so the threads stop at their next
    // turn.
    wait_for_threads(worker.into_iter().chain(saver));
    result
}

/// Shows the window (`toggle`: or hides it, see `Shell::toggle_window`) and
/// tells the device worker when it shows it, so it looks for G HUB and for
/// devices that are not connected: it does not look on a timer. A window
/// shown at start needs no message: the worker looks when it starts. A
/// window a second copy brought up comes here too, as the shell state's
/// `on_shown_by_another_copy`.
#[cfg(windows)]
fn show_window(shell: &omnigear_win::Shell, commands: Option<&CommandSender>, toggle: bool) {
    if toggle {
        if !shell.toggle_window() {
            return;
        }
    } else {
        shell.show_window();
    }
    // Fails only if the worker could not start, which was reported.
    if let Some(commands) = commands {
        let _ = commands.send(omnigear_app::devices::Command::WindowShown);
    }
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

/// Waits until `threads` end, at most [`THREADS_EXIT_WAIT`] for all of them.
#[cfg(windows)]
fn wait_for_threads(threads: impl Iterator<Item = std::thread::JoinHandle<()>>) {
    let started = std::time::Instant::now();
    for thread in threads {
        while !thread.is_finished() && started.elapsed() < THREADS_EXIT_WAIT {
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
    Err("the OmniGear window is only available on Windows for now")
}

/// Sends the preferences of `model` to the thread that writes them.
#[cfg(windows)]
fn save_preferences(
    sender: Option<&std::sync::mpsc::Sender<omnigear_app::preferences::Preferences>>,
    model: &omnigear_app::app::Model,
) {
    if let Some(sender) = sender {
        // The thread runs as long as this sender exists.
        let _ = sender.send(model.preferences.clone());
    }
}

/// Registers the running app to start at sign-in (`on`), or removes the
/// registration. Only the installed app touches the registry: a build from
/// `cargo run` would write its own path, or remove the installed app's entry.
/// A failure is reported on stderr; the switch stays as chosen.
#[cfg(windows)]
fn set_autostart(on: bool) {
    use omnigear_app::autostart::{AUTOSTART_ARGUMENT, AUTOSTART_NAME, is_installed};

    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if !is_installed(&exe) {
        return;
    }

    let result = if on {
        omnigear_win::register_autostart(AUTOSTART_NAME, &exe, AUTOSTART_ARGUMENT)
    } else {
        omnigear_win::unregister_autostart(AUTOSTART_NAME)
    };
    if let Err(err) = result {
        eprintln!("warning: cannot change start with Windows: {err}");
    }
}

/// Velopack with the hooks that keep the registration right: after an
/// install or update the app registers itself (when the preference is on),
/// before an uninstall it removes the registration.
#[cfg(windows)]
fn velopack_app() -> VelopackApp<'static> {
    use omnigear_app::preferences::Preferences;

    let wanted = || {
        Preferences::default_path().is_none_or(|path| Preferences::load(&path).start_with_windows)
    };
    VelopackApp::build()
        .on_after_install_fast_callback(move |_| set_autostart(wanted()))
        .on_after_update_fast_callback(move |_| set_autostart(wanted()))
        .on_before_uninstall_fast_callback(|_| set_autostart(false))
}

/// Velopack without hooks: there is nothing to register on other systems.
#[cfg(not(windows))]
fn velopack_app() -> VelopackApp<'static> {
    VelopackApp::build()
}
