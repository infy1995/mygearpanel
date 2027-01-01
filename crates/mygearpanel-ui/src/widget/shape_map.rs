//! A drawing of a device made of shapes, whose parts are clicked: a mouse, a headset.

use crate::canvas::{Canvas, Fill, LinearGradient, Stroke, TextAlign, TextMeasure, TextStyle};
use std::collections::BTreeSet;

use crate::element::{Draw, Element, Pick, State};
use crate::geometry::{Point, Rect, Size};
use crate::path::{Placing, Step, contains};
use crate::tell::{Kind, PartTelling, Telling};
use crate::theme::{Color, Glyph, TextRole, Theme};
use crate::widget::part_map::{ONE_LINE, paint_name};

/// A part narrower or lower than this is also hit beside it, in DIPs.
const HIT_MIN: f32 = 24.0;

/// Height of a [`Note::Row`], in DIPs.
const ROW_HEIGHT: f32 = 40.0;

/// Height of the drawing below which there is no room for every [`Note::Row`], in DIPs.
const LOW: f32 = 340.0;

/// Height of the drawing from which the rows have their usual place, in DIPs.
const HIGH: f32 = 380.0;

/// Where the first row begins in a drawing lower than [`LOW`], lower than [`HIGH`] and from
/// there on, in units.
const ROWS_FROM: [f32; 3] = [156.0, 202.0, 225.0];

/// Size of a [`Note::Number`], in DIPs, with its baseline in the middle.
const NUMBER: Size = Size::new(104.0, 64.0);

/// Height of the only value of a [`Note::Number`] and of each of several, in DIPs.
const NUMBER_LINES: [f32; 2] = [44.0, 24.0];

/// Heights of the lines of a name and of a value, in DIPs.
const NAME_LINE: f32 = 16.0;
const VALUE_LINE: f32 = 20.0;

/// Diameter of the dot where the line of a [`Note::Callout`] begins, in DIPs.
const DOT: f32 = 5.0;

/// Between the right edge of the drawing and the texts of a [`Note::Callout`], in DIPs.
const CALLOUT_GAP: f32 = 16.0;

/// The room beside a drawing for the texts of [`Note::Callout`], see [`ShapeMap::beside`], in
/// DIPs.
pub const CALLOUT_ROOM: f32 = 120.0;

/// The outline of a [`Shape`], in the units of its drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outline {
    /// Straight lines and curves.
    Path(&'static [Step]),
    /// A rectangle with round corners of this radius.
    Rounded(Rect, f32),
    /// A line, which is no target.
    Line(Point, Point),
}

impl Outline {
    /// Returns the rectangle around the outline and its control points.
    fn bounds(self) -> Rect {
        let around = |points: &mut dyn Iterator<Item = (f32, f32)>| {
            let start = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            let (left, top, right, bottom) = points.fold(start, |around, (x, y)| {
                let (left, top, right, bottom) = around;
                (left.min(x), top.min(y), right.max(x), bottom.max(y))
            });
            Rect::new(left, top, right - left, bottom - top)
        };
        match self {
            Self::Path(steps) => around(&mut steps.iter().flat_map(|step| match *step {
                Step::Move(x, y) | Step::Line(x, y) => [(x, y); 3],
                Step::Curve([x1, y1, x2, y2, x, y]) => [(x1, y1), (x2, y2), (x, y)],
            })),
            Self::Rounded(rect, _) => rect,
            Self::Line(from, to) => around(&mut [(from.x, from.y), (to.x, to.y)].into_iter()),
        }
    }

    /// Returns whether `point`, in DIPs, lies inside the outline where `placing` puts it.
    fn has(self, placing: Placing, point: Point) -> bool {
        match self {
            Self::Path(steps) => contains(steps, placing, point),
            Self::Rounded(rect, radius) => {
                let rect = placed_rect(rect, placing);
                let radius = (radius * placing.scale).min(rect.width.min(rect.height) / 2.0);
                // How far the point lies beyond the rectangle of the centers of the corners.
                let inner = rect.inset(radius, radius);
                let across = (inner.x - point.x).max(point.x - inner.right()).max(0.0);
                let down = (inner.y - point.y).max(point.y - inner.bottom()).max(0.0);
                rect.contains(point) && across.hypot(down) <= radius
            }
            Self::Line(..) => false,
        }
    }
}

/// What a [`Shape`] is on the device. docs/DESIGN.md, "States", has the colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeLook {
    /// The body that everything else lies on.
    Body,
    /// The shell, where nothing is clicked.
    Shell,
    /// A gap or a slot. It keeps its look when a part lights up.
    Groove,
    /// A large part.
    Part,
    /// What carries the rest, such as the band and the cups of a headset.
    Frame,
    /// A soft pad on it.
    Cushion,
    /// A bright rim. It keeps its look when a part lights up.
    Rim,
    /// A part that stands out: a wheel, a small button.
    Raised,
    /// Something that is there but cannot be set.
    Quiet,
}

/// One shape of a [`ShapeMap`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// Its outline.
    pub outline: Outline,
    /// Whether left and right change places around x = 0 of the drawing.
    pub mirrored: bool,
    /// What it is.
    pub look: ShapeLook,
    /// From where to where the two colors of its look pass into each other, in units. Points
    /// outside the shape leave only a part of the way between them.
    pub shade: (Point, Point),
    /// The part of the device that it belongs to. A click goes through a shape without one.
    pub part: Option<usize>,
    /// Whether it is outlined as something that needs attention.
    pub warns: bool,
}

impl Shape {
    /// Returns where the shape stands in a drawing that stands at `placing`.
    const fn placing(&self, placing: Placing) -> Placing {
        Placing {
            mirrored: self.mirrored,
            ..placing
        }
    }
}

/// A text or sign of a part on a [`ShapeMap`]. Its points are in the units of the drawing, its
/// sizes in DIPs.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// A line from the part to the right edge of the drawing, and a name over its value there.
    Callout {
        /// Where the line begins.
        from: Point,
        /// The name of the setting.
        name: String,
        /// What it is set to.
        value: String,
    },
    /// A name over its value between [`ShapeMap::rows`]. Rows stand below each other in their
    /// order and take clicks.
    Row {
        /// The name of the setting.
        name: String,
        /// What it is set to.
        value: String,
        /// Whether the value needs attention.
        warns: bool,
        /// Whether a low drawing has room for the row only when it warns.
        only_if_low_and_warns: bool,
    },
    /// Large values above their unit. It takes clicks.
    Number {
        /// What they are of, which only a screen reader is told.
        name: String,
        /// The middle of the line that a single value stands on.
        at: Point,
        /// The values, one below the other.
        values: Vec<String>,
        /// Their unit.
        unit: String,
    },
    /// A sign of something that needs attention.
    Sign {
        /// Its middle.
        at: Point,
        /// The sign.
        glyph: Glyph,
    },
}

