//! [`KeyColors`]: the colors of single keys that a keyboard stores.

use std::collections::BTreeMap;

use crate::{PartId, RgbColor};

/// Colors of single parts of a keyboard: all that it stores, or only those to
/// change. Black is a dark part; one that is missing is not known or not changed.
///
/// They live in the keyboard and are not a [`Setting`](crate::Setting): the app
/// never saves them or sends them on its own.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::{KeyColors, PartId, RgbColor};
///
/// let red = RgbColor::new(255, 0, 0);
/// let colors = KeyColors::from_iter([(PartId(4), red)]);
///
/// assert_eq!(colors.color(PartId(4)), Some(red));
/// assert_eq!(colors.color(PartId(5)), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyColors(BTreeMap<PartId, RgbColor>);

impl KeyColors {
    /// Returns the color of `part`, or `None` if it is not among them.
    #[must_use]
    pub fn color(&self, part: PartId) -> Option<RgbColor> {
        self.0.get(&part).copied()
    }

    /// Returns every part with its color, in the order of the part numbers.
    pub fn iter(&self) -> impl Iterator<Item = (PartId, RgbColor)> {
        self.0.iter().map(|(&part, &color)| (part, color))
    }

    /// Takes over every color of `newer` and keeps those of the other parts.
    pub fn merge(&mut self, newer: Self) {
        self.0.extend(newer.0);
    }
}

impl FromIterator<(PartId, RgbColor)> for KeyColors {
    /// Collects the colors; of two for the same part the later one counts.
    fn from_iter<I: IntoIterator<Item = (PartId, RgbColor)>>(colors: I) -> Self {
        Self(colors.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: RgbColor = RgbColor::new(0xFF, 0, 0);
    const BLUE: RgbColor = RgbColor::new(0, 0, 0xFF);

    #[test]
    fn key_colors_name_only_the_parts_they_were_built_from() {
        let colors = KeyColors::from_iter([(PartId(9), BLUE), (PartId(4), RED)]);

        assert_eq!(colors.color(PartId(4)), Some(RED));
        assert_eq!(colors.color(PartId(5)), None);
        assert!(colors.iter().eq([(PartId(4), RED), (PartId(9), BLUE)]));
    }

    #[test]
    fn merge_replaces_the_parts_of_the_newer_ones_and_keeps_the_rest() {
        let mut colors = KeyColors::from_iter([(PartId(4), RED), (PartId(5), RED)]);

        colors.merge(KeyColors::from_iter([(PartId(5), BLUE), (PartId(6), BLUE)]));

        let expected = [(PartId(4), RED), (PartId(5), BLUE), (PartId(6), BLUE)];
        assert_eq!(colors, KeyColors::from_iter(expected));
    }
}
