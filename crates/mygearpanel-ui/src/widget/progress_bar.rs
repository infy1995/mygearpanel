//! A horizontal bar showing how far something has got.

use crate::canvas::{Canvas, Fill, TextMeasure};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::Telling;
use crate::theme::Theme;

/// A rounded bar, filled from the left up to its value. It takes the full width of
/// its parent. It is not in the accent color, because nobody chose the value.
///
/// The color of a [warning](Self::warning) alone tells nothing: say beside it what is wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressBar {
    value: f32,
    is_warning: bool,
}

impl ProgressBar {
    /// Creates a bar filled to `value`, from 0.0 (empty) to 1.0 (full).
    ///
    /// Values outside that range are clamped; NaN counts as empty.
    #[must_use]
    pub fn new(value: f32) -> Self {
        Self {
            value: clamp_fraction(value),
            is_warning: false,
        }
    }

    /// Returns the bar filled with the warning color if `is_warning`, e.g. because
    /// something does not fit.
    #[must_use]
    pub const fn warning(mut self, is_warning: bool) -> Self {
        self.is_warning = is_warning;
        self
    }
}

impl Draw for ProgressBar {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(0.0, theme.metrics.progress_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let colors = &theme.colors;
        let radius = theme.radii.full.min(rect.height / 2.0);
        canvas.fill_rect(rect, radius, Fill::Solid(colors.control_pressed));
        if self.value > 0.0 {
            // Never narrower than it is high, so the rounded ends stay round.
            let width = (rect.width * self.value).max(rect.height).min(rect.width);
            let (filled, _) = rect.split_left(width);
            let fill = if self.is_warning {
                colors.warning
            } else {
                colors.text_muted
            };
            canvas.fill_rect(filled, radius, Fill::Solid(fill));
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        // The text beside it says how far it is.
        Telling::nothing()
    }
}

impl<Msg> From<ProgressBar> for Element<Msg> {
    fn from(bar: ProgressBar) -> Self {
        Self::leaf(bar).width(Length::Fill)
    }
}

/// Returns `value` limited to 0.0..=1.0, with NaN as 0.0.
pub(crate) fn clamp_fraction(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{message_at, render};

    #[test]
    fn progress_bar_paints_track_and_partial_fill() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(ProgressBar::new(0.25), Size::new(200.0, 6.0), None);

        let colors = [theme.colors.control_pressed, theme.colors.text_muted];
        assert_eq!(canvas.fill_colors(), colors);
        let Some(DrawCall::FillRect { rect, .. }) = canvas.calls().last() else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        assert_eq!(rect.width, 50.0);
    }

    #[test]
    fn progress_bar_with_a_warning_has_its_color() {
        let theme = Theme::dark();

        let bar = ProgressBar::new(1.0).warning(true);
        let (_, canvas) = render::<u8>(bar, Size::new(200.0, 6.0), None);

        let colors = [theme.colors.control_pressed, theme.colors.warning];
        assert_eq!(canvas.fill_colors(), colors);
    }

    #[test]
    fn progress_bar_empty_paints_only_track() {
        let (_, canvas) = render::<u8>(ProgressBar::new(0.0), Size::new(200.0, 6.0), None);

        assert_eq!(canvas.calls().len(), 1);
    }

    #[test]
    fn progress_bar_value_is_clamped() {
        assert_eq!(ProgressBar::new(1.5), ProgressBar::new(1.0));
        assert_eq!(ProgressBar::new(f32::NAN), ProgressBar::new(0.0));
    }

    #[test]
    fn progress_bar_is_not_clickable() {
        let (element, _) = render::<u8>(ProgressBar::new(0.5), Size::new(200.0, 6.0), None);

        assert_eq!(message_at(&element, Point::new(10.0, 3.0)), None);
    }
}
