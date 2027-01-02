//! A drawing of a device whose parts are picked: the keys of a keyboard.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Area, Draw, Element, Pick, State};
use crate::geometry::{Point, Rect, Size};
use crate::held_key::{SINK, ScanCode};
use crate::tell::{Kind, PartTelling, Telling};
use crate::theme::{Color, Glyph, TextRole, Theme};
use crate::widget::ring::{paint_gap, paint_outer_ring, ring_reach};

/// Gap around each part, in DIPs, so neighbours do not touch.
const GAP: f32 = 1.0;

/// The room that a whole word with a shorter form keeps at each side of the face of its key.
const WORD_ROOM: f32 = 2.0;

/// The shortest time between two pictures of the lights: they may move for as long as the
/// page is open, and no eye needs more of them.
const LIGHTS_PICTURE: Duration = Duration::from_millis(50);

/// Size of the dot on a part that was changed, in DIPs.
const DOT: f32 = 4.0;

/// How much of its light the face of a key takes: the key is dark and what
/// is on it shines.
const TINT: f32 = 0.16;

/// How far the glow round a light that is no key reaches, in DIPs.
const GLOW: f32 = 2.5;

/// Opacity of that glow.
const GLOW_ALPHA: u8 = 56;

/// Overlaps up to this are rounding, in the unit of the map.
const TOUCHING: f32 = 0.01;

/// Width no label reaches, so it is measured on one line, in DIPs.
pub(super) const ONE_LINE: f32 = 1000.0;

/// How much of the size that just fits a label takes, so rounding does not cut it.
const SNUG: f32 = 0.99;

/// How much of the height of its place an icon takes at most.
const ICON_PART: f32 = 0.7;

/// How much of the height of the body the glyph of [`PartMap::glyph`] takes.
const GLYPH_PART: f32 = 0.4;

/// How much farther the face of a picked key reaches on every side.
const LIFT: f32 = 3.0;

/// How wide the empty edge round a picked key is.
const LIFT_EDGE: f32 = 2.0;

/// How much larger what is on a picked key is.
const LIFT_SIGN: f32 = 1.2;

/// How much of the face of a key a dim or lit one keeps; the rest is the ground.
const QUIET_FACE: f32 = 0.62;

/// How far the body of a drawing of keys reaches beyond the keys, in the unit of the
/// layout ([`PartMap::body`]).
pub const KEYS_BODY_MARGIN: f32 = 45.0;

/// How far it reaches beyond the lights on the edge of a keyboard that has them, which
/// lie nearer to the edge of the body than keys do.
pub const EDGE_LIGHTS_BODY_MARGIN: f32 = 20.0;

/// What stands on a [`MapPart`] in place of its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapSign {
    /// A picture that says it at a glance.
    Icon(Glyph),
    /// A few characters where no picture fits, e.g. "B1".
    Text(String),
}

/// How much a key without a light stands out on a [`PartMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PartTone {
    /// Like every key.
    #[default]
    Plain,
    /// Quieter than the others, e.g. a key without a function. It can still be
    /// picked, and then looks like every picked part.
    Dim,
    /// A little lighter, e.g. a key with a function. Color alone tells nothing: give
    /// it a [`MapPart::sign`] too, or make the others dim.
    Tinted,
}

/// One part of a [`PartMap`].
#[derive(Debug, Clone, PartialEq)]
pub struct MapPart {
    rect: Rect,
    label: String,
    /// See [`MapPart::shorter`].
    shorter: &'static [&'static str],
    /// See [`MapPart::titled`].
    title: Option<String>,
    /// See [`MapPart::says`].
    says: String,
    /// See [`MapPart::called`].
    called: Option<String>,
    /// See [`PartMap::moving_colors`].
    color_moves: bool,
    sign: Option<MapSign>,
    /// See [`MapPart::or_icon`].
    stand_in: Option<Glyph>,
    light: Option<Color>,
    tone: PartTone,
    selected: bool,
    marked: bool,
    shape: Shape,
    key: Option<ScanCode>,
}

impl MapPart {
    /// Creates a part at `rect`, in the unit of the map, with a short `label`.
    pub fn new(rect: Rect, label: impl Into<String>) -> Self {
        Self {
            rect,
            label: label.into(),
            shorter: &[],
            title: None,
            says: String::new(),
            called: None,
            color_moves: false,
            sign: None,
            stand_in: None,
            light: None,
            tone: PartTone::Plain,
            selected: false,
            marked: false,
            shape: Shape::Key,
            key: None,
        }
    }

    /// Creates a part that is only a light, without a face. It can get a label
    /// with [`MapPart::named`], which then shines itself.
    #[must_use]
    pub fn strip(rect: Rect) -> Self {
        Self {
            shape: Shape::Strip,
            ..Self::new(rect, "")
        }
    }

    /// Creates a ring that is only a light, `thickness` wide in the unit of
    /// the map. Another part can lie in its hole, before it in the map.
    #[must_use]
    pub fn ring(rect: Rect, thickness: f32) -> Self {
        Self {
            shape: Shape::Ring(thickness),
            ..Self::new(rect, "")
        }
    }

    /// Returns the part with `label` on it.
    #[must_use]
    pub fn named(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Returns the part with shorter forms of what is written on it, the longest first. One
    /// takes its place where it would be too small to read; where none fits either, the
    /// part has its light and face alone.
    #[must_use]
    pub const fn shorter(mut self, forms: &'static [&'static str]) -> Self {
        self.shorter = forms;
        self
    }

    /// Returns the part with its name in words, which shows while the mouse is on it on a
    /// drawing whose parts are picked. A part without one has its label there.
    #[must_use]
    pub fn titled(mut self, name: impl Into<String>) -> Self {
        self.title = Some(name.into());
        self
    }

    /// Returns the part with `name` for a screen reader in place of the one it shows.
    #[must_use]
    pub fn called(mut self, name: impl Into<String>) -> Self {
        self.called = Some(name.into());
        self
    }

    /// Returns the part also told as `text`, after its name and what was said before, e.g.
    /// what a key does. It is only heard.
    #[must_use]
    pub fn says(mut self, text: &str) -> Self {
        if !self.says.is_empty() {
            self.says.push_str(", ");
        }
        self.says.push_str(text);
        self
    }

    /// Returns the part as a circle, e.g. a wheel seen from above.
    #[must_use]
    pub const fn round(mut self) -> Self {
        self.shape = Shape::Round;
        self
    }

    /// Returns the part with round ends, e.g. a roller seen from above. Its icon is left out
    /// where it does not fit whole.
    #[must_use]
    pub const fn round_ends(mut self) -> Self {
        self.shape = Shape::RoundEnds;
        self
    }

    /// Returns the part showing `icon` in place of its label. It replaces a
    /// sign set before ([`MapPart::sign`]); `None` brings the label back.
    #[must_use]
    pub fn icon(mut self, icon: Option<Glyph>) -> Self {
        self.sign = icon.map(MapSign::Icon);
        self
    }

    /// Returns the part showing `sign` in place of its label, or of the icon it
    /// has. The shorter forms of the label go ([`MapPart::shorter`]); give those of the
    /// sign after it.
    #[must_use]
    pub fn sign(mut self, sign: MapSign) -> Self {
        self.sign = Some(sign);
        self.shorter = &[];
        self
    }

    /// Returns the part showing `icon` where neither its text nor a shorter form of it
    /// fits.
    #[must_use]
    pub const fn or_icon(mut self, icon: Glyph) -> Self {
        self.stand_in = Some(icon);
        self
    }

    /// Returns the part standing out as `tone` says. It changes only a key
    /// without a light ([`MapPart::light`]).
    #[must_use]
    pub const fn tone(mut self, tone: PartTone) -> Self {
        self.tone = tone;
        self
    }

    /// Returns the part as this `key` of the keyboard: it is down while the user holds
    /// the key. `None` is for a part that Windows does not hear of.
    #[must_use]
    pub const fn pressed_by(mut self, key: Option<ScanCode>) -> Self {
        self.key = key;
        self
    }

    /// Returns whether the part is quieter than the others now.
    fn is_dim(&self) -> bool {
        self.tone == PartTone::Dim && self.light.is_none() && !self.selected
    }

    /// Returns whether the face of the part has the color of a key with a function.
    fn is_tinted(&self) -> bool {
        self.light.is_none() && !self.selected && self.tone == PartTone::Tinted
    }

    /// Returns whether the whole face shows that the part is picked. A lit one has
    /// an outline instead: its face shows its color. So has what is only a light.
    const fn is_filled(&self) -> bool {
        self.selected && self.light.is_none() && !self.is_only_light()
    }

    /// Returns the part lit in the color `light`: what is on a key shines in
    /// it, over a dark face. A part without a light has a plain face.
    #[must_use]
    pub const fn light(mut self, light: Option<Color>) -> Self {
        self.light = light;
        self
    }

    /// Marks the part as picked (`true`) or not.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Returns whether the part has no face of a key.
    const fn is_only_light(&self) -> bool {
        matches!(self.shape, Shape::Strip | Shape::Ring(_))
    }

    /// Returns the radius of the corners of the part.
    const fn radius(&self, theme: &Theme) -> f32 {
        match self.shape {
            Shape::Key | Shape::Strip => theme.radii.small,
            Shape::Round | Shape::RoundEnds | Shape::Ring(_) => theme.radii.full,
        }
    }

    const fn spot(&self) -> Spot {
        Spot {
            rect: self.rect,
            shape: self.shape,
        }
    }

    /// Marks the part with a dot (`true`): the user changed what it does.
    #[must_use]
    pub const fn marked(mut self, marked: bool) -> Self {
        self.marked = marked;
        self
    }
}

/// The outline of a [`MapPart`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Key,
    /// Only a light.
    Strip,
    Round,
    /// See [`MapPart::round_ends`].
    RoundEnds,
    /// A light round a hole, this thick.
    Ring(f32),
}

/// Where a part can be picked.
#[derive(Debug, Clone, Copy)]
struct Spot {
    rect: Rect,
    shape: Shape,
}

impl Spot {
    fn contains(&self, point: Point) -> bool {
        let center = self.rect.center();
        // A circle, or a line from one round end to the other, with what is near it.
        let (radius, reach) = match self.shape {
            Shape::Round => (self.rect.width / 2.0, 0.0),
            Shape::RoundEnds => {
                let radius = self.rect.height / 2.0;
                (radius, self.rect.width / 2.0 - radius)
            }
            Shape::Key | Shape::Strip | Shape::Ring(_) => return self.rect.contains(point),
        };
        let across = ((point.x - center.x).abs() - reach).max(0.0);
        self.rect.contains(point) && across.hypot(point.y - center.y) <= radius
    }
}

/// How large a map is drawn.
#[derive(Debug, Clone, Copy)]
struct Scale {
    /// Length of one unit of the map, in DIPs.
    unit: f32,
    /// How much larger than usual the labels and icons are.
    sign: f32,
    /// Whether the map is too small for anything to be read on it: then no part has a sign,
    /// and the color of its light fills a key.
    is_colors_only: bool,
}

impl Scale {
    /// Returns the scale of a map of `units` that is `width` wide. What is on
    /// the keys grows less than the keys, and only on a map wider than a
    /// narrow page.
    fn new(width: f32, units: f32, theme: &Theme) -> Self {
        let growth = (width / theme.metrics.content_max_width).max(1.0);
        Self {
            unit: width / units,
            sign: growth.sqrt(),
            is_colors_only: false,
        }
    }

    /// Returns the scale of what is on a picked key that is lifted.
    fn lifted(self) -> Self {
        Self {
            sign: self.sign * LIFT_SIGN,
            ..self
        }
    }
}

/// Returns `face` with some of `light` in it. No channel gets darker: a key whose light
/// is off would otherwise be hard to see on the ground.
fn tinted(face: Color, light: Color) -> Color {
    let mixed = face.mix(light, TINT);
    Color::rgba(
        mixed.r.max(face.r),
        mixed.g.max(face.g),
        mixed.b.max(face.b),
        mixed.a,
    )
}

/// Returns where the face of a part lies in its `cell`: a little in from each side.
fn face(cell: Rect) -> Rect {
    cell.inset(GAP, GAP)
}

/// What the user picked on a [`PartMap`], with indexes of its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapPick {
    /// One part, with a click.
    Part(usize),
    /// Every part a frame drawn with the mouse touches, in the order of the
    /// map. The part it started on, if any, is `start`.
    Frame {
        /// The part the frame started on.
        start: Option<usize>,
        /// The parts it touches.
        parts: Vec<usize>,
    },
    /// The arrow keys went to this part.
    Cursor(usize),
    /// Everything picked is dropped.
    Clear,
}

/// How many parts of a [`PartMap`] can be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    /// A click picks one.
    One,
    /// See [`PartMap::several`].
    Several,
    /// See [`PartMap::clicked_only`].
    None,
}

