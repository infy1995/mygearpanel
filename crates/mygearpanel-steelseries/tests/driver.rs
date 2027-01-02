//! Driver tests for [`SteelSeriesKeyboard`] with shared mock and scripted transports.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    AutoShutOff, Band, Battery, BluetoothCallAttenuation, Brightness, Connection,
    ControlCapabilities, Device, DeviceEvent, DeviceKind, Dpi, Equalizer, Error, FirmwarePart,
    FirmwareVersion, Gain, GamePreset, HeadsetSetting, HeadsetSettingKind, Level, LightFrame,
    Lighting, MicPreset, MockTransport, MuteLedBrightness, PartId, Result, RgbColor, Setting,
    SettingKind, Transport, WaitHandle,
};
use mygearpanel_steelseries::{
    DIRECT_LIGHTING_REPORT_LEN, HEADSET_REPORT_LEN, MODELS, OLED_PIXELS_LEN, OLED_REPORT_LEN,
    ONBOARD_LIGHTING_REPORT_LEN, SteelSeriesHeadset, SteelSeriesKeyboard, find_headsets_except,
    find_headsets_noting, find_keyboards_except,
};

#[derive(Clone, Default)]
struct SharedMock(Rc<RefCell<MockTransport>>);

impl SharedMock {
    fn written(&self) -> Vec<Vec<u8>> {
        self.0.borrow().written().to_vec()
    }

    fn written_count(&self) -> usize {
        self.0.borrow().written().len()
    }

    fn written_features(&self) -> Vec<Vec<u8>> {
        self.0.borrow().written_features().to_vec()
    }
}

impl Transport for SharedMock {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.0.borrow_mut().write(report)
    }

    fn write_feature(&mut self, report: &[u8]) -> Result<()> {
        self.0.borrow_mut().write_feature(report)
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        self.0.borrow_mut().read(buf, timeout)
    }
}

struct DisconnectingTransport;

impl Transport for DisconnectingTransport {
    fn write(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::Disconnected)
    }

    fn write_feature(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::Disconnected)
    }

    fn read(&mut self, _buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        Err(Error::Disconnected)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        vec![WaitHandle(42)]
    }
}

#[test]
fn write_oled_sends_encoded_feature_report() {
    // capture: docs/protocols/captures/steelseries-apex-pro.md, OLED frame update (0x61), Top two rows lit
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);
    let mut pixels = [0_u8; OLED_PIXELS_LEN];
    pixels[..32].fill(0xFF);

    keyboard.write_oled(&pixels).unwrap();

    let features = transport.written_features();
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].len(), OLED_REPORT_LEN);
    assert_eq!(features[0][0], 0x00);
    assert_eq!(features[0][1], 0x61);
    assert_eq!(&features[0][2..34], &[0xFF; 32]);
    assert!(features[0][34..].iter().all(|&byte| byte == 0x00));
    assert_eq!(transport.written_count(), 0);
}

#[test]
fn clear_oled_sends_all_zero_feature_report() {
    // capture: docs/protocols/captures/steelseries-apex-pro.md, OLED frame update (0x61), Clear OLED
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    keyboard.clear_oled().unwrap();

    let features = transport.written_features();
    assert_eq!(features.len(), 1);
    assert_eq!(features[0][0], 0x00);
    assert_eq!(features[0][1], 0x61);
    assert!(features[0][2..].iter().all(|&byte| byte == 0x00));
}

#[test]
fn write_oled_rejects_wrong_length_without_writing_to_transport() {
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    let result = keyboard.write_oled(&[0_u8; OLED_PIXELS_LEN - 1]);

    assert!(matches!(result, Err(Error::Protocol { .. })));
    assert_eq!(transport.written_features().len(), 0);
    assert_eq!(transport.written_count(), 0);
}

/// Returns a whole input report of the keyboard that starts with `bytes`.
fn keyboard_report(bytes: &[u8]) -> Vec<u8> {
    let mut report = bytes.to_vec();
    report.resize(65, 0x00);
    report
}

// capture: docs/protocols/captures/steelseries-apex-pro.md, Firmware version (0x90)
const FIRMWARE_REPLY: [u8; 7] = [0x00, 0x34, 0x2E, 0x31, 0x36, 0x2E, 0x38];

#[test]
fn keyboard_firmware_is_read_past_reports_that_are_no_version() {
    let transport = SharedMock::default();
    // Built here: a command echo, nothing, and digits with something behind the zeros.
    for other in [
        &[0x00, 0x90, 0x34, 0x2E, 0x31][..],
        &[0x00],
        &[0x00, 0x34, 0x2E, 0x31, 0x00, 0x07],
        &FIRMWARE_REPLY,
    ] {
        transport
            .0
            .borrow_mut()
            .push_response(keyboard_report(other));
    }
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    let firmware = keyboard.firmware().unwrap();

    assert!(keyboard.tells_firmware());
    assert_eq!(
        firmware,
        [FirmwareVersion {
            part: FirmwarePart::Device,
            version: "4.16.8".to_owned(),
        }]
    );
    assert_eq!(transport.written(), [keyboard_report(&[0x00, 0x90])]);
    assert_eq!(transport.written_features().len(), 0);
}

#[test]
fn keyboard_that_does_not_tell_its_firmware_keeps_its_light_and_picture() {
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);
    let color = Lighting::Static(RgbColor::new(0x00, 0x80, 0xFF));
    keyboard.apply(Setting::Lighting(color)).unwrap();
    keyboard.write_oled(&[0xFF; OLED_PIXELS_LEN]).unwrap();
    let before = transport.written_features();
    transport.0.borrow_mut().push_timeout();

    let result = keyboard.firmware();

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(transport.written_features(), before);
    assert_eq!(transport.written_count(), 1);
    // The driver still knows the color.
    keyboard
        .apply(Setting::Brightness(Brightness::new(50).unwrap()))
        .unwrap();
    let features = transport.written_features();
    assert_eq!(features.last().unwrap()[3..7], [0x04, 0x00, 0x40, 0x80]);
}

/// A keyboard that never stops sending reports that are no version.
struct ChattyKeyboard {
    reads: usize,
}

impl Transport for ChattyKeyboard {
    fn write(&mut self, _report: &[u8]) -> Result<()> {
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        self.reads += 1;
        assert!(self.reads <= 200, "the driver has no deadline");
        std::thread::sleep(timeout.min(Duration::from_millis(10)));
        buf[..2].copy_from_slice(&[0x00, 0x90]);
        Ok(2)
    }
}

#[test]
fn keyboard_firmware_in_a_stream_of_other_reports_times_out_after_500_ms() {
    let mut keyboard = SteelSeriesKeyboard::new(ChattyKeyboard { reads: 0 }, &MODELS[0]);
    let start = Instant::now();

    let result = keyboard.firmware();

    assert!(matches!(result, Err(Error::Timeout)));
    assert!(start.elapsed() >= Duration::from_millis(500));
}

