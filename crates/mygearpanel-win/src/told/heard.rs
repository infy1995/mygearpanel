//! What a page tells by itself: found by comparing it with what the user heard already.

use mygearpanel_ui::tell::{Description, Kind, Node, NodeId, Tone};

use super::provider::has_value;

/// Something to tell the programs that listen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Event {
    /// Read `text`: after what is being said, or, if it is urgent, whatever comes meanwhile.
    Say { text: String, is_urgent: bool },
    /// The keyboard focus is on this node now.
    Focus(NodeId),
    /// The value or the state of this node is another one, or is as before although the user
    /// changed it.
    Changed(NodeId),
    /// The value of this node is another one, and Windows knows it as a part of the name.
    Renamed(NodeId),
}

/// What the user heard of the page so far. Empty while nobody listens.
#[derive(Debug, Default)]
pub(super) struct Heard {
    focus: Option<Focus>,
    /// The main heading. Another one is another page.
    page: Option<(NodeId, String)>,
    news: Vec<Said>,
    /// Those of an open menu, which has no main heading and is told alone: what was told of the
    /// page behind it stays heard.
    menu: Vec<Said>,
}

#[derive(Debug, PartialEq)]
struct Focus {
    node: NodeId,
    value: String,
    is_on: Option<bool>,
}

/// One of the news that was told.
#[derive(Debug)]
struct Said {
    news: Place,
    /// Whether the main heading stands in its place. So it is about a device, not about the
    /// page, and stays heard while another page is open.
    is_of_head: bool,
    /// Whether its place was gone since. An end that comes later is none of the user's then.
    was_gone: bool,
}

/// Something that the page tells by itself, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    node: NodeId,
    tone: Tone,
    text: String,
    count: u32,
}

impl Heard {
    /// Forgets where the focus is: the user comes from another window and hears it again.
    pub(super) fn forget_focus(&mut self) {
        self.focus = None;
    }

    /// Takes note of `page` and returns what of it is new: what it tells by itself before the
    /// focus, so a question is heard before its answer.
    pub(super) fn events(&mut self, page: &Description) -> Vec<Event> {
        let (mut events, has_failed) = self.news(page);
        let node = page.nodes.iter().find(|node| Some(node.id) == page.focus);
        let focus = node.map(|node| Focus {
            node: node.id,
            value: node.telling.value.clone(),
            is_on: node.telling.is_on,
        });
        if let Some(now) = &focus {
            let before = self.focus.as_ref();
            if before.is_none_or(|before| before.node != now.node) {
                events.push(Event::Focus(now.node));
            } else if before != Some(now) || has_failed {
                events.push(Event::Changed(now.node));
                let is_other = before.is_some_and(|before| before.value != now.value);
                if is_other && node.is_some_and(|node| !has_value(node.telling.kind)) {
                    events.push(Event::Renamed(now.node));
                }
            }
        }
        self.focus = focus;
        events
    }

