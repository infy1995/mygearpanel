//! What a connected device can do, as it reports it.

use crate::{
    Dpi, Equalizer, Error, GamePreset, HeadsetSettingKind, MicPreset, PollingRate, Result,
    SettingKind, StoredEffects, StoredKeysSpec,
};

/// A run of evenly spaced DPI values: `from`, `from + step`, ... up to `to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiSegment {
    /// First DPI of the run.
    pub from: u32,
    /// Last DPI of the run.
    pub to: u32,
    /// Distance between two values of the run.
    pub step: u32,
}

/// The DPI values a device accepts, as rising [`DpiSegment`]s.
///
/// A segment may start at the last value of the one before it (the value
/// counts once), which is how mice with finer steps at low DPI report
/// them. A device with one plain range has one segment.
///
/// The values are numbered from 0 (the lowest) to [`DpiRange::count`] - 1,
/// so a slider can give every value the same room.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::{Dpi, DpiRange, DpiSegment};
///
/// // 100, 150, 200, then 300 and 400.
/// let range = DpiRange::new(vec![
///     DpiSegment { from: 100, to: 200, step: 50 },
///     DpiSegment { from: 200, to: 400, step: 100 },
/// ])?;
///
/// assert_eq!(range.count(), 5);
/// assert!(!range.contains(Dpi::new(250)?));
/// assert_eq!(range.nearest(260), Dpi::new(300)?);
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpiRange {
    segments: Vec<DpiSegment>,
    /// The lowest value; also what a value that cannot be a [`Dpi`] falls
    /// back to, which [`DpiRange::new`] rules out.
    lowest: Dpi,
}

/// The values of one segment that are not in the segment before it.
#[derive(Debug, Clone, Copy)]
struct Run {
    first: u32,
    step: u32,
    count: u32,
}

impl Run {
    fn last(self) -> u32 {
        self.first + self.step * self.count.saturating_sub(1)
    }
}

