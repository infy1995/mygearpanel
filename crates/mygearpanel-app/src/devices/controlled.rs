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
//! something, the gathering of wheel steps and the repeat of a held key. A macro
//! has a timer while it plays, and a recording ends by itself. After a failure it
//! waits to try again. No key and no button is written to the log.
//!
//! While a macro is recorded all keys that type are taken from the keyboard, so
//! nothing is typed into Windows, and no key does its other work.

use std::fmt;
use std::mem;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Brightness, ComputerControl, Error, InputEvent, KeyboardLayout, LightFrame, PartId, Result,
    Setting, Shortcut,
};

use super::{
    Command, DeviceFailure, Environment, FailedAction, FailureReason, Msg, Shown, Slot, Worker,
    is_link_error, outcome,
};
use crate::control::{ControlConfig, Output, WheelAction, WheelFilter, typing_keys};
use crate::key_actions::{KeyAction, KeyFunction, KeyPress, REPEAT_AFTER, code_of};
use crate::macros::{Macro, PlayMode, Player, Recorder};
use crate::profiles::ProfileMsg;
use crate::settings_store::DeviceKey;

/// How long after a failure the control is tried again: once after each of
/// them, then not until something changes.
const RETRY_AFTER: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(5)];

/// How much one step of the wheel changes the brightness, in percent.
const BRIGHTNESS_STEP: i32 = 5;

/// How many of these steps a held key makes each time it repeats.
const HELD_KEY_STEPS: i32 = 2;

/// How long a macro is recorded at most: until then no key types.
pub(super) const MAX_RECORDING: Duration = Duration::from_secs(60);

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
    /// The buttons that hold keys of Windows down, themselves or with their
    /// macro, with the virtual-key codes in the order they went down.
    held: Vec<(PartId, Vec<u16>)>,
    /// What the button pressed last does again while it is held.
    repeat: Option<Repeat>,
    /// The macros being played, with their buttons.
    players: Vec<(PartId, Player)>,
    /// The macro being recorded.
    recording: Option<Recording>,
}