#[test]
fn apply_and_read_unsupported_setting_write_nothing() {
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    let apply = keyboard.apply(Setting::Dpi(Dpi::new(800).unwrap()));
    let read = keyboard.read(SettingKind::Dpi);

    assert!(matches!(
        apply,
        Err(Error::UnsupportedSetting(SettingKind::Dpi))
    ));
    assert!(matches!(
        read,
        Err(Error::UnsupportedSetting(SettingKind::Dpi))
    ));
    assert_eq!(transport.written_features().len(), 0);
    assert_eq!(transport.written_count(), 0);
}

#[test]
fn write_oled_and_poll_propagate_disconnected_error() {
    let mut keyboard = SteelSeriesKeyboard::new(DisconnectingTransport, &MODELS[0]);

    let write_result = keyboard.write_oled(&[0_u8; OLED_PIXELS_LEN]);
    let poll_result = keyboard.poll_event(Duration::ZERO);

    assert!(matches!(write_result, Err(Error::Disconnected)));
    assert!(matches!(poll_result, Err(Error::Disconnected)));
    assert_eq!(keyboard.wait_handles(), [WaitHandle(42)]);
}

#[test]
fn discovery_skips_unknown_or_skipped_models() {
    let unknown = find_keyboards_except(0x9999, || Ok(MockTransport::new()), |_| false);
    let skipped = find_keyboards_except(0x1610, || Ok(MockTransport::new()), |pid| pid == 0x1610);
    let found = find_keyboards_except(0x1610, || Ok(MockTransport::new()), |_| false);

    assert!(unknown.is_empty());
    assert!(skipped.is_empty());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].info().name, "Apex Pro");
}

#[test]
fn supported_settings_and_read_report_write_only_lighting_and_brightness() {
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    assert_eq!(
        keyboard.supported_settings(),
        [SettingKind::Brightness, SettingKind::Lighting]
    );
    assert_eq!(keyboard.read(SettingKind::Lighting).unwrap(), None);
    assert_eq!(keyboard.read(SettingKind::Brightness).unwrap(), None);
    assert_eq!(transport.written_features().len(), 0);
    assert_eq!(transport.written_count(), 0);
}

#[test]
fn apply_static_lighting_sends_direct_rgb_feature_report() {
    // capture: docs/protocols/captures/steelseries-apex-pro.md, Direct RGB (0x3A), Full 112-key test
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    keyboard
        .apply(Setting::Lighting(Lighting::Static(RgbColor::new(
            0x00, 0x40, 0x80,
        ))))
        .unwrap();

    let features = transport.written_features();
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].len(), DIRECT_LIGHTING_REPORT_LEN);
    assert_eq!(
        &features[0][0..7],
        &[0x00, 0x3A, 0x70, 0x04, 0x00, 0x40, 0x80]
    );
    assert_eq!(&features[0][447..451], &[0xFB, 0x00, 0x40, 0x80]);
    assert_eq!(transport.written_count(), 0);
}

#[test]
fn apply_brightness_while_onboard_sends_nothing_and_applies_on_next_static_color() {
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    keyboard
        .apply(Setting::Brightness(Brightness::new(50).unwrap()))
        .unwrap();
    assert_eq!(transport.written_features().len(), 0);
    assert_eq!(transport.written_count(), 0);

    keyboard
        .apply(Setting::Lighting(Lighting::Static(RgbColor::new(
            0x00, 0x80, 0xFF,
        ))))
        .unwrap();
    let features = transport.written_features();
    assert_eq!(features.len(), 1);
    assert_eq!(&features[0][3..7], &[0x04, 0x00, 0x40, 0x80]);

    keyboard
        .apply(Setting::Brightness(Brightness::new(25).unwrap()))
        .unwrap();
    let features = transport.written_features();
    assert_eq!(features.len(), 2);
    assert_eq!(&features[1][3..7], &[0x04, 0x00, 0x20, 0x40]);
}

#[test]
fn apply_onboard_on_fresh_driver_sends_0x3b_report() {
    // capture: docs/protocols/captures/steelseries-apex-pro.md, Return to onboard lighting (0x3B)
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    keyboard
        .apply(Setting::Lighting(Lighting::Onboard))
        .unwrap();

    let written = transport.written();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].len(), ONBOARD_LIGHTING_REPORT_LEN);
    assert_eq!(written[0][0], 0x00);
    assert_eq!(written[0][1], 0x3B);
    assert!(written[0][2..].iter().all(|&byte| byte == 0x00));
    assert_eq!(transport.written_features().len(), 0);
}

#[test]
fn apply_onboard_after_static_lighting_sends_0x3b_each_time() {
    // capture: docs/protocols/captures/steelseries-apex-pro.md, Return to onboard lighting (0x3B)
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    keyboard
        .apply(Setting::Lighting(Lighting::Static(RgbColor::new(
            0xFF, 0x00, 0x00,
        ))))
        .unwrap();
    keyboard
        .apply(Setting::Lighting(Lighting::Onboard))
        .unwrap();
    keyboard
        .apply(Setting::Lighting(Lighting::Onboard))
        .unwrap();

    let written = transport.written();
    assert_eq!(written.len(), 2);
    for report in &written {
        assert_eq!(report.len(), ONBOARD_LIGHTING_REPORT_LEN);
        assert_eq!(report[0], 0x00);
        assert_eq!(report[1], 0x3B);
        assert!(report[2..].iter().all(|&byte| byte == 0x00));
    }
}

#[test]
fn apply_lighting_propagates_transport_error_without_updating_state() {
    let mut keyboard = SteelSeriesKeyboard::new(DisconnectingTransport, &MODELS[0]);

    let static_err = keyboard.apply(Setting::Lighting(Lighting::Static(RgbColor::new(
        0x10, 0x20, 0x30,
    ))));
    let onboard_err = keyboard.apply(Setting::Lighting(Lighting::Onboard));

    assert!(matches!(static_err, Err(Error::Disconnected)));
    assert!(matches!(onboard_err, Err(Error::Disconnected)));
    // Because the static color write failed, the driver stayed on Onboard and
    // a subsequent brightness update writes nothing.
    keyboard
        .apply(Setting::Brightness(Brightness::new(50).unwrap()))
        .unwrap();
}

#[test]
fn keyboard_with_a_layout_offers_lights_only_computer_control() {
    let mut keyboard = SteelSeriesKeyboard::new(SharedMock::default(), &MODELS[0]);

    assert_eq!(keyboard.keyboard_layout(), MODELS[0].layout);
    assert!(keyboard.keyboard_layout().is_some());
    let control = keyboard.computer_control().unwrap();
    assert_eq!(
        control.control_capabilities(),
        ControlCapabilities::default()
    );
    assert_eq!(control.keep_alive_every(), None);
}

