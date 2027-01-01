//! A tiny, made-up driver that shows how real drivers are written and tested.
//!
//! The "protocol" here is invented: a DPI change is one 4-byte report and the
//! device acknowledges it with a 2-byte answer. Real drivers have the same
//! shape: pure `encode_*`/`decode_*` functions build and parse the bytes
//! (in a real driver crate they live in `protocol.rs`), and the driver only
//! glues them to a `Transport`.

#![forbid(unsafe_code)]

use std::time::Duration;

use mygearpanel_core::{
    Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, DeviceKind, Dpi, Error,
    KeyChange, KeyColors, KeyLayer, KeyPair, KeyWork, MockTransport, PairRule, PartId, PollingRate,
    Result, RgbColor, Setting, SettingKind, StoredWork, Transport, WaitHandle,
};

const TIMEOUT: Duration = Duration::from_millis(100);
const REPORT_ID: u8 = 0x10;
const COMMAND_SET_DPI: u8 = 0x01;
const STATUS_OK: u8 = 0x00;
const DPI_STEP: u32 = 50;

/// A driver for the invented example mouse.
///
/// It is generic over `Transport`, so tests can pass a `MockTransport`.
struct ExampleMouse<T: Transport> {
    transport: T,
    info: DeviceInfo,
}

impl<T: Transport> ExampleMouse<T> {
    /// Creates a driver that talks to the mouse through `transport`.
    fn new(transport: T) -> Self {
        Self {
            transport,
            info: DeviceInfo {
                vendor_id: 0x1234,
                product_id: 0x5678,
                name: "Example Mouse".to_owned(),
                kind: DeviceKind::Mouse,
            },
        }
    }

    /// Sends a DPI change and checks that the mouse acknowledges it.
    fn set_dpi(&mut self, dpi: Dpi) -> Result<()> {
        self.transport.write(&encode_set_dpi(dpi)?)?;

        let mut buf = [0u8; 8];
        let len = self.transport.read(&mut buf, TIMEOUT)?;
        decode_ack(buf.get(..len).unwrap_or_default())
    }
}

impl<T: Transport> Device for ExampleMouse<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &[SettingKind::Dpi]
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        match setting {
            Setting::Dpi(dpi) => self.set_dpi(dpi),
            // Listing every variant (no `_`) makes the compiler point here
            // when a new setting is added.
            other @ (Setting::DpiXy { .. }
            | Setting::DpiLevels(_)
            | Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Surface(_)
            | Setting::Switches(_)
            | Setting::ScrollGuard(_)
            | Setting::Lighting(_)
            | Setting::Brightness(_)
            | Setting::Sleep(_)
            | Setting::Debounce(_)
            | Setting::StoredLight(_)
            | Setting::Headset(_)) => Err(Error::UnsupportedSetting(other.kind())),
        }
    }

    fn connection(&self) -> Connection {
        Connection::Wired
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery: false,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: Vec::new(),
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        Err(Error::UnsupportedSetting(kind))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(None)
    }

    fn poll_event(&mut self, _timeout: Duration) -> Result<Option<DeviceEvent>> {
        Ok(None)
    }

    // Forwarded, or the device worker never wakes for this mouse's reports.
    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }
}

/// Builds the report that sets the DPI.
// [0] report id 0x10  [1] command 0x01  [2..4] DPI / 50 (big endian)
fn encode_set_dpi(dpi: Dpi) -> Result<[u8; 4]> {
    let units = u16::try_from(dpi.get() / DPI_STEP).map_err(|_| Error::InvalidValue {
        setting: SettingKind::Dpi,
        reason: format!("{dpi} is too high for this device"),
    })?;
    let [high, low] = units.to_be_bytes();
    Ok([REPORT_ID, COMMAND_SET_DPI, high, low])
}

/// Checks that an answer is a positive acknowledgement.
// [0] report id 0x10  [1] status (0x00 = ok)
fn decode_ack(answer: &[u8]) -> Result<()> {
    if answer == [REPORT_ID, STATUS_OK] {
        Ok(())
    } else {
        Err(Error::Protocol {
            message: format!("unexpected answer {answer:02x?}"),
        })
    }
}

