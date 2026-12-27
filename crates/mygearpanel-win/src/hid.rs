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

use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::NonNull;
use std::time::Duration;

use mygearpanel_core::WaitHandle;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CONFIGRET, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    GUID_DEVINTERFACE_HID, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData,
    HidD_GetAttributes, HidD_GetPreparsedData, HidD_GetProductString, HidD_SetFeature,
    HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    E_FAIL, ERROR_BAD_COMMAND, ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND, ERROR_GEN_FAILURE,
    ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE,
    HANDLE, WAIT_TIMEOUT, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{
    CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent};
use windows::core::{GUID, HRESULT, PCWSTR};

use crate::Error;
use crate::window::size_of_u32;

mod interface;

pub use interface::HidInterfaceTransport;

/// Asks a HID device for an input report (`IOCTL_HID_GET_INPUT_REPORT` of
/// `hidclass.h`, which the `windows` crate does not have).
const IOCTL_HID_GET_INPUT_REPORT: u32 = 0x000B_01A2;

/// How long a write or a question may take before it is given up.
///
/// Both normally finish at once; they only hang when the device stops
/// answering on the bus.
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);

/// How often the list of interfaces is asked for again when a device was
/// plugged in between asking for its size and reading it.
const LIST_ATTEMPTS: usize = 3;

/// The longest product name a USB device can give, 126 UTF-16 units, and
/// its terminating zero.
const PRODUCT_UNITS: usize = 127;

/// The device interface class of all HID interfaces.
pub(crate) static HID_CLASS: GUID = GUID_DEVINTERFACE_HID;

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
    /// as in `\\?\HID#VID_046D&PID_C54D&MI_02&Col02#7&1a2b3c4d&0&0001#{...}`.
    /// The ID is the path without both, in lower case. A path without
    /// collections is its own ID.
    #[must_use]
    pub fn interface_id(&self) -> String {
        interface_id(&self.path)
    }

    /// Asks the device for its product name.
    ///
    /// Not part of the listing ([`hid_devices`]), which stays as fast as it
    /// is: only a caller that needs the name pays for the question. `None`
    /// if the device has no name, or the interface cannot be opened or does
    /// not answer.
    #[must_use]
    pub fn read_product(&self) -> Option<String> {
        // No access rights, as in `device_info`: enough to ask for a string.
        let handle = open_path(&self.path, 0, FILE_FLAGS_AND_ATTRIBUTES(0)).ok()?;
        let mut buffer = [0_u16; PRODUCT_UNITS];
        // SAFETY: `handle` is open; `buffer` is a live local, and the length
        // given is its size in bytes.
        let ok = unsafe {
            HidD_GetProductString(
                raw(&handle),
                buffer.as_mut_ptr().cast::<c_void>(),
                size_of_u32::<[u16; PRODUCT_UNITS]>(),
            )
        };
        if ok == 0 {
            return None;
        }
        product_text(&buffer)
    }
}

/// An open HID interface that reports can be written to and read from.
///
/// Opened for shared reading and writing with overlapped I/O. One read is
/// always pending: it starts when the interface is opened, and every
/// report collected from it starts the next. So a report is never missed
/// between two reads, and its event ([`read_event`](Self::read_event))
/// tells a caller when a report is ready, without polling.
///
/// Reads and writes have separate events. A write that shared the read's
/// event would reset it when it starts (losing the signal of a report that
/// already arrived) and could wake on the read instead of on itself.
///
/// Windows only accepts writes of exactly the output report length the
/// interface declares, so [`write`](mygearpanel_core::Transport::write) pads a
/// shorter report with zeros up to that length and rejects a longer one.
///
/// Invariant: nothing frees a buffer or `OVERLAPPED` that Windows may still
/// write into. A write waits for its operation (cancelling it on timeout)
/// before it returns; the pending read lives in the transport, and drop
/// cancels it and waits before the memory is freed. The handle is closed
/// on drop.
#[derive(Debug)]
pub struct HidTransport {
    // Declared first, so it is dropped first; `Drop` has already waited for
    // it by then.
    read: PendingRead,
    handle: OwnedHandle,
    // Signalled when the pending read finishes; reset when the next starts.
    read_event: OwnedHandle,
    // Signalled when a write or a question for a report finishes.
    write_event: OwnedHandle,
    input_report_length: usize,
    output_report_length: usize,
    feature_report_length: usize,
}

