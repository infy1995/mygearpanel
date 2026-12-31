//! Which keys have a color of their own.
//!
//! The app remembers how the user filled the whole keyboard last ([`LastFills`]), until it is
//! closed or the keyboard reports colors that nobody asked for, such as after Fn or another
//! program changed them, or refuses some. Without it, it is told from the colors that the
//! keyboard shows ([`whole_fill`]).

use std::collections::{BTreeMap, BTreeSet};

use mygearpanel_core::{KeyboardLayout, PartId, RgbColor};

use crate::app::{self, Model};
use crate::color_picker::{ColorPlace, ColorTarget};
use crate::gradient::{Gradient, GradientDirection, GradientTheme};
use crate::part_colors::color_spread;
use crate::settings_store::DeviceKey;
use crate::stored_light_page::key_colors_layout;

/// What a keyboard is filled with below the keys with a color of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BaseFill {
    /// One color.
    One(RgbColor),
    /// A blend of several.
    Blend(Gradient),
}

/// How the whole keyboard is filled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WholeFill {
    /// What most keys have in common; `None` if that is nothing.
    pub base: Option<BaseFill>,
    /// The parts with another color than that. Without a base there are none.
    pub own: BTreeSet<PartId>,
}

impl WholeFill {
    /// Returns the blend that is the base, if it is one.
    pub const fn blend(&self) -> Option<&Gradient> {
        match &self.base {
            Some(BaseFill::Blend(gradient)) => Some(gradient),
            _ => None,
        }
    }

    /// Returns the colors that the base has on all parts of `layout`; none without a base.
    fn base_colors(&self, layout: &KeyboardLayout) -> BTreeMap<PartId, RgbColor> {
        match &self.base {
            Some(BaseFill::One(color)) => layout.parts().map(|part| (part.id, *color)).collect(),
            Some(BaseFill::Blend(gradient)) => gradient.colors(layout, &BTreeSet::new()),
            None => BTreeMap::new(),
        }
    }

    /// Returns the colors that the base has at the place of the own keys on `layout`.
    pub fn colors_below(&self, layout: &KeyboardLayout) -> BTreeMap<PartId, RgbColor> {
        let mut colors = self.base_colors(layout);
        colors.retain(|part, _| self.own.contains(part));
        colors
    }

    /// Returns this fill with every part that differs from it as an own one too; `None` if no
    /// part beside the own ones shows it any more.
    fn still_shown(
        &self,
        layout: &KeyboardLayout,
        color_of: impl Fn(PartId) -> RgbColor,
    ) -> Option<Self> {
        let base = self.base_colors(layout);
        let differs = base
            .iter()
            .filter(|&(&part, &color)| color_of(part) != color);
        let mut own = self.own.clone();
        own.extend(differs.map(|(&part, _)| part));
        (own.len() < base.len()).then(|| Self {
            base: self.base.clone(),
            own,
        })
    }
}

/// How the user filled whole keyboards last. Of the own keys it needs only those that may have
/// the color of the base.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastFills(BTreeMap<FillPlace, WholeFill>);

/// A keyboard and the number of its profile, 0 if it stores its colors itself.
pub(crate) type FillPlace = (DeviceKey, usize);

impl LastFills {
    /// Returns the fill at `place`.
    pub(crate) fn get(&self, place: FillPlace) -> Option<&WholeFill> {
        self.0.get(&place)
    }

    /// Remembers `fill` at `place`, or nothing if it has no base.
    pub(crate) fn set(&mut self, place: FillPlace, fill: Option<WholeFill>) {
        match fill.filter(|fill| fill.base.is_some()) {
            Some(fill) => self.0.insert(place, fill),
            None => self.0.remove(&place),
        };
    }

    /// Forgets all fills of the keyboard `device`.
    pub(crate) fn forget(&mut self, device: DeviceKey) {
        self.0.retain(|&(key, _), _| key != device);
    }
}

/// Returns the keyboard and the profile that the keys of `target` belong to.
pub(crate) fn place_of(target: &ColorTarget) -> FillPlace {
    let profile = match target.place.over_keys() {
        ColorPlace::Parts(profile, _) => *profile,
        _ => 0,
    };
    (target.device, profile)
}

/// Returns how a keyboard with `layout` is filled: like `last` while that still shows, else as
/// [`whole_fill`] tells.
pub(crate) fn shown_fill(
    last: Option<&WholeFill>,
    layout: &KeyboardLayout,
    blends: &[&Gradient],
    color_of: impl Fn(PartId) -> RgbColor,
) -> WholeFill {
    let last = last.and_then(|last| last.still_shown(layout, &color_of));
    last.unwrap_or_else(|| whole_fill(layout, blends, color_of))
}

