//! The fire, the aurora and the sparks: what is where at one moment.
//!
//! Like all of [`effects`](super) they only follow from the time, which is a
//! share of the period here, and from fixed numbers that look random.

use mygearpanel_core::RgbColor;

use super::{
    BLACK, DARKEST, WHOLE, angle_of, blend, fraction, nearness, part_of, random, soften, swing,
};

/// How wide and how high a tongue of the fire is, in the unit of a
/// [`Place`](mygearpanel_core::Place): a letter key is 100 wide.
const TONGUE_WIDTH: u32 = 170;
const TONGUE_HEIGHT: u32 = 260;

/// How wide a part of the fire is that is higher or lower than the rest.
const BLAZE_WIDTH: u32 = 420;

/// How many tongues rise one after the other until the fire starts again, and
/// how often its height changes meanwhile.
const TONGUES: u32 = 128;
const BLAZES: u32 = 48;

/// How hot the fire is at its bottom with the lowest tongues, how much hotter
/// a tongue and a blaze make it, and how much of it is lost up to the top.
const LEAST_HEAT: u32 = WHOLE / 5;
const TONGUE_HEAT: u32 = WHOLE * 7 / 8;
const BLAZE_HEAT: u32 = WHOLE * 3 / 4;
const LOST_HEAT: u32 = WHOLE * 5 / 4;

/// How wide the sky is over which the bands of an aurora drift, wider than any
/// keyboard, and how wide a band is on each side of its middle.
const SKY: u32 = 3600;
const BAND: u32 = WHOLE * 3 / 10;

/// How bright the sky is between the bands.
const NIGHT: u32 = WHOLE / 5;

/// Each band of an aurora: where it starts in the sky, how often it crosses it
/// until it starts again, against the others or not, and how much of the
/// second color it has. The first two are never far from the view together, so
/// the keyboard is never dark; the third one crosses them.
const BANDS: [(u32, u32, u32); 3] = [
    (0, 1, 0),
    (WHOLE / 2, 1, WHOLE),
    (WHOLE / 5, WHOLE - 1, WHOLE / 2),
];

/// How many sparks fly from a key, how far at least and how much further some
/// get, and how wide the light of one is.
const SPARKS: u32 = 6;
const SPARK_REACH: u32 = 300;
const SPARK_FURTHER: u32 = 200;
const SPARK_WIDTH: u32 = 70;

/// The share of its time in which a spark flies. Then it only fades: where one
/// came by, it stays bright long enough that many of them do not flicker.
const FLIGHT: u32 = WHOLE / 3;

/// A full turn on a circle with the radius 1, as a part of [`WHOLE`].
const CIRCLE: u32 = 411_775;

/// Returns the color of the fire at `place` on a keyboard of this `size`: the
/// first of `colors` in its body, the second where it is hottest, and a faint
/// glow of the first where there is no flame.
pub(super) fn fire_at(
    (across, down): (u32, u32),
    size: (u16, u16),
    turn: u32,
    [first, second]: [RgbColor; 2],
) -> RgbColor {
    // What was further down a moment ago is here now.
    let rising = fraction(down.into(), TONGUE_HEIGHT.into()) + turn * TONGUES;
    let tongue = noise(0, (across, TONGUE_WIDTH), rising, TONGUES);
    let blaze = noise(1, (across, BLAZE_WIDTH), turn * BLAZES, BLAZES);
    let height = WHOLE - fraction(down.into(), size.1.into()).min(WHOLE);
    let heat = LEAST_HEAT + part_of(tongue, TONGUE_HEAT) + part_of(blaze, BLAZE_HEAT);
    let heat = heat.saturating_sub(part_of(height, LOST_HEAT)).min(WHOLE);
    if heat < WHOLE / 2 {
        let share = DARKEST + part_of(2 * heat, WHOLE - DARKEST);
        blend(BLACK, first, share)
    } else {
        blend(first, second, 2 * heat - WHOLE)
    }
}

