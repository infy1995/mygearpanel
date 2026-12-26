//! Moving lighting effects of a keyboard that MyGearPanel controls.
//!
//! Pure rules: a [`Scene`] and the time since its start give the colors of
//! every light and when the next ones are due. There is no clock here, so a
//! late turn of the worker skips frames instead of catching up. The places come
//! from the [`KeyboardLayout`], so every keyboard with a drawing works.
//!
//! What looks random comes from a fixed seed and the time alone, so there is
//! nothing to remember and the same moment always looks the same.
//!
//! All sums are done with whole numbers: a share or an angle is a part of
//! `WHOLE`.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use mygearpanel_core::{KeyboardLayout, KeyboardPart, LightFrame, PartId, PartKind, RgbColor};

/// A full turn, and a share of 100 %.
const WHOLE: u32 = 1 << 16;

/// How much of the user's colors is left at the darkest moment of a breath,
/// as a part of [`WHOLE`]. Never dark, so the keys stay readable.
const DARKEST: u32 = WHOLE / 8;

/// How far a ring gets and how far from it a key still has some of its color,
/// in the unit of a [`Place`](mygearpanel_core::Place): a letter key is 100
/// wide.
const RING_REACH: u32 = 1000;
const RING_WIDTH: u32 = 200;

/// How far from the line of a sweep a key still has some of its color.
const LINE_WIDTH: u32 = 250;

/// How far apart drops fall, how soon a key has the full color of one, and
/// how long its tail is.
const LANE_WIDTH: u32 = 100;
const DROP_HEAD: u32 = 150;
const DROP_TAIL: u32 = 350;

/// How far from the middle a spiral has turned once.
const SPIRAL_TURN: u32 = 1600;

/// How many different rounds each key or lane has until the drops or the
/// twinkles repeat. Nobody recognizes them after a minute.
const ROUNDS: u32 = 32;

/// Start of the numbers that look random. Any one would do.
const SEED: u32 = 0x4B31_3030;

const BLACK: RgbColor = RgbColor::new(0, 0, 0);

/// Colors of the effects with two; the first one is also that of the effects
/// with one. They differ from the color a keyboard has until the user picks
/// one.
const DEFAULT_COLORS: [RgbColor; 2] = [
    RgbColor::new(0x99, 0x33, 0xFF),
    RgbColor::new(0xFF, 0x66, 0x00),
];

/// What the lights do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EffectKind {
    /// The user's colors, without any change.
    #[default]
    Static,
    /// The user's colors get darker and brighter.
    Breathing,
    /// One color for all lights that goes through the rainbow.
    ColorCycle,
    /// Colors that move over the keyboard.
    Wave,
    /// A pressed key lights up and fades back to its color.
    KeyGlow,
    /// A ring grows from each pressed key and fades.
    Ripple,
    /// Drops of two colors fall over the user's colors.
    Rain,
    /// A line goes over the user's colors, there and back.
    Sweep,
    /// Colors that turn around the middle of the keyboard.
    Spiral,
    /// Single keys softly take one of two colors and go back.
    Twinkle,
}

impl EffectKind {
    /// Every effect in the order of the page.
    pub const ALL: [Self; 10] = [
        Self::Static,
        Self::Breathing,
        Self::ColorCycle,
        Self::Wave,
        Self::KeyGlow,
        Self::Ripple,
        Self::Rain,
        Self::Sweep,
        Self::Spiral,
        Self::Twinkle,
    ];

    const fn as_key(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Breathing => "breathing",
            Self::ColorCycle => "cycle",
            Self::Wave => "wave",
            Self::KeyGlow => "glow",
            Self::Ripple => "ripple",
            Self::Rain => "rain",
            Self::Sweep => "sweep",
            Self::Spiral => "spiral",
            Self::Twinkle => "twinkle",
        }
    }

    /// Tells whether the effect needs to know which keys are pressed.
    #[must_use]
    pub const fn follows_keys(self) -> bool {
        matches!(self, Self::KeyGlow | Self::Ripple)
    }

    /// Tells whether the user chooses between a rainbow and two colors.
    #[must_use]
    pub const fn has_rainbow(self) -> bool {
        matches!(self, Self::Wave | Self::Spiral)
    }
}

/// How fast an effect moves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Speed {
    /// Slow.
    Slow,
    /// In between.
    #[default]
    Normal,
    /// Fast.
    Fast,
}

impl Speed {
    /// Every speed in the order of the page.
    pub const ALL: [Self; 3] = [Self::Slow, Self::Normal, Self::Fast];

    const fn as_key(self) -> &'static str {
        match self {
            Self::Slow => "1",
            Self::Normal => "2",
            Self::Fast => "3",
        }
    }

    /// Returns the time in milliseconds that belongs to the speed.
    const fn pick(self, slow: u64, normal: u64, fast: u64) -> Duration {
        Duration::from_millis(match self {
            Self::Slow => slow,
            Self::Normal => normal,
            Self::Fast => fast,
        })
    }
}

/// Where a wave goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Direction {
    /// To the right.
    #[default]
    Right,
    /// To the left.
    Left,
    /// Away from the user.
    Up,
    /// Towards the user.
    Down,
}

impl Direction {
    /// Every direction in the order of the page.
    pub const ALL: [Self; 4] = [Self::Right, Self::Left, Self::Up, Self::Down];

    const fn as_key(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

/// Which colors a wave or a spiral has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WaveColors {
    /// All colors of the rainbow.
    #[default]
    Rainbow,
    /// The two of [`LightEffect::colors`].
    Two,
}

impl WaveColors {
    /// Both in the order of the page.
    pub const ALL: [Self; 2] = [Self::Rainbow, Self::Two];

    const fn as_key(self) -> &'static str {
        match self {
            Self::Rainbow => "rainbow",
            Self::Two => "two",
        }
    }
}

/// An effect with its options. Those that the effect does not have are kept
/// for the ones that do.
///
/// In `app.txt` it is the name of the effect and its options, and of the other
/// options those the user changed.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::effects::{EffectKind, LightEffect};
///
/// let wave: LightEffect = "wave two #ff0000 #0000ff left 3".parse().unwrap();
///
/// assert_eq!(wave.kind, EffectKind::Wave);
/// assert_eq!(wave.to_string(), "wave two #ff0000 #0000ff left 3");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightEffect {
    /// What the lights do.
    pub kind: EffectKind,
    /// How fast; all but [`EffectKind::Static`] have it.
    pub speed: Speed,
    /// Where a wave goes.
    pub direction: Direction,
    /// Which colors a wave or a spiral has.
    pub wave: WaveColors,
    /// The colors of an effect with two; the first one is that of an effect
    /// with one.
    pub colors: [RgbColor; 2],
}

