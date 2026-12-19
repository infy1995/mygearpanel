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
//! [`Align`]. Layout also numbers the elements in tree order; the number
//! ([`WidgetId`]) identifies an element for hover, press and keyboard focus
//! until the next rebuild, which gives the same number to the same element
//! as long as the tree keeps its shape.
//!
//! Widgets (`crate::widget`) are small builders that produce elements; the
//! app only composes widgets.

use std::rc::Rc;

use crate::canvas::{Canvas, TextMeasure};
use crate::geometry::{Point, Rect, Size};
use crate::theme::{Space, Theme};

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

/// What the user is doing with an element right now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct State {
    /// The mouse is over the element.
    pub hovered: bool,
    /// The mouse button went down on the element and is still down.
    pub pressed: bool,
    /// While the element is being dragged: where the mouse is along its
    /// track, from 0.0 (start) to 1.0 (end). The message for it is only
    /// sent on release; until then this is the value to show.
    pub drag: Option<f32>,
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
                .map(|(_, fraction)| fraction),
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

    /// Returns the part of `rect` along which the mouse picks a value, for
    /// adjustable elements (see [`Element::on_adjust`]).
    fn track(&self, rect: Rect, theme: &Theme) -> Rect {
        let _ = theme;
        rect
    }
}

/// A node of the UI tree; see the module docs.
pub struct Element<Msg> {
    content: Content<Msg>,
    width: Length,
    height: Length,
    on_click: Option<Msg>,
    on_adjust: Option<Rc<dyn Fn(Adjust) -> Option<Msg>>>,
    id: WidgetId,
    rect: Rect,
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

    /// Creates an empty element that fills the space left in its stack,
    /// pushing the elements after it to the end.
    #[must_use]
    pub fn spacer() -> Self {
        Self::leaf(Empty).width(Length::Fill).height(Length::Fill)
    }

    /// Returns the element with width `width`.
    #[must_use]
    pub fn width(mut self, width: Length) -> Self {
        self.width = width;
        self
    }

    /// Returns the element with height `height`.
    #[must_use]
    pub fn height(mut self, height: Length) -> Self {
        self.height = height;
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

    /// Returns the rectangle given by the last [`Element::layout`].
    #[must_use]
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Returns the children of a stack (none for a leaf).
    #[must_use]
    pub fn children(&self) -> &[Self] {
        match &self.content {
            Content::Leaf(_) => &[],
            Content::Stack(stack) => &stack.children,
        }
    }

    /// Returns the natural size of the element within `available`.
    pub fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let limit = Size::new(
            fixed_or(self.width, available.width),
            fixed_or(self.height, available.height),
        );
        let content = match &self.content {
            Content::Leaf(draw) => draw.measure(limit, text, theme),
            Content::Stack(stack) => stack.measure(limit, text, theme),
        };
        Size::new(
            fixed_or(self.width, content.width),
            fixed_or(self.height, content.height),
        )
    }

    /// Places the element and all its children inside `rect` and numbers
    /// them (see the module docs).
    pub fn layout(&mut self, rect: Rect, text: &mut dyn TextMeasure, theme: &Theme) {
        let mut next_id = 0;
        self.layout_with_ids(rect, text, theme, &mut next_id);
    }

    /// Paints the element and its children.
    pub fn paint(&self, canvas: &mut dyn Canvas, theme: &Theme, interaction: &Interaction) {
        let state = interaction.state_of(self.id);
        match &self.content {
            Content::Leaf(draw) => draw.paint(self.rect, canvas, theme, state),
            Content::Stack(stack) => {
                if let Some(background) = &stack.background {
                    background.paint(self.rect, canvas, theme, state);
                }
                for child in &stack.children {
                    child.paint(canvas, theme, interaction);
                }
            }
        }
    }

    /// Returns the innermost clickable element at `point`.
    #[must_use]
    pub fn hit_test(&self, point: Point) -> Option<WidgetId> {
        if !self.rect.contains(point) {
            return None;
        }
        self.children()
            .iter()
            .rev()
            .find_map(|child| child.hit_test(point))
            .or_else(|| (self.on_click.is_some() || self.on_adjust.is_some()).then_some(self.id))
    }

