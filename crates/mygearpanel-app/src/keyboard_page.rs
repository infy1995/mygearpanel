//! The settings of the selected keyboard on the main page.
//!
//! Composes `mygearpanel_ui` widgets only; every text comes from `Strings`.
//! When the keyboard is not connected, controls stay visible and disabled.

use std::collections::BTreeSet;
use std::sync::Arc;

use mygearpanel_core::{
    Brightness, BrightnessControl, DebounceLevel, Direction, KeyboardLayout, KeyboardPart,
    LightFrame, Lighting, PartId, PartKind, PartLabel, PartName, Place, RgbColor, Setting,
    SettingKind, SleepTime,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    Button, Choices, EDGE_LIGHTS_BODY_MARGIN, Group, HelpButton, KEYS_BODY_MARGIN, Label, MapPart,
    MapPick, PartMap, PixelScreen, Switch, Toggles,
};
use mygearpanel_ui::{Color, DrawingRoom, Element, Length, Rect, Size, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::blend_picker::{BlendEdit, BlendShown, KeysPicker};
use crate::color_picker::{
    ColorPick, ColorPicker, ColorPlace, ColorTarget, CurrentColor, color_name,
};
use crate::control::{ControlChange, ControlConfig, Source};
use crate::device_page::TabContent;
use crate::devices::DeviceView;
use crate::effects::{
    EdgeLight, EffectKind, LightEffect, Scene, Speed, WaveColors, has_edge_lights,
};
use crate::effects_box::{EffectFilter, EffectGroup, EffectsBox, ShownEffect};
use crate::gradient::Gradient;
use crate::indicators::{Indicator, IndicatorStates};
use crate::key_names::{full_name, told_name};
use crate::key_test::KeyTest;
use crate::light_preview::{
    Presses, effect_tile, preview as moving_lights, still_lights, tile_map,
};
use crate::oled::{MAX_ACTIVE_METRICS, OledConfig, OledInterval, OledMetric, OledPicture};
use crate::own_keys::{LastFills, place_of};
use crate::part_colors::{Picking, common_color, views_head};
use crate::scan_codes::scan_code_of;
use crate::selection::Selection;
use crate::setting_rows::{
    HeldKey, PercentSteps, brightness_element, halves, named_row, percent_row,
    short_percent_slider, short_rows, titled_row, with_help,
};
use crate::settings_store::DeviceKey;

/// How much of its width the ring of a wheel is thick.
const RING_PART: f32 = 1.0 / 7.0;

/// What the indicator of Caps Lock is called, the same in every language.
const CAPS_LOCK: &str = "Caps Lock";

/// What a small screen on a drawing says, the same in every language.
const SCREEN: &str = "OLED";

/// The place of the sample of a key, in the unit of a layout: a letter key is 100
/// wide, Caps Lock is wider.
const KEY_SAMPLE: (u16, u16) = (175, 100);

/// What the tabs of a keyboard need besides the device.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TabState<'a> {
    /// The test of the keys whose looks the drawing keeps.
    pub tested: Option<&'a KeyTest>,
    /// Whether Windows shows animations.
    pub shows_animations: bool,
    /// The explanation that is open.
    pub help: Option<HelpTopic>,
    /// Where the user is on the picker for a color.
    pub pick: Option<&'a ColorPick>,
    /// The colors used last.
    pub last_colors: &'a [RgbColor],
    /// The blend used last.
    pub gradient: &'a Gradient,
    /// The last blend that is no theme.
    pub own_gradient: Option<&'a Gradient>,
    /// How the user filled whole keyboards last.
    pub last_fills: &'a LastFills,
    /// Where the user is on it.
    pub blend: &'a BlendEdit,
    /// Whether the next click on the drawing takes the color of a key.
    pub takes_color: bool,
    /// Which effects are in view.
    pub effect_filter: &'a EffectFilter,
}

/// Color offered when the user first switches from onboard to static lighting.
pub(crate) const DEFAULT_STATIC_COLOR: RgbColor = RgbColor::new(0x00, 0xCC, 0xFF);

/// Lighting state currently displayed on the keyboard page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LightingState {
    /// Active mode (onboard or static color).
    pub mode: Lighting,
    /// Color that the user chooses (recalled across mode switches).
    pub color: RgbColor,
    /// Brightness percentage (`0..=100`).
    pub brightness: Brightness,
}

/// Returns the saved lighting mode of `view`, if any.
pub(crate) fn lighting(view: &DeviceView) -> Option<Lighting> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::Lighting(lighting) => Some(*lighting),
        _ => None,
    })
}

/// Returns the saved brightness of `view`, if any.
pub(crate) fn brightness(view: &DeviceView) -> Option<Brightness> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::Brightness(brightness) => Some(*brightness),
        _ => None,
    })
}

/// Returns the sleep time that `view` reported, if any.
pub(crate) fn sleep(view: &DeviceView) -> Option<SleepTime> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::Sleep(time) => Some(*time),
        _ => None,
    })
}

/// Returns the debounce level that the keyboard `view` reported.
pub(crate) fn debounce(view: &DeviceView) -> Option<DebounceLevel> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::Debounce(level) => Some(*level),
        _ => None,
    })
}

/// Returns the explanation of computer control that fits what `view` hands over.
pub(crate) fn control_hint(view: &DeviceView, strings: &Strings) -> &'static str {
    if view.control.is_some_and(|can| can.keys) {
        strings.controlled_by_hint
    } else {
        strings.controlled_by_lights_hint
    }
}

/// Returns the group that stands in for what works only while MyGearPanel
/// controls the keyboard `view`, with the button that starts that.
pub(crate) fn take_over_group(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let button = Button::primary(strings.take_control);
    let button = if view.connection.is_some() {
        button.on_click(Msg::ChangeControl(
            view.key,
            ControlChange::Source(Source::App),
        ))
    } else {
        button
    };
    let row = titled_row(vec![
        Label::new(strings.keyboard_in_control).into(),
        Element::from(help_button(
            HelpTopic::Control,
            (strings.help_for)(strings.controlled_by),
            control_hint(view, strings),
            help,
        ))
        .key("control help"),
        Element::spacer(),
        button.into(),
    ]);
    Group::new().child(row).into()
}

/// Which controls the group below the drawing of the lights shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightsView {
    /// The colors of the keys.
    Colors,
    /// The effect and its options.
    Effect,
    /// The keys that show a state.
    Indicators,
}

