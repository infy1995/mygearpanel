//! Settings that can be applied to a device, with validated value types.
//!
//! Values are checked once, when they are created ("parse, don't validate").
//! A [`Dpi`] that exists is always in range, so drivers never re-check it.

use std::fmt;
use std::str::FromStr;

use crate::{DpiRange, Error, HeadsetSetting, HeadsetSettingKind, Result, StoredLight};

/// Mouse sensitivity in dots per inch, guaranteed to be within
/// [`Dpi::MIN`]..=[`Dpi::MAX`].
///
/// Individual devices may support a narrower range; their drivers reject
/// values they cannot use.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::Dpi;
///
/// assert_eq!(Dpi::new(800)?.get(), 800);
/// assert!(Dpi::new(10).is_err());
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dpi(u32);

impl Dpi {
    /// The lowest DPI accepted.
    pub const MIN: u32 = 50;
    /// The highest DPI accepted.
    pub const MAX: u32 = 50_000;

    /// Creates a DPI value.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if `value` is outside
    /// [`Dpi::MIN`]..=[`Dpi::MAX`].
    pub fn new(value: u32) -> Result<Self> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(Error::InvalidValue {
                setting: SettingKind::Dpi,
                reason: format!("{value} is outside {}..={}", Self::MIN, Self::MAX),
            })
        }
    }

    /// Returns the DPI as a plain number.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Dpi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} DPI", self.0)
    }
}

/// The sensitivities a user steps between, X and Y of each, rising by X and then by Y, and the
/// one in use.
///
/// As text, in the settings file, the one in use is in brackets, and Y is there only where it
/// differs.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::DpiLevels;
///
/// let levels: DpiLevels = "400 [800] 1600,1700".parse()?;
/// assert_eq!(levels.in_use().0.get(), 800);
/// assert_eq!(levels.choose(2).to_string(), "400 800 [1600,1700]");
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiLevels {
    /// The places from `count` on are [`DpiLevels::UNUSED`], so that equal levels are equal.
    levels: [(Dpi, Dpi); Self::MAX],
    count: usize,
    used: usize,
}

impl DpiLevels {
    /// The highest number of levels.
    pub const MAX: usize = 5;
    /// What is in a place without a level.
    const UNUSED: (Dpi, Dpi) = (Dpi(Dpi::MIN), Dpi(Dpi::MIN));
    /// A new level is a multiple of this, as far as the mouse takes it.
    const ROUNDED_TO: u32 = 50;

    /// Creates the levels from X and Y of each, in any order; number `used` of them is the one
    /// in use.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if there are more than [`DpiLevels::MAX`] levels or
    /// `used` is none of them.
    pub fn new(levels: &[(Dpi, Dpi)], used: usize) -> Result<Self> {
        let count = levels.len();
        if count > Self::MAX || used >= count {
            return Err(Self::invalid(format!(
                "level {used} of {count} cannot be in use, with at most {} levels",
                Self::MAX
            )));
        }
        let mut all = [Self::UNUSED; Self::MAX];
        all[..count].copy_from_slice(levels);
        Ok(Self::sorted(all, count, used))
    }

    /// Returns X and Y of every level, the lowest first.
    #[must_use]
    pub fn levels(&self) -> &[(Dpi, Dpi)] {
        &self.levels[..self.count]
    }

    /// Returns the number of the level in use, counted from 0.
    #[must_use]
    pub const fn used(&self) -> usize {
        self.used
    }

    /// Returns X and Y of the level in use.
    #[must_use]
    pub const fn in_use(&self) -> (Dpi, Dpi) {
        self.levels[self.used]
    }

    /// Returns the levels with number `index` in use; unchanged if there is none.
    #[must_use]
    pub const fn choose(mut self, index: usize) -> Self {
        if index < self.count {
            self.used = index;
        }
        self
    }

    /// Returns the levels with `x` and `y` for the one in use, which moves to its new place.
    #[must_use]
    pub fn change(mut self, x: Dpi, y: Dpi) -> Self {
        self.levels[self.used] = (x, y);
        Self::sorted(self.levels, self.count, self.used)
    }

    /// Returns the levels with a new one in use: in the middle between the one in use and the
    /// next higher one, or twice the highest. `None` if there are [`DpiLevels::MAX`] levels or
    /// `range` has no value free there.
    #[must_use]
    #[expect(clippy::should_implement_trait, reason = "no sum of two values")]
    pub fn add(mut self, range: &DpiRange) -> Option<Self> {
        if self.count == Self::MAX {
            return None;
        }
        let low = self.in_use().0;
        let high = self.levels().iter().map(|&(x, _)| x).find(|&x| x > low);
        let wanted = high.map_or(low.get() * 2, |high| u32::midpoint(low.get(), high.get()));
        let rounded = (wanted + Self::ROUNDED_TO / 2) / Self::ROUNDED_TO * Self::ROUNDED_TO;
        // Close levels may have only a finer value free between them, and with large steps the
        // nearest value may be the one in use.
        let free = [
            range.nearest(rounded),
            range.nearest(wanted),
            range.next(low)?,
        ];
        let dpi = free
            .into_iter()
            .find(|&dpi| dpi > low && high.is_none_or(|high| dpi < high))?;
        self.levels[self.count] = (dpi, dpi);
        Some(Self::sorted(self.levels, self.count + 1, self.count))
    }

