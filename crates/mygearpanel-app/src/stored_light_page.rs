//! The light that a keyboard computes itself and stores: the tab "Lighting" of a
//! keyboard whose driver lists such effects.
//!
//! Every change makes the keyboard blink, so a control sends once, when it is let
//! go or once per press of a key ([`HeldKey::MovesOnce`]), and nothing when nothing
//! would differ ([`ShownLight::is_changed_by`]). What the keyboard does not tell
//! ([`StoredColor::Unknown`]) is never sent back.
//!
//! A keyboard that also stores a color for each key ([`StoredEffects::key_colors`])
//! has two views here, "Colors" and "Effect". Looking at one never changes what the
//! keyboard shows.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use mygearpanel_core::{
    Brightness, Direction, EffectOptions, KeyboardLayout, LightFrame, LightSpeed, PartId, RgbColor,
    Setting, SettingKind, StoredColor, StoredEffect, StoredEffects, StoredLight,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{Banner, Choices, Group, Label, PartMap, Steps, Tile};
use mygearpanel_ui::{Element, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::blend_picker::{BlendEdit, BlendShown, KeysPicker};
use crate::color_picker::{BLACK, ColorPick, ColorPicker, ColorPlace, ColorTarget, CurrentColor};
use crate::device_page::TabContent;
use crate::devices::DeviceView;
use crate::effects::stored::StoredScene;
use crate::effects_box::{EffectFilter, EffectGroup, EffectsBox, ShownEffect};
use crate::gradient::Gradient;
use crate::keyboard_page::{
    DEFAULT_STATIC_COLOR, Drawing, LightsView, TabState, effect_options, help_button, lights_map,
    plain_drawing,
};
use crate::light_preview::{
    effect_tile, still_stored_lights, stored_picture, stored_preview, tile_map,
};
use crate::own_keys::{LastFills, place_of};
use crate::part_colors::{Picking, purpose_text, views_head};
use crate::selection::Selection;
use crate::setting_rows::{
    HeldKey, PercentSteps, brightness_element, muted, named_row, short_percent_slider, titled_row,
};
use crate::settings_store::DeviceKey;
use crate::stored_keys::ShownKeys;

/// What the pictures on the tiles show before anything of the light was read.
const NEVER_READ: StoredLight = StoredLight {
    is_on: true,
    effect: None,
    brightness: Brightness::FULL,
    speed: LightSpeed::DEFAULT,
    direction: None,
    color: StoredColor::Rainbow,
};

/// The views of a keyboard that stores a color for each key.
const STORED_VIEWS: [LightsView; 2] = [LightsView::Colors, LightsView::Effect];

/// The light of a keyboard as its page shows it, with what the keyboard offers.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShownLight {
    light: StoredLight,
    effects: StoredEffects,
}

impl ShownLight {
    /// Creates the `light` of a keyboard that offers `effects`.
    pub const fn new(light: StoredLight, effects: StoredEffects) -> Self {
        Self { light, effects }
    }

    /// Tells whether `light` is another one than this. A color that the keyboard
    /// does not tell counts only where the user has to choose one.
    pub fn is_changed_by(self, light: StoredLight) -> bool {
        let color = if self.asks_for_color() {
            self.light.color
        } else {
            told(self.light.color)
        };
        light
            != StoredLight {
                color,
                ..self.light
            }
    }

