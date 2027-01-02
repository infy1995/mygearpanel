//! What the worker does with a mouse that the user lets use the settings in its own memory.

use super::own_settings::{memory, mouse_with_memory};
use super::*;

/// The time after which whatever a test started is over.
const LATER: Duration = Duration::from_secs(30);

/// Returns the choice of `source` for a mouse.
fn choice(source: Source) -> ControlConfig {
    ControlConfig {
        source,
        ..ControlConfig::default()
    }
}

/// Returns a worker with the saved values of the owner, whose mouse `source` has.
fn harness_with(dir: &TempDir, source: Source) -> Harness {
    let mut harness = Harness::new(&dir.file(), saved_store());
    let configs = [(KEY, choice(source))].into();
    harness.worker.set_control_configs(configs, false);
    harness
}

/// Starts a worker that finds the mouse on `connection` and leaves it on its memory.
fn started_on_memory(dir: &TempDir, connection: Connection) -> (Harness, Shared) {
    let mut harness = harness_with(dir, Source::Device);
    let (device, script) = mouse_with_memory(connection);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    (harness, script)
}

/// Lets the user choose `source` for the mouse at `ms`.
fn choose(harness: &mut Harness, source: Source, ms: u64) {
    let command = Command::SetControl(KEY, choice(source));
    harness.commands.send(command).unwrap();
    harness.turn_at(Duration::from_millis(ms));
}

/// Checks that the mouse got no setting and was not taken over.
fn assert_left_alone(script: &Shared, name: &str) {
    let script = script.lock().unwrap();
    assert_eq!(script.apply_calls, [], "{name}");
    assert_eq!(script.take_control_calls, [0; 0], "{name}");
}

/// Checks that the saved values are still those of the owner.
fn assert_saved_as_before(harness: &mut Harness, name: &str) {
    harness.worker.finish();
    let saved = SettingsStore::load(&harness.path).content;
    for kind in [
        SettingKind::Dpi,
        SettingKind::DpiXy,
        SettingKind::LiftOff,
        SettingKind::DpiLevels,
        SettingKind::ScrollGuard,
    ] {
        let expected = saved_store().get(KEY, kind, None);
        assert_eq!(saved.get(KEY, kind, None), expected, "{name}");
    }
    for connection in [Connection::Wired, Connection::Wireless] {
        let kind = SettingKind::PollingRate;
        let expected = saved_store().get(KEY, kind, Some(connection));
        assert_eq!(saved.get(KEY, kind, Some(connection)), expected, "{name}");
    }
}

#[test]
fn mouse_on_its_memory_gets_no_setting() {
    type Path = fn(&mut Harness, &Shared);
    // What happens, and how often the mouse is brought back to its memory in all.
    let paths: [(&str, Path, usize); 9] = [
        ("connect", |_, _| {}, 1),
        (
            "wake",
            |harness, script| {
                mouse_reports(harness, script, DeviceEvent::Disconnected, 10);
                mouse_reports(harness, script, DeviceEvent::Connected, 20);
            },
            2,
        ),
        (
            "unlock",
            |harness, _| {
                let states = [
                    SessionState::Locked,
                    SessionState::Active,
                    SessionState::Asleep,
                    SessionState::Active,
                ];
                for (ms, state) in (10..).zip(states) {
                    harness.commands.send(Command::SetSession(state)).unwrap();
                    harness.turn_at(Duration::from_millis(ms));
                }
            },
            1,
        ),
        (
            "asked change",
            |harness, _| {
                harness.apply(Setting::Dpi(dpi(400)));
                harness.turn_at(Duration::from_millis(10));
            },
            1,
        ),
        (
            "change asked before the exit",
            |harness, _| {
                harness.apply(Setting::LiftOff(LiftOff::High));
                harness.worker.take_commands(&harness.receiver);
            },
            1,
        ),
        (
            "window",
            |harness, _| {
                harness.commands.send(Command::WindowShown).unwrap();
                harness.turn_at(Duration::from_millis(10));
            },
            1,
        ),
        (
            "rescan",
            |harness, _| harness.device_arrives_at(Duration::from_millis(10)),
            1,
        ),
        (
            "DPI button",
            |harness, script| {
                let changed = DeviceEvent::SettingChanged(Setting::Dpi(dpi(400)));
                mouse_reports(harness, script, changed, 10);
            },
            1,
        ),
        (
            "battery",
            |harness, script| {
                let battery = Battery::new(50, false).unwrap();
                mouse_reports(harness, script, DeviceEvent::Battery(battery), 10);
            },
            1,
        ),
    ];
    for (name, path, releases) in paths {
        let dir = TempDir::new("memory-path");
        let (mut harness, script) = started_on_memory(&dir, Connection::Wireless);

        path(&mut harness, &script);
        harness.turn_at(LATER);

        assert_left_alone(&script, name);
        assert_saved_as_before(&mut harness, name);
        assert_left_alone(&script, name);
        assert_eq!(script.lock().unwrap().release_calls, releases, "{name}");
    }
}

