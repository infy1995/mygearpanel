//! The battery of a keyboard on Bluetooth LE, as it reports it on its own.
//!
//! Such a keyboard has no HID collection of its maker, only the standard ones
//! that Windows types with, and the standard battery service. Windows has asked it
//! to report its level already, so [`BluetoothBattery`] only listens: nothing is
//! written to the keyboard, and nothing is read from it.
//!
//! The Bluetooth address of a device tells one unit from another, and it is in
//! every path here. So no path and no address is shown by [`std::fmt::Debug`], by
//! an error or by a public function.

use std::ffi::c_void;
use std::fmt;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mygearpanel_core::{Transport, WaitHandle};
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_GATT_FLAG_NONE, BLUETOOTH_GATT_VALUE_CHANGED_EVENT,
    BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION, BTH_LE_GATT_CHARACTERISTIC,
    BTH_LE_GATT_EVENT_TYPE, BluetoothGATTGetCharacteristics, BluetoothGATTRegisterEvent,
    BluetoothGATTUnregisterEvent, CharacteristicValueChangedEvent,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DRP_FRIENDLYNAME, CM_Get_DevNode_Registry_PropertyW, CM_Get_Device_Interface_PropertyW,
    CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_NOTIFY_ACTION,
    CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL, CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL,
    CM_NOTIFY_EVENT_DATA, CM_Unregister_Notification, HCMNOTIFICATION,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows::Win32::Foundation::{ERROR_NOT_FOUND, ERROR_SUCCESS, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::core::{GUID, PCWSTR};

use crate::Error;
use crate::arrivals::{Registration, interface_link, register_for_hid};
use crate::hid::{HID_CLASS, check_configret, interface_paths, open_path};
use crate::wake::{WakeEvent, wait_for_any};
use crate::window::size_of_u32;

/// The standard battery service; also the device interface class of all of them.
static BATTERY_SERVICE: GUID = GUID::from_u128(0x0000_180F_0000_1000_8000_0080_5F9B_34FB);

/// The characteristic of the battery service that holds the level in percent.
const BATTERY_LEVEL: u16 = 0x2A19;

/// How the paths of the HID collections of a Bluetooth LE device begin: with the
/// standard HID service.
const HID_SERVICE: &str = "{00001812-";

/// The digits of a Bluetooth address.
const ADDRESS_DIGITS: usize = 12;

/// How long the list of Windows may still name a collection that was reported as
/// removed.
const LIST_IS_LATE_FOR: Duration = Duration::from_secs(3);

/// The longest name or instance ID that is read, in UTF-16 units.
const TEXT_UNITS: usize = 256;

/// [`Context::level`] while no level waits to be read.
const NO_LEVEL: u16 = u16::MAX;

/// A device on Bluetooth LE that is connected now and has a battery service.
#[derive(Clone, PartialEq, Eq)]
pub struct BluetoothDeviceInfo {
    /// The name it gives itself.
    pub name: String,
    address: String,
    battery_path: String,
}

impl fmt::Debug for BluetoothDeviceInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BluetoothDeviceInfo")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Lists the devices with these IDs that are connected on Bluetooth LE now and
/// have a battery service. One that is only paired is not among them: Windows
/// takes its HID collections away.
///
/// Also returns how many are left out, because their battery service or their name is
/// not there yet, or because they may just have left: look again soon.
///
/// # Errors
///
/// Returns [`Error::Windows`] if Windows cannot list its interfaces.
pub fn bluetooth_devices(
    vendor_id: u16,
    product_id: u16,
) -> Result<(Vec<BluetoothDeviceInfo>, usize), Error> {
    let paths = interface_paths(&HID_CLASS)?;
    let mut addresses: Vec<String> = paths
        .iter()
        .filter_map(|path| hid_address(path, vendor_id, product_id))
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    if addresses.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let batteries = interface_paths(&BATTERY_SERVICE)?;
    let connected = addresses.len();
    let devices: Vec<BluetoothDeviceInfo> = addresses
        .into_iter()
        .filter_map(|address| {
            let battery_path = batteries
                .iter()
                .find(|path| path.to_ascii_lowercase().contains(&address))?
                .clone();
            if is_leaving(&paths, &address) {
                return None;
            }
            Some(BluetoothDeviceInfo {
                name: device_name(&battery_path).filter(|name| !holds(name, &address))?,
                address,
                battery_path,
            })
        })
        .collect();
    let left_out = connected - devices.len();
    Ok((devices, left_out))
}

/// Returns the address, in lower case, of the Bluetooth LE device whose HID
/// collection has `path`; `None` if it is another device or not on Bluetooth LE.
///
/// The path looks like
/// `\\?\HID#{00001812-...}_Dev_VID&010c45_PID&fefe_REV&0138_<address>&Col01#...`.
/// The two digits before the vendor ID tell who gave it, Bluetooth SIG (`01`) or
/// USB (`02`).
fn hid_address(path: &str, vendor_id: u16, product_id: u16) -> Option<String> {
    let path = path.to_ascii_lowercase();
    let (_, ids) = path.split_once(HID_SERVICE)?;
    let has_vendor = ["01", "02"]
        .iter()
        .any(|source| ids.contains(&format!("_vid&{source}{vendor_id:04x}_")));
    if !has_vendor || !ids.contains(&format!("_pid&{product_id:04x}_")) {
        return None;
    }
    let (_, revision) = ids.split_once("_rev&")?;
    let (_, rest) = revision.split_once('_')?;
    let address = rest.get(..ADDRESS_DIGITS)?;
    address
        .bytes()
        .all(|digit| digit.is_ascii_hexdigit())
        .then(|| address.to_owned())
}

/// Tells whether `name` holds `address`: until it knows the real name of a device,
/// Windows makes one up from the address.
fn holds(name: &str, address: &str) -> bool {
    let digits: String = name
        .chars()
        .filter(char::is_ascii_hexdigit)
        .map(|digit| digit.to_ascii_lowercase())
        .collect();
    digits.contains(address)
}

/// Tells whether every HID collection of the device with `address` among `paths` was
/// removed lately.
fn is_leaving(paths: &[String], address: &str) -> bool {
    let removed = removed_lately(address);
    !paths.iter().map(|path| collection(path)).any(|path| {
        path.contains(HID_SERVICE) && path.contains(address) && !removed.contains(&path)
    })
}

/// Returns the name of the device that the service at `path` belongs to: its node
/// is the parent of the node of the service.
fn device_name(path: &str) -> Option<String> {
    let path = wide(path);
    let mut kind = DEVPROPTYPE::default();
    let mut id = [0_u16; TEXT_UNITS];
    let mut size = size_of_u32::<[u16; TEXT_UNITS]>();
    // SAFETY: `path` is null-terminated and outlives the call; the rest are live
    // locals, and `size` is the size of `id` in bytes.
    let result = unsafe {
        CM_Get_Device_Interface_PropertyW(
            PCWSTR(path.as_ptr()),
            &DEVPKEY_Device_InstanceId,
            &raw mut kind,
            Some(id.as_mut_ptr().cast::<u8>()),
            &raw mut size,
            0,
        )
    };
    check_configret(result).ok()?;
    // Windows ends the ID with a zero; this one is for a text that fills it all.
    id[TEXT_UNITS - 1] = 0;
    let mut service = 0_u32;
    // SAFETY: `id` is null-terminated and `service` a live local.
    let result = unsafe {
        CM_Locate_DevNodeW(
            &raw mut service,
            PCWSTR(id.as_ptr()),
            CM_LOCATE_DEVNODE_NORMAL,
        )
    };
    check_configret(result).ok()?;
    let mut device = 0_u32;
    // SAFETY: `device` is a live local; `service` was just located.
    check_configret(unsafe { CM_Get_Parent(&raw mut device, service, 0) }).ok()?;
    let mut name = [0_u16; TEXT_UNITS];
    let mut size = size_of_u32::<[u16; TEXT_UNITS]>();
    // SAFETY: `name` and `size` are live locals, `size` is the size of `name`.
    let result = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            device,
            CM_DRP_FRIENDLYNAME,
            None,
            Some(name.as_mut_ptr().cast::<c_void>()),
            &raw mut size,
            0,
        )
    };
    check_configret(result).ok()?;
    let end = name.iter().position(|&unit| unit == 0)?;
    Some(String::from_utf16_lossy(&name[..end]))
}

