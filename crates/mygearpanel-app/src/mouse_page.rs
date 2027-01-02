//! The settings of the selected mouse on the main page, and how the page
//! words the state of a device and the problems of the device worker.
//!
//! Every control sends a [`Msg`]; [`update`](crate::app::update) turns it
//! into a request for the device worker, which checks the value against
//! the device before sending it. A mouse that is not connected (asleep, off,
//! out of range) keeps its last values on screen with every control
//! disabled.

use std::rc::Rc;

use mygearpanel_core::{
    Connection, Dpi, DpiLevels, DpiRange, LiftOff, ScrollGuard, Setting, SettingKind, SurfaceMode,
    SwitchMode,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::canvas::TextAlign;
use mygearpanel_ui::element::Align;
use mygearpanel_ui::theme::{Glyph, Space};
use mygearpanel_ui::widget::{
    Button, Choices, Group, Label, Note, NumberField, ProgressBar, Slider, Switch,
};
use mygearpanel_ui::{Element, Length};

use crate::app::{
    AppProblem, DeviceTab, DpiAxis, HelpTopic, LevelChange, Model, Msg, shown_dpi_xy,
    shown_scroll_guard,
};
use crate::device_page::TabContent;
use crate::devices::{DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure};
use crate::drawings::{self, PartNote, mouse};
use crate::headset_page;
use crate::keyboard_page::Drawing;
use crate::setting_rows::{NumberSteps, named_row, row_name, steps_row, with_help};

/// The levels of a mouse that the user never changed, where the device accepts them.
const DPI_PRESETS: [u32; 4] = [400, 800, 1600, 3200];

/// Digits the DPI field has room for (44 000).
const DPI_DIGITS: usize = 5;

/// Returns the settings groups of the mouse `view`.
///
/// `levels` are the sensitivities to show: what the user asked for until
/// the device worker reports it (see `Model::pending_dpi`), else the
/// reported ones. `separate_xy` says whether the user switched on separate X
/// and Y; the switch is also on while X and Y differ. `reach` is what the bar about the
/// movement of the hand shows, see [`reach`]. `help` is the
/// explanation that is open.
pub(crate) fn settings(
    view: &DeviceView,
    levels: Option<DpiLevels>,
    separate_xy: bool,
    reach: Option<(Dpi, u32)>,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> TabContent {
    let groups = [
        levels.and_then(|levels| dpi_group(view, levels, separate_xy, reach, help, strings)),
        surface_group(view, help, strings),
    ];
    TabContent::new(groups.into_iter().flatten())
}

/// Returns the X and Y sensitivity of `view`: the saved X/Y values, or the
/// saved DPI on both axes.
pub(crate) fn dpi_xy(view: &DeviceView) -> Option<(Dpi, Dpi)> {
    let mut plain = None;
    for setting in &view.settings {
        match *setting {
            Setting::DpiXy { x, y } => return Some((x, y)),
            Setting::Dpi(dpi) => plain = Some((dpi, dpi)),
            Setting::DpiLevels(_)
            | Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Surface(_)
            | Setting::Switches(_)
            | Setting::ScrollGuard(_)
            | Setting::Lighting(_)
            | Setting::Brightness(_)
            | Setting::Sleep(_)
            | Setting::Debounce(_)
            | Setting::StoredLight(_)
            | Setting::Headset(_) => {}
        }
    }
    plain
}

/// Returns the levels of the DPI of `view`: the saved ones, or else the starting ones. The
/// one in use always has the DPI in force. Where an older version or the command line changed
/// that alone, it is the level with this DPI, or else the one in use gets it.
/// A mouse for which the app keeps no levels has that one, and so has one whose own memory
/// tells none.
pub(crate) fn dpi_levels(view: &DeviceView) -> Option<DpiLevels> {
    let in_force = dpi_xy(view)?;
    let range = view.capabilities.dpi.as_ref();
    let keeps_levels = view.supported.contains(&SettingKind::DpiLevels);
    let Some(range) = range.filter(|_| keeps_levels) else {
        return DpiLevels::new(&[in_force], 0).ok();
    };
    let takes_xy = view.supported.contains(&SettingKind::DpiXy);
    // One value that the mouse does not take would make it refuse every change of the levels.
    let nearest = |(x, y): (Dpi, Dpi)| {
        let y = if takes_xy { y } else { x };
        (range.nearest(x.get()), range.nearest(y.get()))
    };
    let in_force = nearest(in_force);
    let saved = view.settings.iter().find_map(|setting| match setting {
        Setting::DpiLevels(levels) => Some(levels),
        _ => None,
    });
    if saved.is_none() && view.shows_memory() {
        return DpiLevels::new(&[in_force], 0).ok();
    }
    let (mut levels, used): (Vec<_>, _) = if let Some(saved) = saved {
        let levels = saved.levels().iter().copied().map(nearest);
        (levels.collect(), Some(saved.used()))
    } else {
        let presets = DPI_PRESETS.into_iter().filter_map(|dpi| Dpi::new(dpi).ok());
        let presets = presets.filter(|&dpi| range.contains(dpi));
        (presets.map(|dpi| (dpi, dpi)).collect(), None)
    };
    // Of two equal levels the one in use stays so.
    let same = used.filter(|&used| levels[used] == in_force);
    let same = same.or_else(|| levels.iter().position(|&level| level == in_force));
    let used = same.or(used).unwrap_or_else(|| {
        levels.push(in_force);
        levels.len() - 1
    });
    levels[used] = in_force;
    DpiLevels::new(&levels, used).ok()
}

/// Returns the DPI `levels` of `view` after `change`; `None` if it cannot be done or changes
/// nothing.
pub(crate) fn changed_levels(
    view: &DeviceView,
    levels: DpiLevels,
    change: LevelChange,
) -> Option<DpiLevels> {
    match change {
        LevelChange::Choose(index) => Some(levels.choose(index)).filter(|it| *it != levels),
        LevelChange::Add => levels.add(view.capabilities.dpi.as_ref()?),
        LevelChange::Remove => levels.remove(),
    }
}

/// Returns why a device cannot be used now: it is not connected, or it
/// restarts.
const fn absence(view: &DeviceView, strings: &Strings) -> &'static str {
    if view.restarts {
        strings.restarting
    } else {
        strings.not_connected
    }
}

/// Returns the drawing of the mouse `view`, the same on each of its tabs: what it is set to
/// stands on it and beside it.
pub(crate) fn drawing(model: &Model, view: &DeviceView) -> Drawing {
    let strings = model.strings();
    let supports = |kind| view.supported.contains(&kind);
    let sensitivity = drawn_dpi_xy(model, view).map(|(x, y)| {
        // Axis names are the same in every language.
        let values = if x == y {
            vec![x.get().to_string()]
        } else {
            vec![format!("X {}", x.get()), format!("Y {}", y.get())]
        };
        let note = Note::Number {
            name: strings.sensor.to_owned(),
            at: mouse::ON_PALM,
            values,
            unit: strings.unit_dpi.to_owned(),
        };
        (mouse::DPI, DeviceTab::Sensor, note)
    });
    let callout = |part, from, name: &str, value: String| {
        let name = name.to_owned();
        let note = Note::Callout { from, name, value };
        (part, DeviceTab::Buttons, note)
    };
    let wheel = has_scroll_guard(view).then(|| {
        let time = shown_scroll_guard(model, view).guard.ms();
        let value = time.map_or_else(|| strings.snap_tap_off.to_owned(), |ms| format!("{ms} ms"));
        callout(mouse::WHEEL, mouse::ON_WHEEL, strings.wheel_bhop, value)
    });
    let switches = view.settings.iter().find_map(|setting| match setting {
        Setting::Switches(SwitchMode::Hybrid) => Some(strings.switches_hybrid),
        Setting::Switches(SwitchMode::Optical) => Some(strings.switches_optical_short),
        _ => None,
    });
    let main_buttons = switches
        .filter(|_| supports(SettingKind::Switches))
        .map(|mode| {
            let (part, from) = (mouse::MAIN_BUTTONS, mouse::ON_MAIN_BUTTON);
            callout(part, from, strings.main_buttons_short, mode.to_owned())
        });
    let notes = [sensitivity, wheel, main_buttons].into_iter().flatten();
    let notes = notes.map(|(part, tab, note)| PartNote { part, tab, note });
    mouse::SHEET.drawing(view, drawings::mouse(view.parts), notes.collect())
}

/// Returns the X and Y sensitivity for the drawing of `view`: as on its tab, and while a slider
/// is dragged the one under its thumb.
fn drawn_dpi_xy(model: &Model, view: &DeviceView) -> Option<(Dpi, Dpi)> {
    let (x, y) = shown_dpi_xy(model, view)?;
    let dragged = model.dragged_dpi.filter(|(key, ..)| *key == view.key);
    Some(match dragged {
        Some((_, DpiAxis::Both, dpi)) => (dpi, dpi),
        Some((_, DpiAxis::X, dpi)) => (dpi, y),
        Some((_, DpiAxis::Y, dpi)) => (x, dpi),
        None => (x, y),
    })
}

/// Returns what the bar about the movement of the hand is about: the X under the thumb or in
/// force, and the width of the screen in pixels; `None` while that is not known.
pub(crate) fn reach(model: &Model, view: &DeviceView) -> Option<(Dpi, u32)> {
    let screen = model.screen_width.filter(|&width| width > 0)?;
    drawn_dpi_xy(model, view).map(|(x, _)| (x, screen))
}

/// Returns what part of a screen `screen` pixels wide the cursor crosses when the hand moves
/// 2.5 cm (one inch: as many counts as the DPI, and one count is one pixel): a bar, full from
/// 100 %, and the percent, which counts on. The text has the room of the one of `highest`, so
/// the bar keeps its width while a slider is dragged.
fn reach_row(x: Dpi, highest: Dpi, screen: u32, strings: &Strings) -> Element<Msg> {
    let percent = |dpi: Dpi| (dpi.get() * 100 + screen / 2) / screen;
    let share = f64::from(x.get()) / f64::from(screen);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a share of a bar needs no more"
    )]
    let bar = ProgressBar::new(share as f32);
    let shown = (strings.of_screen)(percent(x));
    let told = (strings.in_words)(&shown);
    // It ends where the field of the slider above ends.
    let text = Label::new(shown).align(TextAlign::End);
    let text = text.room_for((strings.of_screen)(percent(highest)));
    let text = Element::from(text).told(told);
    let shown = Element::row(vec![Element::from(bar).width(Length::Fill), text])
        .spacing(Space::M)
        .align(Align::Center);
    named_row(strings.hand_moves, shown.width(Length::Fill), true)
}