/// The bands of an aurora at one moment.
pub(super) struct Aurora {
    turn: u32,
    /// The middle of each band in the sky, and how much of the second color it
    /// has.
    bands: [(u32, u32); 3],
}

/// The light of an aurora at one place.
pub(super) struct AuroraLight {
    /// How bright it is.
    pub(super) share: u32,
    /// How much of the second color it has.
    pub(super) second: u32,
    /// Its color when it is a rainbow.
    pub(super) hue: u32,
}

impl Aurora {
    /// Returns the bands at `turn`.
    pub(super) fn at(turn: u32) -> Self {
        let bands = BANDS.map(|(start, times, second)| {
            let way = turn.wrapping_mul(times) % WHOLE;
            ((start + way) % WHOLE, second)
        });
        Self { turn, bands }
    }

    /// Returns the light at `place`.
    pub(super) fn light_at(&self, (across, down): (u32, u32)) -> AuroraLight {
        // The bands lean and sway like a curtain.
        let sway = swing((3 * self.turn + fraction(down.into(), 1600)) % WHOLE);
        let place = fraction((across + down / 2).into(), SKY.into()) + part_of(sway, WHOLE / 12);
        let place = place % WHOLE;
        // Between the bands their colors go over into each other.
        let (mut all, mut second) = (WHOLE / 16, WHOLE / 32);
        for (middle, share) in self.bands {
            let distance = place.abs_diff(middle);
            let light = soften(nearness(distance.min(WHOLE - distance), BAND));
            all += light;
            second += part_of(share, light);
        }
        AuroraLight {
            share: NIGHT + part_of(all.min(WHOLE), WHOLE - NIGHT),
            second: fraction(second.into(), all.into()),
            hue: place + self.turn,
        }
    }
}

/// The sparks of a pressed key. They tell where the user types, so they have
/// no `Debug` output.
pub(super) struct Burst {
    middle: (u32, u32),
    /// How much of its time has passed.
    age: u32,
    /// The angle and the reach of each spark.
    sparks: [(u32, u32); SPARKS as usize],
}

impl Burst {
    /// Returns the sparks of the key at `middle` when `age` of their time has
    /// passed. The `seed` says where they fly.
    pub(super) fn new(middle: (u32, u32), seed: u32, age: u32) -> Self {
        let mut number = 0;
        let sparks = [(); SPARKS as usize].map(|()| {
            let chance = random(seed, number);
            // All around, but not evenly.
            let angle = number * WHOLE / SPARKS + seed % WHOLE + chance % (WHOLE / SPARKS / 2);
            number += 1;
            let reach = SPARK_REACH + part_of((chance >> 16) % WHOLE, SPARK_FURTHER);
            (angle % WHOLE, reach)
        });
        Self {
            middle,
            age,
            sparks,
        }
    }

    /// Returns how much light the brightest spark leaves at `place`, and which
    /// part of its way that spark had flown there.
    pub(super) fn spark_at(&self, place: (u32, u32)) -> (u32, u32) {
        let right = i64::from(place.0) - i64::from(self.middle.0);
        let below = i64::from(place.1) - i64::from(self.middle.1);
        let square = (right * right + below * below).unsigned_abs();
        // Most places are far away and need no root.
        if square > u64::from(SPARK_REACH + SPARK_FURTHER).pow(2) {
            return (0, 0);
        }
        let distance = u32::try_from(square.isqrt()).unwrap_or(u32::MAX);
        let angle = angle_of(right, below) % WHOLE;
        let lights = self.sparks.iter().map(|&(way, reach)| {
            let off = angle.abs_diff(way);
            let beside = part_of(part_of(off.min(WHOLE - off), CIRCLE), distance);
            let light = nearness(beside, SPARK_WIDTH);
            let flown = fraction(distance.into(), reach.into());
            (part_of(light, self.left_at(flown)), flown)
        });
        lights.max().unwrap_or_default()
    }

