//! A test of the keys of a keyboard: which of them were pressed, and which report one press
//! twice.
//!
//! The page starts it with [`KeyTestMsg::Start`]. While the window is active it hands every
//! key to the test and to nothing else ([`Element::on_raw_key`]), which [`crate::app::view`]
//! asks for; away from the window no key is read and the test waits. A key counts by its
//! place, not its letter, and the order of the keys is not kept.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::{Duration, Instant};

use mygearpanel_core::{DebounceLevel, KeyLayer, KeyboardLayout, PartId};
#[cfg(doc)]
use mygearpanel_ui::Element;
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode};

use crate::app::{
    DeviceTab, Model, Page, is_typed_here, open_tab, shown_debounce, shown_works, tab_in_view,
};
use crate::devices::DeviceView;
use crate::scan_codes::scan_code_of;
use crate::settings_store::DeviceKey;

/// A key that goes down this soon after it came up, or sooner, typed twice.
// Measured between a release and the next press of one key, pressed as fast as possible: 31 ms
// once, then at least 46 (137 gaps). The time of a message goes in steps of 15 to 16 ms, and this
// is two of them: a bounce of up to 16 ms always counts.
pub(crate) const TOO_SOON: Duration = Duration::from_millis(32);

/// How long a test takes the keys at most, from its start or its last pause.
pub(crate) const LONGEST_TEST: Duration = Duration::from_secs(600);

/// Holding Escape this long and letting it go ends the test.
const ESCAPE_HELD: Duration = Duration::from_secs(2);

const ESCAPE: ScanCode = ScanCode::new(0x01);

/// What the user or the window does with a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTestMsg {
    /// Start one for the keyboard in view.
    Start,
    /// A key went down or came up.
    Key(RawKey),
    /// End it, keeping its result: the user asked, or it took as long as one can take.
    Stop,
}

/// A test that runs, or its result.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyTest {
    device: DeviceKey,
    layout: &'static KeyboardLayout,
    testable: BTreeSet<PartId>,
    tested: BTreeSet<PartId>,
    /// The keys that are down. Emptied at a pause, as `released` is.
    down: BTreeSet<PartId>,
    released: BTreeMap<PartId, Instant>,
    twice: BTreeMap<PartId, u32>,
    escape_since: Option<Instant>,
    /// What the press before did, in case nobody made it.
    pressed_last: Option<Press>,
    /// The debounce level under which `twice` was counted.
    debounce: Option<DebounceLevel>,
    is_over: bool,
    /// Whether the user went on with the keys after its end.
    is_left: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Press {
    part: PartId,
    is_first: bool,
    is_twice: bool,
}

/// Only counts: which keys were pressed is what the user types.
impl fmt::Debug for KeyTest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyTest")
            .field("testable", &self.testable.len())
            .field("tested", &self.tested.len())
            .field("twice", &self.twice.len())
            .field("is_over", &self.is_over)
            .finish_non_exhaustive()
    }
}

impl KeyTest {
    fn new(device: DeviceKey, layout: &'static KeyboardLayout, testable: BTreeSet<PartId>) -> Self {
        Self {
            device,
            layout,
            testable,
            tested: BTreeSet::new(),
            down: BTreeSet::new(),
            released: BTreeMap::new(),
            twice: BTreeMap::new(),
            escape_since: None,
            pressed_last: None,
            debounce: None,
            is_over: false,
            is_left: false,
        }
    }

    /// Returns the keys that can be tested.
    #[must_use]
    pub const fn testable(&self) -> &BTreeSet<PartId> {
        &self.testable
    }

    /// Returns those of them that were pressed.
    #[must_use]
    pub const fn tested(&self) -> &BTreeSet<PartId> {
        &self.tested
    }

    /// Returns those that are down now.
    #[must_use]
    pub const fn down(&self) -> &BTreeSet<PartId> {
        &self.down
    }

    /// Returns those that typed twice, and how often.
    #[must_use]
    pub const fn twice(&self) -> &BTreeMap<PartId, u32> {
        &self.twice
    }

