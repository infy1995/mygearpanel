//! Keys, mouse buttons and scrolling sent to Windows as if the user had made them.

use mygearpanel_core::PointerButton;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_CAPITAL, VK_NUMLOCK,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_SWAPBUTTON, XBUTTON1, XBUTTON2,
};

/// How far Windows scrolls for one step of a wheel (`WHEEL_DELTA`).
const STEP: i32 = 120;

/// One thing the user could have done with a keyboard or a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserInput {
    /// The key with this virtual-key code goes down.
    KeyDown(u16),
    /// The key with this virtual-key code goes up.
    KeyUp(u16),
    /// The button of the mouse goes down.
    ///
    /// Where the user swapped the buttons, Windows swaps this one too, as it does for a
    /// real mouse: the left one then opens a menu.
    ButtonDown(PointerButton),
    /// The button of the mouse goes up.
    ButtonUp(PointerButton),
    /// The wheel turns by this many steps; positive is away from the user.
    Scroll(i32),
    /// The wheel tilts by this many steps; positive is to the right.
    ScrollSideways(i32),
}

/// Sends `inputs` to the program the user works with, with nothing else in
/// between. Returns how many of them Windows took, the first ones.
///
/// Windows keeps them from programs that run as administrator, and the number
/// does not tell that.
pub fn send_input(inputs: &[UserInput]) -> usize {
    let inputs: Vec<INPUT> = inputs.iter().copied().map(native).collect();
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(0);
    // SAFETY: the slice holds initialized `INPUT`s of the size passed.
    let sent = unsafe { SendInput(&inputs, size) };
    usize::try_from(sent).unwrap_or(0)
}

/// Tells whether Caps Lock is on, as far as Windows has told the calling thread.
///
/// Windows switches it when the key goes down, so soon after a key press the
/// answer may still be the old one.
// `GetAsyncKeyState` does not tell a toggle. Microsoft promises that the answer
// of `GetKeyState` changes as a thread reads key messages from its queue. It
// promises nothing for a thread that reads none, as the device worker. That the
// answer is fresh there too is proved only on a real keyboard.
#[must_use]
pub fn is_caps_lock_on() -> bool {
    // SAFETY: plain query without memory of ours.
    let state = unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) };
    is_toggled(state)
}

/// Returns the mouse button that opens things: the left one, or the right one where the user
/// swapped the buttons.
#[must_use]
pub fn main_button() -> PointerButton {
    // SAFETY: plain query without memory of ours.
    let is_swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    if is_swapped {
        PointerButton::Right
    } else {
        PointerButton::Left
    }
}

/// Tells whether Num Lock is on, as far as this thread has read its messages.
pub(crate) fn is_num_lock_on() -> bool {
    // SAFETY: plain query without memory of ours.
    let state = unsafe { GetKeyState(i32::from(VK_NUMLOCK.0)) };
    is_toggled(state)
}

/// Tells whether a key with this `state` of `GetKeyState` is switched on. The
/// highest bit only says that it is down.
const fn is_toggled(state: i16) -> bool {
    state & 1 != 0
}

/// Returns `input` as Windows takes it.
fn native(input: UserInput) -> INPUT {
    match input {
        UserInput::KeyDown(code) => key(code, KEYBD_EVENT_FLAGS(0)),
        UserInput::KeyUp(code) => key(code, KEYEVENTF_KEYUP),
        UserInput::ButtonDown(it) => button(it, true),
        UserInput::ButtonUp(it) => button(it, false),
        UserInput::Scroll(steps) => wheel(steps, MOUSEEVENTF_WHEEL),
        UserInput::ScrollSideways(steps) => wheel(steps, MOUSEEVENTF_HWHEEL),
    }
}

fn key(code: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let scan = scan_code(code);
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
                wScan: scan,
                dwFlags: flags | extended,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn button(button: PointerButton, is_down: bool) -> INPUT {
    let (down, up, data) = match button {
        PointerButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        PointerButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        PointerButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        PointerButton::Back => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1),
        PointerButton::Forward => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2),
    };
    mouse(u32::from(data), if is_down { down } else { up })
}

fn wheel(steps: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    // Windows reads a signed number in this field.
    mouse(steps.saturating_mul(STEP).cast_unsigned(), flags)
}

fn mouse(data: u32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Returns the scan code of the key with this virtual-key code, 0 if it has
/// none. A prefix is left out ([`is_extended`]).
pub(crate) fn scan_code(code: u16) -> u16 {
    match code {
        // Pause: Windows returns none, because its code has the prefix 0xE1.
        // Without it the key differs from Num Lock by its flag.
        0x13 => 0x45,
        // Print Screen: Windows returns SysRq, which is Alt + Print Screen.
        0x2C => 0x37,
        _ => {
            // SAFETY: the function takes plain numbers and touches no memory
            // of ours.
            let scan = unsafe { MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_VSC) };
            u16::try_from(scan).unwrap_or(0)
        }
    }
}

