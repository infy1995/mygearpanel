//! The groups on the panel with the options of a device and on the settings: a title and the
//! controls below it, without a surface of their own.

use crate::canvas::{Canvas, TextMeasure};
use crate::element::{Align, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::Telling;
use crate::theme::{Glyph, Space, TextRole, Theme};
use crate::widget::help_button::HelpFace;
use crate::widget::{Badge, HelpButton, Label, Switch};

/// A title with its controls below it, at most
/// [`Metrics::content_max_width`](crate::theme::Metrics::content_max_width) wide. It has no
/// surface and no padding: it lies on the panel with other groups ([`Groups`]).
///
/// What a [`Card`](crate::widget::Card) has, it has too, under the same names.
#[derive(Debug)]
pub struct Group<Msg> {
    title: Option<String>,
    switch: Option<Switch<Msg>>,
    badge: Option<Badge>,
    note: Option<String>,
    help: Option<HelpButton<Msg>>,
    children: Vec<Element<Msg>>,
}

impl<Msg> Group<Msg> {
    /// Creates an empty group without a title.
    #[must_use]
    pub fn new() -> Self {
        Self {
            title: None,
            switch: None,
            badge: None,
            note: None,
            help: None,
            children: Vec::new(),
        }
    }

    /// Returns the group with `title` above its children.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Returns the group with `switch` in place of a title, for one setting that can be off.
    #[must_use]
    pub fn switch(mut self, switch: Switch<Msg>) -> Self {
        self.switch = Some(switch.as_title());
        self
    }

    /// Returns the group with a [`HelpButton`] after its title, which shows `text` in a popup
    /// while `is_open` and is told as `name`; a group without a title or a switch has no button. `on_toggle` is
    /// sent when the popup should open or close.
    #[must_use]
    pub fn help(
        mut self,
        name: impl Into<String>,
        text: impl Into<String>,
        is_open: bool,
        on_toggle: Msg,
    ) -> Self {
        self.help = Some(HelpButton::new(text, is_open, on_toggle).named(name));
        self
    }

    /// Returns the group with `badge` at the right end of the line of its title; a group
    /// without a title does not show it.
    #[must_use]
    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
        self
    }

    /// Returns the group with `text` at the right end of the line of its title, before the
    /// badge; a group without a title does not show it.
    #[must_use]
    pub fn note(mut self, text: impl Into<String>) -> Self {
        self.note = Some(text.into());
        self
    }

    /// Returns the group with `child` added below the existing children.
    #[must_use]
    pub fn child(mut self, child: impl Into<Element<Msg>>) -> Self {
        self.children.push(child.into());
        self
    }
}

impl<Msg> Default for Group<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg: 'static> From<Group<Msg>> for Element<Msg> {
    fn from(group: Group<Msg>) -> Self {
        let help = group.help;
        let children = group.children;
        let body = if let Some(switch) = group.switch {
            let title = switch.label().to_owned();
            let switch = match help {
                Some(help) => switch.help(help),
                None => switch,
            };
            let mut rows = vec![switch.into()];
            if !children.is_empty() {
                rows.push(Self::column(children).spacing(Space::S));
            }
            Self::column(rows).spacing(Space::S).told_group(title)
        } else {
            let children = Self::column(children).spacing(Space::S);
            match group.title {
                Some(title) => {
                    let line = title_line(&title, help, group.note, group.badge);
                    Self::column(vec![line, children])
                        .spacing(Space::S)
                        .key(&title)
                        .told_group(title)
                }
                None => children,
            }
        };
        body.max_width_from_theme(|theme| theme.metrics.content_max_width)
    }
}

