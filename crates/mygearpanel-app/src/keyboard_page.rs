//! The settings of the selected keyboard on the main page.
//!
//! Composes `mygearpanel_ui` widgets only; every text comes from `Strings`.
//! When the keyboard is not connected, controls stay visible and disabled.

use std::collections::BTreeSet;
use std::sync::Arc;

use mygearpanel_core::{
    Brightness, BrightnessControl, Connection, DebounceLevel, DeviceKind, Direction,
    KeyboardLayout, KeyboardPart, LightFrame, Lighting, PartId, PartKind, PartLabel, PartName,
    Place, RgbColor, Setting, SettingKind, SleepTime,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    Banner, Button, Card, Choices, HelpButton, Label, MapPart, MapPick, NumberField, PartMap,
    PixelScreen, Slider, Steps, Switch, Tile, Tiles, Toggles, card_width_around, wide_tiles_width,
};
use mygearpanel_ui::{Color, Element, Length, Rect, Size, Space, TextRole, Theme};

use crate::app::{HelpTopic, Msg};
use crate::blend_card::{BlendEdit, BlendShown, KeysCard};
use crate::color_card::{ColorCard, ColorPick, ColorPlace, ColorTarget, CurrentColor};
use crate::control::{ControlChange, ControlConfig};
use crate::devices::DeviceView;
use crate::effects::{
    EdgeLight, EffectKind, LightEffect, Scene, Speed, WaveColors, has_edge_lights,
};
use crate::gradient::Gradient;
use crate::indicators::{Indicator, IndicatorStates};
use crate::light_preview::{Presses, effect_tile, preview as moving_lights, tile_map};
use crate::mouse_page::polling_rate_card;
use crate::oled::{MAX_ACTIVE_METRICS, OledConfig, OledInterval, OledMetric, OledPicture};
use crate::part_colors::{PickingCard, common_color, views_head};
use crate::profiles::{ControlProfiles, ProfileMsg};
use crate::restore_card::restore_card;
use crate::scan_codes::scan_code_of;
use crate::selection::Selection;
use crate::setting_rows::{
    HeldKey, device_page, muted, named_row, percent_row, row_groups, slider_row, titled_row,
    warning, wide_groups_width, with_help,
};
use crate::settings_store::DeviceKey;
use crate::stored_light_page::stored_effects;

/// How much of its width the ring of a wheel is thick.
const RING_PART: f32 = 1.0 / 7.0;

/// How many tiles of effects stand side by side in the smallest window; twice as
/// many where there is room. The 16 effects of MyGearPanel fill their last row
/// either way; those that a keyboard stores may not, as many as it has.
const EFFECT_COLUMNS: usize = 4;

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
    /// Whether its vendor application runs.
    pub app_runs: bool,
    /// Whether Windows shows animations.
    pub shows_animations: bool,
    /// The explanation that is open.
    pub help: Option<HelpTopic>,
    /// Where the user is on the card for a color.
    pub pick: Option<&'a ColorPick>,
    /// The colors used last.
    pub last_colors: &'a [RgbColor],
    /// The blend used last.
    pub gradient: &'a Gradient,
    /// Where the user is on it.
    pub blend: &'a BlendEdit,
    /// Whether the next click on the drawing takes the color of a key.
    pub takes_color: bool,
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

/// When a keyboard sleeps, as displayed on its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SleepState {
    /// The time chosen now.
    pub time: SleepTime,
    /// The time in minutes to go back to after [`SleepTime::NEVER`].
    pub last: SleepTime,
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

/// Returns whether `view` supports keyboard lighting controls, its own or
/// those of MyGearPanel.
pub(crate) fn has_lighting(view: &DeviceView) -> bool {
    view.control.is_some()
        || stored_effects(view).is_some()
        || view.capabilities.lighting.is_some_and(|caps| {
            view.supported.contains(&SettingKind::Lighting)
                || (caps.brightness.is_independent()
                    && view.supported.contains(&SettingKind::Brightness))
        })
}

/// Returns the debounce level that the keyboard `view` reported.
pub(crate) fn debounce(view: &DeviceView) -> Option<DebounceLevel> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::Debounce(level) => Some(*level),
        _ => None,
    })
}

