//! Tests of the keyboard driver, with a scripted transport.
//!
//! Before every request the driver throws away the replies that still wait, so
//! a script has a timeout in front of each answer: what stands before that
//! timeout was there before the request was sent.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use mygearpanel_core::{
    Battery, BrightnessControl, Connection, DebounceLevel, Device, DeviceEvent, Error,
    FirmwarePart, FirmwareVersion, KeyChange, KeyColors, KeyLayer, KeyPair, KeyUsage, KeyWork,
    KeyboardFunction, LightingCapabilities, MediaKey, MockTransport, Modifiers, PairRule, PartId,
    Result, RgbColor, Setting, SettingKind, SleepTime, StoredWork, TableOutcome, Transport,
    WaitHandle, is_whole_backup,
};
use mygearpanel_sonix::{
    ALU104_LAYOUT, BluetoothKeyboard, Link, MODELS, ONIONITE_LIGHT, SonixKeyboard, model_for,
};

const LINKS: [Link; 2] = [Link::Receiver, Link::Cable];

const READ_INFO: u8 = 0x10;
const READ_SETTINGS: u8 = 0x11;
const WRITE_SETTINGS: u8 = 0x21;
const READ_LIGHTING: u8 = 0x13;
const WRITE_LIGHTING: u8 = 0x23;
const READ_KEYS: u8 = 0x12;
const WRITE_KEYS: u8 = 0x22;
const READ_FN_KEYS: u8 = 0x16;
const WRITE_FN_KEYS: u8 = 0x26;
const READ_KEY_COLORS: u8 = 0x14;
const WRITE_KEY_COLORS: u8 = 0x24;
/// The commands that read what a backup holds, in its order.
const READ_BACKUP: [u8; 5] = [
    READ_SETTINGS,
    READ_LIGHTING,
    READ_KEYS,
    READ_FN_KEYS,
    READ_KEY_COLORS,
];

// capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info,
// receiver: its first packet, the only one that is read
const RECEIVER_INFO: [u8; 24] = [
    0x40, 0x00, 0x00, 0x0C, 0x45, 0x0C, 0xCC, 0x80, 0x25, 0x01, 0xFF, 0xFF, 0x07, 0x00, 0x1B, 0x00,
    0x02, 0x23, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
// capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info, cable
const CABLE_INFO: [u8; 48] = [
    0x40, 0x00, 0x00, 0x0C, 0x45, 0x0C, 0xCC, 0x80, 0x25, 0x01, 0xFF, 0xFF, 0x07, 0x00, 0x1B, 0x00,
    0x00, 0x1F, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

// capture: docs/protocols/captures/sonix-alu104-onionite.md, Lighting
const WAVE: [u8; 16] = lighting(0x0B, 1, 5, 3);
// capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing the
// light, receiver: a static red as it was written and as it was read after that
const RED_WRITTEN: [u8; 16] = written_form(RED_READ, 0x01, [0xFF, 0x00, 0x00]);
const RED_READ: [u8; 16] = lighting(0x01, 0, 5, 3);

// capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing tables,
// receiver: Esc, W and Space
const COLOR_RECORDS: [[u8; 4]; 3] = [
    [0x00, 0x00, 0xFF, 0x00],
    [0x22, 0xFF, 0x00, 0x00],
    [0x53, 0x00, 0x00, 0xFF],
];

const RED: RgbColor = RgbColor::new(0xFF, 0x00, 0x00);
const GREEN: RgbColor = RgbColor::new(0x00, 0xFF, 0x00);
const BLUE: RgbColor = RgbColor::new(0x00, 0x00, 0xFF);
const BLACK: RgbColor = RgbColor::new(0x00, 0x00, 0x00);

const ESC: PartId = PartId(0x29);
const SPACE: PartId = PartId(0x2C);
const W: PartId = PartId(0x1A);
const A: PartId = PartId(0x04);
const S: PartId = PartId(0x16);
const D: PartId = PartId(0x07);

// capture: docs/protocols/captures/sonix-alu104-onionite.md, Reports sent on
// their own, receiver
const AWAKE: [u8; 4] = [0x05, 0xA6, 0xFF, 0x01];
const MOVED: [u8; 4] = [0x05, 0xA6, 0xFE, 0x02];
const GONE: [u8; 4] = [0x00, 0x55, 0xFC, 0x04];
const PAIRS_ON: [u8; 33] = pairs_report(0x01);
const PAIRS_OFF: [u8; 33] = pairs_report(0x00);

/// The record of a pair of W and S with the mode 3, and with the mode 4.
const LATEST: [u8; 4] = [0x0B, 0x03, W.0, S.0];
const NEITHER: [u8; 4] = [0x0B, 0x04, W.0, S.0];

/// A [`MockTransport`] of which the test keeps a clone, so it can queue more
/// and look at what was written after the driver took the transport.
#[derive(Clone, Default)]
struct SharedTransport {
    mock: Rc<RefCell<MockTransport>>,
    /// The timeout of every read.
    timeouts: Rc<RefCell<Vec<Duration>>>,
}

impl SharedTransport {
    /// Queues a report.
    fn push(&self, report: &[u8]) {
        self.mock.borrow_mut().push_response(report);
    }

    /// Queues the end of the reports that are there already.
    fn push_timeout(&self) {
        self.mock.borrow_mut().push_timeout();
    }

    /// Queues the answers to the requests for a whole block.
    fn push_block(&self, link: Link, command: u8, contents: &[u8]) {
        for reply in replies(link, command, contents) {
            self.push_timeout();
            self.push(&reply);
        }
    }

    /// Queues `count` tries without an answer.
    fn push_silence(&self, count: usize) {
        for _ in 0..count {
            self.push_timeout();
            self.push_timeout();
        }
    }

    /// Returns the command and the offset of every request.
    fn requests(&self) -> Vec<(u8, u8)> {
        let mock = self.mock.borrow();
        mock.written()
            .iter()
            .map(|report| (report[2], report[4]))
            .collect()
    }

    /// Returns the reports with `command`, which writes a block.
    fn writes(&self, command: u8) -> Vec<Vec<u8>> {
        let mock = self.mock.borrow();
        let writes = mock.written().iter();
        writes
            .filter(|report| report[2] == command)
            .cloned()
            .collect()
    }
}

impl Transport for SharedTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.mock.borrow_mut().write(report)
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        self.timeouts.borrow_mut().push(timeout);
        self.mock.borrow_mut().read(buf, timeout)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        vec![WaitHandle(7)]
    }
}

/// A change of the pair of W and S, whose records are in different packets on both
/// links.
#[derive(Debug, Clone, Copy)]
enum PairChange {
    New,
    OtherRule,
    Separation,
}

impl PairChange {
    const ALL: [Self; 3] = [Self::New, Self::OtherRule, Self::Separation];

    /// Returns the table of keys before and after the change.
    fn tables(self) -> (Vec<u8>, Vec<u8>) {
        let plain = key_table(&[(34, [0x02, 0x00, W.0, 0x00]), (50, [0x02, 0x00, S.0, 0x00])]);
        match self {
            Self::New => (plain, w_and_s(LATEST)),
            Self::OtherRule => (w_and_s(LATEST), w_and_s(NEITHER)),
            Self::Separation => (w_and_s(LATEST), plain),
        }
    }

    /// Asks `keyboard` for the change.
    fn send(self, keyboard: &mut SonixKeyboard<SharedTransport>) -> Result<TableOutcome> {
        match self {
            Self::New => keyboard.set_key_pair(&pair(PairRule::Latest)),
            Self::OtherRule => keyboard.set_key_pair(&pair(PairRule::Neither)),
            Self::Separation => keyboard.separate_keys(W, S),
        }
    }
}

/// A change of one key, in the table that it is in.
#[derive(Debug, Clone, Copy)]
enum WorkChange {
    /// W, which types itself, gets a shortcut.
    Shortcut,
    /// Pause, which does something unknown, gets its default back.
    DefaultWithoutFn,
    /// S loses the shortcut that it has from the factory.
    MediaWithFn,
    /// Del stops resetting the keyboard.
    NoReset,
}

impl WorkChange {
    const ALL: [Self; 4] = [
        Self::Shortcut,
        Self::DefaultWithoutFn,
        Self::MediaWithFn,
        Self::NoReset,
    ];

    /// Returns the position of the key, and its record before and after the change.
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Other work on keys,
    // receiver, and Keys with Fn, whole table, receiver: all but the usage of the
    // shortcut and the unknown record, which is made up and names no macro: a change of one
    // that does is always written
    fn records(self) -> (usize, [u8; 4], [u8; 4]) {
        match self {
            Self::Shortcut => (34, [0x02, 0x00, W.0, 0x00], [0x02, 0x07, S.0, 0x00]),
            Self::DefaultWithoutFn => (102, [0x0F, 0x01, 0x01, 0x01], [0x02, 0x00, 0x48, 0x00]),
            Self::MediaWithFn => (50, [0x0D, 0x00, 0x00, 0x66], [0x03, 0xE2, 0x00, 0x00]),
            Self::NoReset => (106, [0x0D, 0x00, 0x00, 0x01], [0x02, 0x00, 0x4C, 0x00]),
        }
    }

    /// Returns the table before and after the change.
    fn tables(self) -> (Vec<u8>, Vec<u8>) {
        let (position, before, after) = self.records();
        (
            key_table(&[(position, before)]),
            key_table(&[(position, after)]),
        )
    }

    /// Returns the commands that read and write its table.
    const fn commands(self) -> (u8, u8) {
        match self {
            Self::Shortcut | Self::DefaultWithoutFn => (READ_KEYS, WRITE_KEYS),
            Self::MediaWithFn | Self::NoReset => (READ_FN_KEYS, WRITE_FN_KEYS),
        }
    }

    fn change(self) -> KeyChange {
        let (layer, part, seen, wanted) = match self {
            Self::Shortcut => {
                let modifiers = Modifiers::CTRL
                    .toggled(Modifiers::SHIFT)
                    .toggled(Modifiers::ALT);
                let key = KeyUsage(S.0);
                let wanted = Some(KeyWork::Press { modifiers, key });
                (KeyLayer::Plain, W, StoredWork::Default, wanted)
            }
            Self::DefaultWithoutFn => {
                let seen = StoredWork::Other(self.records().1);
                (KeyLayer::Plain, PartId(0x48), seen, None)
            }
            Self::MediaWithFn => {
                let wanted = Some(KeyWork::Media(MediaKey::Mute));
                (KeyLayer::WithFn, S, StoredWork::Default, wanted)
            }
            Self::NoReset => (KeyLayer::WithFn, PartId(0x4C), StoredWork::Reset, None),
        };
        KeyChange {
            layer,
            part,
            seen,
            wanted,
        }
    }
}

