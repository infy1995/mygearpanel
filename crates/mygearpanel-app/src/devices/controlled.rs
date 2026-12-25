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
//! The timers are that sign of life
//! ([`ComputerControl::keep_alive_every`]) and, for a moment after the user did
//! something, the gathering of wheel steps and the repeat of a held key. After
//! a failure it waits to try again. No key and no button is written to the log.

use std::fmt;
use std::mem;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Brightness, ComputerControl, Error, InputEvent, KeyboardLayout, LightFrame, PartId, Result,
    Setting, Shortcut,
};

use super::{
    Command, DeviceFailure, Environment, FailedAction, FailureReason, Msg, Slot, Worker,
    is_link_error, outcome,
};
use crate::control::{ControlConfig, Output, WheelAction, WheelFilter};
use crate::key_actions::{KeyAction, KeyFunction, REPEAT_AFTER, code_of};

/// How long after a failure the control is tried again: once after each of
/// them, then not until something changes.
const RETRY_AFTER: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(5)];

/// How much one step of the wheel changes the brightness, in percent.
const BRIGHTNESS_STEP: i32 = 5;

/// How many of these steps a held key makes each time it repeats.
const HELD_KEY_STEPS: i32 = 2;

/// The control over one keyboard.
#[derive(Debug, Default)]
pub(super) struct Controlled {
    /// `None` while the keyboard controls itself.
    session: Option<Session>,
    /// How often it failed in a row.
    failures: usize,
    /// When it is tried again after a failure.
    retry_at: Option<Instant>,
    /// Whether the user locked the shortcuts. It outlives a session: the
    /// lock is still on after a break.
    is_locked: bool,
}

/// The time while the computer is in control.
struct Session {
    /// What the lights show.
    shown: Option<LightFrame>,
    /// The keys the keyboard was last asked not to type.
    taken: Option<Vec<PartId>>,
    /// The shortcuts that do not work.
    locked: Option<Vec<Shortcut>>,
    /// Whether the log says that the keyboard keeps its keys.
    has_noted_keys: bool,
    /// Whether the log says that the keyboard refused a lock.
    has_noted_lock: bool,
    /// Whether these three are what the user chose last. It saves building
    /// them on every turn of the worker, which each key press causes.
    is_current: bool,
    /// When the keyboard must hear from the computer.
    keep_alive_at: Instant,
    wheel: WheelFilter,
    /// The buttons that hold keys of Windows down, with their virtual-key
    /// codes in the order they went down.
    held: Vec<(PartId, Vec<u16>)>,
    /// What the button pressed last does again while it is held.
    repeat: Option<Repeat>,
}

/// An action that repeats while a button is held.
struct Repeat {
    part: PartId,
    action: KeyAction,
    at: Instant,
    every: Duration,
}

impl Session {
    fn new(keep_alive_at: Instant) -> Self {
        Self {
            shown: None,
            taken: None,
            locked: None,
            has_noted_keys: false,
            has_noted_lock: false,
            is_current: false,
            keep_alive_at,
            wheel: WheelFilter::default(),
            held: Vec::new(),
            repeat: None,
        }
    }

