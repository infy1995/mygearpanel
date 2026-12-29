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
    BluetoothKeyboard, Link, MODELS as SONIX_MODELS, Model as SonixModel,
    RECEIVER_PRODUCT_ID as SONIX_RECEIVER_ID, VENDOR_ID as SONIX_VENDOR_ID,
    find_keyboards_noting as find_sonix_keyboards_noting,
    is_status_collection as is_sonix_status_collection, link_for as sonix_link_for,
    model_for_bluetooth as sonix_model_for_bluetooth,
};
use mygearpanel_steelseries::{
    VENDOR_ID as STEELSERIES_VENDOR_ID, find_headsets_noting as find_steelseries_headsets_noting,
    find_keyboards_noting, is_headset_command_collection, is_headset_notify_collection,
    is_oled_collection,
};
use mygearpanel_turtlebeach::{
    VENDOR_ID as TURTLE_BEACH_VENDOR_ID, find_headsets_noting, is_control_collection,
};
use mygearpanel_win::{
    BluetoothBattery, BluetoothDeviceInfo, HidDeviceInfo, HidInterfaceTransport, HidTransport,
    bluetooth_devices, hid_devices,
};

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
    turtle_beach_headsets(
        &collections,
        |collection| {
            HidTransport::open(&collection.path).map_err(|error| {
                open_failure(TURTLE_BEACH_VENDOR_ID, collection.product_id, &error)
            })
        },
        |product_id| skip(TURTLE_BEACH_VENDOR_ID, product_id, None),
        note,
    )
}

