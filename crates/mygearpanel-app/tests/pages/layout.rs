//! Checks where a laid out page puts its texts, icons and controls: nothing
//! overlaps, is cut or leaves the window.
//!
//! Text is measured with the estimate of [`RecordingCanvas`], so the checks
//! give the same answer on every machine.

use std::collections::HashSet;

use mygearpanel_app::app::{self, Model, Msg, Page, WINDOW_MIN_SIZE, WINDOW_SIZE};
use mygearpanel_app::key_editor::KeysMsg;
use mygearpanel_app::preferences::Preferences;
use mygearpanel_app::sample::{BarSample, SampleState, devices_in, steps_in};
use mygearpanel_core::{PollingRate, Setting};
use mygearpanel_i18n::Language;
use mygearpanel_ui::canvas::{DrawCall, Fill, TextAlign, TextStyle};
use mygearpanel_ui::element::{Draw, Interaction, State as ElementState};
use mygearpanel_ui::tell::Telling;
use mygearpanel_ui::widget::{Button, Card, Choices, Icon, Label};
use mygearpanel_ui::{
    Align, Canvas, Element, Glyph, Length, Program, RecordingCanvas, Rect, Size, TextMeasure,
    TextRole, Theme,
};

use crate::sizes::WINDOWS;
use crate::states::{mouse, states};

/// How far something may reach over an edge, for rounding.
const TOLERANCE: f32 = 0.5;

/// Known problems: state, rule and reason. An entry whose problem is gone
/// fails the test, so the list does not get stale.
const KNOWN: &[(&str, Rule, &str)] = &[];

/// How many findings a failing test prints; one mistake on a page can show in
/// nearly every state.
const PRINTED: usize = 30;

/// What can be wrong with a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Two texts or icons cover each other.
    Overlap,
    /// A text that is not trimmed needs more room than it was given.
    TextCut,
    /// A text or icon leaves the element that draws it, or an element leaves
    /// the card (or other background) it lies on.
    OutsideElement,
    /// Something leaves the window where the user cannot scroll to it.
    OutsideWindow,
    /// A control has no size, so it cannot be clicked.
    ZeroSize,
}

/// One broken rule.
#[derive(Debug)]
struct Finding {
    rule: Rule,
    /// The texts and icons concerned, with their rectangles.
    what: String,
}

/// The visible part of a drawn text or icon.
struct Ink {
    /// The text in quotes, or the icon.
    name: String,
    /// Where it is visible, [`TOLERANCE`] smaller on each side.
    rect: Rect,
    /// The rectangle it was drawn into, for a text that must fit in it.
    must_fit: Option<Rect>,
    /// The visible part of the scrolling region it is in, if any.
    view: Option<Rect>,
}

impl Ink {
    /// Returns what `call` makes visible, if it draws a text or an icon.
    fn from_call(call: &DrawCall) -> Option<Self> {
        match call {
            DrawCall::Text { text, .. } if text.trim().is_empty() => None,
            DrawCall::Text {
                text,
                rect,
                style,
                trimmed,
            } => {
                let size = text_size(text, style, rect.width, *trimmed);
                let free = rect.width - size.width;
                let x = match style.align {
                    TextAlign::Start => rect.x,
                    TextAlign::Center => rect.x + free / 2.0,
                    TextAlign::End => rect.x + free,
                };
                let y = rect.center().y - size.height / 2.0;
                Some(Self {
                    name: format!("\"{text}\""),
                    rect: shrunk(Rect::new(x, y, size.width, size.height)),
                    must_fit: (!trimmed).then_some(*rect),
                    view: None,
                })
            }
            DrawCall::Icon {
                glyph, rect, size, ..
            } => Some(Self {
                name: format!("{glyph:?}"),
                rect: shrunk(rect.centered_square(*size)),
                must_fit: None,
                view: None,
            }),
            DrawCall::FillRect { .. }
            | DrawCall::FillBlend { .. }
            | DrawCall::StrokeRect { .. }
            | DrawCall::Line { .. }
            | DrawCall::Polyline { .. }
            | DrawCall::FillArea { .. }
            | DrawCall::Arc { .. }
            | DrawCall::Path { .. }
            | DrawCall::PushClip { .. }
            | DrawCall::PopClip => None,
        }
    }