impl DpiRange {
    /// Creates a range from `segments`, lowest first.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if there is no segment, a segment
    /// ends below its start, a step is 0 or larger than its segment (a
    /// segment of one value has step 1), a segment does not end on its step,
    /// a segment starts below the end of the one before it, or a value is
    /// outside [`Dpi::MIN`]..=[`Dpi::MAX`].
    pub fn new(segments: Vec<DpiSegment>) -> Result<Self> {
        let invalid = |reason: String| Error::InvalidValue {
            setting: SettingKind::Dpi,
            reason,
        };
        let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
            return Err(invalid("a DPI range needs a segment".to_owned()));
        };
        let lowest = Dpi::new(first.from)?;
        Dpi::new(last.to)?;
        let mut previous_end = None;
        for segment in &segments {
            let DpiSegment { from, to, step } = *segment;
            if to < from {
                return Err(invalid(format!("{from}..={to} ends below its start")));
            }
            let span = to - from;
            if step == 0 || step > span.max(1) {
                return Err(invalid(format!(
                    "{from}..={to} cannot go in steps of {step}"
                )));
            }
            if !span.is_multiple_of(step) {
                return Err(invalid(format!(
                    "{from}..={to} in steps of {step} does not end on a step"
                )));
            }
            if previous_end.is_some_and(|end| from < end) {
                return Err(invalid(format!(
                    "{from}..={to} overlaps the segment before"
                )));
            }
            previous_end = Some(to);
        }
        Ok(Self { segments, lowest })
    }

    /// Returns the segments, lowest first.
    #[must_use]
    pub fn segments(&self) -> &[DpiSegment] {
        &self.segments
    }

    /// Returns how many values the device accepts.
    #[must_use]
    pub fn count(&self) -> usize {
        self.runs().map(|run| run.count as usize).sum()
    }

    /// Returns whether the device accepts `dpi`.
    #[must_use]
    pub fn contains(&self, dpi: Dpi) -> bool {
        self.position(dpi.get()).is_ok()
    }

    /// Returns the number of `dpi` among the accepted values, `None` if the
    /// device does not accept it.
    #[must_use]
    pub fn index_of(&self, dpi: Dpi) -> Option<usize> {
        self.position(dpi.get()).ok()
    }

    /// Returns the accepted value number `index`, `None` past the last.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<Dpi> {
        let mut index = u32::try_from(index).ok()?;
        for run in self.runs() {
            if index < run.count {
                return Some(self.dpi(run.first + run.step * index));
            }
            index -= run.count;
        }
        None
    }

    /// Returns the accepted value nearest to `value`; the lower one when two
    /// are equally near. Values outside the range give its lowest or
    /// highest value.
    #[must_use]
    pub fn nearest(&self, value: u32) -> Dpi {
        let index = match self.position(value) {
            Ok(index) => index,
            Err(0) => 0,
            Err(above) => {
                let below = above - 1;
                let is_above_nearer = self
                    .value_at(above)
                    .zip(self.value_at(below))
                    .is_some_and(|(high, low)| high - value < value - low);
                if is_above_nearer { above } else { below }
            }
        };
        self.get(index).unwrap_or(self.lowest)
    }

    /// Returns the lowest accepted value above `dpi`, `None` at the top.
    #[must_use]
    pub fn next(&self, dpi: Dpi) -> Option<Dpi> {
        match self.position(dpi.get()) {
            Ok(index) => self.get(index + 1),
            Err(above) => self.get(above),
        }
    }

    /// Returns the highest accepted value below `dpi`, `None` at the
    /// bottom.
    #[must_use]
    pub fn previous(&self, dpi: Dpi) -> Option<Dpi> {
        let (Ok(index) | Err(index)) = self.position(dpi.get());
        self.get(index.checked_sub(1)?)
    }

    /// Checks that the device accepts `dpi`, for a request of `setting`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`], naming the nearest accepted value,
    /// if it does not.
    pub fn check(&self, setting: SettingKind, dpi: Dpi) -> Result<()> {
        if self.contains(dpi) {
            return Ok(());
        }
        Err(Error::InvalidValue {
            setting,
            reason: format!(
                "the device does not take {dpi}; the nearest value it takes is {}",
                self.nearest(dpi.get())
            ),
        })
    }

    /// Returns the values of each segment that are new, lowest first.
    fn runs(&self) -> impl Iterator<Item = Run> + '_ {
        let mut previous_end = None;
        self.segments.iter().map(move |segment| {
            let shared = previous_end == Some(segment.from);
            previous_end = Some(segment.to);
            let first = if shared {
                segment.from.checked_add(segment.step)
            } else {
                Some(segment.from)
            };
            let (first, count) = match first {
                Some(first) if first <= segment.to => {
                    (first, (segment.to - first) / segment.step + 1)
                }
                _ => (segment.to, 0),
            };
            Run {
                first,
                step: segment.step,
                count,
            }
        })
    }

    /// Returns `Ok(index)` of `value` if it is accepted, or `Err(index)` of
    /// the first accepted value above it (the count when there is none).
    fn position(&self, value: u32) -> std::result::Result<usize, usize> {
        let mut base = 0;
        for run in self.runs().filter(|run| run.count > 0) {
            if value < run.first {
                return Err(base);
            }
            if value <= run.last() {
                let offset = value - run.first;
                let index = base + (offset / run.step) as usize;
                return if offset.is_multiple_of(run.step) {
                    Ok(index)
                } else {
                    Err(index + 1)
                };
            }
            base += run.count as usize;
        }
        Err(base)
    }

    fn value_at(&self, index: usize) -> Option<u32> {
        self.get(index).map(Dpi::get)
    }

    /// Every value of the segments is a valid [`Dpi`] ([`DpiRange::new`]
    /// checks the lowest and highest), so the fallback is never used.
    fn dpi(&self, value: u32) -> Dpi {
        Dpi::new(value).unwrap_or(self.lowest)
    }
}

/// Dimensions of a monochrome OLED display on a device, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OledSpec {
    /// Width of the display in pixels.
    pub width: u16,
    /// Height of the display in pixels.
    pub height: u16,
}

impl OledSpec {
    /// Returns the number of bytes in a 1-bit monochrome bitmap for this
    /// display.
    #[must_use]
    pub fn buffer_len(self) -> usize {
        (usize::from(self.width) * usize::from(self.height)).div_ceil(8)
    }
}

/// How a device adjusts lighting brightness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrightnessControl {
    /// Brightness cannot be adjusted.
    None,
    /// Brightness scales static RGB colors in software and cannot be changed
    /// without also setting a color.
    StaticColorOnly,
    /// Brightness is an independent hardware setting.
    Independent,
}

impl BrightnessControl {
    /// Returns whether lighting brightness can be adjusted at all.
    #[must_use]
    pub const fn is_supported(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Returns whether brightness can be changed on its own without a color.
    #[must_use]
    pub const fn is_independent(self) -> bool {
        matches!(self, Self::Independent)
    }
}

/// Lighting controls a device supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LightingCapabilities {
    /// Whether the device can show a single static RGB color.
    pub static_color: bool,
    /// Whether the device can return to its own onboard lighting profile.
    pub onboard: bool,
    /// How lighting brightness is adjusted, if at all.
    pub brightness: BrightnessControl,
    /// Effects the device computes itself, or `None` if it has none or they
    /// cannot be changed.
    pub stored: Option<StoredEffects>,
}

