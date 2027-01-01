//! A menu: a button that opens a list of actions, or a question in its place.

use std::hash::Hash;

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling, Tone};
use crate::theme::{Space, TextRole, Theme};
use crate::widget::face::touched_fill;
use crate::widget::{Button, Surface, SurfaceTone};

/// Height of the text of an item, whatever the font says, so all items are equally high.
const LINE_HEIGHT: f32 = 20.0;

/// A [`Button`] with a menu that lies above the page while it is open.
///
/// The app keeps whether it is open: `toggle` asks for the other state, and is also sent
/// when the user presses the mouse elsewhere, scrolls, or presses Escape or Tab. The message
/// of an item does not close the menu by itself, so the model closes it where it should be.
/// It also closes it when what the menu is about goes away.
///
/// The focus finds an item again by its label, so no two items may have the same one, and an
/// item that is about something else than before needs another one.
///
/// The key of the button is "menu". Give the element another [key](Element::key) where two
/// menus stand side by side.
#[derive(Debug)]
pub struct Menu<Msg> {
    button: Button<Msg>,
    is_open: bool,
    is_enabled: bool,
    toggle: Msg,
    entries: Vec<Entry<Msg>>,
    question: Option<Element<Msg>>,
}

/// What stands below another in the list of a [`Menu`].
#[derive(Debug)]
enum Entry<Msg> {
    Item(MenuItem<Msg>),
    Line,
}

impl<Msg> Menu<Msg> {
    /// Creates a menu on `button`, which sends `toggle` in place of a message of its own.
    pub const fn new(button: Button<Msg>, is_open: bool, toggle: Msg) -> Self {
        Self {
            button,
            is_open,
            is_enabled: true,
            toggle,
            entries: Vec::new(),
            question: None,
        }
    }

    /// Returns the menu on a button that can be clicked or not. Without that it is closed,
    /// whatever the app says: nobody could close it.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.is_enabled = enabled;
        self
    }

    /// Returns the menu with `item` below what it has.
    ///
    /// # Panics
    ///
    /// In a debug build, if an item has the same label already.
    #[must_use]
    pub fn item(mut self, item: MenuItem<Msg>) -> Self {
        let label = &item.face.label;
        let is_same =
            |entry: &Entry<Msg>| matches!(entry, Entry::Item(other) if other.face.label == *label);
        debug_assert!(
            !self.entries.iter().any(is_same),
            "a menu has two items named {label}"
        );
        self.entries.push(Entry::Item(item));
        self
    }

    /// Returns the menu with a line below what it has, between groups of items.
    #[must_use]
    pub fn line(mut self) -> Self {
        self.entries.push(Entry::Line);
        self
    }
}

impl<Msg: 'static> Menu<Msg> {
    /// Returns the menu asking a question in place of its items: `texts`, and below them at
    /// the right the button `keep`, which changes nothing, and `act`, which does it.
    ///
    /// The keyboard begins at `keep`. `subject` is what the question is about, such as the
    /// profile to delete. A click or a double click that began on an item or on the answer to
    /// another question answers nothing, whatever the labels are.
    #[must_use]
    pub fn question(
        mut self,
        subject: impl Hash,
        texts: impl Into<Element<Msg>>,
        keep: Button<Msg>,
        act: Button<Msg>,
    ) -> Self {
        // The label counts too: the same subject may be asked about something else.
        let answer = |role: &str, button: Button<Msg>| {
            let key = (role, button.label().to_owned());
            Element::from(button).key(key).once_per_press()
        };
        let answers = Element::row(vec![
            Element::spacer().width(Length::Fill),
            answer("keep", keep).first_focus(),
            answer("act", act),
        ]);
        let parts = vec![texts.into(), answers.spacing(Space::S)];
        let question = Element::column(parts)
            .spacing(Space::M)
            .announced(Tone::Asked, None);
        // Without this key an answer would be the same control as an item with its label.
        self.question = Some(question.key(("question", subject)));
        self
    }
}

impl<Msg: 'static> From<Menu<Msg>> for Element<Msg> {
    fn from(menu: Menu<Msg>) -> Self {
        let button = menu.button.message(menu.is_enabled.then_some(menu.toggle));
        let element = Self::from(button).key("menu").once_per_press();
        if !(menu.is_open && menu.is_enabled) {
            return element;
        }
        let background = Surface::new(SurfaceTone::Popup);
        if let Some(question) = menu.question {
            let panel = Self::column(vec![question])
                .padding(Space::L, Space::L)
                .width_from_theme(|theme| theme.metrics.popup_max_width);
            return element.popup(panel.background(background)).popup_asks();
        }
        let entries = menu.entries.into_iter().map(Self::from).collect();
        let panel = Self::column(entries).padding(Space::Xs, Space::Xs);
        element
            .popup(panel.background(background))
            .popup_takes_input()
    }
}

