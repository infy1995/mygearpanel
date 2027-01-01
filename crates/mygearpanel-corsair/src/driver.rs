//! [`CorsairKeyboard`]: the [`Device`] driver for Corsair keyboards.

use std::collections::VecDeque;
use std::fmt;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Battery, BrightnessControl, Capabilities, ComputerControl, Connection, ControlCapabilities,
    Device, DeviceEvent, DeviceInfo, Error, FirmwarePart, FirmwareVersion, InputEvent,
    KeyboardLayout, LightFrame, LightingCapabilities, PartId, PartKind, PollingRate, Result,
    Setting, SettingKind, Shortcut, Transport, WaitHandle,
};

use crate::events::{BUTTONS, EVENT_LEN, KeyboardEvent, decode_event};
use crate::keys::{encode_close_keys, encode_open_keys, encode_taken_keys};
use crate::lighting::{encode_close_lighting, encode_frame, encode_open_lighting};
use crate::models::Model;
use crate::protocol::{
    Controller, Property, REPORT_LEN, decode_accepted, decode_brightness, decode_controller,
    decode_firmware_version, decode_polling_rate, decode_property, encode_keep_alive,
    encode_read_property, encode_set_brightness, encode_set_controller,
    encode_set_locked_shortcuts, encode_set_polling_rate, encode_set_shortcut_lock, is_reply_to,
    shortcut_bits,
};

/// Longest wait for a reply. The recorded keyboard answered within 31 ms.
const REPLY_TIMEOUT: Duration = Duration::from_millis(500);

/// The same while the control goes back: the end of the app waits for it.
const STOP_REPLY_TIMEOUT: Duration = Duration::from_millis(100);

/// Longest time the replies are waited for while the control goes back. What
/// is left then is still sent, but nothing waits for its reply.
///
/// It is enough for the keys, the lock and the control, each tried twice, at
/// a keyboard that does not answer: 6 requests, and before each of them the
/// wait for a reply that is still on its way.
const STOP_TIME: Duration = Duration::from_millis(1200);

/// Most reports thrown away before a request; it only stops a keyboard that
/// never runs out of them.
const MAX_STALE_REPORTS: u32 = 100;

/// How often the keyboard must hear from the computer. It took the control
/// back after about 60 s of silence and kept it away with 50 s.
const KEEP_ALIVE_EVERY: Duration = Duration::from_secs(50);

/// The settings the driver can change.
const SUPPORTED: [SettingKind; 2] = [SettingKind::PollingRate, SettingKind::Brightness];

/// What the driver did with the control over the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    /// It did not take it, or gave it back.
    NotTaken,
    /// It took it for one change of a setting and has not given it back yet.
    Borrowed,
    /// It keeps it until [`ComputerControl::stop`].
    Kept,
}

/// When the last report of the keys came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReportAge {
    /// Before the driver took the control, or never.
    Old,
    /// Since the driver took the control.
    Fresh,
}

/// A connected Corsair keyboard.
pub struct CorsairKeyboard<T: Transport> {
    transport: T,
    info: DeviceInfo,
    short_name: &'static str,
    layout: &'static KeyboardLayout,
    /// Whether the reply to the last request is still on its way. A reply does
    /// not name its property, so it could pass for the next answer.
    is_reply_missing: bool,
    /// Whether the driver took the control.
    control: Control,
    /// Whether a reply to another program was seen.
    has_company: bool,
    /// The keys kept from typing.
    taken: Vec<PartId>,
    /// The keys whose presses are told although they type; none unless asked
    /// for.
    watched: Vec<PartId>,
    /// The keys that type and whose release is reported.
    watched_releases: Vec<PartId>,
    /// Whether the keyboard may have keys that do not type. Only a reply
    /// says that it has none any more.
    may_have_silent_keys: bool,
    /// The bits of the shortcuts the lock of the keyboard had. `None` while
    /// the driver did not change the lock.
    shortcuts_before: Option<u8>,
    /// The buttons that are down.
    down: Vec<PartId>,
    /// The last report of the keys while the computer is in control. It holds
    /// what the user types and is only asked about keys that are taken or
    /// watched.
    last_keys: Option<[u8; EVENT_LEN]>,
    /// Whether that report tells what is down now.
    last_keys_age: ReportAge,
    /// The keys that were down, or may have been, when they stopped typing,
    /// until [`ComputerControl::take_keys`] could tell.
    taken_while_down: Vec<PartId>,
    /// When the control must be back, while it goes back.
    stop_by: Option<Instant>,
    /// What the user did and nobody collected yet, oldest first.
    inputs: VecDeque<InputEvent>,
}

