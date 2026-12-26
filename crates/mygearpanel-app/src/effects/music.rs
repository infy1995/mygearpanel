//! The bars that follow the music: how far they reach over each part of a
//! keyboard.

use std::time::Duration;

use mygearpanel_core::{KeyboardLayout, KeyboardPart};

use super::{AGAIN, WHOLE, fraction, middle_of, part_of, random, share_of, swing};
use crate::sound_levels::Levels;

/// How long a light needs at least from its resting color to that of its bar
/// and back.
const RISE: Duration = Duration::from_millis(200);
const FALL: Duration = Duration::from_millis(800);

/// The longest time that one picture makes up for. A late one moves the lights
/// less instead of making them jump.
const LONGEST_STEP: Duration = Duration::from_millis(100);

/// How high the end of a bar is that fades, in the unit of a
/// [`Place`](mygearpanel_core::Place): a letter key is 100 high.
const SOFT_END: u32 = 100;

/// How long a bar of the example needs at least to rise and fall, in
/// milliseconds, and how much longer some take.
const EXAMPLE_BEAT: u32 = 1200;
const EXAMPLE_SLOWER: u32 = 1200;

/// How high a bar of the example is at least, as a part of its highest place,
/// and how much lower than the one before that is.
const EXAMPLE_LEAST: u32 = WHOLE / 10;
const EXAMPLE_FALLS: u32 = WHOLE / 40;

/// How far the bars of the music reach over each light of a keyboard.
///
/// A light may only begin to get brighter a moment after it last began to, until
/// then it stays as it is. So it never flashes more than three times a second,
/// whatever plays, where a flash goes at least half the way between dark and
/// bright. Smaller changes may come a little more often. The levels alone would
/// not ensure that, because a bar passes a key in a small part of its way.
///
/// It follows from the sound of the user, so it is only kept in memory and has
/// no `Debug` output.
#[derive(Clone, Default)]
pub struct Bars {
    /// In the order of the parts of the layout; empty before any sound.
    lights: Vec<Light>,
}

impl Bars {
    /// Lets the bars on a keyboard with `layout` go towards `levels` for the
    /// time `elapsed` since the last call.
    pub fn follow(&mut self, layout: &KeyboardLayout, levels: &Levels, elapsed: Duration) {
        self.go_to(layout, &levels.get().map(whole_share), elapsed);
    }

    fn go_to(&mut self, layout: &KeyboardLayout, levels: &[u32; Levels::COUNT], elapsed: Duration) {
        self.lights.resize(layout.parts().count(), Light::default());
        for (part, light) in layout.parts().zip(&mut self.lights) {
            light.follow(reach(layout, part, levels), elapsed);
        }
    }

    /// Returns bars as some music might move them, at `time`, for a picture
    /// that shows what the effect does. No sound is needed for it.
    pub(crate) fn example(layout: &KeyboardLayout, time: Duration) -> Self {
        let levels = std::array::from_fn(|at| {
            let bar = u32::try_from(at).unwrap_or(0);
            let beat = EXAMPLE_BEAT + random(bar, 0) % EXAMPLE_SLOWER;
            let start = Duration::from_millis((random(bar, 1) % beat).into());
            let turn = share_of(time + start, Duration::from_millis(beat.into()));
            // Low tones are mostly the loudest.
            let highest = WHOLE - bar * EXAMPLE_FALLS;
            part_of(
                highest,
                EXAMPLE_LEAST + part_of(swing(turn), WHOLE - EXAMPLE_LEAST),
            )
        });
        let mut bars = Self::default();
        bars.set(layout, &levels);
        bars
    }

    /// Puts the bars where `levels` want them, at once.
    fn set(&mut self, layout: &KeyboardLayout, levels: &[u32; Levels::COUNT]) {
        let lights = layout.parts().map(|part| Light {
            share: reach(layout, part, levels),
            ..Light::default()
        });
        self.lights = lights.collect();
    }

    /// Tells whether a light is not yet where the levels want it.
    #[must_use]
    pub fn are_moving(&self) -> bool {
        self.lights.iter().any(|light| light.share != light.target)
    }

    /// Returns how much each part of the layout has of the color of its bar.
    pub(super) fn shares(&self) -> impl Iterator<Item = u32> {
        let known = self.lights.iter().map(|light| light.share);
        known.chain(std::iter::repeat(0))
    }
}