    /// Returns the news of `page`, and whether a failure is among them.
    fn news(&mut self, page: &Description) -> (Vec<Event>, bool) {
        let heading = page
            .nodes
            .iter()
            .position(|node| node.telling.kind == Kind::Heading(1));
        let name = heading.map(|at| (page.nodes[at].id, page.nodes[at].telling.name.clone()));
        let (heard, is_same_page) = if name.is_some() {
            self.menu.clear();
            let is_same_page = self.page == name;
            self.page = name;
            (&mut self.news, is_same_page)
        } else {
            (&mut self.menu, true)
        };
        let around_heading = around(page, heading);
        let now: Vec<Place> = page.nodes.iter().filter_map(told_by).collect();

        heard.retain_mut(|said| {
            let is_there = now.iter().any(|it| it.node == said.news.node);
            said.was_gone |= !is_there;
            match said.news.tone {
                Tone::Polite => said.is_of_head || is_same_page,
                Tone::Urgent | Tone::Asked | Tone::Over => now.contains(&said.news),
            }
        });
        let mut urgent = Vec::new();
        let mut polite = Vec::new();
        for news in now {
            let at = heard.iter().position(|it| it.news.node == news.node);
            if let Some(at) = at
                && heard[at].news == news
            {
                heard[at].was_gone = false;
                continue;
            }
            let before = at.map(|at| heard.swap_remove(at));
            if news.tone == Tone::Over {
                if before.is_some_and(|before| before.is_of_head || !before.was_gone) {
                    polite.push(news.text);
                }
                continue;
            }
            let texts = match news.tone {
                Tone::Urgent => &mut urgent,
                _ => &mut polite,
            };
            texts.push(news.text.clone());
            heard.push(Said {
                is_of_head: around_heading.contains(&news.node),
                was_gone: false,
                news,
            });
        }
        let has_failed = !urgent.is_empty();
        let say = |text, is_urgent| Event::Say { text, is_urgent };
        let mut events: Vec<_> = urgent.into_iter().map(|text| say(text, true)).collect();
        if !polite.is_empty() {
            // In one piece: of several, only the last one would be read.
            events.push(say(polite.join("\n"), false));
        }
        (events, has_failed)
    }
}

/// Returns the node `at` and those around it.
fn around(page: &Description, at: Option<usize>) -> Vec<NodeId> {
    let nodes = std::iter::successors(at, |&at| page.nodes[at].parent);
    nodes.map(|at| page.nodes[at].id).collect()
}

/// Returns what `node` tells by itself: its news, or the explanation that it opened, which is
/// told like a question: each time anew.
fn told_by(node: &Node) -> Option<Place> {
    let (tone, text, count) = match &node.news {
        Some(news) => (news.tone, &news.text, news.count),
        None if node.telling.kind == Kind::Button && node.telling.is_on == Some(true) => {
            (Tone::Asked, &node.help, 0)
        }
        None => return None,
    };
    (!text.is_empty()).then(|| Place {
        node: node.id,
        tone,
        text: text.clone(),
        count,
    })
}

#[cfg(test)]
mod tests {
    use mygearpanel_ui::widget::{
        Banner, Button, HelpButton, Label, Menu, MenuItem, PageHead, Slider, Switch,
    };
    use mygearpanel_ui::{Element, InputEvent, Key, Program, RecordingCanvas, Size, Theme};

    use super::*;

    /// Returns what a page says whose head is `head` and which shows `parts` below it, after
    /// `tabs` presses of Tab.
    fn page<Parts: IntoIterator<Item = Element<u8>>>(
        head: impl Fn() -> Element<u8> + 'static,
        parts: impl Fn() -> Parts + 'static,
        tabs: usize,
    ) -> Description {
        let view = move |(): &()| {
            let parts = [head().key("head")].into_iter().chain(parts());
            Element::column(parts.collect())
        };
        let mut text = RecordingCanvas::new();
        let mut program = Program::new((), |(): &mut (), _| (), view, Theme::dark());
        program.resize(Size::new(600.0, 600.0), &mut text);
        for _ in 0..tabs {
            program.handle(InputEvent::Key(Key::Tab), &mut text);
        }
        program.describe()
    }

    /// Returns what the page of the mouse says that shows `part`.
    fn mouse(part: impl Fn() -> Option<Element<u8>> + 'static) -> Description {
        page(|| PageHead::new("Mouse").into(), part, 0)
    }

    /// Returns what the page of the mouse says whose head tells `text`.
    fn mouse_that_tells(tone: Tone, text: &'static str) -> Description {
        let head = move || {
            let head = Element::from(PageHead::new("Mouse"));
            head.announced(tone, Some(text.to_owned()))
        };
        page(head, || None, 0)
    }

    fn settings() -> Description {
        page(|| PageHead::new("Settings").into(), || None, 0)
    }

    fn failure(times: u32) -> Element<u8> {
        let banner = Banner::danger("Not changed.").announced_times(times);
        Element::from(banner).key("failure")
    }