impl<Msg> From<Entry<Msg>> for Element<Msg> {
    fn from(entry: Entry<Msg>) -> Self {
        match entry {
            Entry::Item(item) => item.into(),
            Entry::Line => Self::leaf(MenuLine),
        }
    }
}

/// An action in a [`Menu`].
#[derive(Debug, Clone)]
pub struct MenuItem<Msg> {
    face: MenuItemFace,
    msg: Msg,
}

impl<Msg> MenuItem<Msg> {
    /// Creates an item that sends `msg` when clicked.
    pub fn new(label: impl Into<String>, msg: Msg) -> Self {
        Self {
            face: MenuItemFace {
                label: label.into(),
                note: None,
                is_selected: false,
                is_enabled: true,
            },
            msg,
        }
    }

    /// Returns the item with a short `note` at its right end, such as why it is off.
    #[must_use]
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.face.note = Some(note.into());
        self
    }

    /// Returns the item shown as the one in force or not. The keyboard begins there.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.face.is_selected = selected;
        self
    }

    /// Returns the item that can be clicked or not. One that can do nothing now stays in the
    /// menu, so that the others keep their places.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.face.is_enabled = enabled;
        self
    }
}

impl<Msg> From<MenuItem<Msg>> for Element<Msg> {
    fn from(item: MenuItem<Msg>) -> Self {
        let MenuItemFace {
            is_selected,
            is_enabled,
            ..
        } = item.face;
        let key = item.face.label.clone();
        let element = Self::leaf(item.face).key(key).once_per_press();
        let element = if is_selected {
            element.first_focus()
        } else {
            element
        };
        if is_enabled {
            element.on_click(item.msg)
        } else {
            element
        }
    }
}

/// What an item paints.
#[derive(Debug, Clone)]
struct MenuItemFace {
    label: String,
    note: Option<String>,
    is_selected: bool,
    is_enabled: bool,
}

impl MenuItemFace {
    fn label_style(&self, theme: &Theme) -> TextStyle {
        let style = theme.text_style(if self.is_selected {
            TextRole::ControlSelected
        } else {
            TextRole::Control
        });
        let color = if self.is_enabled {
            style.color
        } else {
            theme.colors.text_muted
        };
        TextStyle { color, ..style }
    }

    /// Returns how wide the note is on one line; `None` without one.
    fn note_width(&self, text: &mut dyn TextMeasure, theme: &Theme) -> Option<f32> {
        let style = theme.text_style(TextRole::Caption);
        let note = self.note.as_ref()?;
        Some(text.measure_text(note, &style, f32::INFINITY).width)
    }
}

impl Draw for MenuItemFace {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let style = self.label_style(theme);
        let label = text.measure_text(&self.label, &style, f32::INFINITY).width;
        let note = self.note_width(text, theme);
        let note = note.map_or(0.0, |width| theme.spacing.xl + width);
        let width = label + note + 2.0 * theme.spacing.m;
        let height = LINE_HEIGHT + 2.0 * theme.spacing.s;
        Size::new(width.min(available.width), height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        if let Some(color) = touched_fill(state, theme) {
            canvas.fill_rect(rect, theme.radii.small, Fill::Solid(color));
        }
        let mut line = rect.inset(theme.spacing.m, theme.spacing.s);
        if let Some(note) = &self.note {
            let width = self.note_width(canvas, theme).unwrap_or_default();
            let width = width.min(line.width);
            let place = Rect::new(line.right() - width, line.y, width, line.height);
            let style = theme.text_style(TextRole::Caption).aligned(TextAlign::End);
            canvas.text_trimmed(note, place, &style);
            // The label gives way, not the note, which is the shorter one.
            line.width = (line.width - width - theme.spacing.xl).max(0.0);
        }
        canvas.text_trimmed(&self.label, line, &self.label_style(theme));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            name: self.label.clone(),
            value: self.note.clone().unwrap_or_default(),
            is_on: self.is_selected.then_some(true),
            enabled: self.is_enabled,
            ..Telling::new(Kind::MenuItem)
        }
    }

    /// Paints the ring inside the edge: outside it would cover the items above and below and
    /// the outline of the menu.
    fn paint_focus(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let width = theme.metrics.focus_width;
        canvas.stroke_rect(
            rect.inset(width / 2.0, width / 2.0),
            theme.radii.small,
            Stroke::solid(theme.colors.focus, width),
        );
    }
}

/// A line between two groups of items.
#[derive(Debug, Clone, Copy)]
struct MenuLine;

