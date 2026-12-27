//! Pictures of the effects that a keyboard computes itself, for its page.
//!
//! The keyboard tells nothing about them, so these are our own drawings of what
//! was seen on one: a [`StoredScene`] and the time give the colors of its
//! keys. Like all of [`effects`](super) they only follow from the time and from
//! fixed numbers that look random. A dim key is darker here than on the
//! keyboard, because a small drawing would not show it.

use std::time::Duration;

use mygearpanel_core::{
    Brightness, Direction, KeyboardLayout, KeyboardPart, LightFrame, LightSpeed, PartId, RgbColor,
    StoredColor, StoredEffect, StoredLight,
};

use super::{
    BLACK, Picture, Press, ROUNDS, Round, WHOLE, angle_of, blend, fraction, keys_across, middle_of,
    nearness, paint, part_of, rainbow, random, share_of, soften, swing, widest_row,
};

/// How bright a key is where an effect dims it.
const DIM: u32 = WHOLE / 5;

/// How bright a star is that dims: less than the others do.
const DIM_STAR: u32 = WHOLE * 2 / 5;

/// How bright the darkest light is, so it can still be seen.
const LEAST_LEVEL: u32 = WHOLE / 4;

/// The color of keys that wait for one of the rainbow.
const PALE: RgbColor = RgbColor::new(0xDC, 0xD2, 0xFF);

/// How much of their own color the keys have that stay pale.
const PALE_SHARE: u32 = WHOLE / 2;

/// The time that every key takes through all colors.
const COLORS_TIME: Duration = Duration::from_millis(3500);

/// The time that the rings take through all colors.
const RINGS_TIME: Duration = Duration::from_millis(6700);

/// How many breaths have a color of their own.
const BREATHS: u32 = 6;

/// How many breaths the small still picture shows.
const SAMPLE_BREATHS: u32 = 2;

/// How far from the middle of a dim band its keys are still darker, as a part
/// of the whole way: a ring of the fountain, a row of the curtain and a
/// sector. The one of the wave has a hard edge behind it.
const RING_BAND: u32 = WHOLE / 7;
const ROW_BAND: u32 = WHOLE / 5;
const SECTOR_BAND: u32 = WHOLE / 8;
const COLUMN_BAND: u32 = WHOLE * 2 / 5;

/// Where the rings of the fountain start, at the keys 9 and O, as parts of
/// the width and the height.
const FOUNTAIN: (u32, u32) = (WHOLE * 43 / 100, WHOLE * 36 / 100);

/// The share of its time that a flake of snow takes from the top row to the
/// bottom row, and how long a key glows after it.
const FALL: u32 = WHOLE * 5 / 8;
const GLOW: u32 = WHOLE * 3 / 4;

/// How wide a column of snow is, in the unit of a
/// [`Place`](mygearpanel_core::Place): a letter key is 100 wide. Each column
/// starts so much later than the one before it, so neighbours never fall
/// together.
const COLUMN: u32 = 100;
const COLUMN_LATER: u32 = WHOLE * 62 / 100;

/// How bright a key is between two flakes.
const BETWEEN_FLAKES: u32 = WHOLE * 3 / 10;

/// How wide a dim spot of the pulse is on each side, and the share of its time
/// after which it has left at the edge.
const SPOT_WIDTH: u32 = 350;
const PULSE: u32 = WHOLE * 13 / 20;

/// How many slanted stripes there are over the width, how wide the soft edge of
/// one is, and how far it leans to the right for each step down.
const STRIPES: u32 = 4;
const STRIPE_EDGE: u32 = WHOLE / 10;
const LEAN: u32 = WHOLE * 3 / 4;

/// The lights that run over a dark board: half the width of the part that is
/// fully lit, and of the soft edge beside it.
const BAR: (u32, u32) = (240, 90);
const SNAKE: (u32, u32) = (120, 220);
const BURST: (u32, u32) = (130, 120);
const PILLAR: (u32, u32) = (55, 85);

/// How far a ring grows from its key and how wide it is.
const REACH: u32 = 1800;
const RING_WIDTH: u32 = 130;

/// The time that a key takes to fade.
const FADE: Duration = Duration::from_millis(1500);

/// Everything that a picture of a stored effect is made of, except the time and
/// the pressed keys.
#[derive(Debug, Clone, Copy)]
pub struct StoredScene<'a> {
    /// The keyboard.
    pub layout: &'a KeyboardLayout,
    /// The light that it stores.
    pub light: StoredLight,
}

