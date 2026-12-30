//! Tests of when the worker reads the version of the firmware of a device.

use super::*;

const SHOWN: Shown = Shown::Device(KEY);

fn version(part: FirmwarePart, version: &str) -> FirmwareVersion {
    FirmwareVersion {
        part,
        version: version.to_owned(),
    }
}

/// Returns the versions of the mouse and its receiver.
fn versions() -> Vec<FirmwareVersion> {
    vec![
        version(FirmwarePart::Device, "32.5.29"),
        version(FirmwarePart::Receiver, "7.2.11"),
    ]
}

/// Returns a mouse on `connection` that answers with `firmware`, and then with none.
fn mouse(
    connection: Connection,
    firmware: Vec<mygearpanel_core::Result<Vec<FirmwareVersion>>>,
) -> (Box<dyn Device + Send>, Shared) {
    let (device, script) = ScriptedDevice::boxed(connection, &factory_values());
    {
        let mut script = script.lock().unwrap();
        script.tells_firmware = true;
        script.firmware = firmware.into();
    }
    (device, script)
}

/// Starts a worker with a wireless mouse that answers with `firmware`. The window is
/// hidden.
fn mouse_harness(
    dir: &TempDir,
    firmware: Vec<mygearpanel_core::Result<Vec<FirmwareVersion>>>,
) -> (Harness, Shared) {
    let mut harness = Harness::new(&dir.file(), saved_store());
    let (device, script) = mouse(Connection::Wireless, firmware);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    (harness, script)
}

fn reads(script: &Shared) -> usize {
    script.lock().unwrap().firmware_calls.len()
}

fn report(script: &Shared, event: DeviceEvent) {
    script.lock().unwrap().events.push_back(Ok(Some(event)));
}

impl Harness {
    /// Runs a turn in every second from `from` to `to`.
    fn turns(&mut self, from: u64, to: u64) {
        for second in from..=to {
            self.turn_at(Duration::from_secs(second));
        }
    }

    fn firmware(&self) -> Vec<FirmwareVersion> {
        self.last_view().unwrap().firmware
    }
}

#[test]
fn firmware_is_read_once_when_the_page_opens() {
    let dir = TempDir::new("firmware-once");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
    harness.turns(1, 2);
    assert_eq!(reads(&script), 0);
    assert!(harness.last_view().unwrap().tells_firmware && harness.firmware().is_empty());

    harness.show(SHOWN);
    harness.turns(3, 8);

    assert_eq!(reads(&script), 1);
    assert_eq!(harness.firmware(), versions());

    // It is known, so another opening asks for nothing.
    harness.show(Shown::Window);
    harness.turns(9, 10);
    harness.show(SHOWN);
    harness.turns(11, 12);
    assert_eq!(reads(&script), 1);
}

#[test]
fn firmware_is_not_read_for_a_hidden_window() {
    let dir = TempDir::new("firmware-hidden");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);

    let elsewhere = [Shown::Nothing, Shown::Window, Shown::Device(OLED_KEY)];
    for (step, shown) in (0..).zip(elsewhere) {
        harness.show(shown);
        harness.turns(10 * step + 1, 10 * step + 2);
        report(&script, DeviceEvent::Disconnected);
        harness.turns(10 * step + 3, 10 * step + 4);
        report(&script, DeviceEvent::Connected);
        harness.turns(10 * step + 5, 10 * step + 6);
        assert_eq!(reads(&script), 0, "{shown:?}");
    }
}

#[test]
fn firmware_that_fails_shows_no_version_row_and_no_failure_and_is_tried_at_the_next_opening() {
    let silent: fn() -> mygearpanel_core::Result<Vec<FirmwareVersion>> = || Err(Error::Timeout);
    let receiver = || Ok(vec![version(FirmwarePart::Receiver, "7.2.11")]);
    let refused = || {
        Err(Error::Protocol {
            message: "no such function".to_owned(),
        })
    };
    let answers = [
        silent,
        || Err(Error::Disconnected),
        refused,
        || Ok(Vec::new()),
        receiver,
    ];
    for answer in answers {
        let dir = TempDir::new("firmware-fails");
        let (mut harness, script) = mouse_harness(&dir, vec![answer(), Ok(versions())]);
        harness.show(SHOWN);

        harness.turns(1, 60);

        let name = format!("{:?}", answer());
        assert_eq!(reads(&script), 1, "{name}");
        let view = harness.last_view().unwrap();
        let of_mouse = |known: &FirmwareVersion| known.part == FirmwarePart::Device;
        assert!(!view.firmware.iter().any(of_mouse), "{name}");
        // Its link is not judged by it.
        assert_eq!(view.connection, Some(Connection::Wireless), "{name}");
        assert_eq!(failures(&harness.take_messages()), [], "{name}");
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1, "{name}");

        harness.show(Shown::Nothing);
        harness.turns(61, 62);
        harness.show(SHOWN);
        harness.turns(63, 70);
        assert_eq!(reads(&script), 2, "{name}");
        assert_eq!(harness.firmware(), versions(), "{name}");
    }
}

