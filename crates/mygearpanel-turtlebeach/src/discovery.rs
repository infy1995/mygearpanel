//! [`find_headsets_noting`]: Turtle Beach headsets behind one HID collection.

use mygearpanel_core::{Result, Transport};

use crate::driver::TurtleBeachHeadset;
use crate::models::model_for;

/// Finds the Turtle Beach headset behind one HID collection, that of its transmitter
/// `product_id`, unless `skip` names the product ID of its model; passes a diagnostic note
/// to `note` if opening it fails.
///
/// Nothing is sent: whether the headset is switched on shows only when it is
/// asked, and that must wait while the vendor application runs.
#[must_use]
pub fn find_headsets_noting<T: Transport>(
    product_id: u16,
    mut open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
    mut note: impl FnMut(String),
) -> Vec<TurtleBeachHeadset<T>> {
    let Some(model) = model_for(product_id) else {
        return Vec::new();
    };
    if skip(model.product_id) {
        return Vec::new();
    }
    match open() {
        Ok(transport) => vec![TurtleBeachHeadset::new(transport, &model, product_id)],
        Err(error) => {
            note(format!("probe of {product_id:04X}: open failed: {error}"));
            Vec::new()
        }
    }
}