#[test]
fn mouse_on_its_memory_gets_no_setting_through_a_new_handle() {
    let dir = TempDir::new("memory-handle");
    let (mut harness, lost) = started_on_memory(&dir, Connection::Wireless);
    let (device, script) = mouse_with_memory(Connection::Wired);
    harness.will_find(vec![device]);
    lost.lock()
        .unwrap()
        .events
        .push_back(Err(Error::Disconnected));

    harness.turn_at(Duration::from_millis(10));
    harness.turn_at(Duration::from_secs(2));

    assert_eq!(script.lock().unwrap().release_calls, 1);
    for script in [&lost, &script] {
        assert_left_alone(script, "retry");
    }
    assert_saved_as_before(&mut harness, "retry");
}

#[test]
fn vendor_app_keeps_host_mode() {
    let dir = TempDir::new("memory-vendor");
    let mut harness = harness_with(&dir, Source::Device);
    harness.g_hub.store(true, Ordering::SeqCst);
    let (device, before) = mouse_with_memory(Connection::Wireless);
    let (again, after) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);
    harness.will_find(vec![again]);

    harness.worker.start(harness.start);
    mouse_reports(&mut harness, &before, DeviceEvent::Connected, 10);

    assert_eq!(before.lock().unwrap().release_calls, 0);
    assert_left_alone(&before, "while G HUB runs");

    harness.g_hub_exits();
    harness.turn_at(Duration::from_secs(1));
    harness.turn_at(Duration::from_secs(2));

    assert_eq!(after.lock().unwrap().release_calls, 1);
    assert_left_alone(&after, "after G HUB");
    assert_saved_as_before(&mut harness, "after G HUB");
}

#[test]
fn vendor_app_that_starts_while_the_mouse_sleeps_keeps_it() {
    let dir = TempDir::new("memory-vendor-sleep");
    let (mut harness, script) = started_on_memory(&dir, Connection::Wireless);
    mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
    harness.g_hub.store(true, Ordering::SeqCst);

    mouse_reports(&mut harness, &script, DeviceEvent::Connected, 20);

    assert_eq!(script.lock().unwrap().release_calls, 1, "only at the start");
}

#[test]
fn mouse_that_was_never_chosen_is_controlled_also_while_its_vendor_app_runs() {
    for runs in [false, true] {
        let dir = TempDir::new("memory-never");
        let mut harness = harness_with(&dir, Source::Unchosen);
        harness.g_hub.store(runs, Ordering::SeqCst);
        let (device, script) = mouse_with_memory(Connection::Wireless);
        harness.will_find(vec![device]);

        harness.worker.start(harness.start);

        let expected = sorted(saved_settings(Connection::Wireless));
        assert_eq!(sorted(applied(&script)), expected, "{runs}");
        assert_eq!(script.lock().unwrap().release_calls, 0, "{runs}");
        let view = harness.last_view().unwrap();
        assert!(view.can_change() && view.has_memory, "{runs}");
    }
}

/// Only the user sends the mouse back to its memory, never a guess.
#[test]
fn mouse_whose_choice_may_be_lost_is_controlled() {
    let dir = TempDir::new("memory-lost");
    let mut harness = Harness::new(&dir.file(), saved_store());
    harness.worker.set_control_configs(BTreeMap::new(), true);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    let expected = sorted(saved_settings(Connection::Wireless));
    assert_eq!(sorted(applied(&script)), expected);
    assert_eq!(script.lock().unwrap().release_calls, 0);

    choose(&mut harness, Source::Device, 10);
    assert_eq!(script.lock().unwrap().release_calls, 1);
}