/// What the page shows of the lights of a keyboard that MyGearPanel controls.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ControlledLights<'a> {
    /// The choices of the user.
    pub control: &'a ControlConfig,
    /// The parts picked on the drawing.
    pub selection: &'a Selection,
    /// The controls the user asked for; without that, those of what the
    /// lights do now.
    pub shown: Option<LightsView>,
    /// What the indicators show now; all off while nobody knows.
    pub states: IndicatorStates,
    /// The pressed keys that an effect on the drawing answers.
    pub presses: Presses<'a>,
    /// Which color of an effect with two the user changes: the first (0) or the
    /// second one.
    pub slot: usize,
    /// The number of the profile that `control` is.
    pub profile: usize,
    /// Whether the keyboard has lights that are not keys (edge, logo, wheel).
    pub has_edge: bool,
}

impl ControlledLights<'_> {
    /// Tells whether the lights show something else than the user's colors.
    fn has_effect(&self) -> bool {
        self.control.effect.kind != EffectKind::Static
            || (self.has_edge && self.control.edge == EdgeLight::Rainbow)
    }

    /// Tells whether the drawing shows the effect: the user's own colors stand
    /// still while they are being chosen.
    pub fn shows_effect(&self) -> bool {
        self.view() != LightsView::Colors && self.has_effect()
    }

    /// Returns what the color that the user picks on the keyboard is for.
    pub fn parts_target(&self, device: DeviceKey) -> ColorTarget {
        let place = ColorPlace::Parts(self.profile, Arc::new(self.selection.parts().clone()));
        ColorTarget { device, place }
    }

    /// Returns what the color `slot` of the effect is for.
    const fn effect_target(&self, device: DeviceKey, slot: usize) -> ColorTarget {
        let place = ColorPlace::Effect(self.profile, slot);
        ColorTarget { device, place }
    }

    /// Returns the controls that the page shows.
    pub fn view(&self) -> LightsView {
        self.shown.unwrap_or(if self.has_effect() {
            LightsView::Effect
        } else {
            LightsView::Colors
        })
    }
}

/// Returns the lighting tab content of `view`. While a keyboard that MyGearPanel can control
/// controls itself, it still offers its own lighting or brightness below the
/// button to take over.
pub(crate) fn lighting_tab(
    view: &DeviceView,
    lighting_state: LightingState,
    controlled: Option<ControlledLights<'_>>,
    state: TabState<'_>,
    strings: &'static Strings,
) -> TabContent {
    let enabled = view.connection.is_some();
    let brightness = lighting_state.brightness;
    if let Some((lights, layout)) = controlled
        .filter(|lights| lights.control.source == Source::App)
        .zip(view.layout)
    {
        return TabContent {
            drawing: Some(lights_drawing(view, layout, lights, state, strings)),
            ..TabContent::new([lights_group(
                view, layout, lights, brightness, state, strings,
            )])
        };
    }
    let take_over = controlled.and(view.layout);
    let take_over = take_over.map(|_| take_over_group(view, state.help, strings));
    let own = if view.supported.contains(&SettingKind::Lighting) {
        lighting_group(view, lighting_state, enabled, state, strings)
    } else {
        brightness_group(view, brightness, enabled, strings)
    };
    let drawing = view.layout.map(|layout| {
        // While the user drags a color, it is the one that the keyboard gets then.
        let mut drawn = lighting_state;
        if let Lighting::Static(color) = &mut drawn.mode
            && let Some(dragged) = state
                .pick
                .and_then(|pick| pick.preview(&static_target(view), *color))
        {
            *color = dragged;
        }
        let frame = one_color_frame(drawn);
        plain_drawing(lights_map(
            layout,
            frame.as_ref(),
            &BTreeSet::new(),
            strings,
        ))
    });
    TabContent {
        drawing,
        ..TabContent::new(take_over.into_iter().chain(own))
    }
}

/// Returns the content of the tab "Display" of `view`. A keyboard with a drawing also has one
/// of the display with the `picture` that MyGearPanel drew last.
pub(crate) fn oled_tab(
    view: &DeviceView,
    (config, picture): (&OledConfig, Option<&OledPicture>),
    state: TabState<'_>,
    strings: &Strings,
) -> TabContent {
    let screen = view.layout.and(view.capabilities.oled).map(|oled| {
        let screen = PixelScreen::new(oled.width, oled.height)
            .picture(picture.map(|picture| picture.dots.as_slice()));
        // In a row, so it keeps its width.
        Element::row(vec![screen.into(), Element::spacer()])
    });
    let enabled = view.connection.is_some();
    TabContent::new([oled_group(
        view, config, screen, enabled, state.help, strings,
    )])
}

/// Returns the group of a keyboard whose lights only have a brightness, once
/// that is known.
fn brightness_group(
    view: &DeviceView,
    shown: Brightness,
    enabled: bool,
    strings: &Strings,
) -> Option<Element<Msg>> {
    brightness(view)?;
    let control = brightness_control(view.key, shown, enabled, strings);
    Some(Group::new().title(strings.lighting).child(control).into())
}

/// Returns the lights of a keyboard which all have the color of `state`. `None` for the colors
/// that the keyboard shows by itself, which are not known.
fn one_color_frame(state: LightingState) -> Option<LightFrame> {
    match state.mode {
        Lighting::Static(color) => Some(LightFrame::filled(color.scale(seen(state.brightness)))),
        Lighting::Onboard => None,
    }
}

/// Returns the lights of a keyboard for a tab that is not about them: always the same picture,
/// so no light moves there and none follows what the user types. No part is dark that has a
/// color. `None` while the colors are not known.
pub(crate) fn still_frame(
    layout: &'static KeyboardLayout,
    state: LightingState,
    control: Option<&ControlConfig>,
) -> Option<LightFrame> {
    if let Some(control) = control.filter(|control| control.source == Source::App) {
        let ControlConfig { effect, edge, .. } = *control;
        let scene = Scene {
            layout,
            effect,
            edge,
        };
        return Some(still_lights(scene, &control.frame(layout)));
    }
    let least = Brightness::new(1).unwrap_or(Brightness::FULL);
    one_color_frame(LightingState {
        brightness: state.brightness.max(least),
        ..state
    })
}

/// Returns what the one color of the keyboard `view` is for.
const fn static_target(view: &DeviceView) -> ColorTarget {
    ColorTarget {
        device: view.key,
        place: ColorPlace::Static,
    }
}

/// The drawing of a device and the room that it needs, for
/// [`Element::workbench`].
pub(crate) type Drawing = (Element<Msg>, DrawingRoom);

/// Returns `map` as a drawing on which nothing can be picked, so it is no stop for the Tab key
/// and shows no names.
pub(crate) fn plain_drawing(map: PartMap) -> Drawing {
    let proportion = map.proportion();
    (map.into(), proportion.into())
}

