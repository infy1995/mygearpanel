//! Tiles of which one is chosen, each with a picture over its name.

use std::any::Any;
use std::cell::OnceCell;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use crate::canvas::{Canvas, Fill, FontWeight, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Align, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Glyph, Space, TextRole, Theme};
use crate::widget::HelpButton;
use crate::widget::face::FramedFace;
use crate::widget::part_map::{MapLights, Movement};
use crate::widget::span_row::{self, SpanRow};

/// Narrower than a control: the tiles of a small window stand close together.
const PADDING: Space = Space::Xs;

/// The gap between tiles.
const GAP: Space = Space::S;

/// Height of a small drawing, in DIPs.
const MAP_HEIGHT: f32 = 34.0;

/// Gap between two parts of a small drawing and their rounding, in DIPs.
const PART_GAP: f32 = 0.75;

/// How far the case around a small drawing reaches over its parts, and its rounding, in
/// DIPs.
const CASE: f32 = 3.0;
const CASE_RADIUS: f32 = 4.0;

/// One of the [`Tiles`].
#[derive(Debug, Clone)]
pub struct Tile<Msg> {
    picture: Picture,
    name: String,
    movement: Option<Movement>,
    help: Option<HelpButton<Msg>>,
}

/// Colors that are worked out when they are painted for the first time: tiles are also built
/// only to be measured.
#[derive(Clone)]
struct StillColors {
    known: OnceCell<Vec<Color>>,
    work_out: Rc<dyn Fn() -> Vec<Color>>,
}

impl StillColors {
    fn get(&self) -> &[Color] {
        self.known.get_or_init(|| (self.work_out)())
    }
}

impl fmt::Debug for StillColors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StillColors")
    }
}

/// A drawing so small that only the colors of its parts can be told, e.g. a keyboard. All
/// tiles may share it.
#[derive(Debug, Clone)]
pub struct TileMap {
    size: Size,
    /// `None` for a part that is not shown.
    parts: Rc<[Option<Rect>]>,
}

impl TileMap {
    /// Creates a drawing of `size` with `parts`, both in the same unit. A part that is `None`
    /// has a color, but is not shown.
    pub fn new(size: Size, parts: impl IntoIterator<Item = Option<Rect>>) -> Self {
        Self {
            size,
            parts: parts.into_iter().collect(),
        }
    }

    /// Returns the size of the drawing.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    /// Returns where the parts are; `None` for one that is not shown.
    #[must_use]
    pub fn places(&self) -> &[Option<Rect>] {
        &self.parts
    }

    /// Paints the parts in their `colors` on a case, as large as it fits into the middle
    /// of `rect`.
    fn paint(
        &self,
        colors: impl Iterator<Item = Color>,
        rect: Rect,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let room = rect.inset(CASE, CASE);
        let scale = (room.width / self.size.width).min(room.height / self.size.height);
        let left = rect.x + (rect.width - self.size.width * scale) / 2.0;
        let top = rect.y + (rect.height - self.size.height * scale) / 2.0;
        // After the last part there is a gap too.
        let case = Rect::new(
            left - CASE,
            top - CASE,
            self.size.width * scale - PART_GAP + 2.0 * CASE,
            self.size.height * scale - PART_GAP + 2.0 * CASE,
        );
        canvas.fill_rect(case, CASE_RADIUS, Fill::Solid(theme.colors.surface));
        let line = theme.metrics.border_width;
        let edge = case.inset(line / 2.0, line / 2.0);
        canvas.stroke_rect(edge, CASE_RADIUS, Stroke::solid(theme.colors.line, line));
        for (part, color) in self.parts.iter().zip(colors) {
            let Some(part) = part else { continue };
            let place = Rect::new(
                left + part.x * scale,
                top + part.y * scale,
                part.width * scale - PART_GAP,
                part.height * scale - PART_GAP,
            );
            canvas.fill_rect(place, PART_GAP, Fill::Solid(color));
        }
    }
}

