//! Pure functions that build and parse SteelSeries HID reports.

use std::fmt::Write as _;

use mygearpanel_core::{
    AutoShutOff, Battery, BluetoothCallAttenuation, Brightness, Equalizer, Error, Gain, GamePreset,
    Level, LightFrame, MicPreset, MuteLedBrightness, PartId, Result, RgbColor,
};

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

/// Command byte for reading the firmware version of a keyboard.
pub const FIRMWARE_VERSION_COMMAND: u8 = 0x90;

/// Total length of a Windows HID input report, or output report for the firmware version,
/// of a keyboard.
pub const KEYBOARD_REPORT_LEN: usize = 65;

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

/// Command byte for reading Arctis Nova 7 audio and microphone settings (`MI_03`).
pub const HEADSET_AUDIO_READ_COMMAND: u8 = 0x20;

/// Command byte for reading Arctis Nova 7 power and mute LED settings (`MI_03`).
pub const HEADSET_POWER_READ_COMMAND: u8 = 0xA0;

/// Command byte for setting Arctis Nova 7 microphone volume (`0..=7`, `MI_03`).
pub const HEADSET_SET_MIC_VOLUME_COMMAND: u8 = 0x37;

/// Command byte for setting Arctis Nova 7 sidetone level (`0..=3`, `MI_03`).
pub const HEADSET_SET_SIDETONE_COMMAND: u8 = 0x39;

/// Command byte for setting Arctis Nova 7 auto-off timer in minutes (`MI_03`).
pub const HEADSET_SET_AUTO_OFF_COMMAND: u8 = 0xA3;

/// Command byte for setting Arctis Nova 7 volume limiter (`0|1`, `MI_03`).
pub const HEADSET_SET_VOLUME_LIMITER_COMMAND: u8 = 0x3A;

/// Command byte for setting Arctis Nova 7 mute LED brightness (`0..=3`, `MI_03`).
pub const HEADSET_SET_MUTE_LED_COMMAND: u8 = 0xAE;

/// Command byte for setting Arctis Nova 7 Bluetooth default on power-up (`0|1`, `MI_03`).
pub const HEADSET_SET_BT_ON_POWER_UP_COMMAND: u8 = 0xB2;

/// Command byte for setting Arctis Nova 7 Bluetooth call attenuation (`0..=2`, `MI_03`).
pub const HEADSET_SET_BT_CALL_ATTENUATION_COMMAND: u8 = 0xB3;

/// Command byte sent after setting writes to persist them to onboard memory (`MI_03`).
pub const HEADSET_SAVE_COMMAND: u8 = 0x09;

/// Command byte for reading Arctis Nova 7 equalizer bands (`0x32 <domain>`, `MI_03`).
pub const HEADSET_EQ_READ_COMMAND: u8 = 0x32;

/// Command byte for writing Arctis Nova 7 equalizer bands (`0x33 <domain> <60 bytes>`, `MI_03`).
pub const HEADSET_EQ_WRITE_COMMAND: u8 = 0x33;

/// Command byte sent between an equalizer write (`0x33`) and save (`0x09`) (`MI_03`).
pub const HEADSET_EQ_COMMIT_COMMAND: u8 = 0x27;

/// Command byte for reading an Arctis Nova 7 equalizer preset name (`0xA6 <domain>`, `MI_03`).
pub const HEADSET_EQ_NAME_READ_COMMAND: u8 = 0xA6;

/// Command byte for writing an Arctis Nova 7 equalizer preset name (`0xA7 <domain>`, `MI_03`).
pub const HEADSET_EQ_NAME_WRITE_COMMAND: u8 = 0xA7;

/// Equalizer domain byte for 2.4 GHz wireless audio (`0x00`).
pub const HEADSET_EQ_DOMAIN_GAME: u8 = 0x00;

/// Equalizer domain byte for microphone audio (`0x02`).
pub const HEADSET_EQ_DOMAIN_MIC: u8 = 0x02;

/// Number of bands in each Arctis Nova 7 equalizer (`10`).
pub const HEADSET_EQ_BAND_COUNT: usize = 10;

/// Byte length of one Arctis Nova 7 equalizer band record (`6`).
pub const HEADSET_EQ_BAND_LEN: usize = 6;

/// Default center frequencies of the ten Arctis Nova 7 equalizer bands, in hertz.
pub const HEADSET_EQ_FREQUENCIES: [u16; HEADSET_EQ_BAND_COUNT] =
    [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Notification event byte for microphone mute toggle on the headset (`MI_05`).
pub const HEADSET_EVENT_MIC_MUTED: u8 = 0x52;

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
const HEADSET_MAX_MIC_VOLUME: u8 = 7;
const HEADSET_MAX_SIDETONE: u8 = 3;

/// Decoded audio and microphone settings from an Arctis Nova 7 `0x20` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadsetAudioSettings {
    /// Microphone sensitivity (`0x20` byte `[1]`, scaled from `0..=7`).
    pub mic_sensitivity: Level,
    /// Microphone monitoring / sidetone (`0x20` byte `[2]`, scaled from `0..=3`).
    pub mic_monitoring: Level,
    /// Volume limiter (`0x20` byte `[3]`, `0` off / `1` on).
    pub volume_limiter: bool,
}

/// Decoded power and mute LED settings from an Arctis Nova 7 `0xA0` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadsetPowerSettings {
    /// Auto shut-off timer (`0xA0` byte `[1]`, in minutes).
    pub auto_shut_off: AutoShutOff,
    /// Mute LED brightness (`0xA0` byte `[2]`, `0..=3`).
    pub mute_led: MuteLedBrightness,
}

/// Decoded Bluetooth settings from an Arctis Nova 7 `0xB0` status reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadsetBluetoothSettings {
    /// Bluetooth default on power-up (`0xB0` byte `[7]`, `0` off / `1` on).
    pub on_power_up: bool,
    /// Game audio attenuation during Bluetooth calls (`0xB0` byte `[8]`, `0..=2`).
    pub call_attenuation: BluetoothCallAttenuation,
}

