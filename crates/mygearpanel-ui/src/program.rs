//! The running app: model, update, view and input, without a window.
//!
//! ```text
//!   input event ──> Program::handle ──> hit test ──> Msg
//!                                                     │
//!   paint <── layout <── view(&Model) <── update(&mut Model, Msg)
//! ```
//!
//! [`Program`] owns the model and the current element tree. The platform
//! backend (mygearpanel-win) only translates OS events into [`InputEvent`]s,
//! asks the program to paint, and shows the cursor it asks for. Everything
//! else, including hover, press, keyboard focus and scrolling, lives here
//! and is unit tested without a window.
//!
//! Work that must not block the UI (network, devices) runs on another
//! thread and reports back through a [`Proxy`].

use std::fmt;
use std::mem;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::canvas::{Canvas, Fill, TextMeasure};
use crate::element::{
    Adjust, Area, Draft, Drag, DragStart, Edit, Element, Identity, Interaction, Pick, Picker,
    Pointed, Replay, Typing, WidgetId, Zoom,
};
use crate::geometry::{Point, Rect, Size};
use crate::held_key::{CLICK_TIME, CountedKeys, HeldKey, HeldKeys, ScanCode};
use crate::raw_key::RawKey;
use crate::tell::{Act, Description, NodeId};
use crate::theme::Theme;
use crate::widget::{ScrollBar, ring_reach};

/// How far one notch of the mouse wheel scrolls, in DIPs.
const WHEEL_STEP: f32 = 48.0;

/// Offsets that differ by less, in DIPs, are the same: only rounding tells them
/// apart.
const SCROLL_NOISE: f32 = 0.01;

/// The time between two pictures of a movement that ends by itself after a moment, such as
/// a replay: about 60 a second. What moves for longer asks for far fewer (see
/// [`Draw::advance`](crate::element::Draw::advance)).
pub const SMOOTH_PICTURE: Duration = Duration::from_millis(16);

/// How long the mouse rests on an element until its popup opens (see
/// [`Element::popup_on_hover`]), so nothing flashes where it only passes.
pub const HINT_DELAY: Duration = Duration::from_millis(300);

/// Something the user did, in DIPs relative to the window's client area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    /// The mouse moved to a point.
    PointerMoved(Point),
    /// The mouse left the window.
    PointerLeft,
    /// The main mouse button went down at a point.
    PointerPressed(Point),
    /// The main mouse button went up at a point.
    PointerReleased(Point),
    /// The press was taken away (the window lost the mouse capture): forget
    /// it and send nothing, as no release will follow.
    PointerCancelled,
    /// The window lost the keyboard focus: like
    /// [`InputEvent::PointerCancelled`], and digits typed into a
    /// field are dropped, not sent.
    FocusLost,
    /// The mouse wheel turned by `notches` (positive scrolls up).
    Wheel {
        /// Wheel notches; fractions come from smooth-scrolling devices.
        notches: f32,
    },
    /// The mouse wheel turned by `notches` while Ctrl was held (positive comes
    /// closer): zooms what is under the mouse ([`Element::on_zoom`]), or scrolls
    /// where nothing can be zoomed. Does nothing while the mouse button holds something.
    Zoom {
        /// Wheel notches, as in [`InputEvent::Wheel`].
        notches: f32,
    },
    /// A key was pressed.
    Key(Key),
    /// A key that is still held down was repeated by the keyboard. It counts
    /// like another press, except on an element that takes one change per press
    /// ([`Element::once_per_press`]).
    KeyRepeat(Key),
    /// A character was typed (not a control character such as Enter).
    Text(char),
    /// A key went down on the keyboard or came up. That only shows on a drawing of a
    /// keyboard; what the key does comes as [`InputEvent::Key`] or [`InputEvent::Text`].
    Held(HeldKey),
    /// A key went down or came up while the page takes every key
    /// ([`Element::on_raw_key`]). Then it comes as this alone.
    RawKey(RawKey),
    /// The page has taken every key for as long as it wanted to at most.
    RawKeysOver,
}

/// The keys the UI reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Tab: focus the next clickable element.
    Tab,
    /// Shift+Tab: focus the previous clickable element.
    BackTab,
    /// Enter: click the focused element, or use the number typed into it.
    Activate,
    /// Space: click the focused element; a field ignores it, a text gets it as a letter.
    Space,
    /// Escape: remove the keyboard focus.
    Escape,
    /// Left arrow: one step back on the focused slider, or from a control
    /// inside another one back to that.
    Left,
    /// Right arrow: one step forward on the focused slider, or to the control
    /// inside the focused one.
    Right,
    /// Down arrow: one step back on the focused slider.
    Down,
    /// Up arrow: one step forward on the focused slider.
    Up,
    /// Page Down: a page back on the focused slider.
    PageDown,
    /// Page Up: a page forward on the focused slider.
    PageUp,
    /// Home: the start of the focused slider.
    Home,
    /// End: the end of the focused slider.
    End,
    /// Backspace: removes what was typed last into the focused field.
    Backspace,
}

impl Key {
    /// Returns what the key asks of an adjustable element, if anything.
    const fn adjust(self) -> Option<Adjust> {
        match self {
            Self::Left | Self::Down => Some(Adjust::Step(-1)),
            Self::Right | Self::Up => Some(Adjust::Step(1)),
            Self::PageDown => Some(Adjust::Page(-1)),
            Self::PageUp => Some(Adjust::Page(1)),
            Self::Home => Some(Adjust::First),
            Self::End => Some(Adjust::Last),
            Self::Tab
            | Self::BackTab
            | Self::Activate
            | Self::Space
            | Self::Escape
            | Self::Backspace => None,
        }
    }
}

/// The mouse cursor the window should show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// The normal arrow.
    Arrow,
    /// A hand, over clickable elements.
    Hand,
}

/// Sends messages to a running [`Program`] from any thread.
///
/// The backend creates it; `wake` makes the UI thread look for new
/// messages.
pub struct Proxy<Msg> {
    sender: Sender<Msg>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl<Msg> Proxy<Msg> {
    /// Creates a proxy that queues messages in `sender` and calls `wake`
    /// after each one.
    pub fn new(sender: Sender<Msg>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            sender,
            wake: Arc::new(wake),
        }
    }

    /// Sends `msg` to the program.
    ///
    /// Returns `false` if the program has ended; the message is dropped
    /// then, as nobody is left to show it.
    pub fn send(&self, msg: Msg) -> bool {
        let sent = self.sender.send(msg).is_ok();
        if sent {
            (self.wake)();
        }
        sent
    }
}

impl<Msg> Clone for Proxy<Msg> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            wake: Arc::clone(&self.wake),
        }
    }
}

impl<Msg> fmt::Debug for Proxy<Msg> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proxy").finish_non_exhaustive()
    }
}

/// The function that changes the model for a message.
pub type Update<Model, Msg> = Box<dyn FnMut(&mut Model, Msg)>;

/// The function that describes the screen for a model.
pub type View<Model, Msg> = Box<dyn Fn(&Model) -> Element<Msg>>;

/// An element under the mouse with a popup for that (see
/// [`Element::popup_on_hover`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Hint {
    owner: Identity,
    state: HintState,
}

/// What a [`Hint`] does until the mouse leaves its element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HintState {
    /// It opens after [`HINT_DELAY`].
    Awaited,
    Open,
    /// A click or a key ended it, so it does not open again.
    Over,
}

/// A scroll bar that the mouse holds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HeldBar {
    /// The number of its region, as in [`Program::scrolls`].
    region: usize,
    /// How far below the top of the thumb the mouse holds it.
    grip: f32,
}

/// An element under the mouse as the button went down on it.
#[derive(Debug, Clone, Copy)]
struct Aim {
    id: WidgetId,
    identity: Option<Identity>,
    rect: Rect,
}

/// What Windows takes for a double click (see [`Program::set_double_click`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoubleClick {
    /// The longest time between the two presses.
    pub time: Duration,
    /// The size of the area around the first press in which the second one is.
    pub area: Size,
}

/// As Windows has it out of the box.
impl Default for DoubleClick {
    fn default() -> Self {
        Self {
            time: Duration::from_millis(500),
            area: Size::new(4.0, 4.0),
        }
    }
}

/// What the mouse button went down on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The scroll bar of the region with this number.
    Bar(usize),
    /// An element; without a key none can be told from the others.
    Element(Option<Identity>),
    Nothing,
}

/// The last time the mouse button went down (see [`Program::is_stray`]).
#[derive(Debug, Clone, Copy)]
struct LastPress {
    /// When it was, by [`Program::clock`].
    time: Duration,
    point: Point,
    target: Target,
}

/// Where an element went that its own press moved (see [`Program::press`]).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Moved {
    from: Rect,
    to: Rect,
}

impl Moved {
    /// Returns the place in the element now that was at `point` before.
    fn follow(&self, point: Point) -> Point {
        let Self { from, to } = self;
        Point::new(
            to.x + (point.x - from.x) * to.width / from.width,
            to.y + (point.y - from.y) * to.height / from.height,
        )
    }
}

/// A part of a drawing that a click or a key took (see [`Draw::clicked_part`]).
#[derive(Debug, Clone, Copy)]
struct Click {
    /// The drawing: every view builds it anew.
    aim: Aim,
    part: usize,
    /// When it was, in [`Program::time`].
    start: Duration,
}

/// A replay that runs (see [`Element::replay`]).
#[derive(Debug, Clone, Copy)]
struct RunningReplay {
    replay: Replay,
    /// When it began, in [`Program::time`].
    start: Duration,
}

/// A model with its update and view functions and the current UI state.
pub struct Program<Model, Msg> {
    model: Model,
    update: Update<Model, Msg>,
    view: View<Model, Msg>,
    theme: Theme,
    root: Element<Msg>,
    /// See [`Program::revision`].
    revision: u64,
    /// For how long at most the page in `root` takes every key. Every event asks, so it is
    /// not looked for each time.
    longest_raw_keys: Option<Duration>,
    viewport: Size,
    /// How far each scrolling region is scrolled up, in tree order. A page
    /// without regions scrolls as a whole and has one entry.
    scrolls: Vec<f32>,
    /// What each of `scrolls` belongs to (see [`Element::scroll_name`]).
    scroll_names: Vec<Option<u64>>,
    /// The element kept in view (see [`Element::kept_in_view`]) and how much of the height of
    /// its region is in view, both as of the last layout in a window with a size.
    kept: (Option<Identity>, f32),
    pointer: Option<Point>,
    interaction: Interaction,
    focused: Option<WidgetId>,
    /// Set when a click moved the focus to a control near it
    /// ([`Element::leaves_focus_near`]): a key still held must not click that one.
    is_focus_passed_on: bool,
    /// Set while the focus came from a click on something to pick on: the frame
    /// of the focus shows once a key is pressed.
    is_ring_hidden: bool,
    /// Where the pressed element was (in the content, ignoring scrolling)
    /// when the mouse went down.
    pressed_at: Option<Rect>,
    /// Set while the pressed element is not under the mouse, because its press moved
    /// it.
    moved: Option<Moved>,
    /// The number of the region whose scroll bar is under the mouse.
    hovered_bar: Option<usize>,
    held_bar: Option<HeldBar>,
    /// The drag of an element with [`Element::on_drag`], kept here as the
    /// element may be gone when it ends.
    drag_start: Option<DragStart<Msg>>,
    /// What picks on the pressed element, from before a typed number was used: that may
    /// have moved what is drawn in the element.
    seen_picker: Option<Picker<Msg>>,
    hint: Option<Hint>,
    /// How long things have moved so far (see [`Program::advance`]).
    time: Duration,
    /// How long nothing moved, as far as [`Program::catch_up`] told.
    still: Duration,
    /// See [`Program::set_double_click`].
    double_click: DoubleClick,
    last_press: Option<LastPress>,
    next_picture: Option<Duration>,
    /// The last click on a part of a drawing, while the part is down.
    click: Option<Click>,
    /// The keys that the user holds on the keyboard.
    held: HeldKeys,
    /// Those of them that count for [`Element::on_held_together`].
    counted: CountedKeys,
    /// The replay on the page, while it runs.
    replay: Option<RunningReplay>,
    /// The number of the last replay that was asked for.
    last_replay: Option<u64>,
    /// See [`Program::set_animations`].
    shows_animations: bool,
    /// What the page was told that the user points at.
    pointed: Pointed,
}

impl<Model, Msg: Clone> Program<Model, Msg> {
    /// Creates a program showing `view(&model)`.
    ///
    /// Nothing is laid out until the first [`Program::resize`].
    pub fn new(
        model: Model,
        update: impl FnMut(&mut Model, Msg) + 'static,
        view: impl Fn(&Model) -> Element<Msg> + 'static,
        theme: Theme,
    ) -> Self {
        let root = view(&model);
        Self {
            longest_raw_keys: longest_raw_keys(&root),
            model,
            update: Box::new(update),
            view: Box::new(view),
            theme,
            root,
            revision: 0,
            viewport: Size::ZERO,
            scrolls: Vec::new(),
            scroll_names: Vec::new(),
            kept: (None, 0.0),
            pointer: None,
            interaction: Interaction::default(),
            focused: None,
            is_focus_passed_on: false,
            is_ring_hidden: false,
            pressed_at: None,
            moved: None,
            hovered_bar: None,
            held_bar: None,
            drag_start: None,
            seen_picker: None,
            hint: None,
            time: Duration::ZERO,
            still: Duration::ZERO,
            double_click: DoubleClick::default(),
            last_press: None,
            next_picture: None,
            click: None,
            held: HeldKeys::default(),
            counted: CountedKeys::default(),
            replay: None,
            last_replay: None,
            shows_animations: true,
            pointed: Pointed::default(),
        }
    }

    /// Returns the model.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Returns the theme.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Returns the current element tree.
    pub fn root(&self) -> &Element<Msg> {
        &self.root
    }

    /// Returns what the page says, for a screen reader: everything on it in its order, also what
    /// is scrolled out of view. An open menu or question is told alone, as only it takes input.
    ///
    /// What is typed into a field of numbers or dragged is told only once it is sent.
    ///
    /// Never log it: it holds what the user typed into a text field.
    ///
    /// It is made anew with every call, and nothing is kept for it. It needs a layout
    /// ([`Program::resize`]).
    pub fn describe(&self) -> Description {
        self.root.describe(self.view(), &self.theme, self.focused)
    }

    /// Returns a number that grows when [`Program::describe`] may say something else: after a
    /// rebuild, a scroll or a resize, and when the keyboard focus moves.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Does `act` with the node `at`, for a program that works the page in place of the mouse and
    /// the keyboard. Returns whether the window must be painted again.
    ///
    /// It does what the user could do there now. So nothing happens with what is gone or
    /// disabled, lies below an open menu, or has no [key](Element::key) of its own, nor while
    /// the mouse button holds something. Digits typed elsewhere are used first and an
    /// explanation that is open elsewhere is closed, as by a click. A click leaves the focus
    /// where a key would.
    pub fn act(&mut self, at: NodeId, act: Act, text: &mut dyn TextMeasure) -> bool {
        let (focused, revision) = (self.focused, self.revision);
        let is_changed = self.do_act(at, act, text);
        self.revision += u64::from(self.focused != focused);
        self.follow_pointed();
        is_changed || self.revision != revision
    }

    /// Returns how far each scrolling region is scrolled up, in DIPs and in
    /// tree order. A page without regions scrolls as a whole and has one
    /// entry.
    pub fn scrolls(&self) -> &[f32] {
        &self.scrolls
    }

    /// Returns the cursor for the current mouse position.
    pub fn cursor(&self) -> Cursor {
        let hovered = self
            .interaction
            .hovered
            .filter(|&id| self.interaction.part.is_some() || !self.root.points_only_at_parts(id));
        if hovered.is_some() {
            Cursor::Hand
        } else {
            Cursor::Arrow
        }
    }

    /// Sets the size of the window's client area and lays the tree out
    /// again.
    pub fn resize(&mut self, viewport: Size, text: &mut dyn TextMeasure) {
        self.viewport = viewport;
        self.relayout(text);
        // The thumb is elsewhere now, and the next move of the mouse must not jump.
        self.hold_bar_again();
    }

    /// Reacts to one input event.
    ///
    /// Returns whether the window must be painted again.
    pub fn handle(&mut self, event: InputEvent, text: &mut dyn TextMeasure) -> bool {
        let focused = self.focused;
        let is_changed = self.handle_event(event, text);
        self.revision += u64::from(self.focused != focused);
        self.follow_pointed();
        is_changed
    }

    /// Does the same without telling the page what the user points at.
    fn handle_event(&mut self, event: InputEvent, text: &mut dyn TextMeasure) -> bool {
        if is_from_key(event) && self.takes_raw_keys() {
            return false;
        }
        match event {
            InputEvent::PointerMoved(point) => {
                self.pointer = Some(point);
                if let Some(bar) = self.held_bar {
                    return self.drag_bar(bar, point, text);
                }
                let dragged = self.drag_to(point);
                if dragged {
                    self.preview(text);
                }
                self.update_hover() || dragged
            }
            InputEvent::PointerLeft => {
                self.pointer = None;
                self.update_hover()
            }
            InputEvent::PointerPressed(point) => self.press(point, text),
            InputEvent::PointerCancelled => {
                let was_active = self.is_pressing();
                self.cancel_press(text);
                was_active
            }
            InputEvent::FocusLost => {
                let was_active = self.is_pressing();
                self.cancel_press(text);
                let had_click = self.end_click();
                let had_replay = self.end_replay();
                let had_key = self.change_held_keys(HeldKey::AllLost);
                let had_movement = self.stop_moving();
                let was_shown = had_click || had_replay || had_key || had_movement;
                self.drop_draft() || was_shown || was_active
            }
            InputEvent::PointerReleased(point) => {
                self.pointer = Some(point);
                if self.held_bar.take().is_some() {
                    self.update_hover();
                    return true;
                }
                self.drag_to(point);
                // The release has the last word, also if its change takes the
                // element away.
                let start = self.drag_start.take();
                let seen_picker = self.seen_picker.take();
                let pressed = self.interaction.pressed.take();
                let clicked = pressed.filter(|&id| self.is_on_pressed(id, point));
                self.pressed_at = None;
                self.moved = None;
                if let Some(start) = start {
                    self.release_previewed(&start, text);
                } else if let Some((id, area)) = self.interaction.area.take() {
                    // A frame may end beside the element, a click on a part may not.
                    if clicked.is_some() || !self.root.points_only_at_parts(id) {
                        let picker = seen_picker.or_else(|| self.root.picker(id));
                        self.pick_with(picker, id, Pick::Area(area), text);
                    }
                } else if let Some((id, fraction)) = self.interaction.drag.take() {
                    // The one message of a drag: its final position.
                    self.adjust(id, Adjust::To(fraction), text);
                } else if let Some(id) = clicked {
                    self.click(id, text);
                }
                self.update_hover();
                true
            }
            InputEvent::Zoom { notches } => self.zoom_or_scroll(notches, text),
            InputEvent::Wheel { notches } => {
                let Some(region) = self.region_under_pointer() else {
                    return false;
                };
                let before = self.scroll_of(region);
                self.scroll_to(region, before - notches * WHEEL_STEP, text);
                // The track moved under the mouse.
                let dragged = self.pointer.is_some_and(|point| self.drag_to(point));
                self.hold_bar_again();
                let scrolled = (self.scroll_of(region) - before).abs() > f32::EPSILON;
                if scrolled {
                    // The user moved the page and aims anew.
                    self.last_press = None;
                    self.close_popup(text);
                }
                let previewed = scrolled && dragged && self.preview(text);
                scrolled || previewed
            }
            InputEvent::Key(key) => {
                let shows_ring = self.show_ring();
                self.is_focus_passed_on = false;
                self.handle_key(key, text) || shows_ring
            }
            InputEvent::KeyRepeat(key) => {
                let shows_ring = self.show_ring();
                !self.ignores_repeat(key) && self.handle_key(key, text) || shows_ring
            }
            InputEvent::Text(character) => {
                self.zoom_by_character(character, text) || self.type_character(character, text)
            }
            InputEvent::Held(HeldKey::Together(keys)) => self.tell_together(keys, text),
            InputEvent::Held(change) => self.change_held_keys(change),
            InputEvent::RawKey(key) => self.tell_raw_keys(Some(key), text),
            InputEvent::RawKeysOver => self.tell_raw_keys(None, text),
        }
    }

    /// Does the work of [`Program::act`]. Returns whether something changed that
    /// [`Program::revision`] does not count.
    fn do_act(&mut self, at: NodeId, act: Act, text: &mut dyn TextMeasure) -> bool {
        let Some(id) = self.find_to_act(at, &act) else {
            return false;
        };
        let mut is_changed = false;
        if act != Act::Reveal {
            if self.interaction.draft.is_some_and(|(typed, _)| typed != id) {
                self.commit_draft(text);
                // Also when it was incomplete and nothing was sent.
                is_changed = true;
            } else if act != Act::Focus {
                is_changed = self.drop_draft();
            }
            let owner = self.root.popup_owner();
            if owner.is_some_and(|owner| {
                !owner.has_menu() && self.find_to_act(at, &act) != Some(owner.id())
            }) {
                self.close_popup(text);
            }
        }
        // Both can change the page.
        let Some(id) = self.find_to_act(at, &act) else {
            return is_changed;
        };
        if let (Some(part), Act::Click | Act::Select | Act::Unselect | Act::Focus) = (at.part, &act)
        {
            if self.root.find(id).is_some_and(Element::takes_focus) {
                self.focused = Some(id);
                self.show_ring();
                self.end_hint();
                self.reveal_focus(text);
                self.pick(id, Pick::Cursor(part), text);
            }
            if act != Act::Focus
                && let Some(id) = self.find_to_act(at, &act)
            {
                self.pick(id, Pick::Part(part), text);
            }
            return true;
        }
        match act {
            Act::Click | Act::Select => {
                self.focused = Some(id);
                is_changed |= self.show_ring();
                self.reveal_focus(text);
                self.click_with_key(id, text);
            }
            Act::Focus => {
                self.focused = Some(id);
                is_changed |= self.show_ring() | self.end_hint();
                self.reveal_focus(text);
            }
            Act::Reveal => self.reveal(id, text),
            Act::Unselect => {}
            Act::Number(number) => {
                self.dispatch_some(self.root.number(id, number), text);
            }
            Act::Text(new) => self.write(at, id, &new, text),
        }
        is_changed
    }

    /// Returns the element of the node `at` if the user could do `act` with it now, and it takes
    /// the value in it.
    fn find_to_act(&self, at: NodeId, act: &Act) -> Option<WidgetId> {
        if self.is_pressing() {
            return None;
        }
        let id = self.root.find_identity(at.at)?;
        let menu = self.root.open_menu();
        if menu.is_some_and(|menu| !menu.has_inside(id)) {
            return None;
        }
        let takes_part = at
            .part
            .map(|part| self.root.takes_part(id, part, &self.theme));
        let can = match act {
            Act::Click => takes_part.unwrap_or_else(|| self.root.message(id).is_some()),
            Act::Select => {
                let telling = self.root.find(id)?.telling(&self.theme);
                let chosen = at.part.and_then(|part| telling.parts.get(part)?.is_on);
                match takes_part {
                    // A part without a state is only clicked.
                    Some(takes) => takes && chosen == Some(false),
                    None => telling.is_on != Some(true) && self.root.message(id).is_some(),
                }
            }
            Act::Focus => {
                takes_part != Some(false) && self.root.find(id).is_some_and(Element::takes_focus)
            }
            Act::Reveal => true,
            Act::Unselect => {
                let telling = self.root.find(id)?.telling(&self.theme);
                let chosen = at.part.and_then(|part| telling.parts.get(part)?.is_on);
                takes_part == Some(true) && telling.several && chosen == Some(true)
            }
            Act::Number(_) | Act::Text(_) if at.part.is_some() => false,
            Act::Number(number) => number.is_finite() && self.root.takes_number(id),
            Act::Text(new) if self.root.is_editable(id) => self.value_of(id, new).is_some(),
            Act::Text(_) => self.root.text_field_around(id) == Some(id),
        };
        can.then_some(id)
    }

    /// Returns the value of `new` for the field `id` of a number or a color code, which takes it
    /// only as a whole.
    fn value_of(&self, id: WidgetId, new: &str) -> Option<u32> {
        self.root.draft(id, false)?.value_of(new)
    }

    /// Puts `new` in place of what the field `id` of the node `at` holds.
    fn write(&mut self, at: NodeId, id: WidgetId, new: &str, text: &mut dyn TextMeasure) {
        if let Some(value) = self.value_of(id, new) {
            let before = self.root.draft(id, true).and_then(|draft| draft.value());
            if before == Some(value) {
                return;
            }
            self.dispatch_some(self.root.edit(id, Edit::Commit(value)), text);
            return;
        }
        let typed = new.chars().filter(|character| !character.is_control());
        for typing in std::iter::once(Typing::Clear).chain(typed.map(Typing::Character)) {
            // Every one builds the page again.
            let Some(id) = self.root.find_identity(at.at) else {
                return;
            };
            self.dispatch_some(self.root.typing(id, typing), text);
        }
    }

    /// Takes the main mouse button going down at `point`; returns whether the
    /// window must be painted again.
    ///
    /// It counts for the element that stands there as the button goes down. The press
    /// first uses a number typed elsewhere and closes the popup, and both can change
    /// the page. If that moves the element, the mouse holds it as if it had not moved,
    /// until the button is let go: a release where the element stood is a click, and a
    /// drag goes on from the value that was under the mouse. A part is picked as they
    /// stood before the number was used. If the element is gone or disabled then, the
    /// press does nothing. Neither does one that [`Program::is_stray`].
    fn press(&mut self, point: Point, text: &mut dyn TextMeasure) -> bool {
        self.pointer = Some(point);
        // A drag that never got its release.
        if self.drag_start.is_some() {
            self.cancel_press(text);
        }
        let bar = self.bar_at(point);
        let aim = self.aim_at(point);
        let target = match (bar, aim) {
            (Some(region), _) => Target::Bar(region),
            (None, Some(aim)) => Target::Element(aim.identity),
            (None, None) => Target::Nothing,
        };
        if self.is_stray(point, target) {
            return self.update_hover();
        }
        if let Some(region) = bar {
            self.press_bar(region, point, text);
            return true;
        }
        // Pressing anywhere but the field being typed into is
        // leaving it: the typed number is used first.
        self.seen_picker = None;
        if aim.map(|aim| aim.id) != self.focused {
            let typed = self.interaction.draft.and(aim);
            self.seen_picker = typed.and_then(|aim| self.root.picker(aim.id));
            self.commit_draft(text);
        }
        if !self.is_on_popup(point) {
            self.close_popup(text);
        }
        self.focused = None;
        let pressed = aim.and_then(|aim| Some((aim, self.find_aimed(&aim)?)));
        self.interaction.pressed = pressed.map(|(_, id)| id);
        self.moved = pressed.and_then(|(aim, id)| {
            let (from, to) = (aim.rect, self.root.find(id)?.rect());
            (!same_place(from, to)).then_some(Moved { from, to })
        });
        let point = self.place_of(point);
        self.interaction.drag = self.interaction.pressed.and_then(|id| {
            let fraction = self.root.track_fraction(id, point, &self.theme)?;
            Some((id, fraction))
        });
        self.interaction.area = self.interaction.pressed.and_then(|id| {
            let area = self.root.click_in(id, point, &self.theme)?;
            self.root.is_pickable(id).then_some((id, area))
        });
        // Pressing one of these focuses it, so the keys work on it
        // after the click.
        self.focused = self.interaction.drag.map(|(id, _)| id).or_else(|| {
            self.interaction
                .pressed
                .filter(|&id| {
                    let takes_picks = self.root.is_pickable(id) && self.root.is_tab_stop(id);
                    self.root.is_editable(id) || takes_picks
                })
                .or_else(|| self.root.text_field_around(self.interaction.pressed?))
        });
        self.is_ring_hidden = self.focused.is_some_and(|id| self.root.is_pickable(id));
        self.pressed_at = self
            .interaction
            .pressed
            .and_then(|id| self.content_rect(id));
        self.drag_start = self.dragged().and_then(|id| self.root.drag_start(id));
        self.update_hover();
        self.preview(text);
        true
    }

    /// Tells whether a press at `point`, now on `target`, was meant for something else:
    /// it is the second one of a double click, and the first one hit another element,
    /// whose place `target` took since. That one was never aimed at, so the press must do
    /// nothing. The same holds for every further press until there is a pause.
    fn is_stray(&mut self, point: Point, target: Target) -> bool {
        let now = self.clock();
        let DoubleClick { time, area } = self.double_click;
        let first = self.last_press.filter(|last| {
            now.saturating_sub(last.time) <= time
                && (point.x - last.point.x).abs() <= area.width / 2.0
                && (point.y - last.point.y).abs() <= area.height / 2.0
        });
        if let Some(first) = first
            && first.target != target
        {
            self.last_press = Some(LastPress { time: now, ..first });
            return true;
        }
        self.last_press = Some(LastPress {
            time: now,
            point,
            target,
        });
        false
    }

    /// Returns the element that a press at `point` is for.
    fn aim_at(&self, point: Point) -> Option<Aim> {
        let id = self.root.hit_test(point)?;
        Some(Aim {
            id,
            identity: self.root.identity(id),
            rect: self.root.find(id)?.rect(),
        })
    }

    /// Returns the element of `aim` in the tree that is there now; `None` if it is
    /// gone or disabled. One without a key counts only where it stood.
    fn find_aimed(&self, aim: &Aim) -> Option<WidgetId> {
        let stayed = || {
            let element = self.root.find(aim.id)?;
            let is_same = self.root.identity(aim.id) == aim.identity;
            (is_same && same_place(element.rect(), aim.rect)).then_some(aim.id)
        };
        let named = aim.identity.and_then(|name| self.root.find_identity(name));
        let id = named.or_else(stayed)?;
        self.root.clickable_ids().contains(&id).then_some(id)
    }

    /// Returns where the mouse at `point` is for the pressed element, which may have
    /// moved away from under it (see [`Program::press`]).
    fn place_of(&self, point: Point) -> Point {
        self.moved.map_or(point, |moved| moved.follow(point))
    }

    /// Returns whether the mouse at `point` is on the pressed element `id`.
    fn is_on_pressed(&self, id: WidgetId, point: Point) -> bool {
        if self.moved.is_none() {
            return self.root.hit_test(point) == Some(id);
        }
        // It may be out of view where it stands now.
        let element = self.root.find(id);
        element.is_some_and(|element| element.rect().contains(self.place_of(point)))
    }

    /// Tells whether the page takes every key now ([`Element::on_raw_key`]).
    pub const fn takes_raw_keys(&self) -> bool {
        self.longest_raw_keys.is_some()
    }

    /// Returns for how long at most the page takes every key, if it does.
    pub const fn longest_raw_keys(&self) -> Option<Duration> {
        self.longest_raw_keys
    }

    /// Tells the page that `keys` were down together, if it asks for that.
    fn tell_together(&mut self, keys: [ScanCode; 2], text: &mut dyn TextMeasure) -> bool {
        let asked = self.root.asked_keys(|asked| asked.are(keys));
        let counts = asked.filter(|(asked, _)| self.counted.has(asked));
        let msg = counts.map(|(_, msg)| msg.clone());
        self.dispatch_some(msg, text)
    }

    /// Tells the page of `key`, or without one that its time is over, if it takes every key.
    fn tell_raw_keys(&mut self, key: Option<RawKey>, text: &mut dyn TextMeasure) -> bool {
        let asked = self.root.raw_keys();
        let msg = asked.map(|keys| key.map_or_else(|| keys.on_over.clone(), keys.on_key));
        self.dispatch_some(msg, text)
    }

    /// Dispatches `msg`, if there is one; returns whether there was.
    fn dispatch_some(&mut self, msg: Option<Msg>, text: &mut dyn TextMeasure) -> bool {
        let is_some = msg.is_some();
        if let Some(msg) = msg {
            self.dispatch(msg, text);
        }
        is_some
    }

    /// Updates the model with `msg` and rebuilds the tree.
    pub fn dispatch(&mut self, msg: Msg, text: &mut dyn TextMeasure) {
        (self.update)(&mut self.model, msg);
        let focus = self.focused.and_then(|id| self.root.identity(id));
        let hovered = self
            .interaction
            .hovered
            .and_then(|id| self.root.identity(id));
        let pressed = self
            .interaction
            .pressed
            .and_then(|id| self.root.identity(id));
        let left_menu = self.focused.and_then(|id| self.root.menu_owner_of(id));
        let left_menu = left_menu.map(|owner| self.root.identity(owner.id()));
        let was_in_menu = self.is_pressing_in_menu();
        let movements = self.root.movements();
        self.root = (self.view)(&self.model);
        self.longest_raw_keys = longest_raw_keys(&self.root);
        if self.takes_raw_keys() {
            // Nobody tells any more when they come up.
            self.held = HeldKeys::default();
            self.counted = CountedKeys::default();
        }
        let root = &self.root;
        self.counted
            .retain(|counted| root.asked_keys(|asked| asked == counted).is_some());
        // Before anything is shown, or it would stand where it belongs at once.
        self.root.go_on(movements);
        if let Some(owner) = self.open_hint_owner() {
            self.root.set_hint(Some(owner));
        }
        let others = self.arrange(text);
        // The numbers are new, so the focus looks for the same control. So does what is under
        // the mouse, until `settle` knows better, or its preview would start anew.
        let before = self.focused;
        self.focused = focus.and_then(|identity| self.root.find_identity(identity));
        if let Some(owner) = left_menu {
            self.keep_focus_near_menu(owner);
        }
        self.drop_unseen_focus(&others);
        self.interaction.hovered = hovered.and_then(|identity| self.root.find_identity(identity));
        self.show_picture();
        // So does a press, or a drag would end when something appears before
        // it. `settle` checks an element without a key by its place.
        let mut is_lost = false;
        if let Some(id) = pressed.and_then(|identity| self.root.find_identity(identity)) {
            self.interaction.pressed = Some(id);
            self.interaction.drag = self.interaction.drag.map(|(_, fraction)| (id, fraction));
            self.interaction.area = self.interaction.area.map(|(_, area)| (id, area));
        } else {
            // In a menu another item may have the place and the number of the one that went.
            is_lost = was_in_menu || self.is_pressing_in_menu();
        }
        // Typed digits move with their field, which has the focus.
        self.interaction.draft = self
            .interaction
            .draft
            .filter(|&(id, _)| Some(id) == before)
            .and_then(|(_, draft)| Some((self.focused?, draft)));
        if is_lost {
            self.cancel_press(text);
        }
        self.settle(text);
    }

