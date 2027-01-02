//! The test of the keys on the tab "Keys": its drawing while it runs, and the group that
//! starts it, follows it and shows its result.

use mygearpanel_core::{KeyboardLayout, KeyboardPart, PartId, PartLabel, PartName};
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
    let jumps = test.wheel_jumps(id).is_some();
    let part = if jumps {
        part.icon(Some(Glyph::WARNING))
            .says(strings.turn_jumps_heard)
    } else {
        part
    };
    if !test.tested().contains(&id) {
        let (did, misses) = test.wheel_checks(id);
        return if !source.is_some_and(Source::can_answer) {
            part.tone(PartTone::Dim).says(strings.key_cannot_be_tested)
        } else if jumps {
            part
        } else if did.is_empty() {
            part.says(strings.key_not_seen)
        } else {
            part.says(&(strings.turn_misses)(&in_words(&misses, strings)))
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
    let has_roller = sources.values().any(|&source| source == Source::Roller);
    let has_wheel = layout.has_wheel && sources.values().any(|&source| source == Source::Driver);
    let has_play = key_parts(layout).any(|part| part.label == PartLabel::Named(PartName::Play));
    let extras: Vec<_> = [
        (has_wheel || has_roller, strings.key_test_wheel_help),
        (has_roller, strings.key_test_roller_help),
        (
            has_roller && !layout.is_unlit_tried,
            strings.key_test_untried_help,
        ),
        (has_play, strings.key_test_play_help),
    ]
    .into_iter()
    .filter_map(|(is_said, sentence)| is_said.then_some(sentence))
    .collect();
    // One paragraph, as the smallest window has no room for more.
    let extras = (!extras.is_empty()).then(|| extras.join(" "));
    let has_debounce = view.capabilities.debounce_levels.is_some();
    let lines = [
        with(None, strings.keys_cannot_be_tested),
        with(Some(Source::Changed), strings.keys_not_at_default),
        with(Some(Source::Uncontrolled), strings.keys_need_control),
        with(Some(Source::Driver), strings.keys_by_signal),
        extras,
        Some(strings.key_test_help.to_owned()),
        has_debounce.then(|| strings.key_test_debounce_help.to_owned()),
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// Returns what the wheel or the roller `name` did and what it `misses`, and how to turn it if it
/// has to be turned.
fn wheel_line(name: &str, did: &[WheelCheck], misses: &[WheelCheck], strings: &Strings) -> String {
    let mut line = (strings.turn_seen)(name, &in_words(did, strings));
    if !misses.is_empty() {
        let missing = (strings.turn_missing)(&in_words(misses, strings));
        line = format!("{line} {missing}");
    }
    if misses.iter().any(|check| *check != WheelCheck::Press) {
        line = format!("{line} {}", strings.turn_how);
    }
    line
}

/// Returns `checks` in words.
fn in_words(checks: &[WheelCheck], strings: &Strings) -> String {
    let words = checks.iter().map(|check| word_of(*check, strings));
    words.collect::<Vec<_>>().join(", ")
}

const fn word_of(check: WheelCheck, strings: &Strings) -> &'static str {
    match check {
        WheelCheck::Right => strings.turn_right,
        WheelCheck::Left => strings.turn_left,
        WheelCheck::Press => strings.turn_press,
        WheelCheck::Quieter => strings.turn_quieter,
        WheelCheck::Louder => strings.turn_louder,
    }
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
        let what = if listens {
            self.how()
        } else {
            strings.key_test_paused
        };
        let wheel = self.wheel_now().filter(|_| listens);
        let line = Element::from(Label::new(wheel.as_deref().unwrap_or(what)))
            .announced(Tone::Polite, wheel);
        let doubles = match self.faults(full_name, true) {
            Some(text) => {
                // Without the count of the jumps, so that not each of them is told.
                let told = self.faults(told_name, false);
                warning(&text).announced(Tone::Urgent, told)
            }
            None => muted(strings.no_double_presses),
        };
        Element::column(vec![
            self.first_line(Element::from(end).leaves_focus_near().key("end key test")),
            // In a column each stands at the top of its room, so that no line moves.
            Element::column(vec![line]).room_for(self.longest_lines()),
            Element::column(vec![doubles]).room_for(vec![warning(&self.longest_faults())]),
        ])
        .spacing(Space::S)
        .announced(Tone::Polite, Some(what.to_owned()))
    }

    /// Returns what the test found, with the button that starts another one.
    fn result(&self, start: Element<Msg>) -> Element<Msg> {
        let strings = self.strings;
        let doubles = match self.faults(full_name, true) {
            Some(text) => warning(&text),
            None => Label::new(strings.no_key_typed_twice).into(),
        };
        let told_doubles = self.faults(told_name, true);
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

    /// Returns what to do before any key was pressed, and how to end the test.
    fn how(&self) -> &'static str {
        let mut parts = key_parts(self.layout);
        if parts.any(|part| self.test.source(part.id) == Some(Source::Roller)) {
            self.strings.key_test_how_with_roller
        } else {
            self.strings.key_test_how
        }
    }

    /// Returns what the wheel or the roller that was used last did and misses, or how to begin with
    /// the roller once it is next; `None` if there is nothing to say of them.
    fn wheel_now(&self) -> Option<String> {
        let (test, strings) = (self.test, self.strings);
        let last = key_parts(self.layout).find(|part| test.at_wheel() == Some(part.id));
        let last = last.map(|part| (part, test.wheel_checks(part.id)));
        let misses_any = last
            .as_ref()
            .is_some_and(|(_, (_, misses))| !misses.is_empty());
        if !misses_any && test.is_roller_next() {
            return Some(strings.roller_quiet_first.to_owned());
        }
        let (part, (did, misses)) = last.filter(|(_, (did, _))| !did.is_empty())?;
        let name = full_name(self.layout, part, strings);
        Some(wheel_line(&name, &did, &misses, strings))
    }

    /// Returns the texts that can need the most room in the line of what to do.
    fn longest_lines(&self) -> Vec<Element<Msg>> {
        let strings = self.strings;
        let wheels = key_parts(self.layout).filter_map(|part| {
            let (did, misses) = self.test.wheel_checks(part.id);
            let all = [did, misses].concat();
            let (first, others) = all.split_first()?;
            let name = full_name(self.layout, part, strings);
            Some(wheel_line(&name, &[*first], others, strings))
        });
        let fixed = [self.how(), strings.roller_quiet_first].map(str::to_owned);
        let lines = fixed.into_iter().chain(wheels);
        lines.map(|line| Label::new(&line).into()).collect()
    }

    /// Returns the keys that typed twice and how often, and which wheel or roller jumps, if any
    /// did; how often it did only with `has_jumps`.
    fn faults(&self, name_of: NameOf, has_jumps: bool) -> Option<String> {
        let jumps = key_parts(self.layout).filter_map(|part| {
            let count = self.test.wheel_jumps(part.id)?;
            let text = self.jumps(part, name_of)?;
            Some(if has_jumps {
                format!("{text} ({count}×)")
            } else {
                text
            })
        });
        let faults: Vec<_> = self.doubles(name_of).into_iter().chain(jumps).collect();
        (!faults.is_empty()).then(|| faults.join(". "))
    }

    /// Says that `part` jumps between its two ways; `None` if it is no wheel and no roller.
    fn jumps(&self, part: &KeyboardPart, name_of: NameOf) -> Option<String> {
        let name = name_of(self.layout, part, self.strings);
        let [one, other] = self.test.wheel_ways(part.id)?;
        let [one, other] = [one, other].map(|way| word_of(way, self.strings));
        Some((self.strings.turn_jumps)(&name, one, other))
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
        let jumps = key_parts(self.layout)
            .filter(|part| self.test.source(part.id).is_some_and(Source::can_answer))
            .filter_map(|part| {
                Some(format!(
                    "{} ({MOST_DOUBLES}×)",
                    self.jumps(part, full_name)?
                ))
            });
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
    /// wheel or a roller that did something says what it did not do.
    fn names(&self, is_named: impl Fn(PartId) -> bool, name_of: NameOf) -> Vec<String> {
        let parts = key_parts(self.layout).filter(|part| is_named(part.id));
        let names = parts.map(|part| {
            let name = name_of(self.layout, part, self.strings);
            let (did, misses) = self.test.wheel_checks(part.id);
            if did.is_empty() || misses.is_empty() {
                name
            } else {
                format!("{name} ({})", in_words(&misses, self.strings))
            }
        });
        names.collect()
    }
}