/// Returns how bright a light with `brightness` looks on a monitor: a light at a
/// quarter of its power looks about half as bright as at full power.
fn seen(brightness: Brightness) -> Brightness {
    let percent = (u32::from(brightness.get()) * 100).isqrt();
    let percent = u8::try_from(percent).ok();
    percent
        .and_then(|percent| Brightness::new(percent).ok())
        .unwrap_or(brightness)
}

/// Returns the drawing of a keyboard whose lights have the colors of `frame`,
/// if they are known, with the parts of `picked` marked.
pub(crate) fn lights_map(
    layout: &'static KeyboardLayout,
    frame: Option<&LightFrame>,
    picked: &BTreeSet<PartId>,
    strings: &'static Strings,
) -> PartMap {
    let parts = layout.parts().map(|part| {
        map_part(layout, part, strings)
            .light(frame.map(|frame| ui_color(frame.color(part.id))))
            .selected(picked.contains(&part.id))
    });
    let map = keyboard_map(layout, parts.collect()).scenery(unlit_outlines(layout, strings));
    map.told_colors(move |color| color_name(RgbColor::new(color.r, color.g, color.b), strings))
}

/// Returns the outlines of the parts without a light, for a drawing of the lights.
pub(crate) fn unlit_outlines(layout: &KeyboardLayout, strings: &Strings) -> Vec<MapPart> {
    let parts = layout.unlit.iter();
    parts.map(|part| face_of(part, strings)).collect()
}

pub(crate) const fn ui_color(color: RgbColor) -> Color {
    Color::rgba(color.r, color.g, color.b, 255)
}

/// Returns the drawing of `layout` with `parts` on it.
pub(crate) fn keyboard_map(layout: &KeyboardLayout, parts: Vec<MapPart>) -> PartMap {
    let margin = if has_edge_lights(layout) {
        EDGE_LIGHTS_BODY_MARGIN
    } else {
        KEYS_BODY_MARGIN
    };
    let (width, height) = layout.size;
    let map = PartMap::new(Size::new(f32::from(width), f32::from(height)), parts);
    match layout.screen {
        Some(screen) => map.screen(map_rect(screen), SCREEN),
        None => map,
    }
    .body(margin)
}

/// A drawing to pick parts on.
#[derive(Debug)]
pub(crate) struct PickingMap {
    /// The drawing, with the picked parts marked.
    pub map: PartMap,
    /// Where the arrow keys are on it.
    pub cursor: Option<usize>,
    /// Whether Escape has something to drop.
    pub has_pick: bool,
    /// Whether parts can be picked now.
    pub enabled: bool,
    /// Whether a click on a part does something else than pick it.
    pub clicked_only: bool,
}

impl PickingMap {
    /// Returns the drawing as the element `key`, which sends what `msg` makes of each
    /// pick. While nothing can be picked it looks the same.
    pub fn view(self, key: &str, msg: fn(MapPick) -> Msg) -> Drawing {
        if !self.enabled {
            return plain_drawing(self.map);
        }
        let (proportion, has_pick) = (self.map.proportion(), self.has_pick);
        let map = self.map.cursor(self.cursor);
        let map = if self.clicked_only {
            map.clicked_only()
        } else {
            map
        };
        let map = map.on_pick(move |pick| (pick != MapPick::Clear || has_pick).then(|| msg(pick)));
        (map.key(key), proportion.into())
    }
}

/// Returns `place` on a drawing of a keyboard.
pub(crate) fn map_rect(place: Place) -> Rect {
    Rect::new(
        f32::from(place.x),
        f32::from(place.y),
        f32::from(place.width),
        f32::from(place.height),
    )
}

/// Returns `part` of a keyboard as a part of its drawing, which goes down while the user
/// holds the key. What has a common sign shows it in place of its name.
pub(crate) fn map_part(layout: &KeyboardLayout, part: &KeyboardPart, strings: &Strings) -> MapPart {
    let face = face_of(part, strings).pressed_by(scan_code_of(part));
    // The lights on the edge are no parts with a name of their own, so they are told with
    // a number.
    if part.kind == PartKind::Edge {
        let mut edges = layout.parts().filter(|other| other.kind == PartKind::Edge);
        let number = edges.position(|other| other.id == part.id).unwrap_or(0) + 1;
        face.says(&(strings.edge_light)(number))
    } else {
        face.titled(full_name(layout, part, strings))
            .called(told_name(layout, part, strings))
    }
}

/// Returns `part` as [`map_part`] draws it, but as something to look at only.
fn face_of(part: &KeyboardPart, strings: &Strings) -> MapPart {
    let rect = map_rect(part.place);
    match part.kind {
        PartKind::Edge => return MapPart::strip(rect),
        PartKind::Light if part.label != PartLabel::Named(PartName::WheelRing) => {
            return MapPart::strip(rect).named(part_label(part.label, strings));
        }
        _ => {}
    }
    let PartLabel::Named(name) = part.label else {
        return MapPart::new(rect, part_label(part.label, strings)).shorter(part.short);
    };
    if name == PartName::WheelRing {
        return MapPart::ring(rect, rect.width * RING_PART);
    }
    let shown = MapPart::new(rect, part_label(part.label, strings)).icon(part_glyph(name));
    match name {
        PartName::Wheel => shown.round(),
        PartName::VolumeRoller => shown.round_ends(),
        _ => shown,
    }
}

/// Returns the sign for `name`. A logo is no sign that everybody knows.
const fn part_glyph(name: PartName) -> Option<Glyph> {
    match name {
        PartName::Profile => Some(Glyph::PROFILE),
        PartName::Wheel => Some(Glyph::TURN),
        PartName::Lock => Some(Glyph::LOCK),
        PartName::Calculator => Some(Glyph::CALCULATOR),
        PartName::Mute => Some(Glyph::MUTE),
        PartName::VolumeDown => Some(Glyph::VOLUME_DOWN),
        PartName::VolumeUp => Some(Glyph::VOLUME_UP),
        PartName::Stop => Some(Glyph::STOP),
        PartName::Previous => Some(Glyph::PREVIOUS),
        PartName::Play => Some(Glyph::PLAY),
        PartName::Next => Some(Glyph::NEXT),
        PartName::VolumeRoller => Some(Glyph::VOLUME),
        PartName::WheelRing | PartName::Logo => None,
    }
}

/// Returns the name of a part of the drawing.
pub(crate) const fn part_label(label: PartLabel, strings: &Strings) -> &'static str {
    match label {
        PartLabel::Printed(text) => text,
        PartLabel::Named(name) => match name {
            PartName::Profile => strings.part_profile,
            PartName::Wheel => strings.wheel,
            PartName::WheelRing => strings.part_wheel_ring,
            PartName::Lock => strings.part_lock,
            PartName::Logo => strings.part_logo,
            PartName::Calculator => strings.part_calculator,
            PartName::Mute => strings.part_mute,
            PartName::VolumeDown => strings.volume_down,
            PartName::VolumeUp => strings.volume_up,
            PartName::Stop => strings.part_stop,
            PartName::Previous => strings.part_previous,
            PartName::Play => strings.part_play,
            PartName::Next => strings.part_next,
            PartName::VolumeRoller => strings.part_volume_roller,
        },
    }
}

