//! The group "Backup of the settings", the same for every device whose driver can put its
//! backup back.
//!
//! The parts of the backup keep their places from the first look until all are back; only
//! what stands at each of them changes. So nothing moves while the device is being written.

use mygearpanel_core::{DeviceKind, Equalizer, HeadsetSettingKind, KeyLayer, SettingKind};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::tell::Tone;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{Button, Group, Icon, IconTone, Label};
use mygearpanel_ui::{Align, Element, Length, Space, TextRole};

use crate::app::{DeviceTab, HelpTopic, Msg};
use crate::calendar::Date;
use crate::device_tabs::tab_of;
use crate::devices::{
    BackupState, Comparison, DeviceView, LightNote, RestoreFailure, RestorePart, RestoreProblem,
    RestoreState, RestoreTask, RestoreView,
};
use crate::mouse_page::reason_text;
use crate::setting_rows::{muted, titled_row, warning, with_help};

/// How many parts stand side by side in a small window, and in a wide one.
const COLUMNS: usize = 2;
const WIDE_COLUMNS: usize = 3;

/// What there is to say about a part. Of parts that share a place the greatest one counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PartState {
    /// The backup has it.
    Saved,
    /// The device has the same.
    Same,
    /// It differs, but it is not put back.
    Stays,
    Restored,
    /// It is written later.
    Waiting,
    Differs,
    Writing,
    /// It could not be written.
    Missing,
}

impl PartState {
    /// Returns the state of `part` in `restore`.
    fn of(part: RestorePart, restore: &RestoreView) -> Self {
        match &restore.state {
            RestoreState::Idle | RestoreState::Comparing => Self::Saved,
            RestoreState::Compared if restore.found.parts.contains(&part) => Self::Differs,
            RestoreState::Restoring { restored, .. }
            | RestoreState::Restored(restored)
            | RestoreState::Failed(RestoreFailure { restored, .. })
                if restored.contains(&part) =>
            {
                Self::Restored
            }
            RestoreState::Restoring { current, .. } if *current == part => Self::Writing,
            RestoreState::Restoring { waiting, .. } if waiting.contains(&part) => Self::Waiting,
            RestoreState::Failed(failure) if failure.missing.contains(&part) => Self::Missing,
            // Only the comparison failed.
            RestoreState::Failed(failure) if failure.missing.is_empty() => Self::Saved,
            _ if restore.found.left_out.contains(&part) => Self::Stays,
            RestoreState::Compared
            | RestoreState::Restoring { .. }
            | RestoreState::Restored(_)
            | RestoreState::Failed(_) => Self::Same,
        }
    }

    const fn text(self, strings: &Strings) -> &'static str {
        match self {
            Self::Saved => strings.backup_part_saved,
            Self::Same => strings.backup_part_same,
            Self::Stays => strings.backup_part_stays,
            Self::Restored => strings.backup_part_restored,
            Self::Waiting => strings.backup_part_waiting,
            Self::Differs => strings.backup_part_differs,
            Self::Writing => strings.backup_part_writing,
            Self::Missing => strings.backup_part_missing,
        }
    }

    const fn tone(self) -> IconTone {
        match self {
            Self::Saved | Self::Same | Self::Stays | Self::Waiting => IconTone::Muted,
            Self::Differs | Self::Writing => IconTone::Normal,
            Self::Restored => IconTone::Success,
            Self::Missing => IconTone::Warning,
        }
    }
}

/// A place in the group, for a part or for those that belong together.
struct Place {
    glyph: Glyph,
    name: &'static str,
    state: PartState,
}

/// Returns the group about the backup of `view`; `None` if it has nothing to put back.
pub(crate) fn restore_group(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let restore = view.restore.as_ref()?;
    let group = Group::new()
        .title(strings.backup)
        .child(match &restore.backup {
            BackupState::Missing => muted(strings.backup_none),
            BackupState::Unreadable => warning(strings.backup_unreadable),
            BackupState::Saved {
                at,
                parts,
                follows_damaged,
            } => {
                let damaged = follows_damaged.then_some(strings.backup_follows_damaged);
                saved(view, restore, *at, parts, damaged, strings)
            }
        });
    let mut text = strings.backup_help.to_owned();
    if view.info.kind == DeviceKind::Keyboard {
        text.push(' ');
        text.push_str(strings.backup_help_macros);
    }
    Some(
        with_help(
            group,
            HelpTopic::Backup,
            (strings.help_for)(strings.backup),
            text,
            help,
        )
        .into(),
    )
}

