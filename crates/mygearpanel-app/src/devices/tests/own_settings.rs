//! What the worker keeps of the settings in the memory of a device, before it takes control of
//! it for the first time.

use super::*;

/// Every line of 0.1.0 for the mouse.
const ALL_OF_0_1_0: &str = "\
046d:40a9.dpi = 800
046d:40a9.dpi_xy = 800,1200
046d:40a9.lift_off = high
046d:40a9.polling_rate.wired = 1000
046d:40a9.polling_rate.wireless = 8000
";

/// What is sent, or lines of the file.
type Lines = &'static [&'static str];

/// Returns a mouse with the values that it tells while the computer controls it, and with
/// others in its memory.
pub(super) fn mouse_with_memory(connection: Connection) -> (Box<dyn Device + Send>, Shared) {
    let (device, script) = ScriptedDevice::boxed(
        connection,
        &[
            Setting::Dpi(dpi(800)),
            Setting::DpiXy {
                x: dpi(800),
                y: dpi(800),
            },
            Setting::PollingRate(PollingRate::Hz1000),
            Setting::LiftOff(LiftOff::Low),
            Setting::ScrollGuard(ScrollGuard::OFF),
        ],
    );
    {
        let mut script = script.lock().unwrap();
        script.untold = vec![SettingKind::ScrollGuard];
        script.has_memory = true;
        script.own.push_back(Ok(memory()));
    }
    (device, script)
}

/// Returns what the memory of the mouse has: nothing of it is what the mouse tells.
pub(super) fn memory() -> OwnSettings {
    let rate = Setting::PollingRate(PollingRate::Hz8000);
    OwnSettings {
        settings: vec![
            (Setting::Dpi(dpi(2400)), None),
            (
                Setting::DpiXy {
                    x: dpi(2400),
                    y: dpi(3200),
                },
                None,
            ),
            (Setting::LiftOff(LiftOff::Medium), None),
            (
                Setting::ScrollGuard(ScrollGuard::after_ms(600).unwrap()),
                None,
            ),
            (rate, Some(Connection::Wireless)),
        ],
        left_out_buttons: false,
    }
}

/// Returns what the mouse is sent of [`memory`] on its receiver.
fn sent_of_memory() -> Vec<String> {
    let all = memory().settings.into_iter().map(|(setting, _)| setting);
    // DPI X/Y sets the same value as the plain DPI.
    sorted(
        all.filter(|it| it.kind() != SettingKind::Dpi)
            .collect::<Vec<_>>(),
    )
}

#[test]
fn first_control_keeps_what_the_mouse_had() {
    let dir = TempDir::new("own-first");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    assert_eq!(sorted(applied(&script)), sent_of_memory());
    for (setting, connection) in memory().settings {
        let saved = harness.saved(setting.kind(), connection);
        assert_eq!(saved, Some(setting));
        assert!(harness.last_view().unwrap().settings.contains(&setting));
    }
}

#[test]
fn import_saves_the_levels_of_the_mouse() {
    let dir = TempDir::new("own-levels");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (device, script) = mouse_with_memory(Connection::Wireless);
    let levels = Setting::DpiLevels("800 [2400,3200] 6400".parse().unwrap());
    let mut own = memory();
    own.settings.push((levels, None));
    script.lock().unwrap().own = [Ok(own)].into();
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    assert_eq!(sorted(applied(&script)), sent_of_memory());
    assert_eq!(harness.saved(SettingKind::DpiLevels, None), Some(levels));
    assert!(harness.last_view().unwrap().settings.contains(&levels));
}

#[test]
fn first_control_on_the_cable_keeps_the_rate_of_the_receiver() {
    let dir = TempDir::new("own-cable");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (device, script) = mouse_with_memory(Connection::Wired);
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    assert_eq!(sent_of_kind(&script, SettingKind::PollingRate), []);
    for (connection, rate) in [
        (Connection::Wireless, PollingRate::Hz8000),
        (Connection::Wired, PollingRate::Hz1000),
    ] {
        let saved = harness.saved(SettingKind::PollingRate, Some(connection));
        assert_eq!(saved, Some(Setting::PollingRate(rate)), "{connection:?}");
    }
}

#[test]
fn own_settings_that_the_mouse_keeps_or_lacks_are_not_saved() {
    let dir = TempDir::new("own-kept");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (device, script) = mouse_with_modes();
    let others = [
        Setting::Surface(SurfaceMode::Gaming),
        Setting::Debounce(DebounceLevel::new(1).unwrap()),
    ];
    script.lock().unwrap().own.push_back(Ok(OwnSettings {
        settings: others.map(|setting| (setting, None)).into(),
        left_out_buttons: false,
    }));
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    assert_eq!(script.lock().unwrap().own_calls, 1);
    for setting in others {
        assert_eq!(harness.saved(setting.kind(), None), None);
        assert_eq!(sent_of_kind(&script, setting.kind()), []);
    }
}