/// Tells from the colors alone how a keyboard with `layout` is filled; `color_of` tells the
/// color of one part.
///
/// The base is the blend that most parts show, if at least a quarter of them do: one of
/// `blends`, the one used last first, or a theme. Else it is the one color that at least half
/// of the parts have. The limits of this, which hold only while none of [`LastFills`] counts:
///
/// - A key in the color of the base is no own key. If all keys turn red while W is red, W
///   belongs to the fill from then on.
/// - Of a blue keyboard on which more than half of the keys were painted red, red is the base
///   and the blue keys are the own ones.
/// - A blend of the user that another one replaced in `blends`, or that is there in another
///   direction, is not recognized.
fn whole_fill(
    layout: &KeyboardLayout,
    blends: &[&Gradient],
    color_of: impl Fn(PartId) -> RgbColor,
) -> WholeFill {
    let parts = layout.parts().map(|part| (part.id, color_of(part.id)));
    let shown: Vec<_> = parts.collect();
    let themes = GradientTheme::ALL
        .into_iter()
        .flat_map(|theme| GradientDirection::ALL.map(|direction| theme.gradient(direction)));
    let blends = blends.iter().copied().cloned().chain(themes);
    let blends = blends.filter_map(|gradient| {
        let colors = gradient.colors(layout, &BTreeSet::new());
        let is_same = |&(part, color): &(PartId, RgbColor)| colors[&part] == color;
        let (same, own): (Vec<_>, Vec<_>) = shown.iter().copied().partition(is_same);
        // A blend is flat before its first and after its last color: there it is one color.
        let is_blend = same.len() * 4 >= shown.len()
            && color_spread(same.into_iter().map(|(_, color)| color)) > 1;
        is_blend.then_some((BaseFill::Blend(gradient), own))
    });
    let one_color = || {
        let fills = shown.iter().map(|&(_, base)| {
            let own = shown.iter().copied().filter(|&(_, color)| color != base);
            (BaseFill::One(base), own.collect::<Vec<_>>())
        });
        let most = fills.min_by_key(|(_, own)| own.len());
        most.filter(|(_, own)| own.len() * 2 <= shown.len())
    };
    // Of equal ones it is the first.
    let most = blends.min_by_key(|(_, own)| own.len());
    most.or_else(one_color)
        .map_or_else(WholeFill::default, |(base, own)| WholeFill {
            base: Some(base),
            own: own.into_iter().map(|(part, _)| part).collect(),
        })
}

/// Returns the blends to look for beside the themes: the one used `last`, then the `own` one.
pub(crate) fn blends_of_user<'a>(
    last: &'a Gradient,
    own: Option<&'a Gradient>,
) -> Vec<&'a Gradient> {
    std::iter::once(last).chain(own).collect()
}

/// Returns how the whole keyboard of `target` is filled; `None` while keys are picked, or
/// while nobody knows the colors.
pub(crate) fn whole_fill_of(model: &Model, target: &ColorTarget) -> Option<WholeFill> {
    let is_whole = target.place.over_keys().keys()?.is_empty();
    is_whole.then(|| fill_below(model, target))?
}

/// Returns how the whole keyboard of `target` is filled, also while keys are picked; `None`
/// while nobody knows the colors.
fn fill_below(model: &Model, target: &ColorTarget) -> Option<WholeFill> {
    let last = model.last_fills.get(place_of(target));
    let layout = layout_of(model, target)?;
    let preferences = &model.preferences;
    let blends = blends_of_user(&preferences.gradient, preferences.own_gradient.as_ref());
    if matches!(target.place.over_keys(), ColorPlace::StoredKeys(_)) {
        let mut views = model.device_views.iter();
        let keys = app::shown_keys(model, views.find(|view| view.key == target.device)?)?;
        return Some(shown_fill(last, layout, &blends, |part| {
            keys.color_of(part)
        }));
    }
    let control = preferences.control_config(target.device);
    Some(shown_fill(last, layout, &blends, |part| {
        control.color_of(part)
    }))
}