/// Returns whether the keyboard `view` has settings of the device itself, or the
/// choice who controls it, which stands beside them.
pub(crate) fn has_device_tab(view: &DeviceView) -> bool {
    let of_the_device = [SettingKind::PollingRate, SettingKind::Sleep];
    view.info.kind == DeviceKind::Keyboard
        && (view.control.is_some()
            || view.capabilities.debounce_levels.is_some()
            || view.restore.is_some()
            || of_the_device
                .iter()
                .any(|kind| view.supported.contains(kind)))
}

/// Returns the explanation of computer control that fits what `view` hands over.
fn control_hint(view: &DeviceView, strings: &Strings) -> &'static str {
    if view.control.is_some_and(|can| can.keys) {
        strings.controlled_by_hint
    } else {
        strings.controlled_by_lights_hint
    }
}

/// Returns the card that says who controls the keyboard `view`.
fn control_card(
    view: &DeviceView,
    is_controlled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let options = [
        (strings.controlled_by_keyboard, false),
        (strings.controlled_by_app, true),
    ]
    .map(|(name, enabled)| {
        (
            name.to_owned(),
            Msg::ChangeControl(view.key, ControlChange::Enabled(enabled)),
        )
    });
    let choices =
        Choices::new(options, usize::from(is_controlled)).enabled(view.connection.is_some());
    let card = Card::new().title(strings.controlled_by).child(choices);
    with_help(card, HelpTopic::Control, control_hint(view, strings), help).into()
}

/// Returns the card that stands in for what works only while MyGearPanel
/// controls the keyboard `view`, with the button that starts that.
pub(crate) fn take_over_card(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let button = Button::primary(strings.take_control);
    let button = if view.connection.is_some() {
        button.on_click(Msg::ChangeControl(view.key, ControlChange::Enabled(true)))
    } else {
        button
    };
    let row = titled_row(vec![
        Label::new(strings.keyboard_in_control).into(),
        Element::from(help_button(
            HelpTopic::Control,
            control_hint(view, strings),
            help,
        ))
        .key("control help"),
        Element::spacer(),
        button.into(),
    ]);
    Card::new().child(row).into()
}

/// Returns the largest width of the page of a device, the same for all of them:
/// nothing moves when another one is chosen. The page of a keyboard with a drawing
/// sets it: it is wider only where the effects and the options below the drawing
/// need fewer rows then.
pub(crate) fn device_page_width(theme: &Theme, room: Size) -> f32 {
    let inside = wide_tiles_width(EFFECT_COLUMNS, theme).max(wide_groups_width(theme));
    theme.drawing_page_width(room, card_width_around(inside, theme))
}

/// Returns the profiles of the keyboard `view` for the head of its page:
/// their numbers and the buttons to add and delete one. While `asks` the
/// question before deleting takes their place.
///
/// The row ends at the edge of the page, so what comes last keeps its place.
/// "Delete" and "Add" always have the same places there, also when they are
/// not shown: more clicks at one place then never open or answer the question.
pub(crate) fn profile_row(
    view: &DeviceView,
    profiles: &ControlProfiles,
    asks: bool,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some();
    let msg = |msg| Msg::Profile(view.key, msg);
    let asks = asks && enabled;
    let add = button_when(enabled, strings.add, msg(ProfileMsg::Add));
    let delete = button_when(enabled, strings.delete, msg(ProfileMsg::AskDelete(true)));
    let row: Vec<Element<Msg>> = if asks {
        vec![
            Label::new((strings.ask_delete_profile)(profiles.active() + 1)).into(),
            button_when(true, strings.delete, msg(ProfileMsg::Delete)),
            button_when(true, strings.cancel, msg(ProfileMsg::AskDelete(false))),
            delete.only_place(),
            add.only_place(),
        ]
    } else {
        let options = (0..profiles.all().len())
            .map(|index| ((index + 1).to_string(), msg(ProfileMsg::Choose(index))));
        let mut row = vec![
            Label::new(strings.profile).role(TextRole::Muted).into(),
            Choices::new(options, profiles.active())
                .enabled(enabled)
                .into(),
        ];
        if profiles.can_delete() {
            row.push(delete);
        }
        row.push(if profiles.can_add() {
            add
        } else {
            add.only_place()
        });
        row
    };
    // With a key of its own for the question, the keyboard focus does not go
    // from one "Delete" to the other.
    titled_row(row).key(if asks { "question" } else { "buttons" })
}