#[test]
fn computer_control_shows_per_key_frames_scales_brightness_and_restores_onboard_on_stop() {
    // capture: docs/protocols/captures/steelseries-apex-pro.md, Direct RGB (0x3A) and Return to onboard lighting (0x3B)
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);

    // Before start, show() refuses without touching the transport and stop() is a no-op.
    let mut frame = LightFrame::filled(RgbColor::new(0x00, 0x40, 0x80));
    frame.set(PartId(0x04), RgbColor::new(0xFF, 0x00, 0x00));
    assert!(matches!(
        keyboard.computer_control().unwrap().show(&frame),
        Err(Error::Protocol { .. })
    ));
    keyboard.computer_control().unwrap().stop().unwrap();
    assert_eq!(transport.written_features().len(), 0);
    assert_eq!(transport.written_count(), 0);

    // start() marks control active without sending a report ahead of show().
    keyboard.computer_control().unwrap().start().unwrap();
    assert_eq!(transport.written_features().len(), 0);

    keyboard.computer_control().unwrap().show(&frame).unwrap();
    let features = transport.written_features();
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].len(), DIRECT_LIGHTING_REPORT_LEN);
    assert_eq!(&features[0][0..3], &[0x00, 0x3A, 0x70]);
    assert_eq!(&features[0][3..7], &[0x04, 0xFF, 0x00, 0x00]);
    assert_eq!(&features[0][7..11], &[0x05, 0x00, 0x40, 0x80]);

    // Brightness change rescales and resends the active per-key frame.
    keyboard
        .apply(Setting::Brightness(Brightness::new(50).unwrap()))
        .unwrap();
    let features = transport.written_features();
    assert_eq!(features.len(), 2);
    assert_eq!(&features[1][3..7], &[0x04, 0x80, 0x00, 0x00]);
    assert_eq!(&features[1][7..11], &[0x05, 0x00, 0x20, 0x40]);

    // stop() sends 0x3B once; a second stop() does nothing.
    keyboard.computer_control().unwrap().stop().unwrap();
    keyboard.computer_control().unwrap().stop().unwrap();
    let written = transport.written();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].len(), ONBOARD_LIGHTING_REPORT_LEN);
    assert_eq!(&written[0][0..2], &[0x00, 0x3B]);
    assert!(written[0][2..].iter().all(|&byte| byte == 0x00));

    // After stop(), show() refuses again and brightness changes send nothing.
    assert!(matches!(
        keyboard.computer_control().unwrap().show(&frame),
        Err(Error::Protocol { .. })
    ));
    keyboard
        .apply(Setting::Brightness(Brightness::new(25).unwrap()))
        .unwrap();
    assert_eq!(transport.written_features().len(), 2);
}

struct TimeoutOnWriteTransport {
    features: Rc<RefCell<Vec<Vec<u8>>>>,
}

impl Transport for TimeoutOnWriteTransport {
    fn write(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::Timeout)
    }

    fn write_feature(&mut self, report: &[u8]) -> Result<()> {
        self.features.borrow_mut().push(report.to_vec());
        Ok(())
    }

    fn read(&mut self, _buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        Err(Error::Timeout)
    }
}

#[test]
fn computer_control_stop_failure_clears_controlled_so_static_brightness_still_works() {
    let features = Rc::new(RefCell::new(Vec::new()));
    let transport = TimeoutOnWriteTransport {
        features: Rc::clone(&features),
    };
    let mut keyboard = SteelSeriesKeyboard::new(transport, &MODELS[0]);

    let frame = LightFrame::filled(RgbColor::new(0x00, 0x40, 0x80));
    keyboard.computer_control().unwrap().start().unwrap();
    keyboard.computer_control().unwrap().show(&frame).unwrap();

    // stop() fails on the 0x3B write, yet control state is cleared.
    assert!(matches!(
        keyboard.computer_control().unwrap().stop(),
        Err(Error::Timeout)
    ));
    assert!(matches!(
        keyboard.computer_control().unwrap().show(&frame),
        Err(Error::Protocol { .. })
    ));

    // Restoring a static color and then changing brightness still sends the
    // scaled direct-RGB report instead of getting stuck in the controlled branch.
    keyboard
        .apply(Setting::Lighting(Lighting::Static(RgbColor::new(
            0x00, 0x80, 0xFF,
        ))))
        .unwrap();
    keyboard
        .apply(Setting::Brightness(Brightness::new(50).unwrap()))
        .unwrap();

    let sent = features.borrow();
    assert_eq!(sent.len(), 3);
    assert_eq!(&sent[2][3..7], &[0x04, 0x00, 0x40, 0x80]);
}

#[derive(Clone, Default)]
struct ScriptedMock {
    written: Rc<RefCell<Vec<Vec<u8>>>>,
    reads: Rc<RefCell<std::collections::VecDeque<Result<Vec<u8>>>>>,
}

impl ScriptedMock {
    fn with_replies(replies: impl IntoIterator<Item = Vec<u8>>) -> Self {
        Self {
            written: Rc::new(RefCell::new(Vec::new())),
            reads: Rc::new(RefCell::new(replies.into_iter().map(Ok).collect())),
        }
    }

    fn push_reply(&self, reply: Vec<u8>) {
        self.reads.borrow_mut().push_back(Ok(reply));
    }

    fn written(&self) -> Vec<Vec<u8>> {
        self.written.borrow().clone()
    }
}

impl Transport for ScriptedMock {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.written.borrow_mut().push(report.to_vec());
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let next = self
            .reads
            .borrow_mut()
            .pop_front()
            .unwrap_or(Err(Error::Timeout))?;
        let len = next.len().min(buf.len());
        buf[..len].copy_from_slice(&next[..len]);
        Ok(len)
    }
}

