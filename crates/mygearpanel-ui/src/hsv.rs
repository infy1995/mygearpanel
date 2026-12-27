//! Colors as hue, saturation and value, the axes of a color picker.

use crate::Color;

/// A color as hue, saturation and value, always in range.
///
/// Several of them can give one color: at value 0 every hue is black. So a
/// picker keeps this and not only the [`Color`], or it would lose its place.
///
/// # Examples
///
/// ```
/// use mygearpanel_ui::{Color, Hsv};
///
/// let blue = Hsv::of(Color::from_hex(0x00_00FF));
/// assert_eq!((blue.hue(), blue.saturation(), blue.value()), (240, 100, 100));
/// // Black has no hue of its own, so the picker stays where it was.
/// assert_eq!(blue.keeping(Color::from_hex(0)).hue(), 240);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hsv {
    hue: u16,
    saturation: u8,
    value: u8,
}

impl Hsv {
    /// Creates a color from a hue in degrees (0 to 359) and a saturation and
    /// value in percent; a larger number counts as the largest one.
    #[must_use]
    pub fn new(hue: u16, saturation: u8, value: u8) -> Self {
        Self {
            hue: hue.min(359),
            saturation: saturation.min(100),
            value: value.min(100),
        }
    }

    /// Returns the rounded hue, saturation and value of `color`; its opacity
    /// is left out.
    #[must_use]
    pub fn of(color: Color) -> Self {
        let [r, g, b] = [color.r, color.g, color.b].map(i32::from);
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let percent = |part: i32, whole: i32| (part * 100 + whole / 2) / whole.max(1);
        // The hue in degrees, times `delta` so that it is divided only once.
        let turned = if max == r {
            (g - b) * 60
        } else if max == g {
            (b - r) * 60 + 120 * delta
        } else {
            (r - g) * 60 + 240 * delta
        };
        let hue = (turned.rem_euclid(360 * delta.max(1)) + delta / 2) / delta.max(1) % 360;
        Self::new(
            u16::try_from(hue).unwrap_or_default(),
            u8::try_from(percent(delta, max)).unwrap_or(u8::MAX),
            u8::try_from(percent(max, 255)).unwrap_or(u8::MAX),
        )
    }

    /// Returns the hue in degrees, 0 to 359.
    #[must_use]
    pub const fn hue(self) -> u16 {
        self.hue
    }

    /// Returns the saturation in percent.
    #[must_use]
    pub const fn saturation(self) -> u8 {
        self.saturation
    }

    /// Returns the value (brightness) in percent.
    #[must_use]
    pub const fn value(self) -> u8 {
        self.value
    }

    /// Returns the opaque color.
    #[must_use]
    pub fn color(self) -> Color {
        // How far the hue is into its sixth of the circle, in degrees.
        let into = u32::from(self.hue % 60);
        // A channel that lies `drop` sixtieths of the saturation below the value.
        let channel = |drop: u32| {
            let share = 6000 - u32::from(self.saturation) * drop;
            let channel = (u32::from(self.value) * share * 255 + 300_000) / 600_000;
            u8::try_from(channel).unwrap_or(u8::MAX)
        };
        let (high, low) = (channel(0), channel(60));
        let (falling, rising) = (channel(into), channel(60 - into));
        let (r, g, b) = match self.hue / 60 {
            0 => (high, rising, low),
            1 => (falling, high, low),
            2 => (low, high, rising),
            3 => (low, falling, high),
            4 => (rising, low, high),
            _ => (high, low, falling),
        };
        Color::rgba(r, g, b, 255)
    }

