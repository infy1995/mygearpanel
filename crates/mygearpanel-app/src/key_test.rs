//! A test of the keys of a keyboard: which of them were pressed, and which report one press
//! twice.
//!
//! The page starts it with [`KeyTestMsg::Start`]. While the window is active it hands every
//! key to the test and to nothing else ([`Element::on_raw_key`]), which [`crate::app::view`]
//! asks for; away from the window no key is read and the test waits. A key counts by its
//! place, not its letter, and the order of the keys is not kept.
//!
//! Keys that Windows does not hear of, such as a G key, a key with other work on a keyboard that
//! MyGearPanel controls, and the wheel, come from the device worker ([`KeyTestMsg::Heard`]).
//! Meanwhile they do nothing else. Each key has one `Source`, so no press counts twice. The
//! worker knows only when it read a press, which may be later than it was made: such a key
//! counts as tested, but is never said to type twice.
//!
//! Windows hears the volume roller as two keys, louder and quieter. The test puts them together
//! and asks for both ways, as of the wheel. It asks for no press: whether a roller tells of one
//! was never seen.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    DebounceLevel, InputEvent, KeyLayer, KeyboardLayout, KeyboardPart, PartId, PartKind,
};
#[cfg(doc)]
use mygearpanel_ui::Element;
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode};

use crate::app::{
    DeviceTab, Model, Page, control_in_use, is_typed_here, open_tab, shown_debounce, shown_works,
    tab_in_view,
};
use crate::control;
use crate::devices::{DeviceView, FailedAction};
use crate::key_actions::key_parts;
use crate::scan_codes::{roller_steps, scan_code_of, scan_code_of_work, scan_codes_of_work};
use crate::settings_store::DeviceKey;
use crate::stored_works::ShownWorks;

/// A key that goes down this soon after it came up, or sooner, typed twice.
// Measured between a release and the next press of one key, pressed as fast as possible: 31 ms
// once, then at least 46 (137 gaps). The time of a message goes in steps of 15 to 16 ms, and this
// is two of them: a bounce of up to 16 ms always counts.
pub(crate) const TOO_SOON: Duration = Duration::from_millis(32);

/// A wheel or a roller that turns back and forth again within this time jumps: no hand does that.
/// A judgement, because no healthy one was recorded.
const JUMP: Duration = Duration::from_millis(50);

/// From so many jumps on it is told to jump.
const TELLING_JUMPS: u32 = 2;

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
    /// The device worker heard this from this keyboard, which Windows does not get, and read it
    /// then; without a time if it may have happened long before. Only a key that comes up is told
    /// without one: it is let go in any case.
    Heard(DeviceKey, InputEvent, Option<Instant>),
    /// End it, keeping its result: the user asked, or it took as long as one can take.
    Stop,
}

/// Who tells of a press of a key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// Windows, as the key at this place.
    Windows(ScanCode),
    /// The same, but another key sends this too, so that two presses may be of two keys.
    Shared(ScanCode),
    /// Windows, as the two keys that change the volume.
    Roller,
    /// Only the keyboard itself, to its driver.
    Driver,
    /// Nobody until it gets its usual work back: its own is none that could be told from that of
    /// other keys.
    Changed,
    /// Only the keyboard itself, but not before MyGearPanel controls it.
    Uncontrolled,
}

impl Source {
    /// Tells whether a press of the key reaches the test.
    pub(crate) const fn can_answer(self) -> bool {
        matches!(
            self,
            Self::Windows(_) | Self::Shared(_) | Self::Roller | Self::Driver
        )
    }
}

/// What the wheel or the volume roller has to do in a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WheelCheck {
    /// Turn the wheel clockwise.
    Right,
    /// Turn the wheel the other way.
    Left,
    /// Press the wheel.
    Press,
    /// Turn the roller down.
    Quieter,
    /// Turn the roller up.
    Louder,
}

/// What the wheel or the roller did in a test.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Wheel {
    /// All that it has to do: first its two ways.
    checks: &'static [WheelCheck],
    went_forward: bool,
    went_back: bool,
    was_pressed: bool,
    /// Whether it turned forward last; `None` at the start and after a pause.
    is_forward: Option<bool>,
    /// When it changed the way it turns, unless that was part of a jump.
    turned_back: Option<Instant>,
    /// How often it jumped back and forth.
    jumps: u32,
}

impl Wheel {
    const fn new(checks: &'static [WheelCheck]) -> Self {
        Self {
            checks,
            went_forward: false,
            went_back: false,
            was_pressed: false,
            is_forward: None,
            turned_back: None,
            jumps: 0,
        }
    }

    const fn did(&self, check: WheelCheck) -> bool {
        match check {
            WheelCheck::Right | WheelCheck::Louder => self.went_forward,
            WheelCheck::Left | WheelCheck::Quieter => self.went_back,
            WheelCheck::Press => self.was_pressed,
        }
    }

