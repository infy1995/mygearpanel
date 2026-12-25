//! The settings of the selected keyboard on the main page.
//!
//! Composes `mygearpanel_ui` widgets only; every text comes from `Strings`.
//! When the keyboard is not connected, controls stay visible and disabled.

use std::rc::Rc;

use mygearpanel_core::{
    Brightness, DeviceKind, KeyboardLayout, KeyboardPart, Lighting, PartKind, PartLabel, PartName,
    RgbColor, Setting, SettingKind,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{
    Button, Card, Choices, ColorSwatch, Label, MapPart, MapPick, NumberField, PartMap, Slider,
    Switch,
};
use mygearpanel_ui::{Align, Color, Element, Length, Rect, Size, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::control::{ControlChange, ControlConfig, WheelAction};
use crate::devices::DeviceView;
use crate::effects::{Direction, EffectKind, LightEffect, Speed, WaveColors};
use crate::mouse_page::polling_rate_card;
use crate::oled::{MAX_ACTIVE_METRICS, OledConfig, OledInterval, OledMetric};
use crate::profiles::{ControlProfiles, ProfileMsg};
use crate::selection::{DrawingMsg, PartGroup, Selection};
use crate::setting_rows::{device_page, percent_row, slider_row, with_help};

/// What the tabs of a keyboard need besides the device.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TabState {
    /// Whether its vendor application runs.
    pub app_runs: bool,
    /// The explanation that is open.
    pub help: Option<HelpTopic>,
}

/// Color offered when the user first switches from onboard to static lighting.
pub(crate) const DEFAULT_STATIC_COLOR: RgbColor = RgbColor::new(0x00, 0xCC, 0xFF);

/// Preset colors offered in the lighting card.
pub(crate) const LIGHTING_PRESETS: [RgbColor; 8] = [
    RgbColor::new(0xFF, 0x00, 0x00),
    RgbColor::new(0xFF, 0x66, 0x00),
    RgbColor::new(0xFF, 0xCC, 0x00),
    RgbColor::new(0x00, 0xCC, 0x44),
    RgbColor::new(0x00, 0xCC, 0xFF),
    RgbColor::new(0x00, 0x55, 0xFF),
    RgbColor::new(0x99, 0x33, 0xFF),
    RgbColor::new(0xFF, 0xFF, 0xFF),
];

/// Lighting state currently displayed on the keyboard page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LightingState {
    /// Active mode (onboard or static color).
    pub mode: Lighting,
    /// Color shown in the swatches and RGB sliders (recalled across mode switches).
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

/// Returns whether `view` supports keyboard lighting controls.
pub(crate) fn has_lighting(view: &DeviceView) -> bool {
    view.capabilities.lighting.is_some_and(|caps| {
        view.supported.contains(&SettingKind::Lighting)
            || (caps.brightness.is_independent()
                && view.supported.contains(&SettingKind::Brightness))
    })
}

/// Returns whether the keyboard `view` has settings of the device itself.
pub(crate) fn has_device_tab(view: &DeviceView) -> bool {
    view.info.kind == DeviceKind::Keyboard && view.supported.contains(&SettingKind::PollingRate)
}

/// Returns the card that says who controls the keyboard `view`, and by which
/// profile.
pub(crate) fn control_card(
    view: &DeviceView,
    profiles: &ControlProfiles,
    asks_delete: bool,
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
    let connected = view.connection.is_some();
    let choices = Choices::new(options, usize::from(profiles.is_enabled())).enabled(connected);
    let enabled = connected && profiles.is_enabled();
    let asks = enabled && asks_delete;
    let card = Card::new()
        .title(strings.controlled_by)
        .child(choices)
        .child(profile_row(view, profiles, asks, enabled, strings));
    with_help(card, HelpTopic::Control, strings.controlled_by_hint, help).into()
}

/// Returns the row that chooses, adds and deletes profiles. While `asks` the
/// question before deleting takes the place of the buttons.
fn profile_row(
    view: &DeviceView,
    profiles: &ControlProfiles,
    asks: bool,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let msg = |msg| Msg::Profile(view.key, msg);
    let options = (0..profiles.all().len())
        .map(|index| ((index + 1).to_string(), msg(ProfileMsg::Choose(index))));
    let choices = Choices::new(options, profiles.active()).enabled(enabled);
    let end = if asks {
        let question = Label::new((strings.ask_delete_profile)(profiles.active() + 1));
        [
            Element::from(question).width(Length::Fill),
            button_when(enabled, strings.delete, msg(ProfileMsg::Delete)),
            button_when(enabled, strings.cancel, msg(ProfileMsg::AskDelete(false))),
        ]
    } else {
        [
            Element::spacer(),
            button_when(
                enabled && profiles.can_add(),
                strings.add,
                msg(ProfileMsg::Add),
            ),
            button_when(
                enabled && profiles.can_delete(),
                strings.delete,
                msg(ProfileMsg::AskDelete(true)),
            ),
        ]
    };
    // With a key of its own for the question, the keyboard focus does not go
    // from one "Delete" to the other.
    let end = Element::row(end.into())
        .spacing(Space::S)
        .align(Align::Center)
        .width(Length::Fill)
        .key(if asks { "question" } else { "buttons" });
    Element::row(vec![
        Label::new(strings.profile).into(),
        choices.into(),
        end,
    ])
    .spacing(Space::S)
    .align(Align::Center)
}

/// Returns the card with what the control wheel does. The names do not fit
/// in one row.
pub(crate) fn wheel_card(
    view: &DeviceView,
    current: WheelAction,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let rows = WheelAction::ALL
        .chunks(4)
        .map(|actions| {
            let selected = actions.iter().position(|&action| action == current);
            let options = actions.iter().map(|&action| {
                (
                    wheel_action_name(action, strings).to_owned(),
                    Msg::ChangeControl(view.key, ControlChange::Wheel(action)),
                )
            });
            Choices::new(options, selected.unwrap_or(actions.len()))
                .enabled(enabled)
                .into()
        })
        .collect();
    Card::new()
        .title(strings.wheel)
        .child(Element::column(rows).spacing(Space::S))
        .into()
}

const fn wheel_action_name(action: WheelAction, strings: &Strings) -> &'static str {
    match action {
        WheelAction::KeyBrightness => strings.wheel_key_brightness,
        WheelAction::Volume => strings.wheel_volume,
        WheelAction::Tracks => strings.wheel_tracks,
        WheelAction::Scroll => strings.wheel_scroll,
        WheelAction::ScrollSideways => strings.wheel_scroll_sideways,
        WheelAction::Zoom => strings.wheel_zoom,
        WheelAction::Nothing => strings.wheel_nothing,
    }
}