#[test]
fn device_that_keeps_all_its_settings_is_not_asked_for_own_ones() {
    let dir = TempDir::new("own-keeps-all");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (device, script) = mouse_with_memory(Connection::Wireless);
    script.lock().unwrap().keeps_all = true;
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);

    mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
    mouse_reports(&mut harness, &script, DeviceEvent::Connected, 20);

    assert_eq!(script.lock().unwrap().take_control_calls.len(), 1);
    assert_eq!(script.lock().unwrap().own_calls, 0);
}

#[test]
fn own_settings_are_on_disk_before_control_is_taken() {
    let dir = TempDir::new("own-disk");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (device, script) = mouse_with_memory(Connection::Wireless);
    let (path, seen) = (dir.file(), Arc::new(Mutex::new(Vec::new())));
    let sink = Arc::clone(&seen);
    script.lock().unwrap().during_take_control = Some(Box::new(move || {
        let store = SettingsStore::load(&path).content;
        let saved = memory().settings.into_iter();
        sink.lock()
            .unwrap()
            .extend(saved.map(|(setting, connection)| store.get(KEY, setting.kind(), connection)));
    }));
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    let settings = memory().settings.into_iter();
    let expected: Vec<Option<Setting>> = settings.map(|(setting, _)| Some(setting)).collect();
    assert_eq!(*seen.lock().unwrap(), expected);
}

#[test]
fn own_settings_are_asked_only_once() {
    let dir = TempDir::new("own-once");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (device, script) = mouse_with_memory(Connection::Wireless);
    script.lock().unwrap().own.push_back(Ok(memory()));
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);

    mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
    mouse_reports(&mut harness, &script, DeviceEvent::Connected, 20);
    harness.worker.finish();

    assert_eq!(script.lock().unwrap().own_calls, 1);
    assert_eq!(script.lock().unwrap().take_control_calls.len(), 2);

    let store = SettingsStore::load(&dir.file()).content;
    let mut harness = Harness::new(&dir.file(), store);
    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);

    assert_eq!(script.lock().unwrap().own_calls, 0);
    assert_eq!(sorted(applied(&script)), sent_of_memory());
}

#[test]
fn mouse_that_does_not_answer_keeps_its_memory() {
    let dir = TempDir::new("own-silent");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (silent, script) = mouse_with_memory(Connection::Wireless);
    script.lock().unwrap().own = [Err(Error::Timeout)].into();
    harness.will_find(vec![silent]);

    harness.worker.start(harness.start);

    let failure = DeviceFailure {
        device: KEY,
        action: FailedAction::TakeControl,
        setting: None,
        reason: FailureReason::TimedOut,
    };
    assert_eq!(script.lock().unwrap().own_calls, 1);
    assert_eq!(script.lock().unwrap().take_control_calls, [0; 0]);
    assert_eq!(script.lock().unwrap().apply_calls, []);
    assert_eq!(fs::read_to_string(dir.file()).unwrap(), "");
    assert_eq!(failures(&harness.take_messages()), [failure]);

    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);
    harness.turn_at(Duration::from_secs(1));

    assert_eq!(sorted(applied(&script)), sent_of_memory());
    let messages = harness.take_messages();
    assert!(messages.contains(&Msg::FailureOver(failure)));
}