/// Returns the replies to the requests for a whole block.
fn replies(link: Link, command: u8, contents: &[u8]) -> Vec<Vec<u8>> {
    let packet_len = match link {
        Link::Receiver => 24,
        Link::Cable => 56,
    };
    let mut replies: Vec<_> = contents
        .chunks(packet_len)
        .zip((0_u8..).step_by(packet_len))
        .map(|(data, offset)| {
            let data_len = data.len().to_le_bytes()[0];
            let mut reply = vec![0x00, 0x55, command, data_len, offset, 0, 0, 0, 0];
            reply.extend_from_slice(data);
            reply.resize(9 + packet_len, 0);
            reply
        })
        .collect();
    if let Some(last) = replies.last_mut() {
        last[7] = 1;
    }
    replies
}

/// Queues the answers to the requests for a block that may be longer than 255
/// bytes, which [`replies`] cannot count.
fn push_long_block(transport: &SharedTransport, link: Link, command: u8, contents: &[u8]) {
    let packet_len = match link {
        Link::Receiver => 24,
        Link::Cable => 56,
    };
    for (data, offset) in contents
        .chunks(packet_len)
        .zip((0_u16..).step_by(packet_len))
    {
        for mut reply in replies(link, command, data) {
            reply[4..6].copy_from_slice(&offset.to_le_bytes());
            transport.push_timeout();
            transport.push(&reply);
        }
    }
}

/// Returns the contents of the blocks of [`READ_BACKUP`], each full of another
/// byte.
fn stored_blocks() -> [Vec<u8>; 5] {
    [
        vec![0x03; 56],
        vec![0xFD; 16],
        vec![0x0A; 512],
        vec![0xB0; 512],
        vec![0x5C; 512],
    ]
}

/// Returns the settings block with a sleep time and a debounce level.
// capture: docs/protocols/captures/sonix-alu104-onionite.md, Settings,
// receiver: `settings(3, 2)`
fn settings(minutes: u8, debounce: u8) -> [u8; 56] {
    let mut settings = [0; 56];
    settings[3] = minutes;
    settings[4] = debounce;
    settings
}

/// Returns the lighting block as the keyboard gives it, with direction 0.
const fn lighting(mode: u8, rainbow: u8, brightness: u8, speed: u8) -> [u8; 16] {
    [
        mode, 0xFD, 0xFD, 0xFD, 0, 0, 0, 0, rainbow, brightness, speed, 0, 0, 0, 0, 0,
    ]
}

/// Returns the lighting block `read` in the form for a write, with the number
/// that `mode` has there and a color.
const fn written_form(read: [u8; 16], mode: u8, [r, g, b]: [u8; 3]) -> [u8; 16] {
    let mut written = read;
    written[0] = mode;
    written[1] = r;
    written[2] = g;
    written[3] = b;
    written[4] = 0xFF;
    written[14] = 0xAA;
    written[15] = 0x55;
    written
}

/// Returns a table of key colors that is dark except for `records`.
fn key_color_table(records: &[[u8; 4]]) -> Vec<u8> {
    let mut table: Vec<u8> = (0..128).flat_map(|position| [position, 0, 0, 0]).collect();
    for record in records {
        let start = usize::from(record[0]) * 4;
        table[start..start + 4].copy_from_slice(record);
    }
    table
}

/// Returns a table that never held key colors, as far as it was recorded.
// capture: docs/protocols/captures/sonix-alu104-onionite.md, Table packets,
// receiver
fn table_without_colors() -> Vec<u8> {
    let mut table = vec![0; 512];
    table[..8].copy_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0xFF]);
    table[58..64].copy_from_slice(&[0xFF, 0x00, 0x00, 0x00, 0xAA, 0x55]);
    table
}

/// Returns a table of keys with `records` at their positions. A and D are plain keys
/// and every other one has a record of its own that is no plain key.
fn key_table(records: &[(usize, [u8; 4])]) -> Vec<u8> {
    let mut table: Vec<u8> = (0..128)
        .flat_map(|position| [0x03, 0, position, 0])
        .collect();
    let plain = [(49, [0x02, 0x00, A.0, 0x00]), (51, [0x02, 0x00, D.0, 0x00])];
    for (position, record) in plain.iter().chain(records) {
        table[position * 4..][..4].copy_from_slice(record);
    }
    table
}

/// Returns a table of keys in which W and S hold `record`.
fn w_and_s(record: [u8; 4]) -> Vec<u8> {
    key_table(&[(34, record), (50, record)])
}

/// Returns the pair of W and S with `rule`.
const fn pair(rule: PairRule) -> KeyPair {
    KeyPair {
        first: W,
        second: S,
        rule,
    }
}

/// Returns the report that Fn+S switched the pairs of keys, as captured.
const fn pairs_report(state: u8) -> [u8; 33] {
    let mut report = [0; 33];
    report[1] = 0x55;
    report[2] = 0xFA;
    report[3] = 0x07;
    report[4] = state;
    report[5] = 0x01;
    report[7] = 0x01;
    report
}

/// Returns `color` for W, A, S and D, and the records of these keys.
fn wasd(color: RgbColor) -> (KeyColors, [[u8; 4]; 4]) {
    let RgbColor { r, g, b } = color;
    (
        [W, A, S, D].map(|part| (part, color)).into_iter().collect(),
        [34, 49, 50, 51].map(|position| [position, r, g, b]),
    )
}

/// Returns the data of the packets that write key colors, one after the other.
fn written_key_colors(transport: &SharedTransport) -> Vec<u8> {
    written_data(transport, WRITE_KEY_COLORS)
}

/// Returns the data of the packets with `command`, which writes a block.
fn written_data(transport: &SharedTransport, command: u8) -> Vec<u8> {
    let writes = transport.writes(command);
    let data = writes
        .iter()
        .flat_map(|report| &report[9..9 + usize::from(report[3])]);
    data.copied().collect()
}

fn light(text: &str) -> Result<Setting> {
    text.parse().map(Setting::StoredLight)
}

fn sleep_after(minutes: u8) -> Result<Setting> {
    SleepTime::after_minutes(minutes).map(Setting::Sleep)
}

fn debounce(level: u8) -> Result<Setting> {
    DebounceLevel::new(level).map(Setting::Debounce)
}

/// Returns a connected keyboard and its transport, with an empty script and
/// nothing written.
fn connected(link: Link) -> Result<(SonixKeyboard<SharedTransport>, SharedTransport)> {
    let transport = SharedTransport::default();
    let info = match link {
        Link::Receiver => &RECEIVER_INFO[..],
        Link::Cable => &CABLE_INFO,
    };
    transport.push_block(link, READ_INFO, info);
    let keyboard = SonixKeyboard::connect(transport.clone(), link, None)?;
    *transport.mock.borrow_mut() = MockTransport::new();
    transport.timeouts.borrow_mut().clear();
    Ok((keyboard, transport))
}

/// Returns a keyboard that did not answer, like [`connected`].
fn waiting() -> Result<(SonixKeyboard<SharedTransport>, SharedTransport)> {
    let transport = SharedTransport::default();
    transport.push_silence(1);
    let model = model_for(0x80CC);
    let keyboard = SonixKeyboard::connect(transport.clone(), Link::Receiver, model)?;
    *transport.mock.borrow_mut() = MockTransport::new();
    Ok((keyboard, transport))
}

/// Returns the events of the reports queued so far.
fn events(
    keyboard: &mut SonixKeyboard<SharedTransport>,
    transport: &SharedTransport,
) -> Result<Vec<DeviceEvent>> {
    transport.push_timeout();
    std::iter::from_fn(|| keyboard.poll_event(Duration::ZERO).transpose()).collect()
}

#[test]
fn info_is_the_same_device_on_the_receiver_and_the_cable() {
    for (link, contents, connection) in [
        (Link::Receiver, &RECEIVER_INFO[..], Connection::Wireless),
        (Link::Cable, &CABLE_INFO[..], Connection::Wired),
    ] {
        let transport = SharedTransport::default();
        transport.push_block(link, READ_INFO, contents);

        let keyboard = SonixKeyboard::connect(transport.clone(), link, None).unwrap();

        assert_eq!(transport.requests(), [(READ_INFO, 0)]);
        let info = keyboard.info();
        assert_eq!((info.vendor_id, info.product_id), (0x0C45, 0x80CC));
        assert_eq!(info.name, "ALU104 Onionite");
        assert_eq!(keyboard.connection(), connection);
        assert!(!keyboard.is_waiting());
    }
}

#[test]
fn keyboard_keeps_its_settings_and_reports_on_its_own() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();

    let capabilities = keyboard.capabilities().unwrap();

    assert!(capabilities.battery);
    assert!(keyboard.keeps_settings());
    assert!(!keyboard.must_be_asked());
    assert!(keyboard.reports_waking());
    assert_eq!(keyboard.wait_handles(), [WaitHandle(7)]);
    assert_eq!(transport.requests(), []);
}

#[test]
fn keyboard_offers_the_light_it_stores_and_its_layout_without_asking() {
    let keyboards = [
        connected(Link::Receiver).unwrap(),
        connected(Link::Cable).unwrap(),
        waiting().unwrap(),
    ];
    for (mut keyboard, transport) in keyboards {
        let settings = [
            SettingKind::Sleep,
            SettingKind::Debounce,
            SettingKind::StoredLight,
        ];
        assert_eq!(keyboard.supported_settings(), settings);
        // It is only changed as a whole, never like a light that a program runs.
        let expected = LightingCapabilities {
            static_color: false,
            onboard: false,
            brightness: BrightnessControl::None,
            stored: Some(ONIONITE_LIGHT),
        };
        let capabilities = keyboard.capabilities().unwrap();
        assert_eq!(capabilities.key_pairs, Some(40));
        assert_eq!(capabilities.debounce_levels, Some(5));
        let lighting = capabilities.lighting;
        assert_eq!(lighting, Some(expected));
        let stored = lighting.and_then(|lighting| lighting.stored);
        assert!(stored.is_some_and(|stored| stored.key_colors));
        assert_eq!(keyboard.keyboard_layout(), Some(&ALU104_LAYOUT));
        assert!(keyboard.computer_control().is_none());
        assert_eq!(transport.requests(), []);
    }
}

#[test]
fn only_the_receiver_promises_to_report_waking() {
    let (on_receiver, _) = connected(Link::Receiver).unwrap();
    let (asleep, _) = waiting().unwrap();
    let (on_cable, _) = connected(Link::Cable).unwrap();

    assert!(on_receiver.reports_waking());
    assert!(asleep.reports_waking());
    assert!(!on_cable.reports_waking());
}

#[test]
fn silent_known_keyboard_is_waiting_and_silent_unknown_times_out() {
    let known = SharedTransport::default();
    known.push_silence(1);
    let unknown = SharedTransport::default();
    unknown.push_silence(1);

    let keyboard = SonixKeyboard::connect(known.clone(), Link::Receiver, Some(MODELS[0])).unwrap();
    let result = SonixKeyboard::connect(unknown.clone(), Link::Receiver, None);

    assert!(keyboard.is_waiting());
    assert_eq!(keyboard.info().product_id, 0x80CC);
    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(known.requests(), [(READ_INFO, 0)]);
    assert_eq!(unknown.requests(), [(READ_INFO, 0)]);
}

