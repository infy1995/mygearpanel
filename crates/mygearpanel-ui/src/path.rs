//! Closed shapes of straight lines and curves, in the units of a drawing.
//!
//! [`Canvas::path`](crate::Canvas::path) paints them, and [`contains`] tells whether the mouse
//! is on one.

use crate::geometry::Point;

/// Into how many straight lines a curve is cut to tell what lies inside.
const CHORDS: u8 = 16;

/// One step along the outline of a shape. Every shape begins with a [`Step::Move`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Closes the outline so far and begins another one here. What lies inside two of them is
    /// a hole.
    Move(f32, f32),
    /// A straight line to this point.
    Line(f32, f32),
    /// A cubic curve: the x and y of its two control points, then those of its end.
    Curve([f32; 6]),
}

impl Step {
    /// Returns the step where `placing` puts it, in DIPs.
    #[must_use]
    pub fn placed(self, placing: Placing) -> Self {
        let place = |x, y| {
            let point = placing.point(x, y);
            (point.x, point.y)
        };
        match self {
            Self::Move(x, y) => {
                let (x, y) = place(x, y);
                Self::Move(x, y)
            }
            Self::Line(x, y) => {
                let (x, y) = place(x, y);
                Self::Line(x, y)
            }
            Self::Curve([x1, y1, x2, y2, x, y]) => {
                let ((x1, y1), (x2, y2), (x, y)) = (place(x1, y1), place(x2, y2), place(x, y));
                Self::Curve([x1, y1, x2, y2, x, y])
            }
        }
    }
}

/// Where a drawing stands and how large it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placing {
    /// Where the point (0, 0) of the drawing lies.
    pub origin: Point,
    /// Length of one unit of the drawing, in DIPs.
    pub scale: f32,
    /// Whether left and right change places around x = 0 of the drawing.
    pub mirrored: bool,
}

impl Placing {
    /// Returns where the point (`x`, `y`) of the drawing lies.
    #[must_use]
    pub fn point(self, x: f32, y: f32) -> Point {
        let x = if self.mirrored { -x } else { x };
        Point::new(
            self.origin.x + x * self.scale,
            self.origin.y + y * self.scale,
        )
    }
}

/// Returns whether a shape can be painted: it begins with a [`Step::Move`].
#[must_use]
pub const fn is_shape(steps: &[Step]) -> bool {
    matches!(steps, [Step::Move(..), ..])
}

/// Returns whether `point` lies inside the shape of `steps` where `placing` puts it. What
/// two outlines share is a hole (the even-odd rule).
#[must_use]
pub fn contains(steps: &[Step], placing: Placing, point: Point) -> bool {
    if !is_shape(steps) || placing.scale <= 0.0 {
        return false;
    }
    // In the units of the drawing, so no step has to be placed.
    let x = (point.x - placing.origin.x) / placing.scale;
    let y = (point.y - placing.origin.y) / placing.scale;
    let point = Point::new(if placing.mirrored { -x } else { x }, y);
    let mut start = Point::default();
    let mut at = start;
    let mut is_inside = false;
    let mut cross = |from, to| is_inside ^= is_left_of(point, from, to);
    for step in steps {
        match *step {
            Step::Move(x, y) => {
                cross(at, start);
                start = Point::new(x, y);
                at = start;
            }
            Step::Line(x, y) => {
                let to = Point::new(x, y);
                cross(at, to);
                at = to;
            }
            Step::Curve(curve) => {
                let from = at;
                for chord in 1..=CHORDS {
                    let to = on_curve(from, curve, f32::from(chord) / f32::from(CHORDS));
                    cross(at, to);
                    at = to;
                }
            }
        }
    }
    cross(at, start);
    is_inside
}

/// Returns whether the line from `from` to `to` crosses the level of `point` right of it.
fn is_left_of(point: Point, from: Point, to: Point) -> bool {
    let share = (point.y - from.y) / (to.y - from.y);
    (from.y > point.y) != (to.y > point.y) && point.x < from.x + share * (to.x - from.x)
}

