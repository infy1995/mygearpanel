//! Keyboards that MyGearPanel controls while it runs
//! ([`Device::computer_control`](mygearpanel_core::Device::computer_control)): when the worker takes and gives back the
//! control, and what follows from the G keys and the wheel.
//!
//! It takes the control unless the user chose the keyboard's own memory, or nothing was
//! chosen and its vendor application runs ([`Source::in_use`](crate::control::Source::in_use)).
//! It gives it back when that changes, when the computer goes to sleep, and at the exit.
//! While the vendor application runs the keyboard is closed. A keyboard that
//! needs a sign of life and is forgotten in the control of the computer takes it back
//! itself, because nobody tells it any more that the computer is there.
//!
//! On a locked desktop the lights go on, but every key types what is printed on it:
//! Windows takes no keys from a program there, so a changed key could not write a
//! password. The keyboard then does not tell which keys are typed, and no light
//! follows them. Caps Lock is not shown, because Windows may not tell its state.
//! What needs no key of Windows, such as the brightness by the wheel, still works.
//!
//! A keyboard is asked only for what it can do
//! ([`ComputerControl::control_capabilities`]): one that hands over nothing but its
//! lights gets no request about keys, typing or shortcuts.
//!
//! The timers are that sign of life, where the keyboard needs one
//! ([`ComputerControl::keep_alive_every`]), and, for a moment after the user did
//! something, the gathering of wheel steps and the repeat of a held key. A macro
//! has a timer while it plays, but none while it only holds its keys down, and a
//! recording ends by itself. A lighting effect has one while it moves; the user's
//! own colors need none. After a failure it waits to try again. No key and no
//! button is written to the log.
//!
//! The pictures of an effect are sent last in a turn and one at a time, and what
//! the user did during a request is looked at before the next one.
//!
//! While the page shows an effect that follows the keys, it gets the colors that
//! the keyboard shows after a key was pressed there, never the keys. Nothing of
//! what was typed into another window is in them. An effect that follows the
//! sound shows no keys: the page gets its colors as soon as something plays.
//!
//! The sound of the computer is listened to only while a controlled keyboard
//! shows it, so not while the computer sleeps. The worker gets levels
//! and never the sound, and it writes neither to the log. While a bar
//! moves the timer of the effect looks at them; else their next change wakes the
//! worker, so that nothing runs in silence.
//!
//! Whether Caps Lock is on is asked of Windows only for a keyboard that shows it:
//! when that starts, once more a moment later, and once a moment after the key went
//! up. If anything else switches it, such as another keyboard or program, that is
//! noticed with the next such event.
//!
//! While a macro is recorded all keys that type are taken from the keyboard, so
//! nothing is typed into Windows, and no key does its other work.
//!
//! While the page tests the keys of a keyboard, it hears of the keys and the wheel that only
//! the driver hears of, and they do nothing else. Nothing is asked of the keyboard for that, and
//! the page is never told of a key that types.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::mem;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Brightness, ComputerControl, ControlCapabilities, Device, Error, InputEvent, KeyboardFunction,
    KeyboardLayout, LightFrame, Lighting, MediaKey, PartId, Result, Setting, SettingKind, Shortcut,
};
use mygearpanel_ui::shell::SessionState;

use super::{
    Command, DeviceFailure, Environment, FailedAction, FailureReason, LATE_EVENTS, Msg, Shown,
    Slot, Worker, is_link_error, outcome,
};
use crate::control::{ControlConfig, Output, Source, WheelAction, WheelFilter, typing_keys};
use crate::effects::{Bars, EffectKind, Elapsed, LightEffect, LightsPicture, Picture, Press};
use crate::indicators::{Indicator, IndicatorStates};
use crate::key_actions::{
    CAPS_LOCK, KeyAction, REPEAT_AFTER, code_of, codes, is_locked, media_code, needs_windows,
    repeats_every,
};
use crate::key_test::KeyTestMsg;
use crate::macros::{MAX_RECORDING, MAX_STEPS, Macro, PlayMode, Player, Recorder};
use crate::profiles::ProfileMsg;
use crate::settings_store::DeviceKey;
use crate::sound_levels::Levels;

/// How long after a failure the control is tried again: once after each of
/// them, then not until something changes.
const RETRY_AFTER: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(5)];

/// How much one step of the wheel changes the brightness, in percent.
const BRIGHTNESS_STEP: i32 = 5;

/// How many of these steps a held key makes each time it repeats.
const HELD_KEY_STEPS: i32 = 2;

/// How long a moving effect waits after a picture without an answer.
const LATE_PICTURE_PAUSE: Duration = Duration::from_secs(1);

/// Shortest pause between two pictures.
const PICTURE_PAUSE: Duration = Duration::from_millis(50);

/// How long after the start, and after the release of Caps Lock, its state is read.
/// Windows switches it when the key goes down, but hears of keys on another way than
/// this program.
const CAPS_LOCK_SETTLES: Duration = Duration::from_millis(50);

/// How long the keyboard must answer the pictures of a moving effect until
/// the failures before are forgotten.
const PROVED_AFTER: Duration = Duration::from_secs(10);

/// The control over one keyboard.
#[derive(Debug, Default)]
pub(super) struct Controlled {
    /// What a program can run on it besides its lights; `None` if its driver
    /// cannot hand the control over.
    pub(super) can: Option<ControlCapabilities>,
    /// `None` while the keyboard controls itself.
    session: Option<Session>,
    /// How often it failed in a row.
    failures: usize,
    /// When it is tried again after a failure.
    retry_at: Option<Instant>,
    /// Whether the user locked the shortcuts. It outlives a session: the
    /// lock is still on after a break.
    is_locked: bool,
    /// Whether some keys may not type because an earlier session or handle could
    /// not give them back. It is forgotten when the keyboard accepts a set of keys or
    /// was without power.
    pub(super) has_silent_keys: bool,
    /// Whether what waits to be read from it may be from a test of its keys that is over. It
    /// does no work.
    pub(super) has_tested_events: bool,
}

