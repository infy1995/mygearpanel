//! The tab with what helps to type and to play: the pairs of keys that a keyboard
//! stores, and how it filters double presses.
//!
//! Each card is there only for what the keyboard has. The drawing is the menu of the
//! pairs: the card below it shows the one picked there and is always as tall as its
//! tallest content. Only a choice there is sent to the keyboard.

use mygearpanel_core::{
    DebounceLevel, KeyPair, KeyboardLayout, KeyboardPart, PairRule, PartId, PartKind, PartLabel,
    Setting,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Banner, Button, Card, Label, Span, SpanRow, Steps, Tile, Tiles};
use mygearpanel_ui::{Align, Element, Length, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::devices::{DeviceView, PairChange};
use crate::key_actions::key_parts;
use crate::keyboard_page::{
    PickingMap, TabState, button_when, help_button, keyboard_map, map_part, part_label,
    settings_notice,
};
use crate::pair_pick::{PairPick, PairsMsg, PickedKeys, Refusal, ShownPair, ShownPairs};
use crate::setting_rows::{device_page, titled_row, warning, with_help};

/// The rules in the order of their tiles.
const RULES: [PairRule; 4] = [
    PairRule::Latest,
    PairRule::First,
    PairRule::Second,
    PairRule::Neither,
];

/// The keys of the number pad, whose labels are on other keys too.
const NUMBER_PAD: std::ops::RangeInclusive<u8> = 84..=99;

/// When two keys are held on the picture of a rule, as parts of its width: one goes
/// down before the other and up after it. First the one, then the other is earlier.
const EARLIER_AND_LATER: [[(f32, f32); 2]; 2] =
    [[(0.0, 0.45), (0.15, 0.3)], [(0.54, 1.0), (0.69, 0.84)]];

/// What the tab shows besides what the keyboard reports.
#[derive(Debug, Clone)]
pub(crate) struct TypingState {
    /// The pairs of keys, once they are read.
    pub pairs: Option<ShownPairs>,
    /// Which of them is picked.
    pub pick: PairPick,
    /// The debounce level, once it is known.
    pub debounce: Option<DebounceLevel>,
}

/// Returns the drawing on which pairs of keys are made, if the keyboard `view` stores
/// any.
pub(crate) fn pairs_layout(view: &DeviceView) -> Option<&'static KeyboardLayout> {
    view.capabilities.key_pairs.and(view.layout)
}

/// Returns the debounce level that the keyboard `view` reported.
pub(crate) fn debounce(view: &DeviceView) -> Option<DebounceLevel> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::Debounce(level) => Some(*level),
        _ => None,
    })
}

/// Returns whether the keyboard `view` has anything for the tab.
pub(crate) fn has_typing_tab(view: &DeviceView) -> bool {
    pairs_layout(view).is_some() || view.capabilities.debounce_levels.is_some()
}

/// Returns the tab of the keyboard `view`.
pub(crate) fn typing_tab(
    view: &DeviceView,
    state: &TypingState,
    tab: TabState<'_>,
    strings: &'static Strings,
) -> Element<Msg> {
    let mut cards = Vec::new();
    if let Some(layout) = pairs_layout(view) {
        let page = PairsPage {
            view,
            layout,
            pairs: state.pairs.as_ref(),
            pick: state.pick,
            help: tab.help,
            strings,
        };
        cards.extend([page.drawing_card(), page.pick_card()]);
    }
    if let Some(levels) = view.capabilities.debounce_levels {
        cards.push(debounce_card(
            view,
            state.debounce,
            levels,
            tab.help,
            strings,
        ));
    }
    let notice = settings_notice(view, tab.app_runs, strings).or_else(|| {
        let are_off = state.pairs.is_some() && view.pairs_on == Some(false);
        are_off.then(|| Banner::note(strings.pairs_are_off))
    });
    device_page(cards, notice)
}

/// Returns the tile called `name` for `rule` of the pair of keys with these short
/// `labels`: when each key is held, and below that which one works.
pub(crate) fn rule_tile(rule: PairRule, labels: [&str; 2], name: &str) -> Tile<Msg> {
    let mut held = [Vec::new(), Vec::new()];
    for (earlier, [(start, end), (from, to)]) in EARLIER_AND_LATER.into_iter().enumerate() {
        held[earlier].push(Span::new(start, end));
        held[1 - earlier].push(Span::new(from, to));
    }
    let works = working(rule).into_iter();
    let works = works.map(|(key, start, end)| Span::new(start, end).text(labels[key]));
    let [first, second] = held;
    let rows = vec![
        SpanRow::new(first).name(labels[0]),
        SpanRow::new(second).name(labels[1]),
        SpanRow::new(works.collect()).result(),
    ];
    Tile::spans(rows, name)
}