/// Returns what to remember once the keys of `target` have `base`. Ask before they get it, and
/// set it after: "Undo" keeps what was there before.
pub(crate) fn fill_after(model: &Model, target: &ColorTarget, base: BaseFill) -> Option<WholeFill> {
    let picked = target.place.over_keys().keys()?;
    let mut fill = fill_below(model, target)?;
    if picked.is_empty() {
        fill.base = Some(base);
    } else {
        // Without those that only differ: the keyboard may refuse their colors.
        let last = model.last_fills.get(place_of(target));
        if let Some(last) = last.filter(|last| last.base == fill.base) {
            fill.own.clone_from(&last.own);
        }
        fill.own.retain(|part| !picked.contains(part));
    }
    Some(fill)
}

/// Returns the keys that a color for `target` leaves as they are: with nothing picked those
/// with a color of their own.
pub(crate) fn own_keys_of(model: &Model, target: &ColorTarget) -> BTreeSet<PartId> {
    whole_fill_of(model, target).unwrap_or_default().own
}

/// Returns the blend that the user changes on the keys of `target`: with nothing picked the
/// one that the keyboard shows, if it shows one, else the one used last.
pub(crate) fn blend_of(model: &Model, target: &ColorTarget) -> Gradient {
    let whole = whole_fill_of(model, target);
    let shown = whole.as_ref().and_then(WholeFill::blend);
    shown.unwrap_or(&model.preferences.gradient).clone()
}