/// The time while the computer is in control.
struct Session {
    /// What the lights show.
    shown: Option<LightFrame>,
    effect: PlayingEffect,
    /// What the keyboard was last asked to do with the keys that type.
    typing: Typing,
    /// The keys that the keyboard does not type; `None` until it took some.
    taken: Option<Vec<PartId>>,
    /// The keys that it refused to take when it had none. It is not asked for the
    /// same ones again.
    refused: Option<Vec<PartId>>,
    /// The shortcuts that do not work.
    locked: Option<Vec<Shortcut>>,
    /// Whether Caps Lock is on; `None` while no indicator shows it.
    caps_lock: Option<bool>,
    /// When that is read again after the key was used.
    caps_lock_at: Option<Instant>,
    /// Whether the log says that the keyboard keeps its keys.
    has_noted_keys: bool,
    /// Whether the log says that the keyboard refused a lock.
    has_noted_lock: bool,
    /// Whether these three are what the user chose last. It saves building
    /// them on every turn of the worker, which each key press causes.
    is_current: bool,
    /// When the keyboard must hear from the computer.
    keep_alive_at: Option<Instant>,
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

/// Whether the keyboard reports the keys that type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typing {
    /// It does not.
    Private,
    /// It does, for an effect that follows them.
    Reported,
}

/// The effect that the lights show.
struct PlayingEffect {
    effect: LightEffect,
    /// The time since its start was `passed` at `since`.
    since: Instant,
    passed: Duration,
    /// When the rainbow of the edge started. It goes on whatever the effect.
    edge_since: Instant,
    /// The keys pressed last, as long as they matter to a picture.
    presses: Vec<Press>,
    /// When the next picture is due; `None` while nothing moves and no key is
    /// remembered.
    next_at: Option<Instant>,
    /// No picture is due before that, whatever happens.
    not_before: Instant,
    /// Whether the last picture got no answer.
    is_late: bool,
    /// The first and the last answered picture since one was not answered.
    answered: Option<(Instant, Instant)>,
    /// Whether a key was pressed on the page, or a sound was heard, since it shows
    /// this effect.
    is_answering_page: bool,
    /// Until then a key may change the picture that was pressed while the user did
    /// not look at the page or typed elsewhere.
    private_until: Option<Instant>,
    /// Whether the last picture may show such a key.
    is_private: bool,
    /// The bars of the music, as the last picture shows them.
    bars: Bars,
    /// How loud the computer plays, as heard last.
    levels: Levels,
    /// When the bars followed that last.
    followed_at: Instant,
}

impl PlayingEffect {
    fn new(effect: LightEffect, now: Instant) -> Self {
        Self {
            effect,
            since: now,
            passed: Duration::ZERO,
            edge_since: now,
            presses: Vec::new(),
            next_at: None,
            not_before: now,
            is_late: false,
            answered: None,
            is_answering_page: false,
            private_until: None,
            is_private: false,
            bars: Bars::default(),
            levels: Levels::DARK,
            followed_at: now,
        }
    }

    /// Returns the time since the start.
    fn elapsed(&self, now: Instant) -> Duration {
        self.passed + now.saturating_duration_since(self.since)
    }

    /// Follows the user's choice. An effect of another kind starts now; the
    /// same one goes on with its new options.
    fn follow(&mut self, effect: LightEffect, now: Instant) {
        if effect == self.effect {
            return;
        }
        if effect.kind == self.effect.kind {
            let elapsed = self.elapsed(now);
            self.passed = effect.continue_from(&self.effect, elapsed, &mut self.presses);
            if effect.press_time() != self.effect.press_time() {
                self.private_until = self.private_until.map(|_| now + effect.press_time());
            }
        } else {
            self.passed = Duration::ZERO;
            self.presses.clear();
            self.is_answering_page = false;
            self.private_until = None;
            self.bars = Bars::default();
            self.levels = Levels::DARK;
            self.followed_at = now;
        }
        self.since = now;
        self.effect = effect;
    }

    /// Remembers that the keyboard took a picture at `now`. The next one is not
    /// due before `rested`.
    fn answered(&mut self, now: Instant, rested: Instant) {
        self.is_late = false;
        self.answered = Some((self.answered.map_or(now, |(first, _)| first), now));
        self.not_before = rested.max(now + PICTURE_PAUSE);
        self.next_at = self.next_at.map(|at| at.max(self.not_before));
    }

    /// Tells whether the keyboard has answered pictures for a while.
    fn has_proved(&self) -> bool {
        self.answered
            .is_some_and(|(first, last)| last.saturating_duration_since(first) >= PROVED_AFTER)
    }

    /// Lets an effect that follows the keys show that `part` was pressed, on
    /// the page or not.
    fn press(&mut self, part: PartId, is_on_page: bool, now: Instant) {
        if !self.effect.kind.follows_keys() {
            return;
        }
        if is_on_page {
            self.is_answering_page = true;
        } else {
            self.private_until = Some(now + self.effect.press_time());
        }
        let at = self.elapsed(now);
        self.effect.press(&mut self.presses, part, at);
        let soonest = now.max(self.not_before);
        let next = self.next_at.get_or_insert(soonest);
        // The timer of the rainbow around the edge may be running, which is too
        // slow for a pressed key. A heat map has time.
        if self.effect.kind != EffectKind::HeatMap {
            *next = soonest.min(*next);
        }
    }

    /// Lets an effect that follows the sound show how loud the computer plays.
    fn hear(&mut self, levels: Levels, now: Instant) {
        if !self.effect.kind.follows_sound() {
            return;
        }
        self.is_answering_page |= !levels.are_dark();
        if levels == self.levels {
            return;
        }
        self.levels = levels;
        let soonest = now.max(self.not_before);
        self.next_at = Some(self.next_at.map_or(soonest, |at| at.min(soonest)));
    }

