//! Devices behind the HID interfaces Windows lists.

use std::fmt::Display;

use mygearpanel_core::{Device, Error};
use mygearpanel_corsair::{
    VENDOR_ID as CORSAIR_VENDOR_ID, find_keyboards_noting as find_corsair_keyboards_noting,
    is_control_collection as is_corsair_control_collection,
    is_events_collection as is_corsair_events_collection,
};
use mygearpanel_logitech::{VENDOR_ID, find_mice_noting, is_hidpp_long_collection};
use mygearpanel_steelseries::{
    VENDOR_ID as STEELSERIES_VENDOR_ID, find_headsets_noting as find_steelseries_headsets_noting,
    find_keyboards_noting, is_headset_command_collection, is_headset_notify_collection,
    is_oled_collection,
};
use mygearpanel_turtlebeach::{
    VENDOR_ID as TURTLE_BEACH_VENDOR_ID, find_headsets_noting, is_control_collection,
};
use mygearpanel_win::{HidInterfaceTransport, HidTransport, hid_devices};

/// Returns the Logitech HID++ mice behind every Logitech interface, except
/// those `skip` names (vendor and product ID); `note` gets a line for
/// every probe step that failed and `unsupported` one for every device that
/// answered but is no supported mouse.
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
    unsupported: &mut dyn FnMut(String),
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
                .map_err(|error| open_failure(VENDOR_ID, long.product_id, &error))
        };
        let mice = find_mice_noting(
            long.product_id,
            open,
            |product_id| skip(VENDOR_ID, product_id),
            &mut *note,
            &mut *unsupported,
        );
        for mouse in mice {
            devices.push(Box::new(mouse));
        }
    }
    devices
}

/// Returns the SteelSeries keyboards and headsets behind every matching vendor
/// collection, except those `skip` names (vendor and product ID); `note` gets
/// a line for every probe step that failed.
pub(crate) fn steelseries_devices(
    skip: &dyn Fn(u16, u16) -> bool,
    note: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let Ok(collections) = hid_devices() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn Device + Send>> = Vec::new();
    for collection in collections.iter().filter(|collection| {
        is_oled_collection(
            collection.vendor_id,
            collection.usage_page,
            collection.usage,
        )
    }) {
        let open = || {
            HidTransport::open(&collection.path)
                .map_err(|error| open_failure(STEELSERIES_VENDOR_ID, collection.product_id, &error))
        };
        let keyboards = find_keyboards_noting(
            collection.product_id,
            open,
            |product_id| skip(STEELSERIES_VENDOR_ID, product_id),
            &mut *note,
        );
        for keyboard in keyboards {
            devices.push(Box::new(keyboard));
        }
    }
    for collection in collections.iter().filter(|collection| {
        is_headset_command_collection(
            collection.vendor_id,
            collection.usage_page,
            collection.usage,
        )
    }) {
        // It lies on another interface (MI_05). Two transmitters of one model
        // are one device for the app, so the first is as good as the other.
        let notify_paths: Vec<&str> = collections
            .iter()
            .filter(|other| {
                other.product_id == collection.product_id
                    && is_headset_notify_collection(other.vendor_id, other.usage_page, other.usage)
            })
            .map(|other| other.path.as_str())
            .take(1)
            .collect();
        let open = || {
            // Windows brings the interfaces of a transmitter one by one.
            // Without MI_05 live battery and link events would never arrive;
            // the next arrival finds both.
            if notify_paths.is_empty() {
                let missing = "its notification interface is not there yet";
                return Err(open_failure(
                    STEELSERIES_VENDOR_ID,
                    collection.product_id,
                    &missing,
                ));
            }
            HidInterfaceTransport::open(&collection.path, &notify_paths)
                .map_err(|error| open_failure(STEELSERIES_VENDOR_ID, collection.product_id, &error))
        };
        let headsets = find_steelseries_headsets_noting(
            collection.product_id,
            open,
            |product_id| skip(STEELSERIES_VENDOR_ID, product_id),
            &mut *note,
        );
        for headset in headsets {
            devices.push(Box::new(headset));
        }
    }
    devices
}

