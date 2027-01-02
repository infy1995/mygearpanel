//! Tests of the HID++ mouse driver, with a scripted transport.
//!
//! Replies are copied from the capture of the owner's mouse where it has
//! them (`// capture:` comments). The capture's requests are short; the
//! driver always sends the long form of the same request, so the expected
//! requests are built here from the recorded bytes. Replies the capture does
//! not hold say "Built here".

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use mygearpanel_core::{
    Battery, Connection, Device, DeviceEvent, DeviceParts, Dpi, Error, FirmwarePart,
    FirmwareVersion, LiftOff, MockTransport, OwnSettings, PollingRate, Result, ScrollGuard,
    Setting, SettingKind, SurfaceMode, SwitchMode, Transport, WaitHandle,
};
use mygearpanel_logitech::{
    LogitechMouse, MODELS, SECTOR_LEN, UNTESTED_MOUSE, find_mice, find_mice_except,
    find_mice_noting, is_sector_whole,
};

const RECEIVER_SLOT: u8 = 0x01;
const CABLE: u8 = 0xFF;
const POLL_TIMEOUT: Duration = Duration::from_millis(10);

// Replies to the connect sequence on the receiver, slot 1. Over the cable the
// capture has the same bytes with device index 0xFF, except the rate list.
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) getFeature `0x2202`, short request
const FEATURE_DPI: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x09];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) getFeature `0x8061`
const FEATURE_RATE: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x0c];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) getFeature `0x1004`
const FEATURE_BATTERY: [u8; 7] = [0x11, 0x01, 0x00, 0x0a, 0x06, 0x00, 0x05];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) getFeature `0x8100`
const FEATURE_ONBOARD: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x0d];
// Built here: getFeature 0x1D4B answered with index 0x04, the index read
// with getFeatureId (logitech.md, "Features of the PRO X Superlight 2").
const FEATURE_WIRELESS_STATUS: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x04];
// Built here: getFeature 0x8090 and 0x80E0 answered with the indexes of the feature
// table (logitech.md, "Features of the PRO X Superlight 2").
const FEATURE_MODE_STATUS: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x0a];
const FEATURE_SCROLL_GUARD: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x0b];
// Built here: getFeature answering index 0, "not present".
const FEATURE_MISSING: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x00];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Mode status (0x8090, index 0x0A) Function 2 (configuration)
const MODE_CONFIG: [u8; 6] = [0x11, 0x01, 0x0a, 0x2a, 0x00, 0x0c];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles (0x8100, index 0x0D) Function 2 (onboard mode)
const ONBOARD_MODE_HOST: [u8; 5] = [0x11, 0x01, 0x0d, 0x2a, 0x02];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 1 (capabilities), sensor 0
const SENSOR_CAPABILITIES: [u8; 7] = [0x11, 0x01, 0x09, 0x1a, 0x00, 0x05, 0x0f];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 2 (DPI list), sensor 0, axis X, pages 0 to 3
// Pages 1 to 3 were answered with software ID B there; ours is A.
const DPI_LIST_PAGES: [[u8; 20]; 4] = [
    [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x00, 0x00, 0x64, 0xe0, 0x01, 0x00, 0xc8, 0xe0, 0x02,
        0x01, 0xf4, 0xe0, 0x05, 0x03,
    ],
    [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x01, 0xe8, 0xe0, 0x0a, 0x07, 0xd0, 0xe0, 0x14, 0x13,
        0x88, 0xe0, 0x32, 0x27, 0x10,
    ],
    [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x02, 0xe0, 0x64, 0x4e, 0x20, 0xe0, 0x7d, 0x7d, 0x00,
        0xe0, 0xc8, 0xab, 0xe0, 0x00,
    ],
    [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00,
    ],
];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, getFeature `0x0005`
const FEATURE_NAME: [u8; 7] = [0x11, 0x01, 0x00, 0x0a, 0x03, 0x00, 0x05];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, getCount
const NAME_LENGTH: [u8; 5] = [0x11, 0x01, 0x03, 0x0a, 0x07];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, getDeviceName offset 0
const NAME_PART: [u8; 11] = [
    0x11, 0x01, 0x03, 0x1a, 0x50, 0x52, 0x4f, 0x20, 0x58, 0x20, 0x32,
];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable report rate (0x8061, index 0x0C) Function 1 (rate list), parameter 0
const RATE_LIST_RECEIVER: [u8; 6] = [0x11, 0x01, 0x0c, 0x1a, 0x00, 0x7f];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Cable, 0x8061 function 1 (rate list), parameter 0 and parameter 1
const RATE_LIST_CABLE: [u8; 6] = [0x11, 0xff, 0x0c, 0x1a, 0x00, 0x0f];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 5 (get DPI), sensor 0
const GET_DPI_800: [u8; 14] = [
    0x11, 0x01, 0x09, 0x5a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x02,
];

/// The software ID the recorded replies and the expected requests use.
const RECORDED_ID: u8 = 0x0a;

// Returns where a report holds its software ID: the low half of byte 3, or
// of byte 4 in an error report. Receiver register reports have none.
fn software_id_at(report: &[u8]) -> Option<usize> {
    match report[2] {
        0x8f | 0xff => Some(4),
        0x80.. => None,
        _ => Some(3),
    }
}

// Returns `report` with the software ID `from` replaced by `to`.
fn with_software_id(report: &[u8], from: u8, to: u8) -> Vec<u8> {
    let mut report = report.to_vec();
    if let Some(at) = software_id_at(&report)
        && report[at] & 0x0f == from
    {
        report[at] = report[at] & 0xf0 | to;
    }
    report
}

// Returns the software ID of a request, if it has one.
fn software_id(request: &[u8]) -> Option<u8> {
    software_id_at(request).map(|at| request[at] & 0x0f)
}

/// What the scripted transport was sent and what it still has to answer.
#[derive(Default)]
struct Script {
    /// The requests, with their software ID replaced by [`RECORDED_ID`].
    written: Vec<Vec<u8>>,
    /// The software ID of the last request, which the replies echo.
    last_id: Option<u8>,
    replies: VecDeque<Vec<u8>>,
    /// How long each read was willing to wait.
    timeouts: Vec<Duration>,
    /// What a read fails with when no reply is left; a time-out if it is not set.
    end: Option<fn() -> Error>,
}

/// A transport that answers reads from a queue and times out when it is empty.
///
/// The test keeps a clone, so it can queue more replies and look at what was
/// written after the driver took the transport.
#[derive(Clone, Default)]
struct ScriptedTransport(Rc<RefCell<Script>>);

impl ScriptedTransport {
    fn push(&self, report: &[u8]) {
        self.0.borrow_mut().replies.push_back(long(report));
    }

    fn push_short(&self, report: &[u8]) {
        self.0.borrow_mut().replies.push_back(report.to_vec());
    }

    fn written(&self) -> Vec<Vec<u8>> {
        self.0.borrow().written.clone()
    }

    /// Returns how long the reads since the last call were willing to wait.
    fn take_timeouts(&self) -> Vec<Duration> {
        std::mem::take(&mut self.0.borrow_mut().timeouts)
    }

    fn written_count(&self) -> usize {
        self.0.borrow().written.len()
    }
}

impl Transport for ScriptedTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let mut script = self.0.borrow_mut();
        let id = software_id(report);
        // The others belong to other programs (logitech.md, "Software ID").
        assert!(
            id.is_none_or(|id| matches!(id, 0x0a | 0x0b | 1..=7)),
            "software ID of {report:02x?}"
        );
        let recorded = with_software_id(report, id.unwrap_or(RECORDED_ID), RECORDED_ID);
        script.written.push(recorded);
        script.last_id = id.or(script.last_id);
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let mut script = self.0.borrow_mut();
        script.timeouts.push(timeout);
        let end = script.end.unwrap_or(|| Error::Timeout);
        let report = script.replies.pop_front().ok_or_else(end)?;
        let id = script.last_id.unwrap_or(RECORDED_ID);
        let report = with_software_id(&report, RECORDED_ID, id);
        buf[..report.len()].copy_from_slice(&report);
        Ok(report.len())
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        vec![WaitHandle(7), WaitHandle(9)]
    }
}

/// A transport that plays its script, then answers every read, after a short
/// wait, with a report that is not the reply, like a busy receiver shared
/// with G HUB.
///
/// It gives up after `MAX_READS` such reads, so a driver without a deadline
/// fails with a transport error instead of hanging the test.
struct ChattyTransport {
    script: ScriptedTransport,
    reads: usize,
}

impl ChattyTransport {
    const MAX_READS: usize = 500;
    const WAIT: Duration = Duration::from_millis(10);
}

impl Transport for ChattyTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.script.write(report)
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        match self.script.read(buf, timeout) {
            Err(Error::Timeout) => {}
            scripted => return scripted,
        }
        self.reads += 1;
        if self.reads > Self::MAX_READS {
            return Err(Error::Transport {
                message: "chatty transport: read limit reached".to_owned(),
            });
        }
        std::thread::sleep(Self::WAIT.min(timeout));
        // Built here: the 0x8F error report quoted in logitech.md ("Every
        // program sees every reply"), meant for software ID 0xD.
        let report = [0x10, 0x01, 0x8f, 0x00, 0x1d, 0x08, 0x00];
        buf[..report.len()].copy_from_slice(&report);
        Ok(report.len())
    }
}

// Pads a report to the 20 bytes of a long report.
fn long(bytes: &[u8]) -> Vec<u8> {
    let mut report = bytes.to_vec();
    report.resize(20.max(bytes.len()), 0);
    report
}

// Puts a recorded receiver report on another device index.
fn on(device: u8, report: &[u8]) -> Vec<u8> {
    let mut report = report.to_vec();
    report[1] = device;
    report
}

// Queues the replies of a whole connect, up to and including the rate list.
fn push_connect(transport: &ScriptedTransport, device: u8, dpi_pages: &[&[u8]], rate_list: &[u8]) {
    push_connect_with(
        transport,
        device,
        &SENSOR_CAPABILITIES,
        dpi_pages,
        rate_list,
    );
}

// The same with other sensor capabilities.
fn push_connect_with(
    transport: &ScriptedTransport,
    device: u8,
    capabilities: &[u8],
    dpi_pages: &[&[u8]],
    rate_list: &[u8],
) {
    for reply in [
        &FEATURE_DPI[..],
        &FEATURE_RATE,
        &FEATURE_BATTERY,
        &FEATURE_ONBOARD,
        &FEATURE_WIRELESS_STATUS,
        &FEATURE_MODE_STATUS,
        &FEATURE_SCROLL_GUARD,
    ] {
        transport.push(&on(device, reply));
    }
    transport.push(&on(device, capabilities));
    for page in dpi_pages {
        transport.push(&on(device, page));
    }
    transport.push(rate_list);
    transport.push(&on(device, &MODE_CONFIG));
}

// Connects a mouse that answers the lookups of 0x8090 and 0x80E0 with `features`, and
// the request for the mode configuration with `mode_config`.
fn connect_with_modes(
    features: [&[u8]; 2],
    mode_config: Option<&[u8]>,
) -> Result<(LogitechMouse<ScriptedTransport>, ScriptedTransport)> {
    let transport = ScriptedTransport::default();
    for reply in [
        &FEATURE_DPI[..],
        &FEATURE_RATE,
        &FEATURE_BATTERY,
        &FEATURE_ONBOARD,
        &FEATURE_WIRELESS_STATUS,
        features[0],
        features[1],
        &SENSOR_CAPABILITIES,
    ] {
        transport.push(reply);
    }
    for page in &DPI_LIST_PAGES {
        transport.push(page);
    }
    transport.push(&RATE_LIST_RECEIVER);
    if let Some(reply) = mode_config {
        transport.push(reply);
    }
    let mouse = LogitechMouse::connect(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    )?;
    Ok((mouse, transport))
}

// Queues the recorded 0x0005 name replies, read only for a mouse that is
// not a MODELS row.
fn push_name(transport: &ScriptedTransport, device: u8) {
    for reply in [&FEATURE_NAME[..], &NAME_LENGTH, &NAME_PART] {
        transport.push(&on(device, reply));
    }
}

// The requests that read the name of `device`.
fn name_requests(device: u8) -> Vec<Vec<u8>> {
    vec![
        long(&[0x11, device, 0x00, 0x0a, 0x00, 0x05]),
        long(&[0x11, device, 0x03, 0x0a]),
        long(&[0x11, device, 0x03, 0x1a, 0x00]),
    ]
}

fn connect_receiver() -> Result<(LogitechMouse<ScriptedTransport>, ScriptedTransport)> {
    let transport = ScriptedTransport::default();
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    let mouse = LogitechMouse::connect(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    )?;
    Ok((mouse, transport))
}

fn connect_cable() -> Result<(LogitechMouse<ScriptedTransport>, ScriptedTransport)> {
    let transport = ScriptedTransport::default();
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, CABLE, &pages, &RATE_LIST_CABLE);
    let mouse = LogitechMouse::connect(transport.clone(), CABLE, &MODELS[0], Connection::Wired)?;
    Ok((mouse, transport))
}

// The requests of a connect, long form of the recorded ones. None is for the
// onboard profiles: a connect only reads.
fn connect_requests(device: u8) -> Vec<Vec<u8>> {
    let mut requests = vec![
        long(&[0x11, device, 0x00, 0x0a, 0x22, 0x02]),
        long(&[0x11, device, 0x00, 0x0a, 0x80, 0x61]),
        long(&[0x11, device, 0x00, 0x0a, 0x10, 0x04]),
        long(&[0x11, device, 0x00, 0x0a, 0x81, 0x00]),
        long(&[0x11, device, 0x00, 0x0a, 0x1d, 0x4b]),
        long(&[0x11, device, 0x00, 0x0a, 0x80, 0x90]),
        long(&[0x11, device, 0x00, 0x0a, 0x80, 0xe0]),
        long(&[0x11, device, 0x09, 0x1a, 0x00]),
    ];
    for page in 0..4 {
        requests.push(long(&[0x11, device, 0x09, 0x2a, 0x00, 0x00, page]));
    }
    requests.push(long(&[0x11, device, 0x0c, 0x1a]));
    requests.push(long(&[0x11, device, 0x0a, 0x2a]));
    requests
}

#[test]
fn wait_handles_are_the_transports_handles() -> Result<()> {
    let (mouse, _transport) = connect_receiver()?;
    assert_eq!(mouse.wait_handles(), vec![WaitHandle(7), WaitHandle(9)]);
    Ok(())
}

