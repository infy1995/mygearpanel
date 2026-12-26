//! How loud the low to high tones are that the computer plays.
//!
//! [`SoundLevels`] is pure: it turns samples into [`Levels`] for lights that
//! follow the music. `listen` (Windows) feeds it with the sound of the default output
//! while its handle lives, never with that of a microphone.
//!
//! The sound of a user is private. Samples and levels stay in memory; neither
//! type can be printed.

use std::f32::consts::TAU;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Number of levels.
const LEVELS: u8 = 20;

/// How many samples one look at the tones takes, a power of two: 43 ms at
/// 48 kHz, so the lowest tones can still be told apart.
const WINDOW: u16 = 2048;
const WINDOW_LEN: usize = WINDOW as usize;

/// From this rate on, neighbouring samples are joined, so that a window of a
/// device with a very high rate is not too short for low tones.
const JOIN_FROM_HZ: u32 = 88_200;
const JOINED_HZ: u32 = 44_100;

/// Channels are analysed in pairs, which costs as much as one alone. Those after
/// the eighth are left out: common devices have no more.
const MOST_PAIRS: usize = 4;

/// The highest tone with a level, and how many times lower the lowest is:
/// 40 Hz to 14 kHz on common devices.
const HIGHEST_HZ: f64 = 14_000.0;
const TONE_RANGE: f64 = 350.0;

/// The highest tone as a part of the sample rate. Only half of the rate can
/// be told apart, which counts on devices with a low rate.
const HIGHEST_PART: f64 = 0.45;

/// Below this a block is silence (-100 dB).
const QUIET: f32 = 1e-5;

/// The loudness that is still dark, and how much more is fully bright.
const DARK_DB: f32 = -70.0;
const RANGE_DB: f32 = 60.0;

/// How long a level needs at least from dark to bright and back.
///
/// Together they keep lights from flashing: four changes between nearly dark
/// (0.1) and nearly bright (0.9) take over a second, so there are never more
/// than three in one, whatever plays. Smaller changes can come more often.
const RISE_SECONDS: f32 = 0.2;
const FALL_SECONDS: f32 = 0.9;

/// The longest time that one update makes up for. A late update moves the
/// levels less instead of jumping.
const LONGEST_STEP: Duration = Duration::from_millis(100);

/// A value of the frequency analysis: real and imaginary part.
type Complex = (f32, f32);

/// How bright a light is for each group of tones, from low to high. All are dark
/// at first.
///
/// Every level is between 0.0 (dark) and 1.0 (bright). It changes between 0.1
/// and 0.9 at most three times in any second, so that lights do not flash. Who
/// shows the levels must not make their curve steeper (more contrast, a
/// threshold that switches a light), or that limit no longer holds.
///
/// There is no `Debug` output on purpose, see the module.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Levels([f32; Self::COUNT]);

impl Levels {
    /// Number of levels.
    pub const COUNT: usize = LEVELS as usize;

    /// Every level at 0.0.
    pub const DARK: Self = Self([0.0; Self::COUNT]);

    /// Returns levels that are all the same.
    #[cfg(test)]
    pub(crate) const fn all(level: f32) -> Self {
        Self([level; Self::COUNT])
    }

    /// Returns the levels, the lowest tones first.
    #[must_use]
    pub const fn get(&self) -> &[f32; Self::COUNT] {
        &self.0
    }

    /// Returns whether every level is dark.
    #[must_use]
    pub fn are_dark(&self) -> bool {
        self.0.iter().all(|&level| level <= 0.0)
    }
}