impl HidTransport {
    /// Opens the HID interface at `path` for reading and writing, and starts
    /// its first read.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if the interface cannot be opened (it was
    /// unplugged, or Windows denies access), does not describe its reports
    /// or cannot be read.
    pub fn open(path: &str) -> Result<Self, Error> {
        let handle = open_path(path, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_FLAG_OVERLAPPED)?;
        let caps = capabilities(&handle)?;
        Self::from_handle(
            handle,
            usize::from(caps.InputReportByteLength),
            usize::from(caps.OutputReportByteLength),
            usize::from(caps.FeatureReportByteLength),
        )
    }

    /// Wraps a handle opened for overlapped reading and writing, and starts
    /// its first read.
    fn from_handle(
        handle: OwnedHandle,
        input_report_length: usize,
        output_report_length: usize,
        feature_report_length: usize,
    ) -> Result<Self, Error> {
        let mut transport = Self {
            read: PendingRead {
                overlapped: HeapOverlapped::new(),
                report: vec![0; input_report_length],
                pending: false,
            },
            handle,
            read_event: manual_reset_event()?,
            write_event: manual_reset_event()?,
            input_report_length,
            output_report_length,
            feature_report_length,
        };
        transport.start_read()?;
        Ok(transport)
    }

    /// Returns the declared input report length in bytes, or `0` if none.
    #[must_use]
    pub const fn input_report_length(&self) -> usize {
        self.input_report_length
    }

    /// Returns the declared output report length in bytes, or `0` if none.
    #[must_use]
    pub const fn output_report_length(&self) -> usize {
        self.output_report_length
    }

    /// Returns the declared feature report length in bytes, or `0` if none.
    #[must_use]
    pub const fn feature_report_length(&self) -> usize {
        self.feature_report_length
    }

    /// Returns the event that is signalled while a report is ready to be
    /// read, for a caller to sleep on.
    #[must_use]
    pub fn read_event(&self) -> WaitHandle {
        WaitHandle(self.read_event.as_raw_handle().expose_provenance())
    }

    /// Starts the next read, unless one is pending or the interface has no
    /// input reports.
    ///
    /// When the read cannot start, the event is reset, so a caller waiting
    /// on it does not wake again and again with nothing to read.
    fn start_read(&mut self) -> windows::core::Result<()> {
        if self.read.pending || self.input_report_length == 0 {
            return Ok(());
        }
        // SAFETY: no read is pending, so Windows does not hold the structure.
        unsafe {
            self.read.overlapped.as_ptr().write(OVERLAPPED {
                hEvent: raw(&self.read_event),
                ..OVERLAPPED::default()
            });
        }
        // SAFETY: `report` and `overlapped` live on the heap, owned by
        // `self`, and are not touched, moved or freed until the read has
        // been collected or cancelled and waited for (`collect`, `drop`).
        let started = unsafe {
            ReadFile(
                raw(&self.handle),
                Some(&mut self.read.report),
                None,
                Some(self.read.overlapped.as_ptr()),
            )
        };
        match started {
            Err(error) if error.code() != ERROR_IO_PENDING.to_hresult() => {
                // SAFETY: plain call on our own event handle.
                let _ = unsafe { ResetEvent(raw(&self.read_event)) };
                Err(error)
            }
            // Finished at once or pending: either way Windows signals the
            // event and `collect` takes the result.
            _ => {
                self.read.pending = true;
                Ok(())
            }
        }
    }

