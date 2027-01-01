//! The test of the keys on the tab "Keys": its drawing while it runs, and the group that
//! starts it, follows it and shows its result.

use std::collections::BTreeSet;

use mygearpanel_core::{KeyboardLayout, KeyboardPart, PartId};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::tell::Tone;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{Button, Group, Label, PartTone};
use mygearpanel_ui::{Element, Length, Space};

use crate::app::{HelpTopic, Model, Msg};
use crate::devices::DeviceView;
use crate::key_actions::key_parts;
use crate::key_names::{full_name, told_name};
use crate::key_test::{KeyTest, KeyTestMsg, can_start, listens, testable};
use crate::keyboard_page::{Drawing, keyboard_map, plain_drawing};
use crate::keys_page::drawn_keys;
use crate::setting_rows::{muted, titled_row, warning, with_help};

/// How many keys a line names.
const MOST_NAMES: usize = 6;

/// The most double presses of one key that its line keeps room for.
const MOST_DOUBLES: u32 = 99;

/// Names a key: [`full_name`] to read, [`told_name`] to hear.
type NameOf = fn(&KeyboardLayout, &KeyboardPart, &Strings) -> String;

/// Returns the drawing of the keys of `layout` during `test`, on which nothing can be picked.
pub(crate) fn drawing(
    test: &KeyTest,
    layout: &'static KeyboardLayout,
    strings: &'static Strings,
) -> Drawing {
    let parts = drawn_keys(layout, strings).map(|(id, part)| {
        if !test.testable().contains(&id) {
            return part.tone(PartTone::Dim).says(strings.key_cannot_be_tested);
        }
        if !test.tested().contains(&id) {
            return part;
        }
        let part = part
            .tone(PartTone::Tinted)
            .marked(true)
            .selected(test.down().contains(&id));
        if test.twice().contains_key(&id) {
            part.icon(Some(Glyph::WARNING))
                .says(strings.key_typed_twice)
        } else {
            part.says(strings.key_tested)
        }
    });
    plain_drawing(keyboard_map(layout, parts.collect()).told_parts())
}

/// Returns the group of the test for the keyboard `view`, drawn as `layout`: how to start it,
/// how far it is, or its result.
pub(crate) fn group(
    model: &Model,
    view: &DeviceView,
    layout: &'static KeyboardLayout,
) -> Element<Msg> {
    let strings = model.strings();
    let lines = match &model.key_test {
        None => titled_row(vec![
            muted(strings.key_test_hint).width(Length::Fill),
            start_button(model, view),
        ]),
        Some(test) => {
            let lines = TestLines {
                test,
                layout,
                strings,
            };
            if test.is_over() {
                lines.result(start_button(model, view))
            } else {
                lines.progress(listens(model))
            }
        }
    };
    with_help(
        Group::new().title(strings.key_test).child(lines),
        HelpTopic::KeyTest,
        (strings.help_for)(strings.key_test),
        help(model, view, layout),
        model.open_help,
    )
    .into()
}

fn start_button(model: &Model, view: &DeviceView) -> Element<Msg> {
    let button = Button::secondary(model.strings().start_key_test);
    let button = if can_start(model, view) {
        button.on_click(Msg::KeyTest(KeyTestMsg::Start))
    } else {
        button
    };
    // Another key than that of "End": where they share a place, a double click works once.
    Element::from(button)
        .leaves_focus_near()
        .key("start key test")
}

/// Returns the explanation of the test, with the keys of `view` that cannot be tested.
fn help(model: &Model, view: &DeviceView, layout: &'static KeyboardLayout) -> String {
    let strings = model.strings();
    let can = testable(model, view, layout);
    let dimmed = key_parts(layout).filter(|part| !can.contains(&part.id));
    let dimmed = dimmed.map(|part| full_name(layout, part, strings));
    let mut lines = vec![
        (strings.key_test_dimmed)(&listed(dimmed.collect(), strings)),
        strings.key_test_help.to_owned(),
    ];
    if view.capabilities.debounce_levels.is_some() {
        lines.push(strings.key_test_debounce_help.to_owned());
    }
    lines.join("\n")
}

/// Returns the first of `names` and how many more there are.
fn listed(mut names: Vec<String>, strings: &Strings) -> String {
    let more = names.len().saturating_sub(MOST_NAMES);
    names.truncate(MOST_NAMES);
    let names = names.join(", ");
    if more == 0 {
        names
    } else {
        format!("{names} {}", (strings.more_keys)(more))
    }
}

