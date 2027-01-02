//! The MyGearPanel desktop app, without its window.
//!
//! Everything here is plain safe Rust and unit tested on any OS:
//!
//! - [`app`]: model, messages, `update` and the main page,
//! - [`asked_keys`]: changes of stored keys that wait for an answer,
//! - [`autostart`]: whether the app is installed, for starting at sign-in,
//! - [`color_picker`]: the picker that chooses one color,
//! - [`data_file`]: reading and writing the files in `%APPDATA%`, never
//!   losing what a damaged one held,
//! - [`blend_picker`]: the picker that fills keys with one color or a blend,
//! - [`charged`]: the rule that reports a device once when it is charged,
//! - [`devices`]: the device worker that keeps saved settings applied,
//! - [`effects`]: the moving lighting effects of a keyboard,
//! - [`gallery`]: the `--gallery` page showing every widget,
//! - [`control`]: what MyGearPanel does with a keyboard it controls,
//! - [`key_actions`]: what a key does instead of its own work,
//! - [`key_editor`]: which key the user changes on the drawing,
//! - [`key_recording`]: a macro recorded from the keys that the window gets,
//! - [`key_test`]: which keys of a keyboard were pressed in a test of them,
//! - [`keyboard_macros`]: our copy of the macros that keyboards store,
//! - [`low_battery`]: the rule that reports a device once when it runs low,
//! - [`macro_drafts`]: the macros for keyboards that store them, until they are saved,
//! - [`macro_plan`]: in which order such macros are changed,
//! - [`macros`]: keys recorded once and played with one key,
//! - [`mouse_page`]: the settings of the selected mouse,
//! - [`options`]: command line options,
//! - [`preferences`]: the app's own options (close to tray, taskbar widgets),
//! - [`profiles`]: the profiles of a keyboard that MyGearPanel controls,
//! - [`sample`]: sample devices in named states, for screenshots and tests,
//! - [`selection`]: the parts picked on the drawing of a keyboard,
//! - [`setting_undo`]: the step back after the last change of a simple setting,
//! - [`settings_store`]: the settings remembered for each device,
//! - [`simulated`]: simulated devices for the device worker, driven by typed
//!   commands,
//! - [`sound_levels`]: how loud the low to high tones are that the computer
//!   plays,
//! - [`updates`]: checking GitHub Releases for updates and installing them,
//! - [`wake`]: the command sender that wakes the sleeping device worker,
//! - [`watched_source`]: the limit on waiting for a silent update connection.
//!
//! `main.rs` starts Velopack, parses the options and hands the model,
//! `update` and `view` to `mygearpanel_win::run_app` (or renders a screenshot
//! with `mygearpanel_win::render_to_png`).

#![forbid(unsafe_code)]

use std::thread;

use mygearpanel_ui::Proxy;

use crate::app::Msg;
use crate::updates::InstallOutcome;

mod action_picker;
pub mod app;
pub mod asked_keys;
pub mod autostart;
pub mod battery_chart;
pub mod battery_history;
mod battery_page;
pub mod battery_view;
pub mod blend_picker;
mod calendar;
pub mod charged;
mod color_from_key;
pub mod color_picker;
pub mod control;
mod controlled_keys;
pub mod crash_log;
pub mod data_file;
mod device_page;
mod device_tab;
pub mod device_tabs;
pub mod devices;
mod drawings;
pub mod effects;
pub mod effects_box;
pub mod gallery;
pub mod gradient;
mod headset_page;
mod home_page;
pub mod indicators;
pub mod key_actions;
pub mod key_editor;
mod key_names;
pub mod key_recording;
pub mod key_test;
pub(crate) mod key_test_page;
pub mod keyboard_macros;
pub mod keyboard_page;
mod keys_page;
mod light_preview;
pub mod links;
pub mod low_battery;
pub mod macro_drafts;
mod macro_line;
pub mod macro_plan;
mod macro_rows;
pub mod macros;
pub mod mouse_page;
pub mod oled;
pub mod options;
mod own_keys;
pub mod pair_pick;
mod part_colors;
mod picking;
pub mod preferences;
mod profile_menu;
pub mod profiles;
mod programmed_keys;
mod restore_group;
pub mod sample;
mod scan_codes;
mod search;
pub mod selection;
mod setting_rows;
pub mod setting_undo;
pub mod settings_store;
mod shortcut_list;
pub mod simulated;
mod snap_tap_page;
pub mod sound_levels;
pub mod stored_keys;
mod stored_light_page;
mod stored_works;
pub mod updates;
pub mod wake;
pub mod watched_source;
mod work_names;

/// Resource id of the app icon in `mygearpanel.exe`.
///
/// It must match the `ICON` line of `mygearpanel-app.rc`, which `build.rs`
/// embeds. Explorer shows the icon with the lowest id, so it is 1.
pub const ICON_RESOURCE_ID: u16 = 1;

/// Checks for updates on a worker thread and sends
/// [`Msg::UpdateChecked`] through `proxy` when done.
///
/// The check waits for the network, so it must not block the UI thread.
pub fn start_update_check(proxy: &Proxy<Msg>) {
    let worker_proxy = proxy.clone();
    let spawned = thread::Builder::new()
        .name("update-check".to_owned())
        .spawn(move || {
            let result = updates::check_for_updates().map_err(|err| err.to_string());
            // Fails only if the window was closed meanwhile.
            let _ = worker_proxy.send(Msg::UpdateChecked(result));
        });
    if let Err(err) = spawned {
        let _ = proxy.send(Msg::UpdateChecked(Err(format!(
            "cannot start a thread: {err}"
        ))));
    }
}

/// Downloads the newest version on a worker thread and starts the updater.
///
/// Sends [`Msg::UpdateProgress`] through `proxy` while downloading, then one
/// of [`Msg::UpdateReady`], [`Msg::UpdateChecked`] (nothing to install any
/// more) and [`Msg::UpdateInstallFailed`].
pub fn start_update_install(proxy: &Proxy<Msg>) {
    let worker_proxy = proxy.clone();
    let progress_proxy = proxy.clone();
    let spawned = thread::Builder::new()
        .name("update-install".to_owned())
        .spawn(move || {
            let result = updates::install_update(|version, percent| {
                let _ = progress_proxy.send(Msg::UpdateProgress {
                    version: version.to_owned(),
                    percent,
                });
            });
            let msg = match result {
                Ok(InstallOutcome::Waiting) => Msg::UpdateReady,
                Ok(InstallOutcome::NothingToInstall(status)) => Msg::UpdateChecked(Ok(status)),
                Err(err) => Msg::UpdateInstallFailed(err.to_string()),
            };
            // Fails only if the window was closed meanwhile.
            let _ = worker_proxy.send(msg);
        });
    if let Err(err) = spawned {
        let _ = proxy.send(Msg::UpdateInstallFailed(format!(
            "cannot start a thread: {err}"
        )));
    }
}