impl Default for LightEffect {
    fn default() -> Self {
        Self {
            kind: EffectKind::default(),
            speed: Speed::default(),
            direction: Direction::default(),
            wave: WaveColors::default(),
            colors: DEFAULT_COLORS,
        }
    }
}

impl LightEffect {
    /// Returns how many of the [`colors`](Self::colors) the effect shows.
    #[must_use]
    pub const fn color_count(&self) -> usize {
        match (self.kind, self.wave) {
            (EffectKind::Wave | EffectKind::Spiral, WaveColors::Two)
            | (EffectKind::Rain | EffectKind::Twinkle, _) => 2,
            (EffectKind::KeyGlow | EffectKind::Ripple | EffectKind::Sweep, _) => 1,
            _ => 0,
        }
    }

    /// Returns how long the effect takes to come back to its start, or a
    /// pressed key or its ring to fade.
    ///
    /// No strobe: the whole keyboard never gets darker and brighter, or
    /// changes its color, more than once a second. Neither does a single key
    /// in the rain or a twinkle.
    const fn period(&self) -> Duration {
        match self.kind {
            EffectKind::Static => Duration::ZERO,
            EffectKind::Breathing | EffectKind::Sweep => self.speed.pick(8000, 5000, 3000),
            EffectKind::ColorCycle => self.speed.pick(40_000, 20_000, 10_000),
            EffectKind::Wave | EffectKind::Spiral => self.speed.pick(10_000, 6000, 3000),
            EffectKind::KeyGlow => self.speed.pick(1500, 800, 400),
            EffectKind::Ripple => self.speed.pick(2000, 1400, 900),
            EffectKind::Rain => self.rounds(4000, 3000, 2000),
            EffectKind::Twinkle => self.rounds(6000, 4000, 2500),
        }
    }

    /// Returns the time of all [`ROUNDS`], of which one takes these
    /// milliseconds.
    const fn rounds(&self, slow: u64, normal: u64, fast: u64) -> Duration {
        self.speed.pick(slow, normal, fast).saturating_mul(ROUNDS)
    }

    /// Returns the time between two frames: no more of them than the eye
    /// needs, because each one is a request to the keyboard.
    const fn frame_time(&self) -> Duration {
        match self.kind {
            EffectKind::Static => Duration::MAX,
            EffectKind::Breathing | EffectKind::ColorCycle | EffectKind::Twinkle => {
                self.speed.pick(200, 150, 100)
            }
            EffectKind::Wave | EffectKind::Rain | EffectKind::Sweep | EffectKind::Spiral => {
                self.speed.pick(100, 70, 50)
            }
            EffectKind::KeyGlow | EffectKind::Ripple => self.speed.pick(70, 50, 50),
        }
    }

    /// Returns the time since the start at which this effect shows what
    /// `before`, one of the same kind, showed `elapsed` after its start, and
    /// moves the `presses` along: another speed must not make it jump.
    #[must_use]
    pub fn continue_from(
        &self,
        before: &Self,
        elapsed: Duration,
        presses: &mut [Press],
    ) -> Duration {
        let (old, new) = (before.period().as_nanos().max(1), self.period().as_nanos());
        let scaled =
            |time: u128| Duration::from_nanos(u64::try_from(time * new / old).unwrap_or(u64::MAX));
        // One period more, so no press was before the start.
        let now = self.period() + scaled(elapsed.as_nanos() % old);
        for press in presses {
            let age = elapsed.saturating_sub(press.at);
            press.at = now.saturating_sub(scaled(age.as_nanos()));
        }
        now
    }

    /// Tells whether `press` still shows `elapsed` after the start.
    #[must_use]
    pub fn shows(&self, press: Press, elapsed: Duration) -> bool {
        self.kind.follows_keys() && elapsed.saturating_sub(press.at) < self.period()
    }
}

impl fmt::Display for LightEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let usual = Self::default();
        let is_wave = self.kind == EffectKind::Wave;
        f.write_str(self.kind.as_key())?;
        if self.kind.has_rainbow() || self.wave != usual.wave {
            write!(f, " {}", self.wave.as_key())?;
        }
        // Without the ones before it a color would be read as the first.
        let is_changed = |at: &usize| self.colors[*at] != usual.colors[*at];
        let changed = (0..2).rev().find(is_changed).map_or(0, |at| at + 1);
        for color in &self.colors[..changed.max(self.color_count())] {
            write!(f, " {color}")?;
        }
        if is_wave || self.direction != usual.direction {
            write!(f, " {}", self.direction.as_key())?;
        }
        if self.kind != EffectKind::Static || self.speed != usual.speed {
            write!(f, " {}", self.speed.as_key())?;
        }
        Ok(())
    }
}

impl FromStr for LightEffect {
    type Err = ();

    /// Reads the name and then the options in any order; what is left out has
    /// its usual value.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut words = text.split_whitespace();
        let name = words.next().ok_or(())?;
        let kind = EffectKind::ALL
            .into_iter()
            .find(|kind| kind.as_key() == name);
        let mut effect = Self {
            kind: kind.ok_or(())?,
            ..Self::default()
        };
        let mut colors = effect.colors.iter_mut();
        for word in words {
            if word.starts_with('#') {
                *colors.next().ok_or(())? = parse_color(word).ok_or(())?;
            } else if let Some(speed) = Speed::ALL.into_iter().find(|one| one.as_key() == word) {
                effect.speed = speed;
            } else if let Some(wave) = WaveColors::ALL.into_iter().find(|one| one.as_key() == word)
            {
                effect.wave = wave;
            } else {
                let mut all = Direction::ALL.into_iter();
                effect.direction = all.find(|one| one.as_key() == word).ok_or(())?;
            }
        }
        Ok(effect)
    }
}

/// Reads a color as [`RgbColor`] writes it: `#00ccff`.
pub(crate) fn parse_color(text: &str) -> Option<RgbColor> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(RgbColor::new(r, g, b))
}

/// A key that was pressed. It tells what the user types: it is forgotten as
/// soon as it does not show any more, and its `Debug` output leaves out the
/// key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Press {
    /// The key.
    pub part: PartId,
    /// When, since the start of the effect.
    pub at: Duration,
}

impl fmt::Debug for Press {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Press")
    }
}

