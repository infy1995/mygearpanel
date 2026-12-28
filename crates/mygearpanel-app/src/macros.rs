//! Macros: keys recorded once and pressed again with one key.
//!
//! Pure rules: recording, the text in `app.ini` and what is sent when. A
//! macro is what the user typed, so its `Debug` output shows no keys.

use std::fmt::{self, Write as _};
use std::ops::Range;
use std::str::FromStr;
use std::time::{Duration, Instant};

use mygearpanel_core::{KeyLayer, PartId, PlayCount};

use crate::control::Output;
use crate::key_actions::is_key;
use crate::settings_store::DeviceKey;

mod stored;

pub use stored::{NotStorable, modes_in, steps_in};

/// Most steps of a macro; a key pressed and let go is two.
pub const MAX_STEPS: usize = 400;

/// How long a macro is recorded at most: until then no key does anything else.
pub const MAX_RECORDING: Duration = Duration::from_secs(60);

/// Longest pause that is recorded.
const MAX_PAUSE: Duration = Duration::from_secs(10);

/// The shortest pause between two steps, and the one before a macro with its recorded
/// pauses starts over. Programs miss keys that come all at once.
const SHORTEST_PAUSE: Duration = Duration::from_millis(10);

/// One key that goes down or up.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Step {
    /// Virtual-key code.
    code: u16,
    is_down: bool,
    /// Time since the step before, in milliseconds.
    pause: u16,
}

impl Step {
    /// Returns the recorded pause before it as it is played: keys pressed at almost the
    /// same time are recorded without one.
    fn recorded_pause(self) -> Duration {
        Duration::from_millis(self.pause.into()).max(SHORTEST_PAUSE)
    }
}

/// One press of a key in a [`Macro`].
#[derive(Clone, PartialEq, Eq)]
pub struct MacroPress {
    /// Virtual-key code.
    pub code: u16,
    /// From when it goes down until it goes up, since the start of the macro.
    pub time: Range<Duration>,
}

/// Without the key.
impl fmt::Debug for MacroPress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MacroPress").finish_non_exhaustive()
    }
}

/// How long a [`MacroPress`] and the pause after it take, as they are played.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PressTimes {
    /// From when the key goes down until it goes up.
    pub held: Duration,
    /// From then until the next key goes down or up; `None` at the end of the macro.
    pub pause_after: Option<Duration>,
}

/// Without the times: they are how the user typed.
impl fmt::Debug for PressTimes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PressTimes").finish_non_exhaustive()
    }
}

/// A correction of one press of a macro.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PressChange {
    /// Its key goes up this long after it went down.
    HeldFor(Duration),
    /// The next key goes down or up this long after it.
    PauseAfter(Duration),
    /// The key is not pressed at all.
    Remove,
}

/// Without the times.
impl fmt::Debug for PressChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::HeldFor(_) => "HeldFor",
            Self::PauseAfter(_) => "PauseAfter",
            Self::Remove => "Remove",
        })
    }
}

/// A pause that is the same between all steps of a macro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedPause(Duration);

impl FixedPause {
    /// Returns the pause of `pause`, or the shortest or longest one there is.
    #[must_use]
    pub fn nearest(pause: Duration) -> Self {
        Self(pause.clamp(SHORTEST_PAUSE, MAX_PAUSE))
    }

    /// Returns how long it is.
    #[must_use]
    pub const fn get(self) -> Duration {
        self.0
    }
}

/// The shortest one.
impl Default for FixedPause {
    fn default() -> Self {
        Self(SHORTEST_PAUSE)
    }
}

/// The pauses between the steps of a macro when it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pauses {
    /// As they were recorded and corrected.
    Recorded,
    /// All the same.
    Fixed(FixedPause),
}

impl Default for Pauses {
    fn default() -> Self {
        Self::Fixed(FixedPause::default())
    }
}

/// As in `app.ini`: `recorded`, `fixed:25` in milliseconds, or `quick` for the shortest.
impl fmt::Display for Pauses {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Recorded => f.write_str("recorded"),
            Self::Fixed(pause) if *pause == FixedPause::default() => f.write_str("quick"),
            Self::Fixed(pause) => write!(f, "fixed:{}", pause.get().as_millis()),
        }
    }
}

impl FromStr for Pauses {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "recorded" => return Ok(Self::Recorded),
            "quick" => return Ok(Self::default()),
            _ => {}
        }
        let millis = text.strip_prefix("fixed:").ok_or(())?;
        let asked = Duration::from_millis(millis.parse().map_err(|_| ())?);
        let pause = FixedPause::nearest(asked);
        (pause.get() == asked)
            .then_some(Self::Fixed(pause))
            .ok_or(())
    }
}

/// How a macro plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlayMode {
    /// Once for each press of its key.
    #[default]
    Once,
    /// Over and over while its key is held.
    WhileHeld,
    /// Over and over until its key is pressed again.
    UntilPressed,
    /// Its keys go down, each one once, and stay down until its key is pressed again.
    HeldDown,
    /// This many times for each press of its key, or until the key is pressed again.
    Times(PlayCount),
}