#[test]
fn silent_keyboard_on_the_cable_is_a_timeout_not_waiting() {
    let transport = SharedTransport::default();
    transport.push_silence(1);

    let result = SonixKeyboard::connect(transport.clone(), Link::Cable, Some(MODELS[0]));

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(transport.requests(), [(READ_INFO, 0)]);
}

#[test]
fn broken_transport_during_the_connect_is_not_a_waiting_keyboard() {
    // The mock has nothing queued, which is a transport error.
    let result =
        SonixKeyboard::connect(SharedTransport::default(), Link::Receiver, Some(MODELS[0]));

    assert!(matches!(result, Err(Error::Transport { .. })));
}

#[test]
fn waking_during_the_connect_is_reported_by_the_waiting_keyboard() {
    let transport = SharedTransport::default();
    transport.push_timeout();
    transport.push(&AWAKE);
    transport.push_timeout();

    let mut keyboard =
        SonixKeyboard::connect(transport.clone(), Link::Receiver, Some(MODELS[0])).unwrap();

    assert!(keyboard.is_waiting());
    assert_eq!(
        events(&mut keyboard, &transport).unwrap(),
        [DeviceEvent::Connected]
    );
}

#[test]
fn unknown_product_id_in_the_info_is_a_protocol_error_after_one_request() {
    for (link, info) in [
        (Link::Receiver, &RECEIVER_INFO[..]),
        (Link::Cable, &CABLE_INFO),
    ] {
        let mut contents = info.to_vec();
        contents[6] = 0xCD;
        let transport = SharedTransport::default();
        transport.push_block(link, READ_INFO, &contents);

        let result = SonixKeyboard::connect(transport.clone(), link, Some(MODELS[0]));

        assert!(matches!(result, Err(Error::Protocol { .. })));
        assert_eq!(transport.requests(), [(READ_INFO, 0)]);
    }
}

#[test]
fn battery_is_read_from_the_info_with_one_request() {
    for (link, info, expected) in [
        (Link::Receiver, &RECEIVER_INFO[..], Battery::new(35, false)),
        (Link::Cable, &CABLE_INFO[..], Battery::new(31, true)),
    ] {
        let (mut keyboard, transport) = connected(link).unwrap();
        transport.push_block(link, READ_INFO, info);

        let battery = keyboard.battery().unwrap();

        assert_eq!(battery, Some(expected.unwrap()));
        assert_eq!(transport.requests(), [(READ_INFO, 0)]);
    }
}

#[test]
fn firmware_is_kept_from_the_info_of_the_connect() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        let requests = transport.requests();

        let firmware = keyboard.firmware().unwrap();

        assert!(keyboard.tells_firmware());
        assert_eq!(
            firmware,
            [FirmwareVersion {
                part: FirmwarePart::Device,
                version: "1.25".to_owned(),
            }]
        );
        assert_eq!(transport.requests(), requests);
    }
}

#[test]
fn waiting_keyboard_has_no_firmware_version_yet_and_is_sent_nothing() {
    let (mut keyboard, transport) = waiting().unwrap();
    let requests = transport.requests();

    assert!(keyboard.tells_firmware());
    assert_eq!(keyboard.firmware().unwrap(), []);
    assert_eq!(transport.requests(), requests);
}

#[test]
fn level_of_0_percent_is_not_known_yet_unless_it_charges() {
    let mut info = RECEIVER_INFO;
    info[17] = 0;
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_block(Link::Receiver, READ_INFO, &info);
    transport.push_block(Link::Receiver, READ_INFO, &info);

    let read = keyboard.battery();
    let tried = keyboard.try_battery();

    assert!(matches!(read, Err(Error::Protocol { .. })), "{read:?}");
    assert!(matches!(tried, Err(Error::Protocol { .. })), "{tried:?}");

    info[18] = 1;
    transport.push_block(Link::Receiver, READ_INFO, &info);
    let empty = Battery::new(0, true).unwrap();
    assert_eq!(keyboard.battery().unwrap(), Some(empty));
}

#[test]
fn sleep_time_is_read_on_both_links() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        transport.push_block(link, READ_SETTINGS, &settings(3, 2));

        let setting = keyboard.read(SettingKind::Sleep).unwrap();

        assert_eq!(setting, Some(sleep_after(3).unwrap()));
    }
}

#[test]
fn other_settings_are_unsupported_and_send_nothing() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let brightness = SettingKind::Brightness;

    let read = keyboard.read(brightness);
    let applied = keyboard.apply(Setting::PollingRate(mygearpanel_core::PollingRate::Hz1000));

    assert!(matches!(read, Err(Error::UnsupportedSetting(kind)) if kind == brightness));
    assert!(matches!(applied, Err(Error::UnsupportedSetting(_))));
    assert_eq!(transport.requests(), []);
}

#[test]
fn reply_with_another_offset_is_not_taken() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let mut foreign = replies(Link::Receiver, READ_SETTINGS, &[9; 56]);
    foreign.remove(0);
    let own = replies(Link::Receiver, READ_SETTINGS, &settings(3, 2));
    transport.push_timeout();
    transport.push(&foreign[0]);
    transport.push(&own[0]);
    for reply in &own[1..] {
        transport.push_timeout();
        transport.push(reply);
    }

    let setting = keyboard.read(SettingKind::Sleep).unwrap();

    assert_eq!(setting, Some(sleep_after(3).unwrap()));
}

#[test]
fn request_is_tried_three_times_with_1500_ms_each() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_silence(3);

    let result = keyboard.battery();

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(transport.requests(), [(READ_INFO, 0); 3]);
    let timeouts = transport.timeouts.borrow();
    let waits: Vec<_> = timeouts.iter().filter(|wait| !wait.is_zero()).collect();
    assert_eq!(waits.len(), 3);
    for wait in waits {
        assert!((1400..=1500).contains(&wait.as_millis()), "{wait:?}");
    }
}

#[test]
fn request_that_is_answered_at_the_third_try_succeeds() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_silence(2);
    transport.push_block(Link::Cable, READ_INFO, &CABLE_INFO);

    let battery = keyboard.battery();

    assert!(battery.is_ok());
    assert_eq!(events(&mut keyboard, &transport).unwrap(), []);
}

#[test]
fn replies_that_wait_before_a_request_are_thrown_away_but_statuses_are_kept() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push(&replies(Link::Cable, READ_SETTINGS, &settings(9, 2))[0]);
    transport.push(&AWAKE);
    transport.push(&replies(Link::Cable, READ_SETTINGS, &settings(8, 2))[0]);
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));

    let setting = keyboard.read(SettingKind::Sleep).unwrap();

    assert_eq!(setting, Some(sleep_after(3).unwrap()));
    assert_eq!(
        events(&mut keyboard, &transport).unwrap(),
        [DeviceEvent::Connected]
    );
}

#[test]
fn old_reply_before_the_read_back_is_not_compared() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));
    transport.push_block(Link::Cable, WRITE_SETTINGS, &settings(5, 2));
    // Another program read the settings just before the write.
    transport.push(&replies(Link::Cable, READ_SETTINGS, &settings(3, 2))[0]);
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(5, 2));

    let result = keyboard.apply(sleep_after(5).unwrap());

    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn sleep_time_is_written_as_a_whole_block_and_read_back() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_block(Link::Receiver, READ_SETTINGS, &settings(3, 2));
    transport.push_block(Link::Receiver, WRITE_SETTINGS, &settings(5, 2));
    transport.push_block(Link::Receiver, READ_SETTINGS, &settings(5, 2));

    keyboard.apply(sleep_after(5).unwrap()).unwrap();

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Settings,
    // receiver
    let written = [
        &[
            0x00, 0xAA, 0x21, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x02,
        ][..],
        &[0x00, 0xAA, 0x21, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00],
        &[0x00, 0xAA, 0x21, 0x08, 0x30, 0x00, 0x00, 0x01, 0x00],
    ]
    .map(|start| {
        let mut report = start.to_vec();
        report.resize(33, 0);
        report
    });
    assert_eq!(transport.writes(WRITE_SETTINGS), written);
    let commands: Vec<_> = transport.requests().iter().map(|&(it, _)| it).collect();
    assert_eq!(
        commands,
        [0x11, 0x11, 0x11, 0x21, 0x21, 0x21, 0x11, 0x11, 0x11]
    );
}

#[test]
fn status_between_two_packets_of_a_write_is_kept_for_poll_event() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_block(Link::Receiver, READ_SETTINGS, &settings(3, 2));
    let answers = replies(Link::Receiver, WRITE_SETTINGS, &settings(5, 2));
    transport.push_timeout();
    transport.push(&answers[0]);
    transport.push_timeout();
    transport.push(&[0x01, 0x00, 0x00, 0x04]); // a key report
    transport.push(&AWAKE);
    transport.push(&answers[1]);
    transport.push_timeout();
    transport.push(&answers[2]);
    transport.push_block(Link::Receiver, READ_SETTINGS, &settings(5, 2));

    keyboard.apply(sleep_after(5).unwrap()).unwrap();

    assert_eq!(transport.writes(WRITE_SETTINGS).len(), 3);
    assert_eq!(
        events(&mut keyboard, &transport).unwrap(),
        [DeviceEvent::Connected]
    );
}

#[test]
fn sleep_time_keeps_bytes_that_changed_since_the_last_read() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));
    keyboard.read(SettingKind::Sleep).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 4));
    transport.push_block(Link::Cable, WRITE_SETTINGS, &settings(5, 4));
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(5, 4));

    keyboard.apply(sleep_after(5).unwrap()).unwrap();

    let writes = transport.writes(WRITE_SETTINGS);
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0][9..], settings(5, 4));
}

#[test]
fn sleep_time_that_is_already_set_writes_nothing() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(5, 2));

    keyboard.apply(sleep_after(5).unwrap()).unwrap();

    assert_eq!(transport.requests(), [(READ_SETTINGS, 0)]);
}

#[test]
fn keyboard_that_falls_asleep_before_the_write_gets_no_write_packet() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_silence(3);

    let result = keyboard.apply(sleep_after(5).unwrap());

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(transport.requests(), [(READ_SETTINGS, 0); 3]);
}

#[test]
fn write_that_breaks_off_is_sent_whole_once_more_then_fails() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    for _ in 0..2 {
        transport.push_block(Link::Receiver, READ_SETTINGS, &settings(3, 2));
        transport.push_timeout();
        transport.push(&replies(Link::Receiver, WRITE_SETTINGS, &settings(5, 2))[0]);
        transport.push_silence(3);
    }

    let result = keyboard.apply(sleep_after(5).unwrap());

    assert!(matches!(result, Err(Error::Timeout)));
    let offsets: Vec<_> = transport
        .writes(WRITE_SETTINGS)
        .iter()
        .map(|report| report[4])
        .collect();
    assert_eq!(offsets, [0, 24, 24, 24, 0, 24, 24, 24]);
}

#[test]
fn write_that_is_sent_again_keeps_a_byte_that_changed_meanwhile() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));
    transport.push_silence(3);
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 4));
    transport.push_block(Link::Cable, WRITE_SETTINGS, &settings(5, 4));
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(5, 4));

    keyboard.apply(sleep_after(5).unwrap()).unwrap();

    let writes = transport.writes(WRITE_SETTINGS);
    assert_eq!(writes.len(), 4);
    assert_eq!(writes[2][9..], settings(5, 2));
    assert_eq!(writes[3][9..], settings(5, 4));
}

