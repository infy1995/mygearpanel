//! The bar at the right edge of what scrolls.

use crate::canvas::{Canvas, Fill, LinearGradient};
use crate::geometry::{Point, Rect};
use crate::theme::Theme;

/// Content that is less than this taller than its place fits: the rest is
/// rounding, in DIPs.
const ROUNDING: f32 = 0.5;

/// The scroll bar of one scrolling region, and the soft end of content that goes
/// on below it.
///
/// The [`Program`](crate::Program) paints it over the margin of every region, so
/// no page asks for it and nothing moves when it appears. There is none while
/// everything fits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ScrollBar {
    /// The visible part of the region, with the margin that the bar lies in.
    pub view: Rect,
    /// Height of the content.
    pub content: f32,
    /// How far the content is scrolled up.
    pub offset: f32,
    /// Whether it lies right at the edge and takes the mouse only there (see
    /// [`Element::scroll_at_edge`](crate::Element::scroll_at_edge)).
    pub is_at_edge: bool,
    /// Whether it lies on a surface and not on the background of the window (see
    /// [`Element::scroll_on_surface`](crate::Element::scroll_on_surface)).
    pub is_on_surface: bool,
}

impl ScrollBar {
    /// Returns whether there is something to scroll.
    pub fn is_needed(&self) -> bool {
        self.limit() > ROUNDING
    }

    /// Returns whether `point` is where the bar takes the mouse.
    pub fn contains(&self, point: Point, theme: &Theme) -> bool {
        self.is_needed() && self.track(theme).contains(point)
    }

    /// Returns the place of the thumb, as wide as the bar takes the mouse.
    pub fn thumb(&self, theme: &Theme) -> Rect {
        let track = self.track(theme);
        let height = self.thumb_height(track, theme);
        let part = (self.offset / self.limit().max(ROUNDING)).clamp(0.0, 1.0);
        let y = track.y + (track.height - height) * part;
        Rect::new(track.x, y, track.width, height)
    }

    /// Returns how far the content is scrolled up when the top of the thumb is
    /// at `y`.
    pub fn offset_at(&self, y: f32, theme: &Theme) -> f32 {
        let track = self.track(theme);
        let free = track.height - self.thumb_height(track, theme);
        if free <= 0.0 {
            return 0.0;
        }
        ((y - track.y) / free).clamp(0.0, 1.0) * self.limit()
    }

    /// Returns how far a click beside the thumb scrolls: what was at one end of
    /// the view is still seen at the other.
    pub fn page(&self, theme: &Theme) -> f32 {
        (self.view.height - theme.spacing.xxl).max(self.view.height / 2.0)
    }

    /// Paints the end of the content and the bar. While `is_active` the mouse is
    /// on the bar or drags it.
    pub fn paint(&self, canvas: &mut dyn Canvas, theme: &Theme, is_active: bool) {
        if !self.is_needed() {
            return;
        }
        self.paint_fade(canvas, theme);
        let (colors, metrics) = (&theme.colors, &theme.metrics);
        let (width, color) = if is_active {
            (metrics.scroll_bar_width_active, colors.text_muted)
        } else {
            (metrics.scroll_bar_width, colors.scroll_bar)
        };
        let slim = |rect: Rect| {
            let free = rect.width - width;
            let left = if self.is_at_edge { free } else { free / 2.0 };
            Rect::new(rect.x + left, rect.y, width, rect.height)
        };
        if is_active {
            let track = slim(self.track(theme));
            canvas.fill_rect(track, theme.radii.full, Fill::Solid(colors.track));
        }
        canvas.fill_rect(
            slim(self.thumb(theme)),
            theme.radii.full,
            Fill::Solid(color),
        );
    }

    /// Paints content that goes on below as if it went under the edge. Near the
    /// end less and less of it is covered.
    fn paint_fade(&self, canvas: &mut dyn Canvas, theme: &Theme) {
        let below = self.limit() - self.offset;
        let height = theme.spacing.xl.min(below).min(self.view.height);
        if height <= ROUNDING {
            return;
        }
        let end = self.view.bottom();
        let rect = Rect::new(self.view.x, end - height, self.view.width, height);
        let backdrop = if self.is_on_surface {
            theme.colors.surface
        } else {
            theme.colors.background
        };
        let fade = LinearGradient {
            start: rect.origin(),
            end: Point::new(rect.x, end),
            from: backdrop.with_alpha(0),
            to: backdrop,
        };
        canvas.fill_rect(rect, 0.0, Fill::Gradient(fade));
    }

    /// Returns how far the content can be scrolled.
    fn limit(&self) -> f32 {
        (self.content - self.view.height).max(0.0)
    }

    /// Returns where the bar takes the mouse. At the edge that is no wider than the bar
    /// under the mouse, because the content comes close to it.
    fn track(&self, theme: &Theme) -> Rect {
        let width = if self.is_at_edge {
            theme.metrics.scroll_bar_width_active
        } else {
            theme.metrics.scroll_bar_area
        };
        let x = self.view.right() - width;
        Rect::new(x, self.view.y, width, self.view.height).inset(0.0, theme.spacing.xs)
    }

