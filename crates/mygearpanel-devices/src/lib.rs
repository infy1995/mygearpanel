//! Finding the connected devices MyGearPanel supports.
//!
//! Every frontend asks this crate, so all of them show the same list. It is
//! the one crate that knows every driver: it lists the HID interfaces and
//! asks the driver of each vendor which devices answer behind them.

#![forbid(unsafe_code)]

use mygearpanel_core::{Connection, Device, PollingRate};
/// The drawing of the Corsair K100 RGB, for the sample devices.
pub use mygearpanel_corsair::K100_LAYOUT;
/// Executable names of Corsair iCUE processes.
#[cfg(windows)]
pub use mygearpanel_corsair::VENDOR_APP_PROCESSES as CORSAIR_APP_PROCESSES;
/// The USB vendor ID of Corsair.
#[cfg(windows)]
pub use mygearpanel_corsair::VENDOR_ID as CORSAIR_VENDOR_ID;
/// Executable names of Logitech G HUB processes.
#[cfg(windows)]
pub use mygearpanel_logitech::VENDOR_APP_PROCESSES as LOGITECH_APP_PROCESSES;
/// The USB vendor ID of Logitech.
#[cfg(windows)]
pub use mygearpanel_logitech::VENDOR_ID as LOGITECH_VENDOR_ID;
/// The USB vendor ID of Sonix.
#[cfg(windows)]
pub use mygearpanel_sonix::VENDOR_ID as SONIX_VENDOR_ID;
/// The drawing of the Dark Project ALU104 Onionite and the light that it stores,
/// for the sample devices.
pub use mygearpanel_sonix::{ALU104_LAYOUT, ONIONITE_LIGHT};
/// The drawing of the SteelSeries Apex Pro, for the sample devices.
pub use mygearpanel_steelseries::APEX_PRO_LAYOUT;
/// Executable names of SteelSeries GG processes.
#[cfg(windows)]
pub use mygearpanel_steelseries::VENDOR_APP_PROCESSES as STEELSERIES_APP_PROCESSES;
/// The USB vendor ID of SteelSeries.
#[cfg(windows)]
pub use mygearpanel_steelseries::VENDOR_ID as STEELSERIES_VENDOR_ID;
/// Executable names of the Turtle Beach Swarm II processes.
#[cfg(windows)]
pub use mygearpanel_turtlebeach::VENDOR_APP_PROCESSES as TURTLE_BEACH_APP_PROCESSES;
/// The USB vendor ID of Turtle Beach.
#[cfg(windows)]
pub use mygearpanel_turtlebeach::VENDOR_ID as TURTLE_BEACH_VENDOR_ID;

/// Every USB vendor ID whose devices MyGearPanel discovers.
#[cfg(windows)]
pub const SUPPORTED_VENDOR_IDS: &[u16] = &[
    LOGITECH_VENDOR_ID,
    STEELSERIES_VENDOR_ID,
    TURTLE_BEACH_VENDOR_ID,
    CORSAIR_VENDOR_ID,
    SONIX_VENDOR_ID,
];

/// Every vendor ID whose devices MyGearPanel also discovers on Bluetooth LE.
#[cfg(windows)]
pub const BLUETOOTH_VENDOR_IDS: &[u16] = &[SONIX_VENDOR_ID];

#[cfg(windows)]
mod hid;

/// Returns for how many hours a full battery of a model lasts at `rate`
/// (`None` for a device without polling rates), as a test or the maker
/// says, or `None` if nobody does.
#[must_use]
pub fn rated_battery_hours(
    vendor_id: u16,
    product_id: u16,
    rate: Option<PollingRate>,
) -> Option<u32> {
    match vendor_id {
        mygearpanel_logitech::VENDOR_ID => {
            let mut models = mygearpanel_logitech::MODELS.iter();
            let model = models.find(|model| model.product_id() == product_id)?;
            let mut hours = model.battery_hours.iter();
            hours
                .find(|(measured, _)| Some(*measured) == rate)
                .map(|(_, hours)| *hours)
        }
        mygearpanel_steelseries::VENDOR_ID => {
            mygearpanel_steelseries::model_for(product_id)?.battery_hours
        }
        mygearpanel_turtlebeach::VENDOR_ID => {
            mygearpanel_turtlebeach::model_for(product_id)?.battery_hours
        }
        _ => None,
    }
}

