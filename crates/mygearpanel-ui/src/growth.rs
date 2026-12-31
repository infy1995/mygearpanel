//! How much larger the content is in a large window.

use crate::Size;

/// Returns how many times larger everything is in a window whose client area is
/// `client`, in DIPs of the screen: 1 up to a usual maximized window, more in two steps
/// after that.
///
/// The factor comes on top of the scale of the screen. A page is then laid out for `client`
/// divided by it. Always ask with the size before that division: with the one after it a
/// window just over a border would swing between two factors.
///
/// # Examples
///
/// ```
/// use mygearpanel_ui::{Size, growth};
///
/// assert_eq!(growth(Size::new(1100.0, 760.0)), 1.0);
/// assert!(growth(Size::new(2560.0, 1400.0)) > 1.0);
/// ```
#[must_use]
pub const fn growth(client: Size) -> f32 {
    if client.width >= 3200.0 && client.height >= 1800.0 {
        9.0 / 7.0
    } else if client.width >= 2200.0 && client.height >= 1200.0 {
        8.0 / 7.0
    } else {
        1.0
    }
}

/// Returns the DPI that content is laid out and painted with in a window whose client area
/// is `client`, in DIPs of the screen, on a screen with `dpi`: that grown by [`growth`], as
/// a whole number.
///
/// # Examples
///
/// ```
/// use mygearpanel_ui::{Size, growth::content_dpi};
///
/// assert_eq!(content_dpi(96, Size::new(2560.0, 1400.0)), 110);
/// ```
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a DPI and the growth are small positive numbers"
)]
pub const fn content_dpi(dpi: u32, client: Size) -> u32 {
    (dpi as f32 * growth(client)).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: f32 = 8.0 / 7.0;
    const LARGEST: f32 = 9.0 / 7.0;

    fn at(width: f32, height: f32) -> f32 {
        growth(Size::new(width, height))
    }

    #[test]
    fn growth_starts_at_its_borders() {
        assert_eq!(at(2199.0, 1199.0), 1.0);
        assert_eq!(at(2200.0, 1200.0), LARGE);
        assert_eq!(at(3199.0, 1799.0), LARGE);
        assert_eq!(at(3200.0, 1800.0), LARGEST);
        assert_eq!(at(9000.0, 5000.0), LARGEST);
    }

    #[test]
    fn growth_needs_width_and_height() {
        assert_eq!(at(5120.0, 1199.0), 1.0);
        assert_eq!(at(2199.0, 2880.0), 1.0);
        assert_eq!(at(5120.0, 1799.0), LARGE);
        assert_eq!(at(3199.0, 2880.0), LARGE);
    }

    #[test]
    fn growth_never_swings() {
        // A window that is made wider and higher, one DIP after another.
        let factors: Vec<f32> = (1000_u16..4000)
            .map(|width| at(f32::from(width), f32::from(width) * 0.6))
            .collect();

        assert!(factors.is_sorted(), "larger windows never get smaller text");
        let steps = factors.windows(2).filter(|pair| pair[0] < pair[1]).count();
        assert_eq!(steps, 2);
    }

    #[test]
    fn content_dpi_is_a_whole_number() {
        let large = Size::new(2560.0, 1400.0);
        let largest = Size::new(3840.0, 2100.0);

        assert_eq!(content_dpi(96, Size::new(1100.0, 760.0)), 96);
        assert_eq!(content_dpi(96, large), 110);
        assert_eq!(content_dpi(144, large), 165);
        assert_eq!(content_dpi(96, largest), 123);
    }
}