    /// Takes the report of the pending read, waiting at most `timeout`, and
    /// starts the next read.
    ///
    /// When nothing arrived in time the read stays pending, untouched. When
    /// no read is pending (an earlier one could not start), it starts one
    /// first.
    fn collect(&mut self, timeout: Duration) -> mygearpanel_core::Result<Vec<u8>> {
        self.start_read().map_err(|error| transport_error(&error))?;
        if !self.read.pending {
            return Err(mygearpanel_core::Error::Timeout);
        }
        let handle = raw(&self.handle);
        let mut transferred = 0_u32;
        // SAFETY: `overlapped` is the structure the pending read was started
        // with, owned by `self`; `transferred` is a live local.
        let waited = unsafe {
            GetOverlappedResultEx(
                handle,
                self.read.overlapped.as_ptr(),
                &raw mut transferred,
                timeout_millis(timeout),
                false,
            )
        };
        let outcome = match waited {
            Ok(()) => Ok(transferred as usize),
            Err(error) => match classify_wait_error(error.code()) {
                // Still pending: it stays so, for the next call.
                WaitFailure::TimedOut => return Err(mygearpanel_core::Error::Timeout),
                // The read failed, or the wait did: make sure Windows is done
                // with the read before it is started again.
                WaitFailure::Failed => {
                    cancel_and_wait(handle, self.read.overlapped.as_ptr()).map_err(|_| error)
                }
            },
        };
        self.read.pending = false;
        // Copied before the next read starts, which reuses the buffer.
        let outcome = outcome.map(|length| {
            let length = length.min(self.read.report.len());
            self.read.report[..length].to_vec()
        });
        let restarted = self.start_read();
        match outcome {
            // A failed restart shows up on the next call, which tries again.
            Ok(report) => Ok(report),
            // The read was cancelled from outside (Windows cancels a thread's
            // reads when the thread ends): nothing came.
            Err(error) if error.code() == ERROR_OPERATION_ABORTED.to_hresult() => match restarted {
                Ok(()) => Err(mygearpanel_core::Error::Timeout),
                Err(error) => Err(transport_error(&error)),
            },
            Err(error) => Err(transport_error(&error)),
        }
    }

    /// Waits for the operation that `started` began on `overlapped`, at most
    /// [`WRITE_TIMEOUT`]; returns the bytes it moved.
    ///
    /// On timeout the operation is cancelled, and this returns only once
    /// Windows no longer uses `overlapped` or the buffer.
    fn finish(
        &self,
        started: windows::core::Result<()>,
        overlapped: &mut OVERLAPPED,
    ) -> mygearpanel_core::Result<usize> {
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
                timeout_millis(WRITE_TIMEOUT),
                false,
            )
        };
        let Err(error) = waited else {
            return Ok(transferred as usize);
        };
        // The invariant: the caller drops `overlapped` and the buffer when
        // we return, so every failed wait (a timeout or anything
        // unexpected) cancels and then waits.
        match (
            cancel_and_wait(handle, &raw mut *overlapped),
            classify_wait_error(error.code()),
        ) {
            // It finished just before the cancel.
            (Ok(transferred), _) => Ok(transferred),
            (Err(_), WaitFailure::TimedOut) => Err(mygearpanel_core::Error::Timeout),
            (Err(_), WaitFailure::Failed) => Err(transport_error(&error)),
        }
    }
}

impl mygearpanel_core::Transport for HidTransport {
    fn write(&mut self, report: &[u8]) -> mygearpanel_core::Result<()> {
        let report = pad_report(report, self.output_report_length)?;
        let mut overlapped = OVERLAPPED {
            hEvent: raw(&self.write_event),
            ..OVERLAPPED::default()
        };
        // SAFETY: `report` and `overlapped` stay alive and untouched until
        // `finish` returns, which waits until Windows is done with
        // both.
        let started = unsafe {
            WriteFile(
                raw(&self.handle),
                Some(&report),
                None,
                Some(&raw mut overlapped),
            )
        };
        let written = self.finish(started, &mut overlapped)?;
        if written == report.len() {
            Ok(())
        } else {
            Err(mygearpanel_core::Error::Transport {
                message: format!("wrote {written} of {} bytes", report.len()),
            })
        }
    }

