//! The test of the keys on the tab "Keys": its drawing while it runs, and the group that
//! starts it, follows it and shows its result.

use mygearpanel_core::{KeyboardLayout, KeyboardPart, PartId};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::tell::Tone;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{Button, Group, Label, MapPart, PartTone};
use mygearpanel_ui::{Element, Length, Space};

use crate::app::{HelpTopic, Model, Msg};
use crate::devices::DeviceView;
use crate::key_actions::key_parts;
use crate::key_names::{full_name, told_name};
use crate::key_test::{KeyTest, KeyTestMsg, Source, WheelCheck, can_start, listens, sources};
use crate::keyboard_page::{Drawing, keyboard_map, plain_drawing};
use crate::keys_page::drawn_keys;
use crate::setting_rows::{muted, titled_row, warning, with_help};

/// How many keys a line of the test names.
const MOST_NAMES: usize = 6;

/// How many a line of its explanation names, which has to fit above the button.
const MOST_NAMES_IN_HELP: usize = 3;

/// The most double presses of one key that its line keeps room for.
const MOST_DOUBLES: u32 = 99;

/// Names a key: [`full_name`] to read, [`told_name`] to hear.
type NameOf = fn(&KeyboardLayout, &KeyboardPart, &Strings) -> String;

/// Puts the names of keys into a sentence.
type Sentence = fn(&str) -> String;

/// Says how many more keys there are.
type More = fn(usize) -> String;

/// Returns the drawing of the keys of `layout` with what `test` found, on which nothing can be
/// picked.
pub(crate) fn drawing(
    test: &KeyTest,
    layout: &'static KeyboardLayout,
    strings: &'static Strings,
) -> Drawing {
    let parts = drawn_keys(layout, strings).map(|(id, part)| tested_part(test, id, part, strings));
    plain_drawing(keyboard_map(layout, parts.collect()).told_parts())
}