/// Returns the Turtle Beach headsets behind every matching vendor collection,
/// except those `skip` names (vendor and product ID); `note` gets a line for
/// every transmitter that cannot be opened. Nothing is sent to a headset, so
/// one that is switched off is returned too.
pub(crate) fn turtle_beach_devices(
    skip: &dyn Fn(u16, u16) -> bool,
    note: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let Ok(collections) = hid_devices() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn Device + Send>> = Vec::new();
    for collection in collections.iter().filter(|collection| {
        is_control_collection(
            collection.vendor_id,
            collection.usage_page,
            collection.usage,
        )
    }) {
        let open = || {
            HidTransport::open(&collection.path).map_err(|error| {
                open_failure(TURTLE_BEACH_VENDOR_ID, collection.product_id, &error)
            })
        };
        let headsets = find_headsets_noting(
            collection.product_id,
            open,
            |product_id| skip(TURTLE_BEACH_VENDOR_ID, product_id),
            &mut *note,
        );
        for headset in headsets {
            devices.push(Box::new(headset));
        }
    }
    devices
}

/// Returns the Corsair keyboards behind every matching vendor collection,
/// except those `skip` names (vendor and product ID); `note` gets a line for
/// every keyboard that cannot be opened. Nothing is sent to a keyboard.
pub(crate) fn corsair_devices(
    skip: &dyn Fn(u16, u16) -> bool,
    note: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let Ok(collections) = hid_devices() else {
        return Vec::new();
    };
    let mut devices: Vec<Box<dyn Device + Send>> = Vec::new();
    for collection in collections.iter().filter(|collection| {
        is_corsair_control_collection(
            collection.vendor_id,
            collection.usage_page,
            collection.usage,
        )
    }) {
        // It lies on another interface. Two keyboards of one model are one
        // device for the app, so the first is as good as the other.
        let events: Vec<&str> = collections
            .iter()
            .filter(|other| {
                other.product_id == collection.product_id
                    && is_corsair_events_collection(other.vendor_id, other.usage_page, other.usage)
            })
            .map(|other| other.path.as_str())
            .take(1)
            .collect();
        let open = || {
            // Windows brings the interfaces of a keyboard one by one. Without
            // this one its keys would stay dead; the next arrival finds both.
            if events.is_empty() {
                let missing = "its events interface is not there yet";
                return Err(open_failure(
                    CORSAIR_VENDOR_ID,
                    collection.product_id,
                    &missing,
                ));
            }
            HidInterfaceTransport::open(&collection.path, &events)
                .map_err(|error| open_failure(CORSAIR_VENDOR_ID, collection.product_id, &error))
        };
        let keyboards = find_corsair_keyboards_noting(
            collection.product_id,
            open,
            |product_id| skip(CORSAIR_VENDOR_ID, product_id),
            &mut *note,
        );
        for keyboard in keyboards {
            devices.push(Box::new(keyboard));
        }
    }
    devices
}

/// Returns the error for an interface of `vendor_id:product_id` that cannot
/// be opened. It names the vendor and product, not the path: the path holds
/// the Windows instance ID of the unit, and the text may end up in a log.
fn open_failure(vendor_id: u16, product_id: u16, error: &dyn Display) -> Error {
    Error::Transport {
        message: format!("cannot open {vendor_id:04x}:{product_id:04x}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_failure_names_the_product_not_the_path() {
        let error = open_failure(VENDOR_ID, 0xc547, &"access denied");

        let text = error.to_string();
        assert!(text.contains("046d:c547"), "{text}");
        assert!(text.contains("access denied"), "{text}");
        assert!(!text.contains('#'), "{text}");
    }
}
