//! Keyboards that MyGearPanel controls while it runs
//! ([`Device::computer_control`](mygearpanel_core::Device::computer_control)): when the worker takes and gives back the
//! control, and what follows from the G keys and the wheel.
//!
//! It takes the control only when the user switched it on. It gives it back
//! when that is switched off, when the desktop is locked or the computer goes
//! to sleep, and at the exit. While the vendor application runs the keyboard
//! is closed. A keyboard forgotten in the control of the computer takes it
//! back itself, because nobody tells it any more that the computer is there.
//!
//! The only timer is that sign of life
//! ([`ComputerControl::keep_alive_every`]). No key and no button is written
//! to the log.

use std::fmt;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Brightness, ComputerControl, Error, InputEvent, LightFrame, PartId, Result, Setting,
};

use super::{
    Command, DeviceFailure, Environment, FailedAction, FailureReason, Msg, Slot, Worker,
    is_link_error, outcome,
};
use crate::control::{Output, WheelAction, WheelFilter, g_key_code};

/// How long after a failure the control is tried again: once after each of
/// them, then not until something changes.
const RETRY_AFTER: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(5)];

/// How much one step of the wheel changes the brightness, in percent.
const BRIGHTNESS_STEP: i32 = 5;

/// The control over one keyboard.
#[derive(Debug, Default)]
pub(super) struct Controlled {
    /// `None` while the keyboard controls itself.
    session: Option<Session>,
    /// How often it failed in a row.
    failures: usize,
    /// When it is tried again after a failure.
    retry_at: Option<Instant>,
}

/// The time while the computer is in control.
struct Session {
    /// What the lights show.
    shown: Option<LightFrame>,
    /// Whether that is what the user chose last. It saves building the frame
    /// on every turn of the worker, which each key press causes.
    is_current: bool,
    /// When the keyboard must hear from the computer.
    keep_alive_at: Instant,
    wheel: WheelFilter,
    /// The keys that Windows thinks are down, with the buttons that hold them.
    held: Vec<(PartId, u16)>,
}

/// Without the keys that are down.
impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("keep_alive_at", &self.keep_alive_at)
            .finish_non_exhaustive()
    }
}

impl Controlled {
    /// Returns when the worker has something to do for the keyboard.
    pub(super) fn wakes_at(&self) -> Option<Instant> {
        self.session.as_ref().map_or(self.retry_at, |session| {
            let wheel = session.wheel.due();
            Some(wheel.map_or(session.keep_alive_at, |due| due.min(session.keep_alive_at)))
        })
    }

    /// Allows it again after failures.
    pub(super) fn forgive(&mut self) {
        self.failures = 0;
        self.retry_at = None;
    }

    /// Makes the lights follow choices of the user that changed.
    pub(super) const fn refresh(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.is_current = false;
        }
    }

    fn may_start(&self, now: Instant) -> bool {
        match self.retry_at {
            Some(due) => now >= due,
            None => self.failures == 0,
        }
    }
}