/// One 6-byte parametric equalizer band record from an Arctis Nova 7 `0x32` / `0x33` report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadsetEqBand {
    /// Center frequency in hertz (`u16` LE).
    pub frequency_hz: u16,
    /// Likely filter type (`0x00` in unused bands, `0x01` peaking, `0x04`/`0x05` shelf).
    pub filter_type: u8,
    /// Gain in tenths of a decibel (`-120..=120`, i.e. -12.0 to +12.0 dB).
    pub gain: Gain,
    /// Likely Q factor scaled by 1000 (`u16` LE, e.g. `1414` ≈ √2, `707` ≈ 1/√2).
    pub q_x1000: u16,
}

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
    /// Microphone mute toggled on the headset (`0x52 0x00 0x00` unmuted, `0x52 0x00 0x01` muted).
    MicMuted(bool),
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
/// `key_ranges` with its color from `frame`, scaled by `brightness`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if a range ends before its start, the key list
/// is empty, or it exceeds [`MAX_DIRECT_LIGHTING_KEYS`].
// [0] report id 0x00  [1] command 0x3A  [2] key count  [3..3+4*n] n x [key_id, R, G, B]  [3+4*n..643] 0x00
pub fn encode_direct_frame(
    key_ranges: &[KeyIdRange],
    frame: &LightFrame,
    brightness: Brightness,
) -> Result<[u8; DIRECT_LIGHTING_REPORT_LEN]> {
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
            let scaled = frame.color(PartId(key_id)).scale(brightness);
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

/// Builds the 643-byte HID feature report that lights every key in
/// `key_ranges` with `color` scaled by `brightness`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if a range ends before its start, the key list
/// is empty, or it exceeds [`MAX_DIRECT_LIGHTING_KEYS`].
pub fn encode_direct_lighting(
    key_ranges: &[KeyIdRange],
    color: RgbColor,
    brightness: Brightness,
) -> Result<[u8; DIRECT_LIGHTING_REPORT_LEN]> {
    encode_direct_frame(key_ranges, &LightFrame::filled(color), brightness)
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

/// Builds the 65-byte HID output report that asks a keyboard for its firmware version.
// [0] report id 0x00  [1] command 0x90  [2..65] 0x00
#[must_use]
pub const fn encode_firmware_version_request() -> [u8; KEYBOARD_REPORT_LEN] {
    let mut report = [0_u8; KEYBOARD_REPORT_LEN];
    report[0] = OLED_REPORT_ID;
    report[1] = FIRMWARE_VERSION_COMMAND;
    report
}

/// Returns the firmware version in a report of a keyboard, or `None` if it is another
/// report: the reply does not name its command, so only its contents tell it.
// [0] report id 0x00  [1..] ASCII numbers with dots between them, zero padded
#[must_use]
pub fn decode_firmware_version(report: &[u8]) -> Option<String> {
    let (&OLED_REPORT_ID, text) = report.split_first()? else {
        return None;
    };
    let text = std::str::from_utf8(text).ok()?.trim_end_matches('\0');
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (text.contains('.') && text.split('.').all(is_number)).then(|| text.to_owned())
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

/// Parses a connection, battery, charging, or microphone mute notification read from Windows HID (`MI_05`).
///
/// Returns `None` for unrelated reports (such as `ChatMix` `0x45` or echoed
/// `0xB0` replies) and for unrecognized payloads.
// [0] report id 0x00  [1] event byte  [2..] value bytes
#[must_use]
pub fn decode_headset_notification(report: &[u8]) -> Option<HeadsetNotification> {
    if report.len() < 3 || report[0] != HEADSET_REPORT_ID {
        return None;
    }
    match report[1] {
        HEADSET_EVENT_MIC_MUTED if report.len() >= 4 && report[2] == 0x00 => match report[3] {
            0x00 => Some(HeadsetNotification::MicMuted(false)),
            0x01 => Some(HeadsetNotification::MicMuted(true)),
            _ => None,
        },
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

/// Builds the 65-byte read-only audio/microphone settings request (`0x20`) for `MI_03`.
// [0] report id 0x00  [1] command 0x20  [2..65] 0x00
#[must_use]
pub fn encode_headset_audio_read() -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(HEADSET_AUDIO_READ_COMMAND, None)
}

/// Tells whether `report` is a reply to a headset audio/microphone read (`0x20`).
// [0] report id 0x00  [1] command 0x20  [...]
#[must_use]
pub fn is_headset_audio_reply(report: &[u8]) -> bool {
    report.len() >= 2 && report[0] == HEADSET_REPORT_ID && report[1] == HEADSET_AUDIO_READ_COMMAND
}

/// Parses a `0x20` audio/microphone settings reply read from Windows HID (`MI_03`).
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the report is shorter than 5 bytes, does not
/// start with `00 20`, or has out-of-range microphone volume (`> 7`),
/// sidetone (`> 3`), or volume limiter (`> 1`) values.
// [0] report id 0x00  [1] command 0x20  [2] mic volume 0..=7  [3] sidetone 0..=3  [4] volume limiter 0|1  [...]
pub fn decode_headset_audio(report: &[u8]) -> Result<HeadsetAudioSettings> {
    if report.len() < 5 || !is_headset_audio_reply(report) {
        return Err(Error::Protocol {
            message: format!(
                "invalid headset audio reply (len={}, head={:02x?})",
                report.len(),
                &report[..report.len().min(5)]
            ),
        });
    }
    let raw_mic = report[2];
    let raw_sidetone = report[3];
    let raw_limiter = report[4];
    if raw_mic > HEADSET_MAX_MIC_VOLUME {
        return Err(Error::Protocol {
            message: format!("headset mic volume {raw_mic} exceeds {HEADSET_MAX_MIC_VOLUME}"),
        });
    }
    if raw_sidetone > HEADSET_MAX_SIDETONE {
        return Err(Error::Protocol {
            message: format!("headset sidetone {raw_sidetone} exceeds {HEADSET_MAX_SIDETONE}"),
        });
    }
    let volume_limiter = match raw_limiter {
        0 => false,
        1 => true,
        other => {
            return Err(Error::Protocol {
                message: format!("unknown headset volume limiter byte 0x{other:02x}"),
            });
        }
    };
    Ok(HeadsetAudioSettings {
        mic_sensitivity: scale_to_level(raw_mic, HEADSET_MAX_MIC_VOLUME),
        mic_monitoring: scale_to_level(raw_sidetone, HEADSET_MAX_SIDETONE),
        volume_limiter,
    })
}

/// Builds the 65-byte read-only power/LED settings request (`0xA0`) for `MI_03`.
// [0] report id 0x00  [1] command 0xA0  [2..65] 0x00
#[must_use]
pub fn encode_headset_power_read() -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(HEADSET_POWER_READ_COMMAND, None)
}

/// Tells whether `report` is a reply to a headset power/LED read (`0xA0`).
// [0] report id 0x00  [1] command 0xA0  [...]
#[must_use]
pub fn is_headset_power_reply(report: &[u8]) -> bool {
    report.len() >= 2 && report[0] == HEADSET_REPORT_ID && report[1] == HEADSET_POWER_READ_COMMAND
}

/// Parses a `0xA0` power/LED settings reply read from Windows HID (`MI_03`).
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the report is shorter than 4 bytes, does not
/// start with `00 a0`, or has an unknown mute LED brightness byte (`> 3`).
// [0] report id 0x00  [1] command 0xA0  [2] auto-off minutes  [3] mute LED 0..=3  [...]
pub fn decode_headset_power(report: &[u8]) -> Result<HeadsetPowerSettings> {
    if report.len() < 4 || !is_headset_power_reply(report) {
        return Err(Error::Protocol {
            message: format!(
                "invalid headset power reply (len={}, head={:02x?})",
                report.len(),
                &report[..report.len().min(4)]
            ),
        });
    }
    let mute_led = match report[3] {
        0 => MuteLedBrightness::Off,
        1 => MuteLedBrightness::Low,
        2 => MuteLedBrightness::Medium,
        3 => MuteLedBrightness::High,
        other => {
            return Err(Error::Protocol {
                message: format!("unknown headset mute LED brightness byte 0x{other:02x}"),
            });
        }
    };
    Ok(HeadsetPowerSettings {
        auto_shut_off: AutoShutOff::from_minutes(report[2]),
        mute_led,
    })
}

/// Parses Bluetooth settings from a connected `0xB0` status reply read from Windows HID (`MI_03`).
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the report is shorter than 10 bytes, does not
/// start with `00 b0 03`, or has unknown Bluetooth setting bytes.
// [0] report id 0x00  [1] command 0xB0  [2] link 0x03  [3..8] status  [8] BT on power-up 0|1  [9] BT call attenuation 0..=2  [...]
pub fn decode_headset_bluetooth(report: &[u8]) -> Result<HeadsetBluetoothSettings> {
    if report.len() < 10 || !is_headset_status_reply(report) || report[2] != HEADSET_LINK_CONNECTED
    {
        return Err(Error::Protocol {
            message: format!(
                "invalid headset bluetooth status reply (len={}, head={:02x?})",
                report.len(),
                &report[..report.len().min(10)]
            ),
        });
    }
    let on_power_up = match report[8] {
        0 => false,
        1 => true,
        other => {
            return Err(Error::Protocol {
                message: format!("unknown headset Bluetooth default byte 0x{other:02x}"),
            });
        }
    };
    let call_attenuation = match report[9] {
        0 => BluetoothCallAttenuation::DoNothing,
        1 => BluetoothCallAttenuation::Lower12Db,
        2 => BluetoothCallAttenuation::MuteGame,
        other => {
            return Err(Error::Protocol {
                message: format!("unknown headset Bluetooth call attenuation byte 0x{other:02x}"),
            });
        }
    };
    Ok(HeadsetBluetoothSettings {
        on_power_up,
        call_attenuation,
    })
}

/// Parses the microphone mute state from a connected `0xB0` status reply read from Windows HID (`MI_03`).
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the report is shorter than 11 bytes, does not
/// start with `00 b0 03`, or has an unknown microphone mute byte (`> 1`).
// [0] report id 0x00  [1] command 0xB0  [2] link 0x03  [3..10] status/BT  [10] mic muted 0|1  [...]
pub fn decode_headset_mic_muted(report: &[u8]) -> Result<bool> {
    if report.len() < 11 || !is_headset_status_reply(report) || report[2] != HEADSET_LINK_CONNECTED
    {
        return Err(Error::Protocol {
            message: format!(
                "invalid headset mic mute status reply (len={}, head={:02x?})",
                report.len(),
                &report[..report.len().min(11)]
            ),
        });
    }
    match report[10] {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(Error::Protocol {
            message: format!("unknown headset microphone mute byte 0x{other:02x}"),
        }),
    }
}

/// Builds the 65-byte microphone volume write report (`0x37`, `0..=7`) for `MI_03`.
// [0] report id 0x00  [1] command 0x37  [2] mic volume 0..=7  [3..65] 0x00
#[must_use]
pub fn encode_headset_mic_volume(level: Level) -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(
        HEADSET_SET_MIC_VOLUME_COMMAND,
        Some(scale_from_level(level, HEADSET_MAX_MIC_VOLUME)),
    )
}

/// Builds the 65-byte sidetone write report (`0x39`, `0..=3`) for `MI_03`.
// [0] report id 0x00  [1] command 0x39  [2] sidetone 0..=3  [3..65] 0x00
#[must_use]
pub fn encode_headset_sidetone(level: Level) -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(
        HEADSET_SET_SIDETONE_COMMAND,
        Some(scale_from_level(level, HEADSET_MAX_SIDETONE)),
    )
}

/// Builds the 65-byte auto-off timer write report (`0xA3`, minutes) for `MI_03`.
// [0] report id 0x00  [1] command 0xA3  [2] minutes  [3..65] 0x00
#[must_use]
pub fn encode_headset_auto_shut_off(after: AutoShutOff) -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(HEADSET_SET_AUTO_OFF_COMMAND, Some(after.minutes()))
}