/// Returns the color of the parts of `picked` on a keyboard that MyGearPanel
/// controls, or of all but the `own` keys if there are none.
pub(crate) fn color_of_parts(
    layout: &KeyboardLayout,
    control: &ControlConfig,
    picked: &BTreeSet<PartId>,
    own: &BTreeSet<PartId>,
) -> CurrentColor {
    common_color(layout, picked, own, control.color, |part| {
        control.color_of(part)
    })
}

/// Returns the drawing of the lights, to pick parts on it.
fn lights_drawing(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    lights: ControlledLights<'_>,
    state: TabState<'_>,
    strings: &'static Strings,
) -> Drawing {
    let ControlledLights {
        control,
        selection,
        states,
        ..
    } = lights;
    let enabled = view.connection.is_some();
    let picked = selection.parts();
    let preview = drawn_choice(view, layout, lights, state);
    let is_preview = preview.is_some();
    let drawn = preview.as_ref().unwrap_or(control);
    let indicators = control.indicators.clone();
    let cover = move |frame: &mut LightFrame| indicators.paint(layout, states, frame);
    let covered = |frame: &LightFrame| {
        let mut frame = frame.clone();
        cover(&mut frame);
        lights_map(layout, Some(&frame), picked, strings)
    };
    // An effect that moves runs on the keyboard, or on the drawing that shows it.
    let is_real = matches!(lights.presses, Presses::Real(_)) && !is_preview;
    let runs = enabled && (is_real || lights.shows_effect());
    let keys_move = runs && !drawn.effect.kind.is_still();
    let edge_moves = match drawn.edge {
        EdgeLight::Own => false,
        EdgeLight::Rainbow => runs,
        EdgeLight::LikeKeys => keys_move,
    };
    let map = match lights.presses {
        // The device worker sends the next picture, but not in a color that the
        // keyboard does not have yet.
        Presses::Real(picture) if !is_preview => covered(&picture.frame),
        presses => {
            let own = drawn.frame(layout);
            if lights.shows_effect() {
                let scene = Scene {
                    layout,
                    effect: drawn.effect,
                    edge: drawn.edge,
                };
                if !enabled {
                    return picking(lights, layout, state, enabled)
                        .drawing(covered(&still_lights(scene, &own)));
                }
                let has_samples = is_preview || matches!(presses, Presses::Samples);
                covered(&own).moving(moving_lights(scene, own, cover, has_samples))
            } else {
                covered(&own)
            }
        }
    };
    let map = map.moving_colors(move |index| {
        let part = layout.parts().nth(index);
        // The rainbow at the edge paints all that is no key, also the wheel and the logo.
        if part.is_some_and(|part| !crate::effects::is_key_part(layout, part)) {
            edge_moves
        } else {
            keys_move
        }
    });
    picking(lights, layout, state, enabled).drawing(map)
}

/// Returns what is picked on the drawing of `lights`.
fn picking<'a>(
    lights: ControlledLights<'a>,
    layout: &'static KeyboardLayout,
    state: TabState<'_>,
    enabled: bool,
) -> Picking<'a> {
    Picking {
        layout,
        selection: lights.selection,
        shows_undo: lights.selection.can_undo() && lights.view() == LightsView::Colors,
        takes_color: state.takes_color,
        enabled,
    }
}

/// Returns the choices of the user with the color that is being dragged, only for the
/// drawing; `None` without a drag.
fn drawn_choice(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    lights: ControlledLights<'_>,
    state: TabState<'_>,
) -> Option<ControlConfig> {
    let control = lights.control;
    if let Some(colors) = keys_picker(view, layout, lights, state).preview() {
        return Some(control.clone().with(ControlChange::PaintEach(colors)));
    }
    let pick = state.pick?;
    let colors = control.effect.shown_colors().into_iter().enumerate();
    colors.into_iter().find_map(|(slot, start)| {
        let color = pick.preview(&lights.effect_target(view.key, slot), start)?;
        let mut effect = control.effect;
        effect.colors[slot] = Some(color);
        Some(control.clone().with(ControlChange::Effect(effect)))
    })
}

/// Returns a button that works while `enabled`.
pub(crate) fn button_when(enabled: bool, name: &str, msg: Msg) -> Element<Msg> {
    let button = Button::secondary(name);
    if enabled {
        button.on_click(msg)
    } else {
        button
    }
    .into()
}

/// Returns the group with the controls of the colors, of the effect or of the
/// indicators, each as tall as it needs.
fn lights_group(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    lights: ControlledLights<'_>,
    brightness: Brightness,
    state: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let ControlledLights { control, .. } = lights;
    let help = state.help;
    let shown = lights.view();
    let indicators = offered_indicators(view, layout).next();
    let indicators = indicators.map(|_| LightsView::Indicators);
    let views = [LightsView::Colors, LightsView::Effect];
    let views = views.into_iter().chain(indicators);
    let picking = picking(lights, layout, state, view.connection.is_some());
    // By their names, so one that is open closes with its view.
    let help = match shown {
        LightsView::Colors => {
            let button = help_button(
                HelpTopic::KeyColors,
                (strings.help_for)(strings.effect_colors),
                strings.key_colors_hint,
                help,
            );
            Element::from(button).key("colors help")
        }
        LightsView::Effect => {
            let hint = if view.control.is_some_and(|can| can.typing) {
                strings.effects_hint
            } else {
                strings.effects_lights_hint
            };
            Element::from(help_button(
                HelpTopic::Effects,
                (strings.help_for)(strings.effect),
                hint,
                help,
            ))
            .key("effects help")
        }
        LightsView::Indicators => {
            let button = help_button(
                HelpTopic::Indicators,
                (strings.help_for)(strings.indicators),
                strings.indicators_hint,
                help,
            );
            Element::from(button).key("indicators help")
        }
    };
    let brightness = has_brightness(view).then(|| head_brightness(view, brightness, strings));
    let head = views_head(views, shown, brightness, Some(help), strings);
    let group = Group::new().child(head);
    match shown {
        LightsView::Colors => {
            let keys = keys_picker(view, layout, lights, state);
            group
                .child(picking.groups(keys.shown.has_several_colors, strings))
                .child(keys.view(strings))
        }
        LightsView::Effect => group.child(effect_rows(
            view,
            layout,
            lights,
            control.effect,
            state,
            strings,
        )),
        LightsView::Indicators => group.child(indicator_rows(view, layout, control, strings)),
    }
    .into()
}

