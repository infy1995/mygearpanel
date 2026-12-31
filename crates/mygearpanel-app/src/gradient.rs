//! A blend of several colors over the keys of a keyboard: which color each key gets.
//!
//! A blend is only a way to choose colors. What a keyboard has afterwards are colors
//! of single keys, so everything that knows those (undo, profiles, the copy of the
//! settings) works with it. The one used last is kept in the preferences:
//!
//! ```text
//! across 0:#ff5e3a 50:#ff2a78 100:#6e28c8
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use mygearpanel_core::{KeyboardLayout, PartId, RgbColor};

use crate::effects::{WHOLE, blend, middle_of};

/// The fewest colors of a blend.
const MIN_COLORS: usize = 2;

/// The most colors of a blend.
const MAX_COLORS: usize = 5;

/// How far apart two colors are at least, in percent.
const GAP: u8 = 2;

/// Where a blend goes on the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GradientDirection {
    /// From left to right.
    #[default]
    Across,
    /// From top to bottom.
    Down,
    /// From the top left to the bottom right corner.
    Diagonal,
    /// From the middle to all sides.
    FromMiddle,
}

impl GradientDirection {
    /// Every direction in the order of the page.
    pub const ALL: [Self; 4] = [Self::Across, Self::Down, Self::Diagonal, Self::FromMiddle];

    /// Returns the name in `app.ini`.
    #[must_use]
    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Across => "across",
            Self::Down => "down",
            Self::Diagonal => "diagonal",
            Self::FromMiddle => "from_middle",
        }
    }

    /// Returns how far along the way a part with its middle at `(x, y)` is, on a
    /// keyboard or a part of it whose middle is `center`.
    fn way(self, (x, y): (f64, f64), center: (f64, f64)) -> f64 {
        match self {
            Self::Across => x,
            Self::Down => y,
            Self::Diagonal => x + y,
            Self::FromMiddle => (x - center.0).hypot(y - center.1),
        }
    }
}

impl FromStr for GradientDirection {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut all = Self::ALL.into_iter();
        all.find(|direction| direction.as_key() == text).ok_or(())
    }
}

/// Ready colors for a blend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientTheme {
    /// Orange, pink and violet.
    Sunset,
    /// Green, light blue and dark blue.
    Ocean,
    /// Three greens.
    Forest,
    /// Yellow, orange and dark red.
    Lava,
    /// Pink, violet and light blue.
    Neon,
}

impl GradientTheme {
    /// Every theme in the order of the page.
    pub const ALL: [Self; 5] = [
        Self::Sunset,
        Self::Ocean,
        Self::Forest,
        Self::Lava,
        Self::Neon,
    ];

    /// Returns the colors at the start, in the middle and at the end.
    const fn colors(self) -> [RgbColor; 3] {
        let [first, second, third] = match self {
            Self::Sunset => [(0xFF, 0x5E, 0x3A), (0xFF, 0x2A, 0x78), (0x6E, 0x28, 0xC8)],
            Self::Ocean => [(0x00, 0xFF, 0xC8), (0x00, 0x8C, 0xFF), (0x1E, 0x28, 0xC8)],
            Self::Forest => [(0xBE, 0xF0, 0x3C), (0x14, 0xB4, 0x50), (0x00, 0x5A, 0x50)],
            Self::Lava => [(0xFF, 0xDC, 0x3C), (0xFF, 0x5A, 0x00), (0xAA, 0x00, 0x14)],
            Self::Neon => [(0xFF, 0x00, 0xAA), (0x78, 0x3C, 0xFF), (0x00, 0xE6, 0xFF)],
        };
        [
            RgbColor::new(first.0, first.1, first.2),
            RgbColor::new(second.0, second.1, second.2),
            RgbColor::new(third.0, third.1, third.2),
        ]
    }

    /// Returns the theme as a blend that goes in `direction`.
    #[must_use]
    pub fn gradient(self, direction: GradientDirection) -> Gradient {
        Gradient {
            stops: [0, 50, 100].into_iter().zip(self.colors()).collect(),
            direction,
        }
    }
}

