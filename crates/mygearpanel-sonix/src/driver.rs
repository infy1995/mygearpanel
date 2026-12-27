//! [`SonixKeyboard`]: the [`Device`] driver for the ALU104 Onionite keyboard.
//!
//! The settings live in the keyboard and are only written as a whole block, so
//! every change reads the block, changes it, writes it and reads it back. Byte
//! layouts live in `protocol.rs`, `lighting.rs`, `key_colors.rs`, `key_pairs.rs` and
//! `stored_keys.rs`; the facts behind them, in `docs/protocols/sonix.md`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    AskSchedule, Battery, BrightnessControl, Capabilities, Connection, DebounceLevel, Device,
    DeviceEvent, DeviceInfo, Error, KeyChange, KeyColors, KeyLayer, KeyPair, KeyPairs,
    KeyboardLayout, LightingCapabilities, PartId, Result, Setting, SettingKind, StoredColor,
    StoredKeys, StoredLight, TableOutcome, Transport, WaitHandle, backup_text,
};

use crate::key_colors::{check_parts, decode_key_colors, has_key_colors, with_key_colors};
use crate::key_pairs::{MAX_PAIRS, check_keys, decode_key_pairs, with_key_pair, without_key_pair};
use crate::layout::ALU104_LAYOUT;
use crate::lighting::{ONIONITE_LIGHT, decode_light, has_light, with_light};
use crate::models::{Link, Model, VENDOR_ID, model_for};
use crate::protocol::{
    Block, MAX_REPORT_LEN, Status, debounce_level, decode_info, decode_reply, decode_status,
    encode_read, encode_write, sleep_minutes, with_debounce_level, with_sleep_minutes,
};
use crate::records::{check_no_new_reset, first_difference};
use crate::stored_keys::{
    ONIONITE_KEYS, block_of, check_change, decode_stored_keys, with_key_change,
};

/// How long after its start one try of a request stops reading. Some replies
/// came later than 500 ms (sonix.md, "Open questions").
const TRY_TIMEOUT: Duration = Duration::from_millis(1500);
/// How often a request is sent before the keyboard counts as silent.
const TRIES: usize = 3;
/// How many reports one [`Device::poll_event`] reads. More than the few late
/// replies of our own can only be answers to another program.
const MAX_IGNORED_REPORTS: usize = 64;
/// Returns `battery`, or an error if its level is not known yet: right after the switch
/// moves to 2.4 GHz the keyboard says 0% for some seconds. An empty one would be off.
fn known_level(battery: Battery) -> Result<Battery> {
    if battery.percent == 0 && !battery.charging {
        return Err(Error::Protocol {
            message: "the level is not known yet".to_owned(),
        });
    }
    Ok(battery)
}

/// How often it is asked for its battery. Its widget on the taskbar should soon
/// show that it sleeps, and its page that it charges, which it does not report. It
/// was measured to fall asleep all the same when it was asked every 5 to 7 seconds
/// (sonix.md, "Report format"), so none may be shorter.
pub(crate) const ASK_SCHEDULE: AskSchedule = AskSchedule {
    hidden: Duration::from_mins(1),
    window: Duration::from_secs(20),
    page: Duration::from_secs(5),
};
/// What can be changed, on the receiver and on the cable.
pub(crate) const SUPPORTED_SETTINGS: &[SettingKind] = &[
    SettingKind::Sleep,
    SettingKind::Debounce,
    SettingKind::StoredLight,
];
/// How the error for a keyboard that is not in the table of models starts.
const UNKNOWN_KEYBOARD: &str = "unknown keyboard";

/// The blocks in a backup and their names there, in this order. The device info
/// is not one of them: nothing in it can be changed.
const BACKUP_BLOCKS: [(&str, Block); 5] = [
    ("settings", Block::Settings),
    ("lighting", Block::Lighting),
    ("keys", Block::Keys),
    ("fn-keys", Block::FnKeys),
    ("key-colors", Block::KeyColors),
];