    /// Returns the levels without the one in use; the next lower one is used then, or the next
    /// higher one. `None` if it is the last one.
    #[must_use]
    pub fn remove(mut self) -> Option<Self> {
        if self.count == 1 {
            return None;
        }
        self.levels
            .copy_within(self.used + 1..self.count, self.used);
        self.count -= 1;
        self.levels[self.count] = Self::UNUSED;
        self.used = self.used.saturating_sub(1);
        Some(self)
    }

    /// Sorts the first `count` of `levels`; number `used` stays in use at its new place.
    fn sorted(mut levels: [(Dpi, Dpi); Self::MAX], count: usize, used: usize) -> Self {
        let filled = &mut levels[..count];
        let places = filled.iter().zip(0..);
        let in_use = (&filled[used], used);
        let lower = places.filter(|&place| place < in_use).count();
        filled.sort_unstable();
        Self {
            levels,
            count,
            used: lower,
        }
    }

    fn invalid(reason: String) -> Error {
        Error::InvalidValue {
            setting: SettingKind::DpiLevels,
            reason,
        }
    }
}

impl fmt::Display for DpiLevels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, &(x, y)) in self.levels().iter().enumerate() {
            let space = if index == 0 { "" } else { " " };
            let (open, close) = if index == self.used {
                ("[", "]")
            } else {
                ("", "")
            };
            write!(f, "{space}{open}{}", x.get())?;
            if x != y {
                write!(f, ",{}", y.get())?;
            }
            f.write_str(close)?;
        }
        Ok(())
    }
}

impl FromStr for DpiLevels {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let invalid = || Self::invalid(format!("{text:?} is not like 400 [800] 1600,1700"));
        let dpi = |text: &str| Dpi::new(text.parse().ok()?).ok();
        let mut levels = Vec::new();
        let mut used = None;
        for part in text.split_whitespace() {
            let marked = part
                .strip_prefix('[')
                .and_then(|part| part.strip_suffix(']'));
            if marked.is_some() && used.replace(levels.len()).is_some() {
                return Err(invalid());
            }
            let part = marked.unwrap_or(part);
            let (x, y) = part.split_once(',').unwrap_or((part, part));
            levels.push(dpi(x).zip(dpi(y)).ok_or_else(invalid)?);
        }
        Self::new(&levels, used.ok_or_else(invalid)?)
    }
}

/// How often a device reports to the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PollingRate {
    /// 125 Hz (8 ms).
    Hz125,
    /// 250 Hz (4 ms).
    Hz250,
    /// 500 Hz (2 ms).
    Hz500,
    /// 1000 Hz (1 ms).
    Hz1000,
    /// 2000 Hz (0.5 ms).
    Hz2000,
    /// 4000 Hz (0.25 ms).
    Hz4000,
    /// 8000 Hz (0.125 ms).
    Hz8000,
}

impl PollingRate {
    /// Every polling rate, from slowest to fastest.
    pub const ALL: [Self; 7] = [
        Self::Hz125,
        Self::Hz250,
        Self::Hz500,
        Self::Hz1000,
        Self::Hz2000,
        Self::Hz4000,
        Self::Hz8000,
    ];

    /// Parses a rate given in hertz.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if `hz` is not one of the supported rates.
    pub fn from_hz(hz: u32) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|rate| rate.as_hz() == hz)
            .ok_or_else(|| Error::InvalidValue {
                setting: SettingKind::PollingRate,
                reason: format!("{hz} Hz is not a supported rate"),
            })
    }

    /// Returns the rate in hertz.
    #[must_use]
    pub const fn as_hz(self) -> u32 {
        match self {
            Self::Hz125 => 125,
            Self::Hz250 => 250,
            Self::Hz500 => 500,
            Self::Hz1000 => 1000,
            Self::Hz2000 => 2000,
            Self::Hz4000 => 4000,
            Self::Hz8000 => 8000,
        }
    }
}

impl fmt::Display for PollingRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} Hz", self.as_hz())
    }
}

/// How far a mouse can be lifted off the surface before it stops tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LiftOff {
    /// Stops tracking soonest.
    Low,
    /// The middle distance.
    Medium,
    /// Keeps tracking the longest.
    High,
}

impl fmt::Display for LiftOff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        };
        f.write_str(name)
    }
}

impl FromStr for LiftOff {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        match text {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            other => Err(Error::InvalidValue {
                setting: SettingKind::LiftOff,
                reason: format!("{other:?} is not low, medium or high"),
            }),
        }
    }
}

/// How a mouse adapts to the surface it moves on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceMode {
    /// The mouse decides itself.
    Auto,
    /// For mouse pads made for games.
    Gaming,
    /// For every other surface.
    Standard,
}

impl fmt::Display for SurfaceMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Auto => "auto",
            Self::Gaming => "gaming",
            Self::Standard => "standard",
        };
        f.write_str(name)
    }
}

impl FromStr for SurfaceMode {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        match text {
            "auto" => Ok(Self::Auto),
            "gaming" => Ok(Self::Gaming),
            "standard" => Ok(Self::Standard),
            other => Err(Error::InvalidValue {
                setting: SettingKind::Surface,
                reason: format!("{other:?} is not auto, gaming or standard"),
            }),
        }
    }
}

/// How the main buttons of a mouse notice a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwitchMode {
    /// With the mechanical and the optical part of the switch.
    Hybrid,
    /// With the optical part alone.
    Optical,
}

impl fmt::Display for SwitchMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Hybrid => "hybrid",
            Self::Optical => "optical",
        };
        f.write_str(name)
    }
}

impl FromStr for SwitchMode {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        match text {
            "hybrid" => Ok(Self::Hybrid),
            "optical" => Ok(Self::Optical),
            other => Err(Error::InvalidValue {
                setting: SettingKind::Switches,
                reason: format!("{other:?} is not hybrid or optical"),
            }),
        }
    }
}

