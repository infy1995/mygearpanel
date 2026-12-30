//! 128×40 monochrome OLED display configuration and bitmap renderer.
//!
//! Pure safe Rust with a compact built-in 5×7 pixel font, 7-pixel-tall metric
//! icons and zero external crates. Produces row-major MSB-first 640-byte
//! monochrome bitmaps (`1` = lit pixel).

use std::fmt;
use std::str::FromStr;
use std::time::{Duration, Instant};

use mygearpanel_core::DeviceKind;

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

/// How often the OLED battery slot cycles to the next connected device when
/// two or more connected devices report a battery level and no polled metric
/// is active.
pub const OLED_BATTERY_CYCLE_INTERVAL: Duration = Duration::from_secs(5);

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

/// Height of one unscaled glyph in pixels.
const GLYPH_HEIGHT: usize = 7;

/// Width of one unscaled glyph in pixels (excluding inter-character spacing).
const GLYPH_WIDTH: usize = 5;

/// Horizontal advance per unscaled character (`5` glyph + `1` gap).
const GLYPH_ADVANCE: usize = 6;

/// Maximum characters per line in the Now Playing layout (`19 * 6 - 1 = 113 px`
/// at `x = 12`, leaving a 2 px burn-in shift margin on the right edge).
const NOW_PLAYING_MAX_CHARS: usize = 19;

/// Pixel width of the Now Playing text viewport (`19 * 6 - 1 = 113 px`).
const NOW_PLAYING_TEXT_WIDTH: usize = NOW_PLAYING_MAX_CHARS * GLYPH_ADVANCE - 1;

/// Pause at the beginning of a long track before the one-shot scroll begins.
pub const NOW_PLAYING_SCROLL_START_PAUSE: Duration = Duration::from_millis(1_500);

/// Interval between scroll steps during the one-shot pass (10 FPS).
pub const NOW_PLAYING_SCROLL_STEP_INTERVAL: Duration = Duration::from_millis(100);

/// Horizontal step in pixels per scroll tick (`2 px / 100 ms = 20 px/s`).
const NOW_PLAYING_SCROLL_STEP_PX: usize = 2;

/// Pause at the end of the one-shot scroll before snapping back to rest.
pub const NOW_PLAYING_SCROLL_END_PAUSE: Duration = Duration::from_millis(1_500);

/// Maximum horizontal scroll distance in pixels so very long titles still end
/// quickly.
const NOW_PLAYING_MAX_SCROLL_PX: usize = 360;

/// Play sign glyph character used in the Now Playing layout.
const PLAY_GLYPH: char = '\u{25B6}';

/// Pause sign glyph character used in the Now Playing layout.
const PAUSE_GLYPH: char = '\u{23F8}';

/// Ellipsis glyph character appended when a track title or artist is truncated.
const ELLIPSIS_GLYPH: char = '\u{2026}';

/// One metric that can be displayed on the keyboard's OLED screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OledMetric {
    /// Local wall-clock time (`HH:MM`).
    Clock,
    /// Battery level of a connected MyGearPanel device (`85%`).
    DeviceBattery,
    /// Overall CPU utilization and temperature (`24% 58°C`).
    CpuLoad,
    /// Physical memory usage (`48%`).
    RamUsage,
    /// NVIDIA GPU utilization and temperature (`71% 62°C`).
    GpuTemp,
    /// Currently playing media track from Windows media controls.
    NowPlaying,
}

impl OledMetric {
    /// Every metric in UI display order.
    pub const ALL: [Self; 6] = [
        Self::Clock,
        Self::DeviceBattery,
        Self::CpuLoad,
        Self::RamUsage,
        Self::GpuTemp,
        Self::NowPlaying,
    ];

    /// Returns the stable token stored in `app.ini`.
    #[must_use]
    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Clock => "clock",
            Self::DeviceBattery => "battery",
            Self::CpuLoad => "cpu_load",
            Self::RamUsage => "ram",
            Self::GpuTemp => "gpu_temp",
            Self::NowPlaying => "now_playing",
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
            "now_playing" => Ok(Self::NowPlaying),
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

    /// Parses a millisecond value saved in `app.ini`.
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
    /// Only event-driven metrics (e.g. device battery or now playing); redraws
    /// on events plus a slow [`OLED_SHIFT_INTERVAL`] timer for burn-in
    /// protection.
    EventOnly,
    /// Clock (and optionally battery/now playing) only; wake once per minute at
    /// the minute boundary.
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

    /// Returns the number of active stat metrics (excluding [`OledMetric::NowPlaying`],
    /// which temporarily replaces the stats while media is playing).
    #[must_use]
    pub fn stat_count(&self) -> usize {
        self.metrics
            .iter()
            .filter(|&&metric| metric != OledMetric::NowPlaying)
            .count()
    }

    /// Replaces the active metrics, preserving order, dropping duplicates and
    /// clamping regular stat metrics to [`MAX_ACTIVE_METRICS`].
    /// [`OledMetric::NowPlaying`] does not count toward [`MAX_ACTIVE_METRICS`].
    pub fn set_metrics(&mut self, metrics: impl IntoIterator<Item = OledMetric>) {
        self.metrics.clear();
        let mut stats = 0;
        for metric in metrics {
            if self.metrics.contains(&metric) {
                continue;
            }
            if metric != OledMetric::NowPlaying {
                if stats >= MAX_ACTIVE_METRICS {
                    continue;
                }
                stats += 1;
            }
            self.metrics.push(metric);
        }
    }

    /// Returns whether `metric` is enabled.
    #[must_use]
    pub fn contains(&self, metric: OledMetric) -> bool {
        self.metrics.contains(&metric)
    }

