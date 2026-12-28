//! The tab "Snap Tap": the pairs of keys that a keyboard stores, of which not both work.
//!
//! One card shows one pair: a scene of its two keys, which follows the keyboard and plays
//! an example of a choice, and the choices. The drawing of the keyboard is there only
//! while a new pair is chosen. Only a choice there is sent to the keyboard.

use std::time::Duration;

use mygearpanel_core::{KeyPair, KeyboardLayout, KeyboardPart, PairRule, PartId};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    Banner, Button, Card, Label, PairExample, PairScene, PairTexts, Span, SpanRow, Tile, Tiles,
};
use mygearpanel_ui::{Align, Element, Length, Replay, ScanCode, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::devices::{DeviceView, PairChange};
use crate::key_actions::key_parts;
use crate::key_names::{full_name, is_typing_key, key_part};
use crate::keyboard_page::{
    PickingMap, TabState, button_when, help_button, keyboard_map, map_part, part_label,
    settings_notice,
};
use crate::pair_pick::{NewPair, PairPick, PairsMsg, PickedKeys, ShownPair, ShownPairs};
use crate::scan_codes::scan_code_of;
use crate::setting_rows::{centered, device_page, muted, warning};
use crate::stored_works::stored_keys_of;

/// The rules in the order of their tiles.
const RULES: [PairRule; 4] = [
    PairRule::Latest,
    PairRule::First,
    PairRule::Second,
    PairRule::Neither,
];

/// When two keys are held on the picture of a rule, as parts of its width: one goes
/// down before the other and up after it. First the one, then the other is earlier.
const EARLIER_AND_LATER: [[(f32, f32); 2]; 2] =
    [[(0.0, 0.45), (0.15, 0.3)], [(0.54, 1.0), (0.69, 0.84)]];

/// How long the example of a rule takes, with a moment at its end in which no key is held.
const EXAMPLE_TIME: Duration = Duration::from_millis(1400);

/// How much longer the first half of a picture is in the example.
const EXAMPLE_PART: f32 = 2.0;

/// What the tab shows besides what the keyboard reports.
#[derive(Debug, Clone)]
pub(crate) struct SnapTapState {
    /// The pairs of keys, once they are read.
    pub pairs: Option<ShownPairs>,
    /// Which of them is shown, and what is picked for a new one.
    pub pick: PairPick,
    /// The number of the example to play, if the user asked for one of the pair that is
    /// shown.
    pub example: Option<u64>,
}

/// Returns the drawing on which pairs of keys are made, if the keyboard `view` stores
/// any.
pub(crate) fn pairs_layout(view: &DeviceView) -> Option<&'static KeyboardLayout> {
    view.capabilities.key_pairs.and(view.layout)
}

/// Returns whether the keyboard `view` has anything for the tab.
pub(crate) fn has_snap_tap_tab(view: &DeviceView) -> bool {
    pairs_layout(view).is_some()
}