#[test]
fn connect_only_reads_and_leaves_the_onboard_mode_alone() {
    let (mut mouse, transport) = connect_receiver().unwrap();

    let capabilities = mouse.capabilities().unwrap();

    assert_eq!(transport.written(), connect_requests(RECEIVER_SLOT));
    let dpi = capabilities.dpi.unwrap();
    // logitech.md, getDpiList: 100, then steps of 1 up to 200 ... 200 up to
    // 44000.
    assert_eq!(dpi.segments().len(), 9);
    assert_eq!(dpi.get(0), Some(Dpi::new(100).unwrap()));
    assert_eq!(dpi.segments()[8].to, 44_000);
    assert_eq!(capabilities.polling_rates, PollingRate::ALL.to_vec());
    assert!(capabilities.battery);
    assert_eq!(
        mouse.supported_settings(),
        [
            SettingKind::Dpi,
            SettingKind::DpiXy,
            SettingKind::PollingRate,
            SettingKind::LiftOff,
            SettingKind::Surface,
            SettingKind::Switches,
            SettingKind::ScrollGuard
        ]
    );
}

#[test]
fn connect_over_cable_reads_cable_rate_list_and_keeps_wireless_pid() {
    let (mut mouse, transport) = connect_cable().unwrap();

    let capabilities = mouse.capabilities().unwrap();

    assert_eq!(transport.written(), connect_requests(CABLE));
    assert_eq!(capabilities.polling_rates, PollingRate::ALL[..4].to_vec());
    assert_eq!(mouse.info().product_id, 0x40A9);
    assert_eq!(mouse.info().vendor_id, 0x046D);
    assert_eq!(mouse.info().name, "PRO X SUPERLIGHT 2");
    assert_eq!(mouse.connection(), Connection::Wired);
}

#[test]
fn connect_while_mouse_asleep_is_disconnected() {
    let transport = ScriptedTransport::default();
    // Built here: the recorded "ping to slot 1 while the mouse was asleep"
    // error, for the getFeature request (function byte 0x0a).
    transport.push_short(&[0x10, 0x01, 0x8f, 0x00, 0x0a, 0x08, 0x00]);

    let result = LogitechMouse::connect(transport, RECEIVER_SLOT, &MODELS[0], Connection::Wireless);

    assert!(matches!(result, Err(Error::Disconnected)));
}

#[test]
fn connect_without_dpi_feature_is_protocol_error_naming_it() {
    let transport = ScriptedTransport::default();
    // Built here: getFeature answering index 0, "not present".
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x00]);

    let result = LogitechMouse::connect(transport, RECEIVER_SLOT, &MODELS[0], Connection::Wireless);

    let Err(Error::Protocol { message }) = result else {
        panic!("expected a protocol error");
    };
    assert!(message.contains("0x2202"), "{message}");
}

#[test]
fn connect_with_unterminated_dpi_list_stops_after_eight_pages() {
    let transport = ScriptedTransport::default();
    // Built here: pages full of 0x0101, a list that never ends.
    let page = [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x00, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x01,
    ];
    let pages = [&page[..]; 9];
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);

    let result = LogitechMouse::connect(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    );

    assert!(matches!(result, Err(Error::Protocol { .. })));
    let page_requests = transport
        .written()
        .iter()
        .filter(|request| request[2] == 0x09 && request[3] == 0x2a)
        .count();
    assert_eq!(page_requests, 8);
}

#[test]
fn apply_dpi_writes_recorded_set_request() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&GET_DPI_800);
    // Built here: setDpi echoing its parameters, as in logitech.md [S11].
    transport.push(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x02]);

    mouse.apply(Setting::Dpi(Dpi::new(800).unwrap())).unwrap();

    let written = transport.written();
    // logitech.md, setDpi example [S11] (`11 01 09 64 ...`), with our software ID A.
    let expected_set = long(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x02]);
    assert_eq!(
        written[written.len() - 2],
        long(&[0x11, 0x01, 0x09, 0x5a, 0x00])
    );
    assert_eq!(written[written.len() - 1], expected_set);
}

// One setting of each kind that is sent, with the replies to it.
#[test]
fn apply_in_onboard_mode_switches_to_host_mode_first() {
    let dpi = Dpi::new(800).unwrap();
    // Built here: setDpi and setRate echoing their parameters.
    let set_dpi = [0x11, 0x01, 0x09, 0x6a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x02];
    let set_rate = [0x11, 0x01, 0x0c, 0x3a, 0x04];
    for (setting, replies) in [
        (Setting::Dpi(dpi), &[&GET_DPI_800[..], &set_dpi][..]),
        (
            Setting::DpiXy { x: dpi, y: dpi },
            &[&GET_DPI_800[..], &set_dpi][..],
        ),
        (
            Setting::LiftOff(LiftOff::Medium),
            &[&GET_DPI_800[..], &set_dpi][..],
        ),
        (
            Setting::PollingRate(PollingRate::Hz2000),
            &[&set_rate[..]][..],
        ),
    ] {
        let (mut mouse, transport) = connect_receiver().unwrap();
        let before = transport.written_count();
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Sleep and wake, G HUB closed (getOnboardMode read 1 after the wake)
        transport.push(&[0x11, 0x01, 0x0d, 0x2a, 0x01]);
        // Built here: setOnboardMode echoing its parameter (not yet confirmed).
        transport.push(&[0x11, 0x01, 0x0d, 0x1a, 0x02]);
        for reply in replies {
            transport.push(reply);
        }

        mouse.apply(setting).unwrap();

        assert_eq!(
            transport.written()[before..before + 2],
            [
                long(&[0x11, 0x01, 0x0d, 0x2a]),
                long(&[0x11, 0x01, 0x0d, 0x1a, 0x02]),
            ],
            "{setting:?}"
        );
    }
}

// Built here: a mouse whose capabilities have no lift-off (flag bit 1 clear).
#[test]
fn apply_dpi_on_a_mouse_without_lift_off_sends_its_byte_back() {
    let transport = ScriptedTransport::default();
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    let mut capabilities = SENSOR_CAPABILITIES;
    capabilities[6] = 0x0d;
    push_connect_with(
        &transport,
        RECEIVER_SLOT,
        &capabilities,
        &pages,
        &RATE_LIST_RECEIVER,
    );
    let mut mouse = LogitechMouse::connect(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    )
    .unwrap();
    assert!(!mouse.supported_settings().contains(&SettingKind::LiftOff));
    let mut current = GET_DPI_800;
    current[13] = 0x00;
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&current);
    transport.push(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x06, 0x40, 0x06, 0x40, 0x00]);

    mouse.apply(Setting::Dpi(Dpi::new(1600).unwrap())).unwrap();

    assert_eq!(
        transport.written().last().unwrap(),
        &long(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x06, 0x40, 0x06, 0x40, 0x00])
    );
}

#[test]
fn apply_dpi_off_step_writes_nothing_and_is_invalid_value() {
    let transport = ScriptedTransport::default();
    // Built here: 100, then step 50 up to 44000, then the end marker.
    let page = [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x00, 0x00, 0x64, 0xe0, 0x32, 0xab, 0xe0, 0x00, 0x00,
    ];
    push_connect(&transport, RECEIVER_SLOT, &[&page], &RATE_LIST_RECEIVER);
    let mut mouse = LogitechMouse::connect(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    )
    .unwrap();
    let before = transport.written_count();

    let result = mouse.apply(Setting::Dpi(Dpi::new(175).unwrap()));

    assert!(matches!(
        result,
        Err(Error::InvalidValue {
            setting: SettingKind::Dpi,
            ..
        })
    ));
    assert_eq!(transport.written_count(), before);
}

#[test]
fn apply_dpi_off_the_recorded_steps_writes_nothing_and_on_them_writes() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();

    // 10000..=20000 goes in steps of 100 (logitech.md, getDpiList).
    let rejected = mouse.apply(Setting::Dpi(Dpi::new(11_131).unwrap()));
    let written_after_rejected = transport.written_count();
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&GET_DPI_800);
    // Built here: setDpi echoing 11100 (0x2B5C) on both axes, lift-off 2.
    transport.push(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x2b, 0x5c, 0x2b, 0x5c, 0x02]);
    let accepted = mouse.apply(Setting::Dpi(Dpi::new(11_100).unwrap()));

    assert!(matches!(
        rejected,
        Err(Error::InvalidValue {
            setting: SettingKind::Dpi,
            ref reason,
        }) if reason.contains("11100 DPI")
    ));
    assert_eq!(written_after_rejected, before);
    accepted.unwrap();
    assert_eq!(
        transport.written().last(),
        Some(&long(&[
            0x11, 0x01, 0x09, 0x6a, 0x00, 0x2b, 0x5c, 0x2b, 0x5c, 0x02
        ]))
    );
}

#[test]
fn apply_dpi_above_maximum_writes_nothing_and_is_invalid_value() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();

    let result = mouse.apply(Setting::DpiXy {
        x: Dpi::new(800).unwrap(),
        y: Dpi::new(44_100).unwrap(),
    });

    assert!(matches!(
        result,
        Err(Error::InvalidValue {
            setting: SettingKind::DpiXy,
            ..
        })
    ));
    assert_eq!(transport.written_count(), before);
}

#[test]
fn apply_dpi_error_reply_is_protocol_error() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&GET_DPI_800);
    // Built here: the INVALID_ARGUMENT error of logitech.md [S8], for our
    // setDpi request (function 6, software ID A).
    transport.push(&[0x11, 0x01, 0xff, 0x09, 0x6a, 0x02]);

    let result = mouse.apply(Setting::Dpi(Dpi::new(1600).unwrap()));

    assert!(matches!(result, Err(Error::Protocol { .. })));
}

#[test]
fn apply_rate_not_in_list_is_invalid_value() {
    let (mut mouse, transport) = connect_cable().unwrap();
    let before = transport.written_count();

    let result = mouse.apply(Setting::PollingRate(PollingRate::Hz2000));

    assert!(matches!(
        result,
        Err(Error::InvalidValue {
            setting: SettingKind::PollingRate,
            ..
        })
    ));
    assert_eq!(transport.written_count(), before);
}

#[test]
fn apply_rate_in_list_writes_set_rate() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    // Built here: setRate (function 3) echoing index 4 = 2000 Hz (not yet confirmed).
    transport.push(&[0x11, 0x01, 0x0c, 0x3a, 0x04]);

    mouse
        .apply(Setting::PollingRate(PollingRate::Hz2000))
        .unwrap();

    let written = transport.written();
    assert_eq!(
        written.last().unwrap(),
        &long(&[0x11, 0x01, 0x0c, 0x3a, 0x04])
    );
}

#[test]
fn apply_lift_off_keeps_current_dpi() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&GET_DPI_800);
    // Built here: setDpi echoing 800 / 800 with lift-off 3 = high.
    transport.push(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x03]);

    mouse.apply(Setting::LiftOff(LiftOff::High)).unwrap();

    let written = transport.written();
    assert_eq!(
        written.last().unwrap(),
        &long(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x03])
    );
}

// The request that reads the mode status.
const GET_MODE_STATUS: [u8; 4] = [0x11, 0x01, 0x0a, 0x0a];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Mode status (0x8090, index 0x0A) Function 1 (set), the reply is all zeros
const MODE_STATUS_SET: [u8; 4] = [0x11, 0x01, 0x0a, 0x1a];

// The reply to `GET_MODE_STATUS` with this `status`.
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Mode status (0x8090, index 0x0A) Function 0 (get)
fn mode_status(status: u8) -> [u8; 6] {
    [0x11, 0x01, 0x0a, 0x0a, 0x00, status]
}

// Applies `setting` to a mouse in host mode whose mode status is `before` and then
// `after`, and returns the result and what was written.
fn apply_mode(setting: Setting, before: u8, after: u8) -> Result<(Result<()>, Vec<Vec<u8>>)> {
    let (mut mouse, transport) = connect_receiver()?;
    let count = transport.written_count();
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&mode_status(before));
    transport.push(&MODE_STATUS_SET);
    transport.push(&mode_status(after));

    let result = mouse.apply(setting);

    Ok((result, transport.written()[count..].to_vec()))
}

#[test]
fn surface_change_keeps_the_switch_mode() {
    let setting = Setting::Surface(SurfaceMode::Gaming);

    let (result, written) = apply_mode(setting, 0x00, 0x02).unwrap();

    result.unwrap();
    assert_eq!(
        written,
        [
            long(&[0x11, 0x01, 0x0d, 0x2a]),
            long(&GET_MODE_STATUS),
            long(&[0x11, 0x01, 0x0a, 0x1a, 0x00, 0x02, 0x00, 0x07]),
            long(&GET_MODE_STATUS),
        ]
    );
}

#[test]
fn switch_change_keeps_the_surface() {
    let setting = Setting::Switches(SwitchMode::Hybrid);

    let (result, written) = apply_mode(setting, 0x04, 0x05).unwrap();

    result.unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Mode status (0x8090, index 0x0A) Function 1 (set)
    let set = long(&[0x11, 0x01, 0x0a, 0x1a, 0x00, 0x05, 0x00, 0x07]);
    assert_eq!(written[2], set);
}

#[test]
fn same_value_is_not_written_again() {
    for setting in [
        Setting::Surface(SurfaceMode::Standard),
        Setting::Switches(SwitchMode::Optical),
    ] {
        let (result, written) = apply_mode(setting, 0x04, 0x04).unwrap();

        result.unwrap();
        assert_eq!(written.len(), 2, "{written:02x?}");
        assert_eq!(written[1], long(&GET_MODE_STATUS));
    }
}

#[test]
fn change_whose_reply_was_lost_is_not_written_twice() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let count = transport.written_count();
    let setting = Setting::Surface(SurfaceMode::Gaming);
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&mode_status(0x01));

    let first = mouse.apply(setting);
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&mode_status(0x03));
    let second = mouse.apply(setting);

    assert!(matches!(first, Err(Error::Timeout)), "{first:?}");
    second.unwrap();
    let written = transport.written()[count..].to_vec();
    let sets = written
        .iter()
        .filter(|report| report[2] == 0x0a && report[3] >> 4 == 1);
    assert_eq!(sets.count(), 1, "{written:02x?}");
}

#[test]
fn mode_that_reads_back_differently_is_a_protocol_error() {
    let (result, _) = apply_mode(Setting::Surface(SurfaceMode::Gaming), 0x01, 0x01).unwrap();

    assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
}

#[test]
fn modes_are_read_from_the_status() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&mode_status(0x04));
    transport.push(&mode_status(0x04));

    let surface = mouse.read(SettingKind::Surface).unwrap();
    let switches = mouse.read(SettingKind::Switches).unwrap();

    assert_eq!(surface, Some(Setting::Surface(SurfaceMode::Standard)));
    assert_eq!(switches, Some(Setting::Switches(SwitchMode::Optical)));
}

