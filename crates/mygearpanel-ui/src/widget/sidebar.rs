//! The bar at the left edge of the window: the devices, and one page below them.

use crate::element::{Element, Length};
use crate::geometry::Size;
use crate::theme::{Space, Theme};

/// The narrow bar with the devices (`Metrics::sidebar_width`): a list of
/// [`NavItem`](crate::widget::NavItem)s from the top, and one at the bottom that is always
/// in reach.
///
/// Put it in a row that stretches it next to the page. It is roomy where all of it fits,
/// tight where not, and only then the list scrolls (see [`Element::tightens`]). The list is
/// the first scrolling region of the page, also while nothing scrolls.
#[derive(Debug)]
pub struct Sidebar<Msg> {
    items: Vec<Element<Msg>>,
    foot: Element<Msg>,
}

impl<Msg> Sidebar<Msg> {
    /// Creates a bar with `items` in the list and `foot` at the bottom.
    pub fn new(items: Vec<Element<Msg>>, foot: impl Into<Element<Msg>>) -> Self {
        Self {
            items,
            foot: foot.into(),
        }
    }
}

impl<Msg> From<Sidebar<Msg>> for Element<Msg> {
    fn from(sidebar: Sidebar<Msg>) -> Self {
        let gap = |theme: &Theme| theme.metrics.nav_gap_tight;
        // The margin beside the items is inside the list, so the wheel works there and the
        // scroll bar lies in it.
        let list = Self::column(sidebar.items)
            .spacing(Space::Xs)
            .padding(Space::Xs, Space::None)
            .when_tight(gap, |theme| Size::new(theme.spacing.xs, 0.0))
            .height(Length::Fill)
            .scrollable()
            .scroll_at_edge();
        let foot = Self::column(vec![sidebar.foot]).padding(Space::Xs, Space::None);
        Self::column(vec![list, foot])
            .spacing(Space::Xs)
            .padding(Space::None, Space::M)
            .when_tight(gap, |theme| Size::new(0.0, theme.metrics.nav_margin_tight))
            .width_from_theme(|theme| theme.metrics.sidebar_width)
            .tightens()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Align;
    use crate::geometry::{Point, Rect};
    use crate::program::{InputEvent, Key, Program};
    use crate::theme::Glyph;
    use crate::widget::test_support::measure;
    use crate::widget::{BarState, DevicePicture, Label, NavItem, PictureKind, ring_reach};

    /// What the window shows: how many devices, and which of them is chosen.
    struct Board {
        devices: usize,
        chosen: usize,
    }

    type Bar = Program<Board, usize>;

    /// The message of the item at the bottom.
    const SETTINGS: usize = 100;

    /// Returns the bar with its devices, or with the item that stands for none, and an empty
    /// page beside it.
    fn view(board: &Board) -> Element<usize> {
        let device = |index: usize| {
            let picture = DevicePicture::new(PictureKind::Keyboard);
            let item = NavItem::device(picture, format!("Device {index}"))
                .state(BarState::new("85%"))
                .selected(index == board.chosen)
                .hint(format!("The whole name of device {index}"))
                .on_click(index);
            Element::from(item)
        };
        let mut items: Vec<_> = (0..board.devices).map(device).collect();
        if items.is_empty() {
            items.push(NavItem::glyph(Glyph::DEVICES, "Devices").on_click(0).into());
        }
        let settings = NavItem::glyph(Glyph::SETTINGS, "Settings").on_click(SETTINGS);
        let page = Element::column(Vec::new()).width(Length::Fill).scrollable();
        Element::row(vec![Sidebar::new(items, settings).into(), page]).align(Align::Stretch)
    }

    fn bar(devices: usize, height: f32) -> (Bar, RecordingCanvas) {
        let board = Board { devices, chosen: 0 };
        let update = |board: &mut Board, chosen| board.chosen = chosen;
        let mut program = Program::new(board, update, view, Theme::dark());
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(880.0, height), &mut text);
        (program, text)
    }

    fn list(program: &Bar) -> &Element<usize> {
        program.root().regions()[0]
    }

    fn settings(program: &Bar) -> Rect {
        let root = program.root();
        let mut ids = root.clickable_ids().into_iter();
        let id = ids.find(|id| root.message(*id) == Some(&SETTINGS));
        root.find(id.unwrap()).unwrap().rect()
    }

    fn painted(program: &Bar) -> RecordingCanvas {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        canvas
    }

    #[test]
    fn sidebar_is_as_wide_as_the_rail_however_long_its_content() {
        let item = Label::new("A very long device name that exceeds the bar").into();

        let element: Element<u8> = Sidebar::new(vec![item], Label::new("Settings")).into();

        assert_eq!(measure(&element).width, 88.0);
    }

