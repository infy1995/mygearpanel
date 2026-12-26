//! 128×40 monochrome OLED display configuration and bitmap renderer.
//!
//! Pure safe Rust with a compact built-in 5×7 pixel font and zero external
//! crates. Produces row-major MSB-first 640-byte monochrome bitmaps (`1` =
//! lit pixel).

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use crate::settings_store::DeviceKey;

/// Width of the Apex Pro OLED display, in pixels.
pub const OLED_WIDTH: usize = 128;

/// Height of the Apex Pro OLED display, in pixels.
pub const OLED_HEIGHT: usize = 40;

/// Bytes in a 128×40 1-bit monochrome bitmap (`128 * 40 / 8`).
pub const OLED_BITMAP_LEN: usize = 640;

/// Maximum number of metrics shown simultaneously on the 128×40 screen.
pub const MAX_ACTIVE_METRICS: usize = 4;

/// How often the OLED image shifts by a pixel or two to reduce burn-in.
pub const OLED_SHIFT_INTERVAL: Duration = Duration::from_mins(5);

/// Pixel offsets `(dx, dy)` cycled inside the free margins so static labels
/// and dividers do not keep the same OLED pixels lit over long periods.
pub const OLED_SHIFT_OFFSETS: [(isize, isize); 9] = [
    (0, 0),
    (1, 0),
    (2, 1),
    (1, 2),
    (0, 1),
    (-1, 2),
    (-2, 1),
    (-1, 0),
    (0, -1),
];

/// One metric that can be displayed on the keyboard's OLED screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OledMetric {
    /// Local wall-clock time (`HH:MM`).
    Clock,
    /// Battery level of a connected MyGearPanel device (`BAT 85%`).
    DeviceBattery,
    /// Overall CPU utilization (`CPU 24%`).
    CpuLoad,
    /// Physical memory usage (`RAM 48%`).
    RamUsage,
    /// NVIDIA GPU temperature (`GPU 62°C`).
    GpuTemp,
}

impl OledMetric {
    /// Every metric in UI display order.
    pub const ALL: [Self; 5] = [
        Self::Clock,
        Self::DeviceBattery,
        Self::CpuLoad,
        Self::RamUsage,
        Self::GpuTemp,
    ];

    /// Returns the stable token stored in `app.txt`.
    #[must_use]
    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Clock => "clock",
            Self::DeviceBattery => "battery",
            Self::CpuLoad => "cpu_load",
            Self::RamUsage => "ram",
            Self::GpuTemp => "gpu_temp",
        }
    }

    /// Returns whether reading this metric requires periodic OS polling.
    #[must_use]
    pub const fn needs_polling(self) -> bool {
        matches!(self, Self::CpuLoad | Self::RamUsage | Self::GpuTemp)
    }
}

impl FromStr for OledMetric {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "clock" => Ok(Self::Clock),
            "battery" => Ok(Self::DeviceBattery),
            "cpu_load" => Ok(Self::CpuLoad),
            "ram" => Ok(Self::RamUsage),
            "gpu_temp" => Ok(Self::GpuTemp),
            _ => Err(()),
        }
    }
}

/// How often polled metrics (CPU, RAM, GPU) refresh on the OLED display.
///
/// The fastest rate is 2 seconds to keep background work light.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum OledInterval {
    /// Refresh every 2 seconds (default).
    #[default]
    Ms2000,
    /// Refresh every 5 seconds.
    Ms5000,
    /// Refresh every 10 seconds.
    Ms10000,
}

impl OledInterval {
    /// Every interval offered in the UI, fastest first.
    pub const ALL: [Self; 3] = [Self::Ms2000, Self::Ms5000, Self::Ms10000];

    /// Returns the interval as a [`Duration`].
    #[must_use]
    pub const fn as_duration(self) -> Duration {
        Duration::from_millis(self.as_millis())
    }

    /// Returns the interval in milliseconds.
    #[must_use]
    pub const fn as_millis(self) -> u64 {
        match self {
            Self::Ms2000 => 2_000,
            Self::Ms5000 => 5_000,
            Self::Ms10000 => 10_000,
        }
    }