/// Returns what names a HID collection in its `path`, in lower case: all before the
/// interface class, after which a keyboard may have one more word.
fn collection(path: &str) -> String {
    let end = path.rfind("#{").unwrap_or(path.len());
    path[..end].to_ascii_lowercase()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// What the callbacks of Windows tell about one open device.
struct Context {
    /// What the callbacks get instead of a pointer.
    id: usize,
    address: String,
    event: WakeEvent,
    /// The newest level that was not read yet, or [`NO_LEVEL`].
    level: AtomicU16,
    /// The links of its HID collections that Windows reported as removed.
    removed: Mutex<Vec<String>>,
    /// Whether one was removed since [`Self::is_gone`] looked last.
    is_removal_new: AtomicBool,
}

impl Context {
    fn note_level(&self, level: u8) {
        self.level.store(u16::from(level), Ordering::Release);
        self.event.set();
    }

    /// Tells whether `link` is a HID collection of this device.
    fn is_own(&self, link: &str) -> bool {
        link.contains(HID_SERVICE) && link.contains(&self.address)
    }

    /// Notes that the HID collection with `link` went away or came, if it is of this
    /// device.
    fn note_change(&self, link: &str, is_removal: bool) {
        let link = collection(link);
        if !self.is_own(&link) {
            return;
        }
        let mut lately = REMOVED.lock().unwrap_or_else(PoisonError::into_inner);
        lately.retain(|(known, at)| *known != link && at.elapsed() < LIST_IS_LATE_FOR);
        if is_removal {
            lately.push((link.clone(), Instant::now()));
        }
        drop(lately);
        let mut removed = self.removed.lock().unwrap_or_else(PoisonError::into_inner);
        removed.retain(|known| *known != link);
        if is_removal {
            removed.push(link);
            self.is_removal_new.store(true, Ordering::Release);
            self.event.set();
        }
    }

    /// Tells whether none of the HID collections with the paths `present` is of this
    /// device. One that was reported as removed does not count: the list may still
    /// name it.
    fn is_gone(&self, present: &[String]) -> bool {
        let removed = self.removed.lock().unwrap_or_else(PoisonError::into_inner);
        !present.iter().any(|path| {
            let path = collection(path);
            self.is_own(&path) && !removed.contains(&path)
        })
    }

    fn take_level(&self) -> Option<u8> {
        u8::try_from(self.level.swap(NO_LEVEL, Ordering::AcqRel)).ok()
    }
}

/// The open devices. A callback finds its own by the number it was registered with,
/// so one that comes late finds nothing instead of freed memory: Windows does not
/// say whether it waits for the callbacks of a service.
static OPEN: Mutex<Vec<Arc<Context>>> = Mutex::new(Vec::new());

/// The links of HID collections that were reported as removed, and when. A device that
/// has just left must not be opened again because the list still names it: nothing
/// would tell that it is gone.
static REMOVED: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());