    /// Moves the bars towards what was heard last.
    fn move_bars(&mut self, layout: &KeyboardLayout, now: Instant) {
        if self.effect.kind.follows_sound() {
            let elapsed = now.saturating_duration_since(self.followed_at);
            self.bars.follow(layout, &self.levels, elapsed);
            self.followed_at = now;
        }
    }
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
    fn new(now: Instant, keep_alive_every: Option<Duration>) -> Self {
        Self {
            shown: None,
            effect: PlayingEffect::new(LightEffect::default(), now),
            typing: Typing::Private,
            taken: None,
            refused: None,
            locked: None,
            caps_lock: None,
            caps_lock_at: None,
            has_noted_keys: false,
            has_noted_lock: false,
            is_current: false,
            keep_alive_at: keep_alive_every.map(|every| now + every),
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
            self.keep_alive_at,
            self.wheel.due(),
            repeat,
            self.effect.next_at,
            self.caps_lock_at,
            recording.and_then(|recording| recording.ends_at),
        ]
        .into_iter()
        .flatten()
        .chain(self.players.iter().filter_map(|(_, player)| player.due()))
        .min()
    }

    /// Returns what the lights show now by the choices in `config`, and plans
    /// the next picture.
    fn next_picture(
        &mut self,
        layout: &KeyboardLayout,
        config: &ControlConfig,
        now: Instant,
    ) -> LightFrame {
        let states = self.indicator_states();
        let playing = &mut self.effect;
        playing.follow(config.effect, now);
        playing.private_until.take_if(|until| now >= *until);
        playing.is_private = playing.private_until.is_some();
        playing.move_bars(layout, now);
        let elapsed = playing.elapsed(now);
        let effect = playing.effect;
        playing
            .presses
            .retain(|&press| effect.shows(press, elapsed));
        let elapsed = Elapsed {
            effect: elapsed,
            edge: now.saturating_duration_since(playing.edge_since),
        };
        let Picture { frame, next_in } =
            config.picture(layout, states, elapsed, &playing.presses, &playing.bars);
        // When nothing moves, the rings of the last second still say what the
        // next one does. One more turn then forgets what was typed.
        let presses = playing.presses.iter();
        let left = presses.map(|&press| effect.time_left(press, elapsed.effect));
        playing.next_at = next_in.or(left.max()).map(|time| now + time);
        frame
    }

    /// Returns what the indicators show now.
    fn indicator_states(&self) -> IndicatorStates {
        let locked = self.locked.as_ref();
        IndicatorStates {
            caps_lock: self.caps_lock == Some(true),
            shortcut_lock: locked.is_some_and(|locked| !locked.is_empty()),
        }
    }