    /// Parses a millisecond value saved in `app.txt`.
    #[must_use]
    pub const fn from_millis(ms: u64) -> Option<Self> {
        match ms {
            2_000 => Some(Self::Ms2000),
            5_000 => Some(Self::Ms5000),
            10_000 => Some(Self::Ms10000),
            _ => None,
        }
    }
}

impl fmt::Display for OledInterval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} s", self.as_millis() / 1_000)
    }
}

/// How often the device worker must wake to keep an OLED display fresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OledCadence {
    /// Display is off or has no metrics; 0 wakeups.
    Off,
    /// Only event-driven metrics (e.g. device battery); redraws on events plus
    /// a slow [`OLED_SHIFT_INTERVAL`] timer for burn-in protection.
    EventOnly,
    /// Clock (and optionally battery) only; wake once per minute at the minute boundary.
    Minute,
    /// At least one polled metric (CPU, RAM, GPU); wake at `interval`.
    Poll(Duration),
}

/// Per-device OLED live display settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OledConfig {
    /// Whether MyGearPanel draws live stats on the keyboard's OLED display.
    pub enabled: bool,
    /// Refresh cadence for polled metrics (CPU, RAM, GPU).
    pub interval: OledInterval,
    metrics: Vec<OledMetric>,
}

impl Default for OledConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval: OledInterval::Ms2000,
            metrics: vec![
                OledMetric::Clock,
                OledMetric::DeviceBattery,
                OledMetric::CpuLoad,
                OledMetric::RamUsage,
            ],
        }
    }
}

impl OledConfig {
    /// Creates an [`OledConfig`], deduplicating `metrics` and clamping to
    /// [`MAX_ACTIVE_METRICS`].
    #[must_use]
    pub fn new(enabled: bool, interval: OledInterval, metrics: Vec<OledMetric>) -> Self {
        let mut config = Self {
            enabled,
            interval,
            metrics: Vec::new(),
        };
        config.set_metrics(metrics);
        config
    }

    /// Returns the active metrics in display order (at most [`MAX_ACTIVE_METRICS`]).
    #[must_use]
    pub fn metrics(&self) -> &[OledMetric] {
        &self.metrics
    }

    /// Replaces the active metrics, preserving order, dropping duplicates and
    /// clamping to [`MAX_ACTIVE_METRICS`].
    pub fn set_metrics(&mut self, metrics: impl IntoIterator<Item = OledMetric>) {
        self.metrics.clear();
        for metric in metrics {
            if self.metrics.len() >= MAX_ACTIVE_METRICS {
                break;
            }
            if !self.metrics.contains(&metric) {
                self.metrics.push(metric);
            }
        }
    }

    /// Returns whether `metric` is enabled.
    #[must_use]
    pub fn contains(&self, metric: OledMetric) -> bool {
        self.metrics.contains(&metric)
    }

    /// Toggles `metric` on or off; returns `false` if already at
    /// [`MAX_ACTIVE_METRICS`] and `metric` could not be added.
    pub fn toggle_metric(&mut self, metric: OledMetric) -> bool {
        if let Some(index) = self.metrics.iter().position(|&item| item == metric) {
            self.metrics.remove(index);
            return true;
        }
        if self.metrics.len() >= MAX_ACTIVE_METRICS {
            return false;
        }
        self.metrics.push(metric);
        true
    }

    /// Returns the wakeup cadence needed for this configuration.
    #[must_use]
    pub fn cadence(&self) -> OledCadence {
        if !self.enabled || self.metrics.is_empty() {
            return OledCadence::Off;
        }
        if self.metrics.iter().any(|metric| metric.needs_polling()) {
            OledCadence::Poll(self.interval.as_duration())
        } else if self.contains(OledMetric::Clock) {
            OledCadence::Minute
        } else {
            OledCadence::EventOnly
        }
    }
}