/// Two to five colors that pass softly into each other in a direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gradient {
    /// The place of each color in percent, from the start to the end.
    stops: Vec<(u8, RgbColor)>,
    direction: GradientDirection,
}

impl Default for Gradient {
    fn default() -> Self {
        GradientTheme::Sunset.gradient(GradientDirection::default())
    }
}

impl Gradient {
    /// Creates a blend of `stops`, each a place in percent with its color. Returns
    /// `None` unless they are two to five, from the start to the end and at least two
    /// percent apart.
    #[must_use]
    pub fn new(stops: Vec<(u8, RgbColor)>, direction: GradientDirection) -> Option<Self> {
        let count = (MIN_COLORS..=MAX_COLORS).contains(&stops.len());
        let apart = stops
            .windows(2)
            .all(|pair| pair[0].0.saturating_add(GAP) <= pair[1].0);
        let ends = stops.last().is_some_and(|&(at, _)| at <= 100);
        (count && apart && ends).then_some(Self { stops, direction })
    }

    /// Tells whether it is one of the themes, whatever its direction.
    #[must_use]
    pub fn is_theme(&self) -> bool {
        let mut all = GradientTheme::ALL.into_iter();
        all.any(|theme| theme.gradient(self.direction) == *self)
    }

    /// Returns the colors with their places in percent.
    #[must_use]
    pub fn stops(&self) -> &[(u8, RgbColor)] {
        &self.stops
    }

    /// Returns where it goes.
    #[must_use]
    pub const fn direction(&self) -> GradientDirection {
        self.direction
    }

    /// Returns the color at `percent` of the way.
    fn color_at(&self, percent: f64) -> RgbColor {
        let mut pairs = self.stops.windows(2);
        let pair = pairs.find(|pair| percent < f64::from(pair[1].0));
        match pair {
            Some(&[(from, first), (to, second)]) => {
                let part = (percent - f64::from(from)) / f64::from(to - from);
                blend(first, second, share(part))
            }
            _ => self
                .stops
                .last()
                .map_or(RgbColor::new(0, 0, 0), |&(_, color)| color),
        }
    }

    /// Returns `count` colors from the start to the end, for a small picture.
    #[must_use]
    pub fn sample(&self, count: u8) -> Vec<RgbColor> {
        let last = f64::from(count.saturating_sub(1).max(1));
        let at = |index| f64::from(index) * 100.0 / last;
        (0..count).map(|index| self.color_at(at(index))).collect()
    }

    /// Returns the color of each part of `picked` on a keyboard with `layout`, or of
    /// every part if none is picked. The first and the last color are always there,
    /// unless all these parts are equally far along the way.
    #[must_use]
    pub fn colors(
        &self,
        layout: &KeyboardLayout,
        picked: &BTreeSet<PartId>,
    ) -> BTreeMap<PartId, RgbColor> {
        let parts = layout.parts();
        let parts = parts.filter(|part| picked.is_empty() || picked.contains(&part.id));
        let middles: Vec<_> = parts
            .map(|part| {
                let (x, y) = middle_of(part);
                (part.id, (f64::from(x), f64::from(y)))
            })
            .collect();
        self.over(&middles).into_iter().collect()
    }

    /// Returns the colors of a small keyboard with `rows` rows of `columns` keys, for a
    /// picture of the direction.
    #[must_use]
    pub fn picture(&self, columns: u8, rows: u8) -> Vec<Vec<RgbColor>> {
        // Like on a keyboard, where a letter key is 100 wide.
        let middle = |index: u8| f64::from(index) * 100.0;
        let keys = |row| (0..columns).map(move |column| (row, (middle(column), middle(row))));
        let keys: Vec<_> = (0..rows).flat_map(keys).collect();
        let colors = self.over(&keys);
        let rows = colors.chunks(usize::from(columns.max(1)));
        rows.map(|row| row.iter().map(|&(_, color)| color).collect())
            .collect()
    }