/// The filter for a single scroll step: the first step of the wheel counts only if a
/// second one follows within this time. Off, or [`ScrollGuard::MIN_MS`]..=
/// [`ScrollGuard::MAX_MS`] milliseconds in steps of [`ScrollGuard::STEP_MS`].
///
/// # Examples
///
/// ```
/// use mygearpanel_core::ScrollGuard;
///
/// assert_eq!(ScrollGuard::after_ms(300)?.ms(), Some(300));
/// assert_eq!(ScrollGuard::OFF.ms(), None);
/// assert!(ScrollGuard::after_ms(305).is_err());
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScrollGuard(Option<u16>);

impl ScrollGuard {
    /// Every scroll step counts.
    pub const OFF: Self = Self(None);
    /// The shortest time accepted, in milliseconds.
    pub const MIN_MS: u16 = 100;
    /// The longest time accepted, in milliseconds.
    pub const MAX_MS: u16 = 1000;
    /// The distance between two times, in milliseconds.
    pub const STEP_MS: u16 = 10;
    /// The time to offer when no other one is known (100 ms).
    pub const DEFAULT: Self = Self(Some(Self::MIN_MS));

    /// Creates the filter that waits `ms` milliseconds for the second step.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if `ms` is outside
    /// [`ScrollGuard::MIN_MS`]..=[`ScrollGuard::MAX_MS`] or between two steps.
    pub fn after_ms(ms: u16) -> Result<Self> {
        if (Self::MIN_MS..=Self::MAX_MS).contains(&ms) && ms.is_multiple_of(Self::STEP_MS) {
            Ok(Self(Some(ms)))
        } else {
            Err(Error::InvalidValue {
                setting: SettingKind::ScrollGuard,
                reason: format!(
                    "{ms} is not in {}..={} in steps of {}",
                    Self::MIN_MS,
                    Self::MAX_MS,
                    Self::STEP_MS
                ),
            })
        }
    }

    /// Returns the time in milliseconds, or `None` for [`ScrollGuard::OFF`].
    #[must_use]
    pub const fn ms(self) -> Option<u16> {
        self.0
    }
}

impl fmt::Display for ScrollGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(ms) => ms.fmt(f),
            None => f.write_str("off"),
        }
    }
}

impl FromStr for ScrollGuard {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        if text == "off" {
            return Ok(Self::OFF);
        }
        let ms = text.parse().map_err(|_| Error::InvalidValue {
            setting: SettingKind::ScrollGuard,
            reason: format!("{text:?} is not off or a number of milliseconds"),
        })?;
        Self::after_ms(ms)
    }
}

/// A 24-bit RGB color (red, green, blue).
///
/// # Examples
///
/// ```
/// use mygearpanel_core::{Brightness, RgbColor};
///
/// let cyan: RgbColor = "#00aaff".parse()?;
/// assert_eq!(cyan, RgbColor::new(0x00, 0xAA, 0xFF));
/// assert_eq!(cyan.to_string(), "#00aaff");
/// assert_eq!(cyan.scale(Brightness::new(50)?), RgbColor::new(0x00, 0x55, 0x80));
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RgbColor {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
}

impl RgbColor {
    /// Creates a color from its red, green and blue channels.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Returns this color scaled by `brightness`, rounding each channel to the
    /// nearest integer.
    #[must_use]
    pub const fn scale(self, brightness: Brightness) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "channel <= 255 and percent <= 100, so (channel * percent + 50) / 100 <= 255"
        )]
        const fn scale_channel(channel: u8, percent: u16) -> u8 {
            ((channel as u16 * percent + 50) / 100) as u8
        }
        let percent = brightness.get() as u16;
        Self {
            r: scale_channel(self.r, percent),
            g: scale_channel(self.g, percent),
            b: scale_channel(self.b, percent),
        }
    }
}

impl fmt::Display for RgbColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl FromStr for RgbColor {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let hex = text.strip_prefix('#').unwrap_or(text);
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(Error::InvalidValue {
                setting: SettingKind::Lighting,
                reason: format!("{text:?} is not a hex color like 00aaff"),
            });
        }
        let channel = |range: std::ops::Range<usize>| {
            u8::from_str_radix(&hex[range], 16).map_err(|_| Error::InvalidValue {
                setting: SettingKind::Lighting,
                reason: format!("{text:?} is not a hex color like 00aaff"),
            })
        };
        Ok(Self {
            r: channel(0..2)?,
            g: channel(2..4)?,
            b: channel(4..6)?,
        })
    }
}

/// Lighting brightness in percent, guaranteed to be within
/// [`Brightness::MIN`]..=[`Brightness::MAX`].
///
/// # Examples
///
/// ```
/// use mygearpanel_core::Brightness;
///
/// assert_eq!(Brightness::new(80)?.get(), 80);
/// assert!(Brightness::new(101).is_err());
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Brightness(u8);

impl Brightness {
    /// The lowest brightness accepted (off).
    pub const MIN: u8 = 0;
    /// The highest brightness accepted (full).
    pub const MAX: u8 = 100;
    /// Full brightness (100%).
    pub const FULL: Self = Self(Self::MAX);

    /// Creates a brightness value.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if `value` is outside
    /// [`Brightness::MIN`]..=[`Brightness::MAX`].
    pub fn new(value: u8) -> Result<Self> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(Error::InvalidValue {
                setting: SettingKind::Brightness,
                reason: format!("{value} is outside {}..={}", Self::MIN, Self::MAX),
            })
        }
    }

    /// Returns the brightness as a percentage (`0..=100`).
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl fmt::Display for Brightness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}%", self.0)
    }
}