/// Returns the indicators that work on the keyboard `view`.
fn offered_indicators(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
) -> impl Iterator<Item = Indicator> {
    let can = view.control.unwrap_or_default();
    let all = Indicator::ALL.into_iter();
    all.filter(move |indicator| indicator.is_offered(layout, can))
}

/// Returns a switch for each indicator that the keyboard has, after a sample of
/// its key as it looks then. Each is a group, so no switch is far from its name.
fn indicator_rows(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    control: &ControlConfig,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some();
    let row = |indicator: Indicator| {
        let part = indicator.part(layout)?;
        let part = layout.parts().find(|one| one.id == part)?;
        let name = match indicator {
            Indicator::CapsLock => CAPS_LOCK,
            Indicator::ShortcutLock => strings.shortcut_lock,
        };
        let is_on = control.indicators.has(indicator);
        let switch = Switch::new(name, is_on);
        let switch = if enabled {
            let change = ControlChange::Indicator(indicator, !is_on);
            switch.on_toggle(Msg::ChangeControl(view.key, change))
        } else {
            switch
        };
        let row = vec![
            key_sample(part, indicator.color(), enabled, strings),
            Element::from(switch).width(Length::Fill),
        ];
        Some(titled_row(row).key(name))
    };
    let rows = offered_indicators(view, layout).filter_map(row);
    short_rows(rows.collect())
}

/// Returns `part` of a keyboard alone, as the drawing shows it with a light of
/// `color`, but as wide as every other sample.
fn key_sample(
    part: &KeyboardPart,
    color: RgbColor,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let (width, height) = KEY_SAMPLE;
    let place = Place {
        x: 0,
        y: 0,
        width,
        height,
    };
    let key = face_of(&KeyboardPart { place, ..*part }, strings);
    let size = Size::new(f32::from(width), f32::from(height));
    let sample = PartMap::new(size, vec![key.light(Some(ui_color(color)))]);
    Element::from(sample.enabled(enabled)).width_from_theme(|theme| theme.metrics.key_sample_width)
}

/// Returns the group for the colors of what is picked.
fn keys_picker<'a>(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    lights: ControlledLights<'_>,
    tab: TabState<'a>,
) -> KeysPicker<'a> {
    let (control, picked) = (lights.control, lights.selection.parts());
    let (gradient, own_gradient) = (tab.gradient, tab.own_gradient);
    let color_of = |part| control.color_of(part);
    let target = lights.parts_target(view.key);
    let last = tab.last_fills.get(place_of(&target));
    let shown = BlendShown::of(gradient, own_gradient, last, layout, picked, color_of);
    KeysPicker {
        layout,
        one_color: ColorPicker {
            target,
            current: color_of_parts(layout, control, picked, shown.own()),
            last_colors: tab.last_colors,
            pick: tab.pick,
            enabled: view.can_change(),
            held: HeldKey::Repeats,
            from_key: Some(tab.takes_color),
        },
        gradient,
        own_gradient,
        edit: tab.blend,
        shown,
    }
}

/// Tells whether the keyboard `view`, which MyGearPanel controls, has a brightness.
pub(crate) fn has_brightness(view: &DeviceView) -> bool {
    brightness(view).is_some()
        || (view
            .capabilities
            .lighting
            .is_some_and(|caps| caps.brightness == BrightnessControl::StaticColorOnly)
            && view.supported.contains(&SettingKind::Brightness))
}

/// Tells whether the keyboard `view`, whose lighting is set on the keyboard itself, has a
/// brightness beside it.
pub(crate) fn has_lighting_brightness(view: &DeviceView) -> bool {
    let caps = view.capabilities.lighting;
    caps.is_some_and(|caps| caps.brightness.is_supported())
        && view.supported.contains(&SettingKind::Brightness)
}

/// Returns the brightness for the first row of the options.
pub(crate) fn head_brightness(
    view: &DeviceView,
    value: Brightness,
    strings: &Strings,
) -> Element<Msg> {
    let steps = PercentSteps {
        last: 100,
        zero_is_off: false,
    };
    let key = view.key;
    let set = set_brightness(key, value);
    let enabled = view.can_change();
    brightness_element(short_percent_slider(
        value.get(),
        steps,
        enabled,
        HeldKey::Repeats,
        set,
        strings,
    ))
}

/// Returns the RGB lighting and brightness group when the keyboard supports it.
fn lighting_group(
    view: &DeviceView,
    state: LightingState,
    enabled: bool,
    tab: TabState<'_>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let help = tab.help;
    let caps = view.capabilities.lighting?;
    if !view.supported.contains(&SettingKind::Lighting) {
        return None;
    }
    let key = view.key;
    let is_static = matches!(state.mode, Lighting::Static(_));

    let mut modes = Vec::new();
    if caps.onboard {
        modes.push((
            strings.lighting_onboard.to_owned(),
            Msg::ApplySetting(key, Setting::Lighting(Lighting::Onboard)),
        ));
    }
    if caps.static_color {
        modes.push((
            strings.lighting_static.to_owned(),
            Msg::ApplySetting(key, Setting::Lighting(Lighting::Static(state.color))),
        ));
    }
    let selected_mode = match (caps.onboard, is_static) {
        (true, true) => 1,
        _ => 0,
    };

    let colors = ColorPicker {
        target: static_target(view),
        current: CurrentColor {
            selected: is_static.then_some(state.color),
            start: state.color,
        },
        last_colors: tab.last_colors,
        pick: tab.pick,
        enabled: view.can_change() && is_static,
        held: HeldKey::Repeats,
        from_key: None,
    };
    let has_brightness = has_lighting_brightness(view);
    let modes = Choices::new(modes, selected_mode).enabled(enabled);
    if view.layout.is_some() && caps.static_color {
        let brightness =
            (is_static && has_brightness).then(|| head_brightness(view, state.brightness, strings));
        let brightness = brightness.unwrap_or_else(Element::spacer);
        let mut head = vec![modes.into(), brightness];
        if !is_static && view.control.is_none() {
            let text = Label::new(strings.keyboard_in_control).role(TextRole::Muted);
            head.push(text.into());
        }
        // A take-over group above this one has a help button too.
        head.push(
            Element::from(help_button(
                HelpTopic::Lighting,
                (strings.help_for)(strings.lighting),
                strings.lighting_hint,
                help,
            ))
            .key("lighting help"),
        );
        let mut group = Group::new().child(titled_row(head));
        if is_static {
            group = group.child(colors.view(strings).padding(Space::None, Space::Xs));
        }
        return Some(group.into());
    }

    let mut group = Group::new().title(strings.lighting).child(modes);
    if has_brightness {
        group = group.child(brightness_control(
            key,
            state.brightness,
            colors.enabled,
            strings,
        ));
    }
    if caps.static_color {
        group = group.child(colors.view(strings).padding(Space::None, Space::Xs));
    }
    Some(
        with_help(
            group,
            HelpTopic::Lighting,
            (strings.help_for)(strings.lighting),
            strings.lighting_hint,
            help,
        )
        .into(),
    )
}

