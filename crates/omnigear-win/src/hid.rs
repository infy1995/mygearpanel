//! Raw HID devices: listing them and talking to one.
//!
//! One physical device often shows up as several HID interfaces with the
//! same vendor and product id (a Logitech receiver has a keyboard, a mouse
//! and a vendor interface, usage page 0xFF00, for HID++). So every
//! interface is listed on its own, with its usage page and usage, and the
//! driver picks the one it needs.
//!
//! Windows never opens a HID interface exclusively: other programs (and
//! Windows itself, for mice and keyboards) may use it at the same time.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CONFIGRET, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    GUID_DEVINTERFACE_HID, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData,
    HidD_GetAttributes, HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    E_FAIL, ERROR_BAD_COMMAND, ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND, ERROR_GEN_FAILURE,
    ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_TIMEOUT,
    WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{
    CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED,
};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::{GUID, HRESULT, PCWSTR};

use crate::Error;
use crate::window::size_of_u32;

mod interface;

pub use interface::HidInterfaceTransport;

/// How long a write may take before it is given up.
///
/// A write normally finishes at once; it only hangs when the device stops
/// answering on the bus.
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);

/// How often the list of interfaces is asked for again when a device was
/// plugged in between asking for its size and reading it.
const LIST_ATTEMPTS: usize = 3;

/// The device interface class of all HID interfaces.
static HID_CLASS: GUID = GUID_DEVINTERFACE_HID;

/// One HID interface of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidDeviceInfo {
    /// Path to open the interface with ([`HidTransport::open`]).
    pub path: String,
    /// USB vendor id, e.g. 0x046D for Logitech.
    pub vendor_id: u16,
    /// USB product id.
    pub product_id: u16,
    /// Usage page of the interface's top-level collection, e.g. 0xFF00 for
    /// a vendor interface.
    pub usage_page: u16,
    /// Usage of the interface's top-level collection.
    pub usage: u16,
}

impl HidDeviceInfo {
    /// Returns an ID shared by every top-level collection of the same USB
    /// interface.
    ///
    /// Windows gives each top-level collection its own path. The paths of
    /// one interface differ only in the collection number, in two places:
    /// `&Col02` in the hardware ID and the last `&0001` of the instance ID,
    /// as in `\\?\HID#VID_046D&PID_C54D&MI_02&Col02#c&3b871a59&0&0001#{...}`.
    /// The ID is the path without both, in lower case. A path without
    /// collections is its own ID.
    #[must_use]
    pub fn interface_id(&self) -> String {
        interface_id(&self.path)
    }
}

/// An open HID interface that reports can be written to and read from.
///
/// Opened for shared reading and writing with overlapped I/O, so reads can
/// time out. The handle is closed on drop.
///
/// Windows only accepts writes of exactly the output report length the
/// interface declares, so [`write`](omnigear_core::Transport::write) pads a
/// shorter report with zeros up to that length and rejects a longer one.
#[derive(Debug)]
pub struct HidTransport {
    handle: OwnedHandle,
    // Signalled when an overlapped read or write finishes.
    event: OwnedHandle,
    input_report_length: usize,
    output_report_length: usize,
}