/// Turns the samples that a device plays into [`Levels`].
///
/// Levels rise quickly and fall slowly.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
///
/// use mygearpanel_app::sound_levels::SoundLevels;
///
/// let mut sound = SoundLevels::new();
/// let step = Duration::from_millis(50);
///
/// // 50 ms of a tone for one speaker.
/// let tone: Vec<f32> = (0..2400_u16)
///     .map(|index| (f32::from(index) * 0.1).sin())
///     .collect();
/// assert!(!sound.update(&tone, 1, 48_000, step).are_dark());
///
/// // Without sound the levels need a moment to fall.
/// assert!(!sound.update(&[], 1, 48_000, step).are_dark());
/// ```
pub struct SoundLevels {
    /// Format of the samples given last, for which `bins` and `recent` are
    /// made.
    channels: u16,
    sample_rate: u32,
    /// The first value of the analysis for each level, and the end.
    bins: [usize; Levels::COUNT + 1],
    /// The newest samples as a ring for each pair of channels; `next` is the
    /// oldest.
    recent: Vec<Vec<Complex>>,
    next: usize,
    /// How many samples are joined into one, and those joined so far.
    join: u16,
    joined: u16,
    joined_sums: [Complex; MOST_PAIRS],
    /// Weight of each sample, which fades both ends of the window.
    weights: Vec<f32>,
    /// The first half of a full turn in steps of one window.
    turns: Vec<Complex>,
    /// Working memory of the analysis, and the power of all channels for each
    /// tone.
    values: Vec<Complex>,
    powers: Vec<f32>,
    levels: Levels,
}

impl SoundLevels {
    /// Creates levels that are all dark.
    #[must_use]
    pub fn new() -> Self {
        let angle = |index: u16| TAU * f32::from(index) / f32::from(WINDOW);
        Self {
            channels: 1,
            sample_rate: 0,
            bins: [0; Levels::COUNT + 1],
            recent: Vec::new(),
            next: 0,
            join: 1,
            joined: 0,
            joined_sums: [(0.0, 0.0); MOST_PAIRS],
            weights: (0..WINDOW)
                .map(|index| 0.5 - 0.5 * angle(index).cos())
                .collect(),
            turns: (0..WINDOW / 2)
                .map(|index| (angle(index).cos(), -angle(index).sin()))
                .collect(),
            values: vec![(0.0, 0.0); WINDOW_LEN],
            powers: vec![0.0; WINDOW_LEN / 2],
            levels: Levels::DARK,
        }
    }

    /// Takes the samples played since the last call and returns the new
    /// levels.
    ///
    /// `samples` holds one value per channel, then the next ones; without
    /// samples the levels fall. `elapsed` is the time since the last call.
    pub fn update(
        &mut self,
        samples: &[f32],
        channels: u16,
        sample_rate: u32,
        elapsed: Duration,
    ) -> &Levels {
        let channels = channels.max(1);
        if (channels, sample_rate) != (self.channels, self.sample_rate) {
            self.set_format(channels, sample_rate);
        }
        let targets = if self.push(samples) {
            self.loudness()
        } else {
            Levels::DARK.0
        };
        let step = elapsed.min(LONGEST_STEP).as_secs_f32();
        for (level, target) in self.levels.0.iter_mut().zip(targets) {
            *level += (target - *level).clamp(-step / FALL_SECONDS, step / RISE_SECONDS);
        }
        &self.levels
    }

    /// Forgets the samples of the old format and finds the values for each
    /// level.
    fn set_format(&mut self, channels: u16, sample_rate: u32) {
        (self.channels, self.sample_rate) = (channels, sample_rate);
        let pairs = usize::from(channels).div_ceil(2).min(MOST_PAIRS);
        self.recent = vec![vec![(0.0, 0.0); WINDOW_LEN]; pairs];
        self.next = 0;
        self.joined = 0;
        self.joined_sums = [(0.0, 0.0); MOST_PAIRS];
        self.join = if sample_rate < JOIN_FROM_HZ {
            1
        } else {
            u16::try_from(sample_rate / JOINED_HZ).unwrap_or(u16::MAX)
        };

        let rate = f64::from(sample_rate.max(1)) / f64::from(self.join);
        let highest = HIGHEST_HZ.min(rate * HIGHEST_PART);
        let lowest = highest / TONE_RANGE;
        let tone_step = TONE_RANGE.powf(1.0 / f64::from(LEVELS));
        let mut bin = 1_u16;
        let mut after_last = 1;
        for (index, first) in (0..).zip(&mut self.bins) {
            let tone = lowest * tone_step.powi(index);
            while f64::from(bin) * rate / f64::from(WINDOW) < tone {
                bin += 1;
            }
            // Every level has a value of its own, however low the tones are.
            bin = bin.max(after_last);
            *first = usize::from(bin);
            after_last = bin + 1;
        }
    }