/// How long a device waits without use before it sleeps: never, or
/// [`SleepTime::MIN`]..=[`SleepTime::MAX`] minutes.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::SleepTime;
///
/// assert_eq!(SleepTime::after_minutes(5)?.minutes(), Some(5));
/// assert_eq!(SleepTime::NEVER.minutes(), None);
/// assert!(SleepTime::after_minutes(0).is_err());
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SleepTime(Option<u8>);

impl SleepTime {
    /// The shortest time accepted, in minutes.
    pub const MIN: u8 = 1;
    /// The longest time accepted, in minutes.
    pub const MAX: u8 = 30;
    /// The device does not sleep on its own.
    pub const NEVER: Self = Self(None);
    /// The time to offer when no other one is known (3 minutes).
    pub const DEFAULT: Self = Self(Some(3));

    /// Creates the time of a device that sleeps after `minutes`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if `minutes` is outside
    /// [`SleepTime::MIN`]..=[`SleepTime::MAX`].
    pub fn after_minutes(minutes: u8) -> Result<Self> {
        if (Self::MIN..=Self::MAX).contains(&minutes) {
            Ok(Self(Some(minutes)))
        } else {
            Err(Error::InvalidValue {
                setting: SettingKind::Sleep,
                reason: format!("{minutes} is outside {}..={}", Self::MIN, Self::MAX),
            })
        }
    }

    /// Returns the time in minutes, or `None` for [`SleepTime::NEVER`].
    #[must_use]
    pub const fn minutes(self) -> Option<u8> {
        self.0
    }
}

impl fmt::Display for SleepTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(minutes) => write!(f, "{minutes} min"),
            None => f.write_str("never"),
        }
    }
}

/// How strongly a keyboard filters a switch that bounces, guaranteed to be within
/// [`DebounceLevel::MIN`]..=[`DebounceLevel::MAX`]. A higher level is meant to be
/// slower and safer against letters that are typed twice.
///
/// Individual devices may have fewer levels
/// ([`Capabilities::debounce_levels`](crate::Capabilities::debounce_levels)).
///
/// # Examples
///
/// ```
/// use mygearpanel_core::DebounceLevel;
///
/// assert_eq!(DebounceLevel::new(2)?.get(), 2);
/// assert!(DebounceLevel::new(0).is_err());
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DebounceLevel(u8);

impl DebounceLevel {
    /// The level with the lowest number.
    pub const LOWEST: Self = Self(Self::MIN);

    /// The lowest level accepted.
    pub const MIN: u8 = 1;
    /// The highest level accepted.
    pub const MAX: u8 = 5;

    /// Creates a debounce level.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if `level` is outside
    /// [`DebounceLevel::MIN`]..=[`DebounceLevel::MAX`].
    pub fn new(level: u8) -> Result<Self> {
        if (Self::MIN..=Self::MAX).contains(&level) {
            Ok(Self(level))
        } else {
            Err(Error::InvalidValue {
                setting: SettingKind::Debounce,
                reason: format!("{level} is outside {}..={}", Self::MIN, Self::MAX),
            })
        }
    }

    /// Returns the level as a plain number.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl fmt::Display for DebounceLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Where a lighting effect goes.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::Direction;
///
/// assert_eq!("left".parse::<Direction>()?, Direction::Left);
/// assert_eq!(Direction::Left.to_string(), "left");
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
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
    /// Every direction in the order of a page.
    pub const ALL: [Self; 4] = [Self::Right, Self::Left, Self::Up, Self::Down];
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Right => "right",
            Self::Left => "left",
            Self::Up => "up",
            Self::Down => "down",
        };
        f.write_str(name)
    }
}

impl FromStr for Direction {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        match text {
            "right" => Ok(Self::Right),
            "left" => Ok(Self::Left),
            "up" => Ok(Self::Up),
            "down" => Ok(Self::Down),
            other => Err(Error::InvalidValue {
                setting: SettingKind::Lighting,
                reason: format!("{other:?} is not right, left, up or down"),
            }),
        }
    }
}

/// Lighting mode of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lighting {
    /// Use the device's own onboard lighting profile.
    Onboard,
    /// Show one static RGB color across the device.
    Static(RgbColor),
}

impl fmt::Display for Lighting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Onboard => f.write_str("onboard"),
            Self::Static(color) => color.fmt(f),
        }
    }
}

impl FromStr for Lighting {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        if text == "onboard" {
            return Ok(Self::Onboard);
        }
        text.parse::<RgbColor>()
            .map(Self::Static)
            .map_err(|_| Error::InvalidValue {
                setting: SettingKind::Lighting,
                reason: format!("{text:?} is not onboard or a hex color like 00aaff"),
            })
    }
}

