//! The SteelSeries keyboards MyGearPanel knows.

use mygearpanel_core::{
    BrightnessControl, DeviceKind, KeyboardLayout, LightingCapabilities, OledSpec,
};

use crate::layout;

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

/// Ascending key ID ranges for the Gen 1 Apex Pro (`1038:1610`), 112 keys total.
///
/// Documented in `docs/protocols/steelseries.md` ("Direct per-key RGB lighting (`0x3A`)").
const APEX_PRO_GEN1_KEY_RANGES: &[KeyIdRange] = &[
    KeyIdRange::new(0x04, 0x64),
    KeyIdRange::new(0x87, 0x8B),
    KeyIdRange::new(0xE0, 0xE7),
    KeyIdRange::single(0xF0),
    KeyIdRange::single(0xFB),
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
    lighting: Some(LightingCapabilities {
        static_color: true,
        onboard: true,
        brightness: BrightnessControl::StaticColorOnly,
    }),
    lighting_key_ranges: APEX_PRO_GEN1_KEY_RANGES,
    layout: Some(&layout::APEX_PRO_LAYOUT),
    tested: true,
}];

/// An inclusive range of HID key IDs (`first..=last`) for direct per-key RGB lighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyIdRange {
    /// First key ID in the range.
    pub first: u8,
    /// Last key ID in the range (inclusive).
    pub last: u8,
}

impl KeyIdRange {
    /// Creates an inclusive range of key IDs from `first` through `last`.
    #[must_use]
    pub const fn new(first: u8, last: u8) -> Self {
        Self { first, last }
    }

    /// Creates a range containing a single key ID.
    #[must_use]
    pub const fn single(id: u8) -> Self {
        Self {
            first: id,
            last: id,
        }
    }
}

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
    /// RGB lighting controls supported on this model, if any.
    pub lighting: Option<LightingCapabilities>,
    /// Ascending key ID ranges addressed by direct per-key RGB reports.
    pub lighting_key_ranges: &'static [KeyIdRange],
    /// Where its keys are, if that is known.
    pub layout: Option<&'static KeyboardLayout>,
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