#[test]
fn firmware_that_fails_keeps_what_was_read_before() {
    let dir = TempDir::new("firmware-keeps");
    let only_mouse = vec![version(FirmwarePart::Device, "32.5.30")];
    let answers = vec![Ok(versions()), Err(Error::Timeout), Ok(only_mouse)];
    let (mut harness, script) = mouse_harness(&dir, answers);
    harness.show(SHOWN);
    harness.turns(1, 2);

    report(&script, DeviceEvent::Disconnected);
    harness.turns(3, 4);
    assert_eq!(harness.last_view().unwrap().connection, None);
    assert_eq!(harness.firmware(), versions(), "while it is away");
    report(&script, DeviceEvent::Connected);
    harness.turns(5, 6);
    assert_eq!((reads(&script), harness.firmware()), (2, versions()));

    // Its receiver did not answer this time.
    report(&script, DeviceEvent::Connected);
    harness.turns(7, 8);
    let expected = [
        version(FirmwarePart::Device, "32.5.30"),
        version(FirmwarePart::Receiver, "7.2.11"),
    ];
    assert_eq!(reads(&script), 3);
    assert_eq!(harness.firmware(), expected);
}

#[test]
fn firmware_of_a_sleeping_device_is_read_when_it_wakes_on_its_page() {
    let dir = TempDir::new("firmware-wakes");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
    report(&script, DeviceEvent::Disconnected);
    harness.turns(1, 2);
    harness.show(SHOWN);
    harness.turns(3, 30);
    assert_eq!(reads(&script), 0);

    report(&script, DeviceEvent::Connected);
    harness.turns(31, 40);

    assert_eq!(reads(&script), 1);
    assert_eq!(harness.firmware(), versions());
}

#[test]
fn firmware_of_a_waiting_mouse_is_read_once_it_was_found_awake() {
    let dir = TempDir::new("firmware-waiting");
    let mut harness = Harness::new(&dir.file(), saved_store());
    let (waiting, asleep) = ScriptedDevice::waiting();
    asleep.lock().unwrap().tells_firmware = true;
    harness.will_find(vec![waiting]);
    harness.worker.start(harness.start);
    harness.show(SHOWN);
    harness.turns(1, 5);
    assert_eq!(reads(&asleep), 0);
    assert!(harness.last_view().unwrap().tells_firmware);

    let (awake, script) = mouse(Connection::Wireless, vec![Ok(versions())]);
    harness.will_find(vec![awake]);
    report(&asleep, DeviceEvent::Connected);
    harness.turns(6, 10);

    assert_eq!((reads(&asleep), reads(&script)), (0, 1));
    assert_eq!(harness.firmware(), versions());
}

#[test]
fn firmware_is_read_again_after_the_device_was_found_anew() {
    for is_shown in [true, false] {
        let dir = TempDir::new("firmware-anew");
        let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
        harness.show(SHOWN);
        harness.turns(1, 2);
        if !is_shown {
            harness.show(Shown::Nothing);
        }
        script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Disconnected));
        harness.turns(3, 4);
        assert_eq!(harness.firmware(), versions(), "without a handle");
        let newer = vec![
            version(FirmwarePart::Device, "32.6.1"),
            version(FirmwarePart::Receiver, "7.2.11"),
        ];
        let (device, anew) = mouse(Connection::Wireless, vec![Ok(newer.clone())]);
        harness.will_find(vec![device]);

        harness.device_arrives_at(Duration::from_secs(5));
        harness.turns(6, 7);

        // It may be behind another receiver now.
        let expected = if is_shown {
            &newer[..]
        } else {
            &versions()[..1]
        };
        assert_eq!(reads(&anew), usize::from(is_shown));
        assert_eq!(harness.firmware(), expected);
        harness.show(SHOWN);
        harness.turns(8, 9);
        assert_eq!((reads(&script), reads(&anew)), (1, 1));
        assert_eq!(harness.firmware(), newer);
    }
}