impl StoredScene<'_> {
    /// Returns what the keys show `elapsed` after the start, with the last
    /// `presses`.
    ///
    /// Without an effect, and with the colors of single keys, which are not
    /// known here, all keys have the same pale light.
    #[must_use]
    pub fn picture(&self, elapsed: Duration, presses: &[Press]) -> Picture {
        let mut frame = LightFrame::filled(BLACK);
        let mut is_moving = false;
        if self.light.is_on {
            let moment = Moment::new(self, elapsed, presses);
            for part in self.layout.parts() {
                paint(&mut frame, part, moment.color(part));
            }
            is_moving = match moment.effect {
                StoredEffect::Static | StoredEffect::KeyColors => false,
                effect => !effect.follows_keys() || !moment.presses.is_empty(),
            };
        }
        Picture {
            frame,
            next_in: is_moving.then(|| self.frame_time()),
        }
    }

    /// Returns the colors of a small still picture of the effect: a row of
    /// keys, or the way of the colors through the time when all keys of a row
    /// have the same one.
    #[must_use]
    pub fn sample(&self) -> Vec<RgbColor> {
        let keys = keys_across(widest_row(self.layout));
        if !self.light.is_on {
            return vec![BLACK; keys.len()];
        }
        let period = self.period();
        let whole = match self.effect() {
            StoredEffect::Breathing => period / BREATHS * SAMPLE_BREATHS,
            StoredEffect::ColorCycle | StoredEffect::Curtain => period,
            _ => {
                let (elapsed, presses) = self.still_moment(&keys);
                let moment = Moment::new(self, elapsed, &presses);
                return keys.iter().map(|part| moment.color(part)).collect();
            }
        };
        let count = u32::try_from(keys.len()).unwrap_or(u32::MAX);
        let color = |(step, part)| {
            let elapsed = whole * step / count.max(1);
            Moment::new(self, elapsed, &[]).color(part)
        };
        (0..count).zip(keys).map(color).collect()
    }

    /// Returns a time at which `keys`, a row, show what the effect does, and
    /// the keys that are pressed for it.
    fn still_moment(&self, keys: &[&KeyboardPart]) -> (Duration, Vec<Press>) {
        let period = self.period();
        let effect = self.effect();
        if effect.follows_keys() {
            let press = |quarter: usize, age| {
                let part = keys.get(keys.len() * quarter / 4)?;
                Some(Press::new(part.id, period.saturating_sub(age)))
            };
            let presses = match effect {
                // Three keys, one after the other.
                StoredEffect::KeyLight | StoredEffect::KeyDark => vec![
                    press(1, period / 2),
                    press(2, Duration::ZERO),
                    press(3, period / 4),
                ],
                // A larger ring has lost much of its light.
                StoredEffect::Rings => vec![press(2, period / 8)],
                _ => vec![press(2, period / 4)],
            };
            return (period, presses.into_iter().flatten().collect());
        }
        let (passed, all) = if effect == StoredEffect::Flowing {
            // The light is in the middle of this row.
            let tops = tops_of(self.layout);
            let line = keys.first().map_or(0, |part| line_of(&tops, part));
            (2 * line + 1, 2 * count_of(&tops))
        } else {
            (3, 8)
        };
        let passed = if self.is_back() { all - passed } else { passed };
        (period * passed / all, Vec::new())
    }

    /// Returns the effect, or the one that is drawn like something unknown.
    fn effect(&self) -> StoredEffect {
        self.light.effect.unwrap_or(StoredEffect::KeyColors)
    }

    /// Returns the only color of the keys; `None` if they have all of the
    /// rainbow. A color that the keyboard does not tell is pale.
    fn one_color(&self) -> Option<RgbColor> {
        match (self.effect(), self.light.color) {
            (StoredEffect::KeyColors, _) => Some(PALE),
            (StoredEffect::ColorCycle | StoredEffect::Colorful, _) | (_, StoredColor::Rainbow) => {
                None
            }
            (_, StoredColor::One(color)) => Some(color),
            (_, StoredColor::Unknown) => Some(PALE),
        }
    }

    /// Tells whether the effect goes against its usual direction.
    fn is_back(&self) -> bool {
        matches!(self.light.direction, Some(Direction::Left | Direction::Up))
    }

    /// Returns how long the effect takes to come back to its start, or a
    /// pressed key and what comes from it to fade or to cross the keyboard.
    /// The snow and the stars look random for many rounds.
    fn period(&self) -> Duration {
        let is_rainbow = self.one_color().is_none();
        let pick = |one, rainbow| Duration::from_millis(if is_rainbow { rainbow } else { one });
        let usual = match self.effect() {
            StoredEffect::Static | StoredEffect::KeyColors => pick(1000, 1000),
            StoredEffect::Breathing => pick(4600, 4600) * BREATHS,
            StoredEffect::ColorCycle => pick(6000, 6000),
            StoredEffect::Colorful => COLORS_TIME,
            StoredEffect::Stars => pick(2500, 1500) * ROUNDS,
            StoredEffect::Snow => pick(800, 800) * ROUNDS,
            StoredEffect::Fountain => pick(1700, 3400),
            StoredEffect::Curtain => pick(1700, 3500),
            StoredEffect::Wave => pick(1500, 3200),
            StoredEffect::Rotating => pick(1500, 2900),
            StoredEffect::Pulsating => pick(850, 850),
            StoredEffect::Tilt => pick(600, 600),
            // The bars go there and back; the colors only run past each other.
            StoredEffect::Shuttle => pick(2800, 4500),
            StoredEffect::Flowing => pick(3600, 3600),
            StoredEffect::KeyLight | StoredEffect::KeyDark => FADE,
            StoredEffect::Rings => pick(2000, 2000),
            StoredEffect::Explode => pick(1600, 1600),
            StoredEffect::Launch => pick(1400, 1400),
        };
        at_speed(usual, self.light.speed)
    }

    /// Returns the time between two pictures.
    fn frame_time(&self) -> Duration {
        Duration::from_millis(match self.effect() {
            StoredEffect::ColorCycle | StoredEffect::Colorful | StoredEffect::Stars => 100,
            _ => 50,
        })
    }
}

/// A press that still shows. It tells what the user types, so it has no `Debug`
/// output.
struct Pressed {
    part: PartId,
    /// The middle of its key.
    middle: (u32, u32),
    /// Its row.
    line: u32,
    /// How many times the period has passed since then.
    age: u32,
    /// Its own color of the rainbow.
    hue: u32,
}

/// What all keys have in common in one picture. As it knows the pressed keys, it
/// has no `Debug` output.
struct Moment<'a> {
    layout: &'a KeyboardLayout,
    effect: StoredEffect,
    /// The only color of the keys, or `None` for a rainbow.
    one: Option<RgbColor>,
    /// How bright the brightest key is.
    level: u32,
    is_back: bool,
    /// How much of the period has passed.
    turn: u32,
    /// How far the colors of the single keys and of the rings have changed.
    colors: u32,
    ring_colors: u32,
    /// Where the rows start, from the top.
    tops: Vec<u16>,
    /// The presses that still show.
    presses: Vec<Pressed>,
}

impl<'a> Moment<'a> {
    /// Returns what the keys of a light that is on have in common `elapsed`
    /// after the start.
    fn new(scene: &StoredScene<'a>, elapsed: Duration, presses: &[Press]) -> Self {
        let (layout, effect) = (scene.layout, scene.effect());
        let period = scene.period();
        let tops = tops_of(layout);
        // Until the light has left at the far edge.
        let width = u64::from(layout.size.0);
        let longest = |(half, edge): (u32, u32)| WHOLE + fraction((2 * half + edge).into(), width);
        let lasting = match effect {
            StoredEffect::Explode => longest(BURST),
            StoredEffect::Launch => longest(PILLAR),
            _ => WHOLE,
        };
        let shown = |press: &Press| {
            let part = layout.parts().find(|part| part.id == press.part)?;
            let age = press.age(elapsed, period);
            (age < lasting).then(|| Pressed {
                part: part.id,
                middle: middle_of(part),
                line: line_of(&tops, part),
                age,
                hue: press.seed % WHOLE,
            })
        };
        let presses = if effect.follows_keys() {
            presses.iter().filter_map(shown).collect()
        } else {
            Vec::new()
        };
        let colors_in = |time| share_of(elapsed, at_speed(time, scene.light.speed));
        Self {
            layout,
            effect,
            one: scene.one_color(),
            level: level_of(scene.light.brightness),
            is_back: scene.is_back(),
            turn: share_of(elapsed, period),
            colors: colors_in(COLORS_TIME),
            ring_colors: colors_in(RINGS_TIME),
            tops,
            presses,
        }
    }

    /// Returns the color of `part`.
    fn color(&self, part: &KeyboardPart) -> RgbColor {
        let (share, color) = self.light_of(part);
        blend(BLACK, color, part_of(share, self.level))
    }

