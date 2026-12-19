//! OmniGear desktop app.
//!
//! `main` starts Velopack, reads the options and opens the window (or
//! renders a screenshot). The app itself (model, update, view) lives in the
//! library part of this crate and is tested without a window.
//!
//! Options (for development):
//!
//! - `--gallery`: show every reusable widget with sample values,
//! - `--screenshot <path>`: render the page to a PNG file and exit,
//! - `--lang <en|pl>`: use this language instead of the language of
//!   Windows (until there is a settings page).

// Release builds are GUI programs on Windows: no console window opens next
// to the app. Debug builds keep the console for `eprintln!` output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::process::ExitCode;

use omnigear_app::options::Options;
use velopack::VelopackApp;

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
    use omnigear_app::app::{self, APP_NAME, DeviceSummary, Effect, Model};
    use omnigear_devices::connected_devices;
    use omnigear_i18n::Language;
    use omnigear_ui::{Size, Theme};
    use omnigear_win::WindowConfig;

    let devices = connected_devices()
        .iter()
        .map(|device| DeviceSummary::from_info(device.info()))
        .collect();
    // `--lang` wins over the language of Windows; a language without
    // translation falls back to English.
    let language = options.language.unwrap_or_else(|| {
        omnigear_win::user_language()
            .as_deref()
            .and_then(Language::from_tag)
            .unwrap_or_default()
    });
    let model = Model::new(options.page, language, devices);
    let config = WindowConfig {
        title: APP_NAME.to_owned(),
        size: Size::new(1100.0, 760.0),
        min_size: Size::new(640.0, 480.0),
        theme: Theme::dark(),
        icon: Some(omnigear_app::ICON_RESOURCE_ID),
    };

    if let Some(path) = &options.screenshot {
        omnigear_win::render_to_png(app::view(&model), &config.theme, config.size, path)?;
        return Ok(());
    }
    omnigear_win::run_app(
        &config,
        model,
        |model, msg, proxy| {
            if app::update(model, msg) == Effect::CheckForUpdates {
                omnigear_app::start_update_check(proxy);
            }
        },
        app::view,
    )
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
