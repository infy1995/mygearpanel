//! Telling when a HID device of one vendor arrives.
//!
//! Windows reports every new HID interface; [`DeviceArrivals`] keeps the
//! ones of one vendor and sets an event the device worker waits on, so
//! the worker looks for devices when one appears instead of on a timer.

use std::ffi::c_void;
use std::sync::Arc;

use mygearpanel_core::WaitHandle;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL, CM_NOTIFY_EVENT_DATA,
    CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_0,
    CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification, CM_Unregister_Notification,
    CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
use windows::Win32::Foundation::{E_FAIL, ERROR_SUCCESS};

use crate::Error;
use crate::wake::WakeEvent;
use crate::window::size_of_u32;

/// What the callback needs; owned through a raw `Arc` pointer while the
/// registration lives.
struct Context {
    vendor_ids: Vec<u16>,
    bluetooth_vendor_ids: Vec<u16>,
    event: Arc<WakeEvent>,
}

/// The registration handle, which may be used from any thread.
pub(crate) struct Registration(pub(crate) HCMNOTIFICATION);

// SAFETY: the handle is an opaque token; unregistering it is allowed from
// any thread, and nothing else is done with it.
unsafe impl Send for Registration {}
// SAFETY: as above; the handle is never read through a shared reference.
unsafe impl Sync for Registration {}

/// Sets an event whenever a HID interface of one vendor arrives.
///
/// The notification is cancelled when the value drops.
pub struct DeviceArrivals {
    registration: Registration,
    context: *const Context,
    event: Arc<WakeEvent>,
}

// SAFETY: `context` points to a `Context` that only holds an `Arc` and a
// number and is read-only until `drop`; the other fields are `Send`.
unsafe impl Send for DeviceArrivals {}
// SAFETY: shared access only reads `event`; see above.
unsafe impl Sync for DeviceArrivals {}

impl DeviceArrivals {
    /// Starts watching for arrivals of HID interfaces whose vendor ID is in
    /// `vendor_ids`, or in `bluetooth_vendor_ids` for one on Bluetooth LE.
    ///
    /// # Errors
    ///
    /// Returns the Windows error if the event or the notification cannot
    /// be created.
    pub fn start(vendor_ids: &[u16], bluetooth_vendor_ids: &[u16]) -> Result<Self, Error> {
        let event = Arc::new(WakeEvent::new()?);
        let context = Arc::into_raw(Arc::new(Context {
            vendor_ids: vendor_ids.to_vec(),
            bluetooth_vendor_ids: bluetooth_vendor_ids.to_vec(),
            event: Arc::clone(&event),
        }));
        // `context` stays valid until `drop` unregisters, which waits for running
        // callbacks.
        match register_for_hid(context.cast::<c_void>(), on_notification) {
            Ok(registration) => Ok(Self {
                registration,
                context,
                event,
            }),
            Err(error) => {
                // SAFETY: registration failed, so no callback can use `context`.
                drop(unsafe { Arc::from_raw(context) });
                Err(error)
            }
        }
    }

    /// Returns the handle to pass to [`crate::wait_for_any`]: it is
    /// signalled when a device of the vendor arrived. It resets itself, so
    /// one arrival is seen once; valid while `self` lives.
    #[must_use]
    pub fn wait_handle(&self) -> WaitHandle {
        self.event.handle()
    }
}

impl std::fmt::Debug for DeviceArrivals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceArrivals").finish_non_exhaustive()
    }
}

impl Drop for DeviceArrivals {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful registration and is
        // unregistered once. This waits for callbacks that are running.
        let result = unsafe { CM_Unregister_Notification(self.registration.0) };
        if result != CR_SUCCESS {
            // A callback may still come: `context` is leaked, not freed under it.
            return;
        }
        // SAFETY: from `Arc::into_raw` in `start`; no callback runs or will
        // run any more, so nothing else uses the pointer.
        drop(unsafe { Arc::from_raw(self.context) });
    }
}

/// What Windows calls for an event of a device interface.
type NotificationCallback = unsafe extern "system" fn(
    HCMNOTIFICATION,
    *const c_void,
    CM_NOTIFY_ACTION,
    *const CM_NOTIFY_EVENT_DATA,
    u32,
) -> u32;