    /// Returns the element numbered `id`.
    #[must_use]
    pub fn find(&self, id: WidgetId) -> Option<&Self> {
        if self.id == id {
            return Some(self);
        }
        self.children().iter().find_map(|child| child.find(id))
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

    /// Returns where `x` lies along the track of adjustable element `id`,
    /// from 0.0 (start) to 1.0 (end); `None` if it is not adjustable.
    #[must_use]
    pub fn track_fraction(&self, id: WidgetId, x: f32, theme: &Theme) -> Option<f32> {
        let element = self.find(id)?;
        element.on_adjust.as_ref()?;
        let Content::Leaf(draw) = &element.content else {
            return None;
        };
        let track = draw.track(element.rect, theme);
        if track.width <= 0.0 {
            return Some(0.0);
        }
        Some(((x - track.x) / track.width).clamp(0.0, 1.0))
    }

    /// Returns the numbers of all clickable and adjustable elements, in
    /// tree order (the order of keyboard focus).
    #[must_use]
    pub fn clickable_ids(&self) -> Vec<WidgetId> {
        let mut ids = Vec::new();
        self.collect_clickable(&mut ids);
        ids
    }

    fn new(content: Content<Msg>) -> Self {
        Self {
            content,
            width: Length::Hug,
            height: Length::Hug,
            on_click: None,
            on_adjust: None,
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
            background: None,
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
        self.rect = rect;
        if let Content::Stack(stack) = &mut self.content {
            stack.layout(rect, text, theme, next_id);
        }
    }

    fn collect_clickable(&self, ids: &mut Vec<WidgetId>) {
        if self.on_click.is_some() || self.on_adjust.is_some() {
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
    background: Option<Box<dyn Draw>>,
    children: Vec<Element<Msg>>,
}

impl<Msg> Stack<Msg> {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let padding = self.padding_size(theme);
        let inner = Size::new(
            (available.width - 2.0 * padding.width).max(0.0),
            (available.height - 2.0 * padding.height).max(0.0),
        );
        let mut main = self.total_spacing(theme);
        let mut cross: f32 = 0.0;
        for child in &self.children {
            let size = child.measure(inner, text, theme);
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
        let (inner_main, inner_cross) = self.split(inner.size());
        let sizes: Vec<Size> = self
            .children
            .iter()
            .map(|child| child.measure(inner.size(), text, theme))
            .collect();

        let fill_count = self
            .children
            .iter()
            .filter(|child| self.main_length(child) == Length::Fill)
            .count();
        let used: f32 = self
            .children
            .iter()
            .zip(&sizes)
            .filter(|(child, _)| self.main_length(child) != Length::Fill)
            .map(|(_, size)| self.split(*size).0)
            .sum();
        let fill_share = if fill_count == 0 {
            0.0
        } else {
            let count = f32::from(u16::try_from(fill_count).unwrap_or(u16::MAX));
            ((inner_main - used - self.total_spacing(theme)) / count).max(0.0)
        };

        let (start_main, start_cross) = self.split(Size::new(inner.x, inner.y));
        let mut position = start_main;
        let axis = self.axis;
        let align = self.align;
        let spacing = theme.spacing.get(self.spacing);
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
            child.layout_with_ids(
                Rect::from_origin_size(Point::new(x, y), child_size),
                text,
                theme,
                next_id,
            );
            position += main + spacing;
        }
    }

    fn padding_size(&self, theme: &Theme) -> Size {
        Size::new(
            theme.spacing.get(self.padding.0),
            theme.spacing.get(self.padding.1),
        )
    }

    fn total_spacing(&self, theme: &Theme) -> f32 {
        let gaps = self.children.len().saturating_sub(1);
        theme.spacing.get(self.spacing) * f32::from(u16::try_from(gaps).unwrap_or(u16::MAX))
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

/// An invisible leaf, used by [`Element::spacer`].
struct Empty;

impl Draw for Empty {
    fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}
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
    use crate::canvas::{Fill, RecordingCanvas};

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
}
