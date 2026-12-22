//! Points, sizes and rectangles in device independent pixels (DIPs).
//!
//! One DIP is 1/96 inch. Widgets only ever see DIPs; the platform backend
//! scales them to physical pixels for the monitor the window is on.

/// A position in DIPs, measured from the top left corner of the window.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// Distance from the left edge.
    pub x: f32,
    /// Distance from the top edge.
    pub y: f32,
}

impl Point {
    /// Creates a point.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// A width and height in DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    /// Horizontal extent.
    pub width: f32,
    /// Vertical extent.
    pub height: f32,
}

impl Size {
    /// The empty size.
    pub const ZERO: Self = Self::new(0.0, 0.0);

    /// Creates a size.
    #[must_use]
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// An axis-aligned rectangle in DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Horizontal extent.
    pub width: f32,
    /// Vertical extent.
    pub height: f32,
}

impl Rect {
    /// Creates a rectangle from its top left corner and size.
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Creates a rectangle of `size` with its top left corner at `origin`.
    #[must_use]
    pub const fn from_origin_size(origin: Point, size: Size) -> Self {
        Self::new(origin.x, origin.y, size.width, size.height)
    }

    /// Returns the top left corner.
    #[must_use]
    pub const fn origin(&self) -> Point {
        Point::new(self.x, self.y)
    }

    /// Returns the width and height.
    #[must_use]
    pub const fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }

    /// Returns the right edge.
    #[must_use]
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    /// Returns the bottom edge.
    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Returns the middle of the rectangle.
    #[must_use]
    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// Returns the rectangle shrunk by `dx` on the left and right and by `dy`
    /// at the top and bottom.
    ///
    /// The size never becomes negative: a rectangle smaller than the inset
    /// collapses to zero width or height around its middle.
    #[must_use]
    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        let width = (self.width - 2.0 * dx).max(0.0);
        let height = (self.height - 2.0 * dy).max(0.0);
        let center = self.center();
        Self::new(
            center.x - width / 2.0,
            center.y - height / 2.0,
            width,
            height,
        )
    }

    /// Returns a square of side `side` centred in this rectangle.
    #[must_use]
    pub fn centered_square(&self, side: f32) -> Self {
        let center = self.center();
        Self::new(center.x - side / 2.0, center.y - side / 2.0, side, side)
    }

    /// Splits the rectangle into a left part of width `width` (clamped to the
    /// rectangle) and the rest.
    #[must_use]
    pub fn split_left(&self, width: f32) -> (Self, Self) {
        let width = width.clamp(0.0, self.width);
        (
            Self::new(self.x, self.y, width, self.height),
            Self::new(self.x + width, self.y, self.width - width, self.height),
        )
    }

    /// Splits the rectangle into a top part of height `height` (clamped to
    /// the rectangle) and the rest.
    #[must_use]
    pub fn split_top(&self, height: f32) -> (Self, Self) {
        let height = height.clamp(0.0, self.height);
        (
            Self::new(self.x, self.y, self.width, height),
            Self::new(self.x, self.y + height, self.width, self.height - height),
        )
    }

    /// Returns the part shared with `other`, or `None` if there is none
    /// (rectangles that only touch share nothing).
    #[must_use]
    pub fn intersection(&self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = self.right().min(other.right()) - x;
        let height = self.bottom().min(other.bottom()) - y;
        (width > 0.0 && height > 0.0).then(|| Self::new(x, y, width, height))
    }

    /// Returns whether `point` lies inside the rectangle.
    ///
    /// The left and top edges are inside, the right and bottom edges are
    /// not, so two rectangles that touch never both contain a point.
    #[must_use]
    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.x && point.x < self.right() && point.y >= self.y && point.y < self.bottom()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_intersection_is_the_shared_part() {
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);

        let shared = rect.intersection(Rect::new(4.0, 6.0, 20.0, 20.0));
        let touching = rect.intersection(Rect::new(10.0, 0.0, 5.0, 5.0));

        assert_eq!(shared, Some(Rect::new(4.0, 6.0, 6.0, 4.0)));
        assert_eq!(touching, None);
    }

    #[test]
    fn rect_inset_shrinks_every_side() {
        let rect = Rect::new(10.0, 20.0, 100.0, 50.0);

        let inner = rect.inset(5.0, 10.0);

        assert_eq!(inner, Rect::new(15.0, 30.0, 90.0, 30.0));
    }

    #[test]
    fn rect_inset_larger_than_rect_collapses_to_center() {
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);

        let inner = rect.inset(8.0, 8.0);

        assert_eq!(inner, Rect::new(5.0, 5.0, 0.0, 0.0));
    }

    #[test]
    fn rect_split_left_divides_width() {
        let rect = Rect::new(0.0, 0.0, 100.0, 20.0);

        let (left, right) = rect.split_left(30.0);

        assert_eq!(left, Rect::new(0.0, 0.0, 30.0, 20.0));
        assert_eq!(right, Rect::new(30.0, 0.0, 70.0, 20.0));
    }

    #[test]
    fn rect_split_top_beyond_height_is_clamped() {
        let rect = Rect::new(0.0, 0.0, 10.0, 20.0);

        let (top, remainder) = rect.split_top(50.0);

        assert_eq!(top, rect);
        assert_eq!(remainder, Rect::new(0.0, 20.0, 10.0, 0.0));
    }

    #[test]
    fn rect_contains_left_top_edge_but_not_right_bottom_edge() {
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);

        assert!(rect.contains(Point::new(0.0, 0.0)));
        assert!(rect.contains(Point::new(9.9, 9.9)));
        assert!(!rect.contains(Point::new(10.0, 5.0)));
        assert!(!rect.contains(Point::new(5.0, 10.0)));
    }

    #[test]
    fn rect_centered_square_shares_center() {
        let rect = Rect::new(0.0, 0.0, 40.0, 20.0);

        let square = rect.centered_square(10.0);

        assert_eq!(square, Rect::new(15.0, 5.0, 10.0, 10.0));
    }
}
