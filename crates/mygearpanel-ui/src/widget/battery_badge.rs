//! A small rounded badge showing one device's battery level.

use crate::canvas::{Canvas, Fill, LinearGradient, TextAlign, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Point, Rect, Size};
use crate::tell::Telling;
use crate::theme::{Color, Glyph, TextRole, Theme};

/// Battery level in percent at or below which a discharging battery is low,
/// unless the user chose another one (see [`BatteryBadge::low_at`]).
pub const LOW_BATTERY_PERCENT: u8 = 20;

/// Size of a [`BatteryBadge`] in DIPs; fixed, wide enough for "100%".
pub const BATTERY_BADGE_SIZE: Size = Size {
    width: 72.0,
    height: 32.0,
};

/// Space between the badge's edge and the device glyph.
const PADDING: f32 = 6.0;
/// Space between the device glyph and the bolt.
const BOLT_GAP: f32 = 1.0;
/// Width of the bolt shown while charging.
const BOLT_WIDTH: f32 = 10.0;
/// Where the right-aligned percent text starts.
const TEXT_LEFT: f32 = 33.0;
/// Space between the percent text and the badge's right edge.
const TEXT_RIGHT: f32 = 3.0;
/// Opacity of the fill, low enough to read the glyph and the text on it.
const LEVEL_ALPHA: u8 = 0x60;
/// Width over which a fill fades out, so its end is smooth and not jagged.
const FADE: f32 = 0.5;

/// A rounded badge that fills up like a battery, with a device glyph and the
/// level as text, e.g. "88%".
///
/// The fill is in the color of the taskbar level, in the danger color (like the percent)
/// when the battery is low, and in the success color while charging, when a
/// bolt also precedes the percent. A device that is not connected has no fill
/// and no bolt, and its glyph and last percent are muted, never red. It always
/// has the size [`BATTERY_BADGE_SIZE`], so a row of badges does not jump around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryBadge {
    glyph: Glyph,
    percent: u8,
    charging: bool,
    connected: bool,
    low_at: u8,
}

impl BatteryBadge {
    /// Creates a badge for a device shown as `glyph` with `percent` charge
    /// (at most 100).
    #[must_use]
    pub const fn new(glyph: Glyph, percent: u8, charging: bool) -> Self {
        Self {
            glyph,
            percent: if percent > 100 { 100 } else { percent },
            charging,
            connected: true,
            low_at: LOW_BATTERY_PERCENT,
        }
    }

    /// Returns the badge of a battery that is low from `percent` down.
    #[must_use]
    pub const fn low_at(self, percent: u8) -> Self {
        Self {
            low_at: percent,
            ..self
        }
    }

    /// Creates a badge for a device that is not connected, shown as `glyph`
    /// with its last known percent (at most 100).
    #[must_use]
    pub const fn not_connected(glyph: Glyph, percent: u8) -> Self {
        Self {
            connected: false,
            ..Self::new(glyph, percent, false)
        }
    }

    /// Returns the color of the fill in `theme`.
    const fn level_color(self, theme: &Theme) -> Color {
        if self.charging {
            theme.colors.success
        } else if is_low(self.percent, self.charging, self.low_at) {
            theme.colors.danger
        } else {
            theme.colors.taskbar_level
        }
    }
}

impl Draw for BatteryBadge {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, _theme: &Theme) -> Size {
        BATTERY_BADGE_SIZE
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let colors = &theme.colors;
        let radius = theme.radii.large;
        canvas.fill_rect(rect, radius, Fill::Solid(colors.surface));

        if self.connected {
            let level = rect.x + rect.width * f32::from(self.percent) / 100.0;
            let tint = self.level_color(theme).with_alpha(LEVEL_ALPHA);
            fill_until(canvas, rect, radius, level, tint);
        }
        let content = if self.connected {
            colors.text
        } else {
            colors.text_muted
        };

        let icon_size = theme.metrics.icon_size;
        let (device_icon, after_icon) = rect.inset(PADDING, 0.0).split_left(icon_size);
        canvas.icon(self.glyph, device_icon, icon_size, content);

        if self.charging {
            let (_, after) = after_icon.split_left(BOLT_GAP);
            let (bolt, _) = after.split_left(BOLT_WIDTH);
            canvas.icon(Glyph::CHARGING, bolt, BOLT_WIDTH, colors.text);
        }

        let mut style = theme.text_style(TextRole::Body).aligned(TextAlign::End);
        style.color = content;
        if self.connected && is_low(self.percent, self.charging, self.low_at) {
            style.color = colors.danger;
        }
        let text = Rect::new(
            rect.x + TEXT_LEFT,
            rect.y,
            rect.width - TEXT_LEFT - TEXT_RIGHT,
            rect.height,
        );
        canvas.text(&format!("{}%", self.percent), text, &style);
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::text(format!("{}%", self.percent))
    }
}

impl<Msg> From<BatteryBadge> for Element<Msg> {
    fn from(badge: BatteryBadge) -> Self {
        Self::leaf(badge)
    }
}