#[test]
fn mouse_with_another_mode_configuration_does_not_offer_it() {
    // Built here: a configuration nobody recorded.
    let config = [0x11, 0x01, 0x0a, 0x2a, 0x00, 0x01];
    let (mut mouse, transport) =
        connect_with_modes([&FEATURE_MODE_STATUS, &FEATURE_SCROLL_GUARD], Some(&config)).unwrap();
    let count = transport.written_count();

    for setting in [
        Setting::Surface(SurfaceMode::Gaming),
        Setting::Switches(SwitchMode::Optical),
    ] {
        let kind = setting.kind();
        assert!(!mouse.supported_settings().contains(&kind));
        assert!(!mouse.keeps_setting(kind));
        assert!(matches!(
            mouse.apply(setting),
            Err(Error::UnsupportedSetting(unsupported)) if unsupported == kind
        ));
    }
    assert_eq!(transport.written_count(), count);
    assert!(
        mouse
            .supported_settings()
            .contains(&SettingKind::ScrollGuard)
    );
}

#[test]
fn mouse_without_the_features_connects_as_before() {
    let (mouse, transport) =
        connect_with_modes([&FEATURE_MISSING, &FEATURE_MISSING], None).unwrap();

    assert_eq!(
        mouse.supported_settings(),
        [
            SettingKind::Dpi,
            SettingKind::DpiXy,
            SettingKind::PollingRate,
            SettingKind::LiftOff
        ]
    );
    let asked_config = long(&[0x11, 0x01, 0x0a, 0x2a]);
    assert!(!transport.written().contains(&asked_config));
}

#[test]
fn mouse_that_refuses_the_mode_configuration_still_connects() {
    // Built here: the HID++ 2.0 error "invalid function".
    let error = [0x11, 0x01, 0xff, 0x0a, 0x2a, 0x07];
    let (mouse, _) =
        connect_with_modes([&FEATURE_MODE_STATUS, &FEATURE_SCROLL_GUARD], Some(&error)).unwrap();

    assert!(!mouse.supported_settings().contains(&SettingKind::Surface));
    assert!(mouse.supported_settings().contains(&SettingKind::LiftOff));
}

#[test]
fn connect_whose_mode_configuration_gets_no_answer_fails() {
    let transport = ScriptedTransport::default();
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    transport.0.borrow_mut().replies.pop_back();

    let result = LogitechMouse::connect(transport, RECEIVER_SLOT, &MODELS[0], Connection::Wireless);

    assert!(matches!(result, Err(Error::Timeout)));
}

#[test]
fn scroll_guard_is_sent_in_host_mode_and_its_echo_checked() {
    let guard = |ms| Setting::ScrollGuard(ScrollGuard::after_ms(ms).unwrap());
    for (setting, byte) in [
        (guard(100), 0x0a),
        (guard(1000), 0x64),
        (Setting::ScrollGuard(ScrollGuard::OFF), 0x00),
    ] {
        let (mut mouse, transport) = connect_receiver().unwrap();
        let count = transport.written_count();
        transport.push(&ONBOARD_MODE_HOST);
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, BHOP (0x80E0, index 0x0B) Function 2 (set)
        transport.push(&[0x11, 0x01, 0x0b, 0x2a, byte]);

        mouse.apply(setting).unwrap();

        assert_eq!(
            transport.written()[count..],
            [
                long(&[0x11, 0x01, 0x0d, 0x2a]),
                long(&[0x11, 0x01, 0x0b, 0x2a, byte]),
            ]
        );
    }

    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    // Built here: another value than the one sent.
    transport.push(&[0x11, 0x01, 0x0b, 0x2a, 0x00]);
    let result = mouse.apply(guard(300));
    assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
}

#[test]
fn scroll_guard_is_never_read() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let count = transport.written_count();

    assert_eq!(mouse.read(SettingKind::ScrollGuard).unwrap(), None);

    assert_eq!(transport.written_count(), count);
}

#[test]
fn only_surface_and_switches_are_kept_by_the_mouse() {
    let (mouse, _) = connect_receiver().unwrap();

    let kinds = mouse.supported_settings().iter().copied();
    let kept: Vec<_> = kinds.filter(|&kind| mouse.keeps_setting(kind)).collect();

    assert_eq!(kept, [SettingKind::Surface, SettingKind::Switches]);
    assert!(!mouse.keeps_settings());
}

#[test]
fn read_dpi_xy_returns_both_axes() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here: the recorded getDpi layout with X 800 and Y 1600.
    transport.push(&[
        0x11, 0x01, 0x09, 0x5a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x06, 0x40, 0x06, 0x40, 0x02,
    ]);

    let setting = mouse.read(SettingKind::DpiXy).unwrap();

    assert_eq!(
        setting,
        Some(Setting::DpiXy {
            x: Dpi::new(800).unwrap(),
            y: Dpi::new(1600).unwrap()
        })
    );
    assert_eq!(
        transport.written().last().unwrap(),
        &long(&[0x11, 0x01, 0x09, 0x5a, 0x00])
    );
}

#[test]
fn read_rate_and_lift_off_of_recorded_replies() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable report rate (0x8061, index 0x0C) Function 2 (current rate), parameter 0
    transport.push(&[0x11, 0x01, 0x0c, 0x2a, 0x03]);
    transport.push(&GET_DPI_800);

    let rate = mouse.read(SettingKind::PollingRate).unwrap();
    let lift_off = mouse.read(SettingKind::LiftOff).unwrap();

    assert_eq!(rate, Some(Setting::PollingRate(PollingRate::Hz1000)));
    assert_eq!(lift_off, Some(Setting::LiftOff(LiftOff::Medium)));
}

#[test]
fn read_rate_on_receiver_asks_for_the_wireless_rate() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Report rate getter after a set, after `set polling-rate 2000`, parameter 1
    transport.push(&[0x11, 0x01, 0x0c, 0x2a, 0x04]);

    let rate = mouse.read(SettingKind::PollingRate).unwrap();

    assert_eq!(rate, Some(Setting::PollingRate(PollingRate::Hz2000)));
    assert_eq!(
        transport.written().last().unwrap(),
        &long(&[0x11, 0x01, 0x0c, 0x2a, 0x01])
    );
}

#[test]
fn read_rate_on_cable_asks_for_the_wired_rate() {
    let (mut mouse, transport) = connect_cable().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Cable, 0x8061 function 2 (current rate), parameter 0 and parameter 1
    transport.push(&[0x11, 0xff, 0x0c, 0x2a, 0x03]);

    let rate = mouse.read(SettingKind::PollingRate).unwrap();

    assert_eq!(rate, Some(Setting::PollingRate(PollingRate::Hz1000)));
    assert_eq!(
        transport.written().last().unwrap(),
        &long(&[0x11, 0xff, 0x0c, 0x2a, 0x00])
    );
}

#[test]
fn battery_reads_percent_and_charging() {
    let (mut mouse, transport) = connect_cable().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Cable, Unified battery getStatus (function 1)
    transport.push(&[0x11, 0xff, 0x06, 0x1a, 0x5b, 0x08, 0x01, 0x01]);

    let battery = mouse.battery().unwrap();

    assert_eq!(battery, Some(Battery::new(91, true).unwrap()));
    assert_eq!(
        transport.written().last().unwrap(),
        &long(&[0x11, 0xff, 0x06, 0x1a])
    );
}

#[test]
fn battery_that_only_reports_levels_is_unknown() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here: getStatus and the battery event with charge 0 and level good.
    transport.push(&[0x11, 0x01, 0x06, 0x1a, 0x00, 0x04, 0x00, 0x00]);
    transport.push(&[0x11, 0x01, 0x06, 0x00, 0x00, 0x04, 0x00, 0x00]);

    assert_eq!(mouse.battery().unwrap(), None);
    assert_eq!(
        mouse.poll_event(POLL_TIMEOUT).unwrap(),
        Some(DeviceEvent::BatteryUnknown)
    );
}

#[test]
fn request_skips_unrelated_notification_before_answer() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on, then the mouse's events (battery event)
    transport.push(&[0x11, 0x01, 0x06, 0x00, 0x5c, 0x08, 0x00, 0x00]);
    // Built here: the HID++ 1.0 error report (sub-ID 0x8F, unknown device) quoted in
    // logitech.md ("Every program sees every reply"), answering another program's
    // request (software ID 0xD), not ours.
    transport.push_short(&[0x10, 0x01, 0x8f, 0x00, 0x1d, 0x08, 0x00]);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Unified battery (0x1004, index 0x06) getStatus (function 1)
    transport.push(&[0x11, 0x01, 0x06, 0x1a, 0x5b, 0x08, 0x00, 0x00]);

    let battery = mouse.battery().unwrap();
    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(battery, Some(Battery::new(91, false).unwrap()));
    assert_eq!(
        event,
        Some(DeviceEvent::Battery(Battery::new(92, false).unwrap()))
    );
}

#[test]
fn request_without_answer_is_transport_timeout() {
    let (mut mouse, _transport) = connect_receiver().unwrap();

    let result = mouse.battery();

    assert!(matches!(result, Err(Error::Timeout)));
}

// Tells whether every read waited for the whole `limit`, less the moment the test takes.
fn all_wait_up_to(timeouts: &[Duration], limit: Duration) -> bool {
    let moment = Duration::from_millis(400);
    let mut waits = timeouts.iter();
    !timeouts.is_empty() && waits.all(|&wait| wait <= limit && wait + moment > limit)
}

#[test]
fn every_request_of_a_change_waits_up_to_2500_ms() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&GET_DPI_800);
    // Built here: setDpi echoing its parameters.
    transport.push(&[0x11, 0x01, 0x09, 0x6a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x02]);
    transport.take_timeouts();

    mouse.apply(Setting::Dpi(Dpi::new(800).unwrap())).unwrap();

    let timeouts = transport.take_timeouts();
    assert_eq!(timeouts.len(), 3);
    assert!(
        all_wait_up_to(&timeouts, Duration::from_millis(2500)),
        "{timeouts:?}"
    );
}

#[test]
fn take_control_waits_up_to_2500_ms() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    transport.take_timeouts();

    mouse.take_control().unwrap();

    let timeouts = transport.take_timeouts();
    assert!(
        all_wait_up_to(&timeouts, Duration::from_millis(2500)),
        "{timeouts:?}"
    );
}

#[test]
fn connect_and_battery_give_up_after_one_second() {
    let second = Duration::from_secs(1);
    let (mut mouse, transport) = connect_receiver().unwrap();
    let timeouts = transport.take_timeouts();
    assert!(all_wait_up_to(&timeouts, second), "{timeouts:?}");
    // Also after a change that failed.
    mouse.take_control().unwrap_err();
    transport.take_timeouts();

    mouse.battery().unwrap_err();

    let timeouts = transport.take_timeouts();
    assert!(all_wait_up_to(&timeouts, second), "{timeouts:?}");
}

#[test]
fn link_down_right_after_connect_is_disconnected() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched off
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);

    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(event, Some(DeviceEvent::Disconnected));
}

#[test]
fn poll_event_without_waiting_collects_an_arrived_report() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched off
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);

    let event = mouse.poll_event(Duration::ZERO).unwrap();
    let nothing = mouse.poll_event(Duration::ZERO).unwrap();

    assert_eq!(event, Some(DeviceEvent::Disconnected));
    assert_eq!(nothing, None);
}

#[test]
fn poll_event_without_waiting_reads_past_reports_that_are_no_event() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched off
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);

    let event = mouse.poll_event(Duration::ZERO).unwrap();

    assert_eq!(event, Some(DeviceEvent::Disconnected));
}

#[test]
fn poll_event_without_waiting_reads_every_report_that_arrived() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // A long burst that is no event (the receiver repeating its link
    // state), then a change; nothing may stay behind for a caller that
    // sleeps until the next report.
    for _ in 0..100 {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
        transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    }
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched off
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);

    let event = mouse.poll_event(Duration::ZERO).unwrap();

    assert_eq!(event, Some(DeviceEvent::Disconnected));
}

#[test]
fn poll_event_off_then_on_is_disconnected_then_connected() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched off
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);

    let first = mouse.poll_event(POLL_TIMEOUT).unwrap();
    let second = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(first, Some(DeviceEvent::Disconnected));
    assert_eq!(second, Some(DeviceEvent::Connected));
}

#[test]
fn poll_event_repeated_link_state_is_nothing() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, 0x41 reports that each followed G HUB's receiver register traffic (third)
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x22, 0xa9, 0x40]);
    // Built here: the recorded "mouse switched off" notification, twice.
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);

    let first = mouse.poll_event(POLL_TIMEOUT).unwrap();
    let second = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(first, Some(DeviceEvent::Disconnected));
    assert_eq!(second, None);
}

#[test]
fn poll_event_undecodable_battery_event_is_skipped() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here: the recorded battery event layout with 101 %, which does not decode.
    transport.push(&[0x11, 0x01, 0x06, 0x00, 0x65, 0x08, 0x00, 0x00]);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on, then the mouse's events (battery event)
    transport.push(&[0x11, 0x01, 0x06, 0x00, 0x5c, 0x08, 0x00, 0x00]);

    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(
        event,
        Some(DeviceEvent::Battery(Battery::new(92, false).unwrap()))
    );
}

#[test]
fn request_keeps_only_the_newest_sixteen_notifications() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here: 20 battery events (1 % to 20 %) in the recorded event layout.
    for percent in 1..=20 {
        transport.push(&[0x11, 0x01, 0x06, 0x00, percent, 0x08, 0x00, 0x00]);
    }
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Unified battery (0x1004, index 0x06) getStatus (function 1)
    transport.push(&[0x11, 0x01, 0x06, 0x1a, 0x5b, 0x08, 0x00, 0x00]);

    mouse.battery().unwrap();
    let mut percents = Vec::new();
    while let Some(DeviceEvent::Battery(battery)) = mouse.poll_event(POLL_TIMEOUT).unwrap() {
        percents.push(battery.percent);
    }

    assert_eq!(percents, (5..=20).collect::<Vec<u8>>());
}

#[test]
fn request_skipping_reports_until_deadline_is_timeout() {
    let script = ScriptedTransport::default();
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&script, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    let transport = ChattyTransport { script, reads: 0 };
    let mut mouse =
        LogitechMouse::connect(transport, RECEIVER_SLOT, &MODELS[0], Connection::Wireless).unwrap();

    let result = mouse.battery();

    assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
}

