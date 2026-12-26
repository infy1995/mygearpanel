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

use crate::settings_store::DeviceKey;

#[cfg(test)]
mod flashes;
mod music;
mod patterns;

pub use music::Bars;
use patterns::{Aurora, Burst, fire_at};

/// A full turn, and a share of 100 %.
const WHOLE: u32 = 1 << 16;

/// How much of the user's colors is left at the darkest moment of a breath,
/// as a part of [`WHOLE`]. Never dark, so the keys stay readable.
const DARKEST: u32 = WHOLE / 8;

/// How far the bar of the music reaches in its small picture.
const SAMPLE_OF_MUSIC: u32 = WHOLE * 3 / 4;

/// How much of the user's colors is left where no bar of the music is: dim
/// enough that a bar stands out, bright enough to read the keys.
const RESTING: u32 = WHOLE / 4;

/// The part of the rainbow that lies over the bars of the music. The rest would
/// bring the red of the first one back at the end.
const BARS_RAINBOW: u32 = WHOLE / 6 * 5;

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

/// How long the rainbow of the edge takes for a turn, whatever the effect does,
/// and the time between two of its pictures.
const EDGE_TURN: Duration = Duration::from_secs(12);
const EDGE_FRAME: Duration = Duration::from_millis(100);

/// Start of the numbers that look random. Any one would do.
const SEED: u32 = 0x4B31_3030;

const BLACK: RgbColor = RgbColor::new(0, 0, 0);

/// How long a key needs to lose half of its warmth, and how often that happens
/// until the warmest one is cold.
const HALF_COLD: Duration = Duration::from_millis(6500);
const COOLINGS: u32 = 9;

/// The warmth of the warmest key; one press gives [`WHOLE`].
const HOTTEST: u32 = 6 * WHOLE;

/// A key that is hit sooner than this after the last time must not get dark and
/// bright again each time: three times a second is the most.
const AGAIN: Duration = Duration::from_millis(350);

/// What stays on a light behind a ring that comes so soon after others: this
/// much of its color, until the ring is `WAKE_REST` further, and fades over
/// `WAKE_FADE`.
const WAKE: u32 = WHOLE / 4 * 3;
const WAKE_REST: u32 = 400;
const WAKE_FADE: u32 = 200;

/// How many others must have reached a light in this time before a ring leaves a
/// wake there: slower ones do not flash.
const BEFORE: usize = 2;
const LATELY: Duration = Duration::from_millis(1000);

/// Most pressed keys that an effect remembers one by one.
const MAX_PRESSES: usize = 64;

/// Bright colors that several effects start with. All are among the presets of
/// the page.
const VIOLET: RgbColor = RgbColor::new(0x99, 0x33, 0xFF);
const ORANGE: RgbColor = RgbColor::new(0xFF, 0x66, 0x00);
const YELLOW: RgbColor = RgbColor::new(0xFF, 0xCC, 0x00);
const GREEN: RgbColor = RgbColor::new(0x00, 0xCC, 0x44);
const RED: RgbColor = RgbColor::new(0xFF, 0x00, 0x00);
const WHITE: RgbColor = RgbColor::new(0xFF, 0xFF, 0xFF);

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
    /// Flames rise from the bottom of the keyboard.
    Fire,
    /// Wide bands of soft light drift over the keyboard.
    Aurora,
    /// A still passage from one color to the other.
    Gradient,
    /// The more often a key is pressed, the warmer its color.
    HeatMap,
    /// Sparks fly from each pressed key and fade.
    Sparks,
    /// Bars over the columns of the keyboard follow the sound of the computer.
    Music,
}

impl EffectKind {
    /// Every effect in the order of the page: the calm ones, those that move
    /// over the keyboard, the one that follows the sound, and those that follow
    /// the keys.
    pub const ALL: [Self; 16] = [
        Self::Static,
        Self::Gradient,
        Self::Breathing,
        Self::ColorCycle,
        Self::Twinkle,
        Self::Aurora,
        Self::Wave,
        Self::Spiral,
        Self::Sweep,
        Self::Rain,
        Self::Fire,
        Self::Music,
        Self::KeyGlow,
        Self::Ripple,
        Self::Sparks,
        Self::HeatMap,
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
            Self::Fire => "fire",
            Self::Aurora => "aurora",
            Self::Gradient => "gradient",
            Self::HeatMap => "heat",
            Self::Sparks => "sparks",
            Self::Music => "music",
        }
    }

    /// Tells whether the effect needs to know which keys are pressed.
    #[must_use]
    pub const fn follows_keys(self) -> bool {
        matches!(
            self,
            Self::KeyGlow | Self::Ripple | Self::Sparks | Self::HeatMap
        )
    }

    /// Tells whether the effect needs to know how loud the computer plays.
    #[must_use]
    pub const fn follows_sound(self) -> bool {
        matches!(self, Self::Music)
    }

    /// Tells whether the user chooses between a rainbow and two colors.
    #[must_use]
    pub const fn has_rainbow(self) -> bool {
        matches!(self, Self::Wave | Self::Spiral | Self::Aurora | Self::Music)
    }

    /// Tells whether the user chooses how fast it is.
    #[must_use]
    pub const fn has_speed(self) -> bool {
        !matches!(
            self,
            Self::Static | Self::Gradient | Self::HeatMap | Self::Music
        )
    }

    /// Tells whether the user chooses where it goes.
    #[must_use]
    pub const fn has_direction(self) -> bool {
        matches!(self, Self::Wave | Self::Gradient)
    }

    /// Tells whether its lights never change.
    #[must_use]
    pub const fn is_still(self) -> bool {
        matches!(self, Self::Static | Self::Gradient)
    }

    /// Tells whether the user's own colors show wherever the effect is not just
    /// now.
    const fn starts_from_own_colors(self) -> bool {
        matches!(
            self,
            Self::KeyGlow
                | Self::Ripple
                | Self::Rain
                | Self::Sweep
                | Self::Twinkle
                | Self::HeatMap
                | Self::Sparks
        )
    }

    /// Returns the colors it has until the user picks others. They differ from
    /// the color a keyboard has until then.
    const fn usual_colors(self) -> [RgbColor; 2] {
        match self {
            Self::Fire => [ORANGE, YELLOW],
            Self::Aurora => [GREEN, VIOLET],
            Self::HeatMap => [YELLOW, RED],
            Self::Sparks => [WHITE, VIOLET],
            // Without red, which is the hardest on the eyes when it moves.
            Self::Music => [GREEN, YELLOW],
            _ => [VIOLET, ORANGE],
        }
    }

    /// Returns whether it is a rainbow until the user chooses.
    const fn usual_wave(self) -> WaveColors {
        match self {
            Self::Aurora | Self::Music => WaveColors::Two,
            _ => WaveColors::Rainbow,
        }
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

/// Where a wave or a gradient goes.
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

/// Which colors a wave, a spiral, an aurora or the music has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveColors {
    /// All colors of the rainbow.
    Rainbow,
    /// The two of [`LightEffect::shown_colors`].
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

/// What the lights that are no keys show: the edge, the logo and the wheel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EdgeLight {
    /// The colors that the user gave them.
    #[default]
    Own,
    /// They take part in the effect.
    LikeKeys,
    /// A rainbow runs around the keyboard.
    Rainbow,
}

