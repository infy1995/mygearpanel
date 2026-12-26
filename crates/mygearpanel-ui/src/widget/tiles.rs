//! Tiles of which one is chosen, each with a picture over its name.

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Glyph, Space, TextRole, Theme};

/// Narrower than a control: the tiles of a small window stand close together.
const PADDING: Space = Space::Xs;

/// Height of a strip of colors, in DIPs.
const STRIP: f32 = 10.0;

/// Size of the sign beside a strip, in DIPs.
const MARK: f32 = 14.0;

/// Gap between two colors of a strip and their rounding, in DIPs.
const FIELD_GAP: f32 = 1.0;

/// One of the [`Tiles`].
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    picture: Picture,
    mark: Option<Glyph>,
    name: String,
}

/// What a [`Tile`] shows over its name.
#[derive(Debug, Clone, PartialEq)]
enum Picture {
    Icon(Glyph),
    /// Small fields side by side, like a row of lit keys.
    Colors(Vec<Color>),
}

impl Tile {
    /// Creates a tile with `icon` over its `name`.
    pub fn new(icon: Glyph, name: impl Into<String>) -> Self {
        Self {
            picture: Picture::Icon(icon),
            mark: None,
            name: name.into(),
        }
    }

    /// Creates a tile with a strip of `colors` over its `name`.
    pub fn colors(colors: Vec<Color>, name: impl Into<String>) -> Self {
        Self {
            picture: Picture::Colors(colors),
            mark: None,
            name: name.into(),
        }
    }

    /// Returns the tile with a small `sign` at the right end of its strip of
    /// colors. It tells apart the tiles of a kind; say in the help of the card
    /// what it means.
    #[must_use]
    pub const fn marked(mut self, sign: Glyph) -> Self {
        self.mark = Some(sign);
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
    options: Vec<(Tile, Msg)>,
    columns: usize,
    selected: usize,
    enabled: bool,
}

impl<Msg> Tiles<Msg> {
    /// Creates tiles for `options`, `columns` in a row, with option `selected`
    /// (an index into `options`) chosen. An index past the end chooses none.
    pub fn new(
        options: impl IntoIterator<Item = (Tile, Msg)>,
        columns: usize,
        selected: usize,
    ) -> Self {
        Self {
            options: options.into_iter().collect(),
            columns: columns.max(1),
            selected,
            enabled: true,
        }
    }

    /// Returns the tiles enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<Msg: 'static> From<Tiles<Msg>> for Element<Msg> {
    fn from(tiles: Tiles<Msg>) -> Self {
        let Tiles {
            options,
            columns,
            selected,
            enabled,
        } = tiles;
        let mut faces = options.into_iter().enumerate().map(|(index, (tile, msg))| {
            let key = tile.name.clone();
            let face = Self::leaf(Face {
                tile,
                selected: index == selected,
                enabled,
            })
            .key(key)
            .width(Length::Fill);
            if enabled { face.on_click(msg) } else { face }
        });
        let mut rows = Vec::new();
        loop {
            let mut row: Vec<Self> = faces.by_ref().take(columns).collect();
            if row.is_empty() {
                break;
            }
            // A short last row keeps the width of the tiles.
            row.resize_with(columns, Self::spacer);
            rows.push(Self::row(row).spacing(Space::S));
        }
        Self::column(rows).spacing(Space::S)
    }
}

/// What one of the [`Tiles`] paints.
#[derive(Debug, Clone)]
struct Face {
    tile: Tile,
    selected: bool,
    enabled: bool,
}

impl Face {
    fn text_style(&self, theme: &Theme) -> TextStyle {
        let color = if self.enabled {
            theme.colors.text
        } else {
            theme.colors.text_muted
        };
        TextStyle {
            color,
            ..theme
                .text_style(TextRole::Caption)
                .aligned(TextAlign::Center)
        }
    }
}

impl Face {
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

impl Draw for Face {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let padding = theme.spacing.get(PADDING);
        let name = text.measure_text(&self.tile.name, &self.text_style(theme), f32::INFINITY);
        Size::new(
            name.width + 2.0 * padding,
            theme.metrics.icon_size + padding + name.height + 2.0 * theme.spacing.s,
        )
    }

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
        let style = self.text_style(theme);
        let inner = rect.inset(theme.spacing.get(PADDING), theme.spacing.s);
        let (picture, name) = inner.split_top(theme.metrics.icon_size);
        match &self.tile.picture {
            Picture::Icon(icon) => {
                canvas.icon(*icon, picture, theme.metrics.icon_size, style.color);
            }
            Picture::Colors(colors) => {
                let mut strip = picture;
                if let Some(mark) = self.tile.mark {
                    let gap = theme.spacing.get(PADDING);
                    strip.width -= MARK + gap;
                    let place = Rect::new(strip.right(), picture.y, MARK, picture.height);
                    canvas.icon(mark, place, MARK, theme.colors.text_muted);
                }
                self.paint_colors(colors, strip, canvas, theme);
            }
        }
        let (_, name) = name.split_top(theme.spacing.get(PADDING));
        canvas.text_trimmed(&self.tile.name, name, &style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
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

    #[test]
    fn marked_tile_shows_its_sign_right_of_the_colors() {
        let color = Color::from_hex(0xFF_00_00);
        let tile = Tile::colors(vec![color], "Glow").marked(Glyph::KEYBOARD);

        let (_, canvas) = render(Tiles::new([(tile, 0)], 1, 9), SIZE, None);

        let strip = canvas.calls().iter().find_map(|call| match call {
            DrawCall::FillRect { rect, fill, .. } => (*fill == Fill::Solid(color)).then_some(*rect),
            _ => None,
        });
        let sign = canvas.calls().iter().find_map(|call| match call {
            DrawCall::Icon { rect, .. } => Some(*rect),
            _ => None,
        });
        let (strip, sign) = (strip.unwrap(), sign.unwrap());
        assert!(strip.right() < sign.x && sign.right() <= SIZE.width);
    }

    #[test]
    fn tiles_are_equally_wide_also_in_a_short_row() {
        let (element, _) = render(tiles(0), SIZE, None);

        let rows = element.children();
        let widths = [&rows[0], &rows[1]].map(|row| row.children()[0].rect().width);

        assert_eq!(rows.len(), 2);
        assert_eq!(widths, [100.0, 100.0]);
        assert_eq!(rows[1].children()[0].rect().x, 0.0);
    }

    #[test]
    fn tiles_send_their_message_only_while_enabled() {
        let at = |element: &Element<u8>| {
            let tile = &element.children()[1].children()[0];
            message_at(element, tile.rect().center())
        };

        let (usable, _) = render(tiles(0), SIZE, None);
        let (disabled, _) = render(tiles(0).enabled(false), SIZE, None);

        assert_eq!(at(&usable), Some(2));
        assert_eq!(at(&disabled), None);
    }
}
