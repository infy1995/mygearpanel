//! Driver tests for [`SteelSeriesKeyboard`] with shared mock and scripted transports.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use mygearpanel_core::{
    Brightness, Device, Dpi, Error, Lighting, MockTransport, Result, RgbColor, Setting,
    SettingKind, Transport, WaitHandle,
};
use mygearpanel_steelseries::{
    DIRECT_LIGHTING_REPORT_LEN, MODELS, OLED_PIXELS_LEN, OLED_REPORT_LEN,
    ONBOARD_LIGHTING_REPORT_LEN, SteelSeriesKeyboard, find_keyboards_except,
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