/// A drawing made of shapes in units of its own, as large as its place allows. A part is
/// everything with the same number: its shapes and texts light up together.
///
/// For a keyboard, whose parts are rectangles with lights, see
/// [`PartMap`](crate::widget::PartMap).
#[derive(Debug, Clone)]
pub struct ShapeMap {
    units: Rect,
    shapes: Vec<Shape>,
    notes: Vec<(Option<usize>, Note)>,
    beside: f32,
    rows: (f32, f32),
    shown_hovered: Option<usize>,
    enabled: bool,
    /// Whether its parts are clicked, see [`ShapeMap::on_part`].
    picks: bool,
}

impl ShapeMap {
    /// Creates a drawing of `shapes`, painted in this order, that fill `units`.
    #[must_use]
    pub const fn new(units: Rect, shapes: Vec<Shape>) -> Self {
        Self {
            units,
            shapes,
            notes: Vec::new(),
            beside: 0.0,
            rows: (0.0, 0.0),
            shown_hovered: None,
            enabled: true,
            picks: false,
        }
    }

    /// Returns the drawing with `beside` DIPs kept free on its right for the texts of
    /// [`Note::Callout`].
    #[must_use]
    pub const fn beside(mut self, beside: f32) -> Self {
        self.beside = beside;
        self
    }

    /// Returns the drawing with every [`Note::Row`] from `left` to `right`, in units.
    #[must_use]
    pub const fn rows(mut self, left: f32, right: f32) -> Self {
        self.rows = (left, right);
        self
    }

    /// Returns the drawing with `note` for `part`.
    #[must_use]
    pub fn note(mut self, part: Option<usize>, note: Note) -> Self {
        self.notes.push((part, note));
        self
    }

    /// Returns the drawing enabled (the default) or muted, without parts to click.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns the drawing looking as if the mouse were on `part`, for samples of its looks.
    #[must_use]
    pub const fn shown_hovered(mut self, part: usize) -> Self {
        self.shown_hovered = Some(part);
        self
    }