/// Returns how a device is connected, or why it cannot be used now.
pub(crate) const fn connection_text(view: &DeviceView, strings: &Strings) -> &'static str {
    match view.connection {
        None => absence(view, strings),
        Some(Connection::Wired) => strings.connection_cable,
        Some(Connection::Wireless) => strings.connection_wireless,
        Some(Connection::Bluetooth) => strings.connection_bluetooth,
    }
}

/// Returns how a device is connected and its battery ("Wireless receiver · 85%"); or that it
/// is not connected and the last level of its battery.
pub(crate) fn state_line(view: &DeviceView, strings: &Strings) -> String {
    with_battery(connection_text(view, strings), view, strings)
}

/// Returns `state` of `view` with the level of its battery, if it is known: the last one if
/// it is not connected.
pub(crate) fn with_battery(state: &str, view: &DeviceView, strings: &Strings) -> String {
    battery_text(view, strings).map_or_else(
        || state.to_owned(),
        |battery| format!("{state} · {battery}"),
    )
}

/// Returns the level of the battery of `view`, if it is known: the last one if it is not connected.
fn battery_text(view: &DeviceView, strings: &Strings) -> Option<String> {
    let battery = view.battery?;
    Some(if view.connection.is_none() {
        (strings.battery_last)(battery.percent)
    } else {
        (strings.battery_level)(battery.percent, battery.charging)
    })
}