#[test]
fn settings_that_read_as_wanted_after_a_write_that_broke_off_are_written_whole_again() {
    // The last packet gets no answer: it may be the one that did not arrive.
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let wanted = settings(5, 2);
    transport.push_block(Link::Receiver, READ_SETTINGS, &settings(3, 2));
    for reply in &replies(Link::Receiver, WRITE_SETTINGS, &wanted)[..2] {
        transport.push_timeout();
        transport.push(reply);
    }
    transport.push_silence(3);
    transport.push_block(Link::Receiver, READ_SETTINGS, &wanted);
    transport.push_block(Link::Receiver, WRITE_SETTINGS, &wanted);
    transport.push_block(Link::Receiver, READ_SETTINGS, &wanted);

    keyboard.apply(sleep_after(5).unwrap()).unwrap();

    let writes = transport.writes(WRITE_SETTINGS);
    let offsets: Vec<_> = writes.iter().map(|report| report[4]).collect();
    assert_eq!(offsets, [0, 24, 48, 48, 48, 0, 24, 48]);
    assert_eq!(events(&mut keyboard, &transport).unwrap(), []);
}

#[test]
fn write_that_breaks_off_is_not_sent_again_to_a_silent_keyboard() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));
    transport.push_silence(6);

    let result = keyboard.apply(sleep_after(5).unwrap());

    assert!(matches!(result, Err(Error::Timeout)));
    let commands: Vec<_> = transport.requests().iter().map(|&(it, _)| it).collect();
    assert_eq!(commands, [0x11, 0x21, 0x21, 0x21, 0x11, 0x11, 0x11]);
}

#[test]
fn read_back_that_differs_is_a_protocol_error() {
    // In the sleep time, and in a byte that nobody asked to change.
    for stored in [settings(4, 2), settings(5, 4)] {
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));
        transport.push_block(Link::Cable, WRITE_SETTINGS, &settings(5, 2));
        transport.push_block(Link::Cable, READ_SETTINGS, &stored);

        let result = keyboard.apply(sleep_after(5).unwrap());

        assert!(matches!(result, Err(Error::Protocol { .. })));
        assert_eq!(transport.writes(WRITE_SETTINGS).len(), 1);
    }
}

/// After a write that broke off the keyboard can confirm the next one and not keep it.
#[test]
fn write_that_reads_back_as_before_is_sent_once_more() {
    for (last, is_kept) in [(settings(5, 2), true), (settings(3, 2), false)] {
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        for stored in [settings(3, 2), last] {
            transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));
            transport.push_block(Link::Cable, WRITE_SETTINGS, &settings(5, 2));
            transport.push_block(Link::Cable, READ_SETTINGS, &stored);
        }

        let result = keyboard.apply(sleep_after(5).unwrap());

        assert_eq!(result.is_ok(), is_kept, "{result:?}");
        assert_eq!(transport.writes(WRITE_SETTINGS).len(), 2);
    }
}

#[test]
fn light_is_read_on_both_links() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        transport.push_block(link, READ_LIGHTING, &WAVE);

        let setting = keyboard.read(SettingKind::StoredLight).unwrap();

        assert_eq!(setting, Some(light("on wave 100 3 right rainbow").unwrap()));
        assert_eq!(transport.requests(), [(READ_LIGHTING, 0)]);
    }
}

#[test]
fn light_is_written_as_a_whole_block_and_read_back() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_block(Link::Receiver, READ_LIGHTING, &WAVE);
    transport.push_block(Link::Receiver, WRITE_LIGHTING, &RED_WRITTEN);
    transport.push_block(Link::Receiver, READ_LIGHTING, &RED_READ);

    // The color that is read back is a wrong one, which is no error.
    keyboard
        .apply(light("on static 100 3 - ff0000").unwrap())
        .unwrap();

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing the
    // light, receiver
    let mut report = vec![0x00, 0xAA, 0x23, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00];
    report.extend(RED_WRITTEN);
    report.resize(33, 0);
    assert_eq!(transport.writes(WRITE_LIGHTING), [report]);
    let commands: Vec<_> = transport.requests().iter().map(|&(it, _)| it).collect();
    assert_eq!(commands, [READ_LIGHTING, WRITE_LIGHTING, READ_LIGHTING]);
}

#[test]
fn light_that_is_already_set_writes_nothing() {
    let off = lighting(0x15, 1, 5, 3);
    for (stored, text) in [
        (WAVE, "on wave 100 3 right rainbow"),
        (off, "off - 100 3 - rainbow"),
        (off, "off wave 25 1 left rainbow"),
        (lighting(0x14, 1, 5, 3), "on key_colors 100 3 - unknown"),
    ] {
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        transport.push_block(Link::Cable, READ_LIGHTING, &stored);

        keyboard.apply(light(text).unwrap()).unwrap();

        assert_eq!(transport.requests(), [(READ_LIGHTING, 0)], "{text}");
    }
}

#[test]
fn light_in_one_color_is_always_written_because_the_color_is_not_told() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_LIGHTING, &RED_READ);
    transport.push_block(Link::Cable, WRITE_LIGHTING, &RED_WRITTEN);
    transport.push_block(Link::Cable, READ_LIGHTING, &RED_READ);

    keyboard
        .apply(light("on static 100 3 - ff0000").unwrap())
        .unwrap();

    assert_eq!(transport.writes(WRITE_LIGHTING).len(), 1);
}

#[test]
fn color_that_was_not_kept_is_sent_once_more() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    let mut green = RED_READ;
    green[1..4].copy_from_slice(&[0x00, 0xFF, 0x00]);
    for stored in [green, RED_READ] {
        transport.push_block(Link::Cable, READ_LIGHTING, &green);
        transport.push_block(Link::Cable, WRITE_LIGHTING, &RED_WRITTEN);
        // It still tells the color that was chosen with Fn, then none.
        transport.push_block(Link::Cable, READ_LIGHTING, &stored);
    }

    keyboard
        .apply(light("on static 100 3 - ff0000").unwrap())
        .unwrap();

    assert_eq!(transport.writes(WRITE_LIGHTING).len(), 2);
}

#[test]
fn keyboard_that_falls_asleep_before_the_light_is_written_is_a_timeout() {
    let (mut asleep, before_read) = connected(Link::Receiver).unwrap();
    before_read.push_silence(3);
    let (mut dozing, before_write) = connected(Link::Receiver).unwrap();
    before_write.push_block(Link::Receiver, READ_LIGHTING, &WAVE);
    before_write.push(&GONE);
    before_write.push_timeout();
    let off = light("off wave 100 3 right rainbow").unwrap();

    let results = [asleep.apply(off), dozing.apply(off)];

    for result in results {
        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
    }
    assert_eq!(before_read.writes(WRITE_LIGHTING).len(), 0);
    // It was reported as gone, so nothing was sent.
    assert_eq!(before_write.requests(), [(READ_LIGHTING, 0)]);
}

#[test]
fn light_without_a_reply_is_written_once_more() {
    let slow = lighting(0x0B, 1, 5, 1);
    let written = written_form(slow, 0x0B, [0xFF; 3]);
    // Whether the first write was taken or not.
    for stored in [WAVE, slow] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
        transport.push_block(Link::Receiver, READ_LIGHTING, &WAVE);
        transport.push_silence(3);
        transport.push_block(Link::Receiver, READ_LIGHTING, &stored);
        transport.push_block(Link::Receiver, WRITE_LIGHTING, &written);
        transport.push_block(Link::Receiver, READ_LIGHTING, &slow);

        keyboard
            .apply(light("on wave 100 1 right rainbow").unwrap())
            .unwrap();

        let writes = transport.writes(WRITE_LIGHTING);
        assert_eq!(writes.len(), 4);
        assert!(writes.iter().all(|report| report[9..25] == written));
    }
}

#[test]
fn light_that_is_read_back_differently_is_a_protocol_error() {
    // An effect with a speed, a direction and a color.
    let tilt = lighting(0x12, 0, 5, 3);
    let written = written_form(tilt, 0x12, [0xFF, 0x00, 0x00]);
    for (offset, byte) in [(0, 0x0B), (8, 1), (9, 4), (10, 2), (11, 1)] {
        let mut stored = tilt;
        stored[offset] = byte;
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        transport.push_block(Link::Cable, READ_LIGHTING, &WAVE);
        transport.push_block(Link::Cable, WRITE_LIGHTING, &written);
        transport.push_block(Link::Cable, READ_LIGHTING, &stored);

        let result = keyboard.apply(light("on tilt 100 3 right ff0000").unwrap());

        assert!(matches!(result, Err(Error::Protocol { .. })), "{offset}");
        assert_eq!(transport.writes(WRITE_LIGHTING).len(), 1);
    }
}

#[test]
fn light_whose_missing_options_are_read_back_differently_is_taken() {
    for (text, mode, stored) in [
        ("on static 100 3 - ff0000", 0x01, lighting(0x01, 0, 5, 0)),
        (
            "on key_colors 100 3 - ff0000",
            0x80,
            lighting(0x14, 1, 5, 1),
        ),
        ("off - 100 3 - ff0000", 0x00, lighting(0x15, 1, 0, 0)),
    ] {
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        let written = written_form(RED_READ, mode, [0xFF, 0x00, 0x00]);
        transport.push_block(Link::Cable, READ_LIGHTING, &WAVE);
        transport.push_block(Link::Cable, WRITE_LIGHTING, &written);
        transport.push_block(Link::Cable, READ_LIGHTING, &stored);

        let result = keyboard.apply(light(text).unwrap());

        assert!(result.is_ok(), "{text}: {result:?}");
        assert_eq!(transport.writes(WRITE_LIGHTING).len(), 1);
    }
}

#[test]
fn light_that_the_keyboard_does_not_take_is_not_written() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_LIGHTING, &RED_READ);

    let result = keyboard.apply(light("on static 60 3 - unknown").unwrap());

    assert!(matches!(result, Err(Error::InvalidValue { .. })));
    assert_eq!(transport.writes(WRITE_LIGHTING).len(), 0);
}

#[test]
fn request_ends_at_once_when_the_keyboard_is_reported_gone() {
    // Before the request nothing is sent at all.
    for status in [&GONE, &MOVED] {
        for (is_sent, requests) in [(false, &[][..]), (true, &[(READ_INFO, 0)])] {
            let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
            if is_sent {
                transport.push_timeout();
            }
            transport.push(status);
            transport.push_timeout();

            let result = keyboard.battery();

            assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
            assert_eq!(transport.requests(), requests);
            assert_eq!(transport.timeouts.borrow().last(), Some(&Duration::ZERO));
            assert_eq!(
                events(&mut keyboard, &transport).unwrap(),
                [DeviceEvent::Disconnected]
            );
        }
    }
}

