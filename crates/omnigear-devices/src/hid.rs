//! Devices behind the HID interfaces Windows lists.

use std::fmt::Display;

use omnigear_core::{Device, Error};
use omnigear_logitech::{VENDOR_ID, find_mice_noting, is_hidpp_long_collection};
use omnigear_win::{HidInterfaceTransport, hid_devices};

/// Returns the Logitech HID++ mice behind every Logitech interface, except
/// those `skip` names (vendor and product ID); `note` gets a line for
/// every probe step that failed.
///
/// Every interface with a HID++ long collection is asked, known model or
/// not; [`find_mice_noting`] tells a receiver from a cable and keeps only mice
/// that have the features the driver needs. Requests go to the long
/// collection; replies are read from it and from the interface's other
/// collections of the same usage page, where a receiver sends its own
/// errors (logitech.md, "Device IDs").
pub(crate) fn logitech_devices(
    skip: &dyn Fn(u16, u16) -> bool,
    note: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let Ok(collections) = hid_devices() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn Device + Send>> = Vec::new();
    for long in collections.iter().filter(|collection| {
        is_hidpp_long_collection(
            collection.vendor_id,
            collection.usage_page,
            collection.usage,
        )
    }) {
        let interface = long.interface_id();
        let others: Vec<&str> = collections
            .iter()
            .filter(|collection| {
                collection.path != long.path
                    && collection.usage_page == long.usage_page
                    && collection.interface_id() == interface
            })
            .map(|collection| collection.path.as_str())
            .collect();
        let open = || {
            HidInterfaceTransport::open(&long.path, &others)
                .map_err(|error| open_failure(long.product_id, &error))
        };
        let mice = find_mice_noting(
            long.product_id,
            open,
            |product_id| skip(VENDOR_ID, product_id),
            &mut *note,
        );
        for mouse in mice {
            devices.push(Box::new(mouse));
        }
    }
    devices
}

/// Returns the error for an interface of product `product_id` that cannot
/// be opened. It names the vendor and product, not the path: the path holds
/// the Windows instance ID of the unit, and the text may end up in a log.
fn open_failure(product_id: u16, error: &dyn Display) -> Error {
    Error::Transport {
        message: format!("cannot open {VENDOR_ID:04x}:{product_id:04x}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_failure_names_the_product_not_the_path() {
        let error = open_failure(0xc547, &"access denied");

        let text = error.to_string();
        assert!(text.contains("046d:c547"), "{text}");
        assert!(text.contains("access denied"), "{text}");
        assert!(!text.contains('#'), "{text}");
    }
}