    /// Returns whether the two cover each other. In the same scrolling region
    /// that counts wherever they are, as the user can scroll there; otherwise
    /// only what the regions leave visible now counts.
    fn covers(&self, other: &Self) -> bool {
        if self.view == other.view {
            return overlap(self.rect, other.rect);
        }
        let visible = |ink: &Self| match ink.view {
            Some(view) => ink.rect.intersection(view),
            None => Some(ink.rect),
        };
        visible(self)
            .zip(visible(other))
            .is_some_and(|(first, second)| overlap(first, second))
    }

    fn describe(&self) -> String {
        format!("{} at {}", self.name, describe_rect(self.rect))
    }
}

/// Collects the findings of one page.
struct Checker<'a> {
    window: Rect,
    theme: &'a Theme,
    inks: Vec<Ink>,
    findings: Vec<Finding>,
}

impl Checker<'_> {
    fn report(&mut self, rule: Rule, what: String) {
        self.findings.push(Finding { rule, what });
    }

    /// Checks `element` and everything in it; `view` is the visible part of
    /// the scrolling region it is in, and `surface` is the background it lies
    /// on. Returns whether something was found outside the window, so only
    /// the innermost element is reported.
    fn visit(&mut self, element: &Element<Msg>, view: Option<Rect>, surface: Option<Rect>) -> bool {
        let children = element.children();
        let rect = element.rect();
        let (view, surface) = match element.scroll_view() {
            Some(own) => {
                self.check_view(element, own, view.is_some(), surface);
                // The region clips its content at the top and the bottom, so
                // only the sides of the background matter in it.
                let surface = surface.map(|s| Rect::new(s.x, rect.y, s.width, rect.height));
                (Some(own), surface)
            }
            None => (view, surface),
        };
        let draws = draws_itself(element, self.theme);
        if let Some(surface) = surface
            && draws
            && !contains(surface, shrunk(rect))
        {
            let what = describe(element, self.theme);
            let what = format!("{what} on the background {}", describe_rect(surface));
            self.report(Rule::OutsideElement, what);
        }
        let surface = if draws { Some(rect) } else { surface };
        let mut outside = false;
        for child in children {
            outside |= self.visit(child, view, surface);
        }
        if !outside && draws && self.leaves_window(shrunk(rect), view.is_some()) {
            self.report(Rule::OutsideWindow, describe(element, self.theme));
            outside = true;
        }
        if children.is_empty() {
            outside |= self.visit_leaf(element, view, outside);
        }
        outside
    }

    /// Checks that the visible part `view` of the scrolling region `element`
    /// has room for something and lies in the window and on its background. One that
    /// `is_nested` in another region moves with that one and does not scroll on its own, so
    /// it may lie below the window, but all of it has to fit.
    fn check_view(
        &mut self,
        element: &Element<Msg>,
        view: Rect,
        is_nested: bool,
        surface: Option<Rect>,
    ) {
        let hidden = element.scroll_limit().filter(|_| is_nested).unwrap_or(0.0);
        let what = || format!("region of {}", describe(element, self.theme));
        if view.width <= 0.0 || view.height <= 0.0 {
            self.report(Rule::ZeroSize, what());
        } else if self.leaves_window(shrunk(view), is_nested) || hidden > TOLERANCE {
            self.report(Rule::OutsideWindow, what());
        } else if surface.is_some_and(|surface| !contains(surface, shrunk(view))) {
            self.report(Rule::OutsideElement, what());
        }
    }

    /// Checks what the leaf `element` draws; `reported` says whether the leaf
    /// itself is already known to be outside the window.
    fn visit_leaf(&mut self, element: &Element<Msg>, view: Option<Rect>, reported: bool) -> bool {
        let mut outside = false;
        for ink in inks_of(element, self.theme) {
            if let Some(room) = ink.must_fit
                && (ink.rect.width > room.width || ink.rect.height > room.height)
            {
                let what = format!("{} in {}", ink.describe(), describe_rect(room));
                self.report(Rule::TextCut, what);
            }
            if !contains(element.rect(), ink.rect) {
                let leaf = describe_rect(element.rect());
                let what = format!("{} in the element {leaf}", ink.describe());
                self.report(Rule::OutsideElement, what);
            }
            if !reported && self.leaves_window(ink.rect, view.is_some()) {
                self.report(Rule::OutsideWindow, ink.describe());
                outside = true;
            }
            self.inks.push(Ink { view, ..ink });
        }
        outside
    }

    fn leaves_window(&self, rect: Rect, scrolls: bool) -> bool {
        let below = rect.bottom() > self.window.bottom();
        let elsewhere =
            rect.x < self.window.x || rect.y < self.window.y || rect.right() > self.window.right();
        elsewhere || (below && !scrolls)
    }

    fn check_overlaps(&mut self) {
        for (index, first) in self.inks.iter().enumerate() {
            for second in self.inks.iter().skip(index + 1) {
                if first.covers(second) {
                    self.findings.push(Finding {
                        rule: Rule::Overlap,
                        what: format!("{} and {}", first.describe(), second.describe()),
                    });
                }
            }
        }
    }

    fn check_sizes(&mut self, root: &Element<Msg>) {
        let controls = root.clickable_ids().into_iter();
        for element in controls.filter_map(|id| root.find(id)) {
            let rect = element.rect();
            if rect.width <= 0.0 || rect.height <= 0.0 {
                self.report(Rule::ZeroSize, describe(element, self.theme));
            }
        }
    }
}