    fn notice() -> Element<u8> {
        Element::from(Banner::warning("Another app runs.")).key("notice")
    }

    fn recording(tone: Tone, text: &str) -> Element<u8> {
        let line = Element::from(Label::new(text)).announced(tone, None);
        line.key("recording")
    }

    fn polite(text: &str) -> Event {
        Event::Say {
            text: text.to_owned(),
            is_urgent: false,
        }
    }

    fn urgent(text: &str) -> Event {
        Event::Say {
            text: text.to_owned(),
            is_urgent: true,
        }
    }

    #[test]
    fn new_failure_is_told_once() {
        let mut heard = Heard::default();
        assert_eq!(heard.events(&mouse(|| None)), []);

        assert_eq!(
            heard.events(&mouse(|| Some(failure(1)))),
            [urgent("Not changed.")]
        );
        assert_eq!(heard.events(&mouse(|| Some(failure(1)))), []);
    }

    #[test]
    fn repeated_failure_is_told_again() {
        let mut heard = Heard::default();
        heard.events(&mouse(|| Some(failure(1))));

        assert_eq!(
            heard.events(&mouse(|| Some(failure(2)))),
            [urgent("Not changed.")]
        );
        heard.events(&mouse(|| None));
        assert_eq!(
            heard.events(&mouse(|| Some(failure(2)))),
            [urgent("Not changed.")]
        );
    }

    #[test]
    fn tab_and_back_repeats_no_notice() {
        let mut heard = Heard::default();
        let told = [polite("Another app runs.")];
        assert_eq!(heard.events(&mouse(|| Some(notice()))), told);

        assert_eq!(heard.events(&mouse(|| None)), []);
        assert_eq!(heard.events(&mouse(|| Some(notice()))), []);
        assert_eq!(heard.events(&settings()), []);
        assert_eq!(heard.events(&mouse(|| Some(notice()))), told);
    }

    #[test]
    fn return_is_told_only_after_a_silence_that_was_heard() {
        let silent = || mouse_that_tells(Tone::Polite, "Mouse: not answering.");
        let back = || mouse_that_tells(Tone::Over, "Mouse: connected");
        let mut heard = Heard::default();
        assert_eq!(heard.events(&back()), []);

        assert_eq!(heard.events(&silent()), [polite("Mouse: not answering.")]);
        assert_eq!(heard.events(&settings()), []);
        assert_eq!(heard.events(&silent()), []);
        assert_eq!(heard.events(&settings()), []);
        assert_eq!(heard.events(&back()), [polite("Mouse: connected")]);
        assert_eq!(heard.events(&back()), []);
    }

    #[test]
    fn open_menu_makes_nothing_of_the_page_new() {
        let menu = |is_open, asks| {
            page(
                || PageHead::new("Mouse").into(),
                move || {
                    let menu = Menu::new(Button::secondary("Profile"), is_open, 1);
                    let mut menu = menu.item(MenuItem::new("Delete", 2));
                    if asks {
                        let [keep, delete] =
                            ["Keep", "Delete"].map(|name| Button::secondary(name).on_click(3));
                        menu = menu.question(7, Label::new("Delete it?"), keep, delete);
                    }
                    [failure(1), notice(), menu.into()]
                },
                0,
            )
        };
        let mut heard = Heard::default();
        let news = [urgent("Not changed."), polite("Another app runs.")];
        assert_eq!(heard.events(&menu(false, false)), news);

        for _ in 0..2 {
            assert_eq!(heard.events(&menu(true, false)), []);
            assert_eq!(heard.events(&menu(true, true)), [polite("Delete it?")]);
            assert_eq!(heard.events(&menu(true, true)), []);
        }
        assert_eq!(heard.events(&menu(false, false)), []);
    }

    #[test]
    fn recording_is_told_when_it_starts_and_when_it_ends() {
        let runs = || mouse(|| Some(recording(Tone::Polite, "Recording")));
        let over = || mouse(|| Some(recording(Tone::Over, "Recording ended")));
        let mut heard = Heard::default();

        for _ in 0..2 {
            assert_eq!(heard.events(&runs()), [polite("Recording")]);
            assert_eq!(heard.events(&over()), [polite("Recording ended")]);
        }
    }