    fn write_feature(&mut self, report: &[u8]) -> mygearpanel_core::Result<()> {
        if self.feature_report_length == 0 {
            return Err(mygearpanel_core::Error::Transport {
                message: "device has no feature reports".to_owned(),
            });
        }
        let report = pad_report(report, self.feature_report_length)?;
        let length =
            u32::try_from(report.len()).map_err(|_| mygearpanel_core::Error::Transport {
                message: format!("feature report of {} bytes is too large", report.len()),
            })?;
        // SAFETY: `self.handle` is an open HID handle; `report` is a live
        // buffer of `length` bytes for the duration of the synchronous call.
        let ok =
            unsafe { HidD_SetFeature(raw(&self.handle), report.as_ptr().cast::<c_void>(), length) };
        if ok != 0 {
            Ok(())
        } else {
            Err(transport_error(&windows::core::Error::from_thread()))
        }
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> mygearpanel_core::Result<usize> {
        // Windows only reads whole input reports, so the pending read has a
        // buffer of the declared length; copy what fits.
        let report = self.collect(timeout)?;
        let copied = report.len().min(buf.len());
        buf[..copied].copy_from_slice(&report[..copied]);
        Ok(copied)
    }

    fn ask_input_report(&mut self, buf: &mut [u8]) -> mygearpanel_core::Result<usize> {
        // Windows takes only a buffer of at least the declared length, with
        // the report ID in its first byte.
        let mut report = vec![0; self.input_report_length];
        let (Some(id), Some(wanted)) = (report.first_mut(), buf.first()) else {
            return Err(mygearpanel_core::Error::Transport {
                message: "device has no input reports".to_owned(),
            });
        };
        *id = *wanted;
        let length =
            u32::try_from(report.len()).map_err(|_| mygearpanel_core::Error::Transport {
                message: format!("input report of {} bytes is too large", report.len()),
            })?;
        let mut overlapped = OVERLAPPED {
            hEvent: raw(&self.write_event),
            ..OVERLAPPED::default()
        };
        // Not `HidD_GetInputReport`: it has no `OVERLAPPED`, so on a handle
        // with a pending read it could return before Windows is done with
        // the buffer.
        // SAFETY: `report` and `overlapped` stay alive and untouched until
        // `finish` returns, which waits until Windows is done with both.
        let started = unsafe {
            DeviceIoControl(
                raw(&self.handle),
                IOCTL_HID_GET_INPUT_REPORT,
                None,
                0,
                Some(report.as_mut_ptr().cast::<c_void>()),
                length,
                None,
                Some(&raw mut overlapped),
            )
        };
        self.finish(started, &mut overlapped)?;
        let copied = report.len().min(buf.len());
        buf[..copied].copy_from_slice(&report[..copied]);
        Ok(copied)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        vec![self.read_event()]
    }
}

impl Drop for HidTransport {
    fn drop(&mut self) {
        if self.read.pending {
            // The report is not wanted any more; only the wait matters.
            let _ = cancel_and_wait(raw(&self.handle), self.read.overlapped.as_ptr());
            self.read.pending = false;
        }
    }
}

/// The memory of the read that is kept pending on a collection.
///
/// Both parts live on the heap, so they stay put while the transport
/// moves. `report` is never resized or touched while the read is
/// pending; a `Vec` asserts nothing about its heap memory when it moves.
struct PendingRead {
    overlapped: HeapOverlapped,
    report: Vec<u8>,
    // Whether Windows holds `overlapped` and `report`: a read started and
    // was not collected or cancelled yet.
    pending: bool,
}

// SAFETY: the `OVERLAPPED` holds only our event handle and Windows' own
// bookkeeping, nothing tied to a thread. Windows may write into it from
// any thread while the read runs, whichever thread owns the transport,
// and the transport waits for the read before it frees the memory. A
// read cancelled because the thread that started it ended is collected as
// "nothing came" (`collect`).
unsafe impl Send for PendingRead {}

/// An `OVERLAPPED` on the heap, reached only through a raw pointer.
///
/// A `Box` would claim unique access each time its owner moves, while
/// Windows still writes to the structure; a raw pointer claims nothing.
/// The owner waits for the operation before this is dropped
/// (`HidTransport::drop` runs before the fields are dropped).
struct HeapOverlapped(NonNull<OVERLAPPED>);

impl HeapOverlapped {
    fn new() -> Self {
        Self(NonNull::from(Box::leak(Box::<OVERLAPPED>::default())))
    }