#[test]
fn write_ends_at_once_when_the_keyboard_is_reported_gone() {
    for status in [&GONE, &MOVED] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
        transport.push_block(Link::Receiver, READ_SETTINGS, &settings(3, 2));
        transport.push_timeout();
        transport.push(&replies(Link::Receiver, WRITE_SETTINGS, &settings(5, 2))[0]);
        transport.push_timeout();
        transport.push(status);
        transport.push_timeout();

        let result = keyboard.apply(sleep_after(5).unwrap());

        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
        assert_eq!(
            transport.requests()[3..],
            [(WRITE_SETTINGS, 0), (WRITE_SETTINGS, 24)]
        );
    }
}

#[test]
fn request_goes_on_when_the_keyboard_is_back_after_it_was_gone() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_timeout();
    transport.push(&GONE);
    transport.push(&AWAKE);
    transport.push_timeout();
    transport.push_block(Link::Cable, READ_INFO, &CABLE_INFO);

    let battery = keyboard.battery();

    assert!(battery.is_ok(), "{battery:?}");
    assert_eq!(transport.requests(), [(READ_INFO, 0); 2]);
}

#[test]
fn waking_after_an_unreported_sleep_reports_connected() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&AWAKE);
    transport.push(&AWAKE);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(events, [DeviceEvent::Connected; 2]);
}

#[test]
fn falling_asleep_reports_disconnected_once() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&GONE);
    transport.push(&GONE);
    transport.push(&AWAKE);
    transport.push(&GONE);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(
        events,
        [
            DeviceEvent::Disconnected,
            DeviceEvent::Connected,
            DeviceEvent::Disconnected
        ]
    );
}

#[test]
fn poll_event_never_sends() {
    for (mut keyboard, transport) in [connected(Link::Receiver).unwrap(), waiting().unwrap()] {
        for report in [AWAKE, GONE, MOVED, AWAKE] {
            transport.push(&report);
        }

        let events = events(&mut keyboard, &transport).unwrap();

        assert_eq!(events.last(), Some(&DeviceEvent::Connected));
        assert_eq!(transport.requests(), []);
    }
}

#[test]
fn poll_event_with_a_zero_timeout_never_waits() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&replies(Link::Receiver, READ_SETTINGS, &settings(3, 2))[0]);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(events, []);
    assert_eq!(*transport.timeouts.borrow(), [Duration::ZERO; 2]);
}

#[test]
fn poll_event_waits_until_one_deadline() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&replies(Link::Receiver, READ_SETTINGS, &settings(3, 2))[0]);
    transport.push(&AWAKE);
    transport.push_timeout();
    let timeout = Duration::from_secs(60);

    let first = keyboard.poll_event(timeout).unwrap();
    let waits = transport.timeouts.take();
    let second = keyboard.poll_event(timeout).unwrap();

    assert_eq!(first, Some(DeviceEvent::Connected));
    assert_eq!(second, None);
    assert_eq!(waits.len(), 2);
    assert!(waits[0] <= timeout && waits[1] < waits[0], "{waits:?}");
    assert!(waits[1] > Duration::from_secs(30), "{waits:?}");
}

#[test]
fn poll_event_stops_in_a_stream_of_replies_and_keeps_the_status_after_it() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let reply = &replies(Link::Receiver, READ_SETTINGS, &settings(3, 2))[0];
    for _ in 0..100 {
        transport.push(reply);
    }
    transport.push(&MOVED);

    let events = events(&mut keyboard, &transport).unwrap();

    // The first one keeps the caller coming back for the rest.
    assert_eq!(
        events,
        [DeviceEvent::OtherProgram, DeviceEvent::Disconnected]
    );
}

#[test]
fn waiting_keyboard_sends_nothing_and_stays_waiting() {
    let (mut keyboard, transport) = waiting().unwrap();
    transport.push(&AWAKE);

    let events = events(&mut keyboard, &transport).unwrap();
    let capabilities = keyboard.capabilities().unwrap();
    let battery = keyboard.battery();
    let read = keyboard.read(SettingKind::Sleep);
    let applied = keyboard.apply(sleep_after(5).unwrap());

    assert_eq!(events, [DeviceEvent::Connected]);
    assert!(capabilities.battery);
    assert!(matches!(battery, Err(Error::Timeout)));
    assert!(matches!(read, Err(Error::Timeout)));
    assert!(matches!(applied, Err(Error::Timeout)));
    assert!(keyboard.is_waiting());
    assert_eq!(transport.requests(), []);
}

#[test]
fn late_reply_seen_by_poll_event_is_thrown_away() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push(&replies(Link::Cable, READ_SETTINGS, &settings(9, 2))[0]);

    let events = events(&mut keyboard, &transport).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));
    let setting = keyboard.read(SettingKind::Sleep).unwrap();

    assert_eq!(events, []);
    assert_eq!(setting, Some(sleep_after(3).unwrap()));
}

#[test]
fn silent_keyboard_is_asked_whether_it_is_awake_without_waiting() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&GONE);
    assert_eq!(
        events(&mut keyboard, &transport).unwrap(),
        [DeviceEvent::Disconnected]
    );
    transport.requests();

    keyboard.ask_if_awake().unwrap();
    keyboard.ask_if_awake().unwrap();
    assert_eq!(transport.requests(), [(READ_INFO, 0); 2]);
    assert_eq!(events(&mut keyboard, &transport).unwrap(), []);

    for _ in 0..2 {
        transport.push(&replies(Link::Receiver, READ_INFO, &RECEIVER_INFO)[0]);
    }
    let heard = events(&mut keyboard, &transport).unwrap();
    assert_eq!(heard, [DeviceEvent::Heard]);
}

#[test]
fn only_the_answer_to_the_question_tells_that_a_keyboard_is_awake_again() {
    let other = &replies(Link::Receiver, READ_SETTINGS, &settings(3, 2))[0];
    let answer = &replies(Link::Receiver, READ_INFO, &RECEIVER_INFO)[0];
    // After the first, any reply was reported already; after the second, none counts.
    for is_moved in [false, true] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
        transport.push(if is_moved { &MOVED } else { &GONE });
        transport.push(other);
        events(&mut keyboard, &transport).unwrap();

        keyboard.ask_if_awake().unwrap();
        transport.push(other);
        assert_eq!(events(&mut keyboard, &transport).unwrap(), []);
        transport.push(answer);

        let heard = events(&mut keyboard, &transport).unwrap();
        assert_eq!(heard, [DeviceEvent::Heard], "{is_moved}");
    }
}

#[test]
fn moving_the_switch_reports_disconnected_once() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&MOVED);
    transport.push(&GONE);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(events, [DeviceEvent::Disconnected]);
}

#[test]
fn moving_the_switch_with_the_reports_swapped_reports_disconnected_twice() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&GONE);
    transport.push(&MOVED);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(events, [DeviceEvent::Disconnected; 2]);
}

#[test]
fn moving_the_switch_after_a_timeout_reports_disconnected_again() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_silence(3);
    keyboard.battery().unwrap_err();
    let after_timeout = events(&mut keyboard, &transport).unwrap();
    transport.push(&MOVED);
    transport.push(&GONE);

    let after_moving = events(&mut keyboard, &transport).unwrap();

    assert_eq!(after_timeout, [DeviceEvent::Disconnected]);
    assert_eq!(after_moving, [DeviceEvent::Disconnected]);
}

#[test]
fn moving_the_switch_during_the_tries_of_a_request_reports_disconnected_once() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_timeout();
    transport.push(&MOVED);
    transport.push(&GONE);
    transport.push_timeout();

    let result = keyboard.battery();

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(
        events(&mut keyboard, &transport).unwrap(),
        [DeviceEvent::Disconnected]
    );
}

#[test]
fn waking_during_the_tries_of_a_request_is_not_followed_by_a_disconnected() {
    // Before the first request, while it waits, and between two tries.
    for reports in [
        [&[&AWAKE[..]][..], &[], &[]],
        [&[], &[&AWAKE], &[]],
        [&[], &[], &[&AWAKE]],
    ] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
        for reports in reports {
            for report in reports {
                transport.push(report);
            }
            transport.push_timeout();
        }
        transport.push_timeout();
        transport.push_silence(1);

        let result = keyboard.battery();

        assert!(matches!(result, Err(Error::Timeout)));
        assert_eq!(
            events(&mut keyboard, &transport).unwrap(),
            [DeviceEvent::Connected]
        );
    }
}

#[test]
fn a_request_without_an_answer_on_a_connected_keyboard_reports_it_as_gone() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_silence(3);

    let result = keyboard.battery();

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(
        events(&mut keyboard, &transport).unwrap(),
        [DeviceEvent::Disconnected]
    );
}

#[test]
fn a_request_without_an_answer_that_succeeds_later_reports_nothing() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_silence(3);
    transport.push_block(Link::Receiver, READ_INFO, &RECEIVER_INFO);

    let first = keyboard.battery();
    let second = keyboard.battery();

    assert!(matches!(first, Err(Error::Timeout)));
    assert!(second.is_ok());
    assert_eq!(events(&mut keyboard, &transport).unwrap(), []);
}

#[test]
fn try_battery_sends_one_request_and_reports_nothing_without_an_answer() {
    for (link, info) in [
        (Link::Receiver, &RECEIVER_INFO[..]),
        (Link::Cable, &CABLE_INFO),
    ] {
        let (mut keyboard, transport) = connected(link).unwrap();
        transport.push_silence(1);

        let missed = keyboard.try_battery();

        assert!(matches!(missed, Err(Error::Timeout)));
        assert_eq!(transport.requests(), [(READ_INFO, 0)]);
        assert_eq!(events(&mut keyboard, &transport).unwrap(), []);
        transport.push_block(link, READ_INFO, info);
        assert!(keyboard.try_battery().unwrap().is_some());
        assert_eq!(transport.requests(), [(READ_INFO, 0); 2]);
        assert!(keyboard.ask_schedule().is_some());
    }
}

#[test]
fn reply_after_a_missed_request_reports_once_that_the_keyboard_is_awake() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        transport.push_silence(1);
        keyboard.try_battery().unwrap_err();
        // Another program may read all the time.
        for _ in 0..10 {
            transport.push(&replies(link, READ_SETTINGS, &settings(3, 2))[0]);
        }

        let events = events(&mut keyboard, &transport).unwrap();

        assert_eq!(events, [DeviceEvent::Heard]);
    }
}

#[test]
fn silent_keyboard_that_only_answers_others_is_reported_awake_once_until_it_answers() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let reply = &replies(Link::Receiver, READ_SETTINGS, &settings(3, 2))[0];
    let mut reported = Vec::new();
    for _ in 0..2 {
        transport.push_silence(3);
        keyboard.battery().unwrap_err();
        transport.push(reply);
        reported.push(events(&mut keyboard, &transport).unwrap());
    }
    transport.push_block(Link::Receiver, READ_INFO, &RECEIVER_INFO);
    keyboard.battery().unwrap();
    transport.push_silence(1);
    keyboard.try_battery().unwrap_err();
    transport.push(reply);
    reported.push(events(&mut keyboard, &transport).unwrap());

    assert_eq!(
        reported,
        [
            &[DeviceEvent::Disconnected, DeviceEvent::Heard][..],
            &[DeviceEvent::Disconnected],
            &[DeviceEvent::Heard],
        ]
    );
}