#[test]
fn poll_event_skips_other_slot() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here: the recorded link-down notification for slot 2.
    transport.push_short(&[0x10, 0x02, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    transport.push_short(&[0x10, 0x02, 0x41, 0x11, 0xa2, 0xa9, 0x40]);

    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(event, None);
}

#[test]
fn poll_event_configure_me_again_is_one_connected() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on, then the mouse's events (0x1D4B at index 0x04)
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x01, 0x01]);
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x01, 0x01]);

    let first = mouse.poll_event(POLL_TIMEOUT).unwrap();
    let second = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(first, Some(DeviceEvent::Connected));
    assert_eq!(second, None);
}

#[test]
fn poll_event_link_down_and_up_soon_after_a_connected_is_connected_again() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here from recorded reports (capture: docs/protocols/captures/logitech-pro-x-superlight-2.md,
    // Connection notifications): a wake, then the link drops and comes back
    // within the merge window.
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x01, 0x01]);
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);

    let events = [(); 3].map(|()| mouse.poll_event(POLL_TIMEOUT).unwrap());

    assert_eq!(
        events,
        [
            Some(DeviceEvent::Connected),
            Some(DeviceEvent::Disconnected),
            Some(DeviceEvent::Connected),
        ]
    );
}

#[test]
fn poll_event_repeated_link_up_while_up_is_nothing() {
    // No reconnect was reported yet, so no merge window is open: only
    // the unchanged link state makes this nothing.
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, after G HUB's receiver traffic
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x22, 0xa9, 0x40]);

    let events = [(); 2].map(|()| mouse.poll_event(POLL_TIMEOUT).unwrap());

    assert_eq!(events, [None, None]);
}

#[test]
fn poll_event_wireless_status_without_configure_request_is_nothing() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here: the recorded 0x1D4B event with [1] = 0.
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x00, 0x01]);

    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(event, None);
}

#[test]
fn take_control_switches_onboard_mouse_back_to_host_mode() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Sleep and wake, G HUB closed (getOnboardMode read 1 after the wake)
    transport.push(&[0x11, 0x01, 0x0d, 0x2a, 0x01]);
    // Built here: setOnboardMode echoing its parameter (not yet confirmed).
    transport.push(&[0x11, 0x01, 0x0d, 0x1a, 0x02]);

    mouse.take_control().unwrap();

    assert_eq!(
        transport.written()[before..],
        [
            long(&[0x11, 0x01, 0x0d, 0x2a]),
            long(&[0x11, 0x01, 0x0d, 0x1a, 0x02]),
        ]
    );
}

// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles, sector 2
fn test_profile() -> [u8; SECTOR_LEN] {
    let mut sector = [0xff; SECTOR_LEN];
    sector[..0x44].copy_from_slice(&[
        0x04, 0x03, 0x01, 0x00, 0x20, 0x03, 0x20, 0x03, 0x02, 0xb0, 0x04, 0xb0, 0x04, 0x02, 0x40,
        0x06, 0xa4, 0x06, 0x02, 0x60, 0x09, 0x60, 0x09, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
        0x00, 0x00, 0x00, 0xff, 0x00, 0xff, 0xff, 0x3c, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x3c,
        0x00, 0x2c, 0x01, 0x80, 0x01, 0x00, 0x01, 0x80, 0x01, 0x00, 0x02, 0x90, 0x0b, 0x00, 0x00,
        0x80, 0x02, 0x01, 0x06, 0x80, 0x03, 0x00, 0xe9,
    ]);
    sector[0x70..0x84].copy_from_slice(&[
        0x90, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x90, 0x0b, 0x00, 0x00, 0x90, 0x03, 0x00,
        0x00, 0x90, 0x0a, 0x00, 0x00,
    ]);
    sector[0xa0..].copy_from_slice(&[
        0x50, 0x00, 0x52, 0x00, 0x4f, 0x00, 0x46, 0x00, 0x49, 0x00, 0x4c, 0x00, 0x45, 0x00, 0x5f,
        0x00, 0x4e, 0x00, 0x41, 0x00, 0x4d, 0x00, 0x45, 0x00, 0x5f, 0x00, 0x44, 0x00, 0x45, 0x00,
        0x46, 0x00, 0x41, 0x00, 0x55, 0x00, 0x4c, 0x00, 0x54, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x40, 0x00, 0x00, 0x00, 0x03,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x40, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x1f, 0x40, 0x32, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x40, 0x32,
        0x00, 0x00, 0x03, 0x94, 0x4d,
    ]);
    sector
}

// The test profile with the buttons from the factory. Built here, with its checksum.
fn profile_with_factory_buttons() -> [u8; SECTOR_LEN] {
    let mut sector = test_profile();
    sector[0x38..0x44].copy_from_slice(&[
        0x80, 0x01, 0x00, 0x04, 0x80, 0x01, 0x00, 0x08, 0x80, 0x01, 0x00, 0x10,
    ]);
    let checksum = (0..=u16::MAX).find(|checksum| {
        sector[SECTOR_LEN - 2..].copy_from_slice(&checksum.to_be_bytes());
        is_sector_whole(&sector)
    });
    assert!(checksum.is_some());
    sector
}

// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles, function 0
const PROFILE_MEMORY: [u8; 15] = [
    0x11, 0x01, 0x0d, 0x0a, 0x01, 0x07, 0x01, 0x05, 0x01, 0x05, 0x10, 0x00, 0xff, 0x0a, 0x04,
];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Sleep and wake, G HUB closed (getOnboardMode read 1 after the wake)
const ONBOARD_MODE_ONBOARD: [u8; 5] = [0x11, 0x01, 0x0d, 0x2a, 0x01];
// Built here: profile 2 is active, as function 4 tells it (the capture has profile 1).
const ACTIVE_PROFILE_2: [u8; 6] = [0x11, 0x01, 0x0d, 0x4a, 0x00, 0x02];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable report rate (0x8061, index 0x0C) Function 2, parameter 1
const GET_RATE_1000: [u8; 5] = [0x11, 0x01, 0x0c, 0x2a, 0x03];

// The offsets a sector is read at.
fn sector_offsets() -> impl Iterator<Item = u8> {
    (0..=224).step_by(16).chain([239])
}

// Queues the replies that lead to profile 2, with `slot` as the DPI slot in use.
fn push_profile_2(transport: &ScriptedTransport, slot: u8) {
    transport.push(&ONBOARD_MODE_ONBOARD);
    transport.push(&PROFILE_MEMORY);
    transport.push(&ACTIVE_PROFILE_2);
    // Built here: the capture has only slot 0.
    transport.push(&[0x11, 0x01, 0x0d, 0xba, slot]);
}

// Returns the reply with the 16 bytes of `sector` from `offset` on.
fn sector_reply(sector: &[u8], offset: u8) -> Vec<u8> {
    let offset = usize::from(offset);
    [&[0x11, 0x01, 0x0d, 0x5a], &sector[offset..offset + 16]].concat()
}

fn push_sector(transport: &ScriptedTransport, sector: &[u8]) {
    for offset in sector_offsets() {
        transport.push(&sector_reply(sector, offset));
    }
}

// Queues what getDpi and getRate answer, in the order the driver asks.
fn push_getters(transport: &ScriptedTransport) {
    for reply in [&GET_DPI_800[..], &GET_DPI_800, &GET_DPI_800, &GET_RATE_1000] {
        transport.push(reply);
    }
}

fn sector_requests() -> Vec<Vec<u8>> {
    sector_offsets()
        .map(|offset| long(&[0x11, 0x01, 0x0d, 0x5a, 0x00, 0x02, 0x00, offset]))
        .collect()
}

fn getter_requests() -> Vec<Vec<u8>> {
    let get_dpi = long(&[0x11, 0x01, 0x09, 0x5a, 0x00]);
    let get_rate = long(&[0x11, 0x01, 0x0c, 0x2a, 0x01]);
    vec![get_dpi.clone(), get_dpi.clone(), get_dpi, get_rate]
}

fn dpi_settings(x: u32, y: u32) -> Result<[(Setting, Option<Connection>); 2]> {
    let (x, y) = (Dpi::new(x)?, Dpi::new(y)?);
    Ok([(Setting::Dpi(x), None), (Setting::DpiXy { x, y }, None)])
}

// What the test profile holds, with slot 2 in use. Slot 4 is off.
fn own_settings_of_the_test_profile() -> Result<OwnSettings> {
    let mut own = own_settings_without_levels()?;
    let levels = Setting::DpiLevels("800 1200 [1600,1700] 2400".parse()?);
    own.settings.push((levels, None));
    Ok(own)
}

// The same without the levels, which are only there if slot 2 can be used.
fn own_settings_without_levels() -> Result<OwnSettings> {
    let mut settings = dpi_settings(1600, 1700)?.to_vec();
    settings.extend([
        (Setting::LiftOff(LiftOff::Medium), None),
        (Setting::ScrollGuard(ScrollGuard::after_ms(600)?), None),
        (
            Setting::PollingRate(PollingRate::Hz2000),
            Some(Connection::Wireless),
        ),
    ]);
    Ok(OwnSettings {
        settings,
        left_out_buttons: true,
    })
}

// What the replies of `push_getters` hold.
fn own_settings_of_the_getters() -> Result<OwnSettings> {
    let mut settings = dpi_settings(800, 800)?.to_vec();
    settings.extend([
        (Setting::LiftOff(LiftOff::Medium), None),
        (
            Setting::PollingRate(PollingRate::Hz1000),
            Some(Connection::Wireless),
        ),
    ]);
    Ok(OwnSettings {
        settings,
        left_out_buttons: false,
    })
}

#[test]
fn own_settings_sends_only_the_reads_that_are_known() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    push_profile_2(&transport, 2);
    push_sector(&transport, &test_profile());
    transport.take_timeouts();

    let own = mouse.own_settings().unwrap();

    assert_eq!(own, own_settings_of_the_test_profile().unwrap());
    let mut expected = vec![
        long(&[0x11, 0x01, 0x0d, 0x2a]),
        long(&[0x11, 0x01, 0x0d, 0x0a]),
        long(&[0x11, 0x01, 0x0d, 0x4a]),
        long(&[0x11, 0x01, 0x0d, 0xba]),
    ];
    expected.extend(sector_requests());
    assert_eq!(expected.len(), 20);
    assert_eq!(transport.written()[before..], expected);
    let timeouts = transport.take_timeouts();
    assert!(
        all_wait_up_to(&timeouts, Duration::from_millis(2500)),
        "{timeouts:?}"
    );
}

#[test]
fn own_settings_have_the_levels_that_are_on() {
    // Slot 4 of the test profile is off.
    for (slot, expected) in [
        (0, "[800] 1200 1600,1700 2400"),
        (3, "800 1200 1600,1700 [2400]"),
    ] {
        let (mut mouse, transport) = connect_receiver().unwrap();
        push_profile_2(&transport, slot);
        push_sector(&transport, &test_profile());

        let own = mouse.own_settings().unwrap();

        let levels = Setting::DpiLevels(expected.parse().unwrap());
        assert!(own.settings.contains(&(levels, None)), "{own:?}");
    }
}

#[test]
fn own_settings_leave_out_a_level_that_the_mouse_does_not_offer() {
    // Built here: a mouse with 100 to 1500 DPI.
    let dpi_list = [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x00, 0x00, 0x64, 0xe0, 0x01, 0x05, 0xdc,
    ];
    let transport = ScriptedTransport::default();
    push_connect(
        &transport,
        RECEIVER_SLOT,
        &[&dpi_list],
        &on(RECEIVER_SLOT, &RATE_LIST_RECEIVER),
    );
    let mut mouse = LogitechMouse::connect(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    )
    .unwrap();
    push_profile_2(&transport, 1);
    push_sector(&transport, &test_profile());

    let own = mouse.own_settings().unwrap();

    let levels = Setting::DpiLevels("800 [1200]".parse().unwrap());
    assert!(own.settings.contains(&(levels, None)), "{own:?}");
}

#[test]
fn own_settings_with_factory_buttons_leave_none_out() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_profile_2(&transport, 2);
    push_sector(&transport, &profile_with_factory_buttons());

    let own = mouse.own_settings().unwrap();

    let expected = OwnSettings {
        left_out_buttons: false,
        ..own_settings_of_the_test_profile().unwrap()
    };
    assert_eq!(own, expected);
    assert_eq!(
        mouse.take_notes(),
        ["stored profile: format 7, 255 bytes, checksum right; levels: 4"]
    );
}

#[test]
fn own_settings_of_a_mouse_in_host_mode_asks_only_for_the_mode() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    transport.push(&ONBOARD_MODE_HOST);

    let own = mouse.own_settings().unwrap();

    assert_eq!(own, OwnSettings::default());
    assert_eq!(
        transport.written()[before..],
        [long(&[0x11, 0x01, 0x0d, 0x2a])]
    );
}

/// It tells of our last change, and not of what the memory holds.
#[test]
fn own_settings_forget_the_dpi_that_was_told_before() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // logitech.md, setDpi: the event of 800 DPI; then the receiver tells that the link is down.
    transport.push(&[0x11, 0x01, 0x09, 0x00, 0x00, 0x03, 0x20, 0x03, 0x20, 0x02]);
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    push_profile_2(&transport, 2);
    push_sector(&transport, &test_profile());

    let own = mouse.own_settings().unwrap();

    assert_eq!(own, own_settings_of_the_test_profile().unwrap());
    let event = mouse.poll_event(Duration::ZERO).unwrap();
    assert_eq!(event, Some(DeviceEvent::Disconnected), "the others stay");
    assert_eq!(mouse.poll_event(Duration::ZERO).unwrap(), None);
}

#[test]
fn own_settings_reads_a_mixed_up_sector_once_more() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    push_profile_2(&transport, 2);
    for offset in sector_offsets() {
        // The reply for offset 32 holds the bytes of offset 16 again.
        let taken = if offset == 32 { 16 } else { offset };
        transport.push(&sector_reply(&test_profile(), taken));
    }
    push_sector(&transport, &test_profile());

    let own = mouse.own_settings().unwrap();

    assert_eq!(own, own_settings_of_the_test_profile().unwrap());
    let twice = [sector_requests(), sector_requests()].concat();
    assert_eq!(transport.written()[before + 4..], twice);
}

#[test]
fn own_settings_skips_a_late_reply() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_profile_2(&transport, 2);
    for offset in sector_offsets() {
        // Built here: the software ID D is none of ours.
        let mut late = sector_reply(&test_profile(), 0);
        late[3] = 0x5d;
        transport.push(&late);
        transport.push(&sector_reply(&test_profile(), offset));
    }

    let own = mouse.own_settings().unwrap();

    assert_eq!(own, own_settings_of_the_test_profile().unwrap());
}