/// How much one light has of the color of its bar.
#[derive(Clone, Copy, Default)]
struct Light {
    share: u32,
    target: u32,
    /// Whether it got brighter when it changed last.
    is_rising: bool,
    /// How long it may not begin to get brighter.
    waits: Duration,
}

impl Light {
    /// Goes towards `target` for the time `elapsed`.
    fn follow(&mut self, target: u32, elapsed: Duration) {
        self.target = target;
        self.waits = self.waits.saturating_sub(elapsed);
        let step = |full| fraction(millis(elapsed.min(LONGEST_STEP)), millis(full));
        if target < self.share {
            self.is_rising = false;
            self.share = target.max(self.share.saturating_sub(step(FALL)));
        } else if target > self.share {
            if !self.is_rising {
                if !self.waits.is_zero() {
                    return;
                }
                self.is_rising = true;
                self.waits = AGAIN;
            }
            self.share = target.min(self.share + step(RISE));
        }
    }
}

/// Returns how far the bar over `part` reaches over it, from nothing to
/// [`WHOLE`], when the bars are as high as `levels`. A place between the middles
/// of two bars has some of both.
fn reach(layout: &KeyboardLayout, part: &KeyboardPart, levels: &[u32; Levels::COUNT]) -> u32 {
    let (width, height) = layout.size;
    let (across, _) = middle_of(part);
    let count = u32::try_from(Levels::COUNT).unwrap_or(1);
    let along = fraction(u64::from(across) * u64::from(count), width.into());
    let from_first = along.saturating_sub(WHOLE / 2);
    let left = (from_first / WHOLE) as usize;
    let level = |at: usize| levels[at.min(Levels::COUNT - 1)];
    let share = from_first % WHOLE;
    let level = part_of(WHOLE - share, level(left)) + part_of(share, level(left + 1));

    let tall = u32::from(part.place.height).max(SOFT_END);
    let bottom = u32::from(height).saturating_sub(u32::from(part.place.y) + tall);
    let over = part_of(level, height.into()).saturating_sub(bottom);
    fraction(over.into(), tall.into()).min(WHOLE)
}

