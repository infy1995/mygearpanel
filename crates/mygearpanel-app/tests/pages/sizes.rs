//! The windows the pages are checked in, with the room a page has in each.

use mygearpanel_app::app::{WINDOW_MIN_SIZE, WINDOW_SIZE};
use mygearpanel_ui::Size;
use mygearpanel_ui::growth::content_dpi;

/// The DPI of a screen at 100 %.
const SCREEN_DPI: u32 = 96;

/// The windows in which a page is laid out differently: the smallest, a new one,
/// one with more room, and those that show everything larger.
pub const WINDOWS: [Size; 8] = [
    room_in(WINDOW_MIN_SIZE),
    room_in(WINDOW_SIZE),
    // Maximized at 125 % on 1920x1080 and at 150 % on 2560x1440.
    room_in(Size::new(1536.0, 784.0)),
    room_in(Size::new(1707.0, 880.0)),
    room_in(Size::new(1600.0, 900.0)),
    LARGE_WINDOW,
    // As high, but much wider.
    room_in(Size::new(3440.0, 1400.0)),
    LARGEST_WINDOW,
];

/// The windows of the design of the bar with the devices, in which it is roomy, tight or
/// scrolls.
pub const BAR_WINDOWS: [Size; 8] = [
    room_in(WINDOW_MIN_SIZE),
    room_in(Size::new(1092.0, 580.0)),
    room_in(Size::new(1280.0, 680.0)),
    room_in(Size::new(1000.0, 860.0)),
    room_in(Size::new(1720.0, 960.0)),
    LARGE_WINDOW,
    room_in(Size::new(3440.0, 1400.0)),
    LARGEST_WINDOW,
];

/// A window with a client area of 2560x1400 on a screen at 100 %. A maximized one on a
/// screen of 2560x1440 is a little lower.
pub const LARGE_WINDOW: Size = room_in(Size::new(2560.0, 1400.0));

/// A window with a client area of 3840x2100 on a screen at 100 %, with the most room.
pub const LARGEST_WINDOW: Size = room_in(Size::new(3840.0, 2100.0));

/// Returns the size a page is laid out for in a window whose client area is `window`: a large
/// one shows it larger, so it has less room than that.
#[expect(clippy::cast_precision_loss, reason = "a DPI is a small number")]
pub const fn room_in(window: Size) -> Size {
    let scale = content_dpi(SCREEN_DPI, window) as f32 / SCREEN_DPI as f32;
    Size::new(window.width / scale, window.height / scale)
}