impl EdgeLight {
    /// Every choice in the order of the page.
    pub const ALL: [Self; 3] = [Self::Own, Self::LikeKeys, Self::Rainbow];

    /// Returns the word for `app.txt`. There were only the first two once, as
    /// a switch.
    pub(crate) const fn as_key(self) -> &'static str {
        match self {
            Self::Own => "false",
            Self::LikeKeys => "true",
            Self::Rainbow => "rainbow",
        }
    }
}

impl FromStr for EdgeLight {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut all = Self::ALL.into_iter();
        all.find(|one| one.as_key() == text).ok_or(())
    }
}

/// An effect with its options. Those that the effect does not have are kept
/// for the ones that do.
///
/// In `app.txt` it is the name of the effect and its options, and of the other
/// options those the user changed. What the user picked has a `!` after it if
/// the effect has the same anyway, for the effects that do not.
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LightEffect {
    /// What the lights do.
    pub kind: EffectKind,
    /// How fast, if it [has a speed](EffectKind::has_speed).
    pub speed: Speed,
    /// Where a wave or a gradient goes.
    pub direction: Direction,
    /// Which colors a wave, a spiral, an aurora or the music has; `None` until the user
    /// chose, because each effect starts with its own.
    pub wave: Option<WaveColors>,
    /// The colors that the user picked; `None` for one that each effect still
    /// has as it likes.
    pub colors: [Option<RgbColor>; 2],
}

impl LightEffect {
    /// Returns the colors of an effect with two; the first one is that of an
    /// effect with one.
    #[must_use]
    pub fn shown_colors(&self) -> [RgbColor; 2] {
        let usual = self.kind.usual_colors();
        [0, 1].map(|at| self.colors[at].unwrap_or(usual[at]))
    }

    /// Returns whether a wave, a spiral, an aurora or the music is a rainbow.
    #[must_use]
    pub fn shown_wave(&self) -> WaveColors {
        self.wave.unwrap_or(self.kind.usual_wave())
    }

    /// Returns how many of the [colors](Self::shown_colors) the effect shows.
    #[must_use]
    pub fn color_count(&self) -> usize {
        match self.kind {
            EffectKind::Static | EffectKind::Breathing | EffectKind::ColorCycle => 0,
            EffectKind::KeyGlow | EffectKind::Ripple | EffectKind::Sweep => 1,
            EffectKind::Wave | EffectKind::Spiral | EffectKind::Aurora | EffectKind::Music => {
                match self.shown_wave() {
                    WaveColors::Rainbow => 0,
                    WaveColors::Two => 2,
                }
            }
            EffectKind::Rain
            | EffectKind::Twinkle
            | EffectKind::Fire
            | EffectKind::Gradient
            | EffectKind::HeatMap
            | EffectKind::Sparks => 2,
        }
    }

    /// Returns how long the effect takes to come back to its start, or a
    /// pressed key and what comes from it to fade.
    ///
    /// No strobe: the whole keyboard never gets darker and brighter, or
    /// changes its color, more than once a second. Neither does a single key
    /// in the rain or a twinkle. A key in the fire or among sparks does so less
    /// than three times a second. One that is hit again and again stays lit, see
    /// [`AGAIN`]. The music has no period: [`Bars`] keeps every light from going
    /// at least half the way between dark and bright and back more than three
    /// times a second.
    const fn period(&self) -> Duration {
        match self.kind {
            EffectKind::Static | EffectKind::Gradient | EffectKind::Music => Duration::ZERO,
            EffectKind::Breathing | EffectKind::Sweep => self.speed.pick(8000, 5000, 3000),
            EffectKind::ColorCycle => self.speed.pick(40_000, 20_000, 10_000),
            EffectKind::Wave | EffectKind::Spiral => self.speed.pick(10_000, 6000, 3000),
            EffectKind::KeyGlow => self.speed.pick(1500, 800, 400),
            EffectKind::Ripple => self.speed.pick(2000, 1400, 900),
            EffectKind::Rain => self.rounds(4000, 3000, 2000),
            EffectKind::Twinkle => self.rounds(6000, 4000, 2500),
            EffectKind::Fire => self.speed.pick(100_000, 70_000, 50_000),
            EffectKind::Aurora => self.speed.pick(100_000, 64_000, 40_000),
            EffectKind::HeatMap => HALF_COLD.saturating_mul(COOLINGS),
            EffectKind::Sparks => self.speed.pick(1500, 1200, 1000),
        }
    }

    /// Returns the time of all [`ROUNDS`], of which one takes these
    /// milliseconds.
    const fn rounds(&self, slow: u64, normal: u64, fast: u64) -> Duration {
        self.speed.pick(slow, normal, fast).saturating_mul(ROUNDS)
    }

