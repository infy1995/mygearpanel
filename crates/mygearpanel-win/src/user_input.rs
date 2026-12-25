//! Keys and scrolling sent to Windows as if the user had made them.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};

use crate::Error;

/// How far Windows scrolls for one step of a wheel (`WHEEL_DELTA`).
const STEP: i32 = 120;

/// One thing the user could have done with a keyboard or a mouse wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserInput {
    /// The key with this virtual-key code goes down.
    KeyDown(u16),
    /// The key with this virtual-key code goes up.
    KeyUp(u16),
    /// The wheel turns by this many steps; positive is away from the user.
    Scroll(i32),
    /// The wheel tilts by this many steps; positive is to the right.
    ScrollSideways(i32),
}

/// Sends `inputs` to the program the user works with, with nothing else in
/// between.
///
/// Windows keeps them from programs that run as administrator, without an
/// error.
///
/// # Errors
///
/// Returns [`Error::Windows`] if Windows took none or only some of them.
pub fn send_input(inputs: &[UserInput]) -> Result<(), Error> {
    let inputs: Vec<INPUT> = inputs.iter().copied().map(native).collect();
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(0);
    // SAFETY: the slice holds initialized `INPUT`s of the size passed.
    let sent = unsafe { SendInput(&inputs, size) };
    if usize::try_from(sent) == Ok(inputs.len()) {
        Ok(())
    } else {
        Err(windows::core::Error::from_thread().into())
    }
}

/// Returns `input` as Windows takes it.
fn native(input: UserInput) -> INPUT {
    match input {
        UserInput::KeyDown(code) => key(code, KEYBD_EVENT_FLAGS(0)),
        UserInput::KeyUp(code) => key(code, KEYEVENTF_KEYUP),
        UserInput::Scroll(steps) => wheel(steps, MOUSEEVENTF_WHEEL),
        UserInput::ScrollSideways(steps) => wheel(steps, MOUSEEVENTF_HWHEEL),
    }
}

fn key(code: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    // SAFETY: the function takes plain numbers and touches no memory of ours.
    let scan = unsafe { MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_VSC) };
    let extended = if is_extended(code) {
        KEYEVENTF_EXTENDEDKEY
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                // Some games read the scan code and not the key.
                wScan: u16::try_from(scan).unwrap_or(0),
                dwFlags: flags | extended,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn wheel(steps: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                // Windows reads a signed number in this field.
                mouseData: steps.saturating_mul(STEP).cast_unsigned(),
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Tells whether Windows wants the key with this virtual-key code marked as
/// one of the keys that keyboards got later: the block above the arrows, the
/// arrows, the Windows and right-hand modifier keys, divide on the number pad
/// and the media keys.
const fn is_extended(code: u16) -> bool {
    matches!(
        code,
        0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0xA3 | 0xA5..=0xB7
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the key data of `input`. Nothing is sent to Windows here.
    fn key_data(input: UserInput) -> KEYBDINPUT {
        let native = native(input);
        assert_eq!(native.r#type, INPUT_KEYBOARD);
        // SAFETY: the type says that the keyboard field is the one in use.
        unsafe { native.Anonymous.ki }
    }

    fn wheel_data(input: UserInput) -> MOUSEINPUT {
        let native = native(input);
        assert_eq!(native.r#type, INPUT_MOUSE);
        // SAFETY: the type says that the mouse field is the one in use.
        unsafe { native.Anonymous.mi }
    }

    #[test]
    fn native_key_up_differs_from_down_by_its_flag() {
        let down = key_data(UserInput::KeyDown(0x7C));
        let up = key_data(UserInput::KeyUp(0x7C));

        assert_eq!(down.wVk, VIRTUAL_KEY(0x7C));
        assert_eq!(down.dwFlags, KEYBD_EVENT_FLAGS(0));
        assert_eq!(up.wVk, VIRTUAL_KEY(0x7C));
        assert_eq!(up.dwFlags, KEYEVENTF_KEYUP);
    }

    #[test]
    fn native_media_key_is_extended() {
        assert_eq!(
            key_data(UserInput::KeyDown(0xAF)).dwFlags,
            KEYEVENTF_EXTENDEDKEY
        );
    }

    #[test]
    fn native_scroll_down_is_a_negative_number() {
        let data = wheel_data(UserInput::Scroll(-2));

        assert_eq!(data.mouseData.cast_signed(), -240);
        assert_eq!(data.dwFlags, MOUSEEVENTF_WHEEL);
        assert_eq!(
            wheel_data(UserInput::ScrollSideways(1)).dwFlags,
            MOUSEEVENTF_HWHEEL
        );
    }
}
