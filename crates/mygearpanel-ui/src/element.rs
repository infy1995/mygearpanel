//! The element tree: layout, painting and hit testing.
//!
//! # Design
//!
//! The UI follows the Elm architecture. The app keeps all state in one
//! model and describes the screen with a pure function
//! `view(&Model) -> Element<Msg>`. After every change the tree is built
//! again from scratch; nothing in it is mutated by the app. A click turns
//! into a message (`Msg`), the app's `update` changes the model, and the
//! next `view` shows the result (see [`crate::program`]).
//!
//! An [`Element`] is either
//!
//! - a **leaf**: something that measures and paints itself, described by
//!   the [`Draw`] trait (a text, an icon, a button face, a progress bar), or
//! - a **stack**: children placed in a row or a column, with spacing,
//!   padding, cross-axis alignment and an optional background ([`Draw`]
//!   again, e.g. the card surface).
//!
//! Every element also has a width and a height ([`Length`]) and may carry a
//! message that is sent when it is clicked.
//!
//! Layout is two small passes. **Measure** returns the natural size of an
//! element for the space available (text wraps at the available width).
//! **Layout** gives every element its rectangle: in a stack, children with
//! [`Length::Hug`] or [`Length::Fixed`] get their natural size along the
//! main axis, and the space left over is shared equally by the children
//! with [`Length::Fill`]. Across the main axis children are aligned by
//! [`Align`]. A stack can be a scrolling region ([`Element::scrollable`]):
//! its content keeps its natural height and only the part inside the region
//! is painted and hit. A part of the page can have two densities
//! ([`Element::tightens`]): layout first measures it roomy and makes it tight if it
//! would be higher than its place. Layout also numbers the elements in tree order; the number
//! ([`WidgetId`]) identifies an element for hover, press and keyboard focus
//! until the next rebuild. The keyboard focus outlives a rebuild by the
//! element's key ([`Element::key`]), which every control on a page has.
//!
//! Widgets (`crate::widget`) are small builders that produce elements; the
//! app only composes widgets.

use std::any::Any;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::time::Duration;

use crate::arrange::{Arrangement, DeskItem, DrawingRoom, arrange, desk};
use crate::canvas::{Canvas, TextMeasure};
use crate::geometry::{Point, Rect, Size};
use crate::held_key::{AskedKeys, ScanCode};
use crate::raw_key::{RawKey, RawKeys};
use crate::tell::{
    Can, Description, Kind, Names, News, Node, NodeId, PartTelling, Telling, Tone, name_of,
};
use crate::theme::{Space, Theme};
use crate::widget::{ScrollBar, Surface, SurfaceTone, paint_outer_ring};

/// How much space an element takes along one axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Length {
    /// As much as the content needs.
    #[default]
    Hug,
    /// An equal share of the space the parent has left.
    Fill,
    /// Exactly this many DIPs.
    Fixed(f32),
}

/// The direction in which a stack places its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Left to right (a row).
    Horizontal,
    /// Top to bottom (a column).
    Vertical,
}

/// Where children sit across the main axis of their stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// At the top (in a row) or the left (in a column).
    Start,
    /// In the middle.
    Center,
    /// At the bottom (in a row) or the right (in a column).
    End,
    /// Stretched over the whole stack.
    Stretch,
}

/// Identifies an element of the current tree, see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct WidgetId(u32);

/// Identifies an element across rebuilds: its key and those of the elements
/// around it (see [`Element::key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Identity(u64);

impl Identity {
    /// Returns the identity of `key` inside `scope`.
    fn new(scope: Option<Self>, key: u64) -> Self {
        Self(hash_of(&(scope, key)))
    }

    /// Returns the identity of the part with the number `part` of this element.
    pub(crate) fn part(self, part: usize) -> Self {
        Self(hash_of(&(self, part)))
    }

    /// Returns the lower and the upper half of its number.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the other half has the rest"
    )]
    pub(crate) fn halves(self) -> [i32; 2] {
        [self.0 as i32, (self.0 >> 32) as i32]
    }
}

/// Returns the same number for the same `value` for as long as the app runs.
fn hash_of(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// What the user is doing with an element right now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct State {
    /// The mouse is over the element.
    pub hovered: bool,
    /// The mouse button went down on the element and is still down.
    pub pressed: bool,
    /// While the element is being dragged: where the mouse is along its
    /// track, from 0.0 (start) to 1.0 (end). The message for it is only
    /// sent on release; until then this is the value to show. Inside a
    /// stack that shares its drag ([`Element::share_drag`]), every element
    /// gets the drag of the adjustable element in it.
    pub drag: Option<f32>,
    /// While digits are typed into the element (see [`Element::on_edit`] and
    /// [`Element::on_edit_hex`]): the digits typed so far, shown instead of
    /// the value.
    pub draft: Option<Draft>,
    /// The frame being drawn across the element (see [`Element::on_pick`]).
    pub area: Option<Area>,
    /// The part of the element under the mouse, for a drawing whose parts are clicked
    /// (see [`Draw::clicked_part`]).
    pub part: Option<usize>,
    /// The element has the keyboard focus. Its ring is painted for it; this
    /// is for what the arrow keys do inside the element.
    pub focused: bool,
    /// Where the mouse is, while it is over an element that follows it (see
    /// [`Element::follow_pointer`]).
    pub pointer: Option<Point>,
}

/// Which elements are hovered, pressed and dragged, passed to
/// [`Element::paint`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Interaction {
    /// The clickable element under the mouse.
    pub hovered: Option<WidgetId>,
    /// The clickable element being pressed.
    pub pressed: Option<WidgetId>,
    /// The adjustable element being dragged, with the mouse position
    /// along its track (see [`State::drag`]).
    pub drag: Option<(WidgetId, f32)>,
    /// The drag of the adjustable element in the stack being painted, when
    /// the stack shares it (see [`Element::share_drag`]).
    pub shared_drag: Option<f32>,
    /// The editable element being typed into, with its digits so far.
    pub draft: Option<(WidgetId, Draft)>,
    /// The element whose parts are being picked, with the frame so far.
    pub area: Option<(WidgetId, Area)>,
    /// The part under the mouse and its element (see [`State::part`]).
    pub part: Option<(WidgetId, usize)>,
    /// The element with the keyboard focus.
    pub focused: Option<WidgetId>,
    /// Where the mouse is, while it is over an element that follows it.
    pub pointer: Option<Point>,
}

impl Interaction {
    /// Returns the state of element `id`.
    #[must_use]
    pub fn state_of(&self, id: WidgetId) -> State {
        State {
            hovered: self.hovered == Some(id),
            pressed: self.pressed == Some(id),
            drag: self
                .drag
                .filter(|(dragged, _)| *dragged == id)
                .map(|(_, fraction)| fraction)
                .or(self.shared_drag),
            draft: self
                .draft
                .filter(|(edited, _)| *edited == id)
                .map(|(_, draft)| draft),
            area: self
                .area
                .filter(|(framed, _)| *framed == id)
                .map(|(_, area)| area),
            part: self
                .part
                .filter(|(parted, _)| *parted == id)
                .map(|(_, part)| part),
            focused: self.focused == Some(id),
            // The element knows whether it follows the mouse.
            pointer: None,
        }
    }
}

/// One change a user asks of an adjustable element (a slider).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Adjust {
    /// Go to a position along the track, 0.0 (start) to 1.0 (end). Values
    /// outside that range are allowed; the receiver limits them.
    To(f32),
    /// Move by this many steps (arrow keys).
    Step(i32),
    /// Move by this many pages (Page Up and Page Down).
    Page(i32),
    /// Go to the start (Home).
    First,
    /// Go to the end (End).
    Last,
}

/// The frame the user draws across an element with the mouse, as parts of
/// the size of the element: from (0, 0), its top left corner, to (1, 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// Where the mouse button went down.
    pub from: Point,
    /// Where the mouse is now.
    pub to: Point,
    /// The size of the element in DIPs, for a drawing whose parts have sizes in DIPs too.
    pub size: Size,
}

/// One request to an element whose parts are picked (a map), see
/// [`Element::on_pick`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    /// Pick what this frame touches. A click is a frame without a size.
    Area(Area),
    /// Go to the next part: this many to the right and down (arrow keys).
    Move(i8, i8),
    /// Click the part with this number, as a program does that was told of it
    /// ([`Telling::parts`](crate::tell::Telling::parts)).
    Part(usize),
    /// Go to the part with this number, as the arrow keys do.
    Cursor(usize),
    /// Pick or drop the part gone to (Enter or Space).
    Toggle,
    /// Drop everything picked (Escape).
    Clear,
}

/// One request to an editable element (a typed field), see
/// [`Element::on_edit`] and [`Element::on_edit_hex`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Use this typed number (Enter, or the focus moved away). A draft
    /// without digits is dropped instead, so nothing is sent.
    Commit(u32),
    /// Move by this many steps from the value shown (arrow up and down).
    Step(i32),
}

/// One change of the text of a field, see [`Element::on_type`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    /// This character was typed.
    Character(char),
    /// The last character goes.
    Backspace,
    /// The whole text goes.
    Clear,
}

impl Typing {
    /// Changes `text`, which never gets longer than `max` characters.
    pub fn apply(self, text: &mut String, max: usize) {
        match self {
            Self::Character(character) => {
                if text.chars().count() < max {
                    text.push(character);
                }
            }
            Self::Backspace => {
                text.pop();
            }
            Self::Clear => text.clear(),
        }
    }
}

/// Where a drag that is still going on is, see [`Element::on_drag`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drag {
    /// On an adjustable element: the position along its track, as in
    /// [`Adjust::To`], from 0.0 (start) to 1.0 (end).
    Along(f32),
    /// On an element whose parts are picked: where it began and where the mouse is,
    /// each from (0, 0), the top left corner of the element, to (1, 1).
    At(Area),
}

/// One request to come closer to a place on an element or to go away from it, see
/// [`Element::on_zoom`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    /// How many wheel notches closer; negative is away.
    pub notches: f32,
    /// The place along the element's [`Draw::track`], from 0.0 (start) to 1.0
    /// (end), that stays where it is.
    pub at: f32,
}

/// What an element tells while it is dragged, see [`Element::on_drag`].
struct DragPreview<Msg> {
    preview: Rc<dyn Fn(Drag) -> Option<Msg>>,
    cancelled: Msg,
}

/// What turns picks into messages (see [`Element::on_pick`]).
pub(crate) type Picker<Msg> = Rc<dyn Fn(Pick) -> Option<Msg>>;

/// What the program keeps of an element with [`Element::on_drag`] from the
/// press on: the view its preview rebuilds knows nothing of where the drag
/// started.
pub(crate) struct DragStart<Msg> {
    pub(crate) identity: Option<Identity>,
    pub(crate) cancelled: Msg,
    on_adjust: Option<Rc<dyn Fn(Adjust) -> Option<Msg>>>,
    on_pick: Option<Picker<Msg>>,
}

impl<Msg> DragStart<Msg> {
    /// Returns the message for `adjust` as the element was at the press.
    pub(crate) fn adjustment(&self, adjust: Adjust) -> Option<Msg> {
        self.on_adjust
            .as_ref()
            .and_then(|on_adjust| on_adjust(adjust))
    }

    /// Returns the message for `pick` as the element was at the press.
    pub(crate) fn pick(&self, pick: Pick) -> Option<Msg> {
        self.on_pick.as_ref().and_then(|on_pick| on_pick(pick))
    }
}

/// The digits typed into an editable element so far, at most its limit
/// (never more than [`Draft::MAX_DIGITS`]). A draft of a color code takes
/// hexadecimal digits, see [`Draft::hex`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draft {
    digits: [u8; Self::MAX_DIGITS],
    len: usize,
    limit: usize,
    base: Base,
}

/// What the digits of an editable element are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Base {
    /// A number of any length up to the limit.
    Decimal,
    /// A color code: every one of its [`Draft::HEX_DIGITS`] digits counts.
    Hex,
}

impl Draft {
    /// The most digits a draft can hold. Nine digits always fit a `u32`.
    pub const MAX_DIGITS: usize = 9;

    /// The digits of a color code (`rrggbb`).
    pub const HEX_DIGITS: usize = 6;

    /// Creates an empty draft taking at most `limit` digits (1 to
    /// [`Draft::MAX_DIGITS`]).
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        let limit = if limit == 0 {
            1
        } else if limit > Self::MAX_DIGITS {
            Self::MAX_DIGITS
        } else {
            limit
        };
        Self {
            digits: [0; Self::MAX_DIGITS],
            len: 0,
            limit,
            base: Base::Decimal,
        }
    }

    /// Creates an empty draft of a color code.
    const fn empty_hex() -> Self {
        let mut draft = Self::new(Self::HEX_DIGITS);
        draft.base = Base::Hex;
        draft
    }

    /// Creates a draft holding the digits of `value`, as many as `limit`
    /// allows, so Backspace on a shown number removes its last digit.
    #[must_use]
    pub fn of(value: u32, limit: usize) -> Self {
        let mut draft = Self::new(limit);
        for character in value.to_string().chars() {
            draft.push(character);
        }
        draft
    }

    /// Creates a draft of a color code holding the six digits of `value`
    /// (`0xrrggbb`), leading zeros included.
    #[must_use]
    pub fn hex(value: u32) -> Self {
        let mut draft = Self::empty_hex();
        for character in format!("{value:06x}").chars() {
            draft.push(character);
        }
        draft
    }

    /// Adds `character` if it is a digit and there is room; returns whether
    /// it was added.
    pub fn push(&mut self, character: char) -> bool {
        if self.len >= self.limit {
            return false;
        }
        let Some(slot) = self.digits.get_mut(self.len) else {
            return false;
        };
        let Ok(byte) = u8::try_from(character) else {
            return false;
        };
        let is_digit = match self.base {
            Base::Decimal => byte.is_ascii_digit(),
            Base::Hex => byte.is_ascii_hexdigit(),
        };
        if !is_digit {
            return false;
        }
        *slot = byte.to_ascii_lowercase();
        self.len += 1;
        true
    }

    /// Removes the last digit; returns whether there was one.
    pub fn pop(&mut self) -> bool {
        let had_digit = self.len > 0;
        self.len = self.len.saturating_sub(1);
        had_digit
    }

    /// Returns the digits typed so far.
    #[must_use]
    pub fn as_str(&self) -> &str {
        let digits = self.digits.get(..self.len).unwrap_or_default();
        std::str::from_utf8(digits).unwrap_or_default()
    }

    /// Returns the typed number; `None` when there are no digits, or fewer
    /// than all of a color code.
    #[must_use]
    pub fn value(&self) -> Option<u32> {
        match self.base {
            Base::Decimal => self.as_str().parse().ok(),
            Base::Hex if self.len < self.limit => None,
            Base::Hex => u32::from_str_radix(self.as_str(), 16).ok(),
        }
    }

    /// Returns the number that `text` is when typed in place of these digits as a whole; a
    /// color code may begin with "#".
    #[must_use]
    pub fn value_of(mut self, text: &str) -> Option<u32> {
        self.len = 0;
        let mut digits = text.trim_start_matches('#').chars();
        digits
            .all(|digit| self.push(digit))
            .then_some(self)?
            .value()
    }
}

/// The elements that the user points at: the one under the mouse and the one with the ring
/// of the focus.
pub(crate) type Pointed = [Option<WidgetId>; 2];

/// What takes a typed text, see [`Element::on_type`].
struct Typed<Msg> {
    is_empty: bool,
    on_type: Box<dyn Fn(Typing) -> Msg>,
}

/// What an editable element shows and takes, see [`Element::on_edit`].
struct Editable<Msg> {
    value: u32,
    digits: usize,
    base: Base,
    on_edit: Rc<dyn Fn(Edit) -> Option<Msg>>,
}

impl<Msg> Editable<Msg> {
    /// Returns an empty draft of it, or one with its value.
    fn draft(&self, with_value: bool) -> Draft {
        match (self.base, with_value) {
            (Base::Decimal, true) => Draft::of(self.value, self.digits),
            (Base::Decimal, false) => Draft::new(self.digits),
            (Base::Hex, true) => Draft::hex(self.value),
            (Base::Hex, false) => Draft::empty_hex(),
        }
    }
}

/// Something that measures and paints itself: a leaf of the tree, or the
/// background of a stack.
pub trait Draw {
    /// Returns the natural size within `available` (which may be infinite).
    ///
    /// Backgrounds are not measured; the default returns zero.
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let _ = (available, text, theme);
        Size::ZERO
    }

    /// Paints into `rect`, looking the way `state` asks for.
    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State);

    /// Says what it is, for a screen reader: in words all that `paint` shows into `rect`, and a
    /// text in full also where it is cut there. Something that only looks nice says
    /// [`Telling::nothing`]. It is called only when somebody asks
    /// ([`Program::describe`](crate::Program::describe)).
    ///
    /// A background speaks for its stack.
    fn tell(&self, rect: Rect, theme: &Theme) -> Telling;

    /// Paints the ring of the keyboard focus for a leaf that has the focus. A leaf that
    /// shows itself in a part of `rect` only puts the ring around that part.
    fn paint_focus(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        paint_outer_ring(rect, theme.radii.medium, theme.colors.focus, canvas, theme);
    }

    /// Goes to the picture that belongs to `time` after the start of the app,
    /// for elements that move. Returns how long it stays; `None` when nothing
    /// moves any more until the next view. The window takes that as it is, so
    /// only what ends by itself after a moment may ask for a picture every
    /// [`SMOOTH_PICTURE`](crate::program::SMOOTH_PICTURE); what goes on for longer
    /// asks for at most 20 a second.
    fn advance(&mut self, time: Duration) -> Option<Duration> {
        let _ = time;
        None
    }

    /// Goes at once to where the element is moving on its own, because no timer would
    /// bring it there. Returns whether that changed anything.
    fn stop_moving(&mut self) -> bool {
        false
    }

    /// Returns where the element is with what it moves on its own, for the element with
    /// the same key (see [`Element::key`]) in the next view: that one gets it with
    /// [`Draw::go_on`]. `None` if a new one may start anew.
    fn movement(&self) -> Option<Box<dyn Any>> {
        None
    }

    /// Goes on from `movement`, which the element in its place in the view before
    /// returned from [`Draw::movement`].
    fn go_on(&mut self, movement: Box<dyn Any>) {
        let _ = movement;
    }

    /// Returns the part that `pick` takes with a click or a key, for a drawing whose
    /// parts go down when that happens. The one that a click would take is
    /// [`State::part`] while the mouse is on it.
    fn clicked_part(&self, pick: Pick) -> Option<usize> {
        let _ = pick;
        None
    }

    /// Returns whether a click takes nothing beside the parts that [`Draw::clicked_part`]
    /// finds, so the cursor is an arrow there.
    fn points_only_at_parts(&self) -> bool {
        false
    }

    /// Draws `part` as clicked down until the next call; `None` lets it come back.
    fn set_clicked_part(&mut self, part: Option<usize>) {
        let _ = part;
    }

    /// Goes to `at`, the part of the replay around the element that is over, from 0.0
    /// to 1.0 (see [`Element::replay`]); `None` while there is none.
    fn show_replay(&mut self, at: Option<f32>) {
        let _ = at;
    }

    /// Tells whether a drawing of a keyboard has `key`.
    fn has_key(&self, key: ScanCode) -> bool {
        let _ = key;
        false
    }

    /// Draws the parts that are one of `keys` as down until the next call: the user holds
    /// these keys.
    fn show_held_keys(&mut self, keys: &[ScanCode]) {
        let _ = keys;
    }

    /// Tells the element whether the user points at the control that it is a part of: the
    /// mouse is on it or the ring of the focus around it. Without animations in Windows
    /// nobody does. A preview may move that long.
    fn show_pointed(&mut self, is_pointed: bool) {
        let _ = is_pointed;
    }

    /// Tells a value of joined [`Choices`](crate::widget::Choices) whether it `starts` or `ends`
    /// its line of the trough, as of this layout.
    fn show_ends(&mut self, starts: bool, ends: bool) {
        let _ = (starts, ends);
    }

    /// Tells the element whether what is around it needs its smaller size (see
    /// [`Element::tightens`]). Every layout says it anew, before the
    /// element gets its place. Only the size may differ.
    fn show_tight(&mut self, is_tight: bool) {
        let _ = is_tight;
    }

    /// Tells the element whether the scroll bar of the region around it lies over its right
    /// end (see [`Element::scroll_at_edge`]), which it does while the content does not fit.
    /// Every layout of such a region says it anew. Only what is painted may differ.
    fn show_beside_scroll_bar(&mut self, is_beside: bool) {
        let _ = is_beside;
    }

    /// Returns the part of `rect` along which the mouse picks a value, for
    /// adjustable elements (see [`Element::on_adjust`]) and those
    /// whose parts are picked (see [`Element::on_pick`]).
    fn track(&self, rect: Rect, theme: &Theme) -> Rect {
        let _ = theme;
        rect
    }

    /// Returns whether the value grows from the bottom of the track to its
    /// top; otherwise it grows from left to right.
    fn is_vertical(&self) -> bool {
        false
    }
}

/// A replay on a page (see [`Element::replay`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replay {
    /// Tells it from the ones before: another number starts another replay.
    pub number: u64,
    /// How long it takes.
    pub length: Duration,
}

/// What a key does to an element with the focus while it is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhileHeld {
    /// Every repeat counts.
    Repeats,
    /// See [`Element::once_per_press`].
    ActsOnce,
    /// See [`Element::leaves_focus_near`].
    ActsOnceAndLeavesFocus,
    /// See [`Element::leaves_focus_next`].
    ActsOnceAndLeavesFocusNext,
}

/// Who decides whether an element is roomy or tight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Density {
    /// What is around it.
    Followed,
    /// The element, in every layout (see [`Element::tightens`]).
    Chosen,
}

/// What the element is for the keys that move the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// One like the others.
    Usual,
    /// See [`Element::skipped_by_tab`].
    SkippedByTab,
    /// See [`Element::first_focus`].
    First,
}