    /// Returns how much light `part` has and its color.
    fn light_of(&self, part: &KeyboardPart) -> (u32, RgbColor) {
        let id = u32::from(part.id.0);
        let turn = self.turn;
        match self.effect {
            StoredEffect::KeyColors => (WHOLE, PALE),
            StoredEffect::Static => (WHOLE, self.tint(self.across(part))),
            StoredEffect::Breathing => {
                let at = turn * BREATHS;
                // It has the next color from the darkest moment on.
                let breath = (at + WHOLE / 2) / WHOLE % BREATHS;
                let to_dark = WHOLE - (2 * (at % WHOLE)).abs_diff(WHOLE);
                // So it is never dark for long.
                let share = WHOLE - part_of(to_dark, to_dark);
                (share, self.tint(breath * WHOLE / BREATHS))
            }
            StoredEffect::ColorCycle => (WHOLE, self.tint(WHOLE + WHOLE * 2 / 3 - turn)),
            StoredEffect::Colorful => (WHOLE, self.changing_tint(part)),
            StoredEffect::Stars => {
                let round = Round::of(id, turn);
                // One key in four at a time.
                let is_star = round.number.is_multiple_of(4);
                let star = if is_star { swing(round.share) } else { 0 };
                match self.one {
                    Some(color) => (dimmed_to(DIM_STAR, star), color),
                    None => (WHOLE, blend(PALE, rainbow(round.number / 4), star)),
                }
            }
            StoredEffect::Snow => self.snow_on(part),
            StoredEffect::Fountain
            | StoredEffect::Curtain
            | StoredEffect::Wave
            | StoredEffect::Rotating => {
                let way = self.way_to(part);
                match self.one {
                    Some(color) => (dimmed_to(DIM, self.band_at(way)), color),
                    None => (WHOLE, rainbow(turn + WHOLE - way)),
                }
            }
            StoredEffect::Pulsating => {
                let tint = self.changing_tint(part);
                let pale = self.one.unwrap_or(blend(PALE, tint, PALE_SHARE));
                (dimmed_to(DIM, self.spot_on(part)), pale)
            }
            StoredEffect::Tilt => (
                dimmed_to(DIM, self.stripe_on(part)),
                self.changing_tint(part),
            ),
            StoredEffect::Shuttle => self.shuttle_on(part),
            StoredEffect::Flowing => (self.snake_on(part), self.tint(random(id, 0) % WHOLE)),
            StoredEffect::KeyDark => {
                let (dark, _) = self.press_light(part);
                (
                    WHOLE - part_of(dark, WHOLE * 19 / 20),
                    self.tint(self.across(part)),
                )
            }
            StoredEffect::Rings => {
                let (share, _) = self.press_light(part);
                (share, self.tint(self.ring_colors))
            }
            StoredEffect::KeyLight | StoredEffect::Explode | StoredEffect::Launch => {
                let (share, hue) = self.press_light(part);
                (share, self.tint(hue))
            }
        }
    }

    /// Returns the only color, or the one of the rainbow at `hue`.
    fn tint(&self, hue: u32) -> RgbColor {
        self.one.unwrap_or_else(|| rainbow(hue))
    }

    /// Returns the only color, or the one of the rainbow that `part` has just
    /// now: every key goes through all of them from a start of its own.
    fn changing_tint(&self, part: &KeyboardPart) -> RgbColor {
        self.tint(random(part.id.0.into(), 1) % WHOLE + self.colors)
    }

    /// Returns how far from the left `part` is, as a part of the width.
    fn across(&self, part: &KeyboardPart) -> u32 {
        fraction(middle_of(part).0.into(), self.layout.size.0.into()).min(WHOLE)
    }

    /// Returns how far from the top `part` is, as a part of the height.
    fn down(&self, part: &KeyboardPart) -> u32 {
        fraction(middle_of(part).1.into(), self.layout.size.1.into()).min(WHOLE)
    }

    /// Returns the [turn](Self::turn) for what goes back the same way.
    const fn turn_either_way(&self) -> u32 {
        if self.is_back {
            WHOLE - self.turn
        } else {
            self.turn
        }
    }

    /// Returns where `part` is on the way of the colors or the dim band: from
    /// the middle to the edges, down, to the right or against the clock, or the
    /// other way.
    fn way_to(&self, part: &KeyboardPart) -> u32 {
        let way = match self.effect {
            StoredEffect::Fountain => {
                let (width, height) = self.layout.size;
                let start = (
                    part_of(FOUNTAIN.0, width.into()),
                    part_of(FOUNTAIN.1, height.into()),
                );
                let edges = [(0, 0), (width, 0), (0, height), (width, height)];
                let far = edges.map(|(x, y)| distance(start, (x.into(), y.into())));
                let far = far.into_iter().max().unwrap_or(1);
                fraction(distance(start, middle_of(part)).into(), far.into()).min(WHOLE)
            }
            StoredEffect::Curtain => self.down(part),
            StoredEffect::Rotating => {
                // As if the keyboard was a square, else the sector would only be
                // wide at the sides.
                let from_middle = |share: u32| i64::from(share) - i64::from(WHOLE / 2);
                let angle = angle_of(from_middle(self.across(part)), from_middle(self.down(part)));
                WHOLE - angle
            }
            _ => self.across(part),
        };
        if self.is_back { WHOLE - way } else { way }
    }

    /// Returns how much of the dim band is so far on its `way`.
    fn band_at(&self, way: u32) -> u32 {
        let ahead = (WHOLE + way - self.turn) % WHOLE;
        let width = match self.effect {
            StoredEffect::Fountain => RING_BAND,
            StoredEffect::Curtain => ROW_BAND,
            StoredEffect::Rotating => SECTOR_BAND,
            _ => return soften(nearness(ahead, COLUMN_BAND)),
        };
        soften(nearness(ahead.min(WHOLE - ahead), width))
    }

    /// Returns the light of a flake that falls in the column of `part`, and its
    /// color.
    fn snow_on(&self, part: &KeyboardPart) -> (u32, RgbColor) {
        let line = line_of(&self.tops, part);
        let later = FALL * line / (count_of(&self.tops) - 1).max(1);
        // The rows are shifted, so only the middle of a key tells what is below it.
        let column = middle_of(part).0 / COLUMN;
        let later = later + column * COLUMN_LATER % WHOLE;
        let round = Round::late(0, self.turn, later);
        let share = dimmed_to(BETWEEN_FLAKES, WHOLE - nearness(round.share, GLOW));
        let hue = random(part.id.0.into(), round.number) % WHOLE;
        (share, self.tint(hue))
    }

    /// Returns how much of a dim spot of the pulse is on `part`: one runs from
    /// the middle column to both sides in the upper rows, and half a period
    /// later one in the lower rows.
    fn spot_on(&self, part: &KeyboardPart) -> u32 {
        let (width, height) = self.layout.size;
        let (middle, height) = (u32::from(width) / 2, u32::from(height));
        let is_upper = 2 * line_of(&self.tops, part) < count_of(&self.tops);
        let (start, age) = if is_upper {
            (height / 4, self.turn)
        } else {
            (height * 3 / 4, (self.turn + WHOLE / 2) % WHOLE)
        };
        let (across, down) = middle_of(part);
        // The outer rows of the half follow later, so the spot is an arc.
        let far = distance((middle, 2 * start), (across, 2 * down));
        // From nothing at the start to nothing at the edge.
        let run = u64::from(age) * u64::from(middle + 2 * SPOT_WIDTH) / u64::from(PULSE);
        let run = u32::try_from(run).unwrap_or(u32::MAX);
        soften(nearness((far + SPOT_WIDTH).abs_diff(run), SPOT_WIDTH))
    }