#[test]
fn headset_connect_online_reads_battery_and_skips_chatmix_jitter() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback, Status (b0)
    let transport = ScriptedMock::with_replies([
        vec![0x00, 0x45, 0x64, 0x64],
        vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    assert!(!headset.is_waiting());
    assert_eq!(headset.connection(), Connection::Wireless);
    assert_eq!(headset.info().name, "Arctis Nova 7 Wireless");
    assert_eq!(headset.info().product_id, 0x22A1);
    assert_eq!(headset.supported_settings().len(), 30);
    assert_eq!(
        &headset.supported_settings()[..8],
        [
            SettingKind::Headset(HeadsetSettingKind::VolumeLimiter),
            SettingKind::Headset(HeadsetSettingKind::MicMuted),
            SettingKind::Headset(HeadsetSettingKind::MicSensitivity),
            SettingKind::Headset(HeadsetSettingKind::MicMonitoring),
            SettingKind::Headset(HeadsetSettingKind::AutoShutOff),
            SettingKind::Headset(HeadsetSettingKind::MuteLedBrightness),
            SettingKind::Headset(HeadsetSettingKind::BluetoothOnPowerUp),
            SettingKind::Headset(HeadsetSettingKind::BluetoothCallAttenuation),
        ]
    );
    assert!(headset.supported_settings().contains(&SettingKind::Headset(
        HeadsetSettingKind::EqualizerBand(Equalizer::Game, Band::all().next().unwrap(),)
    )));
    assert!(headset.supported_settings().contains(&SettingKind::Headset(
        HeadsetSettingKind::EqualizerBand(Equalizer::Mic, Band::all().last().unwrap(),)
    )));
    assert!(headset.keeps_settings());
    assert!(!headset.reports_waking());
    assert!(headset.capabilities().unwrap().battery);
    assert_eq!(transport.written().len(), 1);
    assert_eq!(transport.written()[0].len(), HEADSET_REPORT_LEN);
    assert_eq!(&transport.written()[0][..2], &[0x00, 0xB0]);

    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications, USB-C charging cable plugged in
    transport.push_reply(vec![0x00, 0xB0, 0x03, 0x32, 0x01, 0x64, 0x64]);
    assert_eq!(
        headset.battery().unwrap(),
        Some(Battery::new(50, true).unwrap())
    );
}

#[test]
fn headset_connect_offline_sets_waiting_for_both_captured_replies() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications, Headset switched off
    for reply in [
        vec![0x00, 0xB0, 0x02, 0x2F, 0x00, 0x64, 0x64, 0x00, 0x00, 0x01],
        vec![0x00, 0xB0, 0x02, 0x30, 0x03, 0x64, 0x64],
    ] {
        let transport = ScriptedMock::with_replies([reply]);
        let mut headset = SteelSeriesHeadset::connect(transport, &MODELS[1]).unwrap();

        assert!(headset.is_waiting());
        assert_eq!(headset.battery().unwrap(), None);
    }
}

#[test]
fn headset_waiting_reports_connected_and_leaves_waiting_on_link_up_notification() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications, Headset switched on
    let transport = ScriptedMock::with_replies([vec![0x00, 0xB9, 0x03]]);
    let mut headset = SteelSeriesHeadset::waiting(transport, &MODELS[1]);

    assert!(headset.is_waiting());
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Connected)
    );
    assert!(!headset.is_waiting());
    assert_eq!(headset.take_notes(), ["00 b9 03"]);
}

#[test]
fn headset_tells_no_firmware_and_is_not_asked() {
    let transport = SharedMock::default();
    let mut status = keyboard_report(&[0x00, 0xB0, 0x03, 0x64, 0x03]);
    status.truncate(HEADSET_REPORT_LEN);
    transport.0.borrow_mut().push_response(status);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();
    let written = transport.written_count();

    assert!(!headset.tells_firmware());
    assert_eq!(headset.firmware().unwrap(), []);
    assert_eq!(transport.written_count(), written);
}

#[test]
fn headset_processes_live_notifications_and_ignores_unrelated_reports() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications
    let transport = ScriptedMock::with_replies([
        vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64],
        vec![0x00, 0x45, 0x64, 0x64],
        vec![0x00, 0x52, 0x00, 0x01],
        vec![0x00, 0xB0, 0x03, 0x2F, 0x03, 0x64, 0x64],
        vec![0x00, 0xB7, 0x2F],
        vec![0x00, 0xBB, 0x01],
        vec![0x00, 0xB7, 0x32],
        vec![0x00, 0xBB, 0x03],
        vec![0x00, 0xB9, 0x02],
        vec![0x00, 0xB9, 0x03],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::SettingChanged(Setting::Headset(
            HeadsetSetting::MicMuted(true)
        )))
    );
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Battery(Battery::new(47, false).unwrap()))
    );
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Battery(Battery::new(47, true).unwrap()))
    );
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Battery(Battery::new(50, true).unwrap()))
    );
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Battery(Battery::new(50, false).unwrap()))
    );
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Disconnected)
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::MicMuted))
            .unwrap(),
        None
    );
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Connected)
    );
    // Disconnect clears the last known mute state, so a matching 0x52 report
    // after reconnect is emitted rather than suppressed as unchanged.
    transport.push_reply(vec![0x00, 0x52, 0x00, 0x01]);
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::SettingChanged(Setting::Headset(
            HeadsetSetting::MicMuted(true)
        )))
    );

    // take_control refreshes status and queues the fresh battery event.
    transport.push_reply(vec![0x00, 0xB0, 0x03, 0x31, 0x03, 0x64, 0x64]);
    headset.take_control().unwrap();
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Battery(Battery::new(49, false).unwrap()))
    );
}

#[test]
fn headset_rejects_apply_and_read_without_writing() {
    let transport = ScriptedMock::with_replies([vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64]]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();
    let writes_before = transport.written().len();

    assert!(matches!(
        headset.apply(Setting::Dpi(Dpi::new(800).unwrap())),
        Err(Error::UnsupportedSetting(SettingKind::Dpi))
    ));
    assert!(matches!(
        headset.apply(Setting::Headset(HeadsetSetting::MicMuted(true))),
        Err(Error::InvalidValue {
            setting: SettingKind::Headset(HeadsetSettingKind::MicMuted),
            ..
        })
    ));
    assert!(matches!(
        headset.apply(Setting::Headset(HeadsetSetting::GamePreset(
            GamePreset::Custom
        ))),
        Err(Error::InvalidValue {
            setting: SettingKind::Headset(HeadsetSettingKind::GamePreset),
            ..
        })
    ));
    assert!(matches!(
        headset.apply(Setting::Headset(HeadsetSetting::MicPreset(
            MicPreset::Custom
        ))),
        Err(Error::InvalidValue {
            setting: SettingKind::Headset(HeadsetSettingKind::MicPreset),
            ..
        })
    ));
    assert!(matches!(
        headset.read(SettingKind::Dpi),
        Err(Error::UnsupportedSetting(SettingKind::Dpi))
    ));
    assert_eq!(transport.written().len(), writes_before);
}

