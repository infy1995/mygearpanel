//! The faces that several kinds of controls share, so they show their states alike.

use crate::canvas::{Canvas, Fill, Stroke};
use crate::element::{Draw, State};
use crate::geometry::Rect;
use crate::tell::{Kind, Telling};
use crate::theme::{Color, Theme};

/// A control that is only outlined while it rests: a secondary button, a field, a switch
/// that is off.
#[derive(Debug, Clone, Copy)]
pub(super) struct OutlinedFace {
    fill: Option<Color>,
    outline: Color,
}

impl OutlinedFace {
    /// Returns the face in `state`.
    pub(super) const fn new(enabled: bool, state: State, theme: &Theme) -> Self {
        let colors = &theme.colors;
        Self {
            fill: if enabled {
                touched_fill(state, theme)
            } else {
                None
            },
            outline: if enabled {
                colors.control_outline
            } else {
                colors.line
            },
        }
    }

    /// Returns the face with another `color` of its outline.
    pub(super) const fn outline(self, color: Color) -> Self {
        Self {
            outline: color,
            ..self
        }
    }

    /// Paints the face over `rect`.
    pub(super) fn paint(self, rect: Rect, radius: f32, canvas: &mut dyn Canvas, theme: &Theme) {
        if let Some(color) = self.fill {
            canvas.fill_rect(rect, radius, Fill::Solid(color));
        }
        let width = theme.metrics.border_width;
        paint_edge(rect, radius, Stroke::solid(self.outline, width), canvas);
    }
}

/// Returns the fill of a control that has none while it rests.
pub(super) const fn touched_fill(state: State, theme: &Theme) -> Option<Color> {
    if state.pressed {
        Some(theme.colors.control_pressed)
    } else if state.hovered {
        Some(theme.colors.control_hover)
    } else {
        None
    }
}

/// A control with a picture or a color on it. The chosen one stays dark and gets a ring
/// inside its edge, so what it shows looks like that of the others.
#[derive(Debug, Clone, Copy)]
pub(super) struct FramedFace {
    pub(super) selected: bool,
    pub(super) enabled: bool,
}

impl FramedFace {
    /// Returns what the control is filled with in `state`.
    pub(super) const fn fill(self, state: State, theme: &Theme) -> Color {
        let colors = &theme.colors;
        match (self.selected, state.pressed, state.hovered) {
            // Pressed, a control differs from how it rests, chosen or not.
            (true, true, _) | (false, false, false) => colors.control_pressed,
            (false, true, _) | (true, false, false) => colors.control,
            (_, false, true) => colors.control_hover,
        }
    }

    /// Returns the color of the texts and icons on the control.
    pub(super) const fn text_color(self, theme: &Theme) -> Color {
        if self.enabled {
            theme.colors.text
        } else {
            theme.colors.text_muted
        }
    }
}

impl Draw for FramedFace {
    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let radius = theme.radii.medium;
        canvas.fill_rect(rect, radius, Fill::Solid(self.fill(state, theme)));
        if self.selected {
            let color = if self.enabled {
                theme.colors.accent
            } else {
                theme.colors.text_muted
            };
            let ring = Stroke::solid(color, theme.metrics.focus_width);
            paint_edge(rect, radius, ring, canvas);
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            is_on: Some(self.selected),
            enabled: self.enabled,
            ..Telling::new(Kind::Choice)
        }
    }
}

/// Paints `stroke` just inside the edge of `rect`, whose corners have `radius`.
fn paint_edge(rect: Rect, radius: f32, stroke: Stroke, canvas: &mut dyn Canvas) {
    let half = stroke.width / 2.0;
    canvas.stroke_rect(rect.inset(half, half), radius - half, stroke);
}