    /// Takes a turn by `steps`, read at `at`.
    fn turn(&mut self, steps: i32, at: Instant) {
        if steps == 0 {
            return;
        }
        let is_forward = steps > 0;
        self.went_forward |= is_forward;
        self.went_back |= !is_forward;
        let before = self.is_forward.replace(is_forward);
        if before.is_none_or(|before| before == is_forward) {
            return;
        }
        let first = self.turned_back.replace(at);
        if first.is_some_and(|first| at.saturating_duration_since(first) <= JUMP) {
            self.jumps += 1;
            self.turned_back = None;
        }
    }

    /// Forgets which way it turned.
    const fn forget_way(&mut self) {
        self.is_forward = None;
        self.turned_back = None;
    }
}

/// A test that runs, or its result.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyTest {
    device: DeviceKey,
    layout: &'static KeyboardLayout,
    /// The keys of the drawing but those that nobody ever tells of.
    sources: BTreeMap<PartId, Source>,
    tested: BTreeSet<PartId>,
    /// The wheel and the roller, if the keyboard has them.
    wheels: BTreeMap<PartId, Wheel>,
    /// Which of them was used last, if no key was since.
    at_wheel: Option<PartId>,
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
            .field("testable", &self.sources.len())
            .field("tested", &self.tested.len())
            .field("twice", &self.twice.len())
            .field("is_over", &self.is_over)
            .finish_non_exhaustive()
    }
}