/// Live values rendered onto the 128×40 OLED bitmap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OledSnapshot {
    /// NVIDIA GPU temperature in degrees Celsius.
    pub gpu_temp_c: Option<i16>,
    /// Overall CPU utilization in percent (`0..=100`).
    pub cpu_load_percent: Option<u8>,
    /// Physical memory usage in percent (`0..=100`).
    pub ram_percent: Option<u8>,
    /// Battery percentage of a connected MyGearPanel device.
    pub device_battery_percent: Option<u8>,
    /// Local wall-clock `(hour, minute)`.
    pub clock: Option<(u8, u8)>,
}

/// What MyGearPanel drew last on the OLED display of a device, for its page.
/// Another program may have drawn on the display since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OledPicture {
    /// The device with the display.
    pub device: DeviceKey,
    /// The dots, as [`render_oled_frame_shifted`] returns them.
    pub dots: Box<[u8; OLED_BITMAP_LEN]>,
}

/// Renders `config` and `snapshot` into a 128×40 row-major MSB-first monochrome
/// bitmap, shifted by `OLED_SHIFT_OFFSETS[shift_step % len]` inside the free
/// margins to protect the OLED against burn-in.
#[must_use]
pub fn render_oled_frame_shifted(
    config: &OledConfig,
    snapshot: &OledSnapshot,
    shift_step: usize,
) -> [u8; OLED_BITMAP_LEN] {
    let (dx, dy) = OLED_SHIFT_OFFSETS[shift_step % OLED_SHIFT_OFFSETS.len()];
    render_into_bitmap(config, snapshot, dx, dy).pixels
}

/// Renders `config` and `snapshot` with pixel offset `(dx, dy)`.
fn render_into_bitmap(
    config: &OledConfig,
    snapshot: &OledSnapshot,
    dx: isize,
    dy: isize,
) -> Bitmap {
    let mut canvas = Bitmap::new();
    let labels: Vec<String> = config
        .metrics()
        .iter()
        .map(|&metric| format_metric(metric, snapshot))
        .collect();
    match labels.as_slice() {
        [] => {}
        [only] => {
            let scale = if text_width(only, 2) + 4 <= OLED_WIDTH {
                2
            } else {
                1
            };
            let width = text_width(only, scale);
            let height = GLYPH_HEIGHT * scale;
            let x = OLED_WIDTH.saturating_sub(width) / 2;
            let y = OLED_HEIGHT.saturating_sub(height) / 2;
            canvas.draw_text(shift(x, dx), shift(y, dy), only, scale);
        }
        [top, bottom] => {
            let x_top = OLED_WIDTH.saturating_sub(text_width(top, 1)) / 2;
            let x_bottom = OLED_WIDTH.saturating_sub(text_width(bottom, 1)) / 2;
            canvas.draw_text(shift(x_top, dx), shift(8, dy), top, 1);
            canvas.draw_text(shift(x_bottom, dx), shift(25, dy), bottom, 1);
        }
        many => {
            // Subtle vertical divider between the two 62-pixel columns.
            let divider_x = shift(63, dx);
            for y in 4..36 {
                canvas.set_pixel_signed(divider_x, shift(y, dy));
            }
            let slots = [(2, 6), (66, 6), (2, 24), (66, 24)];
            for (text, (x, y)) in many.iter().zip(slots) {
                canvas.draw_text(shift(x, dx), shift(y, dy), text, 1);
            }
        }
    }
    canvas
}

/// Adds a small burn-in shift `delta` to an unsigned base coordinate.
fn shift(base: usize, delta: isize) -> isize {
    isize::try_from(base).unwrap_or(0) + delta
}

/// Height of one unscaled glyph in pixels.
const GLYPH_HEIGHT: usize = 7;

/// Width of one unscaled glyph in pixels (excluding inter-character spacing).
const GLYPH_WIDTH: usize = 5;

/// Horizontal advance per unscaled character (`5` glyph + `1` gap).
const GLYPH_ADVANCE: usize = 6;

