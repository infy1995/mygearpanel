//! [`find_keyboards`]: SteelSeries Apex keyboards behind one HID collection.

use mygearpanel_core::{Result, Transport};

use crate::driver::SteelSeriesKeyboard;
use crate::models::model_for;

/// Finds the SteelSeries keyboard behind one HID collection.
#[must_use]
pub fn find_keyboards<T: Transport>(
    product_id: u16,
    open: impl FnMut() -> Result<T>,
) -> Vec<SteelSeriesKeyboard<T>> {
    find_keyboards_except(product_id, open, |_| false)
}

/// Finds the SteelSeries keyboard behind one HID collection, skipping those
/// `skip` names by product ID.
#[must_use]
pub fn find_keyboards_except<T: Transport>(
    product_id: u16,
    open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
) -> Vec<SteelSeriesKeyboard<T>> {
    find_keyboards_noting(product_id, open, skip, |_| {})
}

/// Finds the SteelSeries keyboard behind one HID collection and passes a
/// diagnostic note to `note` if opening it fails.
#[must_use]
pub fn find_keyboards_noting<T: Transport>(
    product_id: u16,
    mut open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
    mut note: impl FnMut(String),
) -> Vec<SteelSeriesKeyboard<T>> {
    let Some(model) = model_for(product_id) else {
        return Vec::new();
    };
    if skip(model.product_id) {
        return Vec::new();
    }
    match open() {
        Ok(transport) => vec![SteelSeriesKeyboard::new(transport, &model)],
        Err(error) => {
            note(format!("probe of {product_id:04X}: open failed: {error}"));
            Vec::new()
        }
    }
}