/// Returns the lighting tab content of `view`, with the not-connected note
/// when the keyboard is offline.
pub(crate) fn lighting_tab(
    view: &DeviceView,
    lighting_state: LightingState,
    control: Option<(&ControlConfig, &Selection)>,
    state: TabState,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some();
    let card = if let Some((control, selection)) = control {
        Some(controlled_lighting_card(
            view,
            lighting_state.brightness,
            (control, selection),
            state.help,
            strings,
        ))
    } else if view.supported.contains(&SettingKind::Lighting) {
        lighting_card(view, lighting_state, enabled, state.help, strings)
    } else {
        brightness_card(view, lighting_state.brightness, enabled, strings)
    };
    tab_section(view, card, state, strings)
}

/// Returns the tab with the settings of the device itself.
pub(crate) fn device_tab(view: &DeviceView, state: TabState, strings: &Strings) -> Element<Msg> {
    let card = polling_rate_card(view, view.connection.is_some(), state.help, strings);
    tab_section(view, card, state, strings)
}

/// Returns the OLED tab content of `view`, with the not-connected note when
/// the keyboard is offline.
pub(crate) fn oled_tab(
    view: &DeviceView,
    config: &OledConfig,
    state: TabState,
    strings: &Strings,
) -> Element<Msg> {
    let card = oled_card(view, config, view.connection.is_some(), state.help, strings);
    tab_section(view, Some(card), state, strings)
}