    /// Returns what the effect has to choose; `None` if it is not one of the list.
    fn options(self) -> Option<&'static EffectOptions> {
        self.effects.options(self.light.effect?)
    }

    /// Tells whether the light shows a color that nobody knows. Any other change
    /// would replace it, so the user has to choose one first.
    fn asks_for_color(self) -> bool {
        self.light.is_on
            && self.light.color == StoredColor::Unknown
            && self.options().is_some_and(|options| options.has_color)
    }

    /// Tells whether the light is on, but shows something the app does not know.
    const fn is_unknown(self) -> bool {
        self.light.is_on && self.light.effect.is_none()
    }

    /// Tells whether the keys show the colors that the user gave to each.
    pub fn has_key_colors(self) -> bool {
        shows_key_colors(self.light)
    }

    /// Returns the light that shows those colors. It has no direction, and the rest
    /// stays. They are no effect of the list, so [`Self::with_effect_named`] does not
    /// know them.
    pub fn with_key_colors(self) -> StoredLight {
        StoredLight {
            effect: Some(StoredEffect::KeyColors),
            direction: None,
            ..self.on()
        }
    }

    /// Returns the color that the picker for the parts of `picked` shows, or for all
    /// `keys` but the `own` ones. None is chosen while the keyboard shows something else:
    /// choosing any color then turns them on. The picker starts from a color with light
    /// then, `last` if no key has any: on the field every hue of a dark one is black.
    pub fn color_of_keys(
        self,
        keys: &ShownKeys,
        picked: &BTreeSet<PartId>,
        own: &BTreeSet<PartId>,
        last: RgbColor,
    ) -> CurrentColor {
        let selected = keys.common(picked, own).filter(|_| self.has_key_colors());
        CurrentColor {
            selected,
            start: selected.unwrap_or_else(|| start_color(keys.first_lit(picked, own), last)),
        }
    }

    /// Tells whether a color can be chosen: for the effect, or without one for
    /// still light.
    fn has_color(self) -> bool {
        self.options()
            .map_or(self.light.effect.is_none(), |options| options.has_color)
    }

    /// Returns the brightness in percent, 0 while the light is off.
    const fn percent(self) -> u8 {
        if self.light.is_on {
            self.light.brightness.get()
        } else {
            0
        }
    }

    /// Returns the light to send, switched on: every choice but 0 % does that.
    fn on(self) -> StoredLight {
        StoredLight {
            is_on: true,
            color: told(self.light.color),
            ..self.light
        }
    }

    /// Returns the light with the effect of `options` in its usual direction. The
    /// effect it has already keeps its own.
    fn with_effect(self, options: &EffectOptions) -> StoredLight {
        let kept = self.light.direction.filter(|direction| {
            self.light.effect == Some(options.effect) && options.directions.contains(direction)
        });
        StoredLight {
            effect: Some(options.effect),
            direction: kept.or_else(|| options.directions.first().copied()),
            ..self.on()
        }
    }

    /// Returns the light with `effect`, or with the first one if the keyboard does
    /// not offer it.
    fn with_effect_named(self, effect: StoredEffect) -> StoredLight {
        let options = self.effects.options(effect);
        options
            .or_else(|| self.effects.effects.first())
            .map_or_else(|| self.on(), |options| self.with_effect(options))
    }

    /// Returns the light in `color`; without an effect it stands still.
    pub fn with_color(self, color: StoredColor) -> StoredLight {
        let light = match self.light.effect {
            Some(_) => self.on(),
            None => self.with_effect_named(StoredEffect::Static),
        };
        StoredLight { color, ..light }
    }

    /// Returns the color that the picker for it shows; `last` stands for one that
    /// the keyboard does not tell.
    pub const fn current_color(self, last: RgbColor) -> CurrentColor {
        match self.light.color {
            // Choosing any color switches the light on, or replaces an effect that
            // the app does not know.
            StoredColor::One(color) if !self.light.is_on || self.is_unknown() => CurrentColor {
                selected: None,
                start: color,
            },
            StoredColor::One(color) => CurrentColor::one(color),
            StoredColor::Rainbow | StoredColor::Unknown => CurrentColor {
                selected: None,
                start: last,
            },
        }
    }

    /// Returns the light with a brightness of `percent`; 0 switches it off and
    /// keeps the rest. A light without an effect becomes a wave of all colors.
    fn with_brightness(self, percent: u8) -> StoredLight {
        let Some(brightness) = Brightness::new(percent).ok().filter(|_| percent > 0) else {
            return StoredLight {
                is_on: false,
                ..self.on()
            };
        };
        let light = match self.light.effect {
            Some(_) => self.on(),
            None => StoredLight {
                color: StoredColor::Rainbow,
                ..self.with_effect_named(StoredEffect::Wave)
            },
        };
        StoredLight {
            brightness,
            ..light
        }
    }
}

/// Returns the color that a picker without a chosen one starts from: `lit`, else `last`
/// unless that is dark.
fn start_color(lit: Option<RgbColor>, last: RgbColor) -> RgbColor {
    let last = Some(last).filter(|&last| last != BLACK);
    lit.or(last).unwrap_or(DEFAULT_STATIC_COLOR)
}

