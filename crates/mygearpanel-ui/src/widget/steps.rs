//! Rising bars for picking one of a few levels, e.g. how fast something moves.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, TextMeasure};
use crate::element::{Adjust, Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Range, Telling, whole};
use crate::theme::Theme;
use crate::widget::slider::thumb_color;

/// Width of a bar and the gap to the next one, in DIPs.
const BAR: f32 = 14.0;
const GAP: f32 = 6.0;

/// Height of the first bar as a part of the last one.
const FIRST: f32 = 0.35;

/// Height of the last bar as a part of a control.
const LAST: f32 = 0.75;

/// Bars that rise from left to right; those up to the chosen one are filled, and
/// none while [no bar is chosen](Steps::chosen).
///
/// For a few levels without a number that means something to the user; one with
/// a unit belongs on a [`Slider`](crate::widget::Slider). Clicking or dragging
/// picks the bar under the mouse, the arrow keys move by one bar, Home and End
/// jump to the ends. The bars follow the mouse while dragging, but the message is
/// sent once, when the button is released. A held key moves one bar only, as for a
/// value whose every change costs the device something. A click on the chosen bar
/// sends it again, as a click on a chosen button does; a key at the end sends
/// nothing. Disabled steps ([`Steps::enabled`]) are muted and send nothing.
pub struct Steps<Msg> {
    face: Face,
    on_change: Rc<dyn Fn(usize) -> Msg>,
}

impl<Msg> Steps<Msg> {
    /// Creates `count` bars (at least one) with the one at `position` chosen,
    /// counted from 0. A `position` past the end is the last bar. `on_change`
    /// makes the message for the picked position.
    pub fn new(position: usize, count: usize, on_change: impl Fn(usize) -> Msg + 'static) -> Self {
        let count = count.max(1);
        Self {
            face: Face {
                position: position.min(count - 1),
                chosen: true,
                count,
                enabled: true,
            },
            on_change: Rc::new(on_change),
        }
    }

    /// Returns the steps with a chosen bar (the default) or without one, for a
    /// level that is not known: no bar is filled, and the first click or arrow key
    /// picks one. An arrow or page key picks the first bar, End the last one.
    #[must_use]
    pub const fn chosen(mut self, chosen: bool) -> Self {
        self.face.chosen = chosen;
        self
    }

    /// Returns the steps enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.face.enabled = enabled;
        self
    }
}

impl<Msg: 'static> From<Steps<Msg>> for Element<Msg> {
    fn from(steps: Steps<Msg>) -> Self {
        let Steps { face, on_change } = steps;
        let element = Self::leaf(face).key("steps");
        if !face.enabled {
            return element;
        }
        let set = Rc::clone(&on_change);
        element
            .on_number(move |number| {
                let most = i32::try_from(face.count).unwrap_or(i32::MAX);
                // The first level is 1.
                let new = usize::try_from(whole(number, 1, most) - 1).unwrap_or_default();
                (!face.chosen || new != face.position).then(|| set(new))
            })
            .on_adjust(move |adjust| {
                let new = face.adjusted(adjust);
                let is_picked = matches!(adjust, Adjust::To(_));
                (is_picked || !face.chosen || new != face.position).then(|| on_change(new))
            })
            .once_per_press()
    }
}

/// What [`Steps`] look like.
#[derive(Debug, Clone, Copy)]
struct Face {
    position: usize,
    /// Whether the bar at `position` is chosen; otherwise none is.
    chosen: bool,
    count: usize,
    enabled: bool,
}

impl Face {
    /// Returns the position after `adjust`.
    fn adjusted(self, adjust: Adjust) -> usize {
        let last = self.count - 1;
        match adjust {
            Adjust::To(fraction) => self.at_fraction(fraction),
            Adjust::Step(_) | Adjust::Page(_) if !self.chosen => 0,
            Adjust::Step(steps) | Adjust::Page(steps) => {
                let steps = isize::try_from(steps).unwrap_or(0);
                self.position.saturating_add_signed(steps).min(last)
            }
            Adjust::First => 0,
            Adjust::Last => last,
        }
    }

    /// Returns the bar at `fraction` of the way along all of them. The gap after
    /// a bar belongs to it.
    fn at_fraction(self, fraction: f32) -> usize {
        let at = fraction * self.width();
        let passed = (1..self.count).take_while(|&bar| at >= left_of(bar));
        passed.count()
    }

    fn width(self) -> f32 {
        left_of(self.count) - GAP
    }
}