impl KeyTest {
    fn new(
        device: DeviceKey,
        layout: &'static KeyboardLayout,
        sources: BTreeMap<PartId, Source>,
    ) -> Self {
        Self {
            device,
            layout,
            sources,
            tested: BTreeSet::new(),
            wheels: wheels_of(layout),
            at_wheel: None,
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

    /// Returns the keyboard.
    pub(crate) const fn device(&self) -> DeviceKey {
        self.device
    }

    /// Returns how many keys there are to test, with those that first need their usual work or
    /// the control of MyGearPanel.
    #[must_use]
    pub fn total(&self) -> usize {
        self.sources.len()
    }

    /// Returns who tells of a press of `part`; `None` if nobody ever does.
    pub(crate) fn source(&self, part: PartId) -> Option<Source> {
        self.sources.get(&part).copied()
    }

    /// Returns those of them that were pressed, and the wheel and the roller once they did
    /// everything.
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

    /// Returns the wheel, if it is tested.
    fn wheel(&self) -> Option<PartId> {
        let wheel = self.layout.wheel_button?;
        let is_tested =
            self.wheels.contains_key(&wheel) && self.source(wheel) == Some(Source::Driver);
        is_tested.then_some(wheel)
    }

    /// Returns what `part` did and what it did not do yet; nothing where it is no wheel and no
    /// roller, or is not tested.
    pub(crate) fn wheel_checks(&self, part: PartId) -> (Vec<WheelCheck>, Vec<WheelCheck>) {
        let can_answer = self.source(part).is_some_and(Source::can_answer);
        let wheel = self.wheels.get(&part).filter(|_| can_answer);
        let checks = wheel.into_iter().flat_map(|wheel| {
            let checks = wheel.checks.iter();
            checks.map(|&check| (check, wheel.did(check)))
        });
        let (did, misses): (Vec<_>, Vec<_>) = checks.partition(|(_, did)| *did);
        let only = |checks: Vec<(WheelCheck, bool)>| checks.into_iter().map(|it| it.0).collect();
        (only(did), only(misses))
    }

    /// Returns the two ways of `part`; `None` if it is no wheel and no roller.
    pub(crate) fn wheel_ways(&self, part: PartId) -> Option<[WheelCheck; 2]> {
        self.wheels.get(&part)?.checks.first_chunk().copied()
    }

    /// Returns how often `part` jumped between its two ways within one turn, if that was no
    /// chance.
    pub(crate) fn wheel_jumps(&self, part: PartId) -> Option<u32> {
        let jumps = self.wheels.get(&part)?.jumps;
        (jumps >= TELLING_JUMPS).then_some(jumps)
    }

    /// Returns the wheel or the roller that was used last, if no key was since.
    pub(crate) const fn at_wheel(&self) -> Option<PartId> {
        self.at_wheel
    }

    /// Tells whether only the roller is left to test, and was not touched yet.
    pub(crate) fn is_roller_next(&self) -> bool {
        let answering = self.sources.iter().filter(|(_, it)| it.can_answer());
        let mut left = answering.filter(|(part, _)| !self.tested.contains(part));
        let next = left.next().filter(|_| left.next().is_none());
        next.is_some_and(|(&part, &source)| {
            source == Source::Roller && self.wheel_checks(part).0.is_empty()
        })
    }

    fn record(&mut self, raw: RawKey) {
        if self.is_over {
            return;
        }
        // By its place, so that it ends the test also with other work.
        if raw.key == ESCAPE {
            self.follow_escape(raw.change, raw.at);
        }
        let mut sources = self.sources.iter();
        let roller = sources.find(|(_, source)| **source == Source::Roller);
        if let Some((&roller, _)) = roller
            && let Some(steps) = roller_steps(raw.key)
        {
            if raw.change == RawKeyChange::Down {
                self.turned(roller, steps, raw.at);
            }
            return;
        }
        let mut sources = self.sources.iter();
        let is_at =
            |source: Source| [Source::Windows(raw.key), Source::Shared(raw.key)].contains(&source);
        let part = sources.find(|(_, source)| is_at(**source));
        let Some((&part, &source)) = part else {
            return;
        };
        match raw.change {
            RawKeyChange::Down => self.went_down(part, raw.at),
            RawKeyChange::Up => {
                if self.down.remove(&part) && source == Source::Windows(raw.key) {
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

    /// Takes what only the driver heard, which the worker read at `at`. Without a time a key only
    /// comes up, and was not held for any time.
    fn hear(&mut self, input: InputEvent, at: Option<Instant>) {
        if self.is_over {
            return;
        }
        let Some(at) = at else {
            // Windows tells of the roller, with a time.
            if let Some(wheel) = self.wheel().and_then(|part| self.wheels.get_mut(&part)) {
                wheel.forget_way();
            }
            if let InputEvent::Up(part) = input {
                self.down.remove(&part);
                if self.is_escape(part) {
                    self.escape_since = None;
                }
            }
            return;
        };
        let (part, change) = match input {
            InputEvent::Down(part) => (part, RawKeyChange::Down),
            InputEvent::Up(part) => (part, RawKeyChange::Up),
            InputEvent::Wheel(steps) => {
                if let Some(wheel) = self.wheel() {
                    self.turned(wheel, steps, at);
                }
                return;
            }
            // Windows gets these.
            InputEvent::Typed(_) | InputEvent::Released(_) => return,
        };
        if self.source(part) != Some(Source::Driver) {
            return;
        }
        if self.is_escape(part) {
            self.follow_escape(change, at);
        }
        if change == RawKeyChange::Up {
            // When it came up is not kept: the time is too rough to tell a double press.
            self.down.remove(&part);
        } else if self.wheel() == Some(part) {
            self.down.insert(part);
            if let Some(wheel) = self.wheels.get_mut(&part) {
                wheel.was_pressed = true;
            }
            self.used_wheel(part);
        } else {
            self.went_down(part, at);
        }
    }

    fn is_escape(&self, part: PartId) -> bool {
        let mut parts = self.layout.parts();
        parts.any(|it| it.id == part && scan_code_of(it) == Some(ESCAPE))
    }

    /// Takes a turn of `part`, the wheel or the roller, by `steps` at `at`.
    fn turned(&mut self, part: PartId, steps: i32, at: Instant) {
        if let Some(wheel) = self.wheels.get_mut(&part) {
            wheel.turn(steps, at);
        }
        self.used_wheel(part);
    }

    /// Takes `part`, the wheel or the roller, for tested once it did everything.
    fn used_wheel(&mut self, part: PartId) {
        self.at_wheel = Some(part);
        if self.wheel_checks(part).1.is_empty() {
            self.tested.insert(part);
        }
    }

    fn follow_escape(&mut self, change: RawKeyChange, at: Instant) {
        match change {
            RawKeyChange::Down => {
                self.escape_since.get_or_insert(at);
            }
            RawKeyChange::Up => {
                let since = self.escape_since.take();
                self.is_over =
                    since.is_some_and(|since| at.saturating_duration_since(since) >= ESCAPE_HELD);
            }
            RawKeyChange::NeverDown | RawKeyChange::NeverUp => {}
        }
    }

    fn went_down(&mut self, part: PartId, at: Instant) {
        if !self.down.insert(part) {
            return;
        }
        self.at_wheel = None;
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
        self.wheels.values_mut().for_each(Wheel::forget_way);
    }

    /// Notes who tells of each key now. One that is held then may come up unheard.
    fn follow_sources(&mut self, sources: BTreeMap<PartId, Source>) {
        if self.sources != sources {
            self.sources = sources;
            self.pause();
        }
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

/// Returns the wheel and the roller of `layout`, untouched.
fn wheels_of(layout: &KeyboardLayout) -> BTreeMap<PartId, Wheel> {
    const WHEEL: &[WheelCheck] = &[WheelCheck::Right, WheelCheck::Left, WheelCheck::Press];
    const ROLLER: &[WheelCheck] = &[WheelCheck::Quieter, WheelCheck::Louder];
    let wheels = key_parts(layout).filter_map(|part| {
        let checks = if part.kind == PartKind::Roller {
            ROLLER
        } else if layout.has_wheel && layout.wheel_button == Some(part.id) {
            WHEEL
        } else {
            return None;
        };
        Some((part.id, Wheel::new(checks)))
    });
    wheels.collect()
}

/// Returns who tells of a press of each key of `layout` on the keyboard `view`. A key that is
/// missing is one that nobody ever tells of.
pub(crate) fn sources(
    model: &Model,
    view: &DeviceView,
    layout: &KeyboardLayout,
) -> BTreeMap<PartId, Source> {
    let can = view.control.unwrap_or_default();
    let control = control_in_use(model, view.key);
    let mut failures = model.failures.iter().map(|shown| shown.failure);
    let has_failed = failures
        .any(|failure| failure.device == view.key && failure.action == FailedAction::TakeControl);
    let is_controlled =
        view.control.is_some() && control.source == control::Source::App && !has_failed;
    let taken = if is_controlled && can.keys {
        control.taken_keys(layout)
    } else {
        Vec::new()
    };
    let works = shown_works(model, view, KeyLayer::Plain);
    let changed: BTreeSet<PartId> = works.iter().flat_map(ShownWorks::changed).collect();
    let source = |part: &KeyboardPart| {
        if part.kind == PartKind::Roller {
            return Some(Source::Roller);
        }
        if taken.contains(&part.id) {
            return Some(Source::Driver);
        }
        if changed.contains(&part.id) {
            let work = works.as_ref().and_then(|works| works.work(part.id));
            let sent = work.and_then(scan_code_of_work);
            return Some(sent.map_or(Source::Changed, Source::Windows));
        }
        if let Some(place) = scan_code_of(part) {
            return Some(Source::Windows(place));
        }
        let is_told = can.keys && (part.kind == PartKind::Key || can.fixed_keys);
        is_told.then_some(if is_controlled {
            Source::Driver
        } else {
            Source::Uncontrolled
        })
    };
    let all = key_parts(layout).filter_map(|part| Some((part.id, source(part)?)));
    let mut all: BTreeMap<PartId, Source> = all.collect();
    // Windows cannot tell a changed key from another one that sends the same.
    let is_unclear = |part: &PartId| {
        let same = all.values().filter(|&source| Some(source) == all.get(part));
        same.count() > 1
    };
    let unclear: Vec<PartId> = changed.iter().copied().filter(is_unclear).collect();
    all.extend(unclear.into_iter().map(|part| (part, Source::Changed)));
    let work = |part: PartId| works.as_ref().and_then(|works| works.work(part));
    let sent = changed
        .iter()
        .filter_map(|&part| Some((part, work(part)?)))
        .flat_map(|(part, work)| scan_codes_of_work(work).map(move |code| (part, code)));
    let sent: Vec<(PartId, ScanCode)> = sent.collect();
    for (part, source) in &mut all {
        if let Source::Windows(code) = *source
            && sent.iter().any(|(by, sent)| by != part && *sent == code)
        {
            *source = Source::Shared(code);
        }
    }
    // Nor the roller from another key that changes the volume.
    let codes = all.values().filter_map(|source| match source {
        Source::Windows(code) | Source::Shared(code) => Some(*code),
        _ => None,
    });
    let mut codes = codes.chain(sent.into_iter().map(|(_, code)| code));
    if codes.any(|code| roller_steps(code).is_some()) {
        all.retain(|_, source| *source != Source::Roller);
    }
    all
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
        let mut test = KeyTest::new(view.key, layout, sources(model, view, layout));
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

/// Takes what the worker heard from the keyboard `device`, if it is tested and the user is at
/// this window.
pub(crate) fn hear(model: &mut Model, device: DeviceKey, input: InputEvent, at: Option<Instant>) {
    if !listens(model) {
        return;
    }
    if let Some(test) = model.key_test.as_mut().filter(|test| test.device == device) {
        test.hear(input, at);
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
/// level, after any change of `model`. Who tells of a key changes with the profile, the control
/// and what was read from the keyboard.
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
    let runs = model.key_test.as_ref().is_some_and(|test| !test.is_over);
    let layout = view.layout.filter(|_| runs && !is_gone);
    let sources = layout.map(|layout| sources(model, view, layout));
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
    if let Some(sources) = sources {
        test.follow_sources(sources);
    }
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
    use mygearpanel_core::{KeyUsage, KeyWork, KeyboardFunction, MediaKey, Modifiers, StoredWork};
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT};

    use super::*;
    use crate::control::{ControlChange, ControlConfig, WORN_TURN};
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
        let parts = key_parts(layout);
        let all = parts.filter_map(|part| Some((part.id, Source::Windows(scan_code_of(part)?))));
        KeyTest::new(view.key, layout, all.collect())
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
        test.sources.clear();
        press(
            &mut test,
            Instant::now(),
            &[(ESCAPE, Down, 0), (ESCAPE, Up, 2000)],
        );
        assert!(test.is_over && test.tested.is_empty());
    }

    /// Returns a keyboard with `layout` that MyGearPanel can control, and the app that does so if
    /// `is_controlled`, with `keys` that do other work.
    fn controlled(
        layout: &'static KeyboardLayout,
        is_controlled: bool,
        keys: &[PartId],
    ) -> (Model, DeviceView) {
        let mut view = devices_in(SampleState::Keyboard).remove(0);
        view.layout = Some(layout);
        let lock = KeyAction::Keyboard(KeyboardFunction::ShortcutLock);
        let source = if is_controlled {
            control::Source::App
        } else {
            control::Source::Device
        };
        let mut config = ControlConfig::default().with(ControlChange::Source(source));
        for &key in keys {
            config = config.with(ControlChange::Key(key, Some(lock)));
        }
        let mut model = Model::default();
        model.preferences.set_control_config(view.key, config);
        (model, view)
    }

    /// Returns a test of a controlled K100 whose `keys` do other work.
    fn controlled_test(keys: &[PartId]) -> KeyTest {
        let (model, view) = controlled(&K100_LAYOUT, true, keys);
        KeyTest::new(view.key, &K100_LAYOUT, sources(&model, &view, &K100_LAYOUT))
    }

    fn hear(test: &mut KeyTest, start: Instant, inputs: &[(InputEvent, u64)]) {
        for &(input, at) in inputs {
            test.hear(input, Some(start + Duration::from_millis(at)));
        }
    }

    const G1: PartId = PartId(131);
    const WHEEL: PartId = PartId(137);
    const FN: PartId = PartId(122);
    const ESCAPE_KEY: PartId = PartId(41);
    const ROLLER: PartId = PartId(103);
    const LOUDER: ScanCode = ScanCode::extended(0x30);
    const QUIETER: ScanCode = ScanCode::extended(0x2E);

    /// Turns the roller by `steps`, each with its time, as Windows tells it.
    fn roll(test: &mut KeyTest, start: Instant, steps: &[(u64, i32)]) {
        for &(at, steps) in steps {
            let key = if steps > 0 { LOUDER } else { QUIETER };
            press(test, start, &[(key, Down, at), (key, Up, at)]);
        }
    }

    #[test]
    fn every_part_of_every_layout_has_a_source_or_is_named() {
        for layout in [&ALU104_LAYOUT, &APEX_PRO_LAYOUT, &K100_LAYOUT] {
            for is_controlled in [false, true] {
                let (model, view) = controlled(layout, is_controlled, &[]);
                let all = sources(&model, &view, layout);
                for part in key_parts(layout) {
                    let expected = match scan_code_of(part) {
                        None if part.kind == PartKind::Roller => Some(Source::Roller),
                        Some(place) => Some(Source::Windows(place)),
                        None if is_controlled => Some(Source::Driver),
                        None => Some(Source::Uncontrolled),
                    };
                    assert!(all.get(&part.id).copied() == expected, "{part:?}");
                }
                // No two of them are told alike.
                let places = all.values().filter(|it| matches!(it, Source::Windows(_)));
                let places: Vec<_> = places.collect();
                for (index, place) in places.iter().enumerate() {
                    assert!(!places[index + 1..].contains(place));
                }
            }
        }

        // A keyboard that hands over no keys never tells of them, and one that says so tells of Fn.
        let (model, mut view) = controlled(&K100_LAYOUT, true, &[]);
        let can = view.control.unwrap();
        for (keys, fixed_keys, sources_of) in [
            (false, false, [None, None]),
            (true, false, [Some(Source::Driver), None]),
            (true, true, [Some(Source::Driver); 2]),
        ] {
            view.control = Some(mygearpanel_core::ControlCapabilities {
                keys,
                fixed_keys,
                ..can
            });
            let all = sources(&model, &view, &K100_LAYOUT);
            assert!([G1, FN].map(|part| all.get(&part).copied()) == sources_of);
        }
    }

    #[test]
    fn key_with_other_work_is_told_by_the_driver_while_the_app_controls_the_keyboard() {
        let source =
            |model: &Model, view: &DeviceView| sources(model, view, &K100_LAYOUT).get(&A).copied();
        let (mut model, view) = controlled(&K100_LAYOUT, true, &[A]);
        assert!(source(&model, &view) == Some(Source::Driver));

        // Without the control it types, and nobody tells of the others.
        model.failures.push(crate::app::ShownFailure {
            failure: crate::devices::DeviceFailure {
                device: view.key,
                action: FailedAction::TakeControl,
                setting: None,
                reason: crate::devices::FailureReason::TimedOut,
            },
            name: None,
            times: 0,
        });
        assert!(source(&model, &view) == Some(Source::Windows(KEY_A)));
        let all = sources(&model, &view, &K100_LAYOUT);
        assert!(all.get(&G1) == Some(&Source::Uncontrolled));

        let (model, view) = controlled(&K100_LAYOUT, false, &[A]);
        assert!(source(&model, &view) == Some(Source::Windows(KEY_A)));
    }

    /// Returns who tells of the keys of a keyboard with these `works`.
    fn stored(works: &[(PartId, StoredWork)]) -> BTreeMap<PartId, Source> {
        let mut view = devices_in(SampleState::KeyboardKeys).remove(0);
        let plain = view.stored_keys.get_mut(&KeyLayer::Plain).unwrap();
        plain.works = works.iter().copied().collect();
        sources(&Model::default(), &view, &ALU104_LAYOUT)
    }

    const fn types(modifiers: Modifiers, key: u8) -> StoredWork {
        let key = KeyUsage(key);
        StoredWork::Set(KeyWork::Press { modifiers, key })
    }

    #[test]
    fn swapped_keys_count_each_by_what_it_sends() {
        let (caps, escape) = (PartId(57), PartId(41));
        let all = stored(&[
            (caps, types(Modifiers::NONE, escape.0)),
            (escape, types(Modifiers::NONE, caps.0)),
        ]);
        let view = devices_in(SampleState::KeyboardKeys).remove(0);
        let mut test = KeyTest::new(view.key, &ALU104_LAYOUT, all);

        press(&mut test, Instant::now(), &[(ESCAPE, Down, 0)]);

        assert_eq!(test.tested, BTreeSet::from([caps]));
        // A media key does not need another key that sends it.
        let next = StoredWork::Set(KeyWork::Media(MediaKey::NextTrack));
        assert!(stored(&[(A, next)])[&A] == Source::Windows(ScanCode::extended(0x19)));
    }

    #[test]
    fn code_that_several_keys_send_counts_but_never_as_twice() {
        let b = PartId(5);
        let ctrl = PartId(0xE0);
        // A types what B does, with Ctrl before it or without.
        for modifiers in [Modifiers::NONE, Modifiers::CTRL] {
            let all = stored(&[(A, types(modifiers, b.0))]);
            let view = devices_in(SampleState::KeyboardKeys).remove(0);
            let mut test = KeyTest::new(view.key, &ALU104_LAYOUT, all);
            let start = Instant::now();
            let (key_b, key_c) = (ScanCode::new(0x30), ScanCode::new(0x2E));
            let twice = |key| {
                [
                    (key, Down, 0),
                    (key, Up, 10),
                    (key, Down, 20),
                    (key, Up, 30),
                ]
            };

            press(&mut test, start, &twice(key_b));
            assert_eq!(test.tested, BTreeSet::from([b]));
            assert!(test.twice.is_empty());
            press(&mut test, start, &twice(ScanCode::new(0x1D)));
            let is_shared = modifiers == Modifiers::CTRL;
            assert_eq!(test.twice.contains_key(&ctrl), !is_shared);
            press(&mut test, start, &twice(key_c));
            assert_eq!(test.twice.get(&PartId(6)), Some(&1), "an ordinary key");
        }
    }

    #[test]
    fn key_of_a_keyboard_with_lights_alone_is_told_by_windows() {
        let (model, mut view) = controlled(&K100_LAYOUT, true, &[A]);
        view.control = Some(mygearpanel_core::ControlCapabilities::default());
        let all = sources(&model, &view, &K100_LAYOUT);
        assert!(matches!(all.get(&A), Some(&Source::Windows(KEY_A))));
    }

    #[test]
    fn key_whose_work_cannot_be_told_waits_for_its_default() {
        let ctrl = PartId(0xE0);
        for work in [
            // The same as another key.
            types(Modifiers::NONE, 5),
            types(Modifiers::NONE, ctrl.0),
            StoredWork::Set(KeyWork::Media(MediaKey::Mute)),
            // Looks like typing.
            types(Modifiers::CTRL, 6),
            // F14, whose number is that of the left Ctrl on another keyboard.
            types(Modifiers::NONE, 105),
            StoredWork::Set(KeyWork::Nothing),
            StoredWork::Set(KeyWork::Keyboard(KeyboardFunction::ShortcutLock)),
            StoredWork::Reset,
            StoredWork::Other([6, 0, 0, 1]),
        ] {
            let all = stored(&[(A, work)]);
            assert!(all[&A] == Source::Changed, "{work:?}");
            let others = all.values().filter(|&&source| source == Source::Changed);
            assert_eq!(others.count(), 1, "{work:?}: the unchanged one counts");
            assert_eq!(all.len(), stored(&[]).len(), "it stays in the total");
        }
        // Two keys with the same work.
        let all = stored(&[
            (A, types(Modifiers::NONE, 57)),
            (PartId(5), types(Modifiers::NONE, 57)),
            (PartId(57), types(Modifiers::NONE, 4)),
        ]);
        assert!(all[&A] == Source::Changed && all[&PartId(5)] == Source::Changed);
        assert!(all[&PartId(57)] == Source::Windows(KEY_A));
    }

    #[test]
    fn press_told_by_the_driver_counts_but_never_as_twice() {
        let mut test = controlled_test(&[A]);
        let start = Instant::now();
        let taps = [
            (InputEvent::Down(G1), 0),
            (InputEvent::Up(G1), 0),
            (InputEvent::Down(G1), 0),
            (InputEvent::Down(A), 5),
        ];
        hear(&mut test, start, &taps);
        assert_eq!(test.tested, BTreeSet::from([A, G1]));
        assert_eq!(test.down, BTreeSet::from([A, G1]));
        assert!(test.twice.is_empty());
        hear(&mut test, start, &[(InputEvent::Up(A), 9)]);
        assert_eq!(test.down, BTreeSet::from([G1]));

        // Each key has one source.
        let b = PartId(5);
        hear(&mut test, start, &[(InputEvent::Down(b), 10)]);
        press(&mut test, start, &[(KEY_A, Down, 10)]);
        assert_eq!(test.tested.len(), 2);
        hear(&mut test, start, &[(InputEvent::Typed(b), 10)]);
        assert_eq!(test.tested.len(), 2);
    }

    #[test]
    fn wheel_needs_both_ways_and_a_press() {
        use InputEvent::{Down as Press, Wheel};
        use WheelCheck::{Left, Right};
        let mut test = controlled_test(&[]);
        let start = Instant::now();
        let checks = |test: &KeyTest| test.wheel_checks(WHEEL);
        assert_eq!(
            checks(&test),
            (vec![], vec![Right, Left, WheelCheck::Press])
        );
        assert_eq!(test.at_wheel(), None);

        hear(&mut test, start, &[(Wheel(-2), 0)]);
        assert_eq!(checks(&test), (vec![Left], vec![Right, WheelCheck::Press]));
        assert_eq!(test.at_wheel(), Some(WHEEL));
        hear(&mut test, start, &[(Press(G1), 0)]);
        assert_eq!(test.at_wheel(), None, "until the next key");
        hear(&mut test, start, &[(Press(WHEEL), 0)]);
        assert!(test.down.contains(&WHEEL));
        hear(&mut test, start, &[(InputEvent::Up(WHEEL), 0)]);
        assert!(!test.down.contains(&WHEEL));
        assert_eq!(checks(&test).1, [Right]);
        assert_eq!(test.tested, BTreeSet::from([G1]));
        hear(&mut test, start, &[(Wheel(1), 0)]);

        assert_eq!(checks(&test).1, []);
        assert_eq!(test.tested, BTreeSet::from([G1, WHEEL]));
        // A key has nothing of this, nor a wheel that nobody tells of.
        assert_eq!(checks(&test_of(&ALU104_LAYOUT)), (vec![], vec![]));
        assert_eq!(checks(&test_of(&K100_LAYOUT)), (vec![], vec![]));
    }

    #[test]
    fn roller_needs_both_ways_and_no_press() {
        for (layout, roller) in [(&K100_LAYOUT, ROLLER), (&APEX_PRO_LAYOUT, PartId(0xF1))] {
            for is_controlled in [true, false] {
                let (model, view) = controlled(layout, is_controlled, &[]);
                let mut test = KeyTest::new(view.key, layout, sources(&model, &view, layout));
                let start = Instant::now();

                roll(&mut test, start, &[(0, 1), (1, 1)]);
                let (did, misses) = (vec![WheelCheck::Louder], vec![WheelCheck::Quieter]);
                assert_eq!(test.wheel_checks(roller), (did, misses));
                assert_eq!(test.at_wheel(), Some(roller));
                assert!(test.tested.is_empty());
                roll(&mut test, start, &[(2, -1)]);

                assert_eq!(test.tested, BTreeSet::from([roller]));
                assert!(test.twice.is_empty() && test.down.is_empty());
            }
        }
    }

    #[test]
    fn roller_cannot_be_told_from_a_key_that_changes_the_volume() {
        let mut view = devices_in(SampleState::KeyboardKeys).remove(0);
        let plain = view.stored_keys.get_mut(&KeyLayer::Plain).unwrap();
        let louder = StoredWork::Set(KeyWork::Media(MediaKey::VolumeUp));
        plain.works = BTreeMap::from([(A, louder)]);

        let all = sources(&Model::default(), &view, &K100_LAYOUT);

        assert!(!all.contains_key(&ROLLER) && all[&A] == Source::Windows(LOUDER));
        let mut test = KeyTest::new(view.key, &K100_LAYOUT, all);
        roll(&mut test, Instant::now(), &[(0, 1), (0, -1)]);
        assert_eq!(test.tested, BTreeSet::from([A]));
        assert_eq!(test.wheel_checks(ROLLER), (vec![], vec![]));
    }

    #[test]
    fn volume_keys_of_a_keyboard_without_a_roller_are_keys() {
        let all = stored(&[]);
        let view = devices_in(SampleState::KeyboardKeys).remove(0);
        let mut test = KeyTest::new(view.key, &ALU104_LAYOUT, all);

        roll(&mut test, Instant::now(), &[(0, 1), (1, 1), (1, -1)]);

        assert_eq!((test.tested.len(), test.twice.len()), (2, 1));
    }

    #[test]
    fn roller_is_next_once_every_other_key_is_tested() {
        let mut test = controlled_test(&[]);
        let others = test.sources.keys().filter(|&&part| part != ROLLER);
        let others: BTreeSet<PartId> = others.copied().collect();
        assert!(!test.is_roller_next());
        test.tested.clone_from(&others);
        test.tested.remove(&A);
        assert!(!test.is_roller_next());
        press(&mut test, Instant::now(), &[(KEY_A, Down, 0)]);
        assert!(test.is_roller_next());

        roll(&mut test, Instant::now(), &[(0, -1)]);
        assert!(!test.is_roller_next(), "it was used");
    }

    #[test]
    fn key_that_came_up_at_an_unknown_time_is_let_go_and_was_not_held() {
        let mut test = controlled_test(&[ESCAPE_KEY]);
        let start = Instant::now();
        let down = [(InputEvent::Down(ESCAPE_KEY), 0), (InputEvent::Down(G1), 0)];
        hear(&mut test, start, &down);

        test.hear(InputEvent::Up(G1), None);
        test.hear(InputEvent::Up(ESCAPE_KEY), None);
        assert!(test.down.is_empty() && !test.is_over);

        let tap = [
            (InputEvent::Down(ESCAPE_KEY), 5000),
            (InputEvent::Up(ESCAPE_KEY), 5050),
        ];
        hear(&mut test, start, &tap);
        assert!(!test.is_over, "a short tap");
        // A press without a time does not count.
        test.hear(InputEvent::Down(PartId(132)), None);
        assert_eq!(test.tested, BTreeSet::from([ESCAPE_KEY, G1]));
    }

    #[test]
    fn wheel_that_jumps_back_and_forth_within_a_turn_is_told() {
        let start = Instant::now();
        let turn = |test: &mut KeyTest, steps: &[(u64, i32)]| {
            for &(at, steps) in steps {
                hear(test, start, &[(InputEvent::Wheel(steps), at)]);
            }
        };
        let mut worn = controlled_test(&[]);
        turn(&mut worn, &WORN_TURN);
        assert_eq!(worn.wheel_jumps(WHEEL), Some(5));
        assert_eq!(worn.wheel_jumps(ROLLER), None, "each for itself");
        roll(&mut worn, start, &WORN_TURN);
        assert_eq!(worn.wheel_jumps(ROLLER), Some(5));
        assert_eq!(worn.wheel_jumps(WHEEL), Some(5));

        // One turn each way, in one read and quickly after each other.
        let mut healthy = controlled_test(&[]);
        turn(&mut healthy, &[(0, 1), (0, 2), (0, -1), (0, -1)]);
        turn(&mut healthy, &[(60, 1), (70, 1), (120, -1), (180, 1)]);
        roll(&mut healthy, start, &[(0, 1), (16, 1), (16, -1), (80, 1)]);
        assert!(healthy.wheels.values().all(|wheel| wheel.jumps == 0));
        // Once may be chance.
        turn(&mut healthy, &[(181, -1)]);
        let jumps = healthy.wheels[&WHEEL].jumps;
        assert_eq!((jumps, healthy.wheel_jumps(WHEEL)), (1, None));
    }

    #[test]
    fn pause_or_a_time_nobody_knows_forgets_which_way_the_wheel_turned() {
        let start = Instant::now();
        let pause: fn(&mut KeyTest) = KeyTest::pause;
        // Without a time the driver tells, which does not know the roller.
        let unknown: fn(&mut KeyTest) = |test| test.hear(InputEvent::Wheel(1), None);
        for (forget, jumps_of_roller) in [(pause, 0), (unknown, 2)] {
            let mut test = controlled_test(&[]);
            for _ in 0..3 {
                hear(&mut test, start, &[(InputEvent::Wheel(1), 0)]);
                hear(&mut test, start, &[(InputEvent::Wheel(-1), 0)]);
                roll(&mut test, start, &[(0, 1), (0, -1)]);
                forget(&mut test);
            }
            assert_eq!(test.wheels[&WHEEL].jumps, 0);
            assert_eq!(test.wheels[&ROLLER].jumps, jumps_of_roller);
        }
    }

    #[test]
    fn escape_with_other_work_still_ends_the_test() {
        let held = [
            (InputEvent::Down(ESCAPE_KEY), 0),
            (InputEvent::Up(ESCAPE_KEY), 2000),
        ];
        let mut test = controlled_test(&[ESCAPE_KEY]);
        let tap = [held[0], (held[1].0, 1999)];
        hear(&mut test, Instant::now(), &tap);
        assert!(!test.is_over);
        hear(&mut test, Instant::now(), &held);
        assert!(test.is_over);
    }

    #[test]
    fn debug_tells_no_key() {
        let test = after(&[(KEY_A, Down, 0), (KEY_A, Up, 5), (KEY_A, Down, 10)]);
        let other = after(&[(ESCAPE, Down, 0), (ESCAPE, Up, 5), (ESCAPE, Down, 10)]);
        assert_eq!(format!("{test:?}"), format!("{other:?}"));
        assert!(format!("{test:?}").contains("tested: 1"));
    }
}