    /// Returns how much light a spark leaves where it had `flown` this part of
    /// its way.
    fn left_at(&self, flown: u32) -> u32 {
        if flown > WHOLE {
            return 0;
        }
        // It flies fast at first and slower and slower.
        let rest = u64::from(WHOLE - flown);
        let rest = u32::try_from((rest * u64::from(WHOLE)).isqrt()).unwrap_or(0);
        let arrival = part_of(WHOLE - rest, FLIGHT);
        let Some(since) = self.age.checked_sub(arrival) else {
            return 0;
        };
        nearness(since, WHOLE - FLIGHT)
    }
}

/// Returns a share that looks random and changes softly over the width of the
/// keyboard and with `along`, which has [`WHOLE`] for each of the `count`
/// changes until they repeat. Each `layer` is a different one.
fn noise(layer: u32, (across, width): (u32, u32), along: u32, count: u32) -> u32 {
    let across = fraction(across.into(), width.into());
    let corner = |column: u32, row: u32| {
        let column = across / WHOLE + column + 64 * layer;
        random(column, (along / WHOLE + row) % count) % WHOLE
    };
    let between =
        |one: u32, other: u32, share: u32| part_of(WHOLE - share, one) + part_of(share, other);
    let beside = soften(across % WHOLE);
    let row = |row| between(corner(0, row), corner(1, row), beside);
    between(row(0), row(1), soften(along % WHOLE))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use mygearpanel_core::{KeyboardLayout, KeyboardPart, LightFrame, PartId};
    use mygearpanel_devices::K100_LAYOUT as LAYOUT;

    use super::super::{
        EdgeLight, EffectKind, LightEffect, Picture, Press, Scene, Speed, middle_of,
    };
    use super::*;

    const OWN: RgbColor = RgbColor::new(0, 0, 200);
    /// J, in the middle of the letters.
    const J: PartId = PartId(13);

    fn effect(text: &str) -> LightEffect {
        text.parse().unwrap()
    }

    fn picture_of(effect: LightEffect, millis: u64, presses: &[Press]) -> Picture {
        let scene = Scene {
            layout: &LAYOUT,
            effect,
            edge: EdgeLight::LikeKeys,
        };
        let elapsed = Duration::from_millis(millis);
        scene.picture(&LightFrame::filled(OWN), elapsed, presses)
    }

    /// Returns the presses of `keys`, each with its time in milliseconds.
    fn pressed(effect: LightEffect, keys: &[(PartId, u64)]) -> Vec<Press> {
        let mut presses = Vec::new();
        for &(part, millis) in keys {
            effect.press(&mut presses, part, Duration::from_millis(millis));
        }
        presses
    }

    /// Returns the average of the red part of the lights at least `from` and
    /// less than `to` below the top.
    fn red_between(frame: &LightFrame, from: u32, to: u32) -> u32 {
        let parts = LAYOUT.parts();
        let parts = parts.filter(|part| (from..to).contains(&middle_of(part).1));
        let reds: Vec<u32> = parts.map(|part| frame.color(part.id).r.into()).collect();
        reds.iter().sum::<u32>() / u32::try_from(reds.len()).unwrap()
    }

    #[test]
    fn fire_is_brighter_below_and_has_both_colors() {
        let fire = effect("fire #ff0000 #00ff00 2");
        let (mut lowest, mut highest) = (0, 0);
        for millis in (0..64_000).step_by(1000) {
            let frame = picture_of(fire, millis, &[]).frame;

            let above = red_between(&frame, 100, 400);
            let green = |id: u8| u32::from(frame.color(PartId(id)).g);
            // Space, the arrows and the number pad.
            lowest += [44, 80, 81, 79, 98].map(green).iter().sum::<u32>();
            highest += [58, 61, 66, 69, 126].map(green).iter().sum::<u32>();

            assert!(above > 10, "{millis}: never dark, {above}");
        }
        assert!(lowest > 20_000, "{lowest}: often hot");
        assert!(lowest > 5 * highest, "{lowest} under {highest}");
    }

    #[test]
    fn flames_rise() {
        const WHITE: RgbColor = RgbColor::new(255, 255, 255);
        // What is one row further down now, and until it is here.
        let row = 100;
        let until = WHOLE / TONGUES * row / TONGUE_HEIGHT;
        let light = |across, down, turn| {
            let color = fire_at((across, down), LAYOUT.size, turn, [WHITE; 2]);
            u64::from(color.r)
        };
        let (mut from_below, mut from_above) = (0, 0);
        for turn in (0..WHOLE).step_by(WHOLE as usize / 200) {
            for across in (0..2000).step_by(100) {
                let later = light(across, 400, turn + until);
                from_below += later.abs_diff(light(across, 400 + row, turn));
                from_above += later.abs_diff(light(across, 400 - row, turn));
            }
        }
        assert!(
            4 * from_below < 3 * from_above,
            "{from_below}, {from_above}"
        );
    }

    #[test]
    fn fire_and_aurora_change_softly_and_repeat() {
        for (name, most) in [("fire", 90), ("aurora", 16), ("aurora rainbow", 16)] {
            for speed in ["1", "2", "3"] {
                let effect = effect(&format!("{name} {speed}"));
                let whole = u64::try_from(effect.period().as_millis()).unwrap();
                let step = u64::try_from(effect.frame_time().as_millis()).unwrap();
                let frame = |millis| picture_of(effect, millis, &[]).frame;
                assert_eq!(frame(whole - 700), frame(3 * whole - 700), "{effect}");

                // Also where it starts again.
                let mut last = frame(whole - 20_000);
                for number in 1..40_000 / step {
                    let next = frame(whole - 20_000 + number * step);
                    for part in LAYOUT.parts() {
                        let (one, other) = (last.color(part.id), next.color(part.id));
                        let jump = one.r.abs_diff(other.r).max(one.g.abs_diff(other.g));
                        assert!(jump <= most, "{effect}: {one} to {other}");
                    }
                    last = next;
                }
            }
        }
    }

    #[test]
    fn aurora_has_both_colors_wide_bands_and_dark_places() {
        let aurora = effect("aurora #ff0000 #00ff00 2");
        let (mut reds, mut greens, mut darkest) = (0, 0, u8::MAX);
        for millis in (0..64_000).step_by(1000) {
            let frame = picture_of(aurora, millis, &[]).frame;
            let colors = LAYOUT.parts().map(|part| frame.color(part.id));
            for color in colors {
                reds += u32::from(color.r > 180);
                greens += u32::from(color.g > 180);
                darkest = darkest.min(color.r.max(color.g));
            }
            // From F to G, and from G to B: one key further.
            for (one, other) in [(9, 10), (10, 5)] {
                let (one, other) = (frame.color(PartId(one)), frame.color(PartId(other)));
                let step = one.r.abs_diff(other.r).max(one.g.abs_diff(other.g));
                assert!(step < 80, "{millis}: {one} beside {other}");
            }
        }

        assert!(reds > 500 && greens > 500, "{reds} {greens}");
        assert!((8..60).contains(&darkest), "{darkest}");
    }

    #[test]
    fn gradient_goes_from_one_color_to_the_other_and_stands_still() {
        // G4 and the plus key, and Esc and the left Ctrl key.
        let (left, right) = (PartId(134), PartId(87));
        let (top, bottom) = (PartId(41), PartId(105));
        for (direction, from, to) in [
            ("right", left, right),
            ("left", right, left),
            ("down", top, bottom),
            ("up", bottom, top),
        ] {
            let gradient = effect(&format!("gradient #ff0000 #00ff00 {direction}"));
            let picture = picture_of(gradient, 0, &pressed(gradient, &[(J, 0)]));

            let (start, end) = (picture.frame.color(from), picture.frame.color(to));
            assert!(start.r > 170 && start.g < 85, "{direction}: {start}");
            assert!(end.g > 170 && end.r < 85, "{direction}: {end}");
            assert_eq!(picture.next_in, None);
            assert_eq!(picture, picture_of(gradient, 54_321, &[]));
        }
    }

    #[test]
    fn heat_map_gets_warmer_with_each_press_and_cools_in_a_minute() {
        const K: PartId = PartId(14);
        let heat = effect("heat #00ff00 #ff0000");
        let warmest = |count| {
            let presses = pressed(heat, &vec![(J, 1000); count]);
            assert_eq!(presses.len(), 1, "one count for each key");
            picture_of(heat, 1000, &presses).frame.color(J)
        };

        assert_eq!(warmest(1), RgbColor::new(0, 255, 0));
        let reds = [1, 2, 3, 4, 5, 6].map(|count| warmest(count).r);
        assert!(reds.is_sorted_by(|one, other| one < other), "{reds:?}");
        assert_eq!(warmest(6), RgbColor::new(255, 0, 0));
        assert_eq!(warmest(200), warmest(6), "it has an end");

        // Two keys do not take the warmth of each other.
        let presses = pressed(heat, &[(J, 0), (K, 0), (J, 0), (J, 1000)]);
        let frame = |millis| picture_of(heat, millis, &presses).frame;
        assert!(frame(1000).color(J).r > frame(1000).color(K).r);
        let reds: Vec<u8> = (1..60).map(|at| frame(at * 1000).color(J).r).collect();
        assert!(reds.is_sorted_by(|one, other| one >= other), "{reds:?}");

        let presses = pressed(heat, &[(J, 0); 50]);
        let still_warm = picture_of(heat, 30_000, &presses);
        assert_ne!(still_warm.frame.color(J), OWN);
        assert_eq!(still_warm.next_in, Some(Duration::from_millis(200)));
        let cold = picture_of(heat, 60_000, &presses);
        assert_eq!(cold.next_in, None);
        assert_eq!(cold.frame, LightFrame::filled(OWN));
        assert!(!heat.shows(presses[0], Duration::from_secs(60)));
    }

    #[test]
    fn heat_map_keeps_its_warmth_with_other_colors() {
        let (before, after) = (effect("heat"), effect("heat #ffffff #0000ff"));
        let mut presses = pressed(before, &[(J, 100_000), (J, 101_000), (J, 102_000)]);
        let left = presses[0].heat_left(Duration::from_secs(110));

        let now = after.continue_from(&before, Duration::from_secs(110), &mut presses);

        assert_eq!(presses[0].heat_left(now), left);
    }

    #[test]
    fn sparks_fly_apart_and_fade() {
        for speed in Speed::ALL {
            let sparks = LightEffect {
                speed,
                ..effect("sparks #ff0000 #00ff00")
            };
            let life = u64::try_from(sparks.period().as_millis()).unwrap();
            let presses = pressed(sparks, &[(J, 1000)]);
            let changed = |millis: u64| -> Vec<u32> {
                let frame = picture_of(sparks, 1000 + millis, &presses).frame;
                let parts = LAYOUT.parts().filter(|part| frame.color(part.id) != OWN);
                let own = LAYOUT.parts().find(|part| part.id == J).map(middle_of);
                let distance = |place: (u32, u32)| {
                    let own = own.unwrap();
                    place.0.abs_diff(own.0).max(place.1.abs_diff(own.1))
                };
                parts.map(|part| distance(middle_of(part))).collect()
            };

            assert_eq!(changed(0), [0], "only the key itself");
            let furthest = |millis| changed(millis).into_iter().max().unwrap();
            assert!(furthest(life / 10) >= 100);
            assert!(furthest(life / 4) > furthest(life / 10));
            // Single sparks, not everything around the key.
            let near = LAYOUT.parts().filter(|part| {
                let middle = LAYOUT.parts().find(|part| part.id == J).map(middle_of);
                let (middle, place) = (middle.unwrap(), middle_of(part));
                middle.0.abs_diff(place.0) < 350 && middle.1.abs_diff(place.1) < 350
            });
            let (lit, all) = (changed(life / 4).len(), near.count());
            assert!((6..all * 3 / 4).contains(&lit), "{lit} of {all}");

            let end = picture_of(sparks, 1000 + life, &presses);
            assert_eq!(end.frame, LightFrame::filled(OWN));
            assert_eq!(end.next_in, None);
            assert!(life <= 1500);
        }
    }

    #[test]
    fn sparks_of_two_presses_fly_elsewhere() {
        let sparks = effect("sparks 2");
        let frame = |at| {
            let presses = pressed(sparks, &[(J, at)]);
            picture_of(sparks, at + 300, &presses).frame
        };

        assert_ne!(frame(1000), frame(1234));
    }

    /// How long the lights are watched, in milliseconds.
    const WATCHED: u64 = 5000;
    /// A light turns when it changes by more than half of the way from dark to
    /// bright.
    const HALF: u8 = 128;
    /// The same for a quarter, which is easy to see on a single key.
    const QUARTER: u8 = 64;

    /// Returns the most times that one light went from dark to bright and back
    /// within one second, while somebody presses keys of `keys` one after the
    /// other with these `gaps`.
    ///
    /// A flash is two turns of one of the three colors of a light: down by more
    /// than `limit` from its last peak, and up by as much from the lowest point
    /// after it, or the other way round.
    fn most_flashes(
        layout: &KeyboardLayout,
        effect: LightEffect,
        own: RgbColor,
        keys: &[u8],
        gaps: &[Duration],
        limit: u8,
    ) -> usize {
        let scene = Scene {
            layout,
            effect,
            edge: EdgeLight::LikeKeys,
        };
        let own = LightFrame::filled(own);
        let count = layout.parts().count();
        // The last extreme, whether it was bright, and when each light turned.
        let turned = || (None::<(u8, bool)>, Vec::new());
        let mut lights: Vec<_> = (0..count).map(|_| [(); 3].map(|()| turned())).collect();
        let mut presses = Vec::new();
        let mut keys = keys.iter().cycle();
        let mut gaps = gaps.iter().cycle();
        let mut press_at = Duration::ZERO;
        for millis in (0..WATCHED).step_by(50) {
            let elapsed = Duration::from_millis(millis);
            while press_at <= elapsed {
                presses.retain(|&press| effect.shows(press, press_at));
                let key = PartId(*keys.next().unwrap());
                effect.press(&mut presses, key, press_at);
                press_at += *gaps.next().unwrap();
            }
            let frame = scene.picture(&own, elapsed, &presses).frame;
            for (part, light) in layout.parts().zip(&mut lights) {
                let color = frame.color(part.id);
                for (level, (last, turns)) in [color.r, color.g, color.b].into_iter().zip(light) {
                    let (extreme, is_up) = last.get_or_insert((level, true));
                    if (level > *extreme) == *is_up {
                        *extreme = level;
                    } else if level.abs_diff(*extreme) > limit {
                        *extreme = level;
                        *is_up = !*is_up;
                        turns.push(millis);
                    }
                }
            }
        }
        let flashes = lights.iter().flatten().map(|(_, turns)| {
            let within = |from: &u64| {
                let window = *from..*from + 1000;
                turns.iter().filter(|at| window.contains(at)).count()
            };
            turns.iter().map(within).max().unwrap_or(0) / 2
        });
        flashes.max().unwrap()
    }

    /// Returns times of this many milliseconds.
    fn millis(gaps: &[u64]) -> Vec<Duration> {
        gaps.iter().copied().map(Duration::from_millis).collect()
    }

    #[test]
    fn no_light_flashes_more_than_three_times_a_second() {
        let white = Some(RgbColor::new(255, 255, 255));
        for kind in [EffectKind::Fire, EffectKind::Aurora, EffectKind::Gradient] {
            for speed in Speed::ALL {
                for colors in [[None; 2], [white; 2]] {
                    let effect = LightEffect {
                        kind,
                        speed,
                        colors,
                        ..LightEffect::default()
                    };

                    let gaps = millis(&[250]);
                    let flashes = most_flashes(&LAYOUT, effect, BLACK, &[13], &gaps, HALF);

                    assert!(flashes <= 3, "{effect}: {flashes}");
                }
            }
        }
    }

    /// An effect with this speed on green keys whose color is red: one channel is
    /// bright on dark keys and another one dark on bright keys.
    fn red_on_green(kind: EffectKind, speed: Speed) -> LightEffect {
        LightEffect {
            kind,
            speed,
            colors: [Some(RgbColor::new(255, 0, 0)); 2],
            ..LightEffect::default()
        }
    }
    const GREEN: RgbColor = RgbColor::new(0, 255, 0);

    /// Checks an effect that follows the keys at two to ten keys a second.
    fn assert_keys_do_not_flash(kind: EffectKind) {
        // One key, two in turn that are near and far, some side by side, some
        // all over the keyboard, and a sentence.
        let typed: [&[u8]; 6] = [
            &[13],
            &[13, 14],
            &[13, 44],
            &[9, 10, 11, 13, 14],
            &[4, 19, 44, 8, 40, 23, 98],
            &[23, 11, 8, 44, 20, 24, 12, 6, 14, 44, 5, 21, 18, 26, 17, 44],
        ];
        let gaps: [&[u64]; 11] = [
            &[500],
            &[330],
            &[300],
            &[250],
            &[200],
            &[160],
            &[130],
            &[100],
            &[100, 360],
            &[210, 340, 90, 400],
            &[180, 80, 360],
        ];
        let has_speed = |speed: &Speed| kind.has_speed() || *speed == Speed::default();
        for speed in Speed::ALL.into_iter().filter(has_speed) {
            let effect = red_on_green(kind, speed);
            for keys in typed {
                // A light that one or two keys hit again and again is
                // looked at more closely.
                let is_hammered = keys.len() <= 2 && kind != EffectKind::Sparks;
                let limit = if is_hammered { QUARTER } else { HALF };
                for gaps in gaps {
                    let times = millis(gaps);
                    let flashes = most_flashes(&LAYOUT, effect, GREEN, keys, &times, limit);

                    let count = keys.len();
                    assert!(flashes <= 3, "{effect}, {count} {gaps:?}: {flashes}");
                }
            }
        }
    }

    #[test]
    fn key_glow_does_not_flash() {
        assert_keys_do_not_flash(EffectKind::KeyGlow);
    }

    #[test]
    fn ripple_does_not_flash() {
        assert_keys_do_not_flash(EffectKind::Ripple);
    }

    /// Returns the rows of the keyboard with these keys.
    fn rows_with(keys: &[u8]) -> KeyboardLayout {
        let has_key = |row: &&[KeyboardPart]| row.iter().any(|part| keys.contains(&part.id.0));
        let first = LAYOUT.rows.iter().position(has_key).unwrap();
        let last = LAYOUT.rows.iter().rposition(has_key).unwrap();
        KeyboardLayout {
            rows: &LAYOUT.rows[first..=last],
            ..LAYOUT
        }
    }

    /// Keys side by side that are pressed in turn, all about as far from some
    /// light: W A D, the arrows but one, F G H, W A S D and "the ".
    const IN_TURN: [&[u8]; 5] = [
        &[26, 4, 7],
        &[80, 82, 79],
        &[9, 10, 11],
        &[26, 4, 22, 7],
        &[23, 11, 8, 44],
    ];

    #[test]
    fn rings_of_keys_in_turn_do_not_flash() {
        for keys in IN_TURN {
            let layout = rows_with(keys);
            for speed in Speed::ALL {
                let ripple = red_on_green(EffectKind::Ripple, speed);
                for gap in (200..=330).step_by(10) {
                    let gaps = millis(&[gap]);
                    let flashes = most_flashes(&layout, ripple, GREEN, keys, &gaps, HALF);

                    assert!(flashes <= 3, "{ripple}, {keys:?} {gap}: {flashes}");
                }
            }
        }
    }

    #[test]
    fn rings_of_keys_in_an_uneven_rhythm_do_not_flash() {
        for run in 0..210 {
            let keys = IN_TURN[run as usize % 5];
            let ripple = red_on_green(EffectKind::Ripple, Speed::ALL[run as usize / 5 % 3]);
            let gaps = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
            let gaps = gaps.map(|number| 100 + u64::from(random(run, number) % 31) * 10);
            let gaps = millis(&gaps);

            let flashes = most_flashes(&rows_with(keys), ripple, GREEN, keys, &gaps, HALF);

            assert!(flashes <= 3, "{ripple}, {keys:?} {gaps:?}: {flashes}");
        }
    }

    /// Every second ring comes to a light about one second after another one, so
    /// parts of a millisecond decide whether it leaves a wake.
    #[test]
    fn rings_of_one_key_twice_a_second_do_not_flash() {
        const F: &[u8] = &[9];
        let layout = rows_with(F);
        for speed in Speed::ALL {
            let ripple = red_on_green(EffectKind::Ripple, speed);
            for gap in (499_000..=501_000).step_by(100) {
                let gap = Duration::from_micros(gap);

                let flashes = most_flashes(&layout, ripple, GREEN, F, &[gap], HALF);

                assert!(flashes <= 3, "{ripple}, {gap:?}: {flashes}");
            }
        }
    }

    /// Checks 400 rhythms in which somebody presses `keys` in turn, `gap`
    /// milliseconds apart, give or take 30.
    fn assert_uneven_rings_do_not_flash(keys: &[u8], speed: Speed, gap: u32) {
        let layout = rows_with(keys);
        let ripple = red_on_green(EffectKind::Ripple, speed);
        let mut flashing = Vec::new();
        for run in 0..400 {
            let gaps = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map(|number| {
                let micros = (gap - 30) * 1000 + random(run, number) % 60_000;
                Duration::from_micros(micros.into())
            });
            if most_flashes(&layout, ripple, GREEN, keys, &gaps, HALF) > 3 {
                flashing.push(run);
            }
        }
        assert_eq!(flashing, [0; 0], "{ripple}, {keys:?} {gap}");
    }

    #[test]
    fn uneven_rings_twice_a_second_do_not_flash_when_fast() {
        assert_uneven_rings_do_not_flash(IN_TURN[0], Speed::Fast, 500);
        assert_uneven_rings_do_not_flash(IN_TURN[0], Speed::Fast, 560);
    }

    #[test]
    fn uneven_rings_twice_a_second_do_not_flash_at_normal_speed() {
        assert_uneven_rings_do_not_flash(IN_TURN[2], Speed::Normal, 500);
        assert_uneven_rings_do_not_flash(IN_TURN[2], Speed::Normal, 560);
    }

    #[test]
    fn uneven_rings_twice_a_second_do_not_flash_when_slow() {
        assert_uneven_rings_do_not_flash(IN_TURN[0], Speed::Slow, 500);
        assert_uneven_rings_do_not_flash(IN_TURN[2], Speed::Slow, 560);
    }

    #[test]
    fn heat_map_does_not_flash() {
        assert_keys_do_not_flash(EffectKind::HeatMap);
    }

    #[test]
    fn sparks_do_not_flash() {
        assert_keys_do_not_flash(EffectKind::Sparks);
    }
}