impl HidTransport {
    /// Opens the HID interface at `path` for reading and writing.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if the interface cannot be opened (it was
    /// unplugged, or Windows denies access) or does not describe its reports.
    pub fn open(path: &str) -> Result<Self, Error> {
        let handle = open_path(path, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_FLAG_OVERLAPPED)?;
        let caps = capabilities(&handle)?;
        // SAFETY: plain call; no security attributes and no name. A
        // manual-reset event, as overlapped I/O requires.
        let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }?;
        // SAFETY: `event` is a new handle that nothing else owns.
        let event = unsafe { OwnedHandle::from_raw_handle(event.0) };
        Ok(Self {
            handle,
            event,
            input_report_length: usize::from(caps.InputReportByteLength),
            output_report_length: usize::from(caps.OutputReportByteLength),
        })
    }

    /// Waits for the overlapped operation that `started` began on
    /// `overlapped`, at most `timeout`; returns the bytes it moved.
    ///
    /// On timeout the operation is cancelled, and this returns only once
    /// Windows no longer uses `overlapped` or the operation's buffer.
    fn finish(
        &self,
        started: windows::core::Result<()>,
        overlapped: &mut OVERLAPPED,
        timeout: Duration,
    ) -> omnigear_core::Result<usize> {
        if let Err(error) = started
            && error.code() != ERROR_IO_PENDING.to_hresult()
        {
            return Err(transport_error(&error));
        }
        let handle = raw(&self.handle);
        let mut transferred = 0_u32;
        // SAFETY: `overlapped` is the structure the operation was started
        // with and outlives this call; `transferred` is a live local.
        let waited = unsafe {
            GetOverlappedResultEx(
                handle,
                &raw mut *overlapped,
                &raw mut transferred,
                timeout_millis(timeout),
                false,
            )
        };
        let Err(error) = waited else {
            return Ok(transferred as usize);
        };
        // Invariant: once the operation went pending, nothing returns before
        // it has completed, because Windows writes into `overlapped` and the
        // caller's buffer until then and the caller drops both when we
        // return. So every failed wait (a timeout, ERROR_IO_INCOMPLETE from
        // a zero timeout, or anything unexpected) cancels and then waits.
        match (
            self.cancel_and_wait(overlapped),
            classify_wait_error(error.code()),
        ) {
            // The operation finished just before the cancel.
            (Ok(transferred), _) => Ok(transferred),
            (Err(_), WaitFailure::TimedOut) => Err(omnigear_core::Error::Timeout),
            (Err(_), WaitFailure::Failed) => Err(transport_error(&error)),
        }
    }

    /// Cancels the overlapped operation started on `overlapped` and waits
    /// until Windows is done with it; returns the bytes it moved.
    ///
    /// The cancel fails if the operation finished in the meantime; the wait
    /// covers both cases. An operation that was cancelled returns
    /// `ERROR_OPERATION_ABORTED`.
    fn cancel_and_wait(&self, overlapped: &mut OVERLAPPED) -> windows::core::Result<usize> {
        let handle = raw(&self.handle);
        let mut transferred = 0_u32;
        // SAFETY: cancels only the operation started on `overlapped`.
        let _ = unsafe { CancelIoEx(handle, Some(&raw mut *overlapped)) };
        // SAFETY: as above; waiting without a limit makes sure Windows is
        // done with `overlapped` and the buffer before the caller drops them.
        unsafe { GetOverlappedResult(handle, &raw mut *overlapped, &raw mut transferred, true) }?;
        Ok(transferred as usize)
    }

    /// Returns a fresh overlapped structure that signals our event.
    fn overlapped(&self) -> OVERLAPPED {
        OVERLAPPED {
            hEvent: raw(&self.event),
            ..OVERLAPPED::default()
        }
    }
}

impl omnigear_core::Transport for HidTransport {
    fn write(&mut self, report: &[u8]) -> omnigear_core::Result<()> {
        let report = pad_report(report, self.output_report_length)?;
        let mut overlapped = self.overlapped();
        // SAFETY: `report` and `overlapped` stay alive and untouched until
        // `finish` returns, which waits until Windows is done with both.
        let started = unsafe {
            WriteFile(
                raw(&self.handle),
                Some(&report),
                None,
                Some(&raw mut overlapped),
            )
        };
        let written = self.finish(started, &mut overlapped, WRITE_TIMEOUT)?;
        if written == report.len() {
            Ok(())
        } else {
            Err(omnigear_core::Error::Transport {
                message: format!("wrote {written} of {} bytes", report.len()),
            })
        }
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> omnigear_core::Result<usize> {
        // Windows only reads whole input reports, so read into a buffer of
        // the declared length and copy what fits.
        let mut report = vec![0_u8; self.input_report_length];
        let mut overlapped = self.overlapped();
        // SAFETY: `report` and `overlapped` stay alive and untouched until
        // `finish` returns, which waits until Windows is done with both.
        let started = unsafe {
            ReadFile(
                raw(&self.handle),
                Some(&mut report),
                None,
                Some(&raw mut overlapped),
            )
        };
        let read = self.finish(started, &mut overlapped, timeout)?;
        let copied = read.min(buf.len());
        buf[..copied].copy_from_slice(&report[..copied]);
        Ok(copied)
    }
}

/// The preparsed data Windows keeps for one open HID interface, freed on
/// drop.
struct PreparsedData(PHIDP_PREPARSED_DATA);

impl Drop for PreparsedData {
    fn drop(&mut self) {
        // SAFETY: the data came from `HidD_GetPreparsedData` and is freed
        // once.
        let _ = unsafe { HidD_FreePreparsedData(self.0) };
    }
}

/// Why waiting for an overlapped operation failed.
///
/// Either way the operation is cancelled and waited for; this only decides
/// the error the caller gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitFailure {
    /// The operation did not finish within the timeout.
    TimedOut,
    /// Windows reported another error.
    Failed,
}