/// Returns the page with the cards of a keyboard tab. While the vendor
/// application of a keyboard that keeps its settings runs, the banner about
/// it says why the cards are disabled.
pub(crate) fn tab_section(
    view: &DeviceView,
    cards: impl IntoIterator<Item = Element<Msg>>,
    state: TabState,
    strings: &Strings,
) -> Element<Msg> {
    let notice = match (view.connection, view.keeps_settings) {
        (Some(_), _) => None,
        (None, false) => Some(strings.not_connected_hint),
        (None, true) if state.app_runs => None,
        (None, true) if view.restarts => Some(strings.keyboard_restarts),
        (None, true) => Some(strings.connect_keyboard),
    };
    device_page(cards.into_iter().collect(), notice)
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

/// Returns the drawing of a keyboard with the colors of its lights. While the
/// keyboard is in control they are not known, and nothing can be picked.
fn lights_map(
    layout: &'static KeyboardLayout,
    control: &ControlConfig,
    selection: &Selection,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let parts = layout
        .parts()
        .map(|part| {
            let color = control.color_of(part.id);
            map_part(part, strings)
                .light(enabled.then_some(Color::rgba(color.r, color.g, color.b, 255)))
                .selected(enabled && selection.parts().contains(&part.id))
        })
        .collect();
    let (width, height) = layout.size;
    let map = PartMap::new(Size::new(f32::from(width), f32::from(height)), parts).enabled(enabled);
    if !enabled {
        return map.into();
    }
    let is_empty = selection.parts().is_empty();
    map.cursor(selection.cursor())
        .on_pick(move |pick| {
            (pick != MapPick::Clear || !is_empty).then_some(Msg::Drawing(DrawingMsg::Pick(pick)))
        })
        .key("keyboard")
}

/// Returns `part` of a keyboard as a part of its drawing.
pub(crate) fn map_part(part: &KeyboardPart, strings: &Strings) -> MapPart {
    let place = part.place;
    let rect = Rect::new(
        f32::from(place.x),
        f32::from(place.y),
        f32::from(place.width),
        f32::from(place.height),
    );
    if part.kind == PartKind::Edge {
        MapPart::strip(rect)
    } else {
        MapPart::new(rect, part_label(part.label, strings))
    }
}

/// Returns the text on a part of the drawing.
pub(crate) const fn part_label(label: PartLabel, strings: &Strings) -> &'static str {
    match label {
        PartLabel::Printed(text) => text,
        PartLabel::Named(name) => match name {
            PartName::Profile => strings.part_profile,
            PartName::Wheel => strings.wheel,
            PartName::WheelRing => strings.part_wheel_ring,
            PartName::Lock => strings.part_lock,
            PartName::Logo => strings.part_logo,
            PartName::Mute => strings.part_mute,
            PartName::Stop => strings.part_stop,
            PartName::Previous => strings.part_previous,
            PartName::Play => strings.part_play,
            PartName::Next => strings.part_next,
        },
    }
}

/// Tells whether the parts a color would be for have several colors now.
fn has_several_colors(
    layout: &KeyboardLayout,
    control: &ControlConfig,
    selection: &Selection,
) -> bool {
    let picked = selection.parts();
    let mut colors = layout
        .parts()
        .filter(|part| picked.is_empty() || picked.contains(&part.id))
        .map(|part| control.color_of(part.id));
    let first = colors.next();
    colors.any(|color| Some(color) != first)
}

/// Returns the buttons that pick parts often picked together.
fn group_row(enabled: bool, strings: &Strings) -> Element<Msg> {
    let buttons = PartGroup::ALL
        .into_iter()
        .map(|group| {
            let name = match group {
                PartGroup::Wasd => "WASD",
                PartGroup::Letters => strings.group_letters,
                PartGroup::Arrows => strings.group_arrows,
                PartGroup::GKeys => strings.g_keys,
                PartGroup::Edge => strings.group_edge,
            };
            button_when(enabled, name, Msg::Drawing(DrawingMsg::PickGroup(group)))
        })
        .collect();
    Element::row(buttons).spacing(Space::S)
}

