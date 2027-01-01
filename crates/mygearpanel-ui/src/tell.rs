//! What the page says, as plain data: for a program that reads it to a user who does not
//! see it, such as a screen reader.
//!
//! Every [`Draw`](crate::element::Draw) says what it is ([`Draw::tell`](crate::element::Draw::tell)).
//! [`Program::describe`](crate::Program::describe) makes a flat [`Description`] of the page from
//! that, only when somebody asks.

use crate::element::{Draft, Identity};
use crate::geometry::{Point, Rect};
use crate::theme::Color;

/// What a part of the page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Nothing to tell, such as a background.
    Nothing,
    /// A text.
    Text,
    /// A title with its level: 1 for that of the page, 2 for that of a group.
    Heading(u8),
    /// A drawing or a chart.
    Picture,
    /// Something to click.
    Button,
    /// Something that is on or off by itself.
    Switch,
    /// One of several values, of which at most one is chosen.
    Choice,
    /// The row that [`Kind::Tab`]s stand in.
    Tabs,
    /// One tab.
    Tab,
    /// An action in a menu.
    MenuItem,
    /// A value to move between two ends.
    Slider,
    /// A number to type.
    Number,
    /// A text or a code to type.
    Field,
    /// A drawing or a bar whose parts are told one by one, such as the keys of a keyboard.
    List,
    /// One part of a drawing or a bar that a click does something with.
    Part,
}

impl Kind {
    /// Returns whether it is something to use, also while it is disabled.
    pub(crate) const fn is_control(self) -> bool {
        match self {
            Self::Nothing
            | Self::Text
            | Self::Heading(_)
            | Self::Picture
            | Self::Tabs
            | Self::List => false,
            Self::Part
            | Self::Button
            | Self::Switch
            | Self::Choice
            | Self::Tab
            | Self::MenuItem
            | Self::Slider
            | Self::Number
            | Self::Field => true,
        }
    }
}

/// The values of a slider as they are shown: 1600 DPI, not position 31.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    /// The value now.
    pub value: f64,
    /// The lowest value.
    pub min: f64,
    /// The highest value.
    pub max: f64,
    /// How far the next value is.
    pub step: f64,
}

/// What an element says of itself, see [`Draw::tell`](crate::element::Draw::tell).
#[derive(Debug, Clone, PartialEq)]
pub struct Telling {
    /// What it is.
    pub kind: Kind,
    /// Its text in full, also where the page cuts it; empty for a control without one.
    pub name: String,
    /// What it shows beside its name, e.g. "70%".
    pub value: String,
    /// The values of a slider; `None` while its value is not known.
    pub range: Option<Range>,
    /// Whether it is on, chosen or open; `None` for what shows none of that.
    pub is_on: Option<bool>,
    /// Whether it can be used.
    pub enabled: bool,
    /// Whether several of its parts can be chosen at once.
    pub several: bool,
    /// What is told one by one inside it, such as the keys of a drawing.
    pub parts: Vec<PartTelling>,
}

/// One part of what a widget draws.
#[derive(Debug, Clone, PartialEq)]
pub struct PartTelling {
    /// [`Kind::Part`] for what a click does something with, else [`Kind::Text`].
    pub kind: Kind,
    /// Its whole name, with what it shows.
    pub name: String,
    /// Where it is in the window.
    pub rect: Rect,
    /// Whether it is chosen; `None` for what shows none of that.
    pub is_on: Option<bool>,
    /// Whether the keyboard focus of the widget stands on it.
    pub has_cursor: bool,
}

impl Telling {
    /// Returns what something says that only looks nice or keeps a place.
    #[must_use]
    pub const fn nothing() -> Self {
        Self::new(Kind::Nothing)
    }

    /// Returns what a `text` says.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            name: text.into(),
            ..Self::new(Kind::Text)
        }
    }

    /// Returns what an enabled `kind` without a name says.
    #[must_use]
    pub const fn new(kind: Kind) -> Self {
        Self {
            kind,
            name: String::new(),
            value: String::new(),
            range: None,
            is_on: None,
            enabled: true,
            parts: Vec::new(),
            several: false,
        }
    }
}