#[test]
fn receiver_version_goes_when_the_mouse_moves_to_the_cable() {
    for connection in [Connection::Wired, Connection::Bluetooth] {
        let dir = TempDir::new("firmware-cable");
        let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
        harness.show(SHOWN);
        harness.turns(1, 2);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Disconnected));
        harness.turns(3, 4);
        // It does not answer there, so only what was known is left.
        let (device, _) = mouse(connection, vec![Err(Error::Timeout)]);
        harness.will_find(vec![device]);

        harness.device_arrives_at(Duration::from_secs(5));

        let view = harness.last_view().unwrap();
        assert_eq!(view.connection, Some(connection));
        assert_eq!(view.firmware, versions()[..1]);
    }
}

#[test]
fn setting_that_comes_with_the_opening_is_sent_before_the_firmware_is_read() {
    for is_setting_first in [true, false] {
        let dir = TempDir::new("firmware-last");
        let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
        let sent = applied(&script).len();
        let settings = [Setting::Dpi(dpi(2000)), Setting::LiftOff(LiftOff::Low)];
        if !is_setting_first {
            harness.show(SHOWN);
        }
        for setting in settings {
            harness.apply(setting);
        }
        if is_setting_first {
            harness.show(SHOWN);
        }

        harness.turns(1, 1);

        let calls = script.lock().unwrap().firmware_calls.clone();
        assert_eq!(calls, [sent + settings.len()], "{is_setting_first}");
    }
}

#[test]
fn change_is_on_disk_before_the_firmware_is_read() {
    let dir = TempDir::new("firmware-disk");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
    let seen = Arc::new(Mutex::new(None));
    let (path, sink) = (harness.path.clone(), Arc::clone(&seen));
    script.lock().unwrap().during_firmware = Some(Box::new(move || {
        let store = SettingsStore::load(&path).content;
        *sink.lock().unwrap() = store.get(KEY, SettingKind::Dpi, None);
    }));

    harness.apply(Setting::Dpi(dpi(2000)));
    harness.show(SHOWN);
    harness.turns(1, 1);

    assert_eq!(*seen.lock().unwrap(), Some(Setting::Dpi(dpi(2000))));
}

#[test]
fn firmware_is_not_asked_for_when_the_driver_tells_none() {
    let dir = TempDir::new("firmware-none");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
    let (device, other) =
        ScriptedDevice::boxed_with_id(OTHER_PRODUCT_ID, Connection::Wireless, &factory_values());
    harness.will_find(vec![device]);
    harness.device_arrives_at(Duration::from_secs(1));
    let key = DeviceKey::new(0x046D, OTHER_PRODUCT_ID);

    harness.show(Shown::Device(key));
    harness.turns(2, 5);

    assert!(!harness.last_view_for(key).unwrap().tells_firmware);
    assert_eq!((reads(&script), reads(&other)), (0, 0));
}

#[test]
fn firmware_is_not_read_while_the_session_is_locked() {
    let dir = TempDir::new("firmware-locked");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
    let session = |is_locked| Command::SetSession(locked_if(is_locked));
    harness.commands.send(session(true)).unwrap();
    harness.show(SHOWN);
    harness.turns(1, 5);
    assert_eq!(reads(&script), 0);

    harness.commands.send(session(false)).unwrap();
    harness.turns(6, 8);

    assert_eq!(reads(&script), 1);
}

#[test]
fn firmware_of_a_keyboard_is_not_read_while_icue_holds_it() {
    let state = || KeptState {
        firmware: Some("0.32.262"),
        ..KeptState::default()
    };
    // It ran before, or nobody has noticed its start yet.
    for is_known in [true, false] {
        let dir = TempDir::new("firmware-icue");
        let (mut harness, state) = kept_harness_with(&dir, is_known, state());
        harness.icue().store(true, Ordering::SeqCst);
        harness.show(Shown::Device(KEPT_KEY));
        harness.turns(1, 5);
        assert_eq!(state.lock().unwrap().firmware_reads, 0, "{is_known}");
        assert!(harness.kept_view().tells_firmware, "{is_known}");

        harness.icue().store(false, Ordering::SeqCst);
        *harness.signalled.lock().unwrap() = vec![ICUE_HANDLE];
        harness.will_find(vec![kept_keyboard(&state)]);
        harness.turns(6, 9);
        assert_eq!(state.lock().unwrap().firmware_reads, 1, "{is_known}");
        let expected = [version(FirmwarePart::Device, "0.32.262")];
        assert_eq!(harness.kept_view().firmware, expected, "{is_known}");
    }
}

