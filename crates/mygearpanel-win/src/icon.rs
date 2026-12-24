//! The window icon, loaded from the icon resource of the executable.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON,
    SM_CXSMICON, SYSTEM_METRICS_INDEX, SendMessageW, WM_SETICON,
};
use windows::core::PCWSTR;

/// The big (Alt+Tab, taskbar) and small (title bar) icon of a window, sized
/// for one DPI.
///
/// Both icons are owned and destroyed on drop, so the window must stop
/// using them first: replace them with newer ones, or destroy the window.
pub(crate) struct WindowIcons {
    big: HICON,
    small: HICON,
}

impl WindowIcons {
    /// Loads the icon resource `resource_id` of the executable at the sizes
    /// Windows uses for `dpi`.
    ///
    /// Returns `None` if the executable has no such icon; the window then
    /// keeps the default icon.
    pub(crate) fn load(resource_id: u16, dpi: u32) -> Option<Self> {
        let big = load_icon(resource_id, SM_CXICON, dpi)?;
        let Some(small) = load_icon(resource_id, SM_CXSMICON, dpi) else {
            destroy_icon(big);
            return None;
        };
        Some(Self { big, small })
    }

    /// Makes `hwnd` show these icons.
    pub(crate) fn apply(&self, hwnd: HWND) {
        for (kind, icon) in [(ICON_BIG, self.big), (ICON_SMALL, self.small)] {
            let icon = LPARAM(icon.0.expose_provenance().cast_signed());
            // The result is the previous icon of the window, which is either
            // the system default or one we still own.
            // SAFETY: `hwnd` is our window and `icon` a valid icon that
            // outlives its use (see the type's docs).
            let _ =
                unsafe { SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(icon)) };
        }
    }
}

impl Drop for WindowIcons {
    fn drop(&mut self) {
        destroy_icon(self.big);
        destroy_icon(self.small);
    }
}

/// Loads the icon resource `resource_id` at the size `metric` has at `dpi`.
pub(crate) fn load_icon(resource_id: u16, metric: SYSTEM_METRICS_INDEX, dpi: u32) -> Option<HICON> {
    // SAFETY: plain query without pointers.
    let side = unsafe { GetSystemMetricsForDpi(metric, dpi) };
    // SAFETY: asks for the handle of our own executable.
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    // A resource id goes where the name would, as the pointer value
    // (MAKEINTRESOURCE in winuser.h).
    let name = PCWSTR(std::ptr::without_provenance(usize::from(resource_id)));
    // SAFETY: `name` is an integer resource id, which LoadImageW recognizes
    // by its value and never dereferences.
    let handle = unsafe {
        LoadImageW(
            Some(instance.into()),
            name,
            IMAGE_ICON,
            side,
            side,
            LR_DEFAULTCOLOR,
        )
    }
    .ok()?;
    Some(HICON(handle.0))
}

/// Frees an icon loaded by [`load_icon`] once nothing uses it.
pub(crate) fn destroy_icon(icon: HICON) {
    // Fails only for an invalid handle, and ours are valid.
    // SAFETY: `icon` was loaded by `load_icon` and is no longer in use.
    let _ = unsafe { DestroyIcon(icon) };
}