/// Tells whether `light` shows the colors that the user gave to single keys.
pub(crate) fn shows_key_colors(light: StoredLight) -> bool {
    light.is_on && light.effect == Some(StoredEffect::KeyColors)
}

/// The light on the page of a keyboard, and what to offer for it.
#[derive(Debug, Clone)]
pub(crate) struct StoredState<'a> {
    /// The light, once something of it was read.
    pub light: Option<StoredLight>,
    /// The color it had last, for the way back from the rainbow.
    pub last_color: RgbColor,
    /// The colors of single keys, if the keyboard stores them.
    pub keys: Option<KeysState<'a>>,
}

/// What the page shows of the colors of single keys.
#[derive(Debug, Clone)]
pub(crate) struct KeysState<'a> {
    /// The keyboard on the drawing.
    pub layout: &'static KeyboardLayout,
    /// The colors, once they are read.
    pub colors: Option<ShownKeys>,
    /// The keys picked on the drawing.
    pub selection: &'a Selection,
    /// The controls that the user asked for; without that, those of what the
    /// keyboard shows.
    pub shown: Option<LightsView>,
}

/// Returns the effects that the keyboard `view` stores and computes itself, if it
/// has any.
pub(crate) fn stored_effects(view: &DeviceView) -> Option<StoredEffects> {
    let effects = view.capabilities.lighting?.stored;
    effects.filter(|_| view.supported.contains(&SettingKind::StoredLight))
}

/// Returns the layout of the keyboard `view` if it stores a color for each key.
pub(crate) fn key_colors_layout(view: &DeviceView) -> Option<&'static KeyboardLayout> {
    let has_colors = stored_effects(view).is_some_and(|effects| effects.key_colors);
    view.layout.filter(|_| has_colors)
}

/// Returns the light that `view` reported, if any.
pub(crate) fn stored_light(view: &DeviceView) -> Option<StoredLight> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::StoredLight(light) => Some(*light),
        _ => None,
    })
}

/// Returns the tab "Lighting" of the keyboard `view`, which offers `effects`.
pub(crate) fn stored_light_tab(
    view: &DeviceView,
    effects: StoredEffects,
    state: &StoredState<'_>,
    tab: TabState<'_>,
    strings: &'static Strings,
) -> TabContent {
    let shown = state.light.map(|light| ShownLight::new(light, effects));
    let page = Page {
        key: view.key,
        layout: view.layout,
        effects,
        is_connected: view.connection.is_some(),
        can_change: view.can_change(),
        takes_settings: view.takes_settings,
        last_color: state.last_color,
        keys: state.keys.as_ref(),
        help: tab.help,
        pick: tab.pick,
        last_colors: tab.last_colors,
        gradient: tab.gradient,
        own_gradient: tab.own_gradient,
        last_fills: tab.last_fills,
        blend: tab.blend,
        takes_color: tab.takes_color,
        effect_filter: tab.effect_filter,
        strings,
    };
    let notice = shown
        .filter(|_| page.can_change)
        .and_then(|shown| page.note(shown));
    let group = match page.colors_in_view(shown) {
        Some(keys) => page.colors_group(keys, shown),
        None => page.light_group(shown),
    };
    TabContent {
        notice,
        drawing: view.layout.map(|layout| page.drawing(layout, shown)),
        ..TabContent::new([group])
    }
}

/// Returns the lights of `state` for a tab that is not about them, on the keyboard with
/// `layout` that offers `effects`: always the same picture, on which no part is dark that has a
/// color. `None` while the colors are not known.
pub(crate) fn still_frame(
    layout: &'static KeyboardLayout,
    effects: StoredEffects,
    state: &StoredState<'_>,
) -> Option<LightFrame> {
    let shown = ShownLight::new(state.light?, effects);
    if shown.light.effect == Some(StoredEffect::KeyColors) {
        let keys = state.keys.as_ref()?;
        return keys.colors.as_ref().map(ShownKeys::frame);
    }
    shown.options()?;
    let light = shown.light;
    Some(still_stored_lights(StoredScene { layout, light }))
}

