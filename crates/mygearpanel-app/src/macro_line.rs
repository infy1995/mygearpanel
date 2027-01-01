//! What a macro presses and when, as the page shows it: on its time line, and on the
//! drawing of the keys while it is replayed.
//!
//! It knows nothing of where the macro is kept, so it is the same for every keyboard.
//! Both show what was recorded, also of a macro that keeps its keys down until it is
//! pressed again.

use std::fmt;
use std::ops::Range;
use std::time::Duration;

use mygearpanel_core::PartId;
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Replay;
use mygearpanel_ui::widget::{TimeBar, TimeLine};

/// Most keys of a macro that are named in its line of words.
const NAMED_KEYS: usize = 8;

/// The longest replay. The last picture may come a little late, and it must be over
/// after 1.5 seconds (docs/DESIGN.md, "Movement").
const LONGEST_REPLAY: Duration = Duration::from_millis(1400);

/// The shortest replay: without its recorded pauses a macro is over before anybody sees
/// it.
const SHORTEST_REPLAY: Duration = Duration::from_millis(600);

/// How long a key of the drawing is down at least, also when a long macro is shown
/// faster: shorter than this nobody would see it.
const SHORTEST_SINK: Duration = Duration::from_millis(80);

/// How long a key is up again before its next press, where there is room, so that a
/// picture shows it.
const SHORTEST_RISE: Duration = Duration::from_millis(60);

/// A key that a macro presses.
#[derive(Clone, PartialEq)]
struct Row {
    name: String,
    /// Where it is on the drawing, if it is there.
    part: Option<PartId>,
}

/// A press of the key of a row, from when it goes down until it goes up.
#[derive(Clone, PartialEq)]
struct Press {
    row: usize,
    time: Range<Duration>,
}

/// What a macro presses and when.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct MacroLine {
    /// Each key once, in the order of its first press.
    rows: Vec<Row>,
    /// Every press, in the order the keys go down.
    presses: Vec<Press>,
}

/// Without the keys: they are what the user typed.
impl fmt::Debug for MacroLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MacroLine").finish_non_exhaustive()
    }
}

impl MacroLine {
    /// Creates the line of `presses`, each with its key and its time from the start of
    /// the macro, in the order the keys go down. `face` returns the name of a key and
    /// where it is on the drawing.
    pub fn new<Key: PartialEq>(
        presses: impl IntoIterator<Item = (Key, Range<Duration>)>,
        face: impl Fn(&Key) -> (String, Option<PartId>),
    ) -> Self {
        let mut keys: Vec<Key> = Vec::new();
        let mut line = Self::default();
        for (key, time) in presses {
            let row = keys.iter().position(|known| *known == key);
            let row = row.unwrap_or_else(|| {
                let (name, part) = face(&key);
                line.rows.push(Row { name, part });
                keys.push(key);
                keys.len() - 1
            });
            line.presses.push(Press { row, time });
        }
        line
    }

    /// Tells whether there is nothing to play.
    pub const fn is_empty(&self) -> bool {
        self.presses.is_empty()
    }

    /// Returns the names of the keys of the first presses.
    fn first_keys(&self) -> Vec<&str> {
        let names = self.presses.iter().map(|press| {
            let row = self.rows.get(press.row);
            row.map_or("", |row| row.name.as_str())
        });
        names.take(NAMED_KEYS).collect()
    }

    /// Returns what the time line shows, as a sentence to be heard, the `picked` press
    /// first, so that the arrow keys on it are heard at once; empty without a press.
    /// `spoken` returns the whole name of a key of the drawing.
    pub fn told(
        &self,
        strings: &Strings,
        picked: Option<usize>,
        spoken: impl Fn(PartId) -> Option<String>,
    ) -> String {
        if self.is_empty() {
            return String::new();
        }
        let name = |press: &Press| {
            let row = self.rows.get(press.row);
            let full = row.and_then(|row| spoken(row.part?));
            full.unwrap_or_else(|| row.map_or_default(|row| row.name.clone()))
        };
        let names: Vec<String> = self.presses.iter().take(NAMED_KEYS).map(name).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let more = self.presses.len().saturating_sub(NAMED_KEYS);
        let millis = u32::try_from(self.length().as_millis()).unwrap_or(u32::MAX);
        let all = (strings.macro_told)(&names, more, millis);
        let picked = picked.and_then(|at| Some((at, self.presses.get(at)?)));
        match picked {
            Some((at, press)) => {
                let picked = (strings.macro_picked)(at + 1, self.presses.len(), &name(press));
                format!("{picked}; {all}")
            }
            None => all,
        }
    }