/// Builds the 65-byte volume limiter write report (`0x3A`, `0` off / `1` on) for `MI_03`.
// [0] report id 0x00  [1] command 0x3A  [2] enabled 0|1  [3..65] 0x00
#[must_use]
pub fn encode_headset_volume_limiter(enabled: bool) -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(HEADSET_SET_VOLUME_LIMITER_COMMAND, Some(u8::from(enabled)))
}

/// Builds the 65-byte mute LED brightness write report (`0xAE`, `0..=3`) for `MI_03`.
// [0] report id 0x00  [1] command 0xAE  [2] brightness 0..=3  [3..65] 0x00
#[must_use]
pub fn encode_headset_mute_led(brightness: MuteLedBrightness) -> [u8; HEADSET_REPORT_LEN] {
    let level = match brightness {
        MuteLedBrightness::Off => 0,
        MuteLedBrightness::Low => 1,
        MuteLedBrightness::Medium => 2,
        MuteLedBrightness::High => 3,
    };
    encode_headset_command(HEADSET_SET_MUTE_LED_COMMAND, Some(level))
}

/// Builds the 65-byte Bluetooth default on power-up write report (`0xB2`, `0|1`) for `MI_03`.
// [0] report id 0x00  [1] command 0xB2  [2] enabled 0|1  [3..65] 0x00
#[must_use]
pub fn encode_headset_bluetooth_on_power_up(enabled: bool) -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(HEADSET_SET_BT_ON_POWER_UP_COMMAND, Some(u8::from(enabled)))
}

/// Builds the 65-byte Bluetooth call attenuation write report (`0xB3`, `0..=2`) for `MI_03`.
// [0] report id 0x00  [1] command 0xB3  [2] mode 0..=2  [3..65] 0x00
#[must_use]
pub fn encode_headset_bluetooth_call_attenuation(
    mode: BluetoothCallAttenuation,
) -> [u8; HEADSET_REPORT_LEN] {
    let raw = match mode {
        BluetoothCallAttenuation::DoNothing => 0,
        BluetoothCallAttenuation::Lower12Db => 1,
        BluetoothCallAttenuation::MuteGame => 2,
    };
    encode_headset_command(HEADSET_SET_BT_CALL_ATTENUATION_COMMAND, Some(raw))
}

/// Builds the 65-byte save report (`0x09`) that persists setting changes to onboard memory.
// [0] report id 0x00  [1] command 0x09  [2..65] 0x00
#[must_use]
pub fn encode_headset_save() -> [u8; HEADSET_REPORT_LEN] {
    encode_headset_command(HEADSET_SAVE_COMMAND, None)
}

/// Returns the Arctis Nova 7 equalizer domain byte (`0x00` game, `0x02` mic).
#[must_use]
pub const fn eq_domain(equalizer: Equalizer) -> u8 {
    match equalizer {
        Equalizer::Game => HEADSET_EQ_DOMAIN_GAME,
        Equalizer::Mic => HEADSET_EQ_DOMAIN_MIC,
    }
}

/// Builds the 65-byte equalizer bands read request (`0x32 <domain>`) for `MI_03`.
// [0] report id 0x00  [1] command 0x32  [2] domain  [3..65] 0x00
#[must_use]
pub const fn encode_headset_eq_read(equalizer: Equalizer) -> [u8; HEADSET_REPORT_LEN] {
    let mut report = [0_u8; HEADSET_REPORT_LEN];
    report[0] = HEADSET_REPORT_ID;
    report[1] = HEADSET_EQ_READ_COMMAND;
    report[2] = eq_domain(equalizer);
    report
}

/// Tells whether `report` is a reply to a headset equalizer read (`0x32 <domain>`).
// [0] report id 0x00  [1] command 0x32  [2] domain  [...]
#[must_use]
pub fn is_headset_eq_reply(report: &[u8], equalizer: Equalizer) -> bool {
    report.len() >= 3
        && report[0] == HEADSET_REPORT_ID
        && report[1] == HEADSET_EQ_READ_COMMAND
        && report[2] == eq_domain(equalizer)
}

/// Parses the ten 6-byte band records from a `0x32 <domain>` equalizer reply on `MI_03`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the report is shorter than 63 bytes, does not
/// match `00 32 <domain>`, or carries a gain outside `-120..=120` tenths of a dB.
// [0] 0x00  [1] 0x32  [2] domain  [3..63] 10 x [freq_lo, freq_hi, type, gain_i8, q_lo, q_hi]
pub fn decode_headset_eq(
    report: &[u8],
    equalizer: Equalizer,
) -> Result<[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]> {
    let expected_len = 3 + HEADSET_EQ_BAND_COUNT * HEADSET_EQ_BAND_LEN;
    if report.len() < expected_len || !is_headset_eq_reply(report, equalizer) {
        return Err(Error::Protocol {
            message: format!(
                "invalid headset equalizer reply (len={}, head={:02x?})",
                report.len(),
                &report[..report.len().min(4)]
            ),
        });
    }
    let mut bands = [HeadsetEqBand {
        frequency_hz: 0,
        filter_type: 0,
        gain: Gain::ZERO,
        q_x1000: 0,
    }; HEADSET_EQ_BAND_COUNT];
    for (index, slot) in bands.iter_mut().enumerate() {
        let offset = 3 + index * HEADSET_EQ_BAND_LEN;
        let frequency_hz = u16::from_le_bytes([report[offset], report[offset + 1]]);
        let filter_type = report[offset + 2];
        let gain_tenths = i8::from_ne_bytes([report[offset + 3]]);
        let gain = Gain::new(gain_tenths).ok_or_else(|| Error::Protocol {
            message: format!("headset equalizer band {index} gain {gain_tenths} out of range"),
        })?;
        let q_x1000 = u16::from_le_bytes([report[offset + 4], report[offset + 5]]);
        *slot = HeadsetEqBand {
            frequency_hz,
            filter_type,
            gain,
            q_x1000,
        };
    }
    Ok(bands)
}