/// Returns every broken rule in the laid out tree `root`.
fn check(root: &Element<Msg>, window: Size, theme: &Theme) -> Vec<Finding> {
    let mut checker = Checker {
        window: Rect::new(0.0, 0.0, window.width, window.height),
        theme,
        inks: Vec::new(),
        findings: Vec::new(),
    };
    // A page without a scrolling region scrolls as a whole.
    let view = root.regions().is_empty().then_some(checker.window);
    checker.visit(root, view, None);
    checker.check_overlaps();
    checker.check_sizes(root);
    // A popup covers the page on purpose, so it is checked on its own.
    if let Some(popup) = root.open_popup() {
        checker.visit(popup, None, None);
    }
    checker.findings
}

/// Returns the texts and icons `element` draws.
fn inks_of(element: &Element<Msg>, theme: &Theme) -> Vec<Ink> {
    let mut canvas = RecordingCanvas::new();
    element.paint(&mut canvas, theme, &Interaction::default());
    canvas.calls().iter().filter_map(Ink::from_call).collect()
}

/// Returns whether `element` draws anything itself, not only its children: a
/// spacer or a plain stack outside the window is nothing to see.
fn draws_itself(element: &Element<Msg>, theme: &Theme) -> bool {
    let calls = |element: &Element<Msg>| {
        let mut canvas = RecordingCanvas::new();
        element.paint(&mut canvas, theme, &Interaction::default());
        let clip = |call: &&DrawCall| matches!(call, DrawCall::PushClip { .. } | DrawCall::PopClip);
        canvas.calls().iter().filter(|call| !clip(call)).count()
    };
    calls(element) > element.children().iter().map(calls).sum()
}

/// Returns the size `text` takes in a rectangle `width` wide: wrapped, or
/// one line cut at the width when it is `trimmed`.
fn text_size(text: &str, style: &TextStyle, width: f32, trimmed: bool) -> Size {
    let mut canvas = RecordingCanvas::new();
    if trimmed {
        let line = canvas.measure_text(text, style, f32::INFINITY);
        return Size::new(line.width.min(width), line.height);
    }
    canvas.measure_text(text, style, width)
}