    /// Returns the time between two frames: no more of them than the eye
    /// needs, because each one is a request to the keyboard.
    pub(crate) const fn frame_time(&self) -> Duration {
        match self.kind {
            EffectKind::Static | EffectKind::Gradient => Duration::MAX,
            EffectKind::Breathing | EffectKind::ColorCycle | EffectKind::Twinkle => {
                self.speed.pick(200, 150, 100)
            }
            EffectKind::Wave | EffectKind::Rain | EffectKind::Sweep | EffectKind::Spiral => {
                self.speed.pick(100, 70, 50)
            }
            EffectKind::KeyGlow | EffectKind::Ripple | EffectKind::Sparks | EffectKind::Fire => {
                self.speed.pick(70, 50, 50)
            }
            EffectKind::Aurora => Duration::from_millis(100),
            EffectKind::Music => Duration::from_millis(50),
            EffectKind::HeatMap => Duration::from_millis(200),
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
        // Two periods more, so no press was before the start.
        let now = 2 * self.period() + scaled(elapsed.as_nanos() % old);
        for press in presses {
            let age = elapsed.saturating_sub(press.at);
            press.at = now.saturating_sub(scaled(age.as_nanos()));
        }
        now
    }

    /// Adds to `presses` that `part` was pressed `at` this time after the
    /// start. A heat map only keeps how warm each key is, the others the last
    /// keys.
    pub fn press(&self, presses: &mut Vec<Press>, part: PartId, at: Duration) {
        let mut press = Press::new(part, at);
        if self.kind == EffectKind::HeatMap {
            if let Some(before) = presses.iter().position(|press| press.part == part) {
                let left = presses.swap_remove(before).heat_left(at);
                press.heat = (left + WHOLE).min(HOTTEST);
            }
        } else {
            press.is_again = presses
                .iter()
                .any(|press| press.part == part && at.saturating_sub(press.at) < AGAIN);
            if presses.len() == MAX_PRESSES {
                presses.remove(0);
            }
        }
        presses.push(press);
    }

    /// Returns how long a glow stays full after its key was hit again so soon, as
    /// a part of the time it needs to fade.
    const fn glow_rest(&self) -> u32 {
        match self.speed {
            Speed::Slow | Speed::Normal => WHOLE / 2,
            Speed::Fast => WHOLE / 4 * 3,
        }
    }

    /// Returns how long a press matters to the picture; `is_again` tells whether
    /// the same key was hit just before.
    fn lasting(&self, is_again: bool) -> Duration {
        let period = self.period();
        match self.kind {
            EffectKind::KeyGlow if is_again => period + period * self.glow_rest() / WHOLE,
            // Until it has passed the last light, and the wake is gone of a ring
            // that came there soon after.
            EffectKind::Ripple => {
                let way = RING_REACH + RING_WIDTH + WAKE_REST + WAKE_FADE;
                period * way / RING_REACH + LATELY
            }
            _ => period,
        }
    }

    /// Returns how much longer than `elapsed` after the start `press` matters to
    /// the picture, or to that of a key pressed later.
    pub(crate) fn time_left(&self, press: Press, elapsed: Duration) -> Duration {
        let age = elapsed.saturating_sub(press.at);
        self.lasting(press.is_again).saturating_sub(age)
    }

    /// Tells whether `press` still shows `elapsed` after the start, or changes
    /// how another one does.
    #[must_use]
    pub fn shows(&self, press: Press, elapsed: Duration) -> bool {
        match self.kind {
            // What is left then cannot be seen.
            EffectKind::HeatMap => press.heat_left(elapsed) > WHOLE / 64,
            _ => self.kind.follows_keys() && !self.time_left(press, elapsed).is_zero(),
        }
    }
}

/// Marks an option of an effect in `app.txt` that the user picked, though it is
/// the usual one of that effect.
const PICKED: char = '!';

impl fmt::Display for LightEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let usual = Self::default();
        f.write_str(self.kind.as_key())?;
        if self.kind.has_rainbow() || self.wave.is_some() {
            write!(f, " {}", self.shown_wave().as_key())?;
            if self.kind.has_rainbow() && self.wave == Some(self.kind.usual_wave()) {
                write!(f, "{PICKED}")?;
            }
        }
        // Without the ones before it a color would be read as the first.
        let colors = self.shown_colors();
        let picked = self.colors.iter().rposition(Option::is_some);
        let count = picked.map_or(0, |at| at + 1).max(self.color_count());
        let usual_colors = self.kind.usual_colors();
        for at in 0..count {
            write!(f, " {}", colors[at])?;
            if self.colors[at] == Some(usual_colors[at]) {
                write!(f, "{PICKED}")?;
            }
        }
        if self.kind.has_direction() || self.direction != usual.direction {
            write!(f, " {}", self.direction.as_key())?;
        }
        if self.kind.has_speed() || self.speed != usual.speed {
            write!(f, " {}", self.speed.as_key())?;
        }
        Ok(())
    }
}

impl FromStr for LightEffect {
    type Err = ();

    /// Reads the name and then the options in any order; what is left out has
    /// its usual value. A color that the effect has anyway is not one that the
    /// user picked, unless it has a `!` after it.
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
        let usual_colors = effect.kind.usual_colors();
        let mut colors = effect.colors.iter_mut().zip(usual_colors);
        for word in words {
            let (word, is_picked) = match word.strip_suffix(PICKED) {
                Some(word) => (word, true),
                None => (word, false),
            };
            if word.starts_with('#') {
                let read = parse_color(word).ok_or(())?;
                let (color, usual) = colors.next().ok_or(())?;
                *color = (is_picked || read != usual).then_some(read);
            } else if let Some(speed) = Speed::ALL.into_iter().find(|one| one.as_key() == word) {
                effect.speed = speed;
            } else if let Some(wave) = WaveColors::ALL.into_iter().find(|one| one.as_key() == word)
            {
                let is_usual = effect.kind.has_rainbow() && wave == effect.kind.usual_wave();
                effect.wave = (is_picked || !is_usual).then_some(wave);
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
    /// Says where its sparks fly. Another speed moves `at`, but not them.
    seed: u32,
    /// How warm the key was then, for a heat map.
    heat: u32,
    /// Whether the same key was hit just before.
    is_again: bool,
}

impl Press {
    /// Creates the first press of `part`, `at` this time since the start.
    #[must_use]
    pub fn new(part: PartId, at: Duration) -> Self {
        // Any number that differs from press to press.
        let seed = random(part.0.into(), at.subsec_micros());
        Self {
            part,
            at,
            seed,
            heat: WHOLE,
            is_again: false,
        }
    }

    /// Returns how many times `period` has passed since then, in parts of
    /// [`WHOLE`].
    fn age(self, elapsed: Duration, period: Duration) -> u32 {
        periods(elapsed.saturating_sub(self.at), period)
    }

    /// Returns how much of its warmth the key still has.
    fn heat_left(self, elapsed: Duration) -> u32 {
        let age = elapsed.saturating_sub(self.at);
        let halves = age.as_millis() / HALF_COLD.as_millis();
        let left = u32::try_from(halves).ok();
        let left = left.and_then(|halves| self.heat.checked_shr(halves));
        part_of(WHOLE - share_of(age, HALF_COLD) / 2, left.unwrap_or(0))
    }
}

impl fmt::Debug for Press {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Press")
    }
}

/// What the lights of a keyboard show after a key was pressed on its page. It
/// tells what the user types: only the page gets it, only while it is in view
/// in the window with the keyboard focus, and its `Debug` output leaves out the
/// colors.
#[derive(Clone, PartialEq, Eq)]
pub struct LightsPicture {
    /// The keyboard.
    pub device: DeviceKey,
    /// The effect, which may have changed on the page meanwhile.
    pub kind: EffectKind,
    /// The colors as the keyboard got them.
    pub frame: Box<LightFrame>,
}

impl fmt::Debug for LightsPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LightsPicture")
    }
}