    #[test]
    fn recording_left_with_its_tab_has_no_late_end() {
        let mut heard = Heard::default();
        heard.events(&mouse(|| Some(recording(Tone::Polite, "Recording"))));
        heard.events(&mouse(|| None));

        let over = mouse(|| Some(recording(Tone::Over, "Recording ended")));

        assert_eq!(heard.events(&over), []);
    }

    #[test]
    fn opened_help_is_told_each_time() {
        let help = |is_open| {
            let button = move || HelpButton::new("It sleeps.", is_open, 1).named("Help: Sleep");
            mouse(move || Some(button().into()))
        };
        let mut heard = Heard::default();
        assert_eq!(heard.events(&help(false)), []);

        for _ in 0..2 {
            assert_eq!(heard.events(&help(true)), [polite("It sleeps.")]);
            assert_eq!(heard.events(&help(true)), []);
            assert_eq!(heard.events(&help(false)), []);
        }
    }

    #[test]
    fn question_is_told_with_its_first_focus() {
        let question = || {
            let answer = Button::primary("Keep").on_click(1).into();
            let question = Element::column(vec![Label::new("Delete it?").into(), answer]);
            Some(question.announced(Tone::Asked, None).key("question"))
        };
        let asked = page(|| PageHead::new("Mouse").into(), question, 1);
        let mut heard = Heard::default();
        heard.events(&mouse(|| None));

        let focus = asked.focus.unwrap();

        let expected = [polite("Delete it?"), Event::Focus(focus)];
        assert_eq!(heard.events(&asked), expected);
    }

    #[test]
    fn refused_change_tells_the_value_again() {
        let sleep = |times: Option<u32>| {
            let parts = move || {
                let sleep = Element::from(Slider::new(1, 5, |_| 1)).told("Sleep");
                [Some(sleep.key("sleep")), times.map(failure)]
                    .into_iter()
                    .flatten()
            };
            page(|| PageHead::new("Mouse").into(), parts, 1)
        };
        let mut heard = Heard::default();
        let focus = sleep(None).focus.unwrap();
        assert_eq!(heard.events(&sleep(None)), [Event::Focus(focus)]);

        let refused = heard.events(&sleep(Some(1)));

        assert_eq!(refused, [urgent("Not changed."), Event::Changed(focus)]);
        assert_eq!(heard.events(&sleep(Some(1))), []);
    }

    #[test]
    fn value_that_is_a_part_of_the_name_renames() {
        let bar = |battery: &'static str| {
            let part = move || {
                let item = Element::from(Button::secondary("Mouse").on_click(1));
                [item.told_value(battery).key("item")]
            };
            page(|| PageHead::new("Settings").into(), part, 1)
        };
        let focus = bar("85%").focus.unwrap();
        let mut heard = Heard::default();
        heard.events(&bar("85%"));

        let renamed = [Event::Changed(focus), Event::Renamed(focus)];
        assert_eq!(heard.events(&bar("84%")), renamed);
        assert_eq!(heard.events(&bar("")), renamed, "the battery is gone");
    }

    #[test]
    fn focus_that_stays_is_silent() {
        let sidetone = |is_on| {
            let part = move || [Element::from(Switch::new("Sidetone", is_on).on_toggle(1))];
            page(|| PageHead::new("Mouse").into(), part, 1)
        };
        let focus = sidetone(false).focus.unwrap();
        let mut heard = Heard::default();
        assert_eq!(heard.events(&sidetone(false)), [Event::Focus(focus)]);

        assert_eq!(heard.events(&sidetone(false)), []);
        assert_eq!(heard.events(&sidetone(true)), [Event::Changed(focus)]);
        heard.forget_focus();
        assert_eq!(heard.events(&sidetone(true)), [Event::Focus(focus)]);
    }
}