/// Which controls the card below the drawing of the lights shows.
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

/// Returns the lighting tab content of `view`, with the not-connected note
/// when the keyboard is offline. While a keyboard that MyGearPanel can control
/// controls itself, it still offers its own lighting or brightness below the
/// button to take over.
pub(crate) fn lighting_tab(
    view: &DeviceView,
    lighting_state: LightingState,
    controlled: Option<ControlledLights<'_>>,
    state: TabState<'_>,
    strings: &'static Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some();
    let brightness = lighting_state.brightness;
    let cards: Vec<Element<Msg>> = if let Some((lights, layout)) = controlled.zip(view.layout) {
        if lights.control.enabled {
            vec![
                drawing_card(view, layout, lights, state, strings),
                lights_card(view, layout, lights, brightness, state, strings),
            ]
        } else {
            let take_over = take_over_card(view, state.help, strings);
            let own: Vec<Element<Msg>> = if view.supported.contains(&SettingKind::Lighting) {
                let drawing = one_color_drawing(view, layout, lighting_state, state, strings);
                let card = lighting_card(view, lighting_state, enabled, state, strings);
                std::iter::once(drawing).chain(card).collect()
            } else {
                brightness_card(view, brightness, enabled, strings)
                    .into_iter()
                    .collect()
            };
            std::iter::once(take_over).chain(own).collect()
        }
    } else if view.supported.contains(&SettingKind::Lighting) {
        let drawing = view
            .layout
            .map(|layout| one_color_drawing(view, layout, lighting_state, state, strings));
        let card = lighting_card(view, lighting_state, enabled, state, strings);
        drawing.into_iter().chain(card).collect()
    } else {
        let card = brightness_card(view, brightness, enabled, strings);
        card.into_iter().collect()
    };
    tab_section(view, cards, state, strings)
}

/// Returns the card with how strictly the keyboard `view` filters double presses, with
/// one bar for each of its `levels`. No bar is filled while the `level` is unknown.
fn debounce_card(
    view: &DeviceView,
    level: Option<DebounceLevel>,
    levels: u8,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let position = level.map_or(0, |level| usize::from(level.get() - DebounceLevel::MIN));
    let steps = Steps::new(position, usize::from(levels), move |position| {
        let level = u8::try_from(position).unwrap_or(levels);
        let level = DebounceLevel::new(level.saturating_add(DebounceLevel::MIN));
        let level = level.unwrap_or(DebounceLevel::LOWEST);
        Msg::ApplySetting(key, Setting::Debounce(level))
    })
    .chosen(level.is_some())
    .enabled(view.can_change());
    let row = titled_row(vec![
        muted(strings.debounce_faster),
        steps.into(),
        muted(strings.debounce_safer),
    ]);
    let card = Card::new().title(strings.debounce).child(row);
    with_help(card, HelpTopic::Debounce, strings.debounce_help, help).into()
}

/// Returns the tab with the settings of the device itself. `is_controlled`
/// says whether MyGearPanel controls the keyboard, if it can; `sleep` when it
/// sleeps, and `debounce` how it filters double presses, if that is known.
pub(crate) fn device_tab(
    view: &DeviceView,
    is_controlled: Option<bool>,
    sleep: Option<SleepState>,
    debounce: Option<DebounceLevel>,
    state: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let control = is_controlled.map(|is_on| control_card(view, is_on, state.help, strings));
    let enabled = view.can_change();
    let rate = polling_rate_card(view, enabled, state.help, strings);
    let sleep = sleep.map(|sleep| sleep_card(view, sleep, enabled, state.help, strings));
    let levels = view.capabilities.debounce_levels;
    let debounce = levels.map(|levels| debounce_card(view, debounce, levels, state.help, strings));
    let cards = control.into_iter().chain(rate).chain(sleep).chain(debounce);
    let cards = cards.chain(restore_card(view, state.help, strings));
    let notice = settings_notice(view, state.app_runs, strings);
    device_page(cards.collect(), notice)
}