impl PlayMode {
    /// Every mode in the order of the page, [`Self::Times`] with the smallest number.
    pub const ALL: [Self; 5] = [
        Self::Once,
        Self::WhileHeld,
        Self::HeldDown,
        Self::UntilPressed,
        Self::Times(PlayCount::MIN),
    ];
}

/// As in `app.ini`: `once`, `while_held`, `until_pressed`, `held_down`, or `times:3`.
impl fmt::Display for PlayMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Once => f.write_str("once"),
            Self::WhileHeld => f.write_str("while_held"),
            Self::UntilPressed => f.write_str("until_pressed"),
            Self::HeldDown => f.write_str("held_down"),
            Self::Times(count) => write!(f, "times:{}", count.get()),
        }
    }
}

impl FromStr for PlayMode {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Ok(match text {
            "once" => Self::Once,
            "while_held" => Self::WhileHeld,
            "until_pressed" => Self::UntilPressed,
            "held_down" => Self::HeldDown,
            _ => {
                let count = text.strip_prefix("times:").ok_or(())?;
                let count = count.parse().map_err(|_| ())?;
                Self::Times(PlayCount::new(count).ok_or(())?)
            }
        })
    }
}

/// A recorded macro. Every key that goes down in it goes up again.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Macro {
    steps: Vec<Step>,
    /// How it plays.
    pub mode: PlayMode,
    /// The pauses it plays with. The recorded ones are kept whatever they are.
    pub pauses: Pauses,
}

/// Without the keys.
impl fmt::Debug for Macro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Macro")
            .field("mode", &self.mode)
            .field("pauses", &self.pauses)
            .finish_non_exhaustive()
    }
}

impl Macro {
    /// Returns every press in the order the keys go down, with the pauses that are
    /// played.
    #[must_use]
    pub fn presses(&self) -> Vec<MacroPress> {
        let mut presses: Vec<MacroPress> = Vec::new();
        let mut now = Duration::ZERO;
        for (index, step) in self.steps.iter().enumerate() {
            if index > 0 {
                now += self.pause_before(index);
            }
            if step.is_down {
                presses.push(MacroPress {
                    code: step.code,
                    time: now..now,
                });
            } else if let Some(press) = presses.iter_mut().rfind(|press| press.code == step.code) {
                press.time.end = now;
            }
        }
        presses
    }

    /// Tells whether there is nothing to play.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Takes the keys of `recorded`; how it plays stays as the user chose it.
    pub fn replace_keys(&mut self, recorded: Self) {
        self.steps = recorded.steps;
    }

    /// Returns the times of the press with this index in [`Macro::presses`]; `None`
    /// with fixed pauses, which leave nothing to correct.
    #[must_use]
    pub fn press_times(&self, press: usize) -> Option<PressTimes> {
        let (down, up) = self.steps_of(press)?;
        (self.pauses == Pauses::Recorded).then(|| PressTimes {
            held: self.time_between(down, up),
            pause_after: (up + 1 < self.steps.len()).then(|| self.pause_before(up + 1)),
        })
    }

    /// Makes `change` to the press with this index in [`Macro::presses`]. The keys go
    /// down and up in the same order afterwards, so a time that would change it
    /// becomes the nearest one that does not. With fixed pauses a press can only be
    /// removed.
    pub fn change_press(&mut self, press: usize, change: PressChange) {
        let Some((down, up)) = self.steps_of(press) else {
            return;
        };
        let has_times = self.pauses == Pauses::Recorded;
        match change {
            PressChange::Remove => {
                // The later one first, so the other keeps its index.
                self.remove_step(up);
                self.remove_step(down);
            }
            PressChange::HeldFor(time) if has_times => {
                let others = self.time_between(down, up - 1);
                self.set_pause_before(up, time.saturating_sub(others));
            }
            PressChange::PauseAfter(time) if has_times => self.set_pause_before(up + 1, time),
            PressChange::HeldFor(_) | PressChange::PauseAfter(_) => {}
        }
    }

    /// Returns where the key of a press goes down and up in the steps.
    fn steps_of(&self, press: usize) -> Option<(usize, usize)> {
        let mut steps = self.steps.iter().enumerate();
        let (down, pressed) = steps.by_ref().filter(|(_, step)| step.is_down).nth(press)?;
        let (up, _) = steps.find(|(_, step)| step.code == pressed.code)?;
        Some((down, up))
    }

    /// Returns the time from the step `from` to the step `to`.
    fn time_between(&self, from: usize, to: usize) -> Duration {
        (from + 1..=to).map(|step| self.pause_before(step)).sum()
    }

    fn set_pause_before(&mut self, step: usize, pause: Duration) {
        if let Some(step) = self.steps.get_mut(step) {
            step.pause = as_millis(FixedPause::nearest(pause).get());
        }
    }

    /// Removes one step of a press. The time before it stays where another key is held
    /// meanwhile, so that one is held as long as before, and goes with it otherwise.
    fn remove_step(&mut self, index: usize) {
        let removed = self.steps.remove(index);
        let others = self.steps[..index]
            .iter()
            .filter(|step| step.code != removed.code);
        let (downs, ups): (Vec<&Step>, Vec<&Step>) = others.partition(|step| step.is_down);
        if downs.len() > ups.len()
            && let Some(next) = self.steps.get_mut(index)
        {
            let pause = removed.recorded_pause() + next.recorded_pause();
            next.pause = as_millis(pause.min(MAX_PAUSE));
        }
    }

