//! A circular progress ring around an icon or a short text.

use crate::canvas::{Canvas, Stroke, TextAlign, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Glyph, TextRole, Theme};
use crate::widget::progress_bar::clamp_fraction;

/// What sits in the middle of a [`RingGauge`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum Center {
    Empty,
    Icon(Glyph),
    Text(String),
}

/// A ring filled clockwise from the top up to its value, e.g. a battery
/// level around a battery icon.
#[derive(Debug, Clone, PartialEq)]
pub struct RingGauge {
    value: f32,
    center: Center,
}

impl RingGauge {
    /// Creates a gauge filled to `value`, from 0.0 (empty) to 1.0 (full).
    ///
    /// Values outside that range are clamped; NaN counts as empty.
    #[must_use]
    pub fn new(value: f32) -> Self {
        Self {
            value: clamp_fraction(value),
            center: Center::Empty,
        }
    }

    /// Returns the gauge with `glyph` in the middle.
    #[must_use]
    pub fn icon(mut self, glyph: Glyph) -> Self {
        self.center = Center::Icon(glyph);
        self
    }

    /// Returns the gauge with `text` (a few characters, e.g. "85%") in the
    /// middle.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.center = Center::Text(text.into());
        self
    }
}

impl Draw for RingGauge {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let diameter = theme.metrics.ring_diameter;
        Size::new(diameter, diameter)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let metrics = &theme.metrics;
        let square = rect.centered_square(rect.width.min(rect.height));
        let center = square.center();
        // The stroke is centred on the circle; keep it inside the square.
        let radius = (square.width - metrics.ring_width) / 2.0;
        let track = Stroke::solid(theme.colors.track, metrics.ring_width);
        canvas.arc(center, radius, 0.0, 360.0, track);
        if self.value > 0.0 {
            let value = Stroke::solid(theme.colors.accent, metrics.ring_width).rounded();
            canvas.arc(center, radius, 0.0, 360.0 * self.value, value);
        }
        match &self.center {
            Center::Empty => {}
            Center::Icon(glyph) => {
                canvas.icon(*glyph, square, metrics.icon_size_large, theme.colors.text);
            }
            Center::Text(text) => {
                let style = theme
                    .text_style(TextRole::ControlSelected)
                    .aligned(TextAlign::Center);
                canvas.text(text, square, &style);
            }
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        let value = match &self.center {
            Center::Text(text) => text.clone(),
            Center::Empty | Center::Icon(_) => format!("{:.0}%", self.value * 100.0),
        };
        Telling {
            value,
            ..Telling::new(Kind::Picture)
        }
    }
}

impl<Msg> From<RingGauge> for Element<Msg> {
    fn from(gauge: RingGauge) -> Self {
        Self::leaf(gauge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn ring_gauge_paints_track_value_arc_and_icon() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            RingGauge::new(0.5).icon(Glyph::BATTERY),
            Size::new(64.0, 64.0),
            None,
        );

        let [
            DrawCall::Arc {
                sweep_degrees: track,
                ..
            },
            DrawCall::Arc {
                sweep_degrees: value,
                stroke,
                ..
            },
            DrawCall::Icon { glyph, .. },
        ] = canvas.calls()
        else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        assert_eq!((*track, *value), (360.0, 180.0));
        assert_eq!(stroke.color, theme.colors.accent);
        assert_eq!(*glyph, Glyph::BATTERY);
    }

    #[test]
    fn ring_gauge_with_text_draws_text_in_middle() {
        let (_, canvas) = render::<u8>(
            RingGauge::new(0.85).text("85%"),
            Size::new(64.0, 64.0),
            None,
        );

        assert_eq!(canvas.texts(), vec!["85%"]);
    }

    #[test]
    fn ring_gauge_measures_theme_diameter() {
        let gauge: Element<u8> = RingGauge::new(0.1).into();

        assert_eq!(measure(&gauge), Size::new(64.0, 64.0));
    }

    #[test]
    fn ring_gauge_is_not_clickable() {
        let (element, _) = render::<u8>(RingGauge::new(0.5), Size::new(64.0, 64.0), None);

        assert_eq!(message_at(&element, Point::new(32.0, 32.0)), None);
    }
}