    /// Tells whether the test is over and only its result is left.
    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.is_over
    }

    /// Tells whether its result is to be kept in view: until the user goes on with the keys.
    pub(crate) const fn has_new_result(&self) -> bool {
        self.is_over && !self.is_left
    }

    fn record(&mut self, raw: RawKey) {
        if self.is_over {
            return;
        }
        // By its place, so that it ends the test also with other work.
        if raw.key == ESCAPE {
            match raw.change {
                RawKeyChange::Down => {
                    self.escape_since.get_or_insert(raw.at);
                }
                RawKeyChange::Up => {
                    let since = self.escape_since.take();
                    self.is_over = since.is_some_and(|since| {
                        raw.at.saturating_duration_since(since) >= ESCAPE_HELD
                    });
                }
                RawKeyChange::NeverDown | RawKeyChange::NeverUp => {}
            }
        }
        let mut parts = self.layout.parts();
        let part = parts.find(|part| scan_code_of(part) == Some(raw.key));
        let Some(part) = part.map(|part| part.id) else {
            return;
        };
        if !self.testable.contains(&part) {
            return;
        }
        match raw.change {
            RawKeyChange::Down => self.went_down(part, raw.at),
            RawKeyChange::Up => {
                if self.down.remove(&part) {
                    self.released.insert(part, raw.at);
                }
            }
            RawKeyChange::NeverDown => self.take_back_press(part),
            RawKeyChange::NeverUp => {
                self.released.remove(&part);
                self.down.insert(part);
            }
        }
    }

    fn went_down(&mut self, part: PartId, at: Instant) {
        if !self.down.insert(part) {
            return;
        }
        let released = self.released.get(&part);
        let is_twice =
            released.is_some_and(|&released| at.saturating_duration_since(released) <= TOO_SOON);
        if is_twice {
            *self.twice.entry(part).or_default() += 1;
        }
        let is_first = self.tested.insert(part);
        self.pressed_last = Some(Press {
            part,
            is_first,
            is_twice,
        });
    }

    /// Undoes the last press, which was `part`: nobody made it.
    fn take_back_press(&mut self, part: PartId) {
        let press = self.pressed_last.take_if(|press| press.part == part);
        let Some(press) = press else {
            return;
        };
        self.down.remove(&part);
        if press.is_first {
            self.tested.remove(&part);
        }
        if press.is_twice
            && let Some(count) = self.twice.get_mut(&part)
        {
            *count -= 1;
            if *count == 0 {
                self.twice.remove(&part);
            }
        }
    }

    /// Forgets what the time away would falsify.
    fn pause(&mut self) {
        self.down.clear();
        self.released.clear();
        self.escape_since = None;
        self.pressed_last = None;
    }

    /// Notes the debounce `level` of the keyboard; a new one starts the count of the
    /// doubles anew, so that the user sees whether it helped.
    fn follow_debounce(&mut self, level: Option<DebounceLevel>) {
        if level.is_none() || level == self.debounce {
            return;
        }
        if self.debounce.is_some() {
            self.twice.clear();
        }
        self.debounce = level;
    }
}

/// Returns the keys of `layout` that the test can see: those that Windows hears of and that
/// have no work of their own on the keyboard `view`.
pub(crate) fn testable(
    model: &Model,
    view: &DeviceView,
    layout: &KeyboardLayout,
) -> BTreeSet<PartId> {
    let control = model.preferences.control_config(view.key);
    let is_controlled = view.control.is_some() && control.enabled;
    let mut own = if is_controlled {
        control.taken_keys(layout)
    } else {
        Vec::new()
    };
    if let Some(works) = shown_works(model, view, KeyLayer::Plain) {
        own.extend(works.changed());
    }
    let heard = layout.parts().filter(|part| scan_code_of(part).is_some());
    let heard = heard.map(|part| part.id);
    heard.filter(|part| !own.contains(part)).collect()
}