/// A node of the UI tree; see the module docs.
pub struct Element<Msg> {
    content: Content<Msg>,
    width: Length,
    height: Length,
    on_click: Option<Msg>,
    on_adjust: Option<Rc<dyn Fn(Adjust) -> Option<Msg>>>,
    on_pick: Option<Picker<Msg>>,
    on_drag: Option<DragPreview<Msg>>,
    on_zoom: Option<Rc<dyn Fn(Zoom) -> Option<Msg>>>,
    edit: Option<Editable<Msg>>,
    /// See [`Element::on_type`].
    typed: Option<Typed<Msg>>,
    while_held: WhileHeld,
    /// See [`Element::ignores_keys`].
    ignored_keys: Vec<ScanCode>,
    /// See [`Element::on_held_together`].
    on_held_together: Option<(AskedKeys, Msg)>,
    /// See [`Element::on_raw_key`].
    raw_keys: Option<RawKeys<Msg>>,
    on_escape: Option<Msg>,
    /// See [`Element::popup`].
    popup: Option<Popup<Msg>>,
    stop: Stop,
    /// See [`Element::follow_pointer`].
    follows_pointer: bool,
    /// Width taken from the theme; replaces `width` (see
    /// [`Element::width_from_theme`]).
    width_from_theme: Option<fn(&Theme) -> f32>,
    max_width: Option<fn(&Theme) -> f32>,
    /// See [`Element::room_for`].
    room: Vec<Self>,
    /// See [`Element::scrollable`].
    scroll: Option<Scroll>,
    density: Density,
    /// See [`Element::kept_in_view`].
    is_kept_in_view: bool,
    /// See [`Element::replay`].
    replay: Option<Replay>,
    /// See [`Element::key`].
    key: Option<u64>,
    /// Few elements have it, so the others pay for a pointer only.
    told: Option<Box<Told<Msg>>>,
    id: WidgetId,
    rect: Rect,
}

/// What an element says beside what its [`Draw::tell`] does, and what sets its value.
struct Told<Msg> {
    /// See [`Element::untold`].
    is_silent: bool,
    /// See [`Element::told`].
    name: Option<String>,
    /// See [`Element::told_value`].
    value: Option<String>,
    /// See [`Element::told_group`].
    group: Option<String>,
    /// See [`Element::told_of`].
    device: Option<String>,
    /// See [`Element::announced`].
    news: Option<(Tone, Option<String>)>,
    /// See [`Element::announced_times`].
    news_count: u32,
    /// See [`Element::on_number`].
    on_number: Option<OnNumber<Msg>>,
}

/// Makes the message that sets a value to a number.
type OnNumber<Msg> = Box<dyn Fn(f64) -> Option<Msg>>;

/// By hand, as a derived one would ask it of the messages too.
impl<Msg> Default for Told<Msg> {
    fn default() -> Self {
        Self {
            is_silent: false,
            name: None,
            value: None,
            group: None,
            device: None,
            news: None,
            news_count: 0,
            on_number: None,
        }
    }
}

/// What an element gets from those around it for its [`Node`].
#[derive(Clone, Copy)]
struct Around<'a> {
    /// The identity of the nearest element around with a key.
    scope: Option<Identity>,
    /// The identity of the element around, which one without a key gets for this alone.
    id: Option<Identity>,
    /// The index of the node around.
    node: Option<usize>,
    /// The label beside it, see [`Element::named`].
    label: Option<&'a str>,
    /// See [`Element::told_group`].
    group: Option<&'a str>,
    /// See [`Element::told_of`].
    device: Option<&'a str>,
    /// The part of the window that shows it.
    view: Rect,
    /// Whether it is told at all.
    is_told: bool,
    /// Whether its texts are told already as the name of something else.
    hides_texts: bool,
}

/// What stays the same for a whole [`Description`] while it is made.
struct Teller<'a> {
    window: Rect,
    theme: &'a Theme,
    /// The element with the keyboard focus.
    focused: Option<WidgetId>,
    description: Description,
}

/// What an element shows above the page (see [`Element::popup`]).
struct Popup<Msg> {
    /// `None` while the popup is closed.
    content: Option<Box<Element<Msg>>>,
    /// Whether the app keeps it open; otherwise only the mouse does.
    is_open: bool,
    /// Builds the content for the mouse (see [`Element::popup_on_hover`]).
    on_hover: Option<Box<dyn Fn() -> Element<Msg>>>,
    place: PopupPlace,
    input: PopupInput,
    /// Whether the element it belongs to is in view as of the last layout.
    shown: bool,
}

/// Which clicks and keys a popup takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PopupInput {
    /// None: it only explains something.
    None,
    /// See [`Element::popup_takes_input`].
    List,
    /// See [`Element::popup_asks`].
    Question,
}

/// Where a popup lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PopupPlace {
    /// Above its element, or below it without room there.
    Above,
    /// See [`Element::popup_beside`].
    Beside,
    /// Below its element with their right edges in line, or above it without room there.
    Below,
}

/// The state of a scrolling region (see [`Element::scrollable`]).
#[derive(Debug, Clone, Copy, Default)]
struct Scroll {
    /// How far the content is scrolled up, in DIPs.
    offset: f32,
    /// Height of the content as of the last layout.
    content: f32,
    /// The visible part as of the last layout.
    view: Rect,
    /// See [`Element::content_width`].
    content_width: Option<fn(&Theme) -> f32>,
    /// See [`Element::content_at_start`].
    start_up_to: Option<fn(&Theme) -> f32>,
    /// See [`Element::scroll_at_edge`].
    is_at_edge: bool,
    /// See [`Element::scroll_on_surface`].
    is_on_surface: bool,
    /// See [`Element::scroll_name`].
    name: Option<u64>,
    /// Where the mouse wheel scrolls it as of the last layout: its visible part, and what the
    /// element around it adds ([`Element::under_head`], [`Element::workbench`]).
    wheel: Rect,
}

impl<Msg> Element<Msg> {
    /// Creates a leaf that is measured and painted by `draw`.
    pub fn leaf(draw: impl Draw + 'static) -> Self {
        Self::new(Content::Leaf(Box::new(draw)))
    }

    /// Creates a row: children from left to right, vertically centred.
    #[must_use]
    pub fn row(children: Vec<Self>) -> Self {
        Self::stack(Axis::Horizontal, Align::Center, children)
    }

    /// Creates a column: children from top to bottom, stretched to its
    /// width.
    #[must_use]
    pub fn column(children: Vec<Self>) -> Self {
        Self::stack(Axis::Vertical, Align::Stretch, children)
    }

    /// Creates a row that goes on in a next line where the room ends: children from
    /// left to right, each as wide as it is by itself and in the middle of its line. One whose
    /// width is [`Length::Fill`] also takes what the others leave of its line.
    /// [`Element::spacing`] is the gap between the children and between the lines.
    /// The order of the children stays the same, so the keyboard focus outlives the
    /// change.
    #[must_use]
    pub fn wrapping_row(children: Vec<Self>) -> Self {
        let mut row = Self::row(children);
        if let Content::Stack(stack) = &mut row.content {
            stack.wraps = true;
        }
        row
    }

    /// Creates a grid: children from left to right in `columns` equally wide
    /// columns, then the next row. Each child is as tall as its row.
    ///
    /// [`Element::spacing`] is the gap between the rows, `gap` that between the
    /// columns.
    #[must_use]
    pub fn grid(columns: usize, gap: Space, children: Vec<Self>) -> Self {
        let mut grid = Self::column(children);
        if let Content::Stack(stack) = &mut grid.content {
            stack.grid = Some(Grid {
                columns: columns.max(1),
                gap,
                wide: None,
            });
        }
        grid
    }

    /// Returns the [grid](Self::grid) with `columns` columns wherever each of them
    /// is then at least `min_width` wide. The children and their order stay the
    /// same, so the keyboard focus and an open popup outlive the change.
    #[must_use]
    pub fn widens_to(mut self, columns: usize, min_width: fn(&Theme) -> f32) -> Self {
        if let Content::Stack(stack) = &mut self.content
            && let Some(grid) = &mut stack.grid
        {
            grid.wide = Some(WideGrid {
                columns: columns.max(1),
                min_width,
            });
        }
        self
    }

    /// Creates an empty element that fills the space left in its stack,
    /// pushing the elements after it to the end.
    #[must_use]
    pub fn spacer() -> Self {
        Self::leaf(Empty).width(Length::Fill).height(Length::Fill)
    }

    /// Returns the element with a fixed width taken from the theme, e.g.
    /// `|theme| theme.metrics.sidebar_width`. A later [`Element::width`]
    /// replaces it.
    #[must_use]
    pub fn width_from_theme(mut self, width: fn(&Theme) -> f32) -> Self {
        self.width = Length::Hug;
        self.width_from_theme = Some(width);
        self
    }

    /// Returns the element never wider than a width taken from the theme;
    /// space beyond it stays empty on the right.
    #[must_use]
    pub fn max_width_from_theme(mut self, width: fn(&Theme) -> f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Returns the element at least as tall as each of `others`, which are
    /// measured at its width and never shown. What takes the place of one of
    /// them then moves nothing below it.
    #[must_use]
    pub fn room_for(mut self, others: Vec<Self>) -> Self {
        self.room = others;
        self
    }

    /// Returns an empty place as large as the element, for what is not there
    /// now but keeps its place. Nothing in it is painted, clicked or focused.
    #[must_use]
    pub fn only_place(self) -> Self
    where
        Msg: 'static,
    {
        Self::leaf(EmptyPlace(self))
    }

    /// Returns the element as a scrolling region: when its content is taller
    /// than the space its parent gives it, [`Program`](crate::Program)
    /// scrolls it (mouse wheel over it, keyboard focus) while the rest of the
    /// window stays put. Content outside that space is neither painted nor
    /// hit. A tree can have several regions, but a region inside another one
    /// does not scroll on its own.
    ///
    /// While the content does not fit, the program shows a scroll bar over the
    /// right edge, so leave a margin there or use [`Element::scroll_at_edge`].
    #[must_use]
    pub fn scrollable(mut self) -> Self {
        self.scroll = Some(Scroll::default());
        self
    }

    /// Returns the [scrolling region](Self::scrollable) with its content, inside
    /// the padding, never wider than `width` and in the middle of a wider region.
    #[must_use]
    pub fn content_width(mut self, width: fn(&Theme) -> f32) -> Self {
        if let Some(scroll) = &mut self.scroll {
            scroll.content_width = Some(width);
        }
        self
    }

    /// Returns the [scrolling region](Self::scrollable) with its
    /// [content](Self::content_width) at its left edge while the region is at most `room`
    /// wide, and in the middle only of a wider one.
    #[must_use]
    pub fn content_at_start(mut self, room: fn(&Theme) -> f32) -> Self {
        if let Some(scroll) = &mut self.scroll {
            scroll.start_up_to = Some(room);
        }
        self
    }

    /// Returns the [scrolling region](Self::scrollable) with its scroll bar right at its
    /// edge, where it also takes the mouse only as wide as it is painted, for a region
    /// whose content comes close to the edge.
    #[must_use]
    pub fn scroll_at_edge(mut self) -> Self {
        if let Some(scroll) = &mut self.scroll {
            scroll.is_at_edge = true;
        }
        self
    }

    /// Returns the [scrolling region](Self::scrollable) with the soft end of its content in
    /// the tone of a surface, for a region that lies on one and not on the background of the
    /// window.
    #[must_use]
    pub(crate) fn scroll_on_surface(mut self) -> Self {
        if let Some(scroll) = &mut self.scroll {
            scroll.is_on_surface = true;
        }
        self
    }

    /// Returns the [scrolling region](Self::scrollable) with the `name` of what it shows,
    /// e.g. the open tab. [`Program`](crate::Program) keeps how far a region is scrolled
    /// while the name stays the same; what has another name starts at its top. Without a
    /// name only the place of the region among the others counts.
    ///
    /// This is no [key](Self::key): the elements inside stay the same ones, so the keyboard
    /// focus outlives another name, unless its element is then out of view.
    ///
    /// Only what scrolls has such a name, so call it after `scrollable`.
    #[must_use]
    pub fn scroll_name(mut self, name: impl Hash) -> Self {
        debug_assert!(
            self.scroll.is_some(),
            "an element has a name but does not scroll: call scroll_name after scrollable"
        );
        if let Some(scroll) = &mut self.scroll {
            scroll.name = Some(hash_of(&name));
        }
        self
    }

    /// Returns a page: this [scrolling region](Self::scrollable) below `head`, which stays
    /// where it is. `head` is [`Metrics::head_height`](crate::theme::Metrics::head_height)
    /// high, begins and ends where the content of the region does, inside its padding, and
    /// comes first for the keyboard. The mouse wheel over it scrolls the region.
    ///
    /// Leave the lowest few DIPs of the head empty: the ring of the focus around the first
    /// control of the region reaches into them.
    #[must_use]
    pub fn under_head(self, head: Self) -> Self {
        let mut page = Self::column(vec![head, self]);
        if let Content::Stack(stack) = &mut page.content {
            stack.role = Role::Headed;
        }
        page.width(Length::Fill)
    }

    /// Creates a line with `children` — a sign, a text and, if there is one, an action — `gap`
    /// inside its top and bottom and `Space::M` inside its sides. The text takes what the
    /// others leave; where that is under `least_text`, the action goes below the text,
    /// `Space::S` apart. The children stay the same ones, so the keyboard focus outlives
    /// the change.
    #[must_use]
    pub(crate) fn strip(children: Vec<Self>, gap: f32, least_text: f32) -> Self {
        let mut strip = Self::row(children).spacing(Space::M);
        if let Content::Stack(stack) = &mut strip.content {
            stack.role = Role::Strip(Strip { gap, least_text });
        }
        strip
    }

    /// Creates a row of a control after its `name`, which is
    /// [`Metrics::row_label_width`](crate::theme::Metrics::row_label_width) wide, or as wide
    /// as its own [width from the theme](Self::width_from_theme), so the controls of all rows
    /// begin in one line. Where the control is wider by itself than
    /// what is left beside the name, it stands below the name, `Space::Xs` apart, over the
    /// whole width, with `Space::Xs` free under it. A control that fills ([`Length::Fill`])
    /// takes what is left, however narrow, and stays beside the name. The children and their
    /// order stay the same, so the keyboard focus, a held slider and an open popup outlive
    /// the change.
    #[must_use]
    pub fn named(name: Self, control: Self) -> Self {
        let mut named = Self::row(vec![name, control]).spacing(Space::M);
        if let Content::Stack(stack) = &mut named.content {
            stack.role = Role::Named;
        }
        named
    }

    /// Creates a row of `values` that goes on in a next line where the room ends, on a
    /// trough that leaves [`Metrics::trough_room`](crate::theme::Metrics::trough_room)
    /// before the first and after the last value of every line. Each value learns from
    /// [`Draw::show_ends`] whether it is one of those.
    #[must_use]
    pub(crate) fn trough(values: Vec<Self>) -> Self {
        let mut trough = Self::row(values);
        if let Content::Stack(stack) = &mut trough.content {
            stack.wraps = true;
            stack.role = Role::Trough;
        }
        trough
    }

    /// Creates the page of a device: its `head`, its `drawing`, its `tabs` and the panel with
    /// its `options`, in this order for the keyboard. The drawing comes with the room
    /// that it needs, and stands beside or above the options by the room there is
    /// (`arrange` in `arrange.rs`). The elements, their order and their keys are the same in
    /// both, and with a part that is missing, so the keyboard focus, an open popup and the
    /// scroll offset outlive the change. Without tabs the panel begins where they would be.
    ///
    /// `options` is a stack. It becomes the panel, with its padding and down to the end of the
    /// page, and the only [scrolling region](Self::scrollable) of it; the mouse wheel over any
    /// part of the page scrolls it. Make it one before to [name](Self::scroll_name) it. The
    /// page fills the height that it is given.
    #[must_use]
    pub fn workbench(
        head: Self,
        drawing: Option<(Self, DrawingRoom)>,
        tabs: Option<Self>,
        options: Self,
    ) -> Self {
        let nothing = || Self::leaf(Empty);
        let (drawing, drawing_room) = drawing.unzip();
        let has_tabs = tabs.is_some();
        let mut options = if options.scroll.is_some() {
            options
        } else {
            options.scrollable()
        };
        if let Content::Stack(stack) = &mut options.content {
            stack.role = Role::Panel;
        }
        let options = options
            .background(Surface::new(SurfaceTone::Panel))
            .scroll_at_edge()
            .scroll_on_surface();
        let mut page = Self::column(vec![
            head,
            drawing.unwrap_or_else(nothing),
            tabs.unwrap_or_else(nothing),
            options,
        ]);
        if let Content::Stack(stack) = &mut page.content {
            stack.role = Role::Workbench(Workbench {
                drawing: drawing_room,
                has_tabs,
            });
        }
        page.width(Length::Fill)
    }

    /// Creates the devices of a page that shows several at once: what each drawing needs, the
    /// drawing itself and what stands below it (a line and a control). All drawings have
    /// one height, the largest that fits (`desk` in `arrange.rs`), with the wide ones first. The
    /// order for the keyboard is that of the eye: a drawing, what is below it, the next device.
    ///
    /// It fills the height that it is given and is at least as high as its lowest drawings need,
    /// so put it into a [scrolling region](Self::scrollable). Give the parts of each device
    /// [keys](Self::key) of their own.
    #[must_use]
    pub fn desk(mut items: Vec<(DeskItem, Self, Self)>) -> Self {
        items.sort_by_key(|(item, ..)| !item.is_wide);
        let needs = items.iter().map(|(item, ..)| *item).collect();
        let parts = items
            .into_iter()
            .flat_map(|(_, drawing, caption)| [drawing, caption]);
        let mut desk = Self::column(parts.collect());
        if let Content::Stack(stack) = &mut desk.content {
            stack.role = Role::Desk(needs);
        }
        desk.width(Length::Fill).height(Length::Fill)
    }

    /// Returns the element in two densities: roomy where all of it fits, with the whole
    /// content of the regions in it, and tight where it would be higher than its place.
    /// Stacks in it then take [`Element::when_tight`], and leaves get
    /// [`Draw::show_tight`].
    ///
    /// Every layout decides that anew. The elements, their order and their keys stay the
    /// same, so the keyboard focus, an open popup and the scroll offsets outlive the
    /// change.
    #[must_use]
    pub const fn tightens(mut self) -> Self {
        self.density = Density::Chosen;
        self
    }

    /// Returns the element kept in view in the scrolling region around it: the
    /// [`Program`](crate::Program) scrolls to it when the window is first laid out, when
    /// another element is the one to keep in view, and when the region gets lower. On
    /// every other rebuild the user stays where they scrolled to.
    ///
    /// It needs a [key](Self::key), which tells it from the others. A page has at most one.
    #[must_use]
    pub const fn kept_in_view(mut self) -> Self {
        self.is_kept_in_view = true;
        self
    }

    /// Returns the element with width `width`.
    #[must_use]
    pub fn width(mut self, width: Length) -> Self {
        self.width = width;
        self.width_from_theme = None;
        self
    }

    /// Returns the element with height `height`.
    #[must_use]
    pub fn height(mut self, height: Length) -> Self {
        self.height = height;
        self
    }

    /// Returns the page sending `msg` when Escape is pressed outside a
    /// typed field (e.g. back to the main page). Set it on the root of the
    /// page; elsewhere it is ignored.
    #[must_use]
    pub fn on_escape(mut self, msg: Msg) -> Self {
        self.on_escape = Some(msg);
        self
    }

    /// Returns the clickable element with `content` shown next to it, above
    /// everything else: it takes no room on the page. A page has one popup at
    /// a time, and nothing in it can be clicked, unless it
    /// [takes input](Self::popup_takes_input).
    ///
    /// Clicking the element again closes it, so its message must be the one
    /// that does. The [`Program`](crate::Program) sends the same message when
    /// the user presses the mouse elsewhere, scrolls, or presses Escape or
    /// Tab.
    #[must_use]
    pub fn popup(mut self, content: Self) -> Self {
        self.popup = Some(Popup {
            content: Some(Box::new(content)),
            is_open: true,
            on_hover: None,
            place: PopupPlace::Above,
            input: PopupInput::None,
            shown: false,
        });
        self
    }

    /// Returns the clickable element with a [popup](Self::popup) that is open
    /// while `is_open`, and also while the mouse rests on the element. The
    /// [`Program`](crate::Program) opens and closes it for the mouse without
    /// a message, and not while another popup is open. Only an open one is
    /// built, with `content`. Give the element a [key](Self::key).
    #[must_use]
    pub fn popup_on_hover(mut self, content: impl Fn() -> Self + 'static, is_open: bool) -> Self {
        self.popup = Some(Popup {
            content: is_open.then(|| Box::new(content())),
            is_open,
            on_hover: Some(Box::new(content)),
            place: PopupPlace::Above,
            input: PopupInput::None,
            shown: false,
        });
        self
    }

    /// Returns the element with its popup on the right of it, their tops in line, instead
    /// of above or below it. Has no effect before [`Element::popup`] or
    /// [`Element::popup_on_hover`].
    #[must_use]
    pub const fn popup_beside(mut self) -> Self {
        if let Some(popup) = &mut self.popup {
            popup.place = PopupPlace::Beside;
        }
        self
    }

    /// Returns the element with a popup whose controls can be clicked and reached with the
    /// keyboard: a menu. It lies below the element, their right edges in line, or above it
    /// without room there. Has no effect before [`Element::popup`]; use the widget
    /// [`Menu`](crate::widget::Menu), which keeps the rules for the element and the controls.
    ///
    /// The [`Program`](crate::Program) gives such a popup the keys first: the arrow keys, Home
    /// and End walk through its controls, Enter and Space click, Escape and Tab close it. The
    /// focus begins there when a key opened it, and goes back to the element when it closes.
    /// The controls take clicks alone: nothing in it is dragged, typed into or moves.
    #[must_use]
    pub const fn popup_takes_input(mut self) -> Self {
        if let Some(popup) = &mut self.popup {
            popup.place = PopupPlace::Below;
            popup.input = PopupInput::List;
        }
        self
    }

    /// Returns the element with a popup that [takes input](Self::popup_takes_input) and whose
    /// controls are answers side by side: the left and right arrow keys walk through them too.
    #[must_use]
    pub(crate) const fn popup_asks(mut self) -> Self {
        self = self.popup_takes_input();
        if let Some(popup) = &mut self.popup {
            popup.input = PopupInput::Question;
        }
        self
    }

    /// Returns the clickable element getting the focus first in a popup that
    /// [takes input](Self::popup_takes_input). Without one it is the first that can be
    /// clicked. In a question mark the answer that changes nothing.
    #[must_use]
    pub const fn first_focus(mut self) -> Self {
        self.stop = Stop::First;
        self
    }

    /// Returns the clickable element without a stop of its own for the Tab
    /// key. Put it inside another clickable element: the right arrow key goes
    /// from there to it, the left one back.
    #[must_use]
    pub fn skipped_by_tab(mut self) -> Self {
        self.stop = Stop::SkippedByTab;
        self
    }

    /// Returns the element named `key`, by which the keyboard focus finds it
    /// again after a rebuild, wherever it moved.
    ///
    /// Keys only have to differ inside the nearest element around them that
    /// has a key itself: two groups can hold a slider with the same key. When
    /// no element has the same keys any more, or the focused one had none,
    /// nothing has the focus. Widgets use their label; give a key where that
    /// is not enough, e.g. to the part of a page that shows one device. A
    /// later key replaces an earlier one.
    #[must_use]
    pub fn key(mut self, key: impl Hash) -> Self {
        self.key = Some(hash_of(&key));
        self
    }

    /// Returns the element with `name` for a screen reader, in place of every other name that
    /// it would have: its own text, the texts inside it, the label beside it or its hint.
    #[must_use]
    pub fn told(mut self, name: impl Into<String>) -> Self {
        self.told_mut().name = Some(name.into());
        self
    }

    /// Returns the element that a screen reader is told nothing of, since something else
    /// says it better.
    #[must_use]
    pub fn untold(mut self) -> Self {
        self.told_mut().is_silent = true;
        self
    }

    /// Returns the element with `value` for a screen reader in place of the one it shows, e.g.
    /// "Level 4 of 5".
    #[must_use]
    pub fn told_value(mut self, value: impl Into<String>) -> Self {
        self.told_mut().value = Some(value.into());
        self
    }

    /// Returns the element with the name of a group for a screen reader: it goes before the
    /// name of every choice inside, unless a nearer group or the label of a
    /// [row](Self::named) does.
    #[must_use]
    pub fn told_group(mut self, name: impl Into<String>) -> Self {
        self.told_mut().group = Some(name.into());
        self
    }

    /// Returns the element about `device`, for a page that shows several: for a screen reader
    /// it goes after the name of every control inside.
    #[must_use]
    pub fn told_of(mut self, device: impl Into<String>) -> Self {
        self.told_mut().device = Some(device.into());
        self
    }

    /// Returns the element as news that a screen reader tells by itself: `text`, or else its own
    /// texts and those inside it, but for those of its controls. A control
    /// itself announces nothing without `text`.
    #[must_use]
    pub fn announced(mut self, tone: Tone, text: Option<String>) -> Self {
        self.told_mut().news = Some((tone, text));
        self
    }

    /// Returns the element whose news is about the `times`-th of the same happening, so the
    /// same words are news again.
    #[must_use]
    pub fn announced_times(mut self, times: u32) -> Self {
        self.told_mut().news_count = times;
        self
    }

    /// Returns the element taking a number in place of its value, as a screen reader sets it, with
    /// `on_number`. That one goes to the nearest value it can take and returns `None` when
    /// nothing changes.
    #[must_use]
    pub fn on_number(mut self, on_number: impl Fn(f64) -> Option<Msg> + 'static) -> Self {
        self.told_mut().on_number = Some(Box::new(on_number));
        self
    }

    fn told_mut(&mut self) -> &mut Told<Msg> {
        self.told.get_or_insert_default()
    }

    /// Returns the element with a `replay` of what it shows: everything on the
    /// page goes through it once, from the moment the number is new
    /// ([`Draw::show_replay`]).
    ///
    /// The [`Program`](crate::Program) times it, so the app keeps only the number and
    /// hears nothing of the end. A replay that is over, or was left out of the tree
    /// once, does not come back with the same number.
    #[must_use]
    pub const fn replay(mut self, replay: Option<Replay>) -> Self {
        self.replay = replay;
        self
    }

    /// Returns the element sending `msg` when clicked (or activated with
    /// the keyboard).
    #[must_use]
    pub fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self
    }