/// A Sonix keyboard, behind its receiver or on the cable.
///
/// Created by [`SonixKeyboard::connect`]. One that did not answer then
/// [is waiting](Device::is_waiting): it only reports what the receiver says and
/// sends nothing but [the question](Device::ask_if_awake) whether the keyboard is awake,
/// until the caller connects again.
#[derive(Debug)]
pub struct SonixKeyboard<T: Transport> {
    channel: Channel<T>,
    info: DeviceInfo,
    is_waiting: bool,
}

impl<T: Transport> SonixKeyboard<T> {
    /// Connects to the keyboard behind `transport`: asks once which model it is.
    ///
    /// `expected` is the model that the receiver names, if that is known. When
    /// it does not answer on the receiver, it is returned as a waiting keyboard.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Timeout`] if the keyboard does not answer on the cable
    /// or without an `expected` model, [`Error::Protocol`] if it is not a known
    /// model, and a transport error if talking to it fails.
    pub fn connect(transport: T, link: Link, expected: Option<Model>) -> Result<Self> {
        let mut channel = Channel::new(transport, link);
        let (model, is_waiting) = match (channel.read_block(Block::Info, 1), expected) {
            (Ok(contents), _) => {
                let product_id = decode_info(&contents)?.product_id;
                let model = model_for(product_id).ok_or_else(|| Error::Protocol {
                    message: format!("{UNKNOWN_KEYBOARD} 0x{product_id:04x}"),
                })?;
                channel.is_online = true;
                (model, false)
            }
            (Err(Error::Timeout), Some(model)) if link == Link::Receiver => (model, true),
            (Err(error), _) => return Err(error),
        };
        Ok(Self {
            channel,
            info: info_of(model),
            is_waiting,
        })
    }

    /// Returns the channel for a request. A waiting keyboard is sent none; it
    /// counts as one that did not answer, so that the caller keeps it open.
    const fn awake_channel(&mut self) -> Result<&mut Channel<T>> {
        if self.is_waiting {
            return Err(Error::Timeout);
        }
        Ok(&mut self.channel)
    }

    /// Changes one value of the settings with `change`, which keeps everything else as
    /// the keyboard has it now.
    fn change_settings(&mut self, change: impl Fn(&[u8]) -> Result<Vec<u8>>) -> Result<()> {
        self.awake_channel()?.change_block(
            Block::Settings,
            |current| {
                let wanted = change(current)?;
                let is_needed = wanted != current;
                Ok(Some(Change { wanted, is_needed }))
            },
            |stored, wanted| stored == wanted,
        )
    }

    /// Changes `block`, a table of keys, to what `change` returns for the one that the
    /// keyboard has now. `None` means that its keys are not what they were any more. The
    /// table is written whole, and all of it is compared. One in which another key gets
    /// the factory reset is refused.
    fn change_table(
        &mut self,
        block: Block,
        change: impl Fn(&[u8]) -> Result<Option<Vec<u8>>>,
    ) -> Result<TableOutcome> {
        let mut outcome = TableOutcome::Stored;
        self.awake_channel()?.change_block(
            block,
            |current| {
                let Some(wanted) = change(current)? else {
                    outcome = TableOutcome::ChangedMeanwhile;
                    return Ok(None);
                };
                check_no_new_reset(current, &wanted)?;
                let is_needed = wanted != current;
                Ok(Some(Change { wanted, is_needed }))
            },
            |stored, wanted| stored == wanted,
        )?;
        Ok(outcome)
    }

    /// Sets the whole light. What the keyboard has already is not sent, because
    /// every write makes the light blink (sonix.md, "Commands"). One color is always
    /// sent: the keyboard does not tell which one it has.
    fn set_light(&mut self, light: &StoredLight) -> Result<()> {
        let is_color_untold = matches!(light.color, StoredColor::One(_));
        self.awake_channel()?.change_block(
            Block::Lighting,
            |current| {
                let wanted = with_light(current, light)?;
                let is_needed = is_color_untold || !has_light(current, &wanted);
                Ok(Some(Change { wanted, is_needed }))
            },
            has_light,
        )
    }
}