    /// Returns what lets go of the keys `part` holds, last one first. A key
    /// that another button holds too stays down.
    fn release(&mut self, part: PartId) -> Vec<Output> {
        let Some(at) = self.held.iter().position(|(held, _)| *held == part) else {
            return Vec::new();
        };
        let (_, codes) = self.held.swap_remove(at);
        codes
            .into_iter()
            .rev()
            .filter(|code| !self.held.iter().any(|(_, others)| others.contains(code)))
            .map(Output::KeyUp)
            .collect()
    }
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
            let repeat = session.repeat.as_ref().map(|repeat| repeat.at);
            [Some(session.keep_alive_at), session.wheel.due(), repeat]
                .into_iter()
                .flatten()
                .min()
        })
    }

    /// Returns what stays when the same keyboard is found again.
    pub(super) fn for_new_slot(&self) -> Self {
        Self {
            is_locked: self.is_locked,
            ..Self::default()
        }
    }

    /// Tells whether the user locked the shortcuts.
    #[cfg(test)]
    pub(super) const fn is_locked(&self) -> bool {
        self.is_locked
    }

    /// Allows it again after failures.
    pub(super) fn forgive(&mut self) {
        self.failures = 0;
        self.retry_at = None;
    }

    /// Makes the keyboard follow choices of the user that changed.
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
                self.slots[index].controlled.session = Some(Session::new(self.now + every));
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
                    session.taken = None;
                    session.locked = None;
                    session.is_current = false;
                }
            }
        }
        self.follow_choices(index)?;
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
        self.repeat_held(index);
        Ok(())
    }

    /// Takes the keys, locks the shortcuts and shows the colors the user
    /// chose, where that changed.
    fn follow_choices(&mut self, index: usize) -> Result<()> {
        let slot = &self.slots[index];
        let (Some(layout), Some(session), Some(config)) = (
            slot.layout,
            slot.controlled.session.as_ref(),
            self.control_configs.get(&slot.key),
        ) else {
            return Ok(());
        };
        if session.is_current {
            return Ok(());
        }
        let config = config.clone();
        let has_keys = self.follow_keys(index, config.taken_keys(layout))?;
        let is_locked = self.follow_lock(index, layout, &config)?;
        let frame = config.frame(layout, is_locked);
        let session = self.slots[index].controlled.session.as_ref();
        // A keyboard that took the control back refuses the keys too. Then it
        // also refuses the colors, and the control is taken again.
        if !has_keys || session.is_some_and(|session| session.shown.as_ref() != Some(&frame)) {
            self.events_waiting = true;
            self.ask_twice(index, |control| control.show(&frame))?;
        }
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            session.shown = Some(frame);
            session.is_current = true;
        }
        Ok(())
    }

    /// Keeps `keys` from typing, and no others. Returns `false` if the
    /// keyboard refused it just now; everything else works without it.
    fn follow_keys(&mut self, index: usize, keys: Vec<PartId>) -> Result<bool> {
        let session = self.slots[index].controlled.session.as_ref();
        let before = session.and_then(|session| session.taken.clone());
        if before.as_ref() == Some(&keys) {
            return Ok(true);
        }
        // What the user did while a reply was awaited lies in the driver.
        self.events_waiting = true;
        // The release of a key that types again would not be heard.
        self.release_keys(index);
        let refusal = match self.ask_twice(index, |control| control.take_keys(&keys)) {
            Err(error @ Error::Protocol { .. }) => Some(error),
            result => {
                result?;
                None
            }
        };
        if refusal.is_none() {
            // Windows does not hear the release of a key that was held.
            let before = before.unwrap_or_default();
            let ups: Vec<Output> = keys
                .iter()
                .filter(|key| !before.contains(key))
                .filter_map(|&key| code_of(key))
                .map(Output::KeyUp)
                .collect();
            self.send_to_windows(&ups);
        }
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            session.taken = Some(keys);
            if let Some(error) = &refusal
                && !mem::replace(&mut session.has_noted_keys, true)
            {
                self.log.note(|| format!("take keys: {error}"));
            }
        }
        Ok(refusal.is_none())
    }

    /// Locks the shortcuts of `config` if the user wants them locked. Returns
    /// whether some are locked now; everything else works without the lock.
    fn follow_lock(
        &mut self,
        index: usize,
        layout: &KeyboardLayout,
        config: &ControlConfig,
    ) -> Result<bool> {
        let controlled = &mut self.slots[index].controlled;
        controlled.is_locked &= config.has_lock(layout) && !config.shortcuts.is_empty();
        let wanted: Vec<Shortcut> = if controlled.is_locked {
            config.shortcuts.iter().copied().collect()
        } else {
            Vec::new()
        };
        let session = controlled.session.as_ref();
        let before = session.and_then(|session| session.locked.clone());
        if before.as_ref() == Some(&wanted) {
            return Ok(!wanted.is_empty());
        }
        self.events_waiting = true;
        let refusal = match self.ask_twice(index, |control| control.lock_shortcuts(&wanted)) {
            Err(error @ Error::Protocol { .. }) => Some(error),
            result => {
                result?;
                None
            }
        };
        let locked = if refusal.is_some() {
            before.unwrap_or_default()
        } else {
            wanted
        };
        let is_locked = !locked.is_empty();
        let controlled = &mut self.slots[index].controlled;
        if refusal.is_some() {
            controlled.is_locked = is_locked;
        }
        if let Some(session) = controlled.session.as_mut() {
            session.locked = Some(locked);
            // Once only: more lines would tell when the button was pressed.
            if let Some(error) = &refusal
                && !mem::replace(&mut session.has_noted_lock, true)
            {
                self.log.note(|| format!("lock shortcuts: {error}"));
            }
        }
        Ok(is_locked)
    }

    /// Runs `action` on the control, once more if no answer came.
    fn ask_twice(
        &mut self,
        index: usize,
        action: impl Fn(&mut dyn ComputerControl) -> Result<()>,
    ) -> Result<()> {
        with_control(&mut self.slots[index], |control| match action(control) {
            Err(Error::Timeout) => action(control),
            result => result,
        })
    }

    /// Does again what a held button does, once that is due.
    fn repeat_held(&mut self, index: usize) {
        let now = self.now;
        let session = self.slots[index].controlled.session.as_mut();
        let Some(repeat) = session.and_then(|session| session.repeat.as_mut()) else {
            return;
        };
        if now < repeat.at {
            return;
        }
        repeat.at = now + repeat.every;
        let action = repeat.action;
        match action {
            KeyAction::Press(press) => {
                // Only the key itself, as a real keyboard does it.
                let last = press.codes().last().map(|&code| Output::KeyDown(code));
                self.send_to_windows(last.as_slice());
            }
            KeyAction::Function(function) => self.do_function(index, function, HELD_KEY_STEPS),
            KeyAction::Nothing => {}
        }
    }

    /// Sends `outputs` to Windows, after the key-ups that it did not take
    /// before. Those it does not take now are kept.
    fn send_to_windows(&mut self, outputs: &[Output]) {
        let kept = mem::take(&mut self.unsent_ups);
        let mut all: Vec<Output> = kept.into_iter().map(Output::KeyUp).collect();
        all.extend_from_slice(outputs);
        if all.is_empty() || self.environment.send_output(&all) {
            return;
        }
        for output in all {
            if let Output::KeyUp(code) = output
                && !self.unsent_ups.contains(&code)
            {
                self.unsent_ups.push(code);
            }
        }
    }

    /// Sends the key-ups again that Windows did not take.
    pub(super) fn send_unsent_ups(&mut self) {
        self.send_to_windows(&[]);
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
                let action = self
                    .control_configs
                    .get(&slot.key)
                    .and_then(|config| config.action_of(layout, part));
                let Some(action) = action else {
                    return;
                };
                if let KeyAction::Press(press) = action {
                    let held = session.held.iter().flat_map(|(_, codes)| codes);
                    let held: Vec<u16> = held.copied().collect();
                    if press.is_locked(&held, session.locked.as_deref().unwrap_or_default()) {
                        return;
                    }
                }
                session.repeat = action.repeats_every().map(|every| Repeat {
                    part,
                    action,
                    at: self.now + REPEAT_AFTER,
                    every,
                });
                match action {
                    KeyAction::Nothing => {}
                    KeyAction::Press(press) => {
                        let codes = press.codes();
                        let downs: Vec<Output> =
                            codes.iter().map(|&code| Output::KeyDown(code)).collect();
                        session.held.push((part, codes));
                        self.send_to_windows(&downs);
                    }
                    KeyAction::Function(function) => self.do_function(index, function, 1),
                }
            }
            InputEvent::Up(part) => {
                session.repeat.take_if(|repeat| repeat.part == part);
                let ups = session.release(part);
                self.send_to_windows(&ups);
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
        session.repeat = None;
        let mut ups = Vec::new();
        while let Some(part) = session.held.last().map(|(part, _)| *part) {
            ups.extend(session.release(part));
        }
        self.send_to_windows(&ups);
    }

    /// Does the work of a key that is a function; the brightness changes by
    /// `steps`.
    fn do_function(&mut self, index: usize, function: KeyFunction, steps: i32) {
        if let Some(code) = function.code() {
            let press = [Output::KeyDown(code), Output::KeyUp(code)];
            self.send_to_windows(&press);
            return;
        }
        match function {
            KeyFunction::BrighterKeys => self.turn_wheel(index, WheelAction::KeyBrightness, steps),
            KeyFunction::DimmerKeys => self.turn_wheel(index, WheelAction::KeyBrightness, -steps),
            KeyFunction::ShortcutLock => {
                let slot = &mut self.slots[index];
                let config = self.control_configs.get(&slot.key);
                if config.is_none_or(|config| config.shortcuts.is_empty()) {
                    return;
                }
                let controlled = &mut slot.controlled;
                controlled.is_locked = !controlled.is_locked;
                controlled.refresh();
                // The next turn tells the keyboard.
                self.events_waiting = true;
            }
            _ => {}
        }
    }

    fn turn_wheel(&mut self, index: usize, action: WheelAction, steps: i32) {
        if action != WheelAction::KeyBrightness {
            let outputs = action.outputs(steps);
            self.send_to_windows(&outputs);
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