/// Tells whether a test of the keyboard `view` can start now: it is connected, and no macro is
/// recorded.
pub(crate) const fn can_start(model: &Model, view: &DeviceView) -> bool {
    let records = model.key_recording.is_some() || model.recording.is_some();
    view.connection.is_some() && !records
}

/// Starts a test of the keyboard in view. Nothing starts if one runs, a macro is recorded,
/// the keyboard is not connected or the user is not at this window.
pub(crate) fn start(model: &mut Model) {
    let runs = model.key_test.as_ref().is_some_and(|test| !test.is_over);
    if runs || !is_typed_here(model) {
        return;
    }
    let view = tab_in_view(model, DeviceTab::Keys).filter(|view| can_start(model, view));
    let test = view.and_then(|view| {
        let layout = view.layout?;
        let keys = testable(model, view, layout);
        let mut test = KeyTest::new(view.key, layout, keys);
        test.debounce = shown_debounce(model, view);
        Some(test)
    });
    if let Some(test) = test {
        // No key stays picked, so the result is in view once the options are back.
        model.key_editor.show_layer(KeyLayer::Plain);
        model.key_test = Some(test);
    }
}

/// Takes a key for the test, if one runs.
pub(crate) fn take(model: &mut Model, raw: RawKey) {
    if let Some(test) = &mut model.key_test {
        test.record(raw);
    }
}

/// Ends the test and keeps its result.
pub(crate) fn stop(model: &mut Model) {
    if let Some(test) = &mut model.key_test {
        test.is_over = true;
    }
}

/// Forgets the test once its keyboard's tab is left, ends it with a keyboard that is not
/// connected, pauses it away from the window and forgets the doubles with a new debounce
/// level, after any change of `model`.
pub(crate) fn follow(model: &mut Model) {
    let Some(test) = &model.key_test else {
        return;
    };
    // A hidden window is not left: the test waits for it.
    let is_open = model.page == Page::Main && open_tab(model) == Some(DeviceTab::Keys);
    let view = model.device_views.get(model.selected_device);
    let Some(view) = view.filter(|view| is_open && view.key == test.device) else {
        model.key_test = None;
        return;
    };
    let is_gone = view.connection.is_none();
    let level = shown_debounce(model, view);
    let listens = listens(model);
    let editor = &model.key_editor;
    let goes_on = editor.part().is_some() || editor.layer() != KeyLayer::Plain;
    if let Some(test) = &mut model.key_test {
        test.is_left |= goes_on;
    }
    let Some(test) = model.key_test.as_mut().filter(|test| !test.is_over) else {
        return;
    };
    test.is_over = is_gone;
    test.follow_debounce(level);
    if !listens {
        test.pause();
    }
}