impl<T: Transport> Device for SonixKeyboard<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        SUPPORTED_SETTINGS
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        match setting {
            Setting::Sleep(time) => {
                self.change_settings(|current| with_sleep_minutes(current, time))
            }
            Setting::Debounce(level) => {
                self.change_settings(|current| with_debounce_level(current, level))
            }
            Setting::StoredLight(light) => self.set_light(&light),
            _ => Err(Error::UnsupportedSetting(setting.kind())),
        }
    }

    fn connection(&self) -> Connection {
        match self.channel.link {
            Link::Receiver => Connection::Wireless,
            Link::Cable => Connection::Wired,
        }
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(capabilities())
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        let setting = match kind {
            SettingKind::Sleep => {
                let settings = self.awake_channel()?.read_block(Block::Settings, TRIES)?;
                Setting::Sleep(sleep_minutes(&settings)?)
            }
            SettingKind::Debounce => {
                let settings = self.awake_channel()?.read_block(Block::Settings, TRIES)?;
                return Ok(debounce_level(&settings)?.map(Setting::Debounce));
            }
            SettingKind::StoredLight => {
                let lighting = self.awake_channel()?.read_block(Block::Lighting, TRIES)?;
                Setting::StoredLight(decode_light(&lighting)?)
            }
            _ => return Err(Error::UnsupportedSetting(kind)),
        };
        Ok(Some(setting))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        let contents = self.awake_channel()?.read_block(Block::Info, TRIES)?;
        known_level(decode_info(&contents)?.battery).map(Some)
    }

    /// It reports no level on the receiver or the cable (sonix.md, "Reports the
    /// keyboard sends on its own").
    fn ask_schedule(&self) -> Option<AskSchedule> {
        Some(ASK_SCHEDULE)
    }

    fn try_battery(&mut self) -> Result<Option<Battery>> {
        let contents = self.awake_channel()?.read_block(Block::Info, 1)?;
        known_level(decode_info(&contents)?.battery).map(Some)
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        self.channel.poll_event(timeout)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.channel.transport.wait_handles()
    }

    fn keeps_settings(&self) -> bool {
        true
    }

    /// The blocks are saved as the keyboard gives them. The lighting must be
    /// changed before it is written back (sonix.md, "Lighting"), and its color
    /// cannot be read. Macros are not read.
    fn backup(&mut self) -> Result<Option<String>> {
        let channel = self.awake_channel()?;
        let mut blocks = Vec::with_capacity(BACKUP_BLOCKS.len());
        for (name, block) in BACKUP_BLOCKS {
            blocks.push((name, channel.read_block(block, TRIES)?));
        }
        Ok(Some(backup_text(&self.info, &blocks)))
    }

    fn has_backup(&self) -> bool {
        true
    }

    fn key_colors(&mut self) -> Result<KeyColors> {
        let contents = self.awake_channel()?.read_block(Block::KeyColors, TRIES)?;
        decode_key_colors(&contents)
    }

    /// The table is written whole, and all of it is compared.
    fn change_key_colors(&mut self, colors: &KeyColors) -> Result<()> {
        check_parts(colors)?;
        self.awake_channel()?.change_block(
            Block::KeyColors,
            |current| {
                let wanted = with_key_colors(current, colors)?;
                let is_needed = !has_key_colors(current, colors);
                Ok(Some(Change { wanted, is_needed }))
            },
            |stored, wanted| stored == wanted,
        )
    }

    fn key_pairs(&mut self) -> Result<KeyPairs> {
        let contents = self.awake_channel()?.read_block(Block::Keys, TRIES)?;
        decode_key_pairs(&contents)
    }

    fn set_key_pair(&mut self, pair: &KeyPair) -> Result<TableOutcome> {
        check_keys(pair.first, pair.second)?;
        self.change_table(Block::Keys, |current| with_key_pair(current, *pair))
    }

    fn separate_keys(&mut self, first: PartId, second: PartId) -> Result<TableOutcome> {
        check_keys(first, second)?;
        self.change_table(Block::Keys, |current| {
            without_key_pair(current, first, second)
        })
    }

    fn stored_keys(&mut self, layer: KeyLayer) -> Result<StoredKeys> {
        let contents = self.awake_channel()?.read_block(block_of(layer), TRIES)?;
        decode_stored_keys(layer, &contents)
    }

    fn change_key(&mut self, change: &KeyChange) -> Result<TableOutcome> {
        check_change(change)?;
        self.change_table(block_of(change.layer), |current| {
            with_key_change(current, change)
        })
    }

    fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
        Some(&ALU104_LAYOUT)
    }

    fn is_waiting(&self) -> bool {
        self.is_waiting
    }

    /// Only the receiver tells it (sonix.md, "Reports the keyboard sends on its
    /// own").
    fn reports_waking(&self) -> bool {
        self.channel.link == Link::Receiver
    }

    fn can_miss_waking(&self) -> bool {
        self.channel.link == Link::Receiver
    }

    fn ask_if_awake(&mut self) -> Result<()> {
        self.channel.ask_if_awake()
    }
}

