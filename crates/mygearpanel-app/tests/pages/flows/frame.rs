//! The frame of the page of a device: the head and the tabs stay, only the options scroll,
//! on one panel that ends with the window.

use super::*;
use crate::layout::sample_pages;

/// The page of a device in a window.
struct Frame {
    head: Rect,
    drawing: Rect,
    tabs: Rect,
    panel: Rect,
}

/// Returns the parts of the page that `root` shows; `None` for one that is not of a device.
fn frame(root: &Element<Msg>) -> Option<Frame> {
    let page = root.children().last()?;
    let [head, drawing, tabs, panel] = page.children() else {
        return None;
    };
    let [head, drawing, tabs] = [head, drawing, tabs].map(Element::rect);
    let panel = panel.scroll_view()?;
    Some(Frame {
        head,
        drawing,
        tabs,
        panel,
    })
}

/// Returns every tab of every sample device, by the name of the sample and the tab.
fn device_pages() -> impl Iterator<Item = (String, Model)> {
    let pages = sample_pages(Language::Polish).into_iter();
    pages.filter(|(_, model)| model.page == Page::Main)
}

fn shown_in(model: Model, window: Size) -> Program<Model, Msg> {
    let update = |model: &mut Model, msg| drop(app::update(model, msg));
    let mut program = Program::new(model, update, app::view, Theme::dark());
    program.resize(window, &mut RecordingCanvas::new());
    program
}

#[test]
fn page_without_a_drawing_is_one_panel_at_one_place_that_ends_with_the_window() {
    let theme = Theme::dark();
    let (bar, inset) = (theme.metrics.sidebar_width, theme.spacing.m);
    for (name, model) in device_pages() {
        let mut program = shown_in(model, WINDOW_SIZE);
        for window in WINDOWS {
            program.resize(window, &mut RecordingCanvas::new());
            let frame = frame(program.root()).expect("the page of a device");
            let place = format!("{name} in {window:?}");

            // The same for every tab and device, so nothing moves with another one.
            let room = window.width - bar;
            let width = room.min(theme.metrics.options_max_width);
            let left = bar + ((room - width) / 2.0).floor();
            assert_eq!((frame.panel.x, frame.panel.width), (left, width), "{place}");
            assert_eq!(frame.panel.bottom(), window.height, "{place}");
            // One line for the name and the first tab, and no place for a drawing.
            assert_eq!(frame.head.x, left + inset, "{place}");
            assert_eq!(frame.drawing.size(), Size::default(), "{place}");
            let has_tabs = frame.tabs.height > 0.0;
            if has_tabs {
                assert_eq!(frame.tabs.x, left + inset, "{place}");
            }
            let above = frame.head.height + frame.tabs.height;
            assert_eq!(frame.panel.y, above, "{place}");
        }
    }
}

/// Counts the elements of `element` that lie on a surface of their own.
fn surfaces(element: &Element<Msg>, theme: &Theme) -> usize {
    let mut canvas = RecordingCanvas::new();
    element.paint(&mut canvas, theme, &Interaction::default());
    let surface = Fill::Solid(theme.colors.surface);
    let own = matches!(canvas.calls().first(), Some(DrawCall::FillRect { rect, fill, .. })
        if *fill == surface && *rect == element.rect());
    let inside = element.children().iter().map(|it| surfaces(it, theme));
    usize::from(own && !element.children().is_empty()) + inside.sum::<usize>()
}

#[test]
fn panel_of_a_device_has_no_card_on_it() {
    for (name, model) in device_pages() {
        let program = shown_in(model, WINDOW_SIZE);
        let options = program.root().regions().pop().expect("the options scroll");
        let parts = options.children().iter();
        let cards: usize = parts.map(|part| surfaces(part, program.theme())).sum();
        assert_eq!(cards, 0, "{name}");
    }
}

#[test]
fn wider_panel_never_makes_a_page_longer() {
    let theme = Theme::dark();
    for (name, model) in device_pages() {
        let program = shown_in(model, WINDOW_SIZE);
        let options = program.root().regions().pop().expect("the options scroll");
        let content = options.children().last().expect("what the tab shows");
        let groups = content.children().last().expect("its groups");
        // A drawing of the whole keyboard grows with the width, on purpose.
        let groups = groups
            .children()
            .iter()
            .filter(|it| !has_drawing(it, &theme));
        for (index, group) in groups.enumerate() {
            let mut before = f32::INFINITY;
            for width in (396..=1144_u16).step_by(4) {
                let room = Size::new(f32::from(width), f32::INFINITY);
                let height = group
                    .measure(room, &mut RecordingCanvas::new(), &theme)
                    .height;
                assert!(
                    height <= before + 0.01,
                    "{name}, group {index}, {width} wide: {height} after {before}"
                );
                before = height;
            }
        }
    }
}

/// Returns whether `group` shows the drawing of a whole device.
fn has_drawing(group: &Element<Msg>, theme: &Theme) -> bool {
    let mut canvas = RecordingCanvas::new();
    group.paint(&mut canvas, theme, &Interaction::default());
    let ground = Fill::Solid(theme.colors.drawing_ground);
    canvas.calls().iter().any(|call| {
        matches!(call, DrawCall::FillRect { rect, fill, .. }
            if *fill == ground && rect.width > theme.metrics.drawing_min_width)
    })
}

/// Returns every state of the settings page.
fn settings_pages() -> impl Iterator<Item = (String, Model)> {
    let pages = sample_pages(Language::Polish).into_iter();
    pages.filter(|(_, model)| model.page == Page::Settings)
}

#[test]
fn settings_stand_at_the_left_up_to_a_room_of_1900_and_in_the_middle_beyond() {
    let theme = Theme::dark();
    let (bar, inset) = (theme.metrics.sidebar_width, theme.spacing.m);
    // Groups 564 wide in a column of 600, 12 free before them and 24 after.
    let (column, inside) = (600.0, 564.0);
    let at_most = [1900.0, 1902.0].map(|room| Size::new(bar + room, 900.0));
    for (name, model) in settings_pages() {
        let mut program = shown_in(model, WINDOW_SIZE);
        for window in WINDOWS.into_iter().chain(at_most) {
            program.resize(window, &mut RecordingCanvas::new());
            let room = window.width - bar;
            let left = if room > 1900.0 {
                bar + (room - column) / 2.0
            } else {
                bar
            };
            let page = program.root().children().last().expect("the page");
            let [head, region] = page.children() else {
                panic!("a head and what scrolls below it");
            };
            let groups = region.children()[0].rect();
            let place = format!("{name} in {window:?}");

            assert_eq!(head.rect().x, left + inset, "{place}");
            assert_eq!((groups.x, groups.width), (left + inset, inside), "{place}");
        }
    }
}

#[test]
fn settings_have_no_card() {
    for (name, model) in settings_pages() {
        let program = shown_in(model, WINDOW_SIZE);
        let page = program.root().regions().pop().expect("the page scrolls");
        assert_eq!(surfaces(page, program.theme()), 0, "{name}");
    }
}