    fn pause_before(&self, step: usize) -> Duration {
        match self.pauses {
            Pauses::Recorded => self
                .steps
                .get(step)
                .map_or(SHORTEST_PAUSE, |step| step.recorded_pause()),
            Pauses::Fixed(pause) => pause.get(),
        }
    }

    /// Returns the step that is played after the one with the index `last`, and the
    /// pause before it; `None` if nothing follows. After the last step of the macro it is
    /// the first one if it starts over: `play` says which time it plays now, counted
    /// from 1.
    fn step_after(&self, last: usize, play: u8) -> Option<(usize, Duration)> {
        let next = last + 1;
        let again = (0, self.pause_before_again());
        match self.mode {
            PlayMode::HeldDown => {
                let next = (next..self.steps.len()).find(|&step| self.is_first_down(step))?;
                let pause = match self.pauses {
                    // The steps between them are not played, but their time is.
                    Pauses::Recorded => self.time_between(last, next),
                    Pauses::Fixed(pause) => pause.get(),
                };
                Some((next, pause))
            }
            _ if next < self.steps.len() => Some((next, self.pause_before(next))),
            PlayMode::Once => None,
            PlayMode::Times(count) => (play < count.get()).then_some(again),
            PlayMode::WhileHeld | PlayMode::UntilPressed => Some(again),
        }
    }

    /// Tells whether a key goes down for the first time in the step with this index.
    fn is_first_down(&self, index: usize) -> bool {
        let step = self.steps[index];
        let mut before = self.steps[..index].iter();
        step.is_down && before.all(|other| other.code != step.code)
    }

    /// Returns the pause before it starts over.
    const fn pause_before_again(&self) -> Duration {
        match self.pauses {
            Pauses::Recorded => SHORTEST_PAUSE,
            Pauses::Fixed(pause) => pause.get(),
        }
    }

    /// Tells whether every key goes down and then up.
    fn is_balanced(&self) -> bool {
        let mut down = Vec::new();
        for step in &self.steps {
            let at = down.iter().position(|&code| code == step.code);
            match (step.is_down, at) {
                (true, None) => down.push(step.code),
                (false, Some(at)) => {
                    down.swap_remove(at);
                }
                _ => return false,
            }
        }
        down.is_empty()
    }
}

/// As in `app.ini`: the mode, the [`Pauses`], then each step as the key in hexadecimal,
/// `+` down or `-` up, and the pause before it: `once quick 43+0 43-85`.
impl fmt::Display for Macro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.mode, self.pauses)?;
        for step in &self.steps {
            write!(f, " {:02x}", step.code)?;
            f.write_char(if step.is_down { '+' } else { '-' })?;
            write!(f, "{}", step.pause)?;
        }
        Ok(())
    }
}

impl FromStr for Macro {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut words = text.split_whitespace();
        let mode = words.next().ok_or(())?.parse()?;
        let pauses = words.next().ok_or(())?.parse()?;
        let steps = words.map(parse_step).collect::<Option<Vec<Step>>>();
        let parsed = Self {
            steps: steps.ok_or(())?,
            mode,
            pauses,
        };
        // A key left down by a file edited by hand would stay down.
        if parsed.steps.len() > MAX_STEPS || !parsed.is_balanced() {
            return Err(());
        }
        Ok(parsed)
    }
}

fn parse_step(text: &str) -> Option<Step> {
    let sign = text.find(['+', '-'])?;
    let code = u16::from_str_radix(&text[..sign], 16).ok()?;
    let pause: u16 = text[sign + 1..].parse().ok()?;
    let is_pause = Duration::from_millis(pause.into()) <= MAX_PAUSE;
    (is_key(code) && is_pause).then_some(Step {
        code,
        is_down: text[sign..].starts_with('+'),
        pause,
    })
}

/// Returns `pause` as it is kept in a [`Step`].
fn as_millis(pause: Duration) -> u16 {
    u16::try_from(pause.as_millis()).unwrap_or(u16::MAX)
}

/// A replay of a macro on the page: it shows the macro as it was recorded and presses
/// nothing. So it does with [`PlayMode::HeldDown`] too, where the keys really stay down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroReplay {
    /// Tells it from the ones before.
    pub number: u64,
    /// The keyboard.
    pub device: DeviceKey,
    /// The layer of the key.
    pub layer: KeyLayer,
    /// The key that plays the macro.
    pub part: PartId,
    /// The macro as it was then. The page shows the replay only while it is still the
    /// same.
    pub played: Macro,
}

/// Records a macro from keys that go down and up.
#[derive(Clone, PartialEq, Eq)]
pub struct Recorder {
    /// Most steps of the macro.
    most: usize,
    steps: Vec<Step>,
    down: Vec<u16>,
    last_at: Option<Instant>,
}

/// Without the keys.
impl fmt::Debug for Recorder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorder").finish_non_exhaustive()
    }
}

