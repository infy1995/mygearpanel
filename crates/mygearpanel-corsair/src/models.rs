//! The Corsair keyboards MyGearPanel knows.

use mygearpanel_core::{DeviceKind, KeyboardLayout, PartId};

/// USB vendor ID of Corsair.
pub const VENDOR_ID: u16 = 0x1B1C;

/// Usage page of the vendor HID collections.
const VENDOR_USAGE_PAGE: u16 = 0xFF42;

/// Usage of the vendor collection that takes requests and sends the replies.
const CONTROL_USAGE: u16 = 0x0001;

/// Usage of the vendor collection that reports the keys and the wheel.
const EVENTS_USAGE: u16 = 0x0002;

/// Executable names of the iCUE processes that control the keyboard.
pub const VENDOR_APP_PROCESSES: &[&str] = &["iCUE.exe"];

/// The K100 RGB: G1 to G6 and the control wheel.
const K100_LAYOUT: KeyboardLayout = KeyboardLayout {
    macro_keys: &[
        PartId(131),
        PartId(132),
        PartId(133),
        PartId(134),
        PartId(135),
        PartId(136),
    ],
    has_wheel: true,
};

/// Every known Corsair model.
pub const MODELS: &[Model] = &[Model {
    name: "K100 RGB",
    product_id: 0x1B7D,
    kind: DeviceKind::Keyboard,
    layout: &K100_LAYOUT,
}];

/// One known Corsair model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Name shown to the user.
    pub name: &'static str,
    /// USB product ID.
    pub product_id: u16,
    /// What sort of peripheral this is.
    pub kind: DeviceKind,
    /// What it has besides its keys.
    pub layout: &'static KeyboardLayout,
}

/// Tells whether a HID collection is the control collection of a Corsair
/// keyboard.
#[must_use]
pub fn is_control_collection(vendor_id: u16, usage_page: u16, usage: u16) -> bool {
    vendor_id == VENDOR_ID && usage_page == VENDOR_USAGE_PAGE && usage == CONTROL_USAGE
}

/// Tells whether a HID collection is the events collection of a Corsair
/// keyboard. It reports every key the user presses while the computer
/// controls the keyboard: read it only with [`decode_event`](crate::decode_event).
#[must_use]
pub fn is_events_collection(vendor_id: u16, usage_page: u16, usage: u16) -> bool {
    vendor_id == VENDOR_ID && usage_page == VENDOR_USAGE_PAGE && usage == EVENTS_USAGE
}

/// Returns the known Corsair model for `product_id`, or `None`.
#[must_use]
pub fn model_for(product_id: u16) -> Option<Model> {
    MODELS
        .iter()
        .copied()
        .find(|model| model.product_id == product_id)
}