/// Lists the HID interfaces present now.
///
/// Interfaces that cannot be opened or queried (unplugged meanwhile, or
/// locked by Windows) are left out.
///
/// # Errors
///
/// Returns [`Error::Windows`] if Windows cannot list the interfaces.
pub fn hid_devices() -> Result<Vec<HidDeviceInfo>, Error> {
    Ok(interface_paths()?
        .into_iter()
        .filter_map(|path| device_info(path).ok())
        .collect())
}

/// Returns the paths of all present HID interfaces.
fn interface_paths() -> Result<Vec<String>, Error> {
    for _ in 0..LIST_ATTEMPTS {
        let mut length = 0_u32;
        // SAFETY: writes the needed length (in UTF-16 units) to the live
        // local; the GUID is a constant.
        let sized = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &raw mut length,
                &raw const HID_CLASS,
                PCWSTR::null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        check_configret(sized)?;
        let mut buffer = vec![0_u16; length as usize];
        // SAFETY: Windows writes at most `buffer.len()` units, the length
        // the slice carries.
        let listed = unsafe {
            CM_Get_Device_Interface_ListW(
                &raw const HID_CLASS,
                PCWSTR::null(),
                &mut buffer,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        // A device arrived after the size was asked for: ask again.
        if listed == CR_BUFFER_SMALL {
            continue;
        }
        check_configret(listed)?;
        return Ok(split_multi_sz(&buffer));
    }
    Err(configret_error(CR_BUFFER_SMALL))
}

/// Reads the ids and the top-level usage of the interface at `path`.
fn device_info(path: String) -> Result<HidDeviceInfo, Error> {
    // No access rights: enough to read attributes, and allowed even for
    // mice and keyboards, which Windows keeps for itself.
    let handle = open_path(&path, 0, FILE_FLAGS_AND_ATTRIBUTES(0))?;
    let mut attributes = HIDD_ATTRIBUTES {
        Size: size_of_u32::<HIDD_ATTRIBUTES>(),
        ..HIDD_ATTRIBUTES::default()
    };
    // SAFETY: `handle` is open and `attributes` is a live local with its
    // size set, as the call requires.
    if unsafe { HidD_GetAttributes(raw(&handle), &raw mut attributes) } == 0 {
        return Err(windows::core::Error::from_thread().into());
    }
    let caps = capabilities(&handle)?;
    Ok(HidDeviceInfo {
        path,
        vendor_id: attributes.VendorID,
        product_id: attributes.ProductID,
        usage_page: caps.UsagePage,
        usage: caps.Usage,
    })
}

/// Opens `path` with `access` rights, shared for reading and writing.
fn open_path(
    path: &str,
    access: u32,
    flags: FILE_FLAGS_AND_ATTRIBUTES,
) -> Result<OwnedHandle, Error> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: `wide` is a null-terminated UTF-16 string that outlives the
    // call; no security attributes and no template.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            flags,
            None,
        )
    }?;
    // SAFETY: `handle` is a new, valid handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// Reads the report lengths and top-level usage of an open interface.
fn capabilities(handle: &OwnedHandle) -> Result<HIDP_CAPS, Error> {
    let mut data = PHIDP_PREPARSED_DATA::default();
    // SAFETY: `handle` is open and `data` is a live local.
    if unsafe { HidD_GetPreparsedData(raw(handle), &raw mut data) } == 0 {
        return Err(windows::core::Error::from_thread().into());
    }
    let data = PreparsedData(data);
    let mut caps = HIDP_CAPS::default();
    // SAFETY: `data.0` is valid until `data` drops; `caps` is a live local.
    let status = unsafe { HidP_GetCaps(data.0, &raw mut caps) };
    if status == HIDP_STATUS_SUCCESS {
        Ok(caps)
    } else {
        Err(windows::core::Error::from_hresult(status.to_hresult()).into())
    }
}

/// Returns the `windows` handle type for a handle we own.
fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// Turns a Configuration Manager result into `Ok` or an error.
fn check_configret(result: CONFIGRET) -> Result<(), Error> {
    if result == CR_SUCCESS {
        Ok(())
    } else {
        Err(configret_error(result))
    }
}