impl LightEffect {
    /// Returns how long any press can matter to the pictures at most, also when
    /// it does not show itself.
    pub(crate) fn press_time(&self) -> Duration {
        let longest = self.lasting(true);
        match self.kind {
            // It makes the glow longer of the same key hit just after it.
            EffectKind::KeyGlow => AGAIN + longest,
            _ => longest,
        }
    }
}

/// The time of a picture.
#[derive(Debug, Clone, Copy)]
pub struct Elapsed {
    /// Since the start of the effect.
    pub effect: Duration,
    /// Since the rainbow of the edge started. Another effect or speed does not
    /// change it, so the rainbow never jumps.
    pub edge: Duration,
}

impl From<Duration> for Elapsed {
    /// Both started together.
    fn from(elapsed: Duration) -> Self {
        Self {
            effect: elapsed,
            edge: elapsed,
        }
    }
}

/// Everything an effect is made of, except the time and the pressed keys.
#[derive(Debug, Clone, Copy)]
pub struct Scene<'a> {
    /// The keyboard.
    pub layout: &'a KeyboardLayout,
    /// The effect.
    pub effect: LightEffect,
    /// What the lights that are no keys show.
    pub edge: EdgeLight,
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
    /// Returns what the lights show `elapsed` after the start, without any sound.
    /// `own` has the user's own colors, `presses` the last pressed keys.
    #[must_use]
    pub fn picture(
        &self,
        own: &LightFrame,
        elapsed: impl Into<Elapsed>,
        presses: &[Press],
    ) -> Picture {
        self.picture_with(own, elapsed, presses, &Bars::default())
    }

    /// Returns the same as [`picture`](Self::picture) with the `bars` of the
    /// music.
    #[must_use]
    pub fn picture_with(
        &self,
        own: &LightFrame,
        elapsed: impl Into<Elapsed>,
        presses: &[Press],
        bars: &Bars,
    ) -> Picture {
        let elapsed = elapsed.into();
        let mut picture = if self.effect.kind.follows_sound() {
            self.music_picture(own, bars)
        } else {
            self.effect_picture(own, elapsed.effect, presses)
        };
        if self.edge == EdgeLight::Rainbow {
            let turn = share_of(elapsed.edge, EDGE_TURN);
            for part in self.layout.parts().filter(|part| !self.is_key(part)) {
                let place = self.place_around(part);
                paint(&mut picture.frame, part, rainbow(place + WHOLE - turn));
            }
            let next_in = picture.next_in.unwrap_or(EDGE_FRAME);
            picture.next_in = Some(next_in.min(EDGE_FRAME));
        }
        picture
    }

    /// Returns what the effect shows on all lights that take part in it.
    fn effect_picture(&self, own: &LightFrame, elapsed: Duration, presses: &[Press]) -> Picture {
        let effect = self.effect;
        let [first, second] = effect.shown_colors();
        let turn = share_of(elapsed, effect.period());
        let mut frame = own.clone();
        let mut paint = |part, color| paint(&mut frame, part, color);
        let parts = self.layout.parts().filter(|part| self.takes_part(part));
        let is_moving = match effect.kind {
            // The music follows no clock, see `music_picture`.
            EffectKind::Static | EffectKind::Music => false,
            EffectKind::Gradient => {
                for part in parts {
                    paint(part, blend(first, second, self.place_on_the_way(part)));
                }
                false
            }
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
                    paint(part, blend(own.color(part.id), first, share));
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
            EffectKind::Fire => {
                let size = self.layout.size;
                parts.for_each(|part| {
                    paint(part, fire_at(middle_of(part), size, turn, [first, second]));
                });
                true
            }
            EffectKind::Aurora => {
                let aurora = Aurora::at(turn);
                for part in parts {
                    let light = aurora.light_at(middle_of(part));
                    let color = match effect.shown_wave() {
                        WaveColors::Rainbow => rainbow(light.hue),
                        WaveColors::Two => blend(first, second, light.second),
                    };
                    paint(part, blend(BLACK, color, light.share));
                }
                true
            }
            EffectKind::KeyGlow | EffectKind::Ripple | EffectKind::HeatMap | EffectKind::Sparks => {
                self.paint_keys(&mut frame, own, elapsed, presses)
            }
        };
        Picture {
            frame,
            next_in: is_moving.then(|| effect.frame_time()),
        }
    }

    /// Returns the `bars` of the music over the dimmed `own` colors.
    fn music_picture(&self, own: &LightFrame, bars: &Bars) -> Picture {
        let mut frame = own.clone();
        for (part, share) in self.layout.parts().zip(bars.shares()) {
            if self.takes_part(part) {
                let resting = blend(BLACK, own.color(part.id), RESTING);
                let (across, down) = middle_of(part);
                let (width, height) = self.layout.size;
                let along = fraction(across.into(), width.into());
                let down = fraction(down.into(), height.into()).min(WHOLE);
                let color = self.bar_color(along, WHOLE - down);
                paint(&mut frame, part, blend(resting, color, share));
            }
        }
        Picture {
            frame,
            next_in: bars.are_moving().then(|| self.effect.frame_time()),
        }
    }

    /// Returns the color that the bar of the music so far `along` the keyboard
    /// has so far `up`: from the first color at the bottom to the second at the
    /// top, or one color of the rainbow for each bar.
    fn bar_color(&self, along: u32, up: u32) -> RgbColor {
        let [first, second] = self.effect.shown_colors();
        match self.effect.shown_wave() {
            WaveColors::Rainbow => rainbow(part_of(along, BARS_RAINBOW)),
            WaveColors::Two => blend(first, second, up),
        }
    }

    /// Paints on `frame` what an effect that follows the keys shows over the
    /// user's `own` colors. Tells whether that still changes.
    fn paint_keys(
        &self,
        frame: &mut LightFrame,
        own: &LightFrame,
        elapsed: Duration,
        presses: &[Press],
    ) -> bool {
        let effect = self.effect;
        let [first, second] = effect.shown_colors();
        let mut paint = |part, color| paint(frame, part, color);
        let parts = self.layout.parts().filter(|part| self.takes_part(part));
        let mut is_moving = presses.iter().any(|press| effect.shows(*press, elapsed));
        match effect.kind {
            EffectKind::KeyGlow => {
                for part in parts {
                    let glows = presses
                        .iter()
                        .filter(|press| press.part == part.id && effect.shows(**press, elapsed))
                        .map(|press| {
                            let rest = if press.is_again {
                                effect.glow_rest()
                            } else {
                                0
                            };
                            let age = press.age(elapsed, effect.period());
                            WHOLE.saturating_sub(age.saturating_sub(rest))
                        });
                    if let Some(left) = glows.max() {
                        paint(part, blend(own.color(part.id), first, left));
                    }
                }
            }
            EffectKind::Ripple => {
                let mut rings = self.rings(elapsed, presses);
                is_moving = rings.are_growing();
                for part in parts {
                    let share = rings.share_at(middle_of(part));
                    is_moving |= share > 0;
                    paint(part, blend(own.color(part.id), first, share));
                }
            }
            EffectKind::HeatMap => {
                for part in parts {
                    let press = presses
                        .iter()
                        .find(|press| press.part == part.id && effect.shows(**press, elapsed));
                    let heat = press.map_or(0, |press| press.heat_left(elapsed));
                    let more =
                        fraction(heat.saturating_sub(WHOLE).into(), (HOTTEST - WHOLE).into());
                    let color = blend(first, second, more);
                    paint(part, blend(own.color(part.id), color, heat));
                }
            }
            EffectKind::Sparks => {
                let bursts = self.bursts(elapsed, presses);
                for part in parts {
                    let sparks = bursts.iter().map(|burst| burst.spark_at(middle_of(part)));
                    // The brightest one counts.
                    let (share, flown) = sparks.max().unwrap_or_default();
                    // White-hot at the key, so to say.
                    let color = blend(first, second, soften((2 * flown).min(WHOLE)));
                    paint(part, blend(own.color(part.id), color, share));
                }
            }
            _ => {}
        }
        is_moving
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
            EffectKind::Music => {
                // One bar that lies on its side, with a soft end.
                let color = |(step, part): (u32, &&KeyboardPart)| {
                    let along = fraction((2 * step + 1).into(), (2 * count).into());
                    let left = SAMPLE_OF_MUSIC.saturating_sub(along);
                    let share = (left * count / 2).min(WHOLE);
                    let resting = blend(BLACK, own.color(part.id), RESTING);
                    blend(resting, self.bar_color(along, along), share)
                };
                (0..count).zip(&keys).map(color).collect()
            }
            _ => {
                // A quarter of the way the line is in the middle and a ring is
                // still bright.
                let time = period + period / 4;
                let mut presses = Vec::new();
                let mut press_at = |place: usize, age| {
                    if let Some(part) = keys.get(place) {
                        let at = time.saturating_sub(age);
                        self.effect.press(&mut presses, part.id, at);
                    }
                };
                let quarter = keys.len() / 4;
                match self.effect.kind {
                    EffectKind::KeyGlow => {
                        // Three keys, one after the other.
                        let ages = [period / 2, Duration::ZERO, period / 4];
                        for (place, age) in (1..).zip(ages) {
                            press_at(quarter * place, age);
                        }
                    }
                    EffectKind::HeatMap => {
                        // As often as somebody types who prefers some keys.
                        for place in 0..keys.len() {
                            for _ in 0..[0, 1, 6, 3, 0, 2, 1][place % 7] {
                                press_at(place, Duration::ZERO);
                            }
                        }
                    }
                    _ => press_at(quarter * 2, period / 4),
                }
                let mut own = own.clone();
                if self.effect.kind.starts_from_own_colors() {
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
        self.edge == EdgeLight::LikeKeys || self.is_key(part)
    }

    /// Tells whether `part` is a key. The wheel belongs to its ring.
    fn is_key(&self, part: &KeyboardPart) -> bool {
        matches!(part.kind, PartKind::Key | PartKind::Fixed)
            && self.layout.wheel_button != Some(part.id)
    }

    /// Returns where on the way around the keyboard `part` is: clockwise from
    /// the lower left corner, the whole way is [`WHOLE`]. A part inside counts
    /// as on the nearest side.
    fn place_around(&self, part: &KeyboardPart) -> u32 {
        let (across, down) = middle_of(part);
        let (width, height) = self.layout.size;
        let (width, height) = (u32::from(width), u32::from(height));
        let (from_right, from_below) = (width.abs_diff(across), height.abs_diff(down));
        let nearest = across.min(from_right).min(down);
        let way = if down == nearest {
            height + across
        } else if across == nearest {
            from_below
        } else {
            height + width + down
        };
        fraction(way.into(), (2 * (width + height)).into())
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
        let [first, second] = self.effect.shown_colors();
        match self.effect.shown_wave() {
            WaveColors::Rainbow => rainbow(angle),
            WaveColors::Two => blend(first, second, swing(angle)),
        }
    }

    /// Returns the presses that still show, each with the middle of its key and
    /// its [age](Press::age).
    fn shown_presses<'a>(
        &'a self,
        elapsed: Duration,
        presses: &'a [Press],
    ) -> impl Iterator<Item = (&'a Press, (u32, u32), u32)> {
        let shown = presses
            .iter()
            .filter(move |press| self.effect.shows(**press, elapsed));
        shown.filter_map(move |press| {
            let part = self.layout.parts().find(|part| part.id == press.part)?;
            let age = press.age(elapsed, self.effect.period());
            Some((press, middle_of(part), age))
        })
    }

    /// Returns the rings of the pressed keys that still matter.
    fn rings(&self, elapsed: Duration, presses: &[Press]) -> Rings {
        let shown = self.shown_presses(elapsed, presses);
        let now = micros(elapsed);
        let rings = shown.map(|(press, middle, age)| Ring {
            middle,
            age: now.saturating_sub(micros(press.at)),
            radius: part_of(age, RING_REACH),
            strength: WHOLE.saturating_sub(age),
        });
        Rings {
            shown: rings.collect(),
            period: micros(self.effect.period()),
            passed: Vec::new(),
        }
    }

    /// Returns the sparks of the pressed keys that still show.
    fn bursts(&self, elapsed: Duration, presses: &[Press]) -> Vec<Burst> {
        let shown = self.shown_presses(elapsed, presses);
        shown
            .map(|(press, middle, age)| Burst::new(middle, press.seed, age))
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
    fn one_color(&self, round: Round) -> RgbColor {
        let [first, second] = self.effect.shown_colors();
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
    /// The time since the key was pressed, in microseconds.
    age: u64,
    radius: u32,
    /// How much of its color is left; nothing when it has its full size.
    strength: u32,
}

/// A ring that has passed the place looked at. The one that came last is the
/// least.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Passed {
    /// The time since then, in microseconds. The radius is rounded for each
    /// picture; the time between two rings must not be, or a wake would come and
    /// go.
    since: u64,
    /// How far from its key that was.
    distance: u32,
    /// How much further the ring is now.
    further: u32,
}

/// All rings at one moment. As they tell where the user types, it has no `Debug`
/// output.
struct Rings {
    shown: Vec<Ring>,
    /// How long a ring needs to its full size, in microseconds.
    period: u64,
    /// Those that have passed the place looked at. It is kept between two places
    /// because each needs one.
    passed: Vec<Passed>,
}

impl Rings {
    /// Tells whether one still grows.
    fn are_growing(&self) -> bool {
        self.shown.iter().any(|ring| ring.strength > 0)
    }

    /// Returns how much of the color of the rings is at `place`. The strongest
    /// one counts, so rings do not add up.
    fn share_at(&mut self, place: (u32, u32)) -> u32 {
        let square = |length: u32| u64::from(length) * u64::from(length);
        let mut share = 0;
        self.passed.clear();
        for ring in &self.shown {
            let across = square(place.0.abs_diff(ring.middle.0));
            let distance = across + square(place.1.abs_diff(ring.middle.1));
            // Most places are far away and need no root.
            if distance >= square((ring.radius + RING_WIDTH).min(RING_REACH + RING_WIDTH)) {
                continue;
            }
            let distance = u32::try_from(distance.isqrt()).unwrap_or(u32::MAX);
            let near = nearness(distance.abs_diff(ring.radius), RING_WIDTH);
            share = share.max(part_of(near, ring.strength));
            let way = u64::from(distance) * self.period / u64::from(RING_REACH);
            if let Some(since) = ring.age.checked_sub(way) {
                self.passed.push(Passed {
                    since,
                    distance,
                    further: ring.radius.saturating_sub(distance),
                });
            }
        }
        self.passed.sort_unstable();
        share.max(self.wake())
    }

    /// Returns the rings that leave a wake at the place looked at: those that
    /// came soon after others, until it has faded.
    fn waking(&self) -> impl Iterator<Item = &Passed> {
        let lately = micros(LATELY);
        let pairs = self.passed.iter().zip(self.passed.iter().skip(BEFORE));
        pairs
            .take_while(|(ring, _)| ring.further < WAKE_REST + WAKE_FADE)
            .filter(move |(ring, before)| before.since - ring.since < lately)
            .map(|(ring, _)| ring)
    }

    /// Returns how much of the color stays where the rings have
    /// [passed](Self::passed): one that came soon after others leaves a wake,
    /// else the light would go dark and bright again with each of them.
    fn wake(&self) -> u32 {
        let wakes = self.waking().map(|ring| {
            let left = nearness(ring.further.saturating_sub(WAKE_REST), WAKE_FADE);
            let strength = nearness(ring.distance, RING_REACH);
            part_of(part_of(strength, WAKE), left)
        });
        wakes.max().unwrap_or(0)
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

/// Gives all lights of `part` on `frame` this color.
fn paint(frame: &mut LightFrame, part: &KeyboardPart, color: RgbColor) {
    for light in 0..part.lights {
        frame.set(PartId(part.id.0.saturating_add(light)), color);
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

/// Returns how many times `period` is in `time`, in parts of [`WHOLE`].
fn periods(time: Duration, period: Duration) -> u32 {
    let millis = |time: Duration| u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
    fraction(millis(time), millis(period))
}

/// Returns `time` in microseconds.
fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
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
    soften(WHOLE - (2 * turn).abs_diff(WHOLE).min(WHOLE))
}

/// Returns `share` with a soft start and a soft end.
fn soften(share: u32) -> u32 {
    // 3 share² - 2 share³
    part_of(part_of(share, share), 3 * WHOLE - 2 * share)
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
            edge: EdgeLight::LikeKeys,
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
                    for wave in WaveColors::ALL.map(Some) {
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
        Press::new(part, Duration::from_millis(millis))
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
                edge: EdgeLight::LikeKeys,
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
    fn key_hit_again_soon_rests_before_it_fades() {
        let typed = |effect: LightEffect, keys: &[(PartId, u64)]| {
            let mut presses = Vec::new();
            for &(part, at) in keys {
                effect.press(&mut presses, part, Duration::from_millis(at));
            }
            presses
        };
        let glow = effect("glow #ff0000 2");
        let twice = typed(glow, &[(A, 1000), (A, 1250)]);
        let color_at = |millis| picture_of(glow, millis, &twice).frame.color(A);
        let once = picture_of(glow, 1400, &twice[..1]).frame.color(A);
        assert_eq!(once.g, 50, "{once}");
        assert_eq!(color_at(1650), RED);
        assert_eq!(color_at(2050).g, 50);

        // The third ring leaves some of its color behind.
        let ripple = effect("ripple #ff0000 2");
        let often = typed(ripple, &[(A, 1000), (A, 1250), (A, 1500)]);
        assert_eq!(picture_of(ripple, 2000, &often).frame.color(A).g, 25);

        for (effect, presses, end) in [(glow, twice, 2450), (ripple, often, 3740)] {
            assert!(picture_of(effect, end - 10, &presses).next_in.is_some());
            let picture = picture_of(effect, end, &presses);
            assert_eq!(picture.frame, LightFrame::filled(OWN));
            assert_eq!(picture.next_in, None);
        }
    }

    #[test]
    fn rings_of_slow_typing_leave_no_wake() {
        let ripple = effect("ripple #ff0000 3");
        let presses = [press(A, 1000), press(L, 2000), press(A, 3000)];
        for millis in (1000..4000).step_by(50) {
            let at = Duration::from_millis(millis);
            let mut typed = presses.to_vec();
            typed.retain(|press| press.at <= at);
            // One is over before the next one starts.
            let mut last = typed.clone();
            last.retain(|press| at < press.at + ripple.period());
            assert!(last.len() <= 1);
            let expected = picture_of(ripple, millis, &last).frame;
            let frame = picture_of(ripple, millis, &typed).frame;
            assert!(frame == expected, "{millis}");
        }
    }

    #[test]
    fn no_press_matters_longer_than_the_press_time() {
        for kind in EffectKind::ALL {
            for speed in Speed::ALL {
                let effect = LightEffect {
                    kind,
                    speed,
                    ..LightEffect::default()
                };
                // Hit so often that the key is as warm as can be.
                let mut presses = Vec::new();
                let mut at = Duration::ZERO;
                for count in 1..=20 {
                    at += Duration::from_millis(100);
                    effect.press(&mut presses, A, at);
                    let over = at + effect.press_time();
                    let is_kept = presses.iter().any(|&press| effect.shows(press, over));
                    assert!(!is_kept, "{effect}, {count} presses");
                }

                // The first one makes a glow longer that starts just after it.
                if kind == EffectKind::KeyGlow {
                    let mut presses = Vec::new();
                    effect.press(&mut presses, A, Duration::ZERO);
                    let soon = AGAIN.saturating_sub(Duration::from_millis(1));
                    effect.press(&mut presses, A, soon);
                    let is_kept = |press: &Press| effect.shows(*press, effect.press_time());
                    assert!(!presses.iter().any(is_kept), "{effect}");
                }
            }
        }
    }

    /// Else the wake would come and go from picture to picture. That a press is
    /// forgotten must not change it either.
    #[test]
    fn ring_leaves_its_wake_for_all_its_time_or_not_at_all() {
        for speed in Speed::ALL {
            let ripple = LightEffect {
                speed,
                ..effect("ripple")
            };
            let scene = Scene {
                layout: &LAYOUT,
                effect: ripple,
                edge: EdgeLight::LikeKeys,
            };
            // F twice a second, and keys all over the keyboard.
            let one = (0..12).map(|number| (PartId(9), number * 499_700));
            let many = (0..24_u8).map(|number| {
                let at = u64::from(number) * 310_000 + u64::from(random(number.into(), 0) % 90_000);
                (PartId(4 + number * 7 % 50), at)
            });
            for typed in [one.collect::<Vec<_>>(), many.collect()] {
                let mut decided = std::collections::BTreeMap::new();
                for now in (0..9_000_000).step_by(17_300) {
                    let elapsed = Duration::from_micros(now);
                    let presses = typed
                        .iter()
                        .map(|&(part, at)| (part, Duration::from_micros(at)));
                    let presses: Vec<_> = presses
                        .filter(|(_, at)| *at <= elapsed)
                        .map(|(part, at)| Press::new(part, at))
                        .collect();
                    let mut rings = scene.rings(elapsed, &presses);
                    for part in LAYOUT.parts() {
                        rings.share_at(middle_of(part));
                        let waking: Vec<u64> = rings.waking().map(|ring| ring.since).collect();
                        let has_wake = |ring: &&Passed| ring.further < WAKE_REST + WAKE_FADE;
                        for ring in rings.passed.iter().take_while(has_wake) {
                            let is_waking = waking.contains(&ring.since);
                            let came = now - ring.since;
                            let before = decided.insert((part.id.0, came), is_waking);

                            let is_same = before.is_none_or(|before| before == is_waking);
                            assert!(is_same, "{ripple}, {now}: {} at {came}", part.id.0);
                        }
                    }
                }
                assert!(decided.values().any(|&is_waking| is_waking), "{ripple}");
            }
        }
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
            edge: EdgeLight::LikeKeys,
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
                    edge: EdgeLight::LikeKeys,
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
        assert_eq!(now, millis(2 * 5000 + 1250));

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
                let mut presses = Vec::new();
                for at in [99_400, 99_600, 99_800] {
                    before.press(&mut presses, A, Duration::from_millis(at));
                }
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
        for text in ["rain 2", "sweep 2", "twinkle 2", "fire 2", "aurora 2"] {
            for edge in EdgeLight::ALL {
                let scene = Scene {
                    layout: &LAYOUT,
                    effect: effect(text),
                    edge,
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
                    assert_eq!(changes(part), edge != EdgeLight::Own, "{text}");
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
            "gradient",
            "heat",
            "sparks 2",
        ] {
            let mut scene = Scene {
                layout: &LAYOUT,
                effect: effect(text),
                edge: EdgeLight::Own,
            };
            let mut presses = vec![press(A, 2000)];
            presses.extend(NO_KEYS.map(|part| press(part, 2000)));
            let own = LightFrame::filled(OWN);
            let at = Duration::from_millis(2100);

            let keys_only = scene.picture(&own, at, &presses).frame;
            scene.edge = EdgeLight::LikeKeys;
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
    fn rainbow_runs_around_the_edge_whatever_the_keys_do() {
        for text in ["static", "gradient", "breathing 1", "heat", "sparks 3"] {
            let mut scene = Scene {
                layout: &LAYOUT,
                effect: effect(text),
                edge: EdgeLight::Own,
            };
            let own = LightFrame::filled(OWN);
            let at = |scene: Scene<'_>, effect, edge| {
                let elapsed = Elapsed {
                    effect: Duration::from_millis(effect),
                    edge: Duration::from_millis(edge),
                };
                scene.picture(&own, elapsed, &[])
            };
            let without = at(scene, 700, 0);
            scene.edge = EdgeLight::Rainbow;
            let start = at(scene, 700, 0);

            for part in LAYOUT.parts().filter(|part| scene.is_key(part)) {
                let color = without.frame.color(part.id);
                assert_eq!(start.frame.color(part.id), color, "{text}");
            }
            assert!(
                start.next_in.is_some_and(|time| time <= EDGE_FRAME),
                "{text}"
            );
            assert!(start.next_in >= Some(Duration::from_millis(50)), "{text}");
            // Side by side the colors are close, also around the corners.
            let around: Vec<u8> = (160..=170)
                .rev()
                .chain(138..=159)
                .chain(171..=181)
                .collect();
            for pair in around.windows(2) {
                let colors = [pair[0], pair[1]].map(|id| start.frame.color(PartId(id)));
                let step = difference(colors[0], colors[1]);
                assert!((5..70).contains(&step), "{pair:?}: {colors:?}");
            }
            // The color of a light comes to the next one, whatever the effect does.
            let place = |id| {
                let part = LAYOUT.parts().find(|part| part.id == PartId(id)).unwrap();
                u64::from(scene.place_around(part))
            };
            let millis = (place(150) - place(140)) * 12_000 / u64::from(WHOLE);
            let later = at(scene, 5000, millis).frame.color(PartId(150));
            assert!(
                difference(start.frame.color(PartId(140)), later) <= 2,
                "{text}"
            );
            // The wheel and its ring have one color together.
            assert_eq!(
                start.frame.color(PartId(137)),
                start.frame.color(PartId(182))
            );
            assert_eq!(
                start.frame.color(PartId(182)),
                start.frame.color(PartId(189))
            );
        }
    }

    #[test]
    fn no_effect_needs_more_than_20_frames_a_second() {
        for effect in all_effects() {
            let picture = picture_of(effect, 100, &[press(A, 50)]);

            // The music waits for a sound.
            let is_moving = !effect.kind.is_still() && !effect.kind.follows_sound();
            assert_eq!(picture.next_in.is_some(), is_moving, "{effect}");
            let time = picture.next_in.unwrap_or(Duration::MAX);
            assert!(time >= Duration::from_millis(50), "{effect}: {time:?}");
            let is_calm = matches!(
                effect.kind,
                EffectKind::Breathing
                    | EffectKind::ColorCycle
                    | EffectKind::Twinkle
                    | EffectKind::Aurora
                    | EffectKind::HeatMap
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
            edge: EdgeLight::LikeKeys,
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
            (effect.kind.has_direction() || effect.direction == Direction::Right)
                && (effect.kind.has_rainbow() || effect.wave == Some(WaveColors::Rainbow))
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
                colors: [Some(white); 2],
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
        let blue = Some(RgbColor::new(0, 0, 255));
        for effect in all_effects() {
            let usual = effect.kind.usual_colors().map(Some);
            for colors in [
                [None; 2],
                [Some(BLACK), blue],
                [blue, None],
                [None, blue],
                usual,
                [usual[0], None],
                [None, usual[1]],
            ] {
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
            "fire #ff6600 #ffcc00 2",
            "aurora two #00cc44 #9933ff 2",
            "aurora rainbow 1",
            "gradient #9933ff #ff6600 right",
            "heat #ffcc00 #ff0000",
            "sparks #ffffff #9933ff 3",
            "music two #00cc44 #ffcc00",
            "music rainbow",
        ] {
            assert_eq!(effect(text).to_string(), text);
        }
    }

    #[test]
    fn each_effect_has_its_own_colors_until_the_user_picks_some() {
        let as_kind = |kind, before: LightEffect| LightEffect { kind, ..before };
        let wave = effect("wave two 2");

        // Another effect and back changes nothing, whatever was chosen.
        let green = LightEffect {
            colors: [Some(GREEN), None],
            wave: Some(WaveColors::Two),
            ..wave
        };
        for kind in EffectKind::ALL {
            let there = as_kind(kind, green);
            assert_eq!(there.shown_colors()[0], GREEN);
            assert_eq!(as_kind(EffectKind::Wave, there), green);
        }
        let fire = as_kind(EffectKind::Fire, wave);
        assert_eq!(fire.shown_colors(), [ORANGE, YELLOW]);
        assert_eq!(fire.to_string(), "fire two #ff6600 #ffcc00 2");
        let aurora = as_kind(EffectKind::Aurora, LightEffect::default());
        assert_eq!(aurora.shown_wave(), WaveColors::Two);
        let wave = as_kind(EffectKind::Wave, aurora);
        assert_eq!(wave.shown_wave(), WaveColors::Rainbow);
    }

    #[test]
    fn picked_options_are_there_after_a_restart_with_another_effect() {
        let green = Some(GREEN);
        let picked = LightEffect {
            wave: Some(WaveColors::Two),
            colors: [green, None],
            ..effect("wave 2")
        };
        // An aurora is green and has two colors anyway.
        let aurora = LightEffect {
            kind: EffectKind::Aurora,
            ..picked
        };
        assert_eq!(aurora.to_string(), "aurora two! #00cc44! #9933ff 2");

        let read = effect(&aurora.to_string());

        let wave = LightEffect {
            kind: EffectKind::Wave,
            ..read
        };
        assert_eq!(wave, picked);
        // Files from before have no such marks.
        let old = effect("aurora two #00cc44 #9933ff 2");
        assert_eq!((old.wave, old.colors), (None, [None; 2]));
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
                edge: EdgeLight::Own,
            };
            scene.sample(&own)
        });

        for (at, sample) in samples.iter().enumerate() {
            assert!(sample.len() > 10);
            assert!(!samples[..at].contains(sample), "{:?}", EffectKind::ALL[at]);
        }
    }
}