/// Presets a headset equalizer offers, in the order shown on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EqualizerPresets {
    /// Presets for [`Equalizer::Game`].
    Game(Vec<GamePreset>),
    /// Presets for [`Equalizer::Mic`].
    Mic(Vec<MicPreset>),
}

/// Band frequencies, gain range, and presets of one headset equalizer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EqualizerSpec {
    /// Which equalizer this describes.
    pub equalizer: Equalizer,
    /// Center frequency of each of the ten bands, in hertz.
    pub frequencies: [u16; 10],
    /// Maximum positive gain in tenths of a decibel (the minimum is
    /// `-max_gain`), like [`Gain::MAX`](crate::Gain::MAX).
    pub max_gain: i8,
    /// Presets the headset offers for this equalizer, in display order.
    pub presets: EqualizerPresets,
}

/// The limits of the settings a device supports, and what it has besides
/// settings. Which settings it has is said only by
/// [`Device::supported_settings`](crate::Device::supported_settings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    /// DPI values, or `None` if DPI cannot be changed.
    pub dpi: Option<DpiRange>,
    /// Polling rates the connection in use accepts.
    pub polling_rates: Vec<PollingRate>,
    /// Whether the device reports a battery.
    pub battery: bool,
    /// Monochrome OLED display dimensions, or `None` if the device has none.
    pub oled: Option<OledSpec>,
    /// Lighting controls, or `None` if the device has no lighting control.
    pub lighting: Option<LightingCapabilities>,
    /// How many [pairs of keys](crate::KeyPairs) the device stores at most, or
    /// `None` if it stores none.
    pub key_pairs: Option<u8>,
    /// What its [stored keys](crate::StoredKeys) can do, or `None` if it stores none.
    pub stored_keys: Option<StoredKeysSpec>,
    /// How many [debounce levels](crate::DebounceLevel) the device has, counted from
    /// 1, or `None` if the level cannot be changed.
    pub debounce_levels: Option<u8>,
    /// Discrete maximum step for [`Level`](crate::Level) headset settings that
    /// have fewer than 101 positions (for example `7` for 8 levels `0..=7`, or
    /// `3` for 4 levels `0..=3`).
    pub level_steps: Vec<(HeadsetSettingKind, u8)>,
    /// Band frequencies and gain limits for each equalizer the device supports.
    pub equalizers: Vec<EqualizerSpec>,
}

impl Capabilities {
    /// Returns the maximum discrete step of `kind`, or `None` if it uses all
    /// `0..=100` percent positions.
    #[must_use]
    pub fn level_max_step(&self, kind: HeadsetSettingKind) -> Option<u8> {
        self.level_steps
            .iter()
            .find_map(|&(setting, max)| (setting == kind).then_some(max))
    }

