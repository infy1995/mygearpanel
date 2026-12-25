//! What MyGearPanel does with a keyboard while it controls it: the color of
//! the lights and the work of the G keys and the control wheel.
//!
//! Pure rules and the user's choices; the device worker talks to the
//! keyboard and to Windows.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use std::time::{Duration, Instant};

use mygearpanel_core::{KeyboardLayout, LightFrame, PartId, RgbColor};

/// How long the steps of the wheel are gathered before they count.
///
/// The contacts of a wheel bounce, a worn one's a lot: a turn that way and
/// back within milliseconds. Gathered, the bounces cancel each other out.
pub const WHEEL_GATHER: Duration = Duration::from_millis(30);

/// The same for the brightness of the keyboard: each change is several
/// requests to it.
const BRIGHTNESS_GATHER: Duration = Duration::from_millis(100);

/// Most steps of the wheel that count at once.
const MAX_STEPS: i32 = 10;

/// Virtual-key code of F13; G1 sends it, G2 sends F14 and so on.
const FIRST_G_KEY_CODE: u16 = 0x7C;

/// Virtual-key codes the wheel sends.
const CONTROL_KEY: u16 = 0x11;
const VOLUME_DOWN: u16 = 0xAE;
const VOLUME_UP: u16 = 0xAF;
const NEXT_TRACK: u16 = 0xB0;
const PREVIOUS_TRACK: u16 = 0xB1;

/// Color of the lights until the user picks one.
const DEFAULT_COLOR: RgbColor = RgbColor::new(0x00, 0xCC, 0xFF);

/// Something sent to Windows as if the user had done it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// The key with this virtual-key code goes down.
    KeyDown(u16),
    /// The key with this virtual-key code goes up.
    KeyUp(u16),
    /// The mouse wheel turns; positive is away from the user.
    Scroll(i32),
    /// The mouse wheel tilts; positive is to the right.
    ScrollSideways(i32),
}

/// What turning the control wheel does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WheelAction {
    /// The brightness of the keyboard.
    #[default]
    KeyBrightness,
    /// The volume of Windows.
    Volume,
    /// The next or previous track.
    Tracks,
    /// Scrolling up and down.
    Scroll,
    /// Scrolling to the sides.
    ScrollSideways,
    /// Zoom, as Ctrl and the mouse wheel do it.
    Zoom,
    /// Nothing.
    Nothing,
}

impl WheelAction {
    /// Every action in the order of the page.
    pub const ALL: [Self; 7] = [
        Self::KeyBrightness,
        Self::Volume,
        Self::Tracks,
        Self::Scroll,
        Self::ScrollSideways,
        Self::Zoom,
        Self::Nothing,
    ];

    /// Returns the name in `app.txt`.
    #[must_use]
    pub const fn as_key(self) -> &'static str {
        match self {
            Self::KeyBrightness => "key_brightness",
            Self::Volume => "volume",
            Self::Tracks => "tracks",
            Self::Scroll => "scroll",
            Self::ScrollSideways => "scroll_sideways",
            Self::Zoom => "zoom",
            Self::Nothing => "nothing",
        }
    }

    /// Returns how long the steps of the wheel are gathered for the action.
    #[must_use]
    pub const fn gather(self) -> Duration {
        match self {
            Self::KeyBrightness => BRIGHTNESS_GATHER,
            _ => WHEEL_GATHER,
        }
    }

    /// Returns what a turn by `steps` sends to Windows; positive is
    /// clockwise. The brightness of the keyboard is not a matter of Windows.
    #[must_use]
    pub fn outputs(self, steps: i32) -> Vec<Output> {
        let steps = steps.clamp(-MAX_STEPS, MAX_STEPS);
        if steps == 0 {
            return Vec::new();
        }
        let press = |back, forth| {
            let key = if steps > 0 { forth } else { back };
            [Output::KeyDown(key), Output::KeyUp(key)]
        };
        let count = usize::try_from(steps.unsigned_abs()).unwrap_or(1);
        match self {
            Self::KeyBrightness | Self::Nothing => Vec::new(),
            Self::Volume => press(VOLUME_DOWN, VOLUME_UP).repeat(count),
            // A quick turn must not skip half of the album.
            Self::Tracks => press(PREVIOUS_TRACK, NEXT_TRACK).to_vec(),
            Self::Scroll => vec![Output::Scroll(-steps)],
            Self::ScrollSideways => vec![Output::ScrollSideways(steps)],
            Self::Zoom => vec![
                Output::KeyDown(CONTROL_KEY),
                Output::Scroll(steps),
                Output::KeyUp(CONTROL_KEY),
            ],
        }
    }
}