    /// Adds samples to the rings and returns whether they can be heard.
    fn push(&mut self, samples: &[f32]) -> bool {
        let mut loudest = 0.0_f32;
        for frame in samples.chunks_exact(usize::from(self.channels)) {
            for (sum, pair) in self.joined_sums.iter_mut().zip(frame.chunks(2)) {
                let first = harmless(pair[0]);
                let second = pair.get(1).copied().map_or(0.0, harmless);
                loudest = loudest.max(first.abs()).max(second.abs());
                sum.0 += first;
                sum.1 += second;
            }

            self.joined += 1;
            if self.joined == self.join {
                let count = f32::from(self.join);
                for (ring, sum) in self.recent.iter_mut().zip(&mut self.joined_sums) {
                    ring[self.next] = (sum.0 / count, sum.1 / count);
                    *sum = (0.0, 0.0);
                }
                self.next = (self.next + 1) % WINDOW_LEN;
                self.joined = 0;
            }
        }
        loudest >= QUIET
    }

    /// Returns the level that each group of tones has in the newest samples.
    ///
    /// The power of the channels is added, not their sound: that would cancel
    /// out in opposite phase, and silent channels would weaken an average.
    fn loudness(&mut self) -> [f32; Levels::COUNT] {
        self.powers.fill(0.0);
        for ring in &self.recent {
            // Often only the front speakers of many have sound.
            if ring
                .iter()
                .all(|&(first, second)| first == 0.0 && second == 0.0)
            {
                continue;
            }
            let (newer, older) = ring.split_at(self.next);
            let samples = older.iter().chain(newer).zip(&self.weights);
            for (index, ((first, second), weight)) in samples.enumerate() {
                // The analysis wants its input in the order of the reversed
                // bits.
                let place = index.reverse_bits() >> (usize::BITS - WINDOW.trailing_zeros());
                self.values[place] = (first * weight, second * weight);
            }
            analyse(&mut self.values, &self.turns);

            // Two channels went in as one complex signal. The power of both
            // together is the mean of a value and its mirror image.
            let mirrored = self.values.iter().rev();
            for ((power, value), mirror) in self.powers[1..]
                .iter_mut()
                .zip(&self.values[1..])
                .zip(mirrored)
            {
                *power += f32::midpoint(power_of(*value), power_of(*mirror));
            }
        }

        // A full tone gives a quarter of the window: half of it because of the
        // weights, half because it is there twice, mirrored.
        let full = (f32::from(WINDOW) / 4.0).powi(2);
        let mut levels = [0.0; Levels::COUNT];
        for (level, range) in levels.iter_mut().zip(self.bins.windows(2)) {
            let power = self.powers[range[0]..range[1]]
                .iter()
                .copied()
                .fold(0.0, f32::max);
            let decibels = 10.0 * (power / full).max(f32::MIN_POSITIVE).log10();
            *level = ((decibels - DARK_DB) / RANGE_DB).clamp(0.0, 1.0);
        }
        levels
    }
}

impl Default for SoundLevels {
    fn default() -> Self {
        Self::new()
    }
}

/// The newest levels, handed from the thread that listens to one that sleeps
/// most of the time.
///
/// That one says whether it waits for the next change. While it looks at the
/// levels on its own, it does not have to be woken for each of them.
#[derive(Default)]
pub struct NewestLevels(Mutex<(Levels, bool)>);

impl NewestLevels {
    /// Puts `levels` in place of the last ones. Returns whether somebody waits
    /// for them, once.
    #[must_use]
    pub fn put(&self, levels: &Levels) -> bool {
        let mut newest = self.lock();
        newest.0 = *levels;
        std::mem::take(&mut newest.1)
    }