impl Draw for MenuLine {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(0.0, theme.metrics.border_width + 2.0 * theme.spacing.xs)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let line = rect.inset(0.0, theme.spacing.xs);
        canvas.fill_rect(line, 0.0, Fill::Solid(theme.colors.line));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, FontWeight, RecordingCanvas};
    use crate::element::Interaction;
    use crate::geometry::Point;
    use crate::theme::Glyph;
    use crate::widget::Label;
    use crate::widget::test_support::{
        Look, Touch, assert_looks, look, measure, message_at, render,
    };

    const WINDOW: Size = Size::new(600.0, 400.0);

    fn menu(is_open: bool) -> Menu<u8> {
        Menu::new(Button::square(Glyph::MORE), is_open, 9)
    }

    /// Returns the page with `menu` on it, and what its popup paints.
    fn shown(menu: Menu<u8>) -> (Element<u8>, RecordingCanvas) {
        let page = Element::column(vec![Element::row(vec![menu.into()])]);
        let (page, _) = render(page, WINDOW, None);
        let mut canvas = RecordingCanvas::new();
        page.paint_popup(&mut canvas, &Theme::dark(), &Interaction::default());
        (page, canvas)
    }

    fn width_of(menu: Menu<u8>) -> f32 {
        shown(menu).0.open_popup().expect("open").rect().width
    }

    /// Returns the texts with their places.
    fn texts(canvas: &RecordingCanvas) -> Vec<(&str, Rect)> {
        let calls = canvas.calls().iter();
        let texts = calls.filter_map(|call| match call {
            DrawCall::Text {
                text,
                rect,
                trimmed,
                ..
            } => {
                assert!(trimmed, "{text} stays on one line");
                Some((text.as_str(), *rect))
            }
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn menu_shows_its_items_only_while_it_is_open_and_its_button_is_on() {
        let with_item = |is_open| menu(is_open).item(MenuItem::new("Add", 1));

        assert_eq!(shown(with_item(false)).1.texts(), Vec::<&str>::new());
        assert_eq!(shown(with_item(true)).1.texts(), ["Add"]);
        let (off, canvas) = shown(with_item(true).enabled(false));
        assert_eq!(canvas.texts(), Vec::<&str>::new());
        assert_eq!(off.clickable_ids(), [], "nor can the button be clicked");
    }

    #[test]
    fn menu_button_and_items_send_their_messages() {
        let (page, _) = shown(menu(true).item(MenuItem::new("Add", 1)));
        let item = page.open_popup().unwrap().children()[0].rect();

        assert_eq!(message_at(&page, Point::new(16.0, 16.0)), Some(9));
        assert_eq!(message_at(&page, item.center()), Some(1));
    }

    #[test]
    fn menu_items_are_36_high_and_a_line_with_its_room_9() {
        let menu = menu(true)
            .item(MenuItem::new("One", 1))
            .line()
            .item(MenuItem::new("Two", 2).note("why").enabled(false));

        let (page, canvas) = shown(menu);

        let popup = page.open_popup().unwrap();
        let heights = popup.children().iter().map(|child| child.rect().height);
        assert_eq!(heights.collect::<Vec<_>>(), [36.0, 9.0, 36.0]);
        assert_eq!(popup.rect().height, 81.0 + 2.0 * 4.0);
        let line = Theme::dark().colors.line;
        let lines = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, fill, .. } if *fill == Fill::Solid(line) => Some(*rect),
            _ => None,
        });
        let place = popup.children()[1].rect();
        assert_eq!(lines.collect::<Vec<_>>(), [place.inset(0.0, 4.0)]);
    }

    #[test]
    fn menu_is_200_to_360_wide() {
        let item = |length| menu(true).item(MenuItem::new("a".repeat(length), 1));

        assert_eq!(width_of(menu(true).item(MenuItem::new("Add", 1))), 200.0);
        // 7 for each character, 12 on both sides of them and 4 round the items.
        assert_eq!(width_of(item(30)), 210.0 + 24.0 + 8.0);
        assert_eq!(width_of(item(80)), 360.0);
        assert_eq!(width_of(question()), 360.0);
    }

    /// Returns a menu whose question stands in place of an item.
    fn question() -> Menu<u8> {
        let button = |label, msg| Button::secondary(label).on_click(msg);
        menu(true).item(MenuItem::new("Delete", 1)).question(
            7,
            Label::new("Delete it?"),
            button("Cancel", 2),
            button("Delete", 3),
        )
    }

    #[test]
    fn menu_question_takes_the_place_of_the_items() {
        let (page, canvas) = shown(question());

        assert_eq!(canvas.texts(), ["Delete it?", "Cancel", "Delete"]);
        let popup = page.open_popup().unwrap();
        assert_eq!(popup.children()[0].rect(), popup.rect().inset(16.0, 16.0));
    }

    #[test]
    fn menu_question_has_its_answers_at_the_right_below_the_texts() {
        let (page, _) = shown(question());

        let content = &page.open_popup().unwrap().children()[0];
        let [texts, answers] = content.children() else {
            panic!("the texts and the answers");
        };
        let [_, keep, act] = answers.children() else {
            panic!("room and two answers");
        };
        assert_eq!(answers.rect().y, texts.rect().bottom() + 12.0);
        assert_eq!(act.rect().right(), content.rect().right());
        assert_eq!(keep.rect().right() + 8.0, act.rect().x);
        assert_eq!(message_at(&page, keep.rect().center()), Some(2));
        assert_eq!(message_at(&page, act.rect().center()), Some(3));
    }

    #[test]
    fn menu_answer_with_another_label_is_another_control() {
        let act = |label: &str| {
            let button = |label: &str| Button::secondary(label).on_click(1);
            let texts = Label::new("Sure?");
            let menu = menu(true).question(7, texts, button("Cancel"), button(label));
            let (page, _) = shown(menu);
            page.identity(*page.clickable_ids().last().unwrap())
                .expect("a key")
        };

        assert_eq!(act("Delete"), act("Delete"));
        assert_ne!(act("Delete"), act("Rename"));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "two items named Add")]
    fn menu_with_two_items_of_one_name_panics() {
        let _ = menu(true)
            .item(MenuItem::new("Add", 1))
            .line()
            .item(MenuItem::new("Add", 2));
    }

    #[test]
    fn menu_item_has_its_note_at_the_right_and_the_label_ends_before_it() {
        let item = |label: &str, note: &str| {
            let element: Element<u8> = MenuItem::new(label, 1).note(note).into();
            let width = measure(&element).width.min(300.0);
            render(element, Size::new(width, 36.0), None).1
        };

        // Just as wide as both need: the label has all of its room.
        let fits = item("Add profile", "Copy of 2");
        let [(_, note), (label, place)] = texts(&fits)[..] else {
            panic!("a note and a label");
        };
        assert_eq!((label, place.x, place.width), ("Add profile", 12.0, 77.0));
        assert_eq!((note.x, note.width), (12.0 + 77.0 + 24.0, 54.0));

        let long = item(&"a".repeat(60), "Copy of 2");
        let [(_, note), (_, place)] = texts(&long)[..] else {
            panic!("a note and a label");
        };
        assert_eq!((note.right(), note.width), (288.0, 54.0), "all of it");
        assert_eq!(place.right(), note.x - 24.0);

        let longer = item("Add", &"b".repeat(90));
        assert!(
            texts(&longer).iter().all(|(_, place)| {
                place.x >= 12.0 && place.right() <= 288.0 && place.width >= 0.0
            })
        );
    }

    #[test]
    fn menu_item_shows_its_state() {
        let colors = Theme::dark().colors;
        let item = || MenuItem::new("One", 1);
        let shown = |item: MenuItem<u8>, touch| look(item, Size::new(192.0, 36.0), touch);
        let expected = |fill: Option<_>, color, weight| Look {
            fills: fill.into_iter().collect(),
            outlines: Vec::new(),
            texts: vec![(color, weight)],
        };
        let (regular, bold) = (FontWeight::Regular, FontWeight::Semibold);

        assert_looks(&[
            (
                "rest",
                shown(item(), Touch::No),
                expected(None, colors.text, regular),
            ),
            (
                "hovered",
                shown(item(), Touch::Hovered),
                expected(Some(colors.control_hover), colors.text, regular),
            ),
            (
                "pressed",
                shown(item(), Touch::Pressed),
                expected(Some(colors.control_pressed), colors.text, regular),
            ),
            (
                "in force",
                shown(item().selected(true), Touch::No),
                expected(None, colors.text, bold),
            ),
            (
                "off",
                shown(item().enabled(false), Touch::No),
                expected(None, colors.text_muted, regular),
            ),
            (
                "in force and off",
                shown(item().selected(true).enabled(false), Touch::No),
                expected(None, colors.text_muted, bold),
            ),
        ]);
    }

    #[test]
    fn menu_item_has_its_focus_ring_inside() {
        let (element, _) = render(MenuItem::new("One", 1), Size::new(192.0, 36.0), None);
        let mut canvas = RecordingCanvas::new();

        element.paint_focus(&mut canvas, &Theme::dark());

        let [DrawCall::StrokeRect { rect, stroke, .. }] = canvas.calls() else {
            panic!("one ring");
        };
        let half = stroke.width / 2.0;
        assert_eq!(rect.inset(-half, -half), element.rect());
    }
}