#[test]
fn reply_to_an_old_request_before_the_next_one_reports_that_the_keyboard_is_awake() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_silence(1);
    keyboard.try_battery().unwrap_err();
    transport.push(&replies(Link::Receiver, READ_INFO, &RECEIVER_INFO)[0]);
    transport.push_silence(3);

    keyboard.battery().unwrap_err();

    let events = events(&mut keyboard, &transport).unwrap();
    assert_eq!(events, [DeviceEvent::Heard]);
}

#[test]
fn reply_after_falling_asleep_reports_awake_but_not_after_moving_the_switch() {
    let reply = &replies(Link::Receiver, READ_SETTINGS, &settings(3, 2))[0];
    for (status, expected) in [
        (GONE, &[DeviceEvent::Disconnected, DeviceEvent::Heard][..]),
        // The two collections have no common order, so the reply may be older.
        (MOVED, &[DeviceEvent::Disconnected]),
    ] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
        transport.push(&status);
        transport.push(reply);

        let events = events(&mut keyboard, &transport).unwrap();

        assert_eq!(events, expected);
    }
}

#[test]
fn reply_to_another_program_reports_that_the_waiting_keyboard_is_awake() {
    let (mut keyboard, transport) = waiting().unwrap();
    transport.push(&replies(Link::Receiver, READ_SETTINGS, &settings(3, 2))[0]);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(events, [DeviceEvent::Heard]);
}

#[test]
fn battery_is_asked_for_more_often_the_more_of_it_is_seen() {
    let (keyboard, _transport) = connected(Link::Receiver).unwrap();

    let schedule = keyboard.ask_schedule().unwrap();

    assert_eq!(schedule.hidden, Duration::from_mins(1));
    assert_eq!(schedule.window, Duration::from_secs(20));
    assert_eq!(schedule.page, Duration::from_secs(5));
}

#[test]
fn a_request_without_an_answer_on_the_cable_reports_nothing() {
    // No report would ever say that it is back.
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_silence(3);

    let result = keyboard.battery();

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(events(&mut keyboard, &transport).unwrap(), []);
}

#[test]
fn backup_holds_all_five_blocks() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        for (command, contents) in READ_BACKUP.into_iter().zip(stored_blocks()) {
            push_long_block(&transport, link, command, &contents);
        }

        let text = keyboard.backup().unwrap().unwrap();

        let lines: Vec<_> = text.lines().collect();
        assert_eq!(
            lines,
            [
                "mygearpanel-keyboard-backup 1 0c45:80cc".to_owned(),
                format!("settings {}", "03".repeat(56)),
                format!("lighting {}", "fd".repeat(16)),
                format!("keys {}", "0a".repeat(512)),
                format!("fn-keys {}", "b0".repeat(512)),
                format!("key-colors {}", "5c".repeat(512)),
                "end".to_owned(),
            ]
        );
        assert!(is_whole_backup(text.as_bytes(), keyboard.info()));
        assert!(keyboard.has_backup());
        // Only these are read, so not the device info, and nothing is written.
        let mut commands: Vec<_> = transport.requests().iter().map(|&(id, _)| id).collect();
        commands.dedup();
        assert_eq!(commands, READ_BACKUP);
    }
}

#[test]
fn backup_of_a_keyboard_that_falls_silent_is_a_timeout_and_reads_no_further() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let [settings, lighting, ..] = stored_blocks();
    push_long_block(&transport, Link::Receiver, READ_BACKUP[0], &settings);
    push_long_block(&transport, Link::Receiver, READ_BACKUP[1], &lighting);
    transport.push_silence(3);

    let result = keyboard.backup();

    assert!(matches!(result, Err(Error::Timeout)));
    let requests = transport.requests();
    assert_eq!(requests.len(), 7);
    assert_eq!(requests[4..], [(READ_BACKUP[2], 0); 3]);
}

#[test]
fn backup_of_a_waiting_keyboard_sends_nothing() {
    let (mut keyboard, transport) = waiting().unwrap();

    let result = keyboard.backup();

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(transport.requests(), []);
}

#[test]
fn key_colors_are_read_for_every_part_on_both_links() {
    for (link, request_count) in [(Link::Receiver, 22), (Link::Cable, 10)] {
        let (mut keyboard, transport) = connected(link).unwrap();
        let table = key_color_table(&COLOR_RECORDS);
        push_long_block(&transport, link, READ_KEY_COLORS, &table);

        let colors = keyboard.key_colors().unwrap();

        let expected = ALU104_LAYOUT.parts().map(|part| match part.id {
            ESC => (ESC, GREEN),
            W => (W, RED),
            SPACE => (SPACE, BLUE),
            other => (other, BLACK),
        });
        assert_eq!(colors, expected.collect());
        assert_eq!(transport.requests().len(), request_count);
    }
}

#[test]
fn table_that_never_held_key_colors_is_read_as_dark() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    let table = table_without_colors();
    push_long_block(&transport, Link::Cable, READ_KEY_COLORS, &table);

    let colors = keyboard.key_colors().unwrap();

    let dark = ALU104_LAYOUT.parts().map(|part| (part.id, BLACK));
    assert_eq!(colors, dark.collect());
}

#[test]
fn key_colors_change_only_the_parts_asked_for() {
    // Position 97 is a key of another keyboard, and its color stays too.
    let [esc, _, space] = COLOR_RECORDS;
    let others = [esc, space, [97, 1, 2, 3]];
    let (colors, records) = wasd(RED);
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        let current = key_color_table(&[&others[..], &[[34, 0, 0, 9]]].concat());
        let wanted = key_color_table(&[&others[..], &records].concat());
        push_long_block(&transport, link, READ_KEY_COLORS, &current);
        push_long_block(&transport, link, WRITE_KEY_COLORS, &wanted);
        push_long_block(&transport, link, READ_KEY_COLORS, &wanted);

        keyboard.change_key_colors(&colors).unwrap();

        assert_eq!(written_key_colors(&transport), wanted);
        // The light that shows them is a change of its own.
        assert_eq!(transport.writes(WRITE_LIGHTING).len(), 0);
    }
}

#[test]
fn key_colors_make_a_table_that_never_held_any_whole() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let (colors, records) = wasd(BLUE);
    let wanted = key_color_table(&records);
    let current = table_without_colors();
    push_long_block(&transport, Link::Receiver, READ_KEY_COLORS, &current);
    push_long_block(&transport, Link::Receiver, WRITE_KEY_COLORS, &wanted);
    push_long_block(&transport, Link::Receiver, READ_KEY_COLORS, &wanted);

    keyboard.change_key_colors(&colors).unwrap();

    assert_eq!(written_key_colors(&transport), wanted);
}

#[test]
fn key_colors_that_are_already_stored_write_nothing() {
    for color in [RED, BLACK] {
        let (colors, records) = wasd(color);
        let table = key_color_table(&records);
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        push_long_block(&transport, Link::Cable, READ_KEY_COLORS, &table);

        keyboard.change_key_colors(&colors).unwrap();

        assert_eq!(transport.requests().len(), 10);
        assert_eq!(transport.writes(WRITE_KEY_COLORS).len(), 0);
    }
}

#[test]
fn black_for_a_key_whose_record_holds_no_color_is_written() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    let colors = KeyColors::from_iter([(ESC, BLACK)]);
    let (current, wanted) = (table_without_colors(), key_color_table(&[]));
    push_long_block(&transport, Link::Cable, READ_KEY_COLORS, &current);
    push_long_block(&transport, Link::Cable, WRITE_KEY_COLORS, &wanted);
    push_long_block(&transport, Link::Cable, READ_KEY_COLORS, &wanted);

    keyboard.change_key_colors(&colors).unwrap();

    assert_eq!(written_key_colors(&transport), wanted);
    // Read, written and read back.
    assert_eq!(transport.requests().len(), 30);
}

#[test]
fn key_colors_that_are_read_back_differently_are_a_protocol_error() {
    // In a key that was asked for, in another one, and in a record without a key.
    let (colors, records) = wasd(RED);
    for (differing, difference) in [
        ([34, 0xFF, 0, 1], "0x01 instead of 0x00 at offset 139"),
        ([0, 1, 0, 0], "0x01 instead of 0x00 at offset 1"),
        ([127, 1, 0, 0], "0x01 instead of 0x00 at offset 509"),
    ] {
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        let wanted = key_color_table(&records);
        let stored = key_color_table(&[&records[..], &[differing]].concat());
        push_long_block(
            &transport,
            Link::Cable,
            READ_KEY_COLORS,
            &key_color_table(&[]),
        );
        push_long_block(&transport, Link::Cable, WRITE_KEY_COLORS, &wanted);
        push_long_block(&transport, Link::Cable, READ_KEY_COLORS, &stored);

        let result = keyboard.change_key_colors(&colors);

        let Err(Error::Protocol { message }) = result else {
            panic!("unexpected result: {result:?}");
        };
        let expected = format!("block KeyColors has {difference} after a write");
        assert_eq!(message, expected);
        assert_eq!(written_key_colors(&transport), wanted);
    }
}

#[test]
fn key_colors_that_break_off_after_the_asked_keys_are_written_whole_once_more() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    let (colors, records) = wasd(RED);
    let wanted = key_color_table(&records);
    let current = table_without_colors();
    // Ten packets with W, A, S and D arrive, the others do not.
    let (taken, _) = wanted.split_at(240);
    let mixed = [taken, &current[240..]].concat();
    push_long_block(&transport, Link::Receiver, READ_KEY_COLORS, &current);
    push_long_block(&transport, Link::Receiver, WRITE_KEY_COLORS, taken);
    transport.push_silence(3);
    push_long_block(&transport, Link::Receiver, READ_KEY_COLORS, &mixed);
    push_long_block(&transport, Link::Receiver, WRITE_KEY_COLORS, &wanted);
    push_long_block(&transport, Link::Receiver, READ_KEY_COLORS, &wanted);

    keyboard.change_key_colors(&colors).unwrap();

    let written = written_key_colors(&transport);
    assert_eq!(transport.writes(WRITE_KEY_COLORS).len(), 10 + 3 + 22);
    assert_eq!(written[written.len() - 512..], wanted);
}

#[test]
fn key_colors_that_read_as_wanted_after_a_write_that_broke_off_are_written_whole_again() {
    // The packets with W, A, S and D arrive. A later one does not, but what it would
    // write is in the table already.
    for (link, taken_len, taken_count, packet_count) in
        [(Link::Receiver, 240, 10, 22), (Link::Cable, 504, 9, 10)]
    {
        let (mut keyboard, transport) = connected(link).unwrap();
        let (colors, records) = wasd(RED);
        let (current, wanted) = (key_color_table(&[]), key_color_table(&records));
        push_long_block(&transport, link, READ_KEY_COLORS, &current);
        push_long_block(&transport, link, WRITE_KEY_COLORS, &wanted[..taken_len]);
        transport.push_silence(3);
        push_long_block(&transport, link, READ_KEY_COLORS, &wanted);
        push_long_block(&transport, link, WRITE_KEY_COLORS, &wanted);
        push_long_block(&transport, link, READ_KEY_COLORS, &wanted);

        keyboard.change_key_colors(&colors).unwrap();

        let write_count = transport.writes(WRITE_KEY_COLORS).len();
        assert_eq!(write_count, taken_count + 3 + packet_count);
        let written = written_key_colors(&transport);
        assert_eq!(written[written.len() - 512..], wanted);
    }
}

