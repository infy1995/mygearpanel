//! The tab "Snap Tap": the pairs of keys that a keyboard stores, of which not both work.
//!
//! One group shows one pair: a scene of its two keys, which follows the keyboard and plays
//! an example of a choice, and the choices. The drawing of the keyboard shows
//! which keys are in a pair, and the pair in view; a new one is picked on it. Only a choice on
//! the group is sent to the keyboard.

use std::time::Duration;

use mygearpanel_core::{
    KeyPair, KeyWork, KeyboardFunction, KeyboardLayout, KeyboardPart, PairRule, PartId, StoredWork,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    Banner, ChoiceButton, Group, Icon, IconTone, Label, PairExample, PairScene, PairTexts, Span,
    SpanRow, Tile, Tiles,
};
use mygearpanel_ui::{Align, Element, Length, Replay, ScanCode, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::device_page::TabContent;
use crate::devices::{DeviceView, PairChange};
use crate::key_actions::key_parts;
use crate::key_names::{
    arrow_of, full_name, is_on_number_pad, is_typing_key, key_part, name_after, told_name,
};
use crate::keyboard_page::{
    Drawing, PickingMap, TabState, button_when, help_button, keyboard_map, map_part, part_label,
};
use crate::pair_pick::{NewPair, PairPick, PairsMsg, PickedKeys, ShownPair, ShownPairs};
use crate::scan_codes::scan_code_of;
use crate::setting_rows::{muted, titled_row, warning};
use crate::stored_works::{ShownWorks, stored_keys_of};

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

/// The key of the button for a new pair and of the one that gives it up.
const NEW_PAIR: &str = "new pair";

/// What switches all pairs on and off from the factory.
const FACTORY_SWITCH: &str = "Fn+S";

/// What the tab shows besides what the keyboard reports.
#[derive(Debug, Clone)]
pub(crate) struct SnapTapState {
    /// The pairs of keys, once they are read.
    pub pairs: Option<ShownPairs>,
    /// Which of them is shown, and what is picked for a new one.
    pub pick: PairPick,
    /// What the keys do without Fn and with it, each once it is read.
    pub works: [Option<ShownWorks>; 2],
    /// The number of the example to play, if the user asked for one of the pair that is
    /// shown.
    pub example: Option<u64>,
    /// Whether both keys of the pair that is shown arrived together: a hint that the pairs
    /// are switched off.
    pub both_arrive: bool,
    /// Whether a pair can be changed now.
    pub can_change: bool,
    /// What opens the keys, while a change of their macros has to be finished before any
    /// pair can be changed.
    pub open_keys: Option<Msg>,
    /// Whether the keyboard has not answered a change of its keys yet.
    pub has_asked: bool,
    /// How often the pairs were switched on or off: only keys that go down after that show
    /// whether they work.
    pub switched: u64,
}

/// Returns the drawing on which pairs of keys are made, if the keyboard `view` stores
/// any.
pub(crate) fn pairs_layout(view: &DeviceView) -> Option<&'static KeyboardLayout> {
    view.capabilities.key_pairs.and(view.layout)
}

/// Returns the tab of the keyboard `view`.
pub(crate) fn snap_tap_tab(
    view: &DeviceView,
    state: &SnapTapState,
    tab: TabState<'_>,
    strings: &'static Strings,
) -> TabContent {
    let layout = pairs_layout(view);
    let page = layout.map(|layout| PairsPage {
        view,
        layout,
        pairs: state.pairs.as_ref(),
        pick: &state.pick,
        works: &state.works,
        both_arrive: state.both_arrive,
        can_change: state.can_change,
        has_asked: state.has_asked,
        switched: state.switched,
        help: tab.help,
        strings,
    });
    let groups = page.iter().map(PairsPage::group).collect();
    let notice = state.open_keys.clone().map(|open| {
        let notice = Banner::warning(strings.keys_wait_for_macros);
        notice.button(strings.open_keys, open)
    });
    let replay = state.example.map(|number| Replay {
        number,
        length: EXAMPLE_TIME,
    });
    TabContent {
        notice,
        drawing: page.as_ref().map(PairsPage::drawing),
        groups,
        replay,
    }
}

