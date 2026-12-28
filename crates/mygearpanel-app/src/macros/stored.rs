//! A [`Macro`] in the form in which a keyboard stores it and plays it itself.

use mygearpanel_core::{KeyMacro, MacroEvent, MacroMode, MacroPlay, MacroSpec};

use super::{MAX_STEPS, Macro, PlayMode, SHORTEST_PAUSE};
use crate::key_actions::usage_of_code;

/// Why a keyboard cannot store a [`Macro`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotStorable {
    /// Nothing is recorded.
    Empty,
    /// It has a key that a keyboard cannot press.
    UnknownKey,
    /// The keyboard does not play macros in that way. None hears of the release of a key, as
    /// [`PlayMode::WhileHeld`] needs.
    Mode,
}

/// Returns how many steps a recorded macro can have that takes up to `bytes` in a keyboard
/// with this `spec`: each is an event there, unless a pause is split. With
/// [`PlayMode::HeldDown`] there are never more.
#[must_use]
pub fn steps_in(spec: &MacroSpec, bytes: usize) -> usize {
    let events = bytes.saturating_sub(spec.bytes_per_macro);
    let steps = events.checked_div(spec.bytes_per_event);
    steps.unwrap_or(0).min(MAX_STEPS)
}

/// Returns the ways to play a macro that a keyboard with this `spec` offers, in the order of
/// the page.
#[must_use]
pub fn modes_in(spec: &MacroSpec) -> Vec<PlayMode> {
    let modes = PlayMode::ALL.into_iter();
    modes
        .filter(|&mode| play_of(mode, spec).is_some())
        .collect()
}

/// Returns how a key of a keyboard with this `spec` plays its macro in this `mode`; `None` if
/// it cannot.
fn play_of(mode: PlayMode, spec: &MacroSpec) -> Option<MacroPlay> {
    let (mode, play) = match mode {
        PlayMode::Once => (MacroMode::Once, MacroPlay::Once),
        PlayMode::Times(count) => (MacroMode::Times, MacroPlay::Times(count)),
        PlayMode::UntilPressed => (MacroMode::UntilPressed, MacroPlay::UntilPressed),
        PlayMode::HeldDown => (MacroMode::Held, MacroPlay::UntilPressed),
        PlayMode::WhileHeld => return None,
    };
    spec.modes.contains(&mode).then_some(play)
}