    /// Returns the newest levels. `is_awaited` says whether [`put`](Self::put)
    /// shall tell of the next ones.
    #[must_use]
    pub fn look(&self, is_awaited: bool) -> Levels {
        let mut newest = self.lock();
        newest.1 = is_awaited;
        newest.0
    }

    fn lock(&self) -> MutexGuard<'_, (Levels, bool)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Without the levels.
impl fmt::Debug for NewestLevels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NewestLevels")
    }
}

/// Listens to the default output and calls `on_levels` with every change of
/// the levels, up to 20 times a second, until the returned value drops.
///
/// `on_levels` runs on a thread of its own and must not wait for the thread
/// that drops the value. Without sound nothing runs once the levels are dark.
///
/// # Errors
///
/// Returns the Windows error if the thread or its events cannot be created. A
/// missing output is no error: the sound of the next one is used.
#[cfg(windows)]
pub fn listen(
    mut on_levels: impl FnMut(&Levels) + Send + 'static,
) -> Result<mygearpanel_win::OutputSound, mygearpanel_win::Error> {
    use std::time::Instant;

    use mygearpanel_win::{Activity, OutputSound};

    let mut sound = SoundLevels::new();
    let mut shown = Levels::DARK;
    let mut last = Instant::now();
    OutputSound::start(move |block| {
        let now = Instant::now();
        let levels = *sound.update(
            block.samples,
            block.channels,
            block.sample_rate,
            now.duration_since(last),
        );
        last = now;
        if levels != shown {
            shown = levels;
            on_levels(&shown);
        }
        if shown.are_dark() {
            Activity::Resting
        } else {
            Activity::Moving
        }
    })
}

/// Returns the power of one value of the analysis.
fn power_of((real, imaginary): Complex) -> f32 {
    real * real + imaginary * imaginary
}