/// Runs `action` on the control of an open device.
fn with_control<R>(
    slot: &mut Slot,
    action: impl FnOnce(&mut dyn ComputerControl) -> Result<R>,
) -> Result<R> {
    slot.device
        .as_mut()
        .and_then(|device| device.computer_control())
        .map_or(Err(Error::Disconnected), action)
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Takes or gives back the control where that changed, shows the lights
    /// and does what is due.
    pub(super) fn run_controls(&mut self) {
        for index in 0..self.slots.len() {
            if self.slots[index].layout.is_none() {
                continue;
            }
            let has_session = self.slots[index].controlled.session.is_some();
            match (self.wants_control(index), has_session) {
                (false, true) => self.stop_control(index),
                // Without the device a retry would never come true.
                (false, false) => self.slots[index].controlled.forgive(),
                (true, false) => {
                    if self.slots[index].controlled.may_start(self.now) {
                        self.start_control(index);
                    }
                }
                (true, true) => self.serve_control(index),
            }
        }
    }

    /// Whether MyGearPanel should control the keyboard now.
    fn wants_control(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        !self.session_paused
            && slot.connected
            && slot.device.is_some()
            && self
                .control_configs
                .get(&slot.key)
                .is_some_and(|config| config.enabled)
    }

    fn start_control(&mut self, index: usize) {
        // Its vendor application would fight for the control.
        self.check_vendor_apps(self.now);
        if !self.wants_control(index) {
            return;
        }
        let slot = &mut self.slots[index];
        let started = with_control(slot, |control| {
            control.start().map(|()| control.keep_alive_every())
        });
        self.log.note(|| match &started {
            Ok(_) => "start control: ok".to_owned(),
            Err(error) => format!("start control: {error}"),
        });
        match started {
            Ok(every) => {
                self.slots[index].controlled.session = Some(Session {
                    shown: None,
                    is_current: false,
                    keep_alive_at: self.now + every,
                    wheel: WheelFilter::default(),
                    held: Vec::new(),
                });
                self.serve_control(index);
            }
            Err(error) => self.control_failed(index, &error),
        }
    }

    /// Shows new colors, gives the sign of life and turns what the wheel
    /// gathered into an action.
    fn serve_control(&mut self, index: usize) {
        if let Err(error) = self.try_serve(index) {
            self.log.note(|| format!("control: {error}"));
            self.control_failed(index, &error);
        }
    }

    fn try_serve(&mut self, index: usize) -> Result<()> {
        let now = self.now;
        let slot = &mut self.slots[index];
        let is_due = |session: &Session| now >= session.keep_alive_at;
        if slot.controlled.session.as_ref().is_some_and(is_due) {
            // What the user did while a reply was awaited lies in the driver
            // now, and nothing would wake the worker for it.
            self.events_waiting = true;
            let (is_ours, every) = with_control(slot, |control| {
                let is_ours = match control.keep_alive() {
                    Err(Error::Timeout) => control.keep_alive(),
                    result => result,
                }?;
                Ok((is_ours, control.keep_alive_every()))
            })?;
            if !is_ours {
                // The driver forgets the buttons that were down.
                self.release_keys(index);
                with_control(&mut self.slots[index], |control| control.start())?;
            }
            let slot = &mut self.slots[index];
            if let Some(session) = slot.controlled.session.as_mut() {
                session.keep_alive_at = now + every;
                if !is_ours {
                    session.shown = None;
                    session.is_current = false;
                }
            }
        }
        self.show_lights(index)?;
        let slot = &mut self.slots[index];
        slot.controlled.forgive();
        let turned = slot
            .controlled
            .session
            .as_mut()
            .and_then(|session| session.wheel.take(now));
        if let Some(steps) = turned {
            let action = self
                .control_configs
                .get(&slot.key)
                .map_or_else(WheelAction::default, |config| config.wheel);
            self.turn_wheel(index, action, steps);
        }
        Ok(())
    }

    /// Shows the colors the user chose, if they changed.
    fn show_lights(&mut self, index: usize) -> Result<()> {
        let slot = &mut self.slots[index];
        let (Some(layout), Some(session), Some(config)) = (
            slot.layout,
            slot.controlled.session.as_mut(),
            self.control_configs.get(&slot.key),
        ) else {
            return Ok(());
        };
        if session.is_current {
            return Ok(());
        }
        let frame = config.frame(layout);
        if session.shown.as_ref() != Some(&frame) {
            self.events_waiting = true;
            with_control(slot, |control| match control.show(&frame) {
                Err(Error::Timeout) => control.show(&frame),
                result => result,
            })?;
        }
        if let Some(session) = slot.controlled.session.as_mut() {
            session.shown = Some(frame);
            session.is_current = true;
        }
        Ok(())
    }

    /// Gives the control back and lets go of the keys that are held.
    pub(super) fn stop_control(&mut self, index: usize) {
        self.release_keys(index);
        let slot = &mut self.slots[index];
        if slot.controlled.session.take().is_none() || slot.device.is_none() {
            return;
        }
        let stopped = with_control(slot, |control| control.stop());
        self.log
            .note(|| format!("stop control: {}", outcome(&stopped)));
    }

    /// Ends the control after `error`. The user hears of it once nothing is
    /// tried any more.
    fn control_failed(&mut self, index: usize, error: &Error) {
        self.stop_control(index);
        let key = self.slots[index].key;
        let controlled = &mut self.slots[index].controlled;
        let delay = RETRY_AFTER.get(controlled.failures);
        controlled.failures += 1;
        controlled.retry_at = delay.map(|&delay| self.now + delay);
        let is_last = delay.is_none();
        if is_link_error(error) {
            self.lose_link(index, error);
        } else if is_last {
            self.report(Msg::ApplyFailed(DeviceFailure {
                device: key,
                action: FailedAction::TakeControl,
                setting: None,
                reason: FailureReason::from_error(error),
            }));
        }
    }

    /// Does what the user wants from a button or the wheel.
    pub(super) fn take_input(&mut self, index: usize, input: InputEvent) {
        let slot = &mut self.slots[index];
        let (Some(layout), Some(session)) = (slot.layout, slot.controlled.session.as_mut()) else {
            return;
        };
        match input {
            InputEvent::Down(part) => {
                let position = layout.macro_keys.iter().position(|&key| key == part);
                if let Some(code) = position.and_then(g_key_code) {
                    session.held.push((part, code));
                    self.environment.send_output(&[Output::KeyDown(code)]);
                }
            }
            InputEvent::Up(part) => {
                let is_held = |&(held, _): &(PartId, u16)| held == part;
                if let Some(at) = session.held.iter().position(is_held) {
                    let (_, code) = session.held.swap_remove(at);
                    self.environment.send_output(&[Output::KeyUp(code)]);
                }
            }
            InputEvent::Wheel(steps) => {
                let action = self
                    .control_configs
                    .get(&slot.key)
                    .map_or_else(WheelAction::default, |config| config.wheel);
                session.wheel.add(steps, self.now, action.gather());
            }
        }
    }

    /// Lets go of every key a button holds: its release will not be heard.
    pub(super) fn release_keys(&mut self, index: usize) {
        let Some(session) = self.slots[index].controlled.session.as_mut() else {
            return;
        };
        let ups: Vec<Output> = session
            .held
            .drain(..)
            .map(|(_, code)| Output::KeyUp(code))
            .collect();
        if !ups.is_empty() {
            self.environment.send_output(&ups);
        }
    }

    fn turn_wheel(&mut self, index: usize, action: WheelAction, steps: i32) {
        if action != WheelAction::KeyBrightness {
            let outputs = action.outputs(steps);
            if !outputs.is_empty() {
                self.environment.send_output(&outputs);
            }
            return;
        }
        let slot = &self.slots[index];
        let kept = slot.kept.iter().flatten();
        let Some(current) = kept.into_iter().find_map(|setting| match setting {
            Setting::Brightness(brightness) => Some(brightness.get()),
            _ => None,
        }) else {
            return;
        };
        let full = i32::from(Brightness::MAX);
        let wanted = i32::from(current)
            .saturating_add(steps.saturating_mul(BRIGHTNESS_STEP))
            .clamp(0, full);
        if let Some(brightness) = u8::try_from(wanted)
            .ok()
            .filter(|&wanted| wanted != current)
            .and_then(|wanted| Brightness::new(wanted).ok())
        {
            let key = slot.key;
            self.queue(Command::Apply(key, Setting::Brightness(brightness)));
            // The next turn sends it, so the worker must not sleep now.
            self.events_waiting = true;
        }
    }
}