    /// Returns whether the mouse button went down on something in the open menu.
    fn is_pressing_in_menu(&self) -> bool {
        let pressed = self.interaction.pressed;
        pressed.is_some_and(|id| self.root.menu_owner_of(id).is_some())
    }

    /// Finds the focus, which was in the menu of `owner`, a place if it has none that can be
    /// clicked: in the open menu, or else on the owner.
    fn keep_focus_near_menu(&mut self, owner: Option<Identity>) {
        let clickable = self.root.clickable_ids();
        if self.focused.is_none_or(|id| !clickable.contains(&id)) {
            let first = self.root.open_menu().and_then(Element::first_in_menu);
            self.focused = first.or_else(|| self.root.find_identity(owner?));
        }
    }

    /// Returns the element whose popup opens when the mouse has rested on it for
    /// [`HINT_DELAY`]: call [`Program::open_hint`] then. `None` while there is
    /// none, and no timer is needed.
    pub fn awaited_hint(&self) -> Option<Identity> {
        let awaited = self.hint.filter(|hint| hint.state == HintState::Awaited);
        awaited.map(|hint| hint.owner)
    }

    /// Opens the popup of the element that the mouse rests on. The window must be
    /// painted again.
    pub fn open_hint(&mut self, text: &mut dyn TextMeasure) {
        if let Some(hint) = &mut self.hint
            && hint.state == HintState::Awaited
        {
            hint.state = HintState::Open;
            self.root.set_hint(self.open_hint_owner());
            self.place(text);
        }
    }

    /// Returns the element whose popup is open for the mouse.
    fn open_hint_owner(&self) -> Option<Identity> {
        let open = self.hint.filter(|hint| hint.state == HintState::Open);
        open.map(|hint| hint.owner)
    }

    /// Closes the popup that is open for the mouse, until the mouse comes back;
    /// returns whether there was one.
    fn end_hint(&mut self) -> bool {
        self.root.set_hint(None);
        let hint = self.hint.as_mut();
        let before = hint.map(|hint| std::mem::replace(&mut hint.state, HintState::Over));
        before == Some(HintState::Open)
    }

    /// Says whether Windows shows animations (the default). Without them nothing
    /// calls [`Program::advance`], so a clicked part must not go down and no replay may
    /// begin. A key that the user holds is still down, but comes up as soon as it is let
    /// go.
    pub fn set_animations(&mut self, are_shown: bool) {
        self.shows_animations = are_shown;
        if !are_shown {
            self.held.end_taps();
            self.end_click();
            self.end_replay();
            self.show_picture();
        }
    }

    /// Returns when the next picture of something that moves is due, from the
    /// last one; `None` while nothing in view moves, and no timer is needed.
    pub const fn next_picture(&self) -> Option<Duration> {
        self.next_picture
    }

    /// Sets what counts as a double click. A quick second click at the same place does
    /// nothing when another element is there than for the first one: the page changed
    /// under the mouse. On the same element it is a click like every other.
    pub const fn set_double_click(&mut self, double_click: DoubleClick) {
        self.double_click = double_click;
    }

    /// Says how long the window has been there, before the press of a mouse button: while
    /// nothing moves, no time comes from [`Program::advance`].
    pub const fn catch_up(&mut self, now: Duration) {
        self.still = now.saturating_sub(self.time);
    }

    /// Returns the time by which presses are compared. It goes on also while nothing moves.
    const fn clock(&self) -> Duration {
        self.time.saturating_add(self.still)
    }

    /// Moves on what moves, `by` the time since the last picture. The window
    /// must be painted again.
    pub fn advance(&mut self, by: Duration) {
        self.time = self.time.saturating_add(by);
        self.show_picture();
    }

    /// Brings what moves to the current time.
    fn show_picture(&mut self) {
        let click = self.show_click();
        let replay = self.show_replay();
        let held = self.show_held_keys();
        if !self.shows_animations {
            self.root.stop_moving();
        }
        self.pointed = self.pointed_now();
        self.root.show_pointed(self.pointed);
        // Last, because the others can make something move.
        let moving = self.root.advance(self.time, self.view());
        let next = moving.into_iter().chain(click).chain(replay).chain(held);
        self.next_picture = next.min();
    }

    /// Returns the elements that the user points at.
    fn pointed_now(&self) -> Pointed {
        if self.shows_animations {
            [self.interaction.hovered, self.shown_focus()]
        } else {
            Pointed::default()
        }
    }

    /// Tells the page when the user points at something else than before.
    fn follow_pointed(&mut self) {
        if self.pointed_now() != self.pointed {
            self.show_picture();
        }
    }

    /// Brings what moves on its own to its end, but for what never ends; returns whether
    /// anything did.
    fn stop_moving(&mut self) -> bool {
        let has_moved = self.root.stop_moving();
        if has_moved {
            self.show_picture();
        }
        has_moved
    }

    /// Returns the part of the page that the window shows.
    fn view(&self) -> Rect {
        Rect::from_origin_size(Point::default(), self.viewport)
    }

    /// Draws the keys that the user holds as down. Returns when the next one comes up on
    /// its own, after a short tap.
    fn show_held_keys(&mut self) -> Option<Duration> {
        let (root, view) = (&self.root, self.view());
        let next = self
            .held
            .move_on(self.time, |key| root.has_key_in(view, key));
        self.root.show_held_keys(&self.held.keys());
        next
    }

    /// Takes `change` of the keys that the user holds; returns whether a drawing in view
    /// has the key, so that the window must be painted again.
    fn change_held_keys(&mut self, change: HeldKey) -> bool {
        let root = &self.root;
        self.counted.apply(change, |key| {
            let asked = root.asked_keys(|asked| asked.has(key));
            asked.map(|(asked, _)| *asked)
        });
        let before = self.held.clone();
        self.held.apply(change, self.time);
        if !self.shows_animations {
            self.held.end_taps();
        }
        if self.held == before {
            return false;
        }
        if let HeldKey::Down(key) = change
            && self.shows_key(key)
        {
            // The drawing shows what the user does from now on.
            self.end_replay();
        }
        self.show_picture();
        if change == HeldKey::AllLost {
            // The window may not be in use any more, and then no timer runs.
            self.stop_moving();
        }
        let mut changed = before.changed_in(&self.held);
        changed.any(|key| self.shows_key(key))
    }

    /// Tells whether a drawing in view shows `key` as down.
    pub fn is_key_down(&self, key: ScanCode) -> bool {
        self.held.has(key) && self.shows_key(key)
    }

    /// Tells whether a drawing in view has `key`.
    pub fn shows_key(&self, key: ScanCode) -> bool {
        self.root.has_key_in(self.view(), key)
    }

    /// Begins the replay that the page asks for, if it is a new one, and shows how far
    /// it is. It ends with its time, when the page does not ask for it any more or when the
    /// user presses a key that a drawing in view has.
    /// Returns when its next picture is due.
    fn show_replay(&mut self) -> Option<Duration> {
        let asked = self.root.asked_replay();
        self.replay = self
            .replay
            .filter(|running| asked.is_some_and(|asked| asked.number == running.replay.number));
        if let Some(replay) = asked.filter(|asked| self.last_replay != Some(asked.number)) {
            self.last_replay = Some(replay.number);
            self.replay = self.shows_animations.then_some(RunningReplay {
                replay,
                start: self.time,
            });
        }
        let running = self.replay?;
        let over = self.time.saturating_sub(running.start);
        let left = running.replay.length.saturating_sub(over);
        if left.is_zero() {
            self.replay = None;
            self.root.show_replay(None);
            return None;
        }
        let at = over.as_secs_f32() / running.replay.length.as_secs_f32();
        self.root.show_replay(Some(at));
        Some(left.min(SMOOTH_PICTURE))
    }

    /// Ends the replay that runs; returns whether there was one.
    fn end_replay(&mut self) -> bool {
        if self.replay.take().is_none() {
            return false;
        }
        self.root.show_replay(None);
        self.show_picture();
        true
    }

    /// Draws the part of the last click as down until [`CLICK_TIME`] is over or its
    /// drawing is gone, e.g. with its page. Returns how long it stays down.
    fn show_click(&mut self) -> Option<Duration> {
        let click = self.click?;
        let left = CLICK_TIME.saturating_sub(self.time.saturating_sub(click.start));
        let drawing = self.find_aimed(&click.aim);
        if let Some(id) = drawing {
            let part = (!left.is_zero()).then_some(click.part);
            self.root.set_clicked_part(id, part);
        }
        let stays = drawing.is_some() && !left.is_zero();
        if !stays {
            self.click = None;
        }
        stays.then_some(left)
    }

    /// Notes that `pick` on element `id` took a part of a drawing, which goes down.
    fn start_click(&mut self, id: WidgetId, pick: Pick) {
        let part = self.root.clicked_part(id, pick);
        let Some((part, element)) = part.zip(self.root.find(id)) else {
            return;
        };
        if !self.shows_animations {
            return;
        }
        let aim = Aim {
            id,
            identity: self.root.identity(id),
            rect: element.rect(),
        };
        self.end_click();
        self.click = Some(Click {
            aim,
            part,
            start: self.time,
        });
        self.show_picture();
    }

    /// Lets the part that is down come back; returns whether there was one.
    fn end_click(&mut self) -> bool {
        let Some(click) = self.click.take() else {
            return false;
        };
        if let Some(id) = self.find_aimed(&click.aim) {
            self.root.set_clicked_part(id, None);
        }
        self.show_picture();
        true
    }

    /// Paints the whole window: background, tree and focus ring.
    pub fn paint(&self, canvas: &mut dyn Canvas) {
        let viewport = Rect::from_origin_size(Point::default(), self.viewport);
        let interaction = Interaction {
            focused: self.shown_focus(),
            ..self.interaction
        };
        let active = self.held_bar.map(|bar| bar.region).or(self.hovered_bar);
        paint_page(
            &self.root,
            viewport,
            canvas,
            &self.theme,
            &interaction,
            active,
        );
        let focused = self.shown_focus().and_then(|id| self.root.find(id));
        let is_in_menu = focused.is_some_and(|element| !self.root.has_inside(element.id()));
        if !is_in_menu {
            self.paint_focus(canvas);
        }
        self.root.paint_popup(canvas, &self.theme, &interaction);
        if let Some(element) = focused.filter(|_| is_in_menu) {
            element.paint_focus(canvas, &self.theme);
        }
    }

    /// Shows the frame of the focus from now on, as the user presses keys; returns
    /// whether it was hidden. A key pressed during a drag is not for the focused
    /// element.
    fn show_ring(&mut self) -> bool {
        self.dragged().is_none() && mem::take(&mut self.is_ring_hidden) && self.focused.is_some()
    }

    /// Returns the focused element if the user shall see that it has the focus.
    fn shown_focus(&self) -> Option<WidgetId> {
        self.focused.filter(|_| !self.is_ring_hidden)
    }

    /// Paints the ring around the focused element of the page, unless the element is
    /// scrolled out of its region.
    fn paint_focus(&self, canvas: &mut dyn Canvas) {
        let focused = self.shown_focus();
        let Some((id, element)) = focused.and_then(|id| Some((id, self.root.find(id)?))) else {
            return;
        };
        let regions = self.root.regions();
        let mut regions = regions.into_iter();
        let region = regions.find(|region| region.has_inside(id));
        let view = region.and_then(Element::scroll_view);
        if view.is_some_and(|view| element.rect().intersection(view).is_none()) {
            return;
        }
        if let Some(view) = view {
            // The ring lies around the element, so it needs its own width
            // (the gap and the line) around the region too.
            let reach = ring_reach(&self.theme);
            let mut around = view.inset(-reach, -reach);
            // The tabs stand right above the panel of a workbench.
            if region.is_some_and(Element::is_on_surface) {
                around.y += reach;
                around.height -= reach;
            }
            canvas.push_clip(around);
        }
        element.paint_focus(canvas, &self.theme);
        if view.is_some() {
            canvas.pop_clip();
        }
    }

    /// Returns whether `point` is on the open popup or on the element it
    /// belongs to, whose click closes it.
    fn is_on_popup(&self, point: Point) -> bool {
        let on_popup = |popup: &Element<Msg>| popup.rect().contains(point);
        self.root.open_popup().is_some_and(on_popup)
            || self.root.popup_owner().is_some_and(on_popup)
    }

    /// Closes the open popup; returns whether there was one.
    ///
    /// # Panics
    ///
    /// In a debug build, if the message of its element leaves it open.
    fn close_popup(&mut self, text: &mut dyn TextMeasure) -> bool {
        let Some(id) = self.root.popup_owner().map(Element::id) else {
            return false;
        };
        let identity = self.root.identity(id);
        self.click(id, text);
        let owner = self.root.popup_owner().map(Element::id);
        let is_open = owner.is_some_and(|owner| self.root.identity(owner) == identity);
        debug_assert!(
            identity.is_none() || !is_open,
            "the message of an element leaves its popup open"
        );
        true
    }

    fn click(&mut self, id: WidgetId, text: &mut dyn TextMeasure) {
        if let Some(msg) = self.root.message(id).cloned() {
            self.dispatch(msg, text);
        }
        // The click has the last word on popups, also on one that opens or lay
        // over the element that the mouse is on now.
        self.end_hint();
    }

    /// Clicks the focused element `id`. If it goes with the click, it may leave the focus to
    /// a control near it ([`Element::leaves_focus_near`]).
    fn click_with_key(&mut self, id: WidgetId, text: &mut dyn TextMeasure) {
        let element = self.root.find(id);
        if !element.is_some_and(Element::does_leave_focus_near) {
            let place = self.content_rect(id);
            let had_menu = self.root.popup_owner().is_some_and(Element::has_menu);
            self.click(id, text);
            if !had_menu && self.root.popup_owner().is_some_and(Element::has_menu) {
                self.enter_menu(text);
                return;
            }
            // What was clicked may stand elsewhere now, below more or fewer things.
            let now = self.focused.and_then(|id| self.content_rect(id));
            if now.is_some() && now != place {
                self.reveal_focus(text);
            }
            return;
        }
        let mut ids = self.root.clickable_ids();
        ids.retain(|&other| other == id || self.root.is_tab_stop(other));
        let at = ids.iter().position(|&other| other == id).unwrap_or(0);
        let (before, after) = ids.split_at(at);
        let mut nearest: Vec<_> = before.iter().rev().collect();
        let next = if self
            .root
            .find(id)
            .is_some_and(Element::does_leave_focus_next)
        {
            0
        } else {
            nearest.len()
        };
        nearest.splice(next..next, after.iter().skip(1));
        let nearest = nearest.into_iter().filter_map(|&id| self.root.identity(id));
        let nearest: Vec<Identity> = nearest.collect();
        self.click(id, text);
        if self.focused.is_none() {
            let clickable = self.root.clickable_ids();
            self.focused = nearest
                .into_iter()
                .filter_map(|identity| self.root.find_identity(identity))
                .find(|id| clickable.contains(id));
            self.is_focus_passed_on = self.focused.is_some();
            self.reveal_focus(text);
        }
    }

    /// Gives the focus to the menu that a key just opened.
    fn enter_menu(&mut self, text: &mut dyn TextMeasure) {
        // The button may be scrolled out of view, and the menu lies beside it.
        self.focused = self.root.popup_owner().map(Element::id);
        self.reveal_focus(text);
        let first = self.root.open_menu().and_then(Element::first_in_menu);
        self.focused = first.or(self.focused);
    }

    /// Returns where element `id` is in the content, ignoring scrolling.
    fn content_rect(&self, id: WidgetId) -> Option<Rect> {
        let rect = self.root.find(id)?.rect();
        let offset = self
            .region_of(id)
            .map_or(0.0, |region| self.scroll_of(region));
        Some(Rect::new(rect.x, rect.y + offset, rect.width, rect.height))
    }

    /// Drops the mouse press and any drag, sending nothing.
    fn forget_press(&mut self) {
        self.interaction.pressed = None;
        self.interaction.drag = None;
        self.interaction.area = None;
        self.pressed_at = None;
        self.moved = None;
        self.seen_picker = None;
        self.held_bar = None;
    }

    /// Ends the press without a release: a drag that previews tells the app.
    fn cancel_press(&mut self, text: &mut dyn TextMeasure) {
        self.forget_press();
        if let Some(start) = self.drag_start.take() {
            self.dispatch(start.cancelled, text);
        }
    }

    /// Ends a drag with previews at its release: one message, the change from
    /// where it started or, when there is none, `cancelled`.
    fn release_previewed(&mut self, start: &DragStart<Msg>, text: &mut dyn TextMeasure) {
        let area = self.interaction.area.take();
        let drag = self.interaction.drag.take();
        let change = match area {
            Some((_, area)) => start.pick(Pick::Area(area)),
            None => drag.and_then(|(_, fraction)| start.adjustment(Adjust::To(fraction))),
        };
        self.dispatch(change.unwrap_or_else(|| start.cancelled.clone()), text);
    }

    /// Returns the element being dragged along, or across which a frame is
    /// being drawn.
    fn dragged(&self) -> Option<WidgetId> {
        let area = self.interaction.area.map(|(id, _)| id);
        area.or_else(|| self.interaction.drag.map(|(id, _)| id))
    }

    /// Tells the app where the drag is; returns whether there was a message.
    fn preview(&mut self, text: &mut dyn TextMeasure) -> bool {
        let along = |(id, fraction)| (id, Drag::Along(fraction));
        let at = |(id, area): (WidgetId, Area)| (id, Drag::At(area));
        let msg = (self.interaction.area.map(at))
            .or_else(|| self.interaction.drag.map(along))
            .and_then(|(id, drag)| self.root.drag_preview(id, drag));
        let has_msg = msg.is_some();
        if let Some(msg) = msg {
            self.dispatch(msg, text);
        }
        has_msg
    }

    /// Returns whether the mouse button holds something.
    fn is_pressing(&self) -> bool {
        self.interaction.pressed.is_some() || self.held_bar.is_some()
    }

    fn bars(&self) -> Vec<ScrollBar> {
        let viewport = Rect::from_origin_size(Point::default(), self.viewport);
        self.root.scroll_bars(viewport)
    }

    /// Returns the number of the region whose scroll bar is at `point`, unless a
    /// popup covers it.
    fn bar_at(&self, point: Point) -> Option<usize> {
        if self.root.is_under_popup(point) {
            return None;
        }
        let mut bars = self.bars().into_iter();
        bars.position(|bar| bar.contains(point, &self.theme))
    }

    /// Holds the thumb of region `region` at `point`, or scrolls by a page
    /// towards `point` beside it. The keyboard focus stays where it is.
    fn press_bar(&mut self, region: usize, point: Point, text: &mut dyn TextMeasure) {
        self.close_popup(text);
        let Some(bar) = self.bars().get(region).copied() else {
            return;
        };
        let thumb = bar.thumb(&self.theme);
        if point.y < thumb.y {
            self.scroll_to(region, bar.offset - bar.page(&self.theme), text);
        } else if point.y >= thumb.bottom() {
            self.scroll_to(region, bar.offset + bar.page(&self.theme), text);
        } else {
            self.held_bar = Some(self.grip(region, point));
        }
        self.update_hover();
    }

    /// Returns the scroll bar of `region` held at `point`.
    fn grip(&self, region: usize, point: Point) -> HeldBar {
        let bars = self.bars();
        let top = bars.get(region).map(|bar| bar.thumb(&self.theme).y);
        HeldBar {
            region,
            grip: point.y - top.unwrap_or(point.y),
        }
    }

    /// Holds the thumb where the mouse is on it now, after something else than
    /// the mouse moved it.
    fn hold_bar_again(&mut self) {
        if let Some((held, point)) = self.held_bar.zip(self.pointer) {
            self.held_bar = Some(self.grip(held.region, point));
        }
    }

    /// Scrolls so that the mouse at `point` still holds the thumb at one place;
    /// returns whether that moved anything.
    fn drag_bar(&mut self, held: HeldBar, point: Point, text: &mut dyn TextMeasure) -> bool {
        let bars = self.bars();
        let Some(bar) = bars.get(held.region) else {
            return false;
        };
        let offset = bar.offset_at(point.y - held.grip, &self.theme);
        let has_moved = (offset - bar.offset).abs() > SCROLL_NOISE;
        if has_moved {
            self.scroll_to(held.region, offset, text);
        }
        has_moved
    }

    fn adjust(&mut self, id: WidgetId, adjust: Adjust, text: &mut dyn TextMeasure) {
        if let Some(msg) = self.root.adjustment(id, adjust) {
            self.dispatch(msg, text);
        }
    }

    /// Sends the message for `pick`; returns whether there was one.
    fn pick(&mut self, id: WidgetId, pick: Pick, text: &mut dyn TextMeasure) -> bool {
        self.pick_with(self.root.picker(id), id, pick, text)
    }

    /// Picks on element `id` with `picker`, which may be older than the tree; returns
    /// whether there was a message.
    fn pick_with(
        &mut self,
        picker: Option<Picker<Msg>>,
        id: WidgetId,
        pick: Pick,
        text: &mut dyn TextMeasure,
    ) -> bool {
        // Before the message: the new view gets the click too.
        self.start_click(id, pick);
        let msg = picker.and_then(|picker| picker(pick));
        let has_msg = msg.is_some();
        if let Some(msg) = msg {
            self.dispatch(msg, text);
        }
        has_msg
    }

    /// Handles a key on the focused map `id`; `None` for a key that means the
    /// same as everywhere. The event that the key went down came before this one.
    fn handle_map_key(
        &mut self,
        id: WidgetId,
        key: Key,
        text: &mut dyn TextMeasure,
    ) -> Option<bool> {
        let map = self.root.find(id);
        let pressed = self.held.last();
        let is_ignored = pressed.is_some_and(|key| map.is_some_and(|map| map.does_ignore(key)));
        let pick = match key {
            Key::Tab | Key::BackTab => return None,
            _ if is_ignored => return Some(false),
            Key::Left => Pick::Move(-1, 0),
            Key::Right => Pick::Move(1, 0),
            Key::Up => Pick::Move(0, -1),
            Key::Down => Pick::Move(0, 1),
            Key::Activate | Key::Space => Pick::Toggle,
            Key::Escape => return self.pick(id, Pick::Clear, text).then_some(true),
            Key::PageDown | Key::PageUp | Key::Home | Key::End | Key::Backspace => return None,
        };
        self.pick(id, pick, text);
        Some(true)
    }

    /// Moves the dragged element's position, or the corner of the frame being
    /// drawn, to `point`; returns whether there is a drag to repaint.
    fn drag_to(&mut self, point: Point) -> bool {
        let point = self.place_of(point);
        if let Some((id, area)) = self.interaction.area {
            if let Some(now) = self.root.click_in(id, point, &self.theme) {
                let from = area.from;
                self.interaction.area = Some((id, Area { from, ..now }));
            }
            // No frame is drawn there.
            return !self.root.points_only_at_parts(id);
        }
        let Some((id, _)) = self.interaction.drag else {
            return false;
        };
        if let Some(fraction) = self.root.track_fraction(id, point, &self.theme) {
            self.interaction.drag = Some((id, fraction));
        }
        true
    }

    /// Zooms the element under the mouse, or scrolls if it cannot be zoomed. The mouse
    /// button keeps both away: what it holds would get another place.
    fn zoom_or_scroll(&mut self, notches: f32, text: &mut dyn TextMeasure) -> bool {
        if self.is_pressing() {
            return false;
        }
        let place = self.pointer.and_then(|point| {
            let id = self.root.hit_test(point)?;
            let at = self.root.track_fraction(id, point, &self.theme)?;
            self.root.is_zoomable(id).then_some((id, at))
        });
        match place {
            Some((id, at)) => self.zoom(id, Zoom { notches, at }, text),
            None => self.handle(InputEvent::Wheel { notches }, text),
        }
    }

    /// Zooms the middle of the focused element if `character` is plus or minus, on
    /// the key with or without Shift.
    fn zoom_by_character(&mut self, character: char, text: &mut dyn TextMeasure) -> bool {
        let notches = match character {
            '+' | '=' => 1.0,
            '-' | '_' => -1.0,
            _ => return false,
        };
        let Some(id) = self.focused.filter(|_| !self.is_pressing()) else {
            return false;
        };
        self.zoom(id, Zoom { notches, at: 0.5 }, text)
    }

    /// Sends the message for `zoom`; returns whether there was one.
    fn zoom(&mut self, id: WidgetId, zoom: Zoom, text: &mut dyn TextMeasure) -> bool {
        let msg = self.root.zoom(id, zoom);
        let has_msg = msg.is_some();
        if let Some(msg) = msg {
            self.dispatch(msg, text);
        }
        has_msg
    }

    /// Returns the focused element if it takes typed digits.
    fn focused_field(&self) -> Option<WidgetId> {
        self.focused.filter(|&id| self.root.is_editable(id))
    }

    /// Returns the focused element if it takes a typed text.
    fn focused_text_field(&self) -> Option<WidgetId> {
        self.focused
            .filter(|&id| self.root.text_field_around(id) == Some(id))
    }

    /// Does what `key` does in the text field `id`; returns whether something changed.
    fn handle_text_key(&mut self, id: WidgetId, key: Key, text: &mut dyn TextMeasure) -> bool {
        match key {
            Key::Tab | Key::BackTab => self.move_focus(key == Key::BackTab, text),
            Key::Backspace => self.dispatch_some(self.root.typing(id, Typing::Backspace), text),
            Key::Escape => {
                if !self.dispatch_some(self.root.typing(id, Typing::Clear), text) {
                    self.focused = None;
                }
                true
            }
            // The space comes as a character too, and letters only go to the end.
            Key::Space
            | Key::Activate
            | Key::Left
            | Key::Right
            | Key::Down
            | Key::Up
            | Key::PageDown
            | Key::PageUp
            | Key::Home
            | Key::End => false,
        }
    }

    /// Adds a typed character to the focused field; returns whether it changed.
    fn type_character(&mut self, character: char, text: &mut dyn TextMeasure) -> bool {
        // Tab may have gone to a field during a drag, which has the keyboard.
        if self.dragged().is_some() {
            return false;
        }
        if let Some(id) = self.focused_text_field() {
            let typed = self.root.typing(id, Typing::Character(character));
            return self.dispatch_some(typed, text);
        }
        let Some(id) = self.focused_field() else {
            return false;
        };
        let Some(mut draft) = self.draft_of(id, false) else {
            return false;
        };
        let typed = draft.push(character);
        if typed {
            self.set_draft(id, draft);
        }
        typed
    }

    /// Returns the digits typed into `id` so far; when it is not being typed
    /// into, a new draft: empty, or holding the value it shows
    /// (`with_value`).
    fn draft_of(&self, id: WidgetId, with_value: bool) -> Option<Draft> {
        self.interaction
            .draft
            .filter(|(edited, _)| *edited == id)
            .map(|(_, draft)| draft)
            .or_else(|| self.root.draft(id, with_value))
    }

    /// Keeps the digits typed into field `id`.
    fn set_draft(&mut self, id: WidgetId, draft: Draft) {
        self.interaction.draft = Some((id, draft));
    }

    /// Drops the typed digits without sending them.
    fn drop_draft(&mut self) -> bool {
        self.interaction.draft.take().is_some()
    }

    /// Sends the number typed into a field, if any, and ends the typing. A
    /// draft without digits is dropped: nothing is sent.
    fn commit_draft(&mut self, text: &mut dyn TextMeasure) {
        let draft = self.interaction.draft;
        self.drop_draft();
        if let Some((id, draft)) = draft
            && let Some(value) = draft.value()
            && let Some(msg) = self.root.edit(id, Edit::Commit(value))
        {
            self.dispatch(msg, text);
        }
    }

    /// Handles a key on the focused field `id`.
    fn handle_field_key(&mut self, id: WidgetId, key: Key, text: &mut dyn TextMeasure) -> bool {
        let step = match key {
            // Nothing to step, and the typed digits stay.
            Key::Up | Key::Down if !self.root.takes_steps(id) => return false,
            Key::Up => 1,
            Key::Down => -1,
            Key::Backspace => {
                // Backspace on the shown value removes its last digit.
                let Some(mut draft) = self.draft_of(id, true) else {
                    return false;
                };
                draft.pop();
                self.set_draft(id, draft);
                return true;
            }
            // Space is not a digit; it does not commit either.
            Key::Space => return false,
            Key::Activate => {
                self.commit_draft(text);
                return true;
            }
            Key::Escape => {
                if !self.drop_draft() {
                    self.focused = None;
                }
                return true;
            }
            Key::Tab | Key::BackTab => {
                self.commit_draft(text);
                return self.move_focus(key == Key::BackTab, text);
            }
            Key::Left | Key::Right | Key::PageDown | Key::PageUp | Key::Home | Key::End => {
                return false;
            }
        };
        // An arrow steps from the value shown, not from typed digits.
        self.drop_draft();
        if let Some(msg) = self.root.edit(id, Edit::Step(step)) {
            self.dispatch(msg, text);
        }
        true
    }

    fn move_focus(&mut self, backwards: bool, text: &mut dyn TextMeasure) -> bool {
        let mut ids = self.root.clickable_ids();
        ids.retain(|&id| self.focused == Some(id) || self.root.is_tab_stop(id));
        self.focused = next_focus(&ids, self.focused, backwards);
        self.reveal_focus(text);
        true
    }

    /// Moves the focus with the right arrow key to the control inside the focused
    /// one, and back with the left one; returns whether there is one.
    fn move_focus_inside(&mut self, key: Key, text: &mut dyn TextMeasure) -> bool {
        let next = |program: &Self| match key {
            Key::Right => program.root.control_inside(program.focused?),
            Key::Left => program.root.control_around(program.focused?),
            _ => None,
        };
        if next(self).is_none() {
            return false;
        }
        // The new view has new numbers.
        self.close_popup(text);
        self.focused = next(self).or(self.focused);
        self.reveal_focus(text);
        true
    }

    /// Returns whether only the first press of `key` counts: for the focused element, whose
    /// value it changes, or everywhere. A part is never picked and dropped again by a held key,
    /// and one that is held since before a menu or a question came answers nothing there.
    /// Escape goes one step back for each press, so one that closed a popup does not leave the
    /// page too.
    fn ignores_repeat(&self, key: Key) -> bool {
        if key == Key::Escape {
            return true;
        }
        let focused = self.focused.and_then(|id| self.root.find(id));
        let is_click = matches!(key, Key::Activate | Key::Space);
        if self.root.open_menu().is_some() || is_click && self.is_focus_passed_on {
            return is_click;
        }
        let changes_value = key.adjust().is_some() || is_click;
        focused.is_some_and(|element| {
            changes_value && element.is_once_per_press() || is_click && element.has_parts()
        })
    }

    /// Handles a key while a menu is open ([`Element::popup_takes_input`]), which has all of
    /// them; returns whether something changed. `None` without a menu, and for a click on its
    /// button, which closes it as everywhere.
    fn handle_menu_key(&mut self, key: Key, text: &mut dyn TextMeasure) -> Option<bool> {
        let menu = self.root.open_menu()?;
        let owner = self.root.popup_owner();
        let is_question = owner.is_some_and(Element::has_question);
        let owner = owner.map(Element::id);
        let ids = menu.clickable_ids();
        let current = self.focused.filter(|id| ids.contains(id));
        // The answers to a question stand side by side.
        let key = match key {
            Key::Left if is_question => Key::Up,
            Key::Right if is_question => Key::Down,
            _ => key,
        };
        let next = match key {
            Key::Escape => {
                self.close_popup(text);
                return Some(true);
            }
            Key::Tab | Key::BackTab => {
                self.focused = owner;
                self.close_popup(text);
                return Some(self.move_focus(key == Key::BackTab, text));
            }
            Key::Activate | Key::Space if current.is_none() && self.focused == owner => {
                return None;
            }
            // Opened by the mouse, nothing has the focus and nothing is clicked.
            Key::Activate | Key::Space => {
                if let Some(id) = current {
                    self.click_with_key(id, text);
                }
                return Some(current.is_some());
            }
            Key::Up | Key::Down if current.is_none() => menu.first_in_menu(),
            Key::Up | Key::Down => next_focus(&ids, current, key == Key::Up),
            Key::Home => ids.first().copied(),
            Key::End => ids.last().copied(),
            Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Backspace => {
                return Some(false);
            }
        };
        self.focused = next.or(self.focused);
        Some(true)
    }

    fn handle_key(&mut self, key: Key, text: &mut dyn TextMeasure) -> bool {
        // A drag has the keyboard: Escape ends it and does nothing else, and
        // no key changes a value beside it.
        if self.dragged().is_some() {
            if key == Key::Escape {
                self.cancel_press(text);
                return true;
            }
            let is_click = matches!(key, Key::Activate | Key::Space);
            if key.adjust().is_some() || is_click || key == Key::Backspace {
                return false;
            }
        }
        if let Some(is_changed) = self.handle_menu_key(key, text) {
            return is_changed;
        }
        if matches!(key, Key::Escape | Key::Tab | Key::BackTab) {
            let had_popup = self.close_popup(text) | self.end_hint();
            if had_popup && key == Key::Escape {
                return true;
            }
        }
        if let Some(id) = self.focused_field() {
            return self.handle_field_key(id, key, text);
        }
        if let Some(id) = self.focused_text_field() {
            return self.handle_text_key(id, key, text);
        }
        if let Some(id) = self.focused.filter(|&id| self.root.is_pickable(id))
            && let Some(handled) = self.handle_map_key(id, key, text)
        {
            return handled;
        }
        if self.move_focus_inside(key, text) {
            return true;
        }
        if let Some(adjust) = key.adjust() {
            let Some(id) = self.focused else {
                return false;
            };
            self.adjust(id, adjust, text);
            return true;
        }
        match key {
            Key::Tab | Key::BackTab => self.move_focus(key == Key::BackTab, text),
            Key::Activate | Key::Space => {
                if let Some(id) = self.focused {
                    self.click_with_key(id, text);
                }
                self.focused.is_some()
            }
            Key::Escape => {
                let unfocused = self.focused.take().is_some();
                match self.root.escape_message().cloned() {
                    Some(msg) => {
                        self.dispatch(msg, text);
                        true
                    }
                    None => unfocused,
                }
            }
            // Backspace only edits a field (handled above). The
            // others are unreachable: `Key::adjust` took them above. Listed
            // so a new key must be handled here or there.
            Key::Backspace
            | Key::Left
            | Key::Right
            | Key::Down
            | Key::Up
            | Key::PageDown
            | Key::PageUp
            | Key::Home
            | Key::End => false,
        }
    }