impl Recorder {
    /// Creates a recorder for a macro of up to `most` steps; a key pressed and let go is
    /// two.
    #[must_use]
    pub const fn new(most: usize) -> Self {
        Self {
            most,
            steps: Vec::new(),
            down: Vec::new(),
            last_at: None,
        }
    }

    /// Tells whether there is room for another key. Each key that is down needs a step to
    /// go up.
    #[must_use]
    pub const fn has_room(&self) -> bool {
        self.steps.len() + self.down.len() + 2 <= self.most
    }

    /// Records the key with the virtual-key `code` going down or up at `now`. Returns
    /// `false` if it is left out because there is no room for it.
    pub fn add(&mut self, code: u16, is_down: bool, now: Instant) -> bool {
        let at = self.down.iter().position(|&down| down == code);
        match (is_down, at) {
            (true, None) if !self.has_room() => return false,
            (true, None) => self.down.push(code),
            (false, Some(at)) => {
                self.down.swap_remove(at);
            }
            // It was held before the recording started.
            _ => return true,
        }
        let pause = self.last_at.map_or(Duration::ZERO, |last| {
            now.saturating_duration_since(last).min(MAX_PAUSE)
        });
        self.last_at = Some(now);
        self.steps.push(Step {
            code,
            is_down,
            pause: as_millis(pause),
        });
        true
    }

    /// Returns the virtual-key codes of the keys that went down last, the newest first: all
    /// after the last release.
    pub fn pressed_last(&self) -> impl Iterator<Item = u16> + '_ {
        let last = self.steps.iter().rev().take_while(|step| step.is_down);
        last.map(|step| step.code)
    }

    /// Forgets that the key with the virtual-key `code`, which is still down, went down:
    /// nobody pressed it. The other keys keep their times.
    pub fn take_back(&mut self, code: u16) {
        let Some(at) = self.down.iter().position(|&down| down == code) else {
            return;
        };
        self.down.swap_remove(at);
        self.forget_last_step(code);
    }

    /// Forgets that the key with the virtual-key `code`, which is up, came up last: nobody
    /// let it go. The other keys keep their times.
    pub fn take_back_release(&mut self, code: u16) {
        // One that was held before the recording started has no steps.
        if !self.down.contains(&code) && self.forget_last_step(code) {
            self.down.push(code);
        }
    }

    /// Forgets the last step of the key with this virtual-key `code`; returns whether there
    /// was one.
    fn forget_last_step(&mut self, code: u16) -> bool {
        let mut steps = self.steps.iter();
        let Some(index) = steps.rposition(|step| step.code == code) else {
            return false;
        };
        let removed = self.steps.remove(index);
        let is_first = index == 0;
        if let Some(next) = self.steps.get_mut(index) {
            let pause = Duration::from_millis(u64::from(removed.pause) + u64::from(next.pause));
            next.pause = if is_first {
                0
            } else {
                as_millis(pause.min(MAX_PAUSE))
            };
        } else {
            // The next pause counts from the step before.
            let pause = Duration::from_millis(removed.pause.into());
            let before = self.last_at.and_then(|last| last.checked_sub(pause));
            self.last_at = before.filter(|_| !is_first);
        }
        true
    }

    /// Ends the recording; keys still down go up at once.
    #[must_use]
    pub fn finish(mut self) -> Macro {
        for code in self.down.drain(..).rev() {
            self.steps.push(Step {
                code,
                is_down: false,
                pause: 0,
            });
        }
        Macro {
            steps: self.steps,
            ..Macro::default()
        }
    }
}

/// A macro being played. It plays its own copy, so a change of the macro
/// cannot mix two of them.
pub struct Player {
    played: Macro,
    next: usize,
    /// Which time it plays the macro now, counted from 1.
    play: u8,
    /// When the next step is due; `None` once nothing is left to send.
    due: Option<Instant>,
}

/// Without the keys.
impl fmt::Debug for Player {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Player")
            .field("due", &self.due)
            .finish_non_exhaustive()
    }
}

impl Player {
    /// Starts `played` at `now`, without the pause before the first key.
    #[must_use]
    pub const fn new(played: Macro, now: Instant) -> Self {
        Self {
            played,
            next: 0,
            play: 1,
            due: Some(now),
        }
    }

    /// Returns the macro it plays.
    #[must_use]
    pub const fn played(&self) -> &Macro {
        &self.played
    }