impl FromStr for WheelAction {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|action| action.as_key() == text)
            .ok_or(())
    }
}

/// The user's choices for one keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlConfig {
    /// Whether MyGearPanel controls the keyboard while it runs.
    pub enabled: bool,
    /// Color of the lights without one of their own.
    pub color: RgbColor,
    /// Parts of the keyboard with a color of their own.
    pub colors: BTreeMap<PartId, RgbColor>,
    /// What the wheel does.
    pub wheel: WheelAction,
}

impl Default for ControlConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            color: DEFAULT_COLOR,
            colors: BTreeMap::new(),
            wheel: WheelAction::default(),
        }
    }
}

/// One choice of the user in a [`ControlConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlChange {
    /// Whether MyGearPanel controls the keyboard.
    Enabled(bool),
    /// One color for the whole keyboard.
    Color(RgbColor),
    /// A color for these parts only.
    Paint(BTreeSet<PartId>, RgbColor),
    /// What the wheel does.
    Wheel(WheelAction),
}

impl ControlConfig {
    /// Returns the choices with `change` made.
    #[must_use]
    pub fn with(mut self, change: ControlChange) -> Self {
        match change {
            ControlChange::Enabled(enabled) => self.enabled = enabled,
            ControlChange::Color(color) => {
                self.color = color;
                self.colors.clear();
            }
            ControlChange::Paint(parts, color) => {
                // The color of the others is no color of its own.
                for part in parts {
                    if color == self.color {
                        self.colors.remove(&part);
                    } else {
                        self.colors.insert(part, color);
                    }
                }
            }
            ControlChange::Wheel(wheel) => self.wheel = wheel,
        }
        self
    }

    /// Returns the color of `part`.
    #[must_use]
    pub fn color_of(&self, part: PartId) -> RgbColor {
        self.colors.get(&part).copied().unwrap_or(self.color)
    }

    /// Returns the picture the lights of a keyboard with `layout` show.
    #[must_use]
    pub fn frame(&self, layout: &KeyboardLayout) -> LightFrame {
        let mut frame = LightFrame::filled(self.color);
        for part in layout.parts() {
            for light in 0..part.lights {
                frame.set(
                    PartId(part.id.0.saturating_add(light)),
                    self.color_of(part.id),
                );
            }
        }
        frame
    }
}

/// Returns the virtual-key code that the G key at `position` sends, from 0,
/// or `None` past F24.
#[must_use]
pub fn g_key_code(position: usize) -> Option<u16> {
    let position = u16::try_from(position).ok().filter(|&at| at < 12)?;
    Some(FIRST_G_KEY_CODE + position)
}

/// Gathers the steps of a wheel ([`WheelAction::gather`]).
#[derive(Debug, Default)]
pub struct WheelFilter {
    steps: i32,
    /// When the gathered steps count.
    due: Option<Instant>,
}

impl WheelFilter {
    /// Adds `steps` that came at `now`; the first ones count `gather` later,
    /// with all that came meanwhile.
    pub fn add(&mut self, steps: i32, now: Instant, gather: Duration) {
        self.steps = self.steps.saturating_add(steps);
        self.due.get_or_insert(now + gather);
    }

