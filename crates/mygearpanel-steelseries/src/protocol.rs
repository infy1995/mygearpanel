//! Pure functions that build and parse SteelSeries HID reports.

use mygearpanel_core::{Battery, Brightness, Error, Result, RgbColor};

use crate::models::KeyIdRange;

/// Windows HID report ID for unnumbered reports on `MI_01` and `MI_03`.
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

/// Windows HID report ID for unnumbered headset reports on `MI_03` and `MI_05`.
pub const HEADSET_REPORT_ID: u8 = 0x00;

/// Total length of a Windows HID input or output report for the Arctis Nova 7 transmitter.
pub const HEADSET_REPORT_LEN: usize = 65;

/// Command byte for querying Arctis Nova 7 status (`MI_03`).
pub const HEADSET_STATUS_COMMAND: u8 = 0xB0;

/// Notification event byte for battery percentage changes (`MI_05`).
pub const HEADSET_EVENT_BATTERY: u8 = 0xB7;

/// Notification event byte for headset link state changes (`MI_05`).
pub const HEADSET_EVENT_LINK: u8 = 0xB9;

/// Notification event byte for charging state changes (`MI_05`).
pub const HEADSET_EVENT_CHARGING: u8 = 0xBB;

const HEADSET_LINK_DISCONNECTED: u8 = 0x02;
const HEADSET_LINK_CONNECTED: u8 = 0x03;
const HEADSET_CHARGING: u8 = 0x01;
const HEADSET_DISCHARGING: u8 = 0x03;

/// Decoded answer to a headset status query (`0xB0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadsetStatus {
    /// Headset is connected; carries its battery state.
    Connected(Battery),
    /// Headset is disconnected or reconnecting; battery and charging bytes are ignored.
    Disconnected,
}

/// Decoded unsolicited notification from the headset transmitter (`MI_05`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadsetNotification {
    /// Headset connected to the transmitter (`0xB9 0x03`).
    Connected,
    /// Headset disconnected from the transmitter (`0xB9 0x02`).
    Disconnected,
    /// Battery charge percentage changed (`0xB7 <0..=100>`).
    BatteryPercent(u8),
    /// Charging state changed (`0xBB 0x01` charging, `0xBB 0x03` discharging).
    Charging(bool),
}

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

/// Builds the 65-byte HID output report that queries the Arctis Nova 7 status (`0xB0`).
// [0] report id 0x00  [1] command 0xB0  [2..65] 0x00
#[must_use]
pub const fn encode_headset_status_request() -> [u8; HEADSET_REPORT_LEN] {
    let mut report = [0_u8; HEADSET_REPORT_LEN];
    report[0] = HEADSET_REPORT_ID;
    report[1] = HEADSET_STATUS_COMMAND;
    report
}

/// Tells whether `report` is a Windows HID reply to a headset status query (`0xB0`).
// [0] report id 0x00  [1] command 0xB0
#[must_use]
pub fn is_headset_status_reply(report: &[u8]) -> bool {
    report.len() >= 2 && report[0] == HEADSET_REPORT_ID && report[1] == HEADSET_STATUS_COMMAND
}

/// Parses an Arctis Nova 7 status reply (`0xB0`) read from Windows HID (`MI_03`).
///
/// Battery and charging bytes are only valid while link state (`report[2]`) is
/// `0x03` (see `docs/protocols/steelseries.md`, "Status (`0xB0`)").
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the report is too short, has the wrong report
/// ID or command echo, reports an unknown link state, or reports a battery
/// percentage above 100.
// [0] report id 0x00  [1] 0xB0  [2] link state  [3] battery %  [4] charging state  [...]
pub fn decode_headset_status(report: &[u8]) -> Result<HeadsetStatus> {
    if report.len() < 5 {
        return Err(Error::Protocol {
            message: format!(
                "headset status reply must be at least 5 bytes, got {}",
                report.len()
            ),
        });
    }
    if report[0] != HEADSET_REPORT_ID {
        return Err(Error::Protocol {
            message: format!(
                "expected headset report ID 0x{HEADSET_REPORT_ID:02x}, got 0x{:02x}",
                report[0]
            ),
        });
    }
    if report[1] != HEADSET_STATUS_COMMAND {
        return Err(Error::Protocol {
            message: format!(
                "expected headset status command 0x{HEADSET_STATUS_COMMAND:02x}, got 0x{:02x}",
                report[1]
            ),
        });
    }
    match report[2] {
        HEADSET_LINK_DISCONNECTED => Ok(HeadsetStatus::Disconnected),
        HEADSET_LINK_CONNECTED => {
            Battery::new(report[3], report[4] == HEADSET_CHARGING).map(HeadsetStatus::Connected)
        }
        other => Err(Error::Protocol {
            message: format!("unknown headset link state 0x{other:02x}"),
        }),
    }
}

