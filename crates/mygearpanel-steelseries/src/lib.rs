//! Driver for SteelSeries Apex keyboards (OLED display and RGB lighting) and
//! Arctis Nova 7 wireless headsets (connection state, battery, microphone, and
//! auto shut-off settings).
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/steelseries.md`.

#![forbid(unsafe_code)]

mod discovery;
mod driver;
mod layout;
mod models;
mod protocol;

pub use discovery::{
    find_headsets, find_headsets_except, find_headsets_noting, find_keyboards,
    find_keyboards_except, find_keyboards_noting,
};
pub use driver::{SteelSeriesHeadset, SteelSeriesKeyboard};
pub use layout::APEX_PRO_LAYOUT;
pub use models::{
    HEADSET_COMMAND_USAGE, HEADSET_COMMAND_USAGE_PAGE, HEADSET_NOTIFY_USAGE,
    HEADSET_NOTIFY_USAGE_PAGE, KeyIdRange, MODELS, Model, OLED_USAGE, OLED_USAGE_PAGE,
    VENDOR_APP_PROCESSES, VENDOR_ID, is_headset_command_collection, is_headset_notify_collection,
    is_oled_collection, model_for,
};
pub use protocol::{
    DIRECT_LIGHTING_COMMAND, DIRECT_LIGHTING_REPORT_LEN, FIRMWARE_VERSION_COMMAND,
    HEADSET_AUDIO_READ_COMMAND, HEADSET_EQ_BAND_COUNT, HEADSET_EQ_BAND_LEN,
    HEADSET_EQ_COMMIT_COMMAND, HEADSET_EQ_DOMAIN_GAME, HEADSET_EQ_DOMAIN_MIC,
    HEADSET_EQ_FREQUENCIES, HEADSET_EQ_NAME_READ_COMMAND, HEADSET_EQ_NAME_WRITE_COMMAND,
    HEADSET_EQ_READ_COMMAND, HEADSET_EQ_WRITE_COMMAND, HEADSET_EVENT_BATTERY,
    HEADSET_EVENT_CHARGING, HEADSET_EVENT_LINK, HEADSET_EVENT_MIC_MUTED,
    HEADSET_POWER_READ_COMMAND, HEADSET_REPORT_ID, HEADSET_REPORT_LEN, HEADSET_SAVE_COMMAND,
    HEADSET_SET_AUTO_OFF_COMMAND, HEADSET_SET_BT_CALL_ATTENUATION_COMMAND,
    HEADSET_SET_BT_ON_POWER_UP_COMMAND, HEADSET_SET_MIC_VOLUME_COMMAND,
    HEADSET_SET_MUTE_LED_COMMAND, HEADSET_SET_SIDETONE_COMMAND, HEADSET_SET_VOLUME_LIMITER_COMMAND,
    HEADSET_STATUS_COMMAND, HeadsetAudioSettings, HeadsetBluetoothSettings, HeadsetEqBand,
    HeadsetNotification, HeadsetPowerSettings, HeadsetStatus, KEYBOARD_REPORT_LEN,
    MAX_DIRECT_LIGHTING_KEYS, OLED_COMMAND, OLED_PIXELS_LEN, OLED_REPORT_ID, OLED_REPORT_LEN,
    ONBOARD_LIGHTING_COMMAND, ONBOARD_LIGHTING_REPORT_LEN, decode_firmware_version,
    decode_headset_audio, decode_headset_bluetooth, decode_headset_eq, decode_headset_mic_muted,
    decode_headset_notification, decode_headset_power, decode_headset_status, encode_direct_frame,
    encode_direct_lighting, encode_firmware_version_request, encode_headset_audio_read,
    encode_headset_auto_shut_off, encode_headset_bluetooth_call_attenuation,
    encode_headset_bluetooth_on_power_up, encode_headset_eq_commit, encode_headset_eq_name_read,
    encode_headset_eq_name_write, encode_headset_eq_read, encode_headset_eq_write,
    encode_headset_mic_volume, encode_headset_mute_led, encode_headset_power_read,
    encode_headset_save, encode_headset_sidetone, encode_headset_status_request,
    encode_headset_volume_limiter, encode_oled_frame, encode_onboard_lighting, eq_domain,
    headset_game_preset_spec, headset_mic_preset_spec, is_headset_audio_reply,
    is_headset_eq_name_reply, is_headset_eq_reply, is_headset_power_reply, is_headset_status_reply,
    match_headset_game_preset, match_headset_mic_preset,
};
