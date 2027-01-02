//! What MyGearPanel does with a keyboard while it controls it: the color of
//! the lights and the work of the G keys and the control wheel.
//!
//! Pure rules and the user's choices; the device worker talks to the
//! keyboard and to Windows.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    KeyboardFunction, KeyboardLayout, KeyboardPart, LightFrame, PartId, PartKind, PointerButton,
    RgbColor, Shortcut,
};

use crate::effects::{
    Bars, EdgeLight, Elapsed, LightEffect, Picture, Press, Scene, has_edge_lights,
};
use crate::indicators::{Indicator, IndicatorStates, Indicators};
use crate::key_actions::{KeyAction, default_action, key_parts};
use crate::macros::{Macro, Pauses, PlayMode, PressChange};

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
    /// The button of the mouse goes down.
    ButtonDown(PointerButton),
    /// The button of the mouse goes up.
    ButtonUp(PointerButton),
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

    /// Returns the name in `app.ini`.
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

/// Who controls a keyboard, or whose settings a mouse uses, as the user chose it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    /// The user never chose. It is not written to `app.ini`, so it is no choice of theirs there.
    #[default]
    Unchosen,
    /// MyGearPanel, while it runs.
    App,
    /// The device itself, from its own memory.
    Device,
}

impl Source {
    /// Returns who controls it now: [`App`](Self::App) or [`Device`](Self::Device). A keyboard
    /// for which the user never chose is controlled, unless the application of its vendor runs
    /// (`is_vendor_app_running`). Nothing else decides that.
    #[must_use]
    pub const fn in_use(self, is_vendor_app_running: bool) -> Self {
        match self {
            Self::App => Self::App,
            Self::Unchosen if !is_vendor_app_running => Self::App,
            Self::Device | Self::Unchosen => Self::Device,
        }
    }

    /// Returns the choice, which is the memory of the keyboard for one never chosen if the choices
    /// of the user `are_lost`: they may have said so.
    #[must_use]
    pub const fn or_memory_if(self, are_lost: bool) -> Self {
        match self {
            Self::Unchosen if are_lost => Self::Device,
            source => source,
        }
    }
}

/// The user's choices for one keyboard. For a mouse only the source counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlConfig {
    /// Who controls the keyboard.
    pub source: Source,
    /// Color of the lights without one of their own.
    pub color: RgbColor,
    /// Parts of the keyboard with a color of their own.
    pub colors: BTreeMap<PartId, RgbColor>,
    /// What the lights do with these colors.
    pub effect: LightEffect,
    /// What the edge, the logo and the wheel show.
    pub edge: EdgeLight,
    /// The keys that show a state, over everything else.
    pub indicators: Indicators,
    /// What the wheel does.
    pub wheel: WheelAction,
    /// Keys that do something else than usual.
    pub keys: BTreeMap<PartId, KeyAction>,
    /// The macros recorded for keys, also for those that do something else
    /// now.
    pub macros: BTreeMap<PartId, Macro>,
    /// The shortcuts that the lock keeps from working.
    pub shortcuts: BTreeSet<Shortcut>,
}

impl Default for ControlConfig {
    fn default() -> Self {
        Self {
            source: Source::Unchosen,
            color: DEFAULT_COLOR,
            colors: BTreeMap::new(),
            effect: LightEffect::default(),
            edge: EdgeLight::default(),
            indicators: Indicators::default(),
            wheel: WheelAction::default(),
            keys: BTreeMap::new(),
            macros: BTreeMap::new(),
            shortcuts: [Shortcut::WindowsKey].into(),
        }
    }
}

/// One choice of the user in a [`ControlConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlChange {
    /// Who controls the keyboard.
    Source(Source),
    /// One color for the whole keyboard.
    Color(RgbColor),
    /// A color for these parts only.
    Paint(BTreeSet<PartId>, RgbColor),
    /// A color of its own for each of these parts.
    PaintEach(BTreeMap<PartId, RgbColor>),
    /// What the lights do, with every option.
    Effect(LightEffect),
    /// What the edge, the logo and the wheel show.
    Edge(EdgeLight),
    /// Whether a key shows a state.
    Indicator(Indicator, bool),
    /// What the wheel does.
    Wheel(WheelAction),
    /// What a key does; `None` is its usual work.
    Key(PartId, Option<KeyAction>),
    /// The keys just recorded for the macro of a key.
    MacroKeys(PartId, Macro),
    /// How long the macro of a key plays.
    MacroMode(PartId, PlayMode),
    /// The pauses that the macro of a key plays with.
    MacroPauses(PartId, Pauses),
    /// A correction of one press of the macro of a key, counted from 0.
    MacroPress(PartId, usize, PressChange),
    /// Whether the lock keeps a shortcut from working.
    Shortcut(Shortcut, bool),
}

