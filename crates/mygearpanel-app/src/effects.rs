//! Moving lighting effects of a keyboard that MyGearPanel controls.
//!
//! Pure rules: a [`Scene`] and the time since its start give the colors of
//! every light and when the next ones are due. There is no clock here, so a
//! late turn of the worker skips frames instead of catching up. The places come
//! from the [`KeyboardLayout`], so every keyboard with a drawing works.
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

const BLACK: RgbColor = RgbColor::new(0, 0, 0);

/// Colors of a wave of two colors; the first one is also that of the glow.
/// They differ from the color a keyboard has until the user picks one.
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
}

impl EffectKind {
    /// Every effect in the order of the page.
    pub const ALL: [Self; 5] = [
        Self::Static,
        Self::Breathing,
        Self::ColorCycle,
        Self::Wave,
        Self::KeyGlow,
    ];

    const fn as_key(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Breathing => "breathing",
            Self::ColorCycle => "cycle",
            Self::Wave => "wave",
            Self::KeyGlow => "glow",
        }
    }

    /// Tells whether the effect needs to know which keys are pressed.
    #[must_use]
    pub const fn follows_keys(self) -> bool {
        matches!(self, Self::KeyGlow)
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

/// Which colors a wave has.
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
    /// Which colors a wave has.
    pub wave: WaveColors,
    /// The colors of a wave of two; the first one is that of the glow.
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
            (EffectKind::Wave, WaveColors::Two) => 2,
            (EffectKind::KeyGlow, _) => 1,
            _ => 0,
        }
    }

    /// Returns how long the effect takes to come back to its start, or a
    /// pressed key to fade.
    ///
    /// No strobe: the whole keyboard never gets darker and brighter, or
    /// changes its color, more than once a second.
    const fn period(&self) -> Duration {
        match self.kind {
            EffectKind::Static => Duration::ZERO,
            EffectKind::Breathing => self.speed.pick(8000, 5000, 3000),
            EffectKind::ColorCycle => self.speed.pick(40_000, 20_000, 10_000),
            EffectKind::Wave => self.speed.pick(10_000, 6000, 3000),
            EffectKind::KeyGlow => self.speed.pick(1500, 800, 400),
        }
    }

    /// Returns the time between two frames: no more of them than the eye
    /// needs, because each one is a request to the keyboard.
    const fn frame_time(&self) -> Duration {
        match self.kind {
            EffectKind::Static => Duration::MAX,
            EffectKind::Breathing | EffectKind::ColorCycle => self.speed.pick(200, 150, 100),
            EffectKind::Wave => self.speed.pick(100, 70, 50),
            EffectKind::KeyGlow => self.speed.pick(70, 50, 50),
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
        if is_wave || self.wave != usual.wave {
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
                    let angle = (at + WHOLE - turn) % WHOLE;
                    let color = match effect.wave {
                        WaveColors::Rainbow => rainbow(angle),
                        WaveColors::Two => blend(effect.colors[0], effect.colors[1], swing(angle)),
                    };
                    paint(part, color);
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
        };
        Picture {
            frame,
            next_in: is_moving.then(|| effect.frame_time()),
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
        let place = part.place;
        let across = (place.x, place.width, width);
        let down = (place.y, place.height, height);
        let (start, size, length) = match self.effect.direction {
            Direction::Right | Direction::Left => across,
            Direction::Up | Direction::Down => down,
        };
        let middle = u32::from(start) + u32::from(size) / 2;
        let share = fraction(middle.into(), length.into()).min(WHOLE);
        match self.effect.direction {
            Direction::Right | Direction::Down => share,
            Direction::Left | Direction::Up => WHOLE - share,
        }
    }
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
    fn effects_leave_the_lights_that_are_no_keys_alone_unless_told() {
        for text in ["breathing 2", "cycle 2", "wave rainbow right 2", "glow 2"] {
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
            let is_calm = matches!(effect.kind, EffectKind::Breathing | EffectKind::ColorCycle);
            assert!(!is_calm || time >= Duration::from_millis(100), "{effect}");
        }
    }

    /// The whole keyboard must not flash: neither its light nor one of its
    /// colors goes up and down more than once a second.
    #[test]
    fn no_effect_is_a_strobe() {
        const SECONDS: u64 = 30;
        for effect in all_effects() {
            let mut turns = [0_u64; 4];
            let mut last = [None::<(i64, bool)>; 4];
            for millis in (0..SECONDS * 1000).step_by(50) {
                let frame = picture_of(effect, millis, &[]).frame;
                let mut sums = [0_i64; 4];
                for part in LAYOUT.parts() {
                    let color = frame.color(part.id);
                    let channels = [color.r, color.g, color.b].map(i64::from);
                    for (sum, channel) in sums[1..].iter_mut().zip(channels) {
                        *sum += channel;
                    }
                }
                sums[0] = sums[1..].iter().sum::<i64>() / 3;
                let count = i64::try_from(LAYOUT.parts().count()).unwrap();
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
            // Up and down are two turns.
            assert!(
                turns.iter().all(|&turns| turns <= 2 * SECONDS),
                "{effect}: {turns:?}"
            );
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
        ] {
            assert_eq!(effect(text).to_string(), text);
        }
    }

    #[test]
    fn effect_text_with_something_unknown_is_not_read() {
        for text in [
            "",
            "rain 2",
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
}