/// One change to apply to a device, together with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// Mouse sensitivity, the same on both axes.
    Dpi(Dpi),
    /// Mouse sensitivity, set separately for each axis.
    DpiXy {
        /// Horizontal sensitivity.
        x: Dpi,
        /// Vertical sensitivity.
        y: Dpi,
    },
    /// The sensitivities the user steps between. The app keeps them and sends the one in use
    /// as [`Setting::Dpi`] or [`Setting::DpiXy`], so a driver has nothing to do for them.
    DpiLevels(DpiLevels),
    /// Report rate of the connection in use.
    PollingRate(PollingRate),
    /// Lift-off distance.
    LiftOff(LiftOff),
    /// How a mouse adapts to the surface.
    Surface(SurfaceMode),
    /// How the main buttons of a mouse notice a click.
    Switches(SwitchMode),
    /// The filter for a single scroll step.
    ScrollGuard(ScrollGuard),
    /// Lighting mode or static color.
    Lighting(Lighting),
    /// Lighting brightness.
    Brightness(Brightness),
    /// Time without use after which the device sleeps.
    Sleep(SleepTime),
    /// How strongly bouncing switches are filtered.
    Debounce(DebounceLevel),
    /// The light that the device computes itself.
    StoredLight(StoredLight),
    /// A setting of a headset.
    Headset(HeadsetSetting),
}

impl Setting {
    /// Returns the kind of this setting, without the value.
    #[must_use]
    pub const fn kind(&self) -> SettingKind {
        match self {
            Self::Dpi(_) => SettingKind::Dpi,
            Self::DpiXy { .. } => SettingKind::DpiXy,
            Self::DpiLevels(_) => SettingKind::DpiLevels,
            Self::PollingRate(_) => SettingKind::PollingRate,
            Self::LiftOff(_) => SettingKind::LiftOff,
            Self::Surface(_) => SettingKind::Surface,
            Self::Switches(_) => SettingKind::Switches,
            Self::ScrollGuard(_) => SettingKind::ScrollGuard,
            Self::Lighting(_) => SettingKind::Lighting,
            Self::Brightness(_) => SettingKind::Brightness,
            Self::Sleep(_) => SettingKind::Sleep,
            Self::Debounce(_) => SettingKind::Debounce,
            Self::StoredLight(_) => SettingKind::StoredLight,
            Self::Headset(setting) => SettingKind::Headset(setting.kind()),
        }
    }
}

/// The kind of a [`Setting`], without a value. Used to describe what a device
/// supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingKind {
    /// See [`Setting::Dpi`].
    Dpi,
    /// See [`Setting::DpiXy`].
    DpiXy,
    /// See [`Setting::DpiLevels`].
    DpiLevels,
    /// See [`Setting::PollingRate`].
    PollingRate,
    /// See [`Setting::LiftOff`].
    LiftOff,
    /// See [`Setting::Surface`].
    Surface,
    /// See [`Setting::Switches`].
    Switches,
    /// See [`Setting::ScrollGuard`].
    ScrollGuard,
    /// See [`Setting::Lighting`].
    Lighting,
    /// See [`Setting::Brightness`].
    Brightness,
    /// See [`Setting::Sleep`].
    Sleep,
    /// See [`Setting::Debounce`].
    Debounce,
    /// See [`Setting::StoredLight`].
    StoredLight,
    /// See [`Setting::Headset`].
    Headset(HeadsetSettingKind),
}

