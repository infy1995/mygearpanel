//! Opening a folder in File Explorer.
//!
//! The shell opens it (`ShellExecuteW` with the verb `open`), so the user's
//! file manager and its settings apply. The shell may hand the work to
//! extensions that run as COM objects, so COM is entered first, as the
//! `ShellExecuteW` documentation asks.

use std::path::Path;

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

use crate::Error;
use crate::screenshot::ComApartment;

/// Values up to this one returned by `ShellExecuteW` are error codes.
const LAST_ERROR_CODE: usize = 32;

/// Opens the folder at `path` in a File Explorer window.
///
/// # Errors
///
/// Returns [`Error::Windows`] if COM cannot be entered or the shell cannot
/// open the folder (e.g. it does not exist).
pub fn open_folder(path: &Path) -> Result<(), Error> {
    let _com = ComApartment::enter()?;
    let folder = HSTRING::from(path.as_os_str());
    // SAFETY: every string is a live null-terminated UTF-16 string for the
    // whole call; no parent window, parameters or working folder.
    let instance = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &folder,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = instance.0.addr();
    if code <= LAST_ERROR_CODE {
        return Err(windows::core::Error::new(
            E_FAIL,
            format!("the shell cannot open the folder (code {code})"),
        )
        .into());
    }
    Ok(())
}