/// What every part of the tab needs.
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own"
)]
struct Page<'a> {
    key: DeviceKey,
    layout: Option<&'static KeyboardLayout>,
    effects: StoredEffects,
    is_connected: bool,
    /// Whether its settings can be changed now.
    can_change: bool,
    /// Whether they ever can on its connection.
    takes_settings: bool,
    last_color: RgbColor,
    /// The colors of single keys, if the keyboard stores them.
    keys: Option<&'a KeysState<'a>>,
    help: Option<HelpTopic>,
    /// Where the user is on the picker for the color.
    pick: Option<&'a ColorPick>,
    /// The colors used last.
    last_colors: &'a [RgbColor],
    /// The blend used last.
    gradient: &'a Gradient,
    /// The last blend that is no theme.
    own_gradient: Option<&'a Gradient>,
    /// How the user filled whole keyboards last.
    last_fills: &'a LastFills,
    /// Where the user is on it.
    blend: &'a BlendEdit,
    /// Whether the next click on the drawing takes the color of a key.
    takes_color: bool,
    /// Which effects are in view.
    effect_filter: &'a EffectFilter,
    strings: &'static Strings,
}

/// Tells whether the page shows the controls of the colors of single keys: those the user
/// asked for, else those of the stored effect `light`, on or off.
pub(crate) fn has_colors_in_view(light: Option<ShownLight>, asked: Option<LightsView>) -> bool {
    match asked {
        Some(view) => view == LightsView::Colors,
        None => light.is_some_and(|shown| shown.light.effect == Some(StoredEffect::KeyColors)),
    }
}

/// Returns the brightness of the stored light `shown` of the keyboard `key`, for the first row
/// of its options.
pub(crate) fn brightness_slider(
    key: DeviceKey,
    can_change: bool,
    shown: ShownLight,
    strings: &Strings,
) -> Element<Msg> {
    brightness_element(short_percent_slider(
        shown.percent(),
        PercentSteps {
            last: 100 / shown.effects.brightness_step.max(1),
            zero_is_off: true,
        },
        can_change && !shown.asks_for_color() && !shown.is_unknown(),
        HeldKey::MovesOnce,
        move |percent| Msg::ChooseLight(key, shown.with_brightness(percent)),
        strings,
    ))
}

impl<'a> Page<'a> {
    /// Returns the colors of single keys if the page shows their controls: those the
    /// user asked for, else those of the stored effect, on or off.
    fn colors_in_view(self, shown: Option<ShownLight>) -> Option<&'a KeysState<'a>> {
        self.keys
            .filter(|keys| has_colors_in_view(shown, keys.shown))
    }

    /// Returns what the user should know about a light that the keyboard does not
    /// tell whole, or that is not the one in view.
    fn note(self, shown: ShownLight) -> Option<Banner<Msg>> {
        let strings = self.strings;
        if let Some(keys) = self.colors_in_view(Some(shown)) {
            return self.colors_note(keys, shown);
        }
        let text = if shown.asks_for_color() {
            strings.stored_color_unknown
        } else if shown.has_key_colors() {
            strings.stored_key_colors
        } else if shown.is_unknown() {
            strings.stored_light_unknown
        } else {
            return None;
        };
        Some(Banner::note(text))
    }

    /// Returns what the keyboard shows in place of the colors of `keys`, with the
    /// button that turns them on if there are any; `None` while it shows them.
    fn colors_note(self, keys: &KeysState<'_>, shown: ShownLight) -> Option<Banner<Msg>> {
        let strings = self.strings;
        let colors = keys.colors.as_ref()?;
        if shown.has_key_colors() {
            return None;
        }
        let now = match shown.light.effect {
            _ if !shown.light.is_on => strings.stored_shows_nothing.to_owned(),
            Some(effect) => (strings.stored_shows_effect)(effect_name(effect, strings)),
            None => strings.stored_shows_unknown.to_owned(),
        };
        let has_light = colors.has_light();
        let then = if has_light {
            strings.stored_colors_wait
        } else {
            strings.stored_no_colors
        };
        let mut text = format!("{now} {then}");
        if shown.light.color == StoredColor::Unknown
            && shown.options().is_some_and(|options| options.has_color)
        {
            text.push(' ');
            text.push_str(strings.stored_color_lost);
        }
        let note = Banner::note(text);
        Some(if has_light {
            note.button(strings.turn_on, Msg::TurnKeyColorsOn(self.key))
        } else {
            note
        })
    }