/// A drawing made of parts, e.g. the keys of a keyboard, as wide as its
/// place. With [`PartMap::body`] they lie on the dark body of the device.
///
/// With [`PartMap::on_pick`] a click picks a part and a frame drawn with the
/// mouse picks all it touches, and the part under the mouse shows its name
/// ([`MapPart::titled`]). The map is one stop for the Tab key; the arrow
/// keys move from part to part ([`PartMap::cursor`]). Lit parts
/// ([`MapPart::light`]) show their colors, also ones that move
/// ([`PartMap::moving`]). Without lights, [`PartTone`] and [`MapSign`] turn the
/// drawing into a map of what the parts do. A part that is picked with a click or
/// with Space or Enter goes down for a moment, and [`PartMap::replayed`] says when a
/// replay holds one down. A part that is a key of the keyboard
/// ([`MapPart::pressed_by`]) is down while the user holds it, also on a muted map.
#[derive(Debug, Clone)]
pub struct PartMap {
    size: Size,
    /// How far the body reaches beyond the parts on every side; 0 without a body.
    margin: f32,
    parts: Vec<MapPart>,
    scenery: Vec<MapPart>,
    screen: Option<MapPart>,
    /// See [`PartMap::glyph`].
    glyph: Option<Glyph>,
    cursor: Option<usize>,
    enabled: bool,
    /// Whether its parts are picked, see [`PartMap::on_pick`].
    picks: bool,
    /// See [`PartMap::told_parts`].
    tells_parts: bool,
    /// How many of its parts a screen reader is told as chosen.
    chosen: Chosen,
    movement: Option<Movement>,
    /// See [`PartMap::replayed`].
    replayed: Replayed,
    /// How far a replay is.
    replay_at: Option<f32>,
    /// The part that the last click or key took, while it is down.
    clicked: Option<usize>,
    /// The keys that the user holds.
    held: Vec<ScanCode>,
    /// See [`PartMap::told_colors`].
    color_words: Option<ColorWords>,
}

/// Names a color in words.
#[derive(Clone)]
struct ColorWords(Rc<dyn Fn(Color) -> String>);

impl fmt::Debug for ColorWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ColorWords")
    }
}

/// The parts that a replay holds down, each with the time it does.
#[derive(Clone)]
struct Replayed(Vec<(usize, Range<f32>)>);

/// Without the parts: they may be what the user typed.
impl fmt::Debug for Replayed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Replayed")
    }
}

/// The lights of all parts at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapLights {
    /// The color of each part, in the order of the map.
    pub colors: Vec<Color>,
    /// How long they stay; `None` when nothing moves any more. The map paints at most 20
    /// pictures a second.
    pub next_in: Option<Duration>,
}

/// Says what the lights show at a time.
#[derive(Clone)]
pub(super) struct Movement(Rc<dyn Fn(Duration) -> MapLights>);

impl Movement {
    /// Creates the movement that `lights` tells.
    pub fn new(lights: impl Fn(Duration) -> MapLights + 'static) -> Self {
        Self(Rc::new(lights))
    }

    /// Returns the lights at `time`, for at most 20 pictures a second.
    pub fn lights(&self, time: Duration) -> MapLights {
        let mut lights = (self.0)(time);
        lights.next_in = lights.next_in.map(|stay| stay.max(LIGHTS_PICTURE));
        lights
    }
}

impl fmt::Debug for Movement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Movement")
    }
}

impl PartMap {
    /// Creates a map of `size` with `parts`, both in the same unit.
    #[must_use]
    pub const fn new(size: Size, parts: Vec<MapPart>) -> Self {
        Self {
            size,
            margin: 0.0,
            parts,
            scenery: Vec::new(),
            screen: None,
            glyph: None,
            cursor: None,
            enabled: true,
            picks: false,
            tells_parts: false,
            chosen: Chosen::One,
            movement: None,
            replayed: Replayed(Vec::new()),
            replay_at: None,
            clicked: None,
            held: Vec::new(),
            color_words: None,
        }
    }

    /// Returns the map telling the light of each lit part, named by `name`, after all else.
    #[must_use]
    pub fn told_colors(mut self, name: impl Fn(Color) -> String + 'static) -> Self {
        self.color_words = Some(ColorWords(Rc::new(name)));
        self
    }

    /// Returns the map on a dark body that reaches `margin`, in the unit of the map,
    /// beyond its size on every side. The map is that much larger then.
    ///
    /// Narrower than [`Metrics::drawing_min_width`](crate::theme::Metrics::drawing_min_width)
    /// it shows no labels and signs: its keys are filled with their lights.
    #[must_use]
    pub fn body(mut self, margin: f32) -> Self {
        let inside = |part: &mut Rect| {
            part.x += margin;
            part.y += margin;
        };
        self.parts
            .iter_mut()
            .for_each(|part| inside(&mut part.rect));
        self.scenery
            .iter_mut()
            .for_each(|shape| inside(&mut shape.rect));
        if let Some(screen) = &mut self.screen {
            inside(&mut screen.rect);
        }
        self.margin += margin;
        self.size.width += 2.0 * margin;
        self.size.height += 2.0 * margin;
        self
    }

    /// Returns how high the map is for each DIP of its width.
    #[must_use]
    pub fn proportion(&self) -> f32 {
        if self.size.width > 0.0 {
            self.size.height / self.size.width
        } else {
            0.0
        }
    }

    /// Returns what is written on each part of a map `width` wide, in the order of the
    /// parts: the label, one of its shorter forms or the text of its sign, and `None`
    /// where the part has no text or none fits ([`MapPart::shorter`]).
    #[must_use]
    pub fn labels(
        &self,
        width: f32,
        text: &mut dyn TextMeasure,
        theme: &Theme,
    ) -> Vec<Option<&str>> {
        let scale = self.scale(width, theme);
        let labels = self.parts.iter().map(|part| {
            if matches!(part.shape, Shape::Ring(_)) {
                return None;
            }
            let (across, down) = (part.rect.width, part.rect.height);
            let cell = Rect::new(0.0, 0.0, across * scale.unit, down * scale.unit);
            let face = face(cell);
            let size = Size::new(face.width, face.height);
            let (label, _) = part.fitted((size, scale), text, theme)?;
            Some(label)
        });
        labels.collect()
    }

    /// Returns the map with lights that move: `lights` says what they show at
    /// a time (see [`Draw::advance`]). Until it moves the map shows the start.
    #[must_use]
    pub fn moving(mut self, lights: impl Fn(Duration) -> MapLights + 'static) -> Self {
        self.movement = Some(Movement::new(lights));
        self.advance(Duration::ZERO);
        self
    }

    /// Returns the map with quiet outlines of `scenery`, in the unit of the map: they help
    /// to find the parts and cannot be picked. Only their places and shapes count.
    #[must_use]
    pub fn scenery(mut self, mut scenery: Vec<MapPart>) -> Self {
        for shape in &mut scenery {
            shape.rect.x += self.margin;
            shape.rect.y += self.margin;
        }
        self.scenery = scenery;
        self
    }

    /// Returns the map with a small dark screen at `rect`, in the unit of the
    /// map, and `label` on it. Like the scenery it cannot be picked.
    #[must_use]
    pub fn screen(mut self, mut rect: Rect, label: impl Into<String>) -> Self {
        rect.x += self.margin;
        rect.y += self.margin;
        self.screen = Some(MapPart::new(rect, label));
        self
    }

    /// Returns the map with `glyph` large in its middle, for a device whose parts are not
    /// known.
    #[must_use]
    pub const fn glyph(mut self, glyph: Glyph) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Returns the map with the arrow keys at the part with index `cursor`.
    #[must_use]
    pub const fn cursor(mut self, cursor: Option<usize>) -> Self {
        self.cursor = cursor;
        self
    }

    /// Returns the map enabled (the default) or muted. A muted one belongs
    /// without [`PartMap::on_pick`].
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns the map with `parts` that go down during a replay (see
    /// [`Element::replay`]), each with the time it is down, as parts of the whole
    /// from 0.0 to 1.0. A part without a light is filled then, like the bars of a
    /// [`TimeLine`](crate::widget::TimeLine).
    #[must_use]
    pub fn replayed(mut self, parts: impl IntoIterator<Item = (usize, Range<f32>)>) -> Self {
        self.replayed = Replayed(parts.into_iter().collect());
        self
    }

    /// Returns the scale of the map where it is `width` wide. Only the drawing of a whole
    /// device, on its body, can get too small to read.
    fn scale(&self, width: f32, theme: &Theme) -> Scale {
        Scale {
            is_colors_only: self.margin > 0.0 && width < theme.metrics.drawing_min_width,
            ..Scale::new(width, self.size.width, theme)
        }
    }

    /// Tells whether a replay holds the part at `index` down now.
    fn is_replayed(&self, index: usize) -> bool {
        let mut replayed = self.replayed.0.iter();
        let is_down = |at| replayed.any(|(part, time)| *part == index && time.contains(&at));
        self.replay_at.is_some_and(is_down)
    }

    /// Tells whether the part at `index` is down now.
    fn is_down(&self, index: usize) -> bool {
        self.is_replayed(index) || self.is_pressed(index)
    }

    /// Tells whether the user clicks the part at `index` or holds the key that it is.
    fn is_pressed(&self, index: usize) -> bool {
        if self.clicked == Some(index) {
            return true;
        }
        let key = self.parts.get(index).and_then(|part| part.key);
        key.is_some_and(|key| self.held.contains(&key))
    }

    /// Returns the map on which several parts can be picked at once, which a screen reader
    /// is told.
    #[must_use]
    pub const fn several(mut self) -> Self {
        self.chosen = Chosen::Several;
        self
    }

    /// Returns the map on which a click does something else with a part than pick it, so a
    /// screen reader is told parts to click and none to choose.
    #[must_use]
    pub const fn clicked_only(mut self) -> Self {
        self.chosen = Chosen::None;
        self
    }

    /// Returns the map on which the parts that `moves` tells change their color by
    /// themselves, so a screen reader is not told the color of the moment.
    #[must_use]
    pub fn moving_colors(mut self, moves: impl Fn(usize) -> bool) -> Self {
        for (index, part) in self.parts.iter_mut().enumerate() {
            part.color_moves = moves(index);
        }
        self
    }

    /// Returns the map telling a screen reader its parts one by one also while none can be
    /// picked, as texts.
    #[must_use]
    pub const fn told_parts(mut self) -> Self {
        self.tells_parts = true;
        self
    }

    /// Returns the map as an element that sends what `on_pick` makes of each
    /// pick; `None` sends nothing.
    pub fn on_pick<Msg: 'static>(
        mut self,
        on_pick: impl Fn(MapPick) -> Option<Msg> + 'static,
    ) -> Element<Msg> {
        let spots: Rc<[Spot]> = self.parts.iter().map(MapPart::spot).collect();
        let (size, cursor) = (self.size, self.cursor);
        self.picks = true;
        Element::from(self).on_pick(move |pick| {
            let picked = match pick {
                Pick::Area(area) => picked_by(area, size, &spots)?,
                Pick::Move(right, down) => {
                    MapPick::Cursor(next_part(&spots, cursor, (right, down))?)
                }
                Pick::Part(part) => MapPick::Part(part),
                Pick::Cursor(part) => MapPick::Cursor(part),
                Pick::Toggle => MapPick::Part(cursor?),
                Pick::Clear => MapPick::Clear,
            };
            on_pick(picked)
        })
    }
}

impl<Msg: 'static> From<PartMap> for Element<Msg> {
    fn from(map: PartMap) -> Self {
        Self::leaf(map)
    }
}

/// Returns `area` as a rectangle in the unit of a map of `size`.
fn frame(area: Area, size: Size) -> Rect {
    let (left, right) = (area.from.x.min(area.to.x), area.from.x.max(area.to.x));
    let (top, bottom) = (area.from.y.min(area.to.y), area.from.y.max(area.to.y));
    Rect::new(
        left * size.width,
        top * size.height,
        (right - left) * size.width,
        (bottom - top) * size.height,
    )
}

fn touches(frame: Rect, part: Rect) -> bool {
    frame.x <= part.right()
        && part.x <= frame.right()
        && frame.y <= part.bottom()
        && part.y <= frame.bottom()
}

/// Returns whether `inner` lies in the hole of the ring at `outer`.
fn surrounds(outer: Rect, inner: Rect) -> bool {
    inner.x > outer.x
        && inner.y > outer.y
        && inner.right() < outer.right()
        && inner.bottom() < outer.bottom()
}

/// Returns what the user picked with `area`; `None` between the parts.
fn picked_by(area: Area, size: Size, spots: &[Spot]) -> Option<MapPick> {
    let at = |point: Point| {
        let point = Point::new(point.x * size.width, point.y * size.height);
        spots.iter().position(|spot| spot.contains(point))
    };
    let start = at(area.from);
    // A hand that shakes during a click stays on the part.
    if start.is_some() && start == at(area.to) {
        return start.map(MapPick::Part);
    }
    let frame = frame(area, size);
    let parts: Vec<usize> = (0..spots.len())
        .filter(|&index| touches(frame, spots[index].rect))
        .collect();
    (!parts.is_empty() && area.from != area.to).then_some(MapPick::Frame { start, parts })
}