/// Returns the content of the tab "Display" of `view`, with the not-connected note when
/// the keyboard is offline. A keyboard with a drawing also has one of the
/// display with the `picture` that MyGearPanel drew last.
pub(crate) fn oled_tab(
    view: &DeviceView,
    (config, picture): (&OledConfig, Option<&OledPicture>),
    state: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let screen = view.layout.and(view.capabilities.oled).map(|oled| {
        let screen = PixelScreen::new(oled.width, oled.height)
            .picture(picture.map(|picture| picture.dots.as_slice()));
        let row = vec![Element::spacer(), screen.into(), Element::spacer()];
        Card::new().child(Element::row(row)).into()
    });
    let card = oled_card(view, config, view.connection.is_some(), state.help, strings);
    tab_section(view, screen.into_iter().chain([card]), state, strings)
}

/// Returns the page with the cards of a keyboard tab.
pub(crate) fn tab_section(
    view: &DeviceView,
    cards: impl IntoIterator<Item = Element<Msg>>,
    state: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let notice = notice(view, state.app_runs, strings);
    device_page(cards.into_iter().collect(), notice)
}

/// Returns why the cards of the keyboard `view` are disabled, if they are.
/// While the vendor application of a keyboard that keeps its settings runs,
/// the banner about it (`app_runs`) says that.
pub(crate) fn notice(view: &DeviceView, app_runs: bool, strings: &Strings) -> Option<Banner<Msg>> {
    match (view.connection, view.keeps_settings) {
        (Some(_), _) => None,
        (None, true) if app_runs => None,
        (None, true) if view.restarts => Some(Banner::warning(strings.keyboard_restarts)),
        // One with a battery sleeps many times a day, so this is no warning.
        (None, _) if view.capabilities.battery => Some(Banner::note(strings.keyboard_asleep)),
        (None, false) => Some(Banner::warning(strings.not_connected_hint)),
        (None, true) => Some(Banner::warning(strings.connect_keyboard)),
    }
}

/// Returns why the settings of the keyboard `view` cannot be changed, if they
/// cannot: it is away ([`notice`]), or it takes none on its connection.
pub(crate) fn settings_notice(
    view: &DeviceView,
    app_runs: bool,
    strings: &Strings,
) -> Option<Banner<Msg>> {
    let needs_other_connection = view.connection.is_some() && !view.takes_settings;
    needs_other_connection
        .then(|| Banner::note(strings.keyboard_on_bluetooth))
        .or_else(|| notice(view, app_runs, strings))
}

/// Returns the notice above the battery of the keyboard `view`: that it is away
/// ([`notice`]), or that it does not tell on Bluetooth whether it charges.
pub(crate) fn battery_notice(
    view: &DeviceView,
    app_runs: bool,
    strings: &Strings,
) -> Option<Banner<Msg>> {
    let is_on_bluetooth = view.connection == Some(Connection::Bluetooth);
    is_on_bluetooth
        .then(|| Banner::note(strings.charging_not_told))
        .or_else(|| notice(view, app_runs, strings))
}

/// Returns the card of a keyboard whose lights only have a brightness, once
/// that is known.
fn brightness_card(
    view: &DeviceView,
    shown: Brightness,
    enabled: bool,
    strings: &Strings,
) -> Option<Element<Msg>> {
    brightness(view)?;
    let control = brightness_control(view.key, shown, enabled, strings);
    Some(Card::new().title(strings.lighting).child(control).into())
}

/// Returns the card that says when the keyboard `view` sleeps: a switch and,
/// while it is on, the minutes. Its height is the same either way.
fn sleep_card(
    view: &DeviceView,
    state: SleepState,
    enabled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let sleeps = state.time.minutes().is_some();
    // What the switch changes to, and what stands below it then.
    let other = if sleeps { SleepTime::NEVER } else { state.last };
    let switch = Switch::new(strings.sleep, sleeps).once_per_press();
    let switch = if enabled {
        switch.on_toggle(Msg::ApplySetting(view.key, Setting::Sleep(other)))
    } else {
        switch
    };
    let options = |time: SleepTime| match time.minutes() {
        Some(minutes) => sleep_control(view.key, minutes, enabled, strings),
        None => warning(strings.sleep_never_hint),
    };
    let options = options(state.time).room_for(vec![options(other)]);
    let card = Card::new().switch(switch).child(options);
    with_help(card, HelpTopic::Sleep, strings.sleep_help, help).into()
}