    fn thumb_height(&self, track: Rect, theme: &Theme) -> f32 {
        let share = self.view.height / self.content.max(self.view.height).max(1.0);
        let height = track.height * share;
        height.max(theme.metrics.scroll_thumb_min).min(track.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::theme::Color;

    fn bar(content: f32, offset: f32) -> ScrollBar {
        ScrollBar {
            view: Rect::new(100.0, 50.0, 300.0, 208.0),
            content,
            offset,
            is_at_edge: false,
            is_on_surface: false,
        }
    }

    fn painted(bar: ScrollBar, is_active: bool) -> Vec<DrawCall> {
        let mut canvas = RecordingCanvas::new();
        bar.paint(&mut canvas, &Theme::dark(), is_active);
        canvas.calls().to_vec()
    }

    #[test]
    fn scroll_bar_is_there_only_while_the_content_does_not_fit() {
        assert_eq!(painted(bar(208.0, 0.0), false), []);
        assert_eq!(painted(bar(208.3, 0.0), true), [], "that is rounding");
        assert!(!bar(100.0, 0.0).contains(Point::new(395.0, 100.0), &Theme::dark()));

        assert_eq!(painted(bar(416.0, 0.0), false).len(), 2);
        assert!(bar(416.0, 0.0).contains(Point::new(395.0, 100.0), &Theme::dark()));
    }

    #[test]
    fn scroll_bar_thumb_shows_which_part_is_in_view() {
        let theme = Theme::dark();

        let thumbs = [0.0, 104.0, 208.0].map(|offset| bar(416.0, offset).thumb(&theme));

        // The track is 200 high, 4 away from the ends, and half of it is seen.
        assert_eq!(thumbs.map(|thumb| thumb.y), [54.0, 104.0, 154.0]);
        assert_eq!(thumbs.map(|thumb| thumb.height), [100.0; 3]);
        assert_eq!(thumbs.map(|thumb| thumb.right()), [400.0; 3]);
    }

    #[test]
    fn scroll_bar_thumb_of_long_content_stays_large_enough_and_reaches_the_end() {
        let theme = Theme::dark();
        let long = bar(100_000.0, 100_000.0 - 208.0);

        let thumb = long.thumb(&theme);

        assert_eq!(thumb.height, theme.metrics.scroll_thumb_min);
        assert_eq!(thumb.bottom(), 254.0);
        assert!((long.offset_at(thumb.y, &theme) - long.offset).abs() < 1.0);
        assert_eq!(long.offset_at(-500.0, &theme), 0.0);
    }

    #[test]
    fn scroll_bar_is_brighter_and_wider_under_the_mouse() {
        let theme = Theme::dark();
        let thumb = |is_active| {
            let calls = painted(bar(416.0, 0.0), is_active);
            match calls.last() {
                Some(DrawCall::FillRect {
                    rect,
                    fill: Fill::Solid(color),
                    ..
                }) => (rect.width, *color),
                other => panic!("no thumb: {other:?}"),
            }
        };

        let (quiet, active) = (thumb(false), thumb(true));

        assert_eq!(
            quiet,
            (theme.metrics.scroll_bar_width, theme.colors.scroll_bar)
        );
        assert!(active.0 > quiet.0);
        let on = |color: Color| color.contrast(theme.colors.background);
        assert!(on(active.1) > on(quiet.1));
    }

    #[test]
    fn scroll_bar_fades_what_goes_on_below_and_not_the_end() {
        let fade = |offset| {
            painted(bar(416.0, offset), false)
                .iter()
                .find_map(|call| match call {
                    DrawCall::FillRect {
                        rect,
                        fill: Fill::Gradient(_),
                        ..
                    } => Some((rect.height, rect.bottom())),
                    _ => None,
                })
        };

        assert_eq!(fade(0.0), Some((24.0, 258.0)));
        assert_eq!(fade(200.0), Some((8.0, 258.0)));
        assert_eq!(fade(208.0), None);
    }

    #[test]
    fn scroll_bar_fades_into_the_ground_of_its_region() {
        let fade = |is_on_surface| {
            let bar = ScrollBar {
                is_on_surface,
                ..bar(416.0, 0.0)
            };
            let calls = painted(bar, false);
            calls.iter().find_map(|call| match call {
                DrawCall::FillRect {
                    fill: Fill::Gradient(fade),
                    ..
                } => Some((fade.from, fade.to)),
                _ => None,
            })
        };
        let colors = Theme::dark().colors;

        let grounds = [colors.background, colors.surface];

        let fades = grounds.map(|ground| Some((ground.with_alpha(0), ground)));
        assert_eq!([false, true].map(fade), fades);
    }

    #[test]
    fn scroll_bar_lies_in_the_middle_of_its_place_or_at_the_edge() {
        let places = |is_at_edge, is_active| {
            let bar = ScrollBar {
                is_at_edge,
                ..bar(416.0, 0.0)
            };
            let solid = |call: DrawCall| match call {
                DrawCall::FillRect {
                    rect,
                    fill: Fill::Solid(_),
                    ..
                } => Some((rect.x, rect.right())),
                _ => None,
            };
            let calls = painted(bar, is_active).into_iter();
            calls.filter_map(solid).collect::<Vec<_>>()
        };

        // The mouse takes 388 to 400, at the edge 392 to 400. Under it a track lies below
        // the thumb.
        assert_eq!(places(false, false), [(391.0, 397.0)]);
        assert_eq!(places(false, true), [(390.0, 398.0); 2]);
        assert_eq!(places(true, false), [(394.0, 400.0)]);
        assert_eq!(places(true, true), [(392.0, 400.0); 2]);
        let edge = ScrollBar {
            is_at_edge: true,
            ..bar(416.0, 0.0)
        };
        let takes = |x| edge.contains(Point::new(x, 100.0), &Theme::dark());
        assert_eq!([391.0, 392.0, 399.0].map(takes), [false, true, true]);
    }
}