#[test]
fn headset_read_queries_fresh_values_each_time() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Persistence test
    let transport = ScriptedMock::with_replies([
        vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64, 0x00, 0x01, 0x01],
        vec![0x00, 0x20, 0x04, 0x02, 0x00],
        vec![0x00, 0x20, 0x04, 0x02, 0x00],
        vec![0x00, 0x20, 0x07, 0x01, 0x01],
        vec![0x00, 0xA0, 0x0F, 0x03, 0x01, 0x00, 0xFF],
        vec![0x00, 0xA0, 0x1E, 0x02, 0x01, 0x00, 0xFF],
        vec![0x00, 0xB0, 0x03, 0x64, 0x03, 0x64, 0x64, 0x02, 0x01, 0x01],
        vec![0x00, 0xB0, 0x03, 0x64, 0x03, 0x64, 0x64, 0x00, 0x00, 0x02],
        vec![
            0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x01,
        ],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::VolumeLimiter))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::VolumeLimiter(false)))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::MicSensitivity))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::MicSensitivity(
            Level::new(57).unwrap()
        )))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::MicMonitoring))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::MicMonitoring(
            Level::new(33).unwrap()
        )))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::AutoShutOff))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::AutoShutOff(
            AutoShutOff::Other(15)
        )))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::MuteLedBrightness))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::MuteLedBrightness(
            MuteLedBrightness::Medium
        )))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::BluetoothOnPowerUp))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::BluetoothOnPowerUp(true)))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(
                HeadsetSettingKind::BluetoothCallAttenuation
            ))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::BluetoothCallAttenuation(
            BluetoothCallAttenuation::MuteGame
        )))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::MicMuted))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::MicMuted(true)))
    );
    assert_eq!(transport.written().len(), 9);
    assert_eq!(&transport.written()[1][..2], &[0x00, 0x20]);
    assert_eq!(&transport.written()[2][..2], &[0x00, 0x20]);
    assert_eq!(&transport.written()[3][..2], &[0x00, 0x20]);
    assert_eq!(&transport.written()[4][..2], &[0x00, 0xA0]);
    assert_eq!(&transport.written()[5][..2], &[0x00, 0xA0]);
    assert_eq!(&transport.written()[6][..2], &[0x00, 0xB0]);
    assert_eq!(&transport.written()[7][..2], &[0x00, 0xB0]);
    assert_eq!(&transport.written()[8][..2], &[0x00, 0xB0]);
}

#[test]
fn headset_apply_writes_command_followed_by_save() {
    let transport = ScriptedMock::with_replies([vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64]]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    headset
        .apply(Setting::Headset(HeadsetSetting::VolumeLimiter(true)))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::MicSensitivity(
            Level::new(43).unwrap(),
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::MicMonitoring(
            Level::new(0).unwrap(),
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::MicMonitoring(
            Level::new(33).unwrap(),
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::MicMonitoring(
            Level::new(67).unwrap(),
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::MicMonitoring(
            Level::new(100).unwrap(),
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::AutoShutOff(
            AutoShutOff::After10Minutes,
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::MuteLedBrightness(
            MuteLedBrightness::High,
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::BluetoothOnPowerUp(true)))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::BluetoothCallAttenuation(
            BluetoothCallAttenuation::MuteGame,
        )))
        .unwrap();

    assert!(headset.has_unsaved_changes());
    headset.save_changes().unwrap();
    assert!(!headset.has_unsaved_changes());

    let written = transport.written();
    assert_eq!(written.len(), 12);
    assert_eq!(&written[1][..3], &[0x00, 0x3A, 0x01]);
    assert_eq!(&written[2][..3], &[0x00, 0x37, 0x03]);
    assert_eq!(&written[3][..3], &[0x00, 0x39, 0x00]);
    assert_eq!(&written[4][..3], &[0x00, 0x39, 0x01]);
    assert_eq!(&written[5][..3], &[0x00, 0x39, 0x02]);
    assert_eq!(&written[6][..3], &[0x00, 0x39, 0x03]);
    assert_eq!(&written[7][..3], &[0x00, 0xA3, 0x0A]);
    assert_eq!(&written[8][..3], &[0x00, 0xAE, 0x03]);
    assert_eq!(&written[9][..3], &[0x00, 0xB2, 0x01]);
    assert_eq!(&written[10][..3], &[0x00, 0xB3, 0x02]);
    assert_eq!(&written[11][..2], &[0x00, 0x09]);
}

#[test]
fn headset_offline_read_returns_none_and_apply_returns_disconnected() {
    let transport = ScriptedMock::with_replies([vec![0x00, 0xB0, 0x02, 0x2F, 0x00, 0x64, 0x64]]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();
    let writes_before = transport.written().len();

    headset.refresh().unwrap();
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::MicSensitivity))
            .unwrap(),
        None
    );
    assert!(matches!(
        headset.apply(Setting::Headset(HeadsetSetting::AutoShutOff(
            AutoShutOff::After30Minutes
        ))),
        Err(Error::Disconnected)
    ));
    assert_eq!(transport.written().len(), writes_before);
}

#[test]
fn discovery_separates_keyboard_and_headset_models() {
    let mut opened_keyboard = false;
    let keyboards = find_keyboards_except(
        0x22A1,
        || {
            opened_keyboard = true;
            Ok(SharedMock::default())
        },
        |_| false,
    );
    assert_eq!(keyboards.len(), 0);
    assert!(!opened_keyboard);

    let mut opened_headset = false;
    let headsets = find_headsets_except(
        0x1610,
        || {
            opened_headset = true;
            Ok(ScriptedMock::default())
        },
        |_| false,
    );
    assert_eq!(headsets.len(), 0);
    assert!(!opened_headset);
}

#[test]
fn headset_connect_times_out_when_transmitter_is_silent() {
    let transport = ScriptedMock::default();

    let result = SteelSeriesHeadset::connect(transport, &MODELS[1]);

    assert!(matches!(result, Err(Error::Timeout)));
}

#[test]
fn headset_connect_times_out_when_only_unrelated_reports_arrive() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Headset controls, ChatMix dial centered
    let transport =
        ScriptedMock::with_replies(std::iter::repeat_n(vec![0x00, 0x45, 0x64, 0x64], 20));

    let result = SteelSeriesHeadset::connect(transport, &MODELS[1]);

    assert!(matches!(result, Err(Error::Timeout)));
}

#[test]
fn headset_connect_and_battery_reject_invalid_status_reply() {
    let bad_link = ScriptedMock::with_replies([vec![0x00, 0xB0, 0x04, 0x30, 0x03]]);
    let connect_err = SteelSeriesHeadset::connect(bad_link, &MODELS[1]);
    assert!(matches!(connect_err, Err(Error::Protocol { .. })));

    let transport = ScriptedMock::with_replies([
        vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64],
        vec![0x00, 0xB0, 0x03, 0x65, 0x03, 0x64, 0x64],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport, &MODELS[1]).unwrap();
    let battery_err = headset.battery();
    assert!(matches!(battery_err, Err(Error::Protocol { .. })));
}

#[test]
fn headset_connect_discards_stale_connected_notification_ahead_of_status() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications, Headset switched on
    let transport = ScriptedMock::with_replies([
        vec![0x00, 0xB9, 0x03],
        vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport, &MODELS[1]).unwrap();

    assert!(!headset.is_waiting());
    assert_eq!(headset.poll_event(Duration::ZERO).unwrap(), None);
}