#[test]
fn its_values_do_not_replace_the_saved_ones() {
    for connection in [Connection::Wireless, Connection::Wired] {
        let dir = TempDir::new("memory-values");
        let (mut harness, _script) = started_on_memory(&dir, connection);

        let view = harness.last_view().unwrap();

        assert_eq!(view.connection, Some(connection));
        assert!(!view.can_change());
        // The memory tells the rate over the air only; the other one is asked for.
        let rate = Setting::PollingRate(PollingRate::Hz1000);
        let all = memory().settings.into_iter();
        let mut expected: Vec<Setting> = all
            .filter(|(_, on)| on.is_none_or(|on| on == connection))
            .map(|(setting, _)| setting)
            .collect();
        if connection == Connection::Wired {
            expected.push(rate);
        }
        assert_eq!(view.settings, expected, "{connection:?}");
        assert_saved_as_before(&mut harness, "values");
    }
}

#[test]
fn mode_that_the_mouse_keeps_is_read_and_an_unknown_value_is_left_out() {
    let dir = TempDir::new("memory-modes");
    let mut harness = harness_with(&dir, Source::Device);
    let (device, script) = mouse_with_modes();
    script.lock().unwrap().has_memory = true;
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    let settings = harness.last_view().unwrap().settings;
    assert!(settings.contains(&Setting::Surface(SurfaceMode::Auto)));
    let mut kinds = settings.iter().map(Setting::kind);
    assert!(!kinds.any(|kind| kind == SettingKind::ScrollGuard));
    assert_left_alone(&script, "modes");
}

#[test]
fn dpi_button_on_memory_is_shown_not_saved() {
    let dir = TempDir::new("memory-dpi");
    let (mut harness, script) = started_on_memory(&dir, Connection::Wireless);
    let (x, y) = (dpi(400), dpi(400));
    let changed = Setting::DpiXy { x, y };

    let event = DeviceEvent::SettingChanged(changed);
    mouse_reports(&mut harness, &script, event, 10);

    let settings = harness.last_view().unwrap().settings;
    assert!(settings.contains(&changed), "{settings:?}");
    assert!(!settings.contains(&Setting::Dpi(dpi(2400))));
    assert_saved_as_before(&mut harness, "DPI button");
}

#[test]
fn choosing_the_memory_sends_nothing_but_the_release() {
    let dir = TempDir::new("memory-choose");
    let mut harness = harness_with(&dir, Source::Unchosen);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    let sent = script.lock().unwrap().apply_calls.len();

    // A change that waits belongs to MyGearPanel: it is kept for later.
    let low = Setting::LiftOff(LiftOff::Low);
    harness.apply(low);
    choose(&mut harness, Source::Device, 10);

    assert_eq!(script.lock().unwrap().apply_calls.len(), sent);
    assert_eq!(script.lock().unwrap().release_calls, 1);
    let view = harness.last_view().unwrap();
    assert!(view.settings.contains(&Setting::Dpi(dpi(2400))));
    assert_eq!(harness.saved(SettingKind::LiftOff, None), Some(low));
    assert_eq!(script.lock().unwrap().apply_calls.len(), sent);
}

#[test]
fn choosing_the_memory_right_before_the_exit_sends_no_waiting_change() {
    let dir = TempDir::new("memory-exit");
    let mut harness = harness_with(&dir, Source::App);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    let sent = script.lock().unwrap().apply_calls.len();

    let low = Setting::LiftOff(LiftOff::Low);
    harness.apply(low);
    let command = Command::SetControl(KEY, choice(Source::Device));
    harness.commands.send(command).unwrap();
    harness.worker.take_commands(&harness.receiver);

    assert_eq!(harness.saved(SettingKind::LiftOff, None), Some(low));
    let script = script.lock().unwrap();
    assert_eq!(script.apply_calls.len(), sent);
    assert_eq!(script.release_calls, 1);
}

