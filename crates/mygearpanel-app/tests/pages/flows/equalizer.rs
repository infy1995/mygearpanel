//! The equalizer of a headset whose preset was changed while another curve is saved.

use mygearpanel_app::devices::{RestorePart, RestoreState};
use mygearpanel_app::sample::BackupSample;
use mygearpanel_core::{Equalizer, GamePreset, MicPreset};

use super::*;

/// The tab of each equalizer and its first preset.
const TABS: [(usize, Equalizer, HeadsetSetting); 2] = [
    (
        0,
        Equalizer::Game,
        HeadsetSetting::GamePreset(GamePreset::Flat),
    ),
    (
        1,
        Equalizer::Mic,
        HeadsetSetting::MicPreset(MicPreset::Flat),
    ),
];

fn changed_headset() -> DeviceView {
    devices_in(SampleState::HeadsetChangedPreset).remove(0)
}

fn app_with(view: &DeviceView, size: Size, tab: usize) -> TestApp {
    let mut app = app_in(size, view, false);
    app.worker(Msg::SelectTab(tab));
    app.effects();
    app
}

/// Turns the wheel over the page to its end.
fn scroll_to_end(app: &mut TestApp) {
    let page = app.program.root().regions().into_iter().next_back();
    let middle = page.and_then(Element::scroll_view).unwrap().center();
    app.event(InputEvent::PointerMoved(middle));
    app.event(InputEvent::Wheel { notches: -100.0 });
}

/// Returns where the sliders of the bands are.
fn bands(app: &TestApp) -> Vec<Rect> {
    let root = app.program.root();
    let theme = app.program.theme();
    let mut ids = root.clickable_ids();
    ids.retain(|&id| root.track_fraction(id, Point::default(), theme).is_some());
    let rects = ids
        .into_iter()
        .filter_map(|id| root.find(id))
        .map(Element::rect);
    rects.filter(|rect| rect.height > rect.width).collect()
}

#[test]
fn changed_preset_selects_nothing_and_offers_to_save() {
    for (tab, equalizer, flat) in TABS {
        let changed = changed_headset();
        let save = Msg::SaveCurve(changed.key, equalizer);
        let app = app_with(&changed, LARGE_WINDOW, tab);
        let strings = app.strings();
        let accent = Theme::dark().colors.accent;

        assert_ne!(app.fill_below(strings.preset_custom), accent);
        assert_ne!(app.fill_below(strings.preset_flat), accent);
        assert!(app.can_send(&save));

        // A preset, the own curve in use, and a part of it.
        let mut preset = changed.clone();
        preset.changed_presets.clear();
        for setting in &mut preset.settings {
            if setting.kind() == Setting::Headset(flat).kind() {
                *setting = Setting::Headset(flat);
            }
        }
        let mut in_use = changed.clone();
        in_use.changed_presets.clear();
        let mut unfinished = in_use.clone();
        unfinished.unfinished_curves = Equalizer::ALL.to_vec();
        for (view, selected) in [
            (preset, strings.preset_flat),
            (in_use, strings.preset_custom),
            (unfinished, strings.preset_custom),
        ] {
            let app = app_with(&view, LARGE_WINDOW, tab);
            assert_eq!(app.fill_below(selected), accent, "{equalizer:?}");
            assert!(!app.can_send(&save), "{equalizer:?} {selected}");
            assert!(!app.shows(strings.save_as_custom));
        }
    }
}

#[test]
fn changed_preset_of_a_headset_that_is_away_cannot_be_saved() {
    for (tab, equalizer, _) in TABS {
        let mut away = changed_headset();
        away.connection = None;

        let app = app_with(&away, LARGE_WINDOW, tab);

        assert!(app.shows(app.strings().save_as_custom));
        assert!(!app.can_send(&Msg::SaveCurve(away.key, equalizer)));
    }
}

#[test]
fn changed_preset_cannot_be_saved_while_a_backup_is_compared_or_goes_back() {
    let restoring = RestoreState::Restoring {
        restored: Vec::new(),
        current: RestorePart::Curve(Equalizer::Game),
        waiting: Vec::new(),
    };
    for (state, can_save) in [
        (RestoreState::Comparing, false),
        (restoring, false),
        (RestoreState::Compared, true),
    ] {
        for (tab, equalizer, _) in TABS {
            let mut view = changed_headset();
            let backup = devices_in(SampleState::HeadsetBackup(BackupSample::Differs));
            view.restore = backup.into_iter().next().and_then(|it| it.restore);
            view.restore.as_mut().unwrap().state = state.clone();

            let app = app_with(&view, LARGE_WINDOW, tab);

            assert!(app.shows(app.strings().save_as_custom));
            let save = Msg::SaveCurve(view.key, equalizer);
            assert_eq!(app.can_send(&save), can_save, "{state:?}");
        }
    }
}

#[test]
fn saving_a_changed_preset_moves_nothing() {
    for (tab, equalizer, _) in TABS {
        let changed = changed_headset();
        let mut app = app_with(&changed, WINDOW_MIN_SIZE, tab);
        scroll_to_end(&mut app);
        let place = |app: &TestApp| {
            (
                app.program.scrolls().to_vec(),
                bands(app),
                app.page_height(),
            )
        };
        let before = place(&app);
        // The tab of the game sound fits in the smallest window.
        assert_eq!(before.0[1] > 0.0, equalizer == Equalizer::Mic);
        assert!(before.1.len() >= 10);

        app.click(app.strings().save_as_custom);

        let save = Effect::SaveCurve(changed.key, equalizer);
        assert_eq!(app.effects(), [save]);
        let mut saved = changed.clone();
        saved.changed_presets.clear();
        app.worker(Msg::DevicesChanged(vec![saved]));
        assert!(!app.shows(app.strings().save_as_custom));
        assert_eq!(place(&app), before);
    }
}

#[test]
fn changed_preset_is_saved_by_keyboard() {
    for (tab, equalizer, _) in TABS {
        let changed = changed_headset();
        let mut app = app_with(&changed, WINDOW_MIN_SIZE, tab);
        let save = Msg::SaveCurve(changed.key, equalizer);
        app.focus(|msg| *msg == save);

        app.key(Key::Activate);

        assert_eq!(app.effects(), [Effect::SaveCurve(changed.key, equalizer)]);
    }
}