    /// Returns the element turning pointer drags and keys into messages
    /// with `on_adjust` (a slider).
    ///
    /// Pressing the mouse starts a drag along the element's
    /// [`Draw::track`]; releasing it sends [`Adjust::To`] once. The arrow,
    /// Page, Home and End keys send their [`Adjust`] while the element has
    /// the keyboard focus. `on_adjust` returns `None` when the request
    /// changes nothing, so nothing is sent.
    #[must_use]
    pub fn on_adjust(mut self, on_adjust: impl Fn(Adjust) -> Option<Msg> + 'static) -> Self {
        self.on_adjust = Some(Rc::new(on_adjust));
        self
    }

    /// Returns the element turning clicks, frames drawn with the mouse and
    /// keys into messages with `on_pick` (a map of parts).
    ///
    /// Releasing the mouse sends [`Pick::Area`] once; until then the frame is
    /// in [`State::area`]. The arrow keys, Enter, Space and Escape send their
    /// [`Pick`] while the element has the keyboard focus. `on_pick` returns
    /// `None` when the request changes nothing, so nothing is sent; Escape
    /// then removes the focus as everywhere.
    #[must_use]
    pub fn on_pick(mut self, on_pick: impl Fn(Pick) -> Option<Msg> + 'static) -> Self {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }

    /// Returns the element telling where a drag is before it ends, so the
    /// app can show the value without sending it on. Only for elements with
    /// [`Element::on_adjust`] or [`Element::on_pick`].
    ///
    /// `preview` gets the press and every move. The drag then ends with one
    /// message. A release sends what `on_adjust` or `on_pick`, as they were
    /// at the press, make of it. `cancelled` is sent instead when that is
    /// nothing (released at the value it started from), or when there is no
    /// release: Escape, the press taken away, or the element moved or gone
    /// after a rebuild or a resize. An element is gone when its identity is:
    /// give it an [`Element::key`] of its own, and name what it edits with that
    /// key or with one around it.
    #[must_use]
    pub fn on_drag(
        mut self,
        preview: impl Fn(Drag) -> Option<Msg> + 'static,
        cancelled: Msg,
    ) -> Self {
        self.on_drag = Some(DragPreview {
            preview: Rc::new(preview),
            cancelled,
        });
        self
    }

    /// Returns the element turning Ctrl and the mouse wheel over it, and plus and
    /// minus while it has the keyboard focus, into messages. Only for elements with
    /// [`Element::on_adjust`].
    ///
    /// `on_zoom` returns `None` when the request changes nothing, so nothing is
    /// sent.
    #[must_use]
    pub fn on_zoom(mut self, on_zoom: impl Fn(Zoom) -> Option<Msg> + 'static) -> Self {
        self.on_zoom = Some(Rc::new(on_zoom));
        self
    }

    /// Returns the element painted anew with every move of the mouse over it,
    /// which it gets as [`State::pointer`] (a chart that tells the value
    /// there). It cannot be clicked because of that.
    #[must_use]
    pub const fn follow_pointer(mut self) -> Self {
        self.follows_pointer = true;
        self
    }

    /// Returns the element taking typed digits (a number field).
    ///
    /// Clicking the element or moving to it with Tab focuses it. While it
    /// has the focus, digits and Backspace edit a [`Draft`] that the program
    /// keeps ([`State::draft`]); Enter, or moving the focus away, sends
    /// [`Edit::Commit`] with the typed number; Escape, or no digits left,
    /// drops the draft. Arrow up and down send [`Edit::Step`]. The element
    /// shows `value` and takes at most `digits` digits; Backspace on the
    /// shown value removes its last digit. `on_edit` returns `None` when the
    /// request changes nothing, so nothing is sent.
    #[must_use]
    pub fn on_edit(
        mut self,
        value: u32,
        digits: usize,
        on_edit: impl Fn(Edit) -> Option<Msg> + 'static,
    ) -> Self {
        self.edit = Some(Editable {
            value,
            digits,
            base: Base::Decimal,
            on_edit: Rc::new(on_edit),
        });
        self
    }

    /// Returns the element taking a typed color code (a hex field).
    ///
    /// Like [`Element::on_edit`] with [`Draft::hex`] drafts: the element
    /// shows `value` (`0xrrggbb`) and takes the hexadecimal digits of a
    /// code. [`Edit::Commit`] is sent only for all six of them; fewer are
    /// dropped. Arrow up and down do nothing, so [`Edit::Step`] is never
    /// sent.
    #[must_use]
    pub fn on_edit_hex(
        mut self,
        value: u32,
        on_edit: impl Fn(Edit) -> Option<Msg> + 'static,
    ) -> Self {
        self.edit = Some(Editable {
            value,
            digits: Draft::HEX_DIGITS,
            base: Base::Hex,
            on_edit: Rc::new(on_edit),
        });
        self
    }

    /// Returns the element taking a typed text (a text field).
    ///
    /// The app keeps the text and gets each change at once as a [`Typing`] through
    /// `on_type`. Say whether the text `is_empty`: Escape clears it, and an empty field
    /// loses the focus instead; Backspace in an empty one does nothing. A press on the
    /// element, or on a control inside it, gives it the focus.
    #[must_use]
    pub fn on_type(mut self, is_empty: bool, on_type: impl Fn(Typing) -> Msg + 'static) -> Self {
        self.typed = Some(Typed {
            is_empty,
            on_type: Box::new(on_type),
        });
        self
    }

    /// Returns the element changing its value once per press of a key: while
    /// the key is held, its repeats change nothing. For a value whose every
    /// change costs the device something. Tab, Backspace and the other keys
    /// that change no value repeat as everywhere.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        if matches!(self.while_held, WhileHeld::Repeats) {
            self.while_held = WhileHeld::ActsOnce;
        }
        self
    }

    /// Returns whether its parts can be picked, see [`Element::on_pick`].
    pub(crate) const fn has_parts(&self) -> bool {
        self.on_pick.is_some()
    }

    /// Returns whether a held key changes the element only once, see
    /// [`Element::once_per_press`].
    pub(crate) const fn is_once_per_press(&self) -> bool {
        !matches!(self.while_held, WhileHeld::Repeats)
    }

    /// Returns the element whose parts are picked (see [`Element::on_pick`]) ignoring
    /// `keys` of the keyboard while it has the focus: something else on the page asks the
    /// user to hold them. Tab still leaves it.
    #[must_use]
    pub fn ignores_keys(mut self, keys: impl IntoIterator<Item = Option<ScanCode>>) -> Self {
        self.ignored_keys = keys.into_iter().flatten().collect();
        self
    }

    /// Returns the element sending `msg` when the user held both `keys` of the keyboard and
    /// both arrived together for a while, as one of them is let go. The order does not
    /// matter. Both must have gone down while the page asked for them, and it must not have
    /// stopped since (see also [`Element::held_together_since`]). With a key whose place is
    /// not known it sends nothing.
    #[must_use]
    pub fn on_held_together(mut self, keys: [Option<ScanCode>; 2], msg: Msg) -> Self {
        self.on_held_together = match keys {
            [Some(first), Some(second)] => Some((AskedKeys::new([first, second]), msg)),
            _ => None,
        };
        self
    }

    /// Returns the element of [`Element::on_held_together`] counting anew with another
    /// `number` than before: keys that went down until then do not count, since something
    /// else decided whether they arrive.
    #[must_use]
    pub fn held_together_since(mut self, number: u64) -> Self {
        if let Some((asked, _)) = &mut self.on_held_together {
            asked.number = number;
        }
        self
    }

    /// Returns the first pair of keys that `is_wanted` and that an element asks for, with its
    /// message, see [`Element::on_held_together`].
    pub(crate) fn asked_keys(
        &self,
        is_wanted: impl Copy + Fn(&AskedKeys) -> bool,
    ) -> Option<&(AskedKeys, Msg)> {
        let own = self.on_held_together.as_ref();
        own.filter(|(asked, _)| is_wanted(asked)).or_else(|| {
            let mut children = self.children().iter();
            children.find_map(|child| child.asked_keys(is_wanted))
        })
    }

    /// Returns the element taking every key of the keyboard as a message of `on_key`. As long
    /// as it is on the page no key does anything else: nothing is clicked or typed, the focus
    /// stays, no drawing shows a key as down and no menu opens. Only Alt+F4 still closes the
    /// window. A key that was down when this ends does nothing until it is let go.
    ///
    /// The window sends `on_over` after `longest`. The page must not ask any more then.
    #[must_use]
    pub fn on_raw_key(
        mut self,
        on_key: fn(RawKey) -> Msg,
        longest: Duration,
        on_over: Msg,
    ) -> Self {
        self.raw_keys = Some(RawKeys {
            longest,
            on_key,
            on_over,
        });
        self
    }

    /// Returns who takes every key, see [`Element::on_raw_key`]; a page has at most one.
    pub(crate) fn raw_keys(&self) -> Option<&RawKeys<Msg>> {
        let mut children = self.children().iter();
        let own = self.raw_keys.as_ref();
        own.or_else(|| children.find_map(Self::raw_keys))
    }

    /// Tells whether the element ignores `key`, see [`Element::ignores_keys`].
    pub(crate) fn does_ignore(&self, key: ScanCode) -> bool {
        self.ignored_keys.contains(&key)
    }

    /// Returns the element leaving the keyboard focus to the nearest control before it, or
    /// else after it, when it goes with its own click. Usually the focus is lost then; here
    /// the key that is still held clicks nothing else either. This one is
    /// [`Element::once_per_press`] too.
    #[must_use]
    pub const fn leaves_focus_near(mut self) -> Self {
        self.while_held = WhileHeld::ActsOnceAndLeavesFocus;
        self
    }

    /// The same as [`Element::leaves_focus_near`], but the control after it comes first, and
    /// the one before it only without one. For what stands first on a page: before it is the
    /// bar with the devices.
    #[must_use]
    pub const fn leaves_focus_next(mut self) -> Self {
        self.while_held = WhileHeld::ActsOnceAndLeavesFocusNext;
        self
    }

    /// Returns whether the focus stays near the element, see
    /// [`Element::leaves_focus_near`] and [`Element::leaves_focus_next`].
    pub(crate) const fn does_leave_focus_near(&self) -> bool {
        matches!(
            self.while_held,
            WhileHeld::ActsOnceAndLeavesFocus | WhileHeld::ActsOnceAndLeavesFocusNext
        )
    }

    /// Returns whether the control after the element comes first, see
    /// [`Element::leaves_focus_next`].
    pub(crate) const fn does_leave_focus_next(&self) -> bool {
        matches!(self.while_held, WhileHeld::ActsOnceAndLeavesFocusNext)
    }

    /// Returns the stack passing the drag of the adjustable element in it to
    /// all its elements (see [`State::drag`]), so a number field beside a
    /// slider can show the value under the thumb.
    #[must_use]
    pub fn share_drag(mut self) -> Self {
        if let Content::Stack(stack) = &mut self.content {
            stack.shares_drag = true;
        }
        self
    }

    /// Returns the stack with a gap of `spacing` between its children.
    ///
    /// Has no effect on a leaf; the same holds for the other stack options
    /// below.
    #[must_use]
    pub fn spacing(mut self, spacing: Space) -> Self {
        if let Content::Stack(stack) = &mut self.content {
            stack.spacing = spacing;
        }
        self
    }

    /// Returns the stack with `horizontal` padding on the left and right
    /// and `vertical` padding at the top and bottom.
    #[must_use]
    pub fn padding(mut self, horizontal: Space, vertical: Space) -> Self {
        if let Content::Stack(stack) = &mut self.content {
            stack.padding = (horizontal, vertical);
        }
        self
    }

    /// Returns the stack with another gap and another padding (left and right, top and
    /// bottom) while the element around it is tight, see [`Element::tightens`]. They come
    /// straight from the theme, as the steps of [`Space`] are too coarse for that.
    #[must_use]
    pub fn when_tight(mut self, spacing: fn(&Theme) -> f32, padding: fn(&Theme) -> Size) -> Self {
        if let Content::Stack(stack) = &mut self.content {
            stack.tight = Some(TightGaps {
                spacing,
                padding,
                is_tight: false,
            });
        }
        self
    }

    /// Returns the stack with its children aligned by `align` across its
    /// main axis.
    #[must_use]
    pub fn align(mut self, align: Align) -> Self {
        if let Content::Stack(stack) = &mut self.content {
            stack.align = align;
        }
        self
    }

    /// Returns the stack with `background` painted behind its children.
    #[must_use]
    pub fn background(mut self, background: impl Draw + 'static) -> Self {
        if let Content::Stack(stack) = &mut self.content {
            stack.background = Some(Box::new(background));
        }
        self
    }

    /// Returns what the page with this root says in `window`, see
    /// [`Program::describe`](crate::Program::describe). It needs a layout.
    pub(crate) fn describe(
        &self,
        window: Rect,
        theme: &Theme,
        focused: Option<WidgetId>,
    ) -> Description {
        let page = Around {
            scope: None,
            id: None,
            node: None,
            label: None,
            group: None,
            device: None,
            view: window,
            // An open menu is told alone.
            is_told: self.open_menu().is_none(),
            hides_texts: false,
        };
        let mut teller = Teller {
            window,
            theme,
            focused,
            description: Description::default(),
        };
        self.describe_in(page, 0, &mut teller);
        teller.description
    }

    /// Gives `teller` what the element says and then what those in it say. It has `number`
    /// among those in the element `around` it.
    fn describe_in(&self, around: Around<'_>, number: usize, teller: &mut Teller<'_>) {
        let own = self.key.map(|key| Identity::new(around.scope, key));
        let id = own.unwrap_or_else(|| Identity::new(around.id, hash_of(&("place", number))));
        let told = self.told.as_deref();
        let mut inside = Around {
            scope: own.or(around.scope),
            id: Some(id),
            view: match self.scroll_view() {
                Some(view) => view.intersection(around.view).unwrap_or_default(),
                None => around.view,
            },
            group: told.and_then(|told| told.group.as_deref()).or(around.group),
            device: told
                .and_then(|told| told.device.as_deref())
                .or(around.device),
            ..around
        };
        let mut label = None;
        if around.is_told {
            let telling = self.telling(teller.theme);
            let is_control = self.is_control(&telling);
            let says = telling.kind != Kind::Nothing && !around.hides_texts;
            let has_news = told.is_some_and(|told| told.news.is_some());
            // What is in a silent element belongs to the one around it.
            let is_silent = told.is_some_and(|told| told.is_silent);
            if !is_silent && (is_control || says || has_news) {
                inside.node = Some(teller.description.nodes.len());
                let context = Around {
                    device: inside.device,
                    ..around
                };
                self.add_node(telling, context, id, teller);
            }
            if is_control {
                inside.label = None;
            }
            inside.hides_texts |= is_control || told.is_some_and(|told| told.name.is_some());
            label = self.label_of_control(teller.theme);
        }
        for (number, child) in self.children().iter().enumerate() {
            let mut place = inside;
            if let Some(label) = &label {
                let is_name = number == 0;
                place.hides_texts |= is_name;
                place.label = (!is_name).then_some(label);
            }
            child.describe_in(place, number, teller);
        }
        if let Some(menu) = self.shown_menu() {
            let alone = Around {
                node: None,
                label: None,
                group: None,
                device: None,
                view: teller.window,
                is_told: true,
                hides_texts: false,
                ..inside
            };
            menu.describe_in(alone, self.children().len(), teller);
        }
    }

    /// Gives `teller` the node of this element, which says `telling`.
    fn add_node(
        &self,
        mut telling: Telling,
        around: Around<'_>,
        at: Identity,
        teller: &mut Teller<'_>,
    ) {
        let theme = teller.theme;
        let told = self.told.as_deref();
        let is_control = self.is_control(&telling);
        let id = NodeId { at, part: None };
        let parts = std::mem::take(&mut telling.parts);
        let names = Names {
            inside: if is_control {
                self.texts_inside(theme).join(", ")
            } else {
                String::new()
            },
            label: around.label,
            hint: self.hint_lines(theme),
            group: around.group,
            device: around.device.filter(|_| is_control),
            has_told_value: told.is_some_and(|told| told.value.is_some()),
        };
        let takes_names = is_control || telling.kind == Kind::Picture;
        let help = if takes_names {
            name_of(&mut telling, &names)
        } else {
            names.hint.join("\n")
        };
        let has_help = help != telling.name && help != telling.value;
        let news = told.and_then(|told| told.news.as_ref());
        let count = told.map_or(0, |told| told.news_count);
        let news = news.map(|(tone, text)| News {
            count,
            tone: *tone,
            text: text.clone().unwrap_or_else(|| {
                let mut texts = Vec::new();
                self.collect_texts(theme, &mut texts);
                texts.join("\n")
            }),
        });
        if teller.focused == Some(self.id) {
            teller.description.focus = Some(id);
        }
        // Without a key nobody can say later which one is meant.
        let has_key = self.key.is_some();
        let (enabled, index) = (telling.enabled, teller.description.nodes.len());
        teller.description.nodes.push(Node {
            id,
            parent: around.node,
            telling,
            help: if has_help { help } else { String::new() },
            rect: self.rect,
            seen: self.rect.intersection(around.view),
            can: Can {
                click: has_key && self.on_click.is_some(),
                focus: has_key && self.takes_focus(),
                number: has_key && told.is_some_and(|told| told.on_number.is_some()),
                text: has_key && (self.edit.is_some() || self.typed.is_some()),
            },
            draft: self.edit.as_ref().map(|edit| edit.draft(true)),
            news,
        });
        for (number, part) in parts.into_iter().enumerate() {
            // A number that no part has only keeps its place.
            if part.kind == Kind::Nothing {
                continue;
            }
            let id = NodeId {
                at,
                part: Some(number),
            };
            if part.has_cursor && teller.focused == Some(self.id) {
                teller.description.focus = Some(id);
            }
            let takes = has_key && part.kind == Kind::Part;
            teller.description.nodes.push(Node {
                id,
                parent: Some(index),
                telling: Telling {
                    name: part.name,
                    is_on: part.is_on,
                    enabled,
                    ..Telling::new(part.kind)
                },
                help: String::new(),
                rect: part.rect,
                seen: part.rect.intersection(around.view),
                can: Can {
                    click: takes && self.on_pick.is_some(),
                    focus: takes && self.takes_focus(),
                    number: false,
                    text: false,
                },
                draft: None,
                news: None,
            });
        }
    }

    /// Returns whether a click on the part with the number `part` of element `id` does
    /// something now.
    pub(crate) fn takes_part(&self, id: WidgetId, part: usize, theme: &Theme) -> bool {
        self.find(id).is_some_and(|element| {
            let telling = element.telling(theme);
            let takes = |part: &PartTelling| part.kind == Kind::Part;
            element.on_pick.is_some()
                && telling.enabled
                && telling.parts.get(part).is_some_and(takes)
        })
    }

    /// Returns what the element says of itself, with what [`Told`] puts in its place.
    pub(crate) fn telling(&self, theme: &Theme) -> Telling {
        let draw = match &self.content {
            Content::Leaf(draw) => Some(draw),
            Content::Stack(stack) => stack.background.as_ref(),
        };
        let telling = draw.map(|draw| draw.tell(self.rect, theme));
        let mut telling = telling.unwrap_or_else(Telling::nothing);
        if let Some(told) = &self.told {
            if let Some(name) = &told.name {
                telling.name.clone_from(name);
                if telling.kind == Kind::Nothing {
                    telling.kind = Kind::Text;
                }
            }
            if let Some(value) = &told.value {
                telling.value.clone_from(value);
            }
        }
        let is_empty = telling.name.is_empty() && telling.value.is_empty();
        if is_empty && matches!(telling.kind, Kind::Text | Kind::Heading(_)) {
            telling.kind = Kind::Nothing;
        }
        // A click is all that the page knows of it.
        if self.is_interactive() && matches!(telling.kind, Kind::Nothing | Kind::Text) {
            telling.kind = Kind::Button;
        }
        telling
    }

    /// Returns whether the element, which says `telling`, is something to use.
    fn is_control(&self, telling: &Telling) -> bool {
        telling.kind.is_control() || self.is_interactive()
    }

    /// Returns the texts in the children, but for those of controls.
    fn texts_inside(&self, theme: &Theme) -> Vec<String> {
        let mut texts = Vec::new();
        for child in self.children() {
            child.collect_texts(theme, &mut texts);
        }
        texts
    }

    /// Adds the texts of the element and of those in it to `texts`, but for those of controls.
    fn collect_texts(&self, theme: &Theme, texts: &mut Vec<String>) {
        let telling = self.telling(theme);
        if self.is_control(&telling) {
            return;
        }
        let own = [telling.name, telling.value].into_iter();
        texts.extend(own.filter(|text| !text.is_empty()));
        if self.told.as_ref().is_none_or(|told| told.name.is_none()) {
            texts.extend(self.texts_inside(theme));
        }
    }

    /// Returns the lines of what the element shows while the mouse rests on it, or of its open
    /// popup that only explains something.
    fn hint_lines(&self, theme: &Theme) -> Vec<String> {
        let popup = self.popup.as_ref();
        let Some(popup) = popup.filter(|popup| popup.input == PopupInput::None) else {
            return Vec::new();
        };
        let mut texts = Vec::new();
        if let Some(content) = &popup.content {
            content.collect_texts(theme, &mut texts);
        } else if let Some(build) = &popup.on_hover {
            build().collect_texts(theme, &mut texts);
        }
        let lines = texts.iter().flat_map(|text| text.lines());
        lines.map(str::to_owned).collect()
    }

    /// Returns the name of this [row](Self::named) if something in its control is told with it.
    fn label_of_control(&self, theme: &Theme) -> Option<String> {
        let [name, control] = self.children() else {
            return None;
        };
        if !self.is_named() || !control.needs_label(theme) {
            return None;
        }
        let mut texts = Vec::new();
        name.collect_texts(theme, &mut texts);
        Some(texts.join(", ")).filter(|label| !label.is_empty())
    }

    /// Returns whether the label beside it names this element or one in it.
    fn needs_label(&self, theme: &Theme) -> bool {
        let telling = self.telling(theme);
        let is_control = self.is_control(&telling);
        if is_control || telling.kind == Kind::Picture {
            let is_nameless = telling.name.is_empty() && self.texts_inside(theme).is_empty();
            return telling.kind == Kind::Choice || is_nameless;
        }
        let mut children = self.children().iter();
        !self.is_named() && children.any(|child| child.needs_label(theme))
    }

    /// Returns whether this is a row made by [`Element::named`].
    fn is_named(&self) -> bool {
        matches!(&self.content, Content::Stack(stack) if matches!(stack.role, Role::Named))
    }

    /// Returns the number given by the last [`Element::layout`].
    pub(crate) const fn id(&self) -> WidgetId {
        self.id
    }

    /// Returns the rectangle given by the last [`Element::layout`].
    #[must_use]
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Paints the ring of the keyboard focus around the element.
    pub(crate) fn paint_focus(&self, canvas: &mut dyn Canvas, theme: &Theme) {
        match &self.content {
            Content::Leaf(draw) => draw.paint_focus(self.rect, canvas, theme),
            Content::Stack(_) => {
                let color = theme.colors.focus;
                paint_outer_ring(self.rect, theme.radii.medium, color, canvas, theme);
            }
        }
    }

    /// Returns the children of a stack (none for a leaf).
    #[must_use]
    pub fn children(&self) -> &[Self] {
        match &self.content {
            Content::Leaf(_) => &[],
            Content::Stack(stack) => &stack.children,
        }
    }

    /// Brings what moves in the visible part `view` to `time` (see
    /// [`Draw::advance`]). Returns when the next picture is due, from then;
    /// `None` when nothing in view moves. It needs a layout.
    pub fn advance(&mut self, time: Duration, view: Rect) -> Option<Duration> {
        let view = self.scroll.map_or(view, |scroll| scroll.view);
        match &mut self.content {
            Content::Leaf(draw) => {
                let is_shown = is_in_view(self.rect, view);
                is_shown.then(|| draw.advance(time)).flatten()
            }
            Content::Stack(stack) => {
                let children = stack.children.iter_mut();
                children.filter_map(|child| child.advance(time, view)).min()
            }
        }
    }

    /// Brings everything to where it is moving (see [`Draw::stop_moving`]); returns
    /// whether anything moved.
    pub(crate) fn stop_moving(&mut self) -> bool {
        match &mut self.content {
            Content::Leaf(draw) => draw.stop_moving(),
            Content::Stack(stack) => {
                let mut has_moved = false;
                for child in &mut stack.children {
                    has_moved |= child.stop_moving();
                }
                has_moved
            }
        }
    }

    /// Returns the movements of all elements with a key of their own (see
    /// [`Draw::movement`]).
    pub(crate) fn movements(&self) -> Vec<(Identity, Box<dyn Any>)> {
        let mut found = Vec::new();
        self.add_movements(None, &mut found);
        found
    }

    /// Does it inside `scope`, as in `find_keyed`.
    fn add_movements(&self, scope: Option<Identity>, found: &mut Vec<(Identity, Box<dyn Any>)>) {
        let own = self.key.map(|key| Identity::new(scope, key));
        match &self.content {
            Content::Leaf(draw) => found.extend(own.zip(draw.movement())),
            Content::Stack(stack) => {
                for child in &stack.children {
                    child.add_movements(own.or(scope), found);
                }
            }
        }
    }

    /// Passes the `movements` of the view before to the elements with the same keys (see
    /// [`Draw::go_on`]). It needs no layout.
    pub(crate) fn go_on(&mut self, mut movements: Vec<(Identity, Box<dyn Any>)>) {
        if !movements.is_empty() {
            self.go_on_in(None, &mut movements);
        }
    }

    /// Does it inside `scope`, as in `find_keyed`.
    fn go_on_in(&mut self, scope: Option<Identity>, movements: &mut Vec<(Identity, Box<dyn Any>)>) {
        let own = self.key.map(|key| Identity::new(scope, key));
        match &mut self.content {
            Content::Leaf(draw) => {
                let mut all = movements.iter();
                if let Some(index) = all.position(|&(identity, _)| own == Some(identity)) {
                    draw.go_on(movements.swap_remove(index).1);
                }
            }
            Content::Stack(stack) => {
                for child in &mut stack.children {
                    child.go_on_in(own.or(scope), movements);
                }
            }
        }
    }

    /// Returns the replay in the tree; a page has at most one.
    pub(crate) fn asked_replay(&self) -> Option<Replay> {
        let mut children = self.children().iter();
        self.replay
            .or_else(|| children.find_map(Self::asked_replay))
    }

    /// Shows everything `at` a part of the replay (see [`Draw::show_replay`]).
    pub fn show_replay(&mut self, at: Option<f32>) {
        match &mut self.content {
            Content::Leaf(draw) => draw.show_replay(at),
            Content::Stack(stack) => {
                for child in &mut stack.children {
                    child.show_replay(at);
                }
            }
        }
    }

    /// Tells whether a drawing in the visible part `view` has `key` (see
    /// [`Draw::has_key`]). It needs a layout.
    pub(crate) fn has_key_in(&self, view: Rect, key: ScanCode) -> bool {
        let view = self.scroll.map_or(view, |scroll| scroll.view);
        match &self.content {
            Content::Leaf(draw) => is_in_view(self.rect, view) && draw.has_key(key),
            Content::Stack(stack) => {
                let mut children = stack.children.iter();
                children.any(|child| child.has_key_in(view, key))
            }
        }
    }

    /// Shows everywhere that the user holds `keys` (see [`Draw::show_held_keys`]).
    pub fn show_held_keys(&mut self, keys: &[ScanCode]) {
        match &mut self.content {
            Content::Leaf(draw) => draw.show_held_keys(keys),
            Content::Stack(stack) => {
                for child in &mut stack.children {
                    child.show_held_keys(keys);
                }
            }
        }
    }

    /// Tells everything in the controls that are or have one of the elements `pointed` that
    /// the user points at it, and the rest that not (see [`Draw::show_pointed`]).
    pub(crate) fn show_pointed(&mut self, pointed: Pointed) {
        self.show_pointed_in(pointed, false);
    }

    /// Does it inside an element that the user points at if `is_pointed`.
    fn show_pointed_in(&mut self, pointed: Pointed, is_pointed: bool) {
        let is_here =
            |id: &WidgetId| *id == self.id || self.on_click.is_some() && self.has_inside(*id);
        let is_pointed = is_pointed || pointed.iter().flatten().any(is_here);
        match &mut self.content {
            Content::Leaf(draw) => draw.show_pointed(is_pointed),
            Content::Stack(stack) => {
                for child in &mut stack.children {
                    child.show_pointed_in(pointed, is_pointed);
                }
            }
        }
    }

    /// Tells everything in the element whether a scroll bar lies over it (see
    /// [`Draw::show_beside_scroll_bar`]).
    fn show_beside_scroll_bar(&mut self, is_beside: bool) {
        match &mut self.content {
            Content::Leaf(draw) => draw.show_beside_scroll_bar(is_beside),
            Content::Stack(stack) => {
                for child in &mut stack.children {
                    child.show_beside_scroll_bar(is_beside);
                }
            }
        }
    }

    /// Tells everything in the element whether it is tight (see [`Draw::show_tight`]).
    fn show_tight(&mut self, is_tight: bool) {
        for other in &mut self.room {
            other.show_tight(is_tight);
        }
        match &mut self.content {
            Content::Leaf(draw) => draw.show_tight(is_tight),
            Content::Stack(stack) => {
                if let Some(tight) = &mut stack.tight {
                    tight.is_tight = is_tight;
                }
                for child in &mut stack.children {
                    child.show_tight(is_tight);
                }
            }
        }
    }

    /// Makes what was tight in the last layout roomy: what is around it must not take the
    /// smaller size for the one that it needs.
    fn loosen(&mut self) {
        if self.density == Density::Chosen {
            self.show_tight(false);
        } else if let Content::Stack(stack) = &mut self.content {
            for child in &mut stack.children {
                child.loosen();
            }
        }
    }

    /// Decides whether everything in the element is tight in a place of `size` (see
    /// [`Element::tightens`]).
    fn choose_density(&mut self, size: Size, text: &mut dyn TextMeasure, theme: &Theme) {
        self.show_tight(false);
        let room = Size::new(self.region_content_width(size, theme), f32::INFINITY);
        let needed = self.measure_content(room, text, theme).height;
        if needed > size.height + HEIGHT_NOISE {
            self.show_tight(true);
        }
    }

    /// Returns the scrolling regions of the tree (see
    /// [`Element::scrollable`]), in tree order.
    #[must_use]
    pub fn regions(&self) -> Vec<&Self> {
        if self.scroll.is_some() {
            return vec![self];
        }
        self.children().iter().flat_map(Self::regions).collect()
    }

    /// Returns the visible part of this scrolling region as of the last
    /// layout; `None` if the element is not a region.
    #[must_use]
    pub fn scroll_view(&self) -> Option<Rect> {
        self.scroll.map(|scroll| scroll.view)
    }

    /// Tells whether this is a region that lies [on a surface](Self::scroll_on_surface).
    pub(crate) fn is_on_surface(&self) -> bool {
        self.scroll.is_some_and(|scroll| scroll.is_on_surface)
    }

    /// Returns where the mouse wheel scrolls this region as of the last layout: its visible
    /// part, and the whole page of one [below a head](Self::under_head) or on a
    /// [workbench](Self::workbench); `None` if the element is not a region.
    pub(crate) fn wheel_area(&self) -> Option<Rect> {
        self.scroll.map(|scroll| scroll.wheel)
    }

    /// Lets the mouse wheel scroll this region all over `area`, until the next layout.
    fn take_wheel_over(&mut self, area: Rect) {
        if let Some(scroll) = &mut self.scroll {
            scroll.wheel = area;
        }
    }

    /// Returns how far this scrolling region can be scrolled, in DIPs, as of
    /// the last layout; `None` if the element is not a region.
    #[must_use]
    pub fn scroll_limit(&self) -> Option<f32> {
        self.scroll
            .map(|scroll| (scroll.content - scroll.view.height).max(0.0))
    }

    /// Returns the scroll bar of every region as of the last layout, in the order
    /// of [`Element::regions`]. A page without regions scrolls as a whole in
    /// `viewport` and has one.
    pub(crate) fn scroll_bars(&self, viewport: Rect) -> Vec<ScrollBar> {
        let regions = self.regions();
        if regions.is_empty() {
            return vec![ScrollBar {
                view: viewport,
                content: self.rect.height,
                offset: viewport.y - self.rect.y,
                is_at_edge: false,
                is_on_surface: false,
            }];
        }
        let scrolls = regions.into_iter().filter_map(|region| region.scroll);
        let bar = |scroll: Scroll| ScrollBar {
            view: scroll.view,
            content: scroll.content,
            offset: scroll.offset,
            is_at_edge: scroll.is_at_edge,
            is_on_surface: scroll.is_on_surface,
        };
        scrolls.map(bar).collect()
    }

    /// Returns the [name](Self::scroll_name) of every region, in the order of
    /// [`Element::regions`]. A page without regions scrolls as a whole and has one without a
    /// name.
    pub(crate) fn scroll_names(&self) -> Vec<Option<u64>> {
        let regions = self.regions();
        if regions.is_empty() {
            return vec![None];
        }
        let scrolls = regions.into_iter().filter_map(|region| region.scroll);
        scrolls.map(|scroll| scroll.name).collect()
    }

    /// Sets how far each of the [`Element::regions`] is scrolled up, in the
    /// same order; it takes effect at the next [`Element::layout`]. Regions
    /// without an offset stay as they are.
    pub fn set_scrolls(&mut self, offsets: &[f32]) {
        self.take_scrolls(&mut offsets.iter().copied());
    }

    /// Returns the natural size of the element within `available`.
    pub fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let width = self.width_in(theme);
        let limit = Size::new(
            self.limited(fixed_or(width, available.width), theme),
            fixed_or(self.height, available.height),
        );
        let limit = Size::new(self.region_content_width(limit, theme), limit.height);
        let content = self.measure_content(limit, text, theme);
        let height = self.room.iter().fold(content.height, |height, other| {
            height.max(other.measure(limit, text, theme).height)
        });
        Size::new(
            fixed_or(width, content.width),
            fixed_or(self.height, height),
        )
    }

    /// Returns the natural size of what is in the element within `limit`,
    /// whatever fixed size the element itself has.
    fn measure_content(&self, limit: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        match &self.content {
            Content::Leaf(draw) => draw.measure(limit, text, theme),
            Content::Stack(stack) => stack.measure(limit, text, theme),
        }
    }

    /// Returns `width`, or the largest width of the element if that is less.
    fn limited(&self, width: f32, theme: &Theme) -> f32 {
        self.max_width.map_or(width, |max| width.min(max(theme)))
    }

    /// Returns where a scrolling region of `size` begins to lay out its content, from its left
    /// edge, and [how wide](Self::region_content_width).
    fn region_span(&self, size: Size, theme: &Theme) -> (f32, f32) {
        let width = self.region_content_width(size, theme);
        let up_to = self.scroll.and_then(|scroll| scroll.start_up_to);
        let is_at_start = up_to.is_some_and(|room| size.width <= room(theme));
        let left = if is_at_start {
            0.0
        } else {
            (size.width - width) / 2.0
        };
        (left, width)
    }

    /// Returns how wide a scrolling region of `size` lays out its content, with
    /// the padding (see [`Element::content_width`]); its own width otherwise.
    fn region_content_width(&self, size: Size, theme: &Theme) -> f32 {
        let Some(width) = self.scroll.and_then(|scroll| scroll.content_width) else {
            return size.width;
        };
        let padding = 2.0 * self.side_padding(theme);
        (size.width - padding).max(0.0).min(width(theme)) + padding
    }

    /// Returns the padding left and right of the content.
    fn side_padding(&self, theme: &Theme) -> f32 {
        match &self.content {
            Content::Stack(stack) => stack.padding_size(theme).width,
            Content::Leaf(_) => 0.0,
        }
    }

    /// Returns the width length: the theme's width if one was set.
    fn width_in(&self, theme: &Theme) -> Length {
        self.width_from_theme
            .map_or(self.width, |width| Length::Fixed(width(theme)))
    }

    /// Places the element and all its children inside `rect` and numbers
    /// them (see the module docs).
    pub fn layout(&mut self, rect: Rect, text: &mut dyn TextMeasure, theme: &Theme) {
        self.loosen();
        let mut next_id = 0;
        self.layout_with_ids(rect, text, theme, &mut next_id);
        // A page that scrolls as a whole starts above the window.
        let top = rect.y.max(0.0);
        let window = Rect::new(rect.x, top, rect.width, rect.bottom() - top);
        self.layout_popup(window, None, text, theme, &mut next_id);
    }

    /// Paints the element and its children.
    pub fn paint(&self, canvas: &mut dyn Canvas, theme: &Theme, interaction: &Interaction) {
        let mut state = interaction.state_of(self.id);
        if self.follows_pointer {
            state.pointer = interaction
                .pointer
                .filter(|&point| self.rect.contains(point));
        }
        if let Some(scroll) = self.scroll {
            canvas.push_clip(scroll.view);
        }
        match &self.content {
            Content::Leaf(draw) => draw.paint(self.rect, canvas, theme, state),
            Content::Stack(stack) => {
                if let Some(background) = &stack.background {
                    background.paint(self.rect, canvas, theme, state);
                }
                let shared = interaction
                    .drag
                    .filter(|(id, _)| stack.shares_drag && self.has_inside(*id))
                    .map(|(_, fraction)| Interaction {
                        shared_drag: Some(fraction),
                        ..*interaction
                    });
                let interaction = shared.as_ref().unwrap_or(interaction);
                for child in &stack.children {
                    child.paint(canvas, theme, interaction);
                }
            }
        }
        if self.scroll.is_some() {
            canvas.pop_clip();
        }
    }

    /// Paints the popup of the page, if one is open; call it after
    /// [`Element::paint`] on the root. Only one that
    /// [takes input](Self::popup_takes_input) shows what the user does with it.
    pub fn paint_popup(&self, canvas: &mut dyn Canvas, theme: &Theme, interaction: &Interaction) {
        if let Some(menu) = self.open_menu() {
            menu.paint(canvas, theme, interaction);
        } else if let Some(content) = self.open_popup() {
            content.paint(canvas, theme, &Interaction::default());
        }
    }

    /// Returns what the open popup of the page shows (see
    /// [`Element::popup`]); `None` while its element is out of view.
    #[must_use]
    pub fn open_popup(&self) -> Option<&Self> {
        let owner = self.popup_owner();
        let owner = owner.or_else(|| self.find_popup(|popup| popup.content.is_some()))?;
        owner.shown_popup()
    }

    /// Returns the element whose popup the app keeps open, if any.
    pub(crate) fn popup_owner(&self) -> Option<&Self> {
        self.find_popup(|popup| popup.is_open)
    }

    /// Returns what the open popup of the page shows if it
    /// [takes input](Self::popup_takes_input) and its element is in view.
    pub(crate) fn open_menu(&self) -> Option<&Self> {
        self.popup_owner()?.shown_menu()
    }

    /// Returns the element whose open popup takes input and has element `id` in it, also
    /// while neither is in view.
    pub(crate) fn menu_owner_of(&self, id: WidgetId) -> Option<&Self> {
        let owner = self.popup_owner()?;
        let popup = owner
            .popup
            .as_ref()
            .filter(|popup| popup.input != PopupInput::None)?;
        let content = popup.content.as_deref()?;
        content.has_inside(id).then_some(owner)
    }

    /// Returns whether the popup of this element takes input.
    pub(crate) fn has_menu(&self) -> bool {
        self.popup
            .as_ref()
            .is_some_and(|popup| popup.input != PopupInput::None)
    }

    /// Returns whether the popup of this element [asks](Self::popup_asks).
    pub(crate) fn has_question(&self) -> bool {
        let popup = self.popup.as_ref();
        popup.is_some_and(|popup| popup.input == PopupInput::Question)
    }

    /// Returns the control that gets the focus first in this menu: the marked one, or else
    /// the first that can be clicked.
    pub(crate) fn first_in_menu(&self) -> Option<WidgetId> {
        let ids = self.clickable_ids();
        let is_marked = |id: &WidgetId| {
            let element = self.find(*id);
            element.is_some_and(|element| element.stop == Stop::First)
        };
        let marked = ids.iter().copied().find(is_marked);
        marked.or_else(|| ids.first().copied())
    }

    fn find_popup(&self, wanted: fn(&Popup<Msg>) -> bool) -> Option<&Self> {
        if self.popup.as_ref().is_some_and(wanted) {
            return Some(self);
        }
        let mut children = self.children().iter();
        children.find_map(|child| child.find_popup(wanted))
    }

    /// Returns what the popup of this element shows, if it is in view.
    fn shown_popup(&self) -> Option<&Self> {
        let popup = self.popup.as_ref()?;
        popup.content.as_deref().filter(|_| popup.shown)
    }

    /// Returns what the popup of this element shows, if it is in view and takes input.
    fn shown_menu(&self) -> Option<&Self> {
        self.shown_popup().filter(|_| self.has_menu())
    }

    /// Opens the popup of the element `owner` for the mouse that rests on it, or
    /// closes such a popup. An open one needs a new [`Element::layout`]. Unlike
    /// [`Element::find_identity`] it works before the first one.
    pub(crate) fn set_hint(&mut self, owner: Option<Identity>) {
        self.set_hint_in(None, owner);
    }

    /// Does it inside `scope`, as in `find_keyed`.
    fn set_hint_in(&mut self, scope: Option<Identity>, owner: Option<Identity>) {
        let own = self.key.map(|key| Identity::new(scope, key));
        if let Some(popup) = &mut self.popup
            && !popup.is_open
        {
            let build = popup.on_hover.as_ref();
            let build = build.filter(|_| own.is_some() && own == owner);
            popup.content = build.map(|build| Box::new(build()));
        }
        if let Content::Stack(stack) = &mut self.content {
            for child in &mut stack.children {
                child.set_hint_in(own.or(scope), owner);
            }
        }
    }

    /// Returns the innermost element at `point` whose popup opens while the mouse rests on it,
    /// also one that cannot be clicked. An open popup covers as in [`Element::hit_test`].
    pub(crate) fn hint_at(&self, point: Point) -> Option<WidgetId> {
        if self.is_under_popup(point) {
            return self.open_menu()?.hint_at_page(point);
        }
        self.hint_at_page(point)
    }

    fn hint_at_page(&self, point: Point) -> Option<WidgetId> {
        let visible = self.scroll_view().is_none_or(|view| view.contains(point));
        if !visible || !self.rect.contains(point) {
            return None;
        }
        let popup = self.popup.as_ref();
        let has_hint = popup.is_some_and(|popup| popup.on_hover.is_some());
        self.children()
            .iter()
            .rev()
            .find_map(|child| child.hint_at_page(point))
            .or_else(|| has_hint.then_some(self.id))
    }

    /// Returns the innermost clickable element at `point`. The open popup covers what is
    /// below it: there it is one of the popup, if that
    /// [takes input](Self::popup_takes_input), or `None`. A popup that is only open for the
    /// mouse covers nothing: the mouse is no longer on its element there.
    #[must_use]
    pub fn hit_test(&self, point: Point) -> Option<WidgetId> {
        if self.is_under_popup(point) {
            return self.open_menu()?.hit_test_page(point);
        }
        self.hit_test_page(point)
    }

    /// Returns whether an element at `point` follows the mouse (see
    /// [`Element::follow_pointer`]).
    pub(crate) fn follows_pointer_at(&self, point: Point) -> bool {
        !self.is_under_popup(point) && self.follows_pointer_in_page(point)
    }

    fn follows_pointer_in_page(&self, point: Point) -> bool {
        let visible = self.scroll_view().is_none_or(|view| view.contains(point));
        let children = self.children().iter();
        visible
            && self.rect.contains(point)
            && (self.follows_pointer
                || children
                    .rev()
                    .any(|child| child.follows_pointer_in_page(point)))
    }

    /// Returns whether the popup that the app keeps open covers `point`.
    pub(crate) fn is_under_popup(&self, point: Point) -> bool {
        let popup = self.popup_owner().and_then(Self::shown_popup);
        popup.is_some_and(|popup| popup.rect.contains(point))
    }

    fn hit_test_page(&self, point: Point) -> Option<WidgetId> {
        let visible = self.scroll_view().is_none_or(|view| view.contains(point));
        if !visible || !self.rect.contains(point) {
            return None;
        }
        self.children()
            .iter()
            .rev()
            .find_map(|child| child.hit_test_page(point))
            .or_else(|| self.is_interactive().then_some(self.id))
    }

    /// Returns the element numbered `id`, also in the open popup if that
    /// [takes input](Self::popup_takes_input).
    #[must_use]
    pub fn find(&self, id: WidgetId) -> Option<&Self> {
        self.find_inside(id)
            .or_else(|| self.open_menu()?.find_inside(id))
    }

    /// Does it without the popup, which lies in no element around its owner.
    fn find_inside(&self, id: WidgetId) -> Option<&Self> {
        if self.id == id {
            return Some(self);
        }
        let mut children = self.children().iter();
        children.find_map(|child| child.find_inside(id))
    }

    /// Returns whether element `id` is this one or lies in it, and not in a popup.
    pub(crate) fn has_inside(&self, id: WidgetId) -> bool {
        self.find_inside(id).is_some()
    }

    /// Returns the identity of element `id`; `None` without a key.
    #[must_use]
    pub fn identity(&self, id: WidgetId) -> Option<Identity> {
        self.find_keyed(None, &|element, _| element == id)
            .map(|(_, identity)| identity)
    }

    /// Returns the element with `identity`; `None` when several have it,
    /// because any of them could be the wrong one.
    #[must_use]
    pub fn find_identity(&self, identity: Identity) -> Option<WidgetId> {
        let (found, _) = self.find_keyed(None, &|_, other| other == identity)?;
        let another = self.find_keyed(None, &|id, other| other == identity && id != found);
        another.is_none().then_some(found)
    }

    /// Returns the first element with a key that `wanted` accepts, looking
    /// inside `scope`, the identity of the nearest element around with a key.
    fn find_keyed(
        &self,
        scope: Option<Identity>,
        wanted: &dyn Fn(WidgetId, Identity) -> bool,
    ) -> Option<(WidgetId, Identity)> {
        let own = self.key.map(|key| Identity::new(scope, key));
        if let Some(identity) = own
            && wanted(self.id, identity)
        {
            return Some((self.id, identity));
        }
        let scope = own.or(scope);
        self.children()
            .iter()
            .chain(self.shown_menu())
            .find_map(|child| child.find_keyed(scope, wanted))
    }

    /// Returns the element to keep in view (see [`Element::kept_in_view`]) and its
    /// identity; `None` without a key.
    pub(crate) fn kept_element(&self) -> Option<(WidgetId, Identity)> {
        let id = self.find_kept()?;
        Some((id, self.identity(id)?))
    }

    fn find_kept(&self) -> Option<WidgetId> {
        let own = self.is_kept_in_view.then_some(self.id);
        own.or_else(|| self.children().iter().find_map(Self::find_kept))
    }

    /// Returns the message sent when element `id` is clicked.
    #[must_use]
    pub fn message(&self, id: WidgetId) -> Option<&Msg> {
        self.find(id).and_then(|element| element.on_click.as_ref())
    }

    /// Returns the message for `adjust` on element `id`, if it is
    /// adjustable and the request changes something.
    #[must_use]
    pub fn adjustment(&self, id: WidgetId, adjust: Adjust) -> Option<Msg> {
        let on_adjust = self.find(id)?.on_adjust.as_ref()?;
        on_adjust(adjust)
    }

    /// Returns whether the value of element `id` can be set to a number.
    pub(crate) fn takes_number(&self, id: WidgetId) -> bool {
        self.number_setter(id).is_some()
    }

    /// Returns the message that sets element `id` to `number`, if that changes something.
    pub(crate) fn number(&self, id: WidgetId, number: f64) -> Option<Msg> {
        self.number_setter(id)?(number)
    }

    fn number_setter(&self, id: WidgetId) -> Option<&OnNumber<Msg>> {
        self.find(id)?.told.as_ref()?.on_number.as_ref()
    }

    /// Returns the message for `pick` on element `id`, if its parts can be
    /// picked and the request changes something.
    #[must_use]
    pub fn pick(&self, id: WidgetId, pick: Pick) -> Option<Msg> {
        let on_pick = self.find(id)?.on_pick.as_ref()?;
        on_pick(pick)
    }

    /// Returns what turns picks on element `id` into messages, if it can be picked.
    pub(crate) fn picker(&self, id: WidgetId) -> Option<Picker<Msg>> {
        self.find(id)?.on_pick.clone()
    }

    /// Returns the part of element `id` that `pick` clicks down (see
    /// [`Draw::clicked_part`]).
    pub(crate) fn clicked_part(&self, id: WidgetId, pick: Pick) -> Option<usize> {
        match &self.find(id)?.content {
            Content::Leaf(draw) => draw.clicked_part(pick),
            Content::Stack(_) => None,
        }
    }

    /// Returns whether a click on element `id` takes nothing beside its parts (see
    /// [`Draw::points_only_at_parts`]).
    pub(crate) fn points_only_at_parts(&self, id: WidgetId) -> bool {
        let content = self.find(id).map(|element| &element.content);
        matches!(content, Some(Content::Leaf(draw)) if draw.points_only_at_parts())
    }

    /// Passes `part` to element `id` (see [`Draw::set_clicked_part`]).
    pub(crate) fn set_clicked_part(&mut self, id: WidgetId, part: Option<usize>) {
        let is_wanted = self.id == id;
        match &mut self.content {
            Content::Leaf(draw) if is_wanted => draw.set_clicked_part(part),
            Content::Leaf(_) => {}
            Content::Stack(stack) => {
                for child in &mut stack.children {
                    child.set_clicked_part(id, part);
                }
            }
        }
    }

    /// Returns the message for `zoom` on element `id`, if it can be zoomed and the
    /// request changes something.
    pub(crate) fn zoom(&self, id: WidgetId, zoom: Zoom) -> Option<Msg> {
        let on_zoom = self.find(id)?.on_zoom.as_ref()?;
        on_zoom(zoom)
    }

    /// Returns whether element `id` can be zoomed.
    pub(crate) fn is_zoomable(&self, id: WidgetId) -> bool {
        self.find(id)
            .is_some_and(|element| element.on_zoom.is_some())
    }

    /// Returns the message for a drag that is at `drag` on element `id`.
    pub(crate) fn drag_preview(&self, id: WidgetId, drag: Drag) -> Option<Msg> {
        let on_drag = self.find(id)?.on_drag.as_ref()?;
        (on_drag.preview)(drag)
    }

    /// Returns what to keep of element `id` while it is dragged; `None` if
    /// it has no [`Element::on_drag`].
    pub(crate) fn drag_start(&self, id: WidgetId) -> Option<DragStart<Msg>>
    where
        Msg: Clone,
    {
        let element = self.find(id)?;
        Some(DragStart {
            identity: self.identity(id),
            cancelled: element.on_drag.as_ref()?.cancelled.clone(),
            on_adjust: element.on_adjust.clone(),
            on_pick: element.on_pick.clone(),
        })
    }

    /// Returns whether element `id` is still the one `start` was taken from.
    pub(crate) fn is_dragged_from(&self, id: WidgetId, start: &DragStart<Msg>) -> bool {
        let has_preview = self
            .find(id)
            .is_some_and(|element| element.on_drag.is_some());
        has_preview && self.identity(id) == start.identity
    }

    /// Returns whether the parts of element `id` can be picked.
    #[must_use]
    pub fn is_pickable(&self, id: WidgetId) -> bool {
        self.find(id)
            .is_some_and(|element| element.on_pick.is_some())
    }

    /// Returns the frame without a size that a click at `point` draws on element `id`;
    /// a point outside counts as the nearest one inside
    /// (for a leaf: inside its [`Draw::track`]).
    pub(crate) fn click_in(&self, id: WidgetId, point: Point, theme: &Theme) -> Option<Area> {
        let element = self.find(id)?;
        let rect = match &element.content {
            Content::Leaf(draw) => draw.track(element.rect, theme),
            Content::Stack(_) => element.rect,
        };
        let part = |distance: f32, length: f32| {
            if length > 0.0 {
                (distance / length).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let at = Point::new(
            part(point.x - rect.x, rect.width),
            part(point.y - rect.y, rect.height),
        );
        Some(Area {
            from: at,
            to: at,
            size: rect.size(),
        })
    }

    /// Returns the message for `edit` on element `id`, if it is editable
    /// and the request changes something.
    #[must_use]
    pub fn edit(&self, id: WidgetId, edit: Edit) -> Option<Msg> {
        let editable = self.find(id)?.edit.as_ref()?;
        (editable.on_edit)(edit)
    }

    /// Returns the message Escape sends on this page (see
    /// [`Element::on_escape`]); only the root of a page has one.
    #[must_use]
    pub fn escape_message(&self) -> Option<&Msg> {
        self.on_escape.as_ref()
    }

    /// Returns whether element `id` takes typed digits.
    #[must_use]
    pub fn is_editable(&self, id: WidgetId) -> bool {
        self.find(id).is_some_and(|element| element.edit.is_some())
    }

    /// Returns the element that takes a typed text and is, or is around, element `id`.
    pub(crate) fn text_field_around(&self, id: WidgetId) -> Option<WidgetId> {
        let mut children = self.children().iter();
        let inside = children.find_map(|child| child.text_field_around(id));
        inside.or_else(|| {
            let is_field = self.typed.is_some() && self.has_inside(id);
            is_field.then_some(self.id)
        })
    }

    /// Returns the message for `typing` in element `id`; `None` if it takes no text or
    /// that would change nothing.
    pub(crate) fn typing(&self, id: WidgetId, typing: Typing) -> Option<Msg> {
        let typed = self.find(id)?.typed.as_ref()?;
        let changes = !typed.is_empty || matches!(typing, Typing::Character(_));
        changes.then(|| (typed.on_type)(typing))
    }

    /// Returns whether arrow up and down step the value of editable element
    /// `id`; a color code has no steps.
    #[must_use]
    pub(crate) fn takes_steps(&self, id: WidgetId) -> bool {
        let editable = self.find(id).and_then(|element| element.edit.as_ref());
        editable.is_some_and(|editable| editable.base == Base::Decimal)
    }

    /// Returns a draft for editable element `id`: empty, or holding the
    /// value it shows (`with_value`); `None` if it is not editable.
    #[must_use]
    pub fn draft(&self, id: WidgetId, with_value: bool) -> Option<Draft> {
        Some(self.find(id)?.edit.as_ref()?.draft(with_value))
    }

    /// Returns where `point` lies along the track of adjustable element `id`,
    /// from 0.0 (start) to 1.0 (end); `None` if it is not adjustable.
    #[must_use]
    pub fn track_fraction(&self, id: WidgetId, point: Point, theme: &Theme) -> Option<f32> {
        let element = self.find(id)?;
        element.on_adjust.as_ref()?;
        let Content::Leaf(draw) = &element.content else {
            return None;
        };
        let track = draw.track(element.rect, theme);
        let (distance, length) = if draw.is_vertical() {
            (track.bottom() - point.y, track.height)
        } else {
            (point.x - track.x, track.width)
        };
        if length <= 0.0 {
            return Some(0.0);
        }
        Some((distance / length).clamp(0.0, 1.0))
    }

    /// Returns the numbers of all clickable, adjustable and editable
    /// elements, in tree order (the order of keyboard focus). Those in the open popup
    /// come last, if it [takes input](Self::popup_takes_input).
    #[must_use]
    pub fn clickable_ids(&self) -> Vec<WidgetId> {
        let mut ids = Vec::new();
        self.collect_clickable(&mut ids);
        if let Some(menu) = self.open_menu() {
            menu.collect_clickable(&mut ids);
        }
        ids
    }

    /// Returns whether the element can be given the keyboard focus, also in a menu.
    pub(crate) fn takes_focus(&self) -> bool {
        self.is_interactive() && self.stop != Stop::SkippedByTab
    }

    /// Returns whether Tab stops at element `id` (see
    /// [`Element::skipped_by_tab`]); never in a popup.
    #[must_use]
    pub fn is_tab_stop(&self, id: WidgetId) -> bool {
        self.find_inside(id)
            .is_some_and(|element| element.stop != Stop::SkippedByTab)
    }

    /// Returns the first control inside the clickable element `id`.
    pub(crate) fn control_inside(&self, id: WidgetId) -> Option<WidgetId> {
        let element = self.find_inside(id);
        let element = element.filter(|element| element.on_click.is_some())?;
        let mut ids = Vec::new();
        element.collect_clickable(&mut ids);
        ids.get(1).copied()
    }

    /// Returns the clickable element nearest around the clickable element `id`.
    pub(crate) fn control_around(&self, id: WidgetId) -> Option<WidgetId> {
        self.message(id)?;
        if self.id == id {
            return None;
        }
        let mut children = self.children().iter();
        let child = children.find(|child| child.has_inside(id))?;
        let around = child.control_around(id);
        around.or_else(|| self.on_click.is_some().then_some(self.id))
    }

    fn new(content: Content<Msg>) -> Self {
        Self {
            content,
            width: Length::Hug,
            height: Length::Hug,
            on_click: None,
            on_adjust: None,
            on_pick: None,
            on_drag: None,
            on_zoom: None,
            edit: None,
            typed: None,
            while_held: WhileHeld::Repeats,
            ignored_keys: Vec::new(),
            on_held_together: None,
            raw_keys: None,
            on_escape: None,
            popup: None,
            stop: Stop::Usual,
            follows_pointer: false,
            width_from_theme: None,
            max_width: None,
            room: Vec::new(),
            scroll: None,
            density: Density::Followed,
            is_kept_in_view: false,
            replay: None,
            key: None,
            told: None,
            id: WidgetId::default(),
            rect: Rect::default(),
        }
    }

    fn stack(axis: Axis, align: Align, children: Vec<Self>) -> Self {
        Self::new(Content::Stack(Stack {
            axis,
            align,
            spacing: Space::None,
            padding: (Space::None, Space::None),
            tight: None,
            background: None,
            shares_drag: false,
            wraps: false,
            grid: None,
            role: Role::Plain,
            children,
        }))
    }

    fn layout_with_ids(
        &mut self,
        rect: Rect,
        text: &mut dyn TextMeasure,
        theme: &Theme,
        next_id: &mut u32,
    ) {
        self.id = WidgetId(*next_id);
        *next_id += 1;
        let mut rect = Rect {
            width: self.limited(rect.width, theme),
            ..rect
        };
        if self.density == Density::Chosen {
            self.choose_density(rect.size(), text, theme);
        }
        if let Some(scroll) = self.scroll {
            // A scrolling region is as tall as its content, moved up by the
            // scroll offset; the part it was given stays visible. This works
            // the same for the root and for a nested stack.
            let (left, width) = self.region_span(rect.size(), theme);
            let content = self
                .measure_content(Size::new(width, f32::INFINITY), text, theme)
                .height;
            self.scroll = Some(Scroll {
                content,
                view: rect,
                wheel: rect,
                ..scroll
            });
            if scroll.is_at_edge {
                // Without the noise of adding up heights.
                self.show_beside_scroll_bar(content > rect.height + 0.01);
            }
            rect = Rect::new(
                rect.x + left,
                rect.y - scroll.offset,
                width,
                content.max(rect.height),
            );
        }
        self.rect = rect;
        if let Content::Stack(stack) = &mut self.content {
            stack.layout(rect, text, theme, next_id);
        }
    }

    /// Places the popup in the tree inside `window`; `view` is the visible
    /// part of the scrolling region around the element.
    fn layout_popup(
        &mut self,
        window: Rect,
        view: Option<Rect>,
        text: &mut dyn TextMeasure,
        theme: &Theme,
        next_id: &mut u32,
    ) {
        let view = self.scroll_view().or(view);
        let owner = self.rect;
        if let Some(popup) = &mut self.popup
            && let Some(content) = &mut popup.content
        {
            popup.shown = view.is_none_or(|view| view.intersection(owner).is_some());
            let margin = theme.spacing.s;
            let room = window.inset(margin, margin);
            let width = theme.metrics.popup_max_width.min(room.width);
            let mut size = content.measure(Size::new(width, f32::INFINITY), text, theme);
            let gap = theme.spacing.xs;
            let origin = match popup.place {
                PopupPlace::Above => popup_origin(owner, size, room, gap),
                PopupPlace::Beside => popup_origin_beside(owner, size, window, room, gap),
                PopupPlace::Below => {
                    size.width = size.width.max(theme.metrics.menu_min_width).min(width);
                    popup_origin_below(owner, size, room, theme.spacing.s)
                }
            };
            let rect = Rect::from_origin_size(origin, size);
            content.layout_with_ids(rect, text, theme, next_id);
        }
        if let Content::Stack(stack) = &mut self.content {
            for child in &mut stack.children {
                child.layout_popup(window, view, text, theme, next_id);
            }
        }
    }

    /// Returns whether the element reacts to the mouse or the keyboard.
    fn is_interactive(&self) -> bool {
        self.on_click.is_some()
            || self.on_adjust.is_some()
            || self.on_pick.is_some()
            || self.edit.is_some()
            || self.typed.is_some()
    }

    fn take_scrolls(&mut self, offsets: &mut dyn Iterator<Item = f32>) {
        if let Some(scroll) = &mut self.scroll {
            if let Some(offset) = offsets.next() {
                scroll.offset = offset;
            }
        } else if let Content::Stack(stack) = &mut self.content {
            for child in &mut stack.children {
                child.take_scrolls(offsets);
            }
        }
    }

    fn collect_clickable(&self, ids: &mut Vec<WidgetId>) {
        if self.is_interactive() {
            ids.push(self.id);
        }
        for child in self.children() {
            child.collect_clickable(ids);
        }
    }
}

impl<Msg> std::fmt::Debug for Element<Msg> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Element")
            .field("id", &self.id)
            .field("rect", &self.rect)
            .field("clickable", &self.on_click.is_some())
            .field("adjustable", &self.on_adjust.is_some())
            .field("editable", &self.edit.is_some())
            .field("children", &self.children())
            .finish_non_exhaustive()
    }
}