#[test]
fn exit_gives_the_mouse_back_only_when_it_may_and_has_time() {
    // Whether G HUB was started meanwhile, the time left, and the releases.
    for (g_hub, left, releases) in [
        (false, Duration::from_secs(1), 1),
        (true, Duration::from_secs(1), 0),
        (false, Duration::ZERO, 0),
    ] {
        let dir = TempDir::new("memory-exit-release");
        let mut harness = harness_with(&dir, Source::App);
        let (device, script) = mouse_with_memory(Connection::Wireless);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.g_hub.store(g_hub, Ordering::SeqCst);
        let end = harness.worker.now + left;
        for command in [
            Command::SetControl(KEY, choice(Source::Device)),
            Command::ExitBy(end),
        ] {
            harness.worker.queue(command);
        }

        harness.worker.finish();

        let calls = script.lock().unwrap().release_calls;
        assert_eq!(calls, releases, "{g_hub} {left:?}");
    }
}

/// A mouse that does not answer takes longer than the app waits.
#[test]
fn exit_asks_the_mouse_after_everything_else_is_done() {
    let dir = TempDir::new("memory-exit-last");
    let blocker = dir.0.join("blocker");
    let path = blocker.join("settings.ini");
    let mut harness = Harness::new(&path, saved_store());
    let (mouse, script) = mouse_with_memory(Connection::Wireless);
    let (other, other_script) =
        ScriptedDevice::boxed_with_id(OTHER_PRODUCT_ID, Connection::Wireless, &factory_values());
    harness.will_find(vec![mouse, other]);
    harness.worker.start(harness.start);
    let other = DeviceKey::new(0x046D, OTHER_PRODUCT_ID);
    let low = Setting::LiftOff(LiftOff::Low);
    // The first save at the exit fails, and the file is free only once the change is sent.
    let _ = fs::remove_dir_all(&blocker);
    fs::write(&blocker, "").unwrap();
    other_script.lock().unwrap().during_apply = Some(Box::new(move || {
        fs::remove_file(&blocker).unwrap();
    }));
    let seen = Arc::new(Mutex::new(None));
    {
        let (seen, released) = (Arc::clone(&seen), Arc::clone(&harness.telemetry_released));
        let mut script = script.lock().unwrap();
        script.release_errors.push_back(Error::Timeout);
        script.during_release = Some(Box::new(move || {
            let saved = SettingsStore::load(&path).content;
            let saved = saved.get(other, SettingKind::LiftOff, None);
            *seen.lock().unwrap() = Some((saved, released.load(Ordering::SeqCst)));
        }));
    }
    let released = harness.telemetry_released();
    harness.worker.queue(Command::Apply(other, low));
    let memory = Command::SetControl(KEY, choice(Source::Device));
    harness.worker.queue(memory);

    harness.worker.finish();

    assert_eq!(*seen.lock().unwrap(), Some((Some(low), released + 1)));
}

#[test]
fn g_hub_that_just_closed_starts_no_scan_at_the_exit() {
    let dir = TempDir::new("memory-exit-scan");
    let mut harness = harness_with(&dir, Source::App);
    harness.g_hub.store(true, Ordering::SeqCst);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    let scans = harness.scans.load(Ordering::SeqCst);
    harness.g_hub.store(false, Ordering::SeqCst);
    let memory = Command::SetControl(KEY, choice(Source::Device));
    harness.worker.queue(memory);

    harness.worker.finish();

    assert_eq!(harness.scans.load(Ordering::SeqCst), scans);
    assert_eq!(script.lock().unwrap().release_calls, 1);
}

#[test]
fn mouse_on_its_memory_is_not_given_back_again_at_the_exit() {
    let dir = TempDir::new("memory-exit-again");
    let (mut harness, script) = started_on_memory(&dir, Connection::Wireless);

    harness.worker.finish();

    assert_eq!(script.lock().unwrap().release_calls, 1);
}

#[test]
fn battery_history_has_the_polling_rate_of_the_memory() {
    let dir = TempDir::new("memory-load");
    let (mut harness, _) = started_on_memory(&dir, Connection::Wireless);
    assert_eq!(harness.worker.load(0).rate, Some(PollingRate::Hz8000));

    let memory = harness.worker.slots[0].memory.as_mut().unwrap();
    memory.retain(|setting| setting.kind() != SettingKind::PollingRate);
    assert_eq!(harness.worker.load(0).rate, None, "not told");

    choose(&mut harness, Source::App, 10);
    let saved = saved_store().get(KEY, SettingKind::PollingRate, Some(Connection::Wireless));
    let rate = harness.worker.load(0).rate.map(Setting::PollingRate);
    assert_eq!(rate, saved);
}