/// Returns the line that says what a color is for, with the buttons to drop
/// the selection and to take back a color.
fn selection_row(
    selection: &Selection,
    has_several_colors: bool,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let picked = selection.parts().len();
    let mut text = if picked == 0 {
        strings.whole_keyboard.to_owned()
    } else {
        (strings.parts_selected)(picked)
    };
    if has_several_colors {
        text = format!("{text} · {}", strings.several_colors);
    }
    Element::row(vec![
        Label::new(text).into(),
        Element::spacer(),
        button_when(
            enabled && picked > 0,
            strings.deselect,
            Msg::Drawing(DrawingMsg::Pick(MapPick::Clear)),
        ),
        button_when(
            enabled && selection.can_undo(),
            strings.undo,
            Msg::Drawing(DrawingMsg::UndoColor),
        ),
    ])
    .spacing(Space::S)
    .align(Align::Center)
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

/// Returns the lighting card of a keyboard that MyGearPanel can control. Its
/// brightness works also without that.
fn controlled_lighting_card(
    view: &DeviceView,
    shown: Brightness,
    (control, selection): (&ControlConfig, &Selection),
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let connected = view.connection.is_some();
    let enabled = connected && control.enabled;
    // The drawing shows no selection then, so the rest must not either.
    let nothing = Selection::default();
    let selection = if enabled { selection } else { &nothing };
    let is_mixed = enabled
        && view
            .layout
            .is_some_and(|layout| has_several_colors(layout, control, selection));
    let picked = Rc::new(selection.parts().clone());
    let on_color = {
        let picked = Rc::clone(&picked);
        move |color| {
            let change = if picked.is_empty() {
                ControlChange::Color(color)
            } else {
                ControlChange::Paint((*picked).clone(), color)
            };
            Msg::ChangeControl(key, change)
        }
    };
    // The sliders start from the first of several colors.
    let current = picked
        .first()
        .map_or(control.color, |&part| control.color_of(part));
    let selected = (control.enabled && !is_mixed).then_some(current);
    let mut card = Card::new().title(strings.lighting);
    if let Some(layout) = view.layout {
        card = card
            .child(lights_map(layout, control, selection, enabled, strings))
            .child(group_row(enabled, strings))
            .child(selection_row(selection, is_mixed, enabled, strings));
    }
    card = card.child(preset_swatches(
        strings.lighting_presets,
        selected,
        enabled,
        &on_color,
    ));
    if brightness(view).is_some() {
        card = card.child(brightness_control(key, shown, connected, strings));
    }
    for channel in channel_controls(current, enabled, &on_color, strings) {
        card = card.child(channel);
    }
    for row in effect_rows(view, control, enabled, strings) {
        card = card.child(row);
    }
    with_help(card, HelpTopic::KeyColors, strings.key_colors_hint, help).into()
}

/// Returns the RGB lighting and brightness card when the keyboard supports it.
fn lighting_card(
    view: &DeviceView,
    state: LightingState,
    enabled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let caps = view.capabilities.lighting?;
    if !view.supported.contains(&SettingKind::Lighting) {
        return None;
    }
    let key = view.key;
    let is_static = matches!(state.mode, Lighting::Static(_));
    let color_enabled = enabled && is_static;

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

    let mut card = Card::new()
        .title(strings.lighting)
        .child(Choices::new(modes, selected_mode).enabled(enabled));

    let on_color = move |color| Msg::ApplySetting(key, Setting::Lighting(Lighting::Static(color)));
    if caps.static_color {
        let selected = is_static.then_some(state.color);
        card = card.child(preset_swatches(
            strings.lighting_presets,
            selected,
            color_enabled,
            on_color,
        ));
    }
    if caps.brightness.is_supported() && view.supported.contains(&SettingKind::Brightness) {
        card = card.child(brightness_control(
            key,
            state.brightness,
            color_enabled,
            strings,
        ));
    }
    if caps.static_color {
        for channel in channel_controls(state.color, color_enabled, &on_color, strings) {
            card = card.child(channel);
        }
    }
    Some(with_help(card, HelpTopic::Lighting, strings.lighting_hint, help).into())
}

/// Returns the rows with the lighting effects and the options of the chosen
/// one. What it does not have keeps its place and cannot be used.
fn effect_rows(
    view: &DeviceView,
    control: &ControlConfig,
    enabled: bool,
    strings: &Strings,
) -> [Element<Msg>; 6] {
    let key = view.key;
    let effect = control.effect;
    let change = move |effect| Msg::ChangeControl(key, ControlChange::Effect(effect));
    // One row would be too wide for the smallest window.
    let half = EffectKind::ALL.len().div_ceil(2);
    let kinds = EffectKind::ALL.chunks(half).map(|kinds| {
        let options = kinds.iter().map(|&kind| {
            let msg = change(LightEffect { kind, ..effect });
            (effect_name(kind, strings).to_owned(), msg)
        });
        let chosen = kinds.iter().position(|&kind| kind == effect.kind);
        let choices = Choices::new(options, chosen.unwrap_or(usize::MAX));
        choices.enabled(enabled).into()
    });
    let kinds = Element::column(vec![
        Label::new(strings.effect).role(TextRole::Caption).into(),
        Element::column(kinds.collect()).spacing(Space::S),
    ]);
    let speeds = Speed::ALL.map(|speed| {
        let name = match speed {
            Speed::Slow => strings.speed_slow,
            Speed::Normal => strings.speed_normal,
            Speed::Fast => strings.speed_fast,
        };
        (name.to_owned(), change(LightEffect { speed, ..effect }))
    });
    let speed = Speed::ALL.iter().position(|&speed| speed == effect.speed);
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
    let waves = WaveColors::ALL.map(|wave| {
        let name = match wave {
            WaveColors::Rainbow => strings.wave_rainbow,
            WaveColors::Two => strings.wave_two_colors,
        };
        (name.to_owned(), change(LightEffect { wave, ..effect }))
    });
    let wave = WaveColors::ALL.iter().position(|&wave| wave == effect.wave);
    let is_moving = enabled && effect.kind != EffectKind::Static;
    let is_wave = enabled && effect.kind == EffectKind::Wave;
    let has_rainbow = enabled && effect.kind.has_rainbow();
    let swatches = |caption, at: usize| {
        let is_used = enabled && at < effect.color_count();
        preset_swatches(caption, Some(effect.colors[at]), is_used, move |color| {
            let mut colors = effect.colors;
            colors[at] = color;
            change(LightEffect { colors, ..effect })
        })
    };
    let includes_all = Switch::new(strings.effect_all, control.effect_all);
    let includes_all = if is_moving {
        let msg = ControlChange::EffectAll(!control.effect_all);
        includes_all.on_toggle(Msg::ChangeControl(key, msg))
    } else {
        includes_all
    };
    [
        kinds.spacing(Space::Xs).key(strings.effect),
        Element::row(vec![
            choices_row(strings.effect_speed, speeds, speed, is_moving),
            choices_row(strings.effect_colors, waves, wave, has_rainbow),
        ])
        .spacing(Space::L),
        choices_row(strings.effect_direction, directions, direction, is_wave),
        swatches(strings.effect_color, 0),
        swatches(strings.effect_second_color, 1),
        includes_all.into(),
    ]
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
    }
}