    /// Returns the frequencies, gain limit, and presets of `equalizer`, if declared.
    #[must_use]
    pub fn equalizer(&self, equalizer: Equalizer) -> Option<&EqualizerSpec> {
        self.equalizers
            .iter()
            .find(|spec| spec.equalizer == equalizer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dpi(value: u32) -> Dpi {
        Dpi::new(value).unwrap()
    }

    fn segment(from: u32, to: u32, step: u32) -> DpiSegment {
        DpiSegment { from, to, step }
    }

    /// The list of the PRO X SUPERLIGHT 2 (docs/protocols/logitech.md,
    /// getDpiList).
    fn superlight() -> DpiRange {
        DpiRange::new(vec![
            segment(100, 200, 1),
            segment(200, 500, 2),
            segment(500, 1000, 5),
            segment(1000, 2000, 10),
            segment(2000, 5000, 20),
            segment(5000, 10_000, 50),
            segment(10_000, 20_000, 100),
            segment(20_000, 32_000, 125),
            segment(32_000, 44_000, 200),
        ])
        .unwrap()
    }

    #[test]
    fn dpi_range_counts_shared_borders_once() {
        // 101 + 150 + 100 + 100 + 150 + 100 + 100 + 96 + 60.
        assert_eq!(superlight().count(), 957);
    }

    #[test]
    fn dpi_range_round_trips_index_at_segment_borders() {
        let range = superlight();
        let borders = [
            (100, 0),
            (200, 100),
            (500, 250),
            (1000, 350),
            (2000, 450),
            (5000, 600),
            (10_000, 700),
            (20_000, 800),
            (32_000, 896),
            (44_000, 956),
        ];

        for (value, index) in borders {
            assert_eq!(range.index_of(dpi(value)), Some(index), "{value}");
            assert_eq!(range.get(index), Some(dpi(value)), "{index}");
            assert_eq!(range.nearest(value), dpi(value), "{value}");
            assert!(range.contains(dpi(value)), "{value}");
        }
        assert_eq!(range.get(957), None);
    }

    #[test]
    fn dpi_range_steps_change_at_borders() {
        let range = superlight();

        assert_eq!(range.next(dpi(200)), Some(dpi(202)));
        assert_eq!(range.previous(dpi(200)), Some(dpi(199)));
        assert_eq!(range.next(dpi(20_000)), Some(dpi(20_125)));
        assert_eq!(range.previous(dpi(32_000)), Some(dpi(31_875)));
        assert_eq!(range.next(dpi(44_000)), None);
        assert_eq!(range.previous(dpi(100)), None);
    }

    #[test]
    fn dpi_range_rejects_values_off_their_step() {
        let range = superlight();

        for value in [201, 11_131, 20_050, 44_100, 50] {
            assert!(!range.contains(dpi(value)), "{value}");
            assert_eq!(range.index_of(dpi(value)), None, "{value}");
        }
        assert!(range.contains(dpi(11_100)));
    }

    #[test]
    fn dpi_range_off_step_value_moves_to_its_neighbours() {
        let range = superlight();

        assert_eq!(range.nearest(11_131), dpi(11_100));
        assert_eq!(range.nearest(11_151), dpi(11_200));
        // Equally near: the lower one.
        assert_eq!(range.nearest(11_150), dpi(11_100));
        assert_eq!(range.next(dpi(11_131)), Some(dpi(11_200)));
        assert_eq!(range.previous(dpi(11_131)), Some(dpi(11_100)));
    }

    #[test]
    fn dpi_range_nearest_clamps_to_the_ends() {
        let range = superlight();

        assert_eq!(range.nearest(0), dpi(100));
        assert_eq!(range.nearest(u32::MAX), dpi(44_000));
    }

    #[test]
    fn dpi_range_check_names_the_nearest_value() {
        let range = superlight();

        let error = range.check(SettingKind::DpiXy, dpi(11_131)).unwrap_err();

        assert!(matches!(
            &error,
            Error::InvalidValue {
                setting: SettingKind::DpiXy,
                reason,
            } if reason.contains("11100 DPI")
        ));
        assert!(range.check(SettingKind::Dpi, dpi(11_100)).is_ok());
    }

    #[test]
    fn dpi_range_with_gap_between_segments_has_no_values_in_it() {
        let range = DpiRange::new(vec![segment(400, 800, 400), segment(1600, 3200, 1600)]).unwrap();

        assert_eq!(range.count(), 4);
        assert_eq!(range.next(dpi(800)), Some(dpi(1600)));
        assert_eq!(range.nearest(1100), dpi(800));
        assert_eq!(range.nearest(1300), dpi(1600));
    }

    #[test]
    fn dpi_range_single_value_has_one_index() {
        let range = DpiRange::new(vec![segment(800, 800, 1)]).unwrap();

        assert_eq!(range.count(), 1);
        assert_eq!(range.get(0), Some(dpi(800)));
        assert_eq!(range.next(dpi(800)), None);
    }

    #[test]
    fn dpi_range_segment_ending_below_its_start_says_so() {
        let error = DpiRange::new(vec![segment(200, 100, 100)]).unwrap_err();

        assert!(
            matches!(&error, Error::InvalidValue { reason, .. } if reason.contains("below its start")),
            "{error:?}"
        );
    }

    #[test]
    fn oled_spec_buffer_len_for_128x40_is_640() {
        let spec = OledSpec {
            width: 128,
            height: 40,
        };

        assert_eq!(spec.buffer_len(), 640);
    }

    #[test]
    fn dpi_range_with_bad_segments_is_rejected() {
        let bad = [
            vec![],
            vec![segment(200, 100, 100)],
            vec![segment(100, 200, 200)],
            vec![segment(800, 800, 50_000)],
            vec![segment(100, 200, 0)],
            vec![segment(100, 250, 100)],
            vec![segment(100, 400, 100), segment(300, 500, 100)],
            vec![segment(10, 100, 10)],
            vec![segment(40_000, 60_000, 10_000)],
        ];

        for segments in bad {
            let result = DpiRange::new(segments.clone());

            assert!(
                matches!(
                    result,
                    Err(Error::InvalidValue {
                        setting: SettingKind::Dpi,
                        ..
                    })
                ),
                "{segments:?}"
            );
        }
    }
}
