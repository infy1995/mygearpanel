//! The levels of the DPI that the app keeps for a mouse: the mouse only gets the DPI of the one
//! in use.

use super::*;

fn levels(text: &str) -> Setting {
    Setting::DpiLevels(text.parse().unwrap())
}

fn dpi_xy(x: u32, y: u32) -> Setting {
    Setting::DpiXy {
        x: dpi(x),
        y: dpi(y),
    }
}

/// Returns a worker that holds `device` with the values of [`saved_store`].
fn started(dir: &TempDir, device: Box<dyn Device + Send>) -> Harness {
    let mut harness = Harness::new(&dir.file(), saved_store());
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);
    harness
}

fn supports_levels(harness: &Harness) -> bool {
    let view = harness.last_view().unwrap();
    view.supported.contains(&SettingKind::DpiLevels)
}

#[test]
fn chosen_level_is_sent_as_a_dpi_and_saved_with_it() {
    let dir = TempDir::new("levels-chosen");
    let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
    let mut harness = started(&dir, device);
    script.lock().unwrap().apply_calls.clear();
    let chosen = levels("400 [800,1200] 3200");

    harness.apply(chosen);
    harness.turn_at(Duration::from_millis(10));

    assert!(supports_levels(&harness));
    assert_eq!(script.lock().unwrap().apply_calls, [dpi_xy(800, 1200)]);
    for saved in [chosen, Setting::Dpi(dpi(800)), dpi_xy(800, 1200)] {
        assert!(harness.last_view().unwrap().settings.contains(&saved));
        assert_eq!(harness.saved(saved.kind(), None), Some(saved));
    }
}

#[test]
fn refused_level_saves_nothing() {
    let dir = TempDir::new("levels-refused");
    let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
    let mut harness = started(&dir, device);
    script
        .lock()
        .unwrap()
        .apply_errors
        .push_back(Error::Protocol {
            message: "refused".to_owned(),
        });

    harness.apply(levels("400 [800] 3200"));
    harness.turn_at(Duration::from_millis(10));

    let failed: Vec<_> = failures(&harness.take_messages())
        .iter()
        .map(|failure| failure.setting)
        .collect();
    assert_eq!(failed, [Some(SettingKind::DpiLevels)]);
    assert_eq!(harness.saved(SettingKind::DpiLevels, None), None);
    let saved = harness.saved(SettingKind::DpiXy, None);
    assert_eq!(saved, Some(dpi_xy(1600, 1600)));
}

#[test]
fn levels_send_nothing_on_connect() {
    let dir = TempDir::new("levels-connect");
    let mut store = saved_store();
    store.set(KEY, levels("400 [1600] 3200"), None);
    let mut harness = Harness::new(&dir.file(), store);
    let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
    harness.will_find(vec![device]);

    harness.worker.start(harness.start);

    let sent = script.lock().unwrap().apply_calls.clone();
    assert_eq!(sorted(sent), sorted(saved_settings(Connection::Wireless)));
    assert_eq!(failures(&harness.take_messages()), []);
}

#[test]
fn mouse_without_xy_gets_the_x_of_the_level() {
    let dir = TempDir::new("levels-x");
    let script = Shared::default();
    let device = Box::new(ScriptedDevice {
        info: DeviceInfo {
            vendor_id: 0x046D,
            product_id: KEY_PRODUCT_ID,
            name: "Mouse with one sensitivity".to_owned(),
            kind: DeviceKind::Mouse,
        },
        connection: Connection::Wireless,
        supported: vec![SettingKind::Dpi],
        script: Arc::clone(&script),
        waiting: false,
    });
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    harness.will_find(vec![device]);
    harness.worker.start(harness.start);

    harness.apply(levels("400 [800,1200] 3200"));
    harness.turn_at(Duration::from_millis(10));

    assert_eq!(applied(&script), [Setting::Dpi(dpi(800))]);
    let saved = harness.saved(SettingKind::Dpi, None);
    assert_eq!(saved, Some(Setting::Dpi(dpi(800))));
    assert_eq!(harness.saved(SettingKind::DpiXy, None), None);
}

#[test]
fn mouse_that_keeps_its_dpi_gets_no_levels_of_the_app() {
    for (keeps_all, kept) in [(true, vec![]), (false, vec![SettingKind::Dpi])] {
        let dir = TempDir::new(&format!("levels-kept-{keeps_all}"));
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        script.lock().unwrap().keeps_all = keeps_all;
        script.lock().unwrap().kept = kept;

        let harness = started(&dir, device);

        assert!(!supports_levels(&harness), "{keeps_all}");
    }
}

#[test]
fn level_outside_the_range_is_not_sent() {
    let dir = TempDir::new("levels-range");
    let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
    let mut harness = started(&dir, device);
    script.lock().unwrap().apply_calls.clear();

    // The one in use is fine; the mouse has steps of 50 above 1000.
    harness.apply(levels("[800] 1600,1610"));
    harness.turn_at(Duration::from_millis(10));

    assert_eq!(script.lock().unwrap().apply_calls, []);
    assert_eq!(failures(&harness.take_messages()).len(), 1);
    assert_eq!(harness.saved(SettingKind::DpiLevels, None), None);
}

#[test]
fn only_the_newest_dpi_of_any_kind_is_sent() {
    let dir = TempDir::new("levels-newest");
    let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
    let mut harness = started(&dir, device);
    script.lock().unwrap().apply_calls.clear();

    harness.apply(Setting::Dpi(dpi(400)));
    harness.apply(dpi_xy(500, 600));
    harness.apply(levels("[800] 3200"));
    harness.apply(levels("800 [3200]"));
    harness.turn_at(Duration::from_millis(10));

    assert_eq!(script.lock().unwrap().apply_calls, [dpi_xy(3200, 3200)]);
}