/// Returns which key of a pair with `rule` works from when to when on its picture: the
/// first (0) or the second one (1).
fn working(rule: PairRule) -> Vec<(usize, f32, f32)> {
    let mut works = Vec::new();
    for (earlier, times) in EARLIER_AND_LATER.into_iter().enumerate() {
        let later = 1 - earlier;
        let [(start, end), (from, to)] = times;
        let winner = match rule {
            PairRule::Latest => Some(later),
            PairRule::First => Some(0),
            PairRule::Second => Some(1),
            PairRule::Neither => None,
        };
        if winner == Some(earlier) {
            works.push((earlier, start, end));
        } else {
            works.push((earlier, start, from));
            works.extend(winner.map(|key| (key, from, to)));
            works.push((earlier, to, end));
        }
    }
    works
}

/// Returns the name of `part` in a sentence: a label that is short to fit on a key is
/// spelled out, and one that is on two keys says which of them it is.
fn full_name(layout: &KeyboardLayout, part: &KeyboardPart, strings: &Strings) -> String {
    let label = match part_label(part.label, strings) {
        "Prt" => "Print Screen",
        "Scr" => "Scroll Lock",
        "Pau" => "Pause",
        "Caps" => "Caps Lock",
        "Back" => "Backspace",
        "Num" => "Num Lock",
        "Ent" => "Enter",
        label => label,
    };
    if NUMBER_PAD.contains(&part.id.0) {
        return format!("Num {label}");
    }
    let mut parts = key_parts(layout);
    let twin = parts.find(|other| {
        other.id != part.id && other.label == part.label && !NUMBER_PAD.contains(&other.id.0)
    });
    match twin {
        Some(twin) if part.place.x < twin.place.x => (strings.left_key)(label),
        Some(_) => (strings.right_key)(label),
        None => label.to_owned(),
    }
}

/// Returns the card with how strictly the keyboard `view` filters double presses, with
/// one bar for each of its `levels`. No bar is filled while the `level` is unknown.
fn debounce_card(
    view: &DeviceView,
    level: Option<DebounceLevel>,
    levels: u8,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let position = level.map_or(0, |level| usize::from(level.get() - DebounceLevel::MIN));
    let steps = Steps::new(position, usize::from(levels), move |position| {
        let level = u8::try_from(position).unwrap_or(levels);
        let level = DebounceLevel::new(level.saturating_add(DebounceLevel::MIN));
        let level = level.unwrap_or(DebounceLevel::LOWEST);
        Msg::ApplySetting(key, Setting::Debounce(level))
    })
    .chosen(level.is_some())
    .enabled(view.can_change());
    let row = titled_row(vec![
        muted(strings.debounce_faster),
        steps.into(),
        muted(strings.debounce_safer),
    ]);
    let card = Card::new().title(strings.debounce).child(row);
    with_help(card, HelpTopic::Debounce, strings.debounce_help, help).into()
}

/// Everything the cards of the pairs are made from.
#[derive(Clone, Copy)]
struct PairsPage<'a> {
    view: &'a DeviceView,
    layout: &'static KeyboardLayout,
    /// `None` until they are read.
    pairs: Option<&'a ShownPairs>,
    pick: PairPick,
    help: Option<HelpTopic>,
    strings: &'static Strings,
}