    /// Returns the drawing as an element that sends what `on_part` makes of a click on a part.
    /// Tab passes it, so what a click does must also be reached in another way.
    pub fn on_part<Msg: 'static>(
        mut self,
        on_part: impl Fn(usize) -> Option<Msg> + 'static,
    ) -> Element<Msg> {
        if !self.enabled {
            return self.into();
        }
        self.picks = true;
        let map = self.clone();
        Element::from(self)
            .on_pick(move |pick| on_part(map.clicked_part(pick)?))
            .skipped_by_tab()
    }

    /// Returns where the drawing stands in `rect`; `None` without room for it.
    fn placing(&self, rect: Rect) -> Option<Placing> {
        let units = self.units;
        let scale = ((rect.width - self.beside) / units.width).min(rect.height / units.height);
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let free = rect.width - units.width * scale;
        let left = if free >= 2.0 * self.beside {
            free / 2.0
        } else {
            (free - self.beside) / 2.0
        };
        let top = (rect.height - units.height * scale) / 2.0;
        let origin = Point::new(
            rect.x + left - units.x * scale,
            rect.y + top - units.y * scale,
        );
        Some(Placing {
            origin,
            scale,
            mirrored: false,
        })
    }

    /// Returns what is told of the drawing in `rect`: each part that takes a click, named
    /// by its notes, then the notes of no such part. A note without room is told too.
    fn told_parts(&self, rect: Rect) -> Vec<PartTelling> {
        let Some(placing) = self.placing(rect) else {
            return Vec::new();
        };
        let words = |note: &Note| match note {
            Note::Callout { name, value, .. } | Note::Row { name, value, .. } => {
                Some(format!("{name}, {value}"))
            }
            Note::Number {
                name, values, unit, ..
            } => Some(format!("{name}, {} {unit}", values.join(", "))),
            Note::Sign { .. } => None,
        };
        let with_room: Vec<_> = self.placed_notes(placing).collect();
        let shapes = self.shapes.iter().filter_map(|shape| shape.part);
        let written = self.notes.iter().filter_map(|(part, _)| *part);
        let clicked: BTreeSet<usize> = if self.picks && self.enabled {
            shapes.chain(written).collect()
        } else {
            BTreeSet::new()
        };
        // The number of a node is that of its part, so a click finds it.
        let count = clicked.last().map_or(0, |&last| last + 1);
        let mut parts: Vec<_> = (0..count)
            .map(|part| {
                let notes = self.notes.iter().filter(|(of, _)| *of == Some(part));
                let name: Vec<_> = notes.filter_map(|(_, note)| words(note)).collect();
                let shapes = self.shapes.iter().filter(|shape| shape.part == Some(part));
                let shapes = shapes.map(|shape| {
                    let (bounds, placing) = (shape.outline.bounds(), shape.placing(placing));
                    let one = placing.point(bounds.x, bounds.y);
                    let other = placing.point(bounds.right(), bounds.bottom());
                    let (x, y) = (one.x.min(other.x), one.y.min(other.y));
                    Rect::new(x, y, (one.x - other.x).abs(), (one.y - other.y).abs())
                });
                let own = with_room.iter().filter(|(of, ..)| *of == Some(part));
                let own = own.map(|&(.., place)| place);
                let around = shapes.chain(own.filter(|place| place.width > 0.0));
                let is_clicked = clicked.contains(&part);
                PartTelling {
                    // A number that no part has keeps its place and tells nothing.
                    kind: if is_clicked {
                        Kind::Part
                    } else {
                        Kind::Nothing
                    },
                    name: name.join(", "),
                    rect: around.reduce(around_both).unwrap_or_default(),
                    is_on: None,
                    has_cursor: false,
                }
            })
            .collect();
        let others = self
            .notes
            .iter()
            .filter(|(part, _)| part.is_none_or(|part| !clicked.contains(&part)));
        parts.extend(others.filter_map(|(_, note)| {
            let mut places = with_room.iter();
            let place = places.find(|(_, shown, _)| std::ptr::eq(*shown, note));
            Some(PartTelling {
                kind: Kind::Text,
                name: words(note)?,
                // A note that there is no room for is nowhere.
                rect: place.map_or_default(|&(.., place)| place),
                is_on: None,
                has_cursor: false,
            })
        }));
        parts
    }

    /// Returns the notes there is room for, each with its part and its place. The place of
    /// what is no target is without a size.
    fn placed_notes(&self, placing: Placing) -> impl Iterator<Item = (Option<usize>, &Note, Rect)> {
        let height = self.units.height * placing.scale;
        let [low, middle, high] = ROWS_FROM;
        let first = if height < LOW {
            low
        } else if height < HIGH {
            middle
        } else {
            high
        };
        let (left, right) = self.rows;
        let mut row = placing.point(left, first);
        let width = (right - left) * placing.scale;
        self.notes.iter().filter_map(move |(part, note)| {
            let place = match note {
                Note::Row {
                    warns,
                    only_if_low_and_warns,
                    ..
                } => {
                    if *only_if_low_and_warns && height < LOW && !warns {
                        return None;
                    }
                    let place = Rect::new(row.x, row.y, width, ROW_HEIGHT);
                    row.y += ROW_HEIGHT;
                    place
                }
                Note::Number { at, .. } => {
                    let middle = placing.point(at.x, at.y);
                    let (x, y) = (NUMBER.width / 2.0, NUMBER.height / 2.0);
                    let corner = Point::new(middle.x - x, middle.y - y);
                    Rect::from_origin_size(corner, NUMBER)
                }
                Note::Callout { from, .. } => {
                    let x = placing.point(self.units.right(), 0.0).x + CALLOUT_GAP;
                    let y = placing.point(from.x, from.y).y - NAME_LINE;
                    let width = self.beside - CALLOUT_GAP;
                    Rect::new(x, y, width, NAME_LINE + VALUE_LINE)
                }
                Note::Sign { at, .. } => {
                    Rect::from_origin_size(placing.point(at.x, at.y), Size::ZERO)
                }
            };
            Some((*part, note, place))
        })
    }

    /// Returns the part at `point` of a drawing as large as `size`: what is painted last wins,
    /// and what is painted there wins over a small part beside it.
    fn part_at(&self, point: Point, size: Size) -> Option<usize> {
        let placing = self.placing(Rect::from_origin_size(Point::default(), size))?;
        let on_note = self
            .placed_notes(placing)
            .filter_map(|(part, _, place)| part.filter(|_| place.contains(point)))
            .last();
        let shapes = || self.shapes.iter().rev();
        on_note
            .or_else(|| {
                shapes().find_map(|shape| {
                    let part = shape.part?;
                    let placing = shape.placing(placing);
                    shape.outline.has(placing, point).then_some(part)
                })
            })
            .or_else(|| {
                shapes().find_map(|shape| {
                    let part = shape.part?;
                    let place = placed_rect(shape.outline.bounds(), shape.placing(placing));
                    let (width, height) = (place.width.max(HIT_MIN), place.height.max(HIT_MIN));
                    let is_line = matches!(shape.outline, Outline::Line(..));
                    let is_small = !is_line && place.width.min(place.height) < HIT_MIN;
                    let middle = place.center();
                    let is_near = (point.x - middle.x).abs() <= width / 2.0
                        && (point.y - middle.y).abs() <= height / 2.0;
                    (is_small && is_near).then_some(part)
                })
            })
    }

    /// Paints `shape`, lit up or not.
    fn paint_shape(
        &self,
        shape: &Shape,
        (placing, is_lit): (Placing, bool),
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let placing = shape.placing(placing);
        let (mut fill, mut outline) = self.shape_colors(shape.look, is_lit, theme);
        // Without its light face it would melt into what it stands on.
        if !self.enabled && shape.look == ShapeLook::Raised && shape.part.is_some() {
            outline = Some(theme.colors.line);
        }
        if shape.warns && self.enabled {
            // The sign on it could not be read on a lighter face.
            let face = if is_lit {
                theme.colors.control_hover
            } else {
                theme.colors.control
            };
            fill = [face; 2];
            outline = Some(theme.colors.warning);
        }
        // A wide gap tells what cannot be set from the body it lies on.
        let times = if shape.look == ShapeLook::Quiet {
            2.0
        } else {
            1.0
        };
        let width = times * theme.metrics.drawing_line;
        let line = |color| Stroke::solid(color, width).rounded();
        let stroke = outline.map(line);
        let [from, to] = fill;
        let fill = if from == to {
            Fill::Solid(from)
        } else {
            let (start, end) = shape.shade;
            Fill::Gradient(LinearGradient {
                start: placing.point(start.x, start.y),
                end: placing.point(end.x, end.y),
                from,
                to,
            })
        };
        match shape.outline {
            Outline::Path(steps) => canvas.path(steps, placing, Some(fill), stroke),
            Outline::Rounded(rect, radius) => {
                let (rect, radius) = (placed_rect(rect, placing), radius * placing.scale);
                canvas.fill_rect(rect, radius, fill);
                if let Some(stroke) = stroke {
                    canvas.stroke_rect(rect, radius, stroke);
                }
            }
            Outline::Line(from, to) => {
                let (from, to) = (placing.point(from.x, from.y), placing.point(to.x, to.y));
                let color = match fill {
                    Fill::Solid(color) => Some(color),
                    Fill::Gradient(_) => outline,
                };
                if let Some(color) = color {
                    canvas.line(from, to, line(color));
                }
            }
        }
    }

    /// Returns the two colors of a shape with `look`, and that of its outline.
    const fn shape_colors(
        &self,
        look: ShapeLook,
        is_lit: bool,
        theme: &Theme,
    ) -> ([Color; 2], Option<Color>) {
        let colors = &theme.colors;
        let ground = colors.drawing_ground;
        match look {
            ShapeLook::Body if self.enabled => ([colors.surface, ground], None),
            ShapeLook::Groove | ShapeLook::Body => ([ground; 2], None),
            ShapeLook::Cushion if self.enabled => ([colors.control, ground], None),
            ShapeLook::Cushion => ([ground; 2], Some(colors.line)),
            ShapeLook::Rim if self.enabled => ([colors.text_muted, colors.line], None),
            ShapeLook::Rim => ([colors.line; 2], None),
            ShapeLook::Quiet if self.enabled => {
                ([colors.drawing_raised, colors.control], Some(ground))
            }
            ShapeLook::Quiet => ([colors.surface; 2], Some(ground)),
            _ if !self.enabled => ([colors.surface; 2], None),
            ShapeLook::Shell => ([colors.control, colors.drawing_shell], None),
            ShapeLook::Raised if is_lit => ([colors.mark_quiet; 2], Some(colors.text_muted)),
            _ if is_lit => ([colors.line; 2], Some(colors.text_muted)),
            ShapeLook::Part => ([colors.line, colors.control], None),
            ShapeLook::Frame => ([colors.drawing_raised, colors.surface], None),
            ShapeLook::Raised => ([colors.mark_quiet, colors.line], None),
        }
    }

    /// Paints `note` at `place`. Returns what [`paint_value`] leaves to be shown as a whole.
    fn paint_note<'a>(
        &self,
        note: &'a Note,
        (place, placing, is_lit): (Rect, Placing, bool),
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) -> Option<(&'a str, Rect)> {
        let (colors, radius) = (&theme.colors, theme.radii.medium);
        let mut name_style = theme.text_style(TextRole::Caption);
        let mut style = self.muted(theme.text_style(TextRole::SectionTitle), theme);
        match note {
            Note::Callout { from, name, value } => {
                let from = placing.point(from.x, from.y);
                let right = placing.point(self.units.right(), 0.0).x;
                let line = if is_lit {
                    name_style.color = colors.text;
                    colors.text_muted
                } else {
                    colors.control_outline
                };
                let stroke = Stroke::solid(line, theme.metrics.border_width);
                canvas.line(from, Point::new(right, from.y), stroke);
                let dot = Rect::from_origin_size(from, Size::ZERO).centered_square(DOT);
                canvas.fill_rect(dot, DOT / 2.0, Fill::Solid(line));
                let (above, below) = place.split_top(NAME_LINE);
                canvas.text_trimmed(name, above, &name_style);
                paint_value(value, (below, is_lit), &style, canvas)
            }
            Note::Row {
                name, value, warns, ..
            } => {
                if is_lit {
                    canvas.fill_rect(
                        place.inset(0.0, 1.0),
                        radius,
                        Fill::Solid(colors.control_hover),
                    );
                }
                if *warns && self.enabled {
                    style.color = colors.warning;
                }
                let line = place.inset(0.0, (ROW_HEIGHT - NAME_LINE - VALUE_LINE) / 2.0);
                let (above, below) = line.split_top(NAME_LINE);
                canvas.text_trimmed(name, above, &name_style.aligned(TextAlign::Center));
                paint_value(
                    value,
                    (below, is_lit),
                    &style.aligned(TextAlign::Center),
                    canvas,
                )
            }
            Note::Number { values, unit, .. } => {
                if is_lit {
                    canvas.fill_rect(place, radius, Fill::Solid(colors.control_hover));
                }
                let [large, small] = NUMBER_LINES;
                let (style, height) = if values.len() > 1 {
                    (theme.text_style(TextRole::PageTitle), small)
                } else {
                    let style = TextStyle {
                        size: theme.font_sizes.drawing_number,
                        ..theme.text_style(TextRole::Display)
                    };
                    (style, large)
                };
                let style = self.muted(style.aligned(TextAlign::Center), theme);
                let mut line = Rect::new(place.x, place.y, place.width, height);
                for value in values {
                    canvas.text_trimmed(value, line, &style);
                    line.y += height;
                }
                line.height = NAME_LINE;
                canvas.text_trimmed(unit, line, &name_style.aligned(TextAlign::Center));
                None
            }
            Note::Sign { glyph, .. } => {
                let size = theme.metrics.icon_size_small;
                let color = if self.enabled {
                    colors.warning
                } else {
                    colors.text_muted
                };
                canvas.icon(*glyph, place.centered_square(size), size, color);
                None
            }
        }
    }

    /// Returns `style` as it is on the drawing, muted while that is disabled.
    const fn muted(&self, style: TextStyle, theme: &Theme) -> TextStyle {
        if self.enabled {
            style
        } else {
            TextStyle {
                color: theme.colors.text_muted,
                ..style
            }
        }
    }
}