/// Returns the tab of the keyboard `view`.
pub(crate) fn snap_tap_tab(
    view: &DeviceView,
    state: &SnapTapState,
    tab: TabState<'_>,
    strings: &'static Strings,
) -> Element<Msg> {
    let layout = pairs_layout(view);
    let page = layout.map(|layout| PairsPage {
        view,
        layout,
        pairs: state.pairs.as_ref(),
        pick: state.pick,
        help: tab.help,
        strings,
    });
    let cards = page.iter().map(PairsPage::card).collect();
    let notice = settings_notice(view, tab.app_runs, strings).or_else(|| {
        let are_off = state.pairs.is_some() && view.pairs_on == Some(false);
        are_off.then(|| Banner::note(strings.pairs_are_off))
    });
    let replay = state.example.map(|number| Replay {
        number,
        length: EXAMPLE_TIME,
    });
    device_page(cards, notice).replay(replay)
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

/// Returns the scene of a pair of keys with these short `labels` on them, which are
/// called `names` in a sentence. While no key is held, it also says what both give
/// together if `rule` is that neither works: the keyboard sends nothing then, as if no key
/// were held.
pub(crate) fn pair_scene(
    labels: [String; 2],
    names: [&str; 2],
    rule: Option<PairRule>,
    strings: &Strings,
) -> PairScene {
    let [first, second] = names;
    let hold_neither = (strings.pair_hold_neither)(first, second);
    let texts = PairTexts {
        hold: if rule == Some(PairRule::Neither) {
            hold_neither.clone()
        } else {
            (strings.pair_hold)(first, second)
        },
        works: names.map(strings.pair_gets),
        both: (strings.pair_gets_both)(first, second),
        neither: strings.pair_gets_nothing.to_owned(),
    };
    PairScene::new(labels, texts).room_for_text(hold_neither)
}

/// Returns the example of `rule` on the scene of a pair: the first half of its picture.
fn example_of(rule: PairRule) -> PairExample {
    let [first, second] = EARLIER_AND_LATER[0];
    let time = |(start, end): (f32, f32)| start * EXAMPLE_PART..end * EXAMPLE_PART;
    let works = working_half(rule, 0).into_iter();
    PairExample {
        held: [time(first), time(second)],
        works: works
            .map(|(key, start, end)| (key, time((start, end))))
            .collect(),
    }
}

/// Returns which key of a pair with `rule` works from when to when on its picture: the
/// first (0) or the second one (1).
fn working(rule: PairRule) -> Vec<(usize, f32, f32)> {
    let halves = 0..EARLIER_AND_LATER.len();
    halves.flat_map(|half| working_half(rule, half)).collect()
}

/// Returns the same for the half of the picture in which this key is `earlier`.
fn working_half(rule: PairRule, earlier: usize) -> Vec<(usize, f32, f32)> {
    let [(start, end), (from, to)] = EARLIER_AND_LATER[earlier];
    let winner = match rule {
        PairRule::Latest => Some(1 - earlier),
        PairRule::First => Some(0),
        PairRule::Second => Some(1),
        PairRule::Neither => None,
    };
    if winner == Some(earlier) {
        return vec![(earlier, start, end)];
    }
    let mut works = vec![(earlier, start, from)];
    works.extend(winner.map(|key| (key, from, to)));
    works.push((earlier, to, end));
    works
}

/// Everything the card is made from.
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

    /// Returns the card. The drawing of the keys is there only while a new pair is
    /// chosen.
    fn card(&self) -> Element<Msg> {
        // No title of the card: in a wide window that would stand beside the scene.
        let help = help_button(HelpTopic::SnapTap, self.strings.snap_tap_help, self.help);
        let title = Label::new(self.strings.snap_tap_title).role(TextRole::SectionTitle);
        let title = Element::row(vec![title.into(), help.into()]).spacing(Space::Xs);
        let card = Card::new().child(title.align(Align::Center));
        let Some(pairs) = self.pairs else {
            return card.child(self.not_read()).into();
        };
        if let Some(new) = self.pick.new_pair() {
            return card
                .child(self.head(pairs, None))
                .child(self.drawing(pairs, new))
                .child(self.choosing(pairs, new))
                .into();
        }
        let Some(shown) = self.pick.shown_in(pairs) else {
            return card
                .child(muted(self.strings.no_key_pairs))
                // In a row, so the button keeps the width of its label.
                .child(Element::row(vec![self.new_pair_button(true)]))
                .into();
        };
        let mut card = card.child(self.head(pairs, Some(shown)));
        if pairs.is_full() {
            let most = self.view.capabilities.key_pairs.unwrap_or_default();
            card = card.child(muted(&(self.strings.no_room_for_pairs)(most)));
        }
        let shown = match shown.rule {
            Some(_) => self.stored_pair(shown),
            None => centered(vec![warning(self.strings.pair_stored_in_part)])
                .room_for(vec![self.stored_pair(shown)]),
        };
        card.child(shown).into()
    }

    /// Returns why no pair can be shown yet.
    fn not_read(&self) -> Element<Msg> {
        let strings = self.strings;
        muted(if self.view.connection.is_none() {
            strings.pairs_not_read_asleep
        } else if self.view.can_change() {
            // The view does not tell whether they are still being read.
            strings.pairs_not_read_open_again
        } else {
            strings.pairs_not_read
        })
    }

    /// Returns one button for each of the `pairs` and the one for a new pair. At the
    /// right end is the button that takes the `shown` pair apart, or gives up choosing.
    fn head(&self, pairs: &ShownPairs, shown: Option<ShownPair>) -> Element<Msg> {
        let buttons = pairs.all().iter();
        let mut row: Vec<_> = buttons
            .map(|&pair| self.pair_button(pair, shown == Some(pair)))
            .collect();
        if !pairs.is_full() {
            row.push(self.new_pair_button(shown.is_none()));
        }
        let end = match shown {
            Some(ShownPair { keys, .. }) => {
                let [first, second] = keys;
                let change = PairChange::Separate(first, second);
                let msg = Msg::ChangeKeyPair(self.view.key, change);
                // Another pair takes its place, and the key that is held must not take
                // that one apart too.
                button_when(self.is_enabled(), self.strings.separate_keys, msg)
                    .key(format!("separate {} {}", first.0, second.0))
            }
            None => button_when(true, self.strings.cancel, Msg::Pairs(PairsMsg::GiveUp)),
        };
        let row = Element::wrapping_row(row).spacing(Space::S);
        Element::row(vec![row.width(Length::Fill), end]).spacing(Space::M)
    }

    fn pair_button(&self, pair: ShownPair, is_shown: bool) -> Element<Msg> {
        let [first, second] = pair.keys;
        let name = self.pair_name(pair.keys);
        let button = if is_shown {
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

    fn new_pair_button(&self, is_primary: bool) -> Element<Msg> {
        let name = self.strings.new_pair;
        let button = if is_primary {
            Button::primary(name)
        } else {
            Button::secondary(name)
        };
        let button = button.icon(Glyph::ADD);
        if self.is_enabled() {
            button.on_click(Msg::Pairs(PairsMsg::New))
        } else {
            button
        }
        .into()
    }

    /// Returns the drawing of the keys for a `new` pair, with a dot on those in a pair.
    fn drawing(&self, pairs: &ShownPairs, new: NewPair) -> Element<Msg> {
        let parts = key_parts(self.layout).map(|part| {
            map_part(part, self.strings)
                .marked(pairs.with(part.id).is_some())
                .selected(new.has(part.id))
        });
        let map = PickingMap {
            map: keyboard_map(self.layout, parts.collect()),
            cursor: self.pick.cursor(),
            // Escape gives up choosing.
            has_pick: true,
            enabled: self.is_enabled(),
        };
        let map = map.view("pairs", |pick| Msg::Pairs(PairsMsg::Pick(pick)));
        match new.keys {
            // The scene asks to hold them.
            PickedKeys::Pair(keys) => map.ignores_keys(self.scan_codes(keys)),
            PickedKeys::None | PickedKeys::One(_) => map,
        }
    }

    /// Returns what to do next for a `new` pair, or why the last click picked nothing,
    /// and the choices once it has two keys.
    fn choosing(&self, pairs: &ShownPairs, new: NewPair) -> Element<Msg> {
        let strings = self.strings;
        let name = |text: String| Label::new(text).role(TextRole::SectionTitle).into();
        let line = match (new.refused, new.keys) {
            (Some(key), _) => {
                let mut line = vec![muted(&self.reason(key, pairs))];
                line.extend(self.way_to_key(key, pairs));
                line
            }
            (None, PickedKeys::None) => vec![muted(strings.pick_two_keys)],
            (None, PickedKeys::One(key)) => {
                vec![name(self.name(key)), muted(strings.pick_second_key)]
            }
            (None, PickedKeys::Pair(keys)) => vec![name(self.pair_name(keys))],
        };
        // The line with a button is the tallest.
        let line = centered(line).room_for(vec![Button::secondary(strings.open_keys).into()]);
        let mut rows = vec![line];
        if let PickedKeys::Pair(keys) = new.keys {
            rows.extend([self.pair(keys, None), warning(strings.pair_warning)]);
        }
        Element::column(rows).spacing(Space::M)
    }

    /// Returns what a stored pair does. It is as tall in every state of the keyboard.
    fn stored_pair(&self, ShownPair { keys, rule }: ShownPair) -> Element<Msg> {
        let hint = muted(self.strings.pairs_may_be_off);
        Element::column(vec![
            self.pair(keys, rule),
            warning(self.strings.pair_warning),
            // After Fn+S the page knows whether they are off.
            if self.view.pairs_on.is_none() {
                hint
            } else {
                hint.only_place()
            },
        ])
        .spacing(Space::M)
    }

    /// Returns the scene of the pair of `keys` and beside it the choices, with `rule`
    /// chosen.
    fn pair(&self, keys: [PartId; 2], rule: Option<PairRule>) -> Element<Msg> {
        let names = keys.map(|key| self.name(key));
        let names = names.each_ref().map(String::as_str);
        let scene = pair_scene(self.short_names(keys), names, rule, self.strings)
            .pressed_by(self.scan_codes(keys))
            .enabled(self.is_enabled());
        let scene = match rule {
            Some(rule) => scene.example(example_of(rule)),
            None => scene,
        };
        let choices = Element::column(vec![
            muted(self.strings.while_both_are_held),
            self.rule_tiles(keys, rule),
        ]);
        Element::row(vec![
            // The keyboard answers while the example of a choice is played.
            Element::from(scene)
                .key(format!("scene {} {}", keys[0].0, keys[1].0))
                .width(Length::Fill),
            choices.spacing(Space::S).width(Length::Fill),
        ])
        .spacing(Space::L)
        .align(Align::Center)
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
        Tiles::new(tiles, 2, chosen.unwrap_or(usize::MAX))
            .enabled(self.is_enabled())
            .once_per_press()
            .into()
    }

    /// Returns the button that shows what `key` does, which cannot be in a pair, if the
    /// keyboard tells.
    fn way_to_key(&self, key: PartId, pairs: &ShownPairs) -> Option<Element<Msg>> {
        let can_show = self.part(key).is_some_and(is_typing_key);
        let can_show = can_show && stored_keys_of(self.view).is_some();
        (can_show && pairs.with(key).is_none()).then(|| {
            button_when(
                true,
                self.strings.open_keys,
                Msg::Pairs(PairsMsg::OpenKey(key)),
            )
        })
    }

    /// Returns why `key` cannot be in a new pair.
    fn reason(&self, key: PartId, pairs: &ShownPairs) -> String {
        let strings = self.strings;
        if pairs.with(key).is_some() {
            return strings.key_is_in_pair.to_owned();
        }
        // Fn and the media keys have no record of their own.
        let why = if self.part(key).is_some_and(is_typing_key) {
            strings.key_does_something_else
        } else {
            strings.key_cannot_be_paired
        };
        why(&self.name(key))
    }

    fn part(&self, key: PartId) -> Option<&'static KeyboardPart> {
        key_part(self.layout, key)
    }

    fn scan_codes(&self, keys: [PartId; 2]) -> [Option<ScanCode>; 2] {
        keys.map(|key| self.part(key).and_then(scan_code_of))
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

#[cfg(test)]
mod tests {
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
    fn example_holds_the_first_key_longer_and_ends_with_neither() {
        for rule in RULES {
            let example = example_of(rule);

            let [first, second] = &example.held;
            assert!(first.start < second.start && second.end < first.end);
            assert!(first.end < 1.0, "the ball goes back to the middle");
            assert!(first.start.abs() < f32::EPSILON);
            let last = example.works.last().unwrap();
            assert!((last.1.end - first.end).abs() < f32::EPSILON);
            // While both are held.
            let works = example.works.iter();
            let mut works = works.filter(|(_, time)| time.contains(&second.start));
            let expected = match rule {
                PairRule::Latest | PairRule::Second => Some(1),
                PairRule::First => Some(0),
                PairRule::Neither => None,
            };
            assert_eq!(works.next().map(|&(key, _)| key), expected, "{rule:?}");
        }
        assert!(EXAMPLE_TIME <= Duration::from_millis(1500));
    }
}