/// Returns `state`, a text about `view`, as a screen reader is told: a level alone does not say
/// that it is the one of the battery, e.g. "Wireless receiver, battery 85%".
pub(crate) fn told_state(state: &str, view: &DeviceView, strings: &Strings) -> String {
    let told = state.replace(" · ", ", ");
    match battery_text(view, strings) {
        Some(level) => {
            let whole = format!("{} {level}", strings.battery.to_lowercase());
            told.replacen(&level, &whole, 1)
        }
        None => told,
    }
}

/// Returns what stands beside the name of a device while no badge stands there in its
/// place: how full its battery is; how it is connected if it has no battery; and while it
/// is not connected the same as its [state](state_line).
pub(crate) fn head_state(view: &DeviceView, strings: &Strings) -> String {
    match view.battery {
        Some(battery) if view.connection.is_some() => {
            (strings.battery_level)(battery.percent, battery.charging)
        }
        _ => state_line(view, strings),
    }
}

/// Returns the text of a problem of the app.
pub(crate) fn problem_text(problem: AppProblem, strings: &Strings) -> String {
    match problem {
        AppProblem::NotSaved(SaveFailure::NoLocation) => strings.save_no_location.to_owned(),
        AppProblem::NotSaved(SaveFailure::Io(_)) => strings.save_failed.to_owned(),
        AppProblem::WorkerNotStarted(_) => strings.worker_failed.to_owned(),
    }
}

/// Returns the name of the setting `kind` within a sentence.
pub(crate) const fn setting_name(kind: SettingKind, strings: &Strings) -> &'static str {
    match kind {
        SettingKind::Dpi | SettingKind::DpiLevels => strings.setting_dpi,
        SettingKind::DpiXy => strings.setting_dpi_xy,
        SettingKind::PollingRate => strings.setting_polling_rate,
        SettingKind::LiftOff => strings.setting_lift_off,
        SettingKind::Surface => strings.setting_surface,
        SettingKind::Switches => strings.setting_switches,
        SettingKind::ScrollGuard => strings.setting_scroll_guard,
        SettingKind::Lighting => strings.setting_lighting,
        SettingKind::Brightness => strings.setting_brightness,
        SettingKind::Sleep => strings.setting_sleep,
        SettingKind::Debounce => strings.setting_debounce,
        SettingKind::StoredLight => strings.setting_stored_light,
        SettingKind::Headset(kind) => headset_page::failure_name(kind, strings),
    }
}

