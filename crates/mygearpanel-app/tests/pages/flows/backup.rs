//! The backup of a device: a group on the tab "Device".

use mygearpanel_app::devices::RestoreTask;
use mygearpanel_app::sample::BackupSample;

use super::*;

/// The place of the tab "Device".
const DEVICE_TAB: usize = 4;

fn keyboard(sample: BackupSample) -> DeviceView {
    devices_in(SampleState::KeyboardBackup(sample)).remove(0)
}

fn app_with(view: &DeviceView, tab: usize) -> TestApp {
    let mut app = app_in(LARGE_WINDOW, view, false);
    app.worker(Msg::SelectTab(tab));
    app.effects();
    app
}

/// Returns the buttons about the backup that can be clicked, with what they ask for.
fn buttons(app: &TestApp) -> Vec<(WidgetId, RestoreTask)> {
    let root = app.program.root();
    let ids = root.clickable_ids().into_iter();
    ids.filter_map(|id| match root.message(id) {
        Some(Msg::Restore(_, task)) => Some((id, *task)),
        _ => None,
    })
    .collect()
}

fn tasks(app: &TestApp) -> Vec<RestoreTask> {
    buttons(app).into_iter().map(|(_, task)| task).collect()
}

#[test]
fn backup_offers_only_what_can_be_done_now() {
    let decide = [RestoreTask::Restore, RestoreTask::Close].as_slice();
    let compare = [RestoreTask::Compare].as_slice();
    for (sample, expected) in [
        (BackupSample::None, &[][..]),
        (BackupSample::Damaged, &[]),
        (BackupSample::Saved, compare),
        (BackupSample::Comparing, &[]),
        (BackupSample::Differs, decide),
        (BackupSample::LeftOut, compare),
        (BackupSample::Same, compare),
        (BackupSample::NotCompared, compare),
        (BackupSample::Restoring, &[]),
        (BackupSample::Restored, compare),
        (BackupSample::Failed, decide),
    ] {
        let app = app_with(&keyboard(sample), DEVICE_TAB);
        assert_eq!(tasks(&app), expected, "{sample:?}");
    }
}

/// Tells whether `text` stands on the tab "Device" of the keyboard with `sample`.
fn says(sample: BackupSample, text: &str) -> bool {
    let app = app_with(&keyboard(sample), DEVICE_TAB);
    app.shows(text)
}

#[test]
fn backup_never_calls_the_same_what_differs() {
    let en = Language::English.strings();
    for (sample, outcome) in [
        (BackupSample::Same, en.backup_is_same),
        (BackupSample::LeftOut, en.backup_nothing_to_restore),
        (BackupSample::Differs, en.backup_replaces),
        (BackupSample::Restored, en.backup_restored_but),
    ] {
        assert!(says(sample, outcome), "{sample:?}");
        let stays = says(sample, en.backup_part_stays);
        assert_eq!(stays, sample != BackupSample::Same, "{sample:?}");
    }
    assert!(says(BackupSample::LeftOut, en.backup_lacks_color));
    assert!(says(BackupSample::LeftOut, en.backup_unknown_value));
    assert!(says(BackupSample::LeftOut, en.backup_follows_damaged));
}

#[test]
fn notes_stay_until_the_restore_is_over() {
    let en = Language::English.strings();
    let kept = (en.backup_kept_macros)(2);
    for sample in [
        BackupSample::Differs,
        BackupSample::Restoring,
        BackupSample::Restored,
        BackupSample::Failed,
    ] {
        assert!(says(sample, &kept), "{sample:?}");
        assert!(says(sample, en.backup_gets_last_color), "{sample:?}");
    }
    assert!(!says(BackupSample::Saved, &kept));
}

#[test]
fn click_asks_the_worker_once() {
    let view = keyboard(BackupSample::Saved);
    let mut app = app_with(&view, DEVICE_TAB);
    let (id, task) = buttons(&app)[0];

    app.worker(Msg::Restore(view.key, task));

    assert!(app.program.root().find(id).is_some());
    let expected = Effect::Restore(view.key, RestoreTask::Compare);
    assert_eq!(app.effects(), [expected]);
}

#[test]
fn second_click_at_the_place_of_compare_restores_nothing() {
    let rect_of = |sample, wanted| {
        let app = app_with(&keyboard(sample), DEVICE_TAB);
        let buttons = buttons(&app);
        let (id, _) = buttons.iter().find(|(_, task)| *task == wanted).unwrap();
        app.program.root().find(*id).unwrap().rect()
    };
    let compare = rect_of(BackupSample::Saved, RestoreTask::Compare);
    let restore = rect_of(BackupSample::Differs, RestoreTask::Restore);

    let is_beside = restore.right() <= compare.x || compare.right() <= restore.x;
    let is_below = restore.y >= compare.bottom();
    assert!(is_beside || is_below, "{compare:?} {restore:?}");
}

#[test]
fn keyboard_that_cannot_be_changed_can_only_forget_a_comparison() {
    for change in [
        |view: &mut DeviceView| view.connection = None,
        |view: &mut DeviceView| view.takes_settings = false,
    ] {
        for (sample, expected) in [
            (BackupSample::Saved, &[][..]),
            (BackupSample::Differs, &[RestoreTask::Close]),
        ] {
            let mut view = keyboard(sample);
            change(&mut view);
            assert_eq!(tasks(&app_with(&view, DEVICE_TAB)), expected);
        }
    }
}

#[test]
fn headset_with_a_backup_gets_the_same_group() {
    let headset = devices_in(SampleState::Headset).remove(0);
    let tabs = 0..6;
    let has_backup_group = |view: &DeviceView| {
        tabs.clone()
            .any(|tab| !tasks(&app_with(view, tab)).is_empty())
    };
    assert!(!has_backup_group(&headset));

    let headset = DeviceView {
        restore: keyboard(BackupSample::Saved).restore,
        ..headset
    };
    assert!(has_backup_group(&headset));
}

#[test]
fn backup_of_a_headset_tells_of_its_curve_and_its_hub_but_not_of_macros() {
    let en = Language::English.strings();
    let with_help = |view: &DeviceView, tab| {
        let mut app = app_with(view, tab);
        app.worker(Msg::ToggleHelp(HelpTopic::Backup));
        app.effects();
        app
    };
    let headset = devices_in(SampleState::HeadsetBackup(BackupSample::Differs)).remove(0);
    let app = with_help(&headset, DEVICE_TAB);

    assert_eq!(tasks(&app), [RestoreTask::Restore, RestoreTask::Close]);
    assert!(app.shows(en.backup_lost_curve) && app.shows(en.backup_hub_missing));
    // The light of a missing hub is no unknown value.
    assert!(!app.shows(en.backup_unknown_value));
    assert!(app.shows(en.backup_help));
    let both = format!("{} {}", en.backup_help, en.backup_help_macros);
    assert!(with_help(&keyboard(BackupSample::Saved), DEVICE_TAB).shows(&both));

    let failed = devices_in(SampleState::HeadsetBackup(BackupSample::Failed)).remove(0);
    let app = app_with(&failed, DEVICE_TAB);
    let text = format!("{} {}", en.backup_not_restored, en.backup_not_kept);
    assert!(app.shows(&text));
    assert!(app.tells_at_once(&text));
}