enum Content<Msg> {
    Leaf(Box<dyn Draw>),
    Stack(Stack<Msg>),
}

struct Stack<Msg> {
    axis: Axis,
    align: Align,
    spacing: Space,
    padding: (Space, Space),
    /// See [`Element::when_tight`].
    tight: Option<TightGaps>,
    background: Option<Box<dyn Draw>>,
    /// See [`Element::share_drag`].
    shares_drag: bool,
    /// See [`Element::wrapping_row`].
    wraps: bool,
    /// See [`Element::grid`].
    grid: Option<Grid>,
    children: Vec<Element<Msg>>,
    role: Role,
}

/// What a stack is beside a row or a column of children.
#[derive(Debug, Clone)]
enum Role {
    /// Nothing else.
    Plain,
    /// See [`Element::under_head`].
    Headed,
    /// The panel with the options of a [workbench](Element::workbench).
    Panel,
    /// See [`Element::workbench`].
    Workbench(Workbench),
    /// See [`Element::strip`].
    Strip(Strip),
    /// See [`Element::named`].
    Named,
    /// See [`Element::trough`].
    Trough,
    /// See [`Element::desk`]: what the drawings need, in the order of the children.
    Desk(Vec<DeskItem>),
}

/// The measures of a [strip](Element::strip).
#[derive(Debug, Clone, Copy)]
struct Strip {
    /// The room inside its top and bottom.
    gap: f32,
    /// The least width of its text beside an action.
    least_text: f32,
}