/// Returns the part next to the part `from` in the direction `(right,
/// down)`; the first part if there is no `from`.
///
/// Left and right stay in the row, up and down in the column: only parts
/// beside `from` count, the nearest first, then the one with most of its side
/// next to it. What lies in the hole of a ring comes first from there.
fn next_part(spots: &[Spot], from: Option<usize>, (right, down): (i8, i8)) -> Option<usize> {
    let Some(from) = from else {
        return (!spots.is_empty()).then_some(0);
    };
    let origin = spots.get(from)?.rect;
    let rank = |rect: Rect| {
        if surrounds(origin, rect) {
            return Some((-1.0, 0.0));
        }
        let gap = if right > 0 {
            rect.x - origin.right()
        } else if right < 0 {
            origin.x - rect.right()
        } else if down > 0 {
            rect.y - origin.bottom()
        } else {
            origin.y - rect.bottom()
        };
        let beside = if right == 0 {
            rect.right().min(origin.right()) - rect.x.max(origin.x)
        } else {
            rect.bottom().min(origin.bottom()) - rect.y.max(origin.y)
        };
        (gap > -TOUCHING && beside > TOUCHING).then_some((gap, -beside))
    };
    spots
        .iter()
        .enumerate()
        .filter(|&(index, _)| index != from)
        .filter_map(|(index, spot)| Some((index, rank(spot.rect)?)))
        .min_by(|(_, one), (_, other)| {
            let by_gap = one.0.total_cmp(&other.0);
            by_gap.then(one.1.total_cmp(&other.1))
        })
        .map(|(index, _)| index)
}

/// What the user does with a part now.
#[derive(Clone, Copy)]
struct Touch {
    /// The mouse is on it, or the frame that it draws reaches it.
    is_hovered: bool,
    /// The user clicks it or holds its key. A replay presses nothing.
    is_pressed: bool,
}

impl PartMap {
    /// Paints the body, on a map that has one.
    fn paint_body(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        if self.margin <= 0.0 {
            return;
        }
        let (colors, radius) = (&theme.colors, theme.radii.drawing);
        canvas.fill_rect(rect, radius, Fill::Solid(colors.drawing_ground));
        let width = theme.metrics.border_width;
        let edge = rect.inset(width / 2.0, width / 2.0);
        canvas.stroke_rect(edge, radius, Stroke::solid(colors.line, width));
    }

    /// Paints the focus ring round `part`, which has the cell `cell` and is `lifted`
    /// above the others or not.
    fn paint_cursor(
        &self,
        part: &MapPart,
        (cell, lifted): (Rect, bool),
        (map, touch): (Rect, Touch),
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        // Outside what the part has around it, or it would melt into that.
        let reach = if lifted {
            LIFT
        } else if part.is_only_light() && self.outline(part, touch, theme).is_some() {
            ring_reach(theme)
        } else {
            0.0
        };
        let mut around = cell.inset(GAP - reach, GAP - reach);
        if self.margin > 0.0 {
            // A light on the edge lies near to the edge of the body. On that side the ring
            // may cover the one that says picked; the other three show both.
            let outer = ring_reach(theme);
            around = around
                .intersection(map.inset(outer, outer))
                .unwrap_or(around);
        }
        let (radius, colors) = (part.radius(theme), &theme.colors);
        paint_gap(around, radius, colors.drawing_ground, canvas, theme);
        paint_outer_ring(around, radius, colors.focus, canvas, theme);
    }

    /// Paints the name of `part`, which has the cell `cell` and is `lifted` above the
    /// others or not: above it, or below it where there is no room, and always on the
    /// map at `map`. A name that already stands on the part is not shown.
    fn paint_name(
        part: &MapPart,
        (cell, lifted): (Rect, bool),
        (map, scale): (Rect, Scale),
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let name = part.title.as_deref().unwrap_or(&part.label);
        let on_part = if lifted {
            face(cell).inset(-LIFT, -LIFT)
        } else {
            face(cell)
        };
        let size = Size::new(on_part.width, on_part.height);
        let scale = if lifted { scale.lifted() } else { scale };
        let shown = part.fitted((size, scale), canvas, theme);
        if name.is_empty() || shown.is_some_and(|(text, _)| text == name) {
            return;
        }
        let reach = if lifted { LIFT + LIFT_EDGE } else { 0.0 };
        paint_name(name, (face(cell).inset(-reach, -reach), map), canvas, theme);
    }

    /// Paints `part` at `rect`, the place of its face.
    fn paint_part(
        &self,
        part: &MapPart,
        (rect, scale): (Rect, Scale),
        touch: Touch,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        if part.is_only_light() {
            let has_outline = self.outline(part, touch, theme).is_some();
            self.paint_light(part, (rect, scale), has_outline, canvas, theme);
            return;
        }
        let radius = part.radius(theme);
        let (face, sign) = self.key_colors(part, touch, theme);
        let face = match part.light {
            Some(light) if scale.is_colors_only && self.enabled => {
                let is_lit = light.r.max(light.g).max(light.b) > 0;
                if is_lit { light } else { theme.colors.control }
            }
            _ => face,
        };
        canvas.fill_rect(rect, radius, Fill::Solid(face));
        if let Some(color) = self.outline(part, touch, theme) {
            let width = theme.metrics.focus_width;
            let edge = rect.inset(width / 2.0, width / 2.0);
            canvas.stroke_rect(edge, radius, Stroke::solid(color, width));
        }
        part.paint_sign((rect, scale), sign, canvas, theme);
        if part.marked {
            let (right, top) = if part.shape == Shape::Round {
                (rect.center().x + DOT / 2.0, rect.y + 2.0 * GAP)
            } else if part.shape == Shape::RoundEnds {
                // Where the round end begins, or the dot would lie beside the part.
                (rect.right() - rect.height / 2.0, rect.y + 2.0 * GAP)
            } else {
                (rect.right() - 2.0 * GAP, rect.y + 2.0 * GAP)
            };
            let dot = Rect::new(right - DOT, top, DOT, DOT);
            canvas.fill_rect(dot, theme.radii.full, Fill::Solid(sign));
        }
    }

    /// Paints what cannot be picked: the quiet shapes and the small screen, each where
    /// `place` puts it.
    fn paint_scenery(
        &self,
        place: &dyn Fn(Rect) -> Rect,
        scale: Scale,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        for shape in &self.scenery {
            let stroke = Stroke::solid(theme.colors.line, theme.metrics.border_width);
            let face = place(shape.rect).inset(GAP, GAP);
            canvas.stroke_rect(face, shape.radius(theme), stroke);
        }
        if let Some(screen) = &self.screen {
            let (face, radius) = (place(screen.rect).inset(GAP, GAP), theme.radii.small);
            canvas.fill_rect(face, radius, Fill::Solid(theme.colors.drawing_ground));
            let stroke = Stroke::solid(theme.colors.line, theme.metrics.border_width);
            canvas.stroke_rect(face, radius, stroke);
            screen.paint_sign((face, scale), theme.colors.text_muted, canvas, theme);
        }
    }

    /// Returns the color of the outline of `part`, if it has one: inside the edge of a key,
    /// a ring around what is only a light. A key without a light shows by its face that it
    /// is picked.
    const fn outline(&self, part: &MapPart, touch: Touch, theme: &Theme) -> Option<Color> {
        if part.selected && !self.enabled {
            Some(theme.colors.text_muted)
        } else if part.is_filled() {
            None
        } else if part.selected {
            Some(theme.colors.focus)
        } else if touch.is_hovered && (part.light.is_some() || part.is_only_light()) {
            Some(theme.colors.text_muted)
        } else {
            None
        }
    }

    /// Returns the colors of the face of a key and of what is on it.
    fn key_colors(&self, part: &MapPart, touch: Touch, theme: &Theme) -> (Color, Color) {
        let colors = &theme.colors;
        let Touch {
            is_hovered,
            is_pressed,
        } = touch;
        let quiet = if part.is_dim() {
            colors.drawing_ground.mix(colors.control, QUIET_FACE)
        } else {
            colors.control
        };
        // Sinking alone is hardly seen on a small drawing, so what is pressed gets dark.
        let quiet = if is_pressed { colors.background } else { quiet };
        let plain = if is_hovered && !is_pressed {
            colors.control_hover
        } else {
            quiet
        };
        match part.light {
            _ if !self.enabled => (quiet, colors.text_muted),
            None if part.is_filled() && is_pressed => {
                (colors.accent_pressed, colors.text_on_accent)
            }
            None if part.is_filled() && is_hovered => (colors.accent_hover, colors.text_on_accent),
            None if part.is_filled() => (colors.accent, colors.text_on_accent),
            None if part.is_dim() => (plain, colors.text_muted),
            None if part.is_tinted() && is_pressed => (quiet, colors.text),
            None if part.is_tinted() && is_hovered => (colors.key_assigned_hover, colors.text),
            None if part.is_tinted() => (colors.key_assigned, colors.text),
            None => (plain, colors.text),
            Some(light) if is_pressed => (quiet, light.readable_on(quiet, colors.text)),
            Some(light) => {
                // A little above the ground, or a key whose light is off would be gone.
                let dark = if is_hovered {
                    plain
                } else {
                    colors.drawing_ground.mix(colors.control, QUIET_FACE)
                };
                let face = tinted(dark, light);
                (face, light.readable_on(face, colors.text))
            }
        }
    }

    /// Paints a part that is only a light. One with an outline has no glow, which would
    /// fill the gap before the outline.
    fn paint_light(
        &self,
        part: &MapPart,
        (rect, scale): (Rect, Scale),
        has_outline: bool,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let colors = &theme.colors;
        let light = match part.light {
            Some(light) if self.enabled => light,
            // Still there, but as dim as everything else.
            Some(light) => colors.control.mix(light, 0.5),
            None => colors.control,
        };
        let has_glow = self.enabled && part.light.is_some() && !has_outline;
        let glow = light.with_alpha(GLOW_ALPHA);
        if let Shape::Ring(thickness) = part.shape {
            let width = thickness * scale.unit;
            let middle = (rect.width - width) / 2.0;
            let mut arc = |color, width| {
                let stroke = Stroke::solid(color, width);
                canvas.arc(rect.center(), middle, 0.0, 360.0, stroke);
            };
            if has_glow {
                arc(glow, width + 2.0 * GLOW);
            }
            arc(light, width);
        } else if part.label.is_empty() {
            let radius = part.radius(theme);
            if has_glow {
                canvas.fill_rect(rect.inset(-GLOW, -GLOW), radius, Fill::Solid(glow));
            }
            canvas.fill_rect(rect, radius, Fill::Solid(light));
        } else {
            // The label itself is the light, e.g. a logo.
            // A map without a body stands on the panel.
            let ground = if self.margin > 0.0 {
                colors.drawing_ground
            } else {
                colors.surface
            };
            let text = light.readable_on(ground, colors.text);
            part.paint_sign((rect, scale), text, canvas, theme);
        }
    }
}

impl MapPart {
    /// Paints the icon or the label into `rect`. Both shrink with the window
    /// instead of losing a part.
    fn paint_sign(
        &self,
        (rect, scale): (Rect, Scale),
        color: Color,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        if scale.is_colors_only {
            return;
        }
        let face = Size::new(rect.width, rect.height);
        let icon = if let Some(MapSign::Icon(icon)) = &self.sign {
            Some(*icon)
        } else if let Some((label, size)) = self.fitted((face, scale), canvas, theme) {
            let style = TextStyle {
                size,
                color,
                ..label_style(theme)
            };
            canvas.text_trimmed(label, rect, &style);
            None
        } else {
            self.stand_in
        };
        if let Some(icon) = icon {
            let usual = theme.metrics.icon_size * scale.sign;
            if self.shape == Shape::RoundEnds && usual > rect.height {
                return;
            }
            let size = usual.min(rect.height * ICON_PART);
            canvas.icon(icon, rect, size, color);
        }
    }

    /// Returns the text of the part that can be read on a `face` of this size, and how
    /// large it is: the longest form that fits at the smallest size or above it. A word
    /// that has shorter forms keeps [`WORD_ROOM`] more at each side of the face. `None`
    /// for an icon, a part without text, one too small for every form and a map too small to
    /// read.
    fn fitted(
        &self,
        (face, scale): (Size, Scale),
        text: &mut dyn TextMeasure,
        theme: &Theme,
    ) -> Option<(&str, f32)> {
        if scale.is_colors_only {
            return None;
        }
        let full = match &self.sign {
            Some(MapSign::Icon(_)) => return None,
            Some(MapSign::Text(sign)) => sign,
            None => &self.label,
        };
        let mut style = label_style(theme);
        let (usual, smallest) = (style.size * scale.sign, theme.metrics.label_min_size);
        let forms = std::iter::once(full.as_str()).chain(self.shorter.iter().copied());
        for form in forms.filter(|form| !form.is_empty()) {
            // "Num" has a shorter word too, but is short enough to stay. A sign is no word.
            let has_word = self
                .shorter
                .iter()
                .any(|short| short.chars().all(char::is_alphabetic));
            let is_word = form == full && has_word && form.chars().count() > 3;
            let width = face.width - if is_word { 2.0 * WORD_ROOM } else { 0.0 };
            style.size = smallest;
            let least = text.measure_text(form, &style, ONE_LINE);
            if least.width > width || least.height > face.height {
                continue;
            }
            style.size = usual;
            let needed = text.measure_text(form, &style, ONE_LINE);
            let fit = (width / needed.width).min(face.height / needed.height);
            let size = if fit < 1.0 { usual * fit * SNUG } else { usual };
            return Some((form, size.max(smallest)));
        }
        None
    }
}