/// Parses a connection, battery, or charging notification read from Windows HID (`MI_05`).
///
/// Returns `None` for unrelated reports (such as `ChatMix` `0x45`, mic mute
/// `0x52`, or echoed `0xB0` replies) and for unrecognized payloads.
// [0] report id 0x00  [1] event byte  [2] value byte  [...]
#[must_use]
pub fn decode_headset_notification(report: &[u8]) -> Option<HeadsetNotification> {
    if report.len() < 3 || report[0] != HEADSET_REPORT_ID {
        return None;
    }
    match report[1] {
        HEADSET_EVENT_LINK => match report[2] {
            HEADSET_LINK_DISCONNECTED => Some(HeadsetNotification::Disconnected),
            HEADSET_LINK_CONNECTED => Some(HeadsetNotification::Connected),
            _ => None,
        },
        HEADSET_EVENT_BATTERY => {
            (report[2] <= 100).then_some(HeadsetNotification::BatteryPercent(report[2]))
        }
        HEADSET_EVENT_CHARGING => match report[2] {
            HEADSET_CHARGING => Some(HeadsetNotification::Charging(true)),
            HEADSET_DISCHARGING => Some(HeadsetNotification::Charging(false)),
            _ => None,
        },
        _ => None,
    }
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

    #[test]
    fn encode_headset_status_request_matches_capture() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback, Status (b0)
        let report = encode_headset_status_request();

        assert_eq!(report.len(), HEADSET_REPORT_LEN);
        assert_eq!(report[0], 0x00);
        assert_eq!(report[1], 0xB0);
        assert!(report[2..].iter().all(|&byte| byte == 0x00));
    }

    #[test]
    fn is_headset_status_reply_matches_only_0xb0_reports() {
        assert!(is_headset_status_reply(&[0x00, 0xB0, 0x03, 0x30, 0x03]));
        assert!(!is_headset_status_reply(&[0x00, 0x45, 0x64, 0x64]));
        assert!(!is_headset_status_reply(&[0x01, 0xB0, 0x03]));
        assert!(!is_headset_status_reply(&[0x00]));
    }

    #[test]
    fn decode_headset_status_matches_captured_connected_replies() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback, Status (b0)
        let discharging = [0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64];
        assert_eq!(
            decode_headset_status(&discharging).unwrap(),
            HeadsetStatus::Connected(Battery::new(48, false).unwrap())
        );

        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications, USB-C charging cable plugged in
        let charging = [0x00, 0xB0, 0x03, 0x32, 0x01, 0x64, 0x64];
        assert_eq!(
            decode_headset_status(&charging).unwrap(),
            HeadsetStatus::Connected(Battery::new(50, true).unwrap())
        );
    }

    #[test]
    fn decode_headset_status_treats_both_captured_offline_replies_as_disconnected() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications, Headset switched off
        let first = [0x00, 0xB0, 0x02, 0x2F, 0x00, 0x64, 0x64, 0x00, 0x00, 0x01];
        let second = [0x00, 0xB0, 0x02, 0x30, 0x03, 0x64, 0x64];

        assert_eq!(
            decode_headset_status(&first).unwrap(),
            HeadsetStatus::Disconnected
        );
        assert_eq!(
            decode_headset_status(&second).unwrap(),
            HeadsetStatus::Disconnected
        );
    }

    #[test]
    fn decode_headset_status_rejects_invalid_reports() {
        assert!(matches!(
            decode_headset_status(&[0x00, 0xB0, 0x03, 0x30]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_status(&[0x01, 0xB0, 0x03, 0x30, 0x03]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_status(&[0x00, 0x20, 0x07, 0x00, 0x01]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_status(&[0x00, 0xB0, 0x04, 0x30, 0x03]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_status(&[0x00, 0xB0, 0x03, 0x65, 0x03]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_headset_notification_matches_captured_events() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications
        assert_eq!(
            decode_headset_notification(&[0x00, 0xB7, 0x2F]),
            Some(HeadsetNotification::BatteryPercent(47))
        );
        assert_eq!(
            decode_headset_notification(&[0x00, 0xB7, 0x31]),
            Some(HeadsetNotification::BatteryPercent(49))
        );
        assert_eq!(
            decode_headset_notification(&[0x00, 0xB7, 0x32]),
            Some(HeadsetNotification::BatteryPercent(50))
        );
        assert_eq!(
            decode_headset_notification(&[0x00, 0xB9, 0x02]),
            Some(HeadsetNotification::Disconnected)
        );
        assert_eq!(
            decode_headset_notification(&[0x00, 0xB9, 0x03]),
            Some(HeadsetNotification::Connected)
        );
        assert_eq!(
            decode_headset_notification(&[0x00, 0xBB, 0x01]),
            Some(HeadsetNotification::Charging(true))
        );
        assert_eq!(
            decode_headset_notification(&[0x00, 0xBB, 0x03]),
            Some(HeadsetNotification::Charging(false))
        );
    }

    #[test]
    fn decode_headset_notification_ignores_unrelated_and_invalid_reports() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Headset controls
        assert_eq!(decode_headset_notification(&[0x00, 0x45, 0x64, 0x64]), None);
        assert_eq!(decode_headset_notification(&[0x00, 0x52, 0x00, 0x01]), None);
        assert_eq!(
            decode_headset_notification(&[0x00, 0xB0, 0x03, 0x30, 0x03]),
            None
        );
        assert_eq!(decode_headset_notification(&[0x00, 0xB7]), None);
        assert_eq!(decode_headset_notification(&[0x01, 0xB7, 0x30]), None);
        assert_eq!(decode_headset_notification(&[0x00, 0xB7, 0x65]), None);
        assert_eq!(decode_headset_notification(&[0x00, 0xB9, 0x01]), None);
        assert_eq!(decode_headset_notification(&[0x00, 0xBB, 0x02]), None);
    }
}