#[test]
fn encode_set_dpi_puts_units_of_50_in_big_endian() {
    let dpi = Dpi::new(1600).unwrap();

    let report = encode_set_dpi(dpi).unwrap();

    // 1600 DPI is 32 units of 50, which is 0x0020.
    assert_eq!(report, [0x10, 0x01, 0x00, 0x20]);
}

#[test]
fn decode_ack_with_error_status_is_protocol_error() {
    let result = decode_ack(&[0x10, 0xFF]);

    assert!(
        matches!(result, Err(Error::Protocol { .. })),
        "got {result:?}"
    );
}

#[test]
fn apply_dpi_writes_set_dpi_report() {
    let mut transport = MockTransport::new();
    transport.push_response([REPORT_ID, STATUS_OK]);
    let mut mouse = ExampleMouse::new(transport);

    mouse.apply(Setting::Dpi(Dpi::new(1600).unwrap())).unwrap();

    assert_eq!(mouse.transport.written(), [vec![0x10, 0x01, 0x00, 0x20]]);
}

#[test]
fn apply_dpi_with_wrong_answer_is_protocol_error() {
    let mut transport = MockTransport::new();
    transport.push_response([0x10, 0xFF]);
    let mut mouse = ExampleMouse::new(transport);

    let err = mouse
        .apply(Setting::Dpi(Dpi::new(800).unwrap()))
        .unwrap_err();

    assert!(matches!(err, Error::Protocol { .. }), "got {err:?}");
}

#[test]
fn apply_unsupported_setting_is_rejected_without_io() {
    let mut mouse = ExampleMouse::new(MockTransport::new());

    let err = mouse
        .apply(Setting::PollingRate(PollingRate::Hz1000))
        .unwrap_err();

    assert!(matches!(
        err,
        Error::UnsupportedSetting(SettingKind::PollingRate)
    ));
    assert_eq!(mouse.transport.written().len(), 0, "nothing may be sent");
    assert_eq!(mouse.info().kind, DeviceKind::Mouse);
    assert_eq!(mouse.supported_settings(), [SettingKind::Dpi]);
}

#[test]
fn key_colors_of_a_device_that_stores_none_are_a_protocol_error_without_io() {
    let mut mouse = ExampleMouse::new(MockTransport::new());
    let colors = KeyColors::from_iter([(PartId(4), RgbColor::new(0xFF, 0x00, 0x00))]);

    let read = mouse.key_colors();
    let changed = mouse.change_key_colors(&colors);

    assert!(matches!(read, Err(Error::Protocol { .. })), "{read:?}");
    assert!(
        matches!(changed, Err(Error::Protocol { .. })),
        "{changed:?}"
    );
    assert_eq!(mouse.transport.written().len(), 0, "nothing may be sent");
}

#[test]
fn key_pairs_of_a_device_that_stores_none_are_a_protocol_error_without_io() {
    let mut mouse = ExampleMouse::new(MockTransport::new());
    let pair = KeyPair {
        first: PartId(4),
        second: PartId(7),
        rule: PairRule::Latest,
    };

    let results = [
        mouse.key_pairs().map(|_| ()),
        mouse.set_key_pair(&pair).map(|_| ()),
        mouse.separate_keys(pair.first, pair.second).map(|_| ()),
    ];

    for result in results {
        assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
    }
    assert_eq!(mouse.transport.written().len(), 0, "nothing may be sent");
}

#[test]
fn stored_keys_of_a_device_that_stores_none_are_a_protocol_error_without_io() {
    let mut mouse = ExampleMouse::new(MockTransport::new());
    let change = KeyChange {
        layer: KeyLayer::Plain,
        part: PartId(4),
        seen: StoredWork::Default,
        wanted: Some(KeyWork::Nothing),
    };

    let results = [
        mouse.stored_keys(KeyLayer::WithFn).map(|_| ()),
        mouse.change_key(&change).map(|_| ()),
    ];

    for result in results {
        assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
    }
    assert_eq!(mouse.transport.written().len(), 0, "nothing may be sent");
}
