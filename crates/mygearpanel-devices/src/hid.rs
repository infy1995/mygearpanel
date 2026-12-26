//! Devices behind the HID interfaces Windows lists.

use std::fmt::Display;

use mygearpanel_core::{Connection, Device, Error, Result, Transport};
use mygearpanel_corsair::{
    VENDOR_ID as CORSAIR_VENDOR_ID, find_keyboards_noting as find_corsair_keyboards_noting,
    is_control_collection as is_corsair_control_collection,
    is_events_collection as is_corsair_events_collection,
};
use mygearpanel_logitech::{VENDOR_ID, find_mice_noting, is_hidpp_long_collection};
use mygearpanel_sonix::{
    Link, MODELS as SONIX_MODELS, SonixKeyboard, VENDOR_ID as SONIX_VENDOR_ID,
    find_keyboards_noting as find_sonix_keyboards_noting,
    is_status_collection as is_sonix_status_collection, link_for as sonix_link_for,
};
use mygearpanel_steelseries::{
    VENDOR_ID as STEELSERIES_VENDOR_ID, find_headsets_noting as find_steelseries_headsets_noting,
    find_keyboards_noting, is_headset_command_collection, is_headset_notify_collection,
    is_oled_collection,
};
use mygearpanel_turtlebeach::{
    VENDOR_ID as TURTLE_BEACH_VENDOR_ID, find_headsets_noting, is_control_collection,
};
use mygearpanel_win::{HidDeviceInfo, HidInterfaceTransport, HidTransport, hid_devices};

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
    skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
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
            |product_id| skip(VENDOR_ID, product_id, None),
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
    skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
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
            |product_id| skip(STEELSERIES_VENDOR_ID, product_id, None),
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
            |product_id| skip(STEELSERIES_VENDOR_ID, product_id, None),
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
    skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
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
            |product_id| skip(TURTLE_BEACH_VENDOR_ID, product_id, None),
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
    skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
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
            |product_id| skip(CORSAIR_VENDOR_ID, product_id, None),
            &mut *note,
        );
        for keyboard in keyboards {
            devices.push(Box::new(keyboard));
        }
    }
    devices
}

/// Returns the Sonix keyboards on a cable or behind a known receiver, except
/// those `skip` names (vendor and product ID); `note` gets a line for every
/// probe step that failed and `unsupported` one for every receiver or
/// keyboard that is not known.
pub(crate) fn sonix_devices(
    skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
    note: &mut dyn FnMut(String),
    unsupported: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let Ok(collections) = hid_devices() else {
        return Vec::new();
    };
    let open = |requests: &HidDeviceInfo, status: &HidDeviceInfo| {
        HidInterfaceTransport::open(&requests.path, &[&status.path])
            .map_err(|error| open_failure(SONIX_VENDOR_ID, requests.product_id, &error))
    };
    sonix_keyboards(
        &collections,
        HidDeviceInfo::read_product,
        open,
        |product_id, connection| skip(SONIX_VENDOR_ID, product_id, Some(connection)),
        note,
        unsupported,
    )
    .into_iter()
    .map(|keyboard| -> Box<dyn Device + Send> { Box::new(keyboard) })
    .collect()
}