/// Returns the line of a title: the `help` after it, the `note` and the `badge` at the
/// right end. It is as high as the help button, with or without one.
fn title_line<Msg: 'static>(
    title: &str,
    help: Option<HelpButton<Msg>>,
    note: Option<String>,
    badge: Option<Badge>,
) -> Element<Msg> {
    let title = Element::from(Label::new(title).role(TextRole::SectionTitle));
    let title = match help {
        Some(help) => Element::row(vec![title, help.into()])
            .spacing(Space::Xs)
            .align(Align::Center),
        None => title,
    };
    let note = note.map(|note| Element::from(Label::new(note).role(TextRole::Muted)));
    let end: Vec<_> = note.into_iter().chain(badge.map(Element::from)).collect();
    let mut line = vec![title.width(Length::Fill)];
    line.extend(end);
    let line = Element::row(line).spacing(Space::M).align(Align::Center);
    line.room_for(vec![Element::leaf(HelpFace {
        is_open: false,
        sign: Glyph::INFO,
    })])
}

/// The groups of a panel, one below the other,
/// [`Metrics::group_gap`](crate::theme::Metrics::group_gap) apart.
#[derive(Debug)]
pub struct Groups<Msg> {
    groups: Vec<Element<Msg>>,
}

impl<Msg> Groups<Msg> {
    /// Creates a column of `groups`, each made from a [`Group`].
    #[must_use]
    pub const fn new(groups: Vec<Element<Msg>>) -> Self {
        Self { groups }
    }
}

impl<Msg: 'static> From<Groups<Msg>> for Element<Msg> {
    fn from(groups: Groups<Msg>) -> Self {
        let mut parts = Vec::new();
        for group in groups.groups {
            if !parts.is_empty() {
                parts.push(Self::leaf(Gap));
            }
            parts.push(group);
        }
        Self::column(parts)
    }
}

/// The room between two groups.
#[derive(Debug)]
struct Gap;