/// Returns the links with `address` that were removed so lately that the list of
/// Windows may still name them.
fn removed_lately(address: &str) -> Vec<String> {
    let removed = REMOVED.lock().unwrap_or_else(PoisonError::into_inner);
    let is_late =
        |(link, at): &&(String, Instant)| link.contains(address) && at.elapsed() < LIST_IS_LATE_FOR;
    let late = removed.iter().filter(is_late);
    late.map(|(link, _)| link.clone()).collect()
}

/// The number of the next [`Context`].
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

fn open_devices() -> MutexGuard<'static, Vec<Arc<Context>>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Returns the device that a callback was registered for.
fn context_of(id: *const c_void) -> Option<Arc<Context>> {
    open_devices()
        .iter()
        .find(|context| context.id == id.addr())
        .cloned()
}

/// A [`Context`] while it is among the open devices.
struct OpenDevice {
    context: Arc<Context>,
    is_gone: bool,
}

impl OpenDevice {
    fn new(address: String) -> Result<Self, Error> {
        let context = Arc::new(Context {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            address,
            event: WakeEvent::new()?,
            level: AtomicU16::new(NO_LEVEL),
            removed: Mutex::new(Vec::new()),
            is_removal_new: AtomicBool::new(false),
        });
        open_devices().push(Arc::clone(&context));
        Ok(Self {
            context,
            is_gone: false,
        })
    }

    /// Returns what the callbacks get.
    fn token(&self) -> *const c_void {
        std::ptr::without_provenance(self.context.id)
    }