    /// Returns the parts picked on the drawing. Where nothing can be changed they
    /// would only look as if.
    fn picked(self, keys: &KeysState<'a>) -> &'a BTreeSet<PartId> {
        const NONE: &BTreeSet<PartId> = &BTreeSet::new();
        if self.takes_settings {
            keys.selection.parts()
        } else {
            NONE
        }
    }

    /// Returns the picker for the colors of the picked `keys`.
    fn keys_picker(self, keys: &KeysState<'a>, shown: Option<ShownLight>) -> KeysPicker<'a> {
        let picked = self.picked(keys);
        let known = keys.colors.as_ref().zip(shown);
        let target = ColorTarget {
            device: self.key,
            place: ColorPlace::StoredKeys(Arc::new(picked.clone())),
        };
        let last = self.last_fills.get(place_of(&target));
        let blend = keys.colors.as_ref().map(|colors| {
            let color_of = |part| colors.color_of(part);
            BlendShown::of(
                self.gradient,
                self.own_gradient,
                last,
                keys.layout,
                picked,
                color_of,
            )
        });
        let blend = blend.unwrap_or_default();
        let unknown = CurrentColor {
            selected: None,
            start: start_color(None, self.last_color),
        };
        let one_color = ColorPicker {
            target,
            current: known.map_or(unknown, |(colors, shown)| {
                shown.color_of_keys(colors, picked, blend.own(), self.last_color)
            }),
            last_colors: self.last_colors,
            pick: self.pick,
            enabled: self.can_change && known.is_some(),
            held: HeldKey::MovesOnce,
            from_key: Some(self.takes_color),
        };
        // The picker is about the colors, but nothing is marked that is not seen.
        let is_seen = shown.is_some_and(ShownLight::has_key_colors);
        KeysPicker {
            layout: keys.layout,
            one_color,
            gradient: self.gradient,
            own_gradient: self.own_gradient,
            edit: self.blend,
            shown: BlendShown {
                in_keys: blend.in_keys && is_seen,
                ..blend
            },
        }
    }

    /// Returns the picker with the color of the picked `keys` and the brightness of
    /// the light that the keyboard shows.
    fn colors_group(self, keys: &KeysState<'a>, shown: Option<ShownLight>) -> Element<Msg> {
        let strings = self.strings;
        let for_keys = self.keys_picker(keys, shown);
        let has_several = for_keys.shown.has_several_colors;
        let help = help_button(
            HelpTopic::KeyColors,
            (strings.help_for)(strings.effect_colors),
            strings.key_colors_hint,
            self.help,
        );
        let head = self.views_head(
            shown,
            LightsView::Colors,
            // It is about picking.
            self.takes_settings
                .then(|| Element::from(help).key("colors help")),
        );
        let picking = self.picking(keys, shown);
        // Where nothing can ever be picked there is nothing to pick with.
        let groups = if self.takes_settings {
            picking.groups(has_several, strings)
        } else {
            muted(purpose_text(has_several, strings))
        };
        Group::new()
            .child(head)
            .child(groups)
            .child(for_keys.view(strings))
            .into()
    }

    /// Returns the message for a choice that makes the light `light`. Nothing is
    /// sent if it is that already.
    const fn choose(self, light: StoredLight) -> Msg {
        Msg::ChooseLight(self.key, light)
    }

    /// Returns the picker for the color of `shown`. One that the keyboard does not
    /// tell starts from the last color, and choosing even that one sends it.
    fn color_picker(&self, shown: ShownLight) -> ColorPicker<'_> {
        ColorPicker {
            target: ColorTarget {
                device: self.key,
                place: ColorPlace::StoredLight,
            },
            current: shown.current_color(self.last_color),
            last_colors: self.last_colors,
            pick: self.pick,
            enabled: self.can_change,
            held: HeldKey::MovesOnce,
            from_key: None,
        }
    }

    /// Returns what is picked of `keys` on the drawing.
    fn picking(self, keys: &KeysState<'a>, shown: Option<ShownLight>) -> Picking<'a> {
        let selection = keys.selection;
        Picking {
            layout: keys.layout,
            selection,
            shows_undo: self.colors_in_view(shown).is_some() && selection.can_undo(),
            takes_color: self.takes_color,
            enabled: self.can_change && keys.colors.is_some() && shown.is_some(),
        }
    }

    /// Returns the first line of the group of a keyboard that stores a color for each key, with
    /// `view` chosen, the brightness of `shown` and the `help` of the view, if it has one.
    fn views_head(
        self,
        shown: Option<ShownLight>,
        view: LightsView,
        help: Option<Element<Msg>>,
    ) -> Element<Msg> {
        let brightness =
            shown.map(|shown| brightness_slider(self.key, self.can_change, shown, self.strings));
        views_head(STORED_VIEWS, view, brightness, help, self.strings)
    }

    /// Returns the drawing of the keyboard. It is not lit while the
    /// keyboard shows colors that the app does not know, and moves only while the
    /// keyboard is there.
    /// While the user drags a color, it is the one that the keyboard gets then.
    /// The colors of single keys stand still and are always bright.
    fn drawing(self, layout: &'static KeyboardLayout, shown: Option<ShownLight>) -> Drawing {
        let shown = shown.map(|shown| match self.color_picker(shown).preview() {
            Some(color) => ShownLight {
                light: shown.with_color(StoredColor::One(color)),
                ..shown
            },
            None => shown,
        });
        let is_known = |shown: &ShownLight| !shown.light.is_on || shown.options().is_some();
        let scene = shown.filter(is_known).map(|shown| StoredScene {
            layout,
            light: shown.light,
        });
        let still = scene.map(|scene| stored_picture(scene, Duration::ZERO).frame);
        let Some(keys) = self.keys else {
            let map = lights_map(layout, still.as_ref(), &BTreeSet::new(), self.strings);
            return plain_drawing(self.moving(map, scene));
        };
        let in_view = self.colors_in_view(shown).is_some();
        let map = |frame| lights_map(layout, frame, self.picked(keys), self.strings);
        let map = if in_view || shown.is_some_and(ShownLight::has_key_colors) {
            map(self.keys_picture(keys, shown).as_ref())
        } else {
            self.moving(map(still.as_ref()), scene)
        };
        if !self.takes_settings {
            return plain_drawing(map);
        }
        self.picking(keys, shown).drawing(map)
    }

    /// Returns `map` with the light of `scene` moving on it while the keyboard is
    /// there and lit.
    fn moving(self, map: PartMap, scene: Option<StoredScene<'static>>) -> PartMap {
        match scene {
            Some(scene) if self.is_connected && scene.light.is_on => {
                // A picture that another one follows is of an effect that moves.
                let moves = stored_picture(scene, Duration::ZERO).next_in.is_some();
                map.moving(stored_preview(scene)).moving_colors(|_| moves)
            }
            _ => map,
        }
    }

    /// Returns the picture of the colors of `keys` once they are read, with the color
    /// that the user drags on the picked ones.
    fn keys_picture(self, keys: &KeysState<'a>, shown: Option<ShownLight>) -> Option<LightFrame> {
        let colors = keys.colors.as_ref()?;
        let dragged = self.keys_picker(keys, shown).preview();
        Some(dragged.map_or_else(
            || colors.frame(),
            |dragged| colors.clone().with(dragged).frame(),
        ))
    }

    /// Returns the group with the effects and what the one of `shown` has to choose.
    fn light_group(self, shown: Option<ShownLight>) -> Element<Msg> {
        let strings = self.strings;
        let help = help_button(
            HelpTopic::StoredEffects,
            (strings.help_for)(strings.effect),
            strings.stored_effects_hint,
            self.help,
        );
        let head = if self.keys.is_some() {
            self.views_head(
                shown,
                LightsView::Effect,
                Some(Element::from(help).key("effects help")),
            )
        } else {
            let title = Label::new(strings.effect).role(TextRole::SectionTitle);
            let brightness = shown
                .map(|shown| brightness_slider(self.key, self.can_change, shown, self.strings));
            let brightness = brightness.unwrap_or_else(Element::spacer);
            titled_row(vec![title.into(), brightness, help.into()])
        };
        let options = shown.map(|shown| {
            let colors = if shown.has_color() {
                self.color_rows(shown)
            } else {
                Vec::new()
            };
            effect_options(self.movement_rows(shown), colors)
        });
        let rows = std::iter::once(self.tiles(shown)).chain(options);
        Group::new()
            .child(head)
            .child(Element::column(rows.collect()).spacing(Space::M))
            .into()
    }

    /// Returns the tiles of the effects. The pictures on them have the colors of
    /// `shown`, but are always bright.
    fn tiles(self, shown: Option<ShownLight>) -> Element<Msg> {
        let strings = self.strings;
        let works = self.can_change && shown.is_some_and(|shown| !shown.asks_for_color());
        let chosen = shown.and_then(|shown| shown.light.effect);
        let shown = shown.unwrap_or(ShownLight::new(NEVER_READ, self.effects));
        let map = self.layout.map(|layout| (tile_map(layout), layout));
        let effects = self.effects.effects.iter().map(|options| {
            let light = shown.with_effect(options);
            let name = effect_name(options.effect, strings);
            let tile = match map.clone() {
                Some((map, layout)) => {
                    let light = StoredLight {
                        brightness: Brightness::FULL,
                        color: if shown.asks_for_color() {
                            StoredColor::Unknown
                        } else {
                            light.color
                        },
                        ..light
                    };
                    let scene = StoredScene { layout, light };
                    effect_tile(
                        (map, layout),
                        stored_preview(scene),
                        scene.even_round(),
                        name,
                    )
                }
                None => Tile::new(Glyph::LIGHTING, name),
            };
            let group = if options.effect.follows_keys() {
                EffectGroup::Keys
            } else {
                EffectGroup::Own
            };
            let topic = HelpTopic::StoredEffect(options.effect);
            let help = help_button(
                topic,
                (strings.help_for)(name),
                effect_help(options.effect, strings),
                self.help,
            );
            ShownEffect {
                name,
                group,
                tile: tile.help(help.sign(group.sign())),
                msg: self.choose(light),
            }
        });
        let effects = effects.collect();
        let effects_box = EffectsBox {
            map: map.map(|(map, _)| map),
            chosen: chosen.map(|effect| effect_name(effect, strings)),
            filter: self.effect_filter,
            enabled: works,
            held: HeldKey::MovesOnce,
            strings,
        };
        effects_box.with(effects)
    }

    /// Returns the rows for how the effect moves.
    fn movement_rows(self, shown: ShownLight) -> Vec<Element<Msg>> {
        let strings = self.strings;
        let works = self.can_change && !shown.asks_for_color();
        // The page does not live as long as the controls.
        let key = self.key;
        let mut rows = Vec::new();
        let Some(options) = shown.options() else {
            return rows;
        };
        if options.has_speed {
            let speeds = LightSpeed::ALL;
            let at = speeds.iter().position(|&speed| speed == shown.light.speed);
            let steps = Steps::new(at.unwrap_or_default(), speeds.len(), move |at| {
                let speed = speeds.get(at).copied().unwrap_or(LightSpeed::DEFAULT);
                let light = StoredLight {
                    speed,
                    ..shown.on()
                };
                Msg::ChooseLight(key, light)
            });
            let level = (strings.level_of)(at.unwrap_or_default() + 1, speeds.len());
            let mut steps = Element::from(steps.enabled(works));
            if at.is_some() {
                steps = steps.told_value(level);
            }
            rows.push(named_row(strings.effect_speed, steps, works));
        }
        if !options.directions.is_empty() {
            let directions = options.directions.iter();
            let choices = directions.clone().map(|&direction| {
                let light = StoredLight {
                    direction: Some(direction),
                    ..shown.on()
                };
                let name = direction_name(options.effect, direction, strings);
                (name.to_owned(), self.choose(light))
            });
            let at = directions
                .clone()
                .position(|&direction| Some(direction) == shown.light.direction);
            let choices = Choices::new(choices, at.unwrap_or(usize::MAX)).enabled(works);
            let choices = HeldKey::MovesOnce.choices(choices);
            rows.push(named_row(strings.effect_direction, choices.into(), works));
        }
        rows
    }

    /// Returns the rows that choose the rainbow or one color.
    fn color_rows(self, shown: ShownLight) -> Vec<Element<Msg>> {
        let strings = self.strings;
        let color = shown.light.color;
        let kinds = [
            (strings.wave_rainbow, StoredColor::Rainbow),
            (strings.stored_one_color, StoredColor::One(self.last_color)),
        ]
        .map(|(name, color)| (name.to_owned(), self.choose(shown.with_color(color))));
        let at = match color {
            StoredColor::Rainbow => 0,
            StoredColor::One(_) => 1,
            StoredColor::Unknown => usize::MAX,
        };
        let kinds = Choices::new(kinds, at).enabled(self.can_change);
        let kinds = HeldKey::MovesOnce.choices(kinds);
        let mut rows = vec![named_row(
            strings.effect_colors,
            kinds.into(),
            self.can_change,
        )];
        if color == StoredColor::Rainbow {
            return rows;
        }
        rows.push(self.color_picker(shown).view(strings));
        rows
    }
}

/// Returns `color` as it is sent: all colors where the keyboard does not tell one.
const fn told(color: StoredColor) -> StoredColor {
    match color {
        StoredColor::Unknown => StoredColor::Rainbow,
        color => color,
    }
}

/// Returns what `direction` is called. What turns goes around, not to a side.
const fn direction_name(
    effect: StoredEffect,
    direction: Direction,
    strings: &Strings,
) -> &'static str {
    match (effect, direction) {
        (StoredEffect::Rotating, Direction::Right) => strings.direction_counterclockwise,
        (StoredEffect::Rotating, Direction::Left) => strings.direction_clockwise,
        (_, Direction::Right) => strings.direction_right,
        (_, Direction::Left) => strings.direction_left,
        (_, Direction::Up) => strings.direction_up,
        (_, Direction::Down) => strings.direction_down,
    }
}

pub(crate) const fn effect_name(effect: StoredEffect, strings: &Strings) -> &'static str {
    match effect {
        StoredEffect::Static => strings.effect_static,
        StoredEffect::Wave => strings.effect_wave,
        StoredEffect::Breathing => strings.effect_breathing,
        StoredEffect::ColorCycle => strings.effect_color_cycle,
        StoredEffect::Stars => strings.effect_stars,
        StoredEffect::Snow => strings.effect_snow,
        StoredEffect::Tilt => strings.effect_tilt,
        StoredEffect::Fountain => strings.effect_fountain,
        StoredEffect::Curtain => strings.effect_curtain,
        StoredEffect::Rotating => strings.effect_rotating,
        StoredEffect::Pulsating => strings.effect_pulsating,
        StoredEffect::Flowing => strings.effect_flowing,
        StoredEffect::Shuttle => strings.effect_shuttle,
        StoredEffect::Colorful => strings.effect_colorful,
        StoredEffect::KeyLight => strings.effect_key_light,
        StoredEffect::KeyDark => strings.effect_key_dark,
        StoredEffect::Rings => strings.effect_ripple,
        StoredEffect::Explode => strings.effect_along_row,
        StoredEffect::Launch => strings.effect_two_bars,
        // Never a tile: it is no effect that a keyboard lists.
        StoredEffect::KeyColors => strings.effect_colors,
    }
}