#[test]
fn find_headsets_noting_records_timeout_and_protocol_failures() {
    let mut notes = Vec::new();

    let timed_out = find_headsets_noting(
        0x22A1,
        || Ok(ScriptedMock::default()),
        |_| false,
        |line| notes.push(line),
    );
    let bad_reply = find_headsets_noting(
        0x22A1,
        || {
            Ok(ScriptedMock::with_replies([vec![
                0x00, 0xB0, 0x04, 0x30, 0x03,
            ]]))
        },
        |_| false,
        |line| notes.push(line),
    );

    assert_eq!(timed_out.len(), 0);
    assert_eq!(bad_reply.len(), 0);
    assert_eq!(notes.len(), 2);
    assert!(notes[0].contains("22A1"), "{}", notes[0]);
    assert!(notes[1].contains("22A1"), "{}", notes[1]);
}

#[test]
fn headset_connect_keeps_connected_notification_when_status_is_disconnected() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications
    let transport = ScriptedMock::with_replies([
        vec![0x00, 0xB9, 0x03],
        vec![0x00, 0xB0, 0x02, 0x30, 0x03, 0x64, 0x64],
    ]);

    let mut headset = SteelSeriesHeadset::connect(transport, &MODELS[1]).unwrap();

    assert!(headset.is_waiting());
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Connected)
    );
    assert!(!headset.is_waiting());
}

#[test]
fn headset_battery_queues_disconnected_when_status_drops() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications
    let transport = ScriptedMock::with_replies([
        vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64],
        vec![0x00, 0xB0, 0x02, 0x2F, 0x00, 0x64, 0x64, 0x00, 0x00, 0x01],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport, &MODELS[1]).unwrap();

    let battery = headset.battery().unwrap();

    assert_eq!(battery, None);
    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Disconnected)
    );
}

#[test]
fn headset_take_control_queues_disconnected_and_propagates_timeout() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Power, charging and battery notifications
    let transport = ScriptedMock::with_replies([
        vec![0x00, 0xB0, 0x03, 0x30, 0x03, 0x64, 0x64],
        vec![0x00, 0xB0, 0x02, 0x2F, 0x00, 0x64, 0x64, 0x00, 0x00, 0x01],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport, &MODELS[1]).unwrap();

    headset.take_control().unwrap();

    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Disconnected)
    );
    assert!(matches!(headset.take_control(), Err(Error::Timeout)));
}

// capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Startup readback (32 00) & Settings writes (Balanced 32 02)
const FLAT_GAME_EQ: [u8; 63] = [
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

const BALANCED_MIC_EQ: [u8; 63] = [
    0x00, 0x32, 0x02, //
    0x1F, 0x00, 0x04, 0x88, 0xC3, 0x02, // -12.0 dB
    0x3E, 0x00, 0x01, 0x00, 0xC3, 0x02, //
    0x7D, 0x00, 0x01, 0x00, 0xC3, 0x02, //
    0xFA, 0x00, 0x01, 0xE2, 0xC3, 0x02, // -3.0 dB
    0xF4, 0x01, 0x01, 0xEC, 0xC3, 0x02, // -2.0 dB
    0xE8, 0x03, 0x01, 0x00, 0xC3, 0x02, //
    0xD0, 0x07, 0x01, 0x14, 0xC3, 0x02, // +2.0 dB
    0xA0, 0x0F, 0x01, 0x1E, 0xC3, 0x02, // +3.0 dB
    0x40, 0x1F, 0x01, 0x0A, 0xC3, 0x02, // +1.0 dB
    0x80, 0x3E, 0x05, 0x00, 0xC3, 0x02, //
];

#[test]
fn headset_reads_ten_eq_bands_from_one_query_and_applies_single_band() {
    let transport = ScriptedMock::with_replies([
        vec![
            0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x00,
        ],
        FLAT_GAME_EQ.to_vec(),
        BALANCED_MIC_EQ.to_vec(),
        FLAT_GAME_EQ.to_vec(),
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    let flat_freqs = [32_u16, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
    for (band, freq) in Band::all().zip(flat_freqs) {
        assert_eq!(
            headset
                .read(SettingKind::Headset(HeadsetSettingKind::EqualizerBand(
                    Equalizer::Game,
                    band
                )))
                .unwrap(),
            Some(Setting::Headset(HeadsetSetting::EqualizerBand {
                equalizer: Equalizer::Game,
                band,
                gain: Gain::new(0).unwrap(),
                frequency_hz: Some(freq),
            }))
        );
    }
    let expected_mic: [(u16, i8); 10] = [
        (31, -120),
        (62, 0),
        (125, 0),
        (250, -30),
        (500, -20),
        (1000, 0),
        (2000, 20),
        (4000, 30),
        (8000, 10),
        (16000, 0),
    ];
    for (band, (freq, tenths)) in Band::all().zip(expected_mic) {
        assert_eq!(
            headset
                .read(SettingKind::Headset(HeadsetSettingKind::EqualizerBand(
                    Equalizer::Mic,
                    band
                )))
                .unwrap(),
            Some(Setting::Headset(HeadsetSetting::EqualizerBand {
                equalizer: Equalizer::Mic,
                band,
                gain: Gain::new(tenths).unwrap(),
                frequency_hz: Some(freq),
            }))
        );
    }
    // 1 connect (0xB0) + 1 game EQ read (0x32 00) + 1 mic EQ read (0x32 02).
    assert_eq!(transport.written().len(), 3);
    assert_eq!(&transport.written()[1][..3], &[0x00, 0x32, 0x00]);
    assert_eq!(&transport.written()[2][..3], &[0x00, 0x32, 0x02]);

    let first_band = Band::all().next().unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::EqualizerBand {
            equalizer: Equalizer::Game,
            band: first_band,
            gain: Gain::new(60).unwrap(),
            frequency_hz: Some(32),
        }))
        .unwrap();

    assert!(headset.has_unsaved_changes());
    let written = transport.written();
    // +1 read (0x32 00) + 3 write frames (0xA7, 0x33, 0x27); 0x09 waits for save_changes.
    assert_eq!(written.len(), 7);
    assert_eq!(&written[3][..3], &[0x00, 0x32, 0x00]);
    assert_eq!(
        &written[4][..10],
        &[0x00, 0xA7, 0x00, 0x01, b'C', b'u', b's', b't', b'o', b'm']
    );
    assert_eq!(
        &written[5][..9],
        &[0x00, 0x33, 0x00, 0x20, 0x00, 0x01, 0x3C, 0x86, 0x05]
    );
    assert_eq!(&written[6][..2], &[0x00, 0x27]);

    headset.save_changes().unwrap();
    assert!(!headset.has_unsaved_changes());
    assert_eq!(&transport.written()[7][..2], &[0x00, 0x09]);
}

#[test]
fn headset_apply_eq_enables_disabled_band_and_preserves_other_nine_bands() {
    // capture: docs/protocols/captures/steelseries-arctis-nova-7.md, Settings writes (#Blud 33 00)
    let blud_game = vec![
        0x00, 0x32, 0x00, //
        0x3C, 0x00, 0x01, 0x3C, 0xC3, 0x02, // band 0: 60 Hz, +6.0 dB
        0x78, 0x00, 0x01, 0x1E, 0xC3, 0x02, // band 1: 120 Hz, +3.0 dB
        0xFA, 0x00, 0x01, 0x0A, 0xC3, 0x02, // band 2: 250 Hz, +1.0 dB
        0xD0, 0x07, 0x01, 0x14, 0xE8, 0x03, // band 3: 2000 Hz, +2.0 dB
        0x70, 0x17, 0x01, 0x14, 0xC3, 0x02, // band 4: 6000 Hz, +2.0 dB
        0x40, 0x1F, 0x01, 0x14, 0xC3, 0x02, // band 5: 8000 Hz, +2.0 dB
        0xE0, 0x2E, 0x01, 0x28, 0xC3, 0x02, // band 6: 12000 Hz, +4.0 dB
        0x10, 0x27, 0x00, 0x00, 0xC3, 0x02, // band 7: 10000 Hz, type 0x00
        0x10, 0x27, 0x00, 0x00, 0xC3, 0x02, // band 8: 10000 Hz, type 0x00
        0x10, 0x27, 0x00, 0x00, 0xC3, 0x02, // band 9: 10000 Hz, type 0x00
    ];
    let transport = ScriptedMock::with_replies([
        vec![
            0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x00,
        ],
        blud_game.clone(),
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    let band7 = Band::all().nth(7).unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::EqualizerBand {
            equalizer: Equalizer::Game,
            band: band7,
            gain: Gain::new(25).unwrap(),
            frequency_hz: Some(10000),
        }))
        .unwrap();

    let written = transport.written();
    let eq_write = &written[3];
    assert_eq!(&eq_write[..3], &[0x00, 0x33, 0x00]);
    // Bands 0..7 unchanged.
    assert_eq!(&eq_write[3..3 + 7 * 6], &blud_game[3..3 + 7 * 6]);
    // Band 7 switched from type 0x00 to 0x01 with gain +2.5 dB (0x19), freq and Q kept.
    assert_eq!(
        &eq_write[3 + 7 * 6..3 + 8 * 6],
        &[0x10, 0x27, 0x01, 0x19, 0xC3, 0x02]
    );
    // Bands 8..10 unchanged.
    assert_eq!(
        &eq_write[3 + 8 * 6..3 + 10 * 6],
        &blud_game[3 + 8 * 6..3 + 10 * 6]
    );
}

#[test]
fn headset_reads_and_applies_game_and_mic_presets() {
    let transport = ScriptedMock::with_replies([
        vec![
            0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x00,
        ],
        FLAT_GAME_EQ.to_vec(),
        BALANCED_MIC_EQ.to_vec(),
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    // Reading band 0 then the preset reuses the single 0x32 query.
    let _ = headset
        .read(SettingKind::Headset(HeadsetSettingKind::EqualizerBand(
            Equalizer::Game,
            Band::all().next().unwrap(),
        )))
        .unwrap();
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::GamePreset))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::GamePreset(
            GamePreset::Flat
        )))
    );
    assert_eq!(
        headset
            .read(SettingKind::Headset(HeadsetSettingKind::MicPreset))
            .unwrap(),
        Some(Setting::Headset(HeadsetSetting::MicPreset(
            MicPreset::Balanced
        )))
    );
    assert_eq!(transport.written().len(), 3);

    headset
        .apply(Setting::Headset(HeadsetSetting::GamePreset(
            GamePreset::Bass,
        )))
        .unwrap();
    headset
        .apply(Setting::Headset(HeadsetSetting::MicPreset(
            MicPreset::Clarity,
        )))
        .unwrap();

    assert!(headset.has_unsaved_changes());
    let written = transport.written();
    assert_eq!(written.len(), 9);
    assert_eq!(
        &written[3][..14],
        &[
            0x00, 0xA7, 0x00, 0x00, b'B', b'a', b's', b's', b' ', b'B', b'o', b'o', b's', b't'
        ]
    );
    assert_eq!(
        &written[4][..9],
        &[0x00, 0x33, 0x00, 0x20, 0x00, 0x04, 0x23, 0x86, 0x05]
    );
    assert_eq!(&written[5][..2], &[0x00, 0x27]);

    assert_eq!(&written[6][..4], &[0x00, 0xA7, 0x02, 0x00]);
    assert_eq!(&written[6][4..22], b"Clarity High Pitch");
    assert_eq!(
        &written[7][..9],
        &[0x00, 0x33, 0x02, 0x1F, 0x00, 0x04, 0x88, 0xC3, 0x02]
    );
    assert_eq!(&written[8][..2], &[0x00, 0x27]);

    headset.save_changes().unwrap();
    assert!(!headset.has_unsaved_changes());
    assert_eq!(&transport.written()[9][..2], &[0x00, 0x09]);
}

#[test]
fn headset_backup_reads_both_equalizer_names_and_band_tables() {
    let transport = ScriptedMock::with_replies([
        vec![
            0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x00,
        ],
        vec![0x00, 0xA6, 0x00, 0x00, b'F', b'l', b'a', b't'],
        FLAT_GAME_EQ.to_vec(),
        vec![
            0x00, 0xA6, 0x02, 0x00, b'B', b'a', b'l', b'a', b'n', b'c', b'e', b'd',
        ],
        BALANCED_MIC_EQ.to_vec(),
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();

    assert!(headset.has_backup());
    let text = headset.backup().unwrap().unwrap();
    assert!(mygearpanel_core::is_whole_backup(
        text.as_bytes(),
        headset.info()
    ));
    assert!(text.contains("game_eq_name"));
    assert!(text.contains("game_eq_bands"));
    assert!(text.contains("mic_eq_name"));
    assert!(text.contains("mic_eq_bands"));
    let written = transport.written();
    assert_eq!(written.len(), 5);
    assert_eq!(&written[1][..3], &[0x00, 0xA6, 0x00]);
    assert_eq!(&written[2][..3], &[0x00, 0x32, 0x00]);
    assert_eq!(&written[3][..3], &[0x00, 0xA6, 0x02]);
    assert_eq!(&written[4][..3], &[0x00, 0x32, 0x02]);
}

#[test]
fn headset_save_changes_sends_nothing_when_clean_and_clears_on_disconnect() {
    let transport = ScriptedMock::with_replies([
        vec![
            0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x00,
        ],
        vec![0x00, 0xB9, 0x02],
    ]);
    let mut headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1]).unwrap();
    let initial_writes = transport.written().len();

    assert!(!headset.has_unsaved_changes());
    headset.save_changes().unwrap();
    assert_eq!(transport.written().len(), initial_writes);

    headset
        .apply(Setting::Headset(HeadsetSetting::VolumeLimiter(true)))
        .unwrap();
    assert!(headset.has_unsaved_changes());
    assert_eq!(transport.written().len(), initial_writes + 1);

    assert_eq!(
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Disconnected)
    );
    assert!(!headset.has_unsaved_changes());
    headset.save_changes().unwrap();
    assert_eq!(transport.written().len(), initial_writes + 1);
}

