//! Driver tests for [`SteelSeriesKeyboard`] with shared mock and scripted transports.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use mygearpanel_core::{
    AutoShutOff, Battery, BluetoothCallAttenuation, Brightness, Connection, Device, DeviceEvent,
    Dpi, Error, HeadsetSetting, HeadsetSettingKind, Level, Lighting, MockTransport,
    MuteLedBrightness, Result, RgbColor, Setting, SettingKind, Transport, WaitHandle,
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
fn keyboard_with_a_layout_cannot_be_controlled_by_the_computer() {
    let mut keyboard = SteelSeriesKeyboard::new(SharedMock::default(), &MODELS[0]);

    assert_eq!(keyboard.keyboard_layout(), MODELS[0].layout);
    assert!(keyboard.keyboard_layout().is_some());
    assert!(keyboard.computer_control().is_none());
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
    assert_eq!(
        headset.supported_settings(),
        [
            SettingKind::Headset(HeadsetSettingKind::VolumeLimiter),
            SettingKind::Headset(HeadsetSettingKind::MicSensitivity),
            SettingKind::Headset(HeadsetSettingKind::MicMonitoring),
            SettingKind::Headset(HeadsetSettingKind::AutoShutOff),
            SettingKind::Headset(HeadsetSettingKind::MuteLedBrightness),
            SettingKind::Headset(HeadsetSettingKind::BluetoothOnPowerUp),
            SettingKind::Headset(HeadsetSettingKind::BluetoothCallAttenuation),
        ]
    );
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
        headset.poll_event(Duration::ZERO).unwrap(),
        Some(DeviceEvent::Connected)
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
    assert_eq!(transport.written().len(), 8);
    assert_eq!(&transport.written()[1][..2], &[0x00, 0x20]);
    assert_eq!(&transport.written()[2][..2], &[0x00, 0x20]);
    assert_eq!(&transport.written()[3][..2], &[0x00, 0x20]);
    assert_eq!(&transport.written()[4][..2], &[0x00, 0xA0]);
    assert_eq!(&transport.written()[5][..2], &[0x00, 0xA0]);
    assert_eq!(&transport.written()[6][..2], &[0x00, 0xB0]);
    assert_eq!(&transport.written()[7][..2], &[0x00, 0xB0]);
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

    let written = transport.written();
    assert_eq!(written.len(), 21);
    assert_eq!(&written[1][..3], &[0x00, 0x3A, 0x01]);
    assert_eq!(&written[2][..2], &[0x00, 0x09]);
    assert_eq!(&written[3][..3], &[0x00, 0x37, 0x03]);
    assert_eq!(&written[4][..2], &[0x00, 0x09]);
    assert_eq!(&written[5][..3], &[0x00, 0x39, 0x00]);
    assert_eq!(&written[6][..2], &[0x00, 0x09]);
    assert_eq!(&written[7][..3], &[0x00, 0x39, 0x01]);
    assert_eq!(&written[8][..2], &[0x00, 0x09]);
    assert_eq!(&written[9][..3], &[0x00, 0x39, 0x02]);
    assert_eq!(&written[10][..2], &[0x00, 0x09]);
    assert_eq!(&written[11][..3], &[0x00, 0x39, 0x03]);
    assert_eq!(&written[12][..2], &[0x00, 0x09]);
    assert_eq!(&written[13][..3], &[0x00, 0xA3, 0x0A]);
    assert_eq!(&written[14][..2], &[0x00, 0x09]);
    assert_eq!(&written[15][..3], &[0x00, 0xAE, 0x03]);
    assert_eq!(&written[16][..2], &[0x00, 0x09]);
    assert_eq!(&written[17][..3], &[0x00, 0xB2, 0x01]);
    assert_eq!(&written[18][..2], &[0x00, 0x09]);
    assert_eq!(&written[19][..3], &[0x00, 0xB3, 0x02]);
    assert_eq!(&written[20][..2], &[0x00, 0x09]);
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