    /// Scrolls so that the focused element is fully visible.
    fn reveal_focus(&mut self, text: &mut dyn TextMeasure) {
        if let Some(id) = self.focused {
            self.reveal(id, text);
        }
    }

    /// Scrolls so that element `id` is fully visible.
    fn reveal(&mut self, id: WidgetId, text: &mut dyn TextMeasure) {
        let region = self.region_of(id);
        let rect = self.root.find(id).map(Element::rect);
        let Some((region, rect)) = region.zip(rect) else {
            return;
        };
        let margin = self.theme.spacing.l;
        let view = self.view_of(region);
        let scroll = self.scroll_of(region);
        if rect.y < view.y + margin {
            self.scroll_to(region, scroll + rect.y - view.y - margin, text);
        } else if rect.bottom() > view.bottom() - margin {
            let scroll = scroll + rect.bottom() - view.bottom() + margin;
            self.scroll_to(region, scroll, text);
        }
        self.hold_bar_again();
    }

    /// Returns the number of the scrolling region that element `id` moves
    /// with, if any: its place in [`Program::scrolls`]. What is in a menu moves with none.
    fn region_of(&self, id: WidgetId) -> Option<usize> {
        if self.root.menu_owner_of(id).is_some() {
            return None;
        }
        let regions = self.root.regions();
        if regions.is_empty() {
            return Some(0);
        }
        regions.iter().position(|region| region.has_inside(id))
    }

    /// Returns the number of the scrolling region under the mouse, if any.
    fn region_under_pointer(&self) -> Option<usize> {
        let regions = self.root.regions();
        if regions.is_empty() {
            return Some(0);
        }
        let point = self.pointer?;
        // The margin with the scroll bar belongs to the region too, and so does the page around it
        // (`Element::under_head`, `Element::workbench`).
        regions.iter().position(|region| {
            let area = region.wheel_area();
            area.is_some_and(|area| area.contains(point))
        })
    }

    /// Returns the part of the window that shows region `region`; the whole
    /// window on a page without regions.
    fn view_of(&self, region: usize) -> Rect {
        self.root
            .regions()
            .get(region)
            .and_then(|region| region.scroll_view())
            .unwrap_or_else(|| Rect::from_origin_size(Point::default(), self.viewport))
    }

    fn scroll_of(&self, region: usize) -> f32 {
        self.scrolls.get(region).copied().unwrap_or_default()
    }

    /// Scrolls region `region` to `scroll`, as far as its content goes.
    fn scroll_to(&mut self, region: usize, scroll: f32, text: &mut dyn TextMeasure) {
        if let Some(offset) = self.scrolls.get_mut(region) {
            *offset = scroll.max(0.0);
        }
        self.relayout(text);
    }

    /// Lays the same tree out again, e.g. after scrolling.
    fn relayout(&mut self, text: &mut dyn TextMeasure) {
        self.place(text);
        self.settle(text);
    }

    /// Lays the tree out and shows what moves on it.
    fn place(&mut self, text: &mut dyn TextMeasure) {
        self.arrange(text);
        self.show_picture();
    }

    /// Lays the tree out, which gives the elements their numbers, and scrolls to the one
    /// that is kept in view when there is a cause.
    ///
    /// Returns the numbers of the regions that show something else than before.
    fn arrange(&mut self, text: &mut dyn TextMeasure) -> Vec<usize> {
        self.revision += 1;
        let others = self.forget_other_offsets();
        self.lay_out(text);
        if !others.is_empty() {
            self.hold_bar_again();
        }
        if let Some((region, scroll)) = self.scroll_to_kept()
            && let Some(offset) = self.scrolls.get_mut(region)
        {
            *offset = scroll;
            self.lay_out(text);
            self.hold_bar_again();
        }
        others
    }

    /// Forgets how far each region was scrolled that shows something else now (see
    /// [`Element::scroll_name`]) and returns their numbers.
    fn forget_other_offsets(&mut self) -> Vec<usize> {
        let names = self.root.scroll_names();
        let before = mem::replace(&mut self.scroll_names, names);
        let mut others = Vec::new();
        let names = self.scroll_names.iter().zip(&before).enumerate();
        for (offset, (region, (name, before))) in self.scrolls.iter_mut().zip(names) {
            if name != before {
                *offset = 0.0;
                others.push(region);
            }
        }
        others
    }

    /// Drops the focus of an element that is out of view in one of `regions`, which show
    /// something else now: Enter must not act on what the user does not see.
    fn drop_unseen_focus(&mut self, regions: &[usize]) {
        self.focused = self.focused.filter(|&id| {
            let region = self.region_of(id).filter(|region| regions.contains(region));
            let rect = self.root.find(id).map(Element::rect);
            region.zip(rect).is_none_or(|(region, rect)| {
                let view = self.view_of(region);
                rect.intersection(view).is_some()
            })
        });
    }

    /// Returns the region with the element that is kept in view (see
    /// [`Element::kept_in_view`]) and the offset that shows it; `None` while it is in view
    /// or the user may have scrolled away from it.
    ///
    /// The fade at the end of the region covers nothing of it. With less room it is in
    /// the middle, and its top is in view in any case, so a second call moves nothing.
    fn scroll_to_kept(&mut self) -> Option<(usize, f32)> {
        if self.viewport.width <= 0.0 || self.viewport.height <= 0.0 {
            return None;
        }
        let kept = self.root.kept_element();
        let region = kept.and_then(|(id, _)| self.region_of(id));
        let height = region.map_or(0.0, |region| self.view_of(region).height);
        let now = (kept.map(|(_, identity)| identity), height);
        let before = mem::replace(&mut self.kept, now);
        if now.0 == before.0 && now.1 >= before.1 {
            return None;
        }
        let ((id, _), region) = kept.zip(region)?;
        let rect = self.root.find(id)?.rect();
        let view = self.view_of(region);
        let scroll = self.scroll_of(region);
        let free = ((view.height - rect.height) / 2.0).max(0.0);
        let margin = self.theme.spacing.xl.min(free);
        let highest = scroll + rect.y - view.y - margin;
        let lowest = scroll + rect.bottom() - view.bottom() + margin;
        let shown = scroll.max(lowest).min(highest).max(0.0);
        ((shown - scroll).abs() > SCROLL_NOISE).then_some((region, shown))
    }

    /// Lays the tree out for the viewport and scroll position.
    fn lay_out(&mut self, text: &mut dyn TextMeasure) {
        let regions = self.root.regions().len();
        self.scrolls.resize(regions.max(1), 0.0);
        if regions > 0 {
            self.layout_with_regions(text);
        } else {
            let available = Size::new(self.viewport.width, f32::INFINITY);
            let content = self.root.measure(available, text, &self.theme).height;
            let max = (content - self.viewport.height).max(0.0);
            let scroll = self.scroll_of(0).min(max);
            self.scrolls = vec![scroll];
            let height = content.max(self.viewport.height);
            let rect = Rect::new(0.0, -scroll, self.viewport.width, height);
            self.root.layout(rect, text, &self.theme);
        }
    }

    /// Drops the focus, typed digits and mouse press whose element is gone
    /// after a layout, and finds the hovered element again.
    fn settle(&mut self, text: &mut dyn TextMeasure) {
        let clickable = self.root.clickable_ids();
        let menu = self.focused.and_then(|id| self.root.menu_owner_of(id));
        if let Some(owner) = menu.map(|owner| self.root.identity(owner.id())) {
            // It is hidden while its button is out of view.
            self.keep_focus_near_menu(owner);
        }
        self.focused = self.focused.filter(|id| clickable.contains(id));
        // Typed digits stay only while their field keeps the focus.
        let kept = self
            .interaction
            .draft
            .is_some_and(|(id, _)| self.focused == Some(id) && self.root.is_editable(id));
        if !kept {
            self.drop_draft();
        }
        // Numbers are given again after a rebuild, so a press only stays
        // while its number still names an element in the same place.
        let moved = self.interaction.pressed.is_some_and(|id| {
            !clickable.contains(&id)
                || self
                    .content_rect(id)
                    .zip(self.pressed_at)
                    .is_none_or(|(now, before)| !same_place(now, before))
        });
        // Something else may have taken the place of an element that previews.
        let replaced = (self.dragged().zip(self.drag_start.as_ref()))
            .is_some_and(|(id, start)| !self.root.is_dragged_from(id, start));
        if moved || replaced {
            self.cancel_press(text);
        }
        if let Some(held) = self.held_bar {
            let bars = self.bars();
            let bar = bars.get(held.region);
            self.held_bar = bar.filter(|bar| bar.is_needed()).map(|_| held);
        }
        self.update_hover();
        self.follow_pointed();
    }

    /// Lays the tree out when it has scrolling regions: the window stays put
    /// and only the regions move.
    fn layout_with_regions(&mut self, text: &mut dyn TextMeasure) {
        let rect = Rect::from_origin_size(Point::default(), self.viewport);
        self.root.set_scrolls(&self.scrolls);
        self.root.layout(rect, text, &self.theme);
        let mut too_far = false;
        for (scroll, region) in self.scrolls.iter_mut().zip(self.root.regions()) {
            let limit = region.scroll_limit().unwrap_or(0.0);
            if *scroll > limit {
                *scroll = limit;
                too_far = true;
            }
        }
        if too_far {
            self.root.set_scrolls(&self.scrolls);
            self.root.layout(rect, text, &self.theme);
        }
    }

    /// Recomputes the hovered element and what follows the mouse; returns whether
    /// something changed.
    fn update_hover(&mut self) -> bool {
        let bar = match self.held_bar {
            Some(bar) => Some(bar.region),
            // What is dragged goes on over the bar.
            None if self.interaction.pressed.is_some() => None,
            None => self.pointer.and_then(|point| self.bar_at(point)),
        };
        let on_page = self.pointer.filter(|_| bar.is_none());
        let hovered = on_page.and_then(|point| self.root.hit_test(point));
        let is_free = self.interaction.pressed.is_none();
        let followed = on_page.filter(|&point| is_free && self.root.follows_pointer_at(point));
        // Within one part nothing changes, so moving there paints nothing.
        let part = on_page.and_then(|point| self.part_at(hovered?, point));
        let mut changed = hovered != self.interaction.hovered
            || part != self.interaction.part
            || bar != self.hovered_bar
            || followed != self.interaction.pointer;
        self.interaction.hovered = hovered;
        self.interaction.part = part;
        self.interaction.pointer = followed;
        self.hovered_bar = bar;
        changed |= self.follow_hover(on_page);
        changed
    }

    /// Returns the part of the hovered element `id` that a click at `point` takes, unless
    /// the mouse button went down on another element that takes the mouse.
    fn part_at(&self, id: WidgetId, point: Point) -> Option<(WidgetId, usize)> {
        if self
            .interaction
            .pressed
            .is_some_and(|pressed| pressed != id)
        {
            return None;
        }
        let click = Pick::Area(self.root.click_in(id, point, &self.theme)?);
        Some((id, self.root.clicked_part(id, click)?))
    }

    /// Lets the hint go with the mouse: to the element it is on now, unless the
    /// mouse button went down elsewhere. Returns whether it went: the window is painted then,
    /// also for a disabled button that looks the same, as it sets the timer of the hint after that.
    fn follow_hover(&mut self, on_page: Option<Point>) -> bool {
        let pressed = self.interaction.pressed;
        // Not the hovered element: a disabled one has its hint too.
        let owner = on_page
            .and_then(|point| self.root.hint_at(point))
            .filter(|&id| pressed.is_none_or(|pressed| pressed == id))
            .and_then(|id| self.root.identity(id));
        let has_moved = owner != self.hint.map(|hint| hint.owner);
        if has_moved {
            self.root.set_hint(None);
            self.hint = owner.map(|owner| Hint {
                owner,
                state: HintState::Awaited,
            });
        }
        has_moved
    }
}

impl<Model: fmt::Debug, Msg> fmt::Debug for Program<Model, Msg> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Program")
            .field("model", &self.model)
            .field("viewport", &self.viewport)
            .field("scrolls", &self.scrolls)
            .finish_non_exhaustive()
    }
}

/// Paints the window background, the tree `root` and its popup into
/// `viewport`. Backends use it to render a tree without a program
/// (screenshots).
pub fn paint_root<Msg>(
    root: &Element<Msg>,
    viewport: Rect,
    canvas: &mut dyn Canvas,
    theme: &Theme,
    interaction: &Interaction,
) {
    paint_page(root, viewport, canvas, theme, interaction, None);
    root.paint_popup(canvas, theme, interaction);
}

/// Paints the window background, the tree `root` and its scroll bars, without its
/// popup. The mouse is on the bar of region `active_bar`.
fn paint_page<Msg>(
    root: &Element<Msg>,
    viewport: Rect,
    canvas: &mut dyn Canvas,
    theme: &Theme,
    interaction: &Interaction,
    active_bar: Option<usize>,
) {
    canvas.fill_rect(viewport, 0.0, Fill::Solid(theme.colors.background));
    root.paint(canvas, theme, interaction);
    for (region, bar) in root.scroll_bars(viewport).iter().enumerate() {
        bar.paint(canvas, theme, active_bar == Some(region));
    }
}

/// Returns whether two rectangles are the same up to rounding.
fn same_place(a: Rect, b: Rect) -> bool {
    [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height]
        .iter()
        .all(|difference| difference.abs() < 0.5)
}

/// Returns for how long at most the page `root` takes every key, if it does.
fn longest_raw_keys<Msg>(root: &Element<Msg>) -> Option<Duration> {
    root.raw_keys().map(|keys| keys.longest)
}

/// Tells whether `event` is what a key does while the page does not take it as
/// [`InputEvent::RawKey`].
const fn is_from_key(event: InputEvent) -> bool {
    match event {
        InputEvent::Key(_) | InputEvent::KeyRepeat(_) | InputEvent::Text(_) => true,
        InputEvent::Held(change) => !matches!(change, HeldKey::AllLost),
        _ => false,
    }
}

