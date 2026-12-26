//! [`find_keyboards`] and [`find_headsets`]: SteelSeries devices behind one
//! HID collection.

use mygearpanel_core::{DeviceKind, Result, Transport};

use crate::driver::{SteelSeriesHeadset, SteelSeriesKeyboard};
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
    let Some(model) = model_for(product_id).filter(|model| model.kind == DeviceKind::Keyboard)
    else {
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

/// Finds the SteelSeries headset behind one HID collection.
#[must_use]
pub fn find_headsets<T: Transport>(
    product_id: u16,
    open: impl FnMut() -> Result<T>,
) -> Vec<SteelSeriesHeadset<T>> {
    find_headsets_except(product_id, open, |_| false)
}

/// Finds the SteelSeries headset behind one HID collection, skipping those
/// `skip` names by product ID.
#[must_use]
pub fn find_headsets_except<T: Transport>(
    product_id: u16,
    open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
) -> Vec<SteelSeriesHeadset<T>> {
    find_headsets_noting(product_id, open, skip, |_| {})
}

/// Finds the SteelSeries headset behind one HID collection and passes a
/// diagnostic note to `note` if opening or probing it fails.
#[must_use]
pub fn find_headsets_noting<T: Transport>(
    product_id: u16,
    mut open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
    mut note: impl FnMut(String),
) -> Vec<SteelSeriesHeadset<T>> {
    let Some(model) = model_for(product_id).filter(|model| model.kind == DeviceKind::Headset)
    else {
        return Vec::new();
    };
    if skip(model.product_id) {
        return Vec::new();
    }
    let transport = match open() {
        Ok(transport) => transport,
        Err(error) => {
            note(format!("probe of {product_id:04X}: open failed: {error}"));
            return Vec::new();
        }
    };
    match SteelSeriesHeadset::connect(transport, &model) {
        Ok(headset) => vec![headset],
        Err(error) => {
            note(format!("probe of {product_id:04X}: status failed: {error}"));
            Vec::new()
        }
    }
}