/// Formats one metric value compactly for a 62-pixel OLED column.
fn format_metric(metric: OledMetric, snapshot: &OledSnapshot) -> String {
    match metric {
        OledMetric::Clock => match snapshot.clock {
            Some((hour, minute)) => format!("{hour:02}:{minute:02}"),
            None => "--:--".to_owned(),
        },
        OledMetric::DeviceBattery => match snapshot.device_battery_percent {
            Some(percent) => format!("BAT {percent}%"),
            None => "BAT --%".to_owned(),
        },
        OledMetric::CpuLoad => match snapshot.cpu_load_percent {
            Some(percent) => format!("CPU {percent}%"),
            None => "CPU --%".to_owned(),
        },
        OledMetric::RamUsage => match snapshot.ram_percent {
            Some(percent) => format!("RAM {percent}%"),
            None => "RAM --%".to_owned(),
        },
        OledMetric::GpuTemp => match snapshot.gpu_temp_c {
            Some(temp) => format!("GPU {temp}°C"),
            None => "GPU --°C".to_owned(),
        },
    }
}

/// Returns the pixel width of `text` drawn at integer `scale`.
fn text_width(text: &str, scale: usize) -> usize {
    let count = text.chars().count();
    if count == 0 {
        0
    } else {
        (count * GLYPH_ADVANCE - 1) * scale
    }
}

/// 128×40 row-major MSB-first 1-bit pixel buffer.
struct Bitmap {
    pixels: [u8; OLED_BITMAP_LEN],
    clipped: usize,
}

impl Bitmap {
    const fn new() -> Self {
        Self {
            pixels: [0_u8; OLED_BITMAP_LEN],
            clipped: 0,
        }
    }

    fn set_pixel_signed(&mut self, x: isize, y: isize) {
        let Ok(x) = usize::try_from(x) else {
            self.clipped += 1;
            return;
        };
        let Ok(y) = usize::try_from(y) else {
            self.clipped += 1;
            return;
        };
        if x < OLED_WIDTH && y < OLED_HEIGHT {
            let index = y * (OLED_WIDTH / 8) + (x / 8);
            self.pixels[index] |= 0x80 >> (x % 8);
        } else {
            self.clipped += 1;
        }
    }

    fn draw_text(&mut self, start_x: isize, start_y: isize, text: &str, scale: usize) {
        let mut cursor_x = start_x;
        let scale_signed = isize::try_from(scale).unwrap_or(1);
        let advance = isize::try_from(GLYPH_ADVANCE * scale).unwrap_or(0);
        for ch in text.chars() {
            let rows = glyph(ch);
            for (row_idx, &bits) in rows.iter().enumerate() {
                let row_offset = isize::try_from(row_idx).unwrap_or(0) * scale_signed;
                for col_idx in 0..GLYPH_WIDTH {
                    if (bits >> (GLYPH_WIDTH - 1 - col_idx)) & 1 != 0 {
                        let col_offset = isize::try_from(col_idx).unwrap_or(0) * scale_signed;
                        for dy in 0..scale_signed {
                            for dx in 0..scale_signed {
                                self.set_pixel_signed(
                                    cursor_x + col_offset + dx,
                                    start_y + row_offset + dy,
                                );
                            }
                        }
                    }
                }
            }
            cursor_x += advance;
        }
    }
}