/// Finds the Sonix keyboards among `collections`, like [`sonix_devices`].
///
/// `read_product` asks a receiver for its product name, and `open` opens the
/// collection that takes requests together with the status collection. The cable
/// comes first: a keyboard that answers there does not answer through its
/// receiver, so the receiver is left alone then.
fn sonix_keyboards<T: Transport>(
    collections: &[HidDeviceInfo],
    read_product: impl Fn(&HidDeviceInfo) -> Option<String>,
    open: impl Fn(&HidDeviceInfo, &HidDeviceInfo) -> Result<T>,
    skip: impl Fn(u16, Connection) -> bool,
    note: &mut dyn FnMut(String),
    unsupported: &mut dyn FnMut(String),
) -> Vec<SonixKeyboard<T>> {
    let mut keyboards: Vec<SonixKeyboard<T>> = Vec::new();
    for (link, connection) in [
        (Link::Cable, Connection::Wired),
        (Link::Receiver, Connection::Wireless),
    ] {
        for requests in collections.iter().filter(|collection| {
            sonix_link_for(
                collection.vendor_id,
                collection.product_id,
                collection.usage_page,
                collection.usage,
            ) == Some(link)
        }) {
            let answering: Vec<u16> = keyboards
                .iter()
                .filter(|keyboard| !keyboard.is_waiting())
                .map(|keyboard| keyboard.info().product_id)
                .collect();
            let skip = |product_id| answering.contains(&product_id) || skip(product_id, connection);
            // Reading the name opens the receiver too, so not when no keyboard
            // behind it is looked for.
            if SONIX_MODELS.iter().all(|model| skip(model.product_id)) {
                continue;
            }
            let product = match link {
                Link::Receiver => read_product(requests),
                Link::Cable => None,
            };
            let open = || {
                // Nothing tells which status collection belongs to which of two
                // receivers with one name. Both get the first, so the keyboard
                // behind the second is not seen waking. Two such keyboards are one
                // device for the app anyway.
                let status = collections.iter().find(|other| {
                    other.product_id == requests.product_id
                        && is_sonix_status_collection(
                            other.vendor_id,
                            other.usage_page,
                            other.usage,
                        )
                        && (link == Link::Cable || read_product(other) == product)
                });
                // Windows brings the collections one by one. Without this one the
                // keyboard would never be seen waking; the next look finds both.
                let Some(status) = status else {
                    let missing = "its status collection is not there yet";
                    return Err(open_failure(SONIX_VENDOR_ID, requests.product_id, &missing));
                };
                open(requests, status)
            };
            keyboards.extend(find_sonix_keyboards_noting(
                link,
                requests.product_id,
                product.as_deref(),
                open,
                skip,
                &mut *note,
                &mut *unsupported,
            ));
        }
    }
    keyboards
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
    use std::cell::RefCell;

    use mygearpanel_core::MockTransport;

    use super::*;

    const RECEIVER_NAME: &str = "ALU104 Onionite WH 2.4G";

    /// Returns a collection of the vendor with `path`, which the tests name it by.
    fn collection(path: &str, product_id: u16, usage_page: u16, usage: u16) -> HidDeviceInfo {
        HidDeviceInfo {
            path: path.to_owned(),
            vendor_id: SONIX_VENDOR_ID,
            product_id,
            usage_page,
            usage,
        }
    }

    /// Returns the collections of a keyboard on the cable.
    fn cable() -> Vec<HidDeviceInfo> {
        vec![
            collection("cable keys", 0x80CC, 0x01, 0x06),
            collection("cable status", 0x80CC, 0xFFFF, 0x01),
            collection("cable requests", 0x80CC, 0xFF68, 0x61),
        ]
    }

    /// Returns the collections of a receiver; their paths start with `name`.
    fn receiver(name: &str) -> Vec<HidDeviceInfo> {
        [
            ("keys", 0x01, 0x06),
            ("mouse", 0x01, 0x02),
            ("other", 0xFF59, 0x61),
            ("status", 0xFFFF, 0x01),
            ("requests", 0xFF60, 0x61),
        ]
        .map(|(part, usage_page, usage)| {
            collection(&format!("{name} {part}"), 0xFEFE, usage_page, usage)
        })
        .into()
    }

    /// Returns a transport on which nothing answers.
    fn silent() -> MockTransport {
        let mut transport = MockTransport::new();
        transport.push_timeout();
        transport.push_timeout();
        transport
    }

    /// Returns a transport on the cable whose keyboard answers.
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info,
    // cable; only the bytes that the driver reads
    fn answering() -> MockTransport {
        let mut reply = [0; 65];
        reply[..8].copy_from_slice(&[0x00, 0x55, 0x10, 0x30, 0x00, 0x00, 0x00, 0x01]);
        reply[9 + 6..9 + 8].copy_from_slice(&0x80CC_u16.to_le_bytes());
        reply[9 + 17] = 0x1F;
        let mut transport = MockTransport::new();
        transport.push_timeout();
        transport.push_response(reply);
        transport
    }

    /// What one look for Sonix keyboards gave.
    #[derive(Default)]
    struct Look {
        /// The connection of every keyboard, and whether it is waiting.
        found: Vec<(Connection, bool)>,
        /// The paths whose product name was read.
        named: Vec<String>,
        /// The paths that were opened together.
        opened: Vec<(String, String)>,
        notes: Vec<String>,
        unsupported: Vec<String>,
    }

    /// Looks for Sonix keyboards among `collections`. A receiver has the
    /// product name of the pair in `names` that its paths start with, and only a
    /// keyboard on the cable answers, if `cable_answers`.
    fn look(
        collections: &[HidDeviceInfo],
        names: &[(&str, &str)],
        cable_answers: bool,
        skip: impl Fn(u16, Connection) -> bool,
    ) -> Look {
        let asked_paths = RefCell::new(Vec::new());
        let opened_paths = RefCell::new(Vec::new());
        let mut look = Look::default();
        let keyboards = sonix_keyboards(
            collections,
            |collection| {
                let path = &collection.path;
                asked_paths.borrow_mut().push(path.clone());
                let name = names.iter().find(|(start, _)| path.starts_with(start));
                name.map(|&(_, product)| product.to_owned())
            },
            |requests, status| {
                let paths = (requests.path.clone(), status.path.clone());
                opened_paths.borrow_mut().push(paths);
                if cable_answers && requests.product_id == 0x80CC {
                    Ok(answering())
                } else {
                    Ok(silent())
                }
            },
            skip,
            &mut |line| look.notes.push(line),
            &mut |line| look.unsupported.push(line),
        );
        look.found = keyboards
            .iter()
            .map(|keyboard| (keyboard.connection(), keyboard.is_waiting()))
            .collect();
        look.named = asked_paths.into_inner();
        look.opened = opened_paths.into_inner();
        look
    }

    /// Returns the paths of the two collections that start with `name`.
    fn pair(name: &str) -> (String, String) {
        (format!("{name} requests"), format!("{name} status"))
    }

    #[test]
    fn receiver_is_not_asked_when_the_keyboard_is_on_the_cable() {
        let collections = [receiver("receiver"), cable()].concat();

        let look = look(
            &collections,
            &[("receiver", RECEIVER_NAME)],
            true,
            |_, _| false,
        );

        assert_eq!(look.found, [(Connection::Wired, false)]);
        assert_eq!(look.opened, [pair("cable")]);
        assert_eq!(look.named, [""; 0]);
        assert_eq!(look.notes, [""; 0]);
    }

    #[test]
    fn receiver_is_asked_when_the_cable_does_not_answer() {
        let collections = [receiver("receiver"), cable()].concat();

        let look = look(
            &collections,
            &[("receiver", RECEIVER_NAME)],
            false,
            |_, _| false,
        );

        assert_eq!(look.found, [(Connection::Wireless, true)]);
        assert_eq!(look.opened, [pair("cable"), pair("receiver")]);
        assert_eq!(look.notes, ["probe of 80CC: connect timed out"]);
    }

    #[test]
    fn missing_status_collection_is_an_open_error() {
        for (mut collections, product_id) in [(receiver("receiver"), "FEFE"), (cable(), "80CC")] {
            collections.retain(|collection| collection.usage_page != 0xFFFF);

            let look = look(
                &collections,
                &[("receiver", RECEIVER_NAME)],
                true,
                |_, _| false,
            );

            assert_eq!(look.found, []);
            assert_eq!(look.opened, []);
            assert_eq!(look.notes.len(), 1);
            let start = format!("probe of {product_id}: open failed");
            assert!(look.notes[0].starts_with(&start), "{}", look.notes[0]);
            assert_eq!(look.unsupported, [""; 0]);
        }
    }

    #[test]
    fn status_collection_of_another_receiver_is_not_taken() {
        let names = [("foreign", "2.4G Wireless Device"), ("own", RECEIVER_NAME)];
        let mut collections = [receiver("foreign"), receiver("own")].concat();

        let both = look(&collections, &names, false, |_, _| false);
        collections.retain(|collection| collection.path != "own status");
        let missing = look(&collections, &names, false, |_, _| false);

        assert_eq!(both.found, [(Connection::Wireless, true)]);
        assert_eq!(both.opened, [pair("own")]);
        assert_eq!(both.unsupported.len(), 1);
        assert_eq!(missing.found, []);
        assert_eq!(missing.opened, []);
        assert_eq!(missing.notes.len(), 1);
    }

    #[test]
    fn status_collection_of_a_receiver_of_another_color_is_not_taken() {
        let names = [
            ("dark", "ALU104 Onionite Dark 2.4G"),
            ("white", RECEIVER_NAME),
        ];
        let mut collections = [receiver("dark"), receiver("white")].concat();

        let both = look(&collections, &names, false, |_, _| false);
        collections.retain(|collection| collection.path != "white status");
        let missing = look(&collections, &names, false, |_, _| false);

        assert_eq!(both.opened, [pair("dark"), pair("white")]);
        assert_eq!(missing.opened, [pair("dark")]);
        assert_eq!(missing.notes.len(), 1);
    }

    #[test]
    fn receiver_that_is_not_known_is_not_opened() {
        for names in [&[("receiver", "2.4G Wireless Device")][..], &[]] {
            let look = look(&receiver("receiver"), names, false, |_, _| false);

            assert_eq!(look.found, []);
            assert_eq!(look.named, ["receiver requests"]);
            assert_eq!(look.opened, []);
            assert_eq!(look.notes, [""; 0]);
            assert_eq!(look.unsupported.len(), 1);
        }
    }

    #[test]
    fn skipped_keyboard_is_not_opened_and_its_receiver_not_named() {
        let collections = [receiver("receiver"), cable()].concat();

        let look = look(
            &collections,
            &[("receiver", RECEIVER_NAME)],
            true,
            |id, _| id == 0x80CC,
        );

        assert_eq!(look.found, []);
        assert_eq!(look.named, [""; 0]);
        assert_eq!(look.opened, []);
        assert_eq!(look.unsupported, [""; 0]);
    }

    #[test]
    fn keyboard_held_on_its_receiver_is_looked_for_on_its_cable_only() {
        let names = [("receiver", RECEIVER_NAME)];
        let held = |id, connection| id == 0x80CC && connection == Connection::Wireless;

        let moved = look(
            &[receiver("receiver"), cable()].concat(),
            &names,
            false,
            held,
        );
        let still_there = look(&receiver("receiver"), &names, false, held);

        assert_eq!(moved.opened, [pair("cable")]);
        assert_eq!(moved.named, [""; 0]);
        assert_eq!(moved.notes.len(), 1, "it is looked for again");
        assert_eq!(still_there.opened, []);
        assert_eq!(still_there.named, [""; 0]);
    }

    #[test]
    fn other_products_and_vendors_are_not_named_or_opened() {
        // Every product ID of the vendor but those of the keyboard and its
        // receiver, so also those it has while its firmware is updated.
        let mut collections = Vec::new();
        for product_id in (0..=u16::MAX).filter(|id| ![0x80CC, 0xFEFE].contains(id)) {
            for (usage_page, usage) in [(0xFF60, 0x61), (0xFF68, 0x61), (0xFFFF, 0x01)] {
                collections.push(collection("receiver", product_id, usage_page, usage));
            }
        }
        for mut foreign in [receiver("receiver"), cable()].concat() {
            foreign.vendor_id = VENDOR_ID;
            collections.push(foreign);
        }

        let look = look(
            &collections,
            &[("receiver", RECEIVER_NAME)],
            true,
            |_, _| false,
        );

        assert_eq!(look.found, []);
        assert_eq!(look.named, [""; 0]);
        assert_eq!(look.opened, []);
        assert_eq!(look.notes, [""; 0]);
        assert_eq!(look.unsupported, [""; 0]);
    }

    #[test]
    fn open_failure_names_the_product_not_the_path() {
        let error = open_failure(VENDOR_ID, 0xc547, &"access denied");

        let text = error.to_string();
        assert!(text.contains("046d:c547"), "{text}");
        assert!(text.contains("access denied"), "{text}");
        assert!(!text.contains('#'), "{text}");
    }
}
