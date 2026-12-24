//! The native hover tooltip of a window, e.g. of a taskbar widget.

use std::sync::Once;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    ICC_TAB_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TOOLTIPS_CLASSW, TTF_IDISHWND,
    TTF_SUBCLASS, TTM_ADDTOOLW, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DestroyWindow, IsWindow, SendMessageW, WINDOW_STYLE,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, PWSTR};

use crate::window::size_of_u32;

/// A tooltip that shows a text while the mouse rests on its owner window.
///
/// The tooltip watches the owner's mouse messages itself (it subclasses the
/// owner), so the owner's window procedure needs no changes. It is destroyed
/// on drop, which must come before the owner goes.
#[derive(Debug)]
pub(crate) struct Tooltip {
    /// The tooltip control.
    hwnd: HWND,
    /// The window the tooltip is for.
    owner: HWND,
    /// The text shown.
    text: String,
}

impl Tooltip {
    /// Makes a tooltip showing `text` over the whole of `owner`; `None` if
    /// the control cannot be made.
    pub(crate) fn new(owner: HWND, text: &str) -> Option<Self> {
        init_controls();
        // SAFETY: asks for the handle of our own executable.
        let instance = unsafe { GetModuleHandleW(None) }.ok()?;
        // Always shown, also while the owner is not active: the taskbar
        // widgets never are.
        let style = WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX);
        // SAFETY: the class name is a static wide string; `owner` owns the
        // control, which goes with it.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                PCWSTR::null(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                Some(owner),
                None,
                Some(instance.into()),
                None,
            )
        }
        .ok()?;
        let tooltip = Self {
            hwnd,
            owner,
            text: text.to_owned(),
        };
        if tooltip.send(TTM_ADDTOOLW, text) {
            Some(tooltip)
        } else {
            // Dropping it destroys the control.
            None
        }
    }

    /// Shows `text` from now on.
    pub(crate) fn set_text(&mut self, text: &str) {
        if text != self.text && self.send(TTM_UPDATETIPTEXTW, text) {
            text.clone_into(&mut self.text);
        }
    }

    /// Sends `message` (add the tool, or change its text) for the whole
    /// owner window with `text`; true if the control took it.
    fn send(&self, message: u32, text: &str) -> bool {
        // The control copies the text, so the buffer may go after the call.
        let mut wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let info = TTTOOLINFOW {
            cbSize: tool_info_size(),
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: self.owner,
            // With TTF_IDISHWND the tool's id is the window it covers.
            uId: self.owner.0.addr(),
            lpszText: PWSTR(wide.as_mut_ptr()),
            ..Default::default()
        };
        let address = std::ptr::from_ref(&info).expose_provenance().cast_signed();
        // SAFETY: `info` and the text it points to outlive the call, which
        // only reads them.
        let result = unsafe { SendMessageW(self.hwnd, message, None, Some(LPARAM(address))) };
        // TTM_UPDATETIPTEXTW returns nothing; only TTM_ADDTOOLW reports a
        // failure (zero).
        message != TTM_ADDTOOLW || result.0 != 0
    }
}

impl Drop for Tooltip {
    fn drop(&mut self) {
        // SAFETY: plain query of a handle.
        if unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            // SAFETY: the control belongs to this thread.
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

/// Registers the tooltip class of the common controls, once per process.
fn init_controls() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of_u32::<INITCOMMONCONTROLSEX>(),
            // The tab classes include the tooltip.
            dwICC: ICC_TAB_CLASSES,
        };
        // A failure shows up when the control is made.
        // SAFETY: `controls` is valid and outlives the call.
        let _ = unsafe { InitCommonControlsEx(&raw const controls) };
    });
}

/// Returns the `cbSize` of a [`TTTOOLINFOW`] without its last field
/// (`lpReserved`), which every version of the common controls takes: version
/// 5, which an executable whose manifest does not ask for version 6 gets
/// (e.g. a test), refuses the full size.
fn tool_info_size() -> u32 {
    u32::try_from(std::mem::offset_of!(TTTOOLINFOW, lpReserved)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_info_size_leaves_out_only_the_reserved_pointer() {
        let full = size_of_u32::<TTTOOLINFOW>();
        let pointer = size_of_u32::<*mut core::ffi::c_void>();

        assert_eq!(tool_info_size(), full - pointer);
    }
}