/// What a stack knows of its parts when it is the page of a device (see
/// [`Element::workbench`]).
#[derive(Debug, Clone, Copy)]
struct Workbench {
    /// What the drawing needs, if there is one.
    drawing: Option<DrawingRoom>,
    has_tabs: bool,
}

impl Workbench {
    /// Returns where the head, the drawing, the tabs and the options stand in `room`, in the
    /// order of the children.
    fn places(self, room: Size, theme: &Theme) -> [Rect; 4] {
        let Arrangement {
            head,
            drawing,
            tabs,
            options,
        } = arrange(room, self.drawing, self.has_tabs, theme);
        [head, drawing, tabs, options]
    }
}

/// An element that is less than this higher than its place fits, in DIPs: only rounding
/// tells them apart.
const HEIGHT_NOISE: f32 = 0.01;

/// The gap and the padding of a stack while it is tight (see [`Element::when_tight`]).
#[derive(Debug, Clone, Copy)]
struct TightGaps {
    spacing: fn(&Theme) -> f32,
    padding: fn(&Theme) -> Size,
    /// Whether they count, as of the last layout.
    is_tight: bool,
}

/// The columns of a stack that is a grid (see [`Element::grid`]).
#[derive(Debug, Clone, Copy)]
struct Grid {
    columns: usize,
    gap: Space,
    /// See [`Element::widens_to`].
    wide: Option<WideGrid>,
}

