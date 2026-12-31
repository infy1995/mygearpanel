//! A small picture of colors that pass into each other.

use crate::canvas::{BlendWay, Canvas, Stroke};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Theme};

/// The size of the picture beside a text and of one alone, in DIPs.
pub(super) const SIZE: Size = Size::new(44.0, 22.0);
pub(super) const SIZE_ALONE: Size = Size::new(30.0, 22.0);

/// The rounding of its corners in DIPs.
const RADIUS: f32 = 4.0;

/// How far a row reaches into the next one in DIPs, so no line shows between them.
const OVERLAP: f32 = 1.0;

/// Paints `rows` of colors over `rect`, each as a gradient from its first to its last
/// color. `background` is what is around the picture.
pub(super) fn paint(
    rows: &[Vec<Color>],
    rect: Rect,
    background: Color,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    if let Some(row) = rows.first()
        && rows.iter().all(|other| other == row)
    {
        return paint_strip(row, rect, canvas);
    }
    let is_even = |row: &Vec<Color>| row.iter().all(|color| Some(color) == row.first());
    if rows.iter().all(is_even) {
        let column: Vec<_> = rows.iter().filter_map(|row| row.first().copied()).collect();
        return canvas.fill_blend(rect, RADIUS, &column, BlendWay::Down);
    }
    paint_rows(rows, rect, canvas);
    // Rows are not cut to a round corner, so the background goes over it.
    let width = theme.metrics.focus_width;
    let around = rect.inset(-width / 2.0, -width / 2.0);
    canvas.stroke_rect(around, RADIUS, Stroke::solid(background, width));
}

/// Paints `colors` over `rect` as one gradient from left to right.
fn paint_strip(colors: &[Color], rect: Rect, canvas: &mut dyn Canvas) {
    canvas.fill_blend(rect, RADIUS, colors, BlendWay::Across);
}

/// Paints `rows` below each other over `rect`.
fn paint_rows(rows: &[Vec<Color>], rect: Rect, canvas: &mut dyn Canvas) {
    let height = rect.height / count(rows.len());
    let mut y = rect.y;
    for same in rows.chunk_by(PartialEq::eq) {
        let bottom = y + height * count(same.len());
        let end = (bottom + OVERLAP).min(rect.bottom());
        let row = Rect::new(rect.x, y, rect.width, end - y);
        canvas.fill_blend(row, 0.0, &same[0], BlendWay::Across);
        y = bottom;
    }
}

/// Returns `number` of rows, at least one.
#[expect(clippy::cast_precision_loss, reason = "a few rows")]
fn count(number: usize) -> f32 {
    number.max(1) as f32
}