    /// Tells whether `codes` make a locked shortcut, together with the keys
    /// that are held.
    fn is_locked(&self, codes: &[u16]) -> bool {
        let held = self.held.iter().flat_map(|(_, codes)| codes);
        let held: Vec<u16> = held.copied().collect();
        is_locked(codes, &held, self.locked.as_deref().unwrap_or_default())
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
                if self.is_locked(&[code]) {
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
            let is_macro = config.action_of(layout, *part) == Some(KeyAction::Macro(()));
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
    pub(super) fn for_new_slot(&self, can: Option<ControlCapabilities>) -> Self {
        Self {
            can,
            is_locked: self.is_locked,
            has_silent_keys: self.has_silent_keys,
            ..Self::default()
        }
    }

    /// Returns what a program can run on the keyboard besides its lights.
    fn abilities(&self) -> ControlCapabilities {
        self.can.unwrap_or_default()
    }

    /// Tells whether the user locked the shortcuts.
    #[cfg(test)]
    pub(super) const fn is_locked(&self) -> bool {
        self.is_locked
    }

    /// Tells whether the keyboard is controlled now.
    pub(super) const fn is_running(&self) -> bool {
        self.session.is_some()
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

/// Returns what the user chose for the keyboard `key`, of which `configs` has nothing until the
/// first choice.
pub(super) fn choices_of(
    configs: &BTreeMap<DeviceKey, ControlConfig>,
    key: DeviceKey,
) -> Cow<'_, ControlConfig> {
    let stored = configs.get(&key).map(Cow::Borrowed);
    stored.unwrap_or_default()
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

/// Returns what a program can run on `device` besides its lights, or `None` if
/// it cannot control it.
///
/// This is the one place that keeps to two rules, whatever the driver says:
/// nothing is controlled without a layout, and only keys that are handed over
/// can switch the shortcut lock.
pub(super) fn abilities_of(device: &mut dyn Device) -> Option<ControlCapabilities> {
    device.keyboard_layout()?;
    let mut can = device.computer_control()?.control_capabilities();
    can.shortcut_lock &= can.keys;
    Some(can)
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Takes or gives back the control where that changed, shows the lights
    /// and does what is due.
    pub(super) fn run_controls(&mut self) {
        self.hear_sound();
        let mut has_changed = false;
        for index in 0..self.slots.len() {
            if self.slots[index].controlled.can.is_none() {
                continue;
            }
            let has_session = self.slots[index].controlled.session.is_some();
            match (self.wants_control(index), has_session) {
                (false, true) => {
                    self.stop_control(index);
                    self.restore_lighting_after_control(index);
                }
                // Without the device a retry would never come true.
                (false, false) => self.slots[index].controlled.forgive(),
                (true, false) => {
                    if self.slots[index].controlled.may_start(self.now) {
                        self.start_control(index);
                    }
                }
                (true, true) => self.serve_control(index),
            }
            has_changed |= self.slots[index].controlled.session.is_some() != has_session;
        }
        if has_changed {
            self.publish();
        }
        self.follow_listening();
        // What changed meanwhile, and whether the next change is waited for.
        self.hear_sound();
    }

    /// Listens to the sound of the computer while a controlled keyboard shows it,
    /// and never else. If that cannot start it is tried again only when the effect
    /// or a profile is chosen or the control of any keyboard starts, such as after
    /// an unlock.
    pub(super) fn follow_listening(&mut self) {
        let is_wanted = self.slots.iter().any(|slot| {
            let config = choices_of(&self.control_configs, slot.key);
            slot.controlled.session.is_some() && config.effect.kind.follows_sound()
        });
        if !is_wanted {
            if mem::take(&mut self.is_listening) {
                self.environment.stop_listening();
            }
            self.may_listen = true;
        } else if mem::take(&mut self.may_listen) && !self.hears_something() {
            self.is_listening = self.environment.start_listening();
            if !self.is_listening {
                self.log.note(|| "listen to the sound: failed".to_owned());
            }
        }
    }

    /// Tells whether the sound is listened to and there is some.
    fn hears_something(&mut self) -> bool {
        self.is_listening && !self.environment.sound_levels(false).are_dark()
    }

    /// Tells the effects that follow the sound how loud the computer plays. The
    /// next change wakes the worker only while no bar moves: else the timer of
    /// the pictures is enough.
    fn hear_sound(&mut self) {
        let playing = self.slots.iter().filter_map(|slot| {
            let session = slot.controlled.session.as_ref()?;
            Some(&session.effect)
        });
        let is_awaited = !playing.clone().any(|playing| playing.bars.are_moving());
        let levels = if self.is_listening {
            self.environment.sound_levels(is_awaited)
        } else {
            Levels::DARK
        };
        for slot in &mut self.slots {
            if let Some(session) = slot.controlled.session.as_mut() {
                session.effect.hear(levels, self.now);
            }
        }
    }

    /// Whether MyGearPanel should control the keyboard now.
    pub(super) fn wants_control(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        self.session_state != SessionState::Asleep
            && slot.controlled.can.is_some()
            && slot.connected
            && slot.device.is_some()
            && self
                .chosen_source(slot.key)
                .in_use(self.is_vendor_app_running(index))
                == Source::App
    }

    /// Returns who controls the keyboard `key`, as the user chose it.
    fn chosen_source(&self, key: DeviceKey) -> Source {
        let source = choices_of(&self.control_configs, key).source;
        source.or_memory_if(self.are_choices_lost)
    }

    /// Tells whether the light saved for the keyboard in slot `index` is not for it now: the
    /// control draws its own, and one for which the user never chose belongs to the application
    /// of its vendor while that runs.
    pub(super) fn is_saved_light_idle(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        slot.controlled.can.is_some() && self.chosen_source(slot.key) != Source::Device
    }

    /// Tells whether a connected keyboard could be controlled for which the user never chose.
    pub(super) fn has_never_chosen(&self) -> bool {
        self.slots.iter().any(|slot| {
            slot.connected
                && slot.controlled.can.is_some()
                && self.chosen_source(slot.key) == Source::Unchosen
        })
    }

    /// Reapplies a saved static lighting color after the user switches a
    /// keyboard back from computer control, so the keyboard matches its
    /// uncontrolled Lighting tab instead of staying on onboard mode. Skipped on
    /// sleep and app exit so onboard lighting stays active there.
    fn restore_lighting_after_control(&mut self, index: usize) {
        if self.session_state == SessionState::Asleep || self.exit_by.is_some() {
            return;
        }
        let slot = &self.slots[index];
        if !slot.connected
            || slot.device.is_none()
            || slot.keeps_all
            || !slot.supported.contains(&SettingKind::Lighting)
        {
            return;
        }
        let key = slot.key;
        // Without that choice the application of its vendor has it now.
        if self.chosen_source(key) != Source::Device {
            return;
        }
        let Some(setting @ Setting::Lighting(Lighting::Static(_))) =
            self.store.get(key, SettingKind::Lighting, None)
        else {
            return;
        };
        let result = self.restore(index, setting);
        self.log
            .note(|| format!("restore {setting:?}: {}", outcome(&result)));
        match result {
            Ok(()) => self.note_success(key, FailedAction::Restore, Some(SettingKind::Lighting)),
            Err(error) => {
                self.report_failure(DeviceFailure {
                    device: key,
                    action: FailedAction::Restore,
                    setting: Some(SettingKind::Lighting),
                    reason: FailureReason::from_error(&error),
                });
                if is_link_error(&error) {
                    self.drop_handle(index);
                }
            }
        }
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
                self.slots[index].controlled.session = Some(Session::new(self.now, every));
                self.may_listen = true;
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
        let is_due = |session: &Session| session.keep_alive_at.is_some_and(|at| now >= at);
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
            if is_ours {
                slot.controlled.forgive();
                let key = slot.key;
                self.note_success(key, FailedAction::TakeControl, None);
            } else {
                // The driver forgets the buttons that were down.
                self.release_keys(index);
                self.end_recording(index);
                with_control(&mut self.slots[index], |control| control.start())?;
            }
            let slot = &mut self.slots[index];
            if let Some(session) = slot.controlled.session.as_mut() {
                session.keep_alive_at = every.map(|every| now + every);
                if !is_ours {
                    session.shown = None;
                    session.typing = Typing::Private;
                    session.taken = None;
                    session.refused = None;
                    session.locked = None;
                    session.caps_lock = None;
                    session.is_current = false;
                }
            }
        }
        self.end_long_recording(index);
        self.follow_caps_lock(index)?;
        self.follow_choices(index)?;
        let slot = &mut self.slots[index];
        // With the user's own colors nothing more is asked of the keyboard.
        // A moving effect must first go well for a while: otherwise one whose
        // pictures fail would be tried again without end.
        let is_still = slot
            .layout
            .is_none_or(|layout| choices_of(&self.control_configs, slot.key).is_still(layout));
        let has_proved = |session: &Session| is_still || session.effect.has_proved();
        if slot.controlled.session.as_ref().is_some_and(has_proved) {
            slot.controlled.forgive();
            let key = slot.key;
            self.note_success(key, FailedAction::TakeControl, None);
        }
        let slot = &mut self.slots[index];
        let turned = slot
            .controlled
            .session
            .as_mut()
            .and_then(|session| session.wheel.take(now));
        if let Some(steps) = turned {
            let action = choices_of(&self.control_configs, slot.key).wheel;
            self.turn_wheel(index, action, steps);
        }
        self.repeat_held(index);
        self.play_macros(index);
        self.show_effect(index)
    }

    /// Shows the next picture of a moving effect, once that is due.
    fn show_effect(&mut self, index: usize) -> Result<()> {
        let now = self.now;
        let slot = &mut self.slots[index];
        let (Some(layout), Some(session)) = (slot.layout, slot.controlled.session.as_mut()) else {
            return Ok(());
        };
        let config = choices_of(&self.control_configs, slot.key);
        if session.effect.next_at.is_none_or(|at| now < at) {
            return Ok(());
        }
        let frame = session.next_picture(layout, &config, now);
        if session.shown.as_ref() == Some(&frame) {
            return Ok(());
        }
        self.events_waiting = true;
        let asked = Instant::now();
        let result = with_control(slot, |control| control.show(&frame));
        // A slow keyboard gets as much time for everything else.
        let rested = now + asked.elapsed() * 2;
        let Some(session) = slot.controlled.session.as_mut() else {
            return Ok(());
        };
        let playing = &mut session.effect;
        match result {
            Ok(()) => {
                playing.answered(now, rested);
                session.shown = Some(frame);
                Ok(())
            }
            // The keys come first, then it is tried once more.
            Err(Error::Timeout) if !playing.is_late => {
                playing.is_late = true;
                playing.answered = None;
                playing.not_before = rested + LATE_PICTURE_PAUSE;
                playing.next_at = Some(playing.not_before);
                session.shown = None;
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Takes the keys, locks the shortcuts and shows the colors the user
    /// chose, where that changed.
    fn follow_choices(&mut self, index: usize) -> Result<()> {
        let slot = &self.slots[index];
        let (Some(layout), Some(session)) = (slot.layout, slot.controlled.session.as_ref()) else {
            return Ok(());
        };
        let config = choices_of(&self.control_configs, slot.key);
        if session.is_current {
            return Ok(());
        }
        let config = config.into_owned();
        let has_keys = self.follow_keys_of(index, layout, &config)?;
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            let ups = session.stop_changed_macros(layout, &config);
            self.send_to_windows(&ups);
        }
        self.follow_lock(index, layout, &config)?;
        self.follow_typing(index, &config)?;
        let now = self.now;
        let Some(session) = self.slots[index].controlled.session.as_mut() else {
            return Ok(());
        };
        let frame = session.next_picture(layout, &config, now);
        // A keyboard that took the control back refuses the keys too. Then it
        // also refuses the colors, and the control is taken again.
        let is_new = !has_keys || session.shown.as_ref() != Some(&frame);
        if is_new {
            self.events_waiting = true;
            self.ask_twice(index, |control| control.show(&frame))?;
        }
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            session.shown = Some(frame);
            if is_new {
                session.effect.answered(now, now);
            }
            session.is_current = true;
        }
        Ok(())
    }

    /// Reads whether Caps Lock is on, if an indicator shows it and it is not
    /// known or the key was used. Only then the keyboard tells of its release.
    fn follow_caps_lock(&mut self, index: usize) -> Result<()> {
        let slot = &mut self.slots[index];
        let can = slot.controlled.abilities();
        let (Some(layout), Some(session)) = (slot.layout, slot.controlled.session.as_mut()) else {
            return Ok(());
        };
        let config = choices_of(&self.control_configs, slot.key);
        let is_shown = can.typing
            && self.session_state.is_active()
            && config.indicators.has(Indicator::CapsLock);
        let key = Indicator::CapsLock.part(layout);
        let Some(key) = key.filter(|_| is_shown) else {
            session.caps_lock_at = None;
            if session.caps_lock.take().is_some() {
                with_control(slot, |control| {
                    control.watch_releases(&[]);
                    Ok(())
                })?;
            }
            return Ok(());
        };
        let before = session.caps_lock;
        let is_due = session.caps_lock_at.take_if(|at| self.now >= *at).is_some();
        if before.is_some() && !is_due {
            return Ok(());
        }
        let is_on = self.environment.is_caps_lock_on();
        session.caps_lock = Some(is_on);
        if before != Some(is_on) {
            session.is_current = false;
        }
        if before.is_none() {
            // The first answer may still be an old one.
            session.caps_lock_at = Some(self.now + CAPS_LOCK_SETTLES);
            with_control(slot, |control| {
                control.watch_releases(&[key]);
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Plans to read whether Caps Lock is on, where an indicator shows it.
    fn caps_lock_used(&mut self) {
        for slot in &mut self.slots {
            if let Some(session) = slot.controlled.session.as_mut()
                && session.caps_lock.is_some()
            {
                session.caps_lock_at = Some(self.now + CAPS_LOCK_SETTLES);
            }
        }
    }

    /// Lets the keyboard report the keys that type while the effect of `config`
    /// follows them and the desktop is not locked.
    fn follow_typing(&mut self, index: usize, config: &ControlConfig) -> Result<()> {
        let slot = &mut self.slots[index];
        if !slot.controlled.abilities().typing {
            return Ok(());
        }
        let wanted = if self.session_state.is_active() && config.effect.kind.follows_keys() {
            Typing::Reported
        } else {
            Typing::Private
        };
        let session = slot.controlled.session.as_mut();
        if let Some(session) = session.filter(|session| session.typing != wanted) {
            session.typing = wanted;
            with_control(slot, |control| {
                control.watch_typing(wanted == Typing::Reported);
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Keeps the keys from typing that `config` changes, or all of them for a
    /// recording, or none on a locked desktop. Returns `false` if the keyboard refused
    /// it just now.
    fn follow_keys_of(
        &mut self,
        index: usize,
        layout: &KeyboardLayout,
        config: &ControlConfig,
    ) -> Result<bool> {
        if !self.slots[index].controlled.abilities().keys {
            return Ok(true);
        }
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
            self.follow_keys(index, config.taken_keys(layout))?;
            return Ok(false);
        }
        let keys = if self.session_state.is_active() {
            config.taken_keys(layout)
        } else {
            Vec::new()
        };
        let session = self.slots[index].controlled.session.as_ref();
        if session.is_some_and(|session| session.refused.as_ref() == Some(&keys)) {
            return Ok(true);
        }
        self.follow_keys(index, keys)
    }

    /// Keeps `keys` from typing, and no others. Returns `false` if the
    /// keyboard refused it just now; everything else works without it.
    ///
    /// # Errors
    ///
    /// Returns the refusal as an error if keys may not type now, so that the control
    /// starts anew or, after the usual tries, ends and the user hears of it.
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
                self.slots[index].controlled.has_silent_keys = false;
                // Windows does not hear the release of a key that is held.
                let codes = down.into_iter().filter_map(code_of);
                let ups: Vec<Output> = codes.map(Output::KeyUp).collect();
                self.send_to_windows(&ups);
                None
            }
            Err(error @ Error::Protocol { .. }) if !self.slots[index].may_have_silent_keys() => {
                Some(error)
            }
            Err(error) => return Err(error),
        };
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            if refusal.is_some() {
                session.refused = Some(keys);
                // Else the same choice later would not be asked for.
                session.taken = None;
            } else {
                session.refused = None;
                session.taken = Some(keys);
            }
            if let Some(error) = &refusal
                && !mem::replace(&mut session.has_noted_keys, true)
            {
                self.log.note(|| format!("take keys: {error}"));
            }
        }
        Ok(refusal.is_none())
    }

    /// Locks the shortcuts of `config` if the user wants them locked.
    /// Everything else works without the lock.
    fn follow_lock(
        &mut self,
        index: usize,
        layout: &KeyboardLayout,
        config: &ControlConfig,
    ) -> Result<()> {
        let controlled = &mut self.slots[index].controlled;
        if !controlled.abilities().shortcut_lock {
            controlled.is_locked = false;
            return Ok(());
        }
        controlled.is_locked &= config.has_lock(layout) && !config.shortcuts.is_empty();
        let wanted: Vec<Shortcut> = if controlled.is_locked {
            config.shortcuts.iter().copied().collect()
        } else {
            Vec::new()
        };
        let session = controlled.session.as_ref();
        let before = session.and_then(|session| session.locked.clone());
        if before.as_ref() == Some(&wanted) {
            return Ok(());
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
        let controlled = &mut self.slots[index].controlled;
        if refusal.is_some() {
            controlled.is_locked = !locked.is_empty();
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
        Ok(())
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
            KeyAction::Press { modifiers, key } => {
                let codes = codes(modifiers, key);
                if !session.is_locked(&codes) {
                    // Only the key itself, as a real keyboard does it.
                    let last = codes.last().map(|&code| Output::KeyDown(code));
                    self.send_to_windows(last.as_slice());
                }
            }
            KeyAction::Media(key) => self.press_media_key(key),
            KeyAction::Keyboard(function) => self.do_function(index, function, HELD_KEY_STEPS),
            KeyAction::Mouse(_) | KeyAction::Nothing | KeyAction::Macro(()) => {}
        }
    }

    /// Sends the keys of the macros that are due.
    fn play_macros(&mut self, index: usize) {
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            let outputs = session.play(self.now);
            self.send_to_windows(&outputs);
        }
    }

    /// Starts the macro of `part`, whose key went down, or stops it if it plays. One that
    /// plays only once goes on to its end, however long it is.
    fn press_macro(&mut self, index: usize, part: PartId) {
        let slot = &mut self.slots[index];
        let Some(session) = slot.controlled.session.as_mut() else {
            return;
        };
        match session.plays(part) {
            Some(PlayMode::UntilPressed | PlayMode::HeldDown | PlayMode::Times(_)) => {
                let ups = session.release(part);
                self.send_to_windows(&ups);
            }
            Some(PlayMode::Once | PlayMode::WhileHeld) => {}
            None => {
                let config = choices_of(&self.control_configs, slot.key);
                let recorded = config.macros.get(&part);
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
        // What is typed on a locked desktop is a password.
        let can_record = |&index: &usize| {
            let controlled = &self.slots[index].controlled;
            self.session_state.is_active()
                && controlled.session.is_some()
                && controlled.abilities().keys
        };
        if let Some(index) = index.filter(can_record) {
            // Their releases are recorded and do nothing.
            self.release_keys(index);
            let controlled = &mut self.slots[index].controlled;
            if let Some(session) = controlled.session.as_mut() {
                session.recording = Some(Recording {
                    part,
                    recorder: Recorder::new(MAX_STEPS),
                    ends_at: None,
                });
            }
            // The next turn takes the keys from the keyboard.
            controlled.refresh();
        } else {
            self.report(Msg::MacroRecorded(key, part, Macro::default()));
        }
    }

    /// Ends what the profile in force until now does on the keyboard `key`.
    pub(super) fn switch_profile(&mut self, key: DeviceKey) {
        if let Some(index) = self.slots.iter().position(|slot| slot.key == key) {
            self.end_key_work(index);
        }
    }

    /// Ends the recording and what the keys and the wheel do: from now on they may
    /// have other work.
    pub(super) fn end_key_work(&mut self, index: usize) {
        self.end_recording(index);
        self.release_keys(index);
        if let Some(session) = self.slots[index].controlled.session.as_mut() {
            session.wheel = WheelFilter::default();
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
            // Only the lights follow a key that types.
            InputEvent::Wheel(_) | InputEvent::Typed(_) | InputEvent::Released(_) => return,
        };
        let session = self.slots[index].controlled.session.as_mut();
        let recording = session.and_then(|session| session.recording.as_mut());
        if let (Some(code), Some(recording)) = (code_of(part), recording) {
            recording.recorder.add(code, is_down, self.now);
            if !recording.recorder.has_room() {
                self.end_recording(index);
            }
        }
    }

    /// Sends `outputs` to Windows, after the key-ups that it did not take
    /// before. Those it does not take now are kept.
    fn send_to_windows(&mut self, outputs: &[Output]) {
        let kept = mem::take(&mut self.unsent_ups);
        let mut all: Vec<Output> = kept.into_iter().map(Output::KeyUp).collect();
        all.extend_from_slice(outputs);
        if all.is_empty() {
            return;
        }
        if self.environment.send_output(&all) {
            if all.contains(&Output::KeyUp(CAPS_LOCK)) {
                self.caps_lock_used();
            }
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

    /// Gives the control back and lets go of the keys that are held. Returns
    /// whether the keyboard answered; a refusal is an answer too.
    pub(super) fn stop_control(&mut self, index: usize) -> bool {
        self.end_recording(index);
        self.release_keys(index);
        let slot = &mut self.slots[index];
        if slot.controlled.session.take().is_none() || slot.device.is_none() {
            return false;
        }
        let driver_knows = slot.driver_has_silent_keys();
        let stopped = with_control(slot, |control| control.stop());
        if driver_knows {
            // Else it did not even ask for them.
            slot.controlled.has_silent_keys = slot.driver_has_silent_keys();
        }
        let is_silent = slot.controlled.has_silent_keys;
        self.log.note(|| {
            let keys = if is_silent {
                ", some keys may not type"
            } else {
                ""
            };
            format!("stop control: {}{keys}", outcome(&stopped))
        });
        stopped.err().is_none_or(|error| !is_link_error(&error))
    }

    /// Ends the control after `error`. The user hears of it once nothing is
    /// tried any more.
    fn control_failed(&mut self, index: usize, error: &Error) {
        let session = self.slots[index].controlled.session.as_ref();
        let is_late = session.is_some_and(|session| session.effect.is_late);
        let is_answering = self.stop_control(index);
        // It leaves out pictures, but the link is there.
        let only_pictures = is_late && is_answering && matches!(error, Error::Timeout);
        let key = self.slots[index].key;
        let controlled = &mut self.slots[index].controlled;
        let delay = RETRY_AFTER.get(controlled.failures);
        controlled.failures += 1;
        controlled.retry_at = delay.map(|&delay| self.now + delay);
        let is_last = delay.is_none();
        if is_link_error(error) && !only_pictures {
            self.lose_link(index, error);
        } else if is_last {
            self.report_failure(DeviceFailure {
                device: key,
                action: FailedAction::TakeControl,
                setting: None,
                reason: FailureReason::from_error(error),
            });
        }
    }

    /// Follows whose effect the page shows. The page gets nothing until a key is
    /// pressed on it. A picture it has is taken back, because the page does not
    /// notice when it was left only for a moment.
    pub(super) fn set_lights_in_view(&mut self, device: Option<DeviceKey>) {
        self.lights_in_view = device;
        self.has_late_events = true;
        if self.lights_reported.take().is_some() {
            self.report(Msg::LightsChanged(None));
        }
        for slot in &mut self.slots {
            if let Some(session) = slot.controlled.session.as_mut() {
                session.effect.is_answering_page = false;
            }
        }
    }

    /// Follows whose keys the page tests. What they did until now ends; once the test is over or
    /// waits they have their work back from their next press on.
    pub(super) fn set_key_test(&mut self, device: Option<DeviceKey>) {
        let before = mem::replace(&mut self.key_test, device);
        for slot in &mut self.slots {
            slot.controlled.has_tested_events |= Some(slot.key) == before;
        }
        let index = self.slots.iter().position(|slot| Some(slot.key) == device);
        if let Some(index) = index {
            self.has_late_events = true;
            self.end_key_work(index);
        }
    }

    /// Tells whether the page shows the effect of the keyboard `key` or tests its keys.
    pub(super) fn is_on_page(&self, key: DeviceKey) -> bool {
        [self.lights_in_view, self.key_test].contains(&Some(key))
    }

    /// Tells whether this turn takes so long that the user may have typed
    /// elsewhere since it began.
    pub(super) fn is_late(&self) -> bool {
        self.environment.time_since(self.now) > LATE_EVENTS
    }

    /// Tells whether the keyboard whose effect the page shows or whose keys it tests may still
    /// have events that are not for the page.
    pub(super) fn expects_late_events(&self) -> bool {
        self.has_late_events && self.slots.iter().any(|slot| self.is_on_page(slot.key))
    }

    /// Tells whether what the user types goes to the page that shows the effect
    /// of the keyboard at `index` or tests its keys. The window reports the loss of the focus, but
    /// that may come late, so Windows is asked too.
    fn is_typing_on_page(&self, index: usize) -> bool {
        self.is_on_page(self.slots[index].key)
            && self.session_state.is_active()
            && self.environment.is_app_in_front()
    }

    /// Reports the lights of the keyboard whose effect the page shows, as they
    /// were sent to it, when they changed after a key was pressed on the page
    /// or, with the music, after something was played. Nothing is computed, sent
    /// to the keyboard or waited for because of that.
    pub(super) fn report_lights(&mut self) {
        let Some(key) = self.lights_in_view else {
            return;
        };
        let index = self.slots.iter().position(|slot| slot.key == key);
        let is_on_page = index.is_some_and(|index| self.is_typing_on_page(index));
        let is_active = self.session_state.is_active();
        let session = index.and_then(|index| self.slots[index].controlled.session.as_mut());
        let shows_animations = self.environment.shows_animations();
        let before = self.lights_reported.as_ref();
        let picture = session.and_then(|session| {
            let playing = &mut session.effect;
            // The sound is no secret of another window.
            let is_for_page = is_on_page || playing.effect.kind.follows_sound() && is_active;
            playing.is_answering_page &= is_for_page && shows_animations;
            if !playing.is_answering_page || playing.is_private {
                return None;
            }
            // Without an answer nobody knows what the keyboard shows.
            let frame = session.shown.as_ref();
            let frame = frame.or_else(|| before.map(|before| &*before.frame))?;
            Some((playing.effect.kind, frame))
        });
        if picture == before.map(|before| (before.kind, &*before.frame)) {
            return;
        }
        let picture = picture.map(|(kind, frame)| LightsPicture {
            device: key,
            kind,
            frame: Box::new(frame.clone()),
        });
        self.lights_reported.clone_from(&picture);
        self.report(Msg::LightsChanged(picture));
    }

    /// Reports what the indicators of the keyboard whose page is shown show, when
    /// that changed. They tell nothing of what is typed, so the page shows them at
    /// once.
    pub(super) fn report_indicators(&mut self) {
        let Shown::Device(key) = self.shown else {
            return;
        };
        let Some(slot) = self.slots.iter().find(|slot| slot.key == key) else {
            return;
        };
        if slot.controlled.can.is_none() {
            return;
        }
        let session = slot.controlled.session.as_ref();
        let states = session.map_or_default(Session::indicator_states);
        if self.indicators_reported.replace((key, states)) != Some((key, states)) {
            self.report(Msg::IndicatorsChanged(key, states));
        }
    }

    /// Does what the user wants from a button or the wheel, or records or tests it.
    pub(super) fn take_input(&mut self, index: usize, input: InputEvent) {
        // An event does not tell when it happened, and who had the focus then.
        let is_late = self.has_late_events || self.is_late();
        let is_on_page = !is_late && self.is_typing_on_page(index);
        let is_active = self.session_state.is_active();
        // Also while a macro is recorded, and when the key has other work.
        if let InputEvent::Up(part) | InputEvent::Released(part) = input
            && code_of(part) == Some(CAPS_LOCK)
        {
            self.caps_lock_used();
        }
        let slot = &mut self.slots[index];
        let (Some(layout), Some(session)) = (slot.layout, slot.controlled.session.as_mut()) else {
            return;
        };
        if let InputEvent::Down(part) | InputEvent::Typed(part) = input
            && is_active
        {
            session.effect.press(part, is_on_page, self.now);
        }
        let was_tested = slot.controlled.has_tested_events;
        if session.recording.is_some() {
            self.record(index, input);
            return;
        }
        if was_tested || self.key_test == Some(slot.key) {
            let types = matches!(input, InputEvent::Typed(_) | InputEvent::Released(_));
            // A key that came up is let go also when nobody knows since when it is up.
            if (is_on_page && !types && !was_tested) || matches!(input, InputEvent::Up(_)) {
                let at = is_on_page.then_some(self.now);
                let heard = KeyTestMsg::Heard(slot.key, input, at);
                self.report(Msg::KeyTest(heard));
            }
            return;
        }
        match input {
            InputEvent::Down(part) => {
                let action = choices_of(&self.control_configs, slot.key).action_of(layout, part);
                let Some(action) = action.filter(|action| is_active || !needs_windows(*action))
                else {
                    return;
                };
                if action != KeyAction::Macro(()) {
                    // Its macro still plays if the key got other work just now.
                    let ups = session.release(part);
                    self.send_to_windows(&ups);
                }
                let Some(session) = self.slots[index].controlled.session.as_mut() else {
                    return;
                };
                let codes = match action {
                    KeyAction::Press { modifiers, key } => codes(modifiers, key),
                    _ => Vec::new(),
                };
                if session.is_locked(&codes) {
                    return;
                }
                session.repeat = repeats_every(action).map(|every| Repeat {
                    part,
                    action,
                    at: self.now + REPEAT_AFTER,
                    every,
                });
                match action {
                    // The app cannot send the buttons of a mouse.
                    KeyAction::Mouse(_) | KeyAction::Nothing => {}
                    KeyAction::Press { .. } => {
                        let downs: Vec<Output> =
                            codes.iter().map(|&code| Output::KeyDown(code)).collect();
                        session.held.push((part, codes));
                        self.send_to_windows(&downs);
                    }
                    KeyAction::Media(key) => self.press_media_key(key),
                    KeyAction::Keyboard(function) => self.do_function(index, function, 1),
                    KeyAction::Macro(()) => self.press_macro(index, part),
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
                let action = choices_of(&self.control_configs, slot.key).wheel;
                if is_active || action == WheelAction::KeyBrightness {
                    session.wheel.add(steps, self.now, action.gather());
                }
            }
            // The keyboard types it; only the lights follow.
            InputEvent::Typed(_) | InputEvent::Released(_) => {}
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

    fn press_media_key(&mut self, key: MediaKey) {
        let code = media_code(key);
        self.send_to_windows(&[Output::KeyDown(code), Output::KeyUp(code)]);
    }

    /// Does the work of a key that is for the keyboard itself; the brightness changes by
    /// `steps`.
    fn do_function(&mut self, index: usize, function: KeyboardFunction, steps: i32) {
        match function {
            KeyboardFunction::Brighter => self.turn_wheel(index, WheelAction::KeyBrightness, steps),
            KeyboardFunction::Dimmer => self.turn_wheel(index, WheelAction::KeyBrightness, -steps),
            KeyboardFunction::ShortcutLock => {
                let slot = &mut self.slots[index];
                let config = choices_of(&self.control_configs, slot.key);
                let controlled = &mut slot.controlled;
                if !controlled.abilities().shortcut_lock || config.shortcuts.is_empty() {
                    return;
                }
                controlled.is_locked = !controlled.is_locked;
                controlled.refresh();
                // The next turn tells the keyboard.
                self.events_waiting = true;
            }
            // Only the app knows the other profiles.
            KeyboardFunction::NextProfile => {
                let key = self.slots[index].key;
                self.report(Msg::Profile(key, ProfileMsg::Next));
            }
            // Only a keyboard that stores its keys does the others.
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
        let Some(current) = slot.kept.iter().find_map(|setting| match setting {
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