/// What a grid has where there is room for more columns.
#[derive(Debug, Clone, Copy)]
struct WideGrid {
    columns: usize,
    min_width: fn(&Theme) -> f32,
}

/// A line of a row that wraps (see [`Element::wrapping_row`]).
struct Line {
    size: Size,
    /// The size of each child in it.
    children: Vec<Size>,
}

impl Grid {
    /// Returns how many columns there are in `width`, and how wide each is.
    fn columns_in(&self, width: f32, theme: &Theme) -> (usize, f32) {
        let gap = theme.spacing.get(self.gap);
        let share = |columns: usize| {
            let count = f32::from(u16::try_from(columns).unwrap_or(u16::MAX));
            ((width - gap * (count - 1.0)) / count).max(0.0)
        };
        let wide = self
            .wide
            .map(|wide| (wide.columns, share(wide.columns), wide.min_width));
        match wide {
            Some((columns, share, min_width)) if share >= min_width(theme) => (columns, share),
            _ => (self.columns, share(self.columns)),
        }
    }
}

impl<Msg> Stack<Msg> {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let padding = self.padding_size(theme);
        let inner = Size::new(
            (available.width - 2.0 * padding.width).max(0.0),
            (available.height - 2.0 * padding.height).max(0.0),
        );
        if matches!(self.role, Role::Named) {
            let (size, _) = self.named_places(inner.width, text, theme);
            let (across, down) = (2.0 * padding.width, 2.0 * padding.height);
            return Size::new(size.width + across, size.height + down);
        }
        if let Role::Strip(strip) = self.role {
            let (size, _) = self.strip_places(strip, inner.width, text, theme);
            return Size::new(
                size.width + 2.0 * padding.width,
                size.height + 2.0 * padding.height,
            );
        }
        if let Some(grid) = self.grid {
            let (columns, width) = grid.columns_in(inner.width, theme);
            let rows = self.row_heights(columns, width, text, theme);
            let height = rows.iter().sum::<f32>() + gaps(rows.len(), self.spacing_size(theme));
            // Its columns share whatever width there is.
            return Size::new(available.width, height + 2.0 * padding.height);
        }
        if self.wraps {
            let lines = self.lines(inner.width, text, theme);
            let width = lines.iter().map(|line| line.size.width);
            let height = lines.iter().map(|line| line.size.height).sum::<f32>();
            return Size::new(
                width.fold(0.0, f32::max) + 2.0 * padding.width,
                height + gaps(lines.len(), self.spacing_size(theme)) + 2.0 * padding.height,
            );
        }
        if matches!(self.role, Role::Workbench(_)) {
            return available;
        }
        if let Role::Desk(items) = &self.role {
            // The height with the lowest drawings; a layout gives it what there is.
            let least = desk(Size::new(inner.width, 0.0), items, theme);
            return Size::new(available.width, least.height + 2.0 * padding.height);
        }
        let mut main = self.total_spacing(theme);
        let mut cross: f32 = 0.0;
        let (mut sizes, _) = self.child_sizes(inner, text, theme);
        if matches!(self.role, Role::Headed)
            && let Some(head) = sizes.first_mut()
        {
            head.height = theme.metrics.head_height;
        }
        for size in sizes {
            let (child_main, child_cross) = self.split(size);
            main += child_main;
            cross = cross.max(child_cross);
        }
        let (pad_main, pad_cross) = self.split(padding);
        self.join(main + 2.0 * pad_main, cross + 2.0 * pad_cross)
    }

    fn layout(&mut self, rect: Rect, text: &mut dyn TextMeasure, theme: &Theme, next_id: &mut u32) {
        let padding = self.padding_size(theme);
        let inner = rect.inset(padding.width, padding.height);
        let inner = Rect {
            y: inner.y + self.shift_down(theme),
            ..inner
        };
        if let Role::Workbench(workbench) = self.role {
            self.layout_workbench(workbench, inner, text, theme, next_id);
            return;
        }
        if let Role::Desk(items) = &self.role {
            let places = desk(inner.size(), items, theme).places;
            let origin = Point::new(inner.x, inner.y);
            self.layout_at(origin, places.into_flattened(), text, theme, next_id);
            return;
        }
        if matches!(self.role, Role::Named) {
            let (size, mut places) = self.named_places(inner.width, text, theme);
            // A row beside its name stands in the middle of a height given to it.
            if places.get(1).is_some_and(|control| control.x > 0.0) {
                for place in &mut places {
                    place.y += (inner.height - size.height) / 2.0;
                }
            }
            self.layout_at(inner.origin(), places, text, theme, next_id);
            return;
        }
        if let Role::Strip(strip) = self.role {
            let (_, places) = self.strip_places(strip, inner.width, text, theme);
            self.layout_at(inner.origin(), places, text, theme, next_id);
            return;
        }
        if let Some(grid) = self.grid {
            let (columns, width) = grid.columns_in(inner.width, theme);
            let rows = self.row_heights(columns, width, text, theme);
            let (gap, spacing) = (theme.spacing.get(grid.gap), self.spacing_size(theme));
            let mut y = inner.y;
            for (row, height) in self.children.chunks_mut(columns).zip(rows) {
                let mut x = inner.x;
                for child in row {
                    child.layout_with_ids(Rect::new(x, y, width, height), text, theme, next_id);
                    x += width + gap;
                }
                y += height + spacing;
            }
            return;
        }
        if self.wraps {
            self.layout_lines(inner, text, theme, next_id);
            return;
        }
        if matches!(self.role, Role::Headed) {
            self.layout_under_head(rect, text, theme, next_id);
            return;
        }
        let (_, inner_cross) = self.split(inner.size());
        let (sizes, fill_share) = self.child_sizes(inner.size(), text, theme);

        let (start_main, start_cross) = self.split(Size::new(inner.x, inner.y));
        let mut position = start_main;
        let axis = self.axis;
        let align = self.align;
        let spacing = self.spacing_size(theme);
        for (child, size) in self.children.iter_mut().zip(sizes) {
            let (natural_main, natural_cross) = split(axis, size);
            let main_length = main_length(axis, child);
            let cross_length = cross_length(axis, child);
            let main = if main_length == Length::Fill {
                fill_share
            } else {
                natural_main
            };
            let cross = if cross_length == Length::Fill || align == Align::Stretch {
                inner_cross
            } else {
                natural_cross.min(inner_cross)
            };
            let offset = match align {
                Align::Start | Align::Stretch => 0.0,
                Align::Center => (inner_cross - cross) / 2.0,
                Align::End => inner_cross - cross,
            };
            let (x, y) = join_xy(axis, position, start_cross + offset);
            let child_size = join(axis, main, cross);
            let child_rect = Rect::from_origin_size(Point::new(x, y), child_size);
            child.layout_with_ids(child_rect, text, theme, next_id);
            position += main + spacing;
        }
    }

    /// Places the children of a row that wraps in `inner`.
    fn layout_lines(
        &mut self,
        inner: Rect,
        text: &mut dyn TextMeasure,
        theme: &Theme,
        next_id: &mut u32,
    ) {
        let spacing = self.spacing_size(theme);
        let lines = self.lines(inner.width, text, theme);
        let room = self.line_room(theme);
        let is_trough = matches!(self.role, Role::Trough);
        let mut children = self.children.iter_mut();
        let mut y = inner.y;
        for line in lines {
            let mut x = inner.x;
            let count = line.children.len();
            let mut left = (inner.width - line.size.width).max(0.0);
            // The sizes come first, so no child of the next line is taken.
            for (at, (mut size, child)) in
                line.children.into_iter().zip(children.by_ref()).enumerate()
            {
                if is_trough {
                    let (starts, ends) = (at == 0, at + 1 == count);
                    if let Content::Leaf(draw) = &mut child.content {
                        draw.show_ends(starts, ends);
                    }
                    size.width += room * f32::from(u8::from(starts) + u8::from(ends));
                }
                if child.width == Length::Fill {
                    let width = child.limited(size.width + left, theme).max(size.width);
                    left -= width - size.width;
                    size.width = width;
                }
                let top = y + (line.size.height - size.height) / 2.0;
                let rect = Rect::from_origin_size(Point::new(x, top), size);
                child.layout_with_ids(rect, text, theme, next_id);
                x += size.width + spacing;
            }
            y += line.size.height + spacing;
        }
    }

    /// Places the children at `places`, which are counted from `origin`.
    fn layout_at(
        &mut self,
        origin: Point,
        places: Vec<Rect>,
        text: &mut dyn TextMeasure,
        theme: &Theme,
        next_id: &mut u32,
    ) {
        for (child, place) in self.children.iter_mut().zip(places) {
            let place = Rect {
                x: origin.x + place.x,
                y: origin.y + place.y,
                ..place
            };
            child.layout_with_ids(place, text, theme, next_id);
        }
    }

    /// Returns the size of a [strip](Element::strip) without its padding, and where its
    /// children stand in it, in `width`.
    fn strip_places(
        &self,
        strip: Strip,
        width: f32,
        text: &mut dyn TextMeasure,
        theme: &Theme,
    ) -> (Size, Vec<Rect>) {
        let [sign, words, action @ ..] = self.children.as_slice() else {
            return (Size::default(), Vec::new());
        };
        let (gap, below) = (self.spacing_size(theme), theme.spacing.s);
        let mut natural = |child: &Element<Msg>, width| {
            child.measure(Size::new(width, f32::INFINITY), text, theme)
        };
        let sign = natural(sign, f32::INFINITY);
        let action = action.first().map(|action| natural(action, f32::INFINITY));
        let taken = action.map_or(0.0, |action| action.width + gap);
        let width = if width.is_finite() {
            width
        } else {
            sign.width + gap + natural(words, width).width + taken
        };
        let left = sign.width + gap;
        let beside = width - left - taken;
        let is_below = action.is_some() && beside < strip.least_text;
        let words_width = if is_below { width - left } else { beside }.max(0.0);
        let words = natural(words, words_width).height;
        let first = action
            .filter(|_| !is_below)
            .map_or(0.0, |action| action.height)
            .max(sign.height)
            .max(words);
        let middle = |height: f32| (first - height) / 2.0;
        let mut places = vec![
            // A sign is as high as a line, so here it is on the first one.
            Rect::new(0.0, middle(words), sign.width, sign.height),
            Rect::new(left, middle(words), words_width, words),
        ];
        let mut height = first;
        if let Some(action) = action {
            let (x, y) = if is_below {
                height += below + action.height;
                (left, first + below)
            } else {
                (width - action.width, middle(action.height))
            };
            places.push(Rect::new(x, y, action.width, action.height));
        }
        (Size::new(width, height), places)
    }

    /// Places a head and the region below it, see [`Element::under_head`].
    fn layout_under_head(
        &mut self,
        rect: Rect,
        text: &mut dyn TextMeasure,
        theme: &Theme,
        next_id: &mut u32,
    ) {
        let [head, region] = self.children.as_mut_slice() else {
            return;
        };
        let height = theme.metrics.head_height;
        let below = Rect {
            y: rect.y + height,
            height: (rect.height - height).max(0.0),
            ..rect
        };
        // The region finds the same place for its content.
        let (left, width) = region.region_span(below.size(), theme);
        let padding = region.side_padding(theme);
        let place = Rect::new(
            rect.x + left + padding,
            rect.y,
            (width - 2.0 * padding).max(0.0),
            height,
        );
        head.layout_with_ids(place, text, theme, next_id);
        region.layout_with_ids(below, text, theme, next_id);
        region.take_wheel_over(rect);
    }

    /// Places the parts of the page of a device in `rect`, see [`Element::workbench`].
    fn layout_workbench(
        &mut self,
        workbench: Workbench,
        rect: Rect,
        text: &mut dyn TextMeasure,
        theme: &Theme,
        next_id: &mut u32,
    ) {
        let places = workbench.places(rect.size(), theme);
        for (child, place) in self.children.iter_mut().zip(places) {
            let place = Rect {
                x: rect.x + place.x,
                y: rect.y + place.y,
                ..place
            };
            child.layout_with_ids(place, text, theme, next_id);
            // Only the options are a region.
            child.take_wheel_over(rect);
        }
    }

    /// Returns the room before the first and after the last child of every line.
    fn line_room(&self, theme: &Theme) -> f32 {
        if matches!(self.role, Role::Trough) {
            theme.metrics.trough_room
        } else {
            0.0
        }
    }

    /// Returns the size of a [named row](Element::named) in `width`, and where the name
    /// and the control stand in it.
    fn named_places(
        &self,
        width: f32,
        text: &mut dyn TextMeasure,
        theme: &Theme,
    ) -> (Size, Vec<Rect>) {
        let [name, control] = self.children.as_slice() else {
            return (Size::default(), Vec::new());
        };
        let own = name.width_from_theme;
        let label = own.map_or(theme.metrics.row_label_width, |width| width(theme));
        let gap = self.spacing_size(theme);
        let mut natural = |child: &Element<Msg>, width| {
            child.measure(Size::new(width, f32::INFINITY), text, theme)
        };
        // A grid has no width of its own: it takes what there is.
        let wanted = natural(control, f32::INFINITY).width;
        let room = (width - label - gap).max(0.0);
        let fills = control.width == Length::Fill;
        if !fills && wanted.is_finite() && wanted > room {
            let below = theme.spacing.xs;
            let name = natural(name, width).height;
            let height = natural(control, width).height;
            let places = vec![
                Rect::new(0.0, 0.0, width, name),
                Rect::new(0.0, name + below, width, height),
            ];
            // Room under it, or the next name would look like the one of this control.
            let taken = name + below + height + theme.spacing.xs;
            return (Size::new(width, taken), places);
        }
        let taken = if (fills || !wanted.is_finite()) && room.is_finite() {
            room
        } else {
            wanted
        };
        let name = natural(name, label).height;
        let control = natural(control, taken).height;
        let height = name.max(control);
        let places = vec![
            Rect::new(0.0, (height - name) / 2.0, label, name),
            Rect::new(label + gap, (height - control) / 2.0, taken, control),
        ];
        (Size::new(label + gap + taken, height), places)
    }

    /// Returns the lines of a row that wraps in `width`, see
    /// [`Element::wrapping_row`].
    fn lines(&self, width: f32, text: &mut dyn TextMeasure, theme: &Theme) -> Vec<Line> {
        let spacing = self.spacing_size(theme);
        // The room at both ends of a line.
        let ends = 2.0 * self.line_room(theme);
        let mut lines: Vec<Line> = Vec::new();
        for child in &self.children {
            let size = child.measure(Size::new(width, f32::INFINITY), text, theme);
            let size = Size::new(size.width.min(width - ends), size.height);
            // One sum for the check and for the line: rounded in another order, a row
            // could need more than the width it measured.
            let longer = |line: &Line| line.size.width + spacing + size.width;
            match lines.last_mut() {
                Some(line) if longer(line) <= width => {
                    line.size.width = longer(line);
                    line.size.height = line.size.height.max(size.height);
                    line.children.push(size);
                }
                _ => lines.push(Line {
                    size: Size::new(size.width + ends, size.height),
                    children: vec![size],
                }),
            }
        }
        lines
    }

    /// Returns the height of every row of a grid of `columns` columns, each
    /// `width` wide.
    fn row_heights(
        &self,
        columns: usize,
        width: f32,
        text: &mut dyn TextMeasure,
        theme: &Theme,
    ) -> Vec<f32> {
        let room = Size::new(width, f32::INFINITY);
        let mut tallest = |row: &[Element<Msg>]| {
            row.iter().fold(0.0, |height: f32, child| {
                height.max(child.measure(room, text, theme).height)
            })
        };
        let rows = self.children.chunks(columns);
        rows.map(&mut tallest).collect()
    }

    /// Returns the natural size of each child within `inner`, and the main
    /// length each `Fill` child gets.
    ///
    /// In a row, a `Fill` child is measured again at its share of the width
    /// for its height: wrapped text is taller in a narrower column, and the
    /// row must be as tall as it.
    fn child_sizes(
        &self,
        inner: Size,
        text: &mut dyn TextMeasure,
        theme: &Theme,
    ) -> (Vec<Size>, f32) {
        let mut sizes: Vec<Size> = self
            .children
            .iter()
            .map(|child| child.measure(inner, text, theme))
            .collect();
        let fill_count = self
            .children
            .iter()
            .filter(|child| self.main_length(child) == Length::Fill)
            .count();
        if fill_count == 0 {
            return (sizes, 0.0);
        }
        let used: f32 = self
            .children
            .iter()
            .zip(&sizes)
            .filter(|(child, _)| self.main_length(child) != Length::Fill)
            .map(|(_, size)| self.split(*size).0)
            .sum();
        let count = f32::from(u16::try_from(fill_count).unwrap_or(u16::MAX));
        let inner_main = self.split(inner).0;
        let fill_share = ((inner_main - used - self.total_spacing(theme)) / count).max(0.0);
        if self.axis == Axis::Horizontal && fill_share.is_finite() {
            for (child, size) in self.children.iter().zip(&mut sizes) {
                if child.width == Length::Fill {
                    let narrow = child.measure(Size::new(fill_share, inner.height), text, theme);
                    size.height = narrow.height;
                }
            }
        }
        (sizes, fill_share)
    }

    /// Returns the gap and the padding that count now, if they are the tight ones.
    fn tight_gaps(&self) -> Option<TightGaps> {
        self.tight.filter(|tight| tight.is_tight)
    }

    fn spacing_size(&self, theme: &Theme) -> f32 {
        self.tight_gaps().map_or_else(
            || theme.spacing.get(self.spacing),
            |tight| (tight.spacing)(theme),
        )
    }

    /// Returns the padding left and right, and at the top and bottom. On a panel these two
    /// differ, and it is what they are together, halved.
    fn padding_size(&self, theme: &Theme) -> Size {
        let metrics = &theme.metrics;
        if matches!(self.role, Role::Panel) {
            let both = metrics.panel_top + metrics.panel_end;
            return Size::new(theme.spacing.xl, both / 2.0);
        }
        if let Role::Strip(strip) = self.role {
            return Size::new(theme.spacing.m, strip.gap);
        }
        if let Some(tight) = self.tight_gaps() {
            return (tight.padding)(theme);
        }
        Size::new(
            theme.spacing.get(self.padding.0),
            theme.spacing.get(self.padding.1),
        )
    }

    /// Returns how much lower than in the middle of its padding the content is.
    fn shift_down(&self, theme: &Theme) -> f32 {
        if matches!(self.role, Role::Panel) {
            (theme.metrics.panel_top - theme.metrics.panel_end) / 2.0
        } else {
            0.0
        }
    }

    fn total_spacing(&self, theme: &Theme) -> f32 {
        gaps(self.children.len(), self.spacing_size(theme))
    }

    fn main_length(&self, child: &Element<Msg>) -> Length {
        main_length(self.axis, child)
    }

    fn split(&self, size: Size) -> (f32, f32) {
        split(self.axis, size)
    }

    fn join(&self, main: f32, cross: f32) -> Size {
        join(self.axis, main, cross)
    }
}

/// Tells whether a part of `rect` lies between the top and the bottom of `view`.
fn is_in_view(rect: Rect, view: Rect) -> bool {
    rect.y < view.bottom() && view.y < rect.bottom()
}

/// Returns the sum of the gaps of `spacing` between `count` things.
fn gaps(count: usize, spacing: f32) -> f32 {
    let gaps = u16::try_from(count.saturating_sub(1)).unwrap_or(u16::MAX);
    spacing * f32::from(gaps)
}

/// Returns where a popup of `size` goes in `room`, `gap` away from its
/// `owner`: above it, so the controls below stay visible, or below it when
/// there is no room above.
fn popup_origin(owner: Rect, size: Size, room: Rect, gap: f32) -> Point {
    let above = owner.y - gap - size.height;
    let y = if above >= room.y {
        above
    } else {
        owner.bottom() + gap
    };
    let x = owner.x.min(room.right() - size.width).max(room.x);
    Point::new(x, y)
}

/// Returns where a popup of `size` goes in `room`, `gap` away from its `owner` on the
/// right, with their tops in line. An owner that is itself nearer to the top of the
/// `window` than `room` keeps that.
fn popup_origin_beside(owner: Rect, size: Size, window: Rect, room: Rect, gap: f32) -> Point {
    let top = if owner.y < window.y {
        room.y
    } else {
        room.y.min(owner.y)
    };
    let x = (owner.right() + gap).min(room.right() - size.width);
    let y = owner.y.min(room.bottom() - size.height);
    Point::new(x.max(room.x), y.max(top))
}

/// Returns where a popup of `size` goes in `room`, `gap` away from its `owner`: below it
/// with their right edges in line, or above it when there is room only there. Where neither
/// has room it covers the owner rather than leave the window.
fn popup_origin_below(owner: Rect, size: Size, room: Rect, gap: f32) -> Point {
    let below = owner.bottom() + gap;
    let above = owner.y - gap - size.height;
    let lowest = room.bottom() - size.height;
    let y = if below <= lowest {
        below.max(room.y)
    } else if above >= room.y {
        above.min(lowest)
    } else {
        lowest.max(room.y)
    };
    let x = (owner.right() - size.width).min(room.right() - size.width);
    Point::new(x.max(room.x), y)
}

/// An invisible leaf, used by [`Element::spacer`].
struct Empty;