    /// Returns when the gathered steps count; `None` while there are none.
    #[must_use]
    pub const fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Takes the gathered steps once they count. `None` if it is too early or
    /// the wheel stands where it stood.
    pub fn take(&mut self, now: Instant) -> Option<i32> {
        self.due.filter(|&due| now >= due)?;
        self.due = None;
        Some(std::mem::take(&mut self.steps)).filter(|&steps| steps != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One movement of a worn wheel: milliseconds and steps.
    const WORN_TURN: [(u64, i32); 26] = [
        (0, -1),
        (0, -1),
        (1, 1),
        (2, 1),
        (3, 1),
        (4, -1),
        (17, -1),
        (17, -1),
        (19, 1),
        (21, 1),
        (25, -1),
        (26, 1),
        (27, -1),
        (28, 1),
        (29, 1),
        (31, -1),
        (38, 1),
        (39, 1),
        (42, 1),
        (44, 1),
        (162, 1),
        (165, -1),
        (166, -1),
        (167, 1),
        (167, 1),
        (173, -1),
    ];

    #[test]
    fn wheel_filter_makes_one_direction_of_a_worn_turn() {
        let start = Instant::now();
        let mut filter = WheelFilter::default();
        let mut taken = Vec::new();

        for (at, steps) in WORN_TURN {
            let now = start + Duration::from_millis(at);
            taken.extend(filter.take(now));
            filter.add(steps, now, WHEEL_GATHER);
        }
        taken.extend(filter.take(start + Duration::from_secs(1)));

        assert!(taken.iter().all(|&steps| steps > 0), "{taken:?}");
        assert_eq!(taken.iter().sum::<i32>(), 4);
    }

    #[test]
    fn wheel_filter_waits_for_the_first_step_only_once() {
        let start = Instant::now();
        let mut filter = WheelFilter::default();

        filter.add(1, start, WHEEL_GATHER);
        filter.add(1, start + Duration::from_millis(20), WHEEL_GATHER);

        assert_eq!(filter.due(), Some(start + WHEEL_GATHER));
        assert_eq!(filter.take(start + Duration::from_millis(29)), None);
        assert_eq!(filter.take(start + WHEEL_GATHER), Some(2));
        assert_eq!(filter.due(), None);
    }

    #[test]
    fn control_config_paints_parts_and_a_color_for_all_replaces_them() {
        let (red, green) = (RgbColor::new(255, 0, 0), RgbColor::new(0, 255, 0));
        let layout = &mygearpanel_devices::K100_LAYOUT;
        // The ring of the wheel: lights 182 to 189.
        let ring = PartId(182);

        let painted = ControlConfig::default().with(ControlChange::Paint([ring].into(), red));
        let frame = painted.frame(layout);
        assert_eq!(frame.color(ring), red);
        assert_eq!(frame.color(PartId(189)), red);
        assert_eq!(frame.color(PartId(190)), DEFAULT_COLOR);

        let one_color = painted.with(ControlChange::Color(green));
        assert_eq!(one_color.frame(layout), LightFrame::filled(green));
    }

    #[test]
    fn wheel_action_names_round_trip() {
        for action in WheelAction::ALL {
            assert_eq!(action.as_key().parse(), Ok(action));
        }
        assert_eq!("warp".parse::<WheelAction>(), Err(()));
    }

    #[test]
    fn wheel_action_volume_presses_a_key_per_step() {
        let quieter = WheelAction::Volume.outputs(-2);

        assert_eq!(
            quieter,
            [
                Output::KeyDown(VOLUME_DOWN),
                Output::KeyUp(VOLUME_DOWN),
                Output::KeyDown(VOLUME_DOWN),
                Output::KeyUp(VOLUME_DOWN),
            ]
        );
    }

    #[test]
    fn wheel_action_never_leaves_a_key_down() {
        for action in WheelAction::ALL {
            for steps in [-50, -1, 0, 1, 50] {
                let outputs = action.outputs(steps);
                let downs = outputs
                    .iter()
                    .filter(|output| matches!(output, Output::KeyDown(_)));
                let ups = outputs
                    .iter()
                    .filter(|output| matches!(output, Output::KeyUp(_)));
                assert_eq!(downs.count(), ups.count(), "{action:?} {steps}");
                assert!(outputs.len() <= 20, "{action:?} {steps}");
            }
        }
    }

    #[test]
    fn g_key_code_goes_from_f13_to_f24() {
        assert_eq!(g_key_code(0), Some(0x7C));
        assert_eq!(g_key_code(5), Some(0x81));
        assert_eq!(g_key_code(11), Some(0x87));
        assert_eq!(g_key_code(12), None);
    }
}