    /// Returns how much of a dim slanted stripe is on `part`.
    fn stripe_on(&self, part: &KeyboardPart) -> u32 {
        let leaning = self.across(part) * STRIPES + 2 * WHOLE - part_of(self.down(part), LEAN);
        let place = (leaning - self.turn_either_way()) % WHOLE;
        // A third of the way from stripe to stripe is dim.
        let beside = place.abs_diff(WHOLE / 2);
        nearness(
            beside.saturating_sub(WHOLE / 6 - STRIPE_EDGE / 2),
            STRIPE_EDGE,
        )
    }

    /// Returns the light of the two bars on `part` and its color. In a rainbow
    /// every second row has the colors of the other bar, so they run apart and
    /// come together again.
    fn shuttle_on(&self, part: &KeyboardPart) -> (u32, RgbColor) {
        let Some(color) = self.one else {
            let is_other = line_of(&self.tops, part) % 2 == 1;
            let turn = if is_other {
                WHOLE - self.turn
            } else {
                self.turn
            };
            return (WHOLE, rainbow(turn + WHOLE - self.across(part)));
        };
        let there_and_back = WHOLE - (2 * self.turn).abs_diff(WHOLE);
        let width = u32::from(self.layout.size.0);
        // They turn when their outer sides are at the edges.
        let bar = BAR.0 + BAR.1 / 2;
        let left = bar + part_of(there_and_back, width.saturating_sub(2 * bar));
        let across = middle_of(part).0;
        let one = strip(across.abs_diff(left), BAR);
        let other = strip(across.abs_diff(width.saturating_sub(left)), BAR);
        (one.max(other), color)
    }

    /// Returns how much of the light is on `part` that runs through one row
    /// after the other.
    fn snake_on(&self, part: &KeyboardPart) -> u32 {
        let whole_way = count_of(&self.tops) * WHOLE;
        let place = line_of(&self.tops, part) * WHOLE + self.across(part);
        let light = self.turn_either_way() * count_of(&self.tops);
        let between = place.abs_diff(light);
        let between = between.min(whole_way.abs_diff(between));
        strip(part_of(between, self.layout.size.0.into()), SNAKE)
    }

    /// Returns how much light, or darkness, of the pressed keys is on `part`,
    /// and the color of its press. The strongest one counts.
    fn press_light(&self, part: &KeyboardPart) -> (u32, u32) {
        let place = middle_of(part);
        let width = u32::from(self.layout.size.0);
        let lights = self.presses.iter().map(|press| {
            let beside = place.0.abs_diff(press.middle.0);
            // Its front has come so far, and the light is behind it.
            let run = |light: (u32, u32)| {
                let front = part_of(press.age, width);
                strip((beside + light.0).abs_diff(front), light)
            };
            let share = match self.effect {
                StoredEffect::Rings => {
                    let from_ring =
                        distance(place, press.middle).abs_diff(part_of(press.age, REACH));
                    part_of(nearness(from_ring, RING_WIDTH), WHOLE - press.age)
                }
                StoredEffect::Explode if press.line == line_of(&self.tops, part) => run(BURST),
                StoredEffect::Launch => run(PILLAR),
                StoredEffect::KeyLight | StoredEffect::KeyDark if press.part == part.id => {
                    WHOLE - press.age
                }
                _ => 0,
            };
            (share, press.hue)
        });
        lights.max().unwrap_or_default()
    }
}

/// Returns `usual`, the time at the middle speed, for this one: every step
/// changes it by the same time. At the fastest no key goes dark and bright more
/// than three times a second.
fn at_speed(usual: Duration, speed: LightSpeed) -> Duration {
    const EVEN: u32 = 5;
    let slower = EVEN + u32::from(LightSpeed::DEFAULT.get()) - u32::from(speed.get());
    usual * slower / EVEN
}

/// Returns how bright the drawing is.
fn level_of(brightness: Brightness) -> u32 {
    let share = fraction(brightness.get().into(), Brightness::MAX.into());
    LEAST_LEVEL + part_of(share, WHOLE - LEAST_LEVEL)
}

/// Returns the light of a key that this share of a dim part covers, whose
/// darkest key has only `least` of it.
fn dimmed_to(least: u32, share: u32) -> u32 {
    WHOLE - part_of(share, WHOLE - least)
}

/// Returns how much of a light with this half of its width and this soft edge
/// is so far from its middle.
fn strip(from_middle: u32, (half, edge): (u32, u32)) -> u32 {
    soften(nearness(from_middle.saturating_sub(half), edge))
}

/// Returns how far apart two places are.
fn distance(one: (u32, u32), other: (u32, u32)) -> u32 {
    let square = |one: u32, other: u32| u64::from(one.abs_diff(other)).pow(2);
    let sum = square(one.0, other.0) + square(one.1, other.1);
    u32::try_from(sum.isqrt()).unwrap_or(u32::MAX)
}

/// Returns where the rows of keys start, from the top. The rows of the layout do
/// not tell: one of them may be a part of a row.
fn tops_of(layout: &KeyboardLayout) -> Vec<u16> {
    let mut tops: Vec<_> = layout.parts().map(|part| part.place.y).collect();
    tops.sort_unstable();
    tops.dedup();
    tops
}

/// Returns the row of `part`, counted from the top. A high key is in the row
/// where it starts.
fn line_of(tops: &[u16], part: &KeyboardPart) -> u32 {
    let line = tops.partition_point(|&top| top < part.place.y);
    u32::try_from(line).unwrap_or(0)
}