impl<Msg: 'static> From<ShapeMap> for Element<Msg> {
    fn from(map: ShapeMap) -> Self {
        Self::leaf(map)
    }
}

impl Draw for ShapeMap {
    fn measure(&self, available: Size, _: &mut dyn TextMeasure, _: &Theme) -> Size {
        let within = |available: f32, natural| {
            if available.is_finite() {
                available
            } else {
                natural
            }
        };
        Size::new(
            within(available.width, self.units.width + self.beside),
            within(available.height, self.units.height),
        )
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let Some(placing) = self.placing(rect) else {
            return;
        };
        let lit = self.shown_hovered.or(state.part).filter(|_| self.enabled);
        let is_lit = |part: Option<usize>| part.is_some() && part == lit;
        for shape in &self.shapes {
            self.paint_shape(shape, (placing, is_lit(shape.part)), canvas, theme);
        }
        let mut cut_off = Vec::new();
        for (part, note, place) in self.placed_notes(placing) {
            let is_lit = is_lit(part);
            let cut = self.paint_note(note, (place, placing, is_lit), canvas, theme);
            cut_off.extend(cut);
        }
        for (value, mut place) in cut_off {
            // In the place of the value, so its name can still be read.
            place.y += VALUE_LINE + 2.0 * theme.spacing.xs;
            paint_name(value, (place, rect), canvas, theme);
        }
    }

    fn tell(&self, rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            enabled: self.enabled,
            parts: self.told_parts(rect),
            ..Telling::new(Kind::Picture)
        }
    }

    fn clicked_part(&self, pick: Pick) -> Option<usize> {
        if let Pick::Part(part) = pick {
            return self.enabled.then_some(part);
        }
        let Pick::Area(area) = pick else {
            return None;
        };
        let at = |share: Point| {
            let size = area.size;
            self.part_at(
                Point::new(share.x * size.width, share.y * size.height),
                size,
            )
        };
        at(area.from).filter(|&part| at(area.to) == Some(part))
    }

    fn points_only_at_parts(&self) -> bool {
        true
    }
}

/// Paints `value` at `place`, cut off where it is too long. Under the mouse such a value is
/// not painted but returned with its place, to be shown as a whole above everything.
fn paint_value<'a>(
    value: &'a str,
    (place, is_lit): (Rect, bool),
    style: &TextStyle,
    canvas: &mut dyn Canvas,
) -> Option<(&'a str, Rect)> {
    if is_lit && canvas.measure_text(value, style, ONE_LINE).width > place.width {
        return Some((value, place));
    }
    canvas.text_trimmed(value, place, style);
    None
}

/// Returns the rectangle around `one` and `other`.
fn around_both(one: Rect, other: Rect) -> Rect {
    let (x, y) = (one.x.min(other.x), one.y.min(other.y));
    let right = one.right().max(other.right());
    let bottom = one.bottom().max(other.bottom());
    Rect::new(x, y, right - x, bottom - y)
}