/// Returns how a label of a part looks before it is fitted into it.
fn label_style(theme: &Theme) -> TextStyle {
    theme
        .text_style(TextRole::Caption)
        .aligned(TextAlign::Center)
}

/// Paints `name` over the part at `part`, or below it where there is no room, and always
/// on the drawing at `map`.
pub(super) fn paint_name(
    name: &str,
    (part, map): (Rect, Rect),
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    let (colors, gap) = (&theme.colors, theme.spacing.xs);
    let style = TextStyle {
        color: colors.text,
        ..label_style(theme)
    };
    let text = canvas.measure_text(name, &style, ONE_LINE);
    let width = (text.width + 2.0 * theme.spacing.s).min(map.width - 2.0 * gap);
    let height = text.height + 2.0 * gap;
    let right = map.right() - gap - width;
    let x = (part.center().x - width / 2.0).min(right).max(map.x + gap);
    let above = part.y - gap - height;
    let y = if above < map.y + gap {
        part.bottom() + gap
    } else {
        above
    };
    let place = Rect::new(x, y, width, height);
    let radius = theme.radii.medium;
    canvas.fill_rect(place, radius, Fill::Solid(colors.control));
    let line = theme.metrics.border_width;
    let edge = place.inset(line / 2.0, line / 2.0);
    canvas.stroke_rect(edge, radius, Stroke::solid(colors.text_muted, line));
    canvas.text_trimmed(name, place, &style);
}

impl Draw for PartMap {
    fn advance(&mut self, time: Duration) -> Option<Duration> {
        let lights = self.movement.as_ref()?.lights(time);
        for (part, color) in self.parts.iter_mut().zip(lights.colors) {
            part.light = Some(color);
        }
        lights.next_in
    }

    fn clicked_part(&self, pick: Pick) -> Option<usize> {
        if !self.enabled {
            return None;
        }
        match pick {
            Pick::Area(area) => {
                let spots: Vec<Spot> = self.parts.iter().map(MapPart::spot).collect();
                match picked_by(area, self.size, &spots)? {
                    MapPick::Part(part) => Some(part),
                    MapPick::Frame { .. } | MapPick::Cursor(_) | MapPick::Clear => None,
                }
            }
            Pick::Toggle => self.cursor,
            Pick::Part(part) => Some(part),
            Pick::Move(..) | Pick::Cursor(_) | Pick::Clear => None,
        }
    }

    fn set_clicked_part(&mut self, part: Option<usize>) {
        self.clicked = part;
    }

    fn show_replay(&mut self, at: Option<f32>) {
        self.replay_at = at;
    }

    fn has_key(&self, key: ScanCode) -> bool {
        self.parts.iter().any(|part| part.key == Some(key))
    }

    fn show_held_keys(&mut self, keys: &[ScanCode]) {
        self.held = keys.to_vec();
    }