/// Without the keys that are down, the events and the transport, which may
/// hold them too.
impl<T: Transport> fmt::Debug for CorsairKeyboard<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CorsairKeyboard")
            .field("info", &self.info)
            .field("control", &self.control)
            .finish_non_exhaustive()
    }
}

impl<T: Transport> CorsairKeyboard<T> {
    /// Wraps an already opened transport for a known Corsair `model`; sends
    /// nothing.
    #[must_use]
    pub fn new(transport: T, model: &Model) -> Self {
        Self {
            transport,
            short_name: model.short_name,
            info: DeviceInfo {
                vendor_id: crate::VENDOR_ID,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: model.kind,
            },
            layout: model.layout,
            is_reply_missing: false,
            control: Control::NotTaken,
            has_company: false,
            taken: Vec::new(),
            watched: Vec::new(),
            watched_releases: Vec::new(),
            may_have_silent_keys: false,
            shortcuts_before: None,
            down: Vec::new(),
            last_keys: None,
            last_keys_age: ReportAge::Old,
            taken_while_down: Vec::new(),
            stop_by: None,
            inputs: VecDeque::new(),
        }
    }

    /// Reads the polling rate of the keyboard.
    fn polling_rate(&mut self) -> Result<PollingRate> {
        decode_polling_rate(self.property(Property::PollingRate)?)
    }

    /// Changes the polling rate, unless the keyboard has it already: every
    /// change makes it leave the USB bus for a moment.
    fn set_polling_rate(&mut self, rate: PollingRate) -> Result<()> {
        if self.polling_rate()? == rate {
            // The change before may have failed to do it.
            return self.give_control_back();
        }
        let request = encode_set_polling_rate(rate)?;
        let mut is_sent = false;
        let result = self.with_control(|keyboard| {
            keyboard.send(&request)?;
            is_sent = true;
            decode_accepted(&request, &keyboard.receive(&request)?)
        });
        match result {
            // It took the rate and left, at the latest before it could get
            // the control back; it returns controlling itself.
            Err(Error::Disconnected) if is_sent => Ok(()),
            // Perhaps it is silent because it is about to leave.
            Err(Error::Timeout) if is_sent => match self.polling_rate() {
                Ok(current) if current == rate => unless_gone(self.give_control_back()),
                Err(Error::Disconnected) => Ok(()),
                _ => result,
            },
            _ => result,
        }
    }

    /// Runs `change` while the computer controls the keyboard, which refuses
    /// changes otherwise, and gives the control back, also after an error.
    ///
    /// If the computer has the control already, a program that was seen
    /// talking to the keyboard keeps it. Otherwise it was left behind, for
    /// example by a change whose last reply was lost, and is given back too.
    fn with_control(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        if self.control == Control::NotTaken {
            let controller = decode_controller(self.property(Property::Controller)?)?;
            // Set first: a request whose reply is lost may have worked.
            if controller == Controller::Keyboard || !self.has_company {
                self.control = Control::Borrowed;
            }
            if controller == Controller::Keyboard
                && let Err(error) = self.request(&encode_set_controller(Controller::Computer))
            {
                // The first error tells more than a second one.
                let _ = self.give_control_back();
                return Err(error);
            }
        }
        let changed = change(self);
        let given_back = self.give_control_back();
        changed.and(given_back)
    }