/// Lets Windows call `callback` with `context` for every event of a HID interface,
/// until the caller unregisters the result.
pub(crate) fn register_for_hid(
    context: *const c_void,
    callback: NotificationCallback,
) -> Result<Registration, Error> {
    let filter = CM_NOTIFY_FILTER {
        cbSize: size_of_u32::<CM_NOTIFY_FILTER>(),
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
        u: CM_NOTIFY_FILTER_0 {
            DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                ClassGuid: GUID_DEVINTERFACE_HID,
            },
        },
        ..CM_NOTIFY_FILTER::default()
    };
    let mut handle = HCMNOTIFICATION::default();
    // SAFETY: `filter` and `handle` are live locals; Windows does not look at
    // `context`, it only hands it to `callback`.
    let result = unsafe {
        CM_Register_Notification(
            &raw const filter,
            Some(context),
            Some(callback),
            &raw mut handle,
        )
    };
    if result == CR_SUCCESS {
        Ok(Registration(handle))
    } else {
        let message = format!("cannot watch HID devices (CONFIGRET {})", result.0);
        Err(windows::core::Error::new(E_FAIL, message).into())
    }
}

/// Returns the symbolic link of the interface that an event is about; empty if there
/// is none.
///
/// # Safety
///
/// `data` is null or what Windows passed to the callback for an event of an
/// interface: `data_size` readable bytes, a `CM_NOTIFY_EVENT_DATA` whose link ends
/// the data.
pub(crate) unsafe fn interface_link(data: *const CM_NOTIFY_EVENT_DATA, data_size: u32) -> String {
    if data.is_null() {
        return String::new();
    }
    // SAFETY: see above; only the address of the link is taken.
    let link_start = unsafe { &raw const (*data).u.DeviceInterface.SymbolicLink };
    let offset = link_start as usize - data as usize;
    let units = (data_size as usize).saturating_sub(offset) / size_of::<u16>();
    // SAFETY: the `units` UTF-16 units from `link_start` to the end of the data are
    // readable (see above).
    let link = unsafe { std::slice::from_raw_parts(link_start.cast::<u16>(), units) };
    let end = link.iter().position(|&unit| unit == 0).unwrap_or(units);
    String::from_utf16_lossy(&link[..end])
}

/// Called by Windows on one of its threads for every device interface
/// event of the HID class.
unsafe extern "system" fn on_notification(
    _notification: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    data_size: u32,
) -> u32 {
    if action != CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL || context.is_null() {
        return ERROR_SUCCESS.0;
    }
    // SAFETY: `context` is the pointer given to the registration; it stays
    // valid until the registration is cancelled, and is only read.
    let context = unsafe { &*context.cast::<Context>() };
    // SAFETY: Windows passes `data_size` readable bytes at `data` for an event of an
    // interface.
    let link = unsafe { interface_link(data, data_size) };
    signal_if_from(
        &context.vendor_ids,
        &context.bluetooth_vendor_ids,
        &link,
        &context.event,
    );
    ERROR_SUCCESS.0
}