/// Builds the error for a failed Configuration Manager call.
fn configret_error(result: CONFIGRET) -> Error {
    windows::core::Error::new(E_FAIL, format!("configuration manager error {}", result.0)).into()
}

/// Builds the error for a failed Windows call: [`Disconnected`] if the code
/// says the device is gone, a plain transport error otherwise.
///
/// [`Disconnected`]: omnigear_core::Error::Disconnected
fn transport_error(error: &windows::core::Error) -> omnigear_core::Error {
    if is_device_gone(error.code()) {
        omnigear_core::Error::Disconnected
    } else {
        omnigear_core::Error::Transport {
            message: error.to_string(),
        }
    }
}

/// Tells whether an error code means the device was removed.
///
/// Windows has no single code for an unplugged HID device. The codes taken
/// as "gone" are `ERROR_DEVICE_NOT_CONNECTED` (the usual one for a read or
/// write on a removed device), `ERROR_FILE_NOT_FOUND` (the interface path
/// no longer exists), and `ERROR_GEN_FAILURE` and `ERROR_BAD_COMMAND` (what
/// the HID class driver returns for a device that vanished mid-request).
/// This is the documented choice, not measured on every device: a code
/// missing here shows up as a plain transport error, never as success.
fn is_device_gone(code: HRESULT) -> bool {
    [
        ERROR_DEVICE_NOT_CONNECTED,
        ERROR_FILE_NOT_FOUND,
        ERROR_GEN_FAILURE,
        ERROR_BAD_COMMAND,
    ]
    .iter()
    .any(|gone| code == gone.to_hresult())
}

/// Tells why a wait for an overlapped operation failed, from its error code.
///
/// `GetOverlappedResultEx` reports `WAIT_TIMEOUT` when the timeout ran out,
/// but `ERROR_IO_INCOMPLETE` when the timeout was zero; both mean the
/// operation is still running.
fn classify_wait_error(code: HRESULT) -> WaitFailure {
    if code == WIN32_ERROR(WAIT_TIMEOUT.0).to_hresult() || code == ERROR_IO_INCOMPLETE.to_hresult()
    {
        WaitFailure::TimedOut
    } else {
        WaitFailure::Failed
    }
}

/// Returns `report` padded with zeros to `length` bytes, the exact output
/// report length Windows accepts.
fn pad_report(report: &[u8], length: usize) -> omnigear_core::Result<Vec<u8>> {
    if report.len() > length {
        return Err(omnigear_core::Error::Transport {
            message: format!(
                "report of {} bytes is longer than the device's {length}",
                report.len()
            ),
        });
    }
    let mut padded = report.to_vec();
    padded.resize(length, 0);
    Ok(padded)
}