/// Returns the explanation of `effect`: what one sees, and where it runs.
fn effect_help(effect: StoredEffect, strings: &Strings) -> String {
    let what = match effect {
        StoredEffect::Static => strings.stored_static_hint,
        StoredEffect::Wave => strings.stored_wave_hint,
        StoredEffect::Breathing => strings.stored_breathing_hint,
        StoredEffect::ColorCycle => strings.stored_color_cycle_hint,
        StoredEffect::Stars => strings.stored_stars_hint,
        StoredEffect::Snow => strings.stored_snow_hint,
        StoredEffect::Tilt => strings.stored_tilt_hint,
        StoredEffect::Fountain => strings.stored_fountain_hint,
        StoredEffect::Curtain => strings.stored_curtain_hint,
        StoredEffect::Rotating => strings.stored_rotating_hint,
        StoredEffect::Pulsating => strings.stored_pulsating_hint,
        StoredEffect::Flowing => strings.stored_flowing_hint,
        StoredEffect::Shuttle => strings.stored_shuttle_hint,
        StoredEffect::Colorful => strings.stored_colorful_hint,
        StoredEffect::KeyLight => strings.stored_key_light_hint,
        StoredEffect::KeyDark => strings.stored_key_dark_hint,
        StoredEffect::Rings => strings.stored_rings_hint,
        StoredEffect::Explode => strings.stored_along_row_hint,
        StoredEffect::Launch => strings.stored_two_bars_hint,
        StoredEffect::KeyColors => strings.stored_key_colors,
    };
    let runs = strings.stored_runs_hint;
    if effect.follows_keys() {
        let (start, example) = (strings.follows_keys_hint, strings.stored_example_hint);
        format!("{start} {what}\n{runs} {example}")
    } else {
        format!("{what}\n{runs}")
    }
}