    /// Lets the keyboard control itself again, if the driver took the control
    /// for one change only.
    fn give_control_back(&mut self) -> Result<()> {
        if self.control == Control::Borrowed {
            let result = self.request(&encode_set_controller(Controller::Keyboard));
            // A keyboard that left the bus comes back controlling itself.
            if matches!(result, Ok(()) | Err(Error::Disconnected)) {
                self.control = Control::NotTaken;
            }
            result?;
        }
        Ok(())
    }

    /// Sends a request and checks that the keyboard accepted it.
    fn request(&mut self, request: &[u8; REPORT_LEN]) -> Result<()> {
        self.send(request)?;
        decode_accepted(request, &self.receive(request)?)
    }

    /// Opens a resource with the request `open`. A program that ended without
    /// closing it may have left it open; it is then closed first.
    fn open_with(&mut self, open: &[u8; REPORT_LEN], close: &[u8; REPORT_LEN]) -> Result<()> {
        match self.request(open) {
            Err(Error::Protocol { .. }) => {
                // Only the second try counts.
                let _ = self.request(close);
                self.request(open)
            }
            result => result,
        }
    }

    /// Runs `action`, once more if no answer came.
    fn try_twice(&mut self, action: impl Fn(&mut Self) -> Result<()>) -> Result<()> {
        match action(self) {
            Err(Error::Timeout) => action(self),
            result => result,
        }
    }

    /// Lets the keyboard type every key itself except `keys`. After
    /// [`Error::Protocol`] it types the same keys as before.
    fn write_taken_keys(&mut self, keys: &[PartId]) -> Result<()> {
        self.open_with(&encode_open_keys(), &encode_close_keys())?;
        let written = self.request(&encode_taken_keys(keys));
        match &written {
            Ok(()) => self.may_have_silent_keys = !keys.is_empty(),
            Err(Error::Protocol { .. }) => {}
            // It may have worked.
            Err(_) => self.may_have_silent_keys |= !keys.is_empty(),
        }
        let closed = match self.request(&encode_close_keys()) {
            // The keys are written; the next change closes them first.
            Err(Error::Protocol { .. }) => Ok(()),
            result => result,
        };
        written.and(closed)
    }

    /// Switches the shortcut lock off and brings back the shortcuts it had.
    fn restore_lock(&mut self) -> Result<()> {
        if let Some(bits) = self.shortcuts_before {
            self.request(&encode_set_shortcut_lock(false))?;
            self.request(&encode_set_locked_shortcuts(bits))?;
            self.shortcuts_before = None;
        }
        Ok(())
    }

    /// Lets all keys type, unlocks the shortcuts and gives the control back.
    fn end_control(&mut self) -> Result<()> {
        let mut restored = Ok(());
        if self.control == Control::Kept {
            if self.may_have_silent_keys {
                restored = self.try_twice(|keyboard| keyboard.write_taken_keys(&[]));
            }
            // The control goes back whatever happens here.
            restored = restored.and(self.try_twice(Self::restore_lock));
            self.control = Control::Borrowed;
        }
        self.taken.clear();
        self.watched.clear();
        self.watched_releases.clear();
        self.down.clear();
        self.last_keys = None;
        self.taken_while_down.clear();
        self.inputs.clear();
        let given_back = self.try_twice(Self::give_control_back);
        given_back.and(restored)
    }

    /// Returns which of `keys` were down in the last report.
    fn held_keys(&self, keys: &[PartId]) -> Vec<PartId> {
        let report = self.last_keys.as_ref();
        match report.and_then(|report| decode_event(report, keys)) {
            Some(KeyboardEvent::Down(mut down)) => {
                down.retain(|part| keys.contains(part));
                down
            }
            _ => Vec::new(),
        }
    }

