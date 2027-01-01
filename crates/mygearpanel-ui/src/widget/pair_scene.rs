//! Two keys of which not both may work, and which of them does now.

use std::any::Any;
use std::fmt;
use std::ops::Range;
use std::time::Duration;

use crate::canvas::{Canvas, Fill, FontFamily, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::held_key::{SINK, ScanCode};
use crate::program::SMOOTH_PICTURE;
use crate::tell::{Kind, Telling};
use crate::theme::{Color, TextRole, Theme};

/// Largest width of the scene, in DIPs: in a wider place it stands in the middle.
const MAX_WIDTH: f32 = 320.0;

/// Largest side of a key, in DIPs, and how much of the width it takes at most.
const KEY: (f32, f32) = (84.0, 0.3);

/// Where the middle of the first key is, as a part of the width; the second one is as
/// far from the other end.
const KEY_AT: f32 = 0.18;

/// Smallest text of a name that does not fit its key, in DIPs.
const SMALLEST_NAME: f32 = 9.0;

/// Diameter of the ball, in DIPs.
const BALL: f32 = 22.0;

/// Thickness of the line below it, in DIPs.
const LINE: f32 = 4.0;

/// How long the ball takes to its next place. The timer of the window can be a step late,
/// and it must be there after 150 ms.
const GLIDE: Duration = Duration::from_millis(130);

/// The places of the ball, as parts of the way from the first key to the second.
const MIDDLE: f32 = 0.5;
const ENDS: [f32; 2] = [0.0, 1.0];

/// What stands below a [`PairScene`]: one line for everything it can show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PairTexts {
    /// While no key is held: what to do.
    pub hold: String,
    /// While the first key works, and while the second one does.
    pub works: [String; 2],
    /// While both work.
    pub both: String,
    /// While keys are held and none works.
    pub neither: String,
}

/// What a [`PairScene`] shows during a replay, in parts of its time from 0.0 to 1.0.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PairExample {
    /// When each key is held.
    pub held: [Range<f32>; 2],
    /// Which key works when: the first (0) or the second one (1). While keys are held
    /// and none is given here, none works.
    pub works: Vec<(usize, Range<f32>)>,
}

/// Which keys of a pair work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Working {
    /// No key is held.
    Rest,
    One(usize),
    Both,
    /// Keys are held, but none works.
    Neither,
}

/// Two big keys and a ball on a line below them, which rolls to the one that works and
/// lies in the middle otherwise. A text says the same in words.
///
/// It follows the keys that the user holds ([`PairScene::pressed_by`]), so it shows what
/// arrives from the keyboard and not what the fingers do, and needs no message of
/// the app. The key that works is filled with the accent color, held or in the
/// example; one that is held in vain is only a little lighter. During a replay (see
/// [`Element::replay`]) it shows its [example](PairScene::example) instead.
///
/// Its text changes without a rebuild, so [`Program::revision`](crate::Program::revision) does
/// not grow with it: a screen reader gets the one of the moment when it asks.
///
/// Give it a key of its own for its pair ([`Element::key`]): the ball then goes on from
/// where it is when the page is built again.
#[derive(Clone)]
pub struct PairScene {
    names: [String; 2],
    texts: PairTexts,
    /// A text that only takes its place.
    room: String,
    keys: [Option<ScanCode>; 2],
    example: PairExample,
    enabled: bool,
    /// How far a replay is.
    replay_at: Option<f32>,
    /// Which keys the user holds.
    held: [bool; 2],
    ball: Ball,
}