/// Returns where `placing` puts `rect`, in DIPs.
fn placed_rect(rect: Rect, placing: Placing) -> Rect {
    let x = if placing.mirrored {
        rect.right()
    } else {
        rect.x
    };
    let origin = placing.point(x, rect.y);
    let scale = placing.scale;
    Rect::new(origin.x, origin.y, rect.width * scale, rect.height * scale)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::render;
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::program::{Cursor, InputEvent, Key, Program};
    use crate::theme::Colors;

    /// The drawing of the tests, 200 units large, with x = 0 in the middle.
    const UNITS: Rect = Rect::new(-100.0, 0.0, 200.0, 200.0);

    const BODY: [Step; 4] = [
        Step::Move(-100.0, 0.0),
        Step::Line(100.0, 0.0),
        Step::Line(100.0, 200.0),
        Step::Line(-100.0, 200.0),
    ];

    /// The left half of a part, from -90 to -10 across and from 10 to 90 down.
    const HALF: [Step; 4] = [
        Step::Move(-90.0, 10.0),
        Step::Line(-10.0, 10.0),
        Step::Line(-10.0, 90.0),
        Step::Line(-90.0, 90.0),
    ];

    const HALVES: usize = 0;
    const WHEEL: usize = 1;
    const ON_TOP: usize = 2;
    const TEXTS: usize = 3;

    const fn shape(outline: Outline, look: ShapeLook, part: Option<usize>) -> Shape {
        Shape {
            outline,
            mirrored: false,
            look,
            shade: (Point::new(0.0, 0.0), Point::new(0.0, 200.0)),
            part,
            warns: false,
        }
    }

    const fn rounded(rect: (f32, f32, f32, f32), look: ShapeLook, part: Option<usize>) -> Shape {
        let (x, y, width, height) = rect;
        shape(
            Outline::Rounded(Rect::new(x, y, width, height), 4.0),
            look,
            part,
        )
    }

    /// Returns two halves of one part, a wheel of 10 units in its groove between them, and a
    /// button on the right half.
    fn map() -> ShapeMap {
        let half = shape(Outline::Path(&HALF), ShapeLook::Part, Some(HALVES));
        let shapes = vec![
            shape(Outline::Path(&BODY), ShapeLook::Body, None),
            half,
            Shape {
                mirrored: true,
                ..half
            },
            rounded((-9.0, 20.0, 18.0, 60.0), ShapeLook::Groove, Some(WHEEL)),
            rounded((-5.0, 30.0, 10.0, 40.0), ShapeLook::Raised, Some(WHEEL)),
            rounded((40.0, 40.0, 30.0, 30.0), ShapeLook::Raised, Some(ON_TOP)),
            shape(Outline::Path(&BODY), ShapeLook::Rim, None),
        ];
        ShapeMap::new(UNITS, shapes)
    }

    fn row(value: &str, only_if_low_and_warns: bool, warns: bool) -> Note {
        Note::Row {
            name: "Name".to_owned(),
            value: value.to_owned(),
            warns,
            only_if_low_and_warns,
        }
    }

    fn number(values: &[&str]) -> Note {
        Note::Number {
            name: "Sensor".to_owned(),
            at: Point::new(0.0, 150.0),
            values: values.iter().map(|&value| value.to_owned()).collect(),
            unit: "DPI".to_owned(),
        }
    }

    /// Returns a program that shows `map` at one DIP for each unit and keeps the parts clicked.
    fn program(map: ShapeMap) -> Program<Vec<usize>, usize> {
        let view = move |_: &Vec<usize>| map.clone().on_part(Some);
        let mut program = Program::new(Vec::new(), Vec::push, view, Theme::dark());
        program.resize(Size::new(200.0, 200.0), &mut RecordingCanvas::new());
        program
    }

    /// Returns where the point (`x`, `y`) of the drawing lies.
    const fn at(x: f32, y: f32) -> Point {
        Point::new(x + 100.0, y)
    }

    fn handle(program: &mut Program<Vec<usize>, usize>, event: InputEvent) -> bool {
        program.handle(event, &mut RecordingCanvas::new())
    }

    fn hover(program: &mut Program<Vec<usize>, usize>, x: f32, y: f32) -> RecordingCanvas {
        handle(program, InputEvent::PointerMoved(at(x, y)));
        picture(program)
    }

    /// Returns what a press at `from` and a release at `to` click.
    fn dragged(map: ShapeMap, from: Point, to: Point) -> Vec<usize> {
        let mut program = program(map);
        handle(&mut program, InputEvent::PointerMoved(from));
        handle(&mut program, InputEvent::PointerPressed(from));
        handle(&mut program, InputEvent::PointerMoved(to));
        handle(&mut program, InputEvent::PointerReleased(to));
        program.model().clone()
    }

    fn click(map: ShapeMap, x: f32, y: f32) -> Vec<usize> {
        dragged(map, at(x, y), at(x, y))
    }

    fn picture(program: &Program<Vec<usize>, usize>) -> RecordingCanvas {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        canvas
    }

    /// Returns how many shapes and faces have the color `of`.
    fn filled(canvas: &RecordingCanvas, of: Color) -> usize {
        let calls = canvas.calls().iter();
        calls
            .filter(|call| match call {
                DrawCall::Path { fill, .. } => *fill == Some(Fill::Solid(of)),
                DrawCall::FillRect { fill, .. } => *fill == Fill::Solid(of),
                _ => false,
            })
            .count()
    }

    fn outlines(canvas: &RecordingCanvas) -> Vec<Color> {
        let calls = canvas.calls().iter();
        calls
            .filter_map(|call| match call {
                DrawCall::Path { stroke, .. } => stroke.map(|stroke| stroke.color),
                DrawCall::StrokeRect { stroke, .. } => Some(stroke.color),
                _ => None,
            })
            .collect()
    }

    /// Returns the text `of` with its place and color.
    fn text(canvas: &RecordingCanvas, of: &str) -> Option<(Rect, TextStyle)> {
        canvas.calls().iter().find_map(|call| match call {
            DrawCall::Text {
                text, rect, style, ..
            } if text == of => Some((*rect, *style)),
            _ => None,
        })
    }

    /// Returns the picture of `map` in a place of `size`.
    fn painted(map: ShapeMap, size: Size) -> RecordingCanvas {
        render::<()>(map, size, None).1
    }

    /// Returns the rectangle around the first path, the body.
    fn body(canvas: &RecordingCanvas) -> (Point, Point) {
        let steps = canvas.calls().iter().find_map(|call| match call {
            DrawCall::Path { steps, .. } => Some(steps),
            _ => None,
        });
        match steps.map(|steps| &steps[..]) {
            Some([Step::Move(left, top), _, Step::Line(right, bottom), _]) => {
                (Point::new(*left, *top), Point::new(*right, *bottom))
            }
            other => panic!("no body: {other:?}"),
        }
    }

    const fn colors() -> Colors {
        Theme::dark().colors
    }

    #[test]
    fn hovering_one_half_lights_both_halves_of_a_part() {
        let mut program = program(map());
        assert_eq!(filled(&picture(&program), colors().line), 0);

        for x in [-50.0, 20.0] {
            let picture = hover(&mut program, x, 50.0);

            assert_eq!(filled(&picture, colors().line), 2, "{x}");
            let lit = colors().text_muted;
            let outlines = outlines(&picture);
            assert_eq!(outlines.iter().filter(|&&color| color == lit).count(), 2);
        }
    }

    #[test]
    fn hovering_a_note_lights_its_shape_and_the_other_way_round() {
        let map = map().note(Some(WHEEL), number(&["1600"]));
        let mut program = program(map);

        for (x, y) in [(40.0, 150.0), (0.0, 50.0)] {
            let picture = hover(&mut program, x, y);

            assert_eq!(filled(&picture, colors().mark_quiet), 1, "{x} {y}");
            // The face behind the number, which is the face of nothing else.
            assert_eq!(filled(&picture, colors().control_hover), 1, "{x} {y}");
        }
        let picture = hover(&mut program, 0.0, 195.0);
        assert_eq!(filled(&picture, colors().control_hover), 0);
    }

    #[test]
    fn groove_under_a_hovered_part_keeps_its_look() {
        let mut program = program(map());
        let at_rest = filled(&picture(&program), colors().drawing_ground);

        let picture = hover(&mut program, 0.0, 50.0);

        assert_eq!(at_rest, 1);
        assert_eq!(filled(&picture, colors().drawing_ground), at_rest);
        assert_eq!(filled(&picture, colors().mark_quiet), 1);
    }

    #[test]
    fn part_on_top_takes_the_click() {
        assert_eq!(click(map(), 55.0, 55.0), [ON_TOP]);
        assert_eq!(click(map(), 75.0, 55.0), [HALVES]);
        // The corner of the button is round.
        assert_eq!(click(map(), 40.5, 40.5), [HALVES]);
        // A text lies on every shape.
        let texts = map().note(Some(TEXTS), number(&["1600"]));
        assert_eq!(click(texts, 50.0, 125.0), [TEXTS]);
    }

    #[test]
    fn shape_without_a_part_is_no_target() {
        let mut program = program(map());

        hover(&mut program, 0.0, 150.0);
        assert_eq!(program.cursor(), Cursor::Arrow);
        assert_eq!(click(map(), 0.0, 150.0), []);
        hover(&mut program, -50.0, 50.0);
        assert_eq!(program.cursor(), Cursor::Hand);

        let covered = ShapeMap::new(
            UNITS,
            vec![
                shape(Outline::Path(&BODY), ShapeLook::Part, Some(HALVES)),
                rounded((-50.0, 50.0, 50.0, 50.0), ShapeLook::Groove, None),
            ],
        );
        assert_eq!(click(covered, -25.0, 75.0), [HALVES]);
    }

    #[test]
    fn small_part_is_hit_beside_it_but_not_over_its_neighbour() {
        let mut shapes = map().shapes;
        // Only the wheel itself, 10 wide.
        shapes.retain(|shape| shape.look != ShapeLook::Groove);
        let map = || ShapeMap::new(UNITS, shapes.clone());

        assert_eq!(click(map(), 8.0, 50.0), [WHEEL]);
        assert_eq!(click(map(), -8.0, 50.0), [WHEEL]);
        assert_eq!(click(map(), 11.0, 50.0), [HALVES], "it is painted there");
        assert_eq!(click(map(), 0.0, 75.0), [], "it is high enough");
        shapes.retain(|shape| shape.part != Some(HALVES));
        let map = || ShapeMap::new(UNITS, shapes.clone());
        assert_eq!(click(map(), 11.0, 50.0), [WHEEL]);
        assert_eq!(click(map(), 13.0, 50.0), []);
    }

    #[test]
    fn release_on_another_part_sends_nothing() {
        let (half, other_half, wheel) = (at(-50.0, 50.0), at(20.0, 50.0), at(0.0, 50.0));

        assert_eq!(dragged(map(), half, wheel), []);
        assert_eq!(dragged(map(), half, at(0.0, 150.0)), []);
        assert_eq!(dragged(map(), at(0.0, 150.0), half), []);
        assert_eq!(dragged(map(), half, other_half), [HALVES]);
    }

    #[test]
    fn moving_within_one_part_paints_nothing() {
        let mut program = program(map());
        let mut moves = |x, y| handle(&mut program, InputEvent::PointerMoved(at(x, y)));

        assert!(moves(-50.0, 50.0));
        assert!(!moves(-40.0, 40.0));
        assert!(!moves(20.0, 50.0), "the other half");
        assert!(moves(0.0, 50.0), "onto the wheel");
        assert!(moves(0.0, 150.0), "beside the parts");
        assert!(!moves(0.0, 160.0));
    }

    #[test]
    fn disabled_shape_map_has_no_targets_and_no_hover() {
        let muted = || {
            let sign = Note::Sign {
                at: Point::new(0.0, 50.0),
                glyph: Glyph::MIC_OFF,
            };
            let mut map = map().note(Some(WHEEL), number(&["1600"]));
            map.shapes[4].warns = true;
            map.note(Some(WHEEL), sign).enabled(false)
        };
        let mut program = program(muted());
        let before = picture(&program);

        let hovered = hover(&mut program, -50.0, 50.0);

        assert_eq!(hovered.calls(), before.calls());
        assert_eq!(program.cursor(), Cursor::Arrow);
        assert_eq!(click(muted(), -50.0, 50.0), []);
        assert!(!outlines(&before).contains(&colors().warning));
        let value = text(&before, "1600").map(|(_, style)| style.color);
        assert_eq!(value, Some(colors().text_muted));
        assert_eq!(filled(&before, colors().surface), 4);
        // The wheel and what lies on top, which the body would swallow.
        let lines = outlines(&before).into_iter();
        assert_eq!(lines.filter(|&color| color == colors().line).count(), 2);
    }

    #[test]
    fn tab_key_passes_a_shape_map() {
        let view = |_: &Vec<usize>| {
            let button = crate::widget::Button::primary("Next").on_click(9);
            Element::column(vec![map().on_part(Some), button.into()])
        };
        let mut program = Program::new(Vec::new(), Vec::push, view, Theme::dark());
        program.resize(Size::new(200.0, 200.0), &mut RecordingCanvas::new());

        handle(&mut program, InputEvent::Key(Key::Tab));
        handle(&mut program, InputEvent::Key(Key::Activate));

        assert_eq!(program.model(), &[9]);
    }

    #[test]
    fn trimmed_value_shows_its_whole_text_while_hovered() {
        let long = "A value that is much too long for its row";
        let hovered = |value: &str| {
            let map = map().rows(-80.0, 80.0);
            let map = map.note(Some(TEXTS), row(value, false, false));
            let picture = hover(&mut program(map), 0.0, 170.0);
            assert_eq!(picture.texts(), ["Name", value]);
            text(&picture, value).map(|(rect, _)| (rect.y, rect.width))
        };

        // At rest the value has 160 DIPs, below the name.
        assert_eq!(hovered("Short"), Some((174.0, 160.0)));
        let whole = hovered(long).expect("the value");
        assert!(whole.1 > 160.0 && whole.0 >= 174.0, "{whole:?}");
        let still = map().rows(-80.0, 80.0);
        let still = picture(&program(still.note(Some(TEXTS), row(long, false, false))));
        let width = text(&still, long).map(|(rect, _)| rect.width);
        assert_eq!(width, Some(160.0), "cut off at rest");
    }

    #[test]
    fn every_value_that_is_too_long_shows_its_whole_text() {
        let (one, two) = (
            "A value that is much too long for its row",
            "Another value that is too long for a row",
        );
        let map = map().rows(-40.0, 40.0);
        let map = map.note(Some(TEXTS), row(one, false, false));
        let map = map.note(Some(TEXTS), row(two, false, false));

        let picture = painted(map.shown_hovered(TEXTS), Size::new(400.0, 400.0));

        assert_eq!(picture.texts(), ["Name", "Name", one, two]);
    }

    #[test]
    fn whole_text_stays_on_a_drawing_narrower_than_it() {
        let long = "A value that is much too long for its row and for the whole drawing";
        let map = map().rows(-40.0, 40.0);
        let map = map.note(Some(TEXTS), row(long, false, false));

        let picture = painted(map.shown_hovered(TEXTS), Size::new(200.0, 200.0));

        let (rect, _) = text(&picture, long).expect("the value");
        assert_eq!((rect.x, rect.right()), (4.0, 196.0));
    }

    #[test]
    fn line_of_a_part_lights_up_but_takes_no_click() {
        let line = Outline::Line(Point::new(-50.0, 50.0), Point::new(50.0, 50.0));
        let map = ShapeMap::new(UNITS, vec![shape(line, ShapeLook::Raised, Some(WHEEL))]);

        assert_eq!(click(map, 0.0, 50.0), []);
    }

    #[test]
    fn last_one_of_two_texts_on_each_other_takes_the_click() {
        let map = map().note(Some(TEXTS), number(&["1600"]));
        let map = map.note(Some(ON_TOP), number(&["800"]));

        assert_eq!(click(map, 0.0, 150.0), [ON_TOP]);
    }

    #[test]
    fn moving_with_the_button_held_paints_only_another_part() {
        let mut program = program(map());
        handle(&mut program, InputEvent::PointerMoved(at(-50.0, 50.0)));
        handle(&mut program, InputEvent::PointerPressed(at(-50.0, 50.0)));
        let mut moves = |x, y| handle(&mut program, InputEvent::PointerMoved(at(x, y)));

        assert!(!moves(-40.0, 40.0));
        assert!(moves(0.0, 50.0), "onto the wheel");
    }

    #[test]
    fn release_outside_the_drawing_clicks_no_part_at_its_edge() {
        let whole = shape(Outline::Path(&BODY), ShapeLook::Part, Some(HALVES));
        let map = || ShapeMap::new(UNITS, vec![whole]);

        assert_eq!(dragged(map(), at(0.0, 50.0), at(-150.0, 50.0)), []);
        assert_eq!(dragged(map(), at(0.0, 50.0), at(-90.0, 50.0)), [HALVES]);
    }

    #[test]
    fn drawing_stands_in_the_middle_where_the_texts_leave_room_for_that() {
        let place = |width| body(&painted(map().beside(100.0), Size::new(width, 200.0)));

        // Free on both sides, and only on one.
        assert_eq!(
            place(400.0),
            (Point::new(100.0, 0.0), Point::new(300.0, 200.0))
        );
        assert_eq!(
            place(340.0),
            (Point::new(20.0, 0.0), Point::new(220.0, 200.0))
        );
        // Smaller, and in the middle of the height.
        assert_eq!(
            place(200.0),
            (Point::new(0.0, 50.0), Point::new(100.0, 150.0))
        );
    }

    #[test]
    fn drawing_without_room_paints_nothing() {
        let picture = painted(map().beside(100.0), Size::new(100.0, 200.0));

        assert_eq!(picture.calls(), []);
    }

    #[test]
    fn rows_begin_by_the_height_of_the_drawing() {
        let units = Rect::new(-100.0, 0.0, 200.0, 400.0);
        let tops = |height: f32| {
            let map = ShapeMap::new(units, Vec::new()).rows(-80.0, 80.0);
            let map = map.note(None, row("One", false, false));
            let map = map.note(None, row("Two", false, true));
            let map = map.note(None, row("Three", true, false));
            let picture = painted(map, Size::new(400.0, height));
            let top = |of| text(&picture, of).map(|(rect, _)| rect.y - 18.0);
            [top("One"), top("Two"), top("Three")]
        };

        assert_eq!(tops(400.0), [Some(225.0), Some(265.0), Some(305.0)]);
        assert_eq!(
            tops(360.0),
            [
                Some(202.0 * 0.9),
                Some(202.0 * 0.9 + 40.0),
                Some(202.0 * 0.9 + 80.0)
            ]
        );
        assert_eq!(tops(300.0), [Some(117.0), Some(157.0), None]);
    }

    #[test]
    fn row_that_warns_stays_in_a_low_drawing_and_says_so() {
        let map = map()
            .rows(-80.0, 80.0)
            .note(Some(TEXTS), row("Muted", true, true));

        let picture = painted(map, Size::new(200.0, 200.0));

        let (rect, style) = text(&picture, "Muted").expect("the row");
        assert_eq!((rect.x, rect.width), (20.0, 160.0));
        assert_eq!(style.color, colors().warning);
    }

    #[test]
    fn number_shows_one_value_large_and_several_below_each_other() {
        let one = painted(map().note(None, number(&["1600"])), Size::new(200.0, 200.0));
        let two = map().note(None, number(&["X 1600", "Y 800"]));
        let two = painted(two, Size::new(200.0, 200.0));
        let line = |canvas, of| text(canvas, of).map(|(rect, style)| (rect.y, style.size));

        assert_eq!(line(&one, "1600"), Some((118.0, 30.0)));
        assert_eq!(line(&one, "DPI"), Some((162.0, 12.0)));
        assert_eq!(line(&two, "X 1600"), Some((118.0, 20.0)));
        assert_eq!(line(&two, "Y 800"), Some((142.0, 20.0)));
        assert_eq!(line(&two, "DPI"), Some((166.0, 12.0)));
    }

    #[test]
    fn callout_goes_from_its_part_to_the_texts_beside_the_drawing() {
        let callout = Note::Callout {
            from: Point::new(0.0, 50.0),
            name: "Wheel".to_owned(),
            value: "300 ms".to_owned(),
        };
        let map = map().beside(120.0).note(Some(WHEEL), callout);

        let picture = painted(map, Size::new(320.0, 200.0));

        let lines: Vec<(Point, Point)> = picture
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Line { from, to, .. } => Some((*from, *to)),
                _ => None,
            })
            .collect();
        assert_eq!(lines, [(at(0.0, 50.0), Point::new(200.0, 50.0))]);
        let place = |of| text(&picture, of).map(|(rect, _)| rect);
        assert_eq!(place("Wheel"), Some(Rect::new(216.0, 34.0, 104.0, 16.0)));
        assert_eq!(place("300 ms"), Some(Rect::new(216.0, 50.0, 104.0, 20.0)));
    }

    #[test]
    fn texts_of_a_callout_belong_to_its_part_at_every_scale() {
        let callout = |from, name: &str| Note::Callout {
            from,
            name: name.to_owned(),
            value: format!("{name} value"),
        };
        let map = map()
            .beside(120.0)
            .note(Some(WHEEL), callout(Point::new(0.0, 50.0), "Wheel"))
            .note(None, callout(Point::new(0.0, 150.0), "Nothing"));
        for scale in [0.5, 1.0, 2.0] {
            let size = Size::new(200.0 * scale + 120.0, 200.0 * scale);
            let picture = painted(map.clone(), size);
            let part_on = |of: &str| {
                let (place, _) = text(&picture, of).expect("it is painted");
                let (left, right) = (place.x + 1.0, place.right() - 1.0);
                let y = place.center().y;
                [left, right].map(|x| map.part_at(Point::new(x, y), size))
            };
            assert_eq!(part_on("Wheel"), [Some(WHEEL); 2], "{scale}");
            assert_eq!(part_on("Wheel value"), [Some(WHEEL); 2], "{scale}");
            assert_eq!(part_on("Nothing"), [None; 2], "{scale}");
            let beside = Point::new(200.0 * scale + 60.0, 50.0 * scale + 21.0);
            assert_eq!(map.part_at(beside, size), None, "{scale}");
        }
    }

    #[test]
    fn gradient_of_a_shape_goes_between_its_points_at_every_scale() {
        let mut slanted = shape(Outline::Path(&HALF), ShapeLook::Cushion, None);
        slanted.shade = (Point::new(-80.0, 20.0), Point::new(-30.0, 90.0));
        let mirrored = Shape {
            mirrored: true,
            ..slanted
        };

        let picture = painted(
            ShapeMap::new(UNITS, vec![slanted, mirrored]),
            Size::new(400.0, 400.0),
        );

        let ends: Vec<_> = picture
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Path {
                    fill: Some(Fill::Gradient(gradient)),
                    ..
                } => Some((gradient.start, gradient.end, gradient.from, gradient.to)),
                _ => None,
            })
            .collect();
        let (from, to) = (colors().control, colors().drawing_ground);
        let left = (Point::new(40.0, 40.0), Point::new(140.0, 180.0), from, to);
        let right = (Point::new(360.0, 40.0), Point::new(260.0, 180.0), from, to);
        assert_eq!(ends, [left, right]);
    }

    #[test]
    fn hovered_part_is_lighter_than_at_rest_and_what_lies_on_it_keeps_its_look() {
        let looks = [
            ShapeLook::Part,
            ShapeLook::Frame,
            ShapeLook::Cushion,
            ShapeLook::Rim,
        ];
        let shapes = looks.map(|look| shape(Outline::Path(&HALF), look, Some(HALVES)));
        let fills = |map: ShapeMap| -> Vec<Option<Fill>> {
            let picture = painted(map, Size::new(200.0, 200.0));
            let calls = picture.calls().iter();
            calls
                .filter_map(|call| match call {
                    DrawCall::Path { fill, .. } => Some(*fill),
                    _ => None,
                })
                .collect()
        };
        let map = ShapeMap::new(UNITS, shapes.to_vec());

        let (rest, lit) = (fills(map.clone()), fills(map.shown_hovered(HALVES)));

        let light = Some(Fill::Solid(colors().line));
        assert_eq!(lit[..2], [light, light]);
        assert_eq!(lit[2..], rest[2..]);
        assert_ne!(rest[2], rest[3]);
    }

    #[test]
    fn shape_that_cannot_be_set_is_cut_out_of_the_body() {
        let map = || {
            ShapeMap::new(
                UNITS,
                vec![shape(Outline::Path(&HALF), ShapeLook::Quiet, None)],
            )
        };

        for map in [map(), map().enabled(false)] {
            let picture = painted(map, Size::new(200.0, 200.0));

            assert_eq!(outlines(&picture), [colors().drawing_ground]);
        }
    }

    #[test]
    fn mirrored_shape_and_line_lie_on_the_other_side() {
        let mirrored = |outline| Shape {
            mirrored: true,
            ..shape(outline, ShapeLook::Groove, None)
        };
        let line = Outline::Line(Point::new(-90.0, 20.0), Point::new(-50.0, 20.0));
        let button = Outline::Rounded(Rect::new(-90.0, 40.0, 20.0, 30.0), 4.0);
        let map = ShapeMap::new(UNITS, vec![mirrored(button), mirrored(line)]);

        let picture = painted(map, Size::new(200.0, 200.0));

        match picture.calls() {
            [
                DrawCall::FillRect { rect, .. },
                DrawCall::Line { from, to, .. },
            ] => {
                assert_eq!(*rect, Rect::new(170.0, 40.0, 20.0, 30.0));
                assert_eq!((*from, *to), (at(90.0, 20.0), at(50.0, 20.0)));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn part_that_warns_is_outlined_also_under_the_mouse_and_has_its_sign() {
        let mut map = map();
        map.shapes[5].warns = true;
        let sign = Note::Sign {
            at: Point::new(55.0, 55.0),
            glyph: Glyph::MIC_OFF,
        };
        let mut program = program(map.note(Some(ON_TOP), sign));

        for picture in [picture(&program), hover(&mut program, 55.0, 55.0)] {
            assert!(outlines(&picture).contains(&colors().warning));
            // A face on which the sign can be read.
            let faces = [colors().control, colors().control_hover];
            assert_eq!(
                faces
                    .map(|face| filled(&picture, face))
                    .iter()
                    .sum::<usize>(),
                1
            );
            assert!(picture.calls().iter().any(|call| matches!(
                call,
                DrawCall::Icon { rect, color, .. }
                    if rect.center() == at(55.0, 55.0) && *color == colors().warning
            )));
        }
    }

    #[test]
    fn shown_hovered_looks_like_the_mouse_on_the_part() {
        let mut program = program(map());
        let hovered = hover(&mut program, -50.0, 50.0);

        let shown = painted(map().shown_hovered(HALVES), Size::new(200.0, 200.0));

        // The program paints the window first.
        assert_eq!(shown.calls(), &hovered.calls()[1..]);
    }

    #[test]
    fn note_of_no_part_is_told_where_it_stands() {
        let shown = row("shown", false, false);
        // A low drawing has no room for this one.
        let left_out = row("left out", true, false);
        let map = map().note(None, shown).note(None, left_out);

        let page = program(map).describe();

        let text = |value: &str| {
            let mut nodes = page.nodes.iter();
            let node = nodes.find(|node| node.telling.name.ends_with(value));
            node.expect(value).rect
        };
        assert!((text("shown").height - ROW_HEIGHT).abs() < 0.01);
        assert_eq!(text("left out"), Rect::default());
    }
}