impl PairsPage<'_> {
    /// Returns whether something can be picked and chosen.
    const fn is_enabled(&self) -> bool {
        self.view.can_change() && self.pairs.is_some()
    }

    /// Returns the card with the drawing of the keys, with a dot on those in a pair,
    /// and one button for each pair.
    fn drawing_card(&self) -> Element<Msg> {
        let is_paired = |key| self.pairs.is_some_and(|pairs| pairs.with(key).is_some());
        let parts = key_parts(self.layout).map(|part| {
            map_part(part, self.strings)
                .marked(is_paired(part.id))
                .selected(self.pairs.is_some() && self.pick.has(part.id))
        });
        let map = PickingMap {
            map: keyboard_map(self.layout, parts.collect()),
            cursor: self.pick.cursor(),
            has_pick: self.pick.keys() != PickedKeys::None || self.pick.refusal().is_some(),
            enabled: self.is_enabled(),
        };
        let map = map.view("pairs", |pick| Msg::Pairs(PairsMsg::Pick(pick)));
        // No title of the card: in a wide window that would stand beside the drawing.
        let help = help_button(HelpTopic::KeyPairs, self.strings.key_pairs_help, self.help);
        let title = Label::new(self.strings.key_pairs).role(TextRole::SectionTitle);
        let title = Element::row(vec![title.into(), help.into()]).spacing(Space::Xs);
        Card::new()
            .child(title.align(Align::Center))
            .child(map)
            .child(self.pair_buttons())
            .into()
    }

    /// Returns one button for each pair, or that there is none.
    fn pair_buttons(&self) -> Element<Msg> {
        let all = self.pairs.map_or(&[][..], ShownPairs::all);
        let mut row: Vec<_> = all.iter().map(|&pair| self.pair_button(pair)).collect();
        if self.pairs.is_some() && row.is_empty() {
            row.push(muted(self.strings.no_key_pairs));
        }
        let button = Button::secondary(self.strings.key_pairs);
        Element::wrapping_row(row)
            .spacing(Space::S)
            .room_for(vec![button.into()])
    }

    fn pair_button(&self, pair: ShownPair) -> Element<Msg> {
        let [first, second] = pair.keys;
        let is_picked = self.pick.has(first) && self.pick.has(second);
        let name = self.pair_name(pair.keys);
        let button = if is_picked {
            Button::primary(name)
        } else {
            Button::secondary(name)
        };
        let button = if self.is_enabled() {
            button.on_click(Msg::Pairs(PairsMsg::PickPair(pair.keys)))
        } else {
            button
        };
        Element::from(button).key(format!("pair {} {}", first.0, second.0))
    }

    /// Returns the card with what the picked pair does, or what to do to pick one.
    fn pick_card(&self) -> Element<Msg> {
        let strings = self.strings;
        let shown = match (self.pairs, self.pick.keys(), self.pick.refusal()) {
            (None, ..) if self.view.connection.is_none() => {
                centered(vec![muted(strings.pairs_not_read_asleep)])
            }
            // The view does not tell whether they are still being read.
            (None, ..) if self.view.can_change() => {
                centered(vec![muted(strings.pairs_not_read_open_again)])
            }
            (None, ..) => centered(vec![muted(strings.pairs_not_read)]),
            (Some(_), _, Some(refusal)) => centered(vec![muted(&self.reason(refusal))]),
            (Some(_), PickedKeys::None, None) => centered(vec![muted(strings.pick_two_keys)]),
            (Some(_), PickedKeys::One(key), None) => centered(vec![
                Label::new(self.name(key))
                    .role(TextRole::SectionTitle)
                    .into(),
                muted(strings.pick_second_key),
            ]),
            (Some(pairs), PickedKeys::Pair(keys), None) => match pairs.of(keys) {
                Some(ShownPair { keys, rule: None }) => self.broken_pair(keys),
                Some(ShownPair { keys, rule }) => self.pair(keys, rule),
                None => self.pair(keys, None),
            },
        };
        // The tallest content: a stored pair.
        let sample = self.pair([PartId(0); 2], Some(PairRule::Latest));
        Card::new().child(shown.room_for(vec![sample])).into()
    }

    /// Returns the choices for the pair of `keys`. It has `rule` if it is stored.
    fn pair(&self, keys: [PartId; 2], rule: Option<PairRule>) -> Element<Msg> {
        let strings = self.strings;
        let mut rows = vec![
            self.pair_title(keys, strings.while_both_are_held, rule.is_some()),
            self.rule_tiles(keys, rule),
            warning(strings.pair_warning),
        ];
        if rule.is_some() && self.view.pairs_on.is_none() {
            rows.push(muted(strings.pairs_may_be_off));
        }
        Element::column(rows).spacing(Space::M)
    }

    /// Returns what is told of the pair of `keys` that is stored only in part.
    fn broken_pair(&self, keys: [PartId; 2]) -> Element<Msg> {
        let title = self.pair_title(keys, "", true);
        Element::column(vec![title, warning(self.strings.pair_stored_in_part)]).spacing(Space::M)
    }

    /// Returns the names of `keys` with `text` after them, and the button that takes
    /// them apart if they are `stored`.
    fn pair_title(&self, keys: [PartId; 2], text: &str, is_stored: bool) -> Element<Msg> {
        let [first, second] = keys;
        let separate = Msg::ChangeKeyPair(self.view.key, PairChange::Separate(first, second));
        let button = button_when(self.is_enabled(), self.strings.separate_keys, separate);
        let name = Label::new(self.pair_name(keys)).role(TextRole::SectionTitle);
        titled_row(vec![
            name.into(),
            muted(text).width(Length::Fill),
            if is_stored {
                button
            } else {
                button.only_place()
            },
        ])
    }

    /// Returns the tiles with what can work while both `keys` are held, with `chosen`
    /// chosen.
    fn rule_tiles(&self, keys: [PartId; 2], chosen: Option<PairRule>) -> Element<Msg> {
        let strings = self.strings;
        let [first, second] = keys;
        let labels = self.short_names(keys);
        let labels = labels.each_ref().map(String::as_str);
        let tiles = RULES.map(|rule| {
            let name = match rule {
                PairRule::Latest => strings.pair_latest.to_owned(),
                PairRule::First => (strings.pair_always)(labels[0]),
                PairRule::Second => (strings.pair_always)(labels[1]),
                PairRule::Neither => strings.pair_neither.to_owned(),
            };
            let pair = KeyPair {
                first,
                second,
                rule,
            };
            let msg = Msg::ChangeKeyPair(self.view.key, PairChange::Set(pair));
            (rule_tile(rule, labels, &name), msg)
        });
        let chosen = RULES.iter().position(|&rule| Some(rule) == chosen);
        Tiles::new(tiles, RULES.len(), chosen.unwrap_or(usize::MAX))
            .enabled(self.is_enabled())
            .once_per_press()
            .into()
    }

    /// Returns why the last click picked nothing.
    fn reason(&self, refusal: Refusal) -> String {
        let strings = self.strings;
        match refusal {
            Refusal::Full => {
                let most = self.view.capabilities.key_pairs.unwrap_or_default();
                (strings.no_room_for_pairs)(most)
            }
            Refusal::Key(key) => {
                let part = self.part(key);
                // Fn and the media keys have no record of their own.
                let is_plain = part.is_some_and(|part| {
                    part.kind == PartKind::Key && matches!(part.label, PartLabel::Printed(_))
                });
                let why = if is_plain {
                    strings.key_does_something_else
                } else {
                    strings.key_cannot_be_paired
                };
                why(&self.name(key))
            }
        }
    }

    fn part(&self, key: PartId) -> Option<&'static KeyboardPart> {
        key_parts(self.layout).find(|part| part.id == key)
    }

    /// Returns the name of `key` in a sentence.
    fn name(&self, key: PartId) -> String {
        let part = self.part(key);
        part.map_or_else(String::new, |part| {
            full_name(self.layout, part, self.strings)
        })
    }

    fn pair_name(&self, [first, second]: [PartId; 2]) -> String {
        (self.strings.key_pair)(&self.name(first), &self.name(second))
    }

    /// Returns what the drawing shows on `keys`, which fits on the tiles, or their
    /// names if that is the same on both.
    fn short_names(&self, keys: [PartId; 2]) -> [String; 2] {
        let labels = keys.map(|key| {
            let part = self.part(key);
            part.map_or("", |part| part_label(part.label, self.strings))
        });
        if labels[0] == labels[1] {
            keys.map(|key| self.name(key))
        } else {
            labels.map(str::to_owned)
        }
    }
}