/// Everything an effect is made of, except the time and the pressed keys.
#[derive(Debug, Clone, Copy)]
pub struct Scene<'a> {
    /// The keyboard.
    pub layout: &'a KeyboardLayout,
    /// The effect.
    pub effect: LightEffect,
    /// Whether the lights that are no keys (edge, logo and wheel) take part;
    /// otherwise they keep their own colors.
    pub includes_all: bool,
}

/// What the lights show at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// The color of every light.
    pub frame: LightFrame,
    /// When the next picture is due, from now; `None` while nothing moves.
    pub next_in: Option<Duration>,
}

impl Scene<'_> {
    /// Returns what the lights show `elapsed` after the start of the effect.
    /// `own` has the user's own colors, `presses` the last pressed keys.
    #[must_use]
    pub fn picture(&self, own: &LightFrame, elapsed: Duration, presses: &[Press]) -> Picture {
        let effect = self.effect;
        let turn = share_of(elapsed, effect.period());
        let mut frame = own.clone();
        let mut paint = |part: &KeyboardPart, color: RgbColor| {
            for light in 0..part.lights {
                frame.set(PartId(part.id.0.saturating_add(light)), color);
            }
        };
        let parts = self.layout.parts().filter(|part| self.takes_part(part));
        let is_moving = match effect.kind {
            EffectKind::Static => false,
            EffectKind::Breathing => {
                let dark = part_of(swing(turn), WHOLE - DARKEST);
                parts.for_each(|part| paint(part, blend(own.color(part.id), BLACK, dark)));
                true
            }
            EffectKind::ColorCycle => {
                let color = rainbow(turn);
                parts.for_each(|part| paint(part, color));
                true
            }
            EffectKind::Wave => {
                for part in parts {
                    let at = self.place_on_the_way(part);
                    // What was further back a moment ago is here now.
                    paint(part, self.wave_color(at + WHOLE - turn));
                }
                true
            }
            EffectKind::KeyGlow => {
                for part in parts {
                    let ages = presses
                        .iter()
                        .filter(|press| press.part == part.id && effect.shows(**press, elapsed))
                        .map(|press| elapsed.saturating_sub(press.at));
                    if let Some(age) = ages.min() {
                        let left = WHOLE - share_of(age, effect.period());
                        paint(part, blend(own.color(part.id), effect.colors[0], left));
                    }
                }
                presses.iter().any(|press| effect.shows(*press, elapsed))
            }
            EffectKind::Ripple => {
                let rings = self.rings(elapsed, presses);
                for part in parts {
                    let shares = rings.iter().map(|ring| ring.share_at(middle_of(part)));
                    // The strongest one counts, so rings do not add up.
                    let share = shares.max().unwrap_or(0);
                    paint(part, blend(own.color(part.id), effect.colors[0], share));
                }
                !rings.is_empty()
            }
            EffectKind::Rain => {
                for part in parts {
                    let (color, share) = self.drop_on(part, turn);
                    paint(part, blend(own.color(part.id), color, share));
                }
                true
            }
            EffectKind::Sweep => {
                let there_and_back = WHOLE - (2 * turn).abs_diff(WHOLE);
                let line = part_of(there_and_back, self.layout.size.0.into());
                for part in parts {
                    let share = nearness(middle_of(part).0.abs_diff(line), LINE_WIDTH);
                    paint(part, blend(own.color(part.id), effect.colors[0], share));
                }
                true
            }
            EffectKind::Spiral => {
                for part in parts {
                    let at = self.place_on_the_spiral(part);
                    paint(part, self.wave_color(at + WHOLE - turn));
                }
                true
            }
            EffectKind::Twinkle => {
                for part in parts {
                    let round = Round::of(part.id.0.into(), turn);
                    // One key in three at a time.
                    let share = if round.number.is_multiple_of(3) {
                        swing(round.share)
                    } else {
                        0
                    };
                    paint(
                        part,
                        blend(own.color(part.id), self.one_color(round), share),
                    );
                }
                true
            }
        };
        Picture {
            frame,
            next_in: is_moving.then(|| effect.frame_time()),
        }
    }

    /// Returns the colors of a small still picture of the effect: a row of
    /// keys, or the way of the colors through the time when all keys have the
    /// same one.
    #[must_use]
    pub fn sample(&self, own: &LightFrame) -> Vec<RgbColor> {
        let rows = self.layout.rows;
        let is_key = |part: &&KeyboardPart| part.kind == PartKind::Key;
        // Only this row is worked out.
        let widest = (0..rows.len()).max_by_key(|&row| rows[row].iter().filter(is_key).count());
        let Some(row) = widest else {
            return Vec::new();
        };
        let layout = KeyboardLayout {
            rows: &rows[row..=row],
            ..*self.layout
        };
        let mut keys: Vec<_> = layout.parts().filter(|part| is_key(part)).collect();
        keys.sort_by_key(|part| part.place.x);
        let count = u32::try_from(keys.len()).unwrap_or(u32::MAX);
        let period = self.effect.period();
        let scene = Scene {
            layout: &layout,
            ..*self
        };
        let at = |elapsed, part: PartId, presses: &[Press]| {
            scene.picture(own, elapsed, presses).frame.color(part)
        };
        match self.effect.kind {
            EffectKind::Breathing | EffectKind::ColorCycle => (0..count)
                .zip(&keys)
                .map(|(step, part)| at(period * step / count.max(1), part.id, &[]))
                .collect(),
            _ => {
                // A quarter of the way the line is in the middle and a ring is
                // still bright.
                let time = period + period / 4;
                let press_at = |place: usize, age| {
                    let part = keys.get(keys.len() * place / 4)?.id;
                    let at = time.saturating_sub(age);
                    Some(Press { part, at })
                };
                let presses: Vec<_> = if self.effect.kind == EffectKind::KeyGlow {
                    // Three keys, one after the other.
                    let ages = [period / 2, Duration::ZERO, period / 4];
                    let ages = (1..).zip(ages);
                    ages.filter_map(|(place, age)| press_at(place, age))
                        .collect()
                } else {
                    press_at(2, period / 4).into_iter().collect()
                };
                let mut own = own.clone();
                if !matches!(
                    self.effect.kind,
                    EffectKind::Static | EffectKind::Wave | EffectKind::Spiral
                ) {
                    // So small, the effect must stand out from the user's colors.
                    for part in &keys {
                        own.set(part.id, blend(own.color(part.id), BLACK, WHOLE / 2));
                    }
                }
                let frame = scene.picture(&own, time, &presses).frame;
                keys.iter().map(|part| frame.color(part.id)).collect()
            }
        }
    }

    /// Tells whether the effect changes `part`.
    fn takes_part(&self, part: &KeyboardPart) -> bool {
        let is_key = matches!(part.kind, PartKind::Key | PartKind::Fixed)
            && self.layout.wheel_button != Some(part.id);
        self.includes_all || is_key
    }

    /// Returns how far the middle of `part` is on the way of the wave over the
    /// keyboard, as a part of [`WHOLE`].
    fn place_on_the_way(&self, part: &KeyboardPart) -> u32 {
        let (width, height) = self.layout.size;
        let (across, down) = middle_of(part);
        let (middle, length) = match self.effect.direction {
            Direction::Right | Direction::Left => (across, width),
            Direction::Up | Direction::Down => (down, height),
        };
        let share = fraction(middle.into(), length.into()).min(WHOLE);
        match self.effect.direction {
            Direction::Right | Direction::Down => share,
            Direction::Left | Direction::Up => WHOLE - share,
        }
    }

    /// Returns where on a spiral around the middle of the keyboard `part` is:
    /// its angle, and more of it the further out it is.
    fn place_on_the_spiral(&self, part: &KeyboardPart) -> u32 {
        let (across, down) = middle_of(part);
        let (width, height) = self.layout.size;
        let right = i64::from(across) - i64::from(width / 2);
        let below = i64::from(down) - i64::from(height / 2);
        let distance = (right * right + below * below).unsigned_abs().isqrt();
        angle_of(right, below) + fraction(distance, SPIRAL_TURN.into())
    }

    /// Returns the color of a wave or a spiral at `angle`.
    fn wave_color(&self, angle: u32) -> RgbColor {
        let angle = angle % WHOLE;
        let [first, second] = self.effect.colors;
        match self.effect.wave {
            WaveColors::Rainbow => rainbow(angle),
            WaveColors::Two => blend(first, second, swing(angle)),
        }
    }

    /// Returns the rings of the pressed keys that still show.
    fn rings(&self, elapsed: Duration, presses: &[Press]) -> Vec<Ring> {
        let shown = presses
            .iter()
            .filter(|press| self.effect.shows(**press, elapsed));
        shown
            .filter_map(|press| {
                let part = self.layout.parts().find(|part| part.id == press.part)?;
                let age = share_of(elapsed.saturating_sub(press.at), self.effect.period());
                Some(Ring {
                    middle: middle_of(part),
                    radius: part_of(age, RING_REACH),
                    strength: WHOLE - age,
                })
            })
            .collect()
    }

    /// Returns the color of the drop that falls in the lane of `part`, and how
    /// much of it the part has at `turn`.
    fn drop_on(&self, part: &KeyboardPart, turn: u32) -> (RgbColor, u32) {
        let (across, down) = middle_of(part);
        let round = Round::of(across / LANE_WIDTH, turn);
        // From above the first key until the tail has left the last one.
        let way = u32::from(self.layout.size.1) + DROP_HEAD + DROP_TAIL;
        let passed = part_of(round.share, way).saturating_sub(down);
        let share = if round.number.is_multiple_of(3) {
            // A break now and then.
            0
        } else if passed < DROP_HEAD {
            fraction(passed.into(), DROP_HEAD.into())
        } else {
            nearness(passed - DROP_HEAD, DROP_TAIL)
        };
        (self.one_color(round), share)
    }

    /// Returns the one of the two colors that `round` has.
    const fn one_color(&self, round: Round) -> RgbColor {
        let [first, second] = self.effect.colors;
        if round.number & (1 << 16) == 0 {
            first
        } else {
            second
        }
    }
}