/// Returns the headsets for [`turtle_beach_devices`], each once: one can have several
/// transmitters, and it answers through only one of them.
fn turtle_beach_headsets<T: Transport + Send + 'static>(
    collections: &[HidDeviceInfo],
    open: impl Fn(&HidDeviceInfo) -> Result<T>,
    skip: impl Fn(u16) -> bool,
    note: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let mut devices: Vec<Box<dyn Device + Send>> = Vec::new();
    for collection in collections.iter().filter(|collection| {
        is_control_collection(
            collection.vendor_id,
            collection.usage_page,
            collection.usage,
        )
    }) {
        let is_found = |product_id| {
            let mut found = devices.iter().map(|device| device.info().product_id);
            found.any(|found| found == product_id)
        };
        let headsets = find_headsets_noting(
            collection.product_id,
            || open(collection),
            |product_id| skip(product_id) || is_found(product_id),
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
    let on_bluetooth = match bluetooth_devices(SONIX_VENDOR_ID, SONIX_RECEIVER_ID) {
        Ok((devices, left_out)) => {
            if left_out > 0 {
                note("a keyboard on Bluetooth is not ready yet".to_owned());
            }
            devices
        }
        Err(error) => {
            note(format!("keyboards on Bluetooth cannot be listed: {error}"));
            Vec::new()
        }
    };
    sonix_keyboards(
        &collections,
        &WindowsPorts { on_bluetooth },
        |product_id, connection| skip(SONIX_VENDOR_ID, product_id, Some(connection)),
        note,
        unsupported,
    )
}

/// How [`sonix_keyboards`] reaches the keyboards; the tests have their own.
trait SonixPorts {
    /// The transport on the cable and the receiver.
    type Hid: Transport + Send + 'static;
    /// The transport on Bluetooth.
    type Bluetooth: Transport + Send + 'static;

    /// Asks a receiver for its product name.
    fn read_product(&self, collection: &HidDeviceInfo) -> Option<String>;

    /// Opens the collection that takes requests together with the status collection.
    fn open(&self, requests: &HidDeviceInfo, status: &HidDeviceInfo) -> Result<Self::Hid>;

    /// Returns the names of the keyboards that are connected on Bluetooth.
    fn bluetooth_names(&self) -> Vec<&str>;

    /// Opens the keyboard with this index among [`Self::bluetooth_names`].
    fn open_bluetooth(&self, index: usize) -> Result<Self::Bluetooth>;
}

struct WindowsPorts {
    on_bluetooth: Vec<BluetoothDeviceInfo>,
}

impl SonixPorts for WindowsPorts {
    type Hid = HidInterfaceTransport;
    type Bluetooth = BluetoothBattery;

    fn read_product(&self, collection: &HidDeviceInfo) -> Option<String> {
        collection.read_product()
    }

    fn open(&self, requests: &HidDeviceInfo, status: &HidDeviceInfo) -> Result<Self::Hid> {
        HidInterfaceTransport::open(&requests.path, &[&status.path])
            .map_err(|error| open_failure(SONIX_VENDOR_ID, requests.product_id, &error))
    }

    fn bluetooth_names(&self) -> Vec<&str> {
        let devices = self.on_bluetooth.iter();
        devices.map(|device| device.name.as_str()).collect()
    }

    fn open_bluetooth(&self, index: usize) -> Result<Self::Bluetooth> {
        let device = self.on_bluetooth.get(index).ok_or(Error::Disconnected)?;
        BluetoothBattery::open(device)
            .map_err(|error| open_failure(SONIX_VENDOR_ID, SONIX_RECEIVER_ID, &error))
    }
}

/// Finds the Sonix keyboards among `collections` and on Bluetooth, like
/// [`sonix_devices`].
///
/// The cable comes first: a keyboard that answers there does not answer anywhere
/// else. Then comes Bluetooth: one that is connected there does not answer through
/// its receiver, also when it cannot be opened, so the receiver is left alone.
fn sonix_keyboards<P: SonixPorts>(
    collections: &[HidDeviceInfo],
    ports: &P,
    skip: impl Fn(u16, Connection) -> bool,
    note: &mut dyn FnMut(String),
    unsupported: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let mut keyboards: Vec<Box<dyn Device + Send>> = Vec::new();
    let mut on_bluetooth: Vec<u16> = Vec::new();
    for (link, connection) in [
        (Link::Cable, Connection::Wired),
        (Link::Receiver, Connection::Wireless),
    ] {
        if link == Link::Receiver {
            let answering = answering_ids(&keyboards);
            let skip = |product_id| {
                answering.contains(&product_id) || skip(product_id, Connection::Bluetooth)
            };
            let (models, found) = sonix_on_bluetooth(ports, skip, note, unsupported);
            on_bluetooth = models.iter().map(|model| model.product_id).collect();
            keyboards.extend(found);
        }
        for requests in collections.iter().filter(|collection| {
            sonix_link_for(
                collection.vendor_id,
                collection.product_id,
                collection.usage_page,
                collection.usage,
            ) == Some(link)
        }) {
            let answering = answering_ids(&keyboards);
            let skip = |product_id| {
                answering.contains(&product_id)
                    || on_bluetooth.contains(&product_id)
                    || skip(product_id, connection)
            };
            // Reading the name opens the receiver too, so not when no keyboard
            // behind it is looked for.
            if SONIX_MODELS.iter().all(|model| skip(model.product_id)) {
                continue;
            }
            let product = match link {
                Link::Receiver => ports.read_product(requests),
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
                        && (link == Link::Cable || ports.read_product(other) == product)
                });
                // Windows brings the collections one by one. Without this one the
                // keyboard would never be seen waking; the next look finds both.
                let Some(status) = status else {
                    let missing = "its status collection is not there yet";
                    return Err(open_failure(SONIX_VENDOR_ID, requests.product_id, &missing));
                };
                ports.open(requests, status)
            };
            let found = find_sonix_keyboards_noting(
                link,
                requests.product_id,
                product.as_deref(),
                open,
                skip,
                &mut *note,
                &mut *unsupported,
            );
            keyboards.extend(
                found
                    .into_iter()
                    .map(|keyboard| -> Box<dyn Device + Send> { Box::new(keyboard) }),
            );
        }
    }
    keyboards
}

/// Returns the product IDs of the `keyboards` that answered.
fn answering_ids(keyboards: &[Box<dyn Device + Send>]) -> Vec<u16> {
    keyboards
        .iter()
        .filter(|keyboard| !keyboard.is_waiting())
        .map(|keyboard| keyboard.info().product_id)
        .collect()
}