impl Draw for Face {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(self.width(), theme.metrics.control_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let shown = state
            .drag
            .map(|fraction| self.at_fraction(fraction))
            .or(self.chosen.then_some(self.position));
        // Disabled steps have no track beside them, so they stay clearer than a slider.
        let fill = if self.enabled {
            thumb_color(self.enabled, colors, state)
        } else {
            colors.text_muted
        };
        let highest = theme.metrics.control_height * LAST;
        let bottom = rect.y + rect.height.midpoint(highest);
        for bar in 0..self.count {
            let height = highest * (FIRST + (1.0 - FIRST) * part_of(bar, self.count - 1));
            let place = Rect::new(rect.x + left_of(bar), bottom - height, BAR, height);
            let is_filled = shown.is_some_and(|shown| bar <= shown);
            let color = if is_filled {
                fill
            } else if self.chosen || self.enabled {
                colors.track
            } else {
                // No filled bar tells disabled steps apart, so all of them fade.
                colors.surface.mix(colors.track, 0.5)
            };
            canvas.fill_rect(place, theme.radii.small, Fill::Solid(color));
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        // A level that is not known has no number.
        let level = |position: usize| f64::from(u32::try_from(position + 1).unwrap_or(u32::MAX));
        let range = self.chosen.then(|| Range {
            value: level(self.position),
            min: 1.0,
            max: level(self.count - 1),
            step: 1.0,
        });
        Telling {
            value: range.map_or_else(String::new, |range| range.value.to_string()),
            range,
            enabled: self.enabled,
            ..Telling::new(Kind::Slider)
        }
    }

    fn track(&self, rect: Rect, _theme: &Theme) -> Rect {
        Rect::new(rect.x, rect.y, self.width(), rect.height)
    }
}

/// Returns where `bar` starts.
fn left_of(bar: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a few bars")]
    let bar = bar as f32;
    bar * (BAR + GAP)
}

/// Returns how far `bar` is on the way to the `last` one, from 0.0 to 1.0.
fn part_of(bar: usize, last: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a few bars")]
    let part = bar as f32 / last.max(1) as f32;
    part
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::theme::Color;
    use crate::widget::test_support::{adjust_at, adjust_by, measure, render};

    const SIZE: Size = Size::new(300.0, 32.0);

    fn steps(position: usize) -> Steps<usize> {
        Steps::new(position, 5, |position| position)
    }

    /// Returns the painted bars with their colors.
    fn bars(steps: Steps<usize>) -> Vec<(Rect, Color)> {
        let (_, canvas) = render(steps, SIZE, None);
        let rects = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } => Some(*rect),
            _ => None,
        });
        rects.zip(canvas.fill_colors()).collect()
    }

    #[test]
    fn steps_rise_and_are_filled_up_to_the_chosen_one() {
        let colors = Theme::dark().colors;

        let bars = bars(steps(2));

        let shown: Vec<_> = bars.iter().map(|&(_, color)| color).collect();
        let (on, off) = (colors.accent, colors.track);
        assert_eq!(shown, [on, on, on, off, off]);
        for pair in bars.windows(2) {
            assert!(pair[0].0.height < pair[1].0.height, "{pair:?}");
            assert!(pair[0].0.right() < pair[1].0.x, "{pair:?}");
            assert!((pair[0].0.bottom() - pair[1].0.bottom()).abs() < 0.01);
        }
    }

    #[test]
    fn steps_click_picks_the_bar_under_the_mouse() {
        let (element, _) = render(steps(2), SIZE, None);

        for (bar, (rect, _)) in bars(steps(2)).into_iter().enumerate() {
            for x in [rect.x + 0.5, rect.right() - 0.5] {
                let picked = adjust_at(&element, Point::new(x, 2.0));

                assert_eq!(picked, Some(bar), "bar {bar} at {x}");
            }
        }
    }

    #[test]
    fn steps_keys_move_one_bar_and_stop_at_the_ends() {
        let by = |position, adjust| {
            let (element, _) = render(steps(position), SIZE, None);
            adjust_by(&element, adjust)
        };

        assert_eq!(by(2, Adjust::Step(1)), Some(3));
        assert_eq!(by(2, Adjust::Page(-1)), Some(1));
        assert_eq!(by(2, Adjust::First), Some(0));
        assert_eq!(by(2, Adjust::Last), Some(4));
        assert_eq!(by(0, Adjust::Step(-1)), None);
        assert_eq!(by(4, Adjust::Step(1)), None);
    }

    #[test]
    fn steps_move_once_while_a_key_is_held() {
        let element: Element<usize> = steps(2).into();

        assert!(element.is_once_per_press());
    }

    #[test]
    fn steps_disabled_are_muted_and_send_nothing() {
        let colors = Theme::dark().colors;
        let disabled = || steps(1).enabled(false);

        let (element, _) = render(disabled(), SIZE, None);

        assert_eq!(adjust_by(&element, Adjust::Step(1)), None);
        let shown: Vec<_> = bars(disabled()).iter().map(|&(_, color)| color).collect();
        assert_eq!(
            shown[..3],
            [colors.text_muted, colors.text_muted, colors.track]
        );
    }

    #[test]
    fn steps_past_the_end_are_the_last_bar_and_never_none() {
        let one = Steps::new(9, 0, |position: usize| position);

        assert_eq!(bars(steps(9)), bars(steps(4)));
        assert!((measure(&one.into()).width - BAR).abs() < 0.01);
    }

    #[test]
    fn steps_without_a_chosen_bar_fill_none() {
        let colors = Theme::dark().colors;

        let shown: Vec<_> = bars(steps(2).chosen(false))
            .iter()
            .map(|&(_, color)| color)
            .collect();

        assert_eq!(shown, [colors.track; 5]);
    }

    #[test]
    fn steps_without_a_chosen_bar_take_one_with_the_first_key_or_click() {
        let (element, _) = render(steps(2).chosen(false), SIZE, None);

        assert_eq!(adjust_by(&element, Adjust::Step(1)), Some(0));
        assert_eq!(adjust_by(&element, Adjust::Step(-1)), Some(0));
        assert_eq!(adjust_by(&element, Adjust::Page(1)), Some(0));
        assert_eq!(adjust_by(&element, Adjust::First), Some(0));
        assert_eq!(adjust_by(&element, Adjust::Last), Some(4));
        let third = bars(steps(2))[2].0.center();
        assert_eq!(adjust_at(&element, third), Some(2));
    }

    #[test]
    fn steps_with_a_chosen_bar_are_as_before() {
        assert_eq!(bars(steps(2).chosen(true)), bars(steps(2)));
    }

    #[test]
    fn steps_disabled_without_a_chosen_bar_are_muted() {
        let colors = Theme::dark().colors;

        let shown: Vec<_> = bars(steps(2).chosen(false).enabled(false))
            .iter()
            .map(|&(_, color)| color)
            .collect();

        assert_eq!(shown, [colors.surface.mix(colors.track, 0.5); 5]);
    }
}