/// Returns every supported device that is connected and answers.
///
/// A device that is asleep, out of range or does not answer is left out,
/// except a headset: its transmitter is found, and nothing is sent to it.
/// When the same model is reachable over a cable and through a receiver,
/// only the cable is listed (a design decision: it is the direct link). On
/// systems other than Windows the list is empty.
#[must_use]
pub fn connected_devices() -> Vec<Box<dyn Device + Send>> {
    connected_devices_except(&|_, _| false)
}

/// Returns every supported device that is connected and answers, like
/// [`connected_devices`], except those `skip` names by vendor and product
/// ID (the ID of [`DeviceInfo`](mygearpanel_core::DeviceInfo)).
///
/// A skipped device gets no second handle and no second connect: it is
/// left out before anything is sent to it. A program that already talks
/// to a device skips it when it looks for others.
#[must_use]
pub fn connected_devices_except(skip: &dyn Fn(u16, u16) -> bool) -> Vec<Box<dyn Device + Send>> {
    let skip = |vendor_id, product_id, _| skip(vendor_id, product_id);
    without_waiting(connected_devices_noting(&skip, &mut |_| {}, &mut |_| {}))
}

/// Returns every supported device that is connected, except those `skip`
/// names, like [`connected_devices_except`], and calls `note` with one line
/// for every probe step that failed.
///
/// `skip` also gets the connection on which the device would be asked, or `None`
/// where that is not known before it answers. Only the driver of a keyboard that is
/// listed on its cable just while it uses it tells one: such a cable is worth a look
/// although the keyboard seems to be connected through its receiver.
///
/// It also returns the devices that are asleep behind a receiver
/// ([`Device::is_waiting`]): they hold the receiver open and tell when to
/// look again, which only a program that keeps running can use. A failed
/// step (a timeout, an error reply) may have left a device out, so such a
/// program can also look again later. `unsupported` gets one line for every
/// device that answered but cannot work with its driver, and for every receiver
/// that is asked nothing because its product name is not known or could not be
/// read, and why. That is no failure, so it is no reason to look again.
#[must_use]
pub fn connected_devices_noting(
    skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
    note: &mut dyn FnMut(String),
    unsupported: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    prefer_cable(found_devices(skip, note, unsupported))
}

/// Leaves out devices that are asleep ([`Device::is_waiting`]).
fn without_waiting(devices: Vec<Box<dyn Device + Send>>) -> Vec<Box<dyn Device + Send>> {
    devices
        .into_iter()
        .filter(|device| !device.is_waiting())
        .collect()
}

/// Keeps one device per vendor and product ID: the one on a cable when there is one,
/// then the one on Bluetooth. On these it is a device of its own, while a receiver
/// is there without it too.
fn prefer_cable(devices: Vec<Box<dyn Device + Send>>) -> Vec<Box<dyn Device + Send>> {
    let ids = |device: &(dyn Device + Send)| (device.info().vendor_id, device.info().product_id);
    let rank = |connection| match connection {
        Connection::Wired => 0,
        Connection::Bluetooth => 1,
        Connection::Wireless => 2,
    };
    let found: Vec<((u16, u16), i32)> = devices
        .iter()
        .map(|device| (ids(device.as_ref()), rank(device.connection())))
        .collect();
    devices
        .into_iter()
        .filter(|device| {
            let own = (ids(device.as_ref()), rank(device.connection()));
            !found
                .iter()
                .any(|&(other, better)| other == own.0 && better < own.1)
        })
        .collect()
}

/// Asks every driver for its devices, except those `skip` names; `note`
/// gets a line for every probe step that failed and `unsupported` one for
/// every device that cannot work with its driver.
#[cfg(windows)]
fn found_devices(
    skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
    note: &mut dyn FnMut(String),
    unsupported: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    let mut devices = hid::logitech_devices(skip, note, unsupported);
    devices.extend(hid::steelseries_devices(skip, note));
    devices.extend(hid::turtle_beach_devices(skip, note));
    devices.extend(hid::corsair_devices(skip, note));
    devices.extend(hid::sonix_devices(skip, note, unsupported));
    devices
}