/// Returns the card with the drawing of a keyboard whose lights all have the
/// color of `state`. The colors that the keyboard shows by itself are not known,
/// so the drawing is not lit then.
fn one_color_drawing(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    state: LightingState,
    tab: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let mode = match state.mode {
        Lighting::Static(color) => {
            let preview = tab
                .pick
                .and_then(|pick| pick.preview(&static_target(view), color));
            Lighting::Static(preview.unwrap_or(color))
        }
        Lighting::Onboard => Lighting::Onboard,
    };
    let frame = match mode {
        Lighting::Static(color) => Some(LightFrame::filled(color.scale(seen(state.brightness)))),
        Lighting::Onboard => None,
    };
    let map = lights_map(layout, frame.as_ref(), &BTreeSet::new(), strings);
    plain_drawing_card(map, view.connection.is_some())
}

/// Returns what the one color of the keyboard `view` is for.
const fn static_target(view: &DeviceView) -> ColorTarget {
    ColorTarget {
        device: view.key,
        place: ColorPlace::Static,
    }
}

/// Returns the card with a drawing on which nothing can be picked, so it is no
/// stop for the Tab key.
pub(crate) fn plain_drawing_card(map: PartMap, enabled: bool) -> Element<Msg> {
    Card::new().child(map.enabled(enabled)).into()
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
    strings: &Strings,
) -> PartMap {
    let parts = layout.parts().map(|part| {
        map_part(part, strings)
            .light(frame.map(|frame| ui_color(frame.color(part.id))))
            .selected(picked.contains(&part.id))
    });
    keyboard_map(layout, parts.collect())
}

pub(crate) const fn ui_color(color: RgbColor) -> Color {
    Color::rgba(color.r, color.g, color.b, 255)
}

/// Returns the drawing of `layout` with `parts` on it.
pub(crate) fn keyboard_map(layout: &KeyboardLayout, parts: Vec<MapPart>) -> PartMap {
    let (width, height) = layout.size;
    let map = PartMap::new(Size::new(f32::from(width), f32::from(height)), parts)
        .scenery(layout.scenery.iter().copied().map(map_rect).collect());
    match layout.screen {
        Some(screen) => map.screen(map_rect(screen), SCREEN),
        None => map,
    }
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
}

impl PickingMap {
    /// Returns the drawing as the element `key`, which sends what `msg` makes of each
    /// pick.
    pub fn view(self, key: &str, msg: fn(MapPick) -> Msg) -> Element<Msg> {
        let map = self.map.enabled(self.enabled);
        if !self.enabled {
            return map.into();
        }
        let has_pick = self.has_pick;
        map.cursor(self.cursor)
            .on_pick(move |pick| (pick != MapPick::Clear || has_pick).then(|| msg(pick)))
            .key(key)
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
pub(crate) fn map_part(part: &KeyboardPart, strings: &Strings) -> MapPart {
    face_of(part, strings).pressed_by(scan_code_of(part))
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
        return MapPart::new(rect, part_label(part.label, strings));
    };
    if name == PartName::WheelRing {
        return MapPart::ring(rect, rect.width * RING_PART);
    }
    let shown = MapPart::new(rect, part_label(part.label, strings)).icon(part_glyph(name));
    if name == PartName::Wheel {
        shown.round()
    } else {
        shown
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
        },
    }
}

/// Returns the color of the parts of `picked` on a keyboard that MyGearPanel
/// controls, or of all if there are none.
pub(crate) fn color_of_parts(
    layout: &KeyboardLayout,
    control: &ControlConfig,
    picked: &BTreeSet<PartId>,
) -> CurrentColor {
    common_color(layout, picked, control.color, |part| control.color_of(part))
}