/// Builds the 65-byte equalizer preset name read request (`0xA6 <domain>`) for `MI_03`.
// [0] report id 0x00  [1] command 0xA6  [2] domain  [3..65] 0x00
#[must_use]
pub const fn encode_headset_eq_name_read(equalizer: Equalizer) -> [u8; HEADSET_REPORT_LEN] {
    let mut report = [0_u8; HEADSET_REPORT_LEN];
    report[0] = HEADSET_REPORT_ID;
    report[1] = HEADSET_EQ_NAME_READ_COMMAND;
    report[2] = eq_domain(equalizer);
    report
}

/// Tells whether `report` is a reply to a headset equalizer preset name read (`0xA6 <domain>`).
// [0] report id 0x00  [1] command 0xA6  [2] domain  [...]
#[must_use]
pub fn is_headset_eq_name_reply(report: &[u8], equalizer: Equalizer) -> bool {
    report.len() >= 3
        && report[0] == HEADSET_REPORT_ID
        && report[1] == HEADSET_EQ_NAME_READ_COMMAND
        && report[2] == eq_domain(equalizer)
}

/// Builds the 65-byte equalizer preset name write report (`0xA7 <domain> <custom> <ASCII>`) for `MI_03`.
// [0] 0x00  [1] 0xA7  [2] domain  [3] custom 0|1  [4..65] ASCII name + 0x00 padding
#[must_use]
pub fn encode_headset_eq_name_write(
    equalizer: Equalizer,
    custom: bool,
    name: &str,
) -> [u8; HEADSET_REPORT_LEN] {
    let mut report = [0_u8; HEADSET_REPORT_LEN];
    report[0] = HEADSET_REPORT_ID;
    report[1] = HEADSET_EQ_NAME_WRITE_COMMAND;
    report[2] = eq_domain(equalizer);
    report[3] = u8::from(custom);
    let bytes = name.as_bytes();
    let max_len = HEADSET_REPORT_LEN - 4;
    let copy_len = bytes.len().min(max_len);
    report[4..4 + copy_len].copy_from_slice(&bytes[..copy_len]);
    report
}

/// Builds the 65-byte equalizer bands write report (`0x33 <domain> <60 bytes>`) for `MI_03`.
// [0] 0x00  [1] 0x33  [2] domain  [3..63] 10 x [freq_lo, freq_hi, type, gain_i8, q_lo, q_hi]  [63..65] 0x00
#[must_use]
pub fn encode_headset_eq_write(
    equalizer: Equalizer,
    bands: &[HeadsetEqBand; HEADSET_EQ_BAND_COUNT],
) -> [u8; HEADSET_REPORT_LEN] {
    let mut report = [0_u8; HEADSET_REPORT_LEN];
    report[0] = HEADSET_REPORT_ID;
    report[1] = HEADSET_EQ_WRITE_COMMAND;
    report[2] = eq_domain(equalizer);
    for (index, band) in bands.iter().enumerate() {
        let offset = 3 + index * HEADSET_EQ_BAND_LEN;
        let freq = band.frequency_hz.to_le_bytes();
        let q = band.q_x1000.to_le_bytes();
        report[offset] = freq[0];
        report[offset + 1] = freq[1];
        report[offset + 2] = band.filter_type;
        report[offset + 3] = band.gain.get().to_ne_bytes()[0];
        report[offset + 4] = q[0];
        report[offset + 5] = q[1];
    }
    report
}