impl Macro {
    /// Returns what a keyboard with this `spec` stores and how its key plays it.
    ///
    /// The same keys and pauses give the same events in every mode but
    /// [`PlayMode::HeldDown`], so another mode changes only the work of the key. A keyboard
    /// that starts over waits only a moment before it, whatever the pauses are.
    ///
    /// The macros in a keyboard are known by these events. If the same text gave others, those
    /// that are stored already would count as macros of another program.
    ///
    /// # Errors
    ///
    /// Returns why the macro cannot be stored. No key is ever left out.
    pub fn to_stored(&self, spec: &MacroSpec) -> Result<(KeyMacro, MacroPlay), NotStorable> {
        let play = play_of(self.mode, spec).ok_or(NotStorable::Mode)?;
        let longest = spec.longest_pause.max(SHORTEST_PAUSE);
        let mut events = Vec::with_capacity(self.steps.len());
        let mut next = (!self.is_empty()).then_some(0);
        while let Some(index) = next {
            // The keyboard starts over by itself.
            let after = self
                .step_after(index, u8::MAX)
                .filter(|&(step, _)| step > index);
            let step = self.steps[index];
            let mut event = MacroEvent {
                key: usage_of_code(step.code).ok_or(NotStorable::UnknownKey)?,
                is_down: step.is_down,
                pause_after: longest,
            };
            let mut pause = match after {
                Some((_, pause)) => pause,
                None if self.mode == PlayMode::HeldDown => {
                    // It ends with a key that goes down, so nothing lets go of them.
                    events.push(event);
                    SHORTEST_PAUSE
                }
                None => SHORTEST_PAUSE,
            };
            // Meanwhile the key goes the same way once more, which changes nothing.
            while pause > longest {
                events.push(event);
                pause -= longest;
            }
            // What is left of a long pause can be too short.
            event.pause_after = pause.max(SHORTEST_PAUSE);
            events.push(event);
            next = after.map(|(step, _)| step);
        }
        if events.is_empty() {
            return Err(NotStorable::Empty);
        }
        Ok((KeyMacro { events }, play))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use mygearpanel_core::PlayCount;

    use super::super::{Recorder, Step};
    use super::*;

    /// Shift and F13, then F14.
    const STEPS: &str = "a0+500 7c+100 7c-50 a0-0 7d+30 7d-40";

    fn stored(text: &str) -> Result<(KeyMacro, MacroPlay), NotStorable> {
        text.parse::<Macro>().unwrap().to_stored(&SPEC)
    }

    /// Returns the usage, the direction and the pause in milliseconds of each event.
    fn events(text: &str) -> Vec<(u8, bool, u128)> {
        let (contents, _) = stored(text).unwrap();
        let events = contents.events.into_iter();
        events
            .map(|event| (event.key.0, event.is_down, event.pause_after.as_millis()))
            .collect()
    }

    #[test]
    fn stored_macro_waits_after_each_event_as_long_as_the_macro_before_the_next() {
        assert_eq!(
            events(&format!("once recorded {STEPS}")),
            [
                (0xE1, true, 100),
                (0x68, true, 50),
                // Recorded at the same time.
                (0x68, false, 10),
                (0xE1, false, 30),
                (0x69, true, 40),
                (0x69, false, 10),
            ]
        );
        for (pauses, millis) in [("quick", 10), ("fixed:300", 300)] {
            let events = events(&format!("once {pauses} {STEPS}"));
            let waits: Vec<u128> = events.iter().map(|&(_, _, pause)| pause).collect();
            assert_eq!(waits, [millis, millis, millis, millis, millis, 10]);
        }
    }

    #[test]
    fn stored_macro_has_the_same_events_in_every_mode_that_plays_all_its_steps() {
        for pauses in ["recorded", "quick", "fixed:300"] {
            let (once, play) = stored(&format!("once {pauses} {STEPS}")).unwrap();
            assert_eq!(play, MacroPlay::Once);
            for (mode, expected) in [
                (
                    "times:3",
                    MacroPlay::Times(PlayCount::new(3).expect("3 is a count")),
                ),
                ("times:255", MacroPlay::Times(PlayCount::MAX)),
                ("until_pressed", MacroPlay::UntilPressed),
            ] {
                let (contents, play) = stored(&format!("{mode} {pauses} {STEPS}")).unwrap();
                assert_eq!(play, expected);
                assert!(contents == once, "{mode} {pauses}");
            }
        }
    }

    #[test]
    fn stored_macro_that_holds_puts_every_key_down_and_never_up() {
        // F13 comes twice.
        let steps = "a0+0 7c+100 7c-50 7c+30 7c-40 7d+60 7d-10 a0-20";
        let expected = |first, second| {
            [
                (0xE1, true, first),
                (0x68, true, second),
                (0x69, true, 60_000),
                (0x69, true, 10),
            ]
        };

        assert_eq!(
            events(&format!("held_down recorded {steps}")),
            expected(100, 180)
        );
        assert_eq!(
            events(&format!("held_down fixed:300 {steps}")),
            expected(300, 300)
        );
        assert_eq!(
            events("held_down quick 7c+0 7c-0"),
            [(0x68, true, 60_000), (0x68, true, 10)]
        );
        let (_, play) = stored("held_down quick 7c+0 7c-0").unwrap();
        assert_eq!(play, MacroPlay::UntilPressed);
    }

    #[test]
    fn stored_macro_that_holds_splits_a_pause_that_is_too_long_for_one_event() {
        // F13 is tapped for 130 seconds between the two that are held.
        let taps = "7c+10000 7c-10000 ".repeat(6);
        let steps = format!("a0+0 7c+10 7c-0 {taps}7d+10000 7d-0 a0-0");

        assert_eq!(
            events(&format!("held_down recorded {steps}")),
            [
                (0xE1, true, 10),
                (0x68, true, 60_000),
                (0x68, true, 60_000),
                (0x68, true, 10_010),
                (0x69, true, 60_000),
                (0x69, true, 10),
            ]
        );
    }

    #[test]
    fn stored_macro_that_holds_never_leaves_a_pause_that_is_too_short() {
        // F13 is tapped for that long between the two that are held.
        let taps = "7c-10000 7c+10000 7c-10000 7c+10000 7c-10000 7c+500 7c-500";
        for (over, rest) in [(0, None), (1, Some(10)), (9, Some(10)), (11, Some(11))] {
            let last = 9000 + over;
            let steps = format!("a0+0 7c+10 {taps} 7d+{last} 7d-0 a0-0");
            let mut expected = vec![(0xE1, true, 10), (0x68, true, 60_000)];
            expected.extend(rest.map(|rest| (0x68, true, rest)));
            expected.extend([(0x69, true, 60_000), (0x69, true, 10)]);

            assert_eq!(
                events(&format!("held_down recorded {steps}")),
                expected,
                "{over}"
            );
        }
    }

    #[test]
    fn macro_that_the_keyboard_cannot_play_is_refused() {
        assert_eq!(stored("once quick"), Err(NotStorable::Empty));
        assert_eq!(stored("held_down quick"), Err(NotStorable::Empty));
        assert_eq!(
            stored(&format!("while_held quick {STEPS}")),
            Err(NotStorable::Mode)
        );
        // Between two keys that can be stored.
        for mode in ["once", "held_down"] {
            let mut odd: Macro = format!("{mode} quick {STEPS}").parse().unwrap();
            for (place, is_down) in [(1, true), (2, false)] {
                odd.steps.insert(
                    place,
                    Step {
                        code: 0xFF,
                        is_down,
                        pause: 0,
                    },
                );
            }
            assert_eq!(odd.to_stored(&SPEC), Err(NotStorable::UnknownKey), "{mode}");
        }
    }

    const SPEC: MacroSpec = MacroSpec {
        bytes: 512,
        count: 100,
        bytes_per_macro: 4,
        bytes_per_event: 4,
        modes: &[
            MacroMode::Once,
            MacroMode::Times,
            MacroMode::UntilPressed,
            MacroMode::Held,
        ],
        longest_pause: Duration::from_secs(60),
        pause_between_plays: Duration::from_millis(12),
        stops_when_read: true,
    };

    #[test]
    fn keyboard_with_fewer_ways_to_play_stores_only_those() {
        let spec = MacroSpec {
            modes: &[MacroMode::Once, MacroMode::UntilPressed],
            longest_pause: Duration::from_millis(200),
            ..SPEC
        };
        let stored = |mode: &str| {
            let played: Macro = format!("{mode} recorded {STEPS}").parse().unwrap();
            played.to_stored(&spec)
        };

        assert_eq!(modes_in(&spec), [PlayMode::Once, PlayMode::UntilPressed]);
        for mode in ["times:3", "held_down", "while_held"] {
            assert_eq!(stored(mode), Err(NotStorable::Mode), "{mode}");
        }
        let (_, play) = stored("until_pressed").unwrap();
        assert_eq!(play, MacroPlay::UntilPressed);

        // The keyboard cannot wait half a second at once.
        let slow: Macro = "once recorded 7c+0 7c-500".parse().unwrap();
        let (contents, _) = slow.to_stored(&spec).unwrap();
        let events = contents.events.iter();
        let events: Vec<_> = events
            .map(|event| (event.is_down, event.pause_after.as_millis()))
            .collect();
        let expected = [(true, 200), (true, 200), (true, 100), (false, 10)];
        assert_eq!(events, expected);
    }

    #[test]
    fn recorded_macro_fits_into_the_bytes_that_are_free() {
        for (bytes, steps) in [(0, 0), (4, 0), (11, 1), (12, 2), (512, 127), (9999, 400)] {
            assert_eq!(steps_in(&SPEC, bytes), steps, "{bytes}");
        }
        for bytes in [12, 13, 100, 512] {
            let now = Instant::now();
            let mut recorder = Recorder::new(steps_in(&SPEC, bytes));
            let mut codes = (0x41..0x5B).cycle();
            while recorder.has_room() {
                let code = codes.next().expect("it goes round");
                recorder.add(code, true, now);
                recorder.add(code, false, now);
            }
            let mut played = recorder.finish();
            for mode in [PlayMode::Once, PlayMode::HeldDown] {
                played.mode = mode;
                let (contents, _) = played.to_stored(&SPEC).expect("it can be stored");
                assert!(SPEC.len_of(&contents) <= bytes, "{mode}, {bytes}");
            }
        }
    }

    #[test]
    fn stored_macro_needs_the_bytes_of_its_events() {
        let len = |mode: &str| SPEC.len_of(&stored(&format!("{mode} quick {STEPS}")).unwrap().0);

        assert_eq!(len("once"), 28);
        // Three keys, and the last one once more.
        assert_eq!(len("held_down"), 20);
    }
}