/// Returns the rules of a pair below what stands `above` them.
fn above_rules(above: Vec<Element<Msg>>, rules: Element<Msg>) -> Element<Msg> {
    let above = Element::column(above).spacing(Space::S);
    Element::column(vec![above, rules]).spacing(Space::L)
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

/// Returns the scene of a pair of keys with these short `labels` on them, which also
/// stand for them in its sentences: a name does not fit every one of those. While no
/// key is held, it also says what both give together if `rule` is that neither works:
/// the keyboard sends nothing then, as if no key were held.
pub(crate) fn pair_scene(
    labels: [String; 2],
    rule: Option<PairRule>,
    strings: &Strings,
) -> PairScene {
    let [first, second] = labels.each_ref().map(String::as_str);
    let hold_neither = (strings.pair_hold_neither)(first, second);
    let texts = PairTexts {
        hold: if rule == Some(PairRule::Neither) {
            hold_neither.clone()
        } else {
            (strings.pair_hold)(first, second)
        },
        works: [first, second].map(strings.pair_gets),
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

/// Returns the key that switches all pairs on and off by `works`: the one that does it from the
/// factory, if it still does.
fn switching_key(works: &ShownWorks) -> Option<&'static KeyboardPart> {
    let switch = KeyWork::Keyboard(KeyboardFunction::SwitchPairs);
    let keys = works.working().filter(|&(_, work)| work == switch);
    let key = keys.min_by_key(|(part, _)| works.stored(part.id) != StoredWork::Default);
    key.map(|(part, _)| part)
}

/// Everything the group is made from.
#[derive(Clone, Copy)]
struct PairsPage<'a> {
    view: &'a DeviceView,
    layout: &'static KeyboardLayout,
    /// `None` until they are read.
    pairs: Option<&'a ShownPairs>,
    pick: &'a PairPick,
    works: &'a [Option<ShownWorks>; 2],
    both_arrive: bool,
    can_change: bool,
    has_asked: bool,
    switched: u64,
    help: Option<HelpTopic>,
    strings: &'static Strings,
}

impl PairsPage<'_> {
    /// Returns whether something can be picked and chosen.
    const fn is_enabled(&self) -> bool {
        self.can_change && self.pairs.is_some()
    }

    /// Returns the group.
    fn group(&self) -> Element<Msg> {
        // Not the title of the group: the sign of the switch stands at its end.
        let help = help_button(
            HelpTopic::SnapTap,
            (self.strings.help_for)(self.strings.snap_tap_title),
            self.strings.snap_tap_help,
            self.help,
        );
        let title = Label::new(self.strings.snap_tap_title).role(TextRole::SectionTitle);
        let title = Element::row(vec![title.into(), help.into()]).spacing(Space::Xs);
        let title = titled_row(vec![
            title.align(Align::Center),
            Element::spacer(),
            self.switch_sign(),
        ]);
        let head = Element::column(vec![title, self.switch_line()]).spacing(Space::Xs);
        let group = Group::new().child(head);
        let Some(pairs) = self.pairs else {
            return group.child(self.not_read()).into();
        };
        if let Some(new) = self.pick.new_pair() {
            let line = self.choosing(pairs, new);
            let PickedKeys::Pair(keys) = new.keys else {
                return group.child(line).into();
            };
            // The room of the rows to come, so the rules stay under the mouse.
            let line = Element::column(vec![line]).room_for(self.rows_after(pairs, keys));
            let above = vec![line, warning(self.strings.pair_warning)];
            return group
                .child(above_rules(above, self.pair(keys, None)))
                .into();
        }
        let Some(shown) = self.pick.shown_in(pairs) else {
            return group
                .child(muted(self.strings.no_key_pairs))
                // In a row, so the button keeps the width of its label.
                .child(Element::row(vec![self.new_pair_button()]))
                .into();
        };
        let mut above = vec![self.head(pairs, shown)];
        if shown.rule.is_some() {
            above.push(warning(self.strings.pair_warning));
        }
        above.extend(self.no_room(pairs));
        let shown = if shown.rule.is_some() {
            above_rules(above, self.pair(shown.keys, shown.rule))
        } else {
            above.push(warning(self.strings.pair_stored_in_part));
            Element::column(above).spacing(Space::S)
        };
        group.child(shown).into()
    }

    /// Returns that the keyboard stores no more pairs than `pairs`, if so.
    fn no_room(&self, pairs: &ShownPairs) -> Option<Element<Msg>> {
        pairs.is_full().then(|| {
            let most = self.view.capabilities.key_pairs.unwrap_or_default();
            muted(&(self.strings.no_room_for_pairs)(most))
        })
    }

    /// Returns what stands above the warning once the pair of `keys` is one of `pairs`, its
    /// warning aside.
    fn rows_after(&self, pairs: &ShownPairs, keys: [PartId; 2]) -> Vec<Element<Msg>> {
        let mut after = pairs.clone();
        let [first, second] = keys;
        after.apply(PairChange::Set(KeyPair {
            first,
            second,
            rule: PairRule::Latest,
        }));
        let rows = after.of(keys).map(|new| {
            let rows = std::iter::once(self.head(&after, new)).chain(self.no_room(&after));
            Element::column(rows.collect()).spacing(Space::S)
        });
        rows.into_iter().collect()
    }

    /// Returns whether all pairs are switched on, as the keyboard told last. It is no
    /// button: only the keyboard switches them.
    fn switch_sign(&self) -> Element<Msg> {
        let strings = self.strings;
        let (glyph, tone, text) = match self.view.pairs_on {
            // The word is what it told; what arrives says something else.
            Some(true) if self.both_arrive => return Label::new(strings.snap_tap_on).into(),
            Some(true) => (Glyph::CHECK, IconTone::Success, strings.snap_tap_on),
            Some(false) => (Glyph::WARNING, IconTone::Warning, strings.snap_tap_off),
            None => return muted(strings.snap_tap_not_known),
        };
        let icon = Icon::new(glyph).tone(tone);
        titled_row(vec![icon.into(), Label::new(text).into()])
    }

    /// Returns how the pairs are switched, or that they seem to be off. It is as tall in
    /// every state.
    fn switch_line(&self) -> Element<Msg> {
        let strings = self.strings;
        let key = self.switch_key();
        let with_key = |text: fn(&str) -> String| {
            let line = key.as_deref().map(text);
            line.unwrap_or_else(|| strings.snap_tap_without_key.to_owned())
        };
        let texts = [
            strings.press_to_switch_on,
            strings.press_to_switch_off,
            strings.press_to_know,
        ];
        let [turn_on, turn_off, know] = texts.map(with_key);
        let press = key.as_deref().map(strings.press_shortcut);
        let press = press.map_or_else(String::new, |press| format!(" {press}"));
        let hint = format!("{}{press}", strings.both_keys_arrive);
        let line = match self.view.pairs_on {
            _ if self.both_arrive => muted(&hint),
            Some(true) => muted(&turn_off),
            Some(false) => Label::new(turn_on.as_str()).into(),
            // The keyboard would not tell it on this connection.
            None if !self.view.takes_settings => muted(&know).only_place(),
            None => muted(&know),
        };
        line.room_for(
            [turn_on, turn_off, know, hint]
                .iter()
                .map(|it| muted(it))
                .collect(),
        )
    }

    /// Returns the key that switches the pairs, as far as is known: `Fn+S` from the
    /// factory, `None` if no key with Fn does it any more.
    fn switch_key(&self) -> Option<String> {
        let [plain, with_fn] = self.works;
        let Some(with_fn) = with_fn else {
            return Some(FACTORY_SWITCH.to_owned());
        };
        if let Some(part) = switching_key(with_fn) {
            let name = arrow_of(part).map_or_else(
                || name_after(self.layout, part, self.strings),
                str::to_owned,
            );
            return Some(format!("Fn+{name}"));
        }
        let part = switching_key(plain.as_ref()?)?;
        Some(
            arrow_of(part)
                .map_or_else(|| full_name(self.layout, part, self.strings), str::to_owned),
        )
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
    /// right end is the button that takes the `shown` pair apart.
    fn head(&self, pairs: &ShownPairs, shown: ShownPair) -> Element<Msg> {
        let buttons = pairs.all().iter();
        let mut row: Vec<_> = buttons
            .map(|&pair| self.pair_button(pair, shown == pair))
            .collect();
        if !pairs.is_full() {
            row.push(self.new_pair_button());
        }
        let [first, second] = shown.keys;
        let change = PairChange::Separate(first, second);
        let msg = Msg::ChangeKeyPair(self.view.key, change);
        // Another pair takes its place, and the key that is held must not take that one
        // apart too.
        let separate = button_when(self.is_enabled(), self.strings.separate_keys, msg)
            .key(format!("separate {} {}", first.0, second.0));
        let row = Element::wrapping_row(row).spacing(Space::S);
        Element::row(vec![row.width(Length::Fill), separate])
            .spacing(Space::M)
            .align(Align::Start)
    }

    fn pair_button(&self, pair: ShownPair, is_shown: bool) -> Element<Msg> {
        let [first, second] = pair.keys;
        // An arrow is short as its sign.
        let [one, other] = pair.keys.map(|key| {
            let sign = self.part(key).and_then(arrow_of);
            sign.map_or_else(|| self.name(key), str::to_owned)
        });
        let button = ChoiceButton::new((self.strings.key_pair)(&one, &other), is_shown);
        let button = if self.is_enabled() {
            button.on_click(Msg::Pairs(PairsMsg::PickPair(pair.keys)))
        } else {
            button
        };
        Element::from(button).key(format!("pair {} {}", first.0, second.0))
    }

    fn new_pair_button(&self) -> Element<Msg> {
        let name = self.strings.new_pair;
        let button = ChoiceButton::new(name, false).icon(Glyph::ADD);
        let button = if self.is_enabled() {
            button.on_click(Msg::Pairs(PairsMsg::New))
        } else {
            button
        };
        Element::from(button).key(NEW_PAIR).once_per_press()
    }

    /// Returns the drawing of the keys, with a dot on those in a pair and those of the pair in
    /// view filled. Keys are picked on it only for a new pair.
    fn drawing(&self) -> Drawing {
        let new = self.pick.new_pair();
        let shown = self.pairs.and_then(|pairs| self.pick.shown_in(pairs));
        let is_shown = |key| match new {
            Some(new) => new.has(key),
            None => shown.is_some_and(|pair| pair.keys.contains(&key)),
        };
        let is_in_pair = |key| self.pairs.is_some_and(|pairs| pairs.with(key).is_some());
        let partner = |key| {
            let pair = self.pairs?.with(key)?;
            let other = pair.keys.into_iter().find(|&other| other != key)?;
            let other = key_part(self.layout, other)?;
            Some(told_name(self.layout, other, self.strings))
        };
        let parts = key_parts(self.layout).map(|part| {
            let shown = map_part(self.layout, part, self.strings)
                .marked(is_in_pair(part.id))
                .selected(is_shown(part.id));
            match partner(part.id) {
                Some(other) => shown.says(&(self.strings.pair_with)(&other)),
                None => shown,
            }
        });
        let map = PickingMap {
            map: keyboard_map(self.layout, parts.collect()),
            cursor: self.pick.cursor(),
            // Escape gives up choosing.
            has_pick: true,
            enabled: new.is_some() && self.is_enabled(),
            clicked_only: true,
        };
        let (map, room) = map.view("pairs", |pick| Msg::Pairs(PairsMsg::Pick(pick)));
        let map = match new.map(|new| new.keys) {
            // The scene asks to hold them.
            Some(PickedKeys::Pair(keys)) => map.ignores_keys(self.scan_codes(keys)),
            _ => map,
        };
        (map, room)
    }

    /// Returns the line that stands in place of the pairs while a `new` one is chosen: what
    /// to do next, or why the last click picked nothing, and the button that gives up.
    fn choosing(&self, pairs: &ShownPairs, new: NewPair) -> Element<Msg> {
        let strings = self.strings;
        let name = |text: String| Label::new(text).role(TextRole::SectionTitle).into();
        // It goes on in a next line beside the button.
        let text = |text: &str| muted(text).width(Length::Fill);
        let line = match (new.refused, new.keys) {
            (Some(key), _) => {
                let reason = text(&self.reason(key, pairs));
                titled_row(
                    std::iter::once(reason)
                        .chain(self.way_to_key(key, pairs))
                        .collect(),
                )
            }
            (None, PickedKeys::None) => text(strings.pick_two_keys),
            (None, PickedKeys::One(key)) => {
                titled_row(vec![name(self.name(key)), text(strings.pick_second_key)])
            }
            (None, PickedKeys::Pair(keys)) => name(self.pair_name(keys)),
        };
        // Where the button for a new pair was, so the keyboard focus goes from one to the
        // other.
        let cancel = button_when(true, strings.cancel, Msg::Pairs(PairsMsg::GiveUp))
            .key(NEW_PAIR)
            .once_per_press();
        titled_row(vec![line.width(Length::Fill), cancel]).spacing(Space::M)
    }

    /// Returns the scene of the pair of `keys` and beside it the choices, with `rule`
    /// chosen.
    fn pair(&self, keys: [PartId; 2], rule: Option<PairRule>) -> Element<Msg> {
        let scene = pair_scene(self.short_names(keys), rule, self.strings)
            .pressed_by(self.scan_codes(keys))
            .enabled(self.is_enabled());
        let scene = match rule {
            Some(rule) => scene.example(example_of(rule)),
            None => scene,
        };
        // The keyboard answers while the example of a choice is played.
        let scene = Element::from(scene)
            .key(format!("scene {} {}", keys[0].0, keys[1].0))
            .width(Length::Fill);
        // Only a pair that should work can be judged. Until the keyboard has answered, it may
        // still do what it did before.
        let is_judged = rule.is_some()
            && self.is_enabled()
            && !self.has_asked
            && self.view.pairs_on != Some(false);
        let scene = if is_judged {
            let msg = Msg::Pairs(PairsMsg::BothArrive);
            let scene = scene.on_held_together(self.scan_codes(keys), msg);
            scene.held_together_since(self.switched)
        } else {
            scene
        };
        let choices = Element::column(vec![
            muted(self.strings.while_both_are_held),
            self.rule_tiles(keys, rule),
        ]);
        let choices = choices
            .spacing(Space::S)
            .width_from_theme(|theme| 2.0 * theme.metrics.pair_tile_width + theme.spacing.s);
        Element::row(vec![scene, choices])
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
    /// names if that is the same on both or one of them is on the number pad.
    fn short_names(&self, keys: [PartId; 2]) -> [String; 2] {
        let labels = keys.map(|key| {
            let part = self.part(key);
            part.map_or("", |part| part_label(part.label, self.strings))
        });
        if labels[0] == labels[1] || keys.into_iter().any(is_on_number_pad) {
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