/// Returns the models that are connected on Bluetooth, and the keyboards of those
/// that `skip` does not name and that could be opened.
fn sonix_on_bluetooth(
    ports: &impl SonixPorts,
    skip: impl Fn(u16) -> bool,
    note: &mut dyn FnMut(String),
    unsupported: &mut dyn FnMut(String),
) -> (Vec<SonixModel>, Vec<Box<dyn Device + Send>>) {
    let mut models = Vec::new();
    let mut keyboards: Vec<Box<dyn Device + Send>> = Vec::new();
    for (index, name) in ports.bluetooth_names().into_iter().enumerate() {
        let Some(model) = sonix_model_for_bluetooth(name) else {
            unsupported(format!(
                "device {SONIX_RECEIVER_ID:04X} is not supported: unknown Bluetooth name {name:?}"
            ));
            continue;
        };
        // Two of one model are one device for the app.
        if models.contains(&model) {
            continue;
        }
        models.push(model);
        if skip(model.product_id) {
            continue;
        }
        match ports.open_bluetooth(index) {
            Ok(transport) => keyboards.push(Box::new(BluetoothKeyboard::new(transport, model))),
            Err(error) => note(format!(
                "probe of {SONIX_RECEIVER_ID:04X} on Bluetooth: open failed: {error}"
            )),
        }
    }
    (models, keyboards)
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

    /// Looks for Turtle Beach headsets behind transmitters with these product IDs, unless the
    /// headset `held` is in use. Returns the product IDs of the headsets and those of the
    /// opened transmitters.
    fn look_for_headsets(transmitters: &[u16], held: Option<u16>) -> (Vec<u16>, Vec<u16>) {
        let collections: Vec<HidDeviceInfo> = transmitters
            .iter()
            .map(|&product_id| HidDeviceInfo {
                vendor_id: TURTLE_BEACH_VENDOR_ID,
                ..collection("headset", product_id, 0xFF13, 1)
            })
            .collect();
        let opened = RefCell::new(Vec::new());
        let headsets = turtle_beach_headsets(
            &collections,
            |collection| {
                opened.borrow_mut().push(collection.product_id);
                Ok(MockTransport::new())
            },
            |product_id| held == Some(product_id),
            &mut |note| panic!("{note}"),
        );
        let ids = headsets.iter().map(|headset| headset.info().product_id);
        (ids.collect(), opened.into_inner())
    }

    #[test]
    fn headset_with_two_transmitters_is_found_once() {
        assert_eq!(
            look_for_headsets(&[0x2288, 0x2287], None),
            (vec![0x2287], vec![0x2288])
        );
    }

    #[test]
    fn transmitters_of_a_headset_in_use_stay_closed() {
        assert_eq!(
            look_for_headsets(&[0x2288, 0x2287], Some(0x2287)),
            (vec![], vec![])
        );
    }

    #[test]
    fn other_devices_of_the_headset_vendor_stay_closed() {
        // 0x2289 is the headset itself.
        assert_eq!(look_for_headsets(&[0x2289, 0x3001], None), (vec![], vec![]));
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
        /// The names of the keyboards that were opened on Bluetooth.
        opened_on_bluetooth: Vec<String>,
        notes: Vec<String>,
        unsupported: Vec<String>,
    }

    /// The keyboards of one look, and what was done with them.
    struct TestPorts<'a> {
        names: &'a [(&'a str, &'a str)],
        cable_answers: bool,
        /// The names on Bluetooth, and whether these can be opened.
        on_bluetooth: &'a [(&'a str, bool)],
        look: RefCell<Look>,
    }

    impl SonixPorts for TestPorts<'_> {
        type Hid = MockTransport;
        type Bluetooth = MockTransport;

        fn read_product(&self, collection: &HidDeviceInfo) -> Option<String> {
            let path = &collection.path;
            self.look.borrow_mut().named.push(path.clone());
            let name = self.names.iter().find(|(start, _)| path.starts_with(start));
            name.map(|&(_, product)| product.to_owned())
        }

        fn open(&self, requests: &HidDeviceInfo, status: &HidDeviceInfo) -> Result<MockTransport> {
            let paths = (requests.path.clone(), status.path.clone());
            self.look.borrow_mut().opened.push(paths);
            if self.cable_answers && requests.product_id == 0x80CC {
                Ok(answering())
            } else {
                Ok(silent())
            }
        }

        fn bluetooth_names(&self) -> Vec<&str> {
            self.on_bluetooth.iter().map(|&(name, _)| name).collect()
        }

        fn open_bluetooth(&self, index: usize) -> Result<MockTransport> {
            let (name, can_open) = self.on_bluetooth[index];
            let mut look = self.look.borrow_mut();
            look.opened_on_bluetooth.push(name.to_owned());
            can_open.then(MockTransport::new).ok_or(Error::Timeout)
        }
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
        look_with_bluetooth(collections, names, cable_answers, &[], skip)
    }

    /// The same, with the names on Bluetooth and whether these can be opened.
    fn look_with_bluetooth(
        collections: &[HidDeviceInfo],
        names: &[(&str, &str)],
        cable_answers: bool,
        on_bluetooth: &[(&str, bool)],
        skip: impl Fn(u16, Connection) -> bool,
    ) -> Look {
        let ports = TestPorts {
            names,
            cable_answers,
            on_bluetooth,
            look: RefCell::default(),
        };
        let mut notes = Vec::new();
        let mut unsupported = Vec::new();
        let keyboards = sonix_keyboards(
            collections,
            &ports,
            skip,
            &mut |line| notes.push(line),
            &mut |line| unsupported.push(line),
        );
        Look {
            found: keyboards
                .iter()
                .map(|keyboard| (keyboard.connection(), keyboard.is_waiting()))
                .collect(),
            notes,
            unsupported,
            ..ports.look.into_inner()
        }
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
    fn receiver_is_left_alone_while_the_keyboard_is_on_bluetooth() {
        let names = [("receiver", RECEIVER_NAME)];
        let look = |can_open, skip: fn(u16, Connection) -> bool| {
            let on_bluetooth = [("ALU104 WL BT1", can_open)];
            look_with_bluetooth(&receiver("receiver"), &names, false, &on_bluetooth, skip)
        };

        let found = look(true, |_, _| false);
        let failed = look(false, |_, _| false);
        let held = look(true, |_, connection| connection == Connection::Bluetooth);

        assert_eq!(found.found, [(Connection::Bluetooth, true)]);
        assert_eq!(found.notes, [""; 0]);
        assert_eq!(failed.found, []);
        assert_eq!(failed.notes.len(), 1, "it is looked for again");
        assert_eq!(held.found, []);
        assert_eq!(held.opened_on_bluetooth, [""; 0]);
        assert_eq!(held.notes, [""; 0]);
        for look in [found, failed, held] {
            assert_eq!(look.named, [""; 0]);
            assert_eq!(look.opened, []);
            assert_eq!(look.unsupported, [""; 0]);
        }
    }

    #[test]
    fn keyboard_that_answers_on_the_cable_is_not_opened_on_bluetooth() {
        let look = look_with_bluetooth(
            &[receiver("receiver"), cable()].concat(),
            &[("receiver", RECEIVER_NAME)],
            true,
            &[("ALU104 WL BT1", true)],
            |_, _| false,
        );

        assert_eq!(look.found, [(Connection::Wired, false)]);
        assert_eq!(look.opened, [pair("cable")]);
        assert_eq!(look.opened_on_bluetooth, [""; 0]);
    }

    #[test]
    fn unknown_name_on_bluetooth_is_not_opened_and_hides_no_receiver() {
        let look = look_with_bluetooth(
            &receiver("receiver"),
            &[("receiver", RECEIVER_NAME)],
            false,
            &[("ALU87 WL BT1", true)],
            |_, _| false,
        );

        assert_eq!(look.found, [(Connection::Wireless, true)]);
        assert_eq!(look.opened_on_bluetooth, [""; 0]);
        assert_eq!(look.unsupported.len(), 1);
        assert_eq!(look.notes.len(), 0);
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