/// Returns the tiles of the effects that work on the keyboard `view`, with
/// `effect` chosen.
fn effect_tiles(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    control: &ControlConfig,
    effect: LightEffect,
    state: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let change = move |effect| Msg::ChangeControl(key, ControlChange::Effect(effect));
    let own = control.frame(layout);
    let map = tile_map(layout);
    let can = view.control.unwrap_or_default();
    let offered = EffectKind::ALL
        .into_iter()
        .filter(|kind| can.typing || !kind.follows_keys());
    let effects = offered.map(|kind| {
        let name = effect_name(kind, strings);
        let effect = LightEffect { kind, ..effect };
        let scene = Scene {
            layout,
            effect,
            edge: EdgeLight::Own,
        };
        let mut own = own.clone();
        if kind.starts_from_own_colors() {
            // So small, the effect must stand out from the user's colors.
            for part in layout.parts() {
                let color = own.color(part.id);
                own.set(
                    part.id,
                    RgbColor::new(color.r / 2, color.g / 2, color.b / 2),
                );
            }
        }
        let lights = moving_lights(scene, own, |_| {}, true);
        let (drawing, round) = ((map.clone(), layout), scene.even_round());
        let group = if kind.follows_keys() {
            EffectGroup::Keys
        } else if kind.follows_sound() {
            EffectGroup::Sound
        } else {
            EffectGroup::Own
        };
        let topic = HelpTopic::Effect(kind);
        let help = help_button(
            topic,
            (strings.help_for)(name),
            effect_help(kind, strings),
            state.help,
        );
        ShownEffect {
            name,
            group,
            tile: effect_tile(drawing, lights, round, name).help(help.sign(group.sign())),
            msg: change(effect),
        }
    });
    let effects = effects.collect();
    let effects_box = EffectsBox {
        map: Some(map),
        chosen: Some(effect_name(effect.kind, strings)),
        filter: state.effect_filter,
        enabled: view.connection.is_some(),
        held: HeldKey::Repeats,
        strings,
    };
    effects_box.with(effects)
}

/// Returns the lighting effects, with `effect` chosen, and only the options
/// it has: how it moves, then its colors.
fn effect_rows(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    lights: ControlledLights<'_>,
    effect: LightEffect,
    state: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let ControlledLights { control, slot, .. } = lights;
    let key = view.key;
    let enabled = view.connection.is_some();
    let change = move |effect| Msg::ChangeControl(key, ControlChange::Effect(effect));
    let kinds = effect_tiles(view, layout, control, effect, state, strings);
    let choices = |options, selected: Option<usize>| {
        let choices = Choices::new(options, selected.unwrap_or(usize::MAX));
        choices.enabled(enabled).into()
    };
    // Where the layout has edge lights every effect has this one, so it is
    // always at the same place.
    let mut movement = Vec::new();
    if has_edge_lights(layout) {
        movement.push(edge_row(view, control.edge, strings));
    }
    let mut colors = Vec::new();
    let speeds = Speed::ALL.map(|speed| {
        let name = match speed {
            Speed::Slow => strings.speed_slow,
            Speed::Normal => strings.speed_normal,
            Speed::Fast => strings.speed_fast,
        };
        (name.to_owned(), change(LightEffect { speed, ..effect }))
    });
    let speed = Speed::ALL.iter().position(|&speed| speed == effect.speed);
    if effect.kind.has_speed() {
        movement.push(named_row(
            strings.effect_speed,
            choices(Vec::from(speeds), speed),
            enabled,
        ));
    }
    if effect.kind.has_direction() {
        let directions = Direction::ALL.map(|direction| {
            let name = match direction {
                Direction::Right => strings.direction_right,
                Direction::Left => strings.direction_left,
                Direction::Up => strings.direction_up,
                Direction::Down => strings.direction_down,
            };
            let msg = change(LightEffect {
                direction,
                ..effect
            });
            (name.to_owned(), msg)
        });
        let mut all = Direction::ALL.iter();
        let direction = all.position(|&direction| direction == effect.direction);
        movement.push(named_row(
            strings.effect_direction,
            choices(directions.into(), direction),
            enabled,
        ));
    }
    if effect.kind.has_rainbow() {
        let waves = WaveColors::ALL.map(|wave| {
            let name = match wave {
                WaveColors::Rainbow => strings.wave_rainbow,
                WaveColors::Two => strings.wave_two_colors,
            };
            let wave = Some(wave);
            (name.to_owned(), change(LightEffect { wave, ..effect }))
        });
        let shown = effect.shown_wave();
        let wave = WaveColors::ALL.iter().position(|&wave| wave == shown);
        colors.push(named_row(
            strings.effect_colors,
            choices(waves.into(), wave),
            enabled,
        ));
    }
    let shown = effect.shown_colors();
    let shown = &shown[..effect.color_count()];
    // Another effect may have fewer colors.
    let slot = slot.min(shown.len().saturating_sub(1));
    if let Some(&color) = shown.get(slot) {
        let picker = ColorPicker {
            target: lights.effect_target(key, slot),
            current: CurrentColor::one(color),
            last_colors: state.last_colors,
            pick: state.pick,
            enabled: view.can_change(),
            held: HeldKey::Repeats,
            from_key: None,
        };
        if shown.len() > 1 {
            let mut shown = shown.to_vec();
            shown[slot] = picker.preview().unwrap_or(color);
            colors.push(slot_row(effect.kind, &shown, slot, enabled, strings));
        }
        colors.push(picker.view(strings));
    }
    let options = effect_options(movement, colors);
    Element::column(vec![kinds, options]).spacing(Space::M)
}

/// Returns the options of an effect: the rows of how it moves, and beside or below them those
/// of its `colors`. One that has only one of them takes the whole width.
pub(crate) fn effect_options(
    movement: Vec<Element<Msg>>,
    colors: Vec<Element<Msg>>,
) -> Element<Msg> {
    if colors.is_empty() {
        return short_rows(movement);
    }
    let colors = Element::column(colors).spacing(Space::M);
    if movement.is_empty() {
        return colors;
    }
    let movement = Element::column(movement).spacing(Space::S);
    halves(movement, colors)
}