#[test]
fn key_colors_of_a_part_the_keyboard_does_not_have_send_nothing() {
    // No usage, and the right Windows key, which its table of keys names.
    for part in [PartId(0x00), PartId(0xE7)] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
        let colors = KeyColors::from_iter([(ESC, RED), (part, RED)]);

        let result = keyboard.change_key_colors(&colors);

        assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
        assert_eq!(transport.requests(), []);
    }
}

#[test]
fn key_colors_of_a_keyboard_that_sleeps_are_a_timeout_and_write_nothing() {
    let (colors, _) = wasd(RED);
    let (mut waiting, unasked) = waiting().unwrap();
    let (mut silent, asked) = connected(Link::Receiver).unwrap();
    asked.push_silence(3);

    let results = [
        waiting.key_colors().map(|_| ()),
        waiting.change_key_colors(&colors),
        silent.change_key_colors(&colors),
    ];

    for result in results {
        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
    }
    assert_eq!(unasked.requests(), []);
    assert_eq!(asked.requests(), [(READ_KEY_COLORS, 0); 3]);
}

#[test]
fn debounce_level_is_read_on_both_links() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        transport.push_block(link, READ_SETTINGS, &settings(3, 2));

        let setting = keyboard.read(SettingKind::Debounce).unwrap();

        assert_eq!(setting, Some(debounce(2).unwrap()));
    }
}

#[test]
fn debounce_level_that_is_not_known_is_read_as_none() {
    for level in [0, 6, 0xFF] {
        let (mut keyboard, transport) = connected(Link::Cable).unwrap();
        transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, level));

        let setting = keyboard.read(SettingKind::Debounce).unwrap();

        assert_eq!(setting, None, "{level}");
    }
}

#[test]
fn debounce_level_is_written_as_a_whole_block_and_read_back() {
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing tables,
    // receiver: the levels 5 and 1
    for level in [5, 1] {
        for link in LINKS {
            let (mut keyboard, transport) = connected(link).unwrap();
            transport.push_block(link, READ_SETTINGS, &settings(3, 2));
            transport.push_block(link, WRITE_SETTINGS, &settings(3, level));
            transport.push_block(link, READ_SETTINGS, &settings(3, level));

            keyboard.apply(debounce(level).unwrap()).unwrap();

            let written = written_data(&transport, WRITE_SETTINGS);
            assert_eq!(written, settings(3, level));
        }
    }
}

#[test]
fn debounce_level_that_is_already_set_writes_nothing() {
    let (mut keyboard, transport) = connected(Link::Cable).unwrap();
    transport.push_block(Link::Cable, READ_SETTINGS, &settings(3, 2));

    keyboard.apply(debounce(2).unwrap()).unwrap();

    assert_eq!(transport.requests(), [(READ_SETTINGS, 0)]);
}

#[test]
fn key_pairs_are_read_on_both_links() {
    for (link, request_count) in [(Link::Receiver, 22), (Link::Cable, 10)] {
        let (mut keyboard, transport) = connected(link).unwrap();
        push_long_block(&transport, link, READ_KEYS, &w_and_s(LATEST));

        let pairs = keyboard.key_pairs().unwrap();

        assert_eq!(pairs.pairs, [pair(PairRule::Latest)]);
        assert_eq!(pairs.halves, []);
        assert!(!pairs.taken.contains(&A) && pairs.taken.contains(&ESC));
        assert_eq!(transport.requests().len(), request_count);
    }
}

#[test]
fn key_pair_is_written_as_a_whole_table_and_read_back() {
    for link in LINKS {
        for change in PairChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let (current, wanted) = change.tables();
            push_long_block(&transport, link, READ_KEYS, &current);
            push_long_block(&transport, link, WRITE_KEYS, &wanted);
            push_long_block(&transport, link, READ_KEYS, &wanted);

            let outcome = change.send(&mut keyboard).unwrap();

            assert_eq!(outcome, TableOutcome::Stored, "{change:?}");
            assert_eq!(written_data(&transport, WRITE_KEYS), wanted, "{change:?}");
        }
    }
}

#[test]
fn key_pair_that_is_already_stored_writes_nothing() {
    for link in LINKS {
        for change in PairChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let (_, wanted) = change.tables();
            push_long_block(&transport, link, READ_KEYS, &wanted);

            let outcome = change.send(&mut keyboard).unwrap();

            assert_eq!(outcome, TableOutcome::Stored, "{change:?}");
            assert_eq!(transport.writes(WRITE_KEYS).len(), 0, "{change:?}");
        }
    }
}

#[test]
fn key_pair_whose_keys_were_changed_meanwhile_writes_nothing() {
    // S is a media key now, or in a pair with A.
    let with_a = [0x0B, 0x03, A.0, S.0];
    for (s, a) in [
        ([0x03, 0xE2, 0x00, 0x00], [0x02, 0x00, A.0, 0x00]),
        (with_a, with_a),
    ] {
        let table = key_table(&[(34, [0x02, 0x00, W.0, 0x00]), (49, a), (50, s)]);
        for link in LINKS {
            for change in PairChange::ALL {
                let (mut keyboard, transport) = connected(link).unwrap();
                push_long_block(&transport, link, READ_KEYS, &table);

                let outcome = change.send(&mut keyboard).unwrap();

                assert_eq!(outcome, TableOutcome::ChangedMeanwhile, "{change:?}");
                assert_eq!(transport.writes(WRITE_KEYS).len(), 0, "{change:?}");
            }
        }
    }
}

#[test]
fn key_pair_of_parts_that_can_never_be_one_sends_nothing() {
    // The same key twice, Fn, the calculator, no usage, and the right Windows key,
    // which only the table names.
    for second in [W, PartId(0xF0), PartId(0xF1), PartId(0x00), PartId(0xE7)] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
        let rule = PairRule::Latest;
        let first = W;

        let results = [
            keyboard.set_key_pair(&KeyPair {
                first,
                second,
                rule,
            }),
            keyboard.separate_keys(first, second),
        ];

        for result in results {
            assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
        }
        assert_eq!(transport.requests(), []);
    }
}

#[test]
fn key_pair_that_breaks_off_between_its_keys_is_written_whole_once_more() {
    for (link, taken_len) in [(Link::Receiver, 144), (Link::Cable, 168)] {
        for change in PairChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let (current, wanted) = change.tables();
            // The packets up to the one with W arrive, the one with S does not.
            let taken = &wanted[..taken_len];
            let mixed = [taken, &current[taken_len..]].concat();
            assert!(mixed != current && mixed != wanted);
            push_long_block(&transport, link, READ_KEYS, &current);
            push_long_block(&transport, link, WRITE_KEYS, taken);
            transport.push_silence(3);
            push_long_block(&transport, link, READ_KEYS, &mixed);
            push_long_block(&transport, link, WRITE_KEYS, &wanted);
            push_long_block(&transport, link, READ_KEYS, &wanted);

            let outcome = change.send(&mut keyboard).unwrap();

            assert_eq!(outcome, TableOutcome::Stored, "{change:?}");
            let written = written_data(&transport, WRITE_KEYS);
            assert_eq!(written[written.len() - 512..], wanted, "{change:?}");
        }
    }
}

#[test]
fn key_pair_that_reads_as_wanted_after_a_write_that_broke_off_is_written_whole_again() {
    // The packets with W and S arrive. A later one does not, but what it would write is
    // in the table already.
    for (link, taken_len, taken_count, packet_count) in
        [(Link::Receiver, 216, 9, 22), (Link::Cable, 504, 9, 10)]
    {
        for change in PairChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let (current, wanted) = change.tables();
            push_long_block(&transport, link, READ_KEYS, &current);
            push_long_block(&transport, link, WRITE_KEYS, &wanted[..taken_len]);
            transport.push_silence(3);
            push_long_block(&transport, link, READ_KEYS, &wanted);
            push_long_block(&transport, link, WRITE_KEYS, &wanted);
            push_long_block(&transport, link, READ_KEYS, &wanted);

            let outcome = change.send(&mut keyboard).unwrap();

            assert_eq!(outcome, TableOutcome::Stored, "{change:?}");
            let write_count = transport.writes(WRITE_KEYS).len();
            assert_eq!(write_count, taken_count + 3 + packet_count, "{change:?}");
            let written = written_data(&transport, WRITE_KEYS);
            assert_eq!(written[written.len() - 512..], wanted, "{change:?}");
        }
    }
}

#[test]
fn key_pair_that_breaks_off_before_a_key_gets_other_work_is_not_written_again() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        let (current, wanted) = PairChange::New.tables();
        // W holds its half of the pair, S is a media key by now.
        let taken = key_table(&[(34, LATEST), (50, [0x03, 0xE2, 0x00, 0x00])]);
        push_long_block(&transport, link, READ_KEYS, &current);
        push_long_block(&transport, link, WRITE_KEYS, &wanted[..168]);
        transport.push_silence(3);
        push_long_block(&transport, link, READ_KEYS, &taken);

        let outcome = PairChange::New.send(&mut keyboard).unwrap();

        assert_eq!(outcome, TableOutcome::ChangedMeanwhile);
        let taken_count = match link {
            Link::Receiver => 7,
            Link::Cable => 3,
        };
        assert_eq!(transport.writes(WRITE_KEYS).len(), taken_count + 3);
    }
}

#[test]
fn key_pair_that_is_read_back_differently_is_an_error_without_the_table() {
    // In a key of the pair, and in one that nobody asked to change.
    let (first, second) = ((34, NEITHER), (0, [0x03, 0x01, 0x00, 0x00]));
    for (link, differing, position) in [(Link::Receiver, first, 34), (Link::Cable, second, 0)] {
        let (mut keyboard, transport) = connected(link).unwrap();
        let (current, wanted) = PairChange::New.tables();
        let stored = key_table(&[(34, LATEST), (50, LATEST), differing]);
        push_long_block(&transport, link, READ_KEYS, &current);
        push_long_block(&transport, link, WRITE_KEYS, &wanted);
        push_long_block(&transport, link, READ_KEYS, &stored);

        let result = PairChange::New.send(&mut keyboard);

        let Err(Error::Protocol { message }) = result else {
            panic!("unexpected result: {result:?}");
        };
        let expected = format!("block Keys differs at position {position} after a write");
        assert_eq!(message, expected);
    }
}

