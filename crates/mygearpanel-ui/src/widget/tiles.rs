//! Tiles of which one is chosen, each with a picture over its name.

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Align, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Glyph, Space, TextRole, Theme};
use crate::widget::HelpButton;
use crate::widget::span_row::{self, SpanRow};

/// Narrower than a control: the tiles of a small window stand close together.
const PADDING: Space = Space::Xs;

/// The gap between tiles.
const GAP: Space = Space::S;

/// Height of a strip of colors, in DIPs.
const STRIP: f32 = 10.0;

/// Gap between two colors of a strip and their rounding, in DIPs.
const FIELD_GAP: f32 = 1.0;

/// One of the [`Tiles`].
#[derive(Debug, Clone)]
pub struct Tile<Msg> {
    picture: Picture,
    name: String,
    help: Option<HelpButton<Msg>>,
}

/// What a [`Tile`] shows over its name.
#[derive(Debug, Clone, PartialEq)]
enum Picture {
    Icon(Glyph),
    /// Small fields side by side, like a row of lit keys.
    Colors(Vec<Color>),
    /// Spans along one time, row by row.
    Spans(Vec<SpanRow>),
}

impl<Msg> Tile<Msg> {
    /// Creates a tile with `icon` over its `name`.
    pub fn new(icon: Glyph, name: impl Into<String>) -> Self {
        Self {
            picture: Picture::Icon(icon),
            name: name.into(),
            help: None,
        }
    }

    /// Creates a tile with a strip of `colors` over its `name`.
    pub fn colors(colors: Vec<Color>, name: impl Into<String>) -> Self {
        Self {
            picture: Picture::Colors(colors),
            name: name.into(),
            help: None,
        }
    }

    /// Creates a tile with `rows` of spans over its `name`, for what happens one
    /// thing after another. It is as tall as its rows need, and so are the other
    /// tiles of its row.
    pub fn spans(rows: Vec<SpanRow>, name: impl Into<String>) -> Self {
        Self {
            picture: Picture::Spans(rows),
            name: name.into(),
            help: None,
        }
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
/// explains faster than a word. The chosen tile has an outline in the accent
/// color, like a chosen color, so its picture stays as it is.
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

    /// Returns the tiles with twice as many in a row where they stay wide enough
    /// to be read ([`Metrics::tile_min_width`](crate::theme::Metrics::tile_min_width)).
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
/// [widen](Tiles::widens) to have twice as many.
#[must_use]
pub fn wide_tiles_width(columns: usize, theme: &Theme) -> f32 {
    theme.columns_width(2 * columns, theme.metrics.tile_min_width, GAP)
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
            let key = tile.name.clone();
            let picture = Self::leaf(PictureFace {
                picture: tile.picture,
                enabled,
            });
            let mut top = vec![picture.width(Length::Fill)];
            if let Some(help) = tile.help {
                let help = Self::from(help);
                // Without a tile to come from, Tab is the only way there.
                let is_stop = is_selected || !enabled;
                top.push(if is_stop { help } else { help.skipped_by_tab() });
            }
            let name = Self::leaf(Name {
                text: tile.name,
                enabled,
            });
            // The sign stays in the corner beside a tall picture.
            let top = Self::row(top).align(Align::Start);
            let face = Self::column(vec![top, name])
                .padding(PADDING, PADDING)
                .background(Face {
                    selected: is_selected,
                    enabled,
                })
                .key(key)
                .width(Length::Fill);
            let face = if once_per_press {
                face.once_per_press()
            } else {
                face
            };
            if enabled { face.on_click(msg) } else { face }
        });
        let grid = Self::grid(columns, GAP, faces.collect()).spacing(GAP);
        if widens {
            grid.widens_to(2 * columns, |theme| theme.metrics.tile_min_width)
        } else {
            grid
        }
    }
}

/// The surface of one of the [`Tiles`], with an outline when it is chosen.
#[derive(Debug, Clone, Copy)]
struct Face {
    selected: bool,
    enabled: bool,
}

impl Draw for Face {
    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let radius = theme.radii.medium;
        let face = if state.pressed {
            colors.control_pressed
        } else if state.hovered {
            colors.control_hover
        } else {
            colors.control
        };
        canvas.fill_rect(rect, radius, Fill::Solid(face));
        if self.selected {
            let color = if self.enabled {
                canvas.fill_rect(rect, radius, Fill::Solid(colors.accent_subtle));
                colors.accent
            } else {
                colors.text_muted
            };
            let width = theme.metrics.focus_width;
            canvas.stroke_rect(
                rect.inset(width / 2.0, width / 2.0),
                radius,
                Stroke::solid(color, width),
            );
        }
    }
}

/// The picture of a tile: as tall as a [`HelpButton`] beside it, except for spans,
/// which take the height of their rows.
#[derive(Debug, Clone)]
struct PictureFace {
    picture: Picture,
    enabled: bool,
}

impl PictureFace {
    /// Paints `colors` side by side over the width of `rect`.
    fn paint_colors(&self, colors: &[Color], rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let strip = rect.inset(theme.spacing.get(PADDING), (rect.height - STRIP) / 2.0);
        #[expect(clippy::cast_precision_loss, reason = "a few colors")]
        let width = strip.width / colors.len().max(1) as f32;
        let mut x = strip.x;
        for &color in colors {
            let color = if self.enabled {
                color
            } else {
                theme.colors.control.mix(color, 0.5)
            };
            let field = Rect::new(x, strip.y, width - FIELD_GAP, strip.height);
            canvas.fill_rect(field, FIELD_GAP, Fill::Solid(color));
            x += width;
        }
    }
}