/// What a [`Tile`] shows over its name.
#[derive(Debug, Clone)]
enum Picture {
    Icon(Glyph),
    /// A small drawing and the colors of its parts while it stands still.
    Map(TileMap, StillColors),
    /// Spans along one time, row by row.
    Spans(Vec<SpanRow>),
}

impl<Msg> Tile<Msg> {
    /// Creates a tile with `icon` over its `name`.
    pub fn new(icon: Glyph, name: impl Into<String>) -> Self {
        Self {
            picture: Picture::Icon(icon),
            name: name.into(),
            movement: None,
            help: None,
        }
    }

    /// Creates a tile with the small drawing `map` over its `name`. `colors` works out the
    /// colors of its parts, only when the tile is painted.
    pub fn map(
        map: TileMap,
        colors: impl Fn() -> Vec<Color> + 'static,
        name: impl Into<String>,
    ) -> Self {
        let colors = StillColors {
            known: OnceCell::new(),
            work_out: Rc::new(colors),
        };
        Self {
            picture: Picture::Map(map, colors),
            name: name.into(),
            movement: None,
            help: None,
        }
    }

    /// Creates a tile with `rows` of spans over its `name`, for what happens one
    /// thing after another. It is as tall as its rows need, and so are the other
    /// tiles of its row. It never moves.
    pub fn spans(rows: Vec<SpanRow>, name: impl Into<String>) -> Self {
        Self {
            picture: Picture::Spans(rows),
            name: name.into(),
            movement: None,
            help: None,
        }
    }

    /// Returns the tile with a small drawing that moves while the mouse is on the tile or
    /// the ring of the focus around it: `lights` says what it shows after which time. Then
    /// it stands still again in its own colors. A tile without a drawing stays as it is.
    #[must_use]
    pub fn moving(mut self, lights: impl Fn(Duration) -> MapLights + 'static) -> Self {
        self.movement = Some(Movement::new(lights));
        self
    }

    /// Returns the tile with the button `help` in its upper right corner, which
    /// explains the tile without choosing it. Its popup is also open while the
    /// mouse rests on the button. Another [sign](HelpButton::sign) tells apart
    /// the tiles of a kind.
    ///
    /// Tab stops at the button of the chosen tile only; the right arrow key goes
    /// from any tile to its button.
    #[must_use]
    pub fn help(mut self, help: HelpButton<Msg>) -> Self {
        self.help = Some(help.opens_on_hover());
        self
    }
}

/// Tiles in rows, all equally wide; at most one is chosen.
///
/// Like [`Choices`](crate::widget::Choices), for a choice that a picture
/// explains faster than a word. The chosen tile gets a ring in the accent color
/// and a semibold name, so its picture stays as it is.
#[derive(Debug, Clone)]
pub struct Tiles<Msg> {
    options: Vec<(Tile<Msg>, Msg)>,
    columns: usize,
    widens: bool,
    selected: usize,
    enabled: bool,
    once_per_press: bool,
}

impl<Msg> Tiles<Msg> {
    /// Creates tiles for `options`, `columns` in a row, with option `selected`
    /// (an index into `options`) chosen. An index past the end chooses none.
    pub fn new(
        options: impl IntoIterator<Item = (Tile<Msg>, Msg)>,
        columns: usize,
        selected: usize,
    ) -> Self {
        Self {
            options: options.into_iter().collect(),
            columns: columns.max(1),
            widens: false,
            selected,
            enabled: true,
            once_per_press: false,
        }
    }

    /// Returns the tiles sending once per press of a key, however long it is
    /// held, for a value whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the tiles with half as many again in a row where they stay wide
    /// enough to be read ([`Metrics::tile_min_width`](crate::theme::Metrics::tile_min_width)).
    #[must_use]
    pub const fn widens(mut self) -> Self {
        self.widens = true;
        self
    }

