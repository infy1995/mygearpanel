//! The SteelSeries keyboards MyGearPanel knows.

use omnigear_core::{DeviceKind, OledSpec};

/// USB vendor ID of SteelSeries.
pub const VENDOR_ID: u16 = 0x1038;

/// Usage page of the vendor HID collection that accepts OLED feature reports.
pub const OLED_USAGE_PAGE: u16 = 0xFFC0;

/// Usage of the vendor HID collection that accepts OLED feature reports.
pub const OLED_USAGE: u16 = 0x0001;

/// Executable names of SteelSeries GG processes that may write to the keyboard.
pub const VENDOR_APP_PROCESSES: &[&str] = &[
    "SteelSeriesGG.exe",
    "SteelSeriesEngine.exe",
    "SteelSeriesGGClient.exe",
    "SteelSeriesPrism.exe",
];

/// Every known SteelSeries model.
pub const MODELS: &[Model] = &[Model {
    name: "Apex Pro",
    product_id: 0x1610,
    kind: DeviceKind::Keyboard,
    oled: Some(OledSpec {
        width: 128,
        height: 40,
    }),
    tested: true,
}];

/// One known SteelSeries model and its capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Name shown to the user.
    pub name: &'static str,
    /// USB product ID.
    pub product_id: u16,
    /// What sort of peripheral this is.
    pub kind: DeviceKind,
    /// Dimensions of the OLED display, if present.
    pub oled: Option<OledSpec>,
    /// Whether MyGearPanel was tried on this model.
    pub tested: bool,
}

/// Tells whether a HID collection is the OLED control collection of a
/// SteelSeries keyboard.
#[must_use]
pub fn is_oled_collection(vendor_id: u16, usage_page: u16, usage: u16) -> bool {
    vendor_id == VENDOR_ID && usage_page == OLED_USAGE_PAGE && usage == OLED_USAGE
}

/// Returns the known SteelSeries model for `product_id`, or `None`.
#[must_use]
pub fn model_for(product_id: u16) -> Option<Model> {
    MODELS
        .iter()
        .copied()
        .find(|model| model.product_id == product_id)
}