impl Draw for Empty {
    fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

/// The place of an element that is not shown, see [`Element::only_place`].
struct EmptyPlace<Msg>(Element<Msg>);

impl<Msg> Draw for EmptyPlace<Msg> {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        self.0.measure(available, text, theme)
    }

    fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }

    fn show_tight(&mut self, is_tight: bool) {
        self.0.show_tight(is_tight);
    }
}

/// Returns the fixed length, or `otherwise` for Hug and Fill.
fn fixed_or(length: Length, otherwise: f32) -> f32 {
    match length {
        Length::Fixed(value) => value,
        Length::Hug | Length::Fill => otherwise,
    }
}

fn main_length<Msg>(axis: Axis, child: &Element<Msg>) -> Length {
    match axis {
        Axis::Horizontal => child.width,
        Axis::Vertical => child.height,
    }
}

fn cross_length<Msg>(axis: Axis, child: &Element<Msg>) -> Length {
    match axis {
        Axis::Horizontal => child.height,
        Axis::Vertical => child.width,
    }
}

/// Returns `(main, cross)` of `size` for a stack along `axis`.
fn split(axis: Axis, size: Size) -> (f32, f32) {
    match axis {
        Axis::Horizontal => (size.width, size.height),
        Axis::Vertical => (size.height, size.width),
    }
}

/// Returns the size with `main` along `axis` and `cross` across it.
fn join(axis: Axis, main: f32, cross: f32) -> Size {
    let (width, height) = join_xy(axis, main, cross);
    Size::new(width, height)
}

