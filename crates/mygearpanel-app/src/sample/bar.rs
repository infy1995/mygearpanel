//! Several devices at once: how full the bar gets, and every state a device has there.

use mygearpanel_core::{Battery, Connection, HeadsetSetting, Setting, SettingKind};

use super::{
    headset, headset_simple, headset_with_settings, keyboard_of_one_color, keyboard_with_settings,
    sample_mouse, wireless_keyboard,
};
use crate::app::Msg;
use crate::devices::{DeviceFailure, DeviceView, FailedAction, FailureReason, VendorApp};
use crate::settings_store::DeviceKey;

/// The devices in the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarSample {
    /// One device.
    One,
    /// Two: a mouse and a keyboard.
    Two,
    /// Four, which fit in the smallest window.
    Four,
    /// Three keyboards, one of them of another layout, two mice, one of them away, and a
    /// muted headset.
    Six,
    /// Ten, for which a low window has no room.
    Ten,
    /// Ten, together in every state of a device.
    AllStates,
}

impl BarSample {
    /// Returns its name on the command line.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::One => "bar-1",
            Self::Two => "bar-2",
            Self::Four => "bar-4",
            Self::Six => "bar-6",
            Self::Ten => "bar-10",
            Self::AllStates => "bar-all-states",
        }
    }
}

/// Returns the devices as they are found.
pub(super) fn devices(sample: BarSample) -> Vec<DeviceView> {
    let mut devices = ten_devices();
    match sample {
        BarSample::One => devices.truncate(1),
        BarSample::Two => devices.truncate(2),
        BarSample::Four => devices.truncate(4),
        BarSample::Six => devices = six_devices(),
        BarSample::Ten => {}
        BarSample::AllStates => devices = in_every_state(devices),
    }
    devices
}

/// Returns what happened then.
pub(super) fn steps(sample: BarSample) -> Vec<Msg> {
    if sample != BarSample::AllStates {
        return Vec::new();
    }
    let failed = |device, setting| {
        Msg::ApplyFailed(DeviceFailure {
            device,
            action: FailedAction::Apply,
            setting,
            reason: FailureReason::TimedOut,
        })
    };
    vec![
        Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]),
        failed(sample_mouse().key, Some(SettingKind::PollingRate)),
        // With its low battery and muted microphone.
        failed(headset_with_settings().key, None),
    ]
}

/// Returns ten connected devices: two pairs with the same short name, and two whose model
/// has none.
fn ten_devices() -> Vec<DeviceView> {
    let mut nameless = with_product_id(sample_mouse(), 0x4093);
    "PRO X Wireless".clone_into(&mut nameless.info.name);
    nameless.short_name = None;
    let mut bluetooth = with_product_id(wireless_keyboard(), 0x80cd);
    bluetooth.connection = Some(Connection::Bluetooth);
    bluetooth.last_connection = Connection::Bluetooth;
    vec![
        sample_mouse(),
        keyboard_with_settings(),
        headset_with_settings(),
        wireless_keyboard(),
        headset_simple(Some(Connection::Wireless)),
        with_product_id(sample_mouse(), 0x40aa),
        nameless,
        keyboard_of_one_color(),
        headset(),
        bluetooth,
    ]
}

/// Returns the devices of [`BarSample::Six`].
fn six_devices() -> Vec<DeviceView> {
    let mut away = with_product_id(sample_mouse(), 0x40aa);
    away.connection = None;
    let mut muted = headset_with_settings();
    mute(&mut muted);
    vec![
        sample_mouse(),
        keyboard_with_settings(),
        muted,
        wireless_keyboard(),
        with_product_id(keyboard_with_settings(), 0x1b7c),
        away,
    ]
}

/// Returns `devices`, the [ten](ten_devices), each in another state. In [`steps`] changes of
/// the first and the third one fail, and the program of the vendor of the second one starts.
fn in_every_state(mut devices: Vec<DeviceView>) -> Vec<DeviceView> {
    for (index, device) in devices.iter_mut().enumerate() {
        match index {
            1 | 4 => device.connection = None,
            2 => {
                device.battery = Battery::new(15, false).ok();
                mute(device);
            }
            3 => {
                device.connection = None;
                device.restarts = true;
            }
            5 => device.battery = Battery::new(60, true).ok(),
            6 => device.battery = Battery::new(10, false).ok(),
            8 => {
                device.battery = None;
                mute(device);
            }
            9 => device.battery = None,
            _ => {}
        }
    }
    devices
}

/// Returns `device` as another model of its vendor, so it is a device of its own.
fn with_product_id(mut device: DeviceView, product_id: u16) -> DeviceView {
    device.info.product_id = product_id;
    device.key = DeviceKey::new(device.info.vendor_id, product_id);
    device
}

/// Mutes the microphone of `headset`.
fn mute(headset: &mut DeviceView) {
    let muted = |it: &Setting| matches!(it, Setting::Headset(HeadsetSetting::MicMuted(_)));
    headset.settings.retain(|setting| !muted(setting));
    let muted = Setting::Headset(HeadsetSetting::MicMuted(true));
    headset.settings.push(muted);
}