impl Draw for Gap {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(0.0, theme.metrics.group_gap)
    }

    fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::widget::Slider;
    use crate::widget::test_support::{message_at, render};

    fn switch(name: &str) -> Group<u8> {
        Group::new().switch(Switch::new(name, true).on_toggle(1))
    }

    fn titled(name: &str) -> Group<u8> {
        Group::new().title(name).child(Label::new("Value"))
    }

    /// Returns where `text` was painted.
    fn place(element: impl Into<Element<u8>>, width: f32, text: &str) -> Rect {
        let (_, canvas) = render(element, Size::new(width, 600.0), None);
        let mut places = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Text {
                text: found, rect, ..
            } if found == text => Some(*rect),
            _ => None,
        });
        places.next().unwrap_or_else(|| panic!("no text {text}"))
    }

    #[test]
    fn group_has_its_title_above_its_controls_at_every_width() {
        let theme = Theme::dark();
        // The line is as high as the help button that it may have.
        let line = theme.metrics.icon_size + 2.0 * theme.spacing.xs;
        for width in [200.0, 500.0, 760.0, 1400.0] {
            let title = place(titled("Rate"), width, "Rate");
            let value = place(titled("Rate"), width, "Value");

            assert_eq!((title.x, value.x), (0.0, 0.0), "{width}");
            assert_eq!(value.y, line + theme.spacing.s, "{width}");
            assert_eq!(title.center().y, line / 2.0, "{width}");
        }
    }

    #[test]
    fn group_has_no_surface_and_no_padding() {
        let (element, canvas) = render(titled("Rate"), Size::new(300.0, 100.0), None);

        assert_eq!(canvas.fill_colors(), Vec::new());
        assert_eq!(element.rect().x, 0.0);
    }

    #[test]
    fn groups_stand_equally_far_apart_whatever_is_in_them() {
        let groups = Groups::new(vec![
            switch("A").into(),
            switch("B").into(),
            titled("C").into(),
            switch("D").child(Label::new("Time")).into(),
        ]);

        let (element, _) = render(groups, Size::new(400.0, 600.0), None);

        let groups = element.children().iter().step_by(2);
        let rects: Vec<Rect> = groups.map(Element::rect).collect();
        let gaps: Vec<f32> = rects.windows(2).map(|w| w[1].y - w[0].bottom()).collect();
        assert_eq!(gaps, [Theme::dark().metrics.group_gap; 3]);
    }

    #[test]
    fn group_is_never_wider_than_the_content() {
        let theme = Theme::dark();
        let slider = Element::from(Slider::new(1, 3, |_| 2)).width(Length::Fill);
        let groups = Groups::new(vec![
            switch("Gate").into(),
            titled("Rate").note("All keys").child(slider).into(),
        ]);

        let (element, canvas) = render(groups, Size::new(1144.0, 600.0), None);

        let widest = theme.metrics.content_max_width;
        let calls = canvas.calls().iter();
        let ends = calls.filter_map(|call| match call {
            DrawCall::Text { rect, .. } | DrawCall::FillRect { rect, .. } => Some(rect.right()),
            _ => None,
        });
        let end = ends.fold(0.0, f32::max);
        assert_eq!(end, widest);
        let switch = element.children()[0].rect();
        assert_eq!(switch.width, widest);
    }

    #[test]
    fn group_has_note_and_badge_at_the_right_end_of_the_title_line() {
        let group = || {
            Group::<u8>::new()
                .title("Microphone")
                .note("All keys")
                .badge(Badge::warning("Muted"))
        };

        let title = place(group(), 500.0, "Microphone");
        let note = place(group(), 500.0, "All keys");
        let badge = place(group(), 500.0, "Muted");

        assert!(note.x > title.right() && badge.x > note.right());
        assert!(badge.right() > 480.0, "{badge:?}");
        assert!((note.center().y - title.center().y).abs() < 1.0);
    }

    #[test]
    fn group_begins_its_controls_at_one_height_whatever_stands_beside_its_title() {
        let titled = || titled("Rate");
        let found = [
            titled(),
            titled().help("Help: Rate", "Why", false, 4),
            titled().note("All keys"),
            titled().badge(Badge::warning("Muted")),
        ]
        .map(|group| {
            let (element, _) = render(group, Size::new(400.0, 600.0), None);
            let [line, controls] = element.children() else {
                panic!("a title and its controls");
            };
            (line.rect().height, controls.rect().y)
        });

        assert_eq!(found, [found[1]; 4]);
    }

    #[test]
    fn group_has_its_help_after_its_title() {
        let group = Group::new()
            .title("Rate")
            .help("Help: Rate", "Why", false, 4);

        let (element, canvas) = render(group, Size::new(300.0, 100.0), None);

        let title = canvas.texts();
        assert_eq!(title, ["Rate"]);
        let ids = element.clickable_ids();
        let help = element.find(ids[0]).unwrap().rect();
        assert!(help.x > 0.0 && help.x < 100.0, "{help:?}");
        assert_eq!(message_at(&element, help.center()), Some(4));
    }

    #[test]
    fn group_switch_has_its_help_and_what_belongs_to_it_below() {
        let theme = Theme::dark();
        let group = || {
            Group::new()
                .switch(Switch::new("Gate", true).on_toggle(1))
                .help("Help: Rate", "Why", false, 4)
                .child(Label::new("Level"))
        };

        let (element, _) = render(group(), Size::new(400.0, 200.0), None);
        let level = place(group(), 400.0, "Level");

        assert_eq!(element.clickable_ids().len(), 2);
        assert_eq!(level.x, 0.0);
        assert_eq!(level.y, theme.metrics.control_height + theme.spacing.s);
    }

    #[test]
    fn group_keeps_the_identity_of_its_controls_by_its_title() {
        let button = || Element::from(Label::new("Go")).on_click(7).key("go");
        let found = |groups: Vec<Group<u8>>| {
            let groups = groups.into_iter().map(Element::from).collect();
            let (element, _) = render(Groups::new(groups), Size::new(400.0, 600.0), None);
            let ids = element.clickable_ids();
            element.identity(*ids.last().unwrap()).unwrap()
        };
        let group = || Group::new().title("Rate").child(button());

        assert_eq!(found(vec![group()]), found(vec![titled("New"), group()]));
    }
}