/// Returns what a keyboard of `model` is, on every connection.
pub(crate) fn info_of(model: Model) -> DeviceInfo {
    DeviceInfo {
        vendor_id: VENDOR_ID,
        product_id: model.product_id,
        name: model.name.to_owned(),
        kind: model.kind,
    }
}

/// Returns what the keyboard can do, on every connection.
pub(crate) const fn capabilities() -> Capabilities {
    Capabilities {
        dpi: None,
        polling_rates: Vec::new(),
        battery: true,
        oled: None,
        lighting: Some(LightingCapabilities {
            static_color: false,
            onboard: false,
            brightness: BrightnessControl::None,
            stored: Some(ONIONITE_LIGHT),
        }),
        key_pairs: Some(MAX_PAIRS),
        stored_keys: Some(ONIONITE_KEYS),
        debounce_levels: Some(DebounceLevel::MAX),
        level_steps: Vec::new(),
        equalizers: Vec::new(),
    }
}

/// What to write to a block, made from what the keyboard has there.
#[derive(Debug)]
struct Change {
    /// The whole new contents.
    wanted: Vec<u8>,
    /// Whether the keyboard has them not yet.
    is_needed: bool,
}

/// What a reply that answers no request of ours says about the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Proof {
    /// Nothing new: it answers.
    NotNeeded,
    /// That it is awake, although it missed a request or was reported asleep.
    Wanted,
    /// The same, but only a reply to [`Channel::ask_if_awake`] says it: others may
    /// answer another program.
    AnswerWanted,
    /// Nothing new: a reply was reported since then. If it misses all tries of a
    /// request all the same, it only answers another program, so the next reply says
    /// nothing either.
    Given,
}

/// The transport together with what the keyboard said on its own.
#[derive(Debug)]
struct Channel<T: Transport> {
    transport: T,
    link: Link,
    /// Events that [`Device::poll_event`] has not returned yet, oldest first.
    events: VecDeque<DeviceEvent>,
    /// Whether the keyboard was there, as far as it was reported. It may be
    /// asleep all the same.
    is_online: bool,
    /// Whether it did not answer [`TRIES`] tries and nothing has been heard of it
    /// since; [`Device::poll_event`] has not reported that yet.
    is_unanswered: bool,
    /// Whether it was reported as gone since the last request began, and not as
    /// awake after that.
    is_told_gone: bool,
    /// Whether the next reply is reported as [`DeviceEvent::Heard`].
    proof: Proof,
}

impl<T: Transport> Channel<T> {
    const fn new(transport: T, link: Link) -> Self {
        Self {
            transport,
            link,
            events: VecDeque::new(),
            is_online: false,
            is_unanswered: false,
            is_told_gone: false,
            proof: Proof::NotNeeded,
        }
    }