/// Returns the element to focus after `current` when moving forwards or
/// `backwards` through `ids`, wrapping around at the ends.
fn next_focus(ids: &[WidgetId], current: Option<WidgetId>, backwards: bool) -> Option<WidgetId> {
    let position = current.and_then(|id| ids.iter().position(|&other| other == id));
    let count = ids.len();
    if count == 0 {
        return None;
    }
    let index = match (position, backwards) {
        (None, false) => 0,
        (None, true) => count - 1,
        (Some(index), false) => (index + 1) % count,
        (Some(index), true) => (index + count - 1) % count,
    };
    ids.get(index).copied()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::mpsc;
    use std::time::Instant;

    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::{Align, Draw, Length, State};
    use crate::raw_key::RawKeyChange;
    use crate::tell::Telling;
    use crate::theme::Space;
    use crate::widget::{
        Button, MapLights, MapPart, PairExample, PairScene, PairTexts, PartMap, TimeBar, TimeLine,
    };

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Msg {
        Add(u32),
    }

    struct Block;

    impl Draw for Block {
        fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, _theme: &Theme) -> Size {
            Size::new(20.0, 20.0)
        }

        fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
            canvas.fill_rect(rect, 0.0, Fill::Solid(theme.colors.surface));
        }

        fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
            Telling::nothing()
        }
    }

    /// Two 20x20 buttons in a row ("+1" at x 0..20, "+10" at x 20..40),
    /// above a tall block, so the content is 20 + 400 DIPs high.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "a view takes the model by reference"
    )]
    fn view(_total: &u32) -> Element<Msg> {
        Element::column(vec![
            Element::row(vec![
                Element::leaf(Block).on_click(Msg::Add(1)),
                Element::leaf(Block).on_click(Msg::Add(10)),
            ]),
            Element::leaf(Block).height(Length::Fixed(400.0)),
        ])
    }

    fn program() -> (Program<u32, Msg>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |total: &mut u32, Msg::Add(amount)| *total += amount,
            view,
            Theme::dark(),
        );
        program.resize(Size::new(100.0, 100.0), &mut text);
        (program, text)
    }

    fn click(program: &mut Program<u32, Msg>, text: &mut RecordingCanvas, point: Point) {
        program.handle(InputEvent::PointerPressed(point), text);
        program.handle(InputEvent::PointerReleased(point), text);
    }

    /// A page of 60 x 500: a button at y 40 that opens and closes a popup of
    /// 20 x 20 (the model is odd while it is open), and one at y 80 that adds
    /// 10.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "a view takes the model by reference"
    )]
    fn popup_view(total: &u32) -> Element<Msg> {
        let owner = Element::leaf(Block).key("owner").on_click(Msg::Add(1));
        let owner = if total % 2 == 1 {
            owner.popup(Element::leaf(Block))
        } else {
            owner
        };
        let gap = |height| Element::spacer().height(Length::Fixed(height));
        Element::column(vec![
            gap(40.0),
            Element::row(vec![owner]),
            gap(20.0),
            Element::row(vec![
                Element::leaf(Block).key("other").on_click(Msg::Add(10)),
            ]),
            gap(400.0),
        ])
    }

    /// Returns a program with an open popup.
    fn popup_program() -> (Program<u32, Msg>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let update = |total: &mut u32, Msg::Add(amount)| *total += amount;
        let mut program = Program::new(0, update, popup_view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        click(&mut program, &mut text, Point::new(10.0, 50.0));
        assert!(program.root().open_popup().is_some());
        (program, text)
    }

    #[test]
    fn program_click_on_the_owner_closes_its_popup() {
        let (mut program, mut text) = popup_program();

        click(&mut program, &mut text, Point::new(10.0, 50.0));

        assert_eq!(program.model(), &2);
    }

    #[test]
    fn program_click_on_a_popup_leaves_it_open() {
        let (mut program, mut text) = popup_program();
        let inside = program.root().open_popup().unwrap().rect().center();

        click(&mut program, &mut text, inside);

        assert_eq!(program.model(), &1);
    }

    #[test]
    fn program_click_elsewhere_closes_the_popup_and_counts() {
        let (mut program, mut text) = popup_program();

        click(&mut program, &mut text, Point::new(10.0, 90.0));

        assert_eq!(program.model(), &12);
    }

    #[test]
    fn program_popup_of_a_scrolled_page_stays_in_the_window() {
        let mut text = RecordingCanvas::new();
        let update = |total: &mut u32, Msg::Add(amount)| *total += amount;
        let mut program = Program::new(0, update, popup_view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        program.scroll_to(0, 35.0, &mut text);

        click(&mut program, &mut text, Point::new(10.0, 10.0));

        let popup = program.root().open_popup().expect("an open popup");
        assert!(popup.rect().y >= 0.0, "{:?}", popup.rect());
    }

    #[test]
    fn program_scroll_escape_and_tab_close_the_popup() {
        for event in [
            InputEvent::Wheel { notches: -1.0 },
            InputEvent::Key(Key::Escape),
            InputEvent::Key(Key::Tab),
        ] {
            let (mut program, mut text) = popup_program();

            assert!(program.handle(event, &mut text), "{event:?}");

            assert_eq!(program.model(), &2, "{event:?}");
        }
    }

    /// A page of 60 x 20 whose left half is a button inside another one, with a
    /// popup for the mouse (open for good while the model is odd).
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "a view takes the model by reference"
    )]
    fn hint_view(total: &u32) -> Element<Msg> {
        let sign = Element::leaf(Block)
            .key("sign")
            .on_click(Msg::Add(1))
            .popup_on_hover(|| Element::leaf(Block), total % 2 == 1)
            .skipped_by_tab();
        let tile = Element::row(vec![sign, Element::leaf(Block)]);
        Element::column(vec![
            tile.key("tile").on_click(Msg::Add(10)),
            Element::leaf(Block).key("next").on_click(Msg::Add(100)),
        ])
    }

    fn hint_program() -> (Program<u32, Msg>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let update = |total: &mut u32, Msg::Add(amount)| *total += amount;
        let mut program = Program::new(0, update, hint_view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        (program, text)
    }

    const ON_SIGN: InputEvent = InputEvent::PointerMoved(Point::new(5.0, 5.0));
    const ON_TILE: InputEvent = InputEvent::PointerMoved(Point::new(30.0, 5.0));

    #[test]
    fn program_popup_for_the_mouse_opens_after_a_rest_and_closes_on_leaving() {
        let (mut program, mut text) = hint_program();
        program.handle(ON_TILE, &mut text);
        assert_eq!(program.awaited_hint(), None, "only the sign has one");

        program.handle(ON_SIGN, &mut text);
        assert!(program.awaited_hint().is_some());
        assert!(program.root().open_popup().is_none());

        program.open_hint(&mut text);
        assert!(program.root().open_popup().is_some());
        assert_eq!(program.awaited_hint(), None, "no timer runs on");
        // A new view, as another thread asks for, does not close it.
        program.dispatch(Msg::Add(100), &mut text);
        assert!(program.root().open_popup().is_some());

        for away in [ON_TILE, InputEvent::PointerLeft] {
            program.handle(ON_SIGN, &mut text);
            program.open_hint(&mut text);
            assert!(program.handle(away, &mut text));
            assert!(program.root().open_popup().is_none());
            assert_eq!(program.awaited_hint(), None);
        }
        assert_eq!(program.model(), &100);
    }

    /// Returns a program with a button that is disabled and has a hint, the mouse on it.
    fn on_a_disabled_button() -> (Program<u32, Msg>, RecordingCanvas) {
        let view = |_: &u32| {
            let button = Element::from(Button::secondary("Undo").hint("Nothing to take back"));
            Element::column(vec![button])
        };
        let mut text = RecordingCanvas::new();
        let update = |total: &mut u32, Msg::Add(amount)| *total += amount;
        let mut program = Program::new(0, update, view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(5.0, 5.0)), &mut text);
        (program, text)
    }

    #[test]
    fn hint_opens_over_a_disabled_button() {
        let (mut program, mut text) = on_a_disabled_button();

        program.open_hint(&mut text);

        assert!(program.root().open_popup().is_some());
        assert!(
            program.handle(InputEvent::PointerLeft, &mut text),
            "painted again"
        );
        assert!(program.root().open_popup().is_none());
    }

    #[test]
    fn mouse_from_nothing_to_a_disabled_button_paints_once_for_its_hint() {
        let (mut program, mut text) = on_a_disabled_button();
        let mut is_painted = |y: f32| {
            let moved = InputEvent::PointerMoved(Point::new(5.0, y));
            program.handle(moved, &mut text)
        };

        // The window sets and stops the timer of the hint as it paints.
        assert!(is_painted(99.0), "nothing waits any more");
        assert!(!is_painted(98.0));
        assert!(is_painted(5.0), "the hint waits");
        assert!(!is_painted(6.0), "it waits already");
    }

    #[test]
    fn disabled_button_with_a_hint_takes_no_click_and_shows_no_hand() {
        let (mut program, mut text) = on_a_disabled_button();
        let at = Point::new(5.0, 5.0);

        program.handle(InputEvent::PointerPressed(at), &mut text);
        program.handle(InputEvent::PointerReleased(at), &mut text);

        assert_eq!(program.model(), &0);
        assert_eq!(program.cursor(), Cursor::Arrow);
        assert_eq!(program.root().hit_test(at), None);
    }

    #[test]
    fn program_popup_for_the_mouse_covers_nothing() {
        let (mut program, mut text) = hint_program();
        program.handle(ON_SIGN, &mut text);
        program.open_hint(&mut text);
        let inside = program.root().open_popup().unwrap().rect().center();
        assert!(!program.root().children()[0].rect().contains(inside));

        program.handle(InputEvent::PointerMoved(inside), &mut text);

        assert!(program.root().open_popup().is_none());
        let hovered = program.interaction.hovered.expect("what was below it");
        assert_eq!(program.root().message(hovered), Some(&Msg::Add(100)));
    }

    #[test]
    fn program_popup_for_the_mouse_does_not_come_back_after_space_closed_it() {
        let (mut program, mut text) = hint_program();
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::Key(Key::Right), &mut text);
        program.handle(ON_SIGN, &mut text);
        program.open_hint(&mut text);

        program.handle(InputEvent::Key(Key::Space), &mut text);
        assert!(program.root().open_popup().is_some());
        program.handle(InputEvent::Key(Key::Space), &mut text);

        assert_eq!(program.model(), &2);
        assert!(program.root().open_popup().is_none());
        assert_eq!(program.awaited_hint(), None);
    }

    #[test]
    fn program_escape_opens_nothing_for_a_mouse_that_rested_on_the_popup() {
        let mut text = RecordingCanvas::new();
        let update = |total: &mut u32, Msg::Add(amount)| *total += amount;
        // The popup of the first sign lies over the second one.
        let view = |total: &u32| {
            let sign = |key: &str, amount, is_open| {
                let sign = Element::leaf(Block).key(key).on_click(Msg::Add(amount));
                Element::row(vec![sign.popup_on_hover(|| Element::leaf(Block), is_open)])
            };
            Element::column(vec![
                sign("first", 1, total % 2 == 1),
                sign("second", 10, false),
            ])
        };
        let mut program = Program::new(1, update, view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        let second = Point::new(10.0, 30.0);
        assert!(program.root().open_popup().unwrap().rect().contains(second));
        program.handle(InputEvent::PointerMoved(second), &mut text);

        program.handle(InputEvent::Key(Key::Escape), &mut text);

        assert!(program.root().open_popup().is_none());
        assert_eq!(program.awaited_hint(), None);
        program.handle(ON_SIGN, &mut text);
        assert!(program.awaited_hint().is_some());
        program.handle(InputEvent::PointerMoved(second), &mut text);
        assert!(program.awaited_hint().is_some());
    }

    #[test]
    fn program_click_keeps_the_popup_for_the_mouse_open_and_another_ends_it() {
        let (mut program, mut text) = hint_program();
        let sign = Point::new(5.0, 5.0);
        program.handle(ON_SIGN, &mut text);
        program.open_hint(&mut text);

        program.handle(InputEvent::PointerPressed(sign), &mut text);
        assert!(program.root().open_popup().is_some(), "no gap");
        program.handle(InputEvent::PointerReleased(sign), &mut text);
        program.handle(ON_TILE, &mut text);
        assert!(program.root().open_popup().is_some());

        program.handle(ON_SIGN, &mut text);
        click(&mut program, &mut text, sign);
        assert!(program.root().open_popup().is_none());
        assert_eq!(program.awaited_hint(), None, "not again on its own");
        assert_eq!(program.model(), &2);
    }

    #[test]
    fn program_escape_and_tab_close_the_popup_for_the_mouse() {
        for key in [Key::Escape, Key::Tab] {
            let (mut program, mut text) = hint_program();
            program.handle(ON_SIGN, &mut text);
            program.open_hint(&mut text);

            assert!(program.handle(InputEvent::Key(key), &mut text));

            assert!(program.root().open_popup().is_none(), "{key:?}");
            assert_eq!(program.model(), &0);
        }
    }

    #[test]
    fn program_arrows_reach_the_control_inside_that_tab_skips() {
        let (mut program, mut text) = hint_program();
        let mut press = |key| {
            program.handle(InputEvent::Key(key), &mut text);
            let focused = program.focused.unwrap();
            program.root().message(focused).copied().unwrap()
        };

        assert_eq!(press(Key::Tab), Msg::Add(10));
        assert_eq!(press(Key::Tab), Msg::Add(100));
        assert_eq!(press(Key::BackTab), Msg::Add(10));
        assert_eq!(press(Key::Right), Msg::Add(1));
        assert_eq!(press(Key::Right), Msg::Add(1));
        assert_eq!(press(Key::Left), Msg::Add(10));
        assert_eq!(press(Key::Left), Msg::Add(10));
        assert_eq!(press(Key::Right), Msg::Add(1));
        assert_eq!(press(Key::Tab), Msg::Add(100));
        press(Key::BackTab);
        press(Key::Right);
        assert_eq!(press(Key::Space), Msg::Add(1));
        assert_eq!(press(Key::Left), Msg::Add(10));
        assert_eq!(program.model(), &2, "opened, and closed with the arrow");
    }

    /// Something that changes every 100 ms, `top` DIPs down the page.
    struct Clock(Rc<Cell<Duration>>);

    impl Draw for Clock {
        fn measure(&self, _: Size, _: &mut dyn TextMeasure, _: &Theme) -> Size {
            Size::new(10.0, 10.0)
        }

        fn paint(&self, _: Rect, _: &mut dyn Canvas, _: &Theme, _: State) {}

        fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
            Telling::nothing()
        }

        fn advance(&mut self, time: Duration) -> Option<Duration> {
            self.0.set(time);
            Some(Duration::from_millis(100))
        }
    }

    /// Returns a program whose clock is `top` DIPs down the page, and what
    /// the clock shows.
    fn clock_program(top: f32) -> (Program<u32, Msg>, Rc<Cell<Duration>>) {
        let shown = Rc::new(Cell::new(Duration::ZERO));
        let clock = shown.clone();
        let view = move |_: &u32| {
            let above = Element::spacer().height(Length::Fixed(top));
            Element::column(vec![above, Element::leaf(Clock(clock.clone()))])
        };
        let mut program = Program::new(0, |_, _| (), view, Theme::dark());
        program.resize(Size::new(100.0, 50.0), &mut RecordingCanvas::new());
        (program, shown)
    }

    #[test]
    fn program_moves_on_what_moves_also_after_a_rebuild() {
        let step = Duration::from_millis(100);
        let (mut program, shown) = clock_program(0.0);
        assert_eq!(program.next_picture(), Some(step));

        program.advance(step);
        program.advance(step);
        assert_eq!(shown.get(), 2 * step);

        shown.set(Duration::ZERO);
        program.dispatch(Msg::Add(1), &mut RecordingCanvas::new());
        assert_eq!(shown.get(), 2 * step, "the new view goes on");
        assert_eq!(program.next_picture(), Some(step));
    }

    #[test]
    fn program_needs_no_pictures_of_what_is_scrolled_out_of_view_or_stands_still() {
        let mut text = RecordingCanvas::new();
        let (mut program, _) = clock_program(100.0);
        assert_eq!(program.next_picture(), None);

        program.handle(InputEvent::PointerMoved(Point::new(5.0, 5.0)), &mut text);
        program.handle(InputEvent::Wheel { notches: -9.0 }, &mut text);
        assert!(program.next_picture().is_some());

        assert_eq!(self::program().0.next_picture(), None);
    }

    #[test]
    fn program_click_on_button_updates_model() {
        let (mut program, mut text) = program();

        click(&mut program, &mut text, Point::new(25.0, 5.0));

        assert_eq!(*program.model(), 10);
    }

    #[test]
    fn program_release_outside_pressed_element_does_not_click() {
        let (mut program, mut text) = program();

        program.handle(InputEvent::PointerPressed(Point::new(5.0, 5.0)), &mut text);
        program.handle(
            InputEvent::PointerReleased(Point::new(25.0, 5.0)),
            &mut text,
        );

        assert_eq!(*program.model(), 0);
    }

    #[test]
    fn program_hover_over_button_shows_hand_cursor() {
        let (mut program, mut text) = program();

        let repaint = program.handle(InputEvent::PointerMoved(Point::new(5.0, 5.0)), &mut text);

        assert!(repaint);
        assert_eq!(program.cursor(), Cursor::Hand);
    }

    #[test]
    fn program_repaints_an_element_that_follows_the_mouse_with_every_move() {
        let chart = || Element::<u8>::column(vec![crate::widget::LevelChart::new().into()]);
        let mut canvas = RecordingCanvas::new();
        let mut program = Program::new((), |(), _| {}, move |()| chart(), Theme::dark());
        program.resize(Size::new(300.0, 400.0), &mut canvas);
        let mut moves = |x, y| {
            let event = InputEvent::PointerMoved(Point::new(x, y));
            program.handle(event, &mut canvas)
        };

        assert!(moves(100.0, 50.0));
        assert!(moves(101.0, 50.0));
        assert!(!moves(101.0, 50.0));
        // Below it once, then nothing follows any more.
        assert!(moves(101.0, 390.0));
        assert!(!moves(102.0, 390.0));
        assert_eq!(program.cursor(), Cursor::Arrow);
    }

    /// Returns a program with an element of 100 x 50 that can be zoomed, above one
    /// that makes the page scroll. It counts what it was told.
    fn zoomed() -> (Program<Vec<Option<Zoom>>, Option<Zoom>>, RecordingCanvas) {
        let block = |height| {
            let block = Element::leaf(crate::widget::LevelChart::new());
            block
                .width(Length::Fixed(100.0))
                .height(Length::Fixed(height))
        };
        let view = move |_: &Vec<Option<Zoom>>| {
            let zoomed = Element::leaf(Bare)
                .width(Length::Fixed(100.0))
                .height(Length::Fixed(50.0));
            let zoomed = zoomed
                .key("zoomed")
                .on_adjust(|_| Some(None))
                .on_zoom(|zoom| (zoom.notches.abs() < 5.0).then_some(Some(zoom)));
            Element::column(vec![zoomed, block(500.0)])
        };
        let update = |told: &mut Vec<Option<Zoom>>, msg| told.push(msg);
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(Vec::new(), update, view, Theme::dark());
        program.resize(Size::new(100.0, 200.0), &mut text);
        (program, text)
    }

    /// Something to look at that needs no room of its own.
    struct Bare;

    impl crate::element::Draw for Bare {
        fn paint(&self, _: Rect, _: &mut dyn Canvas, _: &Theme, _: crate::element::State) {}

        fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
            Telling::nothing()
        }
    }

    #[test]
    fn zoom_goes_to_the_element_under_the_mouse() {
        let (mut program, mut text) = zoomed();
        program.handle(InputEvent::PointerMoved(Point::new(25.0, 10.0)), &mut text);

        assert!(program.handle(InputEvent::Zoom { notches: 2.0 }, &mut text));
        // It wants nothing of that: the page does not scroll instead.
        assert!(!program.handle(InputEvent::Zoom { notches: -9.0 }, &mut text));

        let zoom = Zoom {
            notches: 2.0,
            at: 0.25,
        };
        assert_eq!(*program.model(), [Some(zoom)]);
        assert!(program.scroll_of(0).abs() < f32::EPSILON);
    }

    #[test]
    fn zoom_scrolls_where_nothing_can_be_zoomed() {
        let (mut program, mut text) = zoomed();
        program.handle(InputEvent::PointerMoved(Point::new(25.0, 100.0)), &mut text);

        assert!(program.handle(InputEvent::Zoom { notches: -1.0 }, &mut text));

        assert_eq!(*program.model(), []);
        assert!((program.scroll_of(0) - WHEEL_STEP).abs() < f32::EPSILON);
    }

    #[test]
    fn zoom_does_nothing_while_the_mouse_holds_something() {
        let (mut program, mut text) = zoomed();
        program.handle(
            InputEvent::PointerPressed(Point::new(25.0, 10.0)),
            &mut text,
        );

        assert!(!program.handle(InputEvent::Zoom { notches: 1.0 }, &mut text));
        assert!(!program.handle(InputEvent::Text('+'), &mut text));

        assert_eq!(*program.model(), []);
        assert!(program.scroll_of(0).abs() < f32::EPSILON);
    }

    #[test]
    fn plus_and_minus_zoom_the_focused_element_in_its_middle() {
        let (mut program, mut text) = zoomed();
        assert!(!program.handle(InputEvent::Text('+'), &mut text));
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        for character in "+=-_7".chars() {
            program.handle(InputEvent::Text(character), &mut text);
        }

        let zoom = |notches| Some(Zoom { notches, at: 0.5 });
        assert_eq!(*program.model(), [1.0, 1.0, -1.0, -1.0].map(zoom));
    }

    #[test]
    fn program_pointer_left_resets_cursor() {
        let (mut program, mut text) = program();
        program.handle(InputEvent::PointerMoved(Point::new(5.0, 5.0)), &mut text);

        program.handle(InputEvent::PointerLeft, &mut text);

        assert_eq!(program.cursor(), Cursor::Arrow);
    }

    #[test]
    fn program_tab_then_activate_clicks_focused_element() {
        let (mut program, mut text) = program();

        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(*program.model(), 10);
    }

    /// The program of [`program`] on a page that Escape leaves (adds 100).
    fn page_left_by_escape() -> (Program<u32, Msg>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |total: &mut u32, Msg::Add(amount)| *total += amount,
            |total: &u32| view(total).on_escape(Msg::Add(100)),
            Theme::dark(),
        );
        program.resize(Size::new(100.0, 100.0), &mut text);
        (program, text)
    }

    #[test]
    fn program_escape_sends_the_message_of_the_page() {
        let (mut program, mut text) = page_left_by_escape();

        let handled = program.handle(InputEvent::Key(Key::Escape), &mut text);

        assert!(handled);
        assert_eq!(*program.model(), 100);
    }

    #[test]
    fn program_escape_with_focus_also_leaves_the_page() {
        let (mut program, mut text) = page_left_by_escape();
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        program.handle(InputEvent::Key(Key::Escape), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        // Focus is gone, so Enter clicks nothing.
        assert_eq!(*program.model(), 100);
    }

    #[test]
    fn program_escape_without_page_message_only_drops_focus() {
        let (mut program, mut text) = program();

        let idle = program.handle(InputEvent::Key(Key::Escape), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        let unfocused = program.handle(InputEvent::Key(Key::Escape), &mut text);

        assert!(!idle);
        assert!(unfocused);
        assert_eq!(*program.model(), 0);
    }

    /// Returns a program whose page gets a "+100" button on top of its "+10"
    /// button after the first click, with the focus on "+10".
    fn growing_program(
        button: impl Fn() -> Element<Msg> + 'static,
    ) -> (Program<u32, Msg>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let view = move |total: &u32| {
            let new = (*total > 0).then(|| Element::leaf(Block).key("new").on_click(Msg::Add(100)));
            Element::column(new.into_iter().chain([button()]).collect())
        };
        let update = |total: &mut u32, Msg::Add(amount)| *total += amount;
        let mut program = Program::new(0, update, view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        (program, text)
    }

    #[test]
    fn program_focus_follows_the_key_of_an_element_that_moved() {
        let (mut program, mut text) =
            growing_program(|| Element::leaf(Block).key("ten").on_click(Msg::Add(10)));

        program.handle(InputEvent::Key(Key::Activate), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(*program.model(), 20);
    }

    #[test]
    fn program_focus_on_an_element_without_a_key_ends_with_a_rebuild() {
        let (mut program, mut text) =
            growing_program(|| Element::leaf(Block).on_click(Msg::Add(10)));

        program.handle(InputEvent::Key(Key::Activate), &mut text);
        let used = program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert!(!used);
        assert_eq!(*program.model(), 10);
    }

    #[test]
    fn program_tab_scrolls_the_focused_element_into_view() {
        let mut text = RecordingCanvas::new();
        // "+1" at the top, a 400 DIP block, "+10" at y 420..440.
        let mut program = Program::new(
            0,
            |total: &mut u32, Msg::Add(amount)| *total += amount,
            |_total: &u32| {
                Element::column(vec![
                    Element::leaf(Block).on_click(Msg::Add(1)),
                    Element::leaf(Block).height(Length::Fixed(400.0)),
                    Element::leaf(Block).on_click(Msg::Add(10)),
                ])
            },
            Theme::dark(),
        );
        program.resize(Size::new(100.0, 100.0), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        assert_eq!(program.scrolls(), [0.0]);

        program.handle(InputEvent::Key(Key::Tab), &mut text);

        // As far as the content goes: "+10" is at 80..100 of the viewport.
        assert_eq!(program.scrolls(), [340.0]);
        program.handle(InputEvent::Key(Key::Activate), &mut text);
        assert_eq!(*program.model(), 10);
        // Back to the first element at the top.
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        assert_eq!(program.scrolls(), [0.0]);
    }

    #[test]
    fn program_back_tab_wraps_to_last_element() {
        let (mut program, mut text) = program();

        program.handle(InputEvent::Key(Key::BackTab), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(*program.model(), 10);
    }

    #[test]
    fn program_paint_draws_focus_ring_for_focused_element() {
        let (mut program, mut text) = program();
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        let mut canvas = RecordingCanvas::new();

        program.paint(&mut canvas);

        let focused = program.focused.and_then(|id| program.root.find(id));
        let place = focused.expect("something has the focus").rect();
        // A gap of 2 DIPs, or it would melt into a control as bright as itself.
        assert!(matches!(
            canvas.calls().last(),
            Some(DrawCall::StrokeRect { rect, stroke, .. })
                if *rect == place.inset(-3.0, -3.0) && (stroke.width - 2.0).abs() < 0.01
        ));
    }

    #[test]
    fn program_puts_the_focus_ring_of_a_joined_value_around_its_face_with_a_painted_gap() {
        let theme = Theme::dark();
        let view = |(): &()| {
            let values = ["one", "two", "three"].map(|name| (name.to_owned(), ()));
            Element::column(vec![crate::widget::Choices::new(values, 0).into()])
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new((), |(), ()| (), view, theme.clone());
        program.resize(Size::new(400.0, 100.0), &mut text);
        // The second value, next to the chosen one.
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        let mut canvas = RecordingCanvas::new();

        program.paint(&mut canvas);

        let trough = &program.root().children()[0].children()[0];
        let value = trough.children()[1].rect();
        let face = Rect::new(value.x, value.y + 2.0, value.width, 28.0);
        let calls = canvas.calls();
        let frame: Vec<_> = calls[calls.len() - 2..]
            .iter()
            .map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } => (*rect, stroke.color),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            frame,
            [
                (face.inset(-1.0, -1.0), theme.colors.control_pressed),
                (face.inset(-3.0, -3.0), theme.colors.focus),
            ]
        );
    }

    #[test]
    fn program_click_on_something_to_pick_on_shows_the_focus_ring_only_after_a_key() {
        let view =
            |(): &()| Element::column(vec![Element::leaf(Block).on_pick(|_| Some(())).key("map")]);
        let mut text = RecordingCanvas::new();
        let mut program = Program::new((), |(), ()| (), view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        let has_ring = |program: &Program<(), ()>| {
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            let mut calls = canvas.calls().iter();
            calls.any(|call| matches!(call, DrawCall::StrokeRect { .. }))
        };
        let at = Point::new(5.0, 5.0);

        for key in [
            InputEvent::Key(Key::Right),
            InputEvent::KeyRepeat(Key::Right),
            InputEvent::Key(Key::Tab),
        ] {
            program.handle(InputEvent::PointerPressed(at), &mut text);
            program.handle(InputEvent::PointerReleased(at), &mut text);
            assert!(!has_ring(&program), "{key:?}");

            let must_paint = program.handle(key, &mut text);
            assert!(must_paint && has_ring(&program), "{key:?}");
        }
    }

    #[test]
    fn program_wheel_scrolls_within_content() {
        let (mut program, mut text) = program();

        program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);

        assert_eq!(program.scrolls(), [320.0]);
        assert_eq!(program.root().rect().y, -320.0);
    }

    #[test]
    fn program_wheel_up_at_top_needs_no_repaint() {
        let (mut program, mut text) = program();

        let repaint = program.handle(InputEvent::Wheel { notches: 1.0 }, &mut text);

        assert!(!repaint);
        assert_eq!(program.scrolls(), [0.0]);
    }

    /// A window of a fixed 50 DIP wide rail with a "rail" button at its
    /// bottom, and a scrolling region with "+1" at the top, a 400 DIP block
    /// and "+10" at the bottom.
    fn region_program() -> (Program<u32, Msg>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |total: &mut u32, Msg::Add(amount)| *total += amount,
            |_total: &u32| {
                Element::row(vec![
                    Element::column(vec![
                        Element::spacer(),
                        Element::leaf(Block).on_click(Msg::Add(100)),
                    ])
                    .width(Length::Fixed(50.0)),
                    Element::column(vec![
                        Element::leaf(Block).on_click(Msg::Add(1)),
                        Element::leaf(Block).height(Length::Fixed(400.0)),
                        Element::leaf(Block).on_click(Msg::Add(10)),
                    ])
                    .width(Length::Fill)
                    .scrollable(),
                ])
                .align(crate::element::Align::Stretch)
            },
            Theme::dark(),
        );
        program.resize(Size::new(200.0, 100.0), &mut text);
        (program, text)
    }

    #[test]
    fn program_wheel_scrolls_only_the_region_and_the_rest_stays_put() {
        let (mut program, mut text) = region_program();
        let rail = program.root().children()[0].rect();
        program.handle(InputEvent::PointerMoved(Point::new(60.0, 50.0)), &mut text);

        program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);

        // 440 DIPs of content in a 100 DIP window.
        assert_eq!(program.scrolls(), [340.0]);
        assert_eq!(program.root().children()[0].rect(), rail);
        assert_eq!(program.root().children()[0].rect().height, 100.0);
        assert_eq!(program.root().children()[1].rect().y, -340.0);
    }

    #[test]
    fn program_region_without_overflow_does_not_scroll() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |_: &mut u32, _: Msg| {},
            |_: &u32| Element::column(vec![Element::leaf(Block)]).scrollable(),
            Theme::dark(),
        );
        program.resize(Size::new(100.0, 100.0), &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(50.0, 50.0)), &mut text);

        let repaint = program.handle(InputEvent::Wheel { notches: -5.0 }, &mut text);

        assert!(!repaint);
        assert_eq!(program.scrolls(), [0.0]);
    }

    #[test]
    fn program_scrollable_root_scrolls_when_its_content_overflows() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |_: &mut u32, _: Msg| {},
            |_: &u32| Element::column((0..10).map(|_| Element::leaf(Block)).collect()).scrollable(),
            Theme::dark(),
        );
        program.resize(Size::new(100.0, 100.0), &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(50.0, 50.0)), &mut text);

        let repaint = program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);

        assert!(repaint);
        // Ten blocks of 20 are 200 tall in a 100 tall window.
        assert_eq!(program.scrolls(), [100.0]);
    }

    /// Returns where the thumb of the only region is.
    fn thumb_of(program: &Program<u32, Msg>) -> Rect {
        program.bars()[0].thumb(program.theme())
    }

    #[test]
    fn program_drag_of_the_scroll_bar_scrolls_and_keeps_the_focus() {
        let (mut program, mut text) = region_program();
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        let focused = program.focused;
        let start = thumb_of(&program).center();

        program.handle(InputEvent::PointerPressed(start), &mut text);
        // Also with the mouse beside the bar.
        let away = Point::new(5.0, start.y + 10.0);
        assert!(program.handle(InputEvent::PointerMoved(away), &mut text));

        assert_eq!(thumb_of(&program).center().y, start.y + 10.0);
        assert!(program.scrolls()[0] > 0.0);
        assert_eq!(program.interaction.hovered, None);
        assert_eq!(program.cursor(), Cursor::Arrow);
        let far = Point::new(start.x, 900.0);
        program.handle(InputEvent::PointerMoved(far), &mut text);
        assert_eq!(program.scrolls(), [340.0]);

        program.handle(InputEvent::PointerReleased(far), &mut text);
        program.handle(InputEvent::PointerMoved(start), &mut text);
        assert_eq!(program.scrolls(), [340.0]);
        assert_eq!((program.focused, *program.model()), (focused, 0));
    }

    #[test]
    fn program_held_scroll_bar_is_let_go_when_the_press_is_taken_away() {
        for event in [InputEvent::PointerCancelled, InputEvent::FocusLost] {
            let (mut program, mut text) = region_program();
            let start = thumb_of(&program).center();
            program.handle(InputEvent::PointerPressed(start), &mut text);

            assert!(program.handle(event, &mut text));
            program.handle(InputEvent::PointerMoved(Point::new(95.0, 90.0)), &mut text);

            assert_eq!(program.scrolls(), [0.0], "{event:?}");
        }
    }

    #[test]
    fn program_wheel_while_the_scroll_bar_is_held_does_not_jump_back() {
        let (mut program, mut text) = region_program();
        let start = thumb_of(&program).center();
        program.handle(InputEvent::PointerPressed(start), &mut text);

        program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);
        program.handle(InputEvent::PointerMoved(start), &mut text);

        assert!((program.scrolls()[0] - WHEEL_STEP).abs() < 0.01);
    }

    #[test]
    fn program_focus_that_scrolls_while_the_scroll_bar_is_held_does_not_jump_back() {
        let (mut program, mut text) = region_program();
        let start = thumb_of(&program).center();
        program.handle(InputEvent::PointerPressed(start), &mut text);

        // The last stop is at the end of the region.
        for _ in 0..3 {
            program.handle(InputEvent::Key(Key::Tab), &mut text);
        }
        let shown = program.scrolls()[0];
        assert!(shown > 0.0);
        program.handle(InputEvent::PointerMoved(start), &mut text);

        assert!((program.scrolls()[0] - shown).abs() < 0.01);
    }

    #[test]
    fn program_held_scroll_bar_needs_a_repaint_only_when_it_moves() {
        let (mut program, mut text) = region_program();
        let start = thumb_of(&program).center();
        program.handle(InputEvent::PointerPressed(start), &mut text);
        let mut moved =
            |x, y| program.handle(InputEvent::PointerMoved(Point::new(x, y)), &mut text);

        assert!(!moved(start.x, start.y));
        assert!(moved(start.x, start.y + 10.0));
        assert!(!moved(5.0, start.y + 10.0), "to the side");
        assert!(moved(start.x, 900.0));
        assert!(!moved(start.x, 950.0), "beyond the end");
    }

    #[test]
    fn program_held_scroll_bar_is_let_go_when_all_fits() {
        let (mut program, mut text) = region_program();
        let low = program.viewport;
        let start = thumb_of(&program).center();
        program.handle(InputEvent::PointerPressed(start), &mut text);

        program.resize(Size::new(low.width, 1000.0), &mut text);
        assert!(!program.is_pressing());

        program.resize(low, &mut text);
        let below = Point::new(start.x, start.y + 10.0);
        program.handle(InputEvent::PointerMoved(below), &mut text);
        assert_eq!(program.scrolls(), [0.0]);
    }

    #[test]
    fn program_click_beside_the_thumb_scrolls_by_a_page() {
        let (mut program, mut text) = region_program();
        let page = program.bars()[0].page(program.theme());

        let x = thumb_of(&program).center().x;

        click(&mut program, &mut text, Point::new(x, 90.0));
        assert_eq!(program.scrolls(), [page]);
        assert!(page < 100.0, "a part of the view stays");

        click(&mut program, &mut text, Point::new(x, 5.0));
        assert_eq!(program.scrolls(), [0.0]);
        assert_eq!(*program.model(), 0);
    }

    #[test]
    fn program_scroll_bar_under_the_mouse_needs_a_repaint_and_the_wheel_works_there() {
        let (mut program, mut text) = region_program();
        let on_bar = thumb_of(&program).center();

        assert!(program.handle(InputEvent::PointerMoved(on_bar), &mut text));
        assert!(!program.handle(InputEvent::PointerMoved(on_bar), &mut text));
        assert!(program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text));
        assert!(program.handle(InputEvent::PointerLeft, &mut text));
    }

    #[test]
    fn program_region_inside_another_one_has_no_scroll_bar_of_its_own() {
        let mut text = RecordingCanvas::new();
        let view = |_: &u32| {
            let tall = Element::leaf(Block).height(Length::Fixed(400.0));
            let inner = Element::column(vec![tall])
                .height(Length::Fixed(200.0))
                .scrollable();
            Element::column(vec![inner]).scrollable()
        };
        let mut program = Program::new(0, |_: &mut u32, _: Msg| {}, view, Theme::dark());

        program.resize(Size::new(100.0, 100.0), &mut text);

        assert_eq!(program.bars().len(), 1);
        assert_eq!(program.bars()[0].content, 200.0);
    }

    #[test]
    fn program_popup_lies_above_the_scroll_bar() {
        let mut text = RecordingCanvas::new();
        let view = |total: &u32| {
            let owner = Element::leaf(Block).on_click(Msg::Add(1));
            let owner = if total % 2 == 1 {
                let popup = Element::leaf(Block).width(Length::Fixed(84.0));
                owner.popup(popup.height(Length::Fixed(30.0)))
            } else {
                owner
            };
            let tall = Element::leaf(Block).height(Length::Fixed(400.0));
            Element::column(vec![Element::row(vec![owner]), tall])
        };
        let update = |total: &mut u32, Msg::Add(amount)| *total += amount;
        let mut program = Program::new(1, update, view, Theme::dark());
        program.resize(Size::new(100.0, 100.0), &mut text);
        let popup = program.root().open_popup().expect("an open popup").rect();
        let on_both = Point::new(popup.right() - 1.0, popup.center().y);
        assert!(program.bars()[0].contains(on_both, program.theme()));

        click(&mut program, &mut text, on_both);
        assert_eq!((program.scrolls()[0], *program.model()), (0.0, 1));
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        let last = canvas.calls().last();
        assert!(matches!(last, Some(DrawCall::FillRect { rect, .. }) if *rect == popup));

        // Beside the popup the bar works, and scrolling closes the popup.
        click(&mut program, &mut text, Point::new(95.0, 95.0));
        assert!(program.scrolls()[0] > 0.0);
        assert_eq!(*program.model(), 2);
    }

    #[test]
    fn program_focus_outside_the_region_does_not_scroll_it() {
        let (mut program, mut text) = region_program();
        // The tab order is the tree order: the rail button comes first.
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        assert_eq!(program.scrolls(), [0.0]);

        program.handle(InputEvent::Key(Key::Activate), &mut text);
        assert_eq!(*program.model(), 100);
    }

    #[test]
    fn program_tab_into_the_region_scrolls_it_to_the_focused_element() {
        let (mut program, mut text) = region_program();
        for _ in 0..3 {
            program.handle(InputEvent::Key(Key::Tab), &mut text);
        }

        // "+10" is the last element: its bottom edge reaches the window.
        assert_eq!(program.scrolls(), [340.0]);
        program.handle(InputEvent::Key(Key::Activate), &mut text);
        assert_eq!(*program.model(), 10);
    }

    #[test]
    fn program_click_on_scrolled_region_hits_the_element_under_the_mouse() {
        let (mut program, mut text) = region_program();
        let point = Point::new(60.0, 90.0);
        program.handle(InputEvent::PointerMoved(point), &mut text);
        program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);

        // "+10" now sits at the bottom of the window, right of the rail.
        program.handle(InputEvent::PointerPressed(point), &mut text);
        program.handle(InputEvent::PointerReleased(point), &mut text);

        assert_eq!(*program.model(), 10);
    }

    /// A 200 x 100 window: on the left (50 wide) "+1" stays above a region
    /// with "+10" and "+100" 300 DIPs apart, on the right is a region 400
    /// high.
    fn two_region_program() -> (Program<u32, Msg>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |total: &mut u32, Msg::Add(amount)| *total += amount,
            |_total: &u32| {
                let list = Element::column(vec![
                    Element::leaf(Block).on_click(Msg::Add(10)),
                    Element::leaf(Block).height(Length::Fixed(300.0)),
                    Element::leaf(Block).on_click(Msg::Add(100)),
                ])
                .height(Length::Fill)
                .scrollable();
                let rail = Element::column(vec![Element::leaf(Block).on_click(Msg::Add(1)), list])
                    .width(Length::Fixed(50.0));
                let content =
                    Element::column(vec![Element::leaf(Block).height(Length::Fixed(400.0))])
                        .width(Length::Fill)
                        .scrollable();
                Element::row(vec![rail, content]).align(crate::element::Align::Stretch)
            },
            Theme::dark(),
        );
        program.resize(Size::new(200.0, 100.0), &mut text);
        (program, text)
    }

    #[test]
    fn program_wheel_scrolls_the_region_under_the_mouse() {
        let (mut program, mut text) = two_region_program();
        let wheel = InputEvent::Wheel { notches: -1.0 };

        program.handle(InputEvent::PointerMoved(Point::new(10.0, 50.0)), &mut text);
        program.handle(wheel, &mut text);
        assert_eq!(program.scrolls(), [WHEEL_STEP, 0.0]);

        program.handle(InputEvent::PointerMoved(Point::new(90.0, 50.0)), &mut text);
        program.handle(wheel, &mut text);
        program.handle(wheel, &mut text);
        assert_eq!(program.scrolls(), [WHEEL_STEP, 2.0 * WHEEL_STEP]);
    }

    #[test]
    fn program_wheel_outside_every_region_scrolls_nothing() {
        let (mut program, mut text) = two_region_program();
        program.handle(InputEvent::PointerMoved(Point::new(10.0, 10.0)), &mut text);

        let repaint = program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);

        assert!(!repaint);
        assert_eq!(program.scrolls(), [0.0, 0.0]);
    }

    #[test]
    fn program_wheel_over_the_head_scrolls_the_region_below_it() {
        let view = |(): &()| {
            let page = Element::column(vec![Element::leaf(Block).height(Length::Fixed(400.0))])
                .width(Length::Fill)
                .scrollable()
                .under_head(Element::leaf(Block));
            let bar = Element::column(vec![Element::leaf(Block)]).width(Length::Fixed(50.0));
            Element::row(vec![bar, page]).align(crate::element::Align::Stretch)
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new((), |(), ()| (), view, Theme::dark());
        program.resize(Size::new(200.0, 156.0), &mut text);
        let wheel = InputEvent::Wheel { notches: -1.0 };

        // Beside the head it scrolls nothing.
        program.handle(InputEvent::PointerMoved(Point::new(10.0, 10.0)), &mut text);
        assert!(!program.handle(wheel, &mut text));

        for (count, y) in [(1.0, 10.0), (2.0, 55.0), (3.0, 57.0)] {
            program.handle(InputEvent::PointerMoved(Point::new(90.0, y)), &mut text);
            assert!(program.handle(wheel, &mut text));
            assert_eq!(program.scrolls(), [count * WHEEL_STEP], "{y}");
        }
    }

    #[test]
    fn program_tab_scrolls_only_the_region_of_the_focused_element() {
        let (mut program, mut text) = two_region_program();

        for _ in 0..3 {
            program.handle(InputEvent::Key(Key::Tab), &mut text);
        }

        // 340 DIPs of content in the 80 below "+1".
        assert_eq!(program.scrolls(), [260.0, 0.0]);
    }

    #[test]
    fn program_scroll_of_a_region_survives_a_click() {
        let (mut program, mut text) = two_region_program();
        program.handle(InputEvent::PointerMoved(Point::new(10.0, 90.0)), &mut text);
        program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);

        click(&mut program, &mut text, Point::new(10.0, 90.0));

        assert_eq!(*program.model(), 100);
        assert_eq!(program.scrolls(), [260.0, 0.0]);
    }

    #[test]
    fn program_focus_ring_is_not_drawn_for_an_element_scrolled_away() {
        let (mut program, mut text) = two_region_program();
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        let rings = |program: &Program<u32, Msg>| {
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            let ring = |call: &&DrawCall| matches!(call, DrawCall::StrokeRect { .. });
            canvas.calls().iter().filter(ring).count()
        };
        assert_eq!(rings(&program), 1);

        program.handle(InputEvent::PointerMoved(Point::new(10.0, 50.0)), &mut text);
        program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);

        assert_eq!(rings(&program), 0);
    }

    #[test]
    fn program_focus_ring_is_clipped_with_its_region() {
        let (mut program, mut text) = two_region_program();
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(10.0, 50.0)), &mut text);
        program.handle(InputEvent::Wheel { notches: -0.25 }, &mut text);
        let mut canvas = RecordingCanvas::new();

        program.paint(&mut canvas);

        // The region is 80 high below "+1"; the ring may leave it by its own
        // width.
        let around = Rect::new(0.0, 20.0, 50.0, 80.0).inset(-4.0, -4.0);
        assert!(matches!(
            canvas.calls(),
            [
                ..,
                DrawCall::PushClip { rect },
                DrawCall::StrokeRect { .. },
                DrawCall::PopClip,
            ] if *rect == around
        ));
    }

    #[test]
    fn program_press_survives_a_small_scroll_of_its_region() {
        let (mut program, mut text) = two_region_program();
        let point = Point::new(10.0, 30.0);

        program.handle(InputEvent::PointerPressed(point), &mut text);
        program.handle(InputEvent::Wheel { notches: -0.1 }, &mut text);
        program.handle(InputEvent::PointerReleased(point), &mut text);

        assert_eq!(*program.model(), 10);
    }

    #[test]
    fn program_typed_digits_survive_scrolling_either_region() {
        let mut text = RecordingCanvas::new();
        // Two regions side by side, a number field at the top of the second.
        let mut program = Program::new(
            0,
            |total: &mut u32, Msg::Add(amount)| *total += amount,
            |_total: &u32| {
                let tall = || Element::leaf(Block).height(Length::Fixed(400.0));
                let field = Element::leaf(Block).on_edit(0, 3, |edit| match edit {
                    Edit::Commit(value) => Some(Msg::Add(value)),
                    Edit::Step(_) => None,
                });
                Element::row(vec![
                    Element::column(vec![tall()])
                        .width(Length::Fixed(50.0))
                        .scrollable(),
                    Element::column(vec![field, tall()])
                        .width(Length::Fill)
                        .scrollable(),
                ])
                .align(crate::element::Align::Stretch)
            },
            Theme::dark(),
        );
        program.resize(Size::new(200.0, 100.0), &mut text);
        click(&mut program, &mut text, Point::new(60.0, 10.0));
        program.handle(InputEvent::Text('9'), &mut text);

        for x in [60.0, 10.0] {
            program.handle(InputEvent::PointerMoved(Point::new(x, 50.0)), &mut text);
            program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);
        }
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(program.scrolls(), [WHEEL_STEP, WHEEL_STEP]);
        assert_eq!(*program.model(), 9);
    }

    #[test]
    fn proxy_send_queues_message_and_wakes() {
        let (sender, receiver) = mpsc::channel();
        let (wake_sender, wake_receiver) = mpsc::channel();
        let proxy = Proxy::new(sender, move || {
            let _ = wake_sender.send(());
        });

        let sent = proxy.clone().send(Msg::Add(3));

        assert!(sent);
        assert_eq!(receiver.try_recv(), Ok(Msg::Add(3)));
        assert_eq!(wake_receiver.try_recv(), Ok(()));
    }

    #[test]
    fn proxy_send_after_program_ended_fails() {
        let (sender, receiver) = mpsc::channel::<Msg>();
        drop(receiver);
        let proxy = Proxy::new(sender, || {});

        assert!(!proxy.send(Msg::Add(1)));
    }

    #[test]
    fn program_moves_the_focus_to_the_nearest_control_when_its_button_goes() {
        // The buttons in `gone` are not there once the one in the middle was clicked.
        for (is_next_first, gone, expected) in [
            (false, &["middle"][..], Some("first")),
            (false, &["middle", "first"], Some("last")),
            (false, &["middle", "first", "last"], None),
            (true, &["middle"], Some("last")),
            (true, &["middle", "last"], Some("first")),
        ] {
            let view = move |clicked: &bool| {
                let names = ["first", "middle", "last"].into_iter();
                let shown = names.filter(|name| !clicked || !gone.contains(name));
                let button = |name| {
                    let button = Element::leaf(Block).key(name).on_click(name);
                    if is_next_first {
                        button.leaves_focus_next()
                    } else {
                        button.leaves_focus_near()
                    }
                };
                Element::column(shown.map(button).collect())
            };
            let mut text = RecordingCanvas::new();
            let update = |clicked: &mut bool, name| *clicked |= name == "middle";
            let mut program = Program::new(false, update, view, Theme::dark());
            program.resize(Size::new(60.0, 60.0), &mut text);
            for key in [Key::Tab, Key::Tab, Key::Activate] {
                program.handle(InputEvent::Key(key), &mut text);
            }

            let focused = program.focused.and_then(|id| program.root.message(id));
            assert_eq!(focused.copied(), expected, "{gone:?}");
        }
    }

    #[test]
    fn next_focus_without_clickable_elements_is_none() {
        assert_eq!(next_focus(&[], None, false), None);
    }

    #[test]
    fn click_on_what_tab_skips_gives_no_focus() {
        for (is_skipped, has_focus) in [(true, false), (false, true)] {
            let view = move |(): &()| {
                let map = Element::leaf(Block).key("map").on_pick(|_| Some(()));
                if is_skipped {
                    map.skipped_by_tab()
                } else {
                    map
                }
            };
            let mut text = RecordingCanvas::new();
            let mut program = Program::new((), |(), ()| (), view, Theme::dark());
            program.resize(Size::new(60.0, 60.0), &mut text);
            let place = Point::new(5.0, 5.0);

            program.handle(InputEvent::PointerPressed(place), &mut text);
            program.handle(InputEvent::PointerReleased(place), &mut text);

            assert_eq!(program.focused.is_some(), has_focus, "{is_skipped}");
        }
    }

    /// A drag that is at `point`, without where it began.
    fn spot(point: Point) -> crate::element::Drag {
        crate::element::Drag::At(Area {
            from: point,
            to: point,
            size: Size::ZERO,
        })
    }

    /// Returns `drag` without where it began.
    fn only_end(drag: crate::element::Drag) -> crate::element::Drag {
        match drag {
            crate::element::Drag::At(area) => spot(area.to),
            along @ crate::element::Drag::Along(_) => along,
        }
    }

    /// What a drag tells the app (see [`Element::on_drag`]).
    mod drags {
        use super::*;
        use crate::element::{Adjust, Drag, Pick};
        use crate::widget::Slider;

        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Msg {
            Preview(Drag),
            Change(Drag),
            Cancelled,
            LeftPage,
            Show(Shape),
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Kind {
            Slider,
            Pick,
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Shape {
            Alone,
            /// Another element before the dragged one, which keeps its place.
            Renumbered,
            Removed,
            /// A button where the dragged element was, with its number.
            Replaced,
            /// Another element that previews, in the same place.
            OtherKey,
        }

        struct Board {
            shape: Shape,
            sent: Vec<Msg>,
        }

        const BOTH: [Kind; 2] = [Kind::Slider, Kind::Pick];

        fn target(kind: Kind, previews: bool) -> Element<Msg> {
            let block = Element::leaf(Block)
                .key("target")
                .width(Length::Fill)
                .height(Length::Fixed(40.0));
            let block = match kind {
                Kind::Slider => block.on_adjust(|adjust| {
                    let fraction = match adjust {
                        Adjust::To(fraction) => fraction,
                        _ => -1.0,
                    };
                    Some(Msg::Change(Drag::Along(fraction)))
                }),
                Kind::Pick => block.on_pick(|pick| {
                    let point = match pick {
                        Pick::Area(area) => area.to,
                        _ => Point::new(-1.0, -1.0),
                    };
                    Some(Msg::Change(spot(point)))
                }),
            };
            if previews {
                block.on_drag(|drag| Some(Msg::Preview(only_end(drag))), Msg::Cancelled)
            } else {
                block
            }
        }

        fn program(kind: Kind, previews: bool) -> (Program<Board, Msg>, RecordingCanvas) {
            let mut text = RecordingCanvas::new();
            let board = Board {
                shape: Shape::Alone,
                sent: Vec::new(),
            };
            let update = |board: &mut Board, msg| match msg {
                Msg::Show(shape) => board.shape = shape,
                msg => board.sent.push(msg),
            };
            let view = move |board: &Board| {
                let first = Element::leaf(Block)
                    .height(Length::Fixed(0.0))
                    .on_click(Msg::LeftPage);
                let children = match board.shape {
                    Shape::Alone => vec![target(kind, previews)],
                    Shape::Renumbered => vec![first, target(kind, previews)],
                    Shape::Removed => vec![],
                    Shape::OtherKey => vec![target(kind, previews).key("other")],
                    Shape::Replaced => vec![
                        Element::leaf(Block)
                            .width(Length::Fill)
                            .height(Length::Fixed(40.0))
                            .on_click(Msg::LeftPage),
                    ],
                };
                Element::column(children).on_escape(Msg::LeftPage)
            };
            let mut program = Program::new(board, update, view, Theme::dark());
            program.resize(Size::new(100.0, 100.0), &mut text);
            (program, text)
        }

        /// The value of `kind` with the mouse at `x`, half way down.
        fn at(kind: Kind, x: f32) -> Drag {
            match kind {
                Kind::Slider => Drag::Along(x / 100.0),
                Kind::Pick => spot(Point::new(x / 100.0, 0.5)),
            }
        }

        fn press(x: f32) -> InputEvent {
            InputEvent::PointerPressed(Point::new(x, 20.0))
        }

        fn moved(x: f32) -> InputEvent {
            InputEvent::PointerMoved(Point::new(x, 20.0))
        }

        fn release(x: f32) -> InputEvent {
            InputEvent::PointerReleased(Point::new(x, 20.0))
        }

        /// Presses at 25, lets `interrupt` happen and releases at 50; returns
        /// what the app was told after the preview of the press.
        fn interrupted(
            kind: Kind,
            interrupt: impl FnOnce(&mut Program<Board, Msg>, &mut RecordingCanvas),
        ) -> Vec<Msg> {
            let (mut program, mut text) = program(kind, true);
            program.handle(press(25.0), &mut text);
            interrupt(&mut program, &mut text);
            program.handle(release(50.0), &mut text);
            let mut sent = program.model().sent.clone();
            assert_eq!(sent.remove(0), Msg::Preview(at(kind, 25.0)), "{kind:?}");
            sent
        }

        #[test]
        fn program_drag_previews_the_press_and_every_move_and_changes_once() {
            for kind in BOTH {
                let (mut program, mut text) = program(kind, true);
                for event in [press(25.0), moved(50.0), moved(75.0), release(75.0)] {
                    assert!(program.handle(event, &mut text));
                }
                program.handle(moved(10.0), &mut text);
                let expected = [
                    Msg::Preview(at(kind, 25.0)),
                    Msg::Preview(at(kind, 50.0)),
                    Msg::Preview(at(kind, 75.0)),
                    Msg::Change(at(kind, 75.0)),
                ];
                assert_eq!(program.model().sent, expected, "{kind:?}");
            }
        }

        #[test]
        fn program_drag_ended_by_escape_is_cancelled_and_nothing_else_happens() {
            for kind in BOTH {
                let sent = interrupted(kind, |program, text| {
                    assert!(program.handle(InputEvent::Key(Key::Escape), text));
                });
                assert_eq!(sent, [Msg::Cancelled], "{kind:?}");
            }
        }

        #[test]
        fn program_drag_ignores_the_keys_that_change_a_value() {
            let keys = [
                Key::Left,
                Key::Right,
                Key::Up,
                Key::Down,
                Key::PageUp,
                Key::PageDown,
                Key::Home,
                Key::End,
                Key::Activate,
                Key::Space,
                Key::Backspace,
            ];
            for kind in BOTH {
                let sent = interrupted(kind, |program, text| {
                    for key in keys {
                        assert!(!program.handle(InputEvent::Key(key), text), "{key:?}");
                        assert!(!program.handle(InputEvent::KeyRepeat(key), text));
                    }
                });
                assert_eq!(sent, [Msg::Change(at(kind, 50.0))], "{kind:?}");
            }
        }

        #[test]
        fn program_drag_is_cancelled_when_the_press_is_taken_away() {
            for kind in BOTH {
                for event in [InputEvent::PointerCancelled, InputEvent::FocusLost] {
                    let sent = interrupted(kind, |program, text| {
                        assert!(program.handle(event, text));
                        program.handle(event, text);
                    });
                    assert_eq!(sent, [Msg::Cancelled], "{kind:?} {event:?}");
                }
            }
        }

        #[test]
        fn program_drag_is_cancelled_when_a_resize_moves_the_element() {
            for kind in BOTH {
                let sent = interrupted(kind, |program, text| {
                    program.resize(Size::new(80.0, 100.0), text);
                });
                assert_eq!(sent, [Msg::Cancelled], "{kind:?}");
            }
        }

        #[test]
        fn program_drag_goes_on_when_a_rebuild_renumbers_the_elements() {
            for kind in BOTH {
                let sent = interrupted(kind, |program, text| {
                    program.dispatch(Msg::Show(Shape::Renumbered), text);
                    program.handle(moved(40.0), text);
                });
                let expected = [Msg::Preview(at(kind, 40.0)), Msg::Change(at(kind, 50.0))];
                assert_eq!(sent, expected, "{kind:?}");
            }
        }

        #[test]
        fn program_drag_is_cancelled_when_a_rebuild_takes_the_element() {
            for kind in BOTH {
                for shape in [Shape::Removed, Shape::Replaced, Shape::OtherKey] {
                    let sent = interrupted(kind, |program, text| {
                        program.dispatch(Msg::Show(shape), text);
                        program.handle(moved(40.0), text);
                    });
                    assert_eq!(sent, [Msg::Cancelled], "{kind:?} {shape:?}");
                }
            }
        }

        #[test]
        fn program_drag_is_cancelled_by_a_press_without_a_release() {
            for kind in BOTH {
                let sent = interrupted(kind, |program, text| {
                    program.handle(press(40.0), text);
                });
                let expected = [
                    Msg::Cancelled,
                    Msg::Preview(at(kind, 40.0)),
                    Msg::Change(at(kind, 50.0)),
                ];
                assert_eq!(sent, expected, "{kind:?}");
            }
        }

        /// A real slider with eleven positions whose preview moves it, as an
        /// app does; the model is its position and what the drag told.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a position from 0 to 10"
        )]
        fn slider_program(position: usize) -> (Program<(usize, Vec<Told>), Told>, RecordingCanvas) {
            let mut text = RecordingCanvas::new();
            let update = |board: &mut (usize, Vec<Told>), told: Told| {
                if let Told::Preview(position) | Told::Change(position) = told {
                    board.0 = position;
                }
                board.1.push(told);
            };
            let view = |board: &(usize, Vec<Told>)| {
                let slider = Element::from(Slider::new(board.0, 11, Told::Change));
                let preview = |drag| match drag {
                    Drag::Along(fraction) => {
                        Some(Told::Preview((fraction * 10.0).round() as usize))
                    }
                    Drag::At(_) => None,
                };
                Element::column(vec![slider.on_drag(preview, Told::Cancelled)])
            };
            let mut program = Program::new((position, Vec::new()), update, view, Theme::dark());
            program.resize(Size::new(100.0, 100.0), &mut text);
            (program, text)
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Told {
            Preview(usize),
            Change(usize),
            Cancelled,
        }

        #[test]
        fn program_drag_of_a_slider_that_follows_the_preview_still_changes_once() {
            let (mut program, mut text) = slider_program(5);
            for event in [press(99.0), release(99.0)] {
                program.handle(event, &mut text);
            }
            assert_eq!(program.model().1, [Told::Preview(10), Told::Change(10)]);
        }

        #[test]
        fn program_drag_of_a_slider_released_where_it_started_is_cancelled() {
            let (mut program, mut text) = slider_program(10);
            for event in [press(0.0), moved(100.0), release(100.0)] {
                program.handle(event, &mut text);
            }
            let expected = [Told::Preview(0), Told::Preview(10), Told::Cancelled];
            assert_eq!(program.model().1, expected);
        }

        #[test]
        fn program_drag_whose_pick_makes_nothing_of_the_release_is_cancelled() {
            let mut text = RecordingCanvas::new();
            let update = |sent: &mut Vec<Msg>, msg| sent.push(msg);
            let view = |_: &Vec<Msg>| {
                let part = Element::leaf(Block)
                    .width(Length::Fill)
                    .height(Length::Fixed(40.0))
                    .on_pick(|_| None)
                    .on_drag(|drag| Some(Msg::Preview(only_end(drag))), Msg::Cancelled);
                Element::column(vec![part])
            };
            let mut program = Program::new(Vec::new(), update, view, Theme::dark());
            program.resize(Size::new(100.0, 100.0), &mut text);
            for event in [press(25.0), release(25.0)] {
                program.handle(event, &mut text);
            }
            assert_eq!(program.model().last(), Some(&Msg::Cancelled));
            assert_eq!(program.model().len(), 2);
        }

        #[test]
        fn program_drag_takes_no_typed_characters() {
            let mut text = RecordingCanvas::new();
            let update = |sent: &mut Vec<Msg>, msg| sent.push(msg);
            let view = |_: &Vec<Msg>| {
                let field = Element::leaf(Block).on_edit(5, 3, |_| Some(Msg::LeftPage));
                Element::column(vec![target(Kind::Slider, true), field])
            };
            let mut program = Program::new(Vec::new(), update, view, Theme::dark());
            program.resize(Size::new(100.0, 100.0), &mut text);
            program.handle(press(25.0), &mut text);
            program.handle(InputEvent::Key(Key::Tab), &mut text);
            assert!(!program.handle(InputEvent::Text('7'), &mut text));
            program.handle(InputEvent::Key(Key::Tab), &mut text);
            assert_eq!(*program.model(), [Msg::Preview(Drag::Along(0.25))]);
        }

        #[test]
        fn program_drag_previews_again_when_the_wheel_scrolls_under_the_mouse() {
            let mut text = RecordingCanvas::new();
            let update = |sent: &mut Vec<Msg>, msg| sent.push(msg);
            let view = |_: &Vec<Msg>| {
                let tall = Element::leaf(Block).height(Length::Fixed(400.0));
                Element::column(vec![target(Kind::Pick, true), tall])
            };
            let mut program = Program::new(Vec::new(), update, view, Theme::dark());
            program.resize(Size::new(100.0, 100.0), &mut text);
            program.handle(press(25.0), &mut text);
            assert!(program.handle(InputEvent::Wheel { notches: -0.25 }, &mut text));
            let y = 0.5 + 0.25 * WHEEL_STEP / 40.0;
            let expected = [
                Msg::Preview(at(Kind::Pick, 25.0)),
                Msg::Preview(spot(Point::new(0.25, y.min(1.0)))),
            ];
            assert_eq!(*program.model(), expected);
        }

        #[test]
        fn program_drag_without_a_preview_tells_only_the_change() {
            for kind in BOTH {
                let (mut program, mut text) = program(kind, false);
                for event in [press(25.0), moved(50.0), release(75.0)] {
                    program.handle(event, &mut text);
                }
                assert_eq!(program.model().sent, [Msg::Change(at(kind, 75.0))]);
                for event in [
                    press(25.0),
                    InputEvent::Key(Key::Right),
                    InputEvent::Key(Key::Escape),
                    release(75.0),
                ] {
                    program.handle(event, &mut text);
                }
                assert_eq!(program.model().sent.len(), 1, "{kind:?}");
            }
        }
    }

    /// A press that ends the typing in a field: using the typed number changes the
    /// page before the element under the mouse gets the press.
    mod press_after_typing {
        use super::*;

        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Msg {
            Typed(u32),
            Preview(Drag),
            Change(Drag),
            Cancelled,
            Clicked(&'static str),
        }

        /// What the typed number does to the elements below the field.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Commit {
            ChangesNothing,
            /// Another button comes before them.
            Inserts,
            RemovesA,
            DisablesA,
            /// Something comes left of them, so they are narrower too.
            Narrows,
        }

        fn block(height: f32) -> Element<Msg> {
            let block = Element::leaf(Block).width(Length::Fill);
            block.height(Length::Fixed(height))
        }

        fn button(name: &'static str) -> Element<Msg> {
            block(40.0).key(name).on_click(Msg::Clicked(name))
        }

        /// A slider or an element with parts to pick, which previews.
        fn dragged(is_slider: bool) -> Element<Msg> {
            let block = block(40.0).key("dragged");
            let block = if is_slider {
                block.on_adjust(|adjust| match adjust {
                    Adjust::To(at) => Some(Msg::Change(Drag::Along(at))),
                    _ => None,
                })
            } else {
                block.on_pick(|pick| match pick {
                    Pick::Area(area) => Some(Msg::Change(spot(area.to))),
                    _ => None,
                })
            };
            block.on_drag(|drag| Some(Msg::Preview(only_end(drag))), Msg::Cancelled)
        }

        /// Types 5 into a field that is 40 high, presses at `press` and releases at
        /// `release`. Below the field are the elements that `below` makes, once the
        /// number is used as `commit` says. Returns what the app was told after the
        /// number.
        fn told(
            commit: Commit,
            below: impl Fn() -> Vec<Element<Msg>> + 'static,
            press: Point,
            moves: &[Point],
            release: Point,
        ) -> Vec<Msg> {
            let mut text = RecordingCanvas::new();
            let update = |sent: &mut Vec<Msg>, msg| sent.push(msg);
            let view = move |sent: &Vec<Msg>| {
                let field = block(40.0).key("field").on_edit(1, 3, |edit| match edit {
                    Edit::Commit(value) => Some(Msg::Typed(value)),
                    Edit::Step(_) => None,
                });
                let mut below = below();
                let mut left = Vec::new();
                if !sent.is_empty() {
                    match commit {
                        Commit::ChangesNothing => {}
                        Commit::Inserts => below.insert(0, button("new")),
                        Commit::RemovesA => drop(below.remove(0)),
                        Commit::DisablesA => below[0] = block(40.0).key("a"),
                        Commit::Narrows => {
                            left.push(block(40.0).width(Length::Fixed(20.0)));
                            below.insert(0, block(10.0));
                        }
                    }
                }
                left.push(Element::column(below).width(Length::Fill));
                Element::column(vec![field, Element::row(left).align(Align::Start)])
            };
            let mut program = Program::new(Vec::new(), update, view, Theme::dark());
            program.resize(Size::new(100.0, 300.0), &mut text);
            let field = Point::new(50.0, 20.0);
            program.handle(InputEvent::PointerPressed(field), &mut text);
            program.handle(InputEvent::PointerReleased(field), &mut text);
            program.handle(InputEvent::Text('5'), &mut text);
            program.handle(InputEvent::PointerPressed(press), &mut text);
            for &at in moves {
                program.handle(InputEvent::PointerMoved(at), &mut text);
            }
            program.handle(InputEvent::PointerReleased(release), &mut text);
            let mut sent = program.model().clone();
            assert_eq!(sent.remove(0), Msg::Typed(5), "{commit:?}");
            sent
        }

        fn buttons() -> Vec<Element<Msg>> {
            vec![button("a"), button("b"), button("c")]
        }

        const ON_A: Point = Point::new(50.0, 60.0);
        const ON_B: Point = Point::new(50.0, 100.0);

        #[test]
        fn program_press_counts_for_what_stood_there_before_the_typed_number_was_used() {
            for (at, name) in [(ON_A, "a"), (ON_B, "b")] {
                for commit in [Commit::ChangesNothing, Commit::Inserts, Commit::Narrows] {
                    let sent = told(commit, buttons, at, &[], at);
                    assert_eq!(sent, [Msg::Clicked(name)], "{commit:?}");
                }
            }
            // What stood before it is gone, so it moved up.
            for commit in [Commit::RemovesA, Commit::DisablesA] {
                let sent = told(commit, buttons, ON_B, &[], ON_B);
                assert_eq!(sent, [Msg::Clicked("b")], "{commit:?}");
            }
        }

        #[test]
        fn program_press_on_what_the_typed_number_removes_or_disables_does_nothing() {
            for commit in [Commit::RemovesA, Commit::DisablesA] {
                assert_eq!(told(commit, buttons, ON_A, &[], ON_A), [], "{commit:?}");
            }
            // Nothing stood there, and then the last button does.
            let below = Point::new(50.0, 180.0);
            assert_eq!(told(Commit::Inserts, buttons, below, &[], below), []);
        }

        /// What was picked: how many numbers the app had as the picker was made, and where.
        type Picked = (usize, Area);

        /// Types 5 into a field if `types`, then draws a frame across what is below it.
        fn picked(types: bool) -> Vec<Picked> {
            let mut text = RecordingCanvas::new();
            let update = |(numbers, picked): &mut (usize, Vec<Picked>), msg| match msg {
                Ok(pick) => picked.push(pick),
                Err(()) => *numbers += 1,
            };
            let view = |&(numbers, _): &(usize, Vec<Picked>)| {
                let part = |height| {
                    let part = Element::leaf(Block).width(Length::Fill);
                    part.height(Length::Fixed(height))
                };
                let field = part(40.0).key("field").on_edit(1, 3, |_| Some(Err(())));
                let map = part(100.0).key("map").on_pick(move |pick| match pick {
                    Pick::Area(area) => Some(Ok((numbers, area))),
                    _ => None,
                });
                Element::column(vec![field, map])
            };
            let mut program = Program::new((0, Vec::new()), update, view, Theme::dark());
            program.resize(Size::new(100.0, 140.0), &mut text);
            let field = Point::new(50.0, 20.0);
            program.handle(InputEvent::PointerPressed(field), &mut text);
            program.handle(InputEvent::PointerReleased(field), &mut text);
            if types {
                program.handle(InputEvent::Text('5'), &mut text);
            }
            // The second frame finds no typed number.
            for _ in 0..2 {
                let (from, to) = (Point::new(25.0, 65.0), Point::new(75.0, 115.0));
                program.handle(InputEvent::PointerPressed(from), &mut text);
                program.handle(InputEvent::PointerMoved(to), &mut text);
                program.handle(InputEvent::PointerReleased(to), &mut text);
            }
            program.model().1.clone()
        }

        #[test]
        fn program_picks_what_was_seen_before_the_typed_number_was_used() {
            let area = Area {
                from: Point::new(0.25, 0.25),
                to: Point::new(0.75, 0.75),
                size: Size::new(100.0, 100.0),
            };

            assert_eq!(picked(true), [(0, area), (1, area)]);
            assert_eq!(picked(false), [(0, area), (0, area)]);
        }

        #[test]
        fn program_release_beside_where_the_moved_element_was_pressed_does_not_click() {
            // "new" and "b" stand there now.
            for release in [Point::new(50.0, 60.0), Point::new(50.0, 140.0)] {
                assert_eq!(told(Commit::Inserts, buttons, ON_B, &[], release), []);
            }
        }

        #[test]
        fn program_press_on_an_element_without_a_key_counts_only_where_it_stayed() {
            let unnamed = || {
                let button = |name| block(40.0).on_click(Msg::Clicked(name));
                vec![button("a"), button("b")]
            };
            let sent = told(Commit::ChangesNothing, unnamed, ON_B, &[], ON_B);
            assert_eq!(sent, [Msg::Clicked("b")]);
            assert_eq!(told(Commit::Narrows, unnamed, ON_B, &[], ON_B), []);
        }

        #[test]
        fn program_drag_of_an_element_that_the_typed_number_moves_starts_where_it_was_pressed() {
            let commits = [Commit::ChangesNothing, Commit::Inserts, Commit::Narrows];
            for (is_slider, commit) in [true, false]
                .into_iter()
                .flat_map(|is_slider| commits.map(|commit| (is_slider, commit)))
            {
                let below = move || vec![dragged(is_slider)];
                let at = |x: f32| Point::new(x, 60.0);
                let sent = told(commit, below, at(25.0), &[at(50.0)], at(75.0));
                let value = |x: f32| {
                    if is_slider {
                        Drag::Along(x)
                    } else {
                        spot(Point::new(x, 0.5))
                    }
                };
                let expected = [
                    Msg::Preview(value(0.25)),
                    Msg::Preview(value(0.5)),
                    Msg::Change(value(0.75)),
                ];
                assert_eq!(sent, expected, "slider {is_slider}, {commit:?}");
            }
        }
    }

    /// What [`keys_program`] shows.
    #[derive(Debug, Default)]
    struct Keys {
        /// How many picks it was told of; each one adds a line above the drawing.
        picks: u16,
        /// A pick turns to another page.
        turns_pages: bool,
        enabled: bool,
        /// Lights that stay as they are for this long.
        lights: Option<Duration>,
    }

    /// Returns a program with one button, 50 x 50, which is another one after every click
    /// if it `changes`.
    fn button_program(changes: bool) -> (Program<u32, Msg>, RecordingCanvas) {
        let view = move |clicks: &u32| {
            let button = Element::leaf(Block).on_click(Msg::Add(1));
            button.key(if changes { *clicks } else { 0 })
        };
        let mut text = RecordingCanvas::new();
        let update = |clicks: &mut u32, _| *clicks += 1;
        let mut program = Program::new(0, update, view, Theme::dark());
        program.resize(Size::new(200.0, 200.0), &mut text);
        (program, text)
    }

    #[test]
    fn second_click_of_a_double_click_does_nothing_on_another_element() {
        let (mut program, mut text) = button_program(true);
        let at = Point::new(10.0, 10.0);
        let time = DoubleClick::default().time;

        click(&mut program, &mut text, at);
        assert_eq!(*program.model(), 1);
        // However often, until there is a pause.
        for _ in 0..3 {
            program.advance(time);
            click(&mut program, &mut text, at);
            click(&mut program, &mut text, Point::new(12.0, 8.0));
            assert_eq!(*program.model(), 1);
        }

        program.advance(time + millis(1));
        click(&mut program, &mut text, at);
        assert_eq!(*program.model(), 2);
        click(&mut program, &mut text, Point::new(13.0, 10.0));
        assert_eq!(*program.model(), 3, "another place");
    }

    #[test]
    fn every_quick_click_on_the_same_element_counts() {
        let (mut program, mut text) = button_program(false);

        for expected in 1..5 {
            click(&mut program, &mut text, Point::new(10.0, 10.0));
            assert_eq!(*program.model(), expected);
        }
    }

    #[test]
    fn quick_click_after_the_user_scrolled_is_meant() {
        let view = |_: &u32| {
            let block = |key| {
                let block = Element::leaf(Block).height(Length::Fixed(300.0));
                block.on_click(Msg::Add(1)).key(key)
            };
            Element::column(vec![block("above"), block("below")])
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(0, |clicks: &mut u32, _| *clicks += 1, view, Theme::dark());
        program.resize(Size::new(200.0, 200.0), &mut text);
        let at = Point::new(10.0, 10.0);
        let wheel = InputEvent::Wheel { notches: -100.0 };

        click(&mut program, &mut text, at);
        program.handle(wheel, &mut text);
        click(&mut program, &mut text, at);
        assert_eq!(*program.model(), 2);

        // Where nothing can be scrolled the wheel changes nothing.
        let (mut program, mut text) = button_program(true);
        click(&mut program, &mut text, at);
        program.handle(wheel, &mut text);
        click(&mut program, &mut text, at);
        assert_eq!(*program.model(), 1);
    }

    #[test]
    fn double_click_is_what_windows_says() {
        let (mut program, mut text) = button_program(true);
        program.set_double_click(DoubleClick {
            time: millis(100),
            area: Size::new(20.0, 0.0),
        });

        click(&mut program, &mut text, Point::new(10.0, 10.0));
        click(&mut program, &mut text, Point::new(20.0, 10.0));
        assert_eq!(*program.model(), 1);
        click(&mut program, &mut text, Point::new(10.0, 11.0));
        assert_eq!(*program.model(), 2);
        // Nothing moved meanwhile, so only the window knows the time.
        program.catch_up(millis(101));
        click(&mut program, &mut text, Point::new(10.0, 11.0));
        assert_eq!(*program.model(), 3);
        program.catch_up(millis(201));
        click(&mut program, &mut text, Point::new(10.0, 11.0));
        assert_eq!(*program.model(), 3);
    }

    /// Returns a program with a drawing of two keys of 100 x 100 side by side, with
    /// the arrow keys at the first one.
    fn keys_program(model: Keys) -> (Program<Keys, ()>, RecordingCanvas) {
        let view = |keys: &Keys| {
            let key = |x, key| {
                let part = MapPart::new(Rect::new(x, 0.0, 1.0, 1.0), "");
                part.pressed_by(Some(key))
            };
            let parts = vec![key(0.0, FIRST), key(1.0, SECOND)];
            let mut map = PartMap::new(Size::new(2.0, 1.0), parts)
                .cursor(Some(0))
                .enabled(keys.enabled);
            if let Some(stay) = keys.lights {
                let lights = move |_| MapLights {
                    colors: Vec::new(),
                    next_in: Some(stay),
                };
                map = map.moving(lights);
            }
            let above = (0..keys.picks).map(|_| Element::leaf(Block));
            let mut lines: Vec<_> = above.collect();
            lines.push(map.on_pick(|_| Some(())).key("map"));
            let page = if keys.turns_pages { keys.picks } else { 0 };
            Element::column(lines).key(page)
        };
        let update = |keys: &mut Keys, ()| keys.picks += 1;
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(model, update, view, Theme::dark());
        program.resize(Size::new(200.0, 400.0), &mut text);
        (program, text)
    }

    fn enabled_keys() -> Keys {
        Keys {
            enabled: true,
            ..Keys::default()
        }
    }

    /// Returns how far the faces of the two keys are below their places.
    fn sunk(program: &Program<Keys, ()>) -> [f32; 2] {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        let top = program.root().children().last().unwrap().rect().y;
        let face = |x: f32| {
            let mut faces = canvas.calls().iter().filter_map(|call| match call {
                DrawCall::FillRect { rect, .. } if (rect.x - x).abs() < 0.1 => Some(*rect),
                _ => None,
            });
            let face = faces.next_back().unwrap();
            assert_eq!((face.width, face.height), (98.0, 98.0));
            face.y - top - 1.0
        };
        [face(1.0), face(101.0)]
    }

    /// Clicks the second key, where it is now.
    fn click_key(program: &mut Program<Keys, ()>, text: &mut RecordingCanvas) {
        let map = program.root().children().last().unwrap().rect();
        let point = Point::new(150.0, map.y + 50.0);
        program.handle(InputEvent::PointerPressed(point), text);
        program.handle(InputEvent::PointerReleased(point), text);
    }

    const fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    #[test]
    fn program_sinks_a_clicked_key_for_at_most_150_ms() {
        let (mut program, mut text) = keys_program(enabled_keys());

        click_key(&mut program, &mut text);

        assert_eq!(sunk(&program), [0.0, 2.0]);
        let back_in = program.next_picture().unwrap();
        assert!(back_in <= millis(150), "{back_in:?}");
        program.advance(back_in);
        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn map_ignores_a_key_that_is_held_for_something_else() {
        let view = |picks: &u32| {
            let part = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "");
            let map = PartMap::new(Size::new(1.0, 1.0), vec![part]).cursor(Some(0));
            let map = map.on_pick(|_| Some(())).ignores_keys([Some(FIRST), None]);
            Element::column(vec![map.key("map")]).key(*picks == u32::MAX)
        };
        let update = |picks: &mut u32, ()| *picks += 1;
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(0, update, view, Theme::dark());
        program.resize(Size::new(200.0, 400.0), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        let down = |key| InputEvent::Held(HeldKey::Down(key));

        program.handle(down(FIRST), &mut text);
        for key in [Key::Space, Key::Activate, Key::Left, Key::Home, Key::Escape] {
            program.handle(InputEvent::Key(key), &mut text);
            program.handle(InputEvent::KeyRepeat(key), &mut text);
        }
        assert_eq!(*program.model(), 0);

        // Another key works, also while the first one is held.
        program.handle(down(SECOND), &mut text);
        program.handle(InputEvent::Key(Key::Space), &mut text);
        assert_eq!(*program.model(), 1);

        program.handle(down(FIRST), &mut text);
        assert!(program.handle(InputEvent::Key(Key::Tab), &mut text));
    }

    #[test]
    fn page_hears_only_that_the_keys_it_names_were_held_together() {
        let view = |heard: &u32| {
            let scene = Element::leaf(Block).on_held_together([Some(FIRST), Some(SECOND)], 1);
            let without_place = Element::leaf(Block).on_held_together([Some(FIRST), None], 100);
            Element::column(vec![without_place, Element::column(vec![scene])]).key(*heard)
        };
        let mut text = RecordingCanvas::new();
        let update = |heard: &mut u32, msg: u32| *heard += msg;
        let mut program = Program::new(0, update, view, Theme::dark());
        program.resize(Size::new(200.0, 400.0), &mut text);
        let held = |change| InputEvent::Held(change);

        program.handle(held(HeldKey::Down(FIRST)), &mut text);
        program.handle(held(HeldKey::Down(SECOND)), &mut text);
        let others = HeldKey::Together([FIRST, FIRST]);
        assert!(!program.handle(held(others), &mut text));
        assert_eq!(*program.model(), 0);

        for (heard, keys) in [(1, [FIRST, SECOND]), (2, [SECOND, FIRST])] {
            assert!(program.handle(held(HeldKey::Together(keys)), &mut text));
            assert_eq!(*program.model(), heard);
        }
        // Which keys are down is told by the other changes alone.
        assert_eq!(program.held.keys(), [FIRST, SECOND]);
    }

    #[test]
    fn keys_count_as_held_together_only_since_the_page_asks_for_them() {
        // Whether the page asks, its number, and how often it was told.
        type Asks = (bool, u64, u32);
        let view = |&(asks, number, _): &Asks| {
            let scene = Element::leaf(Block);
            if asks {
                let scene = scene.on_held_together([Some(FIRST), Some(SECOND)], None);
                scene.held_together_since(number)
            } else {
                scene
            }
        };
        let update = |model: &mut Asks, msg: Option<(bool, u64)>| match msg {
            Some((asks, number)) => (model.0, model.1) = (asks, number),
            None => model.2 += 1,
        };
        // What the page asks, one after another, while the keys are down.
        let told = |before: (bool, u64), meanwhile: &[(bool, u64)], lost: Option<HeldKey>| {
            let mut text = RecordingCanvas::new();
            let model = (before.0, before.1, 0);
            let mut program = Program::new(model, update, view, Theme::dark());
            program.resize(Size::new(200.0, 400.0), &mut text);
            let mut held = |program: &mut Program<Asks, _>, change| {
                program.handle(InputEvent::Held(change), &mut text);
            };
            held(&mut program, HeldKey::Down(FIRST));
            for &asks in meanwhile {
                program.dispatch(Some(asks), &mut RecordingCanvas::new());
            }
            held(&mut program, HeldKey::Down(SECOND));
            if let Some(lost) = lost {
                held(&mut program, lost);
            }
            let up = |key| HeldKey::Up {
                key,
                after: millis(500),
            };
            held(&mut program, up(FIRST));
            held(&mut program, HeldKey::Together([SECOND, FIRST]));
            held(&mut program, up(SECOND));
            let first = program.model().2;
            // They count the next time in any case, if the page asks.
            held(&mut program, HeldKey::Down(SECOND));
            held(&mut program, HeldKey::Down(FIRST));
            held(&mut program, up(SECOND));
            held(&mut program, HeldKey::Together([FIRST, SECOND]));
            [first, program.model().2 - first]
        };

        assert_eq!(told((true, 1), &[], None), [1, 1]);
        assert_eq!(told((true, 1), &[(true, 1)], None), [1, 1], "the same page");
        assert_eq!(told((false, 1), &[(true, 1)], None), [0, 1], "asks later");
        assert_eq!(told((true, 1), &[(true, 2)], None), [0, 1], "counts anew");
        let stops = [(false, 1), (true, 1)];
        assert_eq!(told((true, 1), &stops, None), [0, 1], "stopped meanwhile");
        assert_eq!(told((true, 1), &[(false, 1)], None), [0, 0], "asks no more");
        for lost in [HeldKey::NeverDown(FIRST), HeldKey::AllLost] {
            assert_eq!(told((true, 1), &[], Some(lost)), [0, 1]);
        }
    }

    #[test]
    fn program_sinks_the_key_at_the_arrow_keys_for_space() {
        let (mut program, mut text) = keys_program(enabled_keys());
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        program.handle(InputEvent::Key(Key::Space), &mut text);

        assert_eq!(sunk(&program), [2.0, 0.0]);
        program.advance(millis(150));
        assert_eq!(sunk(&program), [0.0, 0.0]);
    }

    #[test]
    fn program_starts_over_with_a_second_click() {
        let (mut program, mut text) = keys_program(enabled_keys());
        click_key(&mut program, &mut text);
        program.advance(millis(100));

        click_key(&mut program, &mut text);
        program.advance(millis(100));

        assert_eq!(sunk(&program), [0.0, 2.0]);
        program.advance(millis(50));
        assert_eq!(sunk(&program), [0.0, 0.0]);
    }

    #[test]
    fn program_sinks_no_key_of_a_disabled_drawing() {
        let (mut program, mut text) = keys_program(Keys::default());

        click_key(&mut program, &mut text);

        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_drops_the_click_when_the_page_changes() {
        let (mut program, mut text) = keys_program(Keys {
            turns_pages: true,
            ..enabled_keys()
        });

        click_key(&mut program, &mut text);

        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_drops_the_click_when_the_window_loses_the_focus() {
        let (mut program, mut text) = keys_program(enabled_keys());
        click_key(&mut program, &mut text);

        assert!(program.handle(InputEvent::FocusLost, &mut text));

        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_does_not_let_a_click_wait_for_slow_lights() {
        let slow = Duration::from_secs(10);
        let (mut program, mut text) = keys_program(Keys {
            lights: Some(slow),
            ..enabled_keys()
        });
        assert_eq!(program.next_picture(), Some(slow));

        click_key(&mut program, &mut text);

        let back_in = program.next_picture().unwrap();
        assert!(back_in <= millis(150), "{back_in:?}");
        program.advance(back_in);
        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), Some(slow));
    }

    #[test]
    fn program_sinks_no_key_without_animations() {
        let (mut program, mut text) = keys_program(enabled_keys());
        click_key(&mut program, &mut text);

        program.set_animations(false);
        assert_eq!(sunk(&program), [0.0, 0.0]);
        click_key(&mut program, &mut text);

        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    /// The keys of [`keys_program`] on the keyboard, and one that is on no drawing.
    const FIRST: ScanCode = ScanCode::new(1);
    const SECOND: ScanCode = ScanCode::extended(1);
    const ELSEWHERE: ScanCode = ScanCode::new(3);

    fn down(key: ScanCode) -> InputEvent {
        InputEvent::Held(HeldKey::Down(key))
    }

    fn up(key: ScanCode, after: u64) -> InputEvent {
        let after = millis(after);
        InputEvent::Held(HeldKey::Up { key, after })
    }

    #[test]
    fn program_holds_the_keys_down_that_the_user_holds() {
        // Also on a drawing on which nothing can be picked.
        for keys in [enabled_keys(), Keys::default()] {
            let (mut program, mut text) = keys_program(keys);

            assert!(program.handle(down(SECOND), &mut text));
            assert_eq!(sunk(&program), [0.0, 2.0]);
            assert!(program.handle(down(FIRST), &mut text));
            assert_eq!(sunk(&program), [2.0, 2.0]);
            // A new view, e.g. because the battery was read.
            program.dispatch((), &mut text);
            assert_eq!(sunk(&program), [2.0, 2.0]);
            assert_eq!(program.next_picture(), None, "no timer while they are held");

            assert!(program.handle(up(SECOND, 500), &mut text));
            assert_eq!(sunk(&program), [2.0, 0.0]);
            assert_eq!(program.next_picture(), None);
            assert_eq!(program.model().picks, 1, "the app hears of nothing");
        }
    }

    #[test]
    fn program_shows_a_short_tap_as_long_as_a_click() {
        let (mut program, mut text) = keys_program(enabled_keys());
        program.handle(down(FIRST), &mut text);

        // It must be painted, as only that starts the timer.
        assert!(program.handle(up(FIRST, 40), &mut text));

        assert_eq!(sunk(&program), [2.0, 0.0]);
        assert_eq!(program.next_picture(), Some(millis(80)));
        program.advance(millis(80));
        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_holds_a_key_that_goes_down_again_after_a_short_tap() {
        let (mut program, mut text) = keys_program(enabled_keys());
        program.handle(down(FIRST), &mut text);
        program.handle(up(FIRST, 40), &mut text);

        program.handle(down(FIRST), &mut text);

        assert_eq!(program.next_picture(), None);
        program.advance(millis(500));
        assert_eq!(sunk(&program), [2.0, 0.0]);
    }

    #[test]
    fn program_paints_nothing_for_a_key_that_no_drawing_in_view_has() {
        let (mut program, mut text) = keys_program(enabled_keys());
        program.handle(down(FIRST), &mut text);
        for event in [down(ELSEWHERE), up(ELSEWHERE, 10), up(SECOND, 10)] {
            assert!(!program.handle(event, &mut text));
            assert_eq!(program.next_picture(), None);
        }

        // A window so low that the drawing is out of view.
        let (mut program, mut text) = keys_program(Keys {
            picks: 5,
            ..enabled_keys()
        });
        program.resize(Size::new(200.0, 50.0), &mut text);
        assert!(!program.handle(down(FIRST), &mut text));
        assert!(!program.handle(up(FIRST, 10), &mut text));
        assert_eq!(program.next_picture(), None);
        program.handle(down(FIRST), &mut text);
        program.resize(Size::new(200.0, 400.0), &mut text);
        assert_eq!(sunk(&program), [2.0, 0.0], "it comes into view held");
    }

    #[test]
    fn program_lets_all_keys_go_with_the_focus_and_when_they_are_lost() {
        for event in [InputEvent::FocusLost, InputEvent::Held(HeldKey::AllLost)] {
            let (mut program, mut text) = keys_program(enabled_keys());
            program.handle(down(FIRST), &mut text);
            program.handle(down(SECOND), &mut text);
            program.handle(up(SECOND, 10), &mut text);

            assert!(program.handle(event, &mut text));

            assert_eq!(sunk(&program), [0.0, 0.0]);
            assert_eq!(program.next_picture(), None);
            assert!(!program.handle(event, &mut text));
        }
    }

    #[test]
    fn program_brings_a_key_up_at_once_that_nobody_pressed() {
        let (mut program, mut text) = keys_program(enabled_keys());
        program.handle(down(FIRST), &mut text);

        program.handle(InputEvent::Held(HeldKey::NeverDown(FIRST)), &mut text);

        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_keeps_a_key_down_that_nobody_let_go() {
        for after in [10, 500] {
            let (mut program, mut text) = keys_program(enabled_keys());
            program.handle(down(FIRST), &mut text);
            program.handle(up(FIRST, after), &mut text);

            program.handle(InputEvent::Held(HeldKey::NeverUp(FIRST)), &mut text);
            program.advance(millis(1000));

            assert_eq!(sunk(&program), [2.0, 0.0]);
            program.handle(up(FIRST, 1500), &mut text);
            assert_eq!(sunk(&program), [0.0, 0.0]);
        }
    }

    #[test]
    fn program_keeps_a_held_key_down_after_a_click_on_it() {
        let (mut program, mut text) = keys_program(enabled_keys());
        program.handle(down(SECOND), &mut text);

        click_key(&mut program, &mut text);
        program.advance(millis(150));

        assert_eq!(sunk(&program), [0.0, 2.0]);
        program.handle(up(SECOND, 500), &mut text);
        assert_eq!(sunk(&program), [0.0, 0.0]);
    }

    #[test]
    fn program_shows_held_keys_without_animations_but_no_longer_than_they_are_held() {
        let (mut program, mut text) = keys_program(enabled_keys());
        program.handle(down(FIRST), &mut text);
        program.handle(down(SECOND), &mut text);
        program.handle(up(SECOND, 10), &mut text);
        assert_eq!(sunk(&program), [2.0, 2.0]);

        program.set_animations(false);

        // No timer would bring the tap up.
        assert_eq!(sunk(&program), [2.0, 0.0]);
        assert_eq!(program.next_picture(), None);
        assert!(program.handle(up(FIRST, 10), &mut text));
        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert!(program.handle(down(SECOND), &mut text));
        assert_eq!(sunk(&program), [0.0, 2.0]);
        assert!(program.handle(up(SECOND, 10), &mut text));
        assert_eq!(sunk(&program), [0.0, 0.0]);
        assert_eq!(program.next_picture(), None);
    }

    /// What a page that takes every key was told.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TakenMsg {
        Clicked,
        Start,
        Key(RawKey),
        Over,
    }

    /// Returns a program with a drawing of a keyboard and a button. The model says whether
    /// it takes every key, and what it was told since.
    fn taking_program() -> (Program<(bool, Vec<TakenMsg>), TakenMsg>, RecordingCanvas) {
        let view = |(takes, _): &(bool, Vec<TakenMsg>)| {
            let part = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "");
            let map = PartMap::new(Size::new(1.0, 1.0), vec![part.pressed_by(Some(FIRST))]);
            let button = Element::leaf(Block)
                .on_click(TakenMsg::Clicked)
                .key("button");
            let page = Element::column(vec![map.into(), button]);
            if *takes {
                page.on_raw_key(TakenMsg::Key, Duration::from_secs(60), TakenMsg::Over)
            } else {
                page
            }
        };
        let update = |(takes, told): &mut (bool, Vec<TakenMsg>), msg| match msg {
            TakenMsg::Start => *takes = true,
            TakenMsg::Over => *takes = false,
            _ => told.push(msg),
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new((false, Vec::new()), update, view, Theme::dark());
        program.resize(Size::new(200.0, 400.0), &mut text);
        (program, text)
    }

    #[test]
    fn page_that_takes_every_key_gets_it_as_that_alone() {
        let (mut program, mut text) = taking_program();
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        let focus = program.focused;
        assert!(focus.is_some());
        let raw = RawKey {
            key: FIRST,
            change: RawKeyChange::Down,
            at: Instant::now(),
        };
        assert!(!program.handle(InputEvent::RawKey(raw), &mut text));
        assert!(!program.handle(InputEvent::RawKeysOver, &mut text));
        program.handle(down(FIRST), &mut text);
        assert!(program.is_key_down(FIRST));

        program.dispatch(TakenMsg::Start, &mut text);

        assert_eq!(program.longest_raw_keys(), Some(Duration::from_secs(60)));
        assert!(!program.is_key_down(FIRST), "nobody tells when it comes up");
        for event in [
            InputEvent::Key(Key::Activate),
            InputEvent::KeyRepeat(Key::Space),
            InputEvent::Key(Key::Tab),
            InputEvent::Key(Key::Escape),
            InputEvent::Text('1'),
            down(FIRST),
        ] {
            assert!(!program.handle(event, &mut text));
        }
        assert_eq!(program.focused, focus);
        assert!(!program.is_key_down(FIRST));
        assert!(program.handle(InputEvent::RawKey(raw), &mut text));
        assert_eq!(program.model().1, [TakenMsg::Key(raw)]);

        assert!(program.handle(InputEvent::RawKeysOver, &mut text));

        assert!(!program.takes_raw_keys());
        program.handle(InputEvent::Key(Key::Activate), &mut text);
        assert_eq!(program.model().1.last(), Some(&TakenMsg::Clicked));
    }

    #[test]
    fn debug_output_of_held_keys_shows_no_key() {
        let (mut program, mut text) = keys_program(enabled_keys());
        let key = ScanCode::new(77);
        program.handle(down(key), &mut text);
        let map = PartMap::new(
            Size::new(1.0, 1.0),
            vec![MapPart::new(Rect::default(), "").pressed_by(Some(key))],
        );

        let raw = RawKey {
            key,
            change: RawKeyChange::Up,
            at: Instant::now(),
        };
        let text = format!(
            "{program:?} {map:?} {:?} {:?} {:?}",
            down(key),
            up(key, 77),
            InputEvent::RawKey(raw)
        );

        assert!(!text.contains("77") && !text.contains("4d"), "{text}");
    }

    /// What [`replay_program`] shows.
    #[derive(Debug, Default)]
    struct Replays {
        number: Option<u64>,
        /// Turned by other messages.
        other: u32,
    }

    /// Something that happens on a page with a replay.
    #[derive(Debug, Clone, Copy)]
    enum ReplayMsg {
        Play(u64),
        Leave,
        Other,
    }

    const REPLAY: Duration = Duration::from_millis(1000);

    /// Returns a program with a key that a replay of a second holds down from 0.25 to
    /// 0.5, and a time line below it.
    fn replay_program() -> (Program<Replays, ReplayMsg>, RecordingCanvas) {
        let view = |replays: &Replays| {
            let key = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "");
            let map = PartMap::new(Size::new(1.0, 1.0), vec![key]).replayed([(0, 0.25..0.5)]);
            let bar = TimeBar {
                row: 0,
                time: 0.25..0.5,
            };
            let line = TimeLine::new(vec!["A".to_owned()], vec![bar]);
            Element::column(vec![map.into(), line.into()]).replay(replays.number.map(|number| {
                Replay {
                    number,
                    length: REPLAY,
                }
            }))
        };
        let update = |replays: &mut Replays, msg| match msg {
            ReplayMsg::Play(number) => replays.number = Some(number),
            ReplayMsg::Leave => replays.number = None,
            ReplayMsg::Other => replays.other += 1,
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(Replays::default(), update, view, Theme::dark());
        program.resize(Size::new(100.0, 400.0), &mut text);
        (program, text)
    }

    /// Returns how far the key is down, and whether a line is on the time line.
    fn replayed(program: &Program<Replays, ReplayMsg>) -> (f32, bool) {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        let mut calls = canvas.calls().iter();
        let key = calls.find_map(|call| match call {
            DrawCall::FillRect { rect, .. } if (rect.height - 98.0).abs() < 0.1 => Some(rect.y),
            _ => None,
        });
        let has_line = calls.any(|call| matches!(call, DrawCall::Line { .. }));
        (key.unwrap() - 1.0, has_line)
    }

    #[test]
    fn program_replays_once_and_needs_no_timer_afterwards() {
        let (mut program, mut text) = replay_program();
        assert_eq!(program.next_picture(), None);

        program.dispatch(ReplayMsg::Play(1), &mut text);

        assert_eq!(replayed(&program), (0.0, true));
        program.advance(millis(300));
        assert_eq!(replayed(&program), (2.0, true));
        // The page changes meanwhile, e.g. because the battery was read.
        program.dispatch(ReplayMsg::Other, &mut text);
        assert_eq!(replayed(&program), (2.0, true));
        program.advance(millis(300));
        assert_eq!(replayed(&program), (0.0, true));
        let mut took = millis(600);
        while let Some(next) = program.next_picture() {
            program.advance(next);
            took += next;
        }

        assert_eq!(took, REPLAY);
        assert_eq!(replayed(&program), (0.0, false));
        program.dispatch(ReplayMsg::Other, &mut text);
        assert_eq!(program.next_picture(), None, "the same number is over");
    }

    #[test]
    fn program_starts_the_replay_over_for_a_new_number() {
        let (mut program, mut text) = replay_program();
        program.dispatch(ReplayMsg::Play(1), &mut text);
        program.advance(millis(900));

        program.dispatch(ReplayMsg::Play(2), &mut text);
        program.advance(millis(300));

        assert_eq!(replayed(&program), (2.0, true));
    }

    #[test]
    fn program_ends_a_replay_that_left_the_page_for_good() {
        let (mut program, mut text) = replay_program();
        program.dispatch(ReplayMsg::Play(1), &mut text);
        program.advance(millis(300));

        program.dispatch(ReplayMsg::Leave, &mut text);

        assert_eq!(replayed(&program), (0.0, false));
        assert_eq!(program.next_picture(), None);
        program.dispatch(ReplayMsg::Play(1), &mut text);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_ends_a_replay_when_the_window_loses_the_focus() {
        let (mut program, mut text) = replay_program();
        program.dispatch(ReplayMsg::Play(1), &mut text);
        program.advance(millis(300));

        assert!(program.handle(InputEvent::FocusLost, &mut text));

        assert_eq!(replayed(&program), (0.0, false));
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_ends_a_replay_when_a_key_of_the_drawing_is_pressed() {
        let (mut program, mut text) = pair_program();
        assert!(program.next_picture().is_some(), "it is replayed");

        program.handle(down(ELSEWHERE), &mut text);
        assert!(program.replay.is_some(), "a key that is not on the page");
        assert!(program.handle(down(SECOND), &mut text));

        assert!(program.replay.is_none());
        program.handle(up(SECOND, 500), &mut text);
        let mut took = Duration::ZERO;
        while let Some(next) = program.next_picture() {
            program.advance(next);
            took += next;
        }
        assert!(took <= millis(150), "{took:?}");
        program.dispatch((), &mut text);
        assert_eq!(program.next_picture(), None, "it does not go on");
    }

    #[test]
    fn effect_is_painted_often_only_while_something_short_moves() {
        let view = |(): &()| {
            let part = MapPart::new(Rect::new(0.0, 0.0, 2.0, 1.0), "");
            let map = PartMap::new(Size::new(2.0, 1.0), vec![part]).moving(|_| MapLights {
                colors: Vec::new(),
                next_in: Some(millis(50)),
            });
            let scene = PairScene::new(["A", "D"].map(str::to_owned), PairTexts::default());
            let scene = scene.pressed_by([Some(FIRST), Some(SECOND)]);
            Element::column(vec![map.into(), scene.into()])
        };
        let mut program = Program::new((), |(), ()| (), view, Theme::dark());
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(300.0, 500.0), &mut text);
        assert_eq!(program.next_picture(), Some(millis(50)));

        program.handle(down(FIRST), &mut text);

        let mut took = Duration::ZERO;
        while let Some(next) = program.next_picture()
            && next <= SMOOTH_PICTURE
        {
            program.advance(next);
            took += next;
            assert!(took <= millis(150), "it goes on");
        }
        assert!(took >= millis(100), "{took:?}");
        for _ in 0..5 {
            assert_eq!(program.next_picture(), Some(millis(50)));
            program.advance(millis(50));
        }
    }

    #[test]
    fn program_lets_a_ball_jump_when_no_timer_would_move_it() {
        let (mut program, mut text) = pair_program();
        program.handle(down(FIRST), &mut text);
        assert!(program.next_picture().is_some(), "it glides");
        assert!(program.handle(InputEvent::FocusLost, &mut text));
        assert_eq!(program.next_picture(), None);

        program.handle(down(FIRST), &mut text);
        program.handle(InputEvent::Held(HeldKey::AllLost), &mut text);
        assert_eq!(program.next_picture(), None);

        program.set_animations(false);
        let ball = |program: &Program<(), ()>| {
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            let mut calls = canvas.calls().iter().rev();
            let ball = calls.find_map(|call| match call {
                DrawCall::FillRect { rect, .. } => Some(rect.x),
                _ => None,
            });
            ball.unwrap()
        };
        let before = ball(&program);
        assert!(program.handle(down(FIRST), &mut text));
        assert_eq!(program.next_picture(), None);
        assert!(ball(&program) < before);
        assert!(program.handle(up(FIRST, 10), &mut text));
        assert!((ball(&program) - before).abs() < 0.01);
    }

    /// Returns a program with a scene of the keys [`FIRST`] and [`SECOND`], whose example
    /// is replayed.
    fn pair_program() -> (Program<(), ()>, RecordingCanvas) {
        let view = |(): &()| {
            let scene = PairScene::new(["A", "D"].map(str::to_owned), PairTexts::default());
            let scene = scene.pressed_by([Some(FIRST), Some(SECOND)]);
            let replay = Replay {
                number: 1,
                length: REPLAY,
            };
            Element::column(vec![scene.into()]).replay(Some(replay))
        };
        let mut program = Program::new((), |(), ()| (), view, Theme::dark());
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(300.0, 300.0), &mut text);
        (program, text)
    }

    /// Returns a program with a scene of [`FIRST`] and [`SECOND`] for the pair of the model,
    /// which a message changes. Its example is replayed if it `plays`.
    fn scene_program(plays: bool) -> (Program<u32, u32>, RecordingCanvas) {
        let view = move |pair: &u32| {
            let example = PairExample {
                held: [0.0..0.9, 0.3..0.6],
                works: vec![(0, 0.0..0.3), (1, 0.3..0.6), (0, 0.6..0.9)],
            };
            let scene = PairScene::new(["A", "D"].map(str::to_owned), PairTexts::default())
                .pressed_by([Some(FIRST), Some(SECOND)])
                .example(example);
            let replay = plays.then_some(Replay {
                number: 1,
                length: REPLAY,
            });
            Element::column(vec![Element::from(scene).key(pair)]).replay(replay)
        };
        let update = |pair: &mut u32, new| *pair = new;
        let mut program = Program::new(1, update, view, Theme::dark());
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(300.0, 300.0), &mut text);
        (program, text)
    }

    /// Returns where the ball of the scene is.
    fn ball_of(program: &Program<u32, u32>) -> f32 {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        let mut calls = canvas.calls().iter();
        let ball = calls.find_map(|call| match call {
            DrawCall::FillRect { rect, .. } if (rect.width - 22.0).abs() < 0.01 => Some(rect.x),
            _ => None,
        });
        ball.unwrap()
    }

    #[test]
    fn rebuilt_page_goes_on_with_a_glide_and_an_example() {
        for plays in [false, true] {
            let (mut rebuilt, mut text) = scene_program(plays);
            let (mut other, _) = scene_program(plays);
            if !plays {
                let middle = ball_of(&other);
                for program in [&mut rebuilt, &mut other] {
                    program.handle(down(SECOND), &mut text);
                    assert!((ball_of(program) - middle).abs() < 0.01);
                }
            }
            let mut places = Vec::new();
            while other.next_picture().is_some() {
                rebuilt.dispatch(1, &mut text);
                let place = ball_of(&other);
                assert!((ball_of(&rebuilt) - place).abs() < 0.01, "{places:?}");
                assert_eq!(rebuilt.next_picture(), other.next_picture());
                places.push(place);
                rebuilt.advance(millis(10));
                other.advance(millis(10));
            }
            assert!(places.len() > 10, "{places:?}");
            assert_eq!(rebuilt.next_picture(), None);
            assert!((ball_of(&rebuilt) - ball_of(&other)).abs() < 0.01);
        }
    }

    #[test]
    fn scene_of_another_pair_takes_no_ball_over() {
        let (mut program, mut text) = scene_program(false);
        program.handle(down(SECOND), &mut text);
        program.advance(millis(150));
        let end = ball_of(&program);
        let (mut program, mut text) = scene_program(false);
        program.handle(down(SECOND), &mut text);
        program.advance(millis(40));
        assert!(ball_of(&program) < end - 1.0, "on its way");

        program.dispatch(2, &mut text);

        assert!((ball_of(&program) - end).abs() < 0.01);
        assert_eq!(program.next_picture(), None);
    }

    #[test]
    fn program_begins_no_replay_without_animations() {
        let (mut program, mut text) = replay_program();
        program.set_animations(false);

        program.dispatch(ReplayMsg::Play(1), &mut text);
        assert_eq!(program.next_picture(), None);
        program.set_animations(true);
        program.dispatch(ReplayMsg::Play(2), &mut text);
        assert!(program.next_picture().is_some());
        program.set_animations(false);

        assert_eq!(replayed(&program), (0.0, false));
        assert_eq!(program.next_picture(), None);
    }

    /// A bar with devices beside a page: one tree with two densities, and the chosen
    /// device kept in view.
    mod bar_of_devices {
        use super::*;

        /// Something with two heights.
        struct Part {
            roomy: f32,
            tight: f32,
            is_tight: bool,
        }

        impl Draw for Part {
            fn measure(&self, _: Size, _: &mut dyn TextMeasure, _: &Theme) -> Size {
                let height = if self.is_tight {
                    self.tight
                } else {
                    self.roomy
                };
                Size::new(80.0, height)
            }

            fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _: State) {
                canvas.fill_rect(rect, 0.0, Fill::Solid(theme.colors.surface));
            }

            fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
                Telling::nothing()
            }

            fn show_tight(&mut self, is_tight: bool) {
                self.is_tight = is_tight;
            }
        }

        #[derive(Debug, Clone)]
        enum Msg {
            Choose(usize),
            /// The order of the devices from now on.
            Order(Vec<usize>),
            /// Chooses a device and brings up a region before the list.
            ChooseBesideRegion(usize),
            /// Something that changes nothing here.
            Report,
        }

        struct Board {
            devices: Vec<usize>,
            chosen: Option<usize>,
            /// Whether a region stands before the list.
            has_region_before: bool,
        }

        fn part(roomy: f32, tight: f32) -> Element<Msg> {
            Element::leaf(Part {
                roomy,
                tight,
                is_tight: false,
            })
        }

        /// Roomy it is 82 high and 82 for each device, tight 60 and 66 for each.
        fn view(board: &Board) -> Element<Msg> {
            let item = |&device: &usize| {
                let item = part(78.0, 64.0)
                    .key(device)
                    .on_click(Msg::Choose(device))
                    .popup_on_hover(|| part(20.0, 20.0), false)
                    .popup_beside();
                if board.chosen == Some(device) {
                    item.kept_in_view()
                } else {
                    item
                }
            };
            let list = Element::column(board.devices.iter().map(item).collect())
                .spacing(Space::Xs)
                .when_tight(|_| 2.0, |_| Size::ZERO)
                .height(Length::Fill)
                .scrollable()
                .scroll_at_edge();
            let bar = Element::column(vec![list, part(58.0, 48.0)])
                .spacing(Space::Xs)
                .padding(Space::None, Space::M)
                .when_tight(|_| 2.0, |_| Size::new(0.0, 6.0))
                .width(Length::Fixed(88.0))
                .tightens();
            let page = Element::column(vec![part(2000.0, 1.0)])
                .width(Length::Fill)
                .scrollable();
            let mut row = vec![bar, page];
            if board.has_region_before {
                let region = Element::column(vec![part(2000.0, 1.0)])
                    .width(Length::Fixed(50.0))
                    .scrollable();
                row.insert(0, region);
            }
            Element::row(row).align(Align::Stretch)
        }

        fn update(board: &mut Board, msg: Msg) {
            match msg {
                Msg::Choose(device) => board.chosen = Some(device),
                Msg::Order(devices) => board.devices = devices,
                Msg::ChooseBesideRegion(device) => {
                    board.chosen = Some(device);
                    board.has_region_before = true;
                }
                Msg::Report => {}
            }
        }

        type Bar = Program<Board, Msg>;

        /// Returns ten devices in a window that has no size yet.
        fn new_bar(chosen: Option<usize>) -> (Bar, RecordingCanvas) {
            let board = Board {
                devices: (0..10).collect(),
                chosen,
                has_region_before: false,
            };
            let program = Program::new(board, update, view, Theme::dark());
            (program, RecordingCanvas::new())
        }

        fn bar(chosen: Option<usize>, height: f32) -> (Bar, RecordingCanvas) {
            let (mut program, mut text) = new_bar(chosen);
            resize(&mut program, &mut text, height);
            (program, text)
        }

        fn resize(program: &mut Bar, text: &mut RecordingCanvas, height: f32) {
            program.resize(Size::new(400.0, height), text);
        }

        fn list(program: &Bar) -> &Element<Msg> {
            program.root().regions()[0]
        }

        /// Returns how much is free in the list above and below the item in `place`.
        fn free(program: &Bar, place: usize) -> (f32, f32) {
            let list = list(program);
            let (item, view) = (list.children()[place].rect(), list.scroll_view().unwrap());
            (item.y - view.y, view.bottom() - item.bottom())
        }

        fn rects(root: &Element<Msg>) -> Vec<Rect> {
            let children = root.children().iter().flat_map(rects);
            [root.rect()].into_iter().chain(children).collect()
        }

        fn wheel(program: &mut Bar, text: &mut RecordingCanvas, x: f32, notches: f32) {
            program.handle(InputEvent::PointerMoved(Point::new(x, 200.0)), text);
            assert!(program.handle(InputEvent::Wheel { notches }, text));
        }

        #[test]
        fn program_changes_the_density_with_the_height_of_the_window() {
            let (mut program, mut text) = new_bar(None);
            let mut at = |height| {
                resize(&mut program, &mut text, height);
                let list = list(&program);
                let item = list.children()[0].rect().height;
                (item, list.scroll_limit().unwrap())
            };

            assert_eq!(at(902.0), (78.0, 0.0));
            assert_eq!(at(901.0), (64.0, 0.0));
            assert_eq!(at(902.0), (78.0, 0.0));
            assert_eq!(at(720.0), (64.0, 0.0));
            assert_eq!(at(719.0), (64.0, 1.0));
            assert_eq!(at(902.0), (78.0, 0.0));
        }

        #[test]
        fn program_keeps_a_tight_bar_as_it_is_while_nothing_changes() {
            for height in [902.0, 901.0, 520.0] {
                let (mut program, mut text) = bar(Some(8), height);
                let first = (rects(program.root()), program.scrolls().to_vec());

                for _ in 0..3 {
                    resize(&mut program, &mut text, height);
                    assert_eq!(rects(program.root()), first.0);
                    program.dispatch(Msg::Report, &mut text);
                    assert_eq!(rects(program.root()), first.0);
                }

                assert_eq!(program.scrolls(), first.1);
                assert_eq!(program.next_picture(), None);
                let on_page = InputEvent::PointerMoved(Point::new(200.0, 100.0));
                assert!(!program.handle(on_page, &mut text), "nothing to paint");
            }
        }

        #[test]
        fn program_keeps_focus_and_popup_when_the_density_changes() {
            let (mut program, mut text) = bar(None, 902.0);
            let on_first = InputEvent::PointerMoved(Point::new(40.0, 40.0));
            program.handle(on_first, &mut text);
            program.open_hint(&mut text);
            program.handle(InputEvent::Key(Key::Tab), &mut text);
            // Tab closes the popup; the mouse opens it again.
            program.handle(InputEvent::PointerLeft, &mut text);
            program.handle(on_first, &mut text);
            program.open_hint(&mut text);
            let focused = program.focused;
            assert!(focused.is_some() && program.root().open_popup().is_some());

            for height in [901.0, 902.0, 901.0] {
                resize(&mut program, &mut text, height);
                program.dispatch(Msg::Report, &mut text);

                assert_eq!(program.focused, focused);
                let owner = list(&program).children()[0].rect();
                let popup = program.root().open_popup().expect("an open popup");
                assert_eq!(
                    popup.rect().origin(),
                    Point::new(owner.right() + 4.0, owner.y)
                );
            }
        }

        #[test]
        fn program_message_moves_neither_the_bar_nor_the_page() {
            let (mut program, mut text) = bar(Some(2), 520.0);
            wheel(&mut program, &mut text, 200.0, -3.0);
            wheel(&mut program, &mut text, 40.0, -1.0);
            let scrolls = [WHEEL_STEP, 3.0 * WHEEL_STEP];
            assert_eq!(program.scrolls(), scrolls);

            program.dispatch(Msg::Report, &mut text);
            assert_eq!(program.scrolls(), scrolls);
            // The page stays also when the bar follows its item.
            program.dispatch(Msg::Choose(0), &mut text);
            assert_eq!(program.scrolls(), [0.0, scrolls[1]]);
        }

        #[test]
        fn program_shows_the_kept_element_in_the_first_window() {
            let (mut program, mut text) = new_bar(Some(7));
            // Neither is a window yet, nor is one that is minimized.
            program.resize(Size::ZERO, &mut text);
            program.dispatch(Msg::Report, &mut text);

            resize(&mut program, &mut text, 520.0);

            assert_eq!(free(&program, 7).1, 24.0);
        }

        #[test]
        fn program_shows_another_kept_element_with_the_fade_beside_it() {
            let (mut program, mut text) = bar(Some(0), 520.0);
            assert_eq!(program.scrolls()[0], 0.0);

            program.dispatch(Msg::Choose(7), &mut text);
            assert_eq!(free(&program, 7).1, 24.0);
            program.dispatch(Msg::Choose(1), &mut text);
            assert_eq!(free(&program, 1).0, 24.0);
            let before = program.scrolls().to_vec();
            program.dispatch(Msg::Choose(4), &mut text);
            assert_eq!(program.scrolls(), before, "it is in view");
            // The list ends there.
            program.dispatch(Msg::Choose(9), &mut text);
            assert_eq!(free(&program, 9).1, 0.0);
            program.dispatch(Msg::Choose(0), &mut text);
            assert_eq!(free(&program, 0).0, 0.0);
        }

        #[test]
        fn program_shows_the_kept_element_again_in_a_lower_window_only() {
            let (mut program, mut text) = bar(Some(5), 520.0);
            assert_eq!(program.scrolls()[0], 0.0);
            resize(&mut program, &mut text, 400.0);
            assert_eq!(free(&program, 5).1, 24.0);

            wheel(&mut program, &mut text, 40.0, 10.0);
            assert_eq!(program.scrolls()[0], 0.0);
            program.dispatch(Msg::Report, &mut text);
            program.dispatch(Msg::Order((0..9).collect()), &mut text);
            resize(&mut program, &mut text, 400.0);
            resize(&mut program, &mut text, 410.0);
            // Minimized and back.
            program.resize(Size::ZERO, &mut text);
            resize(&mut program, &mut text, 410.0);
            assert_eq!(program.scrolls()[0], 0.0, "the user scrolled away");

            resize(&mut program, &mut text, 409.0);
            assert_eq!(free(&program, 5).1, 24.0);
        }

        #[test]
        fn program_does_not_follow_a_kept_element_that_moves() {
            let (mut program, mut text) = bar(Some(0), 520.0);

            program.dispatch(Msg::Order((0..10).rev().collect()), &mut text);

            assert_eq!(program.scrolls()[0], 0.0);
        }

        #[test]
        fn program_shows_the_kept_element_when_a_region_appears_before_its_list() {
            let (mut program, mut text) = bar(Some(0), 520.0);

            program.dispatch(Msg::ChooseBesideRegion(7), &mut text);

            let list = program.root().regions()[1];
            let (item, view) = (list.children()[7].rect(), list.scroll_view().unwrap());
            assert_eq!(view.bottom() - item.bottom(), 24.0);
        }

        #[test]
        fn program_shows_a_kept_element_again_that_went_away_and_came_back() {
            let (mut program, mut text) = bar(Some(7), 520.0);
            program.dispatch(Msg::Order((0..7).collect()), &mut text);
            wheel(&mut program, &mut text, 40.0, 10.0);
            assert_eq!(program.scrolls()[0], 0.0);

            program.dispatch(Msg::Order((0..10).collect()), &mut text);

            assert_eq!(free(&program, 7).1, 24.0);
        }

        #[test]
        fn program_puts_a_kept_element_in_the_middle_where_little_room_is() {
            let (mut program, mut text) = bar(Some(5), 163.0);
            for height in [162.0, 161.0, 150.0] {
                resize(&mut program, &mut text, height);
                let (above, below) = free(&program, 5);
                assert_eq!(above, below, "{height}");
            }
            // Lower than the element: its top is what counts.
            for height in [110.0, 100.0] {
                resize(&mut program, &mut text, height);
                assert_eq!(free(&program, 5).0, 0.0, "{height}");
            }
        }

        #[test]
        fn program_holds_the_thumb_where_it_is_after_the_bar_followed_its_item() {
            let (mut program, mut text) = bar(Some(0), 520.0);
            let thumb = program.bars()[0].thumb(program.theme()).center();
            program.handle(InputEvent::PointerPressed(thumb), &mut text);
            program.dispatch(Msg::Choose(7), &mut text);
            let shown = program.scrolls()[0];

            program.handle(InputEvent::PointerMoved(thumb), &mut text);

            assert!(shown > 0.0);
            assert!((program.scrolls()[0] - shown).abs() < 0.01);
        }

        #[test]
        fn program_scrolls_a_page_without_regions_to_its_kept_element() {
            let view = |has_key: &bool| {
                let kept = part(20.0, 20.0).kept_in_view();
                let kept = if *has_key { kept.key("kept") } else { kept };
                Element::<Msg>::column(vec![part(300.0, 300.0), kept, part(300.0, 300.0)])
            };
            let scrolled = |has_key| {
                let mut program = Program::new(has_key, |_, _| {}, view, Theme::dark());
                program.resize(Size::new(100.0, 100.0), &mut RecordingCanvas::new());
                program.scrolls()[0]
            };

            assert_eq!(scrolled(true), 320.0 + 24.0 - 100.0);
            assert_eq!(scrolled(false), 0.0, "without a key it is no one");
        }

        #[test]
        fn program_scroll_bar_at_the_edge_takes_the_mouse_only_where_it_is_painted() {
            let (program, _) = bar(None, 520.0);
            let theme = program.theme();
            let [edge, usual] = program.bars()[..] else {
                panic!("two regions");
            };

            assert!(edge.is_at_edge && !usual.is_at_edge);
            let width = |bar: ScrollBar| bar.thumb(theme).width;
            assert_eq!([width(edge), width(usual)], [8.0, 12.0]);
            assert_eq!(edge.thumb(theme).right(), 88.0);
        }
    }

    /// A list without a name beside a page that says by a name what it shows (see
    /// [`Element::scroll_name`]). Each is 400 DIPs higher than the window.
    mod named_region {
        use super::*;

        #[derive(Debug, Clone, Copy, Default)]
        struct Shown {
            name: Option<&'static str>,
            /// Whether the end of the page is kept in view.
            keeps_end: bool,
        }

        type Page = Program<Shown, Shown>;

        const WINDOW: Size = Size::new(200.0, 100.0);

        fn block(height: f32) -> Element<Shown> {
            Element::leaf(Block).height(Length::Fixed(height))
        }

        fn view(shown: &Shown) -> Element<Shown> {
            let list = Element::column(vec![block(500.0)])
                .width(Length::Fixed(50.0))
                .scrollable();
            let end = block(20.0).key("end").on_click(*shown);
            let end = if shown.keeps_end {
                end.kept_in_view()
            } else {
                end
            };
            let tab = block(20.0).key("tab").on_click(Shown {
                name: Some("other"),
                ..*shown
            });
            let page = Element::column(vec![tab, block(460.0), end])
                .width(Length::Fill)
                .scrollable()
                .scroll_on_surface();
            let page = match shown.name {
                Some(name) => page.scroll_name(name),
                None => page,
            };
            Element::row(vec![list, page]).align(Align::Stretch)
        }

        /// Returns a page called `name`, with the list scrolled by one step of the wheel
        /// and the page by two.
        fn scrolled(name: Option<&'static str>) -> (Page, RecordingCanvas) {
            let mut text = RecordingCanvas::new();
            let shown = Shown {
                name,
                ..Shown::default()
            };
            let update = |shown: &mut Shown, msg| *shown = msg;
            let mut program = Program::new(shown, update, view, Theme::dark());
            program.resize(WINDOW, &mut text);
            for (x, notches) in [(10.0, -1.0), (100.0, -2.0)] {
                program.handle(InputEvent::PointerMoved(Point::new(x, 50.0)), &mut text);
                program.handle(InputEvent::Wheel { notches }, &mut text);
            }
            assert_eq!(program.scrolls(), [WHEEL_STEP, 2.0 * WHEEL_STEP]);
            (program, text)
        }

        #[test]
        fn region_with_another_name_starts_at_its_top_and_the_others_stay() {
            for (before, now) in [
                (Some("one"), Some("other")),
                (None, Some("one")),
                (Some("one"), None),
            ] {
                let (mut program, mut text) = scrolled(before);

                let shown = Shown {
                    name: now,
                    ..Shown::default()
                };
                program.dispatch(shown, &mut text);

                assert_eq!(program.scrolls(), [WHEEL_STEP, 0.0], "{before:?} {now:?}");
                let page = program.root().regions()[1];
                assert_eq!(page.rect().y, 0.0, "it is painted there too");
            }
        }

        #[test]
        fn region_with_the_same_name_keeps_its_offset() {
            for name in [None, Some("one")] {
                let (mut program, mut text) = scrolled(name);
                let before = program.scrolls().to_vec();

                program.dispatch(*program.model(), &mut text);
                assert_eq!(program.scrolls(), before, "{name:?}");
                program.resize(Size::new(300.0, 150.0), &mut text);
                assert_eq!(program.scrolls(), before, "{name:?}");
                program.resize(WINDOW, &mut text);
                assert_eq!(program.scrolls(), before, "{name:?}");
            }
        }

        #[test]
        fn name_of_a_region_leaves_the_focus_where_it_is() {
            let (mut program, mut text) = scrolled(Some("one"));
            let name_of = |program: &Page| program.focused.and_then(|id| program.root.identity(id));
            program.handle(InputEvent::Key(Key::Tab), &mut text);
            let tab = name_of(&program);
            assert!(tab.is_some());
            // The tab stays in view in part.
            program.handle(InputEvent::Wheel { notches: -0.25 }, &mut text);
            assert!(program.scrolls()[1] > 0.0);

            program.handle(InputEvent::Key(Key::Activate), &mut text);

            assert_eq!(program.model().name, Some("other"));
            assert_eq!((name_of(&program), program.scrolls()[1]), (tab, 0.0));
            program.handle(InputEvent::Key(Key::Tab), &mut text);
            assert_eq!(program.scrolls()[1], 400.0, "the focus still scrolls");
        }

        /// Something unseen would act on Enter.
        #[test]
        fn focus_that_a_region_with_another_name_puts_out_of_view_is_dropped() {
            let (mut program, mut text) = scrolled(Some("one"));
            for _ in 0..2 {
                program.handle(InputEvent::Key(Key::Tab), &mut text);
            }
            let end = program.focused.unwrap();
            assert_eq!(
                program.scrolls()[1],
                400.0,
                "the end of the page is in view"
            );

            let same = *program.model();
            program.dispatch(same, &mut text);
            assert_eq!(program.focused, Some(end), "it shows the same");
            let shown = Shown {
                name: Some("other"),
                ..Shown::default()
            };
            program.dispatch(shown, &mut text);

            assert_eq!((program.focused, program.scrolls()[1]), (None, 0.0));
        }

        #[test]
        fn element_kept_in_view_is_shown_in_a_region_with_another_name() {
            let (mut program, mut text) = scrolled(Some("one"));

            let shown = Shown {
                name: Some("other"),
                keeps_end: true,
            };
            program.dispatch(shown, &mut text);

            assert_eq!(program.scrolls(), [WHEEL_STEP, 400.0]);
        }

        #[test]
        fn held_scroll_bar_of_a_region_with_another_name_does_not_jump_back() {
            let (mut program, mut text) = scrolled(Some("one"));
            let thumb = program.bars()[1].thumb(program.theme()).center();
            program.handle(InputEvent::PointerPressed(thumb), &mut text);
            assert!(program.held_bar.is_some());

            let shown = Shown {
                name: Some("other"),
                ..Shown::default()
            };
            program.dispatch(shown, &mut text);
            program.handle(InputEvent::PointerMoved(thumb), &mut text);

            assert!(program.scrolls()[1].abs() < 0.01);
        }

        #[test]
        fn scroll_bar_knows_the_ground_of_its_region() {
            let (program, _) = scrolled(None);

            let grounds: Vec<_> = program.bars().iter().map(|bar| bar.is_on_surface).collect();

            assert_eq!(grounds, [false, true]);
        }
    }

    /// The page of a device ([`Element::workbench`]) beside a bar 88 wide, as in the app.
    mod workbench {
        use super::*;
        use crate::widget::{Button, HelpButton, MapPick, Menu, MenuItem, Tabs};

        #[derive(Debug, Clone, Default)]
        struct Shown {
            tab: usize,
            /// The key picked on the drawing.
            key: Option<usize>,
            /// Where the arrow keys are on it.
            cursor: Option<usize>,
            /// Whether the explanation in the options is open.
            has_help: bool,
            /// Whether the menu in the head is open.
            has_menu: bool,
            /// How often a control in the options was used.
            count: u32,
            extra: Extra,
            /// How often a drag of the slider was cancelled.
            cancelled: u32,
        }

        /// What only some of the tests need among the options.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        enum Extra {
            #[default]
            Nothing,
            /// The first control is a slider that previews.
            Slider,
            /// The last control is the one kept in view.
            KeptLast,
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Act {
            Tab(usize),
            Pick(usize),
            Cursor(usize),
            Help,
            Menu,
            Count,
            Preview,
            Cancelled,
        }

        type Page = Program<Shown, Act>;

        /// A window with the drawing above the options, one with it beside them, and one that
        /// is only a little higher, where it is above them again.
        const ABOVE: Size = Size::new(880.0, 520.0);
        const BESIDE: Size = Size::new(1280.0, 680.0);
        const HIGHER: Size = Size::new(1280.0, 760.0);

        /// Windows that go over every limit, there and back.
        const WINDOWS: [Size; 9] = [
            ABOVE,
            BESIDE,
            HIGHER,
            Size::new(1548.0, 760.0),
            Size::new(2234.0, 1222.0),
            Size::new(1487.0, 760.0),
            Size::new(1230.0, 759.0),
            Size::new(1229.0, 759.0),
            ABOVE,
        ];

        fn update(shown: &mut Shown, act: Act) {
            match act {
                Act::Tab(tab) => shown.tab = tab,
                Act::Pick(key) => {
                    (shown.key, shown.cursor) = (Some(key), Some(key));
                }
                Act::Cursor(key) => shown.cursor = Some(key),
                Act::Help => shown.has_help = !shown.has_help,
                Act::Menu => shown.has_menu = !shown.has_menu,
                Act::Count => shown.count += 1,
                Act::Preview => {}
                Act::Cancelled => shown.cancelled += 1,
            }
        }

        fn view(shown: &Shown) -> Element<Act> {
            let items = (0..8).map(|item| MenuItem::new(format!("Profile {item}"), Act::Menu));
            let menu = Menu::new(Button::secondary("Profile"), shown.has_menu, Act::Menu);
            let menu = items.fold(menu, Menu::item);
            let head = Element::row(vec![Element::spacer(), menu.into()]);

            let keys = (0_u8..3).map(|key| {
                let place = Rect::new(100.0 * f32::from(key), 0.0, 90.0, 90.0);
                MapPart::new(place, "K").selected(shown.key == Some(usize::from(key)))
            });
            let map = PartMap::new(Size::new(290.0, 90.0), keys.collect());
            let proportion = map.proportion();
            let map = map.cursor(shown.cursor);
            let map = map.on_pick(|pick| match pick {
                MapPick::Part(key) => Some(Act::Pick(key)),
                MapPick::Cursor(key) => Some(Act::Cursor(key)),
                MapPick::Frame { .. } | MapPick::Clear => None,
            });
            let map = map.key("drawing");

            let names = ["Lighting", "Keys"].into_iter().enumerate();
            let tabs = names.map(|(index, name)| (name.to_owned(), Act::Tab(index)));
            let tabs = Tabs::new(tabs, shown.tab);

            let control = |key: &'static str| {
                let block = Element::leaf(Block).height(Length::Fixed(40.0));
                block.key(key).on_click(Act::Count)
            };
            let first = if shown.extra == Extra::Slider {
                let slider = Element::leaf(Block).height(Length::Fixed(40.0));
                let slider = slider.key("slider").on_adjust(|_| Some(Act::Count));
                slider.on_drag(|_| Some(Act::Preview), Act::Cancelled)
            } else {
                control("first")
            };
            let end = if shown.extra == Extra::KeptLast {
                control("last").kept_in_view()
            } else {
                control("last")
            };
            let options = Element::column(vec![
                HelpButton::new("Why", shown.has_help, Act::Help).into(),
                first,
                Element::leaf(Block).height(Length::Fixed(900.0)),
                end,
            ]);
            let options = options.scrollable().scroll_name(shown.tab);
            let page = Element::workbench(
                head,
                Some((map, proportion.into())),
                Some(tabs.into()),
                options,
            );
            let list = Element::column(vec![Element::leaf(Block).height(Length::Fixed(3000.0))]);
            let bar = list.width(Length::Fixed(88.0)).scrollable();
            Element::row(vec![bar, page]).align(Align::Stretch)
        }

        fn page_in(window: Size) -> (Page, RecordingCanvas) {
            showing(Shown::default(), window)
        }

        fn showing(shown: Shown, window: Size) -> (Page, RecordingCanvas) {
            let mut text = RecordingCanvas::new();
            let mut program = Program::new(shown, update, view, Theme::dark());
            program.resize(window, &mut text);
            (program, text)
        }

        /// Returns where the `index`th of the options is.
        fn option_rect(program: &Page, index: usize) -> Rect {
            program.root().regions()[1].children()[index].rect()
        }

        /// Returns the head, the drawing, the tabs and the visible part of the options.
        fn parts(program: &Page) -> [Rect; 4] {
            let page = &program.root().children()[1];
            let [head, drawing, tabs, options] = page.children() else {
                panic!("{page:?}");
            };
            let view = options.scroll_view().unwrap();
            [head.rect(), drawing.rect(), tabs.rect(), view]
        }

        fn is_beside(program: &Page) -> bool {
            let [_, drawing, _, options] = parts(program);
            options.x >= drawing.right()
        }

        fn press(program: &mut Page, text: &mut RecordingCanvas, keys: &[Key]) {
            for &key in keys {
                program.handle(InputEvent::Key(key), text);
            }
        }

        fn click_at(program: &mut Page, text: &mut RecordingCanvas, at: Point) {
            program.handle(InputEvent::PointerMoved(at), text);
            program.handle(InputEvent::PointerPressed(at), text);
            program.handle(InputEvent::PointerReleased(at), text);
        }

        /// Returns which part of the page has the focus.
        fn focused_part(program: &Page) -> Option<usize> {
            let page = &program.root().children()[1];
            let mut children = page.children().iter();
            children.position(|child| child.has_inside(program.focused.unwrap()))
        }

        #[test]
        fn tab_goes_through_head_drawing_tabs_and_options_in_both_arrangements() {
            for window in [ABOVE, BESIDE] {
                let (mut program, mut text) = page_in(window);
                let mut order = Vec::new();
                for _ in 0..7 {
                    press(&mut program, &mut text, &[Key::Tab]);
                    order.push(focused_part(&program));
                }

                let expected = [0, 1, 2, 2, 3, 3, 3].map(Some);
                assert_eq!(order, expected, "{window:?}");
            }
        }

        #[test]
        fn focus_picked_key_and_offset_survive_every_limit() {
            // The menu, the drawing, the first tab, the explanation and the first control.
            for stops in [1, 2, 3, 5, 6] {
                let (mut program, mut text) = page_in(ABOVE);
                let middle = parts(&program)[1].center();
                click_at(&mut program, &mut text, middle);
                assert_eq!(program.model().key, Some(1));
                program.focused = None;
                press(&mut program, &mut text, &vec![Key::Tab; stops]);
                program.handle(InputEvent::Wheel { notches: -0.25 }, &mut text);
                let mut offset = program.scrolls()[1];
                assert!(offset > 0.0);
                let focused = program.focused;
                let part = focused_part(&program);

                for window in WINDOWS {
                    program.resize(window, &mut text);

                    assert_eq!(program.focused, focused, "{window:?}");
                    assert_eq!(focused_part(&program), part, "{window:?}");
                    assert_eq!(program.model().key, Some(1));
                    let limit = program.root().regions()[1].scroll_limit().unwrap();
                    // As far as the options still go.
                    offset = offset.min(limit);
                    assert_eq!(program.scrolls()[1], offset, "{window:?}");
                }

                // Rebuilt in the other arrangement it is the same element too.
                program.resize(BESIDE, &mut text);
                program.dispatch(Act::Count, &mut text);
                assert_eq!(program.focused, focused);
            }
        }

        #[test]
        fn keys_act_on_the_same_element_in_the_other_arrangement() {
            let (mut program, mut text) = page_in(ABOVE);
            press(&mut program, &mut text, &[Key::Tab, Key::Tab, Key::Right]);
            let cursor = program.model().cursor;
            assert!(cursor.is_some());

            program.resize(BESIDE, &mut text);
            assert!(is_beside(&program));
            press(&mut program, &mut text, &[Key::Right, Key::Activate]);

            let shown = program.model();
            assert_ne!(shown.cursor, cursor);
            assert_eq!(shown.key, shown.cursor);
        }

        #[test]
        fn ring_of_a_scrolled_option_does_not_reach_over_the_tabs() {
            for window in [ABOVE, BESIDE] {
                let (mut program, mut text) = page_in(window);
                press(&mut program, &mut text, &[Key::Tab; 6]);
                assert_eq!(focused_part(&program), Some(3));
                let options = parts(&program)[3];
                // Half of the control is above the panel.
                let half = option_rect(&program, 1).center().y - options.y;
                program.scroll_to(1, half, &mut text);
                let mut canvas = RecordingCanvas::new();

                program.paint(&mut canvas);

                let mut calls = canvas.calls().iter().rev();
                let clip = calls.find_map(|call| match call {
                    DrawCall::PushClip { rect } => Some(*rect),
                    _ => None,
                });
                let clip = clip.expect("the ring is clipped");
                assert_eq!(clip.y, options.y, "{window:?}");
                assert_eq!(clip.x, options.x - ring_reach(program.theme()));
            }
        }

        #[test]
        fn another_tab_keeps_the_focus_on_it_and_shows_the_top_of_its_options() {
            for window in [ABOVE, BESIDE] {
                let (mut program, mut text) = page_in(window);
                let [.., options] = parts(&program);
                program.handle(InputEvent::PointerMoved(options.center()), &mut text);
                program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);
                press(&mut program, &mut text, &[Key::Tab; 4]);
                assert!(program.scrolls()[1] > 0.0, "the tabs do not scroll");

                press(&mut program, &mut text, &[Key::Activate]);

                assert_eq!((program.model().tab, program.scrolls()[1]), (1, 0.0));
                assert_eq!(focused_part(&program), Some(2));
            }
        }

        #[test]
        fn wheel_over_every_part_scrolls_the_options_and_over_the_bar_the_bar() {
            for window in [ABOVE, BESIDE, Size::new(2234.0, 900.0)] {
                let (mut program, mut text) = page_in(window);
                let places = parts(&program);
                let mut expected = 0.0;
                // Also in the free corner at the right end of the page.
                let corner = Point::new(window.width - 1.0, 1.0);
                for at in places.map(|part| part.center()).into_iter().chain([corner]) {
                    program.handle(InputEvent::PointerMoved(at), &mut text);
                    program.handle(InputEvent::Wheel { notches: -0.25 }, &mut text);
                    expected += WHEEL_STEP * 0.25;

                    assert_eq!(program.scrolls(), [0.0, expected], "{window:?} {at:?}");
                    let [head, drawing, tabs, options] = parts(&program);
                    assert_eq!([head, drawing, tabs, options], places, "nothing else moves");
                }

                program.handle(InputEvent::PointerMoved(Point::new(87.0, 100.0)), &mut text);
                program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);
                assert_eq!(program.scrolls(), [WHEEL_STEP, expected]);
            }
        }

        #[test]
        fn held_scroll_bar_stays_in_the_hand_over_every_limit() {
            for (before, after) in [(BESIDE, HIGHER), (HIGHER, BESIDE), (ABOVE, BESIDE)] {
                let (mut program, mut text) = page_in(before);
                let thumb = program.bars()[1].thumb(program.theme()).center();
                let down = Point::new(thumb.x, thumb.y + 30.0);
                program.handle(InputEvent::PointerMoved(thumb), &mut text);
                program.handle(InputEvent::PointerPressed(thumb), &mut text);
                program.handle(InputEvent::PointerMoved(down), &mut text);
                assert!(program.scrolls()[1] > 0.0);

                program.resize(after, &mut text);
                let kept = program.scrolls()[1];
                program.handle(InputEvent::PointerMoved(down), &mut text);

                let moved = (program.scrolls()[1] - kept).abs();
                assert!(moved < 0.01, "{before:?} to {after:?}: {moved}");
            }
        }

        #[test]
        fn held_slider_is_cancelled_when_another_arrangement_moves_it() {
            for (before, after) in [(BESIDE, HIGHER), (HIGHER, BESIDE)] {
                let shown = Shown {
                    extra: Extra::Slider,
                    ..Shown::default()
                };
                let (mut program, mut text) = showing(shown, before);
                let slider = option_rect(&program, 1).center();
                program.handle(InputEvent::PointerMoved(slider), &mut text);
                program.handle(InputEvent::PointerPressed(slider), &mut text);
                assert_eq!(program.model().cancelled, 0);

                program.resize(after, &mut text);
                program.handle(InputEvent::PointerReleased(slider), &mut text);

                let shown = program.model();
                assert_eq!((shown.cancelled, shown.count), (1, 0), "{after:?}");
            }
        }

        #[test]
        fn kept_option_is_shown_again_when_its_region_gets_lower_and_not_the_window() {
            let shown = Shown {
                extra: Extra::KeptLast,
                ..Shown::default()
            };
            let (mut program, mut text) = showing(shown, BESIDE);
            let is_in_view = |program: &Page| {
                let [.., view] = parts(program);
                option_rect(program, 3).intersection(view).is_some()
            };
            let scroll_away = |program: &mut Page, text: &mut RecordingCanvas| {
                let middle = parts(program)[3].center();
                program.handle(InputEvent::PointerMoved(middle), text);
                program.handle(InputEvent::Wheel { notches: 100.0 }, text);
                assert!(!is_in_view(program));
            };
            assert!(is_in_view(&program));

            // Above the options the drawing takes room from them in the higher window.
            scroll_away(&mut program, &mut text);
            program.resize(HIGHER, &mut text);
            assert!(is_in_view(&program));

            scroll_away(&mut program, &mut text);
            program.resize(BESIDE, &mut text);
            assert!(!is_in_view(&program), "the options have more room now");
        }

        #[test]
        fn focus_that_a_resize_puts_out_of_view_stays_and_still_acts() {
            let (mut program, mut text) = page_in(BESIDE);
            press(&mut program, &mut text, &[Key::Tab; 7]);
            // The last control is at the lower end of the options, so it leaves with less room.
            let focused = program.focused;
            assert_eq!(focused_part(&program), Some(3));

            program.resize(HIGHER, &mut text);

            let [.., view] = parts(&program);
            assert_eq!(option_rect(&program, 3).intersection(view), None);
            assert_eq!(program.focused, focused);
            press(&mut program, &mut text, &[Key::Activate]);
            assert_eq!(program.model().count, 1);
        }

        #[test]
        fn explanation_stays_open_over_the_drawing_and_goes_with_its_button() {
            let (mut program, mut text) = page_in(ABOVE);
            program.dispatch(Act::Help, &mut text);
            for window in WINDOWS {
                program.resize(window, &mut text);

                let popup = program.root().open_popup().expect("it is open").rect();
                let [_, drawing, tabs, options] = parts(&program);
                assert!(
                    popup.bottom() <= options.y + 20.0,
                    "above its button: {popup:?}"
                );
                let inside = Rect::from_origin_size(Point::default(), window);
                assert_eq!(popup.intersection(inside), Some(popup), "{window:?}");
                // It covers what is below it: a click there picks no tab and no key.
                let covers = tabs.y.max(popup.y) + 1.0;
                let at = Point::new(popup.x + 1.0, covers);
                assert!(popup.contains(at), "{popup:?} {drawing:?}");
                assert_eq!(program.root().hit_test(at), None, "{window:?}");
            }

            // Under the edge of the options it is not shown.
            program.scroll_to(1, 60.0, &mut text);
            assert!(program.root().open_popup().is_none());
        }

        #[test]
        fn menu_of_the_head_lies_over_the_page_and_takes_the_clicks() {
            for window in [ABOVE, BESIDE] {
                let (mut program, mut text) = page_in(window);
                program.dispatch(Act::Menu, &mut text);
                let menu = program.root().open_popup().expect("it is open");
                let last = *menu.clickable_ids().last().unwrap();
                let item = menu.find(last).unwrap().rect();
                let [head, drawing, _, options] = parts(&program);
                assert!(item.y > head.bottom());
                let covered = [drawing, options].into_iter();
                let covered = covered.filter(|part| part.intersection(item).is_some());
                assert!(covered.count() > 0, "{window:?}: {item:?}");

                click_at(&mut program, &mut text, item.center());

                let shown = program.model();
                assert!(!shown.has_menu);
                assert_eq!((shown.key, shown.count), (None, 0), "nothing below it");
            }
        }
    }

    /// A menu whose items can be clicked ([`Element::popup_takes_input`]).
    mod menu {
        use super::*;
        use crate::widget::{Button, Menu, MenuItem};

        /// What the menu shows.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Shown {
            Closed,
            List,
            Question,
        }

        /// What of the page scrolls.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Scrolling {
            /// All of it, without a region.
            Page,
            /// All of it, in a region.
            Region,
            /// Only what is below the button of the menu, in a region.
            Below,
        }

        const EVERY_SCROLLING: [Scrolling; 3] =
            [Scrolling::Page, Scrolling::Region, Scrolling::Below];

        #[derive(Debug, Clone)]
        struct Page {
            shown: Shown,
            is_enabled: bool,
            items: Vec<(&'static str, bool)>,
            chosen: &'static str,
            scrolling: Scrolling,
            /// What the question is about.
            subject: u8,
            /// Every message that did something.
            sent: Vec<&'static str>,
        }

        impl Default for Page {
            fn default() -> Self {
                Self {
                    shown: Shown::Closed,
                    is_enabled: true,
                    items: vec![
                        ("one", true),
                        ("two", false),
                        ("three", true),
                        ("add", true),
                        ("delete", true),
                    ],
                    chosen: "three",
                    scrolling: Scrolling::Page,
                    subject: 2,
                    sent: Vec::new(),
                }
            }
        }

        #[derive(Debug, Clone)]
        enum Act {
            Toggle,
            Do(&'static str),
            Escape,
            /// The device worker tells something: the page is another one.
            Report(Box<Page>),
        }

        type Menus = Program<Page, Act>;

        const WINDOW: Size = Size::new(400.0, 400.0);

        const NOTHING: [&str; 0] = [];

        fn update(page: &mut Page, act: Act) {
            match act {
                Act::Toggle if page.shown == Shown::Closed => page.shown = Shown::List,
                Act::Toggle => page.shown = Shown::Closed,
                Act::Do("delete") => page.shown = Shown::Question,
                Act::Do(name) => {
                    page.sent.push(name);
                    if name != "below" {
                        page.shown = Shown::Closed;
                    }
                }
                Act::Escape => page.sent.push("escape"),
                Act::Report(new) => *page = *new,
            }
        }

        fn block(name: &'static str) -> Element<Act> {
            Element::leaf(Block).key(name).on_click(Act::Do(name))
        }

        /// The owner of the menu is at x 270 to 302, y 40 to 72, after "before". "below" lies
        /// under the whole menu, and more of the page below that.
        fn view(page: &Page) -> Element<Act> {
            let gap = |height| Element::spacer().height(Length::Fixed(height));
            let mut menu = Menu::new(
                Button::square(crate::Glyph::MORE),
                page.shown != Shown::Closed,
                Act::Toggle,
            )
            .enabled(page.is_enabled);
            for (index, &(name, is_on)) in page.items.iter().enumerate() {
                if index == 3 {
                    menu = menu.line();
                }
                let item = MenuItem::new(name, Act::Do(name)).enabled(is_on);
                menu = menu.item(item.selected(name == page.chosen));
            }
            if page.shown == Shown::Question {
                // "yes" lies on the end of the item "delete" and has the same label: the worst
                // case.
                let answer = |label, name| Button::secondary(label).on_click(Act::Do(name));
                let (keep, act) = (answer("cancel", "no"), answer("delete", "yes"));
                menu = menu.question(page.subject, gap(130.0), keep, act);
            }
            let spacer = Element::spacer().width(Length::Fixed(250.0));
            let head = vec![
                gap(40.0),
                Element::row(vec![block("before"), spacer, menu.into()]),
            ];
            let rest = vec![
                gap(4.0),
                block("below").height(Length::Fixed(300.0)),
                gap(600.0),
            ];
            let region = |children| {
                let content = Element::column(children);
                content.height(Length::Fill).scrollable()
            };
            let root = match page.scrolling {
                Scrolling::Page => Element::column(head.into_iter().chain(rest).collect()),
                Scrolling::Region => {
                    Element::column(vec![region(head.into_iter().chain(rest).collect())])
                }
                Scrolling::Below => Element::column(vec![Element::column(head), region(rest)]),
            };
            root.on_escape(Act::Escape)
        }

        fn page_program(page: Page) -> (Menus, RecordingCanvas) {
            let mut text = RecordingCanvas::new();
            let mut program = Program::new(page, update, view, Theme::dark());
            program.resize(WINDOW, &mut text);
            (program, text)
        }

        const OWNER: Point = Point::new(286.0, 56.0);

        fn mouse(program: &mut Menus, text: &mut RecordingCanvas, point: Point) {
            // Not the second click of a double click.
            program.last_press = None;
            program.handle(InputEvent::PointerPressed(point), text);
            program.handle(InputEvent::PointerReleased(point), text);
        }

        fn key(program: &mut Menus, text: &mut RecordingCanvas, key: Key) -> bool {
            program.handle(InputEvent::Key(key), text)
        }

        fn by_mouse(page: Page) -> (Menus, RecordingCanvas) {
            let (mut program, mut text) = page_program(page);
            mouse(&mut program, &mut text, OWNER);
            assert_eq!(program.model().shown, Shown::List);
            (program, text)
        }

        fn by_key(page: Page) -> (Menus, RecordingCanvas) {
            let (mut program, mut text) = page_program(page);
            key(&mut program, &mut text, Key::Tab);
            key(&mut program, &mut text, Key::Tab);
            assert_eq!(focused(&program), Some("owner"));
            key(&mut program, &mut text, Key::Activate);
            assert_eq!(program.model().shown, Shown::List);
            (program, text)
        }

        fn name_of(program: &Menus, id: WidgetId) -> &'static str {
            match program.root().message(id) {
                Some(Act::Do(name)) => name,
                Some(Act::Toggle) => "owner",
                other => panic!("{other:?}"),
            }
        }

        fn focused(program: &Menus) -> Option<&'static str> {
            program.focused.map(|id| name_of(program, id))
        }

        fn hit(program: &Menus, point: Point) -> Option<&'static str> {
            let id = program.root().hit_test(point);
            id.map(|id| name_of(program, id))
        }

        /// Returns the middle of the `index`th thing in the menu, also of the line.
        fn entry(program: &Menus, index: usize) -> Point {
            let menu = program.root().open_popup().expect("an open menu");
            menu.children()[index].rect().center()
        }

        const ONE: usize = 0;
        const TWO_IS_OFF: usize = 1;
        const THREE: usize = 2;
        const LINE: usize = 3;
        const DELETE: usize = 5;

        /// Is on the item "delete", and on "yes" once the question is there.
        const DELETE_THEN_YES: Point = Point::new(290.0, 255.0);

        /// Returns the page of `program` with `change`, as a report of the worker.
        fn report(program: &mut Menus, text: &mut RecordingCanvas, change: impl FnOnce(&mut Page)) {
            let mut page = program.model().clone();
            change(&mut page);
            program.dispatch(Act::Report(Box::new(page)), text);
        }

        #[test]
        fn menu_press_on_an_item_leaves_it_open_and_the_release_sends_its_message() {
            let (mut program, mut text) = by_mouse(Page::default());
            let three = entry(&program, THREE);

            program.last_press = None;
            program.handle(InputEvent::PointerPressed(three), &mut text);
            assert_eq!(program.model().shown, Shown::List);
            assert_eq!(program.model().sent, NOTHING);

            program.handle(InputEvent::PointerReleased(three), &mut text);
            assert_eq!(program.model().sent, ["three"]);
            assert_eq!(program.model().shown, Shown::Closed);
            assert_eq!(focused(&program), None);
        }

        #[test]
        fn menu_release_on_another_item_sends_nothing() {
            let (mut program, mut text) = by_mouse(Page::default());
            let (one, three) = (entry(&program, ONE), entry(&program, THREE));

            program.handle(InputEvent::PointerPressed(three), &mut text);
            program.handle(InputEvent::PointerMoved(one), &mut text);
            program.handle(InputEvent::PointerReleased(one), &mut text);

            assert_eq!(program.model().sent, NOTHING);
            assert_eq!(program.model().shown, Shown::List);
        }

        #[test]
        fn menu_padding_line_and_item_that_is_off_are_nothing_and_never_the_page_below() {
            let (mut program, mut text) = by_mouse(Page::default());
            let menu = program.root().open_popup().unwrap().rect();
            let places = [
                Point::new(menu.x + 1.0, menu.center().y),
                Point::new(menu.center().x, menu.bottom() - 1.0),
                entry(&program, LINE),
                entry(&program, TWO_IS_OFF),
            ];

            for point in places {
                assert_eq!(hit(&program, point), None, "{point:?}");
                program.handle(InputEvent::PointerMoved(point), &mut text);
                assert_eq!(program.cursor(), Cursor::Arrow);
                mouse(&mut program, &mut text, point);
                assert_eq!(program.model().shown, Shown::List, "{point:?}");
            }

            assert_eq!(program.model().sent, NOTHING);
            mouse(&mut program, &mut text, OWNER);
            for point in places {
                assert_eq!(hit(&program, point), Some("below"), "a page is there");
            }
        }

        #[test]
        fn menu_item_shows_the_mouse_and_what_is_below_does_not() {
            let (mut program, mut text) = by_mouse(Page::default());
            let one = entry(&program, ONE);

            assert_eq!(hit(&program, one), Some("one"));
            program.handle(InputEvent::PointerMoved(one), &mut text);
            assert_eq!(program.cursor(), Cursor::Hand);
            let colors = program.theme().colors.clone();
            let fills = |program: &Menus| {
                let mut canvas = RecordingCanvas::new();
                program.paint(&mut canvas);
                canvas.fill_colors()
            };
            assert!(fills(&program).contains(&colors.control_hover));

            program.handle(InputEvent::PointerPressed(one), &mut text);
            assert!(fills(&program).contains(&colors.control_pressed));
        }

        #[test]
        fn menu_ring_of_the_focus_is_painted_on_top_of_the_menu() {
            let (program, _) = by_key(Page::default());
            let mut canvas = RecordingCanvas::new();

            program.paint(&mut canvas);

            let Some(DrawCall::StrokeRect { rect, stroke, .. }) = canvas.calls().last() else {
                panic!("the ring comes last");
            };
            assert_eq!(stroke.color, program.theme().colors.focus);
            assert!(rect.contains(entry(&program, THREE)));
            let white = canvas.calls().iter().filter(|call| {
                matches!(call, DrawCall::StrokeRect { stroke: other, .. } if other == stroke)
            });
            assert_eq!(white.count(), 1);
        }

        #[test]
        fn menu_items_are_clickable_controls_but_belong_to_no_region_and_no_other_control() {
            for scrolling in EVERY_SCROLLING {
                let (program, _) = by_mouse(Page {
                    scrolling,
                    ..Page::default()
                });
                let root = program.root();
                let ids = root.clickable_ids();
                let names: Vec<_> = ids.iter().map(|&id| name_of(&program, id)).collect();
                assert_eq!(
                    names,
                    ["before", "owner", "below", "one", "three", "add", "delete"]
                );

                let owner = root.popup_owner().unwrap().id();
                assert_eq!(root.control_inside(owner), None);
                for &item in &ids[3..] {
                    assert_eq!(program.region_of(item), None);
                    assert_eq!(root.control_around(item), None);
                    assert!(!root.is_tab_stop(item));
                    let identity = root.identity(item).expect("a name");
                    assert_eq!(root.find_identity(identity), Some(item));
                }
                assert_eq!(program.region_of(ids[2]), Some(0));
            }
        }

        #[test]
        fn menu_press_outside_closes_it_and_counts() {
            let (mut program, mut text) = by_mouse(Page::default());

            mouse(&mut program, &mut text, Point::new(50.0, 200.0));

            assert_eq!(program.model().sent, ["below"]);
            assert_eq!(program.model().shown, Shown::Closed);
        }

        #[test]
        fn menu_click_on_its_button_closes_it() {
            let (mut program, mut text) = by_mouse(Page::default());

            mouse(&mut program, &mut text, OWNER);

            assert_eq!(program.model().shown, Shown::Closed);
        }

        #[test]
        fn menu_closes_with_the_wheel_only_if_something_scrolled() {
            for scrolling in EVERY_SCROLLING {
                let (mut program, mut text) = by_key(Page {
                    scrolling,
                    ..Page::default()
                });
                let below = Point::new(50.0, 200.0);
                program.handle(InputEvent::PointerMoved(below), &mut text);

                program.handle(InputEvent::Wheel { notches: 1.0 }, &mut text);
                assert_eq!(program.model().shown, Shown::List);
                assert_eq!(focused(&program), Some("three"));

                // Far enough to take the button out of view, where it scrolls too.
                program.handle(InputEvent::Wheel { notches: -3.0 }, &mut text);
                assert_eq!(program.model().shown, Shown::Closed);
                assert_eq!(focused(&program), Some("owner"));
            }
        }

        #[test]
        fn menu_opened_by_the_mouse_gives_nothing_the_focus() {
            for confirm in [
                Key::Activate,
                Key::Space,
                Key::Left,
                Key::Right,
                Key::PageDown,
            ] {
                let (mut program, mut text) = by_mouse(Page::default());
                assert_eq!(focused(&program), None);

                key(&mut program, &mut text, confirm);

                assert_eq!(focused(&program), None);
                assert_eq!(program.model().shown, Shown::List);
                assert_eq!(program.model().sent, NOTHING);
            }
            for arrow in [Key::Up, Key::Down] {
                let (mut program, mut text) = by_mouse(Page::default());

                assert!(key(&mut program, &mut text, arrow));

                assert_eq!(focused(&program), Some("three"), "the marked one");
                assert!(program.shown_focus().is_some());
            }
        }

        #[test]
        fn menu_opened_by_a_key_gives_the_marked_item_the_focus_or_the_first_that_is_on() {
            let (program, _) = by_key(Page::default());
            assert_eq!(focused(&program), Some("three"));
            assert!(program.shown_focus().is_some());

            for chosen in ["nobody", "two"] {
                let (program, _) = by_key(Page {
                    chosen,
                    ..Page::default()
                });
                assert_eq!(focused(&program), Some("one"));
            }
        }

        #[test]
        fn menu_opened_by_a_key_while_its_button_is_out_of_view_comes_into_view() {
            for scrolling in EVERY_SCROLLING {
                let (mut program, mut text) = page_program(Page {
                    scrolling,
                    ..Page::default()
                });
                key(&mut program, &mut text, Key::Tab);
                key(&mut program, &mut text, Key::Tab);
                program.scroll_to(0, 200.0, &mut text);

                key(&mut program, &mut text, Key::Space);

                assert_eq!(focused(&program), Some("three"));
                let menu = program.root().open_popup().expect("an open menu").rect();
                assert_eq!(
                    menu.y,
                    program.root().popup_owner().unwrap().rect().bottom() + 8.0
                );
                assert!(menu.y >= 0.0, "{scrolling:?}");
            }
        }

        #[test]
        fn menu_keys_walk_through_the_items_that_are_on() {
            let (mut program, mut text) = by_key(Page::default());
            let mut press = |pressed| {
                assert!(key(&mut program, &mut text, pressed));
                focused(&program).unwrap()
            };

            assert_eq!(press(Key::Up), "one", "past the one that is off");
            assert_eq!(press(Key::Up), "delete", "round the end");
            assert_eq!(press(Key::Down), "one");
            assert_eq!(press(Key::Down), "three");
            assert_eq!(press(Key::Down), "add", "over the line");
            assert_eq!(press(Key::Home), "one");
            assert_eq!(press(Key::End), "delete");
            for other in [
                Key::Left,
                Key::Right,
                Key::PageUp,
                Key::PageDown,
                Key::Backspace,
            ] {
                assert!(!key(&mut program, &mut text, other));
                assert_eq!(focused(&program), Some("delete"));
            }
            assert_eq!(program.model().shown, Shown::List);
            assert_eq!(program.scrolls(), [0.0]);
        }

        #[test]
        fn menu_home_and_end_go_to_the_ends_also_without_a_focus() {
            for (pressed, name) in [(Key::Home, "one"), (Key::End, "delete")] {
                let (mut program, mut text) = by_mouse(Page::default());

                key(&mut program, &mut text, pressed);

                assert_eq!(focused(&program), Some(name));
            }
        }

        #[test]
        fn menu_enter_and_space_click_the_item_and_the_focus_goes_back_to_the_button() {
            for confirm in [Key::Activate, Key::Space] {
                let (mut program, mut text) = by_key(Page::default());

                key(&mut program, &mut text, confirm);

                assert_eq!(program.model().sent, ["three"]);
                assert_eq!(focused(&program), Some("owner"));
            }
        }

        #[test]
        fn menu_escape_closes_it_and_does_nothing_else() {
            let (mut program, mut text) = by_key(Page::default());
            assert!(key(&mut program, &mut text, Key::Escape));
            assert_eq!(program.model().shown, Shown::Closed);
            assert_eq!(focused(&program), Some("owner"));

            let (mut program, mut text) = by_mouse(Page::default());
            assert!(key(&mut program, &mut text, Key::Escape));
            assert_eq!(program.model().shown, Shown::Closed);
            assert_eq!(focused(&program), None);
            assert_eq!(program.model().sent, NOTHING, "the page stays");
        }

        #[test]
        fn menu_tab_closes_it_and_goes_on_from_the_button() {
            for (pressed, name) in [(Key::Tab, "below"), (Key::BackTab, "before")] {
                for open in [by_key, by_mouse] {
                    for shown in [Shown::List, Shown::Question] {
                        let (mut program, mut text) = open(Page::default());
                        report(&mut program, &mut text, |page| page.shown = shown);

                        key(&mut program, &mut text, pressed);

                        assert_eq!(program.model().shown, Shown::Closed);
                        assert_eq!(focused(&program), Some(name));
                        assert_eq!(program.model().sent, NOTHING);
                    }
                }
            }
        }

        #[test]
        fn menu_whose_focused_item_goes_or_is_off_gives_the_focus_to_the_marked_one() {
            let gone: fn(&mut Page) = |page| page.items.retain(|item| item.0 != "add");
            let off: fn(&mut Page) = |page| page.items[3].1 = false;
            let renamed: fn(&mut Page) = |page| page.items[3].0 = "add another";
            for change in [gone, off, renamed] {
                for (chosen, expected) in [("three", "three"), ("two", "one")] {
                    let (mut program, mut text) = by_key(Page {
                        chosen,
                        ..Page::default()
                    });
                    key(&mut program, &mut text, Key::End);
                    key(&mut program, &mut text, Key::Up);
                    assert_eq!(focused(&program), Some("add"));

                    report(&mut program, &mut text, change);

                    assert_eq!(focused(&program), Some(expected));
                }
            }
        }

        #[test]
        fn menu_keeps_the_focus_and_the_mouse_when_the_page_is_built_again() {
            let (mut program, mut text) = by_key(Page::default());
            key(&mut program, &mut text, Key::End);

            report(&mut program, &mut text, |page| {
                page.items.insert(0, ("zero", true));
            });
            assert_eq!(focused(&program), Some("delete"));

            let (mut program, mut text) = by_mouse(Page::default());
            report(&mut program, &mut text, |_| {});
            assert_eq!(focused(&program), None, "it was not opened by a key");
            assert_eq!(program.model().shown, Shown::List);
        }

        #[test]
        fn menu_without_anything_on_leaves_the_focus_on_its_button() {
            let nothing_on = || {
                let mut page = Page::default();
                page.items.iter_mut().for_each(|item| item.1 = false);
                page
            };
            let (mut program, mut text) = by_key(nothing_on());
            assert_eq!(focused(&program), Some("owner"));
            key(&mut program, &mut text, Key::Down);
            assert_eq!(focused(&program), Some("owner"));
            key(&mut program, &mut text, Key::Activate);
            assert_eq!(program.model().shown, Shown::Closed);

            let (mut program, mut text) = by_key(Page::default());
            report(&mut program, &mut text, |page| {
                page.items = nothing_on().items;
            });
            assert_eq!(focused(&program), Some("owner"));
        }

        #[test]
        fn menu_closed_by_the_model_gives_the_focus_back_to_its_button() {
            for shown in [Shown::List, Shown::Question] {
                let (mut program, mut text) = by_key(Page::default());
                report(&mut program, &mut text, |page| page.shown = shown);

                report(&mut program, &mut text, |page| page.shown = Shown::Closed);
                assert_eq!(focused(&program), Some("owner"));
            }

            let (mut program, mut text) = by_key(Page::default());
            report(&mut program, &mut text, |page| {
                page.shown = Shown::Closed;
                page.is_enabled = false;
            });
            assert_eq!(focused(&program), None, "nothing else gets it");
        }

        #[test]
        fn menu_question_begins_with_the_answer_that_is_marked() {
            let (mut program, mut text) = by_key(Page::default());
            key(&mut program, &mut text, Key::End);
            key(&mut program, &mut text, Key::Activate);
            assert_eq!(program.model().shown, Shown::Question);
            assert_eq!(focused(&program), Some("no"));
            key(&mut program, &mut text, Key::Activate);
            assert_eq!(program.model().sent, ["no"], "Enter twice deletes nothing");
            assert_eq!(focused(&program), Some("owner"));

            let (mut program, mut text) = by_mouse(Page::default());
            let delete = entry(&program, DELETE);
            mouse(&mut program, &mut text, delete);
            assert_eq!(program.model().shown, Shown::Question);
            assert_eq!(focused(&program), None);
            key(&mut program, &mut text, Key::Activate);
            assert_eq!(program.model().sent, NOTHING);
            key(&mut program, &mut text, Key::Down);
            assert_eq!(focused(&program), Some("no"));
        }

        #[test]
        fn menu_held_enter_or_space_clicks_nothing_more() {
            for confirm in [Key::Activate, Key::Space] {
                let (mut program, mut text) = by_key(Page::default());
                let mut hold = |program: &mut Menus| {
                    for _ in 0..3 {
                        program.handle(InputEvent::KeyRepeat(confirm), &mut text);
                    }
                };

                hold(&mut program);
                assert_eq!(program.model().shown, Shown::List);
                assert_eq!(program.model().sent, NOTHING);

                program.handle(InputEvent::Key(Key::End), &mut RecordingCanvas::new());
                program.handle(InputEvent::Key(confirm), &mut RecordingCanvas::new());
                hold(&mut program);
                assert_eq!(program.model().shown, Shown::Question);

                // Not even on the dangerous answer, and not on the button afterwards.
                program.handle(InputEvent::Key(Key::End), &mut RecordingCanvas::new());
                assert_eq!(focused(&program), Some("yes"));
                hold(&mut program);
                assert_eq!(program.model().sent, NOTHING);
                program.handle(InputEvent::Key(confirm), &mut RecordingCanvas::new());
                hold(&mut program);
                assert_eq!(program.model().sent, ["yes"]);
                assert_eq!(program.model().shown, Shown::Closed);
            }
        }

        #[test]
        fn menu_held_arrow_goes_on() {
            let (mut program, mut text) = by_key(Page::default());

            program.handle(InputEvent::KeyRepeat(Key::Down), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Down), &mut text);

            assert_eq!(focused(&program), Some("delete"));
        }

        #[test]
        fn menu_second_click_of_a_double_click_does_not_answer_the_question() {
            let (mut program, mut text) = by_mouse(Page::default());
            let delete = DELETE_THEN_YES;
            assert_eq!(hit(&program, delete), Some("delete"));
            mouse(&mut program, &mut text, delete);
            assert_eq!(hit(&program, delete), Some("yes"), "right under the mouse");

            for _ in 0..3 {
                click_quickly(&mut program, &mut text, delete);
            }
            assert_eq!(program.model().shown, Shown::Question);
            assert_eq!(program.model().sent, NOTHING);

            program.catch_up(Duration::from_secs(10));
            click_quickly(&mut program, &mut text, delete);
            assert_eq!(program.model().sent, ["yes"], "after a pause it is meant");
        }

        #[test]
        fn menu_second_click_of_a_double_click_on_an_item_does_not_reach_the_page_below() {
            let (mut program, mut text) = by_mouse(Page::default());
            let three = entry(&program, THREE);

            program.last_press = None;
            click_quickly(&mut program, &mut text, three);
            click_quickly(&mut program, &mut text, three);

            assert_eq!(hit(&program, three), Some("below"));
            assert_eq!(program.model().sent, ["three"]);
        }

        fn click_quickly(program: &mut Menus, text: &mut RecordingCanvas, point: Point) {
            program.handle(InputEvent::PointerPressed(point), text);
            program.handle(InputEvent::PointerReleased(point), text);
        }

        #[test]
        fn menu_built_again_while_the_mouse_is_down_clicks_only_what_was_pressed() {
            let same: fn(&mut Page) = |_| {};
            let renamed: fn(&mut Page) = |page| page.items[4].0 = "delete another";
            let off: fn(&mut Page) = |page| page.items[4].1 = false;
            let moved: fn(&mut Page) = |page| page.items.insert(0, ("zero", true));
            let question: fn(&mut Page) = |page| page.shown = Shown::Question;
            let closed: fn(&mut Page) = |page| page.shown = Shown::Closed;
            for (name, change, shown) in [
                ("same", same, Shown::Question),
                ("renamed", renamed, Shown::List),
                ("off", off, Shown::List),
                ("moved", moved, Shown::List),
                ("question", question, Shown::Question),
                ("closed", closed, Shown::Closed),
            ] {
                let (mut program, mut text) = by_mouse(Page::default());
                let delete = DELETE_THEN_YES;
                assert_eq!(hit(&program, delete), Some("delete"));
                program.last_press = None;
                program.handle(InputEvent::PointerPressed(delete), &mut text);

                report(&mut program, &mut text, change);
                program.handle(InputEvent::PointerReleased(delete), &mut text);

                assert_eq!(program.model().shown, shown, "{name}");
                assert_eq!(program.model().sent, NOTHING, "{name}");
            }
        }

        #[test]
        fn menu_question_about_something_else_takes_no_answer_to_the_one_before() {
            let question = || Page {
                shown: Shown::Question,
                ..Page::default()
            };
            let (mut program, mut text) = page_program(question());
            let yes = DELETE_THEN_YES;
            assert_eq!(hit(&program, yes), Some("yes"));

            program.handle(InputEvent::PointerPressed(yes), &mut text);
            report(&mut program, &mut text, |page| page.subject = 3);
            program.handle(InputEvent::PointerReleased(yes), &mut text);
            assert_eq!(program.model().sent, NOTHING);

            program.last_press = None;
            program.handle(InputEvent::PointerPressed(yes), &mut text);
            program.handle(InputEvent::PointerMoved(OWNER), &mut text);
            program.handle(InputEvent::PointerReleased(OWNER), &mut text);
            report(&mut program, &mut text, |page| page.subject = 4);
            click_quickly(&mut program, &mut text, yes);
            assert_eq!(program.model().sent, NOTHING, "a double click");

            key(&mut program, &mut text, Key::End);
            assert_eq!(focused(&program), Some("yes"));
            report(&mut program, &mut text, |page| page.subject = 5);
            assert_eq!(focused(&program), Some("no"));
        }

        #[test]
        fn menu_question_takes_left_and_right_as_up_and_down() {
            for (pressed, held) in [
                (Key::Left, false),
                (Key::Right, false),
                (Key::Up, false),
                (Key::Down, false),
                (Key::Right, true),
            ] {
                let (mut program, mut text) = by_mouse(Page::default());
                report(&mut program, &mut text, |page| page.shown = Shown::Question);
                let event = if held {
                    InputEvent::KeyRepeat(pressed)
                } else {
                    InputEvent::Key(pressed)
                };

                for name in ["no", "yes", "no"] {
                    assert!(program.handle(event, &mut text));
                    assert_eq!(focused(&program), Some(name), "{pressed:?}");
                }
                assert_eq!(program.model().sent, NOTHING);
            }
        }

        #[test]
        fn held_escape_closes_the_menu_and_then_nothing_of_the_page() {
            let (mut program, mut text) = by_key(Page::default());

            key(&mut program, &mut text, Key::Escape);
            for _ in 0..3 {
                program.handle(InputEvent::KeyRepeat(Key::Escape), &mut text);
            }
            assert_eq!(program.model().shown, Shown::Closed);
            assert_eq!(program.model().sent, NOTHING);

            key(&mut program, &mut text, Key::Escape);
            program.handle(InputEvent::KeyRepeat(Key::Escape), &mut text);
            assert_eq!(program.model().sent, ["escape"], "a new press counts once");
        }

        #[test]
        #[cfg(debug_assertions)]
        #[should_panic(expected = "leaves its popup open")]
        fn popup_whose_message_does_not_close_it_panics() {
            let mut text = RecordingCanvas::new();
            let view = |_: &Page| block("below").popup(Element::leaf(Block));
            let mut program = Program::new(Page::default(), update, view, Theme::dark());
            program.resize(WINDOW, &mut text);

            program.handle(InputEvent::Key(Key::Escape), &mut text);
        }

        #[test]
        fn menu_opened_while_the_mouse_is_down_on_the_page_gets_no_click() {
            let (mut program, mut text) = page_program(Page::default());
            let point = Point::new(200.0, 200.0);
            program.handle(InputEvent::PointerPressed(point), &mut text);
            assert_eq!(hit(&program, point), Some("below"));

            report(&mut program, &mut text, |page| page.shown = Shown::List);
            program.handle(InputEvent::PointerReleased(point), &mut text);

            assert_eq!(program.model().sent, NOTHING);
        }

        #[test]
        fn menu_is_the_only_popup_while_the_mouse_rests_on_something_with_a_hint() {
            let mut text = RecordingCanvas::new();
            let view = |page: &Page| {
                let hint = || Element::leaf(Block).width(Length::Fixed(77.0));
                let sign = block("sign").popup_on_hover(hint, false);
                Element::column(vec![Element::row(vec![sign]), view(page)])
            };
            let mut program = Program::new(Page::default(), update, view, Theme::dark());
            program.resize(WINDOW, &mut text);
            for _ in 0..3 {
                key(&mut program, &mut text, Key::Tab);
            }
            key(&mut program, &mut text, Key::Activate);
            let menu = program.root().open_popup().expect("the menu").rect();

            program.handle(InputEvent::PointerMoved(Point::new(10.0, 10.0)), &mut text);
            assert!(program.awaited_hint().is_some());
            program.open_hint(&mut text);

            assert_eq!(program.root().open_popup().unwrap().rect(), menu);
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            let is_hint = |call: &&DrawCall| matches!(call, DrawCall::FillRect { rect, .. } if (rect.width - 77.0).abs() < 0.5);
            assert_eq!(canvas.calls().iter().filter(is_hint).count(), 0);
        }

        #[test]
        fn menu_whose_button_goes_out_of_view_leaves_it_the_focus() {
            let (mut program, mut text) = by_key(Page {
                scrolling: Scrolling::Region,
                ..Page::default()
            });
            let one = entry(&program, ONE);
            assert_eq!(hit(&program, one), Some("one"));

            program.scroll_to(0, 200.0, &mut text);

            assert!(program.root().open_popup().is_none());
            assert_eq!(hit(&program, one), Some("below"));
            assert_eq!(focused(&program), Some("owner"));
        }

        #[test]
        fn menu_lies_below_its_button_with_their_right_edges_in_line() {
            let (program, _) = by_mouse(Page::default());

            let menu = program.root().open_popup().unwrap().rect();

            assert_eq!((menu.right(), menu.y), (302.0, 80.0));
            assert_eq!(menu.width, 200.0);
        }
    }
    /// What can be done with a page by the ids of its description.
    mod acting {
        use super::*;
        use crate::hsv::Hsv;
        use crate::tell::{Kind, Node};
        use crate::theme::Color;
        use crate::widget::{
            Button, ColorStrip, Equalizer, HelpButton, HexField, Menu, MenuItem, NumberField,
            Slider, Steps, TextField,
        };

        /// What the page sent, with the last text of the field in it.
        #[derive(Debug, Default, PartialEq)]
        struct Model {
            sent: Vec<i64>,
            typed: String,
        }

        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Msg {
            Send(i64),
            Type(Typing),
        }

        fn update(model: &mut Model, msg: Msg) {
            match msg {
                Msg::Send(number) => model.sent.push(number),
                Msg::Type(typing) => typing.apply(&mut model.typed, 20),
            }
        }

        fn send(number: impl Into<i64>) -> Msg {
            Msg::Send(number.into())
        }

        /// Returns a program with the page `view` in a window of 400 x 200.
        fn acting(
            view: impl Fn(&Model) -> Element<Msg> + 'static,
        ) -> (Program<Model, Msg>, RecordingCanvas) {
            let mut text = RecordingCanvas::new();
            let mut program = Program::new(Model::default(), update, view, Theme::dark());
            program.resize(Size::new(400.0, 200.0), &mut text);
            (program, text)
        }

        /// Returns the only node of this `kind`.
        fn node(program: &Program<Model, Msg>, kind: Kind) -> Node {
            let nodes = program.describe().nodes.into_iter();
            let mut nodes = nodes.filter(|node| node.telling.kind == kind);
            let node = nodes.next().expect("a node of this kind");
            assert_eq!(nodes.next(), None, "another one");
            node
        }

        /// Sets the only element of this `kind` to `number`; returns what that sent.
        fn sent_by(
            view: impl Fn(&Model) -> Element<Msg> + 'static,
            kind: Kind,
            number: f64,
        ) -> Vec<i64> {
            let (mut program, mut text) = acting(view);
            let node = node(&program, kind);
            assert!(node.can.number);
            program.act(node.id, Act::Number(number), &mut text);
            program.model().sent.clone()
        }

        fn button() -> Element<Msg> {
            Button::primary("Apply").on_click(send(1)).into()
        }

        /// A field for a number of three digits.
        fn field() -> NumberField<Msg> {
            NumberField::new(70)
                .digits(3)
                .on_commit(|number| Some(send(number)))
        }

        /// A slider over 0, 100, 200 and so on up to 2000, at 1600, whose field shows 1650.
        fn slider() -> Element<Msg> {
            let field = NumberField::new(1650);
            let value_at = |position| u32::try_from(position).unwrap_or_default() * 100;
            let slider = Slider::new(16, 21, |position| send(i64::try_from(position).unwrap()));
            slider.with_field(field, value_at)
        }

        #[test]
        fn act_click_sends_the_message_of_a_click() {
            let (mut program, mut text) = acting(|_| button());
            let button = node(&program, Kind::Button);
            let revision = program.revision();

            assert!(program.act(button.id, Act::Click, &mut text));

            assert_eq!(program.model().sent, [1]);
            assert_eq!(program.describe().focus, Some(button.id));
            assert!(program.revision() > revision);
        }

        #[test]
        fn act_on_a_disabled_control_sends_nothing() {
            let (mut program, mut text) = acting(|_| {
                let slider = Slider::new(1, 3, |_| send(1)).enabled(false);
                let field = field().enabled(false);
                let button = Button::primary("Apply").into();
                Element::column(vec![button, slider.into(), field.into()])
            });

            for node in program.describe().nodes {
                let text_act = Act::Text("5".to_owned());
                for act in [Act::Click, Act::Focus, Act::Number(2.0), text_act] {
                    assert!(!program.act(node.id, act, &mut text));
                }
            }

            assert_eq!(program.model().sent, []);
            assert_eq!(program.describe().focus, None);
        }

        #[test]
        fn act_under_an_open_menu_sends_nothing() {
            let (mut program, mut text) = acting(|model| {
                let is_open = model.sent.last() == Some(&5);
                let menu = Menu::new(
                    Button::secondary("More"),
                    is_open,
                    send(if is_open { 6 } else { 5 }),
                );
                let menu = menu.item(MenuItem::new("Delete", send(7)));
                Element::column(vec![Element::row(vec![button()]).key("page"), menu.into()])
            });
            let page = program.describe().nodes;
            let (below, more) = (page[0].id, page[1].id);

            // Opened like with a key: the focus is in the menu.
            program.act(more, Act::Click, &mut text);
            let item = node(&program, Kind::MenuItem);
            assert_eq!(program.describe().focus, Some(item.id));
            for act in [Act::Click, Act::Focus, Act::Reveal] {
                assert!(!program.act(below, act, &mut text));
            }
            assert_eq!(program.model().sent, [5]);

            assert!(program.act(item.id, Act::Click, &mut text));
            assert_eq!(program.model().sent, [5, 7]);
            assert_eq!(program.describe().focus, Some(more));
        }

        #[test]
        fn act_elsewhere_closes_an_open_explanation_first() {
            let (mut program, mut text) = acting(|model| {
                let is_open = model.sent.last() == Some(&5);
                let help = HelpButton::new("Why", is_open, send(if is_open { 6 } else { 5 }));
                Element::column(vec![button(), help.into()])
            });
            let page = program.describe().nodes;
            let (apply, help) = (page[0].id, page[1].id);

            program.act(help, Act::Click, &mut text);
            program.act(help, Act::Focus, &mut text);
            assert_eq!(program.model().sent, [5], "the focus leaves it open");
            program.act(apply, Act::Click, &mut text);
            assert_eq!(program.model().sent, [5, 6, 1]);

            program.act(help, Act::Click, &mut text);
            program.act(help, Act::Click, &mut text);
            assert_eq!(program.model().sent, [5, 6, 1, 5, 6]);
        }

        #[test]
        fn act_number_sets_the_nearest_position() {
            let set = |number| sent_by(|_| slider(), Kind::Slider, number);

            assert_eq!(set(820.0), [8]);
            assert_eq!(set(9999.0), [20]);
            assert_eq!(set(-5.0), [0]);
            assert_eq!(set(1e20), [20]);
            assert_eq!(set(-1e20), [0]);
            assert_eq!(set(1600.0), [16], "the field shows 1650");
            assert_eq!(set(1650.0), [], "that is its value");
            assert_eq!(set(f64::NAN), []);
        }

        #[test]
        fn act_number_sets_an_equalizer_in_decibels() {
            let equalizer = |_: &Model| {
                let equalizer = Equalizer::new(90, 5, |tenths| tenths.to_string());
                equalizer.per_decibel(10).band("32", -11, send).into()
            };
            let set = |number| sent_by(equalizer, Kind::Slider, number);

            assert_eq!(set(3.4), [35]);
            assert_eq!(set(-20.0), [-90]);
            assert_eq!(set(-1.1), [], "that is its value");
            let uneven = |_: &Model| {
                let equalizer = Equalizer::new(12, 5, |value| value.to_string());
                equalizer.band("32", 0, send).into()
            };
            let set = |number| sent_by(uneven, Kind::Slider, number);
            assert_eq!([set(12.0), set(-13.0), set(9.0)], [[12], [-12], [10]]);
            let (program, _) = acting(equalizer);
            let range = node(&program, Kind::Slider).telling.range.unwrap();
            let parts = [range.value, range.min, range.max, range.step];
            assert_eq!(parts, [-1.1, -9.0, 9.0, 0.5]);
        }

        #[test]
        fn act_number_sets_a_field_steps_and_a_color() {
            let steps = |chosen: bool| {
                move |_: &Model| {
                    let steps = Steps::new(1, 5, |at| send(i64::try_from(at).unwrap()));
                    steps.chosen(chosen).into()
                }
            };
            let strip = |_: &Model| {
                let strip = ColorStrip::new(Hsv::new(0, 100, 50));
                strip.on_pick(|color, _| send(color.value())).into()
            };
            let number = |number| sent_by(|_| field().into(), Kind::Number, number);

            assert_eq!(number(12.4), [12]);
            assert_eq!(number(5000.0), [999], "three digits at most");
            assert_eq!(number(70.0), []);
            let no_digits = |_: &Model| field().digits(0).into();
            assert_eq!(sent_by(no_digits, Kind::Number, 8.0), [8], "one at least");
            assert_eq!(sent_by(steps(true), Kind::Slider, 4.0), [3]);
            assert_eq!(sent_by(steps(true), Kind::Slider, 2.0), []);
            assert_eq!(sent_by(steps(false), Kind::Slider, 2.0), [1]);
            assert_eq!(sent_by(strip, Kind::Slider, 80.2), [80]);
            assert_eq!(sent_by(strip, Kind::Slider, 50.0), []);
        }

        #[test]
        fn act_text_replaces_what_a_field_holds() {
            let (mut program, mut text) = acting(|model| {
                let hex = HexField::new(Color::from_hex(0)).on_commit(|color| Some(send(color.g)));
                let typed = TextField::new(model.typed.clone(), "Search", Msg::Type);
                Element::column(vec![field().into(), hex.into(), typed.into()])
            });
            let page = program.describe().nodes;
            let mut write = |program: &mut Program<Model, Msg>, node: usize, new: &str| {
                let id = page[node].id;
                program.act(id, Act::Text(new.to_owned()), &mut text)
            };

            assert!(write(&mut program, 0, "120"));
            assert!(!write(&mut program, 0, "12 ms"));
            assert!(!write(&mut program, 0, "1234"), "three digits at most");
            assert!(write(&mut program, 1, "#001100"));
            assert!(!write(&mut program, 1, "#0011"));
            assert_eq!(program.model().sent, [120, 17]);

            assert!(write(&mut program, 2, "Wave"));
            assert!(write(&mut program, 2, "Rain\n"));
            assert_eq!(program.model().typed, "Rain");
        }

        #[test]
        fn act_focus_scrolls_into_view() {
            let (mut program, mut text) = acting(|_| {
                let tall = Element::leaf(Block).height(Length::Fixed(900.0));
                Element::column(vec![tall, button()])
            });
            let button = node(&program, Kind::Button);
            assert!(button.seen.is_none());

            assert!(program.act(button.id, Act::Focus, &mut text));
            let shown = node(&program, Kind::Button);
            assert!(shown.seen.is_some());
            assert_eq!(program.describe().focus, Some(button.id));

            program.handle(InputEvent::Key(Key::Escape), &mut text);
            program.handle(InputEvent::Wheel { notches: 99.0 }, &mut text);
            assert!(program.act(button.id, Act::Reveal, &mut text));
            assert!(node(&program, Kind::Button).seen.is_some());
            assert_eq!(program.describe().focus, None);
            assert_eq!(program.model().sent, []);
        }

        #[test]
        fn act_commits_typed_digits_first() {
            let (mut program, mut text) =
                acting(|_| Element::column(vec![field().into(), button()]));
            let (field, button) = (
                node(&program, Kind::Number).id,
                node(&program, Kind::Button).id,
            );
            let mut type_digit = |program: &mut Program<Model, Msg>| {
                program.act(field, Act::Focus, &mut text);
                program.handle(InputEvent::Text('5'), &mut text);
            };

            type_digit(&mut program);
            program.act(field, Act::Focus, &mut RecordingCanvas::new());
            assert_eq!(program.model().sent, [], "still being typed");
            program.act(button, Act::Click, &mut RecordingCanvas::new());
            assert_eq!(program.model().sent, [5, 1]);

            // A number for the field itself goes in place of the digits.
            type_digit(&mut program);
            program.act(field, Act::Number(8.0), &mut RecordingCanvas::new());
            program.handle(InputEvent::Key(Key::Activate), &mut RecordingCanvas::new());
            assert_eq!(program.model().sent, [5, 1, 8]);
        }

        #[test]
        fn act_that_drops_an_empty_draft_elsewhere_paints_again() {
            let (mut program, mut text) = acting(|_| {
                let other = Element::from(field()).key("other");
                Element::column(vec![field().into(), other])
            });
            let page = program.describe().nodes;
            program.act(page[0].id, Act::Focus, &mut text);
            program.handle(InputEvent::Text('5'), &mut text);
            program.handle(InputEvent::Key(Key::Backspace), &mut text);

            // The other field has that value already.
            assert!(program.act(page[1].id, Act::Number(70.0), &mut text));

            assert_eq!(program.model().sent, []);
        }

        #[test]
        fn act_with_a_refused_value_keeps_the_typed_digits() {
            let nothing = Act::Text(String::new());
            for act in [
                Act::Text("12 ms".to_owned()),
                nothing,
                Act::Number(f64::NAN),
            ] {
                let (mut program, mut text) = acting(|_| field().into());
                let field = node(&program, Kind::Number).id;
                program.act(field, Act::Focus, &mut text);
                program.handle(InputEvent::Text('5'), &mut text);

                assert!(!program.act(field, act, &mut text));
                program.handle(InputEvent::Key(Key::Activate), &mut text);

                assert_eq!(program.model().sent, [5]);
            }
        }

        #[test]
        fn act_click_out_of_view_shows_what_has_the_focus() {
            let (mut program, mut text) = acting(|_| {
                let tall = Element::leaf(Block).height(Length::Fixed(900.0));
                Element::column(vec![tall, button()])
            });
            let button = node(&program, Kind::Button).id;

            program.act(button, Act::Click, &mut text);

            assert_eq!(program.model().sent, [1]);
            assert_eq!(program.describe().focus, Some(button));
            assert!(node(&program, Kind::Button).seen.is_some());
        }

        #[test]
        fn act_focus_refuses_what_tab_skips() {
            let (mut program, mut text) = acting(|_| button().skipped_by_tab());
            let button = node(&program, Kind::Button);
            assert!(!button.can.focus);

            assert!(!program.act(button.id, Act::Focus, &mut text));

            assert_eq!(program.describe().focus, None);
        }

        #[test]
        fn act_with_an_old_id_does_nothing() {
            let (mut program, mut text) = acting(|model| {
                let once = model.sent.is_empty().then(button);
                Element::column(once.into_iter().collect())
            });
            let button = node(&program, Kind::Button).id;
            program.act(button, Act::Click, &mut text);

            assert!(!program.act(button, Act::Click, &mut text));

            assert_eq!(program.model().sent, [1]);
        }

        #[test]
        fn act_without_a_key_or_with_one_of_two_does_nothing() {
            let (mut program, mut text) = acting(|_| {
                let plain = Element::leaf(Block).on_click(send(1));
                Element::column(vec![plain, button(), button()])
            });

            for node in program.describe().nodes {
                assert!(!program.act(node.id, Act::Click, &mut text));
            }

            assert_eq!(program.model().sent, []);
        }

        #[test]
        fn act_while_the_mouse_drags_does_nothing() {
            let (mut program, mut text) = acting(|_| Element::column(vec![button(), slider()]));
            let button = node(&program, Kind::Button).id;
            let slider = node(&program, Kind::Slider).rect.center();
            program.handle(InputEvent::PointerPressed(slider), &mut text);

            assert!(!program.act(button, Act::Click, &mut text));

            assert_eq!(program.model().sent, []);
        }
    }
}