fn shrunk(rect: Rect) -> Rect {
    rect.inset(TOLERANCE, TOLERANCE)
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// Returns the texts and icons of `element` and its rectangle.
fn describe(element: &Element<Msg>, theme: &Theme) -> String {
    let names: Vec<String> = inks_of(element, theme)
        .into_iter()
        .map(|ink| ink.name)
        .collect();
    let names = if names.is_empty() {
        "element without text".to_owned()
    } else {
        names.join(" ")
    };
    format!("{names} at {}", describe_rect(element.rect()))
}

fn describe_rect(rect: Rect) -> String {
    format!(
        "({:.0}, {:.0}) {:.0}x{:.0}",
        rect.x, rect.y, rect.width, rect.height
    )
}

/// Returns what `check` returns for each of [`WINDOWS`], checked on a thread of its own.
fn per_window<T: Send>(check: impl Fn(Size) -> T + Sync) -> Vec<T> {
    let check = &check;
    std::thread::scope(|scope| {
        let threads = WINDOWS.map(|window| scope.spawn(move || check(window)));
        let results = threads.into_iter().map(|thread| {
            let result = thread.join();
            result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        });
        results.collect()
    })
}

/// Returns `model` as the app shows it in a window of size `window`.
pub(crate) fn shown(model: &Model, window: Size) -> Program<Model, Msg> {
    let update = |model: &mut Model, msg| {
        app::update(model, msg);
    };
    let mut program = Program::new(model.clone(), update, app::view, Theme::dark());
    program.resize(window, &mut RecordingCanvas::new());
    program
}

/// A leaf that draws texts where the test says, `trimmed` or not.
struct Drawn {
    texts: Vec<(&'static str, Rect)>,
    trimmed: bool,
}

impl Draw for Drawn {
    fn paint(&self, _rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: ElementState) {
        let style = theme.text_style(TextRole::Body);
        for (text, rect) in &self.texts {
            if self.trimmed {
                canvas.text_trimmed(text, *rect, &style);
            } else {
                canvas.text(text, *rect, &style);
            }
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

/// Lays `root` out in a window of 400 x 400 and returns the broken rules.
fn rules_broken_by(mut root: Element<Msg>) -> Vec<Rule> {
    let theme = Theme::dark();
    let window = Rect::new(0.0, 0.0, 400.0, 400.0);
    root.layout(window, &mut RecordingCanvas::new(), &theme);
    check(&root, window.size(), &theme)
        .into_iter()
        .map(|finding| finding.rule)
        .collect()
}

/// Returns a column whose text is below a window 400 high.
fn tall_column() -> Element<Msg> {
    Element::column(vec![
        Element::spacer().height(Length::Fixed(600.0)),
        Label::new("below").into(),
    ])
}

/// Returns a card 200 wide in a wider window, holding a button in a row that
/// is `width` wide.
fn card_with_child(width: f32) -> Element<Msg> {
    let button = Element::from(Button::primary("text")).width(Length::Fixed(width));
    let card = Card::new().child(Element::row(vec![button]));
    Element::row(vec![Element::from(card).width(Length::Fixed(200.0))])
}

/// Returns a page with a fixed `side` next to a scrolling `content`.
fn page(side: Element<Msg>, content: Element<Msg>) -> Element<Msg> {
    Element::row(vec![
        side.width(Length::Fixed(100.0)),
        content.width(Length::Fill).scrollable(),
    ])
    .align(Align::Stretch)
}

/// Two controls with one key could swap the keyboard focus, and one without
/// a key could lose it.
#[test]
fn every_control_has_a_key_of_its_own() {
    let mut problems = Vec::new();
    for language in [Language::English, Language::Polish] {
        for state in states(language) {
            let name = state.name;
            let mut text = RecordingCanvas::new();
            let mut program = Program::new(state.model, |_, _: Msg| {}, app::view, Theme::dark());
            program.resize(WINDOW_SIZE, &mut text);
            let root = program.root();
            let mut seen = HashSet::new();
            for id in root.clickable_ids() {
                let what = root.message(id);
                match root.identity(id) {
                    None => problems.push(format!("{name}: no key: {what:?}")),
                    Some(identity) if !seen.insert(identity) => {
                        problems.push(format!("{name}: key used twice: {what:?}"));
                    }
                    Some(_) => {}
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn check_finds_two_overlapping_texts() {
    let root = Element::leaf(Drawn {
        texts: vec![
            ("first", Rect::new(0.0, 0.0, 100.0, 30.0)),
            ("second", Rect::new(10.0, 5.0, 100.0, 30.0)),
        ],
        trimmed: false,
    });

    assert_eq!(rules_broken_by(root), [Rule::Overlap]);
}

#[test]
fn check_accepts_texts_side_by_side() {
    let root = Element::row(vec![
        Label::new("first").into(),
        Label::new("second").into(),
    ]);

    assert_eq!(rules_broken_by(root), []);
}

#[test]
fn check_finds_a_text_wider_than_its_rect() {
    let root = Element::leaf(Drawn {
        texts: vec![("a text for one line", Rect::new(0.0, 200.0, 40.0, 20.0))],
        trimmed: false,
    });

    assert_eq!(rules_broken_by(root), [Rule::TextCut]);
}

#[test]
fn check_ignores_a_trimmed_text_wider_than_its_rect() {
    let root = Element::leaf(Drawn {
        texts: vec![("a text for one line", Rect::new(0.0, 200.0, 40.0, 20.0))],
        trimmed: true,
    });

    assert_eq!(rules_broken_by(root), []);
}

#[test]
fn check_finds_a_text_outside_its_element() {
    let leaf = Element::leaf(Drawn {
        texts: vec![("text", Rect::new(200.0, 0.0, 100.0, 30.0))],
        trimmed: false,
    });
    let root = Element::row(vec![leaf.width(Length::Fixed(100.0))]).align(Align::Stretch);

    assert_eq!(rules_broken_by(root), [Rule::OutsideElement]);
}

#[test]
fn check_finds_a_child_wider_than_its_card() {
    assert_eq!(
        rules_broken_by(card_with_child(300.0)),
        [Rule::OutsideElement]
    );
}

#[test]
fn check_accepts_a_child_that_fits_its_card() {
    assert_eq!(rules_broken_by(card_with_child(100.0)), []);
}

#[test]
fn check_finds_a_text_over_an_icon() {
    let icon = Element::from(Icon::new(Glyph::MOUSE)).width(Length::Fixed(4.0));
    let root = Element::row(vec![
        Element::spacer().width(Length::Fixed(50.0)),
        icon,
        Label::new("text").into(),
    ]);

    assert_eq!(rules_broken_by(root), [Rule::OutsideElement, Rule::Overlap]);
}

#[test]
fn check_finds_a_text_below_the_window() {
    let root = page(tall_column(), Element::column(Vec::new()));

    assert_eq!(rules_broken_by(root), [Rule::OutsideWindow]);
}

#[test]
fn check_accepts_a_text_below_the_window_in_a_scrolling_region() {
    let root = page(Element::column(Vec::new()), tall_column());

    assert_eq!(rules_broken_by(root), []);
}

#[test]
fn check_accepts_a_text_below_the_window_on_a_page_without_a_region() {
    assert_eq!(rules_broken_by(tall_column()), []);
}

/// Returns a scrolling region 100 high whose text is `y` below its top, above
/// a fixed text.
fn region_above_a_text(y: f32) -> Element<Msg> {
    let text = Element::leaf(Drawn {
        texts: vec![("scrolled", Rect::new(0.0, y, 100.0, 20.0))],
        trimmed: false,
    });
    let region = Element::column(vec![text.height(Length::Fixed(300.0))])
        .height(Length::Fixed(100.0))
        .scrollable();
    Element::column(vec![region, Label::new("fixed").into(), Element::spacer()])
}

#[test]
fn check_accepts_a_scrolled_text_clipped_before_a_fixed_text() {
    assert_eq!(rules_broken_by(region_above_a_text(100.0)), []);
}

#[test]
fn check_finds_a_scrolling_region_below_the_window() {
    let region = Element::column(vec![Element::spacer()])
        .height(Length::Fixed(100.0))
        .scrollable();
    let above = Element::spacer().height(Length::Fixed(350.0));
    let root = page(
        Element::column(vec![above, region]),
        Element::column(Vec::new()),
    );

    assert_eq!(rules_broken_by(root), [Rule::OutsideWindow]);
}

#[test]
fn check_accepts_a_region_below_the_window_in_another_one_only_if_all_of_it_fits() {
    for (height, expected) in [(100.0, vec![]), (99.0, vec![Rule::OutsideWindow])] {
        let block = Element::spacer().height(Length::Fixed(100.0));
        let region = Element::column(vec![block])
            .height(Length::Fixed(height))
            .scrollable();
        let above = Element::spacer().height(Length::Fixed(350.0));
        let root = page(
            Element::column(Vec::new()),
            Element::column(vec![above, region]),
        );

        assert_eq!(rules_broken_by(root), expected, "{height}");
    }
}

#[test]
fn check_finds_an_element_right_of_the_window_in_a_scrolling_region() {
    let card: Element<Msg> = Card::new().child(Label::new("text")).into();
    let root = page(
        Element::column(Vec::new()),
        Element::row(vec![card.width(Length::Fixed(500.0))]),
    );

    assert_eq!(rules_broken_by(root), [Rule::OutsideWindow]);
}

#[test]
fn check_finds_a_control_without_size() {
    let control = Element::column(Vec::new()).on_click(Msg::DismissProblem);

    assert_eq!(
        rules_broken_by(Element::row(vec![control])),
        [Rule::ZeroSize]
    );
}

#[test]
fn bar_is_roomy_tight_or_scrolls_as_the_height_of_the_window_allows() {
    let density = |state, window| {
        let mut model = Model::default();
        app::update(&mut model, Msg::DevicesChanged(devices_in(state)));
        let program = shown(&model, window);
        let list = program.root().regions()[0];
        let view = list.scroll_view().expect("the list is a region");
        let end = list.children().last().expect("a device").rect().bottom();
        // The first device, below the page with all of them.
        (list.children()[1].rect().height, end > view.bottom())
    };
    let (roomy, tight, scrolls) = ((78.0, false), (64.0, false), (64.0, true));

    let ten: [_; WINDOWS.len()] = [
        scrolls, scrolls, scrolls, tight, tight, roomy, roomy, roomy, scrolls, tight,
    ];
    for (window, ten) in WINDOWS.into_iter().zip(ten) {
        for few in [BarSample::One, BarSample::Four] {
            let density = density(SampleState::Bar(few), window);
            assert_eq!(density, roomy, "{few:?}, {window:?}");
        }
        let density = density(SampleState::Bar(BarSample::Ten), window);
        assert_eq!(density, ten, "{window:?}");
    }
}

#[test]
fn every_state_fits_in_every_language_and_window_size() {
    let mut problems = Vec::new();
    let mut seen = vec![false; KNOWN.len()];
    let states: Vec<_> = Language::ALL
        .into_iter()
        .flat_map(|language| states(language).into_iter().map(move |it| (language, it)))
        .collect();
    let checked = per_window(|window| {
        let mut problems = Vec::new();
        let mut seen = vec![false; KNOWN.len()];
        for (language, state) in &states {
            let program = shown(&state.model, window);
            for finding in check(program.root(), window, program.theme()) {
                let known = KNOWN
                    .iter()
                    .position(|(name, rule, _)| *name == state.name && *rule == finding.rule);
                if let Some(index) = known {
                    seen[index] = true;
                    continue;
                }
                problems.push(format!(
                    "{}, {language:?}, {}x{}: {:?}: {}",
                    state.name, window.width, window.height, finding.rule, finding.what
                ));
            }
        }
        (problems, seen)
    });
    for (found, found_seen) in checked {
        problems.extend(found);
        for (all, one) in seen.iter_mut().zip(found_seen) {
            *all |= one;
        }
    }
    for ((name, rule, reason), seen) in KNOWN.iter().zip(seen) {
        if !seen {
            problems.push(format!(
                "{name}: {rule:?} is gone, remove it from KNOWN ({reason})"
            ));
        }
    }

    let more = problems.len().saturating_sub(PRINTED);
    let rest = if more > 0 {
        format!("\nand {more} more")
    } else {
        String::new()
    };
    problems.truncate(PRINTED);
    assert!(problems.is_empty(), "{}{rest}", problems.join("\n"));
}

#[test]
fn mouse_page_fits_the_width_of_the_smallest_window_with_every_rate() {
    for language in Language::ALL {
        let state = states(language)
            .into_iter()
            .find(|state| state.name == "mouse-device")
            .expect("the state mouse-device");
        let mut program = shown(&state.model, WINDOW_MIN_SIZE);
        let bar_width = program.theme().metrics.sidebar_width;
        for rate in PollingRate::ALL {
            let mut view = mouse();
            for setting in &mut view.settings {
                if let Setting::PollingRate(current) = setting {
                    *current = rate;
                }
            }
            program.dispatch(Msg::DevicesChanged(vec![view]), &mut RecordingCanvas::new());

            let root = program.root();
            let content = &root.children()[1];
            for id in root.clickable_ids() {
                let rect = root.find(id).expect("a clickable of this tree").rect();
                let left = content.find(id).map_or(0.0, |_| bar_width);
                assert!(
                    rect.x >= left && rect.right() <= WINDOW_MIN_SIZE.width,
                    "{language:?}, {rate:?}: clickable {id:?} at {rect:?}"
                );
            }
        }
    }
}

/// How many tabs the page of a device has at most.
const TABS: usize = 11;

/// Returns whether `element` is the trough of joined choices: a row that fills itself
/// with the color of the trough behind its values.
fn is_trough(element: &Element<Msg>, theme: &Theme) -> bool {
    // Its children are the values, each one line high; a tile has the same fill.
    let is_value = |child: &Element<Msg>| {
        child.children().is_empty()
            && (child.rect().height - theme.metrics.control_height).abs() < TOLERANCE
    };
    !element.children().is_empty()
        && element.children().iter().all(is_value)
        && first_fill(element, theme)
            == Some((element.rect(), Fill::Solid(theme.colors.control_pressed)))
}

/// Returns what `element` fills first, if that is how it begins to paint.
fn first_fill(element: &Element<Msg>, theme: &Theme) -> Option<(Rect, Fill)> {
    let mut canvas = RecordingCanvas::new();
    element.paint(&mut canvas, theme, &Interaction::default());
    let mut calls = canvas.calls().iter();
    // What scrolls is clipped first.
    let first = calls.find(|call| !matches!(call, DrawCall::PushClip { .. }));
    match first {
        Some(DrawCall::FillRect { rect, fill, .. }) => Some((*rect, *fill)),
        _ => None,
    }
}

/// What [`troughs`] says of a trough whose values take more than one line.
const WRAPPED: &str = "takes more than one line";

/// Collects how many troughs lie in `element` and those that take more
/// than one line or reach out of `room`: the inside of the padding of the card or the panel
/// around them, or the window where there is none.
fn troughs(element: &Element<Msg>, room: Rect, theme: &Theme, found: &mut (usize, Vec<String>)) {
    let rect = element.rect();
    let surface = Fill::Solid(theme.colors.surface);
    let room = match first_fill(element, theme) {
        Some((filled, fill)) if filled == rect && fill == surface => {
            let is_panel = element.scroll_view().is_some();
            let (spacing, metrics) = (&theme.spacing, &theme.metrics);
            if is_panel {
                rect.inset(spacing.xl, metrics.panel_end)
            } else {
                rect.inset(spacing.l, spacing.l)
            }
        }
        _ => room,
    };
    if is_trough(element, theme) {
        found.0 += 1;
        // A trough wraps only where even the whole width is too narrow, which no page is.
        if rect.height > theme.metrics.control_height + 0.01 {
            found
                .1
                .push(format!("{} {WRAPPED}", describe(element, theme)));
        }
        if !contains(room, shrunk(rect)) {
            let room = describe_rect(room);
            found
                .1
                .push(format!("{} in {room}", describe(element, theme)));
        }
    }
    // One choice that takes two lines looks like two settings: nothing but a trough right
    // above nothing but a trough.
    let lone_trough = |element: &Element<Msg>| match element.children() {
        [only] => is_trough(only, theme),
        _ => false,
    };
    for pair in element.children().windows(2) {
        if lone_trough(&pair[0]) && lone_trough(&pair[1]) && pair[1].rect().y > pair[0].rect().y {
            let [first, second] = [&pair[0], &pair[1]].map(|one| describe(one, theme));
            found
                .1
                .push(format!("{first} over {second}: one choice in two troughs"));
        }
    }
    for child in element.children() {
        troughs(child, room, theme, found);
    }
}

/// Returns the pages with every sample device, on each of its tabs. A page that looks
/// like an earlier one is left out: a device has fewer than `TABS` tabs, and selecting
/// a missing one changes nothing.
pub fn sample_pages(language: Language) -> Vec<(String, Model)> {
    let mut pages: Vec<(String, Model)> = Vec::new();
    let mut add = |name: String, model: Model| {
        if pages.iter().all(|(_, seen)| *seen != model) {
            pages.push((name, model));
        }
    };
    for state in SampleState::ALL {
        for tab in 0..TABS {
            let mut model = Model::new(Page::Main, language, Vec::new(), Preferences::default());
            app::update(&mut model, Msg::DevicesChanged(devices_in(state)));
            app::update(&mut model, Msg::SelectTab(tab));
            for step in steps_in(state) {
                app::update(&mut model, step);
            }
            if state == SampleState::KeyboardWheel {
                // No state shows what a press of the wheel does.
                let mut pressing = model.clone();
                app::update(&mut pressing, Msg::Keys(KeysMsg::ShowPressing(true)));
                add(format!("{} pressing, tab {tab}", state.name()), pressing);
            }
            add(format!("{} tab {tab}", state.name()), model);
        }
    }
    pages
}

#[test]
fn check_finds_joined_choices_wider_than_their_card() {
    let theme = Theme::dark();
    let found = |width: f32| {
        let names =
            ["a long name of a value"; 4].map(|name| (name.to_owned(), Msg::DismissProblem));
        let card = Card::new().child(Choices::new(names, 0));
        let mut root: Element<Msg> =
            Element::row(vec![Element::from(card).width(Length::Fixed(width))]);
        root.layout(
            Rect::new(0.0, 0.0, 1000.0, 400.0),
            &mut RecordingCanvas::new(),
            &theme,
        );
        let mut found = (0, Vec::new());
        troughs(
            &root,
            Rect::new(0.0, 0.0, 1000.0, 400.0),
            &theme,
            &mut found,
        );
        found
    };

    assert_eq!(found(900.0), (1, Vec::new()));
    let (count, wrapped) = found(300.0);
    assert_eq!((count, wrapped.len()), (1, 1));
    assert!(wrapped[0].ends_with(WRAPPED), "{wrapped:?}");
    // No card squeezes a trough out of itself, so one is checked against a narrower window.
    let mut root = Element::<Msg>::from(Choices::new([("a".to_owned(), Msg::DismissProblem)], 0));
    let window = Rect::new(0.0, 0.0, 1000.0, 400.0);
    root.layout(window, &mut RecordingCanvas::new(), &theme);
    let mut outside = (0, Vec::new());
    let narrow = Rect::new(0.0, 0.0, 10.0, 400.0);
    troughs(&root, narrow, &theme, &mut outside);
    assert_eq!((outside.0, outside.1.len()), (1, 1), "{outside:?}");
    assert!(!outside.1[0].ends_with(WRAPPED), "{outside:?}");
}

#[test]
fn check_finds_one_choice_in_two_troughs() {
    let theme = Theme::dark();
    let choices = |names: [&str; 2]| {
        let options = names.map(|name| (name.to_owned(), Msg::DismissProblem));
        Element::from(Choices::new(options, 0))
    };
    let found = |second: Vec<Element<Msg>>| {
        let mut rows = vec![choices(["a", "b"])];
        rows.extend(second);
        let mut root = Element::column(rows);
        let window = Rect::new(0.0, 0.0, 400.0, 400.0);
        root.layout(window, &mut RecordingCanvas::new(), &theme);
        let mut found = (0, Vec::new());
        troughs(&root, window, &theme, &mut found);
        found.1.len()
    };

    assert_eq!(found(vec![choices(["c", "d"])]), 1);
    assert_eq!(
        found(vec![Label::new("name").into(), choices(["c", "d"])]),
        0
    );
}

#[test]
fn joined_choices_take_one_line_inside_their_card_in_every_language_and_window_size() {
    let pages: Vec<_> = Language::ALL
        .into_iter()
        .flat_map(|language| {
            let named = states(language)
                .into_iter()
                .map(|state| (state.name.to_owned(), state.model));
            let all = named.chain(sample_pages(language));
            all.map(move |(name, model)| (language, name, model))
        })
        .collect();
    let checked = per_window(|window| {
        let theme = Theme::dark();
        let mut count = 0;
        let mut skipped = 0;
        // How often the presets and the times of a headset took two lines.
        let mut narrow = [0, 0];
        let mut problems = std::collections::BTreeMap::new();
        for (language, name, model) in &pages {
            let program = shown(model, window);
            let mut found = (0, Vec::new());
            // A page scrolls down, so only the sides of the window bound it.
            let room = Rect::new(0.0, 0.0, window.width, f32::INFINITY);
            troughs(program.root(), room, &theme, &mut found);
            count += found.0;
            for problem in found.1 {
                // The gallery shows one that wraps.
                if name == "gallery" && problem.ends_with(WRAPPED) {
                    skipped += 1;
                    continue;
                }
                // Levels of the DPI with two axes or five digits: as many as five have no
                // room for one line beside the two buttons.
                if name.starts_with("mouse-levels") && problem.ends_with(WRAPPED) {
                    continue;
                }
                // Beside the drawing of a headset the options of a narrow window are 444
                // wide. The names of its presets with an own one among them, and six times
                // until it switches off, have no shorter form that still tells them apart.
                let strings = language.strings();
                let may_wrap = [strings.preset_custom, strings.auto_shut_off_never]
                    .iter()
                    .position(|value| problem.contains(&format!("{value:?}")));
                if let Some(which) = may_wrap
                    && window.width < 1000.0
                    && problem.ends_with(WRAPPED)
                {
                    narrow[which] += 1;
                    continue;
                }
                let place = format!("{name}, {}x{}", window.width, window.height);
                let values = problem.split(" at (").next().unwrap_or_default().to_owned();
                problems
                    .entry((format!("{language:?}"), values))
                    .or_insert(format!("{place}: {problem}"));
            }
        }
        (count, skipped, narrow, problems)
    });
    let mut count = 0;
    let mut skipped = 0;
    let mut narrow = [0, 0];
    let mut problems = std::collections::BTreeMap::new();
    for (found, found_skipped, found_narrow, found_problems) in checked {
        count += found;
        skipped += found_skipped;
        narrow = [narrow[0] + found_narrow[0], narrow[1] + found_narrow[1]];
        for (key, place) in found_problems {
            problems.entry(key).or_insert(place);
        }
    }

    assert!(count > 0, "no joined choices found");
    assert!(skipped > 0, "the gallery shows none that wraps");
    assert!(!narrow.contains(&0), "one of them fits now: {narrow:?}");
    let list: Vec<String> = problems.into_values().collect();
    assert!(list.is_empty(), "{}", list.join("\n"));
}
