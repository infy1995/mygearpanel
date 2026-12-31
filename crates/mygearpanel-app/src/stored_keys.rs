//! The colors of single keys that a keyboard stores, as its page shows them: what
//! the keyboard has, with what was asked of it and is not answered yet.
//!
//! The page changes nothing by itself and never reads: the colors come from the
//! device worker with the device.

use std::collections::{BTreeMap, BTreeSet};

use mygearpanel_core::{
    KeyColors, KeyboardLayout, LightFrame, PartId, RgbColor, Setting, StoredLight,
};

use crate::color_picker::BLACK;
use crate::part_colors::{common_color, gets_color};
use crate::stored_light_page::shows_key_colors;

/// Tells whether `answered` holds every color of `asked`: the device worker answers a
/// change with its colors, or with those of several that it merged.
pub(crate) fn is_answered(asked: &KeyColors, answered: &KeyColors) -> bool {
    let mut colors = asked.iter();
    colors.all(|(part, color)| answered.color(part) == Some(color))
}

/// One change of key colors that waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ColorRequest {
    colors: KeyColors,
    /// Whether the keyboard shows its key colors then.
    turns_on: bool,
}

/// Key colors asked of a keyboard that it has not confirmed yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PendingKeyColors {
    /// What was asked for, the oldest first. The device worker may send several at
    /// once.
    requests: Vec<ColorRequest>,
    /// The light that the keyboard has once it shows them, only for the page: the
    /// device worker makes the real one.
    light: Option<StoredLight>,
}

impl PendingKeyColors {
    /// Returns the light that the keyboard will have, if it was asked to show the
    /// colors.
    pub(crate) const fn light(&self) -> Option<StoredLight> {
        self.light
    }

    /// Adds `colors`, and the `light` if they are turned on too.
    pub(crate) fn ask(&mut self, colors: &KeyColors, light: Option<StoredLight>) {
        if colors.iter().next().is_some() {
            self.requests.push(ColorRequest {
                colors: colors.clone(),
                turns_on: light.is_some(),
            });
        }
        self.light = light.or(self.light);
    }

    /// Tells whether one of the waiting changes gives `part` the `color`.
    pub(crate) fn asks_for(&self, part: PartId, color: RgbColor) -> bool {
        let mut requests = self.requests.iter();
        requests.any(|request| request.colors.color(part) == Some(color))
    }

    /// Drops the light: another one was chosen, or this one was refused.
    pub(crate) const fn drop_light(&mut self) {
        self.light = None;
    }

    /// Drops the colors that the keyboard has `taken`. A color that was asked for
    /// after them still waits.
    pub(crate) fn colors_taken(&mut self, taken: &KeyColors) {
        self.drop_answered(taken);
    }

    /// Drops the colors that the keyboard has `refused`, and the light unless a later
    /// change turns the colors on too.
    pub(crate) fn colors_refused(&mut self, refused: &KeyColors) {
        self.drop_answered(refused);
        if !self.requests.iter().any(|request| request.turns_on) {
            self.light = None;
        }
    }

    /// Drops the newest change that `colors` answer, and every one before it.
    fn drop_answered(&mut self, colors: &KeyColors) {
        let mut requests = self.requests.iter();
        let newest = requests.rposition(|request| is_answered(&request.colors, colors));
        self.requests.drain(..newest.map_or(0, |at| at + 1));
    }

    /// Drops the light if `setting` is one that shows the colors.
    pub(crate) fn setting_taken(&mut self, setting: Setting) {
        if matches!(setting, Setting::StoredLight(light) if shows_key_colors(light)) {
            self.light = None;
        }
    }

    /// Tells whether nothing waits any more.
    pub(crate) fn is_empty(&self) -> bool {
        self.requests.is_empty() && self.light.is_none()
    }
}

/// The colors of all keys that the page of a keyboard shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownKeys {
    layout: &'static KeyboardLayout,
    /// A key that is missing is dark.
    colors: BTreeMap<PartId, RgbColor>,
}

impl ShownKeys {
    /// Creates the colors `stored` on a keyboard with `layout`, with those that
    /// were asked for in their place.
    pub fn new(
        layout: &'static KeyboardLayout,
        stored: &KeyColors,
        asked: Option<&PendingKeyColors>,
    ) -> Self {
        let asked = asked.into_iter().flat_map(|asked| &asked.requests);
        let asked = asked.flat_map(|request| request.colors.iter());
        Self {
            layout,
            colors: stored.iter().chain(asked).collect(),
        }
    }

    /// Returns the color of `part`.
    pub fn color_of(&self, part: PartId) -> RgbColor {
        self.colors.get(&part).copied().unwrap_or(BLACK)
    }