    /// Tells that the change needs the control.
    fn check_control(&self) -> Result<()> {
        if self.control == Control::Kept {
            return Ok(());
        }
        Err(Error::Protocol {
            message: "the keyboard controls itself".to_owned(),
        })
    }

    /// Keeps what a report of the events collection says for
    /// [`Device::poll_event`]. Without the control the report is of no use.
    fn take_input(&mut self, report: &[u8]) {
        if self.control != Control::Kept {
            return;
        }
        match decode_event(report, &self.taken) {
            Some(KeyboardEvent::Down(down)) => {
                // Another key may have caused the report.
                let held = self.held_keys(&self.watched);
                let mut let_go = self.held_keys(&self.watched_releases);
                self.last_keys = report.try_into().ok();
                self.last_keys_age = ReportAge::Fresh;
                let before = std::mem::replace(&mut self.down, down);
                let released = before.iter().filter(|part| !self.down.contains(part));
                let pressed = self.down.iter().filter(|part| !before.contains(part));
                self.inputs.extend(released.copied().map(InputEvent::Up));
                self.inputs.extend(pressed.copied().map(InputEvent::Down));
                let mut typed = self.held_keys(&self.watched);
                typed.retain(|part| !held.contains(part) && !self.down.contains(part));
                let still_held = self.held_keys(&self.watched_releases);
                // Of a key that does not type the release is told above.
                let_go.retain(|part| !still_held.contains(part) && !before.contains(part));
                self.inputs.extend(typed.into_iter().map(InputEvent::Typed));
                self.inputs
                    .extend(let_go.into_iter().map(InputEvent::Released));
            }
            Some(KeyboardEvent::Wheel(steps)) => self.inputs.push_back(InputEvent::Wheel(steps)),
            None => {}
        }
    }

    /// Returns the value bytes of `property`.
    fn property(&mut self, property: Property) -> Result<[u8; 4]> {
        let request = encode_read_property(property);
        self.send(&request)?;
        decode_property(&self.receive(&request)?)
    }

    /// Sends `request` after throwing away the replies that nobody waits for
    /// any more.
    fn send(&mut self, request: &[u8; REPORT_LEN]) -> Result<()> {
        let mut wait_until = self.is_reply_missing.then(|| self.reply_deadline());
        for _ in 0..MAX_STALE_REPORTS {
            let mut buf = [0; REPORT_LEN];
            let wait = wait_until.map_or(Duration::ZERO, |until| {
                until.saturating_duration_since(Instant::now())
            });
            match self.transport.read(&mut buf, wait) {
                Ok(EVENT_LEN) => self.take_input(&buf[..EVENT_LEN]),
                Ok(_) => {
                    // At most one of them is our own late reply.
                    self.has_company |= !std::mem::take(&mut self.is_reply_missing);
                    wait_until = None;
                }
                Err(Error::Timeout) => break,
                Err(error) => return Err(error),
            }
        }
        self.is_reply_missing = false;
        self.transport.write(request)
    }

    /// Returns until when a reply is waited for.
    fn reply_deadline(&self) -> Instant {
        let now = Instant::now();
        match self.stop_by {
            Some(stop_by) => stop_by.min(now + STOP_REPLY_TIMEOUT),
            None => now + REPLY_TIMEOUT,
        }
    }

    /// Waits for the reply to `request`, at most until
    /// [`Self::reply_deadline`].
    fn receive(&mut self, request: &[u8; REPORT_LEN]) -> Result<Vec<u8>> {
        let deadline = self.reply_deadline();
        let mut buf = [0; REPORT_LEN];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let result = if remaining.is_zero() {
                Err(Error::Timeout)
            } else {
                self.transport.read(&mut buf, remaining)
            };
            let len = match result {
                Ok(len) => len,
                Err(error) => {
                    self.is_reply_missing = matches!(error, Error::Timeout);
                    return Err(error);
                }
            };
            let report = buf.get(..len).unwrap_or_default();
            if len == EVENT_LEN {
                self.take_input(report);
                continue;
            }
            if is_reply_to(request, report) {
                return Ok(report.to_vec());
            }
            self.has_company = true;
        }
    }
}