/// Returns what the device `view` did not do, and why.
pub(crate) fn failure_text(
    failure: DeviceFailure,
    view: Option<&DeviceView>,
    strings: &Strings,
) -> String {
    let setting = failure.setting;
    let setting = setting.map_or(strings.setting_all, |kind| setting_name(kind, strings));
    let action = match failure.action {
        FailedAction::Apply => (strings.failure_apply)(setting),
        FailedAction::Restore => (strings.failure_restore)(setting),
        FailedAction::Read => (strings.failure_read)(setting),
        FailedAction::TakeControl => strings.failure_take_control.to_owned(),
        FailedAction::ReleaseControl => strings.failure_release_control.to_owned(),
        FailedAction::Save => strings.failure_save.to_owned(),
        FailedAction::ChangeKeyColors => (strings.failure_apply)(strings.setting_key_colors),
        FailedAction::ChangeKeyPair => (strings.failure_apply)(strings.setting_snap_tap),
        FailedAction::ChangeStoredKey => strings.failure_change_key.to_owned(),
    };
    format!("{action} {}", reason_text(failure.reason, view, strings))
}

/// Returns the sentence about `reason`, why the device `view` did not do something.
pub(crate) fn reason_text(
    reason: FailureReason,
    view: Option<&DeviceView>,
    strings: &Strings,
) -> &'static str {
    let answers_one_computer = view.is_some_and(|view| view.answers_one_computer);
    match reason {
        FailureReason::NotConnected if answers_one_computer => strings.headset_silent,
        FailureReason::NotConnected => strings.reason_not_connected,
        FailureReason::TimedOut => strings.reason_timed_out,
        FailureReason::InvalidValue => strings.reason_invalid_value,
        FailureReason::Unsupported => strings.reason_unsupported,
        FailureReason::Protocol => strings.reason_protocol,
        FailureReason::Transport => strings.reason_transport,
        FailureReason::NoBackup => strings.reason_no_backup,
        FailureReason::ChangedMeanwhile => strings.reason_changed_meanwhile,
    }
}

/// Returns the DPI `levels` of the mouse `view`, of which one is in use; `None` if the app
/// keeps none for it.
pub(crate) fn level_choices(
    view: &DeviceView,
    levels: DpiLevels,
    strings: &Strings,
) -> Option<Element<Msg>> {
    if !view.supported.contains(&SettingKind::DpiLevels) {
        return None;
    }
    let options = levels.levels().iter().enumerate();
    let options = options.map(|(index, &level)| {
        let choose = LevelChange::Choose(index);
        (level_label(level), Msg::DpiLevel(view.key, choose))
    });
    let choices = Choices::new(options, levels.used())
        .told(levels.levels().iter().map(|&level| told_level(level)))
        .enabled(view.can_change());
    let title = format!("{} ({})", strings.sensitivity, strings.unit_dpi);
    Some(Element::from(choices).told_group(title))
}

/// Returns what stands on the button of a level: "1600", or "800/1600" for X and Y.
pub(crate) fn level_label((x, y): (Dpi, Dpi)) -> String {
    if x == y {
        x.get().to_string()
    } else {
        format!("{}/{}", x.get(), y.get())
    }
}

/// Returns a level in words: "1600", or "X 800, Y 1600".
fn told_level((x, y): (Dpi, Dpi)) -> String {
    // Axis names are the same in every language.
    if x == y {
        x.get().to_string()
    } else {
        format!("X {}, Y {}", x.get(), y.get())
    }
}

/// Returns the levels with the buttons that add and remove one, which stay at the right end
/// of the first line when the levels go on in a next one.
fn levels_row(view: &DeviceView, levels: DpiLevels, strings: &Strings) -> Option<Element<Msg>> {
    let choices = level_choices(view, levels, strings)?;
    let button = |glyph, hint: &str, change| {
        let button = Button::square(glyph).hint(hint);
        let can = view.can_change() && changed_levels(view, levels, change).is_some();
        let button = if can {
            button.on_click(Msg::DpiLevel(view.key, change))
        } else {
            button
        };
        // A held key would add all levels there can be.
        Element::from(button).key(change).once_per_press()
    };
    let add = if levels.levels().len() == DpiLevels::MAX {
        strings.levels_full
    } else {
        strings.add_level
    };
    let remove = (strings.remove_level)(&told_level(levels.in_use()));
    let row = vec![
        choices.width(Length::Fill),
        button(Glyph::ADD, add, LevelChange::Add),
        // With one level left it is off, and the one before it is not.
        button(Glyph::DELETE, &remove, LevelChange::Remove).leaves_focus_near(),
    ];
    Some(Element::row(row).spacing(Space::S).align(Align::Start))
}