    /// Returns where a picker at `self` goes to show `color`.
    ///
    /// It stays when it already gives `color`. Black keeps the hue and the
    /// saturation and grey keeps the hue, because neither has its own.
    #[must_use]
    pub fn keeping(self, color: Color) -> Self {
        if self.color() == color.with_alpha(255) {
            return self;
        }
        let other = Self::of(color);
        match (other.value, other.saturation) {
            (0, _) => Self { value: 0, ..self },
            (_, 0) => Self {
                hue: self.hue,
                ..other
            },
            _ => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_and_secondary_colors_convert_both_ways() {
        for (rgb, hsv) in [
            (0xFF_0000, Hsv::new(0, 100, 100)),
            (0xFF_FF00, Hsv::new(60, 100, 100)),
            (0x00_FF00, Hsv::new(120, 100, 100)),
            (0x00_FFFF, Hsv::new(180, 100, 100)),
            (0x00_00FF, Hsv::new(240, 100, 100)),
            (0xFF_00FF, Hsv::new(300, 100, 100)),
            (0xFF_FFFF, Hsv::new(0, 0, 100)),
            (0x00_0000, Hsv::new(0, 0, 0)),
        ] {
            let color = Color::from_hex(rgb);
            assert_eq!(Hsv::of(color), hsv, "{rgb:06X}");
            assert_eq!(hsv.color(), color, "{rgb:06X}");
        }
    }

    #[test]
    fn hues_between_a_primary_and_a_secondary_color_convert_both_ways() {
        // The second and the last sixth of the circle.
        for (rgb, hsv) in [
            (0x80_FF00, Hsv::new(90, 100, 100)),
            (0xFF_0080, Hsv::new(330, 100, 100)),
        ] {
            let color = Color::from_hex(rgb);
            assert_eq!(Hsv::of(color), hsv, "{rgb:06X}");
            assert_eq!(hsv.color(), color, "{rgb:06X}");
        }
    }

    #[test]
    fn a_color_comes_back_nearly_unchanged() {
        for rgb in [
            0xFF_0000, 0xFF_6600, 0xFF_CC00, 0x00_CC44, 0x00_CCFF, 0x00_55FF, 0x99_33FF, 0xFF_FFFF,
            0x12_3456, 0x80_7F7E,
        ] {
            let color = Color::from_hex(rgb);
            let back = Hsv::of(color).color();
            for (before, after) in [(color.r, back.r), (color.g, back.g), (color.b, back.b)] {
                assert!(before.abs_diff(after) <= 3, "{rgb:06X} gives {back:?}");
            }
        }
    }

    #[test]
    fn a_hue_just_under_a_full_turn_is_zero() {
        assert_eq!(Hsv::of(Color::from_hex(0xFF_0001)).hue(), 0);
    }

    #[test]
    fn numbers_out_of_range_count_as_the_largest() {
        let hsv = Hsv::new(360, 101, 255);
        assert_eq!((hsv.hue(), hsv.saturation(), hsv.value()), (359, 100, 100));
    }

    #[test]
    fn black_keeps_the_hue_and_the_saturation() {
        let black = Color::from_hex(0);
        assert_eq!(Hsv::new(200, 60, 80).keeping(black), Hsv::new(200, 60, 0));
    }

    #[test]
    fn grey_keeps_the_hue() {
        let grey = Color::from_hex(0x80_8080);
        assert_eq!(Hsv::new(200, 60, 80).keeping(grey), Hsv::new(200, 0, 50));
    }

    #[test]
    fn only_a_color_that_counts_as_black_keeps_the_saturation() {
        let shown = Hsv::new(200, 60, 80);
        // Its value rounds to 0 percent, so it has no hue to go to.
        let nearly = Color::from_hex(0x00_0001);
        assert_eq!(shown.keeping(nearly), Hsv::new(200, 60, 0));
        // One step brighter has its own.
        let dark = Color::from_hex(0x00_0002);
        assert_eq!(shown.keeping(dark), Hsv::new(240, 100, 1));
    }

    #[test]
    fn only_a_color_that_counts_as_grey_keeps_the_hue() {
        let shown = Hsv::new(200, 60, 80);
        // Its saturation rounds to 0 percent.
        let nearly = Color::from_hex(0xFF_FFFE);
        assert_eq!(shown.keeping(nearly), Hsv::new(200, 0, 100));
        // The same step on a darker grey has its own hue.
        let tinted = Color::from_hex(0x80_7F7F);
        assert_eq!(shown.keeping(tinted), Hsv::new(0, 1, 50));
    }

    #[test]
    fn the_color_already_shown_changes_nothing() {
        // Its color converts back to another hue, so only staying keeps it.
        let hsv = Hsv::new(201, 3, 40);
        assert_ne!(Hsv::of(hsv.color()), hsv);
        assert_eq!(hsv.keeping(hsv.color()), hsv);
        assert_eq!(hsv.keeping(hsv.color().with_alpha(10)), hsv);
    }

    #[test]
    fn another_color_moves_the_picker() {
        let red = Color::from_hex(0xFF_0000);
        assert_eq!(Hsv::new(200, 60, 80).keeping(red), Hsv::of(red));
    }
}