impl ControlConfig {
    /// Gives parts colors of their own.
    fn paint(&mut self, colors: impl IntoIterator<Item = (PartId, RgbColor)>) {
        for (part, color) in colors {
            // The color of the others is no color of its own.
            if color == self.color {
                self.colors.remove(&part);
            } else {
                self.colors.insert(part, color);
            }
        }
    }

    /// Returns the choices with `change` made.
    #[must_use]
    pub fn with(mut self, change: ControlChange) -> Self {
        match change {
            ControlChange::Source(source) => self.source = source,
            ControlChange::Color(color) => {
                self.color = color;
                self.colors.clear();
            }
            ControlChange::Paint(parts, color) => {
                self.paint(parts.into_iter().map(|part| (part, color)));
            }
            ControlChange::PaintEach(colors) => self.paint(colors),
            ControlChange::Effect(effect) => self.effect = effect,
            ControlChange::Edge(edge) => self.edge = edge,
            ControlChange::Indicator(indicator, is_on) => {
                self.indicators = self.indicators.with(indicator, is_on);
            }
            ControlChange::Wheel(wheel) => self.wheel = wheel,
            ControlChange::Key(part, Some(action)) => {
                self.keys.insert(part, action);
            }
            ControlChange::Key(part, None) => {
                self.keys.remove(&part);
            }
            ControlChange::MacroKeys(part, recorded) => {
                self.macros.entry(part).or_default().replace_keys(recorded);
            }
            ControlChange::MacroMode(part, mode) => {
                self.macros.entry(part).or_default().mode = mode;
            }
            ControlChange::MacroPauses(part, pauses) => {
                self.macros.entry(part).or_default().pauses = pauses;
            }
            ControlChange::MacroPress(part, press, change) => {
                if let Some(corrected) = self.macros.get_mut(&part) {
                    corrected.change_press(press, change);
                }
            }
            ControlChange::Shortcut(shortcut, true) => {
                self.shortcuts.insert(shortcut);
            }
            ControlChange::Shortcut(shortcut, false) => {
                self.shortcuts.remove(&shortcut);
            }
        }
        self
    }

    /// Tells whether the lights on `layout` never change by themselves or with a key.
    #[must_use]
    pub fn is_still(&self, layout: &KeyboardLayout) -> bool {
        self.effect.kind.is_still() && (self.edge != EdgeLight::Rainbow || !has_edge_lights(layout))
    }

    /// Returns the color of `part`.
    #[must_use]
    pub fn color_of(&self, part: PartId) -> RgbColor {
        self.colors.get(&part).copied().unwrap_or(self.color)
    }

    /// Returns what `part` of a keyboard with `layout` does; `None` if it
    /// types as usual, does nothing or cannot be given work, such as Fn or a roller.
    #[must_use]
    pub fn action_of(&self, layout: &KeyboardLayout, part: PartId) -> Option<KeyAction> {
        let takes_no_work = |it: &KeyboardPart| {
            it.id == part && matches!(it.kind, PartKind::Fixed | PartKind::Roller)
        };
        if key_parts(layout).any(takes_no_work) {
            return None;
        }
        let own = self.keys.get(&part).copied();
        own.or_else(|| default_action(layout, part))
    }

    /// Tells whether a part of a keyboard with `layout` locks the shortcuts.
    /// Without one nothing could unlock them.
    #[must_use]
    pub fn has_lock(&self, layout: &KeyboardLayout) -> bool {
        let lock = Some(KeyAction::Keyboard(KeyboardFunction::ShortcutLock));
        key_parts(layout).any(|part| self.action_of(layout, part.id) == lock)
    }

    /// Returns the keys of `layout` that must not type any more. Buttons
    /// that never did are not among them.
    #[must_use]
    pub fn taken_keys(&self, layout: &KeyboardLayout) -> Vec<PartId> {
        typing_keys(layout)
            .filter(|part| self.keys.contains_key(part))
            .collect()
    }

    /// Returns the colors the user chose for the lights of a keyboard with
    /// `layout`.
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