/// Returns the buttons with `options` under their caption.
fn choices_row(
    caption: &str,
    options: impl IntoIterator<Item = (String, Msg)>,
    selected: Option<usize>,
    enabled: bool,
) -> Element<Msg> {
    let choices = Choices::new(options, selected.unwrap_or(usize::MAX)).enabled(enabled);
    Element::column(vec![
        Label::new(caption).role(TextRole::Caption).into(),
        choices.into(),
    ])
    .spacing(Space::Xs)
    .key(caption)
}

/// Returns the preset [`ColorSwatch`] row under its `caption`, with the swatch
/// of the color `selected` chosen.
fn preset_swatches(
    caption: &str,
    selected: Option<RgbColor>,
    enabled: bool,
    on_color: impl Fn(RgbColor) -> Msg,
) -> Element<Msg> {
    let swatches: Vec<Element<Msg>> = LIGHTING_PRESETS
        .into_iter()
        .map(|preset| {
            let swatch = ColorSwatch::new(Color::rgba(preset.r, preset.g, preset.b, 255))
                .selected(selected == Some(preset));
            if enabled {
                swatch.on_click(on_color(preset))
            } else {
                swatch
            }
            .into()
        })
        .collect();
    Element::column(vec![
        Label::new(caption).role(TextRole::Caption).into(),
        Element::row(swatches).spacing(Space::S),
    ])
    .spacing(Space::Xs)
    .key(caption)
}