#[test]
fn firmware_is_logged_once_per_new_version_and_so_is_a_failure() {
    let dir = TempDir::new("firmware-log");
    let log = dir.0.join("worker.log");
    let answers = vec![
        Ok(versions()),
        Ok(versions()),
        Err(Error::Timeout),
        Ok(Vec::new()),
    ];
    let (mut harness, script) = mouse_harness(&dir, answers);
    harness.worker.log_to(&log, LOG_LIMIT).unwrap();
    harness.show(SHOWN);
    harness.turns(1, 2);
    for second in [3, 5, 7] {
        report(&script, DeviceEvent::Connected);
        harness.turns(second, second + 1);
    }

    assert_eq!(reads(&script), 4);
    let text = fs::read_to_string(&log).unwrap();
    let timeout = Error::Timeout;
    for expected in [
        "PRO X SUPERLIGHT 2: firmware 32.5.29\n".to_owned(),
        "PRO X SUPERLIGHT 2: receiver firmware 7.2.11\n".to_owned(),
        format!("PRO X SUPERLIGHT 2: firmware not read: {timeout}\n"),
        "PRO X SUPERLIGHT 2: firmware not read: it told no version\n".to_owned(),
    ] {
        assert_eq!(text.matches(&expected).count(), 1, "{expected} in:\n{text}");
    }
}

#[test]
fn firmware_is_read_again_however_the_device_shows_that_it_is_back() {
    for back in [DeviceEvent::Connected, DeviceEvent::Heard] {
        let dir = TempDir::new("firmware-back");
        let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions()), Ok(versions())]);
        harness.show(SHOWN);
        harness.turns(1, 2);
        report(&script, DeviceEvent::Disconnected);
        harness.turns(3, 4);

        report(&script, back);
        harness.turns(5, 9);

        assert_eq!(reads(&script), 2, "{back:?}");
    }
}

/// Starts a change of the macros of a device that is not there, and lets `commands`
/// arrive in the middle of the turn that does so: after it applied the changes and read what
/// was due, but before the versions are read.
fn turn_with_late_commands(harness: &mut Harness, second: u64, late: impl FnOnce() + 'static) {
    let task = MacroTask::RemoveAll;
    let steps = Command::ChangeMacros {
        device: SLEEPER_KEY,
        task,
    };
    harness.commands.send(steps).unwrap();
    harness.worker.rescan_due = true;
    harness.worker.environment.during_discover = Some(Box::new(late));
    harness.turn_at(Duration::from_secs(second));
}

#[test]
fn firmware_is_not_read_when_the_page_opens_late_in_a_turn_and_icue_was_started() {
    let dir = TempDir::new("firmware-late-icue");
    let kept = KeptState {
        firmware: Some("0.32.262"),
        ..KeptState::default()
    };
    let (mut harness, state) = kept_harness_with(&dir, false, kept);
    let commands = harness.commands.clone();
    let icue = Arc::clone(&harness.worker.environment.icue);

    turn_with_late_commands(&mut harness, 1, move || {
        icue.store(true, Ordering::SeqCst);
        let shown = Command::SetShown(Shown::Device(KEPT_KEY));
        commands.send(shown).unwrap();
    });

    assert_eq!(harness.worker.shown, Shown::Device(KEPT_KEY));
    assert_eq!(state.lock().unwrap().firmware_reads, 0);
    assert_eq!(harness.kept_view().connection, None);

    // The attempt is not used up.
    harness.icue().store(false, Ordering::SeqCst);
    *harness.signalled.lock().unwrap() = vec![ICUE_HANDLE];
    harness.will_find(vec![kept_keyboard(&state)]);
    harness.turns(2, 5);
    assert_eq!(state.lock().unwrap().firmware_reads, 1);
}

#[test]
fn setting_that_comes_with_a_late_opening_is_sent_before_the_firmware_is_read() {
    let dir = TempDir::new("firmware-late-setting");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
    let sent = applied(&script).len();
    let commands = harness.commands.clone();

    turn_with_late_commands(&mut harness, 1, move || {
        commands.send(Command::SetShown(SHOWN)).unwrap();
        let setting = Setting::Dpi(dpi(2000));
        commands.send(Command::Apply(KEY, setting)).unwrap();
    });
    assert_eq!(harness.worker.shown, SHOWN);
    harness.turns(2, 3);

    let calls = script.lock().unwrap().firmware_calls.clone();
    assert_eq!(calls, [sent + 1]);
    // Nothing is left to do, so the worker sleeps.
    let timeout = *wait_timeouts(&harness).last().unwrap();
    assert_ne!(timeout, Some(Duration::ZERO));
}

