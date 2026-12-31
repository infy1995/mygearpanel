//! The head of a page: what the page is about, in one line that stays in view.

use crate::canvas::{Canvas, TextMeasure, TextStyle};
use crate::element::{Align, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Space, TextRole, Theme};
use crate::widget::Badge;
use crate::widget::numbered_name::{NumberedName, width_of};

/// The line at the top of a page: its title, the state of what it shows, badges for what
/// needs attention, and at the right end the controls that belong to the whole page.
///
/// Give it to [`Element::under_head`] or [`Element::workbench`], which keep it in view. Where
/// the room ends the state is cut first and then the title; the badges, the number of the
/// title and what stands at the end are always whole.
#[derive(Debug)]
pub struct PageHead<Msg> {
    face: PageHeadFace,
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
                state: None,
                badges: Vec::new(),
            },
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
        self.face.state = Some(state.into());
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

impl<Msg> From<PageHead<Msg>> for Element<Msg> {
    fn from(head: PageHead<Msg>) -> Self {
        let face = Self::leaf(head.face).width(Length::Fill);
        Self::row(std::iter::once(face).chain(head.end).collect())
            .spacing(GAP)
            .align(Align::Center)
    }
}

/// The gap between the parts of a head.
const GAP: Space = Space::M;

/// What a head says, without the controls at its end.
#[derive(Debug)]
struct PageHeadFace {
    title: NumberedName,
    state: Option<String>,
    badges: Vec<Badge>,
}

impl PageHeadFace {
    fn styles(theme: &Theme) -> [TextStyle; 2] {
        [TextRole::PageTitle, TextRole::Muted].map(|role| theme.text_style(role))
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
        if let Some(state) = &self.state {
            let line = text.measure_text(state, &state_style, f32::INFINITY);
            width += gap + line.width;
            height = height.max(line.height);
        }
        for badge in &self.badges {
            let size = badge.measure(available, text, theme);
            width += gap + size.width;
            height = height.max(size.height);
        }
        Size::new(width.min(available.width), height)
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
        if let Some(text) = &self.state {
            let width = width_of(text, &state_style, canvas).min(room - title_width - gap);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::theme::Glyph;
    use crate::widget::Button;
    use crate::widget::test_support::{measure, render};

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