    fn measure(&self, available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let width = available.width.min(theme.metrics.drawing_max_width);
        let height = if self.size.width > 0.0 {
            // In this order: whole numbers of the map stay exact DIPs.
            width * self.size.height / self.size.width
        } else {
            0.0
        };
        Size::new(width, height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        if self.size.width <= 0.0 {
            return;
        }
        let scale = self.scale(rect.width, theme);
        let place = |part: Rect| {
            Rect::new(
                rect.x + part.x * scale.unit,
                rect.y + part.y * scale.unit,
                part.width * scale.unit,
                part.height * scale.unit,
            )
        };
        let drawn = state
            .area
            .filter(|area| area.from != area.to)
            .map(|area| frame(area, self.size));
        self.paint_body(rect, canvas, theme);
        self.paint_scenery(&place, scale, canvas, theme);
        if let Some(glyph) = self.glyph {
            let size = rect.height * GLYPH_PART;
            canvas.icon(glyph, rect, size, theme.colors.text_muted);
        }
        // Where the cell of a part is now.
        let cell = |index: usize| {
            let cell = place(self.parts[index].rect);
            let sink = if self.is_down(index) { SINK } else { 0.0 };
            Rect::new(cell.x, cell.y + sink, cell.width, cell.height)
        };
        // Several could lie side by side and would cover each other.
        let is_alone = self.parts.iter().filter(|part| part.is_filled()).count() == 1;
        let is_lifted = |part: &&MapPart| self.enabled && is_alone && part.is_filled();
        let touch = |index: usize| Touch {
            is_hovered: match drawn {
                Some(drawn) => touches(drawn, self.parts[index].rect),
                None => state.part == Some(index),
            },
            is_pressed: self.is_pressed(index),
        };
        let parts = || self.parts.iter().enumerate();
        let plain = |is_light: bool| {
            let wanted = move |part: &MapPart| part.is_only_light() == is_light;
            parts().filter(move |(_, part)| !is_lifted(part) && wanted(part))
        };
        let shown = |index: usize| {
            let part = &self.parts[index];
            if self.is_replayed(index) {
                Cow::Owned(part.clone().selected(true))
            } else {
                Cow::Borrowed(part)
            }
        };
        let paint_plain = |index: usize, canvas: &mut dyn Canvas| {
            let face = face(cell(index));
            self.paint_part(&shown(index), (face, scale), touch(index), canvas, theme);
        };
        for (index, _) in plain(false) {
            paint_plain(index, canvas);
        }
        // A ring reaches over the neighbors, so all lights lie on top of all rings.
        let ringed = |(index, part): (usize, &MapPart)| {
            let color = self.outline(&shown(index), touch(index), theme)?;
            Some((face(cell(index)), part.radius(theme), color))
        };
        for (face, radius, _) in plain(true).filter_map(ringed) {
            paint_gap(face, radius, theme.colors.drawing_ground, canvas, theme);
        }
        for (face, radius, color) in plain(true).filter_map(ringed) {
            paint_outer_ring(face, radius, color, canvas, theme);
        }
        for (index, _) in plain(true) {
            paint_plain(index, canvas);
        }
        // Last, because it reaches over its neighbors.
        if let Some((index, part)) = parts().find(|(_, part)| is_lifted(part)) {
            let face = face(cell(index)).inset(-LIFT, -LIFT);
            let edge = face.inset(-LIFT_EDGE, -LIFT_EDGE);
            let radius = match part.shape {
                Shape::Round | Shape::RoundEnds => theme.radii.full,
                _ => theme.radii.medium,
            };
            canvas.fill_rect(edge, radius, Fill::Solid(theme.colors.drawing_ground));
            self.paint_part(part, (face, scale.lifted()), touch(index), canvas, theme);
        }
        let cursor = self.cursor.filter(|_| state.focused);
        if let Some((index, part)) = cursor.and_then(|at| Some((at, self.parts.get(at)?))) {
            let lifted = is_lifted(&part);
            let on = (rect, touch(index));
            self.paint_cursor(part, (cell(index), lifted), on, canvas, theme);
        }
        if let Some(drawn) = drawn {
            canvas.stroke_rect(
                place(drawn),
                theme.radii.small,
                Stroke::solid(theme.colors.accent, theme.metrics.border_width),
            );
        }
        // Last, over everything. A frame has no one part under the mouse.
        let named = state
            .part
            .filter(|_| self.picks && self.enabled && drawn.is_none());
        if let Some((index, part)) = named.and_then(|at| Some((at, self.parts.get(at)?))) {
            let lifted = is_lifted(&part);
            Self::paint_name(part, (cell(index), lifted), (rect, scale), canvas, theme);
        }
    }

    fn tell(&self, rect: Rect, _theme: &Theme) -> Telling {
        let mut telling = Telling {
            enabled: self.enabled,
            ..Telling::new(Kind::Picture)
        };
        if !(self.picks || self.tells_parts) || self.size.width <= 0.0 {
            return telling;
        }
        telling.kind = Kind::List;
        telling.several = self.chosen == Chosen::Several;
        let unit = rect.width / self.size.width;
        let parts = self.parts.iter().enumerate().map(|(index, part)| {
            let name = part.called.as_deref().or(part.title.as_deref());
            let name = name.unwrap_or(&part.label);
            let light = part.light.filter(|_| !part.color_moves);
            let color = light.zip(self.color_words.as_ref());
            let color = color.map(|(light, words)| (words.0)(light));
            let words = [name, &part.says, color.as_deref().unwrap_or_default()];
            let words: Vec<_> = words.into_iter().filter(|word| !word.is_empty()).collect();
            let place = part.rect;
            PartTelling {
                kind: if self.picks { Kind::Part } else { Kind::Text },
                name: words.join(", "),
                rect: Rect::new(
                    rect.x + place.x * unit,
                    rect.y + place.y * unit,
                    place.width * unit,
                    place.height * unit,
                ),
                is_on: (self.picks && self.chosen != Chosen::None).then_some(part.selected),
                has_cursor: self.cursor == Some(index),
            }
        });
        telling.parts = parts.collect();
        telling
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{measure, render};
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Interaction;
    use crate::program::{Cursor, InputEvent, Key, Program};

    /// Three keys in a row and one below the first.
    fn rects() -> Vec<Rect> {
        vec![
            Rect::new(0.0, 0.0, 1.0, 1.0),
            Rect::new(1.0, 0.0, 1.0, 1.0),
            Rect::new(2.5, 0.0, 1.5, 1.0),
            Rect::new(0.0, 1.0, 2.0, 1.0),
        ]
    }

    fn spots(rects: Vec<Rect>) -> Vec<Spot> {
        let parts = rects.into_iter().map(|rect| MapPart::new(rect, ""));
        parts.map(|part| part.spot()).collect()
    }

    const SIZE: Size = Size::new(4.0, 2.0);

    fn area(from: (f32, f32), to: (f32, f32)) -> Area {
        Area {
            from: Point::new(from.0 / SIZE.width, from.1 / SIZE.height),
            to: Point::new(to.0 / SIZE.width, to.1 / SIZE.height),
            size: Size::ZERO,
        }
    }

    fn map() -> PartMap {
        let parts = rects()
            .into_iter()
            .zip(["Q", "W", "E", "A"])
            .map(|(rect, label)| MapPart::new(rect, label))
            .collect();
        PartMap::new(SIZE, parts)
    }

    #[test]
    fn picked_by_click_is_the_part_even_with_a_shaking_hand() {
        let picked = picked_by(area((1.2, 0.5), (1.4, 0.6)), SIZE, &spots(rects()));

        assert_eq!(picked, Some(MapPick::Part(1)));
    }

    #[test]
    fn picked_by_frame_is_all_it_touches_in_any_direction() {
        let expected = Some(MapPick::Frame {
            start: Some(1),
            parts: vec![0, 1, 3],
        });

        let up_left = picked_by(area((1.5, 0.9), (0.5, 0.2)), SIZE, &spots(rects()));
        assert_eq!(
            up_left,
            Some(MapPick::Frame {
                start: Some(1),
                parts: vec![0, 1],
            })
        );
        let down_left = picked_by(area((1.5, 0.5), (0.5, 1.5)), SIZE, &spots(rects()));
        assert_eq!(down_left, expected);
    }

    #[test]
    fn picked_by_click_between_the_parts_is_nothing() {
        assert_eq!(
            picked_by(area((2.2, 0.5), (2.2, 0.5)), SIZE, &spots(rects())),
            None
        );
    }

    #[test]
    fn told_parts_are_texts_while_nothing_can_be_picked() {
        let rect = Rect::new(0.0, 0.0, 400.0, 200.0);
        let tell = |map: PartMap| map.tell(rect, &Theme::dark());
        assert_eq!(tell(map()).parts, []);

        let telling = tell(map().told_parts());
        assert_eq!(telling.kind, Kind::List);
        let parts: Vec<_> = telling
            .parts
            .iter()
            .map(|part| (part.kind, &*part.name))
            .collect();
        assert_eq!(parts[0], (Kind::Text, "Q"));
        assert!(telling.parts.iter().all(|part| part.is_on.is_none()));
    }

    #[test]
    fn next_part_goes_along_the_rows_and_stops_at_the_edge() {
        let rects = spots(rects());
        assert_eq!(next_part(&rects, None, (1, 0)), Some(0));
        assert_eq!(next_part(&rects, Some(0), (1, 0)), Some(1));
        assert_eq!(next_part(&rects, Some(1), (1, 0)), Some(2));
        assert_eq!(next_part(&rects, Some(2), (1, 0)), None);
        assert_eq!(next_part(&rects, Some(0), (0, 1)), Some(3));
        assert_eq!(next_part(&rects, Some(3), (0, -1)), Some(0));
        assert_eq!(next_part(&rects, Some(0), (0, -1)), None);
    }

    #[test]
    fn next_part_prefers_the_row_to_a_nearer_part_in_another_row() {
        // A wide key below two narrow ones, with a neighbour on its right.
        let rects = spots(vec![
            Rect::new(0.0, 0.0, 1.0, 1.0),
            Rect::new(3.0, 0.0, 1.0, 1.0),
            Rect::new(0.0, 1.0, 6.0, 1.0),
            Rect::new(6.0, 1.0, 1.0, 1.0),
        ]);

        assert_eq!(next_part(&rects, Some(2), (1, 0)), Some(3));
        assert_eq!(next_part(&rects, Some(3), (-1, 0)), Some(2));
        assert_eq!(next_part(&rects, Some(3), (0, -1)), None);
    }

    /// A key, a wheel in its ring and another key.
    fn wheel_parts() -> Vec<MapPart> {
        vec![
            MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "Q"),
            MapPart::new(Rect::new(1.5, 0.5, 1.0, 1.0), "Wheel")
                .round()
                .icon(Some(Glyph::TURN)),
            MapPart::ring(Rect::new(1.2, 0.2, 1.6, 1.6), 0.2),
            MapPart::new(Rect::new(3.0, 0.0, 1.0, 1.0), "W"),
        ]
    }

    #[test]
    fn picked_by_click_tells_the_round_wheel_from_its_ring() {
        let spots: Vec<Spot> = wheel_parts().iter().map(MapPart::spot).collect();
        let click = |x, y| picked_by(area((x, y), (x, y)), SIZE, &spots);

        assert_eq!(click(2.0, 1.0), Some(MapPick::Part(1)));
        // In the corner beside the circle.
        assert_eq!(click(1.52, 0.52), Some(MapPick::Part(2)));
        assert_eq!(click(1.3, 1.0), Some(MapPick::Part(2)));
    }

    #[test]
    fn next_part_goes_through_the_ring_into_its_wheel_and_out() {
        let spots: Vec<Spot> = wheel_parts().iter().map(MapPart::spot).collect();
        let walk = |start, step| {
            std::iter::successors(Some(start), |&at| next_part(&spots, Some(at), step))
                .take(5)
                .collect::<Vec<_>>()
        };

        assert_eq!(walk(0, (1, 0)), [0, 2, 1, 3]);
        assert_eq!(walk(3, (-1, 0)), [3, 2, 1, 0]);
    }

    #[test]
    fn part_map_draws_the_ring_as_a_circle_and_an_icon_in_place_of_the_label() {
        let light = Color::rgba(1, 2, 3, 255);
        let mut parts = wheel_parts();
        parts[2] = parts[2].clone().light(Some(light));

        let (_, canvas) = render::<()>(PartMap::new(SIZE, parts), Size::new(400.0, 200.0), None);

        assert_eq!(canvas.texts(), ["Q", "W"]);
        let has = |wanted: &dyn Fn(&DrawCall) -> bool| canvas.calls().iter().any(wanted);
        assert!(has(&|call| matches!(
            call,
            DrawCall::Icon {
                glyph: Glyph::TURN,
                ..
            }
        )));
        assert!(has(&|call| matches!(
            call,
            DrawCall::Arc { stroke, .. } if stroke.color == light
        )));
    }

    #[test]
    fn part_map_draws_scenery_that_cannot_be_picked() {
        let shape = Rect::new(2.0, 1.0, 2.0, 1.0);
        let map = map().scenery(vec![MapPart::new(shape, "")]).on_pick(Some);
        let id = map.clickable_ids()[0];
        let place = (3.0, 1.5);

        assert_eq!(map.pick(id, Pick::Area(area(place, place))), None);
        let (_, canvas) = render::<MapPick>(map, Size::new(400.0, 200.0), None);
        let mut calls = canvas.calls().iter();
        assert!(calls.any(|call| matches!(
            call,
            DrawCall::StrokeRect { rect, .. } if rect.x > 200.0 && rect.y > 100.0
        )));
    }

    /// A part with round ends and an icon, twice as wide as high.
    fn roller() -> MapPart {
        MapPart::new(Rect::new(0.0, 0.0, 2.0, 1.0), "Roller")
            .icon(Some(Glyph::VOLUME))
            .round_ends()
    }

    #[test]
    fn picked_by_click_on_a_part_with_round_ends_follows_its_shape() {
        let spots = [roller().spot()];
        let click = |x, y| picked_by(area((x, y), (x, y)), SIZE, &spots);

        assert_eq!(click(1.0, 0.05), Some(MapPick::Part(0)));
        assert_eq!(click(0.05, 0.5), Some(MapPick::Part(0)));
        assert_eq!(click(0.05, 0.05), None);
        assert_eq!(click(1.95, 0.95), None);
    }

    #[test]
    fn part_map_leaves_out_the_icon_of_a_round_ended_part_that_does_not_fit_whole() {
        let icons = |width: f32| {
            let map = PartMap::new(SIZE, vec![roller()]);
            let (_, canvas) = render::<()>(map, Size::new(width, width / 2.0), None);
            let calls = canvas.calls().iter();
            calls
                .filter(|call| matches!(call, DrawCall::Icon { .. }))
                .count()
        };

        // The part is a quarter of the width high, and the icon 16.
        assert_eq!((icons(60.0), icons(80.0)), (0, 1));
    }

    #[test]
    fn part_map_draws_scenery_with_the_shape_of_each() {
        let map = map().scenery(vec![roller()]);
        let (_, canvas) = render::<()>(map, Size::new(400.0, 200.0), None);
        let full = Theme::dark().radii.full;
        let mut calls = canvas.calls().iter();

        assert!(calls.any(|call| matches!(
            call,
            DrawCall::StrokeRect { radius, .. } if (radius - full).abs() < 0.01
        )));
    }

    #[test]
    fn part_map_draws_a_screen_with_its_label_that_cannot_be_picked() {
        let map = map()
            .screen(Rect::new(2.0, 1.0, 2.0, 1.0), "OLED")
            .on_pick(Some);
        let id = map.clickable_ids()[0];
        let place = (3.0, 1.5);

        assert_eq!(map.pick(id, Pick::Area(area(place, place))), None);
        let (_, canvas) = render::<MapPick>(map, Size::new(400.0, 200.0), None);
        assert_eq!(canvas.texts(), ["OLED", "Q", "W", "E", "A"]);
    }

    #[test]
    fn part_map_shows_the_cursor_only_with_the_focus() {
        let paint = |focused| {
            let mut canvas = RecordingCanvas::new();
            let state = State {
                focused,
                ..State::default()
            };
            map().cursor(Some(1)).paint(
                Rect::new(0.0, 0.0, 400.0, 200.0),
                &mut canvas,
                &Theme::dark(),
                state,
            );
            let strokes = canvas.calls().iter();
            strokes
                .filter(|call| matches!(call, DrawCall::StrokeRect { .. }))
                .count()
        };

        assert_eq!(paint(false), 0);
        // The ring and the gap round the key.
        assert_eq!(paint(true), 2);
    }

    /// Returns where the outlines of `color` lie on `map`, up to their outer edge, with the
    /// frame `area` that the mouse draws.
    fn outlines(map: &PartMap, color: Color, state: State) -> Vec<Rect> {
        let mut canvas = RecordingCanvas::new();
        let place = Rect::new(0.0, 0.0, 400.0, 200.0);
        map.paint(place, &mut canvas, &Theme::dark(), state);
        let calls = canvas.calls().iter();
        let outlines = calls.filter_map(|call| match call {
            DrawCall::StrokeRect { rect, stroke, .. } if stroke.color == color => {
                let reach = -stroke.width / 2.0;
                Some(rect.inset(reach, reach))
            }
            _ => None,
        });
        outlines.collect()
    }

    #[test]
    fn part_map_cursor_lies_outside_whatever_the_part_has_round_it() {
        let focus = Theme::dark().colors.focus;
        let focused = State {
            focused: true,
            ..State::default()
        };
        let white = Some(focus);
        let cursor = |part: MapPart| {
            let mut map = map().cursor(Some(1));
            map.parts[1] = part.selected(true);
            *outlines(&map, focus, focused).last().unwrap()
        };
        let face = Rect::new(101.0, 1.0, 98.0, 98.0);
        let place = rects()[1];

        // Lit: its own ring is inside its edge.
        assert_eq!(
            cursor(MapPart::new(place, "W").light(white)),
            face.inset(-4.0, -4.0)
        );
        // The only picked one reaches farther.
        assert_eq!(
            cursor(MapPart::new(place, "W")),
            face.inset(-LIFT - 4.0, -LIFT - 4.0)
        );
        // Its own ring is outside.
        assert_eq!(
            cursor(MapPart::strip(place).light(white)),
            face.inset(-8.0, -8.0)
        );
    }

    #[test]
    fn part_map_puts_the_rings_of_picked_strips_below_all_their_lights() {
        let colors = Theme::dark().colors;
        let light = Color::rgba(250, 250, 250, 255);
        let strip = |x| MapPart::strip(Rect::new(x, 0.0, 1.0, 1.0)).light(Some(light));
        let parts = vec![strip(0.0).selected(true), strip(1.0).selected(true)];
        let map = PartMap::new(SIZE, parts);

        let (_, canvas) = render::<()>(map, Size::new(400.0, 200.0), None);

        let painted: Vec<Color> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::StrokeRect { stroke, .. } => Some(stroke.color),
                DrawCall::FillRect {
                    fill: Fill::Solid(color),
                    ..
                } => Some(*color),
                _ => None,
            })
            .collect();
        let (gap, ring) = (colors.drawing_ground, colors.focus);
        assert_eq!(painted, [gap, gap, ring, ring, light, light]);
    }

    #[test]
    fn part_map_puts_a_ring_round_a_picked_strip_without_a_light() {
        let mut map = map();
        map.parts[1] = MapPart::strip(rects()[1]).selected(true);

        let (_, canvas) = render::<()>(map.clone(), Size::new(400.0, 200.0), None);

        let colors = Theme::dark().colors;
        assert!(!canvas.fill_colors().contains(&colors.accent));
        assert_eq!(outlines(&map, colors.focus, State::default()).len(), 1);
    }

    #[test]
    fn part_map_outlines_what_the_frame_of_the_mouse_reaches() {
        let colors = Theme::dark().colors;
        let light = Some(Color::rgba(255, 200, 0, 255));
        let mut map = map();
        map.parts[0] = MapPart::new(rects()[0], "Q").light(light);
        map.parts[1] = MapPart::strip(rects()[1]).light(light);
        map.parts[2] = MapPart::new(rects()[2], "E").light(light).selected(true);
        let framed = State {
            area: Some(area((0.5, 0.5), (3.0, 0.6))),
            ..State::default()
        };

        assert_eq!(
            outlines(&map, colors.text_muted, State::default()),
            [] as [Rect; 0]
        );
        assert_eq!(
            outlines(&map, colors.text_muted, framed),
            [
                Rect::new(1.0, 1.0, 98.0, 98.0),
                Rect::new(101.0, 1.0, 98.0, 98.0).inset(-4.0, -4.0)
            ]
        );
        assert_eq!(outlines(&map, colors.focus, framed).len(), 1);
    }

    #[test]
    fn part_map_keeps_its_proportions() {
        let element: Element<()> = map().into();
        let size = measure(&element);

        assert!((size.height - size.width / 2.0).abs() < 0.01, "{size:?}");
    }

    #[test]
    fn part_map_lights_the_label_and_outlines_the_picked_part() {
        let light = Color::rgba(255, 200, 0, 255);
        let mut map = map();
        map.parts[0] = map.parts[0].clone().light(Some(light)).selected(true);

        let (_, canvas) = render::<()>(map, Size::new(400.0, 200.0), None);

        assert_eq!(canvas.texts(), ["Q", "W", "E", "A"]);
        let colors = Theme::dark().colors;
        assert_eq!(label_colors(&canvas)[..2], [light, colors.text]);
        assert!(!canvas.fill_colors().contains(&colors.accent));
        let outlines = canvas.calls().iter().filter(
            |call| matches!(call, DrawCall::StrokeRect { stroke, .. } if stroke.color == colors.focus),
        );
        assert_eq!(outlines.count(), 1);
    }

    /// Returns the colors of the painted labels.
    fn label_colors(canvas: &RecordingCanvas) -> Vec<Color> {
        let calls = canvas.calls().iter();
        calls
            .filter_map(|call| match call {
                DrawCall::Text { style, .. } => Some(style.color),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn part_map_label_can_be_read_in_every_light() {
        let steps = [0, 40, 85, 128, 170, 255];
        let theme = Theme::dark();
        for (r, g, b) in steps
            .iter()
            .flat_map(|&r| steps.map(|g| (r, g)))
            .flat_map(|(r, g)| steps.map(|b| (r, g, b)))
        {
            let light = Color::rgba(r, g, b, 255);
            let part = MapPart::new(Rect::default(), "Q").light(Some(light));
            for (is_hovered, is_pressed) in [(false, false), (true, false), (false, true)] {
                let touch = Touch {
                    is_hovered,
                    is_pressed,
                };
                let (face, sign) = map().key_colors(&part, touch, &theme);

                assert!(sign.contrast(face) >= 4.5, "{light:?} on {face:?}");
            }
        }
    }

    #[test]
    fn part_map_darkens_the_keys_that_are_held_and_never_uses_the_accent_for_it() {
        let colors = Theme::dark().colors;
        let light = Color::rgba(255, 200, 0, 255);
        let key = ScanCode::new(1);
        for part in [
            MapPart::new(Rect::new(0.0, 0.0, 95.0, 90.0), "Q"),
            MapPart::new(Rect::new(0.0, 0.0, 95.0, 90.0), "Q").light(Some(light)),
            MapPart::new(Rect::new(0.0, 0.0, 95.0, 90.0), "Q").tone(PartTone::Tinted),
        ] {
            for is_enabled in [true, false] {
                let parts = vec![part.clone().pressed_by(Some(key))];
                let mut map = PartMap::new(Size::new(100.0, 100.0), parts).enabled(is_enabled);
                map.show_held_keys(&[key]);

                let (_, canvas) = render::<()>(map, Size::new(100.0, 100.0), None);

                assert_eq!(canvas.fill_colors(), [colors.background]);
            }
        }
    }

    #[test]
    fn part_map_moves_its_lights_and_says_when_they_change_again() {
        let colors = |time: Duration| {
            let red = u8::try_from(time.as_secs()).unwrap() + 200;
            vec![Color::rgba(red, 200, 200, 255); 4]
        };
        let mut map = map().moving(move |time| MapLights {
            colors: colors(time),
            next_in: (time < Duration::from_secs(5)).then_some(Duration::from_secs(1)),
        });
        assert_eq!(map.parts[3].light, Some(Color::rgba(200, 200, 200, 255)));

        assert_eq!(
            map.advance(Duration::from_secs(4)),
            Some(Duration::from_secs(1))
        );
        assert_eq!(map.parts[3].light, Some(Color::rgba(204, 200, 200, 255)));
        assert_eq!(map.advance(Duration::from_secs(5)), None);
        assert_eq!(self::map().advance(Duration::ZERO), None);
    }

    #[test]
    fn lights_ask_for_at_most_20_pictures_a_second() {
        for (asked, expected) in [(0, 50), (16, 50), (50, 50), (70, 70)] {
            let mut map = map().moving(move |_| MapLights {
                colors: Vec::new(),
                next_in: Some(Duration::from_millis(asked)),
            });
            let expected = Duration::from_millis(expected);
            assert_eq!(map.advance(Duration::ZERO), Some(expected), "{asked}");
        }
    }

    #[test]
    fn part_map_sends_picks_and_nothing_while_it_is_only_shown() {
        let element = map().cursor(Some(3)).on_pick(Some);
        let ids = element.clickable_ids();
        let id = ids[0];

        assert_eq!(element.pick(id, Pick::Toggle), Some(MapPick::Part(3)));
        assert_eq!(element.pick(id, Pick::Clear), Some(MapPick::Clear));
        assert_eq!(
            element.pick(id, Pick::Move(0, -1)),
            Some(MapPick::Cursor(0))
        );
        let shown: Element<()> = map().into();
        assert_eq!(shown.clickable_ids(), []);
    }

    /// Paints one part, on an enabled map or not.
    fn painted(part: MapPart, enabled: bool) -> RecordingCanvas {
        let map = PartMap::new(Size::new(1.0, 1.0), vec![part]).enabled(enabled);
        render::<()>(map, Size::new(40.0, 40.0), None).1
    }

    fn key() -> MapPart {
        MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "Q")
    }

    #[test]
    fn part_map_dims_one_part_and_leaves_the_others_as_they_are() {
        let colors = Theme::dark().colors;
        let mut map = map();
        map.parts[1] = map.parts[1].clone().tone(PartTone::Dim);

        let (_, canvas) = render::<()>(map, Size::new(400.0, 200.0), None);

        let faces = canvas.fill_colors();
        assert_eq!(
            [faces[0], faces[2], faces[3]],
            [colors.control; 3],
            "{faces:?}"
        );
        assert!(faces[1].contrast(colors.surface) < colors.control.contrast(colors.surface));
        assert_ne!(faces[1], colors.surface);
        let labels = label_colors(&canvas);
        assert_eq!(
            labels,
            [colors.text, colors.text_muted, colors.text, colors.text]
        );
        assert!(labels[1].contrast(faces[1]) >= 4.5);
    }

    #[test]
    fn part_map_picks_a_dim_part_like_any_other_and_then_shows_it_like_them() {
        let mut map = map().cursor(Some(1));
        map.parts[1] = map.parts[1].clone().tone(PartTone::Dim);
        let element = map.on_pick(Some);
        let id = element.clickable_ids()[0];
        let place = (1.5, 0.5);

        assert_eq!(
            element.pick(id, Pick::Area(area(place, place))),
            Some(MapPick::Part(1))
        );
        assert_eq!(element.pick(id, Pick::Toggle), Some(MapPick::Part(1)));
        assert_eq!(
            painted(key().tone(PartTone::Dim).selected(true), true).calls(),
            painted(key().selected(true), true).calls()
        );
    }

    /// Returns a program that shows two keys of 100 by 100 side by side, with 100 free after
    /// them. It ignores what is picked.
    fn hovering(parts: [MapPart; 2], enabled: bool) -> Program<(), ()> {
        let view = move |(): &()| {
            let map = PartMap::new(Size::new(3.0, 1.0), parts.to_vec()).enabled(enabled);
            map.on_pick(|_| None)
        };
        let mut program = Program::new((), |(), ()| (), view, Theme::dark());
        program.resize(Size::new(300.0, 100.0), &mut RecordingCanvas::new());
        program
    }

    fn two(part: impl Fn(MapPart) -> MapPart) -> [MapPart; 2] {
        [0.0, 1.0].map(|x| part(MapPart::new(Rect::new(x, 0.0, 1.0, 1.0), "Q")))
    }

    fn move_to(program: &mut Program<(), ()>, x: f32) -> bool {
        let event = InputEvent::PointerMoved(Point::new(x, 50.0));
        program.handle(event, &mut RecordingCanvas::new())
    }

    fn picture(program: &Program<(), ()>) -> RecordingCanvas {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        canvas
    }

    #[test]
    fn part_map_is_painted_again_only_when_another_part_is_under_the_mouse() {
        let mut program = hovering(two(|part| part), true);

        let moves = [
            (20.0, true, "onto the first"),
            (21.0, false, "on it"),
            (80.0, false, "on it"),
            (120.0, true, "onto the second"),
            (180.0, false, "on it"),
            (220.0, true, "beside both"),
            (280.0, false, "beside both"),
            (150.0, true, "back"),
        ];
        for (x, is_painted, name) in moves {
            assert_eq!(move_to(&mut program, x), is_painted, "{x}: {name}");
        }
        let mut leave = || program.handle(InputEvent::PointerLeft, &mut RecordingCanvas::new());
        assert!(leave());
        assert!(!leave());
    }

    #[test]
    fn part_map_shows_only_the_part_under_the_mouse_as_hovered() {
        let colors = Theme::dark().colors;
        let light = Color::rgba(255, 200, 0, 255);
        let faces = |parts: [MapPart; 2], x| {
            let mut program = hovering(parts, true);
            move_to(&mut program, x);
            let fills = picture(&program).fill_colors();
            // After the window and before the name of the part.
            (fills[1], fills[2])
        };

        let plain = two(|part| part);
        assert_eq!(
            faces(plain.clone(), 50.0),
            (colors.control_hover, colors.control)
        );
        assert_eq!(
            faces(plain.clone(), 150.0),
            (colors.control, colors.control_hover)
        );
        assert_eq!(faces(plain, 250.0), (colors.control, colors.control));
        assert_eq!(
            faces(two(|part| part.tone(PartTone::Tinted)), 50.0),
            (colors.key_assigned_hover, colors.key_assigned)
        );
        assert_eq!(
            faces(two(|part| part.selected(true)), 50.0),
            (colors.accent_hover, colors.accent)
        );
        // A lit key gets an outline.
        let mut lit = hovering(two(|part| part.light(Some(light))), true);
        // Those of keys: the name of the part has an outline of its own.
        let radius = Theme::dark().radii.small;
        let strokes = |program: &Program<(), ()>| {
            let picture = picture(program);
            let calls = picture.calls().iter();
            let colors = calls.filter_map(|call| match call {
                DrawCall::StrokeRect {
                    stroke, radius: of, ..
                } if (of - radius).abs() < 0.01 => Some(stroke.color),
                _ => None,
            });
            colors.collect::<Vec<Color>>()
        };
        assert_eq!(strokes(&lit), []);
        move_to(&mut lit, 50.0);
        assert_eq!(strokes(&lit), [colors.text_muted]);
    }

    #[test]
    fn part_map_shows_no_hover_while_the_button_went_down_elsewhere() {
        let view = |(): &()| {
            let map = || PartMap::new(Size::new(2.0, 1.0), two(|part| part).to_vec());
            Element::column(vec![map().on_pick(|_| None), map().on_pick(|_| None)])
        };
        let mut program = Program::new((), |(), ()| (), view, Theme::dark());
        program.resize(Size::new(200.0, 300.0), &mut RecordingCanvas::new());
        let hover = Fill::Solid(Theme::dark().colors.control_hover);
        let hovered = |program: &Program<(), ()>| {
            let picture = picture(program);
            let calls = picture.calls().iter();
            let rows = calls.filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. } if *fill == hover => Some(rect.y > 100.0),
                _ => None,
            });
            rows.collect::<Vec<bool>>()
        };
        let below = InputEvent::PointerMoved(Point::new(50.0, 150.0));
        program.handle(below, &mut RecordingCanvas::new());
        assert_eq!(hovered(&program), [true]);

        let press = InputEvent::PointerPressed(Point::new(50.0, 50.0));
        program.handle(press, &mut RecordingCanvas::new());
        program.handle(below, &mut RecordingCanvas::new());

        assert_eq!(hovered(&program), [false], "only the frame above");
    }

    #[test]
    fn keyboard_map_keeps_the_hand_between_its_keys() {
        let view = |&cursor: &usize| {
            let parts = [0.0, 2.0].map(|x| MapPart::new(Rect::new(x, 0.0, 1.0, 1.0), "Q"));
            let map = PartMap::new(Size::new(3.0, 1.0), parts.to_vec()).cursor(Some(cursor));
            map.on_pick(|pick| match pick {
                MapPick::Cursor(part) => Some(part),
                _ => None,
            })
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(0, |cursor, part| *cursor = part, view, Theme::dark());
        program.resize(Size::new(300.0, 100.0), &mut text);
        let between = Point::new(150.0, 50.0);

        program.handle(InputEvent::PointerMoved(between), &mut text);
        assert_eq!(program.cursor(), Cursor::Hand);

        program.handle(InputEvent::PointerPressed(between), &mut text);
        program.handle(InputEvent::PointerReleased(between), &mut text);
        program.handle(InputEvent::Key(Key::Right), &mut text);
        assert_eq!(program.model(), &1, "the click gave it the focus");
    }

    #[test]
    fn part_map_disabled_shows_nothing_under_the_mouse() {
        let mut program = hovering(two(|part| part), false);
        let before = picture(&program);

        move_to(&mut program, 50.0);

        assert_eq!(picture(&program).calls(), before.calls());
        assert!(!move_to(&mut program, 150.0));
    }

    #[test]
    fn part_map_keeps_the_hover_while_the_button_is_down_until_a_frame_is_drawn() {
        let colors = Theme::dark().colors;
        let mut program = hovering(two(|part| part), true);
        let press = InputEvent::PointerPressed(Point::new(50.0, 50.0));
        let hovered = |program: &Program<(), ()>| {
            let fills = picture(program).fill_colors();
            let is_hovered = |color: &&Color| **color == colors.control_hover;
            fills.iter().filter(is_hovered).count()
        };
        move_to(&mut program, 50.0);

        program.handle(press, &mut RecordingCanvas::new());
        assert_eq!(hovered(&program), 1);

        // The frame reaches both, also from beside them.
        move_to(&mut program, 150.0);
        assert_eq!(hovered(&program), 2);
        move_to(&mut program, 250.0);
        assert_eq!(hovered(&program), 2);
    }

    #[test]
    fn part_map_shows_a_dim_part_under_a_frame() {
        let part = key().tone(PartTone::Dim);
        let framed = Touch {
            is_hovered: true,
            is_pressed: false,
        };
        let (face, _) = map().key_colors(&part, framed, &Theme::dark());

        assert_eq!(face, Theme::dark().colors.control_hover);
    }

    #[test]
    fn part_map_shows_a_tinted_part_under_a_frame_and_pressed() {
        let colors = Theme::dark().colors;
        let part = key().tone(PartTone::Tinted);
        let faces =
            [(false, false), (true, false), (false, true)].map(|(is_hovered, is_pressed)| {
                let touch = Touch {
                    is_hovered,
                    is_pressed,
                };
                map().key_colors(&part, touch, &Theme::dark()).0
            });

        let expected = [
            colors.key_assigned,
            colors.key_assigned_hover,
            colors.background,
        ];
        assert_eq!(faces, expected);
        assert_ne!(faces[0], faces[1]);
    }

    #[test]
    fn part_map_tints_a_tinted_part_and_fills_a_picked_one() {
        let colors = Theme::dark().colors;
        let tinted = key().tone(PartTone::Tinted);

        let canvas = painted(tinted.clone(), true);
        assert_eq!(canvas.fill_colors(), [colors.key_assigned]);
        assert_eq!(label_colors(&canvas), [colors.text]);

        for part in [tinted, key(), key().tone(PartTone::Dim)] {
            let canvas = painted(part.selected(true), true);

            assert_eq!(canvas.fill_colors(), [colors.drawing_ground, colors.accent]);
            assert_eq!(label_colors(&canvas), [colors.text_on_accent]);
            let calls = canvas.calls().iter();
            let mut outlines = calls.filter(|call| matches!(call, DrawCall::StrokeRect { .. }));
            assert!(outlines.next().is_none());
        }
    }

    #[test]
    fn part_map_lifts_a_picked_part_only_when_it_is_the_only_one() {
        let colors = Theme::dark().colors;
        let faces = |picked: usize| {
            let mut map = map();
            for part in &mut map.parts[..picked] {
                *part = part.clone().selected(true);
            }
            let (_, canvas) = render::<()>(map, Size::new(400.0, 200.0), None);
            let calls = canvas.calls().iter();
            let widths = calls.filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. } if *fill == Fill::Solid(colors.accent) => {
                    Some(rect.width)
                }
                _ => None,
            });
            widths.collect::<Vec<_>>()
        };

        let (alone, two) = (faces(1), faces(2));

        assert_eq!((alone.len(), two.len()), (1, 2));
        assert!((alone[0] - two[0] - 2.0 * LIFT).abs() < 0.01);
    }

    #[test]
    fn part_map_that_is_disabled_tells_a_tinted_part_from_a_dim_one_without_the_accent() {
        let colors = Theme::dark().colors;

        let tinted = painted(key().tone(PartTone::Tinted), false);
        let dim = painted(key().tone(PartTone::Dim), false);

        assert_eq!(tinted.fill_colors(), [colors.control]);
        assert_ne!(dim.fill_colors(), tinted.fill_colors());
        assert_eq!(label_colors(&tinted), [colors.text_muted]);
        assert_eq!(label_colors(&dim), [colors.text_muted]);
    }

    #[test]
    fn part_map_shows_a_sign_in_place_of_the_label_and_of_the_usual_icon() {
        let mute = key().icon(Some(Glyph::MUTE));

        let text = painted(mute.clone().sign(MapSign::Text("B1".to_owned())), true);
        let icon = painted(mute.sign(MapSign::Icon(Glyph::BLUETOOTH)), true);

        assert_eq!(text.texts(), ["B1"]);
        let icons = |canvas: &RecordingCanvas| {
            let calls = canvas.calls().iter();
            calls
                .filter_map(|call| match call {
                    DrawCall::Icon { glyph, .. } => Some(*glyph),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(icons(&text), []);
        assert_eq!(icon.texts(), [] as [&str; 0]);
        assert_eq!(icons(&icon), [Glyph::BLUETOOTH]);
    }

    #[test]
    fn part_map_shrinks_a_long_sign_like_a_label() {
        // On a face 98 wide the test canvas takes 102 for it at the usual size.
        let text = "Bluetooth devices";
        let label = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), text);
        let painted = |part| {
            let map = PartMap::new(Size::new(1.0, 1.0), vec![part]);
            render::<()>(map, Size::new(100.0, 100.0), None).1
        };

        let sign = painted(key().sign(MapSign::Text(text.to_owned())));

        assert_eq!(sign.calls(), painted(label).calls());
        let usual = Theme::dark().text_style(TextRole::Caption).size;
        assert!(sign.calls().iter().any(|call| matches!(
            call,
            DrawCall::Text { style, .. } if style.size < usual
        )));
    }

    /// Returns the top of every rectangle that `map` paints.
    fn tops(map: PartMap) -> Vec<f32> {
        let (_, canvas) = render::<()>(map, Size::new(400.0, 200.0), None);
        let calls = canvas.calls().iter();
        let rects = calls.filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } | DrawCall::StrokeRect { rect, .. } => Some(rect.y),
            _ => None,
        });
        rects.collect()
    }

    /// Returns how far each rectangle of `after` is below the one of `before`.
    fn moved(before: PartMap, after: PartMap) -> Vec<f32> {
        let (before, after) = (tops(before), tops(after));
        assert_eq!(before.len(), after.len());
        after
            .iter()
            .zip(&before)
            .map(|(now, was)| now - was)
            .collect()
    }

    #[test]
    fn part_map_sinks_and_fills_a_part_while_the_replay_holds_it() {
        let accent = Theme::dark().colors.accent;
        let shown = |at| {
            let mut map = map().replayed([(1, 0.25..0.5), (1, 0.75..1.0)]);
            map.show_replay(at);
            let (_, canvas) = render::<()>(map.clone(), Size::new(400.0, 200.0), None);
            let filled = canvas.fill_colors();
            let filled = filled.iter().filter(|&&color| color == accent).count();
            (moved(self::map(), map)[1], filled)
        };

        assert_eq!(shown(None), (0.0, 0));
        assert_eq!(shown(Some(0.0)), (0.0, 0));
        assert_eq!(shown(Some(0.25)), (2.0, 1));
        assert_eq!(shown(Some(0.5)), (0.0, 0));
        assert_eq!(shown(Some(0.8)), (2.0, 1));
    }

    #[test]
    fn part_map_moves_the_picked_part_down_with_its_lift_and_edge() {
        let mut map = map();
        map.parts[1] = map.parts[1].clone().selected(true);

        let mut clicked = map.clone();
        clicked.clicked = Some(1);

        let by = moved(map, clicked);

        // The three other faces stay; the picked one goes with what is round it.
        assert_eq!(by[..3], [0.0; 3]);
        assert!(by.len() > 4, "{by:?}");
        assert_eq!(by[3..], vec![2.0; by.len() - 3]);
    }

    /// The keys of `map()` on a body half a key wide.
    fn bodied() -> PartMap {
        map().body(0.5)
    }

    #[test]
    fn part_map_body_is_a_dark_ground_with_an_outline() {
        let theme = Theme::dark();

        let (_, canvas) = render::<()>(bodied(), Size::new(500.0, 300.0), None);

        let whole = Rect::new(0.0, 0.0, 500.0, 300.0);
        assert_eq!(
            canvas.calls()[..2],
            [
                DrawCall::FillRect {
                    rect: whole,
                    radius: theme.radii.drawing,
                    fill: Fill::Solid(theme.colors.drawing_ground),
                },
                DrawCall::StrokeRect {
                    rect: whole.inset(0.5, 0.5),
                    radius: theme.radii.drawing,
                    stroke: Stroke::solid(theme.colors.line, theme.metrics.border_width),
                },
            ]
        );
    }

    #[test]
    fn part_map_with_a_body_narrower_than_a_readable_one_shows_colors_and_no_signs() {
        let theme = Theme::dark();
        let least = theme.metrics.drawing_min_width;
        let light = Color::rgba(0, 0, 90, 255);
        let mut map = bodied().screen(Rect::new(0.0, 0.0, 1.0, 1.0), "OLED");
        map.parts[0] = map.parts[0].clone().light(Some(light));
        map.parts[1] = map.parts[1].clone().icon(Some(Glyph::KEYBOARD));
        map.parts[2] = map.parts[2].clone().or_icon(Glyph::KEYBOARD);
        map.parts[3] = MapPart::strip(map.parts[3].rect)
            .named("Logo")
            .light(Some(light));
        let shown = |width| {
            let (_, canvas) = render::<()>(map.clone(), Size::new(width, 360.0), None);
            canvas
        };

        let (narrow, readable) = (shown(least - 1.0), shown(least));

        assert_eq!(narrow.texts(), Vec::<&str>::new());
        let has_icon = |call: &DrawCall| matches!(call, DrawCall::Icon { .. });
        assert!(!narrow.calls().iter().any(has_icon));
        assert!(narrow.fill_colors().contains(&light));
        assert!(narrow.fill_colors().contains(&theme.colors.control));
        assert!(readable.texts().contains(&"OLED"));
        assert!(readable.calls().iter().any(has_icon));
        assert!(!readable.fill_colors().contains(&light));
        let mut text = RecordingCanvas::new();
        assert_eq!(map.labels(least - 1.0, &mut text, &theme), [None; 4]);
    }

    #[test]
    fn part_map_key_whose_light_is_off_is_seen_on_a_narrow_body() {
        let black = Color::rgba(0, 0, 0, 255);
        let mut map = bodied();
        map.parts[0] = map.parts[0].clone().light(Some(black));

        let (_, canvas) = render::<()>(map, Size::new(200.0, 120.0), None);

        assert!(!canvas.fill_colors().contains(&black));
    }

    #[test]
    fn part_map_glyph_stands_large_on_a_body_of_every_width() {
        let size_on = |width: f32| {
            let map = PartMap::new(Size::new(2.0, 1.0), Vec::new()).body(0.5);
            let map = map.glyph(Glyph::KEYBOARD);
            let (_, canvas) = render::<()>(map, Size::new(width, width / 1.5), None);
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::Icon { size, .. } => Some(*size),
                _ => None,
            })
        };

        assert_eq!(size_on(150.0), Some(100.0 * GLYPH_PART));
        assert_eq!(size_on(900.0), Some(600.0 * GLYPH_PART));
    }

    #[test]
    fn part_map_proportion_is_that_of_its_measured_size() {
        for map in [map(), bodied()] {
            let proportion = map.proportion();
            let size = measure(&Element::<()>::from(map));

            assert!(
                (size.height - size.width * proportion).abs() < 0.01,
                "{size:?}"
            );
        }
        assert!((bodied().proportion() - 0.6).abs() < 0.001);
    }

    /// Returns the faces of the keys, without the body.
    fn faces(canvas: &RecordingCanvas) -> Vec<Rect> {
        let radius = Theme::dark().radii.small;
        let calls = canvas.calls().iter();
        calls
            .filter_map(|call| match call {
                DrawCall::FillRect {
                    rect, radius: of, ..
                } if (of - radius).abs() < 0.01 => Some(*rect),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn part_map_with_a_body_takes_clicks_where_the_keys_are_painted() {
        // 100 DIPs a unit, the keys half a unit from the edge.
        let element = bodied().on_pick(Some);
        let id = element.clickable_ids()[0];
        let click = |x: f32, y: f32| {
            let at = Point::new(x / 500.0, y / 300.0);
            let area = Area {
                from: at,
                to: at,
                size: Size::new(500.0, 300.0),
            };
            element.pick(id, Pick::Area(area))
        };
        let (_, canvas) = render::<()>(bodied(), Size::new(500.0, 300.0), None);
        let faces = faces(&canvas);

        assert_eq!(faces[0], Rect::new(51.0, 51.0, 98.0, 98.0));
        for (index, face) in faces.iter().enumerate() {
            let center = face.center();
            assert_eq!(click(center.x, center.y), Some(MapPick::Part(index)));
        }
        assert_eq!(click(25.0, 25.0), None);
    }

    #[test]
    fn part_map_frame_of_the_mouse_is_where_it_was_drawn_on_the_body() {
        let framed = State {
            area: Some(Area {
                from: Point::new(0.1, 0.1),
                to: Point::new(0.5, 0.5),
                size: Size::new(500.0, 300.0),
            }),
            ..State::default()
        };
        let mut canvas = RecordingCanvas::new();
        let place = Rect::new(0.0, 0.0, 500.0, 300.0);

        bodied().paint(place, &mut canvas, &Theme::dark(), framed);

        let accent = Theme::dark().colors.accent;
        let drawn_frames: Vec<Rect> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } if stroke.color == accent => Some(*rect),
                _ => None,
            })
            .collect();
        let [frame] = drawn_frames[..] else {
            panic!("one frame: {drawn_frames:?}");
        };
        let drawn = [frame.x, frame.y, frame.width, frame.height];
        for (side, expected) in drawn.into_iter().zip([50.0, 30.0, 200.0, 120.0]) {
            assert!((side - expected).abs() < 0.01, "{frame:?}");
        }
    }

    #[test]
    fn part_map_keys_can_be_read_and_seen_on_the_ground_of_its_body() {
        let theme = Theme::dark();
        let ground = theme.colors.drawing_ground;
        for tone in [PartTone::Plain, PartTone::Dim, PartTone::Tinted] {
            let part = MapPart::new(Rect::default(), "Q").tone(tone);
            for is_hovered in [false, true] {
                let touch = Touch {
                    is_hovered,
                    is_pressed: false,
                };
                let (face, sign) = map().key_colors(&part, touch, &theme);

                assert!(sign.contrast(face) >= 4.5, "{tone:?} {face:?}");
                assert!(face.contrast(ground) >= 1.31, "{tone:?} {face:?}");
            }
        }
    }

    #[test]
    fn part_map_dim_and_dark_keys_are_mixed_with_the_ground() {
        let theme = Theme::dark();
        let ground = theme.colors.drawing_ground;
        let light = Color::rgba(255, 200, 0, 255);
        let touch = Touch {
            is_hovered: false,
            is_pressed: false,
        };
        let face = |part: MapPart| map().key_colors(&part, touch, &theme).0;

        let dim = MapPart::new(Rect::default(), "Q").tone(PartTone::Dim);
        let plain = MapPart::new(Rect::default(), "Q");
        assert!(face(plain).contrast(face(dim.clone())) >= 1.2);
        assert_eq!(face(dim), ground.mix(theme.colors.control, QUIET_FACE));
        let lit = MapPart::new(Rect::default(), "Q").light(Some(light));
        let dark = ground.mix(theme.colors.control, QUIET_FACE);
        // The light has no blue, and takes none away.
        let tinted = dark.mix(light, TINT);
        assert_eq!(face(lit), Color::rgba(tinted.r, tinted.g, dark.b, 255));
    }

    #[test]
    fn part_map_sees_a_key_on_the_ground_of_its_body_also_without_light() {
        let theme = Theme::dark();
        let touch = Touch {
            is_hovered: false,
            is_pressed: false,
        };

        // Off, weak and pure: none makes the face darker than the ground allows.
        for light in [0x00_00_00, 0x3c_00_00, 0x00_00_ff, 0x00_00_40] {
            let part = MapPart::new(Rect::default(), "Q").light(Some(Color::from_hex(light)));

            let (face, sign) = map().key_colors(&part, touch, &theme);

            assert!(
                face.contrast(theme.colors.drawing_ground) >= 1.31,
                "{light:06x}: {face:?}"
            );
            assert!(sign.contrast(face) >= 4.5, "{light:06x}: {face:?}");
        }
    }

    /// Returns each painted text with its size.
    fn texts(canvas: &RecordingCanvas) -> Vec<(&str, f32)> {
        let calls = canvas.calls().iter();
        calls
            .filter_map(|call| match call {
                DrawCall::Text { text, style, .. } => Some((text.as_str(), style.size)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn part_map_takes_a_shorter_label_and_at_last_only_the_light() {
        let smallest = Theme::dark().metrics.label_min_size;
        let light = Some(Color::rgba(255, 200, 0, 255));
        // The test canvas takes half of the size of the text for a letter: at 11 "Home" is
        // 22 wide, "Hom" 16.5 and "Hm" 11, and a line is 13.75 high.
        let shown = |face: f32| {
            let key = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "Home")
                .shorter(&["Hom", "Hm"])
                .light(light);
            let map = PartMap::new(Size::new(1.0, 1.0), vec![key]);
            let size = face + 2.0 * GAP;
            let (_, canvas) = render::<()>(map, Size::new(size, size), None);
            let texts = texts(&canvas);
            for (_, text_size) in &texts {
                assert!(*text_size >= smallest, "{face}: {text_size}");
            }
            texts.first().map(|(text, _)| (*text).to_owned())
        };

        for (face, label) in [
            (40.0, Some("Home")),
            // The whole word only with 3 free at each side of the key.
            (26.1, Some("Home")),
            (25.9, Some("Hom")),
            (16.6, Some("Hom")),
            (16.4, Some("Hm")),
            (14.0, Some("Hm")),
            // Too low for a line of text.
            (13.5, None),
            (10.0, None),
        ] {
            assert_eq!(shown(face).as_deref(), label, "{face}");
        }
    }

    #[test]
    fn part_map_keeps_a_word_of_three_letters_up_to_the_edge() {
        let key = MapPart::new(Rect::new(0.0, 0.0, 95.0, 90.0), "Num").shorter(&["Nm"]);
        let map = PartMap::new(Size::new(95.0, 90.0), vec![key]);
        let mut text = RecordingCanvas::new();

        // A face of 17 for the 16.5 of "Num".
        let labels = map.labels(19.0, &mut text, &Theme::dark());

        assert_eq!(labels, [Some("Num")]);
    }

    #[test]
    fn part_map_tells_the_labels_it_shows_at_a_width() {
        let mut map = map();
        map.parts[0] = MapPart::new(rects()[0], "Home").shorter(&["Hm"]);
        map.parts[1] = MapPart::new(rects()[1], "W").icon(Some(Glyph::TURN));
        let mut text = RecordingCanvas::new();

        let labels = map.labels(80.0, &mut text, &Theme::dark());

        assert_eq!(labels, [Some("Hm"), None, Some("E"), Some("A")]);
    }

    #[test]
    fn part_map_sign_has_no_shorter_forms_of_the_label_it_replaces() {
        let key = MapPart::new(Rect::default(), "Home")
            .shorter(&["Hm"])
            .sign(MapSign::Text("Space".to_owned()));

        assert_eq!(key.shorter, [] as [&str; 0]);
    }

    /// Returns what a map of `size` paints with the mouse on the part at `part`, pickable
    /// (`picks`) or only shown.
    fn under_mouse(map: PartMap, size: Size, part: usize, picks: bool) -> RecordingCanvas {
        let mut element: Element<MapPick> = if picks { map.on_pick(Some) } else { map.into() };
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        element.layout(
            Rect::from_origin_size(Point::default(), size),
            &mut canvas,
            &theme,
        );
        let ids = element.clickable_ids();
        let interaction = Interaction {
            part: ids.first().map(|&id| (id, part)),
            ..Interaction::default()
        };
        element.paint(&mut canvas, &theme, &interaction);
        canvas
    }

    /// Three keys by three with a name each, on a body; 100 DIPs a unit.
    fn named_keys() -> PartMap {
        let parts = (0_u8..9).map(|index| {
            let (column, row) = (f32::from(index % 3), f32::from(index / 3));
            MapPart::new(Rect::new(column, row, 1.0, 1.0), "K")
                .titled(format!("Key number {index}"))
        });
        PartMap::new(Size::new(3.0, 3.0), parts.collect()).body(0.5)
    }

    const NAMED: Size = Size::new(400.0, 400.0);

    /// Returns the face of the name on `canvas`, the last thing filled.
    fn name_face(canvas: &RecordingCanvas) -> Rect {
        let control = Theme::dark().colors.control;
        match canvas.calls().iter().rev().find(|call| {
            matches!(call, DrawCall::FillRect { fill: Fill::Solid(color), .. } if *color == control)
        }) {
            Some(DrawCall::FillRect { rect, .. }) => *rect,
            _ => panic!("no face"),
        }
    }

    #[test]
    fn part_map_names_the_part_under_the_mouse_above_it() {
        let theme = Theme::dark();

        let canvas = under_mouse(named_keys(), NAMED, 4, true);

        assert!(canvas.texts().contains(&"Key number 4"));
        // The key in the middle has its face from 151 to 249.
        let name = name_face(&canvas);
        assert!(
            (name.bottom() - (151.0 - theme.spacing.xs)).abs() < 0.01,
            "{name:?}"
        );
        assert!((name.center().x - 200.0).abs() < 0.01, "{name:?}");
        // Last of all, so it lies over the neighbours.
        let calls = canvas.calls();
        assert!(
            matches!(&calls[calls.len() - 3], DrawCall::FillRect { rect, .. } if *rect == name)
        );
        assert!(
            matches!(&calls[calls.len() - 1], DrawCall::Text { text, .. } if text == "Key number 4")
        );
    }

    #[test]
    fn part_map_names_a_part_of_the_top_row_below_it() {
        let theme = Theme::dark();
        let parts = vec![MapPart::new(Rect::new(1.0, 0.0, 1.0, 1.0), "Esc").titled("Escape")];
        let map = PartMap::new(Size::new(3.0, 3.0), parts).body(0.1);

        let canvas = under_mouse(map, Size::new(640.0, 640.0), 0, true);

        // No room above: the face of the key ends at 219.
        let name = name_face(&canvas);
        assert!(
            (name.y - (219.0 + theme.spacing.xs)).abs() < 0.01,
            "{name:?}"
        );
        assert_eq!(canvas.texts(), ["Esc", "Escape"]);
    }

    #[test]
    fn part_map_shows_no_name_that_stands_on_the_part_already() {
        let shown = |part: MapPart| {
            let map = PartMap::new(Size::new(3.0, 3.0), vec![part]).body(0.1);
            let canvas = under_mouse(map, Size::new(640.0, 640.0), 0, true);
            canvas
                .texts()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        };
        let key = |label: &str| MapPart::new(Rect::new(1.0, 1.0, 1.0, 1.0), label);

        assert_eq!(shown(key("Esc")), ["Esc"]);
        assert_eq!(shown(key("Esc").titled("Esc")), ["Esc"]);
        // Another work stands on it.
        let remapped = key("Esc").sign(MapSign::Text("F1".to_owned()));
        assert_eq!(shown(remapped), ["F1", "Esc"]);
        assert_eq!(shown(key("Esc").icon(Some(Glyph::TURN))), ["Esc"]);
    }

    #[test]
    fn part_map_shows_the_sign_that_stands_in_where_no_word_fits() {
        let painted = |face: f32| {
            let key = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "Q")
                .sign(MapSign::Text("Cmd".to_owned()))
                .or_icon(Glyph::LOCK);
            let map = PartMap::new(Size::new(1.0, 1.0), vec![key]);
            let size = face + 2.0 * GAP;
            let (_, canvas) = render::<()>(map, Size::new(size, size), None);
            let icons = canvas.calls().iter().filter(
                |call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::LOCK),
            );
            (icons.count(), canvas.texts().len())
        };

        assert_eq!(painted(40.0), (0, 1));
        assert_eq!(painted(14.0), (1, 0));
    }

    #[test]
    fn part_map_keeps_the_focus_ring_of_an_edge_light_inside_its_body() {
        // A strip on each side of a map 1000 by 500 units, 20 from the edge of the body,
        // at 0.24 DIPs a unit as on the narrowest page.
        let strips = [
            Rect::new(400.0, 0.0, 100.0, 30.0),
            Rect::new(0.0, 200.0, 30.0, 100.0),
            Rect::new(970.0, 200.0, 30.0, 100.0),
            Rect::new(400.0, 470.0, 100.0, 30.0),
        ];
        let theme = Theme::dark();
        let place = Rect::new(0.0, 0.0, 249.6, 129.6);
        for at in 0..strips.len() {
            let parts = strips.map(|rect| MapPart::strip(rect).light(Some(theme.colors.focus)));
            let mut parts = parts.to_vec();
            parts[at] = parts[at].clone().selected(true);
            let map = PartMap::new(Size::new(1000.0, 500.0), parts)
                .body(20.0)
                .cursor(Some(at));
            let mut canvas = RecordingCanvas::new();
            let focused = State {
                focused: true,
                ..State::default()
            };

            map.paint(place, &mut canvas, &theme, focused);

            for call in canvas.calls() {
                let DrawCall::StrokeRect { rect, stroke, .. } = call else {
                    continue;
                };
                let outer = rect.inset(-stroke.width / 2.0, -stroke.width / 2.0);
                assert!(
                    outer.x >= -0.01
                        && outer.y >= -0.01
                        && outer.right() <= place.right() + 0.01
                        && outer.bottom() <= place.bottom() + 0.01,
                    "{at}: {outer:?}"
                );
            }
        }
    }

    #[test]
    fn part_map_keeps_the_name_inside_its_body() {
        for corner in [0, 2, 6, 8] {
            let canvas = under_mouse(named_keys(), NAMED, corner, true);

            let name = name_face(&canvas);
            assert!(name.x >= 0.0 && name.y >= 0.0, "{corner}: {name:?}");
            assert!(name.right() <= NAMED.width, "{corner}: {name:?}");
            assert!(name.bottom() <= NAMED.height, "{corner}: {name:?}");
        }
        // Without a body too: it stays on the map.
        let parts = vec![MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "K").titled("A long name")];
        let map = PartMap::new(Size::new(4.0, 2.0), parts);
        let name = name_face(&under_mouse(map, Size::new(400.0, 200.0), 0, true));
        assert!(name.x >= 0.0, "{name:?}");
    }

    #[test]
    fn part_map_shows_no_name_without_choices_while_a_frame_is_drawn_or_without_the_mouse() {
        let named = |canvas: &RecordingCanvas| {
            let mut texts = canvas.texts().into_iter();
            texts.any(|text| text.starts_with("Key number"))
        };

        assert!(!named(&under_mouse(named_keys(), NAMED, 4, false)));
        assert!(!named(&under_mouse(
            named_keys().enabled(false),
            NAMED,
            4,
            true
        )));
        let (_, canvas) = render::<()>(named_keys(), NAMED, None);
        assert!(!named(&canvas));
        let framed = |to| State {
            part: Some(4),
            area: Some(Area {
                from: Point::new(0.4, 0.4),
                to: Point::new(to, to),
                size: NAMED,
            }),
            ..State::default()
        };
        let mut map = named_keys();
        map.picks = true;
        for (to, is_named) in [(0.8, false), (0.4, true)] {
            let mut canvas = RecordingCanvas::new();
            let place = Rect::from_origin_size(Point::default(), NAMED);
            map.paint(place, &mut canvas, &Theme::dark(), framed(to));
            assert_eq!(named(&canvas), is_named, "{to}");
        }
    }
}