#[test]
fn own_settings_of_another_format_come_from_the_getters() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    transport.push(&ONBOARD_MODE_ONBOARD);
    let mut memory = PROFILE_MEMORY;
    memory[5] = 6;
    transport.push(&memory);
    push_getters(&transport);

    let own = mouse.own_settings().unwrap();

    assert_eq!(own, own_settings_of_the_getters().unwrap());
    assert_eq!(transport.written()[before + 2..], getter_requests());
    assert_eq!(
        mouse.take_notes(),
        ["stored profile: not used: format 6 with 255 bytes is not known"]
    );
}

#[test]
fn own_settings_without_a_profile_of_the_user_come_from_the_getters() {
    // No profile, the one behind the last, and the factory one.
    for active in [[0x00, 0x00], [0x00, 0x06], [0x01, 0x01]] {
        let (mut mouse, transport) = connect_receiver().unwrap();
        let before = transport.written_count();
        transport.push(&ONBOARD_MODE_ONBOARD);
        transport.push(&PROFILE_MEMORY);
        transport.push(&[0x11, 0x01, 0x0d, 0x4a, active[0], active[1]]);
        push_getters(&transport);

        let own = mouse.own_settings().unwrap();

        assert_eq!(own, own_settings_of_the_getters().unwrap(), "{active:02x?}");
        assert_eq!(transport.written()[before + 3..], getter_requests());
    }
}

#[test]
fn own_settings_after_two_broken_checksums_come_from_the_getters() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    push_profile_2(&transport, 2);
    let mut broken = test_profile();
    broken[0x04] ^= 0x01;
    push_sector(&transport, &broken);
    push_sector(&transport, &broken);
    push_getters(&transport);

    let own = mouse.own_settings().unwrap();

    assert_eq!(own, own_settings_of_the_getters().unwrap());
    let expected = [sector_requests(), sector_requests(), getter_requests()].concat();
    assert_eq!(transport.written()[before + 4..], expected);
}

#[test]
fn own_settings_that_the_mouse_refuses_are_left_out() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_ONBOARD);
    // Built here: "invalid function" for the description and for getRate.
    transport.push(&[0x11, 0x01, 0xff, 0x0d, 0x0a, 0x07]);
    for reply in [&GET_DPI_800; 3] {
        transport.push(reply);
    }
    transport.push(&[0x11, 0x01, 0xff, 0x0c, 0x2a, 0x07]);

    let own = mouse.own_settings().unwrap();

    let mut expected = own_settings_of_the_getters().unwrap();
    expected.settings.pop();
    assert_eq!(own, expected);
}

#[test]
fn own_settings_ask_a_busy_mouse_once_more() {
    // Built here: "busy" for the mode, for one part of the sector and for getDpi.
    let busy = |index, function| [0x11, 0x01, 0xff, index, function, 0x08];
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    transport.push(&busy(0x0d, 0x2a));
    push_profile_2(&transport, 4);
    transport.push(&busy(0x0d, 0x5a));
    push_sector(&transport, &test_profile());
    transport.push(&busy(0x09, 0x5a));
    push_getters(&transport);

    let own = mouse.own_settings().unwrap();

    assert_eq!(own.settings.len(), 5);
    assert_eq!(transport.written_count(), before + 23 + 3);
}

#[test]
fn own_settings_of_a_mouse_that_stays_busy_fail_after_the_second_answer() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    for _ in 0..3 {
        // Built here: "busy" for the mode.
        transport.push(&[0x11, 0x01, 0xff, 0x0d, 0x2a, 0x08]);
    }

    let result = mouse.own_settings();

    assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
    assert_eq!(transport.written_count(), before + 2);
}

#[test]
fn own_settings_without_the_slot_in_use_have_no_levels() {
    // Slot 4 of the test profile is off; there is no slot 5.
    for slot in [4, 5] {
        let (mut mouse, transport) = connect_receiver().unwrap();
        let before = transport.written_count();
        push_profile_2(&transport, slot);
        push_sector(&transport, &test_profile());
        // Built here: the last of them has the lift-off distance "high".
        let mut high = GET_DPI_800;
        high[13] = 0x03;
        for reply in [&GET_DPI_800, &GET_DPI_800, &high] {
            transport.push(reply);
        }

        let own = mouse.own_settings().unwrap();

        // The scroll filter and the report rate of the profile stay.
        let mut expected = own_settings_without_levels().unwrap();
        expected.settings.drain(..3);
        expected.settings.extend(dpi_settings(800, 800).unwrap());
        let high = (Setting::LiftOff(LiftOff::High), None);
        expected.settings.push(high);
        assert_eq!(own, expected, "{slot}");
        assert_eq!(transport.written()[before + 20..], getter_requests()[..3]);
    }
}

#[test]
fn own_settings_on_the_cable_have_the_rate_over_the_air_and_none_for_the_cable() {
    let (mut mouse, transport) = connect_cable().unwrap();
    push_profile_2(&transport, 2);
    push_sector(&transport, &test_profile());
    for reply in &mut transport.0.borrow_mut().replies {
        reply[1] = CABLE;
    }

    let own = mouse.own_settings().unwrap();

    // Its 2000 Hz are not offered on the cable.
    assert_eq!(own, own_settings_of_the_test_profile().unwrap());
}

#[test]
fn own_settings_outside_the_limits_of_the_mouse_are_not_taken_from_the_profile() {
    let transport = ScriptedTransport::default();
    // Built here: a mouse with 100 to 1000 DPI and, over the air, at most 1000 Hz.
    let dpi_list = [
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x00, 0x00, 0x64, 0xe0, 0x01, 0x03, 0xe8,
    ];
    push_connect(
        &transport,
        RECEIVER_SLOT,
        &[&dpi_list],
        &on(RECEIVER_SLOT, &RATE_LIST_CABLE),
    );
    let mut mouse = LogitechMouse::connect(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    )
    .unwrap();
    push_profile_2(&transport, 2);
    push_sector(&transport, &test_profile());
    transport.push(&GET_DPI_800);
    transport.push(&GET_DPI_800);

    let own = mouse.own_settings().unwrap();

    let mut expected = own_settings_without_levels().unwrap();
    // Its DPI and its report rate.
    expected.settings.drain(..2);
    expected.settings.pop();
    expected.settings.extend(dpi_settings(800, 800).unwrap());
    assert_eq!(own, expected);
}

#[test]
fn own_settings_of_a_sleeping_mouse_fail_as_disconnected() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, ping to slot 1
    // while the mouse was asleep; here for function 2 of 0x8100.
    transport.push_short(&[0x10, 0x01, 0x8f, 0x0d, 0x2a, 0x08, 0x00]);

    let result = mouse.own_settings();

    assert!(matches!(result, Err(Error::Disconnected)), "{result:?}");
}

#[test]
fn own_settings_whose_read_breaks_off_fail_and_ask_no_more() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    push_profile_2(&transport, 2);
    transport.push(&sector_reply(&test_profile(), 0));

    let result = mouse.own_settings();

    assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
    assert_eq!(transport.written_count(), before + 6);
}

#[test]
fn note_of_a_stored_profile_has_no_bytes_of_it() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_profile_2(&transport, 2);
    push_sector(&transport, &test_profile());

    mouse.own_settings().unwrap();

    assert_eq!(
        mouse.take_notes(),
        ["stored profile: format 7, 255 bytes, checksum right; levels: 4; left out: buttons"]
    );
}

// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, Receiver ping
// Recorded with software ID 0; ours is A.
const RECEIVER_PING_ERROR: [u8; 7] = [0x10, 0xff, 0x8f, 0x00, 0x1a, 0x01, 0x00];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Cable, Ping
const CABLE_PING: [u8; 7] = [0x11, 0xff, 0x00, 0x1a, 0x04, 0x02, 0x5a];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, pairing information of slot 1
// The masked (`xx`) bytes are zero here.
const PAIRING_SLOT_1: [u8; 12] = [
    0x11, 0xff, 0x83, 0xb5, 0x20, 0x00, 0x00, 0x40, 0xa9, 0x00, 0x00, 0x02,
];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, pairing information of slot 2
const PAIRING_EMPTY: [u8; 7] = [0x10, 0xff, 0x8f, 0x83, 0xb5, 0x09, 0x00];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, Ping to slot 1 while the mouse was asleep
// Answer to the getFeature that starts a connect (function 0, software ID A).
const SLOT_ASLEEP: [u8; 7] = [0x10, 0x01, 0x8f, 0x00, 0x0a, 0x08, 0x00];
const RECEIVER_PID: u16 = 0xC54D;
const CABLE_PID: u16 = 0xC09B;

// Opens the same script again for every transport `find_mice` asks for.
fn opener(transport: &ScriptedTransport) -> impl FnMut() -> Result<ScriptedTransport> {
    let transport = transport.clone();
    move || Ok(transport.clone())
}

// Queues "nothing paired" for slots `first..=6`, twice each: an error
// does not name the slot, so discovery asks once more.
fn push_empty_slots(transport: &ScriptedTransport, first: u8) {
    for _ in first..=6 {
        transport.push_short(&PAIRING_EMPTY);
        transport.push_short(&PAIRING_EMPTY);
    }
}

// The pairing information reply of slot 1 with another wireless PID.
fn pairing_with_pid(pid: u16) -> Vec<u8> {
    let mut reply = PAIRING_SLOT_1.to_vec();
    reply[7..9].copy_from_slice(&pid.to_be_bytes());
    reply
}

#[test]
fn find_mice_on_receiver_names_the_model_by_its_wireless_pid() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    push_empty_slots(&transport, 2);

    let mice = find_mice(RECEIVER_PID, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].info().name, "PRO X SUPERLIGHT 2");
    assert_eq!(mice[0].info().product_id, 0x40A9);
    assert_eq!(mice[0].connection(), Connection::Wireless);
    let written = transport.written();
    assert_eq!(
        written[0],
        long(&[0x11, 0xff, 0x00, 0x1a, 0x00, 0x00, 0x5a])
    );
    assert_eq!(written[1], [0x10, 0xff, 0x83, 0xb5, 0x20, 0x00, 0x00]);
    assert_eq!(
        written[2..2 + connect_requests(RECEIVER_SLOT).len()],
        connect_requests(RECEIVER_SLOT)
    );
    assert_eq!(
        written.last().unwrap(),
        &[0x10, 0xff, 0x83, 0xb5, 0x25, 0x00, 0x00]
    );
}

#[test]
fn find_mice_on_receiver_unknown_mouse_is_untested_with_its_own_name_and_pid() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    // Built here: the recorded reply with a wireless PID no model has.
    transport.push(&pairing_with_pid(0x4099));
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    push_name(&transport, RECEIVER_SLOT);
    push_empty_slots(&transport, 2);

    let mice = find_mice(RECEIVER_PID, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].info().name, "PRO X 2");
    assert_eq!(mice[0].info().product_id, 0x4099);
}

#[test]
fn find_mice_on_cable_connects_device_index_ff() {
    let transport = ScriptedTransport::default();
    transport.push(&CABLE_PING);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, CABLE, &pages, &RATE_LIST_CABLE);

    let mice = find_mice(CABLE_PID, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].info().product_id, 0x40A9);
    assert_eq!(mice[0].connection(), Connection::Wired);
    assert_eq!(transport.written()[1..], connect_requests(CABLE));
}

#[test]
fn find_mice_on_receiver_with_sleeping_mouse_is_a_waiting_device() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    transport.push_short(&SLOT_ASLEEP);
    push_empty_slots(&transport, 2);

    let mice = find_mice(RECEIVER_PID, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert!(mice[0].is_waiting());
    assert_eq!(mice[0].info().product_id, 0x40A9);
    assert_eq!(mice[0].connection(), Connection::Wireless);
    // Ping, one pairing read of slot 1 and its connect attempt, two
    // pairing reads of each other slot.
    assert_eq!(transport.written_count(), 13);
}

#[test]
fn find_mice_on_receiver_with_failing_connect_is_empty() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    // Built here: HID++ 2.0 error reply (0xFF) INVALID_ARGUMENT to the
    // getFeature that starts a connect.
    transport.push(&[0x11, 0x01, 0xff, 0x00, 0x0a, 0x02]);
    push_empty_slots(&transport, 2);

    let mice = find_mice(RECEIVER_PID, opener(&transport));

    assert!(mice.is_empty());
}

#[test]
fn find_mice_on_receiver_with_unanswering_mouse_is_empty() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    push_empty_slots(&transport, 2);

    let mice = find_mice(RECEIVER_PID, opener(&transport));

    assert!(mice.is_empty());
}

// A waiting mouse on slot 1, made by discovery.
fn waiting_mouse() -> (LogitechMouse<ScriptedTransport>, ScriptedTransport) {
    let transport = ScriptedTransport::default();
    let mouse = LogitechMouse::waiting(
        transport.clone(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    );
    (mouse, transport)
}

#[test]
fn a_connected_mouse_is_not_waiting() {
    let (mouse, _) = connect_receiver().unwrap();

    assert!(!mouse.is_waiting());
}

#[test]
fn a_waiting_mouse_has_nothing_to_set_and_nothing_to_read() {
    let (mut mouse, transport) = waiting_mouse();

    assert!(mouse.is_waiting());
    assert_eq!(mouse.info().product_id, 0x40A9);
    assert_eq!(mouse.wait_handles(), vec![WaitHandle(7), WaitHandle(9)]);
    assert_eq!(mouse.supported_settings(), []);
    assert!(matches!(
        mouse.apply(Setting::Dpi(Dpi::new(800).unwrap())),
        Err(Error::UnsupportedSetting(SettingKind::Dpi))
    ));
    assert!(matches!(mouse.battery(), Ok(None)));
    assert_eq!(transport.written_count(), 0);
}

#[test]
fn a_waiting_mouse_reports_connected_on_link_up() {
    let (mut mouse, transport) = waiting_mouse();
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);

    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(event, Some(DeviceEvent::Connected));
}

// Built here: getFeature 0x0003 answered with the index of the feature table (logitech.md,
// "Features of the PRO X Superlight 2").
const FEATURE_INFORMATION: [u8; 5] = [0x11, 0x01, 0x00, 0x0a, 0x02];
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Firmware versions
// The later bytes of the replies are not in the capture and are zero here.
const BOOTLOADER: [u8; 12] = [
    0x11, 0x01, 0x02, 0x1a, 0x01, 0x42, 0x4c, 0x31, 0x71, 0x00, 0x00, 0x12,
];
const MAIN_PROGRAM: [u8; 12] = [
    0x11, 0x01, 0x02, 0x1a, 0x00, 0x4d, 0x50, 0x4d, 0x32, 0x05, 0x00, 0x29,
];
const RECEIVER_VERSION: [u8; 7] = [0x10, 0xff, 0x81, 0xf1, 0x01, 0x07, 0x02];
const RECEIVER_BUILD: [u8; 7] = [0x10, 0xff, 0x81, 0xf1, 0x02, 0x00, 0x11];
// Built here: the HID++ 2.0 error "invalid argument" for an entity that is not there.
const NO_ENTITY: [u8; 6] = [0x11, 0x01, 0xff, 0x02, 0x1a, 0x02];