/// Returns a headset that is connected and answers with `replies`, and its transport.
fn headset_answering(
    replies: impl IntoIterator<Item = Vec<u8>>,
) -> mygearpanel_core::Result<(SteelSeriesHeadset<ScriptedMock>, ScriptedMock)> {
    let status = vec![
        0x00, 0xB0, 0x03, 0x57, 0x03, 0x64, 0x64, 0x00, 0x00, 0x01, 0x00,
    ];
    let transport = ScriptedMock::with_replies(std::iter::once(status).chain(replies));
    let headset = SteelSeriesHeadset::connect(transport.clone(), &MODELS[1])?;
    Ok((headset, transport))
}

#[test]
fn headset_custom_curve_is_read_and_written_back_byte_for_byte() {
    for (equalizer, recorded) in [
        (Equalizer::Game, FLAT_GAME_EQ),
        (Equalizer::Mic, BALANCED_MIC_EQ),
    ] {
        let mut curve = recorded.to_vec();
        // Built here: other gains, a shelf and a Q that no preset has.
        curve[5..9].copy_from_slice(&[0x04, 0xD3, 0x10, 0x04]);
        curve[12] = 0x2D;
        let (mut headset, transport) = headset_answering([curve.clone()]).unwrap();

        let text = headset.custom_curve(equalizer).unwrap().unwrap();
        headset.set_custom_curve(equalizer, &text).unwrap();

        let written = transport.written();
        // The status, the question, and the name, the curve and the end of the write.
        assert_eq!(written.len(), 5);
        assert_eq!(&written[1][1..3], &curve[1..3]);
        assert_eq!(
            &written[2][1..10],
            &[0xA7, curve[2], 0x01, b'C', b'u', b's', b't', b'o', b'm']
        );
        assert_eq!(&written[3][1..3], &[0x33, curve[2]]);
        assert_eq!(&written[3][3..63], &curve[3..63]);
        assert_eq!(&written[4][..2], &[0x00, 0x27]);
        assert!(headset.has_unsaved_changes());
    }
}

#[test]
fn headset_curve_of_a_preset_is_not_a_custom_one() {
    let (mut headset, _) =
        headset_answering([FLAT_GAME_EQ.to_vec(), BALANCED_MIC_EQ.to_vec()]).unwrap();

    assert_eq!(headset.custom_curve(Equalizer::Game).unwrap(), None);
    assert_eq!(headset.custom_curve(Equalizer::Mic).unwrap(), None);
}

#[test]
fn headset_custom_curve_is_asked_for_anew() {
    let mut changed = FLAT_GAME_EQ.to_vec();
    changed[6] = 0x0A;
    let (mut headset, _) = headset_answering([FLAT_GAME_EQ.to_vec(), changed]).unwrap();
    let preset = SettingKind::Headset(HeadsetSettingKind::GamePreset);
    headset.read(preset).unwrap();

    assert!(headset.custom_curve(Equalizer::Game).unwrap().is_some());
}

#[test]
fn headset_writes_nothing_for_a_damaged_curve() {
    let whole = "20000100c302".repeat(10);
    let too_loud = whole.replacen("0100", "0179", 1);
    let damaged = [
        "",
        "loud",
        &whole[2..],
        &format!("{whole}00"),
        &whole.replacen('2', "g", 1),
        &whole.replacen("20", "é", 1),
        &too_loud,
    ];
    for text in damaged {
        let (mut headset, transport) = headset_answering([]).unwrap();

        let result = headset.set_custom_curve(Equalizer::Game, text);

        assert!(
            matches!(result, Err(Error::InvalidValue { .. })),
            "{text:?}: {result:?}"
        );
        assert_eq!(transport.written().len(), 1, "{text:?}");
    }
    let (mut headset, _) = headset_answering([]).unwrap();
    headset.set_custom_curve(Equalizer::Game, &whole).unwrap();
}

#[test]
fn headset_that_is_off_has_no_curve_to_give_or_take() {
    let transport = ScriptedMock::with_replies([vec![0x00, 0xB0, 0x02, 0x2F, 0x00, 0x64, 0x64]]);
    let mut headset = SteelSeriesHeadset::connect(transport, &MODELS[1]).unwrap();
    let whole = "20000100c302".repeat(10);

    let read = headset.custom_curve(Equalizer::Game);
    let written = headset.set_custom_curve(Equalizer::Game, &whole);

    assert!(matches!(read, Err(Error::Disconnected)), "{read:?}");
    assert!(matches!(written, Err(Error::Disconnected)), "{written:?}");
}

#[test]
fn every_known_model_has_a_short_name() {
    let names: Vec<_> = MODELS
        .iter()
        .map(|model| {
            if model.kind == DeviceKind::Headset {
                SteelSeriesHeadset::waiting(MockTransport::new(), model).short_name()
            } else {
                SteelSeriesKeyboard::new(MockTransport::new(), model).short_name()
            }
        })
        .collect();

    assert_eq!(names, [Some("Apex Pro"), Some("Nova 7")]);
}

/// A keyboard for which the user never chose gets this without a click, so nothing else may be
/// among it.
#[test]
fn default_session_writes_only_the_known_requests() {
    // capture: docs/protocols/captures/steelseries-apex-pro.md, Direct RGB (0x3A) and Return to onboard lighting (0x3B)
    let transport = SharedMock::default();
    let mut keyboard = SteelSeriesKeyboard::new(transport.clone(), &MODELS[0]);
    let control = keyboard.computer_control().unwrap();

    control.start().unwrap();
    control
        .show(&LightFrame::filled(RgbColor::new(0x00, 0xCC, 0xFF)))
        .unwrap();
    control.stop().unwrap();

    let commands = |reports: Vec<Vec<u8>>| -> Vec<Vec<u8>> {
        reports.iter().map(|report| report[..2].to_vec()).collect()
    };
    assert_eq!(commands(transport.written_features()), [[0x00, 0x3A]]);
    assert_eq!(commands(transport.written()), [[0x00, 0x3B]]);
}