/// Returns the layout of the keyboard of `target`, if its keys have colors of their own.
pub(crate) fn layout_of(model: &Model, target: &ColorTarget) -> Option<&'static KeyboardLayout> {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == target.device)?;
    let controlled = view.controlled_layout();
    controlled.or_else(|| key_colors_layout(view))
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::{ALU104_LAYOUT, K100_LAYOUT};

    use super::*;
    use crate::selection::PartGroup;

    const RED: RgbColor = RgbColor::new(255, 0, 0);
    const GREEN: RgbColor = RgbColor::new(0, 255, 0);
    const BLUE: RgbColor = RgbColor::new(0, 0, 255);

    const LAYOUTS: [&KeyboardLayout; 2] = [&K100_LAYOUT, &ALU104_LAYOUT];

    type Colors = BTreeMap<PartId, RgbColor>;

    fn ocean() -> Gradient {
        GradientTheme::Ocean.gradient(GradientDirection::Across)
    }

    /// Returns the parts of `layout` in their order.
    fn parts(layout: &KeyboardLayout) -> Vec<PartId> {
        layout.parts().map(|part| part.id).collect()
    }

    /// Returns the colors of a keyboard with a blend over all keys.
    fn blended(layout: &KeyboardLayout, gradient: &Gradient) -> Colors {
        gradient.colors(layout, &BTreeSet::new())
    }

    /// Returns the colors of a keyboard with one color on all keys.
    fn plain(layout: &KeyboardLayout, color: RgbColor) -> Colors {
        let parts = parts(layout).into_iter();
        parts.map(|part| (part, color)).collect()
    }

    /// Returns a different color for every part.
    fn different(layout: &KeyboardLayout) -> Colors {
        let parts = parts(layout).into_iter().zip(0..);
        let color = |(part, level)| (part, RgbColor::new(level, 1, 2));
        parts.map(color).collect()
    }

    fn painted(mut colors: Colors, own: &BTreeSet<PartId>, color: RgbColor) -> Colors {
        colors.extend(own.iter().map(|&part| (part, color)));
        colors
    }

    fn found(layout: &KeyboardLayout, blends: &[&Gradient], colors: &Colors) -> WholeFill {
        whole_fill(layout, blends, |part| colors[&part])
    }

    fn filled(base: BaseFill, own: BTreeSet<PartId>) -> WholeFill {
        WholeFill {
            base: Some(base),
            own,
        }
    }

    #[test]
    fn keys_of_another_color_than_the_fill_are_own_ones() {
        for layout in LAYOUTS {
            let wasd = PartGroup::Wasd.parts(layout);
            let theme = painted(blended(layout, &ocean()), &wasd, RED);
            let expected = filled(BaseFill::Blend(ocean()), wasd.clone());
            assert_eq!(found(layout, &[], &theme), expected);

            let blue = plain(layout, BLUE);
            let expected = filled(BaseFill::One(BLUE), BTreeSet::new());
            assert_eq!(found(layout, &[], &blue), expected);
            let expected = filled(BaseFill::One(BLUE), wasd.clone());
            assert_eq!(found(layout, &[], &painted(blue, &wasd, RED)), expected);
        }
    }

    #[test]
    fn theme_stays_the_base_under_many_own_keys() {
        for layout in LAYOUTS {
            let groups = [
                PartGroup::Letters,
                PartGroup::Digits,
                PartGroup::FunctionKeys,
            ];
            let own: BTreeSet<_> = groups
                .into_iter()
                .flat_map(|group| group.parts(layout))
                .collect();
            let colors = painted(blended(layout, &ocean()), &own, RED);

            let expected = filled(BaseFill::Blend(ocean()), own);
            assert_eq!(found(layout, &[], &colors), expected);
        }
    }

    #[test]
    fn more_than_half_painted_by_hand_is_the_base() {
        for layout in LAYOUTS {
            let parts = parts(layout);
            let (red, blue) = parts.split_at(parts.len() / 2 + 1);
            let red = red.iter().copied().collect();
            let colors = painted(plain(layout, BLUE), &red, RED);

            let expected = filled(BaseFill::One(RED), blue.iter().copied().collect());
            assert_eq!(found(layout, &[], &colors), expected);
        }
    }

    #[test]
    fn blend_needs_a_quarter_of_the_parts_and_one_color_a_half() {
        for layout in LAYOUTS {
            let parts = parts(layout);
            let with = |fill: &Colors, count: usize| {
                let mut colors = different(layout);
                colors.extend(parts[..count].iter().map(|part| (*part, fill[part])));
                found(layout, &[], &colors)
            };
            let rest = |count: usize| parts[count..].iter().copied().collect();

            let quarter = parts.len().div_ceil(4);
            let blend = blended(layout, &ocean());
            let expected = filled(BaseFill::Blend(ocean()), rest(quarter));
            assert_eq!(with(&blend, quarter), expected);
            assert_eq!(with(&blend, quarter - 1), WholeFill::default());

            let half = parts.len().div_ceil(2);
            let blue = plain(layout, BLUE);
            let expected = filled(BaseFill::One(BLUE), rest(half));
            assert_eq!(with(&blue, half), expected);
            assert_eq!(with(&blue, half - 1), WholeFill::default());
        }
    }

    #[test]
    fn flat_end_of_a_blend_is_no_blend() {
        for layout in LAYOUTS {
            let stops = vec![(0, BLUE), (50, BLUE), (100, RED)];
            let last = Gradient::new(stops, GradientDirection::Across).unwrap();
            let wasd = PartGroup::Wasd.parts(layout);
            let colors = painted(plain(layout, BLUE), &wasd, GREEN);

            let expected = filled(BaseFill::One(BLUE), wasd);
            assert_eq!(found(layout, &[&last], &colors), expected);
        }
    }

    #[test]
    fn blend_of_the_user_is_found_only_when_it_is_known() {
        for layout in LAYOUTS {
            let stops = vec![(0, BLUE), (100, RED)];
            let own = Gradient::new(stops, GradientDirection::Down).unwrap();
            let colors = blended(layout, &own);

            assert_ne!(
                found(layout, &[], &colors).base,
                Some(BaseFill::Blend(own.clone()))
            );
            let expected = filled(BaseFill::Blend(own.clone()), BTreeSet::new());
            assert_eq!(found(layout, &[&ocean(), &own], &colors), expected);
        }
    }

    #[test]
    fn remembered_fill_counts_while_a_key_beside_the_own_ones_shows_it() {
        for layout in LAYOUTS {
            let wasd = PartGroup::Wasd.parts(layout);
            let remembered = filled(BaseFill::One(BLUE), wasd.clone());
            let shown = |colors: &Colors| remembered.still_shown(layout, |part| colors[&part]);
            let blue = plain(layout, BLUE);
            assert_eq!(shown(&blue), Some(remembered.clone()), "own in its color");

            let parts = parts(layout);
            let last = *parts.iter().rfind(|part| !wasd.contains(part)).unwrap();
            let others = parts.iter().copied().filter(|part| *part != last).collect();
            let expected = filled(BaseFill::One(BLUE), BTreeSet::clone(&others));
            assert_eq!(shown(&painted(blue.clone(), &others, RED)), Some(expected));

            let only_wasd = painted(plain(layout, RED), &wasd, BLUE);
            assert_eq!(shown(&only_wasd), None, "only own keys have it");
        }
    }

    #[test]
    fn different_colors_have_no_base() {
        for layout in LAYOUTS {
            let nothing = WholeFill::default();
            assert_eq!(found(layout, &[&ocean()], &different(layout)), nothing);
        }
    }
}