    /// Returns when the next step is due: never again while the macro only holds its
    /// keys down. Windows repeats no key that a program holds, and a game asks only
    /// whether it is down, so there is nothing to send meanwhile.
    #[must_use]
    pub const fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Tells whether it played to the end. A macro that holds its keys down ends only
    /// when it is stopped.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.due.is_none() && self.played.mode != PlayMode::HeldDown
    }

    /// Returns what the steps that are due at `now` send. The caller keeps
    /// count of the keys that are down, because others may hold them too.
    pub fn play(&mut self, now: Instant) -> Vec<Output> {
        let mut outputs = Vec::new();
        while self.due.take_if(|due| now >= *due).is_some() {
            let Some(step) = self.played.steps.get(self.next) else {
                break;
            };
            outputs.push(if step.is_down {
                Output::KeyDown(step.code)
            } else {
                Output::KeyUp(step.code)
            });
            if let Some((next, pause)) = self.played.step_after(self.next, self.play) {
                if next == 0 {
                    self.play = self.play.saturating_add(1);
                }
                self.next = next;
                // From now, so a late turn does not press everything at once.
                self.due = Some(now + pause);
            }
        }
        outputs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u16 = 0xA2;
    const SHIFT: u16 = 0xA0;
    const C: u16 = 0x43;

    fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn copy(rest: &str) -> Macro {
        format!("{rest} a2+0 43+100 43-50 a2-20").parse().unwrap()
    }

    #[test]
    fn macro_text_round_trips_and_leaves_no_key_down() {
        for mode in [
            "once",
            "while_held",
            "until_pressed",
            "held_down",
            "times:2",
            "times:255",
        ] {
            let written = copy(&format!("{mode} recorded"));
            assert!(written.to_string().starts_with(mode));
            assert_eq!(written.to_string().parse(), Ok(written));
        }
        let copied = copy("while_held recorded");
        let codes = copied.presses().into_iter().map(|press| press.code);
        assert_eq!(codes.collect::<Vec<u16>>(), [CTRL, C]);

        for wrong in [
            "",
            "once",
            "twice quick",
            "times quick",
            "times: quick",
            "times:1 quick",
            "times:256 quick",
            "times:-3 quick",
            "once quick 43+0",
            "once quick 43-0",
            "once quick 43+0 43+0 43-0",
            "once quick 01+0 01-0",
            "once quick 43+0 43-10001",
            "once fixed 43+0 43-0",
            "once fixed: 43+0 43-0",
            "once fixed:9 43+0 43-0",
            "once fixed:10001 43+0 43-0",
            "once fixed:-25 43+0 43-0",
            "once fixed:99999999999999999999 43+0 43-0",
        ] {
            assert_eq!(wrong.parse::<Macro>(), Err(()), "{wrong}");
        }
    }

    #[test]
    fn macro_with_fixed_pauses_keeps_the_recorded_ones() {
        for (written, read) in [
            ("once fixed:25", "once fixed:25"),
            ("once fixed:10000", "once fixed:10000"),
            ("once fixed:10", "once quick"),
        ] {
            let mut copied = copy(written);
            assert_eq!(
                copied.to_string(),
                format!("{read} a2+0 43+100 43-50 a2-20")
            );

            copied.pauses = Pauses::Recorded;
            assert_eq!(copied, copy("once recorded"));
        }
        assert_eq!(copy("once quick").pauses, Pauses::default());
        let nearest = |count| FixedPause::nearest(millis(count)).get();
        assert_eq!([nearest(0), nearest(99_999)], [millis(10), millis(10_000)]);
    }

    #[test]
    fn macro_debug_output_shows_no_keys() {
        let copied = copy("once recorded");
        let times = copied.press_times(1).unwrap();
        assert_eq!(times.held, millis(50));
        let change = PressChange::HeldFor(millis(50));
        let text = format!("{copied:?} {:?} {times:?} {change:?}", copied.presses());

        assert!(!text.contains("67") && !text.contains("43"), "{text}");
        assert!(!text.contains("50"), "{text}");
    }

    /// Returns `steps` with their recorded pauses after `change` of the press `press`.
    fn changed(steps: &str, press: usize, change: PressChange) -> String {
        let mut changed: Macro = format!("once recorded {steps}").parse().unwrap();
        changed.change_press(press, change);
        let text = changed.to_string();
        assert_eq!(text.parse(), Ok(changed), "every key goes up again");
        text.replace("once recorded", "").trim_start().to_owned()
    }

    #[test]
    fn press_held_longer_moves_what_comes_after_it() {
        let held = |steps, press, count| changed(steps, press, PressChange::HeldFor(millis(count)));

        let typed = "41+0 41-50 42+100 42-60";
        assert_eq!(held(typed, 0, 200), "41+0 41-200 42+100 42-60");
        // C inside Ctrl, and Ctrl around it.
        let copy = "a2+0 43+100 43-50 a2-20";
        assert_eq!(held(copy, 1, 80), "a2+0 43+100 43-80 a2-20");
        assert_eq!(held(copy, 0, 400), "a2+0 43+100 43-50 a2-250");
        // It cannot go up before C does, and no pause is longer than 10 seconds.
        assert_eq!(held(copy, 0, 30), "a2+0 43+100 43-50 a2-10");
        assert_eq!(held(copy, 0, 60_000), "a2+0 43+100 43-50 a2-10000");
        assert_eq!(held(copy, 1, 0), "a2+0 43+100 43-10 a2-20");
        assert_eq!(held(copy, 2, 80), copy, "there is no such press");
    }

    #[test]
    fn press_gets_another_pause_after_it() {
        let pause =
            |steps, press, count| changed(steps, press, PressChange::PauseAfter(millis(count)));

        let copy = "a2+0 43+100 43-50 a2-20";
        assert_eq!(pause(copy, 1, 300), "a2+0 43+100 43-50 a2-300");
        assert_eq!(pause(copy, 1, 0), "a2+0 43+100 43-50 a2-10");
        assert_eq!(pause(copy, 1, 99_999), "a2+0 43+100 43-50 a2-10000");
        assert_eq!(pause(copy, 0, 300), copy, "nothing comes after Ctrl");
    }

    #[test]
    fn press_times_are_those_that_are_played() {
        let times = |text: &str, press| {
            let times = text.parse::<Macro>().unwrap().press_times(press);
            times.map(|times| (times.held, times.pause_after))
        };

        let copy = "once recorded a2+500 43+100 43-0 a2-20";
        assert_eq!(times(copy, 0), Some((millis(130), None)));
        assert_eq!(times(copy, 1), Some((millis(10), Some(millis(20)))));
        assert_eq!(times(copy, 2), None);
        assert_eq!(times("once quick a2+0 a2-20", 0), None);
    }

    #[test]
    fn removed_press_leaves_the_others_held_as_long_as_before() {
        let removed = |steps, press| changed(steps, press, PressChange::Remove);

        // One after the other: no hole is left.
        let typed = "41+0 41-50 42+100 42-60 43+70 43-80";
        assert_eq!(removed(typed, 0), "42+100 42-60 43+70 43-80");
        assert_eq!(removed(typed, 1), "41+0 41-50 43+70 43-80");
        assert_eq!(removed(typed, 2), "41+0 41-50 42+100 42-60");
        // One inside another.
        let copy = "a2+0 43+100 43-0 a2-20";
        assert_eq!(removed(copy, 1), "a2+0 a2-130");
        assert_eq!(removed(copy, 0), "43+100 43-0");
        // Overlapping: A is held for 110, B for 80, C for 50.
        let rolled = "41+0 42+80 41-30 43+40 42-10 43-40";
        assert_eq!(removed(rolled, 0), "42+80 43+70 42-10 43-40");
        assert_eq!(removed(rolled, 1), "41+0 41-110 43+40 43-50");
        assert_eq!(removed(rolled, 2), "41+0 42+80 41-30 42-50");
        // The same key twice.
        assert_eq!(removed("41+0 41-50 41+70 41-60", 0), "41+70 41-60");
        // 10 seconds are the longest pause also here.
        let long = "a2+0 43+9000 43-9000 a2-9000";
        assert_eq!(removed(long, 1), "a2+0 a2-10000");
        assert_eq!(removed("41+0 41-50", 0), "");
    }

    #[test]
    fn press_of_a_macro_with_fixed_pauses_can_only_be_removed() {
        let mut fixed = copy("once fixed:25");
        for change in [
            PressChange::HeldFor(millis(400)),
            PressChange::PauseAfter(millis(400)),
        ] {
            fixed.change_press(1, change);
        }
        assert_eq!(fixed, copy("once fixed:25"));

        fixed.change_press(1, PressChange::Remove);

        assert_eq!(fixed.to_string(), "once fixed:25 a2+0 a2-170");
        fixed.change_press(0, PressChange::Remove);
        assert!(fixed.is_empty());
        assert_eq!(fixed.to_string().parse(), Ok(fixed));
    }

    #[test]
    fn macro_stays_whole_after_any_corrections() {
        let steps = "41+0 42+80 41-30 43+40 42-10 41+5 43-40 44+0 41-7 44-9";
        for first in 0..5 {
            for second in 0..5 {
                for change in [
                    PressChange::Remove,
                    PressChange::HeldFor(millis(1)),
                    PressChange::HeldFor(millis(50_000)),
                    PressChange::PauseAfter(millis(1)),
                ] {
                    let mut edited: Macro = format!("once recorded {steps}").parse().unwrap();
                    edited.change_press(first, change);
                    edited.change_press(second, PressChange::Remove);
                    edited.change_press(second, change);

                    assert!(edited.is_balanced());
                    assert_eq!(edited.to_string().parse(), Ok(edited));
                }
            }
        }
    }

    #[test]
    fn macro_presses_have_the_pauses_that_are_played() {
        let times = |text: &str| -> Vec<(u16, Duration, Duration)> {
            let presses = text.parse::<Macro>().unwrap().presses().into_iter();
            presses
                .map(|press| (press.code, press.time.start, press.time.end))
                .collect()
        };

        // The pause before the first key is not played.
        assert_eq!(
            times("once recorded a2+500 43+100 43-50 a2-20"),
            [
                (CTRL, millis(0), millis(170)),
                (C, millis(100), millis(150))
            ]
        );
        assert_eq!(
            times("once quick a2+500 43+100 43-50 a2-20"),
            [(CTRL, millis(0), millis(30)), (C, millis(10), millis(20))]
        );
        assert_eq!(
            times("once recorded 43+0 43-50 43+100 43-0"),
            [(C, millis(0), millis(50)), (C, millis(150), millis(160))]
        );
        assert_eq!(
            times("once fixed:300 a2+500 43+100 43-50 a2-20"),
            [
                (CTRL, millis(0), millis(900)),
                (C, millis(300), millis(600))
            ]
        );
        assert_eq!(times("once quick"), []);
    }

    #[test]
    fn recorder_lets_go_of_keys_and_forgets_those_held_before() {
        let start = Instant::now();
        let mut recorder = Recorder::new(MAX_STEPS);
        // Enter was held when the recording started.
        recorder.add(0x0D, false, start);
        recorder.add(CTRL, true, start + millis(10));
        recorder.add(C, true, start + millis(110));
        recorder.add(C, false, start + millis(160));

        let result = recorder.finish();

        assert_eq!(result.to_string(), "once quick a2+0 43+100 43-50 a2-0");
    }

    #[test]
    fn recorder_always_has_room_to_let_go() {
        let now = Instant::now();
        for most in [0, 1, 2, 3, 4, 5, 6, 7, 127, MAX_STEPS] {
            let mut recorder = Recorder::new(most);
            // Ctrl and C stay down while others are tapped, until one is left out.
            let taps = (0x44..0x5B).cycle();
            let is_full = !recorder.add(CTRL, true, now)
                || !recorder.add(C, true, now)
                || !taps
                    .into_iter()
                    .all(|code| recorder.add(code, true, now) && recorder.add(code, false, now));
            assert!(is_full && !recorder.has_room());

            let result = recorder.finish();

            assert!(result.steps.len() <= most && result.steps.len() + 1 >= most);
            assert_eq!(result.to_string().parse(), Ok(result));
        }
    }

    #[test]
    fn recorder_takes_back_a_release_that_nobody_made() {
        let start = Instant::now();
        let mut recorder = Recorder::new(4);
        // It was down before, so the recording does not have it.
        recorder.add(CTRL, false, start);
        recorder.take_back_release(CTRL);
        for (code, is_down, at) in [(SHIFT, true, 0), (SHIFT, false, 90)] {
            recorder.add(code, is_down, start + millis(at));
        }

        recorder.take_back_release(SHIFT);
        assert!(recorder.add(C, true, start + millis(90)), "it fits");
        recorder.add(C, false, start + millis(150));
        recorder.add(SHIFT, false, start + millis(200));

        let expected = "once quick a0+0 43+90 43-60 a0-50";
        assert_eq!(recorder.finish().to_string(), expected);
    }

    #[test]
    fn recorder_knows_the_presses_after_the_last_release() {
        let now = Instant::now();
        let mut recorder = Recorder::new(MAX_STEPS);
        let last = |recorder: &Recorder| recorder.pressed_last().collect::<Vec<u16>>();
        let none: [u16; 0] = [];

        assert_eq!(last(&recorder), none);
        recorder.add(CTRL, true, now);
        recorder.add(C, true, now);
        assert_eq!(last(&recorder), [C, CTRL]);
        recorder.add(C, false, now);
        assert_eq!(last(&recorder), none, "Ctrl was used");
        recorder.add(SHIFT, true, now);
        assert_eq!(last(&recorder), [SHIFT]);
    }

    #[test]
    fn recorder_takes_back_a_key_that_nobody_pressed() {
        let start = Instant::now();
        let recorded = |keys: &[(u16, Option<bool>, u64)]| {
            let mut recorder = Recorder::new(MAX_STEPS);
            for &(code, is_down, at) in keys {
                let at = start + millis(at);
                match is_down {
                    Some(is_down) => assert!(recorder.add(code, is_down, at)),
                    None => recorder.take_back(code),
                }
            }
            recorder.finish().to_string()
        };
        let (down, up, never) = (Some(true), Some(false), None);
        let alt_gr = 0xA5;

        // AltGr after another key, as the first one, and told in the other order.
        let after = [(C, down, 0), (C, up, 50), (CTRL, down, 200)];
        let rest = [(CTRL, never, 200), (alt_gr, down, 200), (alt_gr, up, 280)];
        let expected = "once quick 43+0 43-50 a5+150 a5-80";
        assert_eq!(recorded(&[after, rest].concat()), expected);
        let first = [(CTRL, down, 100)];
        let expected = "once quick a5+0 a5-80";
        assert_eq!(recorded(&[&first[..], &rest].concat()), expected);
        let swapped = [rest[1], rest[0], rest[2]];
        assert_eq!(recorded(&[&first[..], &swapped].concat()), expected);
        let expected = "once quick 43+0 43-50 a5+150 a5-80";
        assert_eq!(recorded(&[after, swapped].concat()), expected);
        // Ctrl that was pressed before stays, and one that is not down.
        let copy = [(CTRL, down, 0), (CTRL, up, 10), (CTRL, never, 10)];
        assert_eq!(recorded(&copy), "once quick a2+0 a2-10");
    }

    #[test]
    fn macro_recorded_again_plays_like_the_one_before() {
        let mut played = copy("while_held recorded");

        played.replace_keys("once quick 41+0 41-5".parse().unwrap());

        assert_eq!(played.to_string(), "while_held recorded 41+0 41-5");
    }

    #[test]
    fn player_keeps_the_recorded_pauses_and_ends() {
        let start = Instant::now();
        let mut player = Player::new(copy("once recorded"), start);

        assert_eq!(player.play(start), [Output::KeyDown(CTRL)]);
        assert_eq!(player.due(), Some(start + millis(100)));
        assert_eq!(player.play(start + millis(99)), []);
        let at = start + millis(100);
        assert_eq!(player.play(at), [Output::KeyDown(C)]);
        let at = at + millis(50);
        assert_eq!(player.play(at), [Output::KeyUp(C)]);
        assert!(!player.is_over());
        let at = at + millis(20);
        assert_eq!(player.play(at), [Output::KeyUp(CTRL)]);

        assert!(player.is_over());
        assert_eq!(player.play(at + millis(20)), []);
    }

    #[test]
    fn player_that_plays_several_times_counts_whole_plays_and_ends() {
        let copies = [
            Output::KeyDown(CTRL),
            Output::KeyDown(C),
            Output::KeyUp(C),
            Output::KeyUp(CTRL),
        ];
        for (mode, count) in [("times:2", 2), ("times:3", 3), ("times:255", 255)] {
            let start = Instant::now();
            let mut player = Player::new(copy(&format!("{mode} fixed:300")), start);
            let mut outputs = Vec::new();
            let mut last = start;
            while let Some(due) = player.due() {
                assert!(!player.is_over(), "{mode}");
                outputs.extend(player.play(due));
                last = due;
            }

            assert_eq!(outputs, copies.repeat(count), "{mode}");
            let pauses = u32::try_from(outputs.len() - 1).unwrap();
            assert_eq!(last - start, millis(300) * pauses, "{mode}");
            assert!(player.is_over(), "{mode}");
            assert_eq!(player.play(last + millis(9_000)), [], "{mode}");
        }
    }

    #[test]
    fn player_that_starts_over_never_spins() {
        let start = Instant::now();
        let mut hasty = copy("until_pressed recorded");
        for step in &mut hasty.steps {
            step.pause = 0;
        }
        let mut player = Player::new(hasty, start);

        for _ in 0..8 {
            let before = player.due().unwrap();
            assert_eq!(player.play(before).len(), 1);
            assert_eq!(player.due(), Some(before + SHORTEST_PAUSE));
        }
        assert!(!player.is_over());
    }

    #[test]
    fn player_makes_the_fixed_pause_also_before_it_starts_over() {
        let mut player = Player::new(copy("until_pressed fixed:300"), Instant::now());

        for _ in 0..6 {
            let before = player.due().unwrap();
            assert_eq!(player.play(before).len(), 1);
            assert_eq!(player.due(), Some(before + millis(300)));
        }
    }

    #[test]
    fn player_plays_what_it_started_with_when_the_macro_is_corrected() {
        let start = Instant::now();
        let mut corrected = copy("once recorded");
        let mut player = Player::new(corrected.clone(), start);
        player.play(start);

        corrected.change_press(0, PressChange::Remove);

        let mut outputs = Vec::new();
        while !player.is_over() {
            outputs.extend(player.play(player.due().unwrap()));
        }
        let rest = [Output::KeyDown(C), Output::KeyUp(C), Output::KeyUp(CTRL)];
        assert_eq!(outputs, rest);
    }

    /// Returns the keys that `steps` hold down, each with the milliseconds since the
    /// start.
    fn held_down(steps: &str) -> Vec<(u16, u128)> {
        let start = Instant::now();
        let mut player = Player::new(format!("held_down {steps}").parse().unwrap(), start);
        let mut downs = Vec::new();
        while let Some(due) = player.due() {
            for output in player.play(due) {
                let Output::KeyDown(code) = output else {
                    panic!("{output:?}");
                };
                downs.push((code, (due - start).as_millis()));
            }
        }
        assert!(!player.is_over(), "it holds its keys");
        assert_eq!(player.play(start + Duration::from_secs(60)), []);
        downs
    }

    #[test]
    fn player_that_holds_puts_every_key_down_once_and_waits() {
        // C goes up before Ctrl, and comes twice.
        let steps = "a2+500 43+100 43-50 43+30 43-40 41+60 41-10 a2-20";

        assert_eq!(
            held_down(&format!("recorded {steps}")),
            [(CTRL, 0), (C, 100), (0x41, 280)]
        );
        assert_eq!(
            held_down(&format!("fixed:300 {steps}")),
            [(CTRL, 0), (C, 300), (0x41, 600)]
        );
        assert_eq!(held_down("quick 43+0 43-10000"), [(C, 0)]);
    }

    #[test]
    fn player_leaves_time_between_keys_recorded_at_once() {
        let start = Instant::now();
        let hasty: Macro = "once recorded a2+0 43+0 43-9 a2-11".parse().unwrap();
        let mut player = Player::new(hasty, start);

        for pause in [10, 10, 11] {
            let before = player.due().unwrap();
            assert_eq!(player.play(before).len(), 1);
            assert_eq!(player.due(), Some(before + millis(pause)));
        }
    }

    #[test]
    fn player_without_the_recorded_pauses_makes_short_ones() {
        let start = Instant::now();
        let mut player = Player::new(copy("once quick"), start);

        assert_eq!(player.play(start + millis(500)).len(), 1);

        assert_eq!(player.due(), Some(start + millis(500) + SHORTEST_PAUSE));
    }
}