/// How news are meant, see [`Element::announced`](crate::Element::announced).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// A failure: told at once.
    Urgent,
    /// Told after what is being said.
    Polite,
    /// An open question.
    Asked,
    /// Ends the polite news of the same place, and is heard only after them.
    Over,
}

/// Something that is told by itself when it appears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    /// How it is meant.
    pub tone: Tone,
    /// What is told.
    pub text: String,
    /// Which time this is, for what may happen again in the same words
    /// ([`Element::announced_times`](crate::Element::announced_times)). So a comparison of two
    /// descriptions finds it.
    pub count: u32,
}

/// Tells a [`Node`] from the others, also after the page is built again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId {
    pub(crate) at: Identity,
    /// The number of a part of the element, see [`Telling::parts`].
    pub(crate) part: Option<usize>,
}

impl NodeId {
    /// Returns it as two numbers, for an interface that has no larger ones.
    #[must_use]
    pub fn halves(self) -> [i32; 2] {
        match self.part {
            Some(part) => self.at.part(part).halves(),
            None => self.at.halves(),
        }
    }
}

/// What can be done with a [`Node`]: what [`Program::act`](crate::Program::act) takes, so nothing
/// for an element without a [key](crate::Element::key).
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says on its own what can be done"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Can {
    /// It can be clicked.
    pub click: bool,
    /// It can have the keyboard focus.
    pub focus: bool,
    /// Its value can be set to a number.
    pub number: bool,
    /// It can be typed into.
    pub text: bool,
}

/// Something to do with a [`Node`], see [`Program::act`](crate::Program::act).
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// Click it.
    Click,
    /// Click it, unless it is the chosen one already.
    Select,
    /// Give it the keyboard focus, which also brings it into view.
    Focus,
    /// Bring it into view.
    Reveal,
    /// Drop it from what is chosen, where several can be; nothing happens to what is not.
    Unselect,
    /// Set its value, one of its [`Range`]; the nearest that it can take is used.
    Number(f64),
    /// Put this text in place of the one in it.
    Text(String),
}

/// One thing that the page says.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Tells it from the others.
    pub id: NodeId,
    /// The index of the node around it.
    pub parent: Option<usize>,
    /// What it is, with its whole name and its value.
    pub telling: Telling,
    /// What its hint says beyond the name and the value.
    pub help: String,
    /// Where it is in the window.
    pub rect: Rect,
    /// The part of it in view, which a scrolling region around it cuts; `None` if all of it is
    /// out of view.
    pub seen: Option<Rect>,
    /// What can be done with it.
    pub can: Can,
    /// The digits of its value, if it takes only digits.
    pub draft: Option<Draft>,
    /// What it tells by itself.
    pub news: Option<News>,
}

/// What the page says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Description {
    /// Everything in the order of the page, a node before those in it.
    pub nodes: Vec<Node>,
    /// The node with the keyboard focus.
    pub focus: Option<NodeId>,
}

impl Description {
    /// Returns the innermost node that the user sees at `point`.
    #[must_use]
    pub fn at(&self, point: Point) -> Option<&Node> {
        // What is inside comes after what is around it, and a popup after the page.
        let mut nodes = self.nodes.iter().rev();
        let holds = |node: &&Node| node.seen.is_some_and(|seen| seen.contains(point));
        let found = nodes.find(holds)?;
        let in_list = |parent: usize| self.nodes[parent].telling.kind == Kind::List;
        if found.telling.kind != Kind::Part || !found.parent.is_some_and(in_list) {
            return Some(found);
        }
        // Of the parts of one list the mouse takes the first that holds the point; in a
        // picture it is the one on top, which comes last.
        let mut parts = self.nodes.iter();
        parts.find(|node| {
            node.parent == found.parent && node.telling.kind == Kind::Part && holds(node)
        })
    }
}