/// Tells whether X and Y of `view` are shown apart.
fn is_separate(view: &DeviceView, (x, y): (Dpi, Dpi), separate_xy: bool) -> bool {
    view.supported.contains(&SettingKind::DpiXy) && (separate_xy || x != y)
}

/// Returns the sentence that MyGearPanel keeps the values of `view`; empty while the mouse works
/// with its own.
const fn kept_by_app(view: &DeviceView, strings: &Strings) -> &'static str {
    if view.shows_memory() {
        ""
    } else {
        strings.values_kept_by_app
    }
}

/// Returns the sensitivity group: the levels, one slider for the one in use (two with separate X
/// and Y) and the X/Y switch.
fn dpi_group(
    view: &DeviceView,
    levels: DpiLevels,
    separate_xy: bool,
    reach: Option<(Dpi, u32)>,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    if !view.supported.contains(&SettingKind::Dpi) {
        return None;
    }
    let (x, y) = levels.in_use();
    let enabled = view.can_change();
    let range = Rc::new(view.capabilities.dpi.clone()?);
    let key = view.key;
    let has_xy = view.supported.contains(&SettingKind::DpiXy);
    let separate = is_separate(view, (x, y), separate_xy);
    let slider = |axis: DpiAxis, name: &str, value: Dpi| {
        // A screen reader also gets the unit, and what an axis alone is a value of.
        let told = match axis {
            DpiAxis::Both => name.to_owned(),
            _ => format!("{} {name}", strings.exact_value),
        };
        let label = row_name(name, enabled).told(format!("{told} ({})", strings.unit_dpi));
        Element::named(
            label,
            dpi_slider(
                &range,
                value,
                enabled,
                move |dpi| Msg::SetDpi(key, axis, dpi.get()),
                move |dpi| Msg::DragDpi(dpi.map(|dpi| (key, axis, dpi))),
            )
            // A drag ends with the mouse that it is for.
            .key((key, axis))
            .width(Length::Fill),
        )
        .key(name)
    };
    let mut group = Group::new().title(format!("{} ({})", strings.sensitivity, strings.unit_dpi));
    let levels = levels_row(view, levels, strings);
    let levels_help = levels.as_ref().map_or("", |_| strings.levels_help);
    if let Some(levels) = levels {
        group = group.child(levels);
    }
    // Axis names are the same in every language.
    group = if separate {
        group
            .child(slider(DpiAxis::X, "X", x))
            .child(slider(DpiAxis::Y, "Y", y))
    } else {
        group.child(slider(DpiAxis::Both, strings.exact_value, x))
    };
    if let Some((x, screen)) = reach {
        let highest = range.get(range.count() - 1).unwrap_or(x);
        group = group.child(reach_row(x, highest, screen, strings));
    }
    if has_xy {
        let switch = Switch::new(strings.dpi_separate_xy, separate);
        group = group.child(if enabled {
            switch.on_toggle(Msg::SetSeparateXy(key, !separate))
        } else {
            switch
        });
    }
    let text = [
        strings.dpi_hint,
        levels_help,
        if reach.is_some() {
            strings.reach_help
        } else {
            ""
        },
        kept_by_app(view, strings),
    ];
    let text = text.into_iter().filter(|part| !part.is_empty());
    let text = text.collect::<Vec<_>>().join(" ");
    Some(
        with_help(
            group,
            HelpTopic::Sensitivity,
            (strings.help_for)(strings.sensitivity),
            text,
            help,
        )
        .into(),
    )
}

/// Returns a slider over the DPI values the device takes, one position per
/// value, with a field for typing a value.
///
/// `on_set` makes the message for a new value. A typed value moves to the
/// nearest value the device takes; a saved value the device does not take
/// is shown at its nearest value.
/// `on_drag` makes the one for the value under the thumb while it is dragged; `None` ends a
/// drag that changed nothing.
pub(crate) fn dpi_slider(
    range: &Rc<DpiRange>,
    value: Dpi,
    enabled: bool,
    on_set: impl Fn(Dpi) -> Msg + Copy + 'static,
    on_drag: impl Fn(Option<Dpi>) -> Msg + 'static,
) -> Element<Msg> {
    let set = move |dpi: Dpi| (dpi != value).then(|| on_set(dpi));
    let position = range
        .index_of(value)
        .or_else(|| range.index_of(range.nearest(value.get())))
        .unwrap_or_default();
    let field = {
        let typed = Rc::clone(range);
        let stepped = Rc::clone(range);
        NumberField::new(value.get())
            .digits(DPI_DIGITS)
            .enabled(enabled)
            .on_commit(move |number| set(typed.nearest(number)))
            .on_step(move |steps| {
                let next = if steps > 0 {
                    stepped.next(value)
                } else {
                    stepped.previous(value)
                };
                next.and_then(set)
            })
    };
    let changed = Rc::clone(range);
    let dragged = Rc::clone(range);
    let cancelled = on_drag(None);
    let shown = Rc::clone(range);
    Slider::new(position, range.count(), move |position| {
        on_set(changed.get(position).unwrap_or(value))
    })
    .on_drag(move |position| on_drag(dragged.get(position)), cancelled)
    .enabled(enabled)
    .with_field(field, move |position| {
        shown.get(position).map_or(0, Dpi::get)
    })
}