impl fmt::Display for SettingKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Dpi => "DPI",
            Self::DpiXy => "DPI (X/Y)",
            Self::DpiLevels => "DPI levels",
            Self::PollingRate => "polling rate",
            Self::LiftOff => "lift-off distance",
            Self::Surface => "surface mode",
            Self::Switches => "switch mode",
            Self::ScrollGuard => "single scroll step filter",
            Self::Lighting => "lighting",
            Self::Brightness => "brightness",
            Self::Sleep => "sleep time",
            Self::Debounce => "debounce level",
            Self::StoredLight => "light effect",
            Self::Headset(kind) => return kind.fmt(f),
        };
        f.write_str(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_at_bounds_is_accepted() {
        let min = Dpi::new(Dpi::MIN).unwrap();
        let max = Dpi::new(Dpi::MAX).unwrap();

        assert_eq!(min.get(), Dpi::MIN);
        assert_eq!(max.get(), Dpi::MAX);
    }

    #[test]
    fn dpi_out_of_range_is_rejected() {
        for value in [0, Dpi::MIN - 1, Dpi::MAX + 1] {
            let err = Dpi::new(value).unwrap_err();

            assert!(
                matches!(
                    err,
                    Error::InvalidValue {
                        setting: SettingKind::Dpi,
                        ..
                    }
                ),
                "unexpected error for {value}: {err:?}"
            );
        }
    }

    #[test]
    fn dpi_display_includes_unit() {
        let dpi = Dpi::new(1600).unwrap();

        assert_eq!(dpi.to_string(), "1600 DPI");
    }

    /// Returns levels with the same DPI on both axes, number `used` of them in use.
    fn levels(values: &[u32], used: usize) -> DpiLevels {
        let same = |&value| (Dpi::new(value).unwrap(), Dpi::new(value).unwrap());
        DpiLevels::new(&values.iter().map(same).collect::<Vec<_>>(), used).unwrap()
    }

    /// Returns a range like that of a mouse: 100 to 44 000 DPI in steps of 50.
    fn range() -> DpiRange {
        DpiRange::new(vec![crate::DpiSegment {
            from: 100,
            to: 44_000,
            step: 50,
        }])
        .unwrap()
    }

    #[test]
    fn levels_are_sorted_and_keep_their_mark() {
        assert_eq!(levels(&[3200, 400, 1600], 2).to_string(), "400 [1600] 3200");
        // Of two equal ones the same one stays in use.
        assert_eq!(levels(&[800, 800, 400], 1).to_string(), "400 800 [800]");
        assert_eq!(levels(&[800, 800, 400], 0).to_string(), "400 [800] 800");

        let (x, low, high) = (
            Dpi::new(800).unwrap(),
            Dpi::new(400).unwrap(),
            Dpi::new(900).unwrap(),
        );
        let apart = DpiLevels::new(&[(x, high), (x, low)], 0).unwrap();
        assert_eq!(apart.levels(), [(x, low), (x, high)]);
        assert_eq!((apart.used(), apart.in_use()), (1, (x, high)));
    }

    #[test]
    fn levels_without_one_in_use_or_with_six_are_rejected() {
        let level = (Dpi::new(800).unwrap(), Dpi::new(800).unwrap());

        for (count, used) in [(0, 0), (2, 2), (6, 0)] {
            assert!(
                matches!(
                    DpiLevels::new(&vec![level; count], used),
                    Err(Error::InvalidValue {
                        setting: SettingKind::DpiLevels,
                        ..
                    })
                ),
                "{count} levels, {used} in use"
            );
        }
    }

    #[test]
    fn chosen_level_is_in_use_and_a_missing_one_changes_nothing() {
        let before = levels(&[400, 800, 1600], 0);

        assert_eq!(before.choose(2), levels(&[400, 800, 1600], 2));
        assert_eq!(before.choose(3), before);
    }

    #[test]
    fn changed_level_moves_past_another_with_its_mark() {
        let before = levels(&[400, 800, 1600], 1);
        let change = |value| {
            let dpi = Dpi::new(value).unwrap();
            before.change(dpi, dpi)
        };

        assert_eq!(change(900), levels(&[400, 900, 1600], 1));
        assert_eq!(change(2000), levels(&[400, 1600, 2000], 2));
        assert_eq!(change(100), levels(&[100, 400, 1600], 0));
        // Both stay when the values are the same for a moment.
        assert_eq!(change(1600).levels().len(), 3);
    }

    #[test]
    fn added_level_lies_between_or_doubles() {
        let before = levels(&[400, 1600, 3200], 1);

        let between = before.add(&range()).unwrap();
        let doubled = before.choose(2).add(&range()).unwrap();

        assert_eq!(between, levels(&[400, 1600, 2400, 3200], 2));
        assert_eq!(doubled, levels(&[400, 1600, 3200, 6400], 3));
        // 875 is rounded to 900, and 88 000 to the highest DPI of the mouse.
        let rounded = levels(&[800, 950], 0).add(&range()).unwrap();
        assert_eq!(rounded, levels(&[800, 900, 950], 1));
        let limited = levels(&[30_000], 0).add(&range()).unwrap();
        assert_eq!(limited, levels(&[30_000, 44_000], 1));
    }

    #[test]
    fn level_is_added_after_all_with_the_same_x() {
        let dpi = |value| Dpi::new(value).unwrap();
        let before = [
            (dpi(800), dpi(800)),
            (dpi(800), dpi(900)),
            (dpi(1600), dpi(1600)),
        ];

        let after = DpiLevels::new(&before, 0).unwrap().add(&range()).unwrap();

        assert_eq!(after.to_string(), "800 800,900 [1200] 1600");
    }

    #[test]
    fn added_level_is_not_rounded_where_only_a_finer_value_is_free() {
        let fine = DpiRange::new(vec![crate::DpiSegment {
            from: 100,
            to: 44_000,
            step: 5,
        }])
        .unwrap();

        for (before, after) in [
            ("[800] 850", "800 [825] 850"),
            ("[400] 440", "400 [420] 440"),
            ("[800] 805", ""),
        ] {
            let added = before.parse::<DpiLevels>().unwrap().add(&fine);
            assert_eq!(added, after.parse().ok(), "{before}");
        }
    }

    #[test]
    fn added_level_is_the_next_value_of_a_coarse_range() {
        let coarse = DpiRange::new(vec![crate::DpiSegment {
            from: 100,
            to: 1100,
            step: 500,
        }])
        .unwrap();

        for (before, after) in [("[100]", "100 [600]"), ("[100] 600", ""), ("[1100]", "")] {
            let added = before.parse::<DpiLevels>().unwrap().add(&coarse);
            assert_eq!(added, after.parse().ok(), "{before}");
        }
    }

    #[test]
    fn nothing_is_added_to_five_levels_or_without_a_free_value() {
        for full in [
            levels(&[400, 800, 1600, 2400, 3200], 0),
            levels(&[800, 850], 0),
            levels(&[800, 44_000], 1),
        ] {
            assert_eq!(full.add(&range()), None, "{full}");
        }
    }

    #[test]
    fn removed_level_gives_way_to_the_lower_one() {
        let before = levels(&[400, 800, 1600], 1);

        assert_eq!(before.remove(), Some(levels(&[400, 1600], 0)));
        assert_eq!(before.choose(2).remove(), Some(levels(&[400, 800], 1)));
        // Without a lower one the next higher one is used.
        assert_eq!(before.choose(0).remove(), Some(levels(&[800, 1600], 0)));
    }

    #[test]
    fn last_level_stays() {
        assert_eq!(levels(&[800], 0).remove(), None);
    }

    #[test]
    fn levels_survive_their_text() {
        for text in [
            "[800]",
            "400 [800] 1600,1700 3200",
            "400 800 1200 1600 [2400,2500]",
            "800 [800]",
        ] {
            assert_eq!(text.parse::<DpiLevels>().unwrap().to_string(), text);
        }
        let unsorted = "1600 [800,800]".parse::<DpiLevels>().unwrap();
        assert_eq!(unsorted, levels(&[800, 1600], 0));
    }

    #[test]
    fn broken_text_of_levels_is_refused() {
        for text in [
            "",
            "800",
            "[400] [800]",
            "400 [800",
            "400 800]",
            "400 [] 800",
            "400 [fast]",
            "400 [800,]",
            "400 [800,900,1000]",
            "[10]",
            "[800] 50001",
            "[400] 800 1200 1600 2400 3200",
        ] {
            assert!(
                matches!(
                    text.parse::<DpiLevels>(),
                    Err(Error::InvalidValue {
                        setting: SettingKind::DpiLevels,
                        ..
                    })
                ),
                "{text:?}"
            );
        }
    }

    #[test]
    fn polling_rate_converted_to_hz_and_back_is_unchanged() {
        for rate in PollingRate::ALL {
            let parsed = PollingRate::from_hz(rate.as_hz()).unwrap();

            assert_eq!(parsed, rate);
        }
    }

    #[test]
    fn polling_rate_with_unknown_hz_is_rejected() {
        let result = PollingRate::from_hz(300);

        assert!(matches!(
            result,
            Err(Error::InvalidValue {
                setting: SettingKind::PollingRate,
                ..
            })
        ));
    }

    #[test]
    fn polling_rate_display_includes_unit() {
        assert_eq!(PollingRate::Hz2000.to_string(), "2000 Hz");
    }

    #[test]
    fn lift_off_parses_low_medium_high() {
        for (text, expected) in [
            ("low", LiftOff::Low),
            ("medium", LiftOff::Medium),
            ("high", LiftOff::High),
        ] {
            let parsed: LiftOff = text.parse().unwrap();

            assert_eq!(parsed, expected);
            assert_eq!(parsed.to_string(), text);
        }
    }

    #[test]
    fn surface_and_switch_mode_are_read_as_they_are_written() {
        for (text, expected) in [
            ("auto", SurfaceMode::Auto),
            ("gaming", SurfaceMode::Gaming),
            ("standard", SurfaceMode::Standard),
        ] {
            assert_eq!(text.parse::<SurfaceMode>().unwrap(), expected);
            assert_eq!(expected.to_string(), text);
        }
        for (text, expected) in [
            ("hybrid", SwitchMode::Hybrid),
            ("optical", SwitchMode::Optical),
        ] {
            assert_eq!(text.parse::<SwitchMode>().unwrap(), expected);
            assert_eq!(expected.to_string(), text);
        }
        assert!(matches!(
            "on".parse::<SurfaceMode>(),
            Err(Error::InvalidValue {
                setting: SettingKind::Surface,
                ..
            })
        ));
        assert!(matches!(
            "mechanical".parse::<SwitchMode>(),
            Err(Error::InvalidValue {
                setting: SettingKind::Switches,
                ..
            })
        ));
    }

    #[test]
    fn scroll_guard_accepts_100_to_1000_in_steps_of_10() {
        for ms in (100..=1000).step_by(10) {
            let guard = ScrollGuard::after_ms(ms).unwrap();

            assert_eq!(guard.ms(), Some(ms));
            assert_eq!(guard.to_string().parse::<ScrollGuard>().unwrap(), guard);
        }
        for ms in [0, 99, 105, 1010, u16::MAX] {
            assert!(
                matches!(
                    ScrollGuard::after_ms(ms),
                    Err(Error::InvalidValue {
                        setting: SettingKind::ScrollGuard,
                        ..
                    })
                ),
                "{ms}"
            );
        }
    }

    #[test]
    fn scroll_guard_that_is_off_is_written_as_off() {
        assert_eq!(ScrollGuard::OFF.to_string(), "off");
        assert_eq!("off".parse::<ScrollGuard>().unwrap(), ScrollGuard::OFF);
        for bad in ["", "on", "0", "300 ms", "-100"] {
            assert!(bad.parse::<ScrollGuard>().is_err(), "{bad}");
        }
    }

    #[test]
    fn lift_off_parse_unknown_is_error() {
        let result = "tall".parse::<LiftOff>();

        assert!(matches!(
            result,
            Err(Error::InvalidValue {
                setting: SettingKind::LiftOff,
                ..
            })
        ));
    }

    #[test]
    fn setting_kind_display_names_dpi_xy_and_lift_off() {
        assert_eq!(SettingKind::DpiXy.to_string(), "DPI (X/Y)");
        assert_eq!(SettingKind::DpiLevels.to_string(), "DPI levels");
        assert_eq!(SettingKind::LiftOff.to_string(), "lift-off distance");
        assert_eq!(SettingKind::Surface.to_string(), "surface mode");
        assert_eq!(SettingKind::Switches.to_string(), "switch mode");
        assert_eq!(
            SettingKind::ScrollGuard.to_string(),
            "single scroll step filter"
        );
        assert_eq!(SettingKind::Lighting.to_string(), "lighting");
        assert_eq!(SettingKind::Brightness.to_string(), "brightness");
        assert_eq!(SettingKind::Sleep.to_string(), "sleep time");
        assert_eq!(SettingKind::Debounce.to_string(), "debounce level");
        assert_eq!(SettingKind::StoredLight.to_string(), "light effect");
    }

    #[test]
    fn setting_kind_matches_its_variant() {
        let setting = Setting::PollingRate(PollingRate::Hz1000);

        assert_eq!(setting.kind(), SettingKind::PollingRate);
        assert_eq!(
            Setting::Surface(SurfaceMode::Auto).kind(),
            SettingKind::Surface
        );
        assert_eq!(
            Setting::Switches(SwitchMode::Optical).kind(),
            SettingKind::Switches
        );
        assert_eq!(
            Setting::ScrollGuard(ScrollGuard::OFF).kind(),
            SettingKind::ScrollGuard
        );
        assert_eq!(
            Setting::Lighting(Lighting::Onboard).kind(),
            SettingKind::Lighting
        );
        assert_eq!(
            Setting::Brightness(Brightness::new(50).unwrap()).kind(),
            SettingKind::Brightness
        );
        assert_eq!(Setting::Sleep(SleepTime::NEVER).kind(), SettingKind::Sleep);
        let debounce = Setting::Debounce(DebounceLevel::new(2).unwrap());
        assert_eq!(debounce.kind(), SettingKind::Debounce);
        let levels = Setting::DpiLevels(levels(&[800], 0));
        assert_eq!(levels.kind(), SettingKind::DpiLevels);
        let light = "on wave 100 3 right rainbow".parse().unwrap();
        assert_eq!(Setting::StoredLight(light).kind(), SettingKind::StoredLight);
    }

    #[test]
    fn rgb_color_parses_hex_with_or_without_hash() {
        assert_eq!(
            "#00AAff".parse::<RgbColor>().unwrap(),
            RgbColor::new(0x00, 0xAA, 0xFF)
        );
        assert_eq!(
            "123456".parse::<RgbColor>().unwrap(),
            RgbColor::new(0x12, 0x34, 0x56)
        );
        assert_eq!(RgbColor::new(0x00, 0xAA, 0xFF).to_string(), "#00aaff");
    }

    #[test]
    fn rgb_color_rejects_malformed_hex() {
        for bad in ["", "#", "#fff", "#12345g", "#1234567", "red"] {
            let err = bad.parse::<RgbColor>().unwrap_err();

            assert!(
                matches!(
                    err,
                    Error::InvalidValue {
                        setting: SettingKind::Lighting,
                        ..
                    }
                ),
                "unexpected error for {bad:?}: {err:?}"
            );
        }
    }

    #[test]
    fn rgb_color_scales_by_brightness() {
        let color = RgbColor::new(0xFF, 0x80, 0x00);

        assert_eq!(
            color.scale(Brightness::new(0).unwrap()),
            RgbColor::new(0, 0, 0)
        );
        assert_eq!(color.scale(Brightness::new(100).unwrap()), color);
        assert_eq!(
            color.scale(Brightness::new(50).unwrap()),
            RgbColor::new(128, 64, 0)
        );
    }

    #[test]
    fn brightness_at_bounds_is_accepted_and_above_max_is_rejected() {
        assert_eq!(Brightness::new(Brightness::MIN).unwrap().get(), 0);
        assert_eq!(Brightness::new(Brightness::MAX).unwrap().get(), 100);
        assert_eq!(Brightness::new(75).unwrap().to_string(), "75%");
        assert!(matches!(
            Brightness::new(101),
            Err(Error::InvalidValue {
                setting: SettingKind::Brightness,
                ..
            })
        ));
    }

    #[test]
    fn sleep_time_takes_1_to_30_minutes() {
        for minutes in 1..=30 {
            let time = SleepTime::after_minutes(minutes).unwrap();

            assert_eq!(time.minutes(), Some(minutes));
        }
        for minutes in [0, 31, u8::MAX] {
            assert!(
                matches!(
                    SleepTime::after_minutes(minutes),
                    Err(Error::InvalidValue {
                        setting: SettingKind::Sleep,
                        ..
                    })
                ),
                "{minutes}"
            );
        }
    }

    #[test]
    fn sleep_time_display_is_never_or_minutes() {
        assert_eq!(SleepTime::NEVER.minutes(), None);
        assert_eq!(SleepTime::NEVER.to_string(), "never");
        assert_eq!(SleepTime::after_minutes(5).unwrap().to_string(), "5 min");
    }

    #[test]
    fn debounce_level_goes_from_1_to_5() {
        for level in 1..=5 {
            assert_eq!(DebounceLevel::new(level).unwrap().get(), level);
        }
        for level in [0, 6, u8::MAX] {
            assert!(
                matches!(
                    DebounceLevel::new(level),
                    Err(Error::InvalidValue {
                        setting: SettingKind::Debounce,
                        ..
                    })
                ),
                "{level}"
            );
        }
    }

    #[test]
    fn debounce_level_display_is_its_number() {
        assert_eq!(DebounceLevel::new(2).unwrap().to_string(), "2");
    }

    #[test]
    fn direction_parses_its_own_text() {
        for (text, expected) in [
            ("right", Direction::Right),
            ("left", Direction::Left),
            ("up", Direction::Up),
            ("down", Direction::Down),
        ] {
            let parsed: Direction = text.parse().unwrap();

            assert_eq!(parsed, expected);
            assert_eq!(parsed.to_string(), text);
        }
    }

    #[test]
    fn direction_parse_unknown_is_error() {
        let result = "sideways".parse::<Direction>();

        assert!(matches!(
            result,
            Err(Error::InvalidValue {
                setting: SettingKind::Lighting,
                ..
            })
        ));
    }

    #[test]
    fn lighting_parses_onboard_and_static_colors() {
        let onboard: Lighting = "onboard".parse().unwrap();
        let cyan: Lighting = "#00ccff".parse().unwrap();

        assert_eq!(onboard, Lighting::Onboard);
        assert_eq!(onboard.to_string(), "onboard");
        assert_eq!(cyan, Lighting::Static(RgbColor::new(0x00, 0xCC, 0xFF)));
        assert_eq!(cyan.to_string(), "#00ccff");
        assert!(matches!(
            "rainbow".parse::<Lighting>(),
            Err(Error::InvalidValue {
                setting: SettingKind::Lighting,
                ..
            })
        ));
    }
}