/// Returns `(x, y)` for a `main` and `cross` coordinate along `axis`.
fn join_xy(axis: Axis, main: f32, cross: f32) -> (f32, f32) {
    match axis {
        Axis::Horizontal => (main, cross),
        Axis::Vertical => (cross, main),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, Fill, RecordingCanvas};

    /// A leaf of a fixed natural size that paints a filled rectangle.
    struct Block(Size);

    impl Draw for Block {
        fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, _theme: &Theme) -> Size {
            self.0
        }

        fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
            let color = if state.hovered {
                theme.colors.accent
            } else {
                theme.colors.surface
            };
            canvas.fill_rect(rect, 0.0, Fill::Solid(color));
        }

        fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
            Telling::nothing()
        }
    }

    /// A leaf like wrapped text: 100 units of area, as wide as it may be
    /// (at most 100) and as tall as the area needs.
    struct Wrap;

    impl Draw for Wrap {
        fn measure(&self, available: Size, _text: &mut dyn TextMeasure, _theme: &Theme) -> Size {
            let width = available.width.clamp(1.0, 100.0);
            Size::new(width, 100.0 / width)
        }

        fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}

        fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
            Telling::nothing()
        }
    }

    /// Returns where a popup of 60 x 20 is in a window of 200 x 100, for an
    /// owner of 10 x 10 at (`x`, `y`).
    fn popup_at(x: f32, y: f32) -> Rect {
        let owner = block(10.0, 10.0).on_click(1).popup(block(60.0, 20.0));
        let row = Element::row(vec![Element::spacer().width(Length::Fixed(x)), owner])
            .align(Align::Start);
        let mut root = Element::column(vec![Element::spacer().height(Length::Fixed(y)), row]);
        root.layout(
            Rect::new(0.0, 0.0, 200.0, 100.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );
        root.open_popup().expect("an open popup").rect()
    }

    #[test]
    fn room_for_others_keeps_the_place_of_the_tallest_and_shows_none() {
        let shown = block(10.0, 10.0).on_click(1);
        let others = vec![
            block(10.0, 40.0).on_click(2),
            // 100 of area on a width of 5: 20 tall.
            Element::leaf(Wrap),
        ];
        let first = Element::column(vec![shown]).room_for(others);
        let mut root = Element::column(vec![first, block(10.0, 10.0)]);
        let mut canvas = RecordingCanvas::new();
        let theme = Theme::dark();

        root.layout(Rect::new(0.0, 0.0, 5.0, 100.0), &mut canvas, &theme);
        root.paint(&mut canvas, &theme, &Interaction::default());

        assert_eq!(root.children()[1].rect().y, 40.0);
        assert_eq!(canvas.fill_colors().len(), 2);
        assert_eq!(root.clickable_ids().len(), 1);
    }

    #[test]
    fn only_place_is_as_large_as_the_element_and_nothing_else() {
        let gone = block(30.0, 10.0).on_click(1).key("gone").only_place();
        let mut root = Element::row(vec![gone, block(10.0, 10.0)]);
        let mut canvas = RecordingCanvas::new();
        let theme = Theme::dark();

        root.layout(Rect::new(0.0, 0.0, 100.0, 10.0), &mut canvas, &theme);
        root.paint(&mut canvas, &theme, &Interaction::default());

        assert_eq!(root.children()[1].rect().x, 30.0);
        assert_eq!(canvas.fill_colors().len(), 1);
        assert_eq!(root.hit_test(Point::new(5.0, 5.0)), None);
        assert_eq!(root.clickable_ids(), []);
    }

    #[test]
    fn popup_is_above_its_owner_or_below_without_room() {
        let gap = Theme::dark().spacing.xs;

        assert_eq!(
            popup_at(50.0, 60.0),
            Rect::new(50.0, 40.0 - gap, 60.0, 20.0)
        );
        assert_eq!(popup_at(50.0, 5.0), Rect::new(50.0, 15.0 + gap, 60.0, 20.0));
    }

    #[test]
    fn popup_stays_inside_the_window() {
        let right = popup_at(180.0, 60.0).right();

        assert!((right - (200.0 - Theme::dark().spacing.s)).abs() < 0.01);
    }

    /// Returns where a menu with a content of 60 x `height` is in a window of 400 x 300, for
    /// an owner of 10 x 10 at (`x`, `y`).
    fn menu_at(x: f32, y: f32, height: f32) -> Rect {
        let owner = block(10.0, 10.0).on_click(1);
        let owner = owner.popup(block(60.0, height)).popup_takes_input();
        let row = Element::row(vec![Element::spacer().width(Length::Fixed(x)), owner])
            .align(Align::Start);
        let root = Element::column(vec![Element::spacer().height(Length::Fixed(y)), row]);
        let root = laid_out(root, Size::new(400.0, 300.0));
        root.open_popup().expect("an open menu").rect()
    }

    #[test]
    fn menu_is_below_its_owner_or_above_only_without_room_there() {
        assert_eq!(menu_at(300.0, 100.0, 50.0).y, 118.0);
        // The last place that is 8 away from the edge of the window.
        assert_eq!(menu_at(300.0, 224.0, 50.0).y, 242.0);
        assert_eq!(menu_at(300.0, 225.0, 50.0).y, 225.0 - 8.0 - 50.0);
    }

    #[test]
    fn menu_has_its_right_edge_in_line_and_is_at_least_as_wide_as_it_should_be() {
        let menu = menu_at(300.0, 100.0, 50.0);

        assert_eq!((menu.right(), menu.width), (310.0, 200.0));
    }

    #[test]
    fn menu_stays_inside_the_window() {
        assert_eq!(menu_at(50.0, 100.0, 50.0).x, 8.0, "on the left");
        assert_eq!(menu_at(389.0, 100.0, 50.0).right(), 392.0, "on the right");
        let high = menu_at(300.0, 150.0, 250.0);
        assert_eq!((high.y, high.bottom()), (42.0, 292.0), "room on no side");
    }

    #[test]
    fn popup_takes_no_room_on_the_page() {
        let (mut text, theme) = (RecordingCanvas::new(), Theme::dark());
        let owner = || block(10.0, 10.0).on_click(1);
        let available = Size::new(200.0, 100.0);

        let closed = owner().measure(available, &mut text, &theme);
        let open = owner()
            .popup(block(60.0, 20.0))
            .measure(available, &mut text, &theme);

        assert_eq!(open, closed);
    }

    #[test]
    fn row_is_as_tall_as_a_fill_child_wrapped_to_its_share() {
        let row = || {
            Element::row(vec![
                block(80.0, 1.0),
                Element::leaf(Wrap).width(Length::Fill),
            ])
            .align(Align::Start)
        };

        let measured = row().measure(
            Size::new(100.0, 1000.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );
        let root = laid_out(
            Element::column(vec![row(), block(1.0, 1.0)]),
            Size::new(100.0, 1000.0),
        );

        // The fill child gets 20 units of width, so it is 5 tall.
        assert_eq!(measured.height, 5.0);
        assert_eq!(root.children()[0].children()[1].rect().height, 5.0);
        assert_eq!(root.children()[1].rect().y, 5.0);
    }

    fn block(width: f32, height: f32) -> Element<u8> {
        Element::leaf(Block(Size::new(width, height)))
    }

    fn laid_out(mut root: Element<u8>, size: Size) -> Element<u8> {
        root.layout(
            Rect::from_origin_size(Point::default(), size),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );
        root
    }

    /// Returns a row with a name 20 high and a control `width` wide and 32 high.
    fn named(width: f32) -> Element<u8> {
        Element::named(
            block(50.0, 20.0),
            block(width, 32.0).key("control").on_click(1),
        )
    }

    /// Returns the width of a row in which a control of 200 just fits beside the name.
    fn row_limit() -> f32 {
        let theme = Theme::dark();
        theme.metrics.row_label_width + theme.spacing.m + 200.0
    }

    #[test]
    fn named_row_has_its_control_beside_the_name_while_it_fits() {
        let theme = Theme::dark();
        let label = theme.metrics.row_label_width;

        let row = laid_out(named(200.0), Size::new(row_limit(), 100.0));

        let [name, control] = [0, 1].map(|at| row.children()[at].rect());
        assert_eq!((name.x, name.width), (0.0, label));
        assert_eq!((control.x, control.width), (label + theme.spacing.m, 200.0));
        assert_eq!(name.center().y, control.center().y);
    }

    #[test]
    fn named_row_has_its_control_after_the_own_width_of_the_name() {
        let name = block(50.0, 20.0).width_from_theme(|_| 60.0);
        let row = Element::named(name, block(200.0, 32.0));

        let row = laid_out(row, Size::new(row_limit(), 100.0));

        let control = row.children()[1].rect();
        assert_eq!(control.x, 60.0 + Theme::dark().spacing.m);
    }

    #[test]
    fn named_row_has_its_control_below_the_name_where_it_does_not_fit() {
        let theme = Theme::dark();

        let row = laid_out(named(200.0), Size::new(row_limit() - 1.0, 100.0));

        let [name, control] = [0, 1].map(|at| row.children()[at].rect());
        assert_eq!((name.x, name.width), (0.0, row_limit() - 1.0));
        assert_eq!((control.x, control.width), (0.0, row_limit() - 1.0));
        assert_eq!(control.y, name.bottom() + theme.spacing.xs);
    }

    #[test]
    fn named_row_is_as_high_as_what_stands_in_it() {
        let height = |width| {
            let room = Size::new(width, f32::INFINITY);
            let mut text = RecordingCanvas::new();
            named(200.0).measure(room, &mut text, &Theme::dark()).height
        };

        assert_eq!(height(row_limit()), 32.0);
        // With room under the control, or the next name would look like its own.
        assert_eq!(height(row_limit() - 1.0), 20.0 + 4.0 + 32.0 + 4.0);
        assert_eq!(height(f32::INFINITY), 32.0);
    }

    #[test]
    fn named_row_beside_stands_in_the_middle_of_a_height_given_to_it() {
        // Room for the higher of the two things that may stand in it.
        let row = named(200.0).room_for(vec![block(10.0, 52.0)]);

        let row = laid_out(Element::column(vec![row]), Size::new(row_limit(), 100.0));

        let row = &row.children()[0];
        let [name, control] = [0, 1].map(|at| row.children()[at].rect());
        assert_eq!(row.rect().height, 52.0);
        assert_eq!((name.y, control.y), (16.0, 10.0));
    }

    #[test]
    fn named_row_with_padding_is_measured_as_it_is_laid_out() {
        let theme = Theme::dark();
        let row = || named(200.0).padding(Space::M, Space::M);
        // Without the padding the control would fit beside the name.
        let width = row_limit() + 2.0 * theme.spacing.m - 1.0;

        let measured = row().measure(
            Size::new(width, f32::INFINITY),
            &mut RecordingCanvas::new(),
            &theme,
        );
        let row = laid_out(row(), Size::new(width, 100.0));

        let control = row.children()[1].rect();
        assert_eq!(
            measured.height,
            control.bottom() + theme.spacing.xs + theme.spacing.m
        );
    }

    #[test]
    fn named_row_is_as_wide_by_itself_as_its_name_and_control() {
        let mut text = RecordingCanvas::new();
        let free = Size::new(f32::INFINITY, f32::INFINITY);

        let size = named(200.0).measure(free, &mut text, &Theme::dark());

        assert_eq!(size.width, row_limit());
    }

    #[test]
    fn named_row_keeps_a_control_that_fills_beside_the_name() {
        let theme = Theme::dark();
        // Wider by itself than the room, like a text that wraps beside its buttons.
        let control = block(500.0, 32.0).width(Length::Fill);
        let row = Element::named(block(50.0, 20.0), control);

        let row = laid_out(row, Size::new(300.0, 100.0));

        let control = row.children()[1].rect();
        assert_eq!(control.x, theme.metrics.row_label_width + theme.spacing.m);
        assert_eq!(control.right(), 300.0);
    }

    #[test]
    fn named_row_keeps_the_identity_of_its_control() {
        let found = |width| {
            let row = laid_out(named(200.0), Size::new(width, 100.0));
            let id = row.clickable_ids()[0];
            (id, row.identity(id))
        };

        assert_eq!(found(row_limit()), found(row_limit() - 1.0));
    }

    /// Six blocks 20 high in 2 columns, in 3 where each is 50 wide.
    fn grid() -> Element<u8> {
        let blocks = (0..6).map(|_| block(10.0, 20.0)).collect();
        Element::grid(2, Space::S, blocks)
            .spacing(Space::Xs)
            .widens_to(3, |_| 50.0)
    }

    #[test]
    fn grid_has_more_columns_only_where_they_are_wide_enough() {
        for (width, columns, share) in [(165.0, 2, 78.5), (166.0, 3, 50.0), (316.0, 3, 100.0)] {
            let size = Size::new(width, 200.0);
            let grid = laid_out(grid(), size);

            let rects: Vec<Rect> = grid.children().iter().map(Element::rect).collect();
            let widths: Vec<f32> = rects.iter().map(|rect| rect.width).collect();
            assert_eq!(widths, [share; 6]);
            assert_eq!(rects[columns - 1].right(), width);
            assert_eq!((rects[columns].x, rects[columns].y), (0.0, 24.0));
        }
    }

    #[test]
    fn grid_measures_the_rows_it_has_at_that_width() {
        let measure = |width| {
            let size = Size::new(width, f32::INFINITY);
            grid().measure(size, &mut RecordingCanvas::new(), &Theme::dark())
        };

        assert_eq!(measure(165.0), Size::new(165.0, 68.0));
        assert_eq!(measure(166.0), Size::new(166.0, 44.0));
    }

    /// Returns three blocks, 30, 40 and 50 wide, in a row that wraps.
    fn wrapping_row() -> Element<u8> {
        let blocks = [(30.0, 10.0), (40.0, 20.0), (50.0, 10.0)];
        Element::wrapping_row(blocks.map(|(width, height)| block(width, height)).into())
            .spacing(Space::S)
    }

    #[test]
    fn wrapping_row_goes_on_in_the_next_line_where_the_room_ends() {
        let gap = Theme::dark().spacing.s;
        let places = |width| {
            let row = laid_out(wrapping_row(), Size::new(width, 100.0));
            let rects = row.children().iter().map(Element::rect);
            rects.map(|rect| (rect.x, rect.y)).collect::<Vec<_>>()
        };
        let widths = |width| {
            let row = laid_out(wrapping_row(), Size::new(width, 100.0));
            let rects = row.children().iter().map(Element::rect);
            rects.map(|rect| rect.width).collect::<Vec<_>>()
        };
        let one_line = 120.0 + 2.0 * gap;

        // In the middle of its line, as in a row.
        assert_eq!(
            places(one_line),
            [(0.0, 5.0), (30.0 + gap, 0.0), (70.0 + 2.0 * gap, 5.0)]
        );
        assert_eq!(
            places(one_line - 1.0),
            [(0.0, 5.0), (30.0 + gap, 0.0), (0.0, 20.0 + gap)]
        );
        // One that is too wide is alone, as wide as the room.
        assert_eq!(
            places(35.0),
            [(0.0, 0.0), (0.0, 10.0 + gap), (0.0, 30.0 + 2.0 * gap)]
        );
        assert_eq!(widths(35.0), [30.0, 35.0, 35.0]);
    }

    #[test]
    fn child_that_fills_takes_the_rest_of_its_line_up_to_its_greatest_width() {
        let gap = Theme::dark().spacing.s;
        let widths = |width| {
            let field = block(50.0, 10.0).width(Length::Fill);
            let field = field.max_width_from_theme(|_| 90.0);
            let row = Element::wrapping_row(vec![block(100.0, 10.0), field]);
            let row = laid_out(row.spacing(Space::S), Size::new(width, 100.0));
            let rect = row.children()[1].rect();
            (rect.y > 0.0, rect.width)
        };
        assert_eq!(widths(150.0 + gap), (false, 50.0));
        assert_eq!(widths(170.0 + gap), (false, 70.0));
        assert_eq!(widths(300.0), (false, 90.0));
        assert_eq!(widths(149.0 + gap), (true, 90.0));
    }

    #[test]
    fn wrapping_row_measures_the_lines_it_has_at_that_width() {
        let theme = Theme::dark();
        let gap = theme.spacing.s;
        let mut text = RecordingCanvas::new();
        let mut size =
            |width| wrapping_row().measure(Size::new(width, f32::INFINITY), &mut text, &theme);

        assert_eq!(size(f32::INFINITY), Size::new(120.0 + 2.0 * gap, 20.0));
        assert_eq!(size(100.0), Size::new(70.0 + gap, 30.0 + gap));
    }

    #[test]
    fn wrapping_row_stays_in_one_line_at_its_own_width() {
        for step in 1..200_u16 {
            // Like measured texts, no width is a round number.
            let part = f32::from(step) / 7.0;
            let row = || {
                let widths = [part, 31.1 + part, 47.3 - part / 3.0, 0.1 + part];
                let blocks = widths.map(|width| block(width, 10.0));
                Element::wrapping_row(blocks.into()).spacing(Space::S)
            };
            let size = row().measure(
                Size::new(1000.0, 100.0),
                &mut RecordingCanvas::new(),
                &Theme::dark(),
            );

            let row = laid_out(row(), size);

            let tops = row.children().iter().map(|child| child.rect().y);
            assert_eq!(tops.collect::<Vec<_>>(), [0.0; 4], "{step}");
        }
    }

    /// Returns where the content of a page 760 wide begins and ends in a region
    /// of `width`, without a padding.
    fn page_in(width: f32) -> (f32, f32) {
        let page = Element::column(vec![block(10.0, 300.0)])
            .scrollable()
            .content_width(|theme| theme.metrics.content_max_width);
        let page = laid_out(page, Size::new(width, 100.0));
        let view = page.scroll_view().expect("a region");
        assert_eq!(view.width, width, "the wheel works beside the content too");
        (page.rect().x, page.rect().right())
    }

    #[test]
    fn region_content_is_in_the_middle_of_a_wide_region() {
        assert_eq!(page_in(600.0), (0.0, 600.0));
        assert_eq!(page_in(1760.0), (500.0, 1260.0));
    }

    /// Returns a page with a head above 300 of content, at most 200 wide.
    fn headed_page() -> Element<u8> {
        Element::column(vec![block(10.0, 300.0)])
            .padding(Space::Xxl, Space::None)
            .scrollable()
            .content_width(|_| 200.0)
            .under_head(block(10.0, 20.0).on_click(1))
    }

    #[test]
    fn head_and_region_have_the_same_sides_as_a_region_without_a_head_would() {
        let without_head = || {
            Element::column(vec![block(10.0, 300.0)])
                .padding(Space::Xxl, Space::None)
                .scrollable()
                .content_width(|_| 200.0)
        };
        // In the middle, and with no space free.
        for width in [1000.0, 250.0] {
            let size = Size::new(width, 200.0);
            let alone = laid_out(without_head(), size);

            let page = laid_out(headed_page(), size);

            let [head, region] = page.children() else {
                panic!("{page:?}");
            };
            let (head, cards) = (head.rect(), region.children()[0].rect());
            let expected = alone.children()[0].rect();
            assert_eq!((head.y, head.height), (0.0, 56.0), "{width}");
            assert_eq!((head.x, head.width), (expected.x, expected.width));
            assert_eq!((cards.x, cards.width), (expected.x, expected.width));
            let view = Rect::new(0.0, 56.0, width, 144.0);
            assert_eq!(region.scroll_view(), Some(view));
            assert_eq!(region.scroll_limit(), Some(156.0));
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "has a name but does not scroll")]
    fn element_named_before_it_scrolls_panics() {
        let _ = Element::column(vec![block(10.0, 10.0)])
            .scroll_name("Lighting")
            .scrollable();
    }

    #[test]
    fn head_stays_and_is_clicked_while_the_region_below_it_is_scrolled() {
        let mut page = headed_page();
        page.set_scrolls(&[100.0]);
        let page = laid_out(page, Size::new(400.0, 200.0));

        let [head, region] = page.children() else {
            panic!("{page:?}");
        };
        assert_eq!(page.regions().len(), 1);
        assert_eq!(head.rect().y, 0.0);
        assert_eq!(region.rect().y, -44.0);
        // Also where the content of the region would be without the head.
        let point = head.rect().center();
        assert_eq!(page.hit_test(point), Some(head.id()));
    }

    #[test]
    fn page_with_a_head_is_as_high_as_the_head_and_the_content() {
        let measured = headed_page().measure(
            Size::new(400.0, f32::INFINITY),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );

        assert_eq!(measured.height, 356.0);
    }

    /// Returns a desk with a mouse, a keyboard and a headset, each a drawing and a control.
    fn sample_desk() -> Element<u8> {
        let item = |proportion, is_wide| DeskItem {
            proportion,
            least_width: 216.0,
            is_wide,
        };
        let part = |msg| block(10.0, 10.0).on_click(msg);
        Element::desk(vec![
            (item(1.9, false), part(3), part(4)),
            (item(0.3, true), part(1), part(2)),
            (item(0.9, false), part(5), part(6)),
        ])
    }

    #[test]
    fn desk_goes_from_each_drawing_to_what_is_below_it_with_keyboards_first() {
        let desk = laid_out(sample_desk(), Size::new(900.0, 700.0));

        let messages: Vec<_> = numbered(&desk).into_iter().map(|(_, msg)| msg).collect();
        assert_eq!(messages, [1, 2, 3, 4, 5, 6]);
        for device in desk.children().chunks(2) {
            let [drawing, caption] = [0, 1].map(|index| device[index].rect());
            assert!(caption.y >= drawing.bottom(), "{caption:?}");
            assert!(caption.x <= drawing.x, "{caption:?}");
            assert_eq!(caption.height, 56.0);
        }
    }

    #[test]
    fn desk_in_a_region_fills_the_page_and_scrolls_only_below_its_least_height() {
        // Two rows of the lowest drawings with what stands below them.
        let least = 2.0 * (72.0 + 64.0) + 24.0;
        for (height, limit) in [(700.0, 0.0), (least, 0.0), (least - 50.0, 50.0)] {
            let page = Element::column(vec![sample_desk()]).scrollable();

            let page = laid_out(page, Size::new(600.0, height));

            assert_eq!(page.scroll_limit(), Some(limit), "{height}");
            assert_eq!(page.children()[0].rect().height, height.max(least));
        }
    }

    /// Returns the page of a device: a head, a drawing a third as high as wide, two tabs and
    /// options `height` high, each to click.
    fn workbench(height: f32) -> Element<u8> {
        let tabs = Element::row(vec![
            block(50.0, 38.0).on_click(3),
            block(50.0, 38.0).on_click(4),
        ]);
        let options = Element::column(vec![block(10.0, height).on_click(5)]);
        Element::workbench(
            block(10.0, 20.0).on_click(1),
            Some((block(10.0, 10.0).on_click(2), DrawingRoom::from(1.0 / 3.0))),
            Some(tabs),
            options,
        )
    }

    /// Returns the messages of what can be clicked with the numbers, in the order of the
    /// keyboard.
    fn numbered(page: &Element<u8>) -> Vec<(WidgetId, u8)> {
        let ids = page.clickable_ids().into_iter();
        ids.map(|id| (id, *page.message(id).unwrap())).collect()
    }

    #[test]
    fn workbench_is_the_same_tree_beside_and_above_and_ordered_for_the_keyboard() {
        let beside = laid_out(workbench(900.0), Size::new(1192.0, 680.0));
        let above = laid_out(workbench(900.0), Size::new(1192.0, 760.0));

        let drawings = [&beside, &above].map(|page| page.children()[1].rect());
        assert_eq!(drawings[0].width, 652.0);
        assert!(beside.children()[3].rect().x > drawings[0].right());
        assert!(above.children()[3].rect().x < drawings[1].x);
        assert_eq!(numbered(&beside), numbered(&above));
        let messages: Vec<_> = numbered(&above).into_iter().map(|(_, msg)| msg).collect();
        assert_eq!(messages, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn workbench_puts_its_parts_where_they_are_arranged_and_scrolls_the_options_alone() {
        let theme = Theme::dark();
        let room = Size::new(792.0, 520.0);
        let mut page = workbench(900.0);
        page.set_scrolls(&[100.0]);
        // Not at the corner of the window: a bar stands beside it.
        page.layout(
            Rect::new(88.0, 0.0, room.width, room.height),
            &mut RecordingCanvas::new(),
            &theme,
        );

        let expected = arrange(room, Some((1.0 / 3.0).into()), true, &theme);
        let moved = |rect: Rect| Rect {
            x: rect.x + 88.0,
            ..rect
        };
        let [head, drawing, tabs, options] = page.children() else {
            panic!("{page:?}");
        };
        assert_eq!(head.rect(), moved(expected.head));
        assert_eq!(drawing.rect(), moved(expected.drawing));
        assert_eq!(tabs.rect(), moved(expected.tabs));
        assert_eq!(options.scroll_view(), Some(moved(expected.options)));
        assert_eq!(page.regions().len(), 1);
        // 20 above the content, 16 below it and 24 beside it.
        let content = options.children()[0].rect();
        assert_eq!(content.y, expected.options.y + 20.0 - 100.0);
        assert_eq!((content.x, content.width), (88.0 + 24.0, 792.0 - 48.0));
        let limit = 20.0 + 900.0 + 16.0 - expected.options.height;
        assert_eq!(options.scroll_limit(), Some(limit));
        // The part of the options that is scrolled away does not take the clicks on the tabs.
        let on_tab = tabs.children()[0].rect().center();
        assert_eq!(page.message(page.hit_test(on_tab).unwrap()), Some(&3));
    }

    #[test]
    fn workbench_panel_reaches_the_lower_edge_with_little_content_too() {
        let theme = Theme::dark();
        for size in [Size::new(1192.0, 680.0), Size::new(792.0, 520.0)] {
            let page = laid_out(workbench(30.0), size);
            let mut canvas = RecordingCanvas::new();

            page.paint(&mut canvas, &theme, &Interaction::default());

            let panel = arrange(size, Some((1.0 / 3.0).into()), true, &theme).options;
            let expected = DrawCall::FillRect {
                rect: panel,
                radius: 0.0,
                fill: Fill::Solid(theme.colors.surface),
            };
            assert!(canvas.calls().contains(&expected), "{panel:?}");
            assert_eq!(panel.bottom(), size.height);
            let [bar] = page.scroll_bars(Rect::default())[..] else {
                panic!("one region");
            };
            assert!(bar.is_at_edge && bar.is_on_surface && !bar.is_needed());
            assert_eq!(bar.view.right(), panel.right());
        }
    }

    #[test]
    fn workbench_without_a_drawing_or_tabs_keeps_the_numbers_of_the_rest() {
        let size = Size::new(912.0, 860.0);
        let page = |has_both: bool| {
            let part = |msg| block(10.0, 10.0).on_click(msg);
            let options = Element::column(vec![part(4)]);
            let drawing = has_both.then(|| (part(2), 0.3.into()));
            let page = Element::workbench(part(1), drawing, has_both.then(|| part(3)), options);
            laid_out(page, size)
        };

        let bare = page(false);

        let all = numbered(&page(true));
        assert_eq!(numbered(&bare), [all[0], all[3]]);
        assert_eq!(bare.children()[1].rect().size(), Size::ZERO);
        let panel = bare.children()[3].scroll_view();
        assert_eq!(panel, Some(Rect::new(52.0, 56.0, 808.0, 804.0)));
    }

    #[test]
    fn workbench_fills_its_place() {
        let room = Size::new(792.0, 520.0);

        let size = workbench(900.0).measure(room, &mut RecordingCanvas::new(), &Theme::dark());

        assert_eq!(size, room);
    }

    #[test]
    fn workbench_keeps_the_name_of_its_options() {
        let options = Element::column(vec![block(10.0, 10.0)])
            .scrollable()
            .scroll_name("Lighting");
        let page = Element::workbench(block(1.0, 1.0), None, None, options);

        assert_eq!(page.scroll_names(), [Some(hash_of(&"Lighting"))]);
    }

    #[test]
    fn row_measure_adds_widths_spacing_and_padding() {
        let row = Element::row(vec![block(10.0, 5.0), block(20.0, 8.0)])
            .spacing(Space::Xs)
            .padding(Space::S, Space::Xs);

        let size = row.measure(
            Size::new(500.0, 500.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );

        assert_eq!(size, Size::new(50.0, 16.0));
    }

    #[test]
    fn column_layout_stacks_children_and_stretches_them() {
        let column = Element::column(vec![block(10.0, 5.0), block(20.0, 8.0)]).spacing(Space::Xs);

        let root = laid_out(column, Size::new(100.0, 100.0));

        assert_eq!(root.children()[0].rect(), Rect::new(0.0, 0.0, 100.0, 5.0));
        assert_eq!(root.children()[1].rect(), Rect::new(0.0, 9.0, 100.0, 8.0));
    }

    #[test]
    fn column_layout_keeps_child_within_its_largest_width() {
        let page =
            || block(10.0, 5.0).max_width_from_theme(|theme| theme.metrics.content_max_width);
        let max = Theme::dark().metrics.content_max_width;

        let wide = laid_out(Element::column(vec![page()]), Size::new(2000.0, 100.0));
        let narrow = laid_out(Element::column(vec![page()]), Size::new(500.0, 100.0));

        assert_eq!(wide.children()[0].rect(), Rect::new(0.0, 0.0, max, 5.0));
        assert_eq!(narrow.children()[0].rect().width, 500.0);
    }

    #[test]
    fn row_layout_shares_leftover_between_fill_children() {
        let row = Element::row(vec![
            block(10.0, 10.0).width(Length::Fill),
            block(20.0, 10.0),
            block(10.0, 10.0).width(Length::Fill),
        ]);

        let root = laid_out(row, Size::new(100.0, 10.0));

        let widths: Vec<f32> = root.children().iter().map(|c| c.rect().width).collect();
        assert_eq!(widths, vec![40.0, 20.0, 40.0]);
        assert_eq!(root.children()[2].rect().x, 60.0);
    }

    #[test]
    fn row_layout_centers_children_vertically() {
        let row = Element::row(vec![block(10.0, 4.0)]);

        let root = laid_out(row, Size::new(50.0, 10.0));

        assert_eq!(root.children()[0].rect(), Rect::new(0.0, 3.0, 10.0, 4.0));
    }

    #[test]
    fn fixed_length_overrides_natural_size() {
        let leaf = block(10.0, 10.0)
            .width(Length::Fixed(30.0))
            .height(Length::Fixed(5.0));

        let size = leaf.measure(
            Size::new(100.0, 100.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );

        assert_eq!(size, Size::new(30.0, 5.0));
    }

    #[test]
    fn hit_test_returns_innermost_clickable_element() {
        let row = Element::row(vec![block(10.0, 10.0).on_click(1), block(10.0, 10.0)]).on_click(9);
        let root = laid_out(row, Size::new(20.0, 10.0));

        let on_first = root.hit_test(Point::new(5.0, 5.0));
        let on_second = root.hit_test(Point::new(15.0, 5.0));
        let outside = root.hit_test(Point::new(25.0, 5.0));

        assert_eq!(on_first.and_then(|id| root.message(id)), Some(&1));
        assert_eq!(on_second.and_then(|id| root.message(id)), Some(&9));
        assert_eq!(outside, None);
    }

    #[test]
    fn clickable_ids_are_in_tree_order() {
        let column = Element::column(vec![
            block(1.0, 1.0).on_click(1),
            Element::row(vec![block(1.0, 1.0).on_click(2)]),
            block(1.0, 1.0).on_click(3),
        ]);
        let root = laid_out(column, Size::new(10.0, 10.0));

        let messages: Vec<u8> = root
            .clickable_ids()
            .into_iter()
            .filter_map(|id| root.message(id).copied())
            .collect();

        assert_eq!(messages, vec![1, 2, 3]);
    }

    #[test]
    fn paint_passes_hover_state_to_hovered_element() {
        let theme = Theme::dark();
        let row = Element::row(vec![block(10.0, 10.0).on_click(1), block(10.0, 10.0)]);
        let root = laid_out(row, Size::new(20.0, 10.0));
        let interaction = Interaction {
            hovered: root.hit_test(Point::new(1.0, 1.0)),
            ..Interaction::default()
        };
        let mut canvas = RecordingCanvas::new();

        root.paint(&mut canvas, &theme, &interaction);

        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.accent, theme.colors.surface]
        );
    }

    /// A 20 high block above a region of two 40 high buttons (1 and 2) in a
    /// window 100 x 60, scrolled up by `offset`.
    fn scrolled_below_a_block(offset: f32) -> Element<u8> {
        let region = Element::column(vec![
            block(10.0, 40.0).on_click(1),
            block(10.0, 40.0).on_click(2),
        ])
        .height(Length::Fill)
        .scrollable();
        let mut root = Element::column(vec![block(10.0, 20.0), region]);
        root.set_scrolls(&[offset]);
        laid_out(root, Size::new(100.0, 60.0))
    }

    #[test]
    fn hit_test_ignores_what_is_scrolled_out_of_its_region() {
        let root = scrolled_below_a_block(30.0);

        let above = root.hit_test(Point::new(5.0, 15.0));
        let inside = root.hit_test(Point::new(5.0, 25.0));

        // Button 1 reaches from -10 to 30; the region starts at 20.
        assert_eq!(above, None);
        assert_eq!(inside.and_then(|id| root.message(id)), Some(&1));
    }

    #[test]
    fn paint_clips_a_region_to_its_visible_part() {
        let root = scrolled_below_a_block(30.0);
        let mut canvas = RecordingCanvas::new();

        root.paint(&mut canvas, &Theme::dark(), &Interaction::default());

        let view = Rect::new(0.0, 20.0, 100.0, 40.0);
        assert!(matches!(
            canvas.calls(),
            [
                DrawCall::FillRect { .. },
                DrawCall::PushClip { rect },
                DrawCall::FillRect { .. },
                DrawCall::FillRect { .. },
                DrawCall::PopClip,
            ] if *rect == view
        ));
    }

    #[test]
    fn region_of_a_fixed_height_scrolls_to_the_end_of_its_content() {
        let region = Element::column(vec![block(10.0, 90.0)])
            .height(Length::Fixed(30.0))
            .scrollable();

        let root = laid_out(Element::column(vec![region]), Size::new(100.0, 50.0));

        assert_eq!(root.children()[0].scroll_limit(), Some(60.0));
    }

    #[test]
    fn set_scrolls_gives_each_region_its_own_offset() {
        let region = || Element::column(vec![block(10.0, 90.0)]).scrollable();
        let mut row = Element::row(vec![region(), region()]).align(Align::Stretch);
        row.set_scrolls(&[10.0, 25.0]);

        let root = laid_out(row, Size::new(100.0, 50.0));

        let tops: Vec<f32> = root.regions().iter().map(|r| r.rect().y).collect();
        assert_eq!(tops, vec![-10.0, -25.0]);
    }

    #[test]
    fn spacer_pushes_following_children_to_the_end() {
        let row = Element::row(vec![
            block(10.0, 10.0),
            Element::spacer(),
            block(10.0, 10.0),
        ]);

        let root = laid_out(row, Size::new(100.0, 10.0));

        assert_eq!(root.children()[2].rect().x, 90.0);
    }

    /// Returns where a popup of 60 x 20 is beside an owner of 10 x 10 at (`x`, `y`), in a
    /// window of 200 x 100.
    fn popup_beside_at(x: f32, y: f32) -> Rect {
        let owner = block(10.0, 10.0).on_click(1).popup(block(60.0, 20.0));
        let row = Element::row(vec![
            Element::spacer().width(Length::Fixed(x)),
            owner.popup_beside(),
        ])
        .align(Align::Start);
        let root = Element::column(vec![Element::spacer().height(Length::Fixed(y)), row]);
        let root = laid_out(root, Size::new(200.0, 100.0));
        root.open_popup().expect("an open popup").rect()
    }

    #[test]
    fn popup_beside_its_owner_has_its_top_in_line() {
        for y in [0.0, 2.0, 60.0] {
            assert_eq!(popup_beside_at(50.0, y), Rect::new(64.0, y, 60.0, 20.0));
        }
    }

    #[test]
    fn popup_beside_its_owner_stays_inside_the_window() {
        let gap = Theme::dark().spacing.s;

        let low = popup_beside_at(50.0, 90.0);
        assert_eq!((low.x, low.bottom()), (64.0, 100.0 - gap));
        assert_eq!(popup_beside_at(180.0, 60.0).right(), 200.0 - gap);
        // Of an owner that is scrolled out at the top in part.
        assert_eq!(popup_beside_at(50.0, -5.0).y, gap);
    }

    #[test]
    fn popup_for_the_mouse_can_be_beside_its_owner_too() {
        let owner = block(10.0, 10.0).on_click(1).key("owner");
        let owner = owner.popup_on_hover(|| block(60.0, 20.0), true);

        let root = laid_out(
            Element::row(vec![owner.popup_beside()]).align(Align::Start),
            Size::new(200.0, 100.0),
        );

        let popup = root.open_popup().expect("an open popup");
        assert_eq!(popup.rect(), Rect::new(14.0, 0.0, 60.0, 20.0));
    }

    /// A leaf 20 wide and `roomy` high, 12 while it is tight.
    struct Dense {
        roomy: f32,
        is_tight: bool,
    }

    impl Draw for Dense {
        fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, _theme: &Theme) -> Size {
            Size::new(20.0, if self.is_tight { 12.0 } else { self.roomy })
        }

        fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}

        fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
            Telling::nothing()
        }

        fn show_tight(&mut self, is_tight: bool) {
            self.is_tight = is_tight;
        }
    }

    fn dense() -> Element<u8> {
        dense_of(20.0)
    }

    fn dense_of(roomy: f32) -> Element<u8> {
        Element::leaf(Dense {
            roomy,
            is_tight: false,
        })
    }

    /// Three leaves, each in a stack of its own, in a region above a leaf that stays: 164
    /// high, and 84 when tight.
    fn dense_bar() -> Element<u8> {
        let item = |key: u8| {
            let item = Element::column(vec![dense()]).padding(Space::None, Space::S);
            item.when_tight(|_| 0.0, |_| Size::new(0.0, 3.0))
                .key(key)
                .on_click(key)
        };
        let list = Element::column((0..3).map(item).collect())
            .spacing(Space::Xs)
            .when_tight(|_| 2.0, |_| Size::ZERO)
            .height(Length::Fill)
            .scrollable();
        Element::column(vec![list, dense()])
            .spacing(Space::Xs)
            .padding(Space::None, Space::M)
            .when_tight(|_| 2.0, |_| Size::new(1.0, 6.0))
            .tightens()
    }

    /// Returns the top and the height of each leaf in a [`dense_bar`].
    fn dense_places(bar: &Element<u8>) -> Vec<(f32, f32)> {
        let [list, foot] = bar.children() else {
            panic!("a list and a foot");
        };
        let items = list.children().iter().map(|item| &item.children()[0]);
        let leaves = items.chain([foot]).map(Element::rect);
        leaves.map(|rect| (rect.y, rect.height)).collect()
    }

    const ROOMY: [(f32, f32); 4] = [(20.0, 20.0), (60.0, 20.0), (100.0, 20.0), (132.0, 20.0)];

    #[test]
    fn element_is_roomy_at_exactly_its_height_and_tight_below() {
        let mut bar = dense_bar();
        let mut places = |height| {
            let rect = Rect::new(0.0, 0.0, 50.0, height);
            bar.layout(rect, &mut RecordingCanvas::new(), &Theme::dark());
            dense_places(&bar)
        };

        assert_eq!(places(164.0), ROOMY);
        let tight = [(9.0, 12.0), (29.0, 12.0), (49.0, 12.0), (145.0, 12.0)];
        assert_eq!(places(163.0), tight);
        assert_eq!(places(163.0), tight, "nothing changed");
        assert_eq!(places(164.0), ROOMY);
        // Lower than the tight one: the list scrolls and the foot stays.
        assert_eq!(places(80.0)[3], (62.0, 12.0));
        assert_eq!(bar.regions()[0].scroll_limit(), Some(4.0));
        assert_eq!(bar.children()[0].rect().x, 1.0, "the padding at the side");
    }

    #[test]
    fn element_that_is_as_high_as_it_needs_gets_roomy_again() {
        // Its row gives it what it measures, which must not be the height of a tight one.
        let mut row = Element::row(vec![dense_bar()]);
        let mut first = |height| {
            let rect = Rect::new(0.0, 0.0, 50.0, height);
            row.layout(rect, &mut RecordingCanvas::new(), &Theme::dark());
            dense_places(&row.children()[0])[0].1
        };

        assert_eq!([164.0, 163.0, 164.0].map(&mut first), [20.0, 12.0, 20.0]);
    }

    #[test]
    fn rounding_of_fractional_heights_does_not_tighten_an_element() {
        let lines = || {
            let lines = (0..7).map(|_| dense_of(15.96)).collect();
            Element::column(lines).spacing(Space::Xs).tightens()
        };
        let room = Size::new(50.0, f32::INFINITY);
        let needed = lines()
            .measure(room, &mut RecordingCanvas::new(), &Theme::dark())
            .height;
        let first = |height| {
            let lines = laid_out(lines(), Size::new(50.0, height));
            lines.children()[0].rect().height
        };

        // A place made of the same parts in another order can be this much lower.
        assert!((first(needed.next_down()) - 15.96).abs() < 0.001);
        assert!((first(needed - 0.1) - 12.0).abs() < 0.001);
    }

    #[test]
    fn element_that_is_a_region_itself_tightens_before_it_scrolls() {
        let list = || Element::column(vec![dense(), dense()]).scrollable();
        let limit = |height| {
            let list = laid_out(list().tightens(), Size::new(50.0, height));
            (list.children()[0].rect().height, list.scroll_limit())
        };

        assert_eq!(limit(40.0), (20.0, Some(0.0)));
        assert_eq!(limit(39.0), (12.0, Some(0.0)));
        assert_eq!(limit(20.0), (12.0, Some(4.0)));
    }

    #[test]
    fn places_kept_for_something_else_are_tight_too() {
        let gone = dense().only_place();
        let room = block(1.0, 1.0).room_for(vec![dense()]);
        let bar = Element::column(vec![gone, room]).tightens();

        let bar = laid_out(bar, Size::new(50.0, 39.0));

        let heights = bar.children().iter().map(|child| child.rect().height);
        assert_eq!(heights.collect::<Vec<_>>(), [12.0, 12.0]);
    }

    #[test]
    fn density_changes_no_number_and_no_key() {
        let ids = |height| {
            let bar = laid_out(dense_bar(), Size::new(50.0, height));
            let ids = bar.clickable_ids();
            let keys: Vec<_> = ids.iter().map(|&id| bar.identity(id)).collect();
            (ids, keys, bar.regions().len())
        };

        assert_eq!(ids(164.0), ids(163.0));
    }

    #[test]
    fn stack_outside_a_tightening_element_stays_roomy() {
        let other = Element::column(vec![dense(), dense()]).spacing(Space::Xs);
        let other = other.when_tight(|_| 0.0, |_| Size::ZERO);
        let row = Element::row(vec![dense_bar(), other]).align(Align::Stretch);

        let row = laid_out(row, Size::new(50.0, 100.0));

        assert_eq!(dense_places(&row.children()[0])[0].1, 12.0);
        assert_eq!(row.children()[1].children()[1].rect().y, 24.0);
    }
}
