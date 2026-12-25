//! The lights of the keyboard: building the requests that set their colors.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/corsair.md`. The keyboard takes colors only while the
//! computer controls it.

use mygearpanel_core::RgbColor;

use crate::protocol::{REPORT_LEN, TARGET_KEYBOARD};

/// How many lights a frame has. Some numbers have no light behind them.
pub const LIGHT_COUNT: usize = 193;

/// Command that writes the first part of the data of an open resource.
const COMMAND_WRITE_DATA: u8 = 0x06;
/// Command that opens a resource.
const COMMAND_OPEN: u8 = 0x0D;
/// Number the driver gives the open lighting resource.
const LIGHTING_HANDLE: u8 = 0x01;
/// The lighting resource.
const LIGHTING_RESOURCE: u8 = 0x22;
/// First data byte of a frame.
const FRAME_FORMAT: u8 = 0x12;
/// Bytes of a frame: its format, then three for each light.
const FRAME_LEN: u16 = 2 + 3 * 193;
/// Where the colors start in a report.
const COLORS_AT: usize = 10;

/// Builds the request that opens the lights for writing. It is needed once
/// after the computer took the control.
// [0] report id 0x00  [1] target 0x08  [2] command 0x0d  [3] handle
// [4..6] resource (little endian)
#[must_use]
pub fn encode_open_lighting() -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_OPEN;
    report[3] = LIGHTING_HANDLE;
    report[4] = LIGHTING_RESOURCE;
    report
}

/// Builds the request that shows `color` on every light of the keyboard.
#[must_use]
pub fn encode_single_color(color: RgbColor) -> [u8; REPORT_LEN] {
    let mut colors = [RgbColor::new(0, 0, 0); LIGHT_COUNT];
    for (light, shown) in colors.iter_mut().enumerate() {
        if has_light(light) {
            *shown = color;
        }
    }
    encode_frame(&colors)
}

/// Builds the request that shows one color per light.
// [0] report id 0x00  [1] target 0x08  [2] command 0x06  [3] handle
// [4..8] data length (little endian)  [8..10] 0x12 0x00
// [10..] red, green and blue of each light
fn encode_frame(colors: &[RgbColor; LIGHT_COUNT]) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_WRITE_DATA;
    report[3] = LIGHTING_HANDLE;
    report[4..6].copy_from_slice(&FRAME_LEN.to_le_bytes());
    report[8] = FRAME_FORMAT;
    for (bytes, color) in report[COLORS_AT..]
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(colors)
    {
        *bytes = [color.r, color.g, color.b];
    }
    report
}

/// Tells whether a light of the keyboard has this number.
const fn has_light(number: usize) -> bool {
    !matches!(
        number,
        0..=3 | 50 | 100 | 103 | 104 | 112 | 113 | 115..=121 | 127 | 129 | 130
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // capture: docs/protocols/captures/corsair-k100-rgb.md, Lighting
    const OPEN: [u8; 6] = [0x00, 0x08, 0x0D, 0x01, 0x22, 0x00];
    const ALL_RED: [u8; 28] = [
        0x00, 0x08, 0x06, 0x01, 0x45, 0x02, 0x00, 0x00, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00,
    ];

    #[test]
    fn encode_open_lighting_matches_capture() {
        let report = encode_open_lighting();

        assert_eq!(report[..6], OPEN);
        assert!(report[6..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn encode_single_color_matches_capture() {
        let report = encode_single_color(RgbColor::new(0xFF, 0x00, 0x00));

        assert_eq!(report[..28], ALL_RED);
    }

    #[test]
    fn encode_single_color_colors_the_last_light_and_nothing_after_it() {
        let report = encode_single_color(RgbColor::new(1, 2, 3));

        let end = COLORS_AT + 3 * LIGHT_COUNT;
        assert_eq!(report[end - 3..end], [1, 2, 3]);
        assert!(report[end..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn encode_single_color_leaves_numbers_without_a_light_dark() {
        let report = encode_single_color(RgbColor::new(1, 2, 3));

        let color = |light: usize| &report[COLORS_AT + 3 * light..][..3];
        assert_eq!(color(127), [0, 0, 0]);
        assert_eq!(color(128), [1, 2, 3]);
        assert_eq!(color(129), [0, 0, 0]);
    }
}