/// Returns a 5×7 monochrome glyph (bits `4..=0` from left to right).
const fn glyph(ch: char) -> [u8; GLYPH_HEIGHT] {
    match ch {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '°' => [0x06, 0x09, 0x09, 0x06, 0x00, 0x00, 0x00],
        _ => [0x00; GLYPH_HEIGHT],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oled_config_toggle_enforces_maximum_of_four_metrics() {
        let mut config = OledConfig::default();
        assert_eq!(config.metrics().len(), 4);

        // Fifth metric cannot be enabled until another is turned off.
        assert!(!config.toggle_metric(OledMetric::GpuTemp));
        assert_eq!(config.metrics().len(), 4);

        assert!(config.toggle_metric(OledMetric::Clock));
        assert_eq!(config.metrics().len(), 3);
        assert!(config.toggle_metric(OledMetric::GpuTemp));
        assert!(config.contains(OledMetric::GpuTemp));
    }

    #[test]
    fn oled_config_cadence_matches_stay_light_rules() {
        let off = OledConfig::default();
        assert_eq!(off.cadence(), OledCadence::Off);

        let battery_only =
            OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::DeviceBattery]);
        assert_eq!(battery_only.cadence(), OledCadence::EventOnly);

        let clock_and_battery = OledConfig::new(
            true,
            OledInterval::Ms2000,
            vec![OledMetric::Clock, OledMetric::DeviceBattery],
        );
        assert_eq!(clock_and_battery.cadence(), OledCadence::Minute);

        let with_gpu = OledConfig::new(
            true,
            OledInterval::Ms5000,
            vec![OledMetric::Clock, OledMetric::GpuTemp],
        );
        assert_eq!(
            with_gpu.cadence(),
            OledCadence::Poll(Duration::from_secs(5))
        );
    }

    #[test]
    fn render_oled_frame_with_no_metrics_is_blank() {
        let config = OledConfig::new(true, OledInterval::Ms2000, Vec::new());

        let frame = render_oled_frame_shifted(&config, &OledSnapshot::default(), 0);

        assert!(frame.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn render_oled_frame_draws_all_four_quadrants_and_is_deterministic() {
        let config = OledConfig::new(
            true,
            OledInterval::Ms2000,
            vec![
                OledMetric::GpuTemp,
                OledMetric::CpuLoad,
                OledMetric::RamUsage,
                OledMetric::DeviceBattery,
            ],
        );
        let snapshot = OledSnapshot {
            gpu_temp_c: Some(62),
            cpu_load_percent: Some(24),
            ram_percent: Some(48),
            device_battery_percent: Some(85),
            clock: None,
        };

        let first = render_oled_frame_shifted(&config, &snapshot, 0);
        let second = render_oled_frame_shifted(&config, &snapshot, 0);

        assert_eq!(first, second);
        let lit_in = |mut rows: std::ops::Range<usize>, cols: std::ops::Range<usize>| -> bool {
            rows.any(|y| cols.clone().any(|byte_x| first[y * 16 + byte_x] != 0))
        };
        assert!(lit_in(0..20, 0..8), "top-left quadrant should have pixels");
        assert!(
            lit_in(0..20, 8..16),
            "top-right quadrant should have pixels"
        );
        assert!(
            lit_in(20..40, 0..8),
            "bottom-left quadrant should have pixels"
        );
        assert!(
            lit_in(20..40, 8..16),
            "bottom-right quadrant should have pixels"
        );
    }

    #[test]
    fn render_oled_frame_draws_placeholders_for_missing_values() {
        let config = OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::GpuTemp]);

        let frame = render_oled_frame_shifted(&config, &OledSnapshot::default(), 0);

        assert!(frame.iter().any(|&byte| byte != 0));
    }

    #[test]
    fn render_oled_frame_shifts_pixels_and_never_clips_any_layout() {
        let worst_case = OledSnapshot {
            gpu_temp_c: Some(105),
            cpu_load_percent: Some(100),
            ram_percent: Some(100),
            device_battery_percent: Some(100),
            clock: Some((23, 59)),
        };
        let layouts = [
            vec![OledMetric::GpuTemp],
            vec![OledMetric::Clock],
            vec![OledMetric::GpuTemp, OledMetric::DeviceBattery],
            vec![
                OledMetric::GpuTemp,
                OledMetric::CpuLoad,
                OledMetric::RamUsage,
            ],
            vec![
                OledMetric::GpuTemp,
                OledMetric::CpuLoad,
                OledMetric::RamUsage,
                OledMetric::DeviceBattery,
            ],
        ];
        for metrics in layouts {
            let config = OledConfig::new(true, OledInterval::Ms2000, metrics.clone());
            let mut frames = Vec::new();
            for (step, &(dx, dy)) in OLED_SHIFT_OFFSETS.iter().enumerate() {
                let bitmap = render_into_bitmap(&config, &worst_case, dx, dy);
                assert_eq!(
                    bitmap.clipped, 0,
                    "layout {metrics:?} clipped at shift step {step} ({dx}, {dy})"
                );
                frames.push(render_oled_frame_shifted(&config, &worst_case, step));
            }
            for pair in frames.windows(2) {
                assert_ne!(
                    pair[0], pair[1],
                    "layout {metrics:?} did not move between consecutive shift steps"
                );
            }
        }
    }
}