/// Without the keys that are held: the user may be typing.
impl fmt::Debug for PairScene {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairScene")
            .field("names", &self.names)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl PairScene {
    /// Creates a scene of two keys with these short `names` on them and `texts` below.
    #[must_use]
    pub fn new(names: [String; 2], texts: PairTexts) -> Self {
        Self {
            names,
            texts,
            room: String::new(),
            keys: [None; 2],
            example: PairExample::default(),
            enabled: true,
            replay_at: None,
            held: [false; 2],
            ball: Ball::default(),
        }
    }

    /// Returns the scene with these `keys` of the keyboard: each is down while the user
    /// holds it. `None` is for a key that Windows does not hear of.
    #[must_use]
    pub const fn pressed_by(mut self, keys: [Option<ScanCode>; 2]) -> Self {
        self.keys = keys;
        self
    }

    /// Returns the scene showing `example` during a replay.
    #[must_use]
    pub fn example(mut self, example: PairExample) -> Self {
        self.example = example;
        self
    }

    /// Returns the scene with room for `text` too, which it does not show: another one that
    /// has it in its [`PairTexts`] can then take its place and nothing moves.
    #[must_use]
    pub fn room_for_text(mut self, text: impl Into<String>) -> Self {
        self.room = text.into();
        self
    }

    /// Returns the scene enabled (the default) or muted. A muted one still follows the
    /// keys.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns which keys are down now, and which of them work.
    fn now(&self) -> ([bool; 2], Working) {
        let Some(at) = self.replay_at else {
            let working = match self.held {
                [false, false] => Working::Rest,
                [true, false] => Working::One(0),
                [false, true] => Working::One(1),
                [true, true] => Working::Both,
            };
            return (self.held, working);
        };
        let held = self.example.held.each_ref().map(|time| time.contains(&at));
        let mut works = self.example.works.iter();
        let working = if held == [false; 2] {
            Working::Rest
        } else {
            let key = works.find(|(_, time)| time.contains(&at));
            key.map_or(Working::Neither, |&(key, _)| Working::One(key.min(1)))
        };
        (held, working)
    }

    /// Lets the ball go to where it belongs now.
    fn follow(&mut self) {
        self.ball.go(match self.now().1 {
            Working::One(key) => ENDS[key],
            Working::Rest | Working::Both | Working::Neither => MIDDLE,
        });
    }

    fn text(&self, working: Working) -> &str {
        let texts = &self.texts;
        match working {
            Working::Rest => &texts.hold,
            Working::One(key) => &texts.works[key],
            Working::Both => &texts.both,
            Working::Neither => &texts.neither,
        }
    }

    /// Returns the height of the tallest text at `width`, so the scene is as tall
    /// whatever it shows.
    fn text_height(&self, width: f32, text: &mut dyn TextMeasure, theme: &Theme) -> f32 {
        let style = text_style(theme.colors.text, theme);
        let all = [
            Working::Rest,
            Working::One(0),
            Working::One(1),
            Working::Both,
            Working::Neither,
        ];
        let texts = all.into_iter().map(|it| self.text(it));
        let texts = texts.chain([self.room.as_str()]);
        let heights = texts.map(|it| text.measure_text(it, &style, width).height);
        heights.fold(0.0, f32::max)
    }

    /// Paints the key with this `index` at `rect`.
    fn paint_key(
        &self,
        index: usize,
        rect: Rect,
        (held, working): ([bool; 2], Working),
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let colors = &theme.colors;
        let does_work = working == Working::Both || working == Working::One(index);
        let sink = if held[index] { SINK } else { 0.0 };
        let rect = Rect::new(rect.x, rect.y + sink, rect.width, rect.height);
        let radius = theme.radii.large;
        let face = if does_work {
            colors.accent
        } else if held[index] && self.enabled {
            colors.key_assigned
        } else {
            colors.control
        };
        canvas.fill_rect(rect, radius, Fill::Solid(face));
        let color = if does_work {
            colors.text_on_accent
        } else if self.enabled {
            colors.text
        } else {
            colors.text_muted
        };
        let place = rect.inset(theme.spacing.s, theme.spacing.s);
        let mut style = TextStyle {
            color,
            // Like the names on keys, also where they are large.
            family: FontFamily::Text,
            ..theme
                .text_style(TextRole::PageTitle)
                .aligned(TextAlign::Center)
        };
        let needed = canvas.measure_text(&self.names[index], &style, f32::INFINITY);
        let fit = (place.width / needed.width.max(1.0)).min(1.0);
        style.size = (style.size * fit).max(SMALLEST_NAME);
        canvas.text_trimmed(&self.names[index], place, &style);
    }
}

/// The style of the text below the keys.
fn text_style(color: Color, theme: &Theme) -> TextStyle {
    TextStyle {
        color,
        ..theme.text_style(TextRole::Body).aligned(TextAlign::Center)
    }
}

/// Returns how wide a scene is in a place of `width`, and the side of its keys.
fn sizes(width: f32) -> (f32, f32) {
    let width = width.min(MAX_WIDTH);
    (width, (width * KEY.1).min(KEY.0))
}

impl Draw for PairScene {
    fn advance(&mut self, time: Duration) -> Option<Duration> {
        self.ball.advance(time)
    }

    fn stop_moving(&mut self) -> bool {
        self.ball.stop()
    }

    fn movement(&self) -> Option<Box<dyn Any>> {
        self.ball.is_seen.then(|| Box::new(self.ball.clone()) as _)
    }