/// Returns the point at `share`, from 0.0 to 1.0, of the `curve` that begins at `from`.
fn on_curve(from: Point, [x1, y1, x2, y2, x, y]: [f32; 6], share: f32) -> Point {
    let rest = 1.0 - share;
    let at = |start: f32, one: f32, two: f32, end: f32| {
        rest * rest * rest * start
            + 3.0 * rest * rest * share * one
            + 3.0 * rest * share * share * two
            + share * share * share * end
    };
    Point::new(at(from.x, x1, x2, x), at(from.y, y1, y2, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Placing = Placing {
        origin: Point::new(0.0, 0.0),
        scale: 1.0,
        mirrored: false,
    };

    /// How far the control points of a quarter of a circle of radius 1 lie from its ends.
    const ROUND: f32 = 0.552_285;

    /// Returns a circle around (`x`, 0).
    fn circle(x: f32, radius: f32) -> Vec<Step> {
        let (r, k) = (radius, radius * ROUND);
        vec![
            Step::Move(x + r, 0.0),
            Step::Curve([x + r, k, x + k, r, x, r]),
            Step::Curve([x - k, r, x - r, k, x - r, 0.0]),
            Step::Curve([x - r, -k, x - k, -r, x, -r]),
            Step::Curve([x + k, -r, x + r, -k, x + r, 0.0]),
        ]
    }

    fn is_in(steps: &[Step], placing: Placing, (x, y): (f32, f32)) -> bool {
        contains(steps, placing, Point::new(x, y))
    }

    #[test]
    fn point_in_a_curved_shape_is_inside_and_one_in_its_corner_is_not() {
        let circle = circle(0.0, 10.0);

        for (x, y) in [(6.0, 6.0), (-6.0, 6.0), (-6.0, -6.0), (6.0, -6.0)] {
            assert!(is_in(&circle, HERE, (x, y)), "{x}, {y}");
        }
        for (x, y) in [(8.0, 8.0), (-8.0, 8.0), (-8.0, -8.0), (8.0, -8.0)] {
            assert!(!is_in(&circle, HERE, (x, y)), "{x}, {y}");
        }
    }

    #[test]
    fn mirrored_shape_contains_the_mirrored_point_only() {
        let circle = circle(20.0, 10.0);
        let mirrored = Placing {
            mirrored: true,
            ..HERE
        };

        let hits = |placing| [20.0, -20.0].map(|x| is_in(&circle, placing, (x, 3.0)));

        assert_eq!(hits(HERE), [true, false]);
        assert_eq!(hits(mirrored), [false, true]);
    }

    #[test]
    fn scaled_shape_moves_with_its_origin() {
        let circle = circle(0.0, 10.0);
        let placing = Placing {
            origin: Point::new(100.0, 50.0),
            scale: 3.0,
            mirrored: false,
        };

        assert!(is_in(&circle, placing, (128.0, 50.0)));
        assert!(!is_in(&circle, placing, (132.0, 50.0)));
        assert!(!is_in(&circle, placing, (0.0, 0.0)));
        assert_eq!(placing.point(-10.0, 5.0), Point::new(70.0, 65.0));
    }

    #[test]
    fn shape_with_a_hole_is_not_hit_in_the_hole() {
        let mut ring = circle(0.0, 10.0);
        ring.extend(circle(0.0, 5.0));

        assert!(is_in(&ring, HERE, (7.0, 0.5)));
        assert!(!is_in(&ring, HERE, (2.0, 0.5)));
    }

    #[test]
    fn open_outline_counts_as_closed() {
        let triangle = [
            Step::Move(0.0, 0.0),
            Step::Line(10.0, 0.0),
            Step::Line(0.0, 10.0),
        ];

        assert!(is_in(&triangle, HERE, (2.0, 5.0)));
        assert!(!is_in(&triangle, HERE, (-1.0, 5.0)));
    }

    #[test]
    fn steps_without_a_beginning_are_no_shape() {
        let line = [Step::Line(10.0, 0.0), Step::Line(0.0, 10.0)];

        for steps in [&[][..], &line[..]] {
            assert!(!is_shape(steps));
            assert!(!is_in(steps, HERE, (1.0, 1.0)));
        }
    }
}
