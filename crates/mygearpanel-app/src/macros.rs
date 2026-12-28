//! Macros: keys recorded once and pressed again with one key.
//!
//! Pure rules: recording, the text in `app.ini` and what is sent when. A
//! macro is what the user typed, so its `Debug` output shows no keys.

use std::fmt::{self, Write as _};
use std::ops::Range;
use std::str::FromStr;
use std::time::{Duration, Instant};

use mygearpanel_core::PartId;

use crate::control::Output;
use crate::key_actions::is_key;
use crate::settings_store::DeviceKey;

/// Most steps of a macro; a key pressed and let go is two.
pub const MAX_STEPS: usize = 400;

/// Longest pause that is recorded.
const MAX_PAUSE: Duration = Duration::from_secs(10);

/// Pause between two steps without the recorded pauses, the shortest one with
/// them, and the one before a macro starts over. Programs miss keys that come all at once.
const QUICK_PAUSE: Duration = Duration::from_millis(10);

/// One key that goes down or up.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Step {
    /// Virtual-key code.
    code: u16,
    is_down: bool,
    /// Time since the step before, in milliseconds.
    pause: u16,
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

/// How long a macro plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlayMode {
    /// Once for each press of its key.
    #[default]
    Once,
    /// Over and over while its key is held.
    WhileHeld,
    /// Over and over until its key is pressed again.
    UntilPressed,
}

impl PlayMode {
    /// Every mode in the order of the page.
    pub const ALL: [Self; 3] = [Self::Once, Self::WhileHeld, Self::UntilPressed];

    const fn as_key(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::WhileHeld => "while_held",
            Self::UntilPressed => "until_pressed",
        }
    }
}

/// A recorded macro. Every key that goes down in it goes up again.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Macro {
    steps: Vec<Step>,
    /// How long it plays.
    pub mode: PlayMode,
    /// Whether it keeps the pauses as they were recorded.
    pub has_pauses: bool,
}

/// Without the keys.
impl fmt::Debug for Macro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Macro")
            .field("mode", &self.mode)
            .field("has_pauses", &self.has_pauses)
            .finish_non_exhaustive()
    }
}

impl Macro {
    /// Returns every press in the order the keys go down, with the pauses that are
    /// played: the recorded ones or short ones.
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

    fn pause_before(&self, step: usize) -> Duration {
        let recorded = self.steps.get(step).map_or(0, |step| step.pause);
        if self.has_pauses {
            // Keys pressed at almost the same time are recorded without one.
            Duration::from_millis(recorded.into()).max(QUICK_PAUSE)
        } else {
            QUICK_PAUSE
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

/// As in `app.ini`: the mode, `recorded` or `quick` pauses, then each step as
/// the key in hexadecimal, `+` down or `-` up, and the pause before it:
/// `once quick 43+0 43-85`.
impl fmt::Display for Macro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.mode.as_key())?;
        f.write_str(if self.has_pauses {
            " recorded"
        } else {
            " quick"
        })?;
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
        let mode = words.next().ok_or(())?;
        let mode = PlayMode::ALL
            .into_iter()
            .find(|known| known.as_key() == mode);
        let has_pauses = match words.next() {
            Some("recorded") => true,
            Some("quick") => false,
            _ => return Err(()),
        };
        let steps = words.map(parse_step).collect::<Option<Vec<Step>>>();
        let parsed = Self {
            steps: steps.ok_or(())?,
            mode: mode.ok_or(())?,
            has_pauses,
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

/// A replay of a macro on the page: it shows what the macro does and presses nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroReplay {
    /// Tells it from the ones before.
    pub number: u64,
    /// The keyboard.
    pub device: DeviceKey,
    /// The key that plays the macro.
    pub part: PartId,
    /// The macro as it was then. The page shows the replay only while it is still the
    /// same.
    pub played: Macro,
}

/// Records a macro from keys that go down and up.
#[derive(Default)]
pub struct Recorder {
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
    /// Records the key with the virtual-key `code` going down or up at `now`.
    /// Returns whether there is room for another one.
    pub fn add(&mut self, code: u16, is_down: bool, now: Instant) -> bool {
        let at = self.down.iter().position(|&down| down == code);
        match (is_down, at) {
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
            pause: u16::try_from(pause.as_millis()).unwrap_or(0),
        });
        // Each key that is down needs a step to go up.
        self.steps.len() + self.down.len() + 2 <= MAX_STEPS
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
    due: Instant,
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
            due: now,
        }
    }