/// Returns the sliders for the red, green and blue part of `color`.
fn channel_controls(
    color: RgbColor,
    enabled: bool,
    on_color: &(impl Fn(RgbColor) -> Msg + Clone + 'static),
    strings: &Strings,
) -> [Element<Msg>; 3] {
    let (on_red, on_green, on_blue) = (on_color.clone(), on_color.clone(), on_color.clone());
    [
        channel_control(strings.lighting_red, color.r, enabled, move |r| {
            on_red(RgbColor { r, ..color })
        }),
        channel_control(strings.lighting_green, color.g, enabled, move |g| {
            on_green(RgbColor { g, ..color })
        }),
        channel_control(strings.lighting_blue, color.b, enabled, move |b| {
            on_blue(RgbColor { b, ..color })
        }),
    ]
}
/// Returns the labelled `0..=100%` brightness slider and number field.
fn brightness_control(
    key: crate::settings_store::DeviceKey,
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

/// Returns a labelled `0..=255` RGB channel slider and number field.
fn channel_control(
    label: &str,
    value: u8,
    enabled: bool,
    on_set: impl Fn(u8) -> Msg + 'static,
) -> Element<Msg> {
    let on_set = Rc::new(on_set);
    let set = Rc::clone(&on_set);
    let apply = move |channel: u8| (channel != value).then(|| set(channel));
    let step = apply.clone();
    let field = NumberField::new(u32::from(value))
        .digits(3)
        .enabled(enabled)
        .on_commit(move |number| {
            let clamped = u8::try_from(number.min(u32::from(u8::MAX))).unwrap_or(u8::MAX);
            apply(clamped)
        })
        .on_step(move |steps| {
            let next = (i32::from(value) + steps).clamp(0, i32::from(u8::MAX));
            u8::try_from(next).ok().and_then(&step)
        });
    let slider = Slider::new(usize::from(value), usize::from(u8::MAX) + 1, move |pos| {
        on_set(u8::try_from(pos).unwrap_or(u8::MAX))
    })
    .page(16)
    .enabled(enabled)
    .with_field(field, |pos| {
        u32::try_from(pos).unwrap_or(u32::from(u8::MAX))
    });
    slider_row(label, slider)
}

/// Returns the OLED live display card: master on/off switch, refresh interval
/// picker and metric toggles (up to [`MAX_ACTIVE_METRICS`]).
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
    let mut metrics_column = vec![
        Label::new(strings.oled_metrics)
            .role(TextRole::Caption)
            .into(),
    ];
    for metric in OledMetric::ALL {
        let on = config.contains(metric);
        let switch = Switch::new(metric_label(metric, strings), on);
        let can_toggle = enabled && config.enabled && (on || !full);
        metrics_column.push(
            if can_toggle {
                switch.on_toggle(Msg::ToggleOledMetric(key, metric))
            } else {
                switch
            }
            .into(),
        );
    }

    let card = Card::new()
        .title(strings.oled_display)
        .child(master)
        .child(
            Element::column(vec![
                Label::new(strings.oled_refresh_interval)
                    .role(TextRole::Caption)
                    .into(),
                interval_picker.into(),
            ])
            .spacing(Space::S),
        )
        .child(Element::column(metrics_column).spacing(Space::S));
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