/// Returns the name of `mode` on the page.
pub(crate) const fn surface_name(mode: SurfaceMode, strings: &Strings) -> &'static str {
    match mode {
        SurfaceMode::Auto => strings.surface_auto,
        SurfaceMode::Gaming => strings.surface_gaming,
        SurfaceMode::Standard => strings.surface_standard,
    }
}

/// Returns the name of `height` on the page.
pub(crate) const fn lift_off_name(height: LiftOff, strings: &Strings) -> &'static str {
    match height {
        LiftOff::Low => strings.lift_off_low,
        LiftOff::Medium => strings.lift_off_medium,
        LiftOff::High => strings.lift_off_high,
    }
}

/// Returns the name of `mode` on the page.
pub(crate) const fn switches_name(mode: SwitchMode, strings: &Strings) -> &'static str {
    match mode {
        SwitchMode::Hybrid => strings.switches_hybrid,
        SwitchMode::Optical => strings.switches_optical,
    }
}

/// Returns the choices between `options`, the names and values of one setting of `view`,
/// or `None` if it does not support it. Nothing is chosen while the value is unknown.
fn setting_choices<const N: usize>(
    view: &DeviceView,
    options: [(&str, Setting); N],
) -> Option<Choices<Msg>> {
    let kind = options.first()?.1.kind();
    if !view.supported.contains(&kind) {
        return None;
    }
    let mut settings = options.iter().map(|(_, setting)| setting);
    let selected = settings.position(|setting| view.settings.contains(setting));
    let options =
        options.map(|(name, setting)| (name.to_owned(), Msg::ApplySetting(view.key, setting)));
    let choices = Choices::new(options, selected.unwrap_or(N));
    Some(choices.enabled(view.can_change()))
}

/// Returns the group about the mouse pad: how the mouse reads it, and how high it can be
/// lifted from it, each only if the mouse has it.
fn surface_group(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let enabled = view.can_change();
    let modes = [
        SurfaceMode::Auto,
        SurfaceMode::Gaming,
        SurfaceMode::Standard,
    ];
    let modes = modes.map(|mode| (surface_name(mode, strings), Setting::Surface(mode)));
    // The mouse stores every change.
    let mode = setting_choices(view, modes).map(Choices::once_per_press);
    let heights = [LiftOff::Low, LiftOff::Medium, LiftOff::High];
    let heights = heights.map(|height| (lift_off_name(height, strings), Setting::LiftOff(height)));
    let rows = [
        (
            strings.surface_mode,
            mode,
            [strings.surface_help, strings.stored_in_mouse],
        ),
        (
            strings.lift_off,
            setting_choices(view, heights),
            [strings.lift_off_hint, strings.lift_off_auto_hint],
        ),
    ];
    let mut group = Group::new().title(strings.surface);
    let mut text = Vec::new();
    for (name, choices, sentences) in rows {
        let Some(choices) = choices else { continue };
        group = group.child(named_row(name, choices.into(), enabled));
        // A small letter goes on after the colon.
        let sentences = sentences.join(" ");
        let mut rest = sentences.chars();
        let first = rest.next().into_iter().flat_map(char::to_lowercase);
        let first: String = first.collect();
        text.push(format!("{name}: {first}{}", rest.as_str()));
    }
    if text.is_empty() {
        return None;
    }
    Some(
        with_help(
            group,
            HelpTopic::Surface,
            (strings.help_for)(strings.surface),
            text.join(" "),
            help,
        )
        .into(),
    )
}

/// The filter for a single scroll step, as displayed on the page of a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollGuardState {
    /// The filter now.
    pub guard: ScrollGuard,
    /// The last one with a time, for switching it on again.
    pub last: ScrollGuard,
}

/// Tells whether the filter for a single scroll step of `view` is shown: not if its own memory,
/// with which it works, does not tell it.
fn has_scroll_guard(view: &DeviceView) -> bool {
    let is_known = !view.shows_memory() || scroll_guard(view).is_some();
    is_known && view.supported.contains(&SettingKind::ScrollGuard)
}

/// Returns the filter for a single scroll step that `view` reported.
pub(crate) fn scroll_guard(view: &DeviceView) -> Option<ScrollGuard> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::ScrollGuard(guard) => Some(*guard),
        _ => None,
    })
}