    /// Reads the whole `block`, sending each request at most `tries` times.
    fn read_block(&mut self, block: Block, tries: usize) -> Result<Vec<u8>> {
        let mut contents = Vec::with_capacity(block.len());
        for offset in block.offsets(self.link) {
            let request = encode_read(self.link, block, offset)?;
            contents.extend(self.request(&request, tries)?);
        }
        Ok(contents)
    }

    /// Writes the whole `block`. If the keyboard stops answering on the way, it
    /// may hold a part of the new contents.
    fn write_block(&mut self, block: Block, contents: &[u8]) -> Result<()> {
        for offset in block.offsets(self.link) {
            let request = encode_write(self.link, block, contents, offset)?;
            self.request(&request, TRIES)?;
        }
        Ok(())
    }

    /// Changes `block` as the keyboard has it now: a shortcut on it or another
    /// computer may have changed it. `change` returns the whole new contents, or
    /// `None` if the block must stay as it is now; `is_stored` tells whether what is
    /// read back is what was written. Nothing is sent when the keyboard has it already.
    ///
    /// A write that breaks off is sent whole once more. The block is read again first,
    /// because seconds have passed since then. It is sent also when it reads as wanted
    /// by now: the keyboard may still have missed the last packets.
    fn change_block(
        &mut self,
        block: Block,
        mut change: impl FnMut(&[u8]) -> Result<Option<Change>>,
        is_stored: impl Fn(&[u8], &[u8]) -> bool,
    ) -> Result<()> {
        let mut is_second = false;
        let written = loop {
            let current = self.read_block(block, TRIES)?;
            let Some(Change { wanted, is_needed }) = change(&current)? else {
                return Ok(());
            };
            if !is_needed && !is_second {
                return Ok(());
            }
            match self.write_block(block, &wanted) {
                Ok(()) => break wanted,
                Err(Error::Timeout) if !is_second && !self.is_told_gone => is_second = true,
                Err(error) => return Err(error),
            }
        };
        let stored = self.read_block(block, TRIES)?;
        if !is_stored(&stored, &written) {
            return Err(Error::Protocol {
                message: difference_after_write(block, &stored, &written),
            });
        }
        Ok(())
    }

    /// Sends `request` until it is answered, at most `tries` times, and returns
    /// the data of the reply. It ends early when the keyboard is reported gone.
    fn request(&mut self, request: &[u8], tries: usize) -> Result<Vec<u8>> {
        self.is_told_gone = false;
        for _ in 0..tries {
            match self.try_request(request, Instant::now() + TRY_TIMEOUT) {
                Err(Error::Timeout) if self.is_told_gone => break,
                Err(Error::Timeout) => {}
                Ok(data) => {
                    self.is_unanswered = false;
                    self.proof = Proof::NotNeeded;
                    return Ok(data);
                }
                Err(error) => return Err(error),
            }
        }
        // Falling asleep is often not reported. On the cable nothing would tell
        // that the keyboard is back, so there only the caller gets the error. When
        // it woke up meanwhile, the caller asks again after that event. Fewer tries
        // say too little: an awake keyboard misses one now and then.
        let has_all_tries = tries == TRIES;
        if has_all_tries {
            let is_awake = |event| matches!(event, &DeviceEvent::Connected | &DeviceEvent::Heard);
            self.is_unanswered =
                self.link == Link::Receiver && self.is_online && !self.events.iter().any(is_awake);
        }
        if !has_all_tries || self.proof != Proof::Given {
            self.proof = Proof::Wanted;
        }
        Err(Error::Timeout)
    }

    /// Sends one read request and does not wait. A reply that comes later proves that
    /// the keyboard is awake.
    fn ask_if_awake(&mut self) -> Result<()> {
        if self.proof != Proof::Wanted {
            self.proof = Proof::AnswerWanted;
        }
        let request = encode_read(self.link, Block::Info, 0)?;
        self.transport.write(&request)
    }