// A mouse found behind the receiver `product_id`, and how many requests that took.
fn found_behind(product_id: u16) -> (LogitechMouse<ScriptedTransport>, ScriptedTransport, usize) {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    push_empty_slots(&transport, 2);
    let mouse = find_mice(product_id, opener(&transport)).remove(0);
    let sent = transport.written_count();
    (mouse, transport, sent)
}

fn version(part: FirmwarePart, version: &str) -> FirmwareVersion {
    FirmwareVersion {
        part,
        version: version.to_owned(),
    }
}

// The requests for the version of the main program of `device`.
fn firmware_requests(device: u8) -> Vec<Vec<u8>> {
    vec![
        long(&[0x11, device, 0x00, 0x0a, 0x00, 0x03]),
        long(&[0x11, device, 0x02, 0x1a, 0x00]),
        long(&[0x11, device, 0x02, 0x1a, 0x01]),
    ]
}

#[test]
fn firmware_of_the_mouse_and_its_receiver_are_the_recorded_versions() {
    let (mut mouse, transport, sent) = found_behind(RECEIVER_PID);
    for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &MAIN_PROGRAM] {
        transport.push(reply);
    }
    transport.push_short(&RECEIVER_VERSION);
    transport.push_short(&RECEIVER_BUILD);

    let firmware = mouse.firmware().unwrap();

    assert!(mouse.tells_firmware());
    assert_eq!(
        firmware,
        [
            version(FirmwarePart::Device, "32.5.29"),
            version(FirmwarePart::Receiver, "7.2.11"),
        ]
    );
    // Function 0 of 0x0003, which tells the unit ID, is not among them.
    let mut requests = firmware_requests(RECEIVER_SLOT);
    requests.push(vec![0x10, 0xff, 0x81, 0xf1, 0x01, 0x00, 0x00]);
    requests.push(vec![0x10, 0xff, 0x81, 0xf1, 0x02, 0x00, 0x00]);
    assert_eq!(transport.written()[sent..], requests);
}

#[test]
fn firmware_over_the_cable_is_that_of_the_mouse_alone() {
    let (mut mouse, transport) = connect_cable().unwrap();
    let sent = transport.written_count();
    for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &MAIN_PROGRAM] {
        transport.push(&on(CABLE, reply));
    }

    let firmware = mouse.firmware().unwrap();

    assert_eq!(firmware, [version(FirmwarePart::Device, "32.5.29")]);
    assert_eq!(transport.written()[sent..], firmware_requests(CABLE));
}

#[test]
fn firmware_of_an_unknown_receiver_is_not_asked_for() {
    let (mut mouse, transport, sent) = found_behind(0xC547);
    for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &MAIN_PROGRAM] {
        transport.push(reply);
    }

    let firmware = mouse.firmware().unwrap();

    assert_eq!(firmware, [version(FirmwarePart::Device, "32.5.29")]);
    assert_eq!(
        transport.written()[sent..],
        firmware_requests(RECEIVER_SLOT)
    );
}

// Queues the replies of the mouse up to its main program.
fn push_mouse_firmware(transport: &ScriptedTransport) {
    for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &MAIN_PROGRAM] {
        transport.push(reply);
    }
}

// Built here: the HID++ 1.0 error `code` for the firmware register of the receiver.
fn register_error(code: u8) -> [u8; 7] {
    [0x10, 0xff, 0x8f, 0x81, 0xf1, code, 0x00]
}

#[test]
fn firmware_with_a_receiver_that_refuses_twice_is_that_of_the_mouse_alone() {
    // Also "unknown device" (0x08), which means a missing mouse only when it answers for
    // the mouse.
    for code in [0x01, 0x02, 0x08] {
        let (mut mouse, transport, sent) = found_behind(RECEIVER_PID);
        push_mouse_firmware(&transport);
        transport.push_short(&register_error(code));
        transport.push_short(&register_error(code));

        let firmware = mouse.firmware().unwrap();

        assert_eq!(firmware, [version(FirmwarePart::Device, "32.5.29")]);
        assert_eq!(transport.written_count(), sent + 5);
    }
}

#[test]
fn firmware_of_the_receiver_is_asked_again_after_an_error() {
    let (mut mouse, transport, _) = found_behind(RECEIVER_PID);
    push_mouse_firmware(&transport);
    for reply in [
        register_error(0x02),
        RECEIVER_VERSION,
        register_error(0x02),
        RECEIVER_BUILD,
    ] {
        transport.push_short(&reply);
    }

    let firmware = mouse.firmware().unwrap();

    assert_eq!(firmware[1..], [version(FirmwarePart::Receiver, "7.2.11")]);
}

#[test]
fn firmware_with_a_silent_receiver_is_that_of_the_mouse_alone() {
    for receiver in [&[][..], &[RECEIVER_VERSION]] {
        let (mut mouse, transport, sent) = found_behind(RECEIVER_PID);
        push_mouse_firmware(&transport);
        for reply in receiver {
            transport.push_short(reply);
        }

        let firmware = mouse.firmware().unwrap();

        assert_eq!(firmware, [version(FirmwarePart::Device, "32.5.29")]);
        // A silent receiver is not asked again.
        assert_eq!(transport.written_count(), sent + 4 + receiver.len());
    }
}

#[test]
fn firmware_with_a_receiver_that_is_gone_or_broken_is_an_error() {
    let ends: [fn() -> Error; 2] = [
        || Error::Disconnected,
        || Error::Transport {
            message: "broken".to_owned(),
        },
    ];
    for end in ends {
        let (mut mouse, transport, _) = found_behind(RECEIVER_PID);
        push_mouse_firmware(&transport);
        transport.0.borrow_mut().end = Some(end);

        let error = mouse.firmware().unwrap_err();

        assert_eq!(error.to_string(), end().to_string());
    }
}

#[test]
fn firmware_of_a_silent_mouse_is_a_timeout() {
    let (mut mouse, _transport, _) = found_behind(RECEIVER_PID);

    let result = mouse.firmware();

    assert!(matches!(result, Err(Error::Timeout)));
}

#[test]
fn firmware_search_that_fails_otherwise_than_by_a_refused_entity_is_an_error() {
    // Built here: "busy", and the HID++ 1.0 error with the same code as "invalid argument".
    for error in [
        [0x11, 0x01, 0xff, 0x02, 0x1a, 0x08],
        [0x11, 0x01, 0x8f, 0x02, 0x1a, 0x02],
    ] {
        let (mut mouse, transport) = connect_cable().unwrap();
        for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &error] {
            transport.push(&on(CABLE, reply));
        }

        let result = mouse.firmware();

        assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
    }
}

#[test]
fn firmware_of_a_mouse_that_tells_only_its_bootloader_is_not_known() {
    let (mut mouse, transport) = connect_cable().unwrap();
    for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &NO_ENTITY] {
        transport.push(&on(CABLE, reply));
    }

    assert_eq!(mouse.firmware().unwrap(), []);
}

#[test]
fn firmware_search_ends_after_four_entities() {
    let (mut mouse, transport) = connect_cable().unwrap();
    let sent = transport.written_count();
    transport.push(&on(CABLE, &FEATURE_INFORMATION));
    for _ in 0..8 {
        transport.push(&on(CABLE, &BOOTLOADER));
    }

    assert_eq!(mouse.firmware().unwrap(), []);
    assert_eq!(transport.written_count(), sent + 5);
}

#[test]
fn firmware_whose_first_entity_is_refused_is_a_protocol_error() {
    let (mut mouse, transport) = connect_cable().unwrap();
    transport.push(&on(CABLE, &FEATURE_INFORMATION));
    transport.push(&on(CABLE, &NO_ENTITY));

    let result = mouse.firmware();

    assert!(matches!(result, Err(Error::Protocol { .. })));
}

#[test]
fn firmware_of_a_mouse_without_the_feature_is_not_known() {
    let (mut mouse, transport) = connect_cable().unwrap();
    let sent = transport.written_count();
    transport.push(&on(CABLE, &FEATURE_MISSING));

    assert_eq!(mouse.firmware().unwrap(), []);
    assert_eq!(transport.written_count(), sent + 1);
}

#[test]
fn firmware_of_a_rested_mouse_waits_up_to_2500_ms_and_the_receiver_one_second() {
    let (mut mouse, transport, _) = found_behind(RECEIVER_PID);
    for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &MAIN_PROGRAM] {
        transport.push(reply);
    }
    transport.push_short(&RECEIVER_VERSION);
    transport.push_short(&RECEIVER_BUILD);
    transport.take_timeouts();

    mouse.firmware().unwrap();

    let timeouts = transport.take_timeouts();
    assert_eq!(timeouts.len(), 5);
    assert!(
        all_wait_up_to(&timeouts[..3], Duration::from_millis(2500))
            && all_wait_up_to(&timeouts[3..], Duration::from_secs(1)),
        "{timeouts:?}"
    );
}

#[test]
fn notification_during_the_read_of_the_receiver_is_kept() {
    let (mut mouse, transport, _) = found_behind(RECEIVER_PID);
    for reply in [&FEATURE_INFORMATION[..], &BOOTLOADER, &MAIN_PROGRAM] {
        transport.push(reply);
    }
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Sleep and wake, mouse fell asleep
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    transport.push_short(&RECEIVER_VERSION);
    transport.push_short(&RECEIVER_BUILD);

    let firmware = mouse.firmware().unwrap();
    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    assert_eq!(firmware.len(), 2);
    assert_eq!(event, Some(DeviceEvent::Disconnected));
}

#[test]
fn a_waiting_mouse_tells_its_firmware_later_and_is_sent_nothing() {
    let (mut mouse, transport) = waiting_mouse();

    assert!(mouse.tells_firmware());
    assert_eq!(mouse.firmware().unwrap(), []);
    assert_eq!(transport.written_count(), 0);
}

#[test]
fn find_mice_on_receiver_skips_reply_for_another_slot() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    // Built here: another program's pairing reply for slot 2, then ours.
    let mut other = pairing_with_pid(0x4099);
    other[4] = 0x21;
    transport.push(&other);
    transport.push(&PAIRING_SLOT_1);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    push_empty_slots(&transport, 2);

    let mice = find_mice(RECEIVER_PID, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].info().product_id, 0x40A9);
}

#[test]
fn find_mice_on_receiver_asks_again_after_pairing_error() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    // An error that may be another program's, then our reply.
    transport.push_short(&PAIRING_EMPTY);
    transport.push(&PAIRING_SLOT_1);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    push_empty_slots(&transport, 2);

    let mice = find_mice(RECEIVER_PID, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].info().product_id, 0x40A9);
    let written = transport.written();
    assert_eq!(written[1], written[2]);
}

#[test]
fn find_mice_unknown_cable_mouse_is_untested_with_its_own_name_and_pid() {
    let transport = ScriptedTransport::default();
    transport.push(&CABLE_PING);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, CABLE, &pages, &RATE_LIST_CABLE);
    push_name(&transport, CABLE);

    let mice = find_mice(0xC0FF, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].info().name, "PRO X 2");
    assert_eq!(mice[0].info().product_id, 0xC0FF);
    assert_eq!(
        transport.written()[1..],
        [connect_requests(CABLE), name_requests(CABLE)].concat()
    );
}

#[test]
fn find_mice_unknown_mouse_whose_name_fails_keeps_generic_name() {
    let transport = ScriptedTransport::default();
    transport.push(&CABLE_PING);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, CABLE, &pages, &RATE_LIST_CABLE);
    // The name feature is found, then getCount gets no answer.
    transport.push(&on(CABLE, &FEATURE_NAME));

    let mice = find_mice(0xC0FF, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].info().name, UNTESTED_MOUSE.name);
}

#[test]
fn find_mice_without_answer_or_transport_is_empty() {
    let silent = ScriptedTransport::default();

    let unanswered = find_mice(CABLE_PID, opener(&silent));
    let unopened = find_mice(CABLE_PID, || -> Result<ScriptedTransport> {
        Err(Error::Disconnected)
    });

    assert!(unanswered.is_empty());
    assert!(unopened.is_empty());
}

#[test]
fn find_mice_noting_names_every_request_that_timed_out() {
    let silent = ScriptedTransport::default();
    let receiver = ScriptedTransport::default();
    receiver.push_short(&RECEIVER_PING_ERROR);
    receiver.push(&PAIRING_SLOT_1);
    // Nothing more: the connect of slot 1 and every later pairing read time out.
    let mut cable_notes = Vec::new();
    let mut receiver_notes = Vec::new();

    let cable = find_mice_noting(
        CABLE_PID,
        opener(&silent),
        |_| false,
        |note| {
            cable_notes.push(note);
        },
        |_| {},
    );
    let mice = find_mice_noting(
        RECEIVER_PID,
        opener(&receiver),
        |_| false,
        |note| {
            receiver_notes.push(note);
        },
        |_| {},
    );

    assert!(cable.is_empty() && mice.is_empty());
    assert_eq!(cable_notes, ["probe of C09B: ping timed out"]);
    let expected: Vec<String> =
        std::iter::once("probe of C54D: connect of slot 1 timed out".to_owned())
            .chain(
                (2..=6).map(|slot| format!("probe of C54D: pairing read of slot {slot} timed out")),
            )
            .collect();
    assert_eq!(receiver_notes, expected);
}

#[test]
fn find_mice_noting_is_silent_without_timeouts() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    transport.push_short(&SLOT_ASLEEP);
    push_empty_slots(&transport, 2);
    let mut notes = Vec::new();

    let mice = find_mice_noting(
        RECEIVER_PID,
        opener(&transport),
        |_| false,
        |note| {
            notes.push(note);
        },
        |_| {},
    );

    assert_eq!(mice.len(), 1);
    assert_eq!(notes, Vec::<String>::new());
}

/// The input queues of the handles open to one receiver, by handle.
type Queues = Rc<RefCell<Vec<VecDeque<Vec<u8>>>>>;