    #[test]
    fn sidebar_with_an_explicit_fill_width_takes_its_share_not_the_rail_width() {
        let sidebar: Element<u8> = Sidebar::new(Vec::new(), Label::new("A")).into();
        let mut row = Element::row(vec![sidebar.width(Length::Fill), Element::spacer()]);

        row.layout(
            Rect::new(0.0, 0.0, 600.0, 100.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );

        assert_eq!(row.children()[0].rect().width, 300.0);
    }

    /// Returns the place of every text of the items of a bar with `devices` whose names are
    /// equal, so each has its number: a long name, and one short enough for any width.
    fn numbered_texts(devices: usize, name: &str) -> Vec<(String, Rect)> {
        let view = |(devices, name): &(usize, String)| {
            let device = |index: usize| {
                let picture = DevicePicture::new(PictureKind::Mouse);
                let item = NavItem::device(picture, name.clone()).number(index + 1);
                Element::from(item.on_click(index)).key(index)
            };
            let items = (0..*devices).map(device).collect();
            let settings = NavItem::glyph(Glyph::SETTINGS, "Settings").on_click(SETTINGS);
            let page = Element::column(Vec::new()).width(Length::Fill).scrollable();
            Element::row(vec![Sidebar::new(items, settings).into(), page]).align(Align::Stretch)
        };
        let mut program = Program::new((devices, name.to_owned()), |_, _| {}, view, Theme::dark());
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(880.0, 520.0), &mut text);
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        let texts = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Text { text, rect, .. } if text != "Settings" => Some((text.clone(), *rect)),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn sidebar_names_end_before_the_scroll_bar_of_a_list_that_scrolls() {
        let long = "A name with far more letters than there is room for";
        // The thumb begins 82 from the left edge.
        for (devices, end) in [(2, 82.0), (10, 78.0)] {
            let texts = numbered_texts(devices, long);
            let numbers = texts.iter().filter(|(text, _)| text.starts_with('('));
            let ends: Vec<f32> = numbers.map(|(_, rect)| rect.right()).collect();
            assert!(!ends.is_empty(), "{texts:?}");
            assert!(
                ends.iter().all(|&right| (right - end).abs() < 0.01),
                "{devices}: {ends:?}"
            );
        }
        // What fits does not move to the side; the items only get closer to each other.
        let place = |devices| {
            let (text, rect) = numbered_texts(devices, "Pro")[0].clone();
            (text, rect.x, rect.width)
        };
        assert_eq!(place(10), place(2));
    }

    #[test]
    fn sidebar_items_are_80_wide_and_4_away_from_both_edges() {
        let (program, _) = bar(4, 520.0);

        let list = list(&program);
        assert_eq!(list.rect().width, 88.0, "the margins scroll too");
        for item in list.children() {
            assert_eq!((item.rect().x, item.rect().width), (4.0, 80.0));
        }
        assert_eq!(
            (settings(&program).x, settings(&program).width),
            (4.0, 80.0)
        );
    }

    /// The bar and the page are one: only the chosen item is filled.
    #[test]
    fn sidebar_has_neither_a_background_nor_a_line() {
        let (program, _) = bar(4, 520.0);

        let fills = painted(&program).fill_colors();

        let colors = &program.theme().colors;
        assert_eq!(fills, [colors.background, colors.control]);
    }

    /// The heights of the design: roomy 82 and 82 for each device, tight 60 and 66 for each.
    #[test]
    fn sidebar_gets_tight_before_it_scrolls() {
        for (devices, height, item, scrolls) in [
            (0, 520.0, 58.0, false),
            (0, 144.0, 58.0, false),
            (0, 143.0, 48.0, false),
            (1, 520.0, 78.0, false),
            (4, 520.0, 78.0, false),
            (4, 410.0, 78.0, false),
            (4, 409.0, 64.0, false),
            (10, 1225.0, 78.0, false),
            (10, 902.0, 78.0, false),
            (10, 901.0, 64.0, false),
            (10, 860.0, 64.0, false),
            (10, 720.0, 64.0, false),
            (10, 719.0, 64.0, true),
            (10, 520.0, 64.0, true),
        ] {
            let (program, _) = bar(devices, height);

            let list = list(&program);
            let name = format!("{devices} devices in {height}");
            assert_eq!(list.children()[0].rect().height, item, "{name}");
            assert_eq!(list.scroll_limit().unwrap() > 0.0, scrolls, "{name}");
        }
    }

    #[test]
    fn sidebar_keeps_its_foot_at_the_bottom_and_its_list_at_the_top() {
        for (devices, height, margin, gap) in [
            (0, 520.0, 12.0, 4.0),
            (1, 520.0, 12.0, 4.0),
            (4, 520.0, 12.0, 4.0),
            (10, 520.0, 6.0, 2.0),
            (10, 1225.0, 12.0, 4.0),
        ] {
            let (program, _) = bar(devices, height);

            let (list, foot) = (list(&program), settings(&program));
            let name = format!("{devices} devices in {height}");
            assert_eq!(foot.bottom(), height - margin, "{name}");
            let view = list.scroll_view().unwrap();
            assert_eq!((view.y, view.bottom()), (margin, foot.y - gap), "{name}");
            let items = list.children();
            assert_eq!(items[0].rect().y, margin, "{name}");
            for pair in items.windows(2) {
                assert_eq!(pair[1].rect().y - pair[0].rect().bottom(), gap, "{name}");
            }
        }
    }

    #[test]
    fn sidebar_shows_nearly_seven_of_ten_devices_in_the_smallest_window() {
        let (program, _) = bar(10, 520.0);

        let view = list(&program).scroll_view().unwrap();

        assert_eq!((view.height / 66.0 * 10.0).floor(), 69.0);
    }

    #[test]
    fn sidebar_scroll_bar_lies_at_the_edge_and_leaves_the_items_free() {
        let (mut program, mut text) = bar(10, 520.0);
        let thumb = |program: &Bar| {
            let canvas = painted(program);
            let mut fills = canvas.calls().iter().filter_map(|call| match call {
                DrawCall::FillRect { rect, radius, .. }
                    if *radius >= program.theme().radii.full =>
                {
                    Some((rect.x, rect.right()))
                }
                _ => None,
            });
            fills.next()
        };

        assert_eq!(thumb(&program), Some((82.0, 88.0)));
        program.handle(InputEvent::PointerMoved(Point::new(84.0, 100.0)), &mut text);
        assert_eq!(thumb(&program), Some((80.0, 88.0)));
        // All of an item but its last 8 of 80 is clicked, not the bar.
        let third = list(&program).children()[2].rect();
        for event in [InputEvent::PointerPressed, InputEvent::PointerReleased] {
            program.handle(event(Point::new(75.0, third.center().y)), &mut text);
        }
        assert_eq!(program.model().chosen, 2);
        assert_eq!(thumb(&bar(4, 520.0).0), None);
    }

    /// The ring reaches out of the item, in a tight bar over the one beside it.
    #[test]
    fn sidebar_ring_of_the_focus_is_whole_and_above_the_neighbours() {
        for (devices, height) in [(4, 520.0), (10, 520.0), (10, 860.0), (0, 520.0)] {
            let (mut program, mut text) = bar(devices, height);
            for stop in 0..=devices.max(1) {
                program.handle(InputEvent::Key(Key::Tab), &mut text);

                let canvas = painted(&program);
                let name = format!("stop {stop} of {devices} in {height}");
                let calls = canvas.calls();
                let is_ring = |call: &DrawCall| {
                    matches!(call, DrawCall::StrokeRect { stroke, .. }
                        if stroke.color == program.theme().colors.focus)
                };
                let at = calls.iter().position(is_ring).expect(&name);
                let DrawCall::StrokeRect { rect, stroke, .. } = calls[at] else {
                    panic!("{name}");
                };
                let half = stroke.width / 2.0;
                let ring = rect.inset(-half, -half);
                assert_eq!(ring.width, 80.0 + 2.0 * ring_reach(program.theme()));
                let window = Rect::new(0.0, 0.0, 880.0, height);
                assert_eq!(window.intersection(ring), Some(ring), "{name}");
                if let DrawCall::PushClip { rect: clip } = calls[at - 1] {
                    assert_eq!(clip.intersection(ring), Some(ring), "{name}");
                }
                let after = &calls[at + 1..];
                assert!(
                    after.iter().all(|call| *call == DrawCall::PopClip),
                    "{name}: {after:?}"
                );
            }
        }
    }

    #[test]
    fn sidebar_hint_stands_beside_the_bar_and_covers_no_item() {
        for (devices, height) in [(4, 410.0), (10, 520.0), (10, 720.0)] {
            let (mut program, mut text) = bar(devices, height);
            let limit = list(&program).scroll_limit().unwrap();
            for index in 0..devices {
                if index == devices / 2 && limit > 0.0 {
                    let on_list = InputEvent::PointerMoved(Point::new(40.0, 100.0));
                    program.handle(on_list, &mut text);
                    program.handle(InputEvent::Wheel { notches: -100.0 }, &mut text);
                }
                let item = list(&program).children()[index].rect();
                let on_item = InputEvent::PointerMoved(item.center());
                program.handle(InputEvent::PointerLeft, &mut text);
                program.handle(on_item, &mut text);
                program.open_hint(&mut text);

                let name = format!("{index} of {devices} in {height}");
                let hint = program.root().open_popup().expect(&name).rect();
                assert_eq!(hint.x, 88.0, "{name}");
                assert!(hint.y >= 0.0 && hint.bottom() <= height, "{name}: {hint:?}");
                assert!(hint.y <= item.bottom() && hint.bottom() >= item.y, "{name}");
            }
        }
    }
}