    /// Reads the newest level, like [`Transport::read`]; `present` lists the HID
    /// collections that are there now.
    fn read(
        &mut self,
        buf: &mut [u8],
        timeout: Duration,
        present: impl Fn() -> Result<Vec<String>, Error>,
    ) -> mygearpanel_core::Result<usize> {
        let context = &self.context;
        let mut may_wait = !timeout.is_zero();
        loop {
            if context.is_removal_new.swap(false, Ordering::AcqRel) {
                let present = present().map_err(|error| unreadable(&error))?;
                self.is_gone |= context.is_gone(&present);
            }
            if self.is_gone {
                return Err(mygearpanel_core::Error::Disconnected);
            }
            if let Some(level) = context.take_level() {
                let Some(first) = buf.first_mut() else {
                    return Ok(0);
                };
                *first = level;
                return Ok(1);
            }
            if !may_wait {
                return Err(mygearpanel_core::Error::Timeout);
            }
            // Once is enough: the event may be left over from a level that was read
            // already, and then the caller only gets its timeout a little early.
            may_wait = false;
            wait_for_any(&[context.event.handle()], Some(timeout))
                .map_err(|error| unreadable(&error))?;
        }
    }
}

impl Drop for OpenDevice {
    fn drop(&mut self) {
        open_devices().retain(|context| context.id != self.context.id);
    }
}

/// Tells when the HID collections of a device go away.
struct Removals(Registration);

impl Drop for Removals {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful registration and is
        // unregistered once. Should it fail, a late callback finds no device.
        let _ = unsafe { CM_Unregister_Notification(self.0.0) };
    }
}

/// Tells the levels that a device reports.
struct Levels(isize);

impl Drop for Levels {
    fn drop(&mut self) {
        // SAFETY: as for `Removals`.
        let _ = unsafe { BluetoothGATTUnregisterEvent(self.0, BLUETOOTH_GATT_FLAG_NONE) };
    }
}

/// The battery of a device on Bluetooth LE, as a [`Transport`] whose reports are
/// one byte long: the level in percent.
///
/// Only the newest level is kept. Reading fails with
/// [`Error::Disconnected`](mygearpanel_core::Error::Disconnected) once the device has
/// left Bluetooth. Nothing can be written.
pub struct BluetoothBattery {
    // In this order: first no callback comes any more, then the rest goes.
    _levels: Levels,
    _removals: Removals,
    _service: OwnedHandle,
    device: OpenDevice,
}

impl fmt::Debug for BluetoothBattery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BluetoothBattery").finish_non_exhaustive()
    }
}

impl BluetoothBattery {
    /// Starts to listen to the battery of `info`.
    ///
    /// # Errors
    ///
    /// Returns the Windows error if the battery service cannot be opened or
    /// listened to, or if the device has left Bluetooth meanwhile.
    pub fn open(info: &BluetoothDeviceInfo) -> Result<Self, Error> {
        let service = open_path(
            &info.battery_path,
            GENERIC_READ.0,
            FILE_FLAGS_AND_ATTRIBUTES(0),
        )?;
        let level = level_characteristic(&service)?;
        let device = OpenDevice::new(info.address.clone())?;
        let removals = Removals(register_for_hid(device.token(), on_hid_change)?);
        let wanted = BLUETOOTH_GATT_VALUE_CHANGED_EVENT_REGISTRATION {
            NumCharacteristics: 1,
            Characteristics: [level],
        };
        let mut handle = 0_isize;
        // SAFETY: `service` is open; `wanted` and `handle` are live locals. The
        // context is a number, not a pointer.
        unsafe {
            BluetoothGATTRegisterEvent(
                raw(&service),
                CharacteristicValueChangedEvent,
                (&raw const wanted).cast::<c_void>(),
                Some(on_level),
                Some(device.token()),
                &raw mut handle,
                BLUETOOTH_GATT_FLAG_NONE,
            )
        }?;
        let battery = Self {
            _levels: Levels(handle),
            _removals: removals,
            _service: service,
            device,
        };
        // It may have left before the removals were listened to.
        let present = interface_paths(&HID_CLASS)?;
        if is_leaving(&present, &info.address) || battery.device.context.is_gone(&present) {
            return Err(windows::core::Error::from(ERROR_NOT_FOUND).into());
        }
        Ok(battery)
    }
}