/// Where the name of an element can come from beside its own text. An empty text is none.
#[derive(Debug, Default)]
pub(crate) struct Names<'a> {
    /// The texts inside it.
    pub inside: String,
    /// The label beside it.
    pub label: Option<&'a str>,
    /// What its hint says, by lines.
    pub hint: Vec<String>,
    /// What goes before the name of a choice.
    pub group: Option<&'a str>,
    /// What goes after the name.
    pub device: Option<&'a str>,
    /// Whether the value is a text of the page, which has its unit already.
    pub has_told_value: bool,
}

/// Gives `telling` its whole name, with the unit in the name of a slider or a number moved to
/// its value. A choice is `[group, ] [device, ] own`, every other control `own [, device]`.
/// Returns what the hint says beyond the own name.
pub(crate) fn name_of(telling: &mut Telling, names: &Names<'_>) -> String {
    let is_choice = telling.kind == Kind::Choice;
    // The label beside a choice is its group.
    let label = names.label.filter(|_| !is_choice);
    let first = names.hint.first().map(String::as_str);
    let sources = [Some(&*telling.name), Some(&*names.inside), label, first];
    let own = sources
        .into_iter()
        .flatten()
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    let has_first = first == Some(own);
    let help = names.hint[usize::from(has_first)..].join("\n");
    let help = if help == own { String::new() } else { help };

    let (shown, unit) = match telling.kind {
        Kind::Slider | Kind::Number => split_unit(own),
        _ => (own, None),
    };
    let unit = unit.filter(|_| !names.has_told_value);
    let value = unit.map(|unit| with_unit(&telling.value, unit));
    let group = names.label.or(names.group).filter(|_| is_choice);
    let parts = if is_choice {
        [group, names.device, Some(shown)]
    } else {
        [Some(shown), names.device, None]
    };
    let parts = parts.into_iter().flatten();
    // A color without a word for it is named by its code, which is its value too. What is
    // typed into a field stays.
    let is_code = telling.kind != Kind::Field && telling.value == own;
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    telling.name = parts.join(", ");
    if let Some(value) = value {
        telling.value = value;
    }
    if is_code {
        telling.value.clear();
    }
    help
}

/// Splits "Noise level (%)" into the name and the unit.
fn split_unit(name: &str) -> (&str, Option<&str>) {
    let parts = name
        .strip_suffix(')')
        .and_then(|name| name.rsplit_once(" ("));
    parts.map_or((name, None), |(name, unit)| (name, Some(unit)))
}

/// Returns `value` with its `unit`, unless it has it already: "70%", but "20 ms".
pub(crate) fn with_unit(value: &str, unit: &str) -> String {
    if value.is_empty() || value.ends_with(unit) {
        value.to_owned()
    } else if unit == "%" {
        format!("{value}%")
    } else {
        format!("{value} {unit}")
    }
}

/// Returns the whole number nearest to `number` from `least` to `most`; `least` for NaN.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the number is between two whole ones"
)]
pub(crate) fn whole(number: f64, least: i32, most: i32) -> i32 {
    number.round().max(f64::from(least)).min(f64::from(most)) as i32
}

