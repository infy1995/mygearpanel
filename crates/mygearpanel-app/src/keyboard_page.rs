//! The settings of the selected keyboard on the main page.
//!
//! Composes `mygearpanel_ui` widgets only; every text comes from `Strings`.
//! When the keyboard is not connected, controls stay visible and disabled.

use mygearpanel_core::{Brightness, DeviceKind, Lighting, RgbColor, Setting, SettingKind};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Card, Choices, ColorSwatch, Label, NumberField, Slider, Switch};
use mygearpanel_ui::{Color, Element, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::devices::DeviceView;
use crate::mouse_page::polling_rate_card;
use crate::oled::{MAX_ACTIVE_METRICS, OledConfig, OledInterval, OledMetric};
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

/// Returns the lighting tab content of `view`, with the not-connected note
/// when the keyboard is offline.
pub(crate) fn lighting_tab(
    view: &DeviceView,
    lighting_state: LightingState,
    state: TabState,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some();
    let card = if view.supported.contains(&SettingKind::Lighting) {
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

/// Returns the page with the one card of a keyboard tab. While the vendor
/// application of a keyboard that keeps its settings runs, the banner about
/// it says why the card is disabled.
fn tab_section(
    view: &DeviceView,
    card: Option<Element<Msg>>,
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
    device_page(card.into_iter().collect(), notice)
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

    if caps.static_color {
        card = card.child(preset_swatches(
            key,
            state.color,
            is_static,
            color_enabled,
            strings,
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
        card = card
            .child(channel_control(
                strings.lighting_red,
                state.color.r,
                color_enabled,
                move |r| {
                    Msg::ApplySetting(
                        key,
                        Setting::Lighting(Lighting::Static(RgbColor { r, ..state.color })),
                    )
                },
            ))
            .child(channel_control(
                strings.lighting_green,
                state.color.g,
                color_enabled,
                move |g| {
                    Msg::ApplySetting(
                        key,
                        Setting::Lighting(Lighting::Static(RgbColor { g, ..state.color })),
                    )
                },
            ))
            .child(channel_control(
                strings.lighting_blue,
                state.color.b,
                color_enabled,
                move |b| {
                    Msg::ApplySetting(
                        key,
                        Setting::Lighting(Lighting::Static(RgbColor { b, ..state.color })),
                    )
                },
            ));
    }

    Some(with_help(card, HelpTopic::Lighting, strings.lighting_hint, help).into())
}

/// Returns the preset [`ColorSwatch`] row under its caption.
fn preset_swatches(
    key: crate::settings_store::DeviceKey,
    current: RgbColor,
    is_static: bool,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let swatches: Vec<Element<Msg>> = LIGHTING_PRESETS
        .into_iter()
        .map(|preset| {
            let swatch = ColorSwatch::new(Color::rgba(preset.r, preset.g, preset.b, 255))
                .selected(is_static && preset == current);
            if enabled {
                swatch.on_click(Msg::ApplySetting(
                    key,
                    Setting::Lighting(Lighting::Static(preset)),
                ))
            } else {
                swatch
            }
            .into()
        })
        .collect();
    Element::column(vec![
        Label::new(strings.lighting_presets)
            .role(TextRole::Caption)
            .into(),
        Element::row(swatches).spacing(Space::S),
    ])
    .spacing(Space::Xs)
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
    on_set: impl Fn(u8) -> Msg + Copy + 'static,
) -> Element<Msg> {
    let apply = move |channel: u8| (channel != value).then(|| on_set(channel));
    let field = NumberField::new(u32::from(value))
        .digits(3)
        .enabled(enabled)
        .on_commit(move |number| {
            let clamped = u8::try_from(number.min(u32::from(u8::MAX))).unwrap_or(u8::MAX);
            apply(clamped)
        })
        .on_step(move |steps| {
            let next = (i32::from(value) + steps).clamp(0, i32::from(u8::MAX));
            u8::try_from(next).ok().and_then(apply)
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