/// Returns `sample` within -1.0 to 1.0, and silence for what is no number.
fn harmless(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

/// Splits a signal into its tones (a fast Fourier transform), in place.
///
/// `values` comes in the order of the reversed bits. Analyses of neighbouring
/// halves are joined into one of twice the length until one is left.
fn analyse(values: &mut [Complex], turns: &[Complex]) {
    let mut half = 1;
    while half < values.len() {
        for pair in values.chunks_exact_mut(2 * half) {
            let (left, right) = pair.split_at_mut(half);
            let steps = turns.iter().step_by(turns.len() / half);
            for ((a, b), turn) in left.iter_mut().zip(right).zip(steps) {
                let turned = (b.0 * turn.0 - b.1 * turn.1, b.0 * turn.1 + b.1 * turn.0);
                *b = (a.0 - turned.0, a.1 - turned.1);
                *a = (a.0 + turned.0, a.1 + turned.1);
            }
        }
        half *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(50);

    /// 50 ms of a tone, the same on every channel.
    fn tone(hz: f64, volume: f32, channels: u16, sample_rate: u32) -> Vec<f32> {
        let rate = f64::from(sample_rate);
        (0..sample_rate / 20)
            .map(|index| f64::from(index) / rate)
            .flat_map(|time| {
                #[expect(clippy::cast_possible_truncation, reason = "a sample is an f32")]
                let sample = (time * hz * std::f64::consts::TAU).sin() as f32 * volume;
                std::iter::repeat_n(sample, usize::from(channels))
            })
            .collect()
    }

    /// The levels after `samples` have been played for a second.
    fn settled(samples: &[f32], channels: u16, sample_rate: u32) -> Levels {
        let mut sound = SoundLevels::new();
        for _ in 0..20 {
            sound.update(samples, channels, sample_rate, STEP);
        }
        sound.levels
    }

    fn brightest(levels: &Levels) -> usize {
        let all = levels.get().iter().enumerate();
        all.max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
    }

    /// The level that a tone belongs to when 40 Hz to 14 kHz are divided.
    fn level_of(hz: f64) -> usize {
        (1_u16..20)
            .take_while(|&index| 40.0 * 350_f64.powf(f64::from(index) / 20.0) <= hz)
            .count()
    }

    #[test]
    fn tone_lands_in_its_level_at_any_rate_and_channel_count() {
        for sample_rate in [44_100, 48_000, 88_200, 96_000, 192_000, 384_000] {
            for channels in [1, 2, 6] {
                for hz in [110.0, 440.0, 800.0, 3_000.0, 9_000.0] {
                    let samples = tone(hz, 0.02, channels, sample_rate);

                    let levels = settled(&samples, channels, sample_rate);

                    assert_eq!(
                        brightest(&levels),
                        level_of(hz),
                        "{hz} Hz, {channels} channels at {sample_rate} Hz"
                    );
                }
            }
        }
    }

    #[test]
    fn higher_tone_lands_higher_at_a_low_rate() {
        for sample_rate in [8_000, 16_000] {
            let places = [100.0, 400.0, 1_600.0, 3_200.0]
                .map(|hz| brightest(&settled(&tone(hz, 0.02, 1, sample_rate), 1, sample_rate)));

            assert!(places.is_sorted_by(|a, b| a < b), "{places:?}");
        }
    }

    #[test]
    fn louder_tone_is_brighter() {
        let quiet = settled(&tone(440.0, 0.003, 2, 48_000), 2, 48_000);
        let loud = settled(&tone(440.0, 0.03, 2, 48_000), 2, 48_000);

        let place = level_of(440.0);
        assert!(quiet.get()[place] > 0.1);
        assert!(loud.get()[place] > quiet.get()[place] + 0.2);
    }

    /// 50 ms of a tone on some of `channels`: the volume of each that has it.
    fn tone_on(volumes: &[f32], channels: u16) -> Vec<f32> {
        tone(440.0, 1.0, 1, 48_000)
            .iter()
            .flat_map(|sample| {
                (0..usize::from(channels))
                    .map(move |channel| volumes.get(channel).unwrap_or(&0.0) * sample)
            })
            .collect()
    }

    #[test]
    fn opposite_phase_is_as_bright_as_the_same_phase() {
        let place = level_of(440.0);

        let same = settled(&tone_on(&[0.02, 0.02], 2), 2, 48_000).get()[place];
        let opposite = settled(&tone_on(&[0.02, -0.02], 2), 2, 48_000).get()[place];

        assert!(same > 0.3);
        assert!((same - opposite).abs() < 0.01, "{same} and {opposite}");
    }

    #[test]
    fn silent_channels_do_not_change_the_level() {
        let place = level_of(440.0);
        let stereo = settled(&tone_on(&[0.02, 0.02], 2), 2, 48_000).get()[place];

        for channels in [6, 8, 12] {
            let level = settled(&tone_on(&[0.02, 0.02], channels), channels, 48_000).get()[place];

            assert!(
                (level - stereo).abs() < 0.01,
                "{channels}: {level}, {stereo}"
            );
        }
    }

    #[test]
    fn sound_of_any_channel_counts() {
        for channel in 0..8 {
            let mut volumes = [0.0; 8];
            volumes[channel] = 0.02;

            let levels = settled(&tone_on(&volumes, 8), 8, 48_000);

            assert!(levels.get()[level_of(440.0)] > 0.3, "channel {channel}");
        }
    }

    #[test]
    fn silence_stays_dark() {
        let zeros = settled(&vec![0.0; 4_800], 2, 48_000);
        let nothing = settled(&[], 2, 48_000);

        assert!(zeros.are_dark());
        assert!(nothing.are_dark());
    }

    #[test]
    fn level_rises_quickly_and_falls_slowly() {
        let mut sound = SoundLevels::new();
        let place = level_of(440.0);
        let loud = tone(440.0, 1.0, 1, 48_000);
        let mut up = 0;
        while sound.levels.get()[place] < 1.0 {
            sound.update(&loud, 1, 48_000, STEP);
            up += 1;
        }

        let mut down = 0;
        while !sound.levels.are_dark() {
            sound.update(&[], 1, 48_000, STEP);
            down += 1;
        }

        assert!((4..=5).contains(&up), "{up} steps up");
        assert!((18..=19).contains(&down), "{down} steps down");
    }

    #[test]
    fn late_update_does_not_jump() {
        let mut sound = SoundLevels::new();
        let loud = tone(440.0, 1.0, 1, 48_000);

        let levels = sound.update(&loud, 1, 48_000, Duration::from_hours(1));

        assert!(levels.get().iter().all(|&level| level <= 0.51));
    }

    #[test]
    fn loud_beats_change_at_most_three_times_in_any_second() {
        let loud = tone(440.0, 1.0, 1, 48_000);
        let place = level_of(440.0);
        for tenths in (7..=100).step_by(3) {
            let mut sound = SoundLevels::new();
            let mut bright = false;
            let mut changes: Vec<u32> = Vec::new();
            for turn in 0..200_u32 {
                // Half of each beat is loud; a tenth hertz is 200 turns.
                let is_loud = turn * tenths % 200 < 100;
                let block: &[f32] = if is_loud { &loud } else { &[] };
                let level = sound.update(block, 1, 48_000, STEP).get()[place];
                if (!bright && level > 0.9) || (bright && level < 0.1) {
                    bright = !bright;
                    changes.push(turn);
                }
            }

            assert!(!changes.is_empty(), "beat of {tenths}/10 Hz is not seen");
            // 20 turns are a second.
            let too_fast = changes.windows(4).any(|four| four[3] - four[0] < 20);
            assert!(!too_fast, "beat of {tenths}/10 Hz changes too often");
        }
    }

    /// The sound that changes the level as often as it can: loud until the
    /// level is bright, then silent until it is dark.
    #[test]
    fn worst_sound_changes_at_most_three_times_in_any_second() {
        let loud = tone(440.0, 1.0, 1, 48_000);
        let place = level_of(440.0);
        for step_ms in [10_u16, 50, 100] {
            let step = Duration::from_millis(step_ms.into());
            let mut sound = SoundLevels::new();
            let mut bright = false;
            let mut changes: Vec<u32> = Vec::new();
            for turn in 0..500_u32 {
                let block: &[f32] = if bright { &[] } else { &loud };
                let level = sound.update(block, 1, 48_000, step).get()[place];
                if (!bright && level > 0.9) || (bright && level < 0.1) {
                    bright = !bright;
                    changes.push(turn * u32::from(step_ms));
                }
            }

            let shortest = changes.windows(4).map(|four| four[3] - four[0]).min();
            assert!(shortest.unwrap() >= 1_000, "{shortest:?} ms");
        }
    }

    #[test]
    fn newest_levels_tell_once_and_only_somebody_who_waits() {
        let newest = NewestLevels::default();
        let (one, other) = (Levels::all(0.5), Levels::all(0.6));

        assert!(!newest.put(&one), "nobody waits");
        assert!(newest.look(true) == one);
        assert!(newest.put(&other));
        assert!(!newest.put(&one), "it was told");
        assert!(newest.look(true) == one);
        assert!(newest.look(false) == one);
        assert!(!newest.put(&other), "it looks by itself");
        assert_eq!(format!("{newest:?}"), "NewestLevels");
    }

    #[test]
    fn broken_samples_are_harmless() {
        let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -1e30];
        let mut sound = SoundLevels::new();

        for _ in 0..40 {
            let levels = sound.update(&bad.repeat(1_000), 2, 48_000, STEP);
            assert!(levels.get().iter().all(|level| (0.0..=1.0).contains(level)));
        }
        for _ in 0..40 {
            sound.update(&vec![0.0; 4_800], 2, 48_000, STEP);
        }

        assert!(sound.levels.are_dark());
    }

    #[test]
    fn impossible_formats_are_harmless() {
        let samples = tone(440.0, 1.0, 1, 48_000);

        for (channels, sample_rate) in [(0, 48_000), (1, 0), (1, 1), (u16::MAX, u32::MAX)] {
            let levels = settled(&samples, channels, sample_rate);

            assert!(levels.get().iter().all(|level| (0.0..=1.0).contains(level)));
        }
    }
}