fn muted(text: &str) -> Element<Msg> {
    Label::new(text).role(TextRole::Muted).into()
}

/// Returns `line` in the middle of the place it gets.
fn centered(line: Vec<Element<Msg>>) -> Element<Msg> {
    let ends = |mut line: Vec<Element<Msg>>| {
        line.insert(0, Element::spacer());
        line.push(Element::spacer());
        line
    };
    let line = titled_row(ends(line));
    Element::column(ends(vec![line]))
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::PartName;
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;
    use mygearpanel_i18n::Language;

    use super::*;

    #[test]
    fn working_key_follows_the_rule_in_both_orders() {
        // First the first key is held longer, then the second one.
        for (rule, expected) in [
            (PairRule::Latest, vec![0, 1, 0, 1, 0, 1]),
            (PairRule::First, vec![0, 1, 0, 1]),
            (PairRule::Second, vec![0, 1, 0, 1]),
            (PairRule::Neither, vec![0, 0, 1, 1]),
        ] {
            let works = working(rule);

            let keys: Vec<_> = works.iter().map(|&(key, ..)| key).collect();
            assert_eq!(keys, expected, "{rule:?}");
        }
        // The one that always works is not interrupted.
        assert_eq!(working(PairRule::First)[0], (0, 0.0, 0.45));
        assert_eq!(working(PairRule::Second)[3], (1, 0.54, 1.0));
    }

    #[test]
    fn full_name_is_different_for_every_key() {
        let strings = Language::English.strings();
        let name = |part: &KeyboardPart| full_name(&LAYOUT, part, strings);
        let name_of = |key| key_parts(&LAYOUT).find(|it| it.id == PartId(key)).map(name);

        let mut names: Vec<_> = key_parts(&LAYOUT).map(name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
        for (key, expected) in [
            (0xE0, "Left Ctrl"),
            (0xE4, "Right Ctrl"),
            (0xE3, "Win"),
            (89, "Num 1"),
            (30, "1"),
            (72, "Pause"),
        ] {
            assert_eq!(name_of(key).as_deref(), Some(expected));
        }
        let mute = key_parts(&LAYOUT).find(|it| it.label == PartLabel::Named(PartName::Mute));
        assert_eq!(mute.map(name).as_deref(), Some(strings.part_mute));
    }
}
