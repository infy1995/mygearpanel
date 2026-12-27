//! Opening a folder in File Explorer, or a link in its program.
//!
//! The shell opens them (`ShellExecuteW` with the verb `open`), so the user's
//! file manager and browser and their settings apply. The shell may hand the work to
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
    open(&HSTRING::from(path.as_os_str()))
}

/// Opens `uri` in the program for it: a web page in the browser, `ms-settings:` in the
/// Windows settings. Only for addresses that are written in the app: the shell also
/// starts programs.
///
/// # Errors
///
/// Returns [`Error::Windows`] if COM cannot be entered or the shell cannot open it.
pub fn open_link(uri: &str) -> Result<(), Error> {
    open(&HSTRING::from(uri))
}

fn open(target: &HSTRING) -> Result<(), Error> {
    let _com = ComApartment::enter()?;
    // SAFETY: every string is a live null-terminated UTF-16 string for the
    // whole call; no parent window, parameters or working folder.
    let instance = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = instance.0.addr();
    if code <= LAST_ERROR_CODE {
        return Err(windows::core::Error::new(
            E_FAIL,
            format!("the shell cannot open it (code {code})"),
        )
        .into());
    }
    Ok(())
}