/// Tells whether the test takes the keys now.
pub(crate) fn listens(model: &Model) -> bool {
    let runs = model.key_test.as_ref().is_some_and(|test| !test.is_over);
    runs && model.window_visible && is_typed_here(model)
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::KeyboardFunction;
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT};

    use super::*;
    use crate::control::{ControlChange, ControlConfig};
    use crate::key_actions::KeyAction;
    use crate::sample::{SampleState, devices_in};

    const A: PartId = PartId(4);
    const LEFT_CTRL: ScanCode = ScanCode::new(0x1D);
    const LEFT_SHIFT: ScanCode = ScanCode::new(0x2A);
    const RIGHT_ALT: ScanCode = ScanCode::extended(0x38);
    const KEY_A: ScanCode = ScanCode::new(0x1E);
    const NUMBER_PAD_7: ScanCode = ScanCode::new(0x47);

    use RawKeyChange::{Down, NeverDown, NeverUp, Up};

    fn test_of(layout: &'static KeyboardLayout) -> KeyTest {
        let view = devices_in(SampleState::KeyboardKeys).remove(0);
        let all = layout.parts().map(|part| part.id).collect();
        KeyTest::new(view.key, layout, all)
    }

    /// Gives `test` the `keys`, each with its time in milliseconds after `start`.
    fn press(test: &mut KeyTest, start: Instant, keys: &[(ScanCode, RawKeyChange, u64)]) {
        for &(key, change, at) in keys {
            let at = start + Duration::from_millis(at);
            test.record(RawKey { key, change, at });
        }
    }

    fn after(keys: &[(ScanCode, RawKeyChange, u64)]) -> KeyTest {
        let mut test = test_of(&ALU104_LAYOUT);
        press(&mut test, Instant::now(), keys);
        test
    }

    fn part_at(place: ScanCode) -> PartId {
        let mut parts = ALU104_LAYOUT.parts();
        parts
            .find(|part| scan_code_of(part) == Some(place))
            .unwrap()
            .id
    }

    #[test]
    fn key_counts_once_it_went_down() {
        assert_eq!(after(&[(KEY_A, Up, 0)]).tested, BTreeSet::new());
        let test = after(&[(KEY_A, Down, 0)]);
        assert_eq!(test.tested, BTreeSet::from([A]));
        assert_eq!(test.twice, BTreeMap::new());
    }

    #[test]
    fn key_pressed_again_too_soon_types_twice() {
        let limit = u64::try_from(TOO_SOON.as_millis()).unwrap();
        for (held, gap, count) in [
            (5, limit, Some(1)),
            (5, limit + 1, None),
            (900, limit, Some(1)),
        ] {
            let again = held + gap;
            let test = after(&[(KEY_A, Down, 0), (KEY_A, Up, held), (KEY_A, Down, again)]);
            assert_eq!(test.twice.get(&A).copied(), count, "{held} {gap}");
        }
        // Each bounce counts.
        let test = after(&[
            (KEY_A, Down, 0),
            (KEY_A, Up, 10),
            (KEY_A, Down, 15),
            (KEY_A, Up, 20),
            (KEY_A, Down, 25),
        ]);
        assert_eq!(test.twice, BTreeMap::from([(A, 2)]));
    }

    #[test]
    fn held_key_is_not_pressed_twice() {
        let test = after(&[(KEY_A, Down, 0), (KEY_A, Down, 10)]);
        assert_eq!(test.tested, BTreeSet::from([A]));
        assert_eq!(test.twice, BTreeMap::new());
    }

    #[test]
    fn time_away_does_not_count() {
        let mut test = test_of(&ALU104_LAYOUT);
        let start = Instant::now();
        let escape = [(KEY_A, Down, 0), (KEY_A, Up, 5), (ESCAPE, Down, 6)];
        press(&mut test, start, &escape);
        test.pause();
        // Neither a bounce nor Escape held for two seconds.
        press(&mut test, start, &[(KEY_A, Down, 10), (ESCAPE, Up, 3000)]);
        assert_eq!((test.twice.len(), test.is_over), (0, false));
        assert_eq!(test.tested.len(), 2);
    }

    #[test]
    fn alt_gr_does_not_test_ctrl() {
        let keys = [
            (LEFT_CTRL, Down, 0),
            (LEFT_CTRL, NeverDown, 0),
            (RIGHT_ALT, Down, 0),
        ];
        assert_eq!(after(&keys).tested, BTreeSet::from([part_at(RIGHT_ALT)]));

        // Ctrl itself stays tested, and was not pressed twice.
        let ctrl = [(LEFT_CTRL, Down, 0), (LEFT_CTRL, Up, 50)];
        let alt_gr = [(LEFT_CTRL, Down, 60), (LEFT_CTRL, NeverDown, 60)];
        let test = after(&[ctrl, alt_gr].concat());
        assert_eq!(test.tested, BTreeSet::from([part_at(LEFT_CTRL)]));
        assert_eq!(test.twice, BTreeMap::new());
    }

    #[test]
    fn shift_with_the_number_pad_does_not_type_twice() {
        // As the window tells it, and then Shift again, soon after it came up for good.
        let test = after(&[
            (LEFT_SHIFT, Down, 0),
            (LEFT_SHIFT, Up, 90),
            (LEFT_SHIFT, NeverUp, 90),
            (NUMBER_PAD_7, Down, 90),
            (NUMBER_PAD_7, Up, 95),
            (LEFT_SHIFT, Down, 100),
        ]);
        assert_eq!(test.twice, BTreeMap::new());

        // Its real release counts.
        let test = after(&[
            (LEFT_SHIFT, Down, 0),
            (LEFT_SHIFT, Up, 90),
            (LEFT_SHIFT, NeverUp, 90),
            (LEFT_SHIFT, Up, 200),
            (LEFT_SHIFT, Down, 210),
        ]);
        assert_eq!(test.twice, BTreeMap::from([(part_at(LEFT_SHIFT), 1)]));
    }

    #[test]
    fn escape_held_for_two_seconds_ends_but_taps_do_not() {
        let tapped = [(ESCAPE, Down, 0), (ESCAPE, Up, 100), (ESCAPE, Down, 200)];
        let test = after(&[&tapped[..], &[(ESCAPE, Up, 2199)]].concat());
        assert!(!test.is_over);
        assert_eq!(test.tested.len(), 1);

        let held = [(ESCAPE, Down, 0), (ESCAPE, Down, 1000)];
        assert!(!after(&held).is_over, "only letting go ends it");
        assert!(after(&[&held[..], &[(ESCAPE, Up, 2000)]].concat()).is_over);

        // It ends also if Escape was given other work and cannot be tested.
        let mut test = test_of(&ALU104_LAYOUT);
        test.testable.clear();
        press(
            &mut test,
            Instant::now(),
            &[(ESCAPE, Down, 0), (ESCAPE, Up, 2000)],
        );
        assert!(test.is_over && test.tested.is_empty());
    }

    #[test]
    fn changed_and_silent_keys_cannot_be_tested() {
        let mut model = Model::default();
        let onionite = devices_in(SampleState::KeyboardKeys).remove(0);
        // Every key but those that Windows does not hear of.
        for layout in [&ALU104_LAYOUT, &APEX_PRO_LAYOUT, &K100_LAYOUT] {
            let mut view = onionite.clone();
            view.stored_keys.clear();
            let keys = testable(&model, &view, layout);
            for part in layout.parts() {
                let heard = scan_code_of(part).is_some();
                assert_eq!(keys.contains(&part.id), heard, "{part:?}");
            }
            // No two of them are told alike.
            let places = layout.parts().filter_map(scan_code_of);
            let places: Vec<ScanCode> = places.collect();
            for (index, place) in places.iter().enumerate() {
                assert!(!places[index + 1..].contains(place));
            }
        }

        // A key that the keyboard changed itself.
        let all = testable(&model, &onionite, &ALU104_LAYOUT);
        let works = shown_works(&model, &onionite, KeyLayer::Plain).expect("read");
        let changed: Vec<PartId> = works.changed().collect();
        assert_ne!(changed, Vec::<PartId>::new());
        assert!(changed.iter().all(|part| !all.contains(part)));

        // A key that MyGearPanel takes, only while it controls the keyboard.
        let mut k100 = onionite.clone();
        k100.stored_keys.clear();
        k100.layout = Some(&K100_LAYOUT);
        k100.control = Some(mygearpanel_core::ControlCapabilities::default());
        let key = k100.key;
        let lock = KeyAction::Keyboard(KeyboardFunction::ShortcutLock);
        let mut config = ControlConfig::default().with(ControlChange::Key(A, Some(lock)));
        model.preferences.set_control_config(key, config.clone());
        assert!(testable(&model, &k100, &K100_LAYOUT).contains(&A));
        config = config.with(ControlChange::Enabled(true));
        model.preferences.set_control_config(key, config);
        assert!(!testable(&model, &k100, &K100_LAYOUT).contains(&A));
    }

    #[test]
    fn debug_tells_no_key() {
        let test = after(&[(KEY_A, Down, 0), (KEY_A, Up, 5), (KEY_A, Down, 10)]);
        let other = after(&[(ESCAPE, Down, 0), (ESCAPE, Up, 5), (ESCAPE, Down, 10)]);
        assert_eq!(format!("{test:?}"), format!("{other:?}"));
        assert!(format!("{test:?}").contains("tested: 1"));
    }
}