    fn go_on(&mut self, movement: Box<dyn Any>) {
        if let Ok(ball) = movement.downcast() {
            self.ball = *ball;
        }
    }

    fn show_replay(&mut self, at: Option<f32>) {
        self.replay_at = at;
        self.follow();
    }

    fn has_key(&self, key: ScanCode) -> bool {
        self.keys.contains(&Some(key))
    }

    fn show_held_keys(&mut self, keys: &[ScanCode]) {
        let is_held = |key: Option<ScanCode>| key.is_some_and(|key| keys.contains(&key));
        self.held = self.keys.map(is_held);
        self.follow();
    }

    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let (width, key) = sizes(available.width);
        let gaps = 2.0 * theme.spacing.m;
        let text = self.text_height(width, text, theme);
        Size::new(width, key + SINK + BALL + gaps + text)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let colors = &theme.colors;
        let now = self.now();
        let (width, side) = sizes(rect.width);
        let height = self.measure(rect.size(), canvas, theme).height;
        let center = rect.center();
        let (left, top) = (center.x - width / 2.0, center.y - height / 2.0);
        let middles = [KEY_AT, 1.0 - KEY_AT].map(|at| left + at * width);
        for (index, middle) in middles.into_iter().enumerate() {
            let key = Rect::new(middle - side / 2.0, top, side, side);
            self.paint_key(index, key, now, canvas, theme);
        }
        let top = top + side + SINK + theme.spacing.m;
        let line = Rect::new(left, top + (BALL - LINE) / 2.0, width, LINE);
        canvas.fill_rect(line, theme.radii.full, Fill::Solid(colors.track));
        let ball = middles[0] + self.ball.place * (middles[1] - middles[0]);
        let ball = Rect::new(ball - BALL / 2.0, top, BALL, BALL);
        let color = match now.1 {
            Working::One(_) | Working::Both => colors.accent,
            Working::Rest | Working::Neither => colors.text_muted,
        };
        canvas.fill_rect(ball, theme.radii.full, Fill::Solid(color));
        let top = top + BALL + theme.spacing.m;
        let text = Rect::new(left, top, width, self.text_height(width, canvas, theme));
        let color = match now.1 {
            Working::Rest => colors.text_muted,
            _ if !self.enabled => colors.text_muted,
            _ => colors.text,
        };
        canvas.text(self.text(now.1), text, &text_style(color, theme));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            name: self.names.join(", "),
            value: self.text(self.now().1).to_owned(),
            enabled: self.enabled,
            ..Telling::new(Kind::Picture)
        }
    }
}

impl<Msg: 'static> From<PairScene> for Element<Msg> {
    fn from(scene: PairScene) -> Self {
        Self::leaf(scene)
    }
}

/// Where the ball is, as a part of the way from the first key to the second.
#[derive(Clone)]
struct Ball {
    place: f32,
    /// Where it belongs.
    target: f32,
    glide: Option<Glide>,
    /// Whether it was painted before. The ball of a new scene stands where it belongs.
    is_seen: bool,
}

/// How the ball goes to its place.
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    /// `None` until the first picture of it.
    start: Option<Duration>,
}

impl Default for Ball {
    fn default() -> Self {
        Self {
            place: MIDDLE,
            target: MIDDLE,
            glide: None,
            is_seen: false,
        }
    }
}

impl Ball {
    /// Lets it glide to `target` from where it is.
    fn go(&mut self, target: f32) {
        if (self.target - target).abs() < f32::EPSILON {
            return;
        }
        self.target = target;
        self.glide = Some(Glide {
            from: self.place,
            start: None,
        });
        if !self.is_seen {
            self.stop();
        }
    }

    /// Brings it to where it is at `time`; returns when the next picture is due, while
    /// it moves.
    fn advance(&mut self, time: Duration) -> Option<Duration> {
        self.is_seen = true;
        let glide = self.glide.as_mut()?;
        let start = *glide.start.get_or_insert(time);
        let over = time.saturating_sub(start);
        let left = GLIDE.saturating_sub(over);
        if left.is_zero() {
            self.stop();
            return None;
        }
        // Fast at first, then slower: it comes to rest without swinging.
        let rest = left.as_secs_f32() / GLIDE.as_secs_f32();
        self.place = self.target + (glide.from - self.target) * rest * rest;
        Some(left.min(SMOOTH_PICTURE))
    }

