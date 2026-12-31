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

/// USB product ID of the charging hub of the Stealth Pro II, which is a transmitter
/// too. The small transmitter has no lights and no place for a battery.
pub(crate) const HUB_PRODUCT_ID: u16 = 0x2287;

/// Every known Turtle Beach model.
pub const MODELS: &[Model] = &[Model {
    name: "Stealth Pro II",
    short_name: "Stealth Pro II",
    product_id: HUB_PRODUCT_ID,
    transmitters: &[HUB_PRODUCT_ID, 0x2288],
    kind: DeviceKind::Headset,
    tested: true,
}];

/// One known Turtle Beach model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Name shown to the user.
    pub name: &'static str,
    /// The name where the full one does not fit
    /// ([`Device::short_name`](mygearpanel_core::Device::short_name)).
    pub short_name: &'static str,
    /// The product ID that stands for the headset in the app, whatever its transmitter.
    pub product_id: u16,
    /// USB product IDs of its transmitters.
    pub transmitters: &'static [u16],
    /// What sort of peripheral this is.
    pub kind: DeviceKind,
    /// Whether MyGearPanel was tried on this model.
    pub tested: bool,
}

/// Tells whether a HID collection is the one that takes the messages.
#[must_use]
pub fn is_control_collection(vendor_id: u16, usage_page: u16, usage: u16) -> bool {
    vendor_id == VENDOR_ID && usage_page == CONTROL_USAGE_PAGE && usage == CONTROL_USAGE
}

/// Returns the model that has the transmitter `product_id`, or `None`.
#[must_use]
pub fn model_for(product_id: u16) -> Option<Model> {
    let mut models = MODELS.iter().copied();
    models.find(|model| model.transmitters.contains(&product_id))
}