    const fn as_ptr(&self) -> *mut OVERLAPPED {
        self.0.as_ptr()
    }
}

impl Drop for HeapOverlapped {
    fn drop(&mut self) {
        // SAFETY: the memory came from `Box::leak` in `new` and is freed
        // once, after the owner waited for its operation.
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

impl std::fmt::Debug for PendingRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingRead")
            .field("report_length", &self.report.len())
            .field("pending", &self.pending)
            .finish_non_exhaustive()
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
    Ok(interface_paths(&HID_CLASS)?
        .into_iter()
        .filter_map(|path| device_info(path).ok())
        .collect())
}

/// Returns the paths of all present interfaces of `class`.
pub(crate) fn interface_paths(class: &GUID) -> Result<Vec<String>, Error> {
    for _ in 0..LIST_ATTEMPTS {
        let mut length = 0_u32;
        // SAFETY: writes the needed length (in UTF-16 units) to the live
        // local; the GUID is a constant.
        let sized = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &raw mut length,
                class,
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
                class,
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
pub(crate) fn open_path(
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

/// Creates a manual-reset event, as overlapped I/O requires, not signalled.
fn manual_reset_event() -> Result<OwnedHandle, Error> {
    // SAFETY: plain call; no security attributes and no name.
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }?;
    // SAFETY: `event` is a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(event.0) })
}

/// Cancels the overlapped operation started on `overlapped` and waits
/// until Windows is done with it; returns the bytes it moved.
///
/// The cancel fails if the operation finished in the meantime; the wait
/// covers both cases. An operation that was cancelled returns
/// `ERROR_OPERATION_ABORTED`.
///
/// `overlapped` is a raw pointer: Windows may still write to it, so no
/// reference to it may exist until this returns.
fn cancel_and_wait(handle: HANDLE, overlapped: *mut OVERLAPPED) -> windows::core::Result<usize> {
    let mut transferred = 0_u32;
    // SAFETY: cancels only the operation started on `overlapped`.
    let _ = unsafe { CancelIoEx(handle, Some(overlapped)) };
    // SAFETY: as above; waiting without a limit makes sure Windows is done
    // with `overlapped` and the buffer before the caller reuses or drops
    // them.
    unsafe { GetOverlappedResult(handle, overlapped, &raw mut transferred, true) }?;
    Ok(transferred as usize)
}

/// Returns the `windows` handle type for a handle we own.
fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// Turns a Configuration Manager result into `Ok` or an error.
pub(crate) fn check_configret(result: CONFIGRET) -> Result<(), Error> {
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
/// [`Disconnected`]: mygearpanel_core::Error::Disconnected
fn transport_error(error: &windows::core::Error) -> mygearpanel_core::Error {
    if is_device_gone(error.code()) {
        mygearpanel_core::Error::Disconnected
    } else {
        mygearpanel_core::Error::Transport {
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
fn pad_report(report: &[u8], length: usize) -> mygearpanel_core::Result<Vec<u8>> {
    if report.len() > length {
        return Err(mygearpanel_core::Error::Transport {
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

/// Returns the text of a product name buffer, up to its first zero, or
/// `None` if that leaves nothing.
fn product_text(buffer: &[u16]) -> Option<String> {
    let units = buffer.split(|&unit| unit == 0).next()?;
    (!units.is_empty()).then(|| String::from_utf16_lossy(units))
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

/// Returns `timeout` in whole milliseconds, rounded up so a wait does not end
/// before its time, and capped below `INFINITE` so it always ends.
pub(crate) fn timeout_millis(timeout: Duration) -> u32 {
    u32::try_from(timeout.as_nanos().div_ceil(1_000_000))
        .unwrap_or(u32::MAX - 1)
        .min(u32::MAX - 1)
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::Transport as _;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::WaitForSingleObject;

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
            Err(mygearpanel_core::Error::Transport { .. })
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
                matches!(
                    transport_error(&error),
                    mygearpanel_core::Error::Disconnected
                ),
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
            mygearpanel_core::Error::Transport { .. }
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

    /// Rounded down, a wait would end before its time, and its caller would
    /// ask again and again until then.
    #[test]
    fn timeout_millis_never_ends_too_early() {
        for (micros, millis) in [(0, 0), (1, 1), (999, 1), (1000, 1), (49_001, 50)] {
            assert_eq!(timeout_millis(Duration::from_micros(micros)), millis);
        }
    }

    // Paths in the form `mygearpanel-cli hid list` shows; the instance IDs are
    // made up.
    const RECEIVER_SHORT: &str = r"\\?\HID#VID_046D&PID_C54D&MI_02&Col01#7&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const RECEIVER_LONG: &str = r"\\?\HID#VID_046D&PID_C54D&MI_02&Col02#7&1a2b3c4d&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const RECEIVER_CONSUMER: &str = r"\\?\HID#VID_046D&PID_C54D&MI_01&Col02#7&2b3c4d5e&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const RECEIVER_MOUSE: &str =
        r"\\?\HID#VID_046D&PID_C54D&MI_00#7&3c4d5e6f&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

    #[test]
    fn product_text_ends_at_the_first_zero_and_empty_is_none() {
        let mut buffer = [0_u16; 127];
        for (unit, letter) in buffer
            .iter_mut()
            .zip("ALU104 Onionite WH 2.4G".encode_utf16())
        {
            *unit = letter;
        }
        assert_eq!(
            product_text(&buffer).as_deref(),
            Some("ALU104 Onionite WH 2.4G")
        );
        assert_eq!(product_text(&[0; 127]), None);
    }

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

    /// Opens a named pipe that stands in for a device: the collection is
    /// opened on its client end, reading reports of `input` bytes and
    /// writing reports of `output` bytes; the test plays the device on the
    /// server end.
    ///
    /// Reads and writes on a pipe are overlapped exactly as on a HID
    /// collection, and so are their events, cancels and waits.
    pub(super) fn loopback(input: usize, output: usize) -> (HidTransport, Device) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!(r"\\.\pipe\mygearpanel-test-{}-{number}", std::process::id());
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a null-terminated UTF-16 string that outlives
        // the call; no security attributes.
        let device = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                None,
            )
        };
        assert!(
            !device.is_invalid(),
            "{}",
            windows::core::Error::from_thread()
        );
        // SAFETY: `device` is a new, valid handle that nothing else owns.
        let device = Device(unsafe { OwnedHandle::from_raw_handle(device.0) });
        let handle = open_path(
            &name,
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_FLAG_OVERLAPPED,
        )
        .unwrap();
        let collection = HidTransport::from_handle(handle, input, output, 0).unwrap();
        (collection, device)
    }

    /// The device end of a [`loopback`]; dropping it unplugs the device.
    pub(super) struct Device(OwnedHandle);

    impl Device {
        /// Sends `report` from the device to the collection.
        pub(super) fn send(&self, report: &[u8]) {
            let mut written = 0_u32;
            // SAFETY: a synchronous write from a live slice into a live
            // local.
            unsafe { WriteFile(raw(&self.0), Some(report), Some(&raw mut written), None) }.unwrap();
            assert_eq!(written as usize, report.len());
        }

        /// Returns the next `length` bytes the collection wrote.
        fn received(&self, length: usize) -> Vec<u8> {
            let mut report = vec![0; length];
            let mut read = 0_u32;
            // SAFETY: a synchronous read into a live buffer and local.
            unsafe { ReadFile(raw(&self.0), Some(&mut report), Some(&raw mut read), None) }
                .unwrap();
            report.truncate(read as usize);
            report
        }
    }

    /// Tells whether the event behind `handle` is signalled within
    /// `timeout`.
    pub(super) fn is_signalled(handle: WaitHandle, timeout: Duration) -> bool {
        let event = HANDLE(std::ptr::with_exposed_provenance_mut(handle.0));
        // SAFETY: `event` is an open event owned by a live transport.
        let waited = unsafe { WaitForSingleObject(event, timeout_millis(timeout)) };
        waited == WAIT_OBJECT_0
    }

    #[test]
    fn read_with_nothing_arrived_times_out_and_keeps_the_read_pending() {
        let (mut collection, device) = loopback(4, 4);
        let mut buf = [0; 4];

        let first = collection.read(&mut buf, Duration::ZERO);
        let signalled_before = is_signalled(collection.read_event(), Duration::ZERO);
        device.send(&[1, 2, 3, 4]);
        let signalled_after = is_signalled(collection.read_event(), Duration::from_secs(1));
        let second = collection.read(&mut buf, Duration::ZERO);

        assert!(matches!(first, Err(mygearpanel_core::Error::Timeout)));
        assert!(!signalled_before);
        assert!(signalled_after);
        assert_eq!(second.ok(), Some(4));
        assert_eq!(buf, [1, 2, 3, 4]);
    }

    #[test]
    fn write_while_a_read_is_pending_keeps_an_arrived_report() {
        let (mut collection, device) = loopback(4, 4);
        let mut buf = [0; 4];
        device.send(&[1, 2, 3, 4]);
        assert!(is_signalled(
            collection.read_event(),
            Duration::from_secs(1)
        ));

        let written = collection.write(&[9, 9]);
        let still_signalled = is_signalled(collection.read_event(), Duration::ZERO);
        let read = collection.read(&mut buf, Duration::ZERO);

        assert!(written.is_ok());
        assert_eq!(device.received(4), [9, 9, 0, 0]);
        assert!(still_signalled);
        assert_eq!(read.ok(), Some(4));
        assert_eq!(buf, [1, 2, 3, 4]);
    }

    #[test]
    fn write_does_not_signal_the_read_event() {
        let (mut collection, device) = loopback(4, 4);

        let written = collection.write(&[9, 9]);
        let signalled = is_signalled(collection.read_event(), Duration::ZERO);

        assert!(written.is_ok());
        assert_eq!(device.received(4), [9, 9, 0, 0]);
        assert!(!signalled);
    }

    #[test]
    fn read_after_report_starts_the_next_read() {
        let (mut collection, device) = loopback(2, 2);
        let mut buf = [0; 2];
        device.send(&[1, 1]);
        device.send(&[2, 2]);

        let first = collection.read(&mut buf, Duration::from_secs(1));
        let first_report = buf;
        let second = collection.read(&mut buf, Duration::from_secs(1));
        let third = collection.read(&mut buf, Duration::ZERO);

        assert_eq!(first.ok(), Some(2));
        assert_eq!(first_report, [1, 1]);
        assert_eq!(second.ok(), Some(2));
        assert_eq!(buf, [2, 2]);
        assert!(matches!(third, Err(mygearpanel_core::Error::Timeout)));
    }

    #[test]
    fn read_after_unplug_fails_and_leaves_the_event_unsignalled() {
        let (mut collection, device) = loopback(4, 4);
        let mut buf = [0; 4];
        drop(device);

        let read = collection.read(&mut buf, Duration::from_secs(1));
        let signalled = is_signalled(collection.read_event(), Duration::ZERO);
        let again = collection.read(&mut buf, Duration::ZERO);

        assert!(read.is_err());
        assert!(!matches!(read, Err(mygearpanel_core::Error::Timeout)));
        assert!(!signalled);
        assert!(again.is_err());
        assert!(!matches!(again, Err(mygearpanel_core::Error::Timeout)));
    }

    #[test]
    fn wait_handles_are_the_read_event() {
        let (collection, _device) = loopback(4, 4);

        assert_eq!(collection.wait_handles(), [collection.read_event()]);
    }

    #[test]
    fn write_feature_on_collection_without_feature_reports_is_rejected() {
        let (mut collection, _device) = loopback(4, 4);

        let result = collection.write_feature(&[0x61, 0x00]);

        assert!(matches!(
            result,
            Err(mygearpanel_core::Error::Transport { .. })
        ));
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