/// Returns `part`, the key `id` on the drawing, with what `test` found.
pub(crate) fn tested_part(
    test: &KeyTest,
    id: PartId,
    part: MapPart,
    strings: &'static Strings,
) -> MapPart {
    let source = test.source(id);
    // Nobody tells when a key comes up after the end.
    let part = part.selected(!test.is_over() && test.down().contains(&id));
    let jumps = test.wheel() == Some(id) && test.wheel_jumps().is_some();
    let part = if jumps {
        part.icon(Some(Glyph::WARNING))
            .says(strings.wheel_jumps_back)
    } else {
        part
    };
    if !test.tested().contains(&id) {
        return if source.is_some_and(Source::can_answer) {
            // A wheel that was pressed misses a turn.
            let is_pressed =
                test.wheel() == Some(id) && !test.wheel_misses().contains(&WheelCheck::Press);
            if is_pressed {
                part
            } else {
                part.says(strings.key_not_seen)
            }
        } else {
            part.tone(PartTone::Dim).says(strings.key_cannot_be_tested)
        };
    }
    let part = part.tone(PartTone::Tinted).marked(true);
    if jumps {
        part
    } else if test.twice().contains_key(&id) {
        part.icon(Some(Glyph::WARNING))
            .says(strings.key_typed_twice)
    } else if source == Some(Source::Driver) {
        part.says(strings.key_tested_by_signal)
    } else {
        part.says(strings.key_tested)
    }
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

/// Returns the explanation of the test, with the keys of `view` that are tested in another way or
/// not at all.
fn help(model: &Model, view: &DeviceView, layout: &'static KeyboardLayout) -> String {
    let strings = model.strings();
    let sources = sources(model, view, layout);
    let with = |source: Option<Source>, text: fn(&str) -> String| {
        let parts = key_parts(layout).filter(|part| sources.get(&part.id).copied() == source);
        let names: Vec<_> = parts.map(|part| full_name(layout, part, strings)).collect();
        (!names.is_empty()).then(|| text(&listed(names, MOST_NAMES_IN_HELP, strings.more_keys)))
    };
    let has_wheel = layout.has_wheel && sources.values().any(|&source| source == Source::Driver);
    // Only the volume roller and the keys beside it are drawn without being keys.
    let has_roller = !layout.scenery.is_empty();
    let has_debounce = view.capabilities.debounce_levels.is_some();
    let lines = [
        with(None, strings.keys_cannot_be_tested),
        with(Some(Source::Changed), strings.keys_not_at_default),
        with(Some(Source::Uncontrolled), strings.keys_need_control),
        with(Some(Source::Driver), strings.keys_by_signal),
        has_wheel.then(|| strings.key_test_wheel_help.to_owned()),
        has_roller.then(|| strings.key_test_no_roller.to_owned()),
        Some(strings.key_test_help.to_owned()),
        has_debounce.then(|| strings.key_test_debounce_help.to_owned()),
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// Returns what the wheel `misses`, and how to turn it if it has to be turned.
fn wheel_line(misses: &[WheelCheck], strings: &Strings) -> String {
    let line = (strings.wheel_misses)(&missing(misses, strings));
    if misses == [WheelCheck::Press] {
        line
    } else {
        format!("{line}. {}", strings.wheel_how)
    }
}

/// Returns what the wheel `misses`, in words.
fn missing(misses: &[WheelCheck], strings: &Strings) -> String {
    let words = misses.iter().map(|check| match check {
        WheelCheck::Turn => strings.wheel_turn,
        WheelCheck::TurnBack => strings.wheel_turn_back,
        WheelCheck::Press => strings.wheel_press,
    });
    words.collect::<Vec<_>>().join(", ")
}

/// Returns the first `most` of `names` and how many more there are.
fn listed(mut names: Vec<String>, most: usize, more_keys: More) -> String {
    let more = names.len().saturating_sub(most);
    names.truncate(most);
    let names = names.join(", ");
    if more == 0 {
        names
    } else {
        format!("{names} {}", more_keys(more))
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
        let misses = self.test.wheel_misses();
        let wheel = (listens && self.test.is_at_wheel() && !misses.is_empty())
            .then(|| wheel_line(&misses, strings));
        let mut longest = vec![Label::new(how).into()];
        if self.test.wheel().is_some() {
            let all = [WheelCheck::TurnBack, WheelCheck::Press];
            longest.push(Label::new(wheel_line(&all, strings)).into());
        }
        let line = Element::from(Label::new(wheel.as_deref().unwrap_or(what)))
            .announced(Tone::Polite, wheel);
        let doubles = match self.faults(full_name) {
            Some(text) => {
                let told = self.faults(told_name);
                warning(&text).announced(Tone::Urgent, told)
            }
            None => muted(strings.no_double_presses),
        };
        Element::column(vec![
            self.first_line(Element::from(end).leaves_focus_near().key("end key test")),
            line.room_for(longest),
            doubles.room_for(vec![warning(&self.longest_faults())]),
        ])
        .spacing(Space::S)
        .announced(Tone::Polite, Some(what.to_owned()))
    }

    /// Returns what the test found, with the button that starts another one.
    fn result(&self, start: Element<Msg>) -> Element<Msg> {
        let strings = self.strings;
        let doubles = match self.faults(full_name) {
            Some(text) => warning(&text),
            None => Label::new(strings.no_key_typed_twice).into(),
        };
        let told_doubles = self.faults(told_name);
        let told_doubles = told_doubles.unwrap_or_else(|| strings.no_key_typed_twice.to_owned());
        let told = [self.tested(), told_doubles].into_iter();
        let told: Vec<_> = told
            .chain(self.untested(told_name, self.strings.more_keys))
            .collect();
        // What is told stays the same, so that it is not told again.
        let more_keys = if self.test.has_new_result() {
            strings.more_keys_without_dot
        } else {
            strings.more_keys
        };
        let untested = self.untested(full_name, more_keys).into_iter();
        let mut lines = vec![self.first_line(start)];
        let mut last = doubles;
        for line in untested {
            lines.push(last);
            last = Label::new(line).into();
        }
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
        let (tested, all) = (self.test.tested().len(), self.test.total());
        (self.strings.tested_keys)(tested, all)
    }

    /// Returns the keys that typed twice and how often, and whether the wheel jumps, if any did.
    fn faults(&self, name_of: NameOf) -> Option<String> {
        let jumps = self.test.wheel_jumps().map(self.strings.wheel_jumps);
        let faults: Vec<_> = self.doubles(name_of).into_iter().chain(jumps).collect();
        (!faults.is_empty()).then(|| faults.join(". "))
    }

    /// Returns the keys that typed twice and how often, if any did. The line of a test
    /// that runs keeps its room; the result names them all.
    fn doubles(&self, name_of: NameOf) -> Option<String> {
        let twice = self.test.twice();
        let names = key_parts(self.layout).filter_map(|part| {
            let count = twice.get(&part.id)?;
            let name = name_of(self.layout, part, self.strings);
            Some(format!("{name} ({count}×)"))
        });
        let names: Vec<_> = names.collect();
        let most = if self.test.is_over() {
            usize::MAX
        } else {
            MOST_NAMES
        };
        (!names.is_empty())
            .then(|| (self.strings.double_presses)(&listed(names, most, self.strings.more_keys)))
    }

    /// Returns the longest text of [`TestLines::faults`].
    fn longest_faults(&self) -> String {
        let names = self.names(
            |part| matches!(self.test.source(part), Some(Source::Windows(_))),
            full_name,
        );
        let mut names: Vec<_> = names
            .into_iter()
            .map(|name| format!("{name} ({MOST_DOUBLES}×)"))
            .collect();
        names.sort_by_key(|name| std::cmp::Reverse(name.chars().count()));
        let doubles =
            (self.strings.double_presses)(&listed(names, MOST_NAMES, self.strings.more_keys));
        let wheel = self.test.wheel();
        let jumps = wheel.map(|_| (self.strings.wheel_jumps)(MOST_DOUBLES));
        let all: Vec<_> = std::iter::once(doubles).chain(jumps).collect();
        all.join(". ")
    }

    /// Returns a line for each reason why a key was not tested, if there are such keys.
    /// `more_keys` tells how many more gave no answer.
    fn untested(&self, name_of: NameOf, more_keys: More) -> Vec<String> {
        let (test, strings) = (self.test, self.strings);
        let is_left = |part: PartId| !test.tested().contains(&part);
        let with = |source: Option<Source>| {
            self.names(|part| is_left(part) && test.source(part) == source, name_of)
        };
        let is_unseen =
            |part: PartId| is_left(part) && test.source(part).is_some_and(Source::can_answer);
        let (unseen, more) = (self.names(is_unseen, name_of), strings.more_keys);
        let lines: [(_, Sentence, More); 4] = [
            (unseen, strings.no_press_seen, more_keys),
            (
                with(Some(Source::Changed)),
                strings.keys_not_at_default,
                more,
            ),
            (
                with(Some(Source::Uncontrolled)),
                strings.keys_need_control,
                more,
            ),
            (with(None), strings.keys_cannot_be_tested, more),
        ];
        let lines = lines.into_iter().filter(|(names, ..)| !names.is_empty());
        lines
            .map(|(names, text, more)| text(&listed(names, MOST_NAMES, more)))
            .collect()
    }

    /// Returns the names of the keys with `is_named`, in the order of the drawing. That of a
    /// wheel that did something says what it did not do.
    fn names(&self, is_named: impl Fn(PartId) -> bool, name_of: NameOf) -> Vec<String> {
        let misses = self.test.wheel_misses();
        let parts = key_parts(self.layout).filter(|part| is_named(part.id));
        let names = parts.map(|part| {
            let name = name_of(self.layout, part, self.strings);
            let is_part_tested = self.test.wheel() == Some(part.id)
                && !misses.is_empty()
                && misses != [WheelCheck::Turn, WheelCheck::Press];
            if is_part_tested {
                format!("{name} ({})", missing(&misses, self.strings))
            } else {
                name
            }
        });
        names.collect()
    }
}