impl<T: Transport> Device for CorsairKeyboard<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &SUPPORTED
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        match setting {
            Setting::PollingRate(rate) => self.set_polling_rate(rate),
            Setting::Brightness(brightness) => {
                let request = encode_set_brightness(brightness);
                self.with_control(|keyboard| keyboard.request(&request))
            }
            Setting::Dpi(_)
            | Setting::DpiXy { .. }
            | Setting::DpiLevels(_)
            | Setting::LiftOff(_)
            | Setting::Surface(_)
            | Setting::Switches(_)
            | Setting::ScrollGuard(_)
            | Setting::Lighting(_)
            | Setting::Sleep(_)
            | Setting::Debounce(_)
            | Setting::StoredLight(_)
            | Setting::Headset(_) => Err(Error::UnsupportedSetting(setting.kind())),
        }
    }

    fn short_name(&self) -> Option<&'static str> {
        Some(self.short_name)
    }

    fn connection(&self) -> Connection {
        Connection::Wired
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: PollingRate::ALL.to_vec(),
            battery: false,
            oled: None,
            lighting: Some(LightingCapabilities {
                static_color: false,
                onboard: false,
                brightness: BrightnessControl::Independent,
                stored: None,
            }),
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: Vec::new(),
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        match kind {
            SettingKind::PollingRate => self.polling_rate().map(Setting::PollingRate).map(Some),
            SettingKind::Brightness => {
                let brightness = decode_brightness(self.property(Property::Brightness)?)?;
                Ok(Some(Setting::Brightness(brightness)))
            }
            _ => Err(Error::UnsupportedSetting(kind)),
        }
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(None)
    }

    fn tells_firmware(&self) -> bool {
        true
    }

    fn firmware(&mut self) -> Result<Vec<FirmwareVersion>> {
        let version = decode_firmware_version(self.property(Property::FirmwareVersion)?);
        Ok(vec![FirmwareVersion {
            part: FirmwarePart::Device,
            version,
        }])
    }

    /// The control collection only sends replies, also those to other
    /// programs. The events collection sends what the user does while the
    /// computer is in control.
    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0; REPORT_LEN];
        loop {
            if let Some(input) = self.inputs.pop_front() {
                return Ok(Some(DeviceEvent::Input(input)));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.transport.read(&mut buf, remaining) {
                Ok(EVENT_LEN) => self.take_input(&buf[..EVENT_LEN]),
                // Our own late reply.
                Ok(_) if self.is_reply_missing => self.is_reply_missing = false,
                Ok(_) => {
                    self.has_company = true;
                    return Ok(Some(DeviceEvent::OtherProgram));
                }
                Err(Error::Timeout) => return Ok(None),
                Err(error) => return Err(error),
            }
        }
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }

    fn keeps_settings(&self) -> bool {
        true
    }

    fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
        Some(self.layout)
    }

    fn computer_control(&mut self) -> Option<&mut dyn ComputerControl> {
        Some(self)
    }
}

impl<T: Transport> ComputerControl for CorsairKeyboard<T> {
    fn control_capabilities(&self) -> ControlCapabilities {
        ControlCapabilities {
            typing: true,
            keys: true,
            fixed_keys: true,
            shortcut_lock: true,
        }
    }

    fn keep_alive_every(&self) -> Option<Duration> {
        Some(KEEP_ALIVE_EVERY)
    }