    /// Toggles `metric` on or off; returns `false` if `metric` is a regular
    /// stat and [`MAX_ACTIVE_METRICS`] stats are already active.
    pub fn toggle_metric(&mut self, metric: OledMetric) -> bool {
        if let Some(index) = self.metrics.iter().position(|&item| item == metric) {
            self.metrics.remove(index);
            return true;
        }
        if metric != OledMetric::NowPlaying && self.stat_count() >= MAX_ACTIVE_METRICS {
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

/// Whether a media session is playing or paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OledPlaybackState {
    /// Media is actively playing.
    Playing,
    /// Media is paused.
    Paused,
}

/// Currently playing track shown on an OLED display.
///
/// `Debug` omits `title` and `artist` so track names never reach logs.
#[derive(Clone, PartialEq, Eq)]
pub struct OledNowPlaying {
    /// Track title.
    pub title: String,
    /// Artist name (may be empty).
    pub artist: String,
    /// Playback state (playing or paused).
    pub state: OledPlaybackState,
}

impl OledNowPlaying {
    /// Returns whether at least one of title or artist has visible text.
    #[must_use]
    pub fn has_text(&self) -> bool {
        !self.title.trim().is_empty() || !self.artist.trim().is_empty()
    }
}

impl fmt::Debug for OledNowPlaying {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OledNowPlaying")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// Battery value displayed in the OLED battery slot: rendered with the icon of
/// the device, its number when several share a kind, and the percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OledBattery {
    /// Kind of device.
    pub kind: DeviceKind,
    /// 1-based index when two or more known battery devices share `kind`,
    /// or `None` when `kind` is unique.
    pub same_kind_index: Option<u8>,
    /// Battery percentage (`0..=100`).
    pub percent: u8,
}

/// Live values rendered onto the 128×40 OLED bitmap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OledSnapshot {
    /// NVIDIA GPU temperature in degrees Celsius.
    pub gpu_temp_c: Option<i16>,
    /// NVIDIA GPU utilization in percent (`0..=100`).
    pub gpu_load_percent: Option<u8>,
    /// Overall CPU utilization in percent (`0..=100`).
    pub cpu_load_percent: Option<u8>,
    /// CPU temperature in degrees Celsius, if available.
    pub cpu_temp_c: Option<i16>,
    /// Physical memory usage in percent (`0..=100`).
    pub ram_percent: Option<u8>,
    /// Battery of a connected MyGearPanel device.
    pub device_battery: Option<OledBattery>,
    /// Local wall-clock `(hour, minute)`.
    pub clock: Option<(u8, u8)>,
    /// Currently playing media track from Windows media controls.
    pub now_playing: Option<OledNowPlaying>,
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

/// One-shot horizontal scroll state for a long Now Playing track title or
/// artist. Starts when a long track begins playing, scrolls once to the end,
/// pauses briefly and stops (zero wakeups afterwards).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NowPlayingScroll {
    max_px: usize,
    phase: ScrollPhase,
    next_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScrollPhase {
    /// Showing the resting start of the track before scrolling begins.
    StartPause,
    /// Scrolling horizontally by `px` pixels (`1..=max_px`).
    Moving(usize),
    /// Holding at the end (`max_px`) before returning to the resting view.
    EndPause,
}

impl NowPlayingScroll {
    /// Starts a one-shot scroll pass for `track` at `now`, or returns `None`
    /// if `track` is not playing or already fits without truncation.
    #[must_use]
    pub fn start(track: &OledNowPlaying, now: Instant) -> Option<Self> {
        if track.state != OledPlaybackState::Playing {
            return None;
        }
        let max_px = now_playing_overflow_px(track);
        if max_px == 0 {
            return None;
        }
        Some(Self {
            max_px,
            phase: ScrollPhase::StartPause,
            next_at: now + NOW_PLAYING_SCROLL_START_PAUSE,
        })
    }

    /// Returns the current horizontal scroll offset in pixels, or `None` while
    /// showing the resting truncated view.
    #[must_use]
    pub const fn offset(self) -> Option<usize> {
        match self.phase {
            ScrollPhase::StartPause => None,
            ScrollPhase::Moving(px) => Some(px),
            ScrollPhase::EndPause => Some(self.max_px),
        }
    }

    /// Returns when the next scroll step is due.
    #[must_use]
    pub const fn next_due(self) -> Instant {
        self.next_at
    }

    /// Advances the animation at `now`; returns `false` once the one-shot pass
    /// has finished and should be cleared.
    pub fn advance(&mut self, now: Instant) -> bool {
        if now < self.next_at {
            return true;
        }
        match self.phase {
            ScrollPhase::StartPause => {
                let first = NOW_PLAYING_SCROLL_STEP_PX.min(self.max_px);
                self.phase = ScrollPhase::Moving(first);
                self.next_at = now + NOW_PLAYING_SCROLL_STEP_INTERVAL;
                true
            }
            ScrollPhase::Moving(px) if px < self.max_px => {
                let next = (px + NOW_PLAYING_SCROLL_STEP_PX).min(self.max_px);
                self.phase = ScrollPhase::Moving(next);
                self.next_at = now + NOW_PLAYING_SCROLL_STEP_INTERVAL;
                true
            }
            ScrollPhase::Moving(_) => {
                self.phase = ScrollPhase::EndPause;
                self.next_at = now + NOW_PLAYING_SCROLL_END_PAUSE;
                true
            }
            ScrollPhase::EndPause => false,
        }
    }
}

/// Returns how many pixels the longer of `track`'s title or artist overflows
/// the Now Playing viewport, capped to keep one-shot scrolling brief.
#[must_use]
pub fn now_playing_overflow_px(track: &OledNowPlaying) -> usize {
    let title = normalize_oled_text(&track.title);
    let artist = normalize_oled_text(&track.artist);
    let title_overflow = text_width(&title, 1).saturating_sub(NOW_PLAYING_TEXT_WIDTH);
    let artist_overflow = text_width(&artist, 1).saturating_sub(NOW_PLAYING_TEXT_WIDTH);
    title_overflow
        .max(artist_overflow)
        .min(NOW_PLAYING_MAX_SCROLL_PX)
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
    render_oled_frame_scrolled(config, snapshot, shift_step, None)
}

/// Renders `config` and `snapshot` like [`render_oled_frame_shifted`], with an
/// optional horizontal `scroll_px` offset for a one-shot Now Playing pass.
#[must_use]
pub fn render_oled_frame_scrolled(
    config: &OledConfig,
    snapshot: &OledSnapshot,
    shift_step: usize,
    scroll_px: Option<usize>,
) -> [u8; OLED_BITMAP_LEN] {
    let (dx, dy) = OLED_SHIFT_OFFSETS[shift_step % OLED_SHIFT_OFFSETS.len()];
    render_into_bitmap(config, snapshot, dx, dy, scroll_px).pixels
}

/// Renders `config` and `snapshot` with pixel offset `(dx, dy)` and optional
/// horizontal Now Playing scroll offset.
fn render_into_bitmap(
    config: &OledConfig,
    snapshot: &OledSnapshot,
    dx: isize,
    dy: isize,
    scroll_px: Option<usize>,
) -> Bitmap {
    let mut canvas = Bitmap::new();
    if config.contains(OledMetric::NowPlaying)
        && let Some(track) = snapshot
            .now_playing
            .as_ref()
            .filter(|track| track.has_text())
    {
        draw_now_playing(&mut canvas, track, dx, dy, scroll_px);
        return canvas;
    }

    let stat_metrics: Vec<OledMetric> = config
        .metrics()
        .iter()
        .copied()
        .filter(|&metric| metric != OledMetric::NowPlaying)
        .collect();
    // Only two values below each other have room for "°C": a single one is drawn
    // twice as large, and four share the width.
    let compact = stat_metrics.len() != 2;
    let cells: Vec<OledCell> = stat_metrics
        .into_iter()
        .map(|metric| format_metric_cell(metric, snapshot, compact))
        .collect();
    match cells.as_slice() {
        [] => {}
        [only] => {
            let scale = if only.width(2) + 4 <= OLED_WIDTH {
                2
            } else {
                1
            };
            let width = only.width(scale);
            let height = GLYPH_HEIGHT * scale;
            let x = OLED_WIDTH.saturating_sub(width) / 2;
            let y = OLED_HEIGHT.saturating_sub(height) / 2;
            only.draw(&mut canvas, shift(x, dx), shift(y, dy), scale);
        }
        [top, bottom] => {
            let x_top = OLED_WIDTH.saturating_sub(top.width(1)) / 2;
            let x_bottom = OLED_WIDTH.saturating_sub(bottom.width(1)) / 2;
            top.draw(&mut canvas, shift(x_top, dx), shift(8, dy), 1);
            bottom.draw(&mut canvas, shift(x_bottom, dx), shift(25, dy), 1);
        }
        many => {
            let slots = [(2, 6), (66, 6), (2, 24), (66, 24)];
            for (cell, (x, y)) in many.iter().zip(slots) {
                cell.draw(&mut canvas, shift(x, dx), shift(y, dy), 1);
            }
        }
    }
    canvas
}

/// Draws the 128×40 Now Playing layout: play/pause sign on the left, title on
/// top and artist below (or a single vertically centred line if one is empty).
/// When `scroll_px` is `Some`, overflowing lines are scrolled horizontally
/// inside the clipped text viewport; when `None`, they are cleanly truncated
/// with an ellipsis.
fn draw_now_playing(
    canvas: &mut Bitmap,
    track: &OledNowPlaying,
    dx: isize,
    dy: isize,
    scroll_px: Option<usize>,
) {
    let icon = match track.state {
        OledPlaybackState::Playing => PLAY_GLYPH,
        OledPlaybackState::Paused => PAUSE_GLYPH,
    };
    let full_title = normalize_oled_text(&track.title);
    let full_artist = normalize_oled_text(&track.artist);
    let icon_str = icon.to_string();
    let clip_left = shift(12, dx);
    let clip_right = shift(12 + NOW_PLAYING_TEXT_WIDTH, dx);
    let draw_line = |canvas: &mut Bitmap, y: usize, full: &str| {
        if let Some(offset) = scroll_px {
            let overflow = text_width(full, 1).saturating_sub(NOW_PLAYING_TEXT_WIDTH);
            let applied = isize::try_from(offset.min(overflow)).unwrap_or(0);
            canvas.draw_text_clipped(
                clip_left - applied,
                shift(y, dy),
                full,
                clip_left,
                clip_right,
            );
        } else {
            let truncated = truncate_oled_text(full, NOW_PLAYING_MAX_CHARS);
            canvas.draw_text(clip_left, shift(y, dy), &truncated, 1);
        }
    };
    match (full_title.is_empty(), full_artist.is_empty()) {
        (false, false) => {
            canvas.draw_text(shift(3, dx), shift(8, dy), &icon_str, 1);
            draw_line(canvas, 8, &full_title);
            draw_line(canvas, 24, &full_artist);
        }
        (false, true) => {
            canvas.draw_text(shift(3, dx), shift(16, dy), &icon_str, 1);
            draw_line(canvas, 16, &full_title);
        }
        (true, false) => {
            canvas.draw_text(shift(3, dx), shift(16, dy), &icon_str, 1);
            draw_line(canvas, 16, &full_artist);
        }
        (true, true) => {}
    }
}

/// Normalizes track text for the 5×7 OLED font: folds common Latin diacritics
/// (such as Polish and European accents) and typographic punctuation to ASCII,
/// strips combining marks and collapses whitespace.
fn normalize_oled_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = true;
    for ch in text.chars() {
        if ('\u{0300}'..='\u{036F}').contains(&ch) {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }
        prev_space = false;
        match fold_non_ascii(ch) {
            Some(replacement) => out.push_str(replacement),
            None => out.push(ch),
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Truncates `text` to at most `max_chars` characters, appending an ellipsis
/// glyph when shortened.
fn truncate_oled_text(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars == 0 {
        return String::new();
    }
    let mut truncated: String = text.chars().take(max_chars - 1).collect();
    while truncated.ends_with(' ') {
        truncated.pop();
    }
    truncated.push(ELLIPSIS_GLYPH);
    truncated
}

/// Maps common non-ASCII Latin characters (including Polish diacritics) and
/// typographic punctuation to readable ASCII equivalents for the 5×7 OLED font.
const fn fold_non_ascii(ch: char) -> Option<&'static str> {
    match ch {
        // Polish diacritics.
        'Ą' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' => Some("A"),
        'ą' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' => Some("a"),
        'Ć' | 'Ç' | 'Č' | 'Ĉ' => Some("C"),
        'ć' | 'ç' | 'č' | 'ĉ' => Some("c"),
        'Ę' | 'È' | 'É' | 'Ê' | 'Ë' | 'Ě' | 'Ē' | 'Ĕ' => Some("E"),
        'ę' | 'è' | 'é' | 'ê' | 'ë' | 'ě' | 'ē' | 'ĕ' => Some("e"),
        'Ł' | 'Ĺ' | 'Ļ' | 'Ľ' => Some("L"),
        'ł' | 'ĺ' | 'ļ' | 'ľ' => Some("l"),
        'Ń' | 'Ñ' | 'Ň' | 'Ņ' => Some("N"),
        'ń' | 'ñ' | 'ň' | 'ņ' => Some("n"),
        'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ő' | 'Ō' => Some("O"),
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' | 'ő' | 'ō' => Some("o"),
        'Ś' | 'Š' | 'Ş' | 'Ŝ' => Some("S"),
        'ś' | 'š' | 'ş' | 'ŝ' => Some("s"),
        'Ź' | 'Ż' | 'Ž' => Some("Z"),
        'ź' | 'ż' | 'ž' => Some("z"),
        // Other common European Latin letters.
        'Ď' | 'Đ' => Some("D"),
        'ď' | 'đ' => Some("d"),
        'Ğ' | 'Ĝ' | 'Ģ' => Some("G"),
        'ğ' | 'ĝ' | 'ģ' => Some("g"),
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' | 'İ' => Some("I"),
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => Some("i"),
        'Ř' | 'Ŕ' => Some("R"),
        'ř' | 'ŕ' => Some("r"),
        'Ť' | 'Ţ' => Some("T"),
        'ť' | 'ţ' => Some("t"),
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ů' | 'Ű' | 'Ū' => Some("U"),
        'ù' | 'ú' | 'û' | 'ü' | 'ů' | 'ű' | 'ū' => Some("u"),
        'Ý' | 'Ÿ' => Some("Y"),
        'ý' | 'ÿ' => Some("y"),
        'ß' => Some("ss"),
        'Æ' => Some("AE"),
        'æ' => Some("ae"),
        'Œ' => Some("OE"),
        'œ' => Some("oe"),
        // Typographic punctuation common in track titles.
        '‘' | '’' | '‚' | '′' => Some("'"),
        '“' | '”' | '„' | '«' | '»' | '″' => Some("\""),
        '–' | '—' | '−' | '‐' | '‑' | '·' | '•' => Some("-"),
        '×' => Some("x"),
        _ => None,
    }
}

/// Adds a small burn-in shift `delta` to an unsigned base coordinate.
fn shift(base: usize, delta: isize) -> isize {
    isize::try_from(base).unwrap_or(0) + delta
}

/// Compact 7-pixel-tall monochrome icon drawn next to an OLED metric value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OledIcon {
    width: usize,
    rows: [u16; GLYPH_HEIGHT],
}

/// 7×7 clock icon (round face with 12-to-3 hands).
const CLOCK_ICON: OledIcon = OledIcon {
    width: 7,
    rows: [
        0b001_1100, 0b010_0010, 0b100_1001, 0b100_1101, 0b100_0001, 0b010_0010, 0b001_1100,
    ],
};

/// 9×7 battery cell icon (horizontal outline, charge bar and positive terminal).
const BATTERY_ICON: OledIcon = OledIcon {
    width: 9,
    rows: [0x000, 0x1FE, 0x103, 0x17B, 0x103, 0x1FE, 0x000],
};

/// 7×7 mouse icon (buttons, scroll wheel and body).
const MOUSE_ICON: OledIcon = OledIcon {
    width: 7,
    rows: [
        0b001_1100, 0b010_1010, 0b010_1010, 0b011_1110, 0b010_0010, 0b010_0010, 0b001_1100,
    ],
};

/// 7×7 headset icon (headband and earcups).
const HEADSET_ICON: OledIcon = OledIcon {
    width: 7,
    rows: [
        0b001_1100, 0b010_0010, 0b100_0001, 0b110_0011, 0b110_0011, 0b110_0011, 0b010_0010,
    ],
};

/// 9×7 keyboard icon (frame, two key rows and spacebar).
const KEYBOARD_ICON: OledIcon = OledIcon {
    width: 9,
    rows: [
        0b0_0000_0000,
        0b1_1111_1111,
        0b1_0101_0101,
        0b1_0101_0101,
        0b1_0011_1001,
        0b1_1111_1111,
        0b0_0000_0000,
    ],
};

/// 9×7 CPU chip icon (package, inner die and pins on all four sides).
const CPU_ICON: OledIcon = OledIcon {
    width: 9,
    rows: [0x054, 0x0FE, 0x183, 0x0BA, 0x183, 0x0FE, 0x054],
};

/// 9×7 RAM module icon (PCB, two memory chips and notched bottom contacts).
const RAM_ICON: OledIcon = OledIcon {
    width: 9,
    rows: [0x000, 0x1FF, 0x16D, 0x16D, 0x1FF, 0x0EE, 0x000],
};

/// 9×7 graphics card icon (bracket, shroud, fan and edge connector).
const GPU_ICON: OledIcon = OledIcon {
    width: 9,
    rows: [0x100, 0x1FF, 0x139, 0x155, 0x139, 0x1FF, 0x078],
};

/// Width of the field every icon is centered in, in unscaled pixels, so that the
/// values below each other start at the same place.
const ICON_FIELD_WIDTH: usize = 9;

/// Horizontal gap between the field of an icon and its value text, in unscaled pixels.
const ICON_TEXT_GAP: usize = 2;

/// Horizontal gap between two side-by-side values with room for `°C`, in
/// unscaled pixels.
const PAIR_VALUE_GAP: usize = 5;

/// Horizontal gap between two side-by-side values in the compact form, in
/// unscaled pixels.
const COMPACT_PAIR_VALUE_GAP: usize = 3;

/// One formatted OLED metric cell: an optional leading icon, primary text and an
/// optional second value (with the gap before it in unscaled pixels).
struct OledCell {
    icon: Option<OledIcon>,
    text: String,
    extra: Option<(usize, String)>,
}

impl OledCell {
    fn text_only(text: String) -> Self {
        Self {
            icon: None,
            text,
            extra: None,
        }
    }

    fn with_icon(icon: OledIcon, text: String) -> Self {
        Self {
            icon: Some(icon),
            text,
            extra: None,
        }
    }

    fn width(&self, scale: usize) -> usize {
        let icon_width = self
            .icon
            .map_or(0, |_| (ICON_FIELD_WIDTH + ICON_TEXT_GAP) * scale);
        let extra_width = self
            .extra
            .as_ref()
            .map_or(0, |(gap, text)| gap * scale + text_width(text, scale));
        icon_width + text_width(&self.text, scale) + extra_width
    }

    fn draw(&self, canvas: &mut Bitmap, start_x: isize, start_y: isize, scale: usize) {
        let mut x = start_x;
        if let Some(icon) = self.icon {
            let margin = ICON_FIELD_WIDTH.saturating_sub(icon.width) / 2 * scale;
            canvas.draw_icon(shift(margin, x), start_y, icon, scale);
            x = shift((ICON_FIELD_WIDTH + ICON_TEXT_GAP) * scale, x);
        }
        canvas.draw_text(x, start_y, &self.text, scale);
        if let Some((gap, extra)) = &self.extra {
            x += isize::try_from(text_width(&self.text, scale) + gap * scale).unwrap_or(0);
            canvas.draw_text(x, start_y, extra, scale);
        }
    }
}

/// Returns the compact device icon for `kind`.
const fn device_kind_icon(kind: DeviceKind) -> OledIcon {
    match kind {
        DeviceKind::Mouse => MOUSE_ICON,
        DeviceKind::Headset => HEADSET_ICON,
        DeviceKind::Keyboard => KEYBOARD_ICON,
    }
}

/// Formats the battery metric cell: the icon of the device plus optional
/// same-kind index and percentage, or the battery icon and `--%` when no
/// connected device reports a battery level.
fn format_battery_cell(battery: Option<OledBattery>) -> OledCell {
    let Some(battery) = battery else {
        return OledCell::with_icon(BATTERY_ICON, "--%".to_owned());
    };
    let percent = battery.percent;
    let text = match battery.same_kind_index {
        Some(index) => format!("{index} {percent}%"),
        None => format!("{percent}%"),
    };
    OledCell::with_icon(device_kind_icon(battery.kind), text)
}

/// Formats a combined load + temperature metric cell (CPU or GPU).
///
/// When both readings are available, they are shown side by side next to
/// `icon`: with `°` alone if `compact`, so that even `100% 105°` fits into a
/// 60-pixel column and at 2× scale into the whole width, otherwise with `°C`.
/// When only one reading is available, it is shown alone; when neither is
/// available, `missing` is shown as a placeholder.
fn format_load_temp_cell(
    icon: OledIcon,
    load: Option<u8>,
    temp_c: Option<i16>,
    compact: bool,
    missing: &str,
) -> OledCell {
    match (load, temp_c) {
        (Some(load), Some(temp)) if compact => OledCell {
            icon: Some(icon),
            text: format!("{load}%"),
            extra: Some((COMPACT_PAIR_VALUE_GAP, format!("{temp}°"))),
        },
        (Some(load), Some(temp)) => OledCell {
            icon: Some(icon),
            text: format!("{load}%"),
            extra: Some((PAIR_VALUE_GAP, format!("{temp}°C"))),
        },
        (Some(load), None) => OledCell::with_icon(icon, format!("{load}%")),
        (None, Some(temp)) => OledCell::with_icon(icon, format!("{temp}°C")),
        (None, None) => OledCell::with_icon(icon, missing.to_owned()),
    }
}

/// Formats one metric as its monochrome icon and compact value(s).
fn format_metric_cell(metric: OledMetric, snapshot: &OledSnapshot, compact: bool) -> OledCell {
    match metric {
        OledMetric::Clock => OledCell::with_icon(
            CLOCK_ICON,
            match snapshot.clock {
                Some((hour, minute)) => format!("{hour:02}:{minute:02}"),
                None => "--:--".to_owned(),
            },
        ),
        OledMetric::DeviceBattery => format_battery_cell(snapshot.device_battery),
        OledMetric::CpuLoad => format_load_temp_cell(
            CPU_ICON,
            snapshot.cpu_load_percent,
            snapshot.cpu_temp_c,
            compact,
            "--%",
        ),
        OledMetric::RamUsage => OledCell::with_icon(
            RAM_ICON,
            match snapshot.ram_percent {
                Some(percent) => format!("{percent}%"),
                None => "--%".to_owned(),
            },
        ),
        OledMetric::GpuTemp => format_load_temp_cell(
            GPU_ICON,
            snapshot.gpu_load_percent,
            snapshot.gpu_temp_c,
            compact,
            "--°C",
        ),
        OledMetric::NowPlaying => OledCell::text_only(String::new()),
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

    /// Draws a 7-pixel-tall [`OledIcon`] at `(start_x, start_y)` scaled by `scale`.
    fn draw_icon(&mut self, start_x: isize, start_y: isize, icon: OledIcon, scale: usize) {
        let scale_signed = isize::try_from(scale).unwrap_or(1);
        for (row_idx, &bits) in icon.rows.iter().enumerate() {
            let row_offset = isize::try_from(row_idx).unwrap_or(0) * scale_signed;
            for col_idx in 0..icon.width {
                if (bits >> (icon.width - 1 - col_idx)) & 1 != 0 {
                    let col_offset = isize::try_from(col_idx).unwrap_or(0) * scale_signed;
                    for dy in 0..scale_signed {
                        for dx in 0..scale_signed {
                            self.set_pixel_signed(
                                start_x + col_offset + dx,
                                start_y + row_offset + dy,
                            );
                        }
                    }
                }
            }
        }
    }

    /// Draws unscaled `text` clipped horizontally to `[clip_left, clip_right)`.
    fn draw_text_clipped(
        &mut self,
        start_x: isize,
        start_y: isize,
        text: &str,
        clip_left: isize,
        clip_right: isize,
    ) {
        let mut cursor_x = start_x;
        let advance = isize::try_from(GLYPH_ADVANCE).unwrap_or(0);
        for ch in text.chars() {
            let rows = glyph(ch);
            for (row_idx, &bits) in rows.iter().enumerate() {
                let row_offset = isize::try_from(row_idx).unwrap_or(0);
                for col_idx in 0..GLYPH_WIDTH {
                    if (bits >> (GLYPH_WIDTH - 1 - col_idx)) & 1 != 0 {
                        let px = cursor_x + isize::try_from(col_idx).unwrap_or(0);
                        if px >= clip_left && px < clip_right {
                            self.set_pixel_signed(px, start_y + row_offset);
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
        ' ' => [0x00; GLYPH_HEIGHT],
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
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        'a' => [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F],
        'b' => [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x1E],
        'c' => [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E],
        'd' => [0x01, 0x01, 0x0F, 0x11, 0x11, 0x11, 0x0F],
        'e' => [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E],
        'f' => [0x06, 0x09, 0x08, 0x1E, 0x08, 0x08, 0x08],
        'g' => [0x00, 0x00, 0x0F, 0x11, 0x0F, 0x01, 0x0E],
        'h' => [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11],
        'i' => [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E],
        'j' => [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C],
        'k' => [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12],
        'l' => [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'm' => [0x00, 0x00, 0x1A, 0x15, 0x15, 0x11, 0x11],
        'n' => [0x00, 0x00, 0x16, 0x19, 0x11, 0x11, 0x11],
        'o' => [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E],
        'p' => [0x00, 0x00, 0x1E, 0x11, 0x1E, 0x10, 0x10],
        'q' => [0x00, 0x00, 0x0F, 0x11, 0x0F, 0x01, 0x01],
        'r' => [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10],
        's' => [0x00, 0x00, 0x0F, 0x10, 0x0E, 0x01, 0x1E],
        't' => [0x08, 0x08, 0x1E, 0x08, 0x08, 0x09, 0x06],
        'u' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D],
        'v' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'w' => [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A],
        'x' => [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11],
        'y' => [0x00, 0x00, 0x11, 0x11, 0x0F, 0x01, 0x0E],
        'z' => [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F],
        _ => symbol_glyph(ch),
    }
}

/// Returns a 5×7 monochrome glyph for punctuation and symbols.
const fn symbol_glyph(ch: char) -> [u8; GLYPH_HEIGHT] {
    match ch {
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '"' => [0x0A, 0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '*' => [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        ';' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        '\\' => [0x10, 0x10, 0x08, 0x04, 0x02, 0x01, 0x01],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '^' => [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '`' => [0x08, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00],
        '{' => [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '}' => [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08],
        '~' => [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00],
        '°' => [0x06, 0x09, 0x09, 0x06, 0x00, 0x00, 0x00],
        ELLIPSIS_GLYPH => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x15],
        PLAY_GLYPH => [0x10, 0x18, 0x1C, 0x1E, 0x1C, 0x18, 0x10],
        PAUSE_GLYPH => [0x1B, 0x1B, 0x1B, 0x1B, 0x1B, 0x1B, 0x1B],
        _ => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oled_config_toggle_enforces_maximum_of_four_metrics() {
        let mut config = OledConfig::default();
        assert_eq!(config.metrics().len(), 4);

        // Fifth regular stat cannot be enabled until another is turned off,
        // but NowPlaying does not consume a stat slot.
        assert!(!config.toggle_metric(OledMetric::GpuTemp));
        assert_eq!(config.stat_count(), 4);
        assert!(config.toggle_metric(OledMetric::NowPlaying));
        assert!(config.contains(OledMetric::NowPlaying));
        assert_eq!(config.stat_count(), 4);

        assert!(config.toggle_metric(OledMetric::Clock));
        assert_eq!(config.stat_count(), 3);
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

        let now_playing_only =
            OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::NowPlaying]);
        assert_eq!(now_playing_only.cadence(), OledCadence::EventOnly);
        assert!(!OledMetric::NowPlaying.needs_polling());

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
    fn now_playing_debug_omits_title_and_artist() {
        let track = OledNowPlaying {
            title: "Secret Track".to_owned(),
            artist: "Private Artist".to_owned(),
            state: OledPlaybackState::Paused,
        };

        let formatted = format!("{track:?}");

        assert!(!formatted.contains("Secret"));
        assert!(!formatted.contains("Private"));
        assert!(formatted.contains("Paused"));
    }

    #[test]
    fn render_oled_frame_with_no_metrics_is_blank() {
        let config = OledConfig::new(true, OledInterval::Ms2000, Vec::new());

        let frame = render_oled_frame_shifted(&config, &OledSnapshot::default(), 0);

        assert!(frame.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn render_oled_frame_now_playing_falls_back_to_other_metrics_when_idle() {
        let with_now_playing = OledConfig::new(
            true,
            OledInterval::Ms2000,
            vec![OledMetric::NowPlaying, OledMetric::Clock],
        );
        let clock_only = OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::Clock]);
        let snapshot = OledSnapshot {
            clock: Some((21, 30)),
            ..OledSnapshot::default()
        };

        let fallback = render_oled_frame_shifted(&with_now_playing, &snapshot, 0);
        let expected = render_oled_frame_shifted(&clock_only, &snapshot, 0);

        assert_eq!(fallback, expected);
    }

    #[test]
    fn render_oled_frame_now_playing_alone_is_blank_when_idle() {
        let config = OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::NowPlaying]);

        let frame = render_oled_frame_shifted(&config, &OledSnapshot::default(), 0);

        assert!(frame.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn render_oled_frame_now_playing_draws_play_and_pause_differently() {
        let config = OledConfig::new(
            true,
            OledInterval::Ms2000,
            vec![OledMetric::NowPlaying, OledMetric::Clock],
        );
        let playing = OledSnapshot {
            clock: Some((21, 30)),
            now_playing: Some(OledNowPlaying {
                title: "Żółć i Łąka".to_owned(),
                artist: "Zespół Ćma".to_owned(),
                state: OledPlaybackState::Playing,
            }),
            ..OledSnapshot::default()
        };
        let paused = OledSnapshot {
            now_playing: Some(OledNowPlaying {
                title: "Żółć i Łąka".to_owned(),
                artist: "Zespół Ćma".to_owned(),
                state: OledPlaybackState::Paused,
            }),
            ..playing.clone()
        };

        let playing_frame = render_oled_frame_shifted(&config, &playing, 0);
        let paused_frame = render_oled_frame_shifted(&config, &paused, 0);

        assert!(playing_frame.iter().any(|&byte| byte != 0));
        assert_ne!(playing_frame, paused_frame);
    }

    #[test]
    fn normalize_oled_text_folds_polish_diacritics_and_truncates_cleanly() {
        assert_eq!(
            normalize_oled_text("Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ"),
            "Zazolc gesla jazn - ACELNOSZZ"
        );
        assert_eq!(
            truncate_oled_text("A Very Long Track Name Indeed", NOW_PLAYING_MAX_CHARS),
            "A Very Long Track\u{2026}"
        );
        assert_eq!(truncate_oled_text("Short", NOW_PLAYING_MAX_CHARS), "Short");
    }

    #[test]
    fn now_playing_scroll_runs_one_pass_for_long_playing_track_and_stops() {
        let start = Instant::now();
        let short = OledNowPlaying {
            title: "Short Title".to_owned(),
            artist: "Artist".to_owned(),
            state: OledPlaybackState::Playing,
        };
        assert_eq!(NowPlayingScroll::start(&short, start), None);

        let paused_long = OledNowPlaying {
            title: "Długość dźwięku samotności".to_owned(),
            artist: "Myslovitz".to_owned(),
            state: OledPlaybackState::Paused,
        };
        assert_eq!(NowPlayingScroll::start(&paused_long, start), None);

        let long = OledNowPlaying {
            state: OledPlaybackState::Playing,
            ..paused_long
        };
        let mut scroll = NowPlayingScroll::start(&long, start).unwrap();
        assert_eq!(scroll.offset(), None);

        let mut now = scroll.next_due();
        let mut saw_moving = false;
        let mut steps = 0;
        while scroll.advance(now) {
            saw_moving |= scroll.offset().is_some_and(|px| px > 0);
            now = scroll.next_due();
            steps += 1;
            assert!(steps < 500, "one-shot scroll must terminate");
        }
        assert!(saw_moving);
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
            gpu_load_percent: Some(71),
            cpu_load_percent: Some(24),
            cpu_temp_c: Some(58),
            ram_percent: Some(48),
            device_battery: Some(OledBattery {
                kind: DeviceKind::Mouse,
                same_kind_index: None,
                percent: 85,
            }),
            clock: None,
            now_playing: None,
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
    fn battery_cell_renders_distinct_device_kind_icons() {
        let config = OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::DeviceBattery]);
        let render = |battery| {
            render_oled_frame_shifted(
                &config,
                &OledSnapshot {
                    device_battery: battery,
                    ..OledSnapshot::default()
                },
                0,
            )
        };

        let none = render(None);
        let mouse = render(Some(OledBattery {
            kind: DeviceKind::Mouse,
            same_kind_index: None,
            percent: 85,
        }));
        let headset = render(Some(OledBattery {
            kind: DeviceKind::Headset,
            same_kind_index: None,
            percent: 85,
        }));
        let keyboard = render(Some(OledBattery {
            kind: DeviceKind::Keyboard,
            same_kind_index: None,
            percent: 85,
        }));
        let second_mouse = render(Some(OledBattery {
            kind: DeviceKind::Mouse,
            same_kind_index: Some(2),
            percent: 85,
        }));

        assert_ne!(none, mouse);
        assert_ne!(mouse, headset);
        assert_ne!(mouse, keyboard);
        assert_ne!(headset, keyboard);
        assert_ne!(mouse, second_mouse);
    }

    #[test]
    fn render_oled_frame_shifts_pixels_and_never_clips_any_layout() {
        let worst_case = OledSnapshot {
            gpu_temp_c: Some(105),
            gpu_load_percent: Some(100),
            cpu_load_percent: Some(100),
            cpu_temp_c: Some(105),
            ram_percent: Some(100),
            device_battery: Some(OledBattery {
                kind: DeviceKind::Keyboard,
                same_kind_index: Some(2),
                percent: 100,
            }),
            clock: Some((23, 59)),
            now_playing: Some(OledNowPlaying {
                title: "A Very Long Track Title With Diacritics Żółć".to_owned(),
                artist: "An Equally Long Artist Name For Truncation".to_owned(),
                state: OledPlaybackState::Playing,
            }),
        };
        let layouts = [
            vec![OledMetric::GpuTemp],
            vec![OledMetric::Clock],
            vec![OledMetric::NowPlaying],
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
                let bitmap = render_into_bitmap(&config, &worst_case, dx, dy, None);
                assert_eq!(
                    bitmap.clipped, 0,
                    "layout {metrics:?} clipped at shift step {step} ({dx}, {dy})"
                );
                let scrolled = render_into_bitmap(&config, &worst_case, dx, dy, Some(24));
                assert_eq!(
                    scrolled.clipped, 0,
                    "scrolled layout {metrics:?} clipped at shift step {step} ({dx}, {dy})"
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

    #[test]
    fn oled_icon_bitmaps_are_non_empty_within_bounds_and_distinct() {
        let icons = [
            CLOCK_ICON,
            BATTERY_ICON,
            MOUSE_ICON,
            HEADSET_ICON,
            KEYBOARD_ICON,
            CPU_ICON,
            RAM_ICON,
            GPU_ICON,
        ];
        for (i, icon) in icons.iter().enumerate() {
            assert!(
                icon.rows.iter().any(|&bits| bits != 0),
                "icon {i} has no lit pixels"
            );
            assert!(
                icon.rows.iter().all(|&bits| bits < (1 << icon.width)),
                "icon {i} exceeds its {}-pixel width",
                icon.width
            );
            for (j, other) in icons.iter().enumerate() {
                if i != j {
                    assert_ne!(icon, other, "icons {i} and {j} must differ");
                }
            }
        }
    }

    #[test]
    fn icons_of_all_widths_start_their_values_at_the_same_place() {
        let text = || "24%".to_owned();
        assert_ne!(CLOCK_ICON.width, CPU_ICON.width);
        assert_eq!(
            OledCell::with_icon(CLOCK_ICON, text()).width(1),
            OledCell::with_icon(CPU_ICON, text()).width(1)
        );

        // A narrow icon has one free column on each side of its field.
        let mut canvas = Bitmap::new();
        OledCell::with_icon(CLOCK_ICON, String::new()).draw(&mut canvas, 0, 0, 1);
        let mut expected = Bitmap::new();
        expected.draw_icon(1, 0, CLOCK_ICON, 1);
        assert_eq!(canvas.pixels, expected.pixels);
    }

    #[test]
    fn single_metric_scales_icon_and_value_without_clipping() {
        let snapshot = OledSnapshot {
            gpu_temp_c: Some(105),
            gpu_load_percent: Some(100),
            cpu_load_percent: Some(100),
            cpu_temp_c: Some(105),
            ram_percent: Some(100),
            device_battery: Some(OledBattery {
                kind: DeviceKind::Keyboard,
                same_kind_index: Some(2),
                percent: 100,
            }),
            clock: Some((23, 59)),
            now_playing: None,
        };
        for metric in [
            OledMetric::Clock,
            OledMetric::DeviceBattery,
            OledMetric::CpuLoad,
            OledMetric::RamUsage,
            OledMetric::GpuTemp,
        ] {
            let config = OledConfig::new(true, OledInterval::Ms2000, vec![metric]);
            let cell = format_metric_cell(metric, &snapshot, true);
            assert!(
                cell.width(2) + 4 <= OLED_WIDTH,
                "single metric {metric:?} should fit at 2x scale"
            );
            for &(dx, dy) in &OLED_SHIFT_OFFSETS {
                let bitmap = render_into_bitmap(&config, &snapshot, dx, dy, None);
                assert_eq!(bitmap.clipped, 0);
            }

            // The layout itself draws it at 2x, also with the widest values.
            let x = (OLED_WIDTH - cell.width(2)) / 2;
            let y = (OLED_HEIGHT - GLYPH_HEIGHT * 2) / 2;
            let mut large = Bitmap::new();
            cell.draw(&mut large, shift(x, 0), shift(y, 0), 2);
            let drawn = render_into_bitmap(&config, &snapshot, 0, 0, None);
            assert_eq!(drawn.pixels, large.pixels, "{metric:?} at 2x scale");
        }
    }

    #[test]
    fn cpu_and_gpu_cells_format_both_values_and_single_value_cleanly() {
        let both = OledSnapshot {
            cpu_load_percent: Some(24),
            cpu_temp_c: Some(58),
            gpu_load_percent: Some(71),
            gpu_temp_c: Some(64),
            ..OledSnapshot::default()
        };
        let cpu_wide = format_metric_cell(OledMetric::CpuLoad, &both, false);
        assert_eq!(cpu_wide.text, "24%");
        assert_eq!(
            cpu_wide.extra.as_ref().map(|(_, s)| s.as_str()),
            Some("58°C")
        );

        let cpu_compact = format_metric_cell(OledMetric::CpuLoad, &both, true);
        assert_eq!(cpu_compact.text, "24%");
        assert_eq!(
            cpu_compact.extra.as_ref().map(|(_, s)| s.as_str()),
            Some("58°")
        );

        let max_values = OledSnapshot {
            cpu_load_percent: Some(100),
            cpu_temp_c: Some(105),
            gpu_load_percent: Some(100),
            gpu_temp_c: Some(105),
            ..OledSnapshot::default()
        };
        assert!(format_metric_cell(OledMetric::CpuLoad, &max_values, true).width(1) <= 60);
        assert!(format_metric_cell(OledMetric::GpuTemp, &max_values, true).width(1) <= 60);

        let load_only = OledSnapshot {
            cpu_load_percent: Some(24),
            ..OledSnapshot::default()
        };
        let cpu_single = format_metric_cell(OledMetric::CpuLoad, &load_only, true);
        assert_eq!(cpu_single.text, "24%");
        assert!(cpu_single.extra.is_none());

        let temp_only = OledSnapshot {
            gpu_temp_c: Some(64),
            ..OledSnapshot::default()
        };
        let gpu_single = format_metric_cell(OledMetric::GpuTemp, &temp_only, true);
        assert_eq!(gpu_single.text, "64°C");
        assert!(gpu_single.extra.is_none());
    }
}