#[test]
fn key_pairs_of_a_keyboard_that_sleeps_are_a_timeout_and_write_nothing() {
    let (mut waiting, unasked) = waiting().unwrap();
    let read = waiting.key_pairs();
    assert!(matches!(read, Err(Error::Timeout)), "{read:?}");
    for change in PairChange::ALL {
        let result = change.send(&mut waiting);
        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");

        let (mut silent, asked) = connected(Link::Receiver).unwrap();
        asked.push_silence(3);
        let result = change.send(&mut silent);
        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
        assert_eq!(asked.requests(), [(READ_KEYS, 0); 3]);
    }
    assert_eq!(unasked.requests(), []);
}

#[test]
fn stored_keys_are_read_on_both_links() {
    for (link, request_count) in [(Link::Receiver, 22), (Link::Cable, 10)] {
        for change in WorkChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let KeyChange {
                layer, part, seen, ..
            } = change.change();
            let read = change.commands().0;
            push_long_block(&transport, link, read, &change.tables().0);

            let keys = keyboard.stored_keys(layer).unwrap();

            assert_eq!(keys.works.len(), ALU104_LAYOUT.parts().count());
            assert_eq!(keys.works[&part], seen, "{change:?}");
            let requests = transport.requests();
            assert_eq!(requests.len(), request_count);
            assert!(requests.iter().all(|&(command, _)| command == read));
        }
    }
}

#[test]
fn stored_key_is_written_as_a_whole_table_and_read_back() {
    for link in LINKS {
        for change in WorkChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let ((read, write), (current, wanted)) = (change.commands(), change.tables());
            push_long_block(&transport, link, read, &current);
            push_long_block(&transport, link, write, &wanted);
            push_long_block(&transport, link, read, &wanted);

            let outcome = keyboard.change_key(&change.change()).unwrap();

            assert_eq!(outcome, TableOutcome::Stored, "{change:?}");
            assert_eq!(written_data(&transport, write), wanted, "{change:?}");
        }
    }
}

#[test]
fn stored_key_that_does_it_already_writes_nothing() {
    for link in LINKS {
        for change in WorkChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let ((read, write), (_, wanted)) = (change.commands(), change.tables());
            push_long_block(&transport, link, read, &wanted);

            let outcome = keyboard.change_key(&change.change()).unwrap();

            assert_eq!(outcome, TableOutcome::Stored, "{change:?}");
            assert_eq!(transport.writes(write).len(), 0, "{change:?}");
        }
    }
}

#[test]
fn stored_key_that_was_changed_meanwhile_writes_nothing() {
    // Another function on each of them, and for W without Fn a pair with S.
    let play = [0x03, 0xCD, 0x00, 0x00];
    let others = WorkChange::ALL.map(|change| (change, key_table(&[(change.records().0, play)])));
    let paired = (WorkChange::Shortcut, w_and_s(LATEST));
    for link in LINKS {
        for (change, table) in others.iter().chain([&paired]) {
            let (mut keyboard, transport) = connected(link).unwrap();
            let (read, write) = change.commands();
            push_long_block(&transport, link, read, table);

            let outcome = keyboard.change_key(&change.change()).unwrap();

            assert_eq!(outcome, TableOutcome::ChangedMeanwhile, "{change:?}");
            assert_eq!(transport.writes(write).len(), 0, "{change:?}");
        }
    }
}

#[test]
fn stored_key_that_cannot_be_changed_sends_nothing() {
    let nothing = Some(KeyWork::Nothing);
    let shortcut = WorkChange::Shortcut.change();
    let reconnect = Some(KeyWork::Keyboard(KeyboardFunction::ConnectAgain));
    let next_profile = Some(KeyWork::Keyboard(KeyboardFunction::NextProfile));
    for change in [
        // Fn, F1 with Fn, a part that is not there, a key of a pair, a function
        // that is not offered, and one that the keyboard does not have.
        KeyChange {
            part: PartId(0xF0),
            ..shortcut
        },
        KeyChange {
            layer: KeyLayer::WithFn,
            part: PartId(0x3A),
            ..shortcut
        },
        KeyChange {
            part: PartId(0xE7),
            ..shortcut
        },
        KeyChange {
            seen: StoredWork::Paired(S),
            wanted: nothing,
            ..shortcut
        },
        KeyChange {
            wanted: reconnect,
            ..shortcut
        },
        KeyChange {
            wanted: next_profile,
            ..shortcut
        },
    ] {
        let (mut keyboard, transport) = connected(Link::Receiver).unwrap();

        let result = keyboard.change_key(&change);

        assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
        assert_eq!(transport.requests(), []);
    }
}

#[test]
fn stored_key_whose_write_breaks_off_is_written_whole_once_more() {
    for (link, packet_len, packet_count) in [(Link::Receiver, 24, 22), (Link::Cable, 56, 10)] {
        for change in WorkChange::ALL {
            // The packets before the one with the key arrive, or that one too. Then the
            // table reads as wanted already.
            for has_arrived in [false, true] {
                let (mut keyboard, transport) = connected(link).unwrap();
                let ((read, write), (current, wanted)) = (change.commands(), change.tables());
                let taken_count = change.records().0 * 4 / packet_len + usize::from(has_arrived);
                let taken = &wanted[..taken_count * packet_len];
                let mixed = if has_arrived { &wanted } else { &current };
                push_long_block(&transport, link, read, &current);
                push_long_block(&transport, link, write, taken);
                transport.push_silence(3);
                push_long_block(&transport, link, read, mixed);
                push_long_block(&transport, link, write, &wanted);
                push_long_block(&transport, link, read, &wanted);

                let outcome = keyboard.change_key(&change.change()).unwrap();

                assert_eq!(outcome, TableOutcome::Stored, "{change:?}");
                let write_count = transport.writes(write).len();
                assert_eq!(write_count, taken_count + 3 + packet_count, "{change:?}");
                let written = written_data(&transport, write);
                assert_eq!(written[written.len() - 512..], wanted, "{change:?}");
            }
        }
    }
}

#[test]
fn stored_key_that_gets_other_work_after_a_write_that_broke_off_is_an_error() {
    let play = [0x03, 0xCD, 0x00, 0x00];
    for link in LINKS {
        for change in WorkChange::ALL {
            let (mut keyboard, transport) = connected(link).unwrap();
            let (read, write) = change.commands();
            let table = key_table(&[(change.records().0, play)]);
            push_long_block(&transport, link, read, &change.tables().0);
            transport.push_silence(3);
            push_long_block(&transport, link, read, &table);

            let result = keyboard.change_key(&change.change());

            // The first write may have left a part.
            assert!(matches!(result, Err(Error::Protocol { .. })), "{change:?}");
            // The first packet, three times.
            assert_eq!(transport.writes(write).len(), 3, "{change:?}");
        }
    }
}

#[test]
fn stored_key_that_is_read_back_differently_is_an_error_without_its_bytes() {
    // In the key itself, and in one that nobody asked to change.
    for link in LINKS {
        for change in WorkChange::ALL {
            let own = change.records().0;
            for differing in [own, 0] {
                let (mut keyboard, transport) = connected(link).unwrap();
                let ((read, write), (current, wanted)) = (change.commands(), change.tables());
                let mut stored = wanted.clone();
                stored[differing * 4 + 2] ^= 0x01;
                push_long_block(&transport, link, read, &current);
                push_long_block(&transport, link, write, &wanted);
                push_long_block(&transport, link, read, &stored);

                let result = keyboard.change_key(&change.change());

                let Err(Error::Protocol { message }) = result else {
                    panic!("unexpected result: {result:?}");
                };
                let block = if read == READ_KEYS { "Keys" } else { "FnKeys" };
                let expected =
                    format!("block {block} differs at position {differing} after a write");
                assert_eq!(message, expected);
            }
        }
    }
}

#[test]
fn stored_keys_of_a_keyboard_that_sleeps_are_a_timeout_and_write_nothing() {
    for work in WorkChange::ALL {
        let change = work.change();
        let (mut waiting, unasked) = waiting().unwrap();
        let (mut silent, asked) = connected(Link::Receiver).unwrap();
        asked.push_silence(3);

        let results = [
            waiting.stored_keys(change.layer).map(|_| ()),
            waiting.change_key(&change).map(|_| ()),
            silent.change_key(&change).map(|_| ()),
        ];

        for result in results {
            assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
        }
        assert_eq!(unasked.requests(), []);
        assert_eq!(asked.requests(), [(work.commands().0, 0); 3]);
    }
}

#[test]
fn switching_the_pairs_on_the_keyboard_is_reported_and_nothing_else() {
    for link in LINKS {
        let (mut keyboard, transport) = connected(link).unwrap();
        transport.push(&PAIRS_ON);
        transport.push(&PAIRS_OFF);

        let events = events(&mut keyboard, &transport).unwrap();

        let expected = [true, false].map(DeviceEvent::PairsSwitched);
        assert_eq!(events, expected);
        assert_eq!(transport.requests(), []);
    }
}

#[test]
fn switching_the_pairs_during_a_request_is_kept_and_the_reply_still_counts() {
    for (report, are_on) in [(PAIRS_ON, true), (PAIRS_OFF, false)] {
        for link in LINKS {
            let (mut keyboard, transport) = connected(link).unwrap();
            let replies = replies(link, READ_SETTINGS, &settings(3, 2));
            // Before the first request, and between a request and its reply.
            transport.push(&report);
            for reply in &replies {
                transport.push_timeout();
                transport.push(&report);
                transport.push(reply);
            }

            let setting = keyboard.read(SettingKind::Sleep).unwrap();

            assert_eq!(setting, Some(sleep_after(3).unwrap()));
            assert_eq!(transport.requests().len(), replies.len());
            let events = events(&mut keyboard, &transport).unwrap();
            let count = replies.len() + 1;
            assert_eq!(events, vec![DeviceEvent::PairsSwitched(are_on); count]);
        }
    }
}

#[test]
fn switching_the_pairs_proves_that_a_silent_keyboard_is_awake() {
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push_silence(1);
    keyboard.try_battery().unwrap_err();
    transport.push(&PAIRS_OFF);
    transport.push(&PAIRS_ON);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(
        events,
        [
            DeviceEvent::PairsSwitched(false),
            DeviceEvent::Heard,
            DeviceEvent::PairsSwitched(true),
        ]
    );
}

#[test]
fn other_report_of_the_same_kind_reports_nothing() {
    let mut other_state = PAIRS_ON;
    other_state[4] = 0x02;
    let mut other_kind = PAIRS_ON;
    other_kind[3] = 0x06;
    let (mut keyboard, transport) = connected(Link::Receiver).unwrap();
    transport.push(&other_state);
    transport.push(&other_kind);

    let events = events(&mut keyboard, &transport).unwrap();

    assert_eq!(events, []);
}

#[test]
fn every_known_model_has_a_short_name() {
    let on_bluetooth: Vec<_> = MODELS
        .iter()
        .map(|model| BluetoothKeyboard::new(MockTransport::new(), *model).short_name())
        .collect();

    assert_eq!(on_bluetooth, [Some("Onionite")]);
    for link in LINKS {
        assert_eq!(connected(link).unwrap().0.short_name(), Some("Onionite"));
        assert_eq!(waiting().unwrap().0.short_name(), Some("Onionite"));
    }
}