    /// Returns the tiles enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Returns how wide a place must be for [`Tiles`] with `columns` columns that
/// [widen](Tiles::widens) to have half as many again.
#[must_use]
pub fn wide_tiles_width(columns: usize, theme: &Theme) -> f32 {
    theme.columns_width(wide_columns(columns), theme.metrics.tile_min_width, GAP)
}

const fn wide_columns(columns: usize) -> usize {
    columns + columns / 2
}

impl<Msg: 'static> From<Tiles<Msg>> for Element<Msg> {
    fn from(tiles: Tiles<Msg>) -> Self {
        let Tiles {
            options,
            columns,
            widens,
            selected,
            enabled,
            once_per_press,
        } = tiles;
        let faces = options.into_iter().enumerate().map(|(index, (tile, msg))| {
            let is_selected = index == selected;
            let face = FramedFace {
                selected: is_selected,
                enabled,
            };
            let key = tile.name.clone();
            let picture = Self::leaf(PictureFace {
                picture: tile.picture,
                face,
                movement: tile.movement,
                shown: None,
                since: None,
            });
            let picture = picture.key("picture").width(Length::Fill);
            let mut top = vec![picture];
            if let Some(help) = tile.help {
                let help = Self::from(help);
                // Without a tile to come from, Tab is the only way there.
                let is_stop = is_selected || !enabled;
                top.push(if is_stop { help } else { help.skipped_by_tab() });
            }
            let name = Self::leaf(Name {
                text: tile.name,
                selected: is_selected,
                enabled,
            });
            // The sign stays in the corner beside a tall picture.
            let top = Self::row(top).align(Align::Start);
            let element = Self::column(vec![top, name])
                .padding(PADDING, PADDING)
                .background(face)
                .key(key)
                .width(Length::Fill);
            let element = if once_per_press {
                element.once_per_press()
            } else {
                element
            };
            if enabled {
                element.on_click(msg)
            } else {
                element
            }
        });
        let grid = Self::grid(columns, GAP, faces.collect()).spacing(GAP);
        if widens {
            grid.widens_to(wide_columns(columns), |theme| theme.metrics.tile_min_width)
        } else {
            grid
        }
    }
}

/// The picture of a tile: as tall as a [`HelpButton`] beside it, except for spans,
/// which take the height of their rows.
#[derive(Debug, Clone)]
struct PictureFace {
    picture: Picture,
    /// What the picture lies on.
    face: FramedFace,
    movement: Option<Movement>,
    /// The colors of the moving drawing now; `None` while it stands still.
    shown: Option<Vec<Color>>,
    /// When the user pointed at the tile, by the time of the page.
    since: Option<Since>,
}

/// When something began.
#[derive(Debug, Clone, Copy)]
enum Since {
    /// With the next picture.
    Now,
    At(Duration),
}

impl PictureFace {
    /// Paints `map` in its `still` colors or, while it moves, in those of the moment.
    fn paint_map(
        &self,
        map: &TileMap,
        still: &StillColors,
        rect: Rect,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let padding = theme.spacing.get(PADDING);
        let colors = self.shown.as_deref().unwrap_or_else(|| still.get()).iter();
        let colors = colors.map(|&color| {
            if self.face.enabled {
                color
            } else {
                // The mouse and the keyboard change nothing on a disabled tile.
                let face = self.face.fill(State::default(), theme);
                face.mix(color, 0.5)
            }
        });
        map.paint(colors, rect.inset(padding, padding), canvas, theme);
    }
}

impl Draw for PictureFace {
    fn show_pointed(&mut self, is_pointed: bool) {
        if !is_pointed {
            (self.since, self.shown) = (None, None);
        } else if self.since.is_none() {
            self.since = Some(Since::Now);
        }
    }

    fn advance(&mut self, time: Duration) -> Option<Duration> {
        let Picture::Map(..) = self.picture else {
            return None;
        };
        let movement = self.movement.as_ref()?;
        let since = match self.since? {
            Since::Now => time,
            Since::At(since) => since,
        };
        self.since = Some(Since::At(since));
        let lights = movement.lights(time.saturating_sub(since));
        self.shown = Some(lights.colors);
        lights.next_in
    }

    fn movement(&self) -> Option<Box<dyn Any>> {
        self.since.map(|since| Box::new(since) as Box<dyn Any>)
    }