impl Transport for BluetoothBattery {
    fn write(&mut self, _report: &[u8]) -> mygearpanel_core::Result<()> {
        Err(mygearpanel_core::Error::Transport {
            message: "nothing can be sent on Bluetooth".to_owned(),
        })
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> mygearpanel_core::Result<usize> {
        self.device
            .read(buf, timeout, || interface_paths(&HID_CLASS))
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        vec![self.device.context.event.handle()]
    }
}

fn unreadable(error: &Error) -> mygearpanel_core::Error {
    mygearpanel_core::Error::Transport {
        message: error.to_string(),
    }
}

/// Returns the characteristic with the level of an open battery service, as Windows
/// remembers it.
fn level_characteristic(service: &OwnedHandle) -> Result<BTH_LE_GATT_CHARACTERISTIC, Error> {
    let mut count = 0_u16;
    // SAFETY: `service` is open and `count` a live local. It fails because there is
    // no buffer, but tells the size.
    let _ = unsafe {
        BluetoothGATTGetCharacteristics(
            raw(service),
            None,
            None,
            &raw mut count,
            BLUETOOTH_GATT_FLAG_NONE,
        )
    };
    let mut found = vec![BTH_LE_GATT_CHARACTERISTIC::default(); usize::from(count)];
    // SAFETY: as above; the slice carries the length of the buffer.
    unsafe {
        BluetoothGATTGetCharacteristics(
            raw(service),
            None,
            Some(&mut found),
            &raw mut count,
            BLUETOOTH_GATT_FLAG_NONE,
        )
    }?;
    found
        .into_iter()
        .find(|characteristic| {
            let id = &characteristic.CharacteristicUuid;
            // SAFETY: `IsShortUuid` tells that the short one is set.
            id.IsShortUuid != 0 && unsafe { id.Value.ShortUuid } == BATTERY_LEVEL
        })
        .ok_or_else(|| windows::core::Error::from(ERROR_NOT_FOUND).into())
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// Called by Windows on one of its threads for every level a device reports.
unsafe extern "system" fn on_level(
    _kind: BTH_LE_GATT_EVENT_TYPE,
    event: *const c_void,
    context: *const c_void,
) {
    if event.is_null() {
        return;
    }
    // SAFETY: for this kind of event Windows passes this structure, valid during
    // the call.
    let event = unsafe { &*event.cast::<BLUETOOTH_GATT_VALUE_CHANGED_EVENT>() };
    if event.CharacteristicValue.is_null() {
        return;
    }
    // SAFETY: it points to the new value, valid during the call.
    let value = unsafe { &*event.CharacteristicValue };
    if value.DataSize != 0
        && let Some(context) = context_of(context)
    {
        context.note_level(value.Data[0]);
    }
}

/// Called by Windows on one of its threads for every event of a HID interface.
unsafe extern "system" fn on_hid_change(
    _notification: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    data_size: u32,
) -> u32 {
    let is_removal = action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL;
    if (is_removal || action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL)
        && let Some(context) = context_of(context)
    {
        // SAFETY: Windows passes `data_size` readable bytes at `data` for an
        // event of an interface.
        let link = unsafe { interface_link(data, data_size) };
        context.note_change(&link, is_removal);
    }
    ERROR_SUCCESS.0
}

#[cfg(test)]
mod tests {
    use super::*;

    // The form of the paths of the ALU104 Onionite; the address is made up.
    const KEYBOARD: &str = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&010c45_PID&fefe_REV&0138_a1b2c3d4e5f6&Col01#e&2ec154d4&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}\KBD";
    const RECEIVER: &str =
        r"\\?\HID#VID_0C45&PID_FEFE&MI_03#c&28e2e052&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const ADDRESS: &str = "a1b2c3d4e5f6";

    fn info() -> BluetoothDeviceInfo {
        BluetoothDeviceInfo {
            name: "Keyboard".to_owned(),
            address: ADDRESS.to_owned(),
            battery_path: KEYBOARD.to_owned(),
        }
    }

    /// Returns an open device that Windows knows nothing of.
    fn device() -> OpenDevice {
        OpenDevice::new(ADDRESS.to_owned()).unwrap()
    }

    /// Reads the newest level while the collections `present` are there.
    fn read(device: &mut OpenDevice, present: &[&str]) -> mygearpanel_core::Result<u8> {
        let mut buf = [0; 4];
        let paths = || Ok(present.iter().map(|&path| path.to_owned()).collect());
        device.read(&mut buf, Duration::ZERO, paths).map(|length| {
            assert_eq!(length, 1);
            buf[0]
        })
    }

    #[test]
    fn hid_address_is_found_for_the_ids_of_the_device_only() {
        assert_eq!(
            hid_address(KEYBOARD, 0x0C45, 0xFEFE).as_deref(),
            Some(ADDRESS)
        );
        assert_eq!(hid_address(KEYBOARD, 0x046D, 0xFEFE), None);
        assert_eq!(hid_address(KEYBOARD, 0x0C45, 0x80CC), None);
        assert_eq!(hid_address(RECEIVER, 0x0C45, 0xFEFE), None);
    }

    #[test]
    fn hid_address_of_a_path_without_an_address_is_none() {
        let short = KEYBOARD.split_once(ADDRESS).unwrap().0;
        let other = KEYBOARD.replace(ADDRESS, "not_a_number");

        assert_eq!(hid_address(short, 0x0C45, 0xFEFE), None);
        assert_eq!(hid_address(&other, 0x0C45, 0xFEFE), None);
    }

    #[test]
    fn address_is_not_shown() {
        let shown = format!("{:?}", info());

        assert!(shown.contains("Keyboard"));
        assert!(!shown.contains(ADDRESS), "{shown}");
    }

    #[test]
    fn newest_level_is_read_once() {
        let mut device = device();
        device.context.note_level(68);
        device.context.note_level(59);

        assert!(matches!(read(&mut device, &[KEYBOARD]), Ok(59)));
        let again = read(&mut device, &[KEYBOARD]);
        assert!(matches!(again, Err(mygearpanel_core::Error::Timeout)));
    }

    #[test]
    fn level_wakes_the_one_who_waits() {
        let mut device = device();
        let context = Arc::clone(&device.context);
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            context.note_level(42);
        });
        let mut buf = [0; 1];

        let read = device.read(&mut buf, Duration::from_secs(10), || Ok(Vec::new()));

        sender.join().unwrap();
        assert!(matches!(read, Ok(1)));
        assert_eq!(buf, [42]);
    }

