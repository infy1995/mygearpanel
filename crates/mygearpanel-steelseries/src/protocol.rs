//! Pure functions that build SteelSeries Apex HID reports.

use mygearpanel_core::{Brightness, Error, Result, RgbColor};

use crate::models::KeyIdRange;

/// Windows HID report ID for unnumbered reports on `MI_01`.
pub const OLED_REPORT_ID: u8 = 0x00;

/// Command byte for updating the 128×40 monochrome OLED framebuffer.
pub const OLED_COMMAND: u8 = 0x61;

/// Length of a 128×40 1-bit monochrome OLED bitmap, in bytes.
pub const OLED_PIXELS_LEN: usize = 640;

/// Total length of the Windows HID feature report (`report ID + 0x61 + 640 + 0x00`).
pub const OLED_REPORT_LEN: usize = 643;

/// Command byte for setting per-key RGB colors directly in RAM (volatile).
pub const DIRECT_LIGHTING_COMMAND: u8 = 0x3A;

/// Command byte for clearing the direct RGB override and returning to onboard lighting.
pub const ONBOARD_LIGHTING_COMMAND: u8 = 0x3B;

/// Total length of the Windows HID feature report for direct RGB lighting.
pub const DIRECT_LIGHTING_REPORT_LEN: usize = 643;

/// Total length of the Windows HID output report for onboard lighting restore.
pub const ONBOARD_LIGHTING_REPORT_LEN: usize = 65;

/// Maximum number of keys that fit in one `0x3A` feature report: `(643 - 3) / 4 = 160`.
pub const MAX_DIRECT_LIGHTING_KEYS: usize = (DIRECT_LIGHTING_REPORT_LEN - 3) / 4;

/// Builds the 643-byte HID feature report that draws `pixels` on the OLED display.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `pixels.len()` is not [`OLED_PIXELS_LEN`].
// [0] report id 0x00  [1] command 0x61  [2..642] 128x40 row-major bitmap  [642] trailing 0x00
pub fn encode_oled_frame(pixels: &[u8]) -> Result<[u8; OLED_REPORT_LEN]> {
    if pixels.len() != OLED_PIXELS_LEN {
        return Err(Error::Protocol {
            message: format!(
                "OLED bitmap must be {OLED_PIXELS_LEN} bytes, got {}",
                pixels.len()
            ),
        });
    }
    let mut report = [0_u8; OLED_REPORT_LEN];
    report[0] = OLED_REPORT_ID;
    report[1] = OLED_COMMAND;
    report[2..2 + OLED_PIXELS_LEN].copy_from_slice(pixels);
    Ok(report)
}

/// Builds the 643-byte HID feature report that lights every key in
/// `key_ranges` with `color` scaled by `brightness`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if a range ends before its start, the key list
/// is empty, or it exceeds [`MAX_DIRECT_LIGHTING_KEYS`].
// [0] report id 0x00  [1] command 0x3A  [2] key count  [3..3+4*n] n x [key_id, R, G, B]  [3+4*n..643] 0x00
pub fn encode_direct_lighting(
    key_ranges: &[KeyIdRange],
    color: RgbColor,
    brightness: Brightness,
) -> Result<[u8; DIRECT_LIGHTING_REPORT_LEN]> {
    let scaled = color.scale(brightness);
    let mut report = [0_u8; DIRECT_LIGHTING_REPORT_LEN];
    report[0] = OLED_REPORT_ID;
    report[1] = DIRECT_LIGHTING_COMMAND;
    let mut count = 0_usize;
    for range in key_ranges {
        if range.first > range.last {
            return Err(Error::Protocol {
                message: format!(
                    "key ID range 0x{:02x}..=0x{:02x} ends before its start",
                    range.first, range.last
                ),
            });
        }
        for key_id in range.first..=range.last {
            if count >= MAX_DIRECT_LIGHTING_KEYS {
                return Err(Error::Protocol {
                    message: format!(
                        "direct RGB lighting supports at most {MAX_DIRECT_LIGHTING_KEYS} keys"
                    ),
                });
            }
            let offset = 3 + count * 4;
            report[offset] = key_id;
            report[offset + 1] = scaled.r;
            report[offset + 2] = scaled.g;
            report[offset + 3] = scaled.b;
            count += 1;
        }
    }
    if count == 0 {
        return Err(Error::Protocol {
            message: "direct RGB lighting needs at least one key ID".to_owned(),
        });
    }
    report[2] = u8::try_from(count).map_err(|_| Error::Protocol {
        message: format!("direct RGB key count {count} exceeds u8::MAX"),
    })?;
    Ok(report)
}

