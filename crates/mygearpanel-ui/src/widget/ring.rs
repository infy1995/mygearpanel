//! The ring around something that is picked or has the focus.

use crate::canvas::{Canvas, Fill, Stroke};
use crate::geometry::Rect;
use crate::theme::{Color, Theme};

/// Returns how far the ring reaches out of what it lies around.
pub(crate) const fn ring_reach(theme: &Theme) -> f32 {
    2.0 * theme.metrics.focus_width
}

/// Paints a ring of `color` around `rect`, with a gap between them that is as wide as the
/// ring: without it the ring would melt into something as bright as itself.
pub(crate) fn paint_outer_ring(
    rect: Rect,
    radius: f32,
    color: Color,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    paint_around(
        rect,
        radius,
        theme.metrics.focus_width,
        color,
        canvas,
        theme,
    );
}

/// Paints only what of the [ring](paint_outer_ring) lies above and below `rect`, where the
/// sides would cover something beside it.
pub(crate) fn paint_ring_above_and_below(
    rect: Rect,
    color: Color,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    let width = theme.metrics.focus_width;
    let ring = rect.inset(-ring_reach(theme), -ring_reach(theme));
    for y in [ring.y, ring.bottom() - width] {
        let line = Rect::new(ring.x, y, ring.width, width);
        canvas.fill_rect(line, width / 2.0, Fill::Solid(color));
    }
}

/// Paints the gap between `rect` and its [ring](paint_outer_ring) in `color`, where it does not
/// show what is behind by itself.
pub(crate) fn paint_gap(
    rect: Rect,
    radius: f32,
    color: Color,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    paint_around(rect, radius, 0.0, color, canvas, theme);
}

/// Paints a line of `color` around `rect`, `distance` away from it.
fn paint_around(
    rect: Rect,
    radius: f32,
    distance: f32,
    color: Color,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    let width = theme.metrics.focus_width;
    let away = distance + width / 2.0;
    canvas.stroke_rect(
        rect.inset(-away, -away),
        radius + away,
        Stroke::solid(color, width),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};

    #[test]
    fn ring_lies_outside_with_the_gap_between() {
        let theme = Theme::dark();
        let rect = Rect::new(10.0, 10.0, 20.0, 20.0);
        let (gap, ring) = (theme.colors.background, theme.colors.focus);
        let mut canvas = RecordingCanvas::new();

        paint_gap(rect, 4.0, gap, &mut canvas, &theme);
        paint_outer_ring(rect, 4.0, ring, &mut canvas, &theme);

        let edges = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::StrokeRect { rect, stroke, .. } => {
                let half = stroke.width / 2.0;
                Some((rect.inset(half, half), rect.inset(-half, -half)))
            }
            _ => None,
        });
        let middle = rect.inset(-2.0, -2.0);
        let outer = rect.inset(-ring_reach(&theme), -ring_reach(&theme));
        assert_eq!(edges.collect::<Vec<_>>(), [(rect, middle), (middle, outer)]);
    }
}