#[test]
fn mouse_without_own_settings_is_read_as_before() {
    let wrong = Error::Protocol {
        message: "no such mode".to_owned(),
    };
    for (name, own) in [("none", Ok(OwnSettings::default())), ("wrong", Err(wrong))] {
        let dir = TempDir::new(&format!("own-{name}"));
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let (device, script) = mouse_with_memory(Connection::Wireless);
        script.lock().unwrap().own = [own].into();
        harness.will_find(vec![device]);

        harness.worker.start(harness.start);

        assert_eq!(script.lock().unwrap().own_calls, 1, "{name}");
        assert_eq!(script.lock().unwrap().take_control_calls, [0], "{name}");
        assert_eq!(applied(&script), [], "{name}");
        assert_eq!(failures(&harness.take_messages()), [], "{name}");
        let saved = harness.saved(SettingKind::Dpi, None);
        assert_eq!(saved, Some(Setting::Dpi(dpi(800))), "{name}");
    }
}
#[test]
fn old_settings_send_the_same_commands() {
    const DPI: &str = "046d:40a9.dpi = 800\n";
    const DPI_XY: &str = "046d:40a9.dpi_xy = 800,1200\n";
    const READ_DPI_XY: &str = "046d:40a9.dpi_xy = 800,800\n";
    const LIFT_OFF: &str = "046d:40a9.lift_off = low\n";
    const WIRELESS: &str = "046d:40a9.polling_rate.wireless = 1000\n";
    const WIRED: &str = "046d:40a9.polling_rate.wired = 1000\n";
    const SENT_XY: &str = "DpiXy { x: Dpi(800), y: Dpi(1200) }";
    const SENT_GUARD: &str = "ScrollGuard(ScrollGuard(Some(300)))";
    const SENT_RATE: &str = "PollingRate(Hz8000)";
    const SENT_LIFT_OFF: &str = "LiftOff(High)";
    const SENT_WIRED: &str = "PollingRate(Hz1000)";
    let guard = "046d:40a9.scroll_guard = 300\n";
    let all = format!("{ALL_OF_0_1_0}{guard}");
    let with_xy = format!("{DPI}{DPI_XY}");
    // The old file, what the mouse is sent on its receiver and on its cable, and the lines
    // that are in the file besides the old ones then. Written down from the app before it
    // asked for the settings in the memory.
    let cases: [(&str, [Lines; 2], [Lines; 2]); 7] = [
        (
            &all,
            [
                &[SENT_XY, SENT_RATE, SENT_LIFT_OFF, SENT_GUARD],
                &[SENT_XY, SENT_WIRED, SENT_LIFT_OFF, SENT_GUARD],
            ],
            [&[], &[]],
        ),
        (
            ALL_OF_0_1_0,
            [
                &[SENT_XY, SENT_RATE, SENT_LIFT_OFF],
                &[SENT_XY, SENT_WIRED, SENT_LIFT_OFF],
            ],
            [&[], &[]],
        ),
        (
            DPI,
            [&["Dpi(Dpi(800))"]; 2],
            [
                &[READ_DPI_XY, LIFT_OFF, WIRELESS],
                &[READ_DPI_XY, LIFT_OFF, WIRED],
            ],
        ),
        (
            &with_xy,
            [&[SENT_XY]; 2],
            [&[LIFT_OFF, WIRELESS], &[LIFT_OFF, WIRED]],
        ),
        (
            guard,
            [&[SENT_GUARD]; 2],
            [
                &[DPI, READ_DPI_XY, LIFT_OFF, WIRELESS],
                &[DPI, READ_DPI_XY, LIFT_OFF, WIRED],
            ],
        ),
        (
            "046d:40a9.lift_off = tiny\n",
            [&[]; 2],
            [&[DPI, READ_DPI_XY, WIRELESS], &[DPI, READ_DPI_XY, WIRED]],
        ),
        (
            "046d:40a9.polling_rate.wireless = 8000\n",
            [&[SENT_RATE], &[]],
            [
                &[DPI, READ_DPI_XY, LIFT_OFF],
                &[DPI, READ_DPI_XY, LIFT_OFF, WIRED],
            ],
        ),
    ];
    let connections = [Connection::Wireless, Connection::Wired];
    for (number, (old, sent, read)) in cases.into_iter().enumerate() {
        for ((connection, sent), read) in connections.into_iter().zip(sent).zip(read) {
            let name = format!("{connection:?} with {old}");
            let dir = TempDir::new(&format!("old-settings-{number}-{connection:?}"));
            fs::write(dir.file(), old).unwrap();
            let store = SettingsStore::load(&dir.file()).content;
            let mut harness = Harness::new(&dir.file(), store);
            let (device, script) = mouse_with_memory(connection);
            harness.will_find(vec![device]);

            harness.worker.start(harness.start);
            harness.worker.finish();

            let script = script.lock().unwrap();
            let calls = script.apply_calls.iter();
            let calls: Vec<String> = calls.map(|it| format!("{it:?}")).collect();
            assert_eq!(calls, sent, "{name}");
            let saved = fs::read_to_string(dir.file()).unwrap();
            let saved: BTreeSet<&str> = saved.lines().collect();
            let expected = format!("{old}{}", read.concat());
            assert_eq!(saved, expected.lines().collect(), "{name}");
            assert_eq!(script.own_calls, 0, "{name}");
        }
    }
}

#[test]
fn buttons_that_are_left_out_are_told_once_control_is_taken() {
    let told = |harness: &Harness| {
        let messages = harness.take_messages().into_iter();
        messages
            .filter(|msg| *msg == Msg::ButtonsLeftOut(KEY, true))
            .count()
    };
    let dir = TempDir::new("own-buttons");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    let (lost, script) = mouse_with_memory(Connection::Wireless);
    {
        let mut script = script.lock().unwrap();
        script.own[0].as_mut().unwrap().left_out_buttons = true;
        script.take_control_errors.push_back(Error::Disconnected);
    }
    harness.will_find(vec![lost]);

    harness.worker.start(harness.start);

    // Its buttons still do what they did.
    assert_eq!(told(&harness), 0);

    let (device, script) = mouse_with_memory(Connection::Wireless);
    harness.will_find(vec![device]);
    harness.turn_at(Duration::from_secs(1));

    assert_eq!(told(&harness), 1);

    mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 2000);
    mouse_reports(&mut harness, &script, DeviceEvent::Connected, 2010);

    assert_eq!(script.lock().unwrap().take_control_calls.len(), 2);
    assert_eq!(told(&harness), 0);
}