/// Builds the 65-byte HID output report that restores the keyboard's onboard
/// lighting profile.
// [0] report id 0x00  [1] command 0x3B  [2..65] 0x00
#[must_use]
pub const fn encode_onboard_lighting() -> [u8; ONBOARD_LIGHTING_REPORT_LEN] {
    let mut report = [0_u8; ONBOARD_LIGHTING_REPORT_LEN];
    report[0] = OLED_REPORT_ID;
    report[1] = ONBOARD_LIGHTING_COMMAND;
    report
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::models::MODELS;

    #[test]
    fn encode_oled_frame_matches_captured_test_pattern() {
        // capture: docs/protocols/captures/steelseries-apex-pro.md, OLED frame update (0x61), Top two rows lit
        let mut pixels = [0_u8; OLED_PIXELS_LEN];
        pixels[..32].fill(0xFF);

        let report = encode_oled_frame(&pixels).unwrap();

        assert_eq!(report[0], 0x00);
        assert_eq!(report[1], 0x61);
        assert_eq!(&report[2..34], &[0xFF; 32]);
        assert!(report[34..].iter().all(|&byte| byte == 0x00));
        assert_eq!(report.len(), OLED_REPORT_LEN);
    }

    #[test]
    fn encode_oled_frame_all_zeros_matches_captured_clear() {
        // capture: docs/protocols/captures/steelseries-apex-pro.md, OLED frame update (0x61), Clear OLED
        let report = encode_oled_frame(&[0_u8; OLED_PIXELS_LEN]).unwrap();

        assert_eq!(report[0], 0x00);
        assert_eq!(report[1], 0x61);
        assert!(report[2..].iter().all(|&byte| byte == 0x00));
    }

    #[test]
    fn encode_oled_frame_rejects_wrong_length() {
        for bad_len in [0, OLED_PIXELS_LEN - 1, OLED_PIXELS_LEN + 1] {
            let err = encode_oled_frame(&vec![0_u8; bad_len]).unwrap_err();

            assert!(
                matches!(err, Error::Protocol { .. }),
                "unexpected error for len {bad_len}: {err:?}"
            );
        }
    }

    #[test]
    fn apex_pro_key_ranges_expand_to_112_ascending_unique_keys() {
        let ranges = MODELS[0].lighting_key_ranges;
        let ids: Vec<u8> = ranges
            .iter()
            .flat_map(|range| range.first..=range.last)
            .collect();
        let unique: HashSet<u8> = ids.iter().copied().collect();

        assert_eq!(ids.len(), 112);
        assert_eq!(unique.len(), 112);
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        for key in [
            0x1A, 0x04, 0x16, 0x07, // WASD
            0x2B, 0x39, 0xE1, 0xE3, 0x1D, 0xE6, 0x3A, 0x42, 0x43, 0x46, // 10-key verification
            0x31, 0x53, 0x64, 0x87, 0xF0, 0xFB,
        ] {
            assert!(unique.contains(&key), "missing key id 0x{key:02x}");
        }
    }

    #[test]
    fn encode_direct_lighting_matches_captured_112_key_dim_cyan() {
        // capture: docs/protocols/captures/steelseries-apex-pro.md, Direct RGB (0x3A), Full 112-key test
        let report = encode_direct_lighting(
            MODELS[0].lighting_key_ranges,
            RgbColor::new(0x00, 0x40, 0x80),
            Brightness::FULL,
        )
        .unwrap();

        assert_eq!(report.len(), DIRECT_LIGHTING_REPORT_LEN);
        assert_eq!(
            &report[0..11],
            &[
                0x00, 0x3A, 0x70, 0x04, 0x00, 0x40, 0x80, 0x05, 0x00, 0x40, 0x80
            ]
        );
        assert_eq!(&report[447..451], &[0xFB, 0x00, 0x40, 0x80]);
        assert!(report[451..].iter().all(|&byte| byte == 0x00));
    }

    #[test]
    fn encode_direct_lighting_scales_channels_by_brightness() {
        let half = encode_direct_lighting(
            MODELS[0].lighting_key_ranges,
            RgbColor::new(0x00, 0x80, 0xFF),
            Brightness::new(50).unwrap(),
        )
        .unwrap();
        let off = encode_direct_lighting(
            MODELS[0].lighting_key_ranges,
            RgbColor::new(0xFF, 0xFF, 0xFF),
            Brightness::new(0).unwrap(),
        )
        .unwrap();

        assert_eq!(&half[3..7], &[0x04, 0x00, 0x40, 0x80]);
        assert_eq!(&off[3..7], &[0x04, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn encode_direct_lighting_rejects_empty_reversed_or_oversized_key_ranges() {
        let color = RgbColor::new(0x10, 0x20, 0x30);

        assert!(matches!(
            encode_direct_lighting(&[], color, Brightness::FULL),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            encode_direct_lighting(&[KeyIdRange::new(0x10, 0x05)], color, Brightness::FULL),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            encode_direct_lighting(&[KeyIdRange::new(0x00, 0xA0)], color, Brightness::FULL),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn encode_onboard_lighting_matches_captured_restore() {
        // capture: docs/protocols/captures/steelseries-apex-pro.md, Return to onboard lighting (0x3B)
        let report = encode_onboard_lighting();

        assert_eq!(report.len(), ONBOARD_LIGHTING_REPORT_LEN);
        assert_eq!(report[0], 0x00);
        assert_eq!(report[1], 0x3B);
        assert!(report[2..].iter().all(|&byte| byte == 0x00));
    }
}