    /// Returns the parts of `picked`, or every part but the `own` ones if there are none.
    fn parts<'a>(
        &self,
        picked: &'a BTreeSet<PartId>,
        own: &'a BTreeSet<PartId>,
    ) -> impl Iterator<Item = PartId> + 'a {
        let parts = self.layout.parts().map(|part| part.id);
        parts.filter(|&part| gets_color(part, picked, own))
    }

    /// Tells whether any key has a color, so there is something to turn on.
    pub fn has_light(&self) -> bool {
        self.colors.values().any(|&color| color != BLACK)
    }

    /// Returns the picture of the colors at full brightness.
    pub fn frame(&self) -> LightFrame {
        let mut frame = LightFrame::filled(BLACK);
        for (&part, &color) in &self.colors {
            frame.set(part, color);
        }
        frame
    }

    /// Returns the colors with these ones in their place.
    pub fn with(mut self, colors: BTreeMap<PartId, RgbColor>) -> Self {
        self.colors.extend(colors);
        self
    }

    /// Returns `color` for each of the parts of `picked`, or for all but the `own` ones.
    pub fn one_color(
        &self,
        picked: &BTreeSet<PartId>,
        own: &BTreeSet<PartId>,
        color: RgbColor,
    ) -> BTreeMap<PartId, RgbColor> {
        let parts = self.parts(picked, own);
        parts.map(|part| (part, color)).collect()
    }

    /// Returns the one color that the parts of `picked` have, or all but the `own` ones if
    /// there are none; `None` if they have several.
    pub fn common(&self, picked: &BTreeSet<PartId>, own: &BTreeSet<PartId>) -> Option<RgbColor> {
        common_color(self.layout, picked, own, BLACK, |part| self.color_of(part)).selected
    }

    /// Returns the color of the first of these parts that is not dark.
    pub fn first_lit(&self, picked: &BTreeSet<PartId>, own: &BTreeSet<PartId>) -> Option<RgbColor> {
        let mut colors = self.parts(picked, own).map(|part| self.color_of(part));
        colors.find(|&color| color != BLACK)
    }

    /// Returns what gives these `colors` to their parts; `None` if each of them has its
    /// color.
    pub fn change(&self, colors: BTreeMap<PartId, RgbColor>) -> Option<KeyChange> {
        let shown = colors.iter().map(|(&part, &color)| (part, color));
        let before: BTreeMap<_, _> = shown
            .filter(|&(part, color)| self.color_of(part) != color)
            .map(|(part, _)| (part, self.color_of(part)))
            .collect();
        // All of them are sent: the page may not know yet what another program or
        // Fn did to the others.
        (!before.is_empty()).then(|| KeyChange {
            colors: colors.into_iter().collect(),
            before,
        })
    }

    /// Returns what brings back the colors of `before` that are not shown now; `None`
    /// if all are.
    pub fn back_to(&self, before: &BTreeMap<PartId, RgbColor>) -> Option<KeyChange> {
        let mut changed = before.clone();
        changed.retain(|&part, color| self.color_of(part) != *color);
        let parts = changed.keys();
        let shown = parts.map(|&part| (part, self.color_of(part))).collect();
        (!changed.is_empty()).then(|| KeyChange {
            colors: changed.into_iter().collect(),
            before: shown,
        })
    }
}

/// A change of the colors of single keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyChange {
    /// The colors to send.
    pub colors: KeyColors,
    /// The colors before it of the keys that it really changes.
    pub before: BTreeMap<PartId, RgbColor>,
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;

    use super::*;

    const RED: RgbColor = RgbColor::new(255, 0, 0);
    const BLUE: RgbColor = RgbColor::new(0, 0, 255);
    const A: PartId = PartId(4);
    const B: PartId = PartId(5);

    fn colors(colors: impl IntoIterator<Item = (PartId, RgbColor)>) -> KeyColors {
        colors.into_iter().collect()
    }

    #[test]
    fn shown_keys_have_what_was_asked_for_until_it_is_taken() {
        let stored = colors([(A, BLUE), (B, BLUE)]);
        let mut asked = PendingKeyColors::default();
        asked.ask(&colors([(A, RED)]), None);
        assert_eq!(
            ShownKeys::new(&LAYOUT, &stored, Some(&asked)).color_of(A),
            RED
        );

        asked.colors_taken(&colors([(A, BLUE), (B, RED)]));
        assert!(!asked.is_empty(), "an older color was taken");
        asked.colors_taken(&colors([(A, RED)]));
        assert!(asked.is_empty());
    }

    #[test]
    fn change_sends_every_asked_key_and_remembers_only_other_colors() {
        let keys = ShownKeys::new(&LAYOUT, &colors([(A, RED), (B, BLUE)]), None);
        let red = |picked: &[PartId]| {
            keys.one_color(&picked.iter().copied().collect(), &BTreeSet::new(), RED)
        };

        let change = keys.change(red(&[A, B])).unwrap();

        assert_eq!(change.colors, colors([(A, RED), (B, RED)]));
        assert_eq!(change.before, BTreeMap::from([(B, BLUE)]));
        assert_eq!(keys.change(red(&[A])), None);
        let own = BTreeMap::from([(A, RED), (B, RED)]);
        assert_eq!(keys.change(own), Some(change));
    }

    #[test]
    fn back_to_leaves_out_what_is_shown_already() {
        let keys = ShownKeys::new(&LAYOUT, &colors([(A, RED), (B, BLUE)]), None);

        let back = keys.back_to(&BTreeMap::from([(A, BLUE), (B, BLUE)]));

        let back = back.unwrap();
        assert_eq!(back.colors, colors([(A, BLUE)]));
        assert_eq!(back.before, BTreeMap::from([(A, RED)]));
        assert_eq!(keys.back_to(&BTreeMap::from([(A, RED)])), None);
    }

    #[test]
    fn keys_that_are_not_stored_are_dark() {
        let keys = ShownKeys::new(&LAYOUT, &colors([(A, BLACK)]), None);

        assert!(!keys.has_light());
        assert_eq!(keys.common(&BTreeSet::new(), &BTreeSet::new()), Some(BLACK));
        assert!(keys.with(BTreeMap::from([(B, RED)])).has_light());
    }
}