    /// Returns the color of each of the keys with these middles.
    fn over<Key: Copy>(&self, middles: &[(Key, (f64, f64))]) -> Vec<(Key, RgbColor)> {
        let box_ends = |of: fn(&(f64, f64)) -> f64| ends(middles.iter().map(|(_, at)| of(at)));
        let (left, right) = box_ends(|at| at.0);
        let (top, bottom) = box_ends(|at| at.1);
        let center = (f64::midpoint(left, right), f64::midpoint(top, bottom));
        let way = |at| self.direction.way(at, center);
        let (first, last) = ends(middles.iter().map(|&(_, at)| way(at)));
        let color = |at| {
            let part = (way(at) - first) / (last - first).max(1.0);
            self.color_at(part * 100.0)
        };
        middles.iter().map(|&(id, at)| (id, color(at))).collect()
    }

    /// Returns the blend with the color `index` at `at` percent; `None` if that is too
    /// near to another one.
    #[must_use]
    pub fn moved(&self, index: usize, at: u8) -> Option<Self> {
        let mut stops = self.stops.clone();
        stops.get_mut(index)?.0 = at;
        Self::new(stops, self.direction)
    }

    /// Returns the blend with one more color at `at` percent, which looks the same
    /// there, and the number of that color.
    #[must_use]
    pub fn added(&self, at: u8) -> Option<(Self, usize)> {
        let index = self.stops.iter().filter(|(place, _)| *place < at).count();
        let mut stops = self.stops.clone();
        stops.insert(index, (at, self.color_at(f64::from(at))));
        Some((Self::new(stops, self.direction)?, index))
    }

    /// Returns [`Self::added`] in the middle between the two colors that are the
    /// furthest apart.
    #[must_use]
    pub fn added_in_gap(&self) -> Option<(Self, usize)> {
        let pairs = self.stops.windows(2);
        let pairs = pairs.map(|pair| (pair[0].0, pair[1].0));
        // The first one of equal gaps.
        let (from, to) = pairs.rev().max_by_key(|(from, to)| to - from)?;
        self.added(from.midpoint(to))
    }

    /// Tells whether it can take one more color.
    #[must_use]
    pub const fn can_add(&self) -> bool {
        self.stops.len() < MAX_COLORS
    }

    /// Returns the blend without the color `index`; `None` if too few would be left.
    #[must_use]
    pub fn removed(&self, index: usize) -> Option<Self> {
        let mut stops = self.stops.clone();
        if index < stops.len() {
            stops.remove(index);
        }
        Self::new(stops, self.direction)
    }

    /// Returns the blend with `color` as the color `index`.
    #[must_use]
    pub fn recolored(mut self, index: usize, color: RgbColor) -> Self {
        if let Some(stop) = self.stops.get_mut(index) {
            stop.1 = color;
        }
        self
    }

    /// Returns the blend going in `direction`.
    #[must_use]
    pub fn directed(self, direction: GradientDirection) -> Self {
        Self { direction, ..self }
    }
}

/// Returns the smallest and the largest of `numbers`.
fn ends(numbers: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
    (
        numbers.clone().fold(f64::INFINITY, f64::min),
        numbers.fold(f64::NEG_INFINITY, f64::max),
    )
}

/// Returns `part`, from 0.0 to 1.0, as a share of [`WHOLE`].
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the part is clamped to 0..=1, so the result is at most `WHOLE`"
)]
fn share(part: f64) -> u32 {
    (part.clamp(0.0, 1.0) * f64::from(WHOLE)).round() as u32
}

impl fmt::Display for Gradient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.direction.as_key())?;
        for (at, color) in &self.stops {
            write!(f, " {at}:{color}")?;
        }
        Ok(())
    }
}

impl FromStr for Gradient {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut words = text.split_whitespace();
        let direction = words.next().ok_or(())?.parse()?;
        let stop = |word: &str| {
            let (at, color) = word.split_once(':')?;
            Some((at.parse().ok()?, color.parse().ok()?))
        };
        let stops: Option<Vec<_>> = words.map(stop).collect();
        Self::new(stops.ok_or(())?, direction).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::{ALU104_LAYOUT, K100_LAYOUT};