/// Returns the row that chooses which of the `colors` of the effect `kind` the
/// picker below them changes; `slot` is the chosen one.
fn slot_row(
    kind: EffectKind,
    colors: &[RgbColor],
    slot: usize,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let names = match kind {
        EffectKind::HeatMap => [strings.color_of_rare_keys, strings.color_of_frequent_keys],
        EffectKind::Music => [strings.color_of_bar_bottom, strings.color_of_bar_top],
        _ => [strings.effect_color, strings.effect_second_color],
    };
    let names = names.into_iter().zip(0..colors.len());
    let options = names.map(|(name, at)| (name.to_owned(), Msg::ChooseColorSlot(at)));
    let samples = colors.iter().map(|&color| vec![vec![ui_color(color)]]);
    let choices = Choices::new(options, slot)
        .samples(samples)
        .enabled(enabled);
    let choices = Element::from(choices).key("color slot");
    named_row(strings.color_to_change, choices, enabled)
}

/// Returns the row that chooses what the lights show that are no keys.
fn edge_row(view: &DeviceView, chosen: EdgeLight, strings: &Strings) -> Element<Msg> {
    let options = EdgeLight::ALL.map(|edge| {
        let name = match edge {
            EdgeLight::Own => strings.edge_own_colors,
            EdgeLight::LikeKeys => strings.edge_like_keys,
            EdgeLight::Rainbow => strings.wave_rainbow,
        };
        let msg = Msg::ChangeControl(view.key, ControlChange::Edge(edge));
        (name.to_owned(), msg)
    });
    let selected = EdgeLight::ALL.iter().position(|&edge| edge == chosen);
    let choices = Choices::new(options, selected.unwrap_or(usize::MAX));
    let enabled = view.connection.is_some();
    named_row(
        strings.edge_lights,
        choices.enabled(enabled).into(),
        enabled,
    )
}

pub(crate) const fn effect_name(kind: EffectKind, strings: &Strings) -> &'static str {
    match kind {
        EffectKind::Static => strings.effect_static,
        EffectKind::Breathing => strings.effect_breathing,
        EffectKind::ColorCycle => strings.effect_color_cycle,
        EffectKind::Wave => strings.effect_wave,
        EffectKind::KeyGlow => strings.effect_key_glow,
        EffectKind::Ripple => strings.effect_ripple,
        EffectKind::Rain => strings.effect_rain,
        EffectKind::Sweep => strings.effect_sweep,
        EffectKind::Spiral => strings.effect_spiral,
        EffectKind::Twinkle => strings.effect_twinkle,
        EffectKind::Fire => strings.effect_fire,
        EffectKind::Aurora => strings.effect_aurora,
        EffectKind::Gradient => strings.effect_gradient,
        EffectKind::HeatMap => strings.effect_heat_map,
        EffectKind::Sparks => strings.effect_sparks,
        EffectKind::Music => strings.effect_music,
    }
}

/// Returns the explanation of the effect `kind`. That of one which follows the
/// keys also says what its sign means and what happens to the pressed keys.
fn effect_help(kind: EffectKind, strings: &Strings) -> String {
    let what = match kind {
        EffectKind::Static => strings.effect_static_hint,
        EffectKind::Breathing => strings.effect_breathing_hint,
        EffectKind::ColorCycle => strings.effect_color_cycle_hint,
        EffectKind::Wave => strings.effect_wave_hint,
        EffectKind::KeyGlow => strings.effect_key_glow_hint,
        EffectKind::Ripple => strings.effect_ripple_hint,
        EffectKind::Rain => strings.effect_rain_hint,
        EffectKind::Sweep => strings.effect_sweep_hint,
        EffectKind::Spiral => strings.effect_spiral_hint,
        EffectKind::Twinkle => strings.effect_twinkle_hint,
        EffectKind::Fire => strings.effect_fire_hint,
        EffectKind::Aurora => strings.effect_aurora_hint,
        EffectKind::Gradient => strings.effect_gradient_hint,
        EffectKind::HeatMap => strings.effect_heat_map_hint,
        EffectKind::Sparks => strings.effect_sparks_hint,
        EffectKind::Music => strings.effect_music_hint,
    };
    if kind.follows_keys() {
        let (start, end) = (strings.follows_keys_hint, strings.typed_keys_hint);
        format!("{start} {what}\n{end}")
    } else {
        what.to_owned()
    }
}

/// Returns the button for the explanation `text` of `topic`; `open` is the topic
/// whose explanation is open, and `name` is what a screen reader is told in place of the
/// button.
pub(crate) fn help_button(
    topic: HelpTopic,
    name: String,
    text: impl Into<String>,
    open: Option<HelpTopic>,
) -> HelpButton<Msg> {
    HelpButton::new(text, open == Some(topic), Msg::ToggleHelp(topic)).named(name)
}

/// Returns the labelled `0..=100%` brightness slider and number field.
fn brightness_control(
    key: DeviceKey,
    value: Brightness,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    percent_row(
        strings.lighting_brightness,
        value.get(),
        enabled,
        set_brightness(key, value),
    )
}

/// Returns what makes the message for a brightness in percent; `value` is kept for one
/// that is none.
fn set_brightness(key: DeviceKey, value: Brightness) -> impl Fn(u8) -> Msg + Copy {
    move |percent| {
        let brightness = Brightness::new(percent).unwrap_or(value);
        Msg::ApplySetting(key, Setting::Brightness(brightness))
    }
}

/// Returns the OLED live display group: master on/off switch, metric toggles
/// (up to [`MAX_ACTIVE_METRICS`]) and refresh interval picker.
fn oled_group(
    view: &DeviceView,
    config: &OledConfig,
    screen: Option<Element<Msg>>,
    enabled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let master = Switch::new(strings.oled_live_stats, config.enabled);
    let master = if enabled {
        master.on_toggle(Msg::SetOledEnabled(key, !config.enabled))
    } else {
        master
    };

    let now_playing = Switch::new(
        strings.oled_metric_now_playing,
        config.contains(OledMetric::NowPlaying),
    );
    let now_playing = if enabled && config.enabled {
        now_playing.on_toggle(Msg::ToggleOledMetric(key, OledMetric::NowPlaying))
    } else {
        now_playing
    };

    let selected_interval = OledInterval::ALL
        .iter()
        .position(|&interval| interval == config.interval)
        .unwrap_or(0);
    let interval_picker = Choices::new(
        OledInterval::ALL
            .into_iter()
            .map(|interval| (interval.to_string(), Msg::SetOledInterval(key, interval))),
        selected_interval,
    )
    .enabled(enabled && config.enabled);

    let full = config.stat_count() >= MAX_ACTIVE_METRICS;
    let mut toggles = Toggles::new();
    for metric in OledMetric::ALL {
        if metric == OledMetric::NowPlaying {
            continue;
        }
        let on = config.contains(metric);
        let can_toggle = enabled && config.enabled && (on || !full);
        let msg = can_toggle.then_some(Msg::ToggleOledMetric(key, metric));
        toggles = toggles.toggle(metric_label(metric, strings), on, msg);
    }
    let metrics = Element::column(vec![
        Label::new(strings.oled_metrics)
            .role(TextRole::Caption)
            .into(),
        // Close, so all of them stand in one line.
        Element::from(toggles).spacing(Space::Xs),
    ]);
    let interval = named_row(
        strings.oled_refresh_interval,
        interval_picker.into(),
        enabled && config.enabled,
    );
    let mut group = Group::new().title(strings.oled_display);
    if let Some(screen) = screen {
        group = group.child(screen);
    }
    let group = group
        .child(master)
        .child(now_playing)
        .child(metrics.spacing(Space::S))
        .child(interval);
    with_help(
        group,
        HelpTopic::Oled,
        (strings.help_for)(strings.oled_display),
        strings.oled_stay_light_hint,
        help,
    )
    .into()
}