/// Returns the card with the drawing of the lights, to pick parts on it.
fn drawing_card(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    lights: ControlledLights<'_>,
    state: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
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
    let map = match lights.presses {
        // The device worker sends the next picture, but not in a color that the
        // keyboard does not have yet.
        Presses::Real(picture) if !is_preview => covered(&picture.frame),
        presses => {
            let own = drawn.frame(layout);
            let map = covered(&own);
            if enabled && lights.shows_effect() {
                let scene = Scene {
                    layout,
                    effect: drawn.effect,
                    edge: drawn.edge,
                };
                let has_samples = is_preview || matches!(presses, Presses::Samples);
                map.moving(moving_lights(scene, own, cover, has_samples))
            } else {
                map
            }
        }
    };
    let card = PickingCard {
        layout,
        map,
        selection,
        shows_undo: selection.can_undo() && lights.view() == LightsView::Colors,
        takes_color: state.takes_color,
        enabled,
        help: state.help,
    };
    card.view(strings)
}

/// Returns the choices of the user with the color that is being dragged, only for the
/// drawing; `None` without a drag.
fn drawn_choice(
    view: &DeviceView,
    layout: &KeyboardLayout,
    lights: ControlledLights<'_>,
    state: TabState<'_>,
) -> Option<ControlConfig> {
    let control = lights.control;
    if let Some(colors) = keys_card(view, layout, lights, state).preview(layout) {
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

/// Returns the card with the controls of the colors, of the effect or of the
/// indicators. It is as tall as each of them needs; the effect has room for every
/// other one, so nothing moves with the choice of an effect.
fn lights_card(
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
    let end = match shown {
        LightsView::Colors => {
            let card = keys_card(view, layout, lights, state);
            let is_mixed = card.one_color.current.selected.is_none() && !card.shown.in_keys;
            card.head_end(layout, is_mixed, strings)
        }
        LightsView::Effect => {
            let hint = if view.control.is_some_and(|can| can.typing) {
                strings.effects_hint
            } else {
                strings.effects_lights_hint
            };
            let button = help_button(HelpTopic::Effects, hint, help);
            // The card above has such a button too.
            vec![Element::from(button).key("effects help")]
        }
        LightsView::Indicators => {
            let button = help_button(HelpTopic::Indicators, strings.indicators_hint, help);
            // The card above has such a button too.
            vec![Element::from(button).key("indicators help")]
        }
    };
    let body = match shown {
        LightsView::Colors => picked_color_rows(view, layout, lights, brightness, state, strings),
        LightsView::Effect => {
            // The wave with two colors has every option there is.
            let tallest = LightEffect {
                kind: EffectKind::Wave,
                wave: Some(WaveColors::Two),
                ..control.effect
            };
            let rows = |effect| effect_rows(view, layout, lights, effect, state, strings);
            rows(control.effect).room_for(vec![rows(tallest)])
        }
        LightsView::Indicators => indicator_rows(view, layout, control, strings),
    };
    let head = views_head(views, shown, end, strings);
    Card::new().child(head).child(body).into()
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
    row_groups(rows.map(|row| vec![row]).collect())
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

/// Returns the card for the colors of what is picked.
fn keys_card<'a>(
    view: &DeviceView,
    layout: &KeyboardLayout,
    lights: ControlledLights<'_>,
    tab: TabState<'a>,
) -> KeysCard<'a> {
    let (control, picked) = (lights.control, lights.selection.parts());
    KeysCard {
        one_color: ColorCard {
            target: lights.parts_target(view.key),
            current: color_of_parts(layout, control, picked),
            last_colors: tab.last_colors,
            pick: tab.pick,
            enabled: view.can_change(),
            held: HeldKey::Repeats,
            from_key: Some(tab.takes_color),
        },
        gradient: tab.gradient,
        edit: tab.blend,
        shown: BlendShown::of(tab.gradient, layout, picked, |part| control.color_of(part)),
    }
}

/// Returns the rows that choose the colors of what is picked, and the
/// brightness of all lights.
fn picked_color_rows(
    view: &DeviceView,
    layout: &KeyboardLayout,
    lights: ControlledLights<'_>,
    shown: Brightness,
    tab: TabState<'_>,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.can_change();
    let has_brightness = brightness(view).is_some()
        || (view
            .capabilities
            .lighting
            .is_some_and(|caps| caps.brightness == BrightnessControl::StaticColorOnly)
            && view.supported.contains(&SettingKind::Brightness));
    let brightness = has_brightness.then(|| brightness_control(view.key, shown, enabled, strings));
    keys_card(view, layout, lights, tab).view(brightness, strings)
}

/// Returns the RGB lighting and brightness card when the keyboard supports it.
fn lighting_card(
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

    let colors = ColorCard {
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
    let has_brightness =
        caps.brightness.is_supported() && view.supported.contains(&SettingKind::Brightness);
    let modes = Choices::new(modes, selected_mode).enabled(enabled);
    if view.layout.is_some() && caps.static_color {
        let brightness = || {
            has_brightness
                .then(|| brightness_control(key, state.brightness, colors.enabled, strings))
        };
        let rows = || colors.groups(brightness(), strings);
        let mut head = vec![modes.into(), Element::spacer()];
        let body = if is_static {
            rows()
        } else {
            if view.control.is_none() {
                let text = Label::new(strings.keyboard_in_control).role(TextRole::Muted);
                head.push(text.into());
            }
            Element::column(Vec::new())
        };
        // A take-over card above this one has a help button too.
        head.push(
            Element::from(help_button(
                HelpTopic::Lighting,
                strings.lighting_hint,
                help,
            ))
            .key("lighting help"),
        );
        let card = Card::new().child(titled_row(head));
        return Some(card.child(body.room_for(vec![rows()])).into());
    }

    let mut card = Card::new().title(strings.lighting).child(modes);
    if caps.static_color {
        card = card.child(colors.picker(strings));
    }
    if has_brightness {
        card = card.child(brightness_control(
            key,
            state.brightness,
            colors.enabled,
            strings,
        ));
    }
    if caps.static_color {
        for row in colors.swatches(strings) {
            card = card.child(row);
        }
    }
    Some(with_help(card, HelpTopic::Lighting, strings.lighting_hint, help).into())
}

/// Returns the tiles of the effects that work on the keyboard `view`, with
/// `effect` chosen.
fn effect_tiles(
    view: &DeviceView,
    layout: &'static KeyboardLayout,
    control: &ControlConfig,
    effect: LightEffect,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let enabled = view.connection.is_some();
    let change = move |effect| Msg::ChangeControl(key, ControlChange::Effect(effect));
    let own = control.frame(layout);
    let map = tile_map(layout);
    let can = view.control.unwrap_or_default();
    let offered = EffectKind::ALL
        .into_iter()
        .filter(|kind| can.typing || !kind.follows_keys());
    let chosen = offered.clone().position(|kind| kind == effect.kind);
    let kinds = offered.map(|kind| {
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
        let tile = effect_tile(drawing, lights, round, effect_name(kind, strings));
        let sign = if kind.follows_keys() {
            Glyph::KEYBOARD
        } else if kind.follows_sound() {
            Glyph::MUSIC
        } else {
            Glyph::INFO
        };
        let button = help_button(HelpTopic::Effect(kind), effect_help(kind, strings), help);
        (tile.help(button.sign(sign)), change(effect))
    });
    effect_grid(kinds, chosen, enabled, HeldKey::Repeats, strings)
}

/// Returns `tiles` of effects, each with its message, in the rows that every
/// keyboard has; `chosen` is the place of the chosen one. `held` says what a held
/// key does.
pub(crate) fn effect_grid(
    tiles: impl Iterator<Item = (Tile<Msg>, Msg)>,
    chosen: Option<usize>,
    enabled: bool,
    held: HeldKey,
    strings: &Strings,
) -> Element<Msg> {
    let tiles = Tiles::new(tiles, EFFECT_COLUMNS, chosen.unwrap_or(usize::MAX));
    let tiles = held.tiles(tiles.widens().enabled(enabled));
    Element::from(tiles).key(strings.effect)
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
    let kinds = effect_tiles(view, layout, control, effect, state.help, strings);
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
        ));
    }
    let shown = effect.shown_colors();
    let shown = &shown[..effect.color_count()];
    // Another effect may have fewer colors.
    let slot = slot.min(shown.len().saturating_sub(1));
    if let Some(&color) = shown.get(slot) {
        let card = ColorCard {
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
            shown[slot] = card.preview().unwrap_or(color);
            colors.push(slot_row(effect.kind, &shown, slot, enabled, strings));
        }
        colors.extend(card.rows(strings));
    }
    Element::column(vec![kinds, row_groups(vec![movement, colors])]).spacing(Space::M)
}