/// Splits a list of null-terminated UTF-16 strings that ends with an empty
/// string (a "multi-sz") into its strings.
fn split_multi_sz(buffer: &[u16]) -> Vec<String> {
    buffer
        .split(|&unit| unit == 0)
        .take_while(|string| !string.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// Returns the ID of the USB interface a collection path belongs to (see
/// [`HidDeviceInfo::interface_id`]).
// path: \\?\HID#<hardware id with &ColNN>#<instance id ending in &NNNN>#{class}
fn interface_id(path: &str) -> String {
    let path = path.to_lowercase();
    let mut parts: Vec<&str> = path.split('#').collect();
    let (Some(hardware), Some(instance)) = (parts.get(1), parts.get(2)) else {
        return path;
    };
    if !hardware.split('&').any(|field| field.starts_with("col")) {
        return path;
    }
    let hardware: String = hardware
        .split('&')
        .filter(|field| !field.starts_with("col"))
        .collect::<Vec<_>>()
        .join("&");
    let instance = instance
        .rsplit_once('&')
        .map_or(*instance, |(rest, _)| rest);
    parts[1] = &hardware;
    parts[2] = instance;
    parts.join("#")
}

/// Returns `timeout` in whole milliseconds, capped below `INFINITE` so a
/// wait always ends.
fn timeout_millis(timeout: Duration) -> u32 {
    u32::try_from(timeout.as_millis())
        .unwrap_or(u32::MAX - 1)
        .min(u32::MAX - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_report_shorter_than_length_is_padded_with_zeros() {
        let padded = pad_report(&[0x10, 0x01, 0x02], 7);

        assert_eq!(padded.ok(), Some(vec![0x10, 0x01, 0x02, 0, 0, 0, 0]));
    }

    #[test]
    fn pad_report_longer_than_length_is_rejected() {
        let result = pad_report(&[0; 21], 20);

        assert!(matches!(
            result,
            Err(omnigear_core::Error::Transport { .. })
        ));
    }

    #[test]
    fn split_multi_sz_returns_each_string() {
        let buffer: Vec<u16> = "ab\0cd\0\0".encode_utf16().collect();

        let strings = split_multi_sz(&buffer);

        assert_eq!(strings, ["ab", "cd"]);
    }

    #[test]
    fn classify_wait_error_timeout_is_timed_out() {
        let failure = classify_wait_error(WIN32_ERROR(WAIT_TIMEOUT.0).to_hresult());

        assert_eq!(failure, WaitFailure::TimedOut);
    }

    #[test]
    fn classify_wait_error_io_incomplete_is_timed_out() {
        let failure = classify_wait_error(ERROR_IO_INCOMPLETE.to_hresult());

        assert_eq!(failure, WaitFailure::TimedOut);
    }

    #[test]
    fn transport_error_device_gone_codes_are_disconnected() {
        for code in [
            ERROR_DEVICE_NOT_CONNECTED,
            ERROR_FILE_NOT_FOUND,
            ERROR_GEN_FAILURE,
            ERROR_BAD_COMMAND,
        ] {
            let error = windows::core::Error::from_hresult(code.to_hresult());

            assert!(
                matches!(transport_error(&error), omnigear_core::Error::Disconnected),
                "code {}",
                code.0
            );
        }
    }

    #[test]
    fn transport_error_other_code_is_transport() {
        let error = windows::core::Error::from_hresult(E_FAIL);

        assert!(matches!(
            transport_error(&error),
            omnigear_core::Error::Transport { .. }
        ));
    }

    #[test]
    fn classify_wait_error_other_error_is_failed() {
        let failure = classify_wait_error(E_FAIL);

        assert_eq!(failure, WaitFailure::Failed);
    }

    #[test]
    fn timeout_millis_never_waits_forever() {
        let millis = timeout_millis(Duration::MAX);

        assert_eq!(millis, u32::MAX - 1);
    }

    // Paths as `omnigear hid list` showed them for the owner's receiver.
    const RECEIVER_SHORT: &str = r"\\?\HID#VID_046D&PID_C54D&MI_02&Col01#c&3b871a59&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const RECEIVER_LONG: &str = r"\\?\HID#VID_046D&PID_C54D&MI_02&Col02#c&3b871a59&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const RECEIVER_CONSUMER: &str = r"\\?\HID#VID_046D&PID_C54D&MI_01&Col02#c&2856fe1b&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const RECEIVER_MOUSE: &str =
        r"\\?\HID#VID_046D&PID_C54D&MI_00#c&1526e1dd&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

    #[test]
    fn interface_id_of_collections_of_one_interface_is_equal() {
        assert_eq!(interface_id(RECEIVER_SHORT), interface_id(RECEIVER_LONG));
    }

    #[test]
    fn interface_id_of_other_interface_differs() {
        assert_ne!(interface_id(RECEIVER_LONG), interface_id(RECEIVER_CONSUMER));
        assert_ne!(interface_id(RECEIVER_LONG), interface_id(RECEIVER_MOUSE));
    }

    #[test]
    fn interface_id_ignores_case() {
        let lower = RECEIVER_LONG.to_lowercase();

        assert_eq!(interface_id(&lower), interface_id(RECEIVER_SHORT));
    }

    #[test]
    fn interface_id_of_path_without_collections_is_the_path() {
        assert_eq!(interface_id(RECEIVER_MOUSE), RECEIVER_MOUSE.to_lowercase());
    }

    #[test]
    fn hid_transport_is_send() {
        fn assert_send<T: Send>() {}

        assert_send::<HidTransport>();
    }

    #[test]
    #[ignore = "needs the owner's Logitech receiver plugged in"]
    fn hid_devices_lists_logitech_receiver() {
        let devices = hid_devices();

        let devices = devices.unwrap_or_default();
        assert!(
            devices
                .iter()
                .any(|device| device.vendor_id == 0x046D && device.product_id == 0xC54D),
            "{devices:#?}"
        );
    }
}