/// One handle to a receiver whose slot 1 holds a mouse that wakes while it
/// is being connected.
///
/// Unlike [`ScriptedTransport`], every handle has its own queue, like a
/// Windows HID handle: it only sees reports sent after it was opened.
struct WakingReceiver {
    queues: Queues,
    handle: usize,
}

impl WakingReceiver {
    fn open(queues: &Queues) -> Self {
        let handle = queues.borrow().len();
        queues.borrow_mut().push(VecDeque::new());
        Self {
            queues: Rc::clone(queues),
            handle,
        }
    }
}

impl Transport for WakingReceiver {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let mut queues = self.queues.borrow_mut();
        let reply = match report {
            [_, 0xff, 0x00, ..] => RECEIVER_PING_ERROR.to_vec(),
            [_, 0xff, 0x83, 0xb5, 0x20, ..] => long(&PAIRING_SLOT_1),
            [_, 0xff, ..] => PAIRING_EMPTY.to_vec(),
            _ => SLOT_ASLEEP.to_vec(),
        };
        let id = software_id(report).unwrap_or(RECORDED_ID);
        let reply = with_software_id(&reply, RECORDED_ID, id);
        queues[self.handle].push_back(reply);
        if report[1] == RECEIVER_SLOT {
            for queue in queues.iter_mut() {
                // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
                queue.push_back(vec![0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
            }
        }
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let report = self.queues.borrow_mut()[self.handle]
            .pop_front()
            .ok_or(Error::Timeout)?;
        buf[..report.len()].copy_from_slice(&report);
        Ok(report.len())
    }
}

#[test]
fn find_mice_link_up_before_the_connect_error_is_reported_by_the_waiting_mouse() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    transport.push_short(&SLOT_ASLEEP);
    push_empty_slots(&transport, 2);

    let mut mice = find_mice(RECEIVER_PID, opener(&transport));

    assert_eq!(mice.len(), 1);
    assert!(mice[0].is_waiting());
    let event = mice[0].poll_event(Duration::ZERO).unwrap();
    assert_eq!(event, Some(DeviceEvent::Connected));
}

#[test]
fn find_mice_link_up_during_the_failing_connect_is_reported_by_the_waiting_mouse() {
    let queues = Queues::default();

    let mut mice = find_mice(RECEIVER_PID, || Ok(WakingReceiver::open(&queues)));

    assert_eq!(mice.len(), 1);
    assert!(mice[0].is_waiting());
    let event = mice[0].poll_event(Duration::ZERO).unwrap();
    assert_eq!(event, Some(DeviceEvent::Connected));
}

// Opens the script again, except for the open calls (counted from 1) in
// `failing`.
fn failing_opener(
    transport: &ScriptedTransport,
    failing: &'static [usize],
) -> impl FnMut() -> Result<ScriptedTransport> {
    let transport = transport.clone();
    let mut calls = 0;
    move || {
        calls += 1;
        if failing.contains(&calls) {
            return Err(Error::Transport {
                message: "cannot open".to_owned(),
            });
        }
        Ok(transport.clone())
    }
}

// Runs discovery and returns the mice found and the notes.
fn find_with_notes(
    product_id: u16,
    open: impl FnMut() -> Result<ScriptedTransport>,
) -> (Vec<LogitechMouse<ScriptedTransport>>, Vec<String>) {
    let mut notes = Vec::new();
    let mice = find_mice_noting(product_id, open, |_| false, |note| notes.push(note), |_| {});
    (mice, notes)
}

// Runs discovery that finds no mouse and returns the notes and the lines
// about unsupported devices.
fn find_unsupported(product_id: u16, transport: &ScriptedTransport) -> (Vec<String>, Vec<String>) {
    let mut notes = Vec::new();
    let mut unsupported = Vec::new();
    let mice = find_mice_noting(
        product_id,
        opener(transport),
        |_| false,
        |note| notes.push(note),
        |line| unsupported.push(line),
    );
    assert!(mice.is_empty());
    (notes, unsupported)
}

#[test]
fn find_mice_opens_a_paired_slot_once_awake_or_asleep() {
    let awake = ScriptedTransport::default();
    awake.push_short(&RECEIVER_PING_ERROR);
    awake.push(&PAIRING_SLOT_1);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&awake, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    push_empty_slots(&awake, 2);
    let asleep = ScriptedTransport::default();
    asleep.push_short(&RECEIVER_PING_ERROR);
    asleep.push(&PAIRING_SLOT_1);
    asleep.push_short(&SLOT_ASLEEP);
    push_empty_slots(&asleep, 2);

    // The first open is the probe, the second the mouse; a third would fail.
    let (awake_mice, awake_notes) = find_with_notes(RECEIVER_PID, failing_opener(&awake, &[3]));
    let (asleep_mice, asleep_notes) = find_with_notes(RECEIVER_PID, failing_opener(&asleep, &[3]));

    assert_eq!(awake_mice.len(), 1);
    assert!(!awake_mice[0].is_waiting());
    assert_eq!(asleep_mice.len(), 1);
    assert!(asleep_mice[0].is_waiting());
    assert_eq!(awake_notes, Vec::<String>::new());
    assert_eq!(asleep_notes, Vec::<String>::new());
}

#[test]
fn find_mice_noting_names_failed_opens() {
    let unopened = ScriptedTransport::default();
    let asleep = ScriptedTransport::default();
    asleep.push_short(&RECEIVER_PING_ERROR);
    asleep.push(&PAIRING_SLOT_1);
    asleep.push_short(&SLOT_ASLEEP);
    push_empty_slots(&asleep, 2);

    let (no_mice, cable_notes) = find_with_notes(CABLE_PID, failing_opener(&unopened, &[1]));
    let (none_waiting, slot_notes) = find_with_notes(RECEIVER_PID, failing_opener(&asleep, &[2]));

    assert!(no_mice.is_empty() && none_waiting.is_empty());
    assert_eq!(
        cable_notes,
        ["probe of C09B: open failed: transport error: cannot open"]
    );
    assert_eq!(
        slot_notes,
        ["probe of C54D: connect of slot 1 failed: transport error: cannot open"]
    );
}

#[test]
fn find_mice_noting_names_a_busy_mouse_and_a_missing_feature_apart() {
    let busy = ScriptedTransport::default();
    busy.push(&CABLE_PING);
    // Built here: HID++ 2.0 error reply (0xFF) BUSY to the first getFeature.
    busy.push(&[0x11, 0xff, 0xff, 0x00, 0x0a, 0x08]);
    let keyboard = ScriptedTransport::default();
    keyboard.push(&CABLE_PING);
    // Built here: getFeature 0x2202 answered with index 0, "not there".
    keyboard.push(&[0x11, 0xff, 0x00, 0x0a, 0x00]);

    let (busy_notes, busy_unsupported) = find_unsupported(CABLE_PID, &busy);
    // Built here: a product ID that is no MODELS row.
    let (keyboard_notes, keyboard_unsupported) = find_unsupported(0xC0FF, &keyboard);

    assert_eq!(
        busy_notes,
        [
            "probe of C09B: connect on the cable failed: protocol error: feature 0x00 function 0 failed: BUSY (0x08)"
        ]
    );
    assert_eq!(busy_unsupported, Vec::<String>::new());
    assert_eq!(keyboard_notes, Vec::<String>::new());
    assert_eq!(
        keyboard_unsupported,
        [
            "device C0FF is not supported: protocol error: the device has no feature 0x2202 (extended adjustable DPI)"
        ]
    );
}

#[test]
fn find_mice_noting_names_a_connect_that_failed_with_a_protocol_error() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    // Built here: a rate list with a bit above the one of 8000 Hz.
    let rate_list = [0x11, 0x01, 0x0c, 0x1a, 0x00, 0x80];
    push_connect(&transport, RECEIVER_SLOT, &pages, &rate_list);

    let (mice, notes) = find_with_notes(RECEIVER_PID, opener(&transport));

    assert!(mice.is_empty());
    assert_eq!(
        notes[0],
        "probe of C54D: connect of slot 1 failed: protocol error: rate list 0x0080 has unknown bits"
    );
}

#[test]
fn find_mice_noting_calls_a_paired_device_without_hidpp_2_0_unsupported() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&pairing_with_pid(0x4099));
    // Built here: HID++ 1.0 error 0x01 (invalid sub-ID) to the first
    // getFeature (logitech.md, "Errors").
    transport.push_short(&[0x10, 0x01, 0x8f, 0x00, 0x0a, 0x01, 0x00]);
    push_empty_slots(&transport, 2);

    let (notes, unsupported) = find_unsupported(RECEIVER_PID, &transport);

    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(
        unsupported,
        [
            "device 4099 is not supported: protocol error: feature 0x00 function 0 failed: INVALID_SUB_ID (0x01)"
        ]
    );
}

/// A mouse that rested: its answer to the first request comes only after
/// the driver gave up on it, before the answer to the next request.
#[derive(Debug, Clone, Default)]
struct RestedMouse(Rc<RefCell<RestedState>>);

#[derive(Debug, Default)]
struct RestedState {
    late: Option<Vec<u8>>,
    awake: bool,
    replies: VecDeque<Vec<u8>>,
}

impl RestedMouse {
    // Returns the recorded reply to `request`, with the request's header.
    fn reply_to(request: &[u8]) -> Vec<u8> {
        let recorded = match (request[2], request[3] >> 4, request[4], request[5]) {
            (0x00, _, 0x22, 0x02) => long(&FEATURE_DPI),
            (0x00, _, 0x80, 0x61) => long(&FEATURE_RATE),
            (0x00, _, 0x10, 0x04) => long(&FEATURE_BATTERY),
            (0x00, _, 0x81, 0x00) => long(&FEATURE_ONBOARD),
            (0x00, _, 0x1d, 0x4b) => long(&FEATURE_WIRELESS_STATUS),
            (0x00, _, 0x80, 0x90 | 0xe0) => long(&FEATURE_MISSING),
            (0x0d, 2, ..) => long(&ONBOARD_MODE_HOST),
            (0x09, 1, ..) => long(&SENSOR_CAPABILITIES),
            (0x09, 2, ..) => long(&DPI_LIST_PAGES[usize::from(request[6])]),
            (0x0c, 1, ..) => long(&RATE_LIST_RECEIVER),
            // Built here: any other feature answers with zeros.
            _ => long(&request[..4]),
        };
        let mut reply = recorded;
        reply[..4].copy_from_slice(&request[..4]);
        reply
    }
}

impl Transport for RestedMouse {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let mut state = self.0.borrow_mut();
        let reply = Self::reply_to(report);
        if state.awake {
            let late = state.late.take();
            state.replies.extend(late);
            state.replies.push_back(reply);
        } else {
            state.awake = true;
            state.late = Some(reply);
        }
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let mut state = self.0.borrow_mut();
        let report = state.replies.pop_front().ok_or(Error::Timeout)?;
        buf[..report.len()].copy_from_slice(&report);
        Ok(report.len())
    }
}

#[test]
fn a_late_reply_is_not_taken_for_the_reply_to_the_same_request_sent_again() {
    let transport = RestedMouse::default();
    let connect = || {
        LogitechMouse::connect(
            transport.clone(),
            RECEIVER_SLOT,
            &MODELS[0],
            Connection::Wireless,
        )
    };

    let first = connect();
    let second = connect();

    assert!(matches!(first, Err(Error::Timeout)), "{first:?}");
    let mut mouse = second.unwrap();
    let (mut awake, _) = connect_receiver().unwrap();
    assert_eq!(mouse.capabilities().unwrap(), awake.capabilities().unwrap());
}

#[test]
fn find_mice_except_skipped_cable_mouse_is_never_opened() {
    let mut opened = 0;

    let mice = find_mice_except(
        CABLE_PID,
        || -> Result<ScriptedTransport> {
            opened += 1;
            Ok(ScriptedTransport::default())
        },
        |product_id| product_id == 0x40A9,
    );

    assert!(mice.is_empty());
    assert_eq!(opened, 0);
}

#[test]
fn find_mice_except_skipped_receiver_mouse_is_not_connected() {
    let transport = ScriptedTransport::default();
    transport.push_short(&RECEIVER_PING_ERROR);
    transport.push(&PAIRING_SLOT_1);
    push_empty_slots(&transport, 2);

    let mice = find_mice_except(RECEIVER_PID, opener(&transport), |product_id| {
        product_id == 0x40A9
    });

    assert!(mice.is_empty());
    // Ping, the pairing read of slot 1, two pairing reads of each other
    // slot; nothing is sent to the mouse.
    assert_eq!(transport.written_count(), 12);
}

// Queues the receiver's reports of one sleep and wake with G HUB closed,
// another program polling the receiver meanwhile.
// capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Sleep and wake, G HUB closed
fn push_sleep_and_wake(transport: &ScriptedTransport) {
    // Mouse fell asleep.
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    // Poller while the mouse was asleep, twice.
    for _ in 0..2 {
        transport.push_short(&[0x10, 0xff, 0x81, 0x00, 0x00, 0x01, 0x00]);
        transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
        transport.push_short(&[0x10, 0xff, 0x80, 0x02, 0x00, 0x00, 0x00]);
        transport.push_short(&[0x10, 0x01, 0x8f, 0x00, 0x1e, 0x08, 0x00]);
    }
    // Mouse moved, wake.
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x01, 0x01]);
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x01, 0x01]);
    transport.push(&[0x11, 0x01, 0x09, 0x00, 0x00, 0x03, 0x20, 0x03, 0x20, 0x02]);
    transport.push(&[0x11, 0x01, 0x0c, 0x00, 0x01, 0x03]);
    transport.push(&[0x11, 0x01, 0x00, 0x0f, 0x00]);
    transport.push(&[0x11, 0x01, 0x06, 0x00, 0x5c, 0x08, 0x00]);
    // Poller's next 0x41 reports after the wake.
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x22, 0xa9, 0x40]);
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
}

#[test]
fn take_notes_gives_raw_bytes_of_each_notification_once() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_sleep_and_wake(&transport);
    while mouse.poll_event(POLL_TIMEOUT).unwrap().is_some() {}

    let notes = mouse.take_notes();

    assert_eq!(notes.first().unwrap(), "10 01 41 11 62 a9 40");
    assert!(
        notes
            .iter()
            .any(|note| note.starts_with("11 01 04 00 01 01 01"))
    );
    // The other program's reports (index 0xFF, 0x8F errors) are not notes.
    assert!(
        notes
            .iter()
            .all(|note| note.starts_with("10 01 41") || note.starts_with("11 01"))
    );
    assert_eq!(mouse.take_notes(), Vec::<String>::new());
}

