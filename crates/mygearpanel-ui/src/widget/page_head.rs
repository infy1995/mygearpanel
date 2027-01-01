//! The head of a page: what the page is about, in one line that stays in view.

use crate::canvas::{Canvas, TextMeasure, TextStyle};
use crate::element::{Align, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Space, TextRole, Theme};
use crate::widget::help_button::HelpFace;
use crate::widget::numbered_name::{NumberedName, width_of};
use crate::widget::{Badge, HelpButton};

/// The line at the top of a page: its title, the state of what it shows, badges for what
/// needs attention, and at the right end the controls that belong to the whole page.
///
/// Give it to [`Element::under_head`] or [`Element::workbench`], which keep it in view. Where
/// the room ends the state takes its next [shorter](Self::shorter) form; the last one is cut,
/// and then the title. The badges, the number of the title, the help button and what stands
/// at the end are always whole.
#[derive(Debug)]
pub struct PageHead<Msg> {
    face: PageHeadFace,
    help: Option<HelpButton<Msg>>,
    end: Option<Element<Msg>>,
}

impl<Msg> PageHead<Msg> {
    /// Creates a head that says `title` alone.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            face: PageHeadFace {
                title: NumberedName {
                    name: title.into(),
                    number: None,
                },
                states: Vec::new(),
                told_state: None,
                badges: Vec::new(),
                has_help: false,
            },
            help: None,
            end: None,
        }
    }

    /// Returns the head with `number` after the title, for things with the same name.
    #[must_use]
    pub const fn number(mut self, number: usize) -> Self {
        self.face.title.number = Some(number);
        self
    }

    /// Returns the head with the muted `state` after the title.
    #[must_use]
    pub fn state(mut self, state: impl Into<String>) -> Self {
        self.face.states = vec![state.into()];
        self
    }

    /// Returns the head with `state` in place of the state where that has no room. Call it
    /// again for one that is shorter still.
    #[must_use]
    pub fn shorter(mut self, state: impl Into<String>) -> Self {
        self.face.states.push(state.into());
        self
    }

    /// Returns the head whose state a screen reader is told as `text`.
    #[must_use]
    pub fn told_state(mut self, text: impl Into<String>) -> Self {
        self.face.told_state = Some(text.into());
        self
    }

    /// Returns the head with a [`HelpButton`] right after what it says, which shows `text` in
    /// a popup while `is_open` and sends `on_toggle`. A screen reader is told `name`.
    #[must_use]
    pub fn help(
        mut self,
        name: impl Into<String>,
        text: impl Into<String>,
        is_open: bool,
        on_toggle: Msg,
    ) -> Self {
        self.help = Some(HelpButton::new(text, is_open, on_toggle).named(name));
        self.face.has_help = true;
        self
    }

    /// Returns the head with one more `badge` after the state.
    #[must_use]
    pub fn badge(mut self, badge: Badge) -> Self {
        self.face.badges.push(badge);
        self
    }

    /// Returns the head with `end` at its right end.
    #[must_use]
    pub fn end(mut self, end: impl Into<Element<Msg>>) -> Self {
        self.end = Some(end.into());
        self
    }
}

impl<Msg: 'static> From<PageHead<Msg>> for Element<Msg> {
    fn from(head: PageHead<Msg>) -> Self {
        let face = Self::leaf(head.face);
        let face = match head.help {
            // The face is only as wide as what it says, so the button follows the words.
            Some(help) => Self::row(vec![face, help.into()])
                .spacing(HELP_GAP)
                .align(Align::Center),
            None => face,
        };
        let face = face.width(Length::Fill);
        Self::row(std::iter::once(face).chain(head.end).collect())
            .spacing(GAP)
            .align(Align::Center)
    }
}

/// The gap between the parts of a head.
const GAP: Space = Space::M;

/// The gap before the help button, which has its own room around the sign.
const HELP_GAP: Space = Space::Xs;

/// How much narrower a place may be than a text that fits: only rounding tells them apart.
const WIDTH_NOISE: f32 = 0.01;

/// What a head says, without the controls at its end.
#[derive(Debug)]
struct PageHeadFace {
    title: NumberedName,
    /// The state in its forms, from the longest to the shortest.
    states: Vec<String>,
    /// What a screen reader is told in place of them.
    told_state: Option<String>,
    badges: Vec<Badge>,
    /// Whether it leaves room for a help button after it.
    has_help: bool,
}

impl PageHeadFace {
    fn styles(theme: &Theme) -> [TextStyle; 2] {
        [TextRole::PageTitle, TextRole::Muted].map(|role| theme.text_style(role))
    }