/// Returns the row that chooses which of the `colors` of the effect `kind` the
/// card below them changes; `slot` is the chosen one.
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
    let choices = Element::from(choices).width(Length::Fill).key("color slot");
    named_row(strings.color_to_change, choices)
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
    let choices = choices.enabled(view.connection.is_some());
    named_row(strings.edge_lights, choices.into())
}

const fn effect_name(kind: EffectKind, strings: &Strings) -> &'static str {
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
/// whose explanation is open.
pub(crate) fn help_button(
    topic: HelpTopic,
    text: impl Into<String>,
    open: Option<HelpTopic>,
) -> HelpButton<Msg> {
    HelpButton::new(text, open == Some(topic), Msg::ToggleHelp(topic))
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
        move |percent| {
            let brightness = Brightness::new(percent).unwrap_or(value);
            Msg::ApplySetting(key, Setting::Brightness(brightness))
        },
    )
}

/// Returns the labelled slider and number field for the `minutes` after which
/// a keyboard sleeps. A held key changes them once: every change makes the
/// keyboard blink and store.
fn sleep_control(key: DeviceKey, minutes: u8, enabled: bool, strings: &Strings) -> Element<Msg> {
    let nearest = |asked: u32| {
        let asked = u8::try_from(asked).unwrap_or(SleepTime::MAX);
        asked.clamp(SleepTime::MIN, SleepTime::MAX)
    };
    // The first position is the shortest time.
    let at = move |position: usize| {
        let position = u32::try_from(position).unwrap_or(u32::MAX);
        nearest(position.saturating_add(u32::from(SleepTime::MIN)))
    };
    let set = move |minutes: u8| {
        let time = SleepTime::after_minutes(minutes).unwrap_or(SleepTime::DEFAULT);
        Msg::ApplySetting(key, Setting::Sleep(time))
    };
    let change = move |asked: u32| {
        let asked = nearest(asked);
        (asked != minutes).then(|| set(asked))
    };
    let field = NumberField::new(u32::from(minutes))
        .digits(2)
        .enabled(enabled)
        .once_per_press()
        .on_commit(change)
        .on_step(move |steps| change(u32::from(minutes).saturating_add_signed(steps)));
    let slider = Slider::new(
        usize::from(minutes - SleepTime::MIN),
        usize::from(SleepTime::MAX - SleepTime::MIN) + 1,
        move |position| set(at(position)),
    )
    .enabled(enabled)
    .once_per_press()
    .with_field(field, move |position| u32::from(at(position)));
    slider_row(strings.sleep_after, slider)
}