/// Returns what the group shows of a backup with `parts` that was saved `at` that time, with
/// a word about an earlier `damaged` one.
fn saved(
    view: &DeviceView,
    restore: &RestoreView,
    at: Option<u64>,
    parts: &[RestorePart],
    damaged: Option<&str>,
    strings: &Strings,
) -> Element<Msg> {
    let saved = at.map(|at| (strings.backup_saved_on)(&date_of(at, strings)));
    let saved = saved.unwrap_or_else(|| strings.backup_saved.to_owned());
    let head = titled_row(vec![
        Icon::new(Glyph::SAVE).tone(IconTone::Muted).into(),
        Label::new(saved).into(),
    ]);
    let places = places_of(parts, restore, strings);
    let places = Element::grid(
        COLUMNS,
        Space::L,
        places.iter().map(|it| part_row(it, strings)).collect(),
    )
    .spacing(Space::M)
    .widens_to(WIDE_COLUMNS, |theme| theme.metrics.row_label_width * 1.4);
    let exceptions = notes(restore, strings);
    let line = Element::row(vec![
        outcome(view, restore, !exceptions.is_empty(), strings).width(Length::Fill),
        buttons(view, restore, strings),
    ])
    .spacing(Space::M)
    .align(Align::Center);
    let notes: Vec<&str> = damaged
        .into_iter()
        .chain(exceptions.iter().map(String::as_str))
        .collect();
    let notes = (!notes.is_empty()).then(|| {
        let rows = notes.iter().map(|note| note_row(note));
        Element::column(rows.collect()).spacing(Space::S)
    });
    Element::column(
        [head, places]
            .into_iter()
            .chain(notes)
            .chain([line])
            .collect(),
    )
    .spacing(Space::M)
}

/// Returns the day of `at` with its year: "2 Dec 2026".
fn date_of(at: u64, strings: &Strings) -> String {
    let date = Date::of(at);
    format!("{} {}", date.day_and_month(&strings.months), date.year)
}

/// Returns the places for `parts`, each name once.
fn places_of(parts: &[RestorePart], restore: &RestoreView, strings: &Strings) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for &part in parts {
        let (glyph, name) = name_of(part, strings);
        let state = PartState::of(part, restore);
        match places.iter_mut().find(|place| place.name == name) {
            Some(place) => place.state = place.state.max(state),
            None => places.push(Place { glyph, name, state }),
        }
    }
    places
}

/// Returns the sign and the name of `part`. The many settings of a headset go by the tab
/// that shows them.
const fn name_of(part: RestorePart, strings: &Strings) -> (Glyph, &'static str) {
    match part {
        RestorePart::Keys(KeyLayer::Plain) => (Glyph::KEYBOARD, strings.keys),
        RestorePart::Keys(KeyLayer::WithFn) => (Glyph::SHORTCUT, strings.shortcuts_with_fn),
        RestorePart::KeyColors => (Glyph::COLOR, strings.backup_key_colors),
        RestorePart::Setting(SettingKind::StoredLight) => (Glyph::LIGHTING, strings.lighting),
        RestorePart::Setting(SettingKind::Sleep) => (Glyph::OFF, strings.sleep),
        RestorePart::Setting(SettingKind::Debounce) => (Glyph::TARGET, strings.debounce),
        RestorePart::Setting(SettingKind::Headset(kind)) => name_of_headset(kind, strings),
        RestorePart::Curve(Equalizer::Game) => {
            name_of_headset(HeadsetSettingKind::GamePreset, strings)
        }
        RestorePart::Curve(Equalizer::Mic) => {
            name_of_headset(HeadsetSettingKind::MicPreset, strings)
        }
        RestorePart::Setting(_) => (Glyph::SETTINGS, strings.device),
    }
}

const fn name_of_headset(kind: HeadsetSettingKind, strings: &Strings) -> (Glyph, &'static str) {
    match tab_of(SettingKind::Headset(kind)) {
        DeviceTab::Sound => (Glyph::VOLUME, strings.sound),
        DeviceTab::Microphone => (Glyph::MIC, strings.microphone),
        DeviceTab::Controls => (Glyph::TURN, strings.controls),
        _ => (Glyph::SETTINGS, strings.device),
    }
}

fn part_row(place: &Place, strings: &Strings) -> Element<Msg> {
    let tone = place.state.tone();
    let sign = match place.state {
        PartState::Restored => Glyph::CHECK,
        PartState::Missing => Glyph::WARNING,
        _ => place.glyph,
    };
    let texts = Element::column(vec![
        Label::new(place.name).into(),
        muted(place.state.text(strings)),
    ]);
    Element::row(vec![
        Icon::new(sign).large().tone(tone).into(),
        texts.width(Length::Fill),
    ])
    .key(place.name)
    .spacing(Space::M)
    .align(Align::Center)
}