#[test]
fn failed_read_of_the_memory_is_over_once_the_app_controls_the_mouse() {
    let dir = TempDir::new("memory-unread-back");
    let mut harness = harness_with(&dir, Source::Device);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    script.lock().unwrap().own = [Err(Error::Timeout)].into();
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    let told = failures(&harness.take_messages());
    let [unread] = told[..] else {
        panic!("{told:?}");
    };
    assert_eq!((unread.action, unread.setting), (FailedAction::Read, None));
    let other = DeviceFailure {
        setting: Some(SettingKind::LiftOff),
        ..unread
    };
    harness.worker.report_failure(other);

    let command = Command::SetControl(KEY, choice(Source::App));
    harness.worker.queue(command);

    let messages = harness.take_messages();
    assert!(messages.contains(&Msg::FailureOver(unread)));
    assert!(!messages.contains(&Msg::FailureOver(other)));
}

#[test]
fn back_to_the_app_sends_the_saved_values() {
    let dir = TempDir::new("memory-back");
    let (mut harness, script) = started_on_memory(&dir, Connection::Wireless);

    choose(&mut harness, Source::App, 10);

    let expected = sorted(saved_settings(Connection::Wireless));
    assert_eq!(sorted(applied(&script)), expected);
    assert_eq!(script.lock().unwrap().take_control_calls, [0]);
    let view = harness.last_view().unwrap();
    assert!(view.can_change());
    assert!(view.settings.contains(&Setting::Dpi(dpi(1600))));

    choose(&mut harness, Source::App, 20);
    assert_eq!(script.lock().unwrap().take_control_calls, [0], "only once");
}

#[test]
fn change_asked_right_after_the_way_back_is_sent() {
    let dir = TempDir::new("memory-back-change");
    let (mut harness, script) = started_on_memory(&dir, Connection::Wireless);

    let command = Command::SetControl(KEY, choice(Source::App));
    harness.commands.send(command).unwrap();
    harness.apply(Setting::LiftOff(LiftOff::Low));
    harness.turn_at(Duration::from_millis(10));

    let last = applied(&script).pop();
    assert_eq!(last, Some(Setting::LiftOff(LiftOff::Low)));
    assert_eq!(failures(&harness.take_messages()), []);
}

#[test]
fn failed_release_is_told_and_tried_at_the_next_connect() {
    let dir = TempDir::new("memory-failed");
    let mut harness = harness_with(&dir, Source::Device);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    let stays = Error::Protocol {
        message: "the mouse stayed in host mode".to_owned(),
    };
    script.lock().unwrap().release_errors.push_back(stays);
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    let failure = DeviceFailure {
        device: KEY,
        action: FailedAction::ReleaseControl,
        setting: None,
        reason: FailureReason::Protocol,
    };
    assert_eq!(failures(&harness.take_messages()), [failure]);
    harness.turn_at(LATER);
    assert_eq!(script.lock().unwrap().release_calls, 1, "not again");

    mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 40_000);
    mouse_reports(&mut harness, &script, DeviceEvent::Connected, 40_010);

    assert_eq!(script.lock().unwrap().release_calls, 2);
    let messages = harness.take_messages();
    assert!(messages.contains(&Msg::FailureOver(failure)));
    assert_left_alone(&script, "failed");
}

#[test]
fn failed_release_is_over_once_the_app_controls_the_mouse() {
    let dir = TempDir::new("memory-failed-back");
    let mut harness = harness_with(&dir, Source::Device);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    script
        .lock()
        .unwrap()
        .release_errors
        .push_back(Error::Timeout);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    let told = failures(&harness.take_messages());
    assert_eq!(told.len(), 1);

    choose(&mut harness, Source::App, 10);

    let messages = harness.take_messages();
    assert!(messages.contains(&Msg::FailureOver(told[0])));
}

#[test]
fn mouse_without_a_memory_is_controlled_whatever_is_chosen() {
    let dir = TempDir::new("memory-none");
    let mut harness = harness_with(&dir, Source::Device);
    let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    let expected = sorted(saved_settings(Connection::Wireless));
    assert_eq!(sorted(applied(&script)), expected);
    assert!(!harness.last_view().unwrap().has_memory);
}