/// The ring around a pressed key. It tells where the user types, so it has no
/// `Debug` output.
struct Ring {
    middle: (u32, u32),
    radius: u32,
    /// How much of its color is left.
    strength: u32,
}

impl Ring {
    /// Returns how much of the color of the ring is at `place`.
    fn share_at(&self, place: (u32, u32)) -> u32 {
        let square = |length: u32| u64::from(length) * u64::from(length);
        let across = square(place.0.abs_diff(self.middle.0));
        let distance = across + square(place.1.abs_diff(self.middle.1));
        // Most places are far away and need no root.
        if distance >= square(self.radius + RING_WIDTH) {
            return 0;
        }
        let distance = u32::try_from(distance.isqrt()).unwrap_or(u32::MAX);
        let share = nearness(distance.abs_diff(self.radius), RING_WIDTH);
        part_of(share, self.strength)
    }
}

/// One of the [`ROUNDS`] of a key or a lane, which start at a time of its own.
#[derive(Clone, Copy)]
struct Round {
    /// What is different in each round.
    number: u32,
    /// How much of it has passed.
    share: u32,
}

impl Round {
    /// Returns the round of the key or lane `which` at `turn`. Neither the
    /// next round nor the next turn makes a jump.
    fn of(which: u32, turn: u32) -> Self {
        let start = random(which, ROUNDS) % WHOLE;
        let at = turn * ROUNDS + start;
        Self {
            number: random(which, at / WHOLE % ROUNDS),
            share: at % WHOLE,
        }
    }
}

/// Returns where the middle of `part` is, from the left and from the top.
fn middle_of(part: &KeyboardPart) -> (u32, u32) {
    let place = part.place;
    let middle = |start: u16, size: u16| u32::from(start) + u32::from(size) / 2;
    (middle(place.x, place.width), middle(place.y, place.height))
}

/// Returns a number for two others that looks random and is always the same.
fn random(one: u32, other: u32) -> u32 {
    let mix = |number: u32| (number ^ (number >> 15)).wrapping_mul(0x5B1C_93A5);
    let number = mix(mix(SEED ^ one).wrapping_add(other));
    mix(number) ^ (number >> 13)
}

/// Returns the angle of a place `right` of and `below` another one: clockwise
/// from the right, a whole turn is [`WHOLE`].
fn angle_of(right: i64, below: i64) -> u32 {
    let (across, down) = (right.unsigned_abs(), below.unsigned_abs());
    let ratio = fraction(across.min(down), across.max(down));
    // The arctangent up to 45 degrees, less than half a degree off.
    let bend = part_of(part_of(ratio, WHOLE - ratio), 2847);
    let from_the_axis = ratio / 8 + bend;
    let angle = if down > across {
        WHOLE / 4 - from_the_axis
    } else {
        from_the_axis
    };
    match (right < 0, below < 0) {
        (false, false) => angle,
        (true, false) => WHOLE / 2 - angle,
        (true, true) => WHOLE / 2 + angle,
        (false, true) => WHOLE - angle,
    }
}