    /// Returns the longest form of the state that fits in `room`, else the shortest, with
    /// its size.
    fn state_in(
        &self,
        room: f32,
        style: &TextStyle,
        text: &mut dyn TextMeasure,
    ) -> Option<(&str, Size)> {
        let mut last = None;
        for state in &self.states {
            let size = text.measure_text(state, style, f32::INFINITY);
            last = Some((state.as_str(), size));
            if size.width <= room + WIDTH_NOISE {
                break;
            }
        }
        last
    }
}

impl Draw for PageHeadFace {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let [title_style, state_style] = Self::styles(theme);
        let gap = theme.spacing.get(GAP);
        let mut width = self.title.width(&title_style, text);
        let mut height = text
            .measure_text(&self.title.name, &title_style, f32::INFINITY)
            .height;
        for badge in &self.badges {
            let size = badge.measure(available, text, theme);
            width += gap + size.width;
            height = height.max(size.height);
        }
        let help = if self.has_help {
            theme.spacing.get(HELP_GAP) + HelpFace::side(theme)
        } else {
            0.0
        };
        let room = (available.width - help).max(0.0);
        if let Some((_, line)) = self.state_in(room - width - gap, &state_style, text) {
            width += gap + line.width;
            height = height.max(line.height);
        }
        Size::new(width.min(room), height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let [title_style, state_style] = Self::styles(theme);
        let gap = theme.spacing.get(GAP);
        let sizes = self.badges.iter();
        let badges: Vec<Size> = sizes
            .map(|badge| badge.measure(rect.size(), canvas, theme))
            .collect();
        let badges_width: f32 = badges.iter().map(|size| gap + size.width).sum();
        let room = (rect.width - badges_width).max(0.0);
        let title_width = self.title.width(&title_style, canvas).min(room);
        let title = Rect {
            width: title_width,
            ..rect
        };
        self.title.paint(title, &title_style, canvas, theme);

        let mut x = title.right();
        let left = room - title_width - gap;
        if let Some((text, line)) = self.state_in(left, &state_style, canvas) {
            let width = line.width.min(left);
            // Without room for more than the ellipsis it says nothing.
            if width > width_of("…", &state_style, canvas) {
                let line = Rect {
                    x: x + gap,
                    width,
                    ..rect
                };
                canvas.text_trimmed(text, line, &state_style);
                x = line.right();
            }
        }
        for (badge, size) in self.badges.iter().zip(badges) {
            let y = rect.y + (rect.height - size.height) / 2.0;
            let place = Rect::new(x + gap, y, size.width, size.height);
            badge.paint(place, canvas, theme, state);
            x = place.right();
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        // The longest form of the state, also where a shorter one is shown.
        let state = self.told_state.as_ref().or(self.states.first());
        let state = state.map(String::as_str);
        let badges = self.badges.iter().map(Badge::told_text);
        let value: Vec<_> = state.into_iter().chain(badges).collect();
        Telling {
            name: self.title.whole(),
            value: value.join(", "),
            ..Telling::new(Kind::Heading(1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::theme::Glyph;
    use crate::widget::Button;
    use crate::widget::test_support::{measure, message_at, render};

    const NAME: &str = "Arctis Nova 7 Wireless";
    const STATE: &str = "Not connected";

    fn head() -> PageHead<u8> {
        PageHead::new(NAME).state(STATE)
    }

    fn badges(head: PageHead<u8>) -> PageHead<u8> {
        head.badge(Badge::warning("Low battery, 15%"))
            .badge(Badge::quiet(Glyph::MIC_OFF, "Muted"))
    }

    /// Returns the texts of `head` in `width` with their places.
    fn texts(head: PageHead<u8>, width: f32) -> Vec<(String, Rect)> {
        let (_, canvas) = render(head, Size::new(width, 56.0), None);
        let texts = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Text { text, rect, .. } => Some((text.clone(), *rect)),
            _ => None,
        });
        texts.collect()
    }

    /// Returns how wide `head` is by itself.
    fn whole(head: PageHead<u8>) -> f32 {
        measure(&head.into()).width
    }

    #[test]
    fn head_shows_the_title_the_state_and_the_badges_in_one_line_with_equal_gaps() {
        let theme = Theme::dark();
        let (element, canvas) = render(badges(head()), Size::new(700.0, 56.0), None);

        let styles: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Text { style, .. } => Some(*style),
                _ => None,
            })
            .collect();
        assert_eq!(styles[0], theme.text_style(TextRole::PageTitle));
        assert_eq!(styles[1], theme.text_style(TextRole::Muted));

        let texts = texts(badges(head()), 700.0);
        let [name, state, ..] = &texts[..] else {
            panic!("{texts:?}");
        };
        let fills: Vec<Rect> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!((name.0.as_str(), name.1.x), (NAME, 0.0));
        assert_eq!(
            (state.0.as_str(), state.1.x),
            (STATE, name.1.right() + 12.0)
        );
        assert_eq!(fills[0].x, state.1.right() + 12.0);
        assert_eq!(fills[1].x, fills[0].right() + 12.0);
        assert_eq!([fills[0].center().y, fills[1].center().y], [28.0; 2]);
        assert_eq!(element.children()[0].rect().center().y, 28.0);
        assert_eq!(whole(badges(head())), fills[1].right());
    }

    #[test]
    fn head_cuts_the_state_first_and_then_the_title_but_never_a_badge() {
        let all = whole(badges(head()));
        let name_alone = whole(PageHead::new(NAME));
        let state = whole(head()) - name_alone;
        let sizes = |width| {
            let texts = texts(badges(head()), width);
            let of = |text: &str| texts.iter().find(|it| it.0 == text).map(|it| it.1.width);
            (of(NAME).unwrap(), of(STATE))
        };
        let badge_texts = |width| {
            let texts = texts(badges(head()), width);
            let end = texts.last().unwrap().1.right();
            let badges = texts[texts.len() - 2..].iter();
            (badges.map(|it| it.1.width).collect::<Vec<_>>(), end)
        };

        let (_, state_width) = sizes(all);
        for width in [all - 1.0, all - 30.0] {
            let missing = all - width;
            let cut = state_width.unwrap() - missing;
            assert_eq!(sizes(width), (name_alone, Some(cut)), "{width}");
        }
        // The state is gone, and its gap with it.
        assert_eq!(sizes(all - state), (name_alone, None));
        assert_eq!(sizes(all - state - 50.0), (name_alone - 50.0, None));
        for width in [all - 30.0, all - state, all - state - 50.0] {
            let (widths, end) = badge_texts(width);
            assert_eq!(widths, badge_texts(all).0, "{width}");
            // The padding of the badge ends the line.
            assert_eq!(end, width - 8.0, "{width}");
        }
    }

    #[test]
    fn head_takes_the_longest_form_of_the_state_that_fits_before_its_help_button() {
        const FORMS: [&str; 3] = [
            "Not answering · last 36% · press any key",
            "Not answering · press any key",
            "Not answering",
        ];
        let away = || {
            let head = PageHead::new(NAME).state(FORMS[0]);
            let head = head.shorter(FORMS[1]).shorter(FORMS[2]);
            head.help("Help", "It is asleep", false, 1)
        };
        // Returns the state, and how far the button is from it and from the end.
        let shown = |width: f32| {
            let texts = texts(away().end(Button::secondary("Add").on_click(2)), width);
            let (element, _) = render(
                away().end(Button::secondary("Add").on_click(2)),
                Size::new(width, 56.0),
                None,
            );
            let help = element.children()[0].children()[1].rect();
            assert_eq!(message_at(&element, help.center()), Some(1), "{width}");
            let end = element.children()[1].rect();
            assert!(help.right() + 12.0 <= end.x + 0.01, "{width}");
            assert_eq!(texts[0].0, NAME);
            let state = texts[1].clone();
            assert!((help.x - state.1.right() - 4.0).abs() < 0.01, "{width}");
            state.0
        };
        let end = measure(&Button::secondary("Add").on_click(2_u8).into()).width + 12.0;
        let needs = FORMS.map(|form| {
            let head = PageHead::new(NAME).state(form).help("", "", false, 1);
            whole(head) + end
        });

        assert_eq!(shown(1000.0), FORMS[0]);
        for (index, need) in needs.into_iter().enumerate() {
            assert_eq!(shown(need), FORMS[index]);
            assert_eq!(shown(need - 1.0), FORMS[(index + 1).min(2)]);
        }
    }

    #[test]
    fn head_cuts_the_title_before_its_number() {
        let numbered = || PageHead::new(NAME).number(2).state(STATE);
        let title = whole(PageHead::new(NAME).number(2));

        assert_eq!(texts(numbered(), title)[0].0, format!("{NAME} (2)"));

        let cut = texts(numbered(), title - 40.0);
        let [name, number] = &cut[..] else {
            panic!("{cut:?}");
        };
        assert_eq!((name.0.as_str(), name.1.x), (NAME, 0.0));
        assert_eq!(number.0, "(2)");
        assert_eq!(number.1.x, name.1.right() + 4.0);
        assert_eq!(number.1.right(), title - 40.0);
    }

    #[test]
    fn head_keeps_its_end_whole_at_the_right_edge() {
        let button = || Button::secondary("Add").on_click(1);
        let width = measure(&button().into()).width;

        for room in [700.0, 200.0] {
            let (element, _) = render(head().end(button()), Size::new(room, 56.0), None);
            let [face, end] = element.children() else {
                panic!("{element:?}");
            };
            assert_eq!((end.rect().width, end.rect().right()), (width, room));
            assert_eq!(end.rect().center().y, 28.0);
            assert_eq!(face.rect().right(), end.rect().x - 12.0);
        }
    }
}