/// Sets `event` if `link` names a device of any vendor in `vendor_ids`: it holds
/// `VID_` and the ID in four hex digits. On Bluetooth LE it is `VID&` and two more
/// digits before them (`VID&010C45`), for a vendor in `bluetooth_vendor_ids`. Case is
/// ignored, and `&`, `#`, `_`, `\` or the end must follow.
fn signal_if_from(vendor_ids: &[u16], bluetooth_vendor_ids: &[u16], link: &str, event: &WakeEvent) {
    let link = link.to_ascii_uppercase();
    let names = |wanted: &str| {
        link.match_indices(wanted).any(|(start, _)| {
            let next = link.as_bytes().get(start + wanted.len());
            matches!(next, None | Some(b'&' | b'#' | b'_' | b'\\'))
        })
    };
    let is_on_usb = vendor_ids
        .iter()
        .any(|vendor_id| names(&format!("VID_{vendor_id:04X}")));
    // `01`: the ID was given by Bluetooth SIG, `02`: by USB.
    let is_on_bluetooth = bluetooth_vendor_ids.iter().any(|vendor_id| {
        ["01", "02"]
            .iter()
            .any(|source| names(&format!("VID&{source}{vendor_id:04X}")))
    });
    if is_on_usb || is_on_bluetooth {
        event.set();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use windows::core::GUID;

    use super::*;
    use crate::wait_for_any;

    fn is_signalled(event: &WakeEvent) -> bool {
        let woke = wait_for_any(&[event.handle()], Some(Duration::ZERO));
        woke.unwrap() == Some(0)
    }

    #[test]
    fn signal_if_from_sets_the_event_for_the_vendor() {
        let event = WakeEvent::new().unwrap();

        signal_if_from(
            &[0x046D],
            &[],
            r"\\?\HID#VID_046D&PID_C54D&MI_00#7&abc#{4d1e55b2}",
            &event,
        );

        assert!(is_signalled(&event));
    }

    #[test]
    fn signal_if_from_ignores_case() {
        let event = WakeEvent::new().unwrap();

        signal_if_from(&[0x046D], &[], r"\\?\hid#vid_046d&pid_c54d#1", &event);

        assert!(is_signalled(&event));
    }

    #[test]
    fn signal_if_from_ignores_another_vendor() {
        let event = WakeEvent::new().unwrap();

        signal_if_from(&[0x046D], &[], r"\\?\HID#VID_1532&PID_0084#1", &event);

        assert!(!is_signalled(&event));
    }

    #[test]
    fn signal_if_from_ignores_an_empty_link() {
        let event = WakeEvent::new().unwrap();

        signal_if_from(&[0x046D], &[], "", &event);

        assert!(!is_signalled(&event));
    }

    #[test]
    fn signal_if_from_knows_a_device_on_bluetooth() {
        // The form of the ALU104 Onionite; the address is made up.
        let link = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&010c45_PID&fefe_REV&0138_a1b2c3d4e5f6&Col01#1";
        let sonix = WakeEvent::new().unwrap();
        let other = WakeEvent::new().unwrap();

        signal_if_from(&[0x0C45], &[0x0C45], link, &sonix);
        signal_if_from(&[0x0C45], &[0x046D, 0x010C], link, &other);

        assert!(is_signalled(&sonix));
        assert!(!is_signalled(&other));
    }

    #[test]
    fn interface_link_ends_at_its_zero_or_with_the_data() {
        let start = std::mem::offset_of!(CM_NOTIFY_EVENT_DATA, u) + size_of::<GUID>();
        for text in ["HID#VID_1532", "HID#VID_1532\0VID_046D&"] {
            let units: Vec<u16> = text.encode_utf16().collect();
            // Of `u32`, for the alignment of the structure.
            let mut data = vec![0_u32; size_of::<CM_NOTIFY_EVENT_DATA>() + units.len()];
            for (index, &unit) in units.iter().enumerate() {
                data[start / 4 + index / 2] |= u32::from(unit) << (16 * (index % 2));
            }
            let size = u32::try_from(start + units.len() * 2).unwrap();

            // SAFETY: `data` holds `size` bytes laid out as Windows does it.
            let link = unsafe { interface_link(data.as_ptr().cast(), size) };

            assert_eq!(link, "HID#VID_1532");
        }
    }

    #[test]
    fn interface_link_without_data_is_empty() {
        // SAFETY: null is allowed.
        let link = unsafe { interface_link(std::ptr::null(), 0) };

        assert_eq!(link, "");
    }

    #[test]
    fn signal_if_from_ignores_a_longer_vendor_number() {
        let event = WakeEvent::new().unwrap();

        signal_if_from(&[0x046D], &[], r"\\?\HID#VID_046DE&PID_0001#1", &event);

        assert!(!is_signalled(&event));
    }

    #[test]
    fn signal_if_from_matches_any_vendor_in_slice() {
        let logitech = WakeEvent::new().unwrap();
        let steelseries = WakeEvent::new().unwrap();
        let other = WakeEvent::new().unwrap();

        signal_if_from(
            &[0x046D, 0x1038],
            &[],
            r"\\?\HID#VID_046D&PID_C54D&MI_00#7&abc#{4d1e55b2}",
            &logitech,
        );
        signal_if_from(
            &[0x046D, 0x1038],
            &[],
            r"\\?\HID#VID_1038&PID_1610&MI_01#8&22d36e39#{4d1e55b2}",
            &steelseries,
        );
        signal_if_from(
            &[0x046D, 0x1038],
            &[],
            r"\\?\HID#VID_1532&PID_0084#1",
            &other,
        );

        assert!(is_signalled(&logitech));
        assert!(is_signalled(&steelseries));
        assert!(!is_signalled(&other));
    }

    #[test]
    fn start_gives_a_quiet_event_and_drops_cleanly() {
        let arrivals = DeviceArrivals::start(&[0x046D, 0x1038], &[]).unwrap();

        let signalled = wait_for_any(&[arrivals.wait_handle()], Some(Duration::ZERO));

        assert_eq!(signalled.unwrap(), None);
        drop(arrivals);
    }
}