    /// Puts it where it belongs; returns whether it moved.
    fn stop(&mut self) -> bool {
        self.place = self.target;
        self.glide.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, FontFamily};
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, render};

    const KEYS: [ScanCode; 2] = [ScanCode::new(0x1E), ScanCode::new(0x20)];
    const PLACE: Size = Size::new(300.0, 200.0);

    fn scene() -> PairScene {
        let texts = PairTexts {
            hold: "hold".to_owned(),
            works: ["first".to_owned(), "second".to_owned()],
            both: "both".to_owned(),
            neither: "neither".to_owned(),
        };
        // The second key takes over while both are held, then none works.
        let example = PairExample {
            held: [0.0..0.8, 0.2..0.6],
            works: vec![(0, 0.0..0.2), (1, 0.2..0.4)],
        };
        PairScene::new(["A", "D"].map(str::to_owned), texts)
            .pressed_by(KEYS.map(Some))
            .example(example)
    }

    /// Returns where the ball is, the tops of the names, and the text below.
    fn seen(scene: &PairScene) -> (f32, [f32; 2], String) {
        let (_, canvas) = render::<()>(scene.clone(), PLACE, None);
        let calls = canvas.calls();
        let ball = calls.iter().find_map(|call| match call {
            DrawCall::FillRect { rect, .. } if (rect.width - BALL).abs() < 0.01 => {
                Some(rect.center().x)
            }
            _ => None,
        });
        let top = |name| {
            let mut texts = calls.iter();
            texts.find_map(|call| match call {
                DrawCall::Text { text, rect, .. } if text == name => Some(rect.y),
                _ => None,
            })
        };
        let text = canvas.texts().last().map(|text| (*text).to_owned());
        let tops = ["A", "D"].map(|name| top(name).unwrap());
        (ball.unwrap(), tops, text.unwrap())
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn scene_shows_which_of_the_held_keys_arrive() {
        let (middle, up, text) = seen(&scene());
        assert!((middle - PLACE.width / 2.0).abs() < 0.01);
        assert_eq!(text, "hold");

        let shown = |held: &[ScanCode]| {
            let mut scene = scene();
            scene.show_held_keys(held);
            let (ball, tops, text) = seen(&scene);
            (ball - middle, [tops[0] - up[0], tops[1] - up[1]], text)
        };
        let (left, sunk, text) = shown(&KEYS[..1]);
        assert!(left < -50.0, "{left}");
        assert_eq!((sunk, text.as_str()), ([SINK, 0.0], "first"));
        let (right, sunk, text) = shown(&KEYS[1..]);
        assert!((left + right).abs() < 0.01);
        assert_eq!((sunk, text.as_str()), ([0.0, SINK], "second"));
        let (both, sunk, text) = shown(&KEYS);
        assert!(both.abs() < 0.01);
        assert_eq!((sunk, text.as_str()), ([SINK; 2], "both"));
        assert_eq!(shown(&[ScanCode::new(9)]).2, "hold", "another key");
    }

    #[test]
    fn scene_shows_its_example_during_a_replay() {
        let texts = [0.1, 0.3, 0.5, 0.7, 0.9].map(|at| {
            let mut scene = scene();
            scene.show_held_keys(&KEYS);
            scene.show_replay(Some(at));
            seen(&scene).2
        });
        assert_eq!(texts, ["first", "second", "neither", "neither", "hold"]);

        let mut scene = scene();
        scene.show_replay(Some(0.5));
        assert_eq!(scene.now().0, [true, true]);
        scene.show_held_keys(&KEYS[..1]);
        scene.show_replay(None);
        assert_eq!(seen(&scene).2, "first", "what is held, after it");
    }

    #[test]
    fn scene_tells_a_key_that_works_from_one_that_is_held_in_vain() {
        let colors = Theme::dark().colors;
        let faces = |enabled| {
            let mut scene = scene().enabled(enabled);
            // Both are held and only the second one works.
            scene.show_replay(Some(0.3));
            let (_, canvas) = render::<()>(scene, PLACE, None);
            let names = canvas.calls().iter().filter_map(|call| match call {
                DrawCall::Text { style, .. } => Some(style.color),
                _ => None,
            });
            let names: Vec<_> = names.take(2).collect();
            ([0, 1].map(|index| canvas.fill_colors()[index]), names)
        };

        let (keys, names) = faces(true);
        assert_eq!(keys, [colors.key_assigned, colors.accent]);
        assert_eq!(names, [colors.text, colors.text_on_accent]);
        // Muted text could not be read on the other face.
        let (keys, names) = faces(false);
        assert_eq!(keys, [colors.control, colors.accent]);
        assert_eq!(names, [colors.text_muted, colors.text_on_accent]);
    }

    #[test]
    fn scene_draws_the_names_of_the_keys_in_the_cut_for_text() {
        let (_, canvas) = render::<()>(scene(), PLACE, None);

        let families = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Text { style, .. } => Some(style.family),
            _ => None,
        });

        // They are drawn like the names on keys, whatever their size.
        assert_eq!(families.take(2).collect::<Vec<_>>(), [FontFamily::Text; 2]);
    }

    #[test]
    fn ball_glides_to_the_key_and_stops_there() {
        let mut scene = scene();
        let (middle, ..) = seen(&scene);
        assert_eq!(scene.advance(millis(500)), None);

        scene.show_held_keys(&KEYS[1..]);
        let mut time = millis(500);
        let mut places = Vec::new();
        while let Some(next) = scene.advance(time) {
            places.push(seen(&scene).0);
            time += next;
        }
        places.push(seen(&scene).0);

        assert!(time <= millis(650), "{time:?}");
        assert!((places[0] - middle).abs() < 0.01);
        assert!(places.is_sorted(), "no way back: {places:?}");
        assert_eq!(scene.advance(millis(900)), None);
        let mut other = self::scene();
        other.show_held_keys(&KEYS[1..]);
        assert!((seen(&other).0 - places.last().unwrap()).abs() < 0.01);
    }

    #[test]
    fn ball_is_painted_at_every_step_of_the_timer_until_it_lies_still() {
        // How far apart the timers of Windows can fire.
        let step = Duration::from_micros(15_625);
        let mut scene = scene();
        scene.advance(Duration::ZERO);
        scene.show_held_keys(&KEYS[1..]);

        let mut time = Duration::ZERO;
        let mut places = Vec::new();
        while let Some(next) = scene.advance(time) {
            assert!(next <= SMOOTH_PICTURE, "{next:?}");
            places.push(seen(&scene).0);
            time += step;
        }
        places.push(seen(&scene).0);

        assert!(places.len() >= 8, "{places:?}");
        assert!(time <= millis(150), "{time:?}");
        let moves: Vec<_> = places.windows(2).map(|two| two[1] - two[0]).collect();
        assert!(moves.iter().all(|&by| by > 0.0), "each one moves it");
        assert!(moves.iter().rev().is_sorted(), "ever slower: {moves:?}");
    }

    #[test]
    fn ball_turns_where_it_is_and_can_be_put_in_its_place() {
        let mut scene = scene();
        scene.advance(Duration::ZERO);
        scene.show_held_keys(&KEYS[1..]);
        scene.advance(Duration::ZERO);
        scene.advance(millis(40));
        let (on_its_way, ..) = seen(&scene);

        scene.show_held_keys(&KEYS[..1]);
        scene.advance(millis(40));

        assert!((seen(&scene).0 - on_its_way).abs() < 0.01);
        assert!(scene.stop_moving());
        assert!(seen(&scene).0 < on_its_way);
        assert!(!scene.stop_moving());
        assert_eq!(scene.advance(millis(41)), None);
    }

    #[test]
    fn scene_is_as_tall_whatever_it_shows_and_wraps_long_texts() {
        let height = |scene: PairScene| measure::<()>(&scene.into()).height;
        let mut held = scene();
        held.show_held_keys(&KEYS);
        assert!((height(scene()) - height(held)).abs() < 0.01);

        let mut long = scene();
        long.texts.both = "The game gets both ".repeat(8);
        assert!(height(long.clone()) > height(scene()));
        let room = scene().room_for_text(long.texts.both.clone());
        assert!((height(room) - height(long)).abs() < 0.01);
    }

    #[test]
    fn long_name_gets_smaller_and_stays_on_its_key() {
        let mut scene = scene();
        scene.names[0] = "Left Shift".to_owned();

        let (_, canvas) = render::<()>(scene, Size::new(180.0, 200.0), None);

        let sizes = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Text { text, style, .. } if text == "Left Shift" || text == "D" => {
                Some(style.size)
            }
            _ => None,
        });
        let sizes: Vec<f32> = sizes.collect();
        assert!(sizes[0] < sizes[1], "{sizes:?}");
        assert!(sizes[0] >= SMALLEST_NAME);
    }

    #[test]
    fn scene_cannot_be_clicked_and_tells_no_held_key_in_debug_output() {
        let mut scene = scene();
        let before = format!("{scene:?}");
        scene.show_held_keys(&KEYS);
        assert_eq!(format!("{scene:?}"), before);

        let (element, _) = render::<()>(scene, PLACE, None);
        assert_eq!(element.hit_test(Point::new(150.0, 60.0)), None);
    }
}