    fn start(&mut self) -> Result<()> {
        if self.control == Control::Kept {
            return Ok(());
        }
        // Set first: a request whose reply is lost may have worked.
        self.control = Control::Borrowed;
        let started = self
            .request(&encode_set_controller(Controller::Computer))
            .and_then(|()| self.open_with(&encode_open_lighting(), &encode_close_lighting()));
        if started.is_ok() {
            self.control = Control::Kept;
            self.last_keys_age = ReportAge::Old;
        } else {
            // The first error tells more than a second one.
            let _ = self.give_control_back();
        }
        started
    }

    /// Waits at most `STOP_TIME` for replies. The shortcut lock is off after
    /// it, also if it was on before: a lock that a crash of this program left
    /// behind looks like one of the user, and a dead Windows key is worse than
    /// a lock to press again.
    fn stop(&mut self) -> Result<()> {
        self.stop_by = Some(Instant::now() + STOP_TIME);
        let stopped = self.end_control();
        self.stop_by = None;
        stopped
    }

    fn keep_alive(&mut self) -> Result<bool> {
        if self.control != Control::Kept {
            return Ok(false);
        }
        self.request(&encode_keep_alive())?;
        let controller = decode_controller(self.property(Property::Controller)?)?;
        if controller == Controller::Keyboard {
            self.control = Control::NotTaken;
            // The keys may still be held when they are taken again.
            let last_keys = self.last_keys;
            self.stop()?;
            self.last_keys = last_keys;
        }
        Ok(self.control == Control::Kept)
    }

    fn show(&mut self, frame: &LightFrame) -> Result<()> {
        self.check_control()?;
        self.request(&encode_frame(frame))
    }

    fn take_keys(&mut self, keys: &[PartId]) -> Result<Vec<PartId>> {
        self.check_control()?;
        let result = self.write_taken_keys(keys);
        if !matches!(result, Err(Error::Protocol { .. })) {
            let is_new = |key: &&PartId| !self.taken.contains(key);
            let new: Vec<PartId> = keys.iter().filter(is_new).copied().collect();
            // Windows got the press of a key that is held already.
            let held = self.held_keys(&new);
            self.down.extend(&held);
            let may_be_down = match self.last_keys_age {
                ReportAge::Fresh => held,
                ReportAge::Old => new,
            };
            self.taken_while_down.extend(may_be_down);
            // Also without a reply: the request may have worked.
            self.taken = keys.to_vec();
        }
        result.map(|()| std::mem::take(&mut self.taken_while_down))
    }

    fn may_have_silent_keys(&self) -> bool {
        self.may_have_silent_keys
    }

    /// Sends nothing: the events hold every key that is down, whether it types
    /// or not.
    fn watch_typing(&mut self, is_on: bool) {
        self.watched.clear();
        if is_on {
            let keys = self.layout.parts().filter(|part| {
                matches!(part.kind, PartKind::Key | PartKind::Fixed) && !BUTTONS.contains(&part.id)
            });
            self.watched.extend(keys.map(|part| part.id));
        } else {
            self.inputs
                .retain(|input| !matches!(input, InputEvent::Typed(_)));
        }
    }

    /// Sends nothing, as [`ComputerControl::watch_typing`].
    fn watch_releases(&mut self, keys: &[PartId]) {
        self.watched_releases = keys.to_vec();
    }

    fn lock_shortcuts(&mut self, shortcuts: &[Shortcut]) -> Result<()> {
        self.check_control()?;
        if self.shortcuts_before.is_none() {
            self.shortcuts_before = Some(self.property(Property::LockedShortcuts)?[0]);
        }
        if !shortcuts.is_empty() {
            self.request(&encode_set_locked_shortcuts(shortcut_bits(shortcuts)))?;
        }
        self.request(&encode_set_shortcut_lock(!shortcuts.is_empty()))
    }
}

/// Takes a keyboard that left the bus for a success.
fn unless_gone(result: Result<()>) -> Result<()> {
    match result {
        Err(Error::Disconnected) => Ok(()),
        other => other,
    }
}