/// Returns whether a battery at `percent` is low: at or below `low_at` and not
/// charging.
#[must_use]
pub const fn is_low(percent: u8, charging: bool, low_at: u8) -> bool {
    percent <= low_at && !charging
}

/// Fills the badge `rect` with `color` from its left edge to `end`.
///
/// It paints the whole rounded shape with a gradient that ends at `end`, so
/// the corners stay round at every level.
fn fill_until(canvas: &mut dyn Canvas, rect: Rect, radius: f32, end: f32, color: Color) {
    if end <= rect.x {
        return;
    }
    if end >= rect.right() {
        canvas.fill_rect(rect, radius, Fill::Solid(color));
        return;
    }
    let gradient = LinearGradient {
        start: Point::new(end - FADE, rect.y),
        end: Point::new(end, rect.y),
        from: color,
        to: color.with_alpha(0),
    };
    canvas.fill_rect(rect, radius, Fill::Gradient(gradient));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::widget::test_support::{measure, message_at, render};

    /// The highest level that the app lets the user choose as low.
    const HIGHEST_LOW: u8 = 30;

    /// Returns where the level fill ends and its color.
    fn level_fill(percent: u8, charging: bool) -> Option<(f32, Color)> {
        let (_, canvas) = render::<u8>(
            BatteryBadge::new(Glyph::MOUSE, percent, charging),
            BATTERY_BADGE_SIZE,
            None,
        );
        // The first rectangle is the background.
        canvas.calls().iter().skip(1).find_map(|call| match call {
            DrawCall::FillRect {
                fill: Fill::Gradient(gradient),
                ..
            } => Some((gradient.end.x, gradient.from)),
            DrawCall::FillRect {
                fill: Fill::Solid(color),
                rect,
                ..
            } => Some((rect.right(), *color)),
            _ => None,
        })
    }

    fn text_color(calls: &[DrawCall]) -> Option<Color> {
        calls.iter().find_map(|call| match call {
            DrawCall::Text { style, .. } => Some(style.color),
            _ => None,
        })
    }

    #[test]
    fn battery_badge_measures_fixed_size_for_any_percent() {
        let low: Element<u8> = BatteryBadge::new(Glyph::MOUSE, 5, false).into();
        let full: Element<u8> = BatteryBadge::new(Glyph::MOUSE, 100, true).into();

        assert_eq!(measure(&low), BATTERY_BADGE_SIZE);
        assert_eq!(measure(&full), BATTERY_BADGE_SIZE);
    }

    #[test]
    fn battery_badge_shows_percent_text() {
        let (_, canvas) = render::<u8>(
            BatteryBadge::new(Glyph::MOUSE, 88, false),
            BATTERY_BADGE_SIZE,
            None,
        );

        assert_eq!(canvas.texts(), vec!["88%"]);
    }

    #[test]
    fn battery_badge_paints_rounded_background_and_device_glyph() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            BatteryBadge::new(Glyph::HEADSET, 50, false),
            BATTERY_BADGE_SIZE,
            None,
        );

        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface]);
        let Some(DrawCall::FillRect { radius, .. }) = canvas.calls().first() else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        assert_eq!(*radius, theme.radii.large);
        assert!(
            canvas.calls().iter().any(
                |call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::HEADSET)
            )
        );
    }

    #[test]
    fn battery_badge_normal_uses_text_color() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            BatteryBadge::new(Glyph::MOUSE, 21, false),
            BATTERY_BADGE_SIZE,
            None,
        );

        assert_eq!(text_color(canvas.calls()), Some(theme.colors.text));
    }

    #[test]
    fn battery_badge_low_uses_danger_color() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            BatteryBadge::new(Glyph::MOUSE, 20, false),
            BATTERY_BADGE_SIZE,
            None,
        );

        assert_eq!(text_color(canvas.calls()), Some(theme.colors.danger));
    }

    #[test]
    fn battery_badge_charging_is_never_low_and_draws_bolt() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            BatteryBadge::new(Glyph::MOUSE, 10, true),
            BATTERY_BADGE_SIZE,
            None,
        );

        assert_eq!(text_color(canvas.calls()), Some(theme.colors.text));
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon { glyph, color, .. }
                if *glyph == Glyph::CHARGING && *color == theme.colors.text
        )));
    }

    #[test]
    fn battery_badge_bolt_ends_before_widest_text_starts() {
        let theme = Theme::dark();
        let style = theme.text_style(TextRole::Body);
        let (_, mut canvas) = render::<u8>(
            BatteryBadge::new(Glyph::MOUSE, 100, true),
            BATTERY_BADGE_SIZE,
            None,
        );

        let bolt = canvas.calls().iter().find_map(|call| match call {
            DrawCall::Icon { glyph, rect, .. } if *glyph == Glyph::CHARGING => Some(*rect),
            _ => None,
        });
        let text = canvas.calls().iter().find_map(|call| match call {
            DrawCall::Text { rect, .. } => Some(*rect),
            _ => None,
        });
        let (Some(bolt), Some(text)) = (bolt, text) else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        // Text is right-aligned, so it starts at the right edge minus its width.
        let width = canvas.measure_text("100%", &style, f32::MAX).width;
        assert!(bolt.right() <= text.right() - width, "{bolt:?} {text:?}");
        assert!(width <= text.width);
    }

    #[test]
    fn battery_badge_discharging_draws_no_bolt() {
        let (_, canvas) = render::<u8>(
            BatteryBadge::new(Glyph::MOUSE, 10, false),
            BATTERY_BADGE_SIZE,
            None,
        );

        assert!(
            !canvas.calls().iter().any(
                |call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::CHARGING)
            )
        );
    }

    #[test]
    fn battery_badge_fill_ends_at_the_level() {
        assert_eq!(level_fill(50, false).map(|fill| fill.0), Some(36.0));
        assert_eq!(level_fill(100, false).map(|fill| fill.0), Some(72.0));
        assert_eq!(level_fill(200, false).map(|fill| fill.0), Some(72.0));
        assert!(level_fill(0, false).is_none());
    }

    #[test]
    fn battery_badge_fill_color_follows_the_state() {
        let colors = Theme::dark().colors;
        let color = |percent, charging| level_fill(percent, charging).map(|fill| fill.1);

        assert_eq!(
            color(21, false),
            Some(colors.taskbar_level.with_alpha(LEVEL_ALPHA))
        );
        assert_eq!(
            color(20, false),
            Some(colors.danger.with_alpha(LEVEL_ALPHA))
        );
        assert_eq!(
            color(20, true),
            Some(colors.success.with_alpha(LEVEL_ALPHA))
        );
    }

    /// The glyph and the text of a high level lie on the fill.
    #[test]
    fn battery_badge_can_be_read_on_every_fill() {
        let colors = Theme::dark().colors;
        for (percent, charging) in [(80, false), (80, true), (20, true), (20, false)] {
            let (_, fill) = level_fill(percent, charging).unwrap();
            let share = f32::from(fill.a) / 255.0;
            let face = colors.surface.mix(fill.with_alpha(255), share);

            let ratio = colors.text.contrast(face);

            assert!(ratio >= 4.5, "{ratio:.2} at {percent}, {charging}");
        }
    }

    /// Its percent is red, which is hard to read on a red fill.
    #[test]
    fn battery_badge_fill_of_a_low_battery_ends_before_the_percent() {
        for low in 1..=HIGHEST_LOW {
            let badge = BatteryBadge::new(Glyph::MOUSE, low, false).low_at(low);
            let (_, canvas) = render::<u8>(badge, BATTERY_BADGE_SIZE, None);
            let end = canvas.calls().iter().find_map(|call| match call {
                DrawCall::FillRect {
                    fill: Fill::Gradient(gradient),
                    ..
                } => Some(gradient.end.x),
                _ => None,
            });
            let text = canvas.calls().iter().find_map(|call| match call {
                DrawCall::Text { rect, .. } => Some(rect.x),
                _ => None,
            });

            assert!(end.unwrap() < text.unwrap(), "{low}: {end:?} {text:?}");
        }
    }

    #[test]
    fn battery_badge_not_connected_is_muted_without_fill() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            // Low, which must not show in red here.
            BatteryBadge::not_connected(Glyph::MOUSE, 10),
            BATTERY_BADGE_SIZE,
            None,
        );

        assert_eq!(canvas.texts(), vec!["10%"]);
        assert_eq!(text_color(canvas.calls()), Some(theme.colors.text_muted));
        let fills = canvas
            .calls()
            .iter()
            .filter(|call| matches!(call, DrawCall::FillRect { .. }))
            .count();
        assert_eq!(fills, 1, "only the background: {:?}", canvas.calls());
        let icons: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Icon { glyph, color, .. } => Some((*glyph, *color)),
                _ => None,
            })
            .collect();
        assert_eq!(icons, vec![(Glyph::MOUSE, theme.colors.text_muted)]);
    }

    #[test]
    fn battery_badge_shows_at_most_100_percent() {
        let badge = BatteryBadge::new(Glyph::MOUSE, 200, false);

        let (_, canvas) = render::<u8>(badge, BATTERY_BADGE_SIZE, None);

        assert_eq!(canvas.texts(), vec!["100%"]);
    }

    #[test]
    fn battery_badge_is_not_clickable() {
        let badge = BatteryBadge::new(Glyph::MOUSE, 50, false);

        let (element, _) = render::<u8>(badge, BATTERY_BADGE_SIZE, None);

        assert_eq!(message_at(&element, Point::new(10.0, 10.0)), None);
    }

    #[test]
    fn is_low_threshold() {
        assert!(is_low(20, false, 20));
        assert!(!is_low(21, false, 20));
        assert!(is_low(21, false, 30));
        assert!(!is_low(5, true, 20));
    }

    #[test]
    fn battery_badge_is_red_from_the_chosen_level_down() {
        let theme = Theme::dark();
        let color_at = |percent| {
            let badge = BatteryBadge::new(Glyph::MOUSE, percent, false).low_at(10);
            let (_, canvas) = render::<u8>(badge, BATTERY_BADGE_SIZE, None);
            text_color(canvas.calls())
        };

        assert_eq!(color_at(11), Some(theme.colors.text));
        assert_eq!(color_at(10), Some(theme.colors.danger));
    }
}
