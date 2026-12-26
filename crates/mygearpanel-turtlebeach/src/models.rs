//! The Turtle Beach headsets MyGearPanel knows.

use mygearpanel_core::DeviceKind;

/// USB vendor ID of Turtle Beach.
pub const VENDOR_ID: u16 = 0x10F5;

/// Usage page of the HID collection that takes the messages.
pub const CONTROL_USAGE_PAGE: u16 = 0xFF13;

/// Usage of the HID collection that takes the messages.
pub const CONTROL_USAGE: u16 = 0x0001;

/// Executable names of the vendor application that reads the reports of the
/// headset.
///
/// Its session monitor keeps running after the application is closed, but
/// takes no reports (`docs/protocols/turtle-beach.md`, "Device IDs").
pub const VENDOR_APP_PROCESSES: &[&str] = &[
    "Turtle Beach Swarm II.exe",
    "Turtle Beach Device Service.exe",
];

/// Every known Turtle Beach model.
pub const MODELS: &[Model] = &[Model {
    name: "Stealth Pro II",
    product_id: 0x2287,
    kind: DeviceKind::Headset,
    tested: true,
    battery_hours: Some(40),
}];

/// One known Turtle Beach model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Name shown to the user.
    pub name: &'static str,
    /// USB product ID of its transmitter.
    pub product_id: u16,
    /// What sort of peripheral this is.
    pub kind: DeviceKind,
    /// Whether MyGearPanel was tried on this model.
    pub tested: bool,
    /// How many hours a full battery lasts
    /// (`docs/protocols/turtle-beach.md`, "Battery life").
    pub battery_hours: Option<u32>,
}

/// Tells whether a HID collection is the one that takes the messages.
#[must_use]
pub fn is_control_collection(vendor_id: u16, usage_page: u16, usage: u16) -> bool {
    vendor_id == VENDOR_ID && usage_page == CONTROL_USAGE_PAGE && usage == CONTROL_USAGE
}

/// Returns the known Turtle Beach model for `product_id`, or `None`.
#[must_use]
pub fn model_for(product_id: u16) -> Option<Model> {
    MODELS
        .iter()
        .copied()
        .find(|model| model.product_id == product_id)
}