    /// Sends `request` once and waits for its reply. No read waits past
    /// `deadline`, however many other reports come. Sending counts towards it, but
    /// has only the time limit of the transport, so the try may end later by that.
    fn try_request(&mut self, request: &[u8], deadline: Instant) -> Result<Vec<u8>> {
        self.discard_replies(deadline)?;
        if self.is_told_gone {
            return Err(Error::Timeout);
        }
        self.transport.write(request)?;
        let mut buf = [0; MAX_REPORT_LEN];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout);
            }
            // Once it is gone, only what is there already still counts: a report
            // that it is back, or the reply.
            let wait = if self.is_told_gone {
                Duration::ZERO
            } else {
                remaining
            };
            let report = self.receive(&mut buf, wait)?;
            if let Some(data) = decode_reply(report).and_then(|reply| reply.data_for(request)) {
                return Ok(data.to_vec());
            }
            self.take_proof(report);
        }
    }

    /// Throws away the replies that are there already: every program gets every
    /// reply, and an old one looks like the answer to the next request. If they
    /// do not end before `deadline`, that is a timeout.
    fn discard_replies(&mut self, deadline: Instant) -> Result<()> {
        let mut buf = [0; MAX_REPORT_LEN];
        while Instant::now() < deadline {
            match self.receive(&mut buf, Duration::ZERO) {
                Ok(report) => self.take_proof(report),
                Err(Error::Timeout) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        Err(Error::Timeout)
    }

    /// Returns the next event, waiting at most `timeout`. It sends nothing, and
    /// replies that come meanwhile are thrown away. After [`MAX_IGNORED_REPORTS`]
    /// of them it returns [`DeviceEvent::OtherProgram`], so that the caller comes
    /// back for what is left, which may hold a status.
    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0; MAX_REPORT_LEN];
        for _ in 0..MAX_IGNORED_REPORTS {
            if let Some(event) = self.events.pop_front() {
                return Ok(Some(event));
            }
            if std::mem::take(&mut self.is_unanswered) {
                self.is_online = false;
                return Ok(Some(DeviceEvent::Disconnected));
            }
            // After the timeout the reports that already arrived are still read,
            // more than one: a report left in the transport may have no OS event to
            // announce it.
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.receive(&mut buf, remaining) {
                Ok(report) => self.take_proof(report),
                Err(Error::Timeout) => return Ok(None),
                Err(error) => return Err(error),
            }
        }
        Ok(Some(DeviceEvent::OtherProgram))
    }

    /// Reads one report into `buf` and returns it; a status is kept as an event.
    fn receive<'a>(
        &mut self,
        buf: &'a mut [u8; MAX_REPORT_LEN],
        timeout: Duration,
    ) -> Result<&'a [u8]> {
        let len = self.transport.read(buf, timeout)?;
        let report = buf.get(..len).unwrap_or_default();
        if let Some(status) = decode_status(report) {
            self.take_status(status);
        }
        Ok(report)
    }

    /// Keeps an event if `report`, which answers no request of ours any more, is a
    /// reply or tells that the pairs were switched, and proves that the keyboard is
    /// awake.
    fn take_proof(&mut self, report: &[u8]) {
        let reply = decode_reply(report);
        let is_switch = matches!(decode_status(report), Some(Status::PairsSwitched(_)));
        let is_proof = match self.proof {
            Proof::NotNeeded | Proof::Given => false,
            Proof::Wanted => reply.is_some() || is_switch,
            Proof::AnswerWanted => encode_read(self.link, Block::Info, 0)
                .is_ok_and(|request| reply.is_some_and(|it| it.data_for(&request).is_some())),
        };
        if is_proof {
            self.proof = Proof::Given;
            self.is_unanswered = false;
            self.is_online = true;
            self.events.push_back(DeviceEvent::Heard);
        }
    }

    /// Keeps `status` as an event, if it is one.
    ///
    /// Moving the switch sends `Moved` on one collection and `Gone` on the other.
    /// Read as `Gone`, `Moved` they give two [`DeviceEvent::Disconnected`]. That
    /// is harmless: the second changes nothing in a caller that knows the first,
    /// and may only make it look for the keyboard on the cable, as it should.
    ///
    /// `PairsSwitched` says nothing about the connection. Like a reply, it can only
    /// [prove](Self::take_proof) that the keyboard is awake.
    fn take_status(&mut self, status: Status) {
        // Replies and `Gone` come in order, on one collection. `Moved` comes on the
        // other one, so a reply that is read after it may be older.
        self.proof = match status {
            Status::PairsSwitched(are_on) => {
                self.events.push_back(DeviceEvent::PairsSwitched(are_on));
                return;
            }
            Status::Gone => Proof::Wanted,
            Status::Moved | Status::Awake => Proof::NotNeeded,
        };
        self.is_unanswered = false;
        self.is_told_gone = status != Status::Awake;
        let was_online = std::mem::replace(&mut self.is_online, status == Status::Awake);
        match status {
            // Also when the keyboard was asleep before: falling asleep is often
            // not reported.
            Status::Awake => self.events.push_back(DeviceEvent::Connected),
            // Also when the keyboard is known to be gone: only this event makes
            // the caller look for it on the cable.
            Status::Moved => self.events.push_back(DeviceEvent::Disconnected),
            Status::Gone if was_online => self.events.push_back(DeviceEvent::Disconnected),
            Status::Gone | Status::PairsSwitched(_) => {}
        }
    }
}