/// Finds nothing: only Windows is supported for now.
#[cfg(not(windows))]
fn found_devices(
    _skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
    _note: &mut dyn FnMut(String),
    _unsupported: &mut dyn FnMut(String),
) -> Vec<Box<dyn Device + Send>> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use mygearpanel_core::{
        Battery, Capabilities, DeviceEvent, DeviceInfo, DeviceKind, Setting, SettingKind,
    };

    use super::*;

    /// A device that only has an identity and a connection.
    struct FakeDevice {
        info: DeviceInfo,
        connection: Connection,
        waiting: bool,
    }

    impl FakeDevice {
        fn boxed(product_id: u16, connection: Connection) -> Box<dyn Device + Send> {
            Box::new(Self::new(product_id, connection))
        }

        fn new(product_id: u16, connection: Connection) -> Self {
            Self {
                info: DeviceInfo {
                    vendor_id: 0x046D,
                    product_id,
                    name: format!("{product_id:04x}"),
                    kind: DeviceKind::Mouse,
                },
                connection,
                waiting: false,
            }
        }
    }

    impl Device for FakeDevice {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            Err(mygearpanel_core::Error::UnsupportedSetting(setting.kind()))
        }

        fn connection(&self) -> Connection {
            self.connection
        }

        fn is_waiting(&self) -> bool {
            self.waiting
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Err(mygearpanel_core::Error::Disconnected)
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            Err(mygearpanel_core::Error::UnsupportedSetting(kind))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    fn summary(devices: &[Box<dyn Device + Send>]) -> Vec<(u16, Connection)> {
        devices
            .iter()
            .map(|device| (device.info().product_id, device.connection()))
            .collect()
    }

    #[test]
    fn prefer_cable_same_model_on_both_keeps_only_the_cable() {
        let devices = vec![
            FakeDevice::boxed(0x40A9, Connection::Wireless),
            FakeDevice::boxed(0x40A9, Connection::Wired),
        ];

        let kept = prefer_cable(devices);

        assert_eq!(summary(&kept), [(0x40A9, Connection::Wired)]);
    }

    #[test]
    fn prefer_cable_puts_bluetooth_before_the_receiver() {
        let all = [
            Connection::Wireless,
            Connection::Bluetooth,
            Connection::Wired,
        ];
        for (connections, wanted) in [
            (&all[..], Connection::Wired),
            (&all[..2], Connection::Bluetooth),
            (&all[1..], Connection::Wired),
        ] {
            let found = connections.iter();
            let devices = found.map(|&on| FakeDevice::boxed(0x80CC, on)).collect();

            assert_eq!(summary(&prefer_cable(devices)), [(0x80CC, wanted)]);
        }
    }

    #[test]
    fn prefer_cable_beats_a_waiting_receiver() {
        let mut asleep = FakeDevice::new(0x80CC, Connection::Wireless);
        asleep.waiting = true;
        let devices: Vec<Box<dyn Device + Send>> = vec![
            Box::new(asleep),
            FakeDevice::boxed(0x80CC, Connection::Wired),
        ];

        let kept = prefer_cable(devices);

        assert_eq!(summary(&kept), [(0x80CC, Connection::Wired)]);
    }

    #[test]
    fn prefer_cable_different_models_keeps_all_in_order() {
        let devices = vec![
            FakeDevice::boxed(0x40A9, Connection::Wireless),
            FakeDevice::boxed(0xC0FF, Connection::Wired),
        ];

        let kept = prefer_cable(devices);

        assert_eq!(
            summary(&kept),
            [(0x40A9, Connection::Wireless), (0xC0FF, Connection::Wired)]
        );
    }

    #[test]
    fn without_waiting_keeps_only_devices_that_answer() {
        let mut asleep = FakeDevice::new(0x4099, Connection::Wireless);
        asleep.waiting = true;
        let devices: Vec<Box<dyn Device + Send>> = vec![
            Box::new(asleep),
            FakeDevice::boxed(0x40A9, Connection::Wireless),
        ];

        let kept = without_waiting(devices);

        assert_eq!(summary(&kept), [(0x40A9, Connection::Wireless)]);
    }

    #[test]
    fn prefer_cable_only_wireless_keeps_it() {
        let devices = vec![FakeDevice::boxed(0x40A9, Connection::Wireless)];

        let kept = prefer_cable(devices);

        assert_eq!(summary(&kept), [(0x40A9, Connection::Wireless)]);
    }

    #[test]
    fn rated_battery_hours_returns_steelseries_headset_hours() {
        assert_eq!(rated_battery_hours(0x1038, 0x22A1, None), Some(38));
        assert_eq!(rated_battery_hours(0x1038, 0x1610, None), None);
    }
}