/// Tells whether Windows wants the key with this virtual-key code marked as
/// one of the keys that keyboards got later: the block above the arrows, the
/// arrows, Print Screen, Num Lock, the Windows, Menu and right-hand modifier
/// keys except Shift, divide on the number pad and the media keys.
pub(crate) const fn is_extended(code: u16) -> bool {
    matches!(
        code,
        0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5..=0xB7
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

    fn mouse_data(input: UserInput) -> MOUSEINPUT {
        let native = native(input);
        assert_eq!(native.r#type, INPUT_MOUSE);
        // SAFETY: the type says that the mouse field is the one in use.
        unsafe { native.Anonymous.mi }
    }

    #[test]
    fn is_toggled_reads_the_lowest_bit_only() {
        assert!(is_toggled(1));
        assert!(is_toggled(i16::MIN + 1), "on and held");
        assert!(!is_toggled(0));
        assert!(!is_toggled(i16::MIN), "off and held");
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
    fn native_keys_have_the_scan_codes_of_a_keyboard() {
        // Source: Microsoft, "Keyboard Input Overview", scan codes; `true`
        // is the prefix 0xE0.
        let keys = [
            ("Pause", 0x13, 0x45, false),
            ("Num Lock", 0x90, 0x45, true),
            ("Print Screen", 0x2C, 0x37, true),
            ("Scroll Lock", 0x91, 0x46, false),
            ("Page Up", 0x21, 0x49, true),
            ("Page Down", 0x22, 0x51, true),
            ("End", 0x23, 0x4F, true),
            ("Home", 0x24, 0x47, true),
            ("Left", 0x25, 0x4B, true),
            ("Up", 0x26, 0x48, true),
            ("Right", 0x27, 0x4D, true),
            ("Down", 0x28, 0x50, true),
            ("Insert", 0x2D, 0x52, true),
            ("Delete", 0x2E, 0x53, true),
            ("Windows", 0x5B, 0x5B, true),
            ("Menu", 0x5D, 0x5D, true),
            ("left Ctrl", 0xA2, 0x1D, false),
            ("right Ctrl", 0xA3, 0x1D, true),
            ("left Alt", 0xA4, 0x38, false),
            ("right Alt", 0xA5, 0x38, true),
            ("left Shift", 0xA0, 0x2A, false),
            ("right Shift", 0xA1, 0x36, false),
            ("number pad /", 0x6F, 0x35, true),
            ("number pad *", 0x6A, 0x37, false),
            ("number pad 0", 0x60, 0x52, false),
            ("number pad 7", 0x67, 0x47, false),
            ("number pad 9", 0x69, 0x49, false),
        ];
        for (name, code, scan, is_extended) in keys {
            let data = key_data(UserInput::KeyDown(code));

            assert_eq!(data.wScan, scan, "{name}");
            assert_eq!(
                data.dwFlags.contains(KEYEVENTF_EXTENDEDKEY),
                is_extended,
                "{name}"
            );
        }
    }

    #[test]
    fn native_media_key_is_extended() {
        assert_eq!(
            key_data(UserInput::KeyDown(0xAF)).dwFlags,
            KEYEVENTF_EXTENDEDKEY
        );
    }

    #[test]
    fn native_buttons_have_their_flags() {
        // Source: Microsoft, `MOUSEINPUT`.
        for (button, down, up, data) in [
            (PointerButton::Left, 0x0002, 0x0004, 0),
            (PointerButton::Right, 0x0008, 0x0010, 0),
            (PointerButton::Middle, 0x0020, 0x0040, 0),
            (PointerButton::Back, 0x0080, 0x0100, 1),
            (PointerButton::Forward, 0x0080, 0x0100, 2),
        ] {
            let pressed = mouse_data(UserInput::ButtonDown(button));
            let released = mouse_data(UserInput::ButtonUp(button));

            assert_eq!(pressed.dwFlags, MOUSE_EVENT_FLAGS(down), "{button:?}");
            assert_eq!(released.dwFlags, MOUSE_EVENT_FLAGS(up), "{button:?}");
            assert_eq!([pressed.mouseData, released.mouseData], [data; 2]);
        }
    }

    #[test]
    fn native_scroll_down_is_a_negative_number() {
        let data = mouse_data(UserInput::Scroll(-2));

        assert_eq!(data.mouseData.cast_signed(), -240);
        assert_eq!(data.dwFlags, MOUSEEVENTF_WHEEL);
        assert_eq!(
            mouse_data(UserInput::ScrollSideways(1)).dwFlags,
            MOUSEEVENTF_HWHEEL
        );
    }
}