/// A macro being recorded.
struct Recording {
    /// The key it is for.
    part: PartId,
    recorder: Recorder,
    /// When it ends by itself; `None` until the keyboard stopped typing.
    ends_at: Option<Instant>,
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
            players: Vec::new(),
            recording: None,
        }
    }

    /// Returns when something is due.
    fn wakes_at(&self) -> Option<Instant> {
        let repeat = self.repeat.as_ref().map(|repeat| repeat.at);
        let recording = self.recording.as_ref();
        [
            Some(self.keep_alive_at),
            self.wheel.due(),
            repeat,
            recording.and_then(|recording| recording.ends_at),
        ]
        .into_iter()
        .flatten()
        .chain(self.players.iter().map(|(_, player)| player.due()))
        .min()
    }

    /// Tells whether `press` makes a locked shortcut, together with the keys
    /// that are held.
    fn is_locked(&self, press: KeyPress) -> bool {
        let held = self.held.iter().flat_map(|(_, codes)| codes);
        let held: Vec<u16> = held.copied().collect();
        press.is_locked(&held, self.locked.as_deref().unwrap_or_default())
    }

    /// Tells whether a button or a macro holds the key with this virtual-key
    /// code.
    fn holds(&self, code: u16) -> bool {
        self.held.iter().any(|(_, codes)| codes.contains(&code))
    }

    /// Stops the macro of `part` and returns what lets go of the keys `part`
    /// holds, last one first. A key that another button holds too stays down.
    fn release(&mut self, part: PartId) -> Vec<Output> {
        self.players.retain(|(playing, _)| *playing != part);
        let mut codes: Vec<u16> = Vec::new();
        for (_, held) in self.held.extract_if(.., |(held, _)| *held == part) {
            for code in held {
                if !codes.contains(&code) {
                    codes.push(code);
                }
            }
        }
        codes
            .into_iter()
            .rev()
            .filter(|&code| !self.holds(code))
            .map(Output::KeyUp)
            .collect()
    }

    /// Returns how the macro of `part` plays, if it does.
    fn plays(&self, part: PartId) -> Option<PlayMode> {
        let mut players = self.players.iter();
        let (_, player) = players.find(|(playing, _)| *playing == part)?;
        Some(player.played().mode)
    }

    /// Returns what the macros send now.
    fn play(&mut self, now: Instant) -> Vec<Output> {
        let mut players = mem::take(&mut self.players);
        let mut outputs = Vec::new();
        for (part, player) in &mut players {
            for step in player.play(now) {
                outputs.extend(self.play_step(*part, step));
            }
        }
        players.retain(|(_, player)| !player.is_over());
        self.players = players;
        outputs
    }

    /// Returns `step` of the macro of `part` if Windows shall get it: no key
    /// that makes a locked shortcut, and no release of a key that another
    /// button still holds.
    fn play_step(&mut self, part: PartId, step: Output) -> Option<Output> {
        match step {
            Output::KeyDown(code) => {
                if self.is_locked(KeyPress::new(code)) {
                    return None;
                }
                match self.held.iter_mut().find(|(held, _)| *held == part) {
                    Some((_, codes)) => codes.push(code),
                    None => self.held.push((part, vec![code])),
                }
            }
            Output::KeyUp(code) => {
                let at = self.held.iter().position(|(held, _)| *held == part)?;
                let codes = &mut self.held[at].1;
                let code_at = codes.iter().position(|&held| held == code)?;
                codes.remove(code_at);
                if codes.is_empty() {
                    self.held.swap_remove(at);
                }
                if self.holds(code) {
                    return None;
                }
            }
            Output::Scroll(_) | Output::ScrollSideways(_) => {}
        }
        Some(step)
    }

    /// Stops the macros that are not those of `config` any more. Returns what
    /// lets go of their keys.
    fn stop_changed_macros(
        &mut self,
        layout: &KeyboardLayout,
        config: &ControlConfig,
    ) -> Vec<Output> {
        let is_changed = |(part, player): &(PartId, Player)| {
            let is_macro = config.action_of(layout, *part) == Some(KeyAction::Macro);
            let changed = !is_macro || config.macros.get(part) != Some(player.played());
            changed.then_some(*part)
        };
        let changed: Vec<PartId> = self.players.iter().filter_map(is_changed).collect();
        changed
            .into_iter()
            .flat_map(|part| self.release(part))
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
        self.session
            .as_ref()
            .map_or(self.retry_at, Session::wakes_at)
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

    /// Tells whether a macro is being recorded.
    const fn is_recording(&self) -> bool {
        matches!(
            &self.session,
            Some(Session {
                recording: Some(_),
                ..
            })
        )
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
                self.end_recording(index);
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
        self.end_long_recording(index);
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
        self.play_macros(index);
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
        let has_keys = self.follow_keys_of(index, layout, &config)?;
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            let ups = session.stop_changed_macros(layout, &config);
            self.send_to_windows(&ups);
        }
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

    /// Keeps the keys from typing that `config` changes, or all of them for a
    /// recording. Returns `false` if the keyboard refused it just now.
    fn follow_keys_of(
        &mut self,
        index: usize,
        layout: &KeyboardLayout,
        config: &ControlConfig,
    ) -> Result<bool> {
        if self.slots[index].controlled.is_recording() {
            if self.follow_keys(index, typing_keys(layout).collect())? {
                let session = self.slots[index].controlled.session.as_mut();
                if let Some(recording) = session.and_then(|session| session.recording.as_mut()) {
                    recording.ends_at.get_or_insert(self.now + MAX_RECORDING);
                }
                return Ok(true);
            }
            // It would type everything into Windows.
            self.end_recording(index);
        }
        self.follow_keys(index, config.taken_keys(layout))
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
        let before = before.unwrap_or_default();
        let typing_again = before.iter().filter(|key| !keys.contains(key));
        self.release_parts(index, typing_again);
        let result = self.ask_twice(index, |control| control.take_keys(&keys));
        let refusal = match result {
            Ok(down) => {
                // Windows does not hear the release of a key that is held.
                let codes = down.into_iter().filter_map(code_of);
                let ups: Vec<Output> = codes.map(Output::KeyUp).collect();
                self.send_to_windows(&ups);
                None
            }
            Err(error @ Error::Protocol { .. }) => Some(error),
            Err(error) => return Err(error),
        };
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
    fn ask_twice<R>(
        &mut self,
        index: usize,
        action: impl Fn(&mut dyn ComputerControl) -> Result<R>,
    ) -> Result<R> {
        with_control(&mut self.slots[index], |control| match action(control) {
            Err(Error::Timeout) => action(control),
            result => result,
        })
    }

    /// Does again what a held button does, once that is due.
    fn repeat_held(&mut self, index: usize) {
        let now = self.now;
        let Some(session) = self.slots[index].controlled.session.as_mut() else {
            return;
        };
        let Some(repeat) = session.repeat.as_mut().filter(|repeat| now >= repeat.at) else {
            return;
        };
        repeat.at = now + repeat.every;
        let action = repeat.action;
        match action {
            // A macro may hold the other key of a locked shortcut by now.
            KeyAction::Press(press) if session.is_locked(press) => {}
            KeyAction::Press(press) => {
                // Only the key itself, as a real keyboard does it.
                let last = press.codes().last().map(|&code| Output::KeyDown(code));
                self.send_to_windows(last.as_slice());
            }
            KeyAction::Function(function) => self.do_function(index, function, HELD_KEY_STEPS),
            KeyAction::Nothing | KeyAction::Macro => {}
        }
    }

    /// Sends the keys of the macros that are due.
    fn play_macros(&mut self, index: usize) {
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            let outputs = session.play(self.now);
            self.send_to_windows(&outputs);
        }
    }

    /// Starts the macro of `part`, whose key went down, or stops one that
    /// plays until then.
    fn press_macro(&mut self, index: usize, part: PartId) {
        let slot = &mut self.slots[index];
        let Some(session) = slot.controlled.session.as_mut() else {
            return;
        };
        match session.plays(part) {
            Some(PlayMode::UntilPressed) => {
                let ups = session.release(part);
                self.send_to_windows(&ups);
            }
            Some(PlayMode::Once | PlayMode::WhileHeld) => {}
            None => {
                let config = self.control_configs.get(&slot.key);
                let recorded = config.and_then(|config| config.macros.get(&part));
                if let Some(recorded) = recorded.filter(|recorded| !recorded.is_empty()) {
                    let player = Player::new(recorded.clone(), self.now);
                    session.players.push((part, player));
                    self.play_macros(index);
                }
            }
        }
    }

    /// Starts recording the macro of `part` of the keyboard `key`. If that is
    /// not possible, the app hears at once that it ended.
    pub(super) fn start_recording(&mut self, key: DeviceKey, part: PartId) {
        self.stop_recording();
        let index = self.slots.iter().position(|slot| slot.key == key);
        if let Some(index) = index.filter(|&index| self.slots[index].controlled.session.is_some()) {
            // Their releases are recorded and do nothing.
            self.release_keys(index);
            let controlled = &mut self.slots[index].controlled;
            if let Some(session) = controlled.session.as_mut() {
                session.recording = Some(Recording {
                    part,
                    recorder: Recorder::default(),
                    ends_at: None,
                });
            }
            // The next turn takes the keys from the keyboard.
            controlled.refresh();
        } else {
            self.report(Msg::MacroRecorded(key, part, Macro::default()));
        }
    }

    /// Ends what the profile in force until now does on the keyboard `key`:
    /// the keys that are held and the wheel may have other work in the next
    /// one.
    pub(super) fn switch_profile(&mut self, key: DeviceKey) {
        if let Some(index) = self.slots.iter().position(|slot| slot.key == key) {
            self.end_recording(index);
            self.release_keys(index);
            if let Some(session) = self.slots[index].controlled.session.as_mut() {
                session.wheel = WheelFilter::default();
            }
        }
    }

    /// Ends the recording, if there is one.
    pub(super) fn stop_recording(&mut self) {
        for index in 0..self.slots.len() {
            self.end_recording(index);
        }
    }

    /// Ends the recording on a keyboard whose page is not shown any more.
    pub(super) fn stop_hidden_recording(&mut self) {
        for index in 0..self.slots.len() {
            if self.shown != Shown::Device(self.slots[index].key) {
                self.end_recording(index);
            }
        }
    }

    /// Ends a recording that the user forgot.
    fn end_long_recording(&mut self, index: usize) {
        let session = self.slots[index].controlled.session.as_ref();
        let recording = session.and_then(|session| session.recording.as_ref());
        let ends_at = recording.and_then(|recording| recording.ends_at);
        if ends_at.is_some_and(|at| self.now >= at) {
            self.end_recording(index);
        }
    }

    /// Ends the recording and gives the app what was recorded. The next turn
    /// lets the usual keys type again.
    pub(super) fn end_recording(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        let session = slot.controlled.session.as_mut();
        if let Some(recording) = session.and_then(|session| session.recording.take()) {
            slot.controlled.refresh();
            let recorded = recording.recorder.finish();
            let msg = Msg::MacroRecorded(slot.key, recording.part, recorded);
            self.report(msg);
        }
    }

    /// Records what the user does with a key; what is no key of Windows is
    /// left out.
    fn record(&mut self, index: usize, input: InputEvent) {
        let (part, is_down) = match input {
            InputEvent::Down(part) => (part, true),
            InputEvent::Up(part) => (part, false),
            InputEvent::Wheel(_) => return,
        };
        let session = self.slots[index].controlled.session.as_mut();
        let recording = session.and_then(|session| session.recording.as_mut());
        if let (Some(code), Some(recording)) = (code_of(part), recording)
            && !recording.recorder.add(code, is_down, self.now)
        {
            self.end_recording(index);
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
        self.end_recording(index);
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

    /// Does what the user wants from a button or the wheel, or records it.
    pub(super) fn take_input(&mut self, index: usize, input: InputEvent) {
        if self.slots[index].controlled.is_recording() {
            self.record(index, input);
            return;
        }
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
                if action != KeyAction::Macro {
                    // Its macro still plays if the key got other work just now.
                    let ups = session.release(part);
                    self.send_to_windows(&ups);
                }
                let Some(session) = self.slots[index].controlled.session.as_mut() else {
                    return;
                };
                if matches!(action, KeyAction::Press(press) if session.is_locked(press)) {
                    return;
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
                    KeyAction::Macro => self.press_macro(index, part),
                }
            }
            InputEvent::Up(part) => {
                session.repeat.take_if(|repeat| repeat.part == part);
                // The other macros go on without their key.
                if matches!(session.plays(part), None | Some(PlayMode::WhileHeld)) {
                    let ups = session.release(part);
                    self.send_to_windows(&ups);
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

    /// Stops what `parts` do and lets go of the keys they hold: their release
    /// will not be heard, because they type again.
    fn release_parts<'a>(&mut self, index: usize, parts: impl Iterator<Item = &'a PartId>) {
        let Some(session) = self.slots[index].controlled.session.as_mut() else {
            return;
        };
        let mut ups = Vec::new();
        for &part in parts {
            session.repeat.take_if(|repeat| repeat.part == part);
            ups.extend(session.release(part));
        }
        self.send_to_windows(&ups);
    }

    /// Stops the macros and lets go of every key a button holds: its release
    /// will not be heard.
    pub(super) fn release_keys(&mut self, index: usize) {
        let Some(session) = self.slots[index].controlled.session.as_mut() else {
            return;
        };
        session.repeat = None;
        session.players.clear();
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
            // Only the app knows the other profiles.
            KeyFunction::NextProfile => {
                let key = self.slots[index].key;
                self.report(Msg::Profile(key, ProfileMsg::Next));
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