    fn go_on(&mut self, movement: Box<dyn Any>) {
        self.since = movement.downcast().ok().map(|since| *since);
    }

    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let padding = 2.0 * theme.spacing.get(PADDING);
        if let Picture::Spans(rows) = &self.picture {
            let rows = span_row::measure(rows, text, theme);
            return Size::new(rows.width + padding, rows.height + padding);
        }
        if let Picture::Map(map, _) = &self.picture {
            let width = MAP_HEIGHT * map.size.width / map.size.height;
            let around = padding + 2.0 * CASE;
            return Size::new(width + around, MAP_HEIGHT + around);
        }
        let size = theme.metrics.icon_size;
        Size::new(size, size + padding)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        match &self.picture {
            Picture::Icon(icon) => {
                let color = self.face.text_color(theme);
                canvas.icon(*icon, rect, theme.metrics.icon_size, color);
            }
            Picture::Map(map, still) => self.paint_map(map, still, rect, canvas, theme),
            Picture::Spans(rows) => {
                let padding = theme.spacing.get(PADDING);
                let rect = rect.inset(padding, padding);
                span_row::paint(rows, self.face.enabled, rect, canvas, theme);
            }
        }
    }
}

/// The name of a tile.
#[derive(Debug, Clone)]
struct Name {
    text: String,
    selected: bool,
    enabled: bool,
}

impl Name {
    fn text_style(&self, theme: &Theme) -> TextStyle {
        TextStyle {
            color: FramedFace {
                selected: self.selected,
                enabled: self.enabled,
            }
            .text_color(theme),
            weight: if self.selected {
                FontWeight::Semibold
            } else {
                FontWeight::Regular
            },
            ..theme
                .text_style(TextRole::Caption)
                .aligned(TextAlign::Center)
        }
    }
}

impl Draw for Name {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let name = text.measure_text(&self.text, &self.text_style(theme), f32::INFINITY);
        Size::new(name.width, name.height + theme.spacing.get(PADDING))
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let (name, _) = rect.split_top(rect.height - theme.spacing.get(PADDING));
        canvas.text_trimmed(&self.text, name, &self.text_style(theme));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Interaction;
    use crate::geometry::Point;
    use crate::program::{InputEvent, Key, Program};
    use crate::widget::test_support::{Look, Touch, assert_looks, look, message_at, render};
    use crate::widget::{Button, Span};

    const SIZE: Size = Size::new(208.0, 120.0);
    const RED: Color = Color::from_hex(0xFF_00_00);
    const GREEN: Color = Color::from_hex(0x00_FF_00);
    const BLUE: Color = Color::from_hex(0x00_00_FF);

    fn tiles(selected: usize) -> Tiles<u8> {
        let options = [
            (Glyph::PLAY, "Play"),
            (Glyph::STOP, "Stop"),
            (Glyph::LOCK, "Lock"),
        ];
        let options = options.into_iter().zip(0..);
        Tiles::new(
            options.map(|((icon, name), msg)| (Tile::new(icon, name), msg)),
            2,
            selected,
        )
    }

    #[test]
    fn tiles_take_a_held_key_once_only_where_it_is_wanted() {
        for (tiles, expected) in [(tiles(1), false), (tiles(1).once_per_press(), true)] {
            let (element, _) = render(tiles, SIZE, None);
            let ids = element.clickable_ids();
            assert_eq!(ids.len(), 3);
            for id in ids {
                let tile = element.find(id).unwrap();
                assert_eq!(tile.is_once_per_press(), expected);
            }
        }
    }