    /// Returns what the lights of a keyboard with `layout` show `elapsed`
    /// after the start, with the `states` that its indicators show, after the
    /// last `presses` of keys and with the `bars` of the music.
    #[must_use]
    pub fn picture(
        &self,
        layout: &KeyboardLayout,
        states: IndicatorStates,
        elapsed: impl Into<Elapsed>,
        presses: &[Press],
        bars: &Bars,
    ) -> Picture {
        let scene = Scene {
            layout,
            effect: self.effect,
            edge: self.edge,
        };
        let mut picture = scene.picture_with(&self.frame(layout), elapsed, presses, bars);
        // They say what works, so no effect may hide them.
        self.indicators.paint(layout, states, &mut picture.frame);
        picture
    }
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

/// Returns the keys of `layout` that type.
pub fn typing_keys(layout: &KeyboardLayout) -> impl Iterator<Item = PartId> {
    key_parts(layout)
        .filter(move |part| part.kind == PartKind::Key && !layout.is_silent(part.id))
        .map(|part| part.id)
}

/// One movement of a worn wheel: milliseconds and steps.
#[cfg(test)]
pub(crate) const WORN_TURN: [(u64, i32); 26] = [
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::EffectKind;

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

        let each = ControlChange::PaintEach([(ring, DEFAULT_COLOR), (PartId(4), green)].into());
        let each = painted.clone().with(each);
        assert_eq!(each.colors, [(PartId(4), green)].into());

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
    fn control_config_takes_only_keys_that_type() {
        let layout = &mygearpanel_devices::K100_LAYOUT;
        let mut config = ControlConfig::default();
        // A, G1, Fn and a light of the edge.
        for part in [4, 131, 122, 140] {
            config = config.with(ControlChange::Key(PartId(part), Some(KeyAction::Nothing)));
        }

        assert_eq!(config.taken_keys(layout), [PartId(4)]);
        assert_eq!(
            config.action_of(layout, PartId(131)),
            Some(KeyAction::Nothing)
        );
        let usual = config.with(ControlChange::Key(PartId(131), None));
        assert_eq!(
            usual.action_of(layout, PartId(131)),
            default_action(layout, PartId(131))
        );
    }

    #[test]
    fn control_config_gives_the_volume_roller_no_work() {
        let layout = &mygearpanel_devices::K100_LAYOUT;
        let roller = PartId(103);
        let config =
            ControlConfig::default().with(ControlChange::Key(roller, Some(KeyAction::Nothing)));

        assert_eq!(config.action_of(layout, roller), None);
        assert_eq!(config.taken_keys(layout), []);
    }

    #[test]
    fn control_config_keeps_the_macro_of_a_key_with_other_work() {
        let g1 = PartId(131);
        let recorded: Macro = "once quick 43+0 43-85".parse().unwrap();
        let config = ControlConfig::default()
            .with(ControlChange::MacroMode(g1, PlayMode::WhileHeld))
            .with(ControlChange::MacroPauses(g1, Pauses::Recorded))
            .with(ControlChange::MacroKeys(g1, recorded))
            .with(ControlChange::Key(g1, Some(KeyAction::Macro(()))))
            .with(ControlChange::Key(g1, None));

        assert_eq!(
            config.macros[&g1].to_string(),
            "while_held recorded 43+0 43-85"
        );
        let text = format!("{config:?}");
        assert!(!text.contains("67") && !text.contains("85"), "{text}");
    }

    #[test]
    fn control_config_has_a_lock_while_a_key_is_for_it() {
        let layout = &mygearpanel_devices::K100_LAYOUT;
        let lock = KeyAction::Keyboard(KeyboardFunction::ShortcutLock);
        let usual = ControlConfig::default();

        let without = usual
            .clone()
            .with(ControlChange::Key(PartId(114), Some(KeyAction::Nothing)));
        let on_a_key = without
            .clone()
            .with(ControlChange::Key(PartId(57), Some(lock)));

        assert!(usual.has_lock(layout));
        assert!(!without.has_lock(layout));
        assert!(on_a_key.has_lock(layout));
    }

    #[test]
    fn control_config_shows_the_indicators_over_every_effect_and_color() {
        let layout = &mygearpanel_devices::K100_LAYOUT;
        let own = RgbColor::new(0, 255, 0);
        for kind in EffectKind::ALL {
            for indicator in Indicator::ALL {
                let part = indicator.part(layout).unwrap();
                let effect = LightEffect {
                    kind,
                    ..LightEffect::default()
                };
                let config = ControlConfig::default()
                    .with(ControlChange::Paint([part].into(), own))
                    .with(ControlChange::Effect(effect))
                    .with(ControlChange::Edge(EdgeLight::LikeKeys))
                    .with(ControlChange::Indicator(indicator, true));
                let at = Duration::from_millis(1000);
                // Not just now: a spark is white at first.
                let presses = [Press::new(part, Duration::from_millis(700))];
                let color = |config: &ControlConfig, states| {
                    let picture = config.picture(layout, states, at, &presses, &Bars::default());
                    picture.frame.color(part)
                };
                let none = IndicatorStates::default();
                let all = IndicatorStates {
                    caps_lock: true,
                    shortcut_lock: true,
                };

                assert_eq!(color(&config, all), indicator.color(), "{kind:?}");
                assert_ne!(color(&config, none), indicator.color(), "{kind:?}");
                let without = config.clone();
                let without = without.with(ControlChange::Indicator(indicator, false));
                assert_eq!(color(&without, all), color(&config, none), "{kind:?}");
            }
        }
    }
}