/// Returns what the user should know before and after the restore, one sentence each: they
/// stay, so nothing moves and nothing that was left out is forgotten.
fn notes(restore: &RestoreView, strings: &Strings) -> Vec<String> {
    if let RestoreState::Idle | RestoreState::Comparing = restore.state {
        return Vec::new();
    }
    let found = &restore.found;
    let counted = |count: usize, text: fn(usize) -> String| (count > 0).then(|| text(count));
    let told = |applies: bool, text: &str| applies.then(|| text.to_owned());
    // The light has its own notes, and one of the keys comes from what was counted. Without
    // its hub nobody knows whether the backup has an unknown value for its lights.
    let is_unknown = |part: &RestorePart| match part {
        RestorePart::Setting(SettingKind::Headset(HeadsetSettingKind::HubLight(_))) => {
            !found.is_hub_missing
        }
        RestorePart::Setting(kind) => *kind != SettingKind::StoredLight,
        RestorePart::Keys(_) | RestorePart::KeyColors | RestorePart::Curve(_) => false,
    };
    let light = found.light.map(|note| match note {
        LightNote::ColorNotCompared => strings.backup_hides_color,
        LightNote::ColorNotSaved => strings.backup_has_no_color,
        LightNote::GetsLastColor => strings.backup_gets_last_color,
        LightNote::LacksColor => strings.backup_lacks_color,
        LightNote::UnknownEffect => strings.backup_unknown_effect,
    });
    [
        counted(found.kept_macros, strings.backup_kept_macros),
        counted(found.lost_macros, strings.backup_lost_macros),
        counted(found.lost_pairs, strings.backup_lost_pairs),
        told(found.leaves_out_reset, strings.backup_leaves_out_reset),
        told(!found.lost_curves.is_empty(), strings.backup_lost_curve),
        told(found.is_hub_missing, strings.backup_hub_missing),
        told(
            found.left_out.iter().any(is_unknown),
            strings.backup_unknown_value,
        ),
        light.map(ToOwned::to_owned),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn note_row(note: &str) -> Element<Msg> {
    Element::row(vec![
        Icon::new(Glyph::INFO)
            .tone(IconTone::Muted)
            .on_first_line()
            .into(),
        muted(note).width(Length::Fill),
    ])
    .spacing(Space::S)
    .align(Align::Start)
}

/// Returns the line that says how far the restore is. It `has_exceptions` if the notes tell
/// of something that is not as in the backup.
fn outcome(
    view: &DeviceView,
    restore: &RestoreView,
    has_exceptions: bool,
    strings: &Strings,
) -> Element<Msg> {
    match &restore.state {
        RestoreState::Idle => muted(strings.backup_compare_hint),
        RestoreState::Comparing => muted(strings.backup_comparing),
        RestoreState::Compared => muted(match &restore.found {
            Comparison { parts, .. } if !parts.is_empty() => strings.backup_replaces,
            Comparison { left_out, .. } if !left_out.is_empty() => {
                strings.backup_nothing_to_restore
            }
            _ => strings.backup_is_same,
        }),
        RestoreState::Restoring { .. } => muted(strings.backup_restoring),
        RestoreState::Restored(_) => Label::new(if has_exceptions {
            strings.backup_restored_but
        } else {
            strings.backup_restored
        })
        .role(TextRole::Body)
        .into(),
        RestoreState::Failed(failure) => {
            let what = if failure.missing.is_empty() {
                strings.backup_not_compared
            } else {
                strings.backup_not_restored
            };
            let reason = match failure.problem {
                RestoreProblem::Device(reason) => reason_text(reason, Some(view), strings),
                RestoreProblem::UnfinishedMacros => strings.backup_unfinished_macros,
                RestoreProblem::MacrosNotKnown => strings.backup_macros_not_known,
                RestoreProblem::NotKept => strings.backup_not_kept,
                RestoreProblem::CurveChanged => strings.backup_curve_changed,
            };
            warning(&format!("{what} {reason}")).announced(Tone::Urgent, None)
        }
    }
}

/// Returns what can be done now. Where "Compare" was stands "Cancel" next, so a second
/// click changes nothing in the device.
fn buttons(view: &DeviceView, restore: &RestoreView, strings: &Strings) -> Element<Msg> {
    let compare = Button::secondary(strings.backup_compare).icon(Glyph::REFRESH);
    let put_back = |name: &str| Button::primary(name).icon(Glyph::UNDO);
    let cancel = (Button::secondary(strings.cancel), RestoreTask::Close);
    let (is_busy, buttons) = match &restore.state {
        RestoreState::Comparing | RestoreState::Restoring { .. } => {
            (true, vec![(compare, RestoreTask::Compare)])
        }
        RestoreState::Compared if !restore.found.parts.is_empty() => {
            let button = put_back(strings.backup_restore);
            (false, vec![(button, RestoreTask::Restore), cancel])
        }
        RestoreState::Failed(failure) if !failure.missing.is_empty() => {
            let button = put_back(strings.update_try_again);
            (false, vec![(button, RestoreTask::Restore), cancel])
        }
        RestoreState::Idle
        | RestoreState::Compared
        | RestoreState::Restored(_)
        | RestoreState::Failed(_) => (false, vec![(compare, RestoreTask::Compare)]),
    };
    let buttons = buttons.into_iter().map(|(button, task)| {
        // Cancelling asks nothing of the device.
        let is_enabled = !is_busy && (view.can_change() || task == RestoreTask::Close);
        let button = if is_enabled {
            button.on_click(Msg::Restore(view.key, task))
        } else {
            button
        };
        Element::from(button)
    });
    Element::row(buttons.collect()).spacing(Space::S)
}