    use super::*;

    const RED: RgbColor = RgbColor::new(255, 0, 0);
    const GREEN: RgbColor = RgbColor::new(0, 255, 0);
    const BLUE: RgbColor = RgbColor::new(0, 0, 255);

    const A: PartId = PartId(4);
    const D: PartId = PartId(7);
    const S: PartId = PartId(22);
    const W: PartId = PartId(26);

    fn from_red_to_blue(direction: GradientDirection) -> Gradient {
        Gradient::new(vec![(0, RED), (100, BLUE)], direction).unwrap()
    }

    fn wasd(direction: GradientDirection) -> [RgbColor; 4] {
        let colors = from_red_to_blue(direction).colors(&ALU104_LAYOUT, &[W, A, S, D].into());
        assert_eq!(colors.len(), 4);
        [W, A, S, D].map(|part| colors[&part])
    }

    #[test]
    fn picture_shows_the_direction() {
        let across = GradientTheme::Neon.gradient(GradientDirection::Across);
        let rows = across.picture(13, 5);
        assert_eq!((rows.len(), rows[0].len()), (5, 13));
        assert_eq!(rows[0], across.sample(13));
        assert!(rows.iter().all(|row| *row == rows[0]));

        let down = across.directed(GradientDirection::Down).picture(13, 5);
        assert!(
            down.iter()
                .all(|row| row.iter().all(|color| *color == row[0]))
        );
        assert_ne!(down[0], down[4]);
        let middle = GradientTheme::Neon.gradient(GradientDirection::FromMiddle);
        let rows = middle.picture(13, 5);
        assert_eq!(rows[2][6], middle.stops()[0].1);
        assert_eq!(rows[0][0], middle.stops()[2].1);
    }

    #[test]
    fn gradient_is_two_to_five_colors_in_order_and_apart() {
        let is_one = |places: &[u8]| {
            let stops = places.iter().map(|&at| (at, RED)).collect();
            Gradient::new(stops, GradientDirection::Across).is_some()
        };

        assert!(is_one(&[0, 100]));
        assert!(is_one(&[0, 2, 4, 6, 100]));
        for places in [
            &[][..],
            &[50],
            &[0, 1],
            &[0, 0],
            &[50, 20],
            &[0, 101],
            &[0, 20, 40, 60, 80, 100],
        ] {
            assert!(!is_one(places), "{places:?}");
        }
    }

    #[test]
    fn gradient_color_is_mixed_between_its_neighbors() {
        let stops = vec![(20, RED), (60, GREEN), (100, BLUE)];
        let gradient = Gradient::new(stops, GradientDirection::Across).unwrap();

        assert_eq!(gradient.color_at(0.0), RED);
        assert_eq!(gradient.color_at(20.0), RED);
        assert_eq!(gradient.color_at(40.0), RgbColor::new(128, 128, 0));
        assert_eq!(gradient.color_at(60.0), GREEN);
        assert_eq!(gradient.color_at(100.0), BLUE);
        assert_eq!(gradient.sample(3), [RED, RgbColor::new(64, 191, 0), BLUE]);
    }

    #[test]
    fn gradient_reaches_both_ends_on_every_keyboard_and_direction() {
        for layout in [&K100_LAYOUT, &ALU104_LAYOUT] {
            for direction in GradientDirection::ALL {
                let colors = from_red_to_blue(direction).colors(layout, &BTreeSet::new());

                assert_eq!(colors.len(), layout.parts().count(), "{direction:?}");
                for end in [RED, BLUE] {
                    let mut all = colors.values();
                    assert!(all.any(|&color| color == end), "{direction:?} {end}");
                }
            }
        }
    }

    #[test]
    fn gradient_spreads_over_the_picked_keys() {
        // S stands right of the middle between A and D, W left of S.
        let [_, a, s, d] = wasd(GradientDirection::Across);
        assert_eq!((a, d), (RED, BLUE));
        assert_eq!(s, RgbColor::new(128, 0, 128));

        assert_eq!(wasd(GradientDirection::Down), [RED, BLUE, BLUE, BLUE]);

        let [w, a, s, d] = wasd(GradientDirection::Diagonal);
        assert_eq!(d, BLUE);
        assert!(w == RED || a == RED);
        assert!(s.b > a.b);
    }