/// Returns a share that is all at no `distance` and nothing from `width` on.
fn nearness(distance: u32, width: u32) -> u32 {
    WHOLE - fraction(distance.min(width).into(), width.into())
}

/// Returns which part of `period` has passed `time` after a start, the whole
/// periods left out.
fn share_of(time: Duration, period: Duration) -> u32 {
    let period = period.as_millis().max(1);
    let passed = time.as_millis() % period;
    // A period is a few seconds long.
    let millis = |time: u128| u64::try_from(time).unwrap_or(0);
    fraction(millis(passed), millis(period))
}

/// Returns `amount` of `all` as a part of [`WHOLE`].
fn fraction(amount: u64, all: u64) -> u32 {
    u32::try_from(amount * u64::from(WHOLE) / all.max(1)).unwrap_or(WHOLE)
}

/// Returns `share` of `amount`.
fn part_of(share: u32, amount: u32) -> u32 {
    let product = u64::from(share) * u64::from(amount) / u64::from(WHOLE);
    u32::try_from(product).unwrap_or(amount)
}

/// Returns a share that goes softly from nothing at the start of a turn to
/// all in its middle and back.
fn swing(turn: u32) -> u32 {
    let up = WHOLE - (2 * turn).abs_diff(WHOLE).min(WHOLE);
    // 3 up² - 2 up³
    part_of(part_of(up, up), 3 * WHOLE - 2 * up)
}

/// Returns `from` with `share` of `to` in it.
fn blend(from: RgbColor, to: RgbColor, share: u32) -> RgbColor {
    let share = share.min(WHOLE);
    let channel = |from: u8, to: u8| {
        let sum = u32::from(from) * (WHOLE - share) + u32::from(to) * share;
        u8::try_from((sum + WHOLE / 2) / WHOLE).unwrap_or(u8::MAX)
    };
    RgbColor::new(
        channel(from.r, to.r),
        channel(from.g, to.g),
        channel(from.b, to.b),
    )
}