    /// Returns the macro it plays.
    #[must_use]
    pub const fn played(&self) -> &Macro {
        &self.played
    }

    /// Returns when the next step is due.
    #[must_use]
    pub const fn due(&self) -> Instant {
        self.due
    }

    /// Tells whether it played to the end.
    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.next >= self.played.steps.len()
    }

    /// Returns what the steps that are due at `now` send. The caller keeps
    /// count of the keys that are down, because others may hold them too.
    pub fn play(&mut self, now: Instant) -> Vec<Output> {
        let mut outputs = Vec::new();
        while now >= self.due {
            let Some(step) = self.played.steps.get(self.next) else {
                break;
            };
            outputs.push(if step.is_down {
                Output::KeyDown(step.code)
            } else {
                Output::KeyUp(step.code)
            });
            self.next += 1;
            if self.is_over() {
                if self.played.mode != PlayMode::Once {
                    self.next = 0;
                    self.due = now + QUICK_PAUSE;
                }
                break;
            }
            // From now, so a late turn does not press everything at once.
            self.due = now + self.played.pause_before(self.next);
        }
        outputs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u16 = 0xA2;
    const C: u16 = 0x43;

    fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn copy(rest: &str) -> Macro {
        format!("{rest} a2+0 43+100 43-50 a2-20").parse().unwrap()
    }

    #[test]
    fn macro_text_round_trips_and_leaves_no_key_down() {
        let copied = copy("while_held recorded");
        assert_eq!(copied.to_string().parse(), Ok(copied.clone()));
        let codes = copied.presses().into_iter().map(|press| press.code);
        assert_eq!(codes.collect::<Vec<u16>>(), [CTRL, C]);

        for wrong in [
            "",
            "once",
            "twice quick",
            "once quick 43+0",
            "once quick 43-0",
            "once quick 43+0 43+0 43-0",
            "once quick 01+0 01-0",
            "once quick 43+0 43-10001",
        ] {
            assert_eq!(wrong.parse::<Macro>(), Err(()), "{wrong}");
        }
    }

    #[test]
    fn macro_debug_output_shows_no_keys() {
        let copied = copy("once quick");
        let text = format!("{copied:?} {:?}", copied.presses());

        assert!(!text.contains("67") && !text.contains("43"), "{text}");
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
        assert_eq!(times("once quick"), []);
    }

    #[test]
    fn recorder_lets_go_of_keys_and_forgets_those_held_before() {
        let start = Instant::now();
        let mut recorder = Recorder::default();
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
        let mut recorder = Recorder::default();
        recorder.add(CTRL, true, now);
        let mut is_down = false;
        loop {
            is_down = !is_down;
            if !recorder.add(C, is_down, now) {
                break;
            }
        }

        let result = recorder.finish();

        assert!(result.steps.len() <= MAX_STEPS);
        assert_eq!(result.to_string().parse(), Ok(result));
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
        assert_eq!(player.due(), start + millis(100));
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
    fn player_that_starts_over_never_spins() {
        let start = Instant::now();
        let mut hasty = copy("until_pressed recorded");
        for step in &mut hasty.steps {
            step.pause = 0;
        }
        let mut player = Player::new(hasty, start);

        for _ in 0..8 {
            let before = player.due();
            assert_eq!(player.play(before).len(), 1);
            assert_eq!(player.due(), before + QUICK_PAUSE);
        }
        assert!(!player.is_over());
    }

    #[test]
    fn player_leaves_time_between_keys_recorded_at_once() {
        let start = Instant::now();
        let hasty: Macro = "once recorded a2+0 43+0 43-9 a2-11".parse().unwrap();
        let mut player = Player::new(hasty, start);

        for pause in [10, 10, 11] {
            let before = player.due();
            assert_eq!(player.play(before).len(), 1);
            assert_eq!(player.due(), before + millis(pause));
        }
    }

    #[test]
    fn player_without_the_recorded_pauses_makes_short_ones() {
        let start = Instant::now();
        let mut player = Player::new(copy("once quick"), start);

        assert_eq!(player.play(start + millis(500)).len(), 1);

        assert_eq!(player.due(), start + millis(500) + QUICK_PAUSE);
    }
}
