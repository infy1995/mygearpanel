//! Windows backend of the MyGearPanel app.
//!
//! This is the only crate with `unsafe` code: it wraps the Windows API
//! behind a small safe API. Everything that can be written without the OS
//! (layout, widgets, input handling) lives in `mygearpanel-ui`; this crate
//! only
//!
//! - creates the window (per-monitor DPI aware, dark title bar, Mica on
//!   Windows 11, the icon from the executable's resources) and runs the message loop (`run_app`),
//! - lets the app show, hide or close its window and keep running in the
//!   background (`Shell`), with a tray icon that has a menu and shows
//!   notifications, and battery widgets on the taskbar with hover
//!   tooltips,
//! - implements `mygearpanel_ui::Canvas` with Direct2D and DirectWrite,
//! - turns mouse and keyboard messages into `mygearpanel_ui::InputEvent`s,
//! - renders a UI tree to a PNG file through WIC (`render_to_png`), so
//!   the look can be checked without opening a window,
//! - tells the language Windows is shown in (`user_language`) and what the
//!   clock on the wall shows at a moment (`local_time`), and how long the
//!   computer was awake (`awake_time`), how long nobody used it (`idle_time`),
//! - opens a folder in File Explorer (`open_folder`) and a web page or a page of
//!   the Windows settings (`open_link`),
//! - lists HID interfaces (`hid_devices`) and implements
//!   `mygearpanel_core::Transport` over one collection (`HidTransport`) or
//!   over all collections of one interface (`HidInterfaceTransport`),
//! - tells whether a program runs (`is_process_running`, `any_process_running`)
//!   and holds one open until it exits (`ProcessWatch`),
//! - tells when a HID device of one vendor arrives (`DeviceArrivals`),
//! - sleeps until a HID report arrives or another thread sets a
//!   `WakeEvent` (`wait_for_any`),
//! - sends keys, mouse buttons and scrolling as if the user had made them (`send_input`),
//! - tells whether Caps Lock is on (`is_caps_lock_on`) and which mouse button opens things
//!   (`main_button`),
//! - passes on the sound that the computer plays (`OutputSound`), never that
//!   of a microphone,
//! - watches Windows media controls for the currently playing track
//!   (`MediaWatcher`),
//! - answers a program that asks what the window shows, such as a screen reader (UI
//!   Automation),
//! - keeps one copy of the app running (`SingleInstance`) and brings the
//!   running copy's window to the front (`show_running_window`).
//!
//! Every `unsafe` block does one thing and says why it is sound in a
//! `// SAFETY:` comment (clippy checks both).
//!
//! On other systems the crate is empty, so the workspace still builds and
//! its other crates are tested there.

// The Windows API is only reachable through `unsafe` calls. The workspace
// denies `unsafe_code`; this crate, and no other, opts out.
#![cfg_attr(
    windows,
    expect(unsafe_code, reason = "this crate wraps the Windows API")
)]

#[cfg(windows)]
mod arrivals;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod awake_time;
#[cfg(windows)]
mod bluetooth;
#[cfg(windows)]
mod canvas;
#[cfg(windows)]
mod error;
#[cfg(windows)]
mod folder;
#[cfg(windows)]
mod held_keys;
#[cfg(windows)]
mod hid;
#[cfg(windows)]
mod icon;
#[cfg(windows)]
mod idle_time;
#[cfg(windows)]
mod instance;
#[cfg(windows)]
mod layered;
#[cfg(windows)]
mod local_time;
#[cfg(windows)]
mod locale;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod message;
#[cfg(windows)]
mod output_sound;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod screenshot;
#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
mod taskbar_watch;
#[cfg(windows)]
mod telemetry;
#[cfg(windows)]
mod text;
#[cfg(windows)]
#[expect(
    clippy::inline_always,
    reason = "`#[implement]` generates such functions"
)]
mod told;
#[cfg(windows)]
mod tooltip;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod user_input;
#[cfg(windows)]
mod wake;
#[cfg(windows)]
mod window;

#[cfg(windows)]
pub use arrivals::DeviceArrivals;
#[cfg(windows)]
pub use autostart::{
    autostart_blocked, autostart_registered, register_autostart, unregister_autostart,
};
#[cfg(windows)]
pub use awake_time::awake_time;
#[cfg(windows)]
pub use bluetooth::{BluetoothBattery, BluetoothDeviceInfo, bluetooth_devices};
#[cfg(windows)]
pub use error::Error;
#[cfg(windows)]
pub use folder::{open_folder, open_link};
#[cfg(windows)]
pub use hid::{HidDeviceInfo, HidInterfaceTransport, HidTransport, hid_devices};
#[cfg(windows)]
pub use idle_time::idle_time;
#[cfg(windows)]
pub use instance::{RunningWindow, SingleInstance, show_running_window};
#[cfg(windows)]
pub use local_time::local_time;
#[cfg(windows)]
pub use locale::user_language;
#[cfg(windows)]
pub use media::{MediaWatcher, NowPlaying, PlaybackState};
#[cfg(windows)]
pub use message::show_error;
#[cfg(windows)]
pub use output_sound::{Activity, OutputSound, SoundBlock};
#[cfg(windows)]
pub use process::{FoundProcess, ProcessWatch, any_process_running, is_process_running};
#[cfg(windows)]
pub use screenshot::{PictureHeight, render_to_png};
#[cfg(windows)]
pub use telemetry::{SystemTelemetry, TelemetryRequest, TelemetrySample};
#[cfg(windows)]
pub use user_input::{UserInput, is_caps_lock_on, main_button, send_input};
#[cfg(windows)]
pub use wake::{WakeEvent, wait_for_any};
#[cfg(windows)]
pub use window::{Shell, WindowConfig, is_app_in_front, on_session_end, run_app, shows_animations};