/// Returns the translated label for `metric`.
fn metric_label(metric: OledMetric, strings: &Strings) -> &'static str {
    match metric {
        OledMetric::Clock => strings.oled_metric_clock,
        OledMetric::DeviceBattery => strings.oled_metric_battery,
        OledMetric::CpuLoad => strings.oled_metric_cpu_load,
        OledMetric::RamUsage => strings.oled_metric_ram,
        OledMetric::GpuTemp => strings.oled_metric_gpu_temp,
        OledMetric::NowPlaying => strings.oled_metric_now_playing,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT};
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::canvas::DrawCall;
    use mygearpanel_ui::element::Interaction;
    use mygearpanel_ui::{RecordingCanvas, Rect, Theme};

    use super::*;

    fn margin_of(layout: &KeyboardLayout) -> f32 {
        if has_edge_lights(layout) {
            EDGE_LIGHTS_BODY_MARGIN
        } else {
            KEYS_BODY_MARGIN
        }
    }

    #[test]
    fn seen_brightness_is_more_than_the_power_but_at_the_ends() {
        let seen = |percent| seen(Brightness::new(percent).unwrap()).get();

        assert_eq!([0, 10, 25, 100].map(seen), [0, 31, 50, 100]);
    }

    #[test]
    fn keys_without_letters_show_their_sign_and_have_a_name() {
        let strings = Language::English.strings();
        for (name, glyph, label) in [
            (PartName::Calculator, Glyph::CALCULATOR, "Calculator"),
            (PartName::VolumeDown, Glyph::VOLUME_DOWN, "Quieter"),
            (PartName::VolumeUp, Glyph::VOLUME_UP, "Louder"),
        ] {
            assert_eq!(part_glyph(name), Some(glyph));
            assert_eq!(part_label(PartLabel::Named(name), strings), label);
        }
    }

    #[test]
    fn lights_drawing_outlines_the_parts_without_a_light_and_has_none_of_them() {
        let strings = Language::English.strings();
        let theme = Theme::dark();
        for layout in [&K100_LAYOUT, &APEX_PRO_LAYOUT] {
            let map = lights_map(layout, None, &BTreeSet::new(), strings);
            let mut canvas = RecordingCanvas::new();
            assert_eq!(
                map.labels(1000.0, &mut canvas, &theme).len(),
                layout.parts().count()
            );
            let unit = 1000.0 / (f32::from(layout.size.0) + 2.0 * margin_of(layout));
            let mut element = Element::<()>::from(map);
            element.layout(Rect::new(0.0, 0.0, 1000.0, 400.0), &mut canvas, &theme);

            element.paint(&mut canvas, &theme, &Interaction::default());

            for part in layout.unlit {
                let left = (f32::from(part.place.x) + margin_of(layout)) * unit;
                let radius_of_part = if part.kind == PartKind::Roller {
                    theme.radii.full
                } else {
                    theme.radii.small
                };
                let is_outline = |call: &DrawCall| {
                    matches!(
                        call,
                        DrawCall::StrokeRect { rect, radius, .. }
                            if (rect.x - left - 1.0).abs() < 0.01 && (radius - radius_of_part).abs() < 0.01
                    )
                };
                assert!(canvas.calls().iter().any(is_outline), "{:?}", part.id);
            }
        }
    }

    #[test]
    fn drawing_of_a_keyboard_has_a_body_with_room_round_every_part() {
        let strings = Language::English.strings();
        // Width and height of the layout with its body, and the body's margin.
        for (layout, (width, height), margin) in [
            (&K100_LAYOUT, (2505.0, 840.0), 20.0),
            (&ALU104_LAYOUT, (2390.0, 715.0), 45.0),
            (&APEX_PRO_LAYOUT, (2340.0, 735.0), 45.0),
        ] {
            let parts = layout.parts().map(|part| map_part(layout, part, strings));
            let map = keyboard_map(layout, parts.collect());

            assert!((map.proportion() - height / width).abs() < 1e-5, "{width}");
            // At the narrowest width of the design.
            let unit = 602.0 / width;
            for part in layout.parts() {
                let place = map_rect(part.place);
                let nearest = [
                    place.x + margin,
                    place.y + margin,
                    width - margin - place.right(),
                    height - margin - place.bottom(),
                ];
                let nearest = nearest.into_iter().fold(f32::INFINITY, f32::min);
                assert!(nearest * unit >= 4.0, "{:?}: {}", part.id, nearest * unit);
            }
        }
    }

    #[test]
    fn drawing_of_a_keyboard_names_the_key_under_the_mouse_in_words() {
        let strings = Language::English.strings();
        let theme = Theme::dark();
        let layout = &K100_LAYOUT;
        for (label, name) in [
            (PartLabel::Printed("Num"), "Num Lock"),
            (PartLabel::Printed("Prt"), "Print Screen"),
            (PartLabel::Named(PartName::Logo), "Logo"),
        ] {
            let mut element =
                lights_map(layout, None, &BTreeSet::new(), strings).on_pick(Some::<MapPick>);
            let mut canvas = RecordingCanvas::new();
            element.layout(Rect::new(0.0, 0.0, 1000.0, 400.0), &mut canvas, &theme);
            let part = layout.parts().position(|part| part.label == label).unwrap();
            let interaction = Interaction {
                part: Some((element.clickable_ids()[0], part)),
                ..Interaction::default()
            };

            element.paint(&mut canvas, &theme, &interaction);

            assert_eq!(canvas.texts().last(), Some(&name), "{label:?}");
        }
    }
}