/// Tells whether `error` means that the keyboard answered but is not a known
/// model: asking again would not change that.
///
/// Core's [`Error`] has no kind of its own for it, because only discovery tells it
/// from the other protocol errors.
pub(crate) fn is_unknown_keyboard(error: &Error) -> bool {
    matches!(error, Error::Protocol { message } if message.starts_with(UNKNOWN_KEYBOARD))
}

/// Returns the error message for a `block` that is `stored` instead of `written`. Of
/// a long table it names only the first byte that differs, and of one that tells what
/// the user types only its position.
fn difference_after_write(block: Block, stored: &[u8], written: &[u8]) -> String {
    let mut pairs = stored.iter().zip(written).enumerate();
    let difference = pairs.find(|(_, (is, wanted))| is != wanted);
    match (block, difference) {
        (Block::Keys | Block::FnKeys, _) => {
            let position = first_difference(stored, written);
            format!("block {block:?} differs at position {position} after a write")
        }
        (Block::KeyColors, Some((offset, (is, wanted)))) => format!(
            "block {block:?} has 0x{is:02x} instead of 0x{wanted:02x} at offset {offset} after a write"
        ),
        _ => format!("block {block:?} is {stored:02x?} after a write"),
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use mygearpanel_core::{KeyWork, MediaKey, MockTransport, StoredWork};

    use super::*;
    use crate::captured;
    use crate::models::MODELS;
    use crate::records::{EMPTY, RESET, set_record};

    /// A transport on which replies to other programs do not end. A driver without
    /// a deadline fails the test after `MAX_READS` instead of hanging.
    struct BusyTransport {
        /// Whether one is also there when the driver does not wait.
        is_never_empty: bool,
        written: usize,
        /// How long the last read that waits was allowed to take.
        last_wait: Option<Duration>,
        reads: usize,
    }

    impl BusyTransport {
        const MAX_READS: usize = 200;
    }

    impl Transport for BusyTransport {
        fn write(&mut self, _report: &[u8]) -> Result<()> {
            self.written += 1;
            Ok(())
        }

        fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
            if timeout.is_zero() && !self.is_never_empty {
                return Err(Error::Timeout);
            }
            if !timeout.is_zero() {
                let last_wait = self.last_wait.replace(timeout);
                assert!(last_wait.is_none_or(|last| timeout < last));
            }
            self.reads += 1;
            assert!(self.reads <= Self::MAX_READS, "the driver has no deadline");
            thread::sleep(Duration::from_millis(5));
            let reply = [0x00, 0x55, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
            buf[..reply.len()].copy_from_slice(&reply);
            Ok(reply.len())
        }
    }

    /// Queues the replies on the cable to the requests that read or write `table`.
    fn push_replies(transport: &mut MockTransport, block: Block, table: &[u8], is_write: bool) {
        for offset in block.offsets(Link::Cable) {
            let mut reply = if is_write {
                encode_write(Link::Cable, block, table, offset).unwrap()
            } else {
                encode_read(Link::Cable, block, offset).unwrap()
            };
            reply[1] = 0x55;
            for (byte, value) in reply[9..].iter_mut().zip(&table[offset..]) {
                *byte = *value;
            }
            transport.push_timeout();
            transport.push_response(reply);
        }
    }

    /// Returns a keyboard on the cable that is awake.
    fn keyboard_on(transport: MockTransport) -> SonixKeyboard<MockTransport> {
        SonixKeyboard {
            channel: Channel::new(transport, Link::Cable),
            info: info_of(MODELS[0]),
            is_waiting: false,
        }
    }

    #[test]
    fn try_request_in_a_stream_of_other_replies_ends_at_the_deadline() {
        // In the second case the replies never stop, so nothing may be sent: the
        // answer could not be told from an old one.
        for (is_never_empty, written) in [(false, 1), (true, 0)] {
            let transport = BusyTransport {
                is_never_empty,
                written: 0,
                last_wait: None,
                reads: 0,
            };
            let mut channel = Channel::new(transport, Link::Cable);
            let request = encode_read(Link::Cable, Block::Info, 0).unwrap();
            let deadline = Instant::now() + Duration::from_millis(100);

            let result = channel.try_request(&request, deadline);

            assert!(matches!(result, Err(Error::Timeout)));
            assert!(Instant::now() >= deadline);
            assert_eq!(channel.transport.written, written);
        }
    }

    #[test]
    fn change_table_that_would_reset_the_keyboard_is_refused_before_the_write() {
        for (block, table) in [
            (Block::Keys, captured::keys()),
            (Block::FnKeys, captured::fn_keys()),
        ] {
            for (key, record) in [
                (PartId(0x04), RESET),
                (PartId(0x04), EMPTY),
                (PartId(0x4C), EMPTY),
            ] {
                let mut transport = MockTransport::new();
                push_replies(&mut transport, block, &table, false);
                let mut keyboard = keyboard_on(transport);

                let result = keyboard.change_table(block, |current| {
                    let mut wanted = current.to_vec();
                    set_record(&mut wanted, key, record);
                    Ok(Some(wanted))
                });

                assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
                // It was only read.
                assert_eq!(keyboard.channel.transport.written().len(), 10);
            }
        }
    }

    #[test]
    fn change_key_writes_the_captured_table_with_one_other_record() {
        // S is at position 50 and becomes the mute key.
        let captured = captured::fn_keys();
        let mut wanted = captured.clone();
        wanted[200..204].copy_from_slice(&[0x03, 0xE2, 0x00, 0x00]);
        let mut transport = MockTransport::new();
        push_replies(&mut transport, Block::FnKeys, &captured, false);
        push_replies(&mut transport, Block::FnKeys, &wanted, true);
        push_replies(&mut transport, Block::FnKeys, &wanted, false);
        let mut keyboard = keyboard_on(transport);

        let outcome = keyboard
            .change_key(&KeyChange {
                layer: KeyLayer::WithFn,
                part: PartId(0x16),
                seen: StoredWork::Default,
                wanted: Some(KeyWork::Media(MediaKey::Mute)),
            })
            .unwrap();

        assert_eq!(outcome, TableOutcome::Stored);
        let reports = keyboard.channel.transport.written();
        let writes = reports.iter().filter(|report| report[2] == 0x26);
        let written: Vec<u8> = writes
            .flat_map(|report| &report[9..9 + usize::from(report[3])])
            .copied()
            .collect();
        assert_eq!(written, wanted);
    }
}