    #[test]
    fn gradient_from_the_middle_ends_at_the_sides() {
        let gradient = from_red_to_blue(GradientDirection::FromMiddle);
        // Keys of one row: A, S, D, F and G.
        let row = [4, 22, 7, 9, 10].map(PartId);
        let colors = gradient.colors(&ALU104_LAYOUT, &row.into());

        assert_eq!(colors[&D], RED);
        assert_eq!([colors[&A], colors[&PartId(10)]], [BLUE, BLUE]);
        assert_eq!(colors[&S], colors[&PartId(9)]);
    }

    #[test]
    fn gradient_of_keys_without_a_way_between_them_is_the_first_color() {
        for direction in GradientDirection::ALL {
            let one = from_red_to_blue(direction).colors(&ALU104_LAYOUT, &[A].into());
            assert_eq!(one, [(A, RED)].into(), "{direction:?}");
        }
        let row = from_red_to_blue(GradientDirection::Down).colors(&ALU104_LAYOUT, &[A, D].into());
        assert_eq!(row, [(A, RED), (D, RED)].into());
    }

    #[test]
    fn gradient_changes_only_to_another_gradient() {
        let two = from_red_to_blue(GradientDirection::Across);
        assert_eq!(two.removed(0), None);
        assert_eq!(two.moved(0, 99), None);
        assert_eq!(two.moved(2, 50), None);
        assert_eq!(two.moved(0, 40).unwrap().stops(), [(40, RED), (100, BLUE)]);

        let mixed = RgbColor::new(128, 0, 128);
        let (three, index) = two.added_in_gap().unwrap();
        assert_eq!(index, 1);
        assert_eq!(three.stops(), [(0, RED), (50, mixed), (100, BLUE)]);
        assert_eq!(three.removed(1).unwrap(), two);
        assert_eq!(three.added(51), None);

        let (four, index) = three.added_in_gap().unwrap();
        assert_eq!((index, four.stops()[1].0), (1, 25));
        let (five, _) = four.added_in_gap().unwrap();
        assert_eq!(five.added_in_gap(), None);

        let green = two.clone().recolored(1, GREEN);
        assert_eq!(green.stops()[1], (100, GREEN));
        let down = two.directed(GradientDirection::Down);
        assert_eq!(down.direction(), GradientDirection::Down);
    }

    #[test]
    fn gradient_themes_differ_and_are_gradients() {
        for theme in GradientTheme::ALL {
            let gradient = theme.gradient(GradientDirection::Down);
            let same = Gradient::new(gradient.stops.clone(), gradient.direction);
            assert_eq!(same, Some(gradient.clone()));
            let all = GradientTheme::ALL.into_iter();
            let twins = all.filter(|other| other.colors() == theme.colors()).count();
            assert_eq!(twins, 1, "{theme:?}");
        }
    }

    #[test]
    fn gradient_text_round_trips_and_bad_text_is_none() {
        let gradient = Gradient::default();
        let text = "across 0:#ff5e3a 50:#ff2a78 100:#6e28c8";
        assert_eq!(gradient.to_string(), text);
        for direction in GradientDirection::ALL {
            let gradient = gradient.clone().directed(direction);
            assert_eq!(gradient.to_string().parse(), Ok(gradient));
        }

        for bad in [
            "",
            "across",
            "across 0:#ff5e3a",
            "around 0:#ff5e3a 100:#6e28c8",
            "across 100:#ff5e3a 0:#6e28c8",
            "across 0:#ff5e3a 100:red",
            "across 0:#ff5e3a 300:#6e28c8",
            "across 0:#000000 10:#000000 20:#000000 30:#000000 40:#000000 50:#000000",
        ] {
            assert_eq!(bad.parse::<Gradient>(), Err(()), "{bad}");
        }
    }
}