/// Returns `time` in milliseconds.
fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// Returns `level`, which is between 0.0 and 1.0, as a part of [`WHOLE`].
fn whole_share(level: f32) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and 65535"
    )]
    let share = (level.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u32;
    share
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use mygearpanel_core::{LightFrame, PartId, PartKind, RgbColor};
    use mygearpanel_devices::K100_LAYOUT as LAYOUT;

    use super::super::flashes::{HALF, QUARTER, Watch};
    use super::super::{EdgeLight, Picture, Scene};
    use super::*;
    use crate::sound_levels::SoundLevels;

    const STEP: Duration = Duration::from_millis(50);
    const OWN: RgbColor = RgbColor::new(0, 200, 240);

    fn scene(effect: &str, edge: EdgeLight) -> Scene<'static> {
        Scene {
            layout: &LAYOUT,
            effect: effect.parse().unwrap(),
            edge,
        }
    }

    fn picture_of(scene: &Scene<'_>, own: RgbColor, bars: &Bars) -> Picture {
        scene.picture_with(&LightFrame::filled(own), Duration::ZERO, &[], bars)
    }

    /// Returns the bars after `levels` have played for a while.
    fn settled(levels: [u32; Levels::COUNT]) -> Bars {
        let mut bars = Bars::default();
        for _ in 0..40 {
            bars.go_to(&LAYOUT, &levels, STEP);
        }
        bars
    }

    /// Returns the key nearest to this place.
    fn part_at(across: u32, down: u32) -> PartId {
        let away = |part: &&KeyboardPart| {
            let middle = middle_of(part);
            middle.0.abs_diff(across) + middle.1.abs_diff(down)
        };
        let keys = LAYOUT.parts().filter(|part| part.kind == PartKind::Key);
        keys.min_by_key(away).unwrap().id
    }

    #[test]
    fn silence_shows_the_own_colors_dimmed_and_needs_no_timer() {
        let scene = scene("music", EdgeLight::Own);
        let mut quiet = Bars::default();
        quiet.follow(&LAYOUT, &Levels::DARK, STEP);

        for bars in [Bars::default(), quiet] {
            let picture = picture_of(&scene, OWN, &bars);

            assert_eq!(picture.next_in, None);
            for part in LAYOUT.parts() {
                let color = picture.frame.color(part.id);
                let is_key = scene.is_key(part);
                let expected = if is_key {
                    RgbColor::new(0, 50, 60)
                } else {
                    OWN
                };
                assert_eq!(color, expected, "{:?}", part.id);
            }
        }
    }

    #[test]
    fn bar_grows_from_the_bottom_row_up_and_its_end_is_soft() {
        let scene = scene("music two #ff0000 #ff0000", EdgeLight::Own);
        // Up to the middle of the fourth row from below.
        let bars = settled([WHOLE * 7 / 16; Levels::COUNT]);

        let frame = picture_of(&scene, OWN, &bars).frame;

        let rows = [750, 650, 550, 450, 350, 220];
        let column = rows.map(|down| frame.color(part_at(450, down)).r);
        assert_eq!([column[0], column[1], column[2]], [255; 3]);
        assert!((115..=140).contains(&column[3]), "{column:?}");
        assert_eq!([column[4], column[5]], [0; 2]);
    }

    #[test]
    fn low_tones_are_on_the_left_and_high_ones_on_the_right() {
        let scene = scene("music two #ff0000 #ff0000", EdgeLight::Own);
        let mut low = [0; Levels::COUNT];
        low[2] = WHOLE;
        let mut high = [0; Levels::COUNT];
        high[17] = WHOLE;
        let (left, right) = (part_at(300, 450), part_at(2150, 450));

        for (levels, lit, dark) in [(low, left, right), (high, right, left)] {
            let frame = picture_of(&scene, OWN, &settled(levels)).frame;

            assert!(frame.color(lit).r > 200, "{:?}", frame.color(lit));
            assert_eq!(frame.color(dark).r, 0);
        }
    }

    #[test]
    fn bars_have_two_colors_from_below_or_one_of_the_rainbow_each() {
        let loud = settled([WHOLE; Levels::COUNT]);
        let two = picture_of(&scene("music", EdgeLight::Own), OWN, &loud).frame;
        let rainbow = picture_of(&scene("music rainbow", EdgeLight::Own), OWN, &loud).frame;
        let (below, above) = (part_at(450, 750), part_at(450, 220));

        assert!(two.color(below).r < 60, "green: {:?}", two.color(below));
        assert!(two.color(above).r > 170, "yellow: {:?}", two.color(above));
        let first = rainbow.color(part_at(1200, 750));
        assert_ne!(first, rainbow.color(part_at(2100, 750)));
        // The two ends are not alike.
        let ends = [part_at(80, 450), part_at(2400, 450)].map(|part| rainbow.color(part));
        assert!(ends[0].b < 50 && ends[1].b > 150, "{ends:?}");
    }

    #[test]
    fn edge_follows_the_music_only_like_the_keys() {
        let loud = settled([WHOLE; Levels::COUNT]);
        let parts = [PartId(140), PartId(137), PartId(182), PartId(190)];
        let own = picture_of(&scene("music", EdgeLight::Own), OWN, &loud).frame;
        let like = picture_of(&scene("music", EdgeLight::LikeKeys), OWN, &loud).frame;
        let quiet = scene("music", EdgeLight::LikeKeys);
        let quiet = picture_of(&quiet, OWN, &Bars::default()).frame;

        for part in parts {
            assert_eq!(own.color(part), OWN);
            assert_ne!(like.color(part), OWN);
            assert_ne!(like.color(part), quiet.color(part));
        }
        let rainbow = picture_of(&scene("music", EdgeLight::Rainbow), OWN, &Bars::default());
        assert!(rainbow.next_in.is_some());
        assert_ne!(rainbow.frame.color(parts[0]), OWN);
    }

    #[test]
    fn bars_move_softly_and_stop_when_they_are_there() {
        let mut bars = Bars::default();
        let mut before: Vec<u32> = bars.shares().take(150).collect();
        let (up, down) = ([WHOLE; Levels::COUNT], [0; Levels::COUNT]);
        for (levels, most) in [(up, 2), (down, 8)] {
            let mut pictures = 0;
            loop {
                // As late as it likes.
                bars.go_to(&LAYOUT, &levels, Duration::from_secs(pictures));
                let now: Vec<u32> = bars.shares().take(150).collect();
                let jump = now
                    .iter()
                    .zip(&before)
                    .map(|(one, other)| one.abs_diff(*other));
                assert!(jump.max().unwrap() <= WHOLE / 2 + 1);
                before = now;
                pictures += 1;
                if !bars.are_moving() {
                    break;
                }
                assert!(pictures < 20);
            }
            assert!(pictures >= most, "{pictures}");
        }
        assert!(before.iter().all(|&share| share == 0));
    }

    /// Returns 50 ms of a sound with tones for every level from `at`
    /// milliseconds on, which is as loud as `volume` says for each millisecond.
    fn sound(at: u32, tones: &[f32], volume: impl Fn(u32) -> f32) -> Vec<f32> {
        let samples = tones.iter().zip(0_u32..);
        samples
            .map(|(tone, index)| tone * volume(at + index / 48))
            .collect()
    }

    /// Returns 50 ms at 48 kHz of a tone for every level, all as loud.
    fn all_tones() -> Vec<f32> {
        let tones = (0..20_u8).map(|index| 40.0 * 350_f32.powf((f32::from(index) + 0.5) / 20.0));
        // Whole waves in 50 ms, so that the blocks fit together.
        let tones: Vec<f32> = tones.map(|hz: f32| (hz / 20.0).round() * 20.0).collect();
        (0..2400_u16)
            .map(|index| {
                let time = f32::from(index) / 48_000.0;
                let sum: f32 = tones.iter().map(|hz| (TAU * hz * time).sin()).sum();
                sum / 20.0
            })
            .collect()
    }

    /// The effects that are watched, each with the own colors: bright on dark,
    /// red on another color, a color on red, and the usual ones.
    const WATCHED: [(&str, RgbColor); 5] = [
        ("music two #ff0000 #ff0000", RgbColor::new(0, 0, 0)),
        ("music two #ff0000 #ff0000", RgbColor::new(0, 255, 0)),
        ("music two #0055ff #0055ff", RgbColor::new(255, 0, 0)),
        ("music rainbow", RgbColor::new(255, 255, 255)),
        ("music", OWN),
    ];

    /// A change that is hard to see on a single key, a tenth of the way.
    const SMALL: u8 = 25;

    /// Returns the most flashes of a light in a second while the computer plays
    /// with this `volume` for six seconds, for every one of [`WATCHED`] and small,
    /// middle and big changes. A picture is made every `pause` milliseconds.
    fn most_flashes(volume: impl Fn(u32) -> f32, pause: u32) -> usize {
        let tones = all_tones();
        let mut levels = SoundLevels::new();
        let mut bars = Bars::default();
        let scenes = WATCHED.map(|(effect, own)| (scene(effect, EdgeLight::LikeKeys), own));
        let limits = [SMALL, QUARTER, HALF];
        let mut watches = scenes.each_ref().map(|_| limits.map(Watch::new));
        let mut picture_at = 0;
        for at in (0..6_000).step_by(50) {
            let block = sound(at, &tones, &volume);
            let levels = *levels.update(&block, 1, 48_000, STEP);
            if at < picture_at {
                continue;
            }
            picture_at = at + pause;
            bars.follow(&LAYOUT, &levels, Duration::from_millis(pause.into()));
            for ((scene, own), watches) in scenes.iter().zip(&mut watches) {
                let frame = picture_of(scene, *own, &bars).frame;
                for watch in watches {
                    let colors = LAYOUT.parts().map(|part| frame.color(part.id));
                    watch.look(at.into(), colors);
                }
            }
        }
        let most = watches.iter().flatten().map(Watch::most).max().unwrap();
        assert!(most > 0, "nothing was seen");
        most
    }

    #[test]
    fn loud_beats_never_flash_a_light_more_than_three_times_a_second() {
        for tenths in (10..=120).step_by(5) {
            // Half of each beat is loud, to silence or to something quieter.
            for quiet in [0.0, 0.05] {
                let volume = |at: u32| {
                    if at * tenths % 10_000 < 5_000 {
                        1.0
                    } else {
                        quiet
                    }
                };

                let flashes = most_flashes(volume, 50);

                assert!(flashes <= 3, "{tenths}/10 Hz, {quiet}: {flashes}");
            }
        }
    }

    #[test]
    fn short_and_uneven_beats_never_flash_a_light_more_than_three_times_a_second() {
        for run in 0..30 {
            // Beats of 30 to 100 ms with pauses of 50 to 450 ms.
            let mut ends = Vec::new();
            let mut end = 0;
            for number in 0..200 {
                let length = random(run, number);
                end += if number % 2 == 0 {
                    30 + length % 70
                } else {
                    50 + length % 400
                };
                ends.push(end);
            }
            let volume = |at: u32| {
                let number = ends.partition_point(|&end| end <= at);
                if number % 2 == 0 { 1.0 } else { 0.0 }
            };
            let pause = [50, 100, 150][run as usize % 3];

            let flashes = most_flashes(volume, pause);

            assert!(flashes <= 3, "run {run}: {flashes}");
        }
    }

    /// Whatever the levels do, also what no sound does to them.
    #[test]
    fn jumping_levels_never_flash_a_light_more_than_three_times_a_second() {
        let shown = WATCHED.map(|(effect, own)| (scene(effect, EdgeLight::LikeKeys), own));
        for run in 0..40 {
            let (scene, own) = shown[run as usize % WATCHED.len()];
            let mut bars = Bars::default();
            let mut watches = [SMALL, QUARTER, HALF].map(Watch::new);
            let mut at = 0;
            for turn in 0..200 {
                let elapsed = 50 + random(run, turn) % 40;
                at += u64::from(elapsed);
                let calm = 1 + run % 6;
                let levels = std::array::from_fn(|level| {
                    let level = u32::try_from(level).unwrap() * u32::from(run % 2 == 0);
                    random(1000 * run + level, turn / calm) % WHOLE
                });
                bars.go_to(&LAYOUT, &levels, Duration::from_millis(elapsed.into()));
                let frame = picture_of(&scene, own, &bars).frame;
                for watch in &mut watches {
                    watch.look(at, LAYOUT.parts().map(|part| frame.color(part.id)));
                }
            }

            let most = watches.iter().map(Watch::most).max().unwrap();
            assert!((1..=3).contains(&most), "run {run}: {most}");
        }
    }

    #[test]
    fn example_moves_calmly_with_high_and_low_bars() {
        for (effect, own) in WATCHED {
            let scene = scene(effect, EdgeLight::LikeKeys);
            let mut watches = [SMALL, QUARTER, HALF].map(Watch::new);
            for at in (0..60_000).step_by(50) {
                let bars = Bars::example(&LAYOUT, Duration::from_millis(at));
                let frame = picture_of(&scene, own, &bars).frame;
                for watch in &mut watches {
                    watch.look(at, LAYOUT.parts().map(|part| frame.color(part.id)));
                }
                let shares: Vec<u32> = bars.shares().take(LAYOUT.parts().count()).collect();
                assert!(shares.contains(&0) && shares.contains(&WHOLE), "{at}");
            }

            let most = watches.iter().map(Watch::most).max().unwrap();
            assert!((1..=3).contains(&most), "{effect}: {most}");
        }
    }

    /// Returns the light of the whole keyboard as one color.
    fn mean_of(frame: &LightFrame) -> RgbColor {
        let count = u32::try_from(LAYOUT.parts().count()).unwrap();
        let mean = |channel: fn(RgbColor) -> u8| {
            let colors = LAYOUT.parts().map(|part| frame.color(part.id));
            u8::try_from(colors.map(|color| u32::from(channel(color))).sum::<u32>() / count)
                .unwrap()
        };
        RgbColor::new(mean(|one| one.r), mean(|one| one.g), mean(|one| one.b))
    }

    #[test]
    fn whole_keyboard_is_no_strobe_with_beats_on_every_tone() {
        let scene = scene("music two #ff0000 #ff0000", EdgeLight::LikeKeys);
        let tones = all_tones();
        for tenths in (10..=120).step_by(5) {
            let mut levels = SoundLevels::new();
            let mut bars = Bars::default();
            let (mut small, mut half) = (Watch::new(20), Watch::new(HALF));
            for at in (0..10_000).step_by(50) {
                let volume = |at: u32| f32::from(u8::from(at * tenths % 10_000 < 5_000));
                let levels = *levels.update(&sound(at, &tones, volume), 1, 48_000, STEP);
                bars.follow(&LAYOUT, &levels, STEP);
                let mean = mean_of(&picture_of(&scene, RgbColor::new(0, 0, 0), &bars).frame);
                small.look(at.into(), std::iter::once(mean));
                half.look(at.into(), std::iter::once(mean));
            }

            assert!(tenths > 20 || small.most() > 0, "nothing was seen");
            assert!(small.most() <= 3, "{tenths}/10 Hz: {}", small.most());
            assert!(half.most() <= 1, "{tenths}/10 Hz: {}", half.most());
        }
    }
}