impl Draw for PictureFace {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let padding = 2.0 * theme.spacing.get(PADDING);
        if let Picture::Spans(rows) = &self.picture {
            let rows = span_row::measure(rows, text, theme);
            return Size::new(rows.width + padding, rows.height + padding);
        }
        let size = theme.metrics.icon_size;
        Size::new(size, size + padding)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        match &self.picture {
            Picture::Icon(icon) => {
                let color = text_color(self.enabled, theme);
                canvas.icon(*icon, rect, theme.metrics.icon_size, color);
            }
            Picture::Colors(colors) => self.paint_colors(colors, rect, canvas, theme),
            Picture::Spans(rows) => {
                let padding = theme.spacing.get(PADDING);
                let rect = rect.inset(padding, padding);
                span_row::paint(rows, self.enabled, rect, canvas, theme);
            }
        }
    }
}

/// The name of a tile.
#[derive(Debug, Clone)]
struct Name {
    text: String,
    enabled: bool,
}

impl Name {
    fn text_style(&self, theme: &Theme) -> TextStyle {
        TextStyle {
            color: text_color(self.enabled, theme),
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

/// Returns the color of the texts and icons of a tile.
const fn text_color(enabled: bool, theme: &Theme) -> Color {
    if enabled {
        theme.colors.text
    } else {
        theme.colors.text_muted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::Span;
    use crate::widget::test_support::{message_at, render};

    const SIZE: Size = Size::new(208.0, 120.0);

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
    fn tiles_show_icon_over_name_and_an_outline_on_the_chosen_one() {
        let theme = Theme::dark();

        let (_, canvas) = render(tiles(1), SIZE, None);

        assert_eq!(canvas.texts(), ["Play", "Stop", "Lock"]);
        let strokes: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } => Some((*rect, stroke.color)),
                _ => None,
            })
            .collect();
        assert_eq!(strokes.len(), 1);
        assert_eq!(strokes[0].1, theme.colors.accent);
        assert!(strokes[0].0.x > SIZE.width / 2.0, "the second tile");
    }

    #[test]
    fn tiles_show_colors_side_by_side_over_the_name() {
        let colors = [Color::from_hex(0xFF_00_00), Color::from_hex(0x00_FF_00)];
        let tile = Tile::colors(colors.into(), "Wave");

        let (_, canvas) = render(Tiles::new([(tile, 0)], 1, 9), SIZE, None);

        let fields: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. } => Some((*rect, *fill)),
                _ => None,
            })
            .filter(|(_, fill)| colors.map(Fill::Solid).contains(fill))
            .collect();
        assert_eq!(canvas.texts(), ["Wave"]);
        assert_eq!(fields.len(), 2);
        assert!(fields[0].0.right() < fields[1].0.x);
        assert!(fields[1].0.right() <= SIZE.width);
    }

    /// Returns two tiles whose help sends 10 and 11.
    fn explained(selected: usize) -> Tiles<u8> {
        let color = Color::from_hex(0xFF_00_00);
        let help = |msg| HelpButton::new("Why", false, msg);
        let glow = Tile::colors(vec![color], "Glow").help(help(10).sign(Glyph::KEYBOARD));
        let wave = Tile::colors(vec![color], "Wave").help(help(11));
        Tiles::new([(glow, 0), (wave, 1)], 2, selected)
    }

    #[test]
    fn tile_shows_the_sign_of_its_help_right_of_the_colors() {
        let theme = Theme::dark();

        let (_, canvas) = render(explained(9), SIZE, None);

        let red = Fill::Solid(Color::from_hex(0xFF_00_00));
        let strips = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, fill, .. } => (*fill == red).then_some(*rect),
            _ => None,
        });
        let signs = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Icon {
                glyph, rect, color, ..
            } => Some((*glyph, *rect, *color)),
            _ => None,
        });
        let (strips, signs): (Vec<_>, Vec<_>) = (strips.collect(), signs.collect());
        assert_eq!(
            signs.iter().map(|sign| sign.0).collect::<Vec<_>>(),
            [Glyph::KEYBOARD, Glyph::INFO]
        );
        for (strip, (_, sign, color)) in strips.iter().zip(&signs) {
            assert!(strip.right() < sign.x);
            assert_eq!(*color, theme.colors.text_muted);
        }
        assert!((strips[0].width - strips[1].width).abs() < 0.01);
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
    fn tiles_stand_twice_as_many_in_a_row_where_they_can_be_read() {
        let in_first_row = |width, tiles: Tiles<u8>| {
            let (element, _) = render(tiles, Size::new(width, 120.0), None);
            let first = element.children()[0].rect().y;
            let tiles = element.children().iter();
            tiles.filter(|tile| tile.rect().y <= first).count()
        };
        // Four tiles of 120 and three gaps of 8.
        assert_eq!(in_first_row(503.0, tiles(0).widens()), 2);
        assert_eq!(in_first_row(504.0, tiles(0).widens()), 3);
        assert_eq!(wide_tiles_width(2, &Theme::dark()), 504.0);
        assert_eq!(in_first_row(504.0, tiles(0)), 2);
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
}