/// Returns the color of the rainbow at `turn`: red, yellow, green, cyan, blue,
/// magenta and red again.
fn rainbow(turn: u32) -> RgbColor {
    const STEPS: u32 = 255;
    let at = turn % WHOLE * 6 * STEPS / WHOLE;
    let up = u8::try_from(at % STEPS).unwrap_or(u8::MAX);
    let down = u8::MAX - up;
    match at / STEPS {
        0 => RgbColor::new(u8::MAX, up, 0),
        1 => RgbColor::new(down, u8::MAX, 0),
        2 => RgbColor::new(0, u8::MAX, up),
        3 => RgbColor::new(0, down, u8::MAX),
        4 => RgbColor::new(up, 0, u8::MAX),
        _ => RgbColor::new(u8::MAX, 0, down),
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::K100_LAYOUT as LAYOUT;

    use super::*;

    const OWN: RgbColor = RgbColor::new(200, 100, 0);
    const RED: RgbColor = RgbColor::new(255, 0, 0);
    /// A, L, a light of the top edge, the wheel button, its ring and the logo.
    const A: PartId = PartId(4);
    const L: PartId = PartId(15);
    const NO_KEYS: [PartId; 4] = [PartId(140), PartId(137), PartId(182), PartId(190)];

    fn effect(text: &str) -> LightEffect {
        text.parse().unwrap()
    }

    fn picture_of(effect: LightEffect, millis: u64, presses: &[Press]) -> Picture {
        let scene = Scene {
            layout: &LAYOUT,
            effect,
            includes_all: true,
        };
        let elapsed = Duration::from_millis(millis);
        scene.picture(&LightFrame::filled(OWN), elapsed, presses)
    }

    /// Returns every moving effect at every speed and in every direction.
    fn all_effects() -> Vec<LightEffect> {
        let mut all = Vec::new();
        for kind in EffectKind::ALL {
            for speed in Speed::ALL {
                for direction in Direction::ALL {
                    for wave in WaveColors::ALL {
                        all.push(LightEffect {
                            kind,
                            speed,
                            direction,
                            wave,
                            ..LightEffect::default()
                        });
                    }
                }
            }
        }
        all
    }

    /// Returns the largest difference of a channel.
    fn difference(one: RgbColor, other: RgbColor) -> u8 {
        let red_or_green = one.r.abs_diff(other.r).max(one.g.abs_diff(other.g));
        red_or_green.max(one.b.abs_diff(other.b))
    }

    fn press(part: PartId, millis: u64) -> Press {
        Press {
            part,
            at: Duration::from_millis(millis),
        }
    }

    #[test]
    fn static_effect_shows_the_own_colors_and_needs_no_timer() {
        let picture = picture_of(LightEffect::default(), 12_345, &[press(A, 12_300)]);

        assert_eq!(picture.frame, LightFrame::filled(OWN));
        assert_eq!(picture.next_in, None);
    }

    #[test]
    fn breathing_starts_from_the_own_colors_and_never_gets_dark() {
        let color = |millis| {
            picture_of(effect("breathing 2"), millis, &[])
                .frame
                .color(A)
        };

        assert_eq!(color(0), OWN);
        assert_eq!(color(2500), RgbColor::new(25, 13, 0));
        assert_eq!(color(5000), OWN);
        assert_eq!(color(1000), color(4000));
        assert_eq!(color(2500 + 3_600_000 * 24 * 365), color(2500));
    }

    #[test]
    fn color_cycle_has_one_color_for_all_lights() {
        for (millis, expected) in [
            (0, RED),
            (3334, RgbColor::new(0, 255, 0)),
            (6667, RgbColor::new(0, 0, 255)),
            (10_000, RED),
        ] {
            let frame = picture_of(effect("cycle 3"), millis, &[]).frame;

            let (color, other) = (frame.color(A), frame.color(PartId(192)));
            assert_eq!(color, other);
            let distance = color.r.abs_diff(expected.r)
                + color
                    .g
                    .abs_diff(expected.g)
                    .max(color.b.abs_diff(expected.b));
            assert!(distance <= 2, "{millis}: {color}");
        }
    }

    #[test]
    fn wave_goes_in_its_direction() {
        // A part, and the next one on the way.
        for (direction, from, to) in [
            ("right", A, L),
            ("left", L, A),
            ("down", PartId(30), PartId(29)),
            ("up", PartId(29), PartId(30)),
        ] {
            let wave = effect(&format!("wave rainbow {direction} 1"));
            let scene = Scene {
                layout: &LAYOUT,
                effect: wave,
                includes_all: true,
            };
            let place = |id| {
                let part = LAYOUT.parts().find(|part| part.id == id).unwrap();
                scene.place_on_the_way(part)
            };
            let way = place(to) - place(from);
            // The color of the first part comes to the second one.
            let millis = u64::from(way) * 10_000 / u64::from(WHOLE);
            let before = picture_of(wave, 0, &[]).frame.color(from);
            let after = picture_of(wave, millis, &[]).frame.color(to);
            let distance = before.r.abs_diff(after.r).max(before.g.abs_diff(after.g));

            assert!(distance <= 2, "{direction}: {before} and {after}");
        }
    }

    #[test]
    fn wave_of_two_colors_has_both_and_what_is_between() {
        let wave = effect("wave two #ff0000 #0000ff right 2");
        let frame = picture_of(wave, 0, &[]).frame;
        let colors: Vec<RgbColor> = LAYOUT.parts().map(|part| frame.color(part.id)).collect();

        assert!(colors.iter().all(|color| color.g == 0));
        assert!(colors.iter().any(|color| color.r > 250));
        assert!(colors.iter().any(|color| color.b > 250));
        assert!(colors.iter().any(|color| color.b.abs_diff(color.r) < 60));
    }

    #[test]
    fn key_glow_fades_and_then_nothing_moves() {
        let glow = effect("glow #ff0000 2");
        let presses = [press(A, 1000)];

        let start = picture_of(glow, 1000, &presses);
        assert_eq!(start.frame.color(A), RED);
        assert_eq!(start.frame.color(L), OWN);
        assert!(start.next_in.is_some());
        let half = picture_of(glow, 1400, &presses).frame.color(A);
        assert!(half.r > OWN.r && half.g == 50, "{half}");
        let end = picture_of(glow, 1800, &presses);
        assert_eq!(end.frame, LightFrame::filled(OWN));
        assert_eq!(end.next_in, None);

        // The last press counts.
        let twice = [press(A, 1000), press(A, 1400)];
        assert_eq!(picture_of(glow, 1400, &twice).frame.color(A), RED);
        assert!(!glow.shows(presses[0], Duration::from_millis(1800)));
    }

    #[test]
    fn ripple_grows_from_the_key_and_then_nothing_moves() {
        const F: PartId = PartId(9);
        let ripple = effect("ripple #ff0000 2");
        let presses = [press(A, 1000)];

        let start = picture_of(ripple, 1000, &presses);
        assert_eq!(start.frame.color(A), RED);
        assert_eq!(start.frame.color(F), OWN);
        assert!(start.next_in.is_some());
        // Three keys further, and none of it is left where it began.
        let later = picture_of(ripple, 1420, &presses).frame;
        assert_eq!(later.color(A), OWN);
        assert!(later.color(F).r > 230, "{}", later.color(F));
        let end = picture_of(ripple, 2400, &presses);
        assert_eq!(end.frame, LightFrame::filled(OWN));
        assert_eq!(end.next_in, None);

        // Another key has a ring of its own, and none has more than its color.
        let two = [press(A, 1000), press(L, 1420), press(L, 1420)];
        let frame = picture_of(ripple, 1420, &two).frame;
        assert_eq!(frame.color(F), later.color(F));
        assert_eq!(frame.color(L), RED);
    }

    #[test]
    fn rain_falls_down_in_both_colors() {
        const G1: PartId = PartId(131);
        const G6: PartId = PartId(136);
        let rain = effect("rain #ff0000 #0000ff 2");
        let step = 20;
        let full_at = |part, from: u64| {
            let mut times = (from..from + 60_000).step_by(step);
            let is_full = |millis: &u64| {
                let color = picture_of(rain, *millis, &[]).frame.color(part);
                color.g < 5
            };
            times.find(is_full).unwrap()
        };

        // Rows of keys above each other: the drop needs its time.
        let (first, second) = (full_at(G1, 0), full_at(G6, full_at(G1, 0)));
        assert!((500..2000).contains(&(second - first)), "{first} {second}");
        let frame = picture_of(rain, 10_000, &[]).frame;
        let colors: Vec<RgbColor> = LAYOUT.parts().map(|part| frame.color(part.id)).collect();
        assert!(colors.contains(&OWN));
        assert!(colors.iter().any(|color| color.r > OWN.r));
        assert!(colors.iter().any(|color| color.b > 100));
    }

    #[test]
    fn sweep_goes_there_and_back() {
        let sweep = effect("sweep #ff0000 2");
        let frame = |millis| picture_of(sweep, millis, &[]).frame;
        let changed = |frame: &LightFrame| {
            let parts = LAYOUT.parts();
            let places = parts.filter(|part| frame.color(part.id) != OWN);
            let places: Vec<u32> = places.map(|part| middle_of(part).0).collect();
            (*places.iter().min().unwrap(), *places.iter().max().unwrap())
        };

        assert!(changed(&frame(0)).1 < LINE_WIDTH);
        let (left, right) = changed(&frame(1250));
        let middle = u32::from(LAYOUT.size.0) / 2;
        assert!(left < middle && middle < right && right - left < 2 * LINE_WIDTH);
        assert!(changed(&frame(2500)).0 > 2 * middle - LINE_WIDTH);
        assert_eq!(changed(&frame(1000)), changed(&frame(4000)));
    }

    #[test]
    fn spiral_turns_around_the_middle() {
        // Right of the middle and below it.
        let (from, to) = (PartId(94), PartId(44));
        let spiral = effect("spiral rainbow 1");
        let scene = Scene {
            layout: &LAYOUT,
            effect: spiral,
            includes_all: true,
        };
        let place = |id| {
            let part = LAYOUT.parts().find(|part| part.id == id).unwrap();
            scene.place_on_the_spiral(part)
        };
        let way = (place(to) + 2 * WHOLE - place(from)) % WHOLE;
        let millis = u64::from(way) * 10_000 / u64::from(WHOLE);

        let before = picture_of(spiral, 0, &[]).frame.color(from);
        let after = picture_of(spiral, millis, &[]).frame.color(to);

        assert!(difference(before, after) <= 2, "{before} and {after}");
        let two = effect("spiral two #ff0000 #0000ff 2");
        let frame = picture_of(two, 0, &[]).frame;
        assert!(LAYOUT.parts().all(|part| frame.color(part.id).g == 0));
    }

    #[test]
    fn angle_is_that_of_the_arctangent() {
        assert_eq!(angle_of(0, 0), 0);
        for degrees in 0..360_u32 {
            let radians = f64::from(degrees).to_radians();
            #[expect(clippy::cast_possible_truncation, reason = "at most 1000")]
            let along = |share: f64| (share * 1000.0).round() as i64;

            let angle = angle_of(along(radians.cos()), along(radians.sin())) % WHOLE;

            let off = angle.abs_diff(degrees * WHOLE / 360);
            assert!(off.min(WHOLE - off) < WHOLE / 720, "{degrees}: {angle}");
        }
    }

    #[test]
    fn twinkle_changes_some_keys_to_both_colors() {
        let twinkle = effect("twinkle #ff0000 #0000ff 2");
        for millis in (0..60_000).step_by(1500) {
            let frame = picture_of(twinkle, millis, &[]).frame;
            let colors: Vec<RgbColor> = LAYOUT.parts().map(|part| frame.color(part.id)).collect();

            let changed = colors.iter().filter(|&&color| color != OWN).count();
            let share = 100 * changed / colors.len();
            assert!((15..55).contains(&share), "{millis}: {share} %");
            assert!(colors.iter().any(|color| color.r > OWN.r + 20));
            assert!(colors.iter().any(|color| color.b > 100));
        }
    }

    /// Also where the rounds start again, and for a late turn of the worker.
    #[test]
    fn random_effects_change_single_keys_softly_and_repeat() {
        const SECONDS: u64 = 20;
        for name in ["rain", "twinkle"] {
            for speed in ["1", "2", "3"] {
                let effect = effect(&format!("{name} #ffffff #ffffff {speed}"));
                let whole = u64::try_from(effect.period().as_millis()).unwrap();
                let step = u64::try_from(effect.frame_time().as_millis()).unwrap();
                let scene = Scene {
                    layout: &LAYOUT,
                    effect,
                    includes_all: true,
                };
                let own = LightFrame::filled(BLACK);
                let at = |millis| {
                    let elapsed = Duration::from_millis(millis);
                    scene.picture(&own, elapsed, &[]).frame
                };
                let start = whole - SECONDS * 500;
                assert_eq!(at(start), at(start + 3 * whole), "{effect}");

                let mut last = at(start);
                let mut lit = vec![0; LAYOUT.parts().count()];
                for millis in (start..start + SECONDS * 1000).step_by(step.try_into().unwrap()) {
                    let next = at(millis);
                    for (part, lit) in LAYOUT.parts().zip(&mut lit) {
                        let (before, now) = (last.color(part.id).r, next.color(part.id).r);
                        assert!(before.abs_diff(now) <= 64, "{effect}: {before} {now}");
                        *lit += u64::from(before == 0 && now > 0);
                    }
                    last = next;
                }
                assert!(lit.iter().all(|&lit| lit <= SECONDS / 2), "{effect}");
            }
        }
    }

    #[test]
    fn effect_continues_at_the_same_share_of_another_period() {
        let millis = Duration::from_millis;
        let mut presses = [press(A, 65_400)];

        // A quarter of the third breath has passed.
        let slow = effect("breathing 1");
        let now = effect("breathing 2").continue_from(&slow, millis(18_000), &mut []);
        assert_eq!(now, millis(5000 + 1250));

        // The key has faded to one half.
        let glow = effect("glow 2");
        let now = effect("glow 1").continue_from(&glow, millis(65_800), &mut presses);
        assert_eq!(now.checked_sub(presses[0].at), Some(millis(750)));

        // One that has faded does not light up again.
        let mut faded = [press(A, 1000)];
        let now = effect("glow 1").continue_from(&glow, millis(1800), &mut faded);
        assert!(!effect("glow 1").shows(faded[0], now));
    }

    #[test]
    fn another_speed_shows_the_same_picture() {
        for kind in EffectKind::ALL {
            for (before, after) in [("1", "3"), ("3", "2"), ("2", "1")] {
                let before = effect(&format!("{} {before}", kind.as_key()));
                let after = effect(&format!("{} {after}", kind.as_key()));
                let mut presses = [press(A, 99_800)];
                let last = picture_of(before, 100_000, &presses).frame;

                let elapsed = Duration::from_secs(100);
                let now = after.continue_from(&before, elapsed, &mut presses);
                let millis = u64::try_from(now.as_millis()).unwrap();
                let first = picture_of(after, millis, &presses).frame;

                for part in LAYOUT.parts() {
                    let jump = difference(last.color(part.id), first.color(part.id));
                    assert!(jump <= 3, "{before} to {after}: {jump}");
                }
            }
        }
    }

    #[test]
    fn effects_that_come_by_leave_the_lights_that_are_no_keys_alone_unless_told() {
        for text in ["rain 2", "sweep 2", "twinkle 2"] {
            for includes_all in [false, true] {
                let scene = Scene {
                    layout: &LAYOUT,
                    effect: effect(text),
                    includes_all,
                };
                let own = LightFrame::filled(OWN);
                let frames: Vec<LightFrame> = (0..60_000)
                    .step_by(100)
                    .map(|millis| {
                        scene
                            .picture(&own, Duration::from_millis(millis), &[])
                            .frame
                    })
                    .collect();
                let changes = |part| frames.iter().any(|frame| frame.color(part) != OWN);

                assert!(changes(A), "{text}");
                for part in NO_KEYS {
                    assert_eq!(changes(part), includes_all, "{text}");
                }
                let is_one =
                    |frame: &LightFrame| frame.color(PartId(182)) == frame.color(PartId(189));
                assert!(frames.iter().all(is_one), "{text}");
            }
        }
    }

    #[test]
    fn effects_leave_the_lights_that_are_no_keys_alone_unless_told() {
        for text in [
            "breathing 2",
            "cycle 2",
            "wave rainbow right 2",
            "glow 2",
            "ripple 2",
            "spiral 2",
        ] {
            let mut scene = Scene {
                layout: &LAYOUT,
                effect: effect(text),
                includes_all: false,
            };
            let mut presses = vec![press(A, 2000)];
            presses.extend(NO_KEYS.map(|part| press(part, 2000)));
            let own = LightFrame::filled(OWN);
            let at = Duration::from_millis(2100);

            let keys_only = scene.picture(&own, at, &presses).frame;
            scene.includes_all = true;
            let all = scene.picture(&own, at, &presses).frame;

            assert_ne!(keys_only.color(A), OWN, "{text}");
            for part in NO_KEYS {
                assert_eq!(keys_only.color(part), OWN, "{text}");
                assert_ne!(all.color(part), OWN, "{text}");
            }
            // The lights of the ring belong together.
            assert_eq!(all.color(PartId(182)), all.color(PartId(189)), "{text}");
        }
    }

    #[test]
    fn no_effect_needs_more_than_20_frames_a_second() {
        for effect in all_effects() {
            let picture = picture_of(effect, 100, &[press(A, 50)]);

            let is_moving = effect.kind != EffectKind::Static;
            assert_eq!(picture.next_in.is_some(), is_moving, "{effect}");
            let time = picture.next_in.unwrap_or(Duration::MAX);
            assert!(time >= Duration::from_millis(50), "{effect}: {time:?}");
            let is_calm = matches!(
                effect.kind,
                EffectKind::Breathing | EffectKind::ColorCycle | EffectKind::Twinkle
            );
            assert!(!is_calm || time >= Duration::from_millis(100), "{effect}");
        }
    }

    /// How long the tests below watch an effect.
    const WATCHED_SECONDS: u64 = 30;

    /// Counts how often the light of the whole keyboard and each of its three
    /// colors turns from up to down or back, while somebody types
    /// `keys_a_second` all over the keyboard, which has the color `own`.
    fn turns_of(effect: LightEffect, own: RgbColor, keys_a_second: u64) -> [u64; 4] {
        let scene = Scene {
            layout: &LAYOUT,
            effect,
            includes_all: true,
        };
        let own = LightFrame::filled(own);
        let count = i64::try_from(LAYOUT.parts().count()).unwrap();
        let every = 1000 / keys_a_second;
        let mut turns = [0; 4];
        let mut last = [None::<(i64, bool)>; 4];
        for millis in (0..WATCHED_SECONDS * 1000).step_by(50) {
            let newest = millis / every;
            let typed = (newest.saturating_sub(16)..=newest).map(|number| {
                let part = PartId(4 + u8::try_from(number * 7 % 50).unwrap());
                press(part, number * every)
            });
            let typed: Vec<Press> = typed.collect();
            let elapsed = Duration::from_millis(millis);
            let frame = scene.picture(&own, elapsed, &typed).frame;
            let mut sums = [0_i64; 4];
            for part in LAYOUT.parts() {
                let color = frame.color(part.id);
                let channels = [color.r, color.g, color.b].map(i64::from);
                for (sum, channel) in sums[1..].iter_mut().zip(channels) {
                    *sum += channel;
                }
            }
            sums[0] = sums[1..].iter().sum::<i64>() / 3;
            for ((sum, last), turns) in sums.iter().zip(&mut last).zip(&mut turns) {
                let level = sum / count;
                let (extreme, is_up) = last.get_or_insert((level, true));
                if (level > *extreme) == *is_up {
                    *extreme = level;
                } else if level.abs_diff(*extreme) > 20 {
                    *extreme = level;
                    *is_up = !*is_up;
                    *turns += 1;
                }
            }
        }
        turns
    }

    /// The whole keyboard must not flash: neither its light nor one of its
    /// colors goes up and down more than once a second.
    #[test]
    fn no_effect_is_a_strobe() {
        let is_new = |effect: &LightEffect| {
            let has_direction = effect.kind == EffectKind::Wave;
            (has_direction || effect.direction == Direction::Right)
                && (effect.kind.has_rainbow() || effect.wave == WaveColors::Rainbow)
        };
        for effect in all_effects().into_iter().filter(is_new) {
            let turns = turns_of(effect, OWN, 8);

            // Up and down are two turns.
            let is_calm = turns.iter().all(|&turns| turns <= 2 * WATCHED_SECONDS);
            assert!(is_calm, "{effect}: {turns:?}");
        }
    }

    /// Single rings stand out the most: white ones, on a dark keyboard, with
    /// time between the keys.
    #[test]
    fn rings_of_slow_typing_are_no_strobe() {
        let white = RgbColor::new(255, 255, 255);
        for speed in Speed::ALL {
            let effect = LightEffect {
                speed,
                colors: [white; 2],
                ..effect("ripple 2")
            };
            for keys_a_second in [1, 2, 4] {
                let turns = turns_of(effect, RgbColor::new(0, 0, 0), keys_a_second);

                let is_calm = turns.iter().all(|&turns| turns <= 2 * WATCHED_SECONDS);
                assert!(is_calm, "{effect}, {keys_a_second}: {turns:?}");
                assert!(turns[0] > 0, "{effect}: the rings must be seen");
            }
        }
    }

    #[test]
    fn effect_text_round_trips_with_the_options_of_other_effects() {
        let red_and_blue = [RED, RgbColor::new(0, 0, 255)];
        for effect in all_effects() {
            for colors in [effect.colors, red_and_blue] {
                let effect = LightEffect { colors, ..effect };

                assert_eq!(effect.to_string().parse(), Ok(effect), "{effect}");
            }
        }
        for text in [
            "static",
            "breathing 2",
            "wave rainbow right 2",
            "cycle 1",
            "glow #9933ff 3",
            "ripple #9933ff 1",
            "rain #9933ff #ff6600 2",
            "sweep #9933ff 3",
            "spiral rainbow 2",
            "spiral two #ff0000 #0000ff 1",
            "twinkle #9933ff #ff6600 2",
        ] {
            assert_eq!(effect(text).to_string(), text);
        }
    }

    #[test]
    fn effect_text_with_something_unknown_is_not_read() {
        for text in [
            "",
            "snow 2",
            "wave sideways",
            "wave rainbow right 4",
            "glow #12345",
            "wave two #000000 #000000 #000000",
        ] {
            assert_eq!(text.parse::<LightEffect>(), Err(()), "{text}");
        }
    }

    #[test]
    fn press_debug_does_not_name_the_key() {
        assert_eq!(format!("{:?}", press(A, 5)), "Press");
    }

    #[test]
    fn scene_sample_differs_between_the_effects() {
        let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
        let samples = EffectKind::ALL.map(|kind| {
            let scene = Scene {
                layout: &LAYOUT,
                effect: LightEffect {
                    kind,
                    ..LightEffect::default()
                },
                includes_all: false,
            };
            scene.sample(&own)
        });

        for (at, sample) in samples.iter().enumerate() {
            assert!(sample.len() > 10);
            assert!(!samples[..at].contains(sample), "{:?}", EffectKind::ALL[at]);
        }
    }
}
