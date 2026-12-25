//! [`find_keyboards_noting`]: Corsair keyboards behind one HID collection.

use mygearpanel_core::{Result, Transport};

use crate::driver::CorsairKeyboard;
use crate::models::model_for;

/// Finds the Corsair keyboard behind one HID collection, unless `skip` names
/// its product ID, and passes a diagnostic note to `note` if opening it
/// fails. Nothing is sent to the keyboard.
#[must_use]
pub fn find_keyboards_noting<T: Transport>(
    product_id: u16,
    mut open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
    mut note: impl FnMut(String),
) -> Vec<CorsairKeyboard<T>> {
    let Some(model) = model_for(product_id) else {
        return Vec::new();
    };
    if skip(model.product_id) {
        return Vec::new();
    }
    match open() {
        Ok(transport) => vec![CorsairKeyboard::new(transport, &model)],
        Err(error) => {
            note(format!("probe of {product_id:04X}: open failed: {error}"));
            Vec::new()
        }
    }
}