/// Returns the tab with what the buttons and the wheel of the mouse `view` do.
pub(crate) fn buttons_tab(
    view: &DeviceView,
    guard: ScrollGuardState,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> TabContent {
    let groups = [
        switches_group(view, help, strings),
        scroll_guard_group(view, guard, help, strings),
    ];
    TabContent::new(groups.into_iter().flatten())
}

fn switches_group(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let options = [SwitchMode::Hybrid, SwitchMode::Optical];
    let options = options.map(|mode| (switches_name(mode, strings), Setting::Switches(mode)));
    // The mouse stores every change.
    let choices = setting_choices(view, options)?.once_per_press();
    let group = Group::new().title(strings.main_buttons).child(choices);
    let text = format!("{} {}", strings.switches_help, strings.stored_in_mouse);
    Some(
        with_help(
            group,
            HelpTopic::Switches,
            (strings.help_for)(strings.main_buttons),
            text,
            help,
        )
        .into(),
    )
}

/// Returns the group with the filter for a single scroll step: a switch and the time,
/// which can be changed while it is on. Its height is the same either way.
fn scroll_guard_group(
    view: &DeviceView,
    state: ScrollGuardState,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    if !has_scroll_guard(view) {
        return None;
    }
    let key = view.key;
    let enabled = view.can_change();
    let is_on = state.guard.ms().is_some();
    let other = if is_on { ScrollGuard::OFF } else { state.last };
    let switch = Switch::new(strings.scroll_guard, is_on).once_per_press();
    let switch = if enabled {
        switch.on_toggle(Msg::ApplySetting(key, Setting::ScrollGuard(other)))
    } else {
        switch
    };
    let steps = NumberSteps {
        min: u32::from(ScrollGuard::MIN_MS),
        max: u32::from(ScrollGuard::MAX_MS),
        step: u32::from(ScrollGuard::STEP_MS),
    };
    let ms = state.guard.ms().or(state.last.ms());
    let ms = u32::from(ms.unwrap_or(ScrollGuard::MIN_MS));
    let name = strings.scroll_guard_time;
    let time = steps_row(name, ms, steps, enabled && is_on, move |ms| {
        let ms = u16::try_from(ms).unwrap_or(ScrollGuard::MAX_MS);
        let guard = ScrollGuard::after_ms(ms).unwrap_or(ScrollGuard::DEFAULT);
        Msg::ApplySetting(key, Setting::ScrollGuard(guard))
    });
    let group = Group::new().switch(switch).child(time);
    let text = format!(
        "{} {}",
        strings.scroll_guard_help,
        kept_by_app(view, strings)
    );
    Some(
        with_help(
            group,
            HelpTopic::ScrollGuard,
            (strings.help_for)(strings.scroll_guard),
            text,
            help,
        )
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::sample::sample_mouse;
    use crate::settings_store::DeviceKey;

    fn levels_shown(view: &DeviceView) -> String {
        dpi_levels(view).expect("levels").to_string()
    }

    /// Returns the sample mouse with `x` and `y` in force and these saved levels.
    fn mouse_at((x, y): (u32, u32), saved: Option<&str>) -> DeviceView {
        let [x, y] = [x, y].map(|value| Dpi::new(value).unwrap());
        let mut view = sample_mouse();
        view.settings = vec![Setting::Dpi(x), Setting::DpiXy { x, y }];
        let saved = saved.map(|text| Setting::DpiLevels(text.parse().unwrap()));
        view.settings.extend(saved);
        view
    }

    #[test]
    fn mouse_without_levels_shows_the_four_values_and_its_own() {
        for (dpi, expected) in [
            ((1600, 1600), "400 800 [1600] 3200"),
            ((1200, 1200), "400 800 [1200] 1600 3200"),
            ((800, 1600), "400 800 [800,1600] 1600 3200"),
        ] {
            assert_eq!(levels_shown(&mouse_at(dpi, None)), expected);
        }

        let mut low = mouse_at((800, 800), None);
        let segment = mygearpanel_core::DpiSegment {
            from: 800,
            to: 2000,
            step: 400,
        };
        low.capabilities.dpi = DpiRange::new(vec![segment]).ok();
        assert_eq!(levels_shown(&low), "[800] 1600");

        low.settings.clear();
        assert_eq!(dpi_levels(&low), None, "the DPI is not known");
    }

    #[test]
    fn level_in_use_follows_a_dpi_changed_by_an_older_version() {
        let saved = "400 [800] 1600,1700";

        let same = mouse_at((800, 800), Some(saved));
        assert_eq!(levels_shown(&same), saved);
        let changed = mouse_at((3200, 3200), Some(saved));
        assert_eq!(levels_shown(&changed), "400 1600,1700 [3200]");
    }

    #[test]
    fn dpi_changed_outside_the_page_to_that_of_a_level_chooses_it() {
        for (dpi, saved, shown) in [
            ((800, 800), "400 800 [1600] 3200", "400 [800] 1600 3200"),
            ((1600, 1700), "[400] 1600 1600,1700", "400 1600 [1600,1700]"),
            // Of two equal levels the one in use stays so.
            ((800, 800), "400 800 [800] 3200", "400 800 [800] 3200"),
        ] {
            assert_eq!(levels_shown(&mouse_at(dpi, Some(saved))), shown, "{saved}");
        }
    }

    #[test]
    fn levels_of_a_mouse_with_one_sensitivity_have_equal_axes() {
        let mut view = mouse_at((800, 800), Some("400,500 [800,900] 1600"));
        view.supported.retain(|kind| *kind != SettingKind::DpiXy);
        view.settings.retain(|it| it.kind() != SettingKind::DpiXy);

        assert_eq!(levels_shown(&view), "400 [800] 1600");
    }

    #[test]
    fn saved_level_that_the_mouse_does_not_take_is_shown_as_the_nearest() {
        let saved = Some("50 [800] 1601,48000");

        assert_eq!(
            levels_shown(&mouse_at((800, 800), saved)),
            "100 [800] 1600,44000"
        );
    }

    #[test]
    fn failure_text_names_action_setting_and_reason() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x046d, 0xc547),
            action: FailedAction::Apply,
            setting: Some(SettingKind::PollingRate),
            reason: FailureReason::TimedOut,
        };

        let text = failure_text(failure, None, Language::English.strings());

        assert_eq!(
            text,
            "Could not change the polling rate. The device did not answer in time."
        );
    }

    #[test]
    fn failure_text_names_what_could_not_be_changed() {
        let stored_light = Some(SettingKind::StoredLight);
        for (action, setting, english, polish) in [
            (
                FailedAction::Apply,
                Some(SettingKind::Debounce),
                "debounce level",
                "filtr drgań",
            ),
            (
                FailedAction::Apply,
                stored_light,
                "light effect",
                "efekt podświetlenia",
            ),
            (
                FailedAction::ChangeKeyColors,
                None,
                "key colors",
                "kolory klawiszy",
            ),
            (
                FailedAction::ChangeKeyPair,
                None,
                "Snap Tap pair",
                "Snap Tap",
            ),
        ] {
            let failure = DeviceFailure {
                device: DeviceKey::new(0x0c45, 0x80cc),
                action,
                setting,
                reason: FailureReason::TimedOut,
            };

            let text = |language: Language| failure_text(failure, None, language.strings());

            let english = format!("Could not change the {english}.");
            assert!(text(Language::English).starts_with(&english));
            let polish = format!("Nie udało się zmienić ustawienia „{polish}”.");
            assert!(text(Language::Polish).starts_with(&polish));
        }
    }

    #[test]
    fn failure_text_of_a_stored_key_is_a_sentence_of_its_own() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x0c45, 0x80cc),
            action: FailedAction::ChangeStoredKey,
            setting: None,
            reason: FailureReason::TimedOut,
        };
        for (language, sentence) in [
            (Language::English, "Could not change what the key does."),
            (
                Language::Polish,
                "Nie udało się zmienić działania klawisza.",
            ),
        ] {
            let text = failure_text(failure, None, language.strings());
            assert!(text.starts_with(sentence), "{text}");
        }
    }

    #[test]
    fn failure_text_without_a_backup_says_that_nothing_was_changed() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x0c45, 0x80cc),
            action: FailedAction::Apply,
            setting: Some(SettingKind::Sleep),
            reason: FailureReason::NoBackup,
        };

        let text = failure_text(failure, None, Language::English.strings());

        assert!(text.ends_with(
            "The settings of the device could not be saved first, so nothing was changed."
        ));
    }

    #[test]
    fn failure_text_of_keys_that_were_changed_meanwhile_says_to_try_again() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x0c45, 0x80cc),
            action: FailedAction::ChangeKeyPair,
            setting: None,
            reason: FailureReason::ChangedMeanwhile,
        };

        let text = |language: Language| failure_text(failure, None, language.strings());

        assert_eq!(
            text(Language::English),
            "Could not change the Snap Tap pair. The keys were changed meanwhile, so nothing was \
             stored. Try again."
        );
        assert_eq!(
            text(Language::Polish),
            "Nie udało się zmienić ustawienia „Snap Tap”. Klawisze zmieniły się w \
             międzyczasie, więc nic nie zapisano. Spróbuj jeszcze raz."
        );
    }

    #[test]
    fn problem_text_of_save_failure_has_no_system_message() {
        let strings = Language::Polish.strings();

        let text = problem_text(
            AppProblem::NotSaved(SaveFailure::Io(std::io::ErrorKind::PermissionDenied)),
            strings,
        );

        assert_eq!(text, strings.save_failed);
    }
}