/// Returns `bands` as text to keep: the sixty bytes of the ten band records in
/// hexadecimal digits. [`parse_eq_curve`] reads it.
#[must_use]
pub fn eq_curve_text(bands: &[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]) -> String {
    let report = encode_headset_eq_write(Equalizer::Game, bands);
    let mut text = String::new();
    for byte in &report[3..3 + HEADSET_EQ_BAND_COUNT * HEADSET_EQ_BAND_LEN] {
        // Writing to a string cannot fail.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Reads the ten bands from a text of [`eq_curve_text`], or returns `None` if it
/// is damaged: another length, other characters or a gain out of range.
#[must_use]
pub fn parse_eq_curve(text: &str) -> Option<[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]> {
    let length = HEADSET_EQ_BAND_COUNT * HEADSET_EQ_BAND_LEN;
    if text.len() != 2 * length || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    // The records in the text are those of a reply.
    let mut reply = vec![
        HEADSET_REPORT_ID,
        HEADSET_EQ_READ_COMMAND,
        eq_domain(Equalizer::Game),
    ];
    for index in 0..length {
        reply.push(u8::from_str_radix(&text[2 * index..2 * index + 2], 16).ok()?);
    }
    decode_headset_eq(&reply, Equalizer::Game).ok()
}

/// Builds the 65-byte equalizer commit report (`0x27`) sent between `0x33` and `0x09`.
// [0] report id 0x00  [1] command 0x27  [2..65] 0x00
#[must_use]
pub const fn encode_headset_eq_commit() -> [u8; HEADSET_REPORT_LEN] {
    let mut report = [0_u8; HEADSET_REPORT_LEN];
    report[0] = HEADSET_REPORT_ID;
    report[1] = HEADSET_EQ_COMMIT_COMMAND;
    report
}

const PRESET_TYPES_FLAT: [u8; HEADSET_EQ_BAND_COUNT] = [1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
const PRESET_TYPES_SHELF: [u8; HEADSET_EQ_BAND_COUNT] = [4, 1, 1, 1, 1, 1, 1, 1, 1, 5];
const MIC_PRESET_FREQUENCIES: [u16; HEADSET_EQ_BAND_COUNT] =
    [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const PRESET_Q_FLAT: u16 = 1414;
const PRESET_Q_MIC: u16 = 707;

fn build_preset_bands(
    frequencies: [u16; HEADSET_EQ_BAND_COUNT],
    types: [u8; HEADSET_EQ_BAND_COUNT],
    gains: [i8; HEADSET_EQ_BAND_COUNT],
    q_x1000: u16,
) -> [HeadsetEqBand; HEADSET_EQ_BAND_COUNT] {
    std::array::from_fn(|index| HeadsetEqBand {
        frequency_hz: frequencies[index],
        filter_type: types[index],
        gain: Gain::new(gains[index]).unwrap_or(Gain::ZERO),
        q_x1000,
    })
}

/// Returns the preset name (`0xA7`) and ten band records (`0x33`) for a
/// [`GamePreset`] on the Arctis Nova 7 Wireless, or `None` for
/// [`GamePreset::Custom`].
///
/// Curves come from real `1038:22A1` captures (`Flat`, `Bass Boost`, `Smiley`,
/// `Focus`) recorded in `docs/protocols/captures/steelseries-arctis-nova-7.md`.
#[must_use]
pub fn headset_game_preset_spec(
    preset: GamePreset,
) -> Option<(&'static str, [HeadsetEqBand; HEADSET_EQ_BAND_COUNT])> {
    let (name, types, gains) = match preset {
        GamePreset::Custom
        | GamePreset::Signature
        | GamePreset::BassAndTreble
        | GamePreset::Vocal => return None,
        GamePreset::Flat => ("Flat", PRESET_TYPES_FLAT, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        GamePreset::Bass => (
            "Bass Boost",
            PRESET_TYPES_SHELF,
            [35, 55, 40, 10, -15, -15, -10, -10, -10, -10],
        ),
        GamePreset::Smiley => (
            "Smiley",
            PRESET_TYPES_SHELF,
            [30, 35, 15, -15, -40, -40, -25, 15, 30, 40],
        ),
        GamePreset::Focus => (
            "Focus",
            PRESET_TYPES_SHELF,
            [-50, -35, -10, -35, -25, 40, 60, 35, -35, 0],
        ),
    };
    Some((
        name,
        build_preset_bands(HEADSET_EQ_FREQUENCIES, types, gains, PRESET_Q_FLAT),
    ))
}

/// Returns the preset name (`0xA7`) and ten band records (`0x33`) for a
/// [`MicPreset`] on the Arctis Nova 7 Wireless, or `None` for
/// [`MicPreset::Custom`].
///
/// Curves come from real `1038:22A1` captures (`Flat`, `Deep Voice`,
/// `Clarity High Pitch`, `Balanced`) recorded in
/// `docs/protocols/captures/steelseries-arctis-nova-7.md`.
#[must_use]
pub fn headset_mic_preset_spec(
    preset: MicPreset,
) -> Option<(&'static str, [HeadsetEqBand; HEADSET_EQ_BAND_COUNT])> {
    let (name, frequencies, types, gains, q) = match preset {
        MicPreset::Custom | MicPreset::Signature | MicPreset::Smooth => return None,
        MicPreset::Flat => (
            "Flat",
            HEADSET_EQ_FREQUENCIES,
            PRESET_TYPES_FLAT,
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            PRESET_Q_FLAT,
        ),
        MicPreset::Full => (
            "Deep Voice",
            MIC_PRESET_FREQUENCIES,
            PRESET_TYPES_SHELF,
            [-120, 40, 40, 30, 0, -30, -10, 0, 0, 0],
            PRESET_Q_MIC,
        ),
        MicPreset::Clarity => (
            "Clarity High Pitch",
            MIC_PRESET_FREQUENCIES,
            PRESET_TYPES_SHELF,
            [-120, -120, -40, -40, 0, 0, 30, 40, 40, 40],
            PRESET_Q_MIC,
        ),
        MicPreset::Balanced => (
            "Balanced",
            MIC_PRESET_FREQUENCIES,
            PRESET_TYPES_SHELF,
            [-120, 0, 0, -30, -20, 0, 20, 30, 10, 0],
            PRESET_Q_MIC,
        ),
    };
    Some((name, build_preset_bands(frequencies, types, gains, q)))
}

fn eq_bands_match(
    actual: &[HeadsetEqBand; HEADSET_EQ_BAND_COUNT],
    expected: &[HeadsetEqBand; HEADSET_EQ_BAND_COUNT],
) -> bool {
    actual.iter().zip(expected).all(|(a, b)| a.gain == b.gain)
        && (actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.frequency_hz == b.frequency_hz)
            || actual
                .iter()
                .zip(MIC_PRESET_FREQUENCIES)
                .all(|(a, freq)| a.frequency_hz == freq))
}

/// Matches a decoded 2.4 GHz equalizer band table against the known Arctis Nova
/// 7 [`GamePreset`] curves, returning [`GamePreset::Custom`] if none match.
#[must_use]
pub fn match_headset_game_preset(bands: &[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]) -> GamePreset {
    for preset in [
        GamePreset::Flat,
        GamePreset::Bass,
        GamePreset::Smiley,
        GamePreset::Focus,
    ] {
        if let Some((_, expected)) = headset_game_preset_spec(preset)
            && eq_bands_match(bands, &expected)
        {
            return preset;
        }
    }
    GamePreset::Custom
}

/// Matches a decoded microphone equalizer band table against the known Arctis
/// Nova 7 [`MicPreset`] curves, returning [`MicPreset::Custom`] if none match.
#[must_use]
pub fn match_headset_mic_preset(bands: &[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]) -> MicPreset {
    for preset in [
        MicPreset::Flat,
        MicPreset::Full,
        MicPreset::Clarity,
        MicPreset::Balanced,
    ] {
        if let Some((_, expected)) = headset_mic_preset_spec(preset)
            && eq_bands_match(bands, &expected)
        {
            return preset;
        }
    }
    MicPreset::Custom
}

fn encode_headset_command(command: u8, value: Option<u8>) -> [u8; HEADSET_REPORT_LEN] {
    let mut report = [0_u8; HEADSET_REPORT_LEN];
    report[0] = HEADSET_REPORT_ID;
    report[1] = command;
    if let Some(value) = value {
        report[2] = value;
    }
    report
}

fn scale_to_level(raw: u8, max: u8) -> Level {
    let raw = u16::from(raw.min(max));
    let max = u16::from(max);
    let percent = u8::try_from((raw * 100 + max / 2) / max).unwrap_or(Level::MAX);
    Level::new(percent).unwrap_or(Level::ZERO)
}

fn scale_from_level(level: Level, max: u8) -> u8 {
    let percent = u16::from(level.get());
    let max_u16 = u16::from(max);
    u8::try_from((percent * max_u16 + 50) / 100).unwrap_or(max)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::models::MODELS;

    #[test]
    fn decode_firmware_version_takes_only_numbers_with_dots_up_to_the_zeros() {
        let report = |text: &[u8]| {
            let mut report = [0_u8; KEYBOARD_REPORT_LEN];
            report[1..=text.len()].copy_from_slice(text);
            report
        };

        // capture: docs/protocols/captures/steelseries-apex-pro.md, Firmware version (0x90)
        let version = decode_firmware_version(&report(b"4.16.8"));

        assert_eq!(version.as_deref(), Some("4.16.8"));
        // Built here.
        for other in [
            &b""[..],
            b"4",
            b"4.",
            b".",
            b"4..8",
            b"4.16.8 ",
            b"v4.16.8",
            b"4.16\0.8",
            b"4.16.\xff",
        ] {
            assert_eq!(decode_firmware_version(&report(other)), None, "{other:?}");
        }
        let mut other_id = report(b"4.16.8");
        other_id[0] = 0x01;
        assert_eq!(decode_firmware_version(&other_id), None);
        assert_eq!(decode_firmware_version(&[]), None);
    }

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
    fn encode_direct_frame_sets_each_key_independently_and_scales_by_brightness() {
        // capture: docs/protocols/captures/steelseries-apex-pro.md, Direct RGB (0x3A), Full 112-key test
        let mut frame = LightFrame::filled(RgbColor::new(0x00, 0x40, 0x80));
        // A (0x04) and W (0x1A) get their own colors.
        frame.set(PartId(0x04), RgbColor::new(0xFF, 0x00, 0x00));
        frame.set(PartId(0x1A), RgbColor::new(0x00, 0xFF, 0x00));

        let full =
            encode_direct_frame(MODELS[0].lighting_key_ranges, &frame, Brightness::FULL).unwrap();
        let half = encode_direct_frame(
            MODELS[0].lighting_key_ranges,
            &frame,
            Brightness::new(50).unwrap(),
        )
        .unwrap();

        assert_eq!(full[0], 0x00);
        assert_eq!(full[1], 0x3A);
        assert_eq!(full[2], 112);
        // Key 0x04 is first (offset 3), 0x05 is second (offset 7), 0x1A is at index 22 (offset 91).
        assert_eq!(&full[3..7], &[0x04, 0xFF, 0x00, 0x00]);
        assert_eq!(&full[7..11], &[0x05, 0x00, 0x40, 0x80]);
        assert_eq!(&full[91..95], &[0x1A, 0x00, 0xFF, 0x00]);

        assert_eq!(&half[3..7], &[0x04, 0x80, 0x00, 0x00]);
        assert_eq!(&half[7..11], &[0x05, 0x00, 0x20, 0x40]);
        assert_eq!(&half[91..95], &[0x1A, 0x00, 0x80, 0x00]);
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
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Headset controls
        assert_eq!(
            decode_headset_notification(&[0x00, 0x52, 0x00, 0x01]),
            Some(HeadsetNotification::MicMuted(true))
        );
        assert_eq!(
            decode_headset_notification(&[0x00, 0x52, 0x00, 0x00]),
            Some(HeadsetNotification::MicMuted(false))
        );
    }

    #[test]
    fn decode_headset_notification_ignores_unrelated_and_invalid_reports() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Headset controls
        assert_eq!(decode_headset_notification(&[0x00, 0x45, 0x64, 0x64]), None);
        assert_eq!(decode_headset_notification(&[0x00, 0x52, 0x00]), None);
        assert_eq!(decode_headset_notification(&[0x00, 0x52, 0x00, 0x02]), None);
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

    #[test]
    fn encode_headset_audio_and_power_reads_match_captures() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback
        let audio = encode_headset_audio_read();
        let power = encode_headset_power_read();

        assert_eq!(audio.len(), HEADSET_REPORT_LEN);
        assert_eq!(&audio[..2], &[0x00, 0x20]);
        assert!(audio[2..].iter().all(|&byte| byte == 0x00));

        assert_eq!(power.len(), HEADSET_REPORT_LEN);
        assert_eq!(&power[..2], &[0x00, 0xA0]);
        assert!(power[2..].iter().all(|&byte| byte == 0x00));
    }

    #[test]
    fn decode_headset_audio_matches_captured_replies() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback, Audio/mic settings (20)
        let startup = [0x00, 0x20, 0x07, 0x00, 0x01];
        assert_eq!(
            decode_headset_audio(&startup).unwrap(),
            HeadsetAudioSettings {
                mic_sensitivity: Level::new(100).unwrap(),
                mic_monitoring: Level::new(0).unwrap(),
                volume_limiter: true,
            }
        );

        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Persistence test
        let low_sidetone = [0x00, 0x20, 0x07, 0x01, 0x01];
        assert_eq!(
            decode_headset_audio(&low_sidetone).unwrap(),
            HeadsetAudioSettings {
                mic_sensitivity: Level::new(100).unwrap(),
                mic_monitoring: Level::new(33).unwrap(),
                volume_limiter: true,
            }
        );

        let mid = [0x00, 0x20, 0x04, 0x02, 0x00];
        assert_eq!(
            decode_headset_audio(&mid).unwrap(),
            HeadsetAudioSettings {
                mic_sensitivity: Level::new(57).unwrap(),
                mic_monitoring: Level::new(67).unwrap(),
                volume_limiter: false,
            }
        );
    }

    #[test]
    fn decode_headset_audio_rejects_invalid_reports() {
        assert!(matches!(
            decode_headset_audio(&[0x00, 0x20, 0x07, 0x00]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_audio(&[0x00, 0xB0, 0x03, 0x30, 0x03]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_audio(&[0x00, 0x20, 0x08, 0x00, 0x01]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_audio(&[0x00, 0x20, 0x07, 0x04, 0x01]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_audio(&[0x00, 0x20, 0x07, 0x00, 0x02]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_headset_power_matches_captured_replies_and_maps_intervals() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback, Power/LED settings (a0)
        assert_eq!(
            decode_headset_power(&[0x00, 0xA0, 0x1E, 0x02, 0x01, 0x00, 0xFF]).unwrap(),
            HeadsetPowerSettings {
                auto_shut_off: AutoShutOff::After30Minutes,
                mute_led: MuteLedBrightness::Medium,
            }
        );
        assert_eq!(
            decode_headset_power(&[0x00, 0xA0, 0x00, 0x00]).unwrap(),
            HeadsetPowerSettings {
                auto_shut_off: AutoShutOff::Never,
                mute_led: MuteLedBrightness::Off,
            }
        );
        assert_eq!(
            decode_headset_power(&[0x00, 0xA0, 0x05, 0x01]).unwrap(),
            HeadsetPowerSettings {
                auto_shut_off: AutoShutOff::After5Minutes,
                mute_led: MuteLedBrightness::Low,
            }
        );
        assert_eq!(
            decode_headset_power(&[0x00, 0xA0, 0x0A, 0x02]).unwrap(),
            HeadsetPowerSettings {
                auto_shut_off: AutoShutOff::After10Minutes,
                mute_led: MuteLedBrightness::Medium,
            }
        );
        assert_eq!(
            decode_headset_power(&[0x00, 0xA0, 0x0F, 0x03]).unwrap(),
            HeadsetPowerSettings {
                auto_shut_off: AutoShutOff::Other(15),
                mute_led: MuteLedBrightness::High,
            }
        );
        assert_eq!(
            decode_headset_power(&[0x00, 0xA0, 0x3C, 0x02]).unwrap(),
            HeadsetPowerSettings {
                auto_shut_off: AutoShutOff::Other(60),
                mute_led: MuteLedBrightness::Medium,
            }
        );
        assert!(matches!(
            decode_headset_power(&[0x00, 0xA0, 0x1E]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_power(&[0x00, 0x20, 0x07, 0x00]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_power(&[0x00, 0xA0, 0x1E, 0x04]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_headset_bluetooth_matches_captured_status_replies() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback, Status (b0)
        assert_eq!(
            decode_headset_bluetooth(&[0x00, 0xB0, 0x03, 0x64, 0x03, 0x64, 0x64, 0x00, 0x00, 0x00])
                .unwrap(),
            HeadsetBluetoothSettings {
                on_power_up: false,
                call_attenuation: BluetoothCallAttenuation::DoNothing,
            }
        );
        assert_eq!(
            decode_headset_bluetooth(&[0x00, 0xB0, 0x03, 0x64, 0x03, 0x64, 0x64, 0x02, 0x01, 0x01])
                .unwrap(),
            HeadsetBluetoothSettings {
                on_power_up: true,
                call_attenuation: BluetoothCallAttenuation::Lower12Db,
            }
        );
        assert_eq!(
            decode_headset_bluetooth(&[0x00, 0xB0, 0x03, 0x64, 0x03, 0x64, 0x64, 0x00, 0x00, 0x02])
                .unwrap(),
            HeadsetBluetoothSettings {
                on_power_up: false,
                call_attenuation: BluetoothCallAttenuation::MuteGame,
            }
        );
        assert!(matches!(
            decode_headset_bluetooth(&[0x00, 0xB0, 0x02, 0x64, 0x03, 0x64, 0x64, 0x00, 0x01, 0x01]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_bluetooth(&[0x00, 0xB0, 0x03, 0x64, 0x03, 0x64, 0x64, 0x00, 0x02, 0x00]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_bluetooth(&[0x00, 0xB0, 0x03, 0x64, 0x03, 0x64, 0x64, 0x00, 0x00, 0x03]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_headset_mic_muted_matches_captured_status_replies() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Microphone mute readback (0xB0 byte 9)
        assert!(
            !decode_headset_mic_muted(&[
                0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x00,
            ])
            .unwrap()
        );
        assert!(
            decode_headset_mic_muted(&[
                0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x01,
            ])
            .unwrap()
        );
        assert!(matches!(
            decode_headset_mic_muted(&[0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_mic_muted(&[
                0x00, 0xB0, 0x02, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x01,
            ]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_mic_muted(&[
                0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x02,
            ]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn encode_headset_setting_writes_and_save_match_captures() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Settings writes
        let mic = encode_headset_mic_volume(Level::new(43).unwrap());
        assert_eq!(&mic[..3], &[0x00, 0x37, 0x03]);
        assert!(mic[3..].iter().all(|&byte| byte == 0x00));

        let sidetone_off = encode_headset_sidetone(Level::new(0).unwrap());
        assert_eq!(&sidetone_off[..3], &[0x00, 0x39, 0x00]);
        assert!(sidetone_off[3..].iter().all(|&byte| byte == 0x00));

        let sidetone_low = encode_headset_sidetone(Level::new(33).unwrap());
        assert_eq!(&sidetone_low[..3], &[0x00, 0x39, 0x01]);
        assert!(sidetone_low[3..].iter().all(|&byte| byte == 0x00));

        let sidetone = encode_headset_sidetone(Level::new(67).unwrap());
        assert_eq!(&sidetone[..3], &[0x00, 0x39, 0x02]);
        assert!(sidetone[3..].iter().all(|&byte| byte == 0x00));

        let sidetone_high = encode_headset_sidetone(Level::new(100).unwrap());
        assert_eq!(&sidetone_high[..3], &[0x00, 0x39, 0x03]);
        assert!(sidetone_high[3..].iter().all(|&byte| byte == 0x00));

        let limiter = encode_headset_volume_limiter(true);
        assert_eq!(&limiter[..3], &[0x00, 0x3A, 0x01]);
        assert!(limiter[3..].iter().all(|&byte| byte == 0x00));

        let shut_off = encode_headset_auto_shut_off(AutoShutOff::After30Minutes);
        assert_eq!(&shut_off[..3], &[0x00, 0xA3, 0x1E]);
        assert!(shut_off[3..].iter().all(|&byte| byte == 0x00));

        let mute_led = encode_headset_mute_led(MuteLedBrightness::High);
        assert_eq!(&mute_led[..3], &[0x00, 0xAE, 0x03]);
        assert!(mute_led[3..].iter().all(|&byte| byte == 0x00));

        let bt_default = encode_headset_bluetooth_on_power_up(true);
        assert_eq!(&bt_default[..3], &[0x00, 0xB2, 0x01]);
        assert!(bt_default[3..].iter().all(|&byte| byte == 0x00));

        let bt_call = encode_headset_bluetooth_call_attenuation(BluetoothCallAttenuation::MuteGame);
        assert_eq!(&bt_call[..3], &[0x00, 0xB3, 0x02]);
        assert!(bt_call[3..].iter().all(|&byte| byte == 0x00));

        let save = encode_headset_save();
        assert_eq!(&save[..2], &[0x00, 0x09]);
        assert!(save[2..].iter().all(|&byte| byte == 0x00));
    }

    #[test]
    fn decode_and_encode_headset_eq_match_captures() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Custom equalizer band capture (2026-12-27)
        let edited_game: [u8; 63] = [
            0x00, 0x32, 0x00, //
            0x21, 0x00, 0x01, 0x3C, 0x86, 0x05, // 33 Hz, +6.0 dB
            0x42, 0x00, 0x01, 0xC4, 0x86, 0x05, // 66 Hz, -6.0 dB
            0x7C, 0x00, 0x01, 0x78, 0x86, 0x05, // 124 Hz, +12.0 dB
            0xF9, 0x00, 0x01, 0x01, 0x86, 0x05, // 249 Hz, +0.1 dB
            0xF4, 0x01, 0x01, 0x00, 0x86, 0x05, // 500 Hz, 0.0 dB
            0xE8, 0x03, 0x01, 0x00, 0x86, 0x05, // 1000 Hz, 0.0 dB
            0xD0, 0x07, 0x01, 0x00, 0x86, 0x05, // 2000 Hz, 0.0 dB
            0xA0, 0x0F, 0x01, 0x00, 0x86, 0x05, // 4000 Hz, 0.0 dB
            0x40, 0x1F, 0x01, 0x00, 0x86, 0x05, // 8000 Hz, 0.0 dB
            0x80, 0x3E, 0x01, 0x00, 0x86, 0x05, // 16000 Hz, 0.0 dB
        ];
        let bands = decode_headset_eq(&edited_game, Equalizer::Game).unwrap();
        assert_eq!(bands[0].frequency_hz, 33);
        assert_eq!(bands[0].gain.get(), 60);
        assert_eq!(bands[0].q_x1000, 1414);
        assert_eq!(bands[1].gain.get(), -60);
        assert_eq!(bands[2].gain.get(), 120);
        assert_eq!(bands[3].gain.get(), 1);
        assert_eq!(bands[9].frequency_hz, 16000);
        assert_eq!(bands[9].gain.get(), 0);

        let encoded = encode_headset_eq_write(Equalizer::Game, &bands);
        assert_eq!(&encoded[..3], &[0x00, 0x33, 0x00]);
        assert_eq!(&encoded[3..63], &edited_game[3..63]);
        assert_eq!(&encoded[63..], &[0x00, 0x00]);

        let name = encode_headset_eq_name_write(Equalizer::Game, true, "Custom");
        assert_eq!(
            &name[..10],
            &[0x00, 0xA7, 0x00, 0x01, b'C', b'u', b's', b't', b'o', b'm']
        );
        assert!(name[10..].iter().all(|&byte| byte == 0x00));

        let commit = encode_headset_eq_commit();
        assert_eq!(&commit[..2], &[0x00, 0x27]);
        assert!(commit[2..].iter().all(|&byte| byte == 0x00));

        // Reject wrong domain, short reply, and out-of-range gain (-121 tenths of a dB = 0x87).
        assert!(matches!(
            decode_headset_eq(&edited_game, Equalizer::Mic),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_headset_eq(&edited_game[..62], Equalizer::Game),
            Err(Error::Protocol { .. })
        ));
        let mut invalid_gain = edited_game;
        invalid_gain[6] = 0x87;
        assert!(matches!(
            decode_headset_eq(&invalid_gain, Equalizer::Game),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn headset_game_eq_presets_match_captured_bytes_and_round_trip() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback & Built-in equalizer presets (2026-12-27)
        let flat_game: [u8; 63] = [
            0x00, 0x32, 0x00, //
            0x20, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0x40, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0x7D, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0xFA, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0xF4, 0x01, 0x01, 0x00, 0x86, 0x05, //
            0xE8, 0x03, 0x01, 0x00, 0x86, 0x05, //
            0xD0, 0x07, 0x01, 0x00, 0x86, 0x05, //
            0xA0, 0x0F, 0x01, 0x00, 0x86, 0x05, //
            0x40, 0x1F, 0x01, 0x00, 0x86, 0x05, //
            0x80, 0x3E, 0x01, 0x00, 0x86, 0x05, //
        ];
        let bass_boost: [u8; 63] = [
            0x00, 0x32, 0x00, //
            0x20, 0x00, 0x04, 0x23, 0x86, 0x05, //
            0x40, 0x00, 0x01, 0x37, 0x86, 0x05, //
            0x7D, 0x00, 0x01, 0x28, 0x86, 0x05, //
            0xFA, 0x00, 0x01, 0x0A, 0x86, 0x05, //
            0xF4, 0x01, 0x01, 0xF1, 0x86, 0x05, //
            0xE8, 0x03, 0x01, 0xF1, 0x86, 0x05, //
            0xD0, 0x07, 0x01, 0xF6, 0x86, 0x05, //
            0xA0, 0x0F, 0x01, 0xF6, 0x86, 0x05, //
            0x40, 0x1F, 0x01, 0xF6, 0x86, 0x05, //
            0x80, 0x3E, 0x05, 0xF6, 0x86, 0x05, //
        ];
        let smiley: [u8; 63] = [
            0x00, 0x32, 0x00, //
            0x20, 0x00, 0x04, 0x1E, 0x86, 0x05, //
            0x40, 0x00, 0x01, 0x23, 0x86, 0x05, //
            0x7D, 0x00, 0x01, 0x0F, 0x86, 0x05, //
            0xFA, 0x00, 0x01, 0xF1, 0x86, 0x05, //
            0xF4, 0x01, 0x01, 0xD8, 0x86, 0x05, //
            0xE8, 0x03, 0x01, 0xD8, 0x86, 0x05, //
            0xD0, 0x07, 0x01, 0xE7, 0x86, 0x05, //
            0xA0, 0x0F, 0x01, 0x0F, 0x86, 0x05, //
            0x40, 0x1F, 0x01, 0x1E, 0x86, 0x05, //
            0x80, 0x3E, 0x05, 0x28, 0x86, 0x05, //
        ];
        let focus: [u8; 63] = [
            0x00, 0x32, 0x00, //
            0x20, 0x00, 0x04, 0xCE, 0x86, 0x05, //
            0x40, 0x00, 0x01, 0xDD, 0x86, 0x05, //
            0x7D, 0x00, 0x01, 0xF6, 0x86, 0x05, //
            0xFA, 0x00, 0x01, 0xDD, 0x86, 0x05, //
            0xF4, 0x01, 0x01, 0xE7, 0x86, 0x05, //
            0xE8, 0x03, 0x01, 0x28, 0x86, 0x05, //
            0xD0, 0x07, 0x01, 0x3C, 0x86, 0x05, //
            0xA0, 0x0F, 0x01, 0x23, 0x86, 0x05, //
            0x40, 0x1F, 0x01, 0xDD, 0x86, 0x05, //
            0x80, 0x3E, 0x05, 0x00, 0x86, 0x05, //
        ];
        for (preset, expected_name, raw) in [
            (GamePreset::Flat, "Flat", &flat_game),
            (GamePreset::Bass, "Bass Boost", &bass_boost),
            (GamePreset::Smiley, "Smiley", &smiley),
            (GamePreset::Focus, "Focus", &focus),
        ] {
            let (name, bands) = headset_game_preset_spec(preset).unwrap();
            assert_eq!(name, expected_name);
            let encoded = encode_headset_eq_write(Equalizer::Game, &bands);
            assert_eq!(&encoded[3..63], &raw[3..63]);
            let decoded = decode_headset_eq(raw, Equalizer::Game).unwrap();
            assert_eq!(match_headset_game_preset(&decoded), preset);
        }
        assert!(headset_game_preset_spec(GamePreset::Custom).is_none());

        let mut custom = decode_headset_eq(&bass_boost, Equalizer::Game).unwrap();
        custom[0].gain = Gain::new(15).unwrap();
        assert_eq!(match_headset_game_preset(&custom), GamePreset::Custom);
    }

    #[test]
    fn headset_mic_eq_presets_match_captured_bytes_and_round_trip() {
        // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback & Built-in equalizer presets (2026-12-27)
        let flat_mic: [u8; 63] = [
            0x00, 0x32, 0x02, //
            0x20, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0x40, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0x7D, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0xFA, 0x00, 0x01, 0x00, 0x86, 0x05, //
            0xF4, 0x01, 0x01, 0x00, 0x86, 0x05, //
            0xE8, 0x03, 0x01, 0x00, 0x86, 0x05, //
            0xD0, 0x07, 0x01, 0x00, 0x86, 0x05, //
            0xA0, 0x0F, 0x01, 0x00, 0x86, 0x05, //
            0x40, 0x1F, 0x01, 0x00, 0x86, 0x05, //
            0x80, 0x3E, 0x01, 0x00, 0x86, 0x05, //
        ];
        let deep_voice: [u8; 63] = [
            0x00, 0x32, 0x02, //
            0x1F, 0x00, 0x04, 0x88, 0xC3, 0x02, //
            0x3E, 0x00, 0x01, 0x28, 0xC3, 0x02, //
            0x7D, 0x00, 0x01, 0x28, 0xC3, 0x02, //
            0xFA, 0x00, 0x01, 0x1E, 0xC3, 0x02, //
            0xF4, 0x01, 0x01, 0x00, 0xC3, 0x02, //
            0xE8, 0x03, 0x01, 0xE2, 0xC3, 0x02, //
            0xD0, 0x07, 0x01, 0xF6, 0xC3, 0x02, //
            0xA0, 0x0F, 0x01, 0x00, 0xC3, 0x02, //
            0x40, 0x1F, 0x01, 0x00, 0xC3, 0x02, //
            0x80, 0x3E, 0x05, 0x00, 0xC3, 0x02, //
        ];
        let clarity: [u8; 63] = [
            0x00, 0x32, 0x02, //
            0x1F, 0x00, 0x04, 0x88, 0xC3, 0x02, //
            0x3E, 0x00, 0x01, 0x88, 0xC3, 0x02, //
            0x7D, 0x00, 0x01, 0xD8, 0xC3, 0x02, //
            0xFA, 0x00, 0x01, 0xD8, 0xC3, 0x02, //
            0xF4, 0x01, 0x01, 0x00, 0xC3, 0x02, //
            0xE8, 0x03, 0x01, 0x00, 0xC3, 0x02, //
            0xD0, 0x07, 0x01, 0x1E, 0xC3, 0x02, //
            0xA0, 0x0F, 0x01, 0x28, 0xC3, 0x02, //
            0x40, 0x1F, 0x01, 0x28, 0xC3, 0x02, //
            0x80, 0x3E, 0x05, 0x28, 0xC3, 0x02, //
        ];
        let balanced: [u8; 63] = [
            0x00, 0x32, 0x02, //
            0x1F, 0x00, 0x04, 0x88, 0xC3, 0x02, //
            0x3E, 0x00, 0x01, 0x00, 0xC3, 0x02, //
            0x7D, 0x00, 0x01, 0x00, 0xC3, 0x02, //
            0xFA, 0x00, 0x01, 0xE2, 0xC3, 0x02, //
            0xF4, 0x01, 0x01, 0xEC, 0xC3, 0x02, //
            0xE8, 0x03, 0x01, 0x00, 0xC3, 0x02, //
            0xD0, 0x07, 0x01, 0x14, 0xC3, 0x02, //
            0xA0, 0x0F, 0x01, 0x1E, 0xC3, 0x02, //
            0x40, 0x1F, 0x01, 0x0A, 0xC3, 0x02, //
            0x80, 0x3E, 0x05, 0x00, 0xC3, 0x02, //
        ];
        for (preset, expected_name, raw) in [
            (MicPreset::Flat, "Flat", &flat_mic),
            (MicPreset::Full, "Deep Voice", &deep_voice),
            (MicPreset::Clarity, "Clarity High Pitch", &clarity),
            (MicPreset::Balanced, "Balanced", &balanced),
        ] {
            let (name, bands) = headset_mic_preset_spec(preset).unwrap();
            assert_eq!(name, expected_name);
            let encoded = encode_headset_eq_write(Equalizer::Mic, &bands);
            assert_eq!(&encoded[3..63], &raw[3..63]);
            let decoded = decode_headset_eq(raw, Equalizer::Mic).unwrap();
            assert_eq!(match_headset_mic_preset(&decoded), preset);
        }
        assert!(headset_mic_preset_spec(MicPreset::Custom).is_none());
    }
}