#[test]
fn receiver_that_told_no_version_is_asked_again_at_the_next_opening() {
    let dir = TempDir::new("firmware-receiver");
    let log = dir.0.join("worker.log");
    let only_mouse = || Ok(versions()[..1].to_vec());
    let answers = vec![only_mouse(), only_mouse(), Ok(versions())];
    let (mut harness, script) = mouse_harness(&dir, answers);
    harness.worker.log_to(&log, LOG_LIMIT).unwrap();

    for opening in 1..=4 {
        harness.show(SHOWN);
        harness.turns(20 * opening, 20 * opening + 10);

        // Once per opening, until both are known.
        assert_eq!(reads(&script), opening.min(3) as usize);
        let known = if opening < 3 { 1 } else { 2 };
        assert_eq!(harness.firmware(), versions()[..known], "{opening}");
        harness.show(Shown::Window);
        harness.turns(20 * opening + 11, 20 * opening + 12);
    }

    let text = fs::read_to_string(&log).unwrap();
    for expected in [
        "PRO X SUPERLIGHT 2: firmware 32.5.29\n",
        "PRO X SUPERLIGHT 2: firmware of its receiver not told\n",
        "PRO X SUPERLIGHT 2: receiver firmware 7.2.11\n",
    ] {
        assert_eq!(text.matches(expected).count(), 1, "{expected} in:\n{text}");
    }
}

#[test]
fn device_without_a_receiver_is_not_asked_for_the_version_of_one() {
    let dir = TempDir::new("firmware-no-receiver");
    let log = dir.0.join("worker.log");
    let mut harness = Harness::new(&dir.file(), saved_store());
    let (device, script) = mouse(Connection::Wired, vec![Ok(versions()[..1].to_vec())]);
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    harness.worker.log_to(&log, LOG_LIMIT).unwrap();

    for second in [1, 5] {
        harness.show(SHOWN);
        harness.turns(second, second + 1);
        harness.show(Shown::Window);
        harness.turns(second + 2, second + 3);
    }

    assert_eq!(reads(&script), 1);
    let text = fs::read_to_string(&log).unwrap();
    assert!(!text.contains("receiver"), "{text}");
}

#[test]
fn receiver_version_goes_with_the_handle_also_when_the_mouse_stays_wireless() {
    let dir = TempDir::new("firmware-other-receiver");
    let (mut harness, script) = mouse_harness(&dir, vec![Ok(versions())]);
    harness.show(SHOWN);
    harness.turns(1, 2);
    let gone = Err(Error::Disconnected);
    script.lock().unwrap().events.push_back(gone);
    harness.turns(3, 4);
    assert_eq!(harness.firmware(), versions(), "while it is away");
    let (device, _) = mouse(Connection::Wireless, vec![Err(Error::Timeout)]);
    harness.will_find(vec![device]);

    harness.device_arrives_at(Duration::from_secs(5));

    assert_eq!(harness.firmware(), versions()[..1]);
}

#[test]
fn firmware_is_read_again_with_the_settings_after_another_program_was_heard() {
    let dir = TempDir::new("firmware-company");
    let kept = KeptState {
        firmware: Some("9.9.9"),
        ..KeptState::default()
    };
    let (mut harness, state) = kept_harness_with(&dir, false, kept);
    let firmware_reads = || state.lock().unwrap().firmware_reads;
    harness.show(Shown::Device(KEPT_KEY));
    harness.turns(1, 2);
    assert_eq!(firmware_reads(), 1);

    // What was read may have been its reply.
    state.lock().unwrap().firmware = Some("0.32.262");
    state.lock().unwrap().foreign = 1;
    harness.turns(3, 40);
    assert_eq!(firmware_reads(), 2);
    let expected = [version(FirmwarePart::Device, "0.32.262")];
    assert_eq!(harness.kept_view().firmware, expected);

    // Away from the page nothing is read, but at the next opening.
    state.lock().unwrap().foreign = 1;
    harness.turns(41, 41);
    harness.show(Shown::Window);
    harness.turns(42, 80);
    assert_eq!(firmware_reads(), 2);
    harness.show(Shown::Device(KEPT_KEY));
    harness.turns(81, 82);
    assert_eq!(firmware_reads(), 3);
}
