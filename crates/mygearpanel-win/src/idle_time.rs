//! How long nobody has used the computer.

use std::time::Duration;

use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Returns the time since the last key press or mouse move in this session,
/// but not what it was; `None` if Windows cannot tell.
#[must_use]
pub fn idle_time() -> Option<Duration> {
    let mut info = LASTINPUTINFO {
        cbSize: u32::try_from(size_of::<LASTINPUTINFO>()).ok()?,
        dwTime: 0,
    };
    // SAFETY: the pointer is to a local that outlives the call, and its size is set.
    let is_known = unsafe { GetLastInputInfo(&raw mut info) }.as_bool();
    // SAFETY: the function takes nothing and only returns a number.
    let now = unsafe { GetTickCount() };
    // Both count milliseconds and start again at zero after 49.7 days.
    is_known.then(|| Duration::from_millis(now.wrapping_sub(info.dwTime).into()))
}