/// Returns the OLED live display card: master on/off switch, metric toggles
/// (up to [`MAX_ACTIVE_METRICS`]) and refresh interval picker.
fn oled_card(
    view: &DeviceView,
    config: &OledConfig,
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

    let full = config.metrics().len() >= MAX_ACTIVE_METRICS;
    let mut toggles = Toggles::new();
    for metric in OledMetric::ALL {
        let on = config.contains(metric);
        let can_toggle = enabled && config.enabled && (on || !full);
        let msg = can_toggle.then_some(Msg::ToggleOledMetric(key, metric));
        toggles = toggles.toggle(metric_label(metric, strings), on, msg);
    }
    let metrics = Element::column(vec![
        Label::new(strings.oled_metrics)
            .role(TextRole::Caption)
            .into(),
        toggles.into(),
    ]);
    let interval = Element::column(vec![
        Label::new(strings.oled_refresh_interval)
            .role(TextRole::Caption)
            .into(),
        interval_picker.into(),
    ]);
    let card = Card::new()
        .title(strings.oled_display)
        .child(master)
        .child(metrics.spacing(Space::S))
        .child(interval.spacing(Space::S));
    with_help(card, HelpTopic::Oled, strings.oled_stay_light_hint, help).into()
}

/// Returns the translated label for `metric`.
fn metric_label(metric: OledMetric, strings: &Strings) -> &'static str {
    match metric {
        OledMetric::Clock => strings.oled_metric_clock,
        OledMetric::DeviceBattery => strings.oled_metric_battery,
        OledMetric::CpuLoad => strings.oled_metric_cpu_load,
        OledMetric::RamUsage => strings.oled_metric_ram,
        OledMetric::GpuTemp => strings.oled_metric_gpu_temp,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;

    use super::*;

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
}