/// Returns the code of `color`, e.g. "#FF6600".
pub(crate) fn hex_of(color: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::RecordingCanvas;
    use crate::program::{InputEvent, Key};
    use crate::theme::Glyph;
    use crate::widget::{
        Banner, Button, ChoiceButton, Choices, ColorSwatch, Equalizer, Group, HelpButton, Label,
        Menu, MenuItem, NavItem, NumberField, PageHead, Slider, Switch, Tabs, Tile, Tiles, Toggles,
    };
    use crate::{Element, Program, Size, Theme};

    /// Returns what the page `view` says in a window of 400 x 300.
    fn described(view: impl Fn() -> Element<u32> + 'static) -> Description {
        program(move |_| view()).describe()
    }

    /// Returns a program whose messages are its next model.
    fn program(view: impl Fn(&u32) -> Element<u32> + 'static) -> Program<u32, u32> {
        let mut program = Program::new(0, |model: &mut u32, msg| *model = msg, view, Theme::dark());
        program.resize(Size::new(400.0, 300.0), &mut RecordingCanvas::new());
        program
    }

    /// Returns the kind, the name and the value of every node.
    fn told(description: &Description) -> Vec<(Kind, &str, &str)> {
        let tellings = description.nodes.iter().map(|node| &node.telling);
        let parts = tellings.map(|it| (it.kind, it.name.as_str(), it.value.as_str()));
        parts.collect()
    }

    fn label(text: &str) -> Element<u32> {
        Label::new(text).into()
    }

    /// A slider over 0, 10, 20 and so on up to 100, now at 70.
    fn slider() -> Element<u32> {
        let field = NumberField::new(70).on_commit(Some);
        Slider::new(7, 11, |_| 0).with_field(field, |position| {
            u32::try_from(position).unwrap_or_default() * 10
        })
    }

    fn choices() -> Element<u32> {
        Choices::new([("800".to_owned(), 1), ("1600".to_owned(), 2)], 1).into()
    }

    #[test]
    fn name_comes_from_the_label_beside_a_slider() {
        let page = described(|| Element::named(label("Sidetone"), slider()));

        assert_eq!(
            told(&page),
            [
                (Kind::Slider, "Sidetone", "70"),
                (Kind::Number, "Sidetone", "70")
            ]
        );
        let range = Range {
            value: 70.0,
            min: 0.0,
            max: 100.0,
            step: 10.0,
        };
        assert_eq!(page.nodes[0].telling.range, Some(range));
    }

    #[test]
    fn slider_with_a_field_tells_the_number_and_the_unit_of_the_field() {
        let page = described(|| {
            // 1650 is between two positions.
            let field = NumberField::new(1650).unit("DPI").on_commit(Some);
            let value_at = |position| u32::try_from(position).unwrap_or_default() * 100;
            let slider = Slider::new(16, 21, |_| 0).with_field(field, value_at);
            Element::named(label("Sensitivity"), slider)
        });

        let expected = [
            (Kind::Slider, "Sensitivity", "1650 DPI"),
            (Kind::Number, "Sensitivity", "1650 DPI"),
        ];
        assert_eq!(told(&page), expected);
        let value = page.nodes[0].telling.range.map(|range| range.value);
        assert_eq!(value, Some(1650.0));
    }

    #[test]
    fn label_beside_a_control_with_a_name_of_its_own_stays_a_text() {
        let page = described(|| Element::named(label("Sleep"), Button::secondary("Now").into()));

        assert_eq!(
            told(&page),
            [(Kind::Text, "Sleep", ""), (Kind::Button, "Now", "")]
        );
        assert!(!page.nodes[1].telling.enabled, "it has no message");
    }

    #[test]
    fn told_name_wins_over_the_label() {
        let page = described(|| {
            let slider = Element::from(Slider::new(1, 3, |_| 0)).told("Brightness (%)");
            Element::named(label("Light"), slider)
        });

        let expected = [
            (Kind::Text, "Light", ""),
            (Kind::Slider, "Brightness", "1%"),
        ];
        assert_eq!(told(&page), expected);
    }

    #[test]
    fn told_value_wins_over_the_shown_one() {
        let page = described(|| {
            let slider = Element::from(Slider::new(1, 3, |_| 0));
            slider.told("Speed (%)").told_value("Level 2 of 3")
        });

        assert_eq!(told(&page), [(Kind::Slider, "Speed", "Level 2 of 3")]);
    }

    #[test]
    fn unit_goes_from_the_name_to_the_value() {
        let row = |name: &'static str| {
            described(move || {
                let field = NumberField::new(70).on_commit(Some);
                Element::named(label(name), field.into())
            })
        };

        let (percent, time) = (row("Noise level (%)"), row("Delay (ms)"));

        assert_eq!(told(&percent), [(Kind::Number, "Noise level", "70%")]);
        assert_eq!(told(&time), [(Kind::Number, "Delay", "70 ms")]);
    }

    #[test]
    fn unit_that_the_field_shows_itself_is_told_once() {
        let page = described(|| {
            let field = Element::from(NumberField::new(70).unit("ms").on_commit(Some));
            Element::named(label("Delay (ms)"), field)
        });

        assert_eq!(told(&page), [(Kind::Number, "Delay", "70 ms")]);
    }

    #[test]
    fn choice_is_told_with_its_group_and_its_device() {
        let page = described(|| {
            let row = Element::named(label("Sensitivity (DPI)"), choices());
            let group = choices().told_group("Steps");
            Element::column(vec![row, group]).told_of("K100 (1)")
        });

        assert_eq!(
            told(&page),
            [
                (Kind::Choice, "Sensitivity (DPI), K100 (1), 800", ""),
                (Kind::Choice, "Sensitivity (DPI), K100 (1), 1600", ""),
                (Kind::Choice, "Steps, K100 (1), 800", ""),
                (Kind::Choice, "Steps, K100 (1), 1600", ""),
            ]
        );
        let are_on = page.nodes.iter().map(|node| node.telling.is_on);
        assert!(are_on.eq([Some(false), Some(true), Some(false), Some(true)]));
    }

    #[test]
    fn group_goes_before_no_other_control() {
        let page = described(|| {
            let toggles = Toggles::new().toggle("Clock", true, Some(1));
            let group = Group::new().title("Display").child(choices());
            group
                .child(Switch::new("Show it", true).on_toggle(1))
                .child(toggles)
                .child(Button::primary("Reset").on_click(1))
                .into()
        });

        assert_eq!(
            told(&page),
            [
                (Kind::Heading(2), "Display", ""),
                (Kind::Choice, "Display, 800", ""),
                (Kind::Choice, "Display, 1600", ""),
                (Kind::Switch, "Show it", ""),
                (Kind::Switch, "Clock", ""),
                (Kind::Button, "Reset", ""),
            ]
        );
    }

    #[test]
    fn button_switched_by_itself_is_no_choice() {
        let page = described(|| {
            let shift = ChoiceButton::new("Shift", true).switched().on_click(1);
            Element::named(label("Hold"), shift.into())
        });

        let expected = [(Kind::Text, "Hold", ""), (Kind::Switch, "Shift", "")];
        assert_eq!(told(&page), expected);
        assert_eq!(page.nodes[1].telling.is_on, Some(true));
    }

    #[test]
    fn switch_in_place_of_a_title_names_the_group() {
        let page = described(|| {
            let switch = Switch::new("Noise gate", true).on_toggle(1);
            Group::new().switch(switch).child(choices()).into()
        });

        let names: Vec<_> = told(&page).into_iter().map(|(_, name, _)| name).collect();
        assert_eq!(names, ["Noise gate", "Noise gate, 800", "Noise gate, 1600"]);
    }

    #[test]
    fn name_of_a_wordless_button_is_its_hint() {
        let page = described(|| {
            let button = |hint| Element::from(Button::square(Glyph::UNDO).hint(hint).on_click(1));
            let whole = button("K100\nBack to 1600").told("K100\nBack to 1600");
            let item = NavItem::glyph(Glyph::HOME, "K100").on_click(1);
            Element::column(vec![
                button("Undo\nBack to 1600"),
                whole.key("whole"),
                item.hint("K100 RGB\nConnected\nLow battery").into(),
            ])
        });

        assert_eq!(
            told(&page),
            [
                (Kind::Button, "Undo", ""),
                (Kind::Button, "K100\nBack to 1600", ""),
                (Kind::Choice, "K100 RGB", "Connected\nLow battery"),
            ]
        );
        let help = page.nodes.iter().map(|node| node.help.as_str());
        assert!(help.eq(["Back to 1600", "", ""]));
    }

    #[test]
    fn text_inside_a_control_is_not_told_again() {
        let page = described(|| {
            let help = HelpButton::new("It moves", false, 3);
            let tile = Tile::new(Glyph::UNDO, "Wave").help(help);
            Tiles::new([(tile, 1)], 1, 0).into()
        });

        // The button in the tile has a name only once a page gives it one.
        assert_eq!(
            told(&page),
            [(Kind::Choice, "Wave", ""), (Kind::Button, "It moves", "")]
        );
        assert_eq!(page.nodes[1].parent, Some(0));
    }

    #[test]
    fn help_button_in_a_switch_is_a_node_of_its_own() {
        let page = described(|| {
            let switch = Switch::new("Noise gate", true).on_toggle(1);
            let group =
                Group::new()
                    .switch(switch)
                    .help("Help: Gate", "Cuts quiet sounds", true, 2);
            Element::named(label("Microphone"), group.into())
        });

        let expected = [
            (Kind::Text, "Microphone", ""),
            (Kind::Switch, "Noise gate", ""),
            (Kind::Button, "Help: Gate", ""),
        ];
        assert_eq!(told(&page), expected);
        assert_eq!(page.nodes[2].parent, Some(1));
        assert_eq!(page.nodes[2].telling.is_on, Some(true), "it is open");
    }

    #[test]
    fn help_button_beside_a_label_that_names_a_control_stays() {
        let page = described(|| {
            let help = Element::from(HelpButton::new("", false, 1)).told("Help: Sidetone");
            let name = Element::row(vec![label("Sidetone"), help]);
            Element::named(name, Slider::new(1, 3, |_| 0).into())
        });

        let expected = [
            (Kind::Button, "Help: Sidetone", ""),
            (Kind::Slider, "Sidetone", "1"),
        ];
        assert_eq!(told(&page), expected);
    }

    /// A page with a menu that is open while the model is not 0, and asks at 2.
    fn menu_page(model: u32) -> Element<u32> {
        let menu = Menu::new(
            Button::secondary("Profile"),
            model > 0,
            u32::from(model == 0),
        );
        let menu = menu.item(MenuItem::new("Work", 5).selected(true));
        let menu = menu.item(
            MenuItem::new("Delete", 2)
                .enabled(false)
                .note("The last one"),
        );
        let menu = if model == 2 {
            let texts = Element::column(vec![label("Delete Work?"), label("It is gone then.")]);
            let keep = Button::secondary("Keep").on_click(0);
            menu.question("Work", texts, keep, Button::primary("Delete").on_click(3))
        } else {
            menu
        };
        Element::column(vec![label("Page"), menu.into()])
    }

    #[test]
    fn open_question_is_told_alone_with_its_text() {
        let mut text = RecordingCanvas::new();
        let mut program = program(|&model| menu_page(model));
        program.dispatch(2, &mut text);

        let page = program.describe();

        assert_eq!(
            told(&page),
            [
                (Kind::Nothing, "", ""),
                (Kind::Text, "Delete Work?", ""),
                (Kind::Text, "It is gone then.", ""),
                (Kind::Button, "Keep", ""),
                (Kind::Button, "Delete", ""),
            ]
        );
        let news = News {
            count: 0,
            tone: Tone::Asked,
            text: "Delete Work?\nIt is gone then.".to_owned(),
        };
        assert_eq!(page.nodes[0].news, Some(news));
        assert!(page.nodes.iter().all(|node| node.seen.is_some()));
    }

    #[test]
    fn open_menu_is_told_alone_with_its_focus() {
        let mut text = RecordingCanvas::new();
        let mut program = program(|&model| menu_page(model));
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        assert_eq!(
            program.describe().focus,
            Some(program.describe().nodes[1].id)
        );

        program.handle(InputEvent::Key(Key::Activate), &mut text);

        let page = program.describe();
        let expected = [
            (Kind::MenuItem, "Work", ""),
            (Kind::MenuItem, "Delete", "The last one"),
        ];
        assert_eq!(told(&page), expected);
        assert_eq!(page.focus, Some(page.nodes[0].id));
        assert_eq!(page.nodes[0].telling.is_on, Some(true));
        let can = |node: &Node| (node.can.click, node.can.focus, node.can.text);
        assert_eq!(can(&page.nodes[0]), (true, true, false));
        assert_eq!(can(&page.nodes[1]), (false, false, false));
    }

    #[test]
    fn element_without_a_key_offers_nothing() {
        let page = described(|| {
            let open = || label("Open").on_click(1);
            Element::column(vec![open(), open().key("open")])
        });

        let clicks: Vec<_> = page.nodes.iter().map(|node| node.can.click).collect();
        assert_eq!(clicks, [false, true]);
        assert!(!page.nodes[0].can.focus);
    }

    #[test]
    fn empty_place_tells_nothing() {
        let page = described(|| {
            let button = Element::from(Button::primary("Undo").on_click(1));
            Element::row(vec![
                button.only_place(),
                Element::spacer(),
                label(""),
                label("Text"),
            ])
        });

        assert_eq!(told(&page), [(Kind::Text, "Text", "")]);
    }

    #[test]
    fn node_keeps_its_id_after_a_rebuild() {
        let mut text = RecordingCanvas::new();
        let mut program = program(|&model| {
            let device = |name: &'static str| {
                let button = Button::primary("Open").on_click(1);
                Element::column(vec![label(name), button.into()]).key(name)
            };
            let mut devices = vec![device("K100"), device("G502")];
            // Something appears above them.
            if model > 0 {
                devices.insert(0, label("New"));
            }
            Element::column(devices)
        });
        let ids = |page: &Description| page.nodes.iter().map(|node| node.id).collect::<Vec<_>>();
        let before = ids(&program.describe());

        program.dispatch(1, &mut text);

        let after = ids(&program.describe());
        assert_eq!(after[1..], before);
        assert!(!before.contains(&after[0]));
        for (index, id) in after.iter().enumerate() {
            assert!(!after[..index].contains(id), "two nodes have one id");
        }
    }

    #[test]
    fn place_of_an_element_is_no_key() {
        let page = described(|| {
            let keyed = label("B").key(0_usize);
            Element::column(vec![label("A"), keyed]).key("page")
        });

        assert_ne!(page.nodes[0].id, page.nodes[1].id);
    }

    #[test]
    fn banner_is_news_without_its_button() {
        let page = described(|| {
            let failed = Banner::danger("It failed").action("Dismiss", 1);
            let asleep = Banner::note("It sleeps").in_panel();
            Element::column(vec![failed.into(), asleep.into()])
        });

        let news = page.nodes.iter().filter_map(|node| node.news.as_ref());
        let news: Vec<_> = news.map(|it| (it.tone, it.text.as_str())).collect();
        let expected = [(Tone::Urgent, "It failed"), (Tone::Polite, "It sleeps")];
        assert_eq!(news, expected);
    }

    #[test]
    fn head_and_tabs_are_told_in_full() {
        let page = described(|| {
            let head = PageHead::new("K100 RGB").number(2);
            let head = head.state("Connected, a very long state").shorter("On");
            let tabs = [("Keys".to_owned(), 1), ("Lighting".to_owned(), 2)];
            Element::column(vec![
                Element::from(head).width(crate::Length::Fixed(60.0)),
                Tabs::new(tabs, 1).into(),
            ])
        });

        let expected = [
            (
                Kind::Heading(1),
                "K100 RGB (2)",
                "Connected, a very long state",
            ),
            (Kind::Tabs, "", ""),
            (Kind::Tab, "Keys", ""),
            (Kind::Tab, "Lighting", ""),
        ];
        assert_eq!(told(&page), expected);
        assert_eq!(page.nodes[3].parent, Some(1));
        assert_eq!(page.nodes[3].telling.is_on, Some(true));
    }

    #[test]
    fn color_is_told_as_its_code() {
        let color = Color::from_hex(0x00ff_6600);
        let page = described(move || {
            let chosen = ColorSwatch::new(color).selected(true).on_click(1);
            Element::row(vec![chosen.into(), ColorSwatch::sample(color).into()])
        });

        let expected = [
            (Kind::Choice, "", "#FF6600"),
            (Kind::Picture, "", "#FF6600"),
        ];
        assert_eq!(told(&page), expected);
    }

    #[test]
    fn band_of_an_equalizer_is_one_node() {
        let page = described(|| {
            let equalizer = Equalizer::new(10, 1, |value| format!("{value:+} dB"));
            equalizer.band("32", 3, |_| 1).into()
        });

        assert_eq!(told(&page), [(Kind::Slider, "32", "+3 dB")]);
    }

    #[test]
    fn what_is_scrolled_away_is_told_but_not_seen() {
        let page = described(|| {
            let tall = Element::spacer().height(crate::Length::Fixed(400.0));
            Element::column(vec![label("Top"), tall, label("End")]).scrollable()
        });

        let seen: Vec<_> = page.nodes.iter().map(|node| node.seen.is_some()).collect();
        assert_eq!(seen, [true, false]);
    }

    #[test]
    fn nothing_is_seen_in_a_window_without_a_size() {
        let mut text = RecordingCanvas::new();
        let mut program = program(|_| {
            let tall = Element::spacer().height(crate::Length::Fixed(400.0));
            Element::column(vec![label("Top"), tall]).scrollable()
        });

        program.resize(Size::ZERO, &mut text);

        assert!(program.describe().nodes[0].seen.is_none());
    }

    #[test]
    fn node_at_a_point_is_not_one_scrolled_beneath_another() {
        let mut text = RecordingCanvas::new();
        let mut program = program(|_| {
            let tall = Element::spacer().height(crate::Length::Fixed(400.0));
            let high = label("High").height(crate::Length::Fixed(100.0));
            let page = Element::column(vec![high, tall]).scrollable();
            Element::column(vec![label("Head"), page.height(crate::Length::Fill)])
        });
        let page = program.describe();
        let (head, high) = (page.nodes[0].rect.center(), page.nodes[1].rect.center());
        program.handle(InputEvent::PointerMoved(high), &mut text);
        program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);

        let page = program.describe();

        assert!(page.nodes[1].rect.contains(head), "{:?}", page.nodes[1]);
        assert_eq!(page.at(head).map(|node| &*node.telling.name), Some("Head"));
    }

    #[test]
    fn revision_grows_with_a_rebuild_a_scroll_and_the_focus() {
        let mut text = RecordingCanvas::new();
        let mut program = program(|_| {
            let button = Button::primary("Open").on_click(1).into();
            Element::column(vec![
                button,
                Element::spacer().height(crate::Length::Fixed(400.0)),
            ])
        });
        let mut last = program.revision();
        let mut has_grown = |program: &Program<u32, u32>| {
            let before = std::mem::replace(&mut last, program.revision());
            program.revision() > before
        };

        program.handle(InputEvent::Key(Key::Tab), &mut text);
        assert!(has_grown(&program), "the focus");
        program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);
        assert!(has_grown(&program), "a scroll");
        program.dispatch(1, &mut text);
        assert!(has_grown(&program), "a rebuild");
        program.describe();
        assert!(!has_grown(&program), "nothing");
    }

    #[test]
    fn controls_in_a_silent_element_are_in_no_circle() {
        let page = described(|| {
            let button = Element::from(Button::primary("Open").on_click(1)).key("open");
            let silent = Element::column(vec![button]).told("Container").untold();
            Element::column(vec![silent])
        });

        let around = |index: usize| page.nodes[index].parent;
        let parents: Vec<_> = (0..page.nodes.len()).map(around).collect();
        assert!(
            parents
                .iter()
                .enumerate()
                .all(|(index, parent)| parent.is_none_or(|parent| parent < index)),
            "{:#?}",
            page.nodes
        );
    }
}