    #[test]
    fn device_stays_when_another_one_leaves() {
        let mut device = device();
        device.context.note_change(RECEIVER, true);
        let other = KEYBOARD.replace(ADDRESS, "0123456789ab");
        device.context.note_change(&other, true);

        let read = read(&mut device, &[]);

        assert!(matches!(read, Err(mygearpanel_core::Error::Timeout)));
    }

    #[test]
    fn device_is_gone_with_the_last_of_its_collections() {
        let second = KEYBOARD.replace("Col01", "Col02");
        let mut device = device();
        device
            .context
            .note_change(&KEYBOARD.to_ascii_uppercase(), true);
        // The list may still name the one that was just removed.
        let present = [KEYBOARD, &second];
        let one_left = read(&mut device, &present);

        device.context.note_level(50);
        // Without the word behind the class, as Windows may report it.
        device
            .context
            .note_change(second.trim_end_matches(r"\KBD"), true);

        assert!(matches!(one_left, Err(mygearpanel_core::Error::Timeout)));
        for _ in 0..2 {
            let gone = read(&mut device, &present);
            assert!(matches!(gone, Err(mygearpanel_core::Error::Disconnected)));
        }
    }

    #[test]
    fn device_that_has_just_left_is_not_taken_from_a_late_list() {
        // Of its own, because every test sees what was removed lately.
        let address = "0a0b0c0d0e0f";
        let first = KEYBOARD.replace(ADDRESS, address);
        let second = first.replace("Col01", "Col02");
        let present = [first.clone(), second.clone(), KEYBOARD.to_owned()];
        let device = OpenDevice::new(address.to_owned()).unwrap();
        assert!(!is_leaving(&present, address));

        device.context.note_change(&first, true);
        let is_half_gone = is_leaving(&present, address);
        device.context.note_change(&second, true);
        let is_all_gone = is_leaving(&present, address);
        device.context.note_change(&first, false);

        assert!(!is_half_gone && is_all_gone);
        assert!(!is_leaving(&present, address), "it came back");
    }

    #[test]
    fn name_made_up_from_the_address_is_none() {
        for name in [
            "Bluetooth LE Device a1b2c3d4e5f6",
            "Bluetooth A1:B2:C3:D4:E5:F6",
        ] {
            assert!(holds(name, ADDRESS), "{name}");
        }
        assert!(!holds("ALU104 WL BT1", ADDRESS));
    }

    #[test]
    fn collection_that_came_back_counts_again() {
        let mut device = device();
        device.context.note_change(KEYBOARD, true);
        device.context.note_change(KEYBOARD, false);

        let read = read(&mut device, &[KEYBOARD]);

        assert!(matches!(read, Err(mygearpanel_core::Error::Timeout)));
    }

    #[test]
    fn late_callback_finds_no_device() {
        let device = device();
        let context = Arc::clone(&device.context);
        let token = device.token();
        assert!(context_of(token).is_some_and(|found| Arc::ptr_eq(&found, &context)));

        drop(device);

        assert!(context_of(token).is_none());
    }
}