    /// Returns the names of the first keys, e.g. `Ctrl · C`.
    pub fn keys(&self) -> String {
        let mut names = self.first_keys();
        if self.presses.len() > NAMED_KEYS {
            names.push("...");
        }
        names.join(" · ")
    }

    /// Returns the name of the key of the press with this index.
    pub fn key_of(&self, press: usize) -> Option<&str> {
        let row = self.rows.get(self.presses.get(press)?.row)?;
        Some(&row.name)
    }

    /// Returns how long the macro takes.
    fn length(&self) -> Duration {
        let ends = self.presses.iter().map(|press| press.time.end);
        ends.max().unwrap_or_default()
    }

    /// Returns `time` as parts of the whole.
    fn shares(&self, time: &Range<Duration>) -> Range<f32> {
        let length = self.length();
        if length.is_zero() {
            return 0.0..0.0;
        }
        time.start.div_duration_f32(length)..time.end.div_duration_f32(length)
    }

    /// Returns the time line of the page.
    pub fn time_line(&self, strings: &Strings) -> TimeLine {
        let names = self.rows.iter().map(|row| row.name.clone()).collect();
        let bars = self.presses.iter().map(|press| TimeBar {
            row: press.row,
            time: self.shares(&press.time),
        });
        let line = TimeLine::new(names, bars.collect()).others(strings.macro_more_keys);
        if self.is_empty() {
            return line;
        }
        let millis = u32::try_from(self.length().as_millis()).unwrap_or(u32::MAX);
        line.ends("0", (strings.seconds)(millis))
    }

    /// Returns the replay with `number`: in real time, unless that would be too long or
    /// too short to follow.
    pub fn replay(&self, number: u64) -> Replay {
        Replay {
            number,
            length: self.length().clamp(SHORTEST_REPLAY, LONGEST_REPLAY),
        }
    }

    /// Returns the keys of the drawing that go down in the replay, each with its time as
    /// parts of the whole. `place` finds a part on the drawing.
    pub fn sinking(
        &self,
        place: impl Fn(PartId) -> Option<usize>,
    ) -> impl Iterator<Item = (usize, Range<f32>)> {
        let length = self.replay(0).length;
        let least = SHORTEST_SINK.div_duration_f32(length);
        let rise = SHORTEST_RISE.div_duration_f32(length);
        self.presses
            .iter()
            .enumerate()
            .filter_map(move |(at, press)| {
                let index = place(self.rows.get(press.row)?.part?)?;
                let end = self.shares(&press.time).end;
                let start = self.sink_start(at, least)?;
                let mut later = (at + 1..).zip(&self.presses[at + 1..]);
                let next = later.find(|(_, other)| other.row == press.row);
                let next = next.and_then(|(next, _)| self.sink_start(next, least));
                let longer = next.map_or(start + least, |next| {
                    let rise = rise.min((next - start) / 2.0);
                    (start + least).min(next - rise)
                });
                Some((index, start..end.max(longer)))
            })
    }

    /// Returns when the key of the press `at` goes down on the drawing, as a part of the
    /// whole: as in the macro, but the last ones earlier, so that they are down for
    /// `least` before all is over. The key was up before that.
    fn sink_start(&self, at: usize, least: f32) -> Option<f32> {
        let press = self.presses.get(at)?;
        let mut earlier = self.presses[..at].iter();
        let before = earlier.rfind(|other| other.row == press.row);
        let up_since = before.map_or(0.0, |before| self.shares(&before.time).end);
        let start = self.shares(&press.time).start;
        Some(start.min(1.0 - least).max(up_since.midpoint(start)))
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;

    use super::*;

    const fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    /// Returns the line of `presses`: the number of a key, and when it goes down and up.
    fn line(presses: &[(u8, u64, u64)]) -> MacroLine {
        let presses = presses.iter();
        let presses = presses.map(|&(key, down, up)| (key, millis(down)..millis(up)));
        MacroLine::new(presses, |key| (format!("K{key}"), Some(PartId(*key))))
    }

    fn sinking(line: &MacroLine) -> Vec<(usize, Range<f32>)> {
        line.sinking(|part| Some(usize::from(part.0))).collect()
    }

    #[test]
    fn macro_line_has_one_row_for_a_key_pressed_twice() {
        let line = line(&[(1, 0, 400), (2, 100, 200), (1, 500, 1000)]);

        let names: Vec<&str> = line.rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["K1", "K2"]);
        let rows: Vec<usize> = line.presses.iter().map(|press| press.row).collect();
        assert_eq!(rows, [0, 1, 0]);
        assert_eq!(line.keys(), "K1 · K2 · K1");
        assert_eq!([line.key_of(1), line.key_of(3)], [Some("K2"), None]);
        assert_eq!(line.replay(3).length, millis(1000));
        assert_eq!(sinking(&line)[1], (2, 0.1..0.2));
    }