/// What the lines of a test that runs or is over are made from.
struct TestLines<'a> {
    test: &'a KeyTest,
    layout: &'static KeyboardLayout,
    strings: &'static Strings,
}

impl TestLines<'_> {
    /// Returns how far the test is, and what to do: another line while it does not take the
    /// keys (`listens`). Whatever is pressed, all of it keeps its height.
    fn progress(&self, listens: bool) -> Element<Msg> {
        let strings = self.strings;
        let end = Button::primary(strings.end_key_test).on_click(Msg::KeyTest(KeyTestMsg::Stop));
        let (how, paused) = (strings.key_test_how, strings.key_test_paused);
        let what = if listens { how } else { paused };
        let doubles = match self.doubles(full_name) {
            Some(text) => {
                let told = self.doubles(told_name);
                warning(&text).announced(Tone::Urgent, told)
            }
            None => muted(strings.no_double_presses),
        };
        Element::column(vec![
            self.first_line(Element::from(end).leaves_focus_near().key("end key test")),
            Element::from(Label::new(what)).room_for(vec![Label::new(how).into()]),
            doubles.room_for(vec![warning(&self.longest_doubles())]),
        ])
        .spacing(Space::S)
        .announced(Tone::Polite, Some(what.to_owned()))
    }

    /// Returns what the test found, with the button that starts another one.
    fn result(&self, start: Element<Msg>) -> Element<Msg> {
        let strings = self.strings;
        let doubles = match self.doubles(full_name) {
            Some(text) => warning(&text),
            None => Label::new(strings.no_key_typed_twice).into(),
        };
        let unseen = self.unseen(full_name);
        let unseen = unseen.map(|text| Label::new(text).into());
        let told = [
            Some(self.tested()),
            self.doubles(told_name)
                .or_else(|| Some(strings.no_key_typed_twice.to_owned())),
            self.unseen(told_name),
        ];
        let told: Vec<_> = told.into_iter().flatten().collect();
        let first = self.first_line(start);
        let (mut lines, last) = match unseen {
            Some(unseen) => (vec![first, doubles], unseen),
            None => (vec![first], doubles),
        };
        // Below the options of the keys, which are back, it would be out of view.
        lines.push(if self.test.has_new_result() {
            last.key("end of the result").kept_in_view()
        } else {
            last
        });
        Element::column(lines)
            .spacing(Space::S)
            .announced(Tone::Over, Some(told.join("\n")))
    }

    fn first_line(&self, button: Element<Msg>) -> Element<Msg> {
        let tested = Label::new(self.tested());
        titled_row(vec![Element::from(tested).width(Length::Fill), button])
    }

    fn tested(&self) -> String {
        let (tested, all) = (self.test.tested().len(), self.test.testable().len());
        (self.strings.tested_keys)(tested, all)
    }

    /// Returns the keys that typed twice and how often, if any did.
    fn doubles(&self, name_of: NameOf) -> Option<String> {
        let twice = self.test.twice();
        let names = key_parts(self.layout).filter_map(|part| {
            let count = twice.get(&part.id)?;
            let name = name_of(self.layout, part, self.strings);
            Some(format!("{name} ({count}×)"))
        });
        let names: Vec<_> = names.collect();
        (!names.is_empty()).then(|| (self.strings.double_presses)(&listed(names, self.strings)))
    }

    /// Returns the longest text of [`TestLines::doubles`].
    fn longest_doubles(&self) -> String {
        let names = self.names(self.test.testable(), full_name).into_iter();
        let mut names: Vec<_> = names
            .map(|name| format!("{name} ({MOST_DOUBLES}×)"))
            .collect();
        names.sort_by_key(|name| std::cmp::Reverse(name.chars().count()));
        (self.strings.double_presses)(&listed(names, self.strings))
    }

    /// Returns the keys that could have been pressed and were not seen, if there are any.
    fn unseen(&self, name_of: NameOf) -> Option<String> {
        let unseen = self.test.testable() - self.test.tested();
        let names = self.names(&unseen, name_of);
        (!names.is_empty()).then(|| (self.strings.no_press_seen)(&listed(names, self.strings)))
    }

    /// Returns the names of `keys` in the order of the drawing.
    fn names(&self, keys: &BTreeSet<PartId>, name_of: NameOf) -> Vec<String> {
        let parts = key_parts(self.layout).filter(|part| keys.contains(&part.id));
        parts
            .map(|part| name_of(self.layout, part, self.strings))
            .collect()
    }
}