// Queues a button press and release, as the mouse sends them while G HUB
// runs, between a link notification and a battery event.
fn push_clicks_between_used_notifications(transport: &ScriptedTransport) {
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, event of the feature at index 0x0E
    transport.push(&[0x11, 0x01, 0x0e, 0x00, 0x00, 0x01]);
    transport.push(&[0x11, 0x01, 0x0e, 0x00, 0x00, 0x00]);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on, then the mouse's events (battery event)
    transport.push(&[0x11, 0x01, 0x06, 0x00, 0x5c, 0x08, 0x00, 0x00]);
}

// The notes without the zeros at the end of a report.
fn without_padding(notes: &[String]) -> Vec<&str> {
    notes
        .iter()
        .map(|note| note.trim_end_matches(" 00"))
        .collect()
}

#[test]
fn take_notes_after_poll_event_names_an_unused_feature_once_without_its_bytes() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_clicks_between_used_notifications(&transport);
    push_clicks_between_used_notifications(&transport);
    while mouse.poll_event(POLL_TIMEOUT).unwrap().is_some() {}

    let notes = mouse.take_notes();

    assert_eq!(
        without_padding(&notes),
        [
            "10 01 41 11 a2 a9 40",
            "events of the unused feature index 0x0e, noted once",
            "11 01 06 00 5c 08",
            "10 01 41 11 a2 a9 40",
            "11 01 06 00 5c 08",
        ]
    );
}

#[test]
fn take_notes_after_an_earlier_take_does_not_name_the_unused_feature_again() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_clicks_between_used_notifications(&transport);
    while mouse.poll_event(POLL_TIMEOUT).unwrap().is_some() {}
    mouse.take_notes();
    push_sleep_and_wake(&transport);
    push_clicks_between_used_notifications(&transport);
    while mouse.poll_event(POLL_TIMEOUT).unwrap().is_some() {}

    let notes = mouse.take_notes();

    assert!(
        notes.iter().all(|note| !note.contains("unused")),
        "{notes:?}"
    );
}

#[test]
fn take_notes_names_each_unused_feature() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // Built here: events of two features the driver does not use.
    transport.push(&[0x11, 0x01, 0x0e, 0x00, 0x00, 0x01]);
    transport.push(&[0x11, 0x01, 0x0e, 0x00, 0x00, 0x00]);
    transport.push(&[0x11, 0x01, 0x0f, 0x10, 0x00, 0x02]);
    while mouse.poll_event(POLL_TIMEOUT).unwrap().is_some() {}

    let notes = mouse.take_notes();

    assert_eq!(
        notes,
        [
            "events of the unused feature index 0x0e, noted once",
            "events of the unused feature index 0x0f, noted once",
        ]
    );
}

#[test]
fn take_notes_after_request_names_an_unused_feature_once_without_its_bytes() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_clicks_between_used_notifications(&transport);
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Unified battery (0x1004, index 0x06) getStatus (function 1)
    transport.push(&[0x11, 0x01, 0x06, 0x1a, 0x5b, 0x08, 0x00, 0x00]);
    mouse.battery().unwrap();

    let notes = mouse.take_notes();

    assert_eq!(
        without_padding(&notes),
        [
            "10 01 41 11 a2 a9 40",
            "events of the unused feature index 0x0e, noted once",
            "11 01 06 00 5c 08",
        ]
    );
}

#[test]
fn take_notes_before_the_features_are_known_has_only_link_notifications() {
    let (mut mouse, transport) = waiting_mouse();
    push_clicks_between_used_notifications(&transport);
    // Built here: an event at index 0, where the root feature is.
    transport.push(&[0x11, 0x01, 0x00, 0x00, 0x00, 0x01]);
    while mouse.poll_event(POLL_TIMEOUT).unwrap().is_some() {}

    let notes = mouse.take_notes();

    assert_eq!(notes, ["10 01 41 11 a2 a9 40"]);
}

#[test]
fn poll_event_captured_sleep_and_wake_is_disconnected_then_connected() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    push_sleep_and_wake(&transport);

    let mut events = Vec::new();
    while let Some(event) = mouse.poll_event(POLL_TIMEOUT).unwrap() {
        events.push(event);
    }

    let dpi = Dpi::new(800).unwrap();
    assert_eq!(
        events,
        [
            DeviceEvent::Disconnected,
            DeviceEvent::Connected,
            DeviceEvent::SettingChanged(Setting::DpiXy { x: dpi, y: dpi }),
            DeviceEvent::Battery(Battery::new(92, false).unwrap()),
        ]
    );
}

#[test]
fn side_buttons_come_from_the_row_of_the_model() {
    let parts = |model| {
        let transport = MockTransport::new();
        LogitechMouse::waiting(transport, RECEIVER_SLOT, model, Connection::Wireless).parts()
    };

    assert_eq!(parts(&MODELS[0]), MODELS[0].parts);
    assert_eq!(parts(&MODELS[0]).left_buttons, 2);
    assert_eq!(parts(&UNTESTED_MOUSE), DeviceParts::default());
}

#[test]
fn every_known_model_has_a_short_name() {
    let short_name = |model| {
        LogitechMouse::waiting(
            MockTransport::new(),
            RECEIVER_SLOT,
            model,
            Connection::Wireless,
        )
        .short_name()
    };

    let names: Vec<_> = MODELS.iter().map(short_name).collect();

    assert_eq!(names, [Some("Superlight 2")]);
    assert_eq!(short_name(&UNTESTED_MOUSE), None);
}

// The requests of the onboard profiles that ask for the mode and that change it. Built here:
// logitech.md, setOnboardMode takes 1 (onboard) or 2 (host).
const GET_MODE: [u8; 4] = [0x11, 0x01, 0x0d, 0x2a];
const SET_ONBOARD: [u8; 5] = [0x11, 0x01, 0x0d, 0x1a, 0x01];

#[test]
fn release_sends_function_1_with_1_only_in_host_mode() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    transport.push(&ONBOARD_MODE_HOST);
    // Built here: as set 2 in the capture, answered with zero parameters.
    transport.push(&[0x11, 0x01, 0x0d, 0x1a]);
    transport.push(&ONBOARD_MODE_ONBOARD);

    mouse.release_control().unwrap();

    assert_eq!(
        transport.written()[before..],
        [long(&GET_MODE), long(&SET_ONBOARD), long(&GET_MODE)]
    );
}

#[test]
fn release_in_onboard_mode_only_reads() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    let before = transport.written_count();
    transport.push(&ONBOARD_MODE_ONBOARD);

    mouse.release_control().unwrap();

    assert_eq!(transport.written()[before..], [long(&GET_MODE)]);
}

#[test]
fn release_sends_nothing_more_when_the_mode_is_not_known() {
    // Built here: no answer, and a mode that is not documented.
    for reply in [None, Some([0x11, 0x01, 0x0d, 0x2a, 0x03])] {
        let (mut mouse, transport) = connect_receiver().unwrap();
        let before = transport.written_count();
        if let Some(reply) = reply {
            transport.push(&reply);
        }

        assert!(mouse.release_control().is_err());

        assert_eq!(transport.written()[before..], [long(&GET_MODE)]);
    }
}

#[test]
fn release_fails_when_the_mouse_stays_in_host_mode() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    transport.push(&ONBOARD_MODE_HOST);
    transport.push(&[0x11, 0x01, 0x0d, 0x1a]);
    transport.push(&ONBOARD_MODE_HOST);

    let result = mouse.release_control();

    assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
}

#[test]
fn only_a_tested_mouse_with_a_memory_can_go_back_to_it() {
    let (mouse, _transport) = connect_receiver().unwrap();
    assert!(mouse.can_release_control());

    let waiting = LogitechMouse::waiting(
        ScriptedTransport::default(),
        RECEIVER_SLOT,
        &MODELS[0],
        Connection::Wireless,
    );
    assert!(!waiting.can_release_control());

    let transport = ScriptedTransport::default();
    let pages = DPI_LIST_PAGES.each_ref().map(|page| &page[..]);
    push_connect(&transport, RECEIVER_SLOT, &pages, &RATE_LIST_RECEIVER);
    push_name(&transport, RECEIVER_SLOT);
    let other = LogitechMouse::connect(
        transport,
        RECEIVER_SLOT,
        &UNTESTED_MOUSE,
        Connection::Wireless,
    );
    assert!(!other.unwrap().can_release_control());
}

/// A mouse that answers every request, in the mode that was set last, and stays in it if
/// `is_stuck`. What it was sent is in `written`.
struct AnsweringMouse {
    written: Rc<RefCell<Vec<Vec<u8>>>>,
    mode: u8,
    /// The mode that it told last.
    told: u8,
    is_stuck: bool,
    /// The profile that it tells, of which the checksum may be wrong.
    sector: [u8; SECTOR_LEN],
    reply: Option<Vec<u8>>,
}

impl AnsweringMouse {
    /// Returns what follows the header in the reply to `request`.
    fn answer(&mut self, request: &[u8]) -> Vec<u8> {
        match (request[2], request[3] >> 4) {
            (0x00, _) => {
                let features = [
                    &FEATURE_DPI[..],
                    &FEATURE_RATE,
                    &FEATURE_BATTERY,
                    &FEATURE_ONBOARD,
                    &FEATURE_WIRELESS_STATUS,
                    &FEATURE_MODE_STATUS,
                    &FEATURE_SCROLL_GUARD,
                ];
                let asked = [
                    [0x22, 0x02],
                    [0x80, 0x61],
                    [0x10, 0x04],
                    [0x81, 0x00],
                    [0x1d, 0x4b],
                    [0x80, 0x90],
                    [0x80, 0xe0],
                ];
                let feature = asked.iter().position(|it| it == &request[4..6]);
                feature.map_or_else(Vec::new, |index| features[index][4..].to_vec())
            }
            (0x09, 1) => SENSOR_CAPABILITIES[4..].to_vec(),
            (0x09, 2) => DPI_LIST_PAGES[usize::from(request[6])][4..].to_vec(),
            (0x09, 5) => GET_DPI_800[4..].to_vec(),
            (0x0a, 2) => MODE_CONFIG[4..].to_vec(),
            (0x0c, 1) => RATE_LIST_RECEIVER[4..].to_vec(),
            (0x0c, 2) => GET_RATE_1000[4..].to_vec(),
            (0x0d, 0) => PROFILE_MEMORY[4..].to_vec(),
            (0x0d, 1) => {
                // Each only if it changes something.
                assert_eq!((request[4], self.told), (3 - self.told, self.told));
                if !self.is_stuck {
                    self.mode = request[4];
                }
                Vec::new()
            }
            (0x0d, 2) => {
                self.told = self.mode;
                vec![self.mode]
            }
            (0x0d, 4) => ACTIVE_PROFILE_2[4..].to_vec(),
            (0x0d, 5) => sector_reply(&self.sector, request[7])[4..].to_vec(),
            _ => Vec::new(),
        }
    }
}

impl Transport for AnsweringMouse {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.written.borrow_mut().push(report.to_vec());
        let answer = self.answer(report);
        self.reply = Some(long(&[&report[..4], &answer].concat()));
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let reply = self.reply.take().ok_or(Error::Timeout)?;
        buf[..reply.len()].copy_from_slice(&reply);
        Ok(reply.len())
    }
}

// Calls every method of the driver that may ask the mouse for something. What fails does not
// matter here, only what is sent.
fn call_everything(mouse: &mut LogitechMouse<AnsweringMouse>) -> Result<()> {
    let dpi = Dpi::new(1200)?;
    let _ = mouse.capabilities();
    let _ = mouse.battery();
    let _ = mouse.firmware();
    let _ = mouse.own_settings();
    for kind in mouse.supported_settings().to_vec() {
        let _ = mouse.read(kind);
    }
    let _ = mouse.release_control();
    let _ = mouse.own_settings();
    let _ = mouse.take_control();
    let _ = mouse.release_control();
    for setting in [
        Setting::Dpi(dpi),
        Setting::DpiXy { x: dpi, y: dpi },
        Setting::DpiLevels("800 [1200]".parse()?),
        Setting::PollingRate(PollingRate::Hz2000),
        Setting::LiftOff(LiftOff::High),
        Setting::Surface(SurfaceMode::Gaming),
        Setting::Switches(SwitchMode::Optical),
        Setting::ScrollGuard(ScrollGuard::OFF),
    ] {
        let _ = mouse.apply(setting);
        let _ = mouse.release_control();
    }
    let _ = mouse.save_changes();
    let _ = mouse.backup();
    let _ = mouse.clear_oled();
    let _ = mouse.poll_event(Duration::ZERO);
    Ok(())
}

#[test]
fn no_request_of_0x8100_but_0_1_2_4_5_11() {
    let mut broken = test_profile();
    broken[0] ^= 1;
    let (mut functions, mut sent_modes) = (BTreeSet::new(), BTreeSet::new());
    for (mode, is_stuck) in [(1, false), (2, false), (1, true), (2, true)] {
        for sector in [test_profile(), broken] {
            let written = Rc::default();
            let transport = AnsweringMouse {
                written: Rc::clone(&written),
                mode,
                told: 0,
                is_stuck,
                sector,
                reply: None,
            };
            let model = &MODELS[0];
            let mouse =
                LogitechMouse::connect(transport, RECEIVER_SLOT, model, Connection::Wireless);

            call_everything(&mut mouse.unwrap()).unwrap();

            let written = written.borrow();
            let sent: Vec<&Vec<u8>> = written.iter().filter(|it| it[2] == 0x0d).collect();
            for (index, request) in sent.iter().enumerate() {
                let function = request[3] >> 4;
                functions.insert(function);
                if function == 1 {
                    // The mode was asked for right before, and every other byte is 0.
                    assert_eq!(sent[index - 1][3] >> 4, 2, "{request:02x?}");
                    sent_modes.insert(request[4]);
                    assert!(request[5..].iter().all(|&byte| byte == 0), "{request:02x?}");
                }
            }
        }
    }
    assert_eq!(functions, [0, 1, 2, 4, 5, 11].into());
    assert_eq!(sent_modes, [1, 2].into());
}

#[test]
fn dpi_that_changes_in_the_mouse_is_told() {
    let (mut mouse, transport) = connect_receiver().unwrap();
    // logitech.md, setDpi: the event carries the new values, here 800 and 1600.
    transport.push(&[0x11, 0x01, 0x09, 0x00, 0x00, 0x03, 0x20, 0x06, 0x40, 0x02]);

    let event = mouse.poll_event(POLL_TIMEOUT).unwrap();

    let (x, y) = (Dpi::new(800).unwrap(), Dpi::new(1600).unwrap());
    let changed = DeviceEvent::SettingChanged(Setting::DpiXy { x, y });
    assert_eq!(event, Some(changed));
}