/// Returns how many rows there are, at least one.
fn count_of(tops: &[u16]) -> u32 {
    u32::try_from(tops.len()).unwrap_or(1).max(1)
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;

    use super::super::flashes::{HALF, Watch};
    use super::*;
    use crate::light_preview::sample_keys;

    const TURQUOISE: RgbColor = RgbColor::new(0, 200, 200);
    /// Keys from left to right in the row with Caps Lock, and in the rows above
    /// and below it.
    const CAPS_LOCK: PartId = PartId(0x39);
    const G: PartId = PartId(0x0A);
    const NUM_6: PartId = PartId(0x5E);
    const T: PartId = PartId(0x17);
    const B: PartId = PartId(0x05);

    /// The effects that the user sees all lit, with a dim part that moves.
    const DIM_BANDS: [&str; 6] = [
        "stars 100 3 -",
        "fountain 100 3 -",
        "curtain 100 3 down",
        "wave 100 3 right",
        "rotating 100 3 right",
        "tilt 100 3 right",
    ];

    /// Returns the scene of a light like "wave 100 3 right" with this color.
    fn scene(light: &str, color: StoredColor) -> StoredScene<'static> {
        let light: StoredLight = format!("on {light} {color}").parse().unwrap();
        StoredScene {
            layout: &LAYOUT,
            light,
        }
    }

    fn one(light: &str) -> StoredScene<'static> {
        scene(light, StoredColor::One(TURQUOISE))
    }

    fn rainbow_of(light: &str) -> StoredScene<'static> {
        scene(light, StoredColor::Rainbow)
    }

    /// Returns every effect in both colors at this speed, each way.
    fn all_scenes(speed: u8) -> Vec<StoredScene<'static>> {
        let mut all = Vec::new();
        for effect in StoredEffect::ALL {
            let ways: &[&str] = match effect {
                StoredEffect::Curtain => &["down", "up"],
                StoredEffect::Wave
                | StoredEffect::Rotating
                | StoredEffect::Tilt
                | StoredEffect::Flowing => &["right", "left"],
                _ => &["-"],
            };
            for way in ways {
                let light = format!("{effect} 100 {speed} {way}");
                all.extend([one(&light), rainbow_of(&light)]);
            }
        }
        all
    }

    /// Returns the presses of `keys`, each with its time in milliseconds.
    fn pressed(keys: &[(PartId, u64)]) -> Vec<Press> {
        let press = |&(part, millis)| Press::new(part, Duration::from_millis(millis));
        keys.iter().map(press).collect()
    }

    fn sample_presses(time: Duration) -> Vec<Press> {
        sample_keys(&LAYOUT, time)
            .map(|(part, at)| Press::new(part, at))
            .collect()
    }

    fn frame_at(scene: StoredScene<'_>, millis: u64, presses: &[Press]) -> LightFrame {
        scene.picture(Duration::from_millis(millis), presses).frame
    }

    /// Returns the light of every key with its place, in percent of
    /// [`TURQUOISE`].
    fn lights(scene: StoredScene<'_>, millis: u64, presses: &[Press]) -> Vec<((u32, u32), u32)> {
        let frame = frame_at(scene, millis, presses);
        let light = |part: &KeyboardPart| u32::from(frame.color(part.id).g) / 2;
        LAYOUT
            .parts()
            .map(|part| (middle_of(part), light(part)))
            .collect()
    }

    /// Returns the average place of the keys whose light `is` like that.
    fn center(lights: &[((u32, u32), u32)], is: impl Fn(u32) -> bool) -> (u32, u32) {
        let places: Vec<_> = lights.iter().filter(|(_, light)| is(*light)).collect();
        let count = u32::try_from(places.len()).unwrap();
        let sum =
            |of: fn(&(u32, u32)) -> u32| places.iter().map(|(place, _)| of(place)).sum::<u32>();
        (sum(|place| place.0) / count, sum(|place| place.1) / count)
    }

    fn is_dim(light: u32) -> bool {
        light < 50
    }

    fn is_lit(light: u32) -> bool {
        light >= 50
    }

    #[test]
    fn effects_move_and_those_that_follow_keys_only_while_one_shows() {
        for speed in 1..=5 {
            for scene in all_scenes(speed) {
                let name = scene.light;
                let effect = scene.effect();
                let is_still = matches!(effect, StoredEffect::Static | StoredEffect::KeyColors);
                let picture = |millis| {
                    let time = Duration::from_millis(millis);
                    scene.picture(time, &sample_presses(time))
                };
                let (start, later) = (picture(5000), picture(5400));

                assert_eq!(start.next_in.is_none(), is_still, "{name}");
                assert_eq!(start.frame == later.frame, is_still, "{name}");
                let next = start.next_in.unwrap_or(Duration::MAX);
                assert!(next >= Duration::from_millis(50), "{name}");

                if effect.follows_keys() {
                    let time = Duration::from_millis(9000);
                    let quiet = scene.picture(time, &pressed(&[(G, 1000)]));
                    assert_eq!(quiet.next_in, None, "{name}");
                    assert_eq!(quiet, scene.picture(time, &[]), "{name}");
                }
            }
        }
    }

    #[test]
    fn effects_come_back_to_their_start() {
        for scene in all_scenes(3) {
            // The colors of single keys and of the rings have a time of their
            // own.
            let scene = StoredScene {
                light: StoredLight {
                    color: StoredColor::One(TURQUOISE),
                    ..scene.light
                },
                ..scene
            };
            let period = u64::try_from(scene.period().as_millis()).unwrap();
            for millis in [0, 130, period - 60] {
                let again = millis + 5 * period;
                let (first, later) = (frame_at(scene, millis, &[]), frame_at(scene, again, &[]));
                assert_eq!(first, later, "{} at {millis}", scene.light);
            }
        }
    }

    #[test]
    fn effects_do_not_jump_where_a_cycle_starts_again() {
        // How much all keys together change in the 20 ms around `millis`.
        let change = |scene, millis: u64| -> u32 {
            let (before, after) = (
                frame_at(scene, millis - 10, &[]),
                frame_at(scene, millis + 10, &[]),
            );
            let of_key = |part: &KeyboardPart| {
                let (one, other) = (before.color(part.id), after.color(part.id));
                let channels = [(one.r, other.r), (one.g, other.g), (one.b, other.b)];
                let off = channels.map(|(one, other)| u32::from(one.abs_diff(other)));
                off.iter().sum::<u32>()
            };
            LAYOUT.parts().map(of_key).sum()
        };
        for scene in all_scenes(3) {
            if scene.effect().follows_keys() {
                continue;
            }
            let period = u64::try_from(scene.period().as_millis()).unwrap();
            let colors = u64::try_from(COLORS_TIME.as_millis()).unwrap();

            // Inside the first cycle nothing starts again.
            let inside = (20..(period - 20).min(3000)).step_by(20);
            let usual = inside.map(|millis| change(scene, millis)).max().unwrap();

            for start in [period, colors] {
                let jump = change(scene, start);
                let name = scene.light;
                assert!(jump <= usual, "{name} at {start}: {jump}, not {usual}");
            }
        }
    }

    #[test]
    fn press_that_is_long_over_never_comes_back() {
        const ESC: PartId = PartId(0x29);
        const DAY: u64 = 24 * 60 * 60;
        for speed in 1..=5 {
            for scene in all_scenes(speed) {
                if !scene.effect().follows_keys() {
                    continue;
                }
                for days in [1, 2, 30] {
                    let time = Duration::from_secs(days * DAY);
                    let picture = scene.picture(time, &pressed(&[(ESC, 0)]));

                    assert_eq!(picture.next_in, None, "{} after {days}", scene.light);
                    assert_eq!(picture, scene.picture(time, &[]), "{}", scene.light);
                }
            }
        }
    }

    #[test]
    fn light_that_is_off_is_dark_and_stands_still() {
        for mut scene in all_scenes(3) {
            scene.light.is_on = false;

            let picture = scene.picture(Duration::from_secs(5), &pressed(&[(G, 4900)]));

            assert_eq!(picture.frame, LightFrame::filled(BLACK));
            assert_eq!(picture.next_in, None);
            assert!(scene.sample().iter().all(|&color| color == BLACK));
        }
    }

    #[test]
    fn light_without_a_known_effect_is_pale_and_even() {
        for effect in ["-", "key_colors"] {
            let picture = rainbow_of(&format!("{effect} 100 3 -")).picture(Duration::ZERO, &[]);

            assert_eq!(picture.next_in, None);
            for part in LAYOUT.parts() {
                assert_eq!(picture.frame.color(part.id), PALE);
            }
        }
    }

    #[test]
    fn one_color_never_shows_another_hue() {
        for scene in all_scenes(3) {
            if scene.one_color() != Some(TURQUOISE) {
                continue;
            }
            for millis in (0..6000).step_by(170) {
                let time = Duration::from_millis(millis);
                let frame = scene.picture(time, &sample_presses(time)).frame;
                for part in LAYOUT.parts() {
                    let color = frame.color(part.id);
                    assert!(
                        color.r == 0 && color.g == color.b,
                        "{}: {color}",
                        scene.light
                    );
                }
            }
        }
    }

    #[test]
    fn unknown_color_is_drawn_pale() {
        let frame = frame_at(scene("static 100 3 -", StoredColor::Unknown), 0, &[]);

        assert_eq!(frame.color(G), PALE);
    }

    #[test]
    fn brightness_dims_the_picture_but_keeps_it_readable() {
        let light = |percent| {
            let frame = frame_at(one(&format!("static {percent} 3 -")), 0, &[]);
            frame.color(G).g
        };

        let levels = [20, 40, 60, 80, 100].map(light);

        assert!(levels.is_sorted_by(|one, other| one < other), "{levels:?}");
        assert!(levels[0] >= 70, "{levels:?}");
        assert_eq!(levels[4], TURQUOISE.g);
    }

    #[test]
    fn every_speed_changes_the_time_by_the_same() {
        let period = |speed| one(&format!("wave 100 {speed} right")).period().as_millis();

        assert_eq!([1, 2, 3, 4, 5].map(period), [2100, 1800, 1500, 1200, 900]);
        // The colors of single keys too.
        let slow = frame_at(rainbow_of("colorful 100 1 -"), 1400, &[]);
        assert_eq!(slow, frame_at(rainbow_of("colorful 100 3 -"), 1000, &[]));
    }

    #[test]
    fn no_key_flashes_more_than_three_times_a_second() {
        for scene in all_scenes(5) {
            let mut watch = Watch::new(HALF);
            for millis in (0..8000).step_by(50) {
                let time = Duration::from_millis(millis);
                let frame = scene.picture(time, &sample_presses(time)).frame;
                watch.look(millis, LAYOUT.parts().map(|part| frame.color(part.id)));
            }
            assert!(watch.most() <= 3, "{}: {}", scene.light, watch.most());
        }
    }

    #[test]
    fn moving_bands_are_dim_on_a_keyboard_that_is_mostly_lit() {
        for light in DIM_BANDS {
            let mut dimmest = 100;
            for millis in (0..3000).step_by(100) {
                let lights = lights(one(light), millis, &[]);
                let lit = lights.iter().filter(|(_, light)| *light > 70).count();
                assert!(2 * lit > lights.len(), "{light} at {millis}: {lit}");
                dimmest = dimmest.min(lights.iter().map(|(_, light)| *light).min().unwrap());
            }
            assert!((15..=45).contains(&dimmest), "{light}: {dimmest}");
        }
    }

    #[test]
    fn dim_band_moves_in_its_direction() {
        // The middle of the band, a quarter of the time apart.
        let ways = |light: &str| {
            let scene = one(light);
            let period = u64::try_from(scene.period().as_millis()).unwrap();
            [2, 3].map(|quarter| center(&lights(scene, period * quarter / 5, &[]), is_dim))
        };

        let [before, after] = ways("wave 100 3 right");
        assert!(after.0 > before.0 + 200, "{before:?} {after:?}");
        let [before, after] = ways("wave 100 3 left");
        assert!(after.0 + 200 < before.0, "{before:?} {after:?}");
        let [before, after] = ways("curtain 100 3 down");
        assert!(after.1 > before.1 + 80, "{before:?} {after:?}");
        let [before, after] = ways("curtain 100 3 up");
        assert!(after.1 + 80 < before.1, "{before:?} {after:?}");
    }

    #[test]
    fn wave_has_a_hard_edge_behind_its_dim_column() {
        let lights = lights(one("wave 100 3 right"), 750, &[]);
        let row = |from: u32, to: u32| {
            let keys = lights
                .iter()
                .filter(|((across, _), _)| (from..to).contains(across));
            keys.map(|(_, light)| *light).collect::<Vec<_>>()
        };

        assert!(row(0, 1150).iter().all(|&light| light == 100));
        assert!(row(1150, 1300).iter().all(|&light| light < 40));
        assert!(
            row(1600, 1800)
                .iter()
                .all(|&light| (50..100).contains(&light))
        );
    }

    #[test]
    fn rotating_goes_against_the_clock_unless_it_goes_back() {
        let side =
            |light: &str, eighth: u64| center(&lights(one(light), 1500 * eighth / 8, &[]), is_dim);

        // From the right over the top to the left.
        assert!(side("rotating 100 3 right", 0).0 > 1700);
        assert!(side("rotating 100 3 right", 2).1 < 200);
        assert!(side("rotating 100 3 right", 4).0 < 600);
        assert!(side("rotating 100 3 right", 6).1 > 420);
        assert!(side("rotating 100 3 left", 2).1 > 420);
        assert!(side("rotating 100 3 left", 6).1 < 200);
    }

    #[test]
    fn colors_of_the_rainbow_move_like_the_dim_band() {
        // A key, and one that is further on the way.
        for (light, from, to) in [
            ("wave 100 3 right", CAPS_LOCK, G),
            ("wave 100 3 left", G, CAPS_LOCK),
            ("curtain 100 3 down", T, B),
            ("curtain 100 3 up", B, T),
            ("fountain 100 3 -", G, CAPS_LOCK),
            ("rotating 100 3 right", NUM_6, T),
            ("rotating 100 3 left", T, NUM_6),
        ] {
            let scene = rainbow_of(light);
            let moment = Moment::new(&scene, Duration::ZERO, &[]);
            let way = |id| moment.way_to(LAYOUT.parts().find(|part| part.id == id).unwrap());
            let between = (WHOLE + way(to) - way(from)) % WHOLE;
            let period = u64::try_from(scene.period().as_millis()).unwrap();
            assert!(
                (WHOLE / 20..WHOLE / 2).contains(&between),
                "{light}: {between}"
            );

            let before = frame_at(scene, 0, &[]).color(from);
            let after = u64::from(between) * period / u64::from(WHOLE);
            let after = frame_at(scene, after, &[]).color(to);

            let off = [
                before.r.abs_diff(after.r),
                before.g.abs_diff(after.g),
                before.b.abs_diff(after.b),
            ];
            assert!(off.iter().all(|&off| off < 4), "{light}: {before} {after}");
        }
    }

    #[test]
    fn stripes_and_the_running_light_go_back_the_same_way() {
        for (light, back) in [
            ("tilt 100 3 right", "tilt 100 3 left"),
            ("flowing 100 3 right", "flowing 100 3 left"),
        ] {
            let (scene, back) = (one(light), one(back));
            // A half of it is no rounded part of the time.
            let period = u64::try_from(scene.period().as_millis()).unwrap();

            assert_ne!(
                lights(scene, period / 4, &[]),
                lights(back, period / 4, &[])
            );
            assert_eq!(
                lights(scene, period / 4, &[]),
                lights(back, period * 3 / 4, &[])
            );
        }
    }

    #[test]
    fn stripes_lean_like_a_backslash_and_move_to_the_right() {
        // The first dim key right of the middle in the row that starts at `top`.
        let dim = |top: u32, millis| {
            let lights = lights(one("tilt 100 3 right"), millis, &[]);
            let row = lights.into_iter().filter(|((across, down), light)| {
                (900..).contains(across) && (top..top + 100).contains(down) && *light < 30
            });
            row.map(|((across, _), _)| across).min().unwrap()
        };

        assert!(dim(125, 0) < dim(325, 0), "{} {}", dim(125, 0), dim(325, 0));
        assert!(dim(125, 0) < dim(125, 150));
    }

    #[test]
    fn running_light_goes_through_one_row_after_the_other() {
        let place = |millis| center(&lights(one("flowing 100 3 right"), millis, &[]), is_lit);
        for (row, height) in [(0, 50), (1, 175), (2, 275), (3, 375), (4, 475), (5, 575)] {
            let (left, right) = (place(row * 600 + 200), place(row * 600 + 330));

            assert!(left.1.abs_diff(height) < 50, "{row}: {left:?}");
            assert!(right.0 > left.0 + 200, "{row}: {left:?} {right:?}");
        }
        let lights = lights(one("flowing 100 3 right"), 900, &[]);
        let lit = lights.iter().filter(|(_, light)| *light > 10).count();
        assert!((3..=8).contains(&lit), "{lit}");
    }

    #[test]
    fn bars_meet_in_the_middle_and_go_back() {
        let lit = |millis| -> Vec<u32> {
            let lights = lights(one("shuttle 100 3 -"), millis, &[]);
            let lit = lights.iter().filter(|(_, light)| is_lit(*light));
            lit.map(|((across, _), _)| *across).collect()
        };
        let is_outside = |across: &u32| across.abs_diff(1150) > 500;

        assert!(lit(0).iter().all(is_outside));
        assert!(!lit(700).iter().any(is_outside));
        assert!(lit(1400).iter().all(is_outside));
        assert_eq!(lit(600), lit(2200));
    }

    #[test]
    fn pulse_runs_to_both_sides_in_the_upper_and_then_in_the_lower_rows() {
        // The rows and the distances from the middle of the dim keys.
        let dim = |millis| {
            let mut lights = lights(one("pulsating 100 3 -"), millis, &[]);
            lights.retain(|(_, light)| is_dim(*light));
            let is_upper = lights.iter().all(|((_, down), _)| *down < 312);
            let is_lower = lights.iter().all(|((_, down), _)| *down > 312);
            let far = lights.iter().map(|((across, _), _)| across.abs_diff(1150));
            let sides = [0..1150, 1150..2300].map(|side| {
                let mut places = lights.iter().map(|((across, _), _)| across);
                places.any(|across| side.contains(across))
            });
            assert_eq!(sides, [true; 2], "{millis}");
            (is_upper, is_lower, far.min().unwrap())
        };

        let (first, second, third) = (dim(200), dim(400), dim(200 + 425));

        assert!(first.0 && second.0 && third.1);
        assert!(second.2 > first.2 + 300, "{first:?} {second:?}");
        assert_eq!(first.2.abs_diff(third.2) / 100, 0, "{first:?} {third:?}");
    }

    #[test]
    fn dim_ring_of_the_fountain_grows_from_9_and_o() {
        let ring = |millis| {
            let mut lights = lights(one("fountain 100 3 -"), millis, &[]);
            lights.retain(|(_, light)| is_dim(*light));
            let far = lights.iter().map(|(place, _)| distance(*place, (975, 225)));
            (far.clone().min().unwrap(), far.max().unwrap())
        };

        assert!(ring(150).1 < 300);
        let (small, large) = (ring(500), ring(1000));
        assert!(small.0 > 300 && small.1 < 620, "{small:?}");
        assert!(large.0 > 650 && large.1 < 960, "{large:?}");
    }

    #[test]
    fn colors_of_the_bars_run_apart_and_come_together() {
        // Num Lock and the 7 below it.
        let are_same = |millis| {
            let frame = frame_at(rainbow_of("shuttle 100 3 -"), millis, &[]);
            frame.color(PartId(0x53)) == frame.color(PartId(0x5F))
        };

        assert_eq!(
            [0, 1100, 2250, 3400].map(are_same),
            [true, false, true, false]
        );
    }

    #[test]
    fn snow_falls_from_key_to_key_and_never_leaves_one_dark() {
        // Keys below each other, from the row with the digits down.
        for (name, column) in [
            ("2 Q A Z", [0x1F, 0x14, 0x04, 0x1D]),
            ("3 W S X", [0x20, 0x1A, 0x16, 0x1B]),
            ("- P ; /", [0x2D, 0x13, 0x33, 0x38]),
        ] {
            // When the first flake reaches each of them.
            let (mut arrivals, mut dimmest) = (Vec::new(), 100);
            let scene = one("snow 100 3 -");
            let mut before = frame_at(scene, 0, &[]);
            for millis in (20..2000).step_by(20) {
                let frame = frame_at(scene, millis, &[]);
                let light = |frame: &LightFrame, id| frame.color(PartId(id)).g;
                dimmest = column
                    .map(|id| light(&frame, id))
                    .into_iter()
                    .fold(dimmest, u8::min);
                // The one above has to be first.
                let next = column.get(arrivals.len());
                if next.is_some_and(|&id| light(&frame, id) > light(&before, id)) {
                    arrivals.push(millis);
                }
                before = frame;
            }

            assert_eq!(arrivals.len(), column.len(), "{name}: {arrivals:?}");
            for pair in arrivals.windows(2) {
                let later = pair[1] - pair[0];
                assert!((60..=140).contains(&later), "{name}: {arrivals:?}");
            }
            assert!(dimmest >= 30, "{name}: {dimmest}");
        }
    }

    #[test]
    fn pressed_key_lights_up_or_goes_dark_alone() {
        let presses = pressed(&[(G, 1000), (T, 1700)]);
        for (name, rest) in [("key_light 100 3 -", 0), ("key_dark 100 3 -", 200)] {
            let frame = |millis| frame_at(one(name), millis, &presses);
            let changed = |millis| -> Vec<PartId> {
                let frame = frame(millis);
                let parts = LAYOUT.parts().map(|part| part.id);
                parts.filter(|&id| frame.color(id).g != rest).collect()
            };

            assert_eq!(changed(1800), [T, G], "{name}");
            assert_eq!(changed(2600), [T], "{name}");
            assert_eq!(changed(3200), [], "{name}");
            let far = frame(1000).color(G).g.abs_diff(rest);
            assert!(far >= 190, "{name}: {far}");
            let later = [1000, 1400, 1800, 2200].map(|at| frame(at).color(G).g.abs_diff(rest));
            assert!(later.is_sorted_by(|one, other| one > other), "{later:?}");
        }
    }

    #[test]
    fn light_along_the_row_leaves_at_both_edges() {
        let presses = pressed(&[(G, 0)]);
        let lit = |millis| {
            let mut lights = lights(one("explode 100 3 -"), millis, &presses);
            lights.retain(|(_, light)| *light > 0);
            lights
        };

        assert!(lit(0).iter().any(|((across, _), _)| *across == 625));
        for millis in (0..1900).step_by(50) {
            assert!(
                lit(millis)
                    .iter()
                    .all(|((_, down), _)| (300..450).contains(down))
            );
        }
        let later = lit(300);
        assert!(
            later.iter().any(|((across, _), _)| *across < 400),
            "{later:?}"
        );
        assert!(
            later.iter().any(|((across, _), _)| *across > 850),
            "{later:?}"
        );
        assert!(
            later
                .iter()
                .all(|((across, _), _)| across.abs_diff(625) > 50)
        );
        assert_ne!(lit(1100).len(), 0);
        assert_eq!(lit(1700).len(), 0);
    }

    #[test]
    fn two_bars_go_from_every_pressed_key_over_the_full_height() {
        let presses = pressed(&[(G, 0), (NUM_6, 300)]);
        let lit = |millis, presses: &[Press]| {
            let mut lights = lights(one("launch 100 3 -"), millis, presses);
            lights.retain(|(_, light)| is_lit(*light));
            lights
        };

        let two = lit(300, &presses[..1]);
        for top in [0, 125, 225, 325, 425] {
            let row = two
                .iter()
                .filter(|((_, down), _)| (top..top + 100).contains(down));
            let places: Vec<_> = row.map(|((across, _), _)| *across).collect();
            assert!(
                places.iter().any(|&across| across < 400),
                "{top}: {places:?}"
            );
            assert!(
                places.iter().any(|&across| across > 850),
                "{top}: {places:?}"
            );
            assert!((2..=6).contains(&places.len()), "{top}: {places:?}");
        }
        assert!(lit(600, &presses).len() > lit(600, &presses[..1]).len());
    }

    #[test]
    fn ring_grows_around_the_pressed_key_and_fades() {
        let presses = pressed(&[(G, 0)]);
        let ring = |millis| {
            let mut lights = lights(one("rings 100 3 -"), millis, &presses);
            lights.retain(|(_, light)| *light > 0);
            let far = lights.iter().map(|(place, _)| distance(*place, (625, 375)));
            let brightest = lights.iter().map(|(_, light)| *light).max().unwrap();
            (far.clone().min().unwrap(), far.max().unwrap(), brightest)
        };

        let (small, large) = (ring(300), ring(900));

        assert!(small.0 > 100 && small.1 < 450, "{small:?}");
        assert!(large.0 > 600 && large.1 < 950, "{large:?}");
        assert!(large.2 < small.2, "{small:?} {large:?}");
    }

    #[test]
    fn presses_of_a_rainbow_have_colors_of_their_own() {
        let presses = pressed(&[(G, 1000), (T, 1001)]);
        for name in ["key_light 100 3 -", "explode 100 3 -"] {
            let frame = frame_at(rainbow_of(name), 1001, &presses);

            assert_ne!(frame.color(G), frame.color(T), "{name}");
            assert_ne!(frame.color(G), BLACK, "{name}");
        }
    }

    #[test]
    fn breath_is_dark_for_a_moment_and_every_one_has_the_next_color() {
        let scene = rainbow_of("breathing 100 3 -");
        let color = |millis| frame_at(scene, millis, &[]).color(G);

        assert_eq!(color(0), RgbColor::new(255, 0, 0));
        assert_eq!(color(2300), BLACK);
        let next = color(4600);
        assert!(next.r > 250 && next.g > 250 && next.b == 0, "{next}");
        // Half of the light is back after a seventh of the breath.
        assert!(color(2300 + 700).r > 128);
    }

    #[test]
    fn color_cycle_goes_from_blue_over_green_and_red_to_violet() {
        let scene = rainbow_of("color_cycle 100 3 -");
        for (name, millis, (r, g, b)) in [
            ("blue", 0, (0, 0, 255)),
            ("turquoise", 1000, (0, 255, 255)),
            ("green", 2000, (0, 255, 0)),
            ("yellow", 3000, (255, 255, 0)),
            ("red", 4000, (255, 0, 0)),
            ("pink", 5000, (255, 0, 255)),
            ("violet", 5500, (128, 0, 255)),
        ] {
            let color = frame_at(scene, millis, &[]).color(G);

            let off = [
                color.r.abs_diff(r),
                color.g.abs_diff(g),
                color.b.abs_diff(b),
            ];
            assert!(off.iter().all(|&off| off < 4), "{name}: {color}");
        }
    }

    #[test]
    fn neighbours_of_colorful_have_different_colors() {
        let frame = frame_at(rainbow_of("colorful 100 3 -"), 1000, &[]);
        let (mut pairs, mut clear) = (0, 0);
        for row in LAYOUT.rows {
            for pair in row.windows(2) {
                let [one, other] = [&pair[0], &pair[1]].map(|part| frame.color(part.id));
                assert_ne!(one, other, "{:?}", pair[0].id);
                let off = [
                    one.r.abs_diff(other.r),
                    one.g.abs_diff(other.g),
                    one.b.abs_diff(other.b),
                ];
                pairs += 1;
                clear += u32::from(off.iter().any(|&off| off > 50));
            }
        }
        // Colors that look random are alike now and then.
        assert!(4 * clear > 3 * pairs, "{clear} of {pairs}");
    }

    #[test]
    fn samples_show_what_the_effect_does() {
        for scene in all_scenes(3) {
            let (name, sample) = (scene.light, scene.sample());
            let light = |color: &RgbColor| color.r.max(color.g).max(color.b);
            let lights: Vec<_> = sample.iter().map(light).collect();
            let (least, most) = (lights.iter().min().unwrap(), lights.iter().max().unwrap());

            assert!(sample.len() > 10, "{name}");
            assert!(*most > 130, "{name}: {lights:?}");
            let is_even = matches!(
                scene.effect(),
                StoredEffect::Static | StoredEffect::KeyColors
            );
            if scene.one_color().is_some() && !is_even {
                assert!(*least < 110, "{name}: {lights:?}");
            } else if scene.one_color().is_none() {
                let colors = sample.iter().filter(|&color| *color != sample[0]);
                assert!(colors.count() > 2, "{name}");
            }
        }
    }

    #[test]
    fn samples_differ_between_the_effects() {
        for color in [StoredColor::One(TURQUOISE), StoredColor::Rainbow] {
            let samples = StoredEffect::ALL.map(|effect| {
                let sample = scene(&format!("{effect} 100 3 -"), color).sample();
                (effect, sample)
            });
            for (at, (effect, sample)) in samples.iter().enumerate() {
                let same = samples[..at].iter().find(|(_, other)| other == sample);
                assert!(same.is_none(), "{effect} and {:?}", same.map(|one| one.0));
            }
        }
    }
}
