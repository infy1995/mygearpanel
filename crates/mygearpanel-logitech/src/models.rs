//! The Logitech HID++ 2.0 mice MyGearPanel knows by name.
//!
//! Data, not code: one row per model. The IDs and their sources are in
//! `docs/protocols/logitech.md` ("Device IDs"). A mouse that is not in the
//! table but has the features the driver needs still works, as
//! [`UNTESTED_MOUSE`].

use mygearpanel_core::{Connection, DeviceKind, DeviceParts};

/// USB vendor ID of Logitech.
pub const VENDOR_ID: u16 = 0x046D;

/// Executable names of Logitech G HUB processes that may change the same settings.
pub const VENDOR_APP_PROCESSES: &[&str] = &["lghub_agent.exe", "lghub.exe"];

/// Usage page of the HID++ collections (vendor defined).
pub const HIDPP_USAGE_PAGE: u16 = 0xFF00;

/// Usage of the HID++ collection that carries long reports.
///
/// Every HID++ 2.0 reply arrives on it, on a receiver and on a cable.
pub const HIDPP_LONG_USAGE: u16 = 0x0002;

/// USB product ID of the receiver of the PRO X SUPERLIGHT 2, the only one whose firmware
/// version is known to be what the vendor app shows (logitech.md, "Receiver: firmware
/// version").
pub const LIGHTSPEED_RECEIVER: u16 = 0xC54D;

/// Every known model.
pub const MODELS: &[Model] = &[Model {
    name: "PRO X SUPERLIGHT 2",
    short_name: Some("Superlight 2"),
    wireless_pid: Some(0x40A9),
    wired_pid: Some(0xC09B),
    kind: DeviceKind::Mouse,
    // As on the pictures of the maker: the forward and the back button, both on the left.
    parts: DeviceParts {
        left_buttons: 2,
        right_buttons: 0,
        dpi_button: false,
    },
    tested: true,
}];

/// The row used for a HID++ 2.0 mouse that is not in [`MODELS`].
///
/// The driver reads every limit from the mouse itself, so an unknown mouse
/// with the required features works; it is only shown as untested.
pub const UNTESTED_MOUSE: Model = Model {
    name: "Logitech HID++ mouse",
    short_name: None,
    wireless_pid: None,
    wired_pid: None,
    kind: DeviceKind::Mouse,
    parts: DeviceParts {
        left_buttons: 0,
        right_buttons: 0,
        dpi_button: false,
    },
    tested: false,
};

/// One known Logitech model and the IDs it shows up with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Name shown to the user.
    pub name: &'static str,
    /// The name where the full one does not fit
    /// ([`Device::short_name`](mygearpanel_core::Device::short_name)); `None` if the
    /// model is not known.
    pub short_name: Option<&'static str>,
    /// Product ID the receiver reports for it (not a USB product ID).
    pub wireless_pid: Option<u16>,
    /// USB product ID when it is plugged in with a cable.
    pub wired_pid: Option<u16>,
    /// What sort of peripheral it is.
    pub kind: DeviceKind,
    /// Its side buttons and its DPI button
    /// ([`Device::parts`](mygearpanel_core::Device::parts)).
    pub parts: DeviceParts,
    /// Whether MyGearPanel was tried on this model.
    pub tested: bool,
}

impl Model {
    /// Returns the product ID that names this model on every connection.
    ///
    /// The wireless PID when the model has one, else the wired one, else 0
    /// (only [`UNTESTED_MOUSE`] itself has neither).
    #[must_use]
    pub const fn product_id(&self) -> u16 {
        match (self.wireless_pid, self.wired_pid) {
            (Some(pid), _) | (None, Some(pid)) => pid,
            (None, None) => 0,
        }
    }
}

/// Tells whether a HID collection is the HID++ long collection of a
/// Logitech device, the one MyGearPanel writes requests to.
#[must_use]
pub fn is_hidpp_long_collection(vendor_id: u16, usage_page: u16, usage: u16) -> bool {
    vendor_id == VENDOR_ID && usage_page == HIDPP_USAGE_PAGE && usage == HIDPP_LONG_USAGE
}

/// Returns the model of a mouse from the product ID it reported.
///
/// `product_id` is the mouse's own: its USB product ID on a cable, the
/// wireless PID the receiver's pairing information gives behind a
/// receiver. A mouse without a row is [`UNTESTED_MOUSE`] with that product
/// ID; its name comes from the mouse itself (0x0005).
#[must_use]
pub fn model_for(product_id: u16, connection: Connection) -> Model {
    let known = MODELS.iter().find(|model| match connection {
        Connection::Wired => model.wired_pid == Some(product_id),
        Connection::Wireless | Connection::Bluetooth => model.wireless_pid == Some(product_id),
    });
    match (known, connection) {
        (Some(model), _) => *model,
        (None, Connection::Wired) => Model {
            wired_pid: Some(product_id),
            ..UNTESTED_MOUSE
        },
        (None, Connection::Wireless | Connection::Bluetooth) => Model {
            wireless_pid: Some(product_id),
            ..UNTESTED_MOUSE
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_id_prefers_wireless_pid() {
        let superlight = MODELS[0];

        assert_eq!(superlight.product_id(), 0x40A9);
        assert_eq!(UNTESTED_MOUSE.product_id(), 0);
    }

    #[test]
    fn is_hidpp_long_collection_matches_only_logitech_ff00_usage_2() {
        assert!(is_hidpp_long_collection(0x046D, 0xFF00, 0x0002));
        assert!(!is_hidpp_long_collection(0x046D, 0xFF00, 0x0001));
        assert!(!is_hidpp_long_collection(0x046D, 0x0001, 0x0002));
        assert!(!is_hidpp_long_collection(0x1234, 0xFF00, 0x0002));
    }

    #[test]
    fn model_for_superlight_wired_or_wireless_pid_is_superlight_2() {
        let cable = model_for(0xC09B, Connection::Wired);
        let receiver = model_for(0x40A9, Connection::Wireless);

        assert_eq!(cable, MODELS[0]);
        assert_eq!(receiver, MODELS[0]);
        assert_eq!(cable.name, "PRO X SUPERLIGHT 2");
        assert!(cable.tested);
    }

    #[test]
    fn model_for_unknown_pid_is_untested_with_that_pid() {
        let cable = model_for(0xC0FF, Connection::Wired);
        let receiver = model_for(0x4099, Connection::Wireless);

        assert!(!cable.tested && !receiver.tested);
        assert_eq!(cable.product_id(), 0xC0FF);
        assert_eq!(receiver.product_id(), 0x4099);
    }

    #[test]
    fn model_for_receiver_pid_is_untested() {
        // Behind a receiver only the wireless PID names the model, never
        // the receiver's own PID.
        let model = model_for(0xC54D, Connection::Wireless);

        assert!(!model.tested);
    }
}
