//! Devices behind the HID interfaces Windows lists.

use omnigear_core::{Device, Error};
use omnigear_logitech::{find_mice, is_hidpp_long_collection};
use omnigear_win::{HidInterfaceTransport, hid_devices};

/// Returns the Logitech HID++ mice behind every Logitech interface.
///
/// Every interface with a HID++ long collection is asked, known model or
/// not; [`find_mice`] tells a receiver from a cable and keeps only mice
/// that have the features the driver needs. Requests go to the long
/// collection; replies are read from it and from the interface's other
/// collections of the same usage page, where a receiver sends its own
/// errors (logitech.md, "Device IDs").
pub(crate) fn logitech_devices() -> Vec<Box<dyn Device + Send>> {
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
            HidInterfaceTransport::open(&long.path, &others).map_err(|error| Error::Transport {
                message: format!("cannot open {}: {error}", long.path),
            })
        };
        for mouse in find_mice(long.product_id, open) {
            devices.push(Box::new(mouse));
        }
    }
    devices
}