    #[test]
    fn tiles_show_icon_over_name() {
        let (_, canvas) = render(tiles(1), SIZE, None);

        let shown = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Icon { rect, .. } => Some(("icon", *rect)),
            DrawCall::Text { rect, .. } => Some(("name", *rect)),
            _ => None,
        });
        let shown: Vec<_> = shown.collect();
        assert_eq!(canvas.texts(), ["Play", "Stop", "Lock"]);
        for tile in shown.chunks(2) {
            assert_eq!([tile[0].0, tile[1].0], ["icon", "name"]);
            assert!(tile[0].1.bottom() <= tile[1].1.y);
        }
    }

    /// Returns a tile with a drawing of three parts, of which the second is not shown.
    fn drawn(name: &str) -> Tile<u8> {
        let part = |x| Rect::new(x, 0.0, 10.0, 10.0);
        let parts = [Some(part(0.0)), None, Some(part(20.0))];
        Tile::map(
            TileMap::new(Size::new(30.0, 10.0), parts),
            || vec![RED, BLUE, GREEN],
            name,
        )
    }

    /// Returns where the parts of the drawings are, and their colors.
    fn parts(canvas: &RecordingCanvas) -> Vec<(Rect, Color)> {
        let fills = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect {
                rect,
                radius,
                fill: Fill::Solid(color),
            } => (*radius == PART_GAP).then_some((*rect, *color)),
            _ => None,
        });
        fills.collect()
    }

    #[test]
    fn tile_shows_a_small_drawing_over_the_name() {
        let (_, canvas) = render(Tiles::new([(drawn("Wave"), 0)], 1, 9), SIZE, None);

        let parts = parts(&canvas);
        assert_eq!(canvas.texts(), ["Wave"]);
        assert_eq!(
            parts.iter().map(|part| part.1).collect::<Vec<_>>(),
            [RED, GREEN]
        );
        let [first, last] = [parts[0].0, parts[1].0];
        assert!(first.right() < last.x && last.right() <= SIZE.width);
        let scale = MAP_HEIGHT / 10.0;
        assert!((last.x - first.x - 20.0 * scale).abs() < 0.01);
    }

    #[test]
    fn small_drawing_of_a_disabled_tile_fades_into_its_face() {
        let colors = Theme::dark().colors;

        for (selected, face) in [(9, colors.control_pressed), (0, colors.control)] {
            let tiles = Tiles::new([(drawn("Wave"), 0)], 1, selected).enabled(false);
            let (_, canvas) = render(tiles, SIZE, None);

            assert_eq!(canvas.fill_colors()[0], face);
            assert_eq!(parts(&canvas)[0].1, face.mix(RED, 0.5));
        }
    }

    #[test]
    fn small_drawing_moves_only_while_the_user_points_at_its_tile() {
        const STEP: Duration = Duration::from_millis(100);
        let view = |&(): &()| {
            let lights = |shown: Duration| MapLights {
                colors: vec![if shown < STEP { BLUE } else { GREEN }; 3],
                next_in: Some(STEP),
            };
            let tiles = ["One", "Two"].map(|name| (drawn(name).moving(lights), 0_u8));
            Tiles::new(tiles, 2, 9).into()
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new((), |(), _| (), view, Theme::dark());
        program.resize(SIZE, &mut text);
        let colors = |program: &Program<(), u8>| {
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            let colors = parts(&canvas).into_iter().map(|part| part.1);
            colors.collect::<Vec<_>>()
        };
        let still = [RED, GREEN, RED, GREEN];
        assert_eq!(
            (program.next_picture(), colors(&program)),
            (None, still.into())
        );

        // The mouse on the first tile, also when the page is built again.
        let on_first = InputEvent::PointerMoved(Point::new(20.0, 20.0));
        assert!(program.handle(on_first, &mut text));
        assert_eq!(program.next_picture(), Some(STEP));
        assert_eq!(colors(&program), [BLUE, BLUE, RED, GREEN]);
        program.advance(STEP);
        program.dispatch(0, &mut text);
        assert_eq!(colors(&program), [GREEN, GREEN, RED, GREEN], "it goes on");
        assert!(program.handle(InputEvent::PointerLeft, &mut text));
        assert_eq!(
            (program.next_picture(), colors(&program)),
            (None, still.into())
        );

        // The keyboard on the first tile, then on the second one.
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        assert_eq!(colors(&program), [BLUE, BLUE, RED, GREEN]);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        assert_eq!(colors(&program), [RED, GREEN, BLUE, BLUE]);

        program.set_animations(false);
        assert_eq!(
            (program.next_picture(), colors(&program)),
            (None, still.into())
        );
    }

    #[test]
    fn small_drawing_also_moves_while_the_user_points_at_the_help_of_its_tile() {
        const STEP: Duration = Duration::from_millis(100);
        let view = |&(): &()| {
            let lights = |_| MapLights {
                colors: vec![BLUE; 3],
                next_in: Some(STEP),
            };
            let help = HelpButton::new("Why", false, 1);
            let icon = Tile::new(Glyph::PLAY, "Play").moving(lights);
            Tiles::new(
                [(drawn("One").moving(lights).help(help), 0_u8), (icon, 2)],
                2,
                9,
            )
            .into()
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new((), |(), _| (), view, Theme::dark());
        program.resize(SIZE, &mut text);
        let tiles = program.root().children();
        let help = tiles[0].children()[0].children()[1].rect().center();
        let icon = tiles[1].rect().center();

        program.handle(InputEvent::PointerMoved(help), &mut text);
        assert_eq!(program.next_picture(), Some(STEP));
        program.handle(InputEvent::PointerMoved(icon), &mut text);
        assert_eq!(program.next_picture(), None, "an icon does not move");
    }

    #[test]
    fn small_drawing_goes_on_when_something_appears_before_its_tile() {
        const STEP: Duration = Duration::from_millis(100);
        let view = |has_more: &bool| {
            let lights = |shown: Duration| MapLights {
                colors: vec![if shown < STEP { BLUE } else { GREEN }; 3],
                next_in: Some(STEP),
            };
            let tiles = Tiles::new([(drawn("One").moving(lights), 0_u8)], 1, 9);
            let more = has_more.then(|| Element::from(Button::secondary("More").on_click(1)));
            Element::column(more.into_iter().chain([tiles.into()]).collect())
        };
        let mut text = RecordingCanvas::new();
        let update = |has_more: &mut bool, _| *has_more = true;
        let mut program = Program::new(false, update, view, Theme::dark());
        program.resize(SIZE, &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.advance(STEP);

        program.dispatch(0, &mut text);

        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        assert_eq!(canvas.texts(), ["More", "One"]);
        assert!(parts(&canvas).iter().all(|part| part.1 == GREEN));
    }

    #[test]
    fn colors_of_a_small_drawing_are_worked_out_once_and_only_to_be_painted() {
        let count = Rc::new(std::cell::Cell::new(0));
        let counted = count.clone();
        let colors = move || {
            counted.set(counted.get() + 1);
            vec![RED; 3]
        };
        let map = TileMap::new(Size::new(10.0, 10.0), [None, None, None]);
        let tiles = Tiles::new([(Tile::map(map, colors, "One"), 0_u8)], 1, 9);
        let mut root = Element::from(tiles);
        let (mut canvas, theme) = (RecordingCanvas::new(), Theme::dark());

        root.layout(
            Rect::from_origin_size(Point::default(), SIZE),
            &mut canvas,
            &theme,
        );
        assert_eq!(count.get(), 0);
        for _ in 0..3 {
            root.paint(&mut canvas, &theme, &Interaction::default());
        }
        assert_eq!(count.get(), 1);
    }

    /// Returns two tiles whose help sends 10 and 11.
    fn explained(selected: usize) -> Tiles<u8> {
        let help = |msg| HelpButton::new("Why", false, msg);
        let glow = drawn("Glow").help(help(10).sign(Glyph::KEYBOARD));
        let wave = drawn("Wave").help(help(11));
        Tiles::new([(glow, 0), (wave, 1)], 2, selected)
    }

    #[test]
    fn tile_shows_the_sign_of_its_help_right_of_the_drawing() {
        let theme = Theme::dark();

        let (_, canvas) = render(explained(9), SIZE, None);

        let last = parts(&canvas).into_iter().skip(1).step_by(2);
        let signs = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Icon {
                glyph, rect, color, ..
            } => Some((*glyph, *rect, *color)),
            _ => None,
        });
        let (last, signs): (Vec<_>, Vec<_>) = (last.collect(), signs.collect());
        assert_eq!(
            signs.iter().map(|sign| sign.0).collect::<Vec<_>>(),
            [Glyph::KEYBOARD, Glyph::INFO]
        );
        for ((part, _), (_, sign, color)) in last.iter().zip(&signs) {
            assert!(part.right() < sign.x);
            assert_eq!(*color, theme.colors.text_muted);
        }
        assert_eq!(last.len(), 2);
    }

    #[test]
    fn help_of_a_tile_does_not_choose_it() {
        let (element, _) = render(explained(9), SIZE, None);
        let tile = &element.children()[0];
        let sign = tile.children()[0].children()[1].rect();

        assert!(sign.width >= 24.0 && sign.height >= 24.0, "{sign:?}");
        assert_eq!(message_at(&element, sign.center()), Some(10));
        let beside = Point::new(sign.x - 1.0, sign.center().y);
        assert_eq!(message_at(&element, beside), Some(0));
        let below = Point::new(sign.center().x, sign.bottom() + 1.0);
        assert_eq!(message_at(&element, below), Some(0));
    }

    #[test]
    fn tab_stops_only_at_the_help_of_the_chosen_tile_or_of_all_disabled_ones() {
        let stops = |tiles: Tiles<u8>| {
            let (element, _) = render(tiles, SIZE, None);
            let ids = element.clickable_ids().into_iter();
            let stops = ids.filter(|&id| element.is_tab_stop(id));
            let msgs = stops.map(|id| *element.message(id).unwrap());
            msgs.collect::<Vec<_>>()
        };

        assert_eq!(stops(explained(1)), [0, 1, 11]);
        assert_eq!(stops(explained(9)), [0, 1]);
        assert_eq!(stops(explained(1).enabled(false)), [10, 11]);
    }

    #[test]
    fn tiles_are_equally_wide_also_in_a_short_row() {
        let (element, _) = render(tiles(0), SIZE, None);

        let last = element.children()[2].rect();

        assert_eq!(element.children()[0].rect().width, 100.0);
        assert_eq!((last.x, last.width), (0.0, 100.0));
        assert!(last.y > 0.0);
    }

    #[test]
    fn half_as_many_tiles_again_stand_in_a_row_where_they_can_be_read() {
        let in_first_row = |width, tiles: Tiles<u8>| {
            let (element, _) = render(tiles, Size::new(width, 120.0), None);
            let first = element.children()[0].rect().y;
            let tiles = element.children().iter();
            tiles.filter(|tile| tile.rect().y <= first).count()
        };
        // Three tiles of 160 and two gaps of 8.
        assert_eq!(in_first_row(495.0, tiles(0).widens()), 2);
        assert_eq!(in_first_row(496.0, tiles(0).widens()), 3);
        assert_eq!(wide_tiles_width(2, &Theme::dark()), 496.0);
        assert_eq!(in_first_row(496.0, tiles(0)), 2);
    }

    #[test]
    fn tiles_send_their_message_only_while_enabled() {
        let at = |element: &Element<u8>| {
            let tile = &element.children()[2];
            message_at(element, tile.rect().center())
        };

        let (usable, _) = render(tiles(0), SIZE, None);
        let (disabled, _) = render(tiles(0).enabled(false), SIZE, None);

        assert_eq!(at(&usable), Some(2));
        assert_eq!(at(&disabled), None);
    }

    /// Returns a tile with spans and one with an icon, both with help, with tile
    /// `selected` chosen.
    fn timed(selected: usize) -> Tiles<u8> {
        let rows = vec![
            SpanRow::new(vec![Span::new(0.0, 0.5)]).name("A"),
            SpanRow::new(vec![Span::new(0.25, 0.75)]).name("D"),
            SpanRow::new(vec![Span::new(0.0, 1.0)]).result(),
        ];
        let spans = Tile::spans(rows, "Latest").help(HelpButton::new("Why", false, 10));
        let icon = Tile::new(Glyph::LOCK, "Lock").help(HelpButton::new("Why", false, 11));
        Tiles::new([(spans, 0), (icon, 1)], 2, selected)
    }

    #[test]
    fn tile_with_spans_is_taller_and_the_tiles_of_its_row_are_as_tall() {
        let (element, _) = render(timed(9), Size::new(400.0, 200.0), None);
        let (plain, _) = render(tiles(9), SIZE, None);

        let [spans, icon] = [0, 1].map(|at| element.children()[at].rect());

        assert_eq!(spans.height, icon.height);
        assert!(spans.height > plain.children()[0].rect().height);
    }

    #[test]
    fn tile_with_spans_shows_them_over_its_name_in_every_state() {
        let size = Size::new(400.0, 200.0);
        let colors = Theme::dark().colors;
        for (selected, enabled) in [(9, true), (0, true), (0, false)] {
            let tiles = || timed(selected).enabled(enabled);
            let result = if enabled {
                colors.accent
            } else {
                colors.text_muted
            };

            let (element, canvas) = render(tiles(), size, None);
            let center = element.children()[0].rect().center();
            let hovered = render(tiles(), size, Some(center)).1;

            assert_eq!(canvas.texts(), ["A", "D", "Latest", "Lock"]);
            assert!(canvas.fill_colors().contains(&result));
            assert!(hovered.fill_colors().contains(&result));
            // A disabled tile does not answer the mouse.
            assert!(!canvas.fill_colors().contains(&colors.control_hover));
            assert_eq!(
                hovered.fill_colors().contains(&colors.control_hover),
                enabled
            );
        }
    }

    #[test]
    fn help_of_a_tile_with_spans_stays_in_its_corner() {
        let (element, _) = render(timed(9), Size::new(400.0, 200.0), None);
        let tile = &element.children()[0];

        let sign = tile.children()[0].children()[1].rect();

        assert_eq!(sign.y, tile.children()[0].rect().y);
        assert_eq!(message_at(&element, sign.center()), Some(10));
        let below = Point::new(sign.center().x, sign.bottom() + 1.0);
        assert_eq!(message_at(&element, below), Some(0));
    }

    #[test]
    fn tiles_look_different_in_every_state() {
        let colors = Theme::dark().colors;
        let shown = |selected: bool, enabled, touch| {
            let tile = (Tile::new(Glyph::PLAY, "Play"), 0_u8);
            let tiles = Tiles::new([tile], 1, usize::from(!selected));
            look(tiles.enabled(enabled), SIZE, touch)
        };
        let plain = |fill, text| Look {
            fills: vec![fill],
            outlines: Vec::new(),
            texts: vec![(text, FontWeight::Regular)],
        };
        let chosen = |fill, ring, text| Look {
            fills: vec![fill],
            outlines: vec![(ring, 2.0)],
            texts: vec![(text, FontWeight::Semibold)],
        };

        assert_looks(&[
            (
                "rest",
                shown(false, true, Touch::No),
                plain(colors.control_pressed, colors.text),
            ),
            (
                "hovered",
                shown(false, true, Touch::Hovered),
                plain(colors.control_hover, colors.text),
            ),
            (
                "pressed",
                shown(false, true, Touch::Pressed),
                plain(colors.control, colors.text),
            ),
            (
                "chosen",
                shown(true, true, Touch::No),
                chosen(colors.control, colors.accent, colors.text),
            ),
            (
                "chosen, hovered",
                shown(true, true, Touch::Hovered),
                chosen(colors.control_hover, colors.accent, colors.text),
            ),
            (
                "chosen, pressed",
                shown(true, true, Touch::Pressed),
                chosen(colors.control_pressed, colors.accent, colors.text),
            ),
            (
                "disabled",
                shown(false, false, Touch::No),
                plain(colors.control_pressed, colors.text_muted),
            ),
            (
                "disabled, chosen",
                shown(true, false, Touch::No),
                chosen(colors.control, colors.text_muted, colors.text_muted),
            ),
        ]);
    }

    #[test]
    fn ring_of_a_chosen_tile_lies_inside_its_edge_and_follows_its_corners() {
        let (element, canvas) = render(tiles(1), SIZE, None);

        let ring = canvas.calls().iter().find_map(|call| match call {
            DrawCall::StrokeRect { rect, radius, .. } => Some((*rect, *radius)),
            _ => None,
        });
        let tile = element.children()[1].rect();
        let radius = Theme::dark().radii.medium;
        assert_eq!(ring, Some((tile.inset(1.0, 1.0), radius - 1.0)));
    }
}