    #[test]
    fn macro_line_names_only_the_first_keys() {
        let presses: Vec<_> = (0..9_u8).map(|key| (key, 0, 10)).collect();

        assert!(!line(&presses[..8]).keys().ends_with("..."));
        assert!(line(&presses).keys().ends_with("K7 · ..."));
    }

    #[test]
    fn macro_line_replays_a_long_macro_faster_and_a_short_one_slower() {
        assert_eq!(line(&[(1, 0, 60_000)]).replay(1).length, LONGEST_REPLAY);
        assert_eq!(line(&[(1, 0, 10)]).replay(1).length, SHORTEST_REPLAY);
        assert!(LONGEST_REPLAY < millis(1500));
    }

    #[test]
    fn macro_line_sinks_every_key_of_a_long_macro_long_enough_to_be_seen() {
        let presses: Vec<_> = (0..200_u8)
            .map(|key| (key, u64::from(key) * 100, u64::from(key) * 100 + 50))
            .collect();
        let line = line(&presses);
        let length = line.replay(1).length;

        let sinking = sinking(&line);

        assert_eq!(sinking.len(), 200);
        for (_, time) in sinking {
            let start = length.mul_f32(time.start);
            let seen = length.mul_f32(time.end).min(length).saturating_sub(start);
            assert!(seen + millis(1) >= SHORTEST_SINK, "{time:?}");
        }
    }

    #[test]
    fn macro_line_lets_a_key_pressed_many_times_come_up_every_time() {
        // Apart by the shortest pause, by that of a fast hand, and more than fit.
        for (count, held, apart) in [(10, 10, 20), (12, 50, 100), (3, 5, 200), (60, 10, 20)] {
            let presses: Vec<_> = (0..count)
                .map(|press| (1, press * apart, press * apart + held))
                .collect();
            let sinking = sinking(&line(&presses));

            assert_eq!(sinking.len(), presses.len());
            assert!(sinking.iter().all(|(_, time)| time.start < time.end));
            for pair in sinking.windows(2) {
                let (down, up) = (
                    pair[0].1.end - pair[0].1.start,
                    pair[1].1.start - pair[0].1.end,
                );
                assert!(up > 0.2 * down, "{count}, {held}, {apart}: {pair:?}");
            }
        }
    }

    #[test]
    fn macro_line_lets_a_key_come_up_before_a_last_press_that_was_moved() {
        // The last press begins 30 ms before the end, so it goes down earlier.
        let line = line(&[(1, 0, 900), (2, 900, 910), (2, 970, 1000)]);

        let sinking = sinking(&line);

        let (before, last) = (&sinking[1].1, &sinking[2].1);
        assert!(last.start < 0.96, "{last:?}");
        assert!(last.start - before.end > 0.01, "{before:?} {last:?}");
    }

    #[test]
    fn macro_line_without_a_length_or_a_place_on_the_drawing_is_shown() {
        let sudden = line(&[(1, 0, 0)]);
        assert!(sinking(&sudden)[0].1.start.abs() < f32::EPSILON);
        assert_eq!(sudden.sinking(|_| None).count(), 0);

        assert!(MacroLine::default().is_empty());
        assert_eq!(MacroLine::default().keys(), "");
        assert_eq!(sinking(&MacroLine::default()), []);
    }

    #[test]
    fn macro_line_debug_output_shows_no_keys() {
        let line = line(&[(1, 0, 123)]);
        let shown = line.time_line(Language::English.strings());

        let text = format!("{line:?} {shown:?}");

        assert!(!text.contains("K1") && !text.contains("123"), "{text}");
    }
}
