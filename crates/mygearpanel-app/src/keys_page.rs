//! The tab with what the keys and the control wheel of a keyboard do.
//!
//! It draws a [`KeysView`] and does not know who keeps what the keys do. The
//! drawing is the menu: the options show only what belongs to the part picked there.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::ops::Range;
use std::time::Duration;

use mygearpanel_core::{
    DebounceLevel, KeyLayer, KeyWork, KeyboardLayout, KeyboardPart, PartId, PartLabel, PartName,
    PlayCount, Setting,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::canvas::TextAlign;
use mygearpanel_ui::tell::Tone;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    Button, ChoiceButton, Choices, Group, Icon, IconTone, KeyCaps, Label, MapPart, MapSign,
    NumberField, PartTone, ProgressBar, Steps, Switch, Tile, Tiles,
};
use mygearpanel_ui::{Align, Element, Length, Space, TextRole, Theme};

use crate::app::{HelpTopic, Msg};
use crate::control::WheelAction;
use crate::device_page::TabContent;
use crate::devices::DeviceView;
use crate::key_actions::key_parts;
use crate::key_editor::{KeyEditor, KeysMsg};
use crate::key_names::{key_part, told_name};
use crate::key_test::KeyTest;
use crate::key_test_page::tested_part;
use crate::keyboard_page::{
    Drawing, PickingMap, TabState, button_when, help_button, keyboard_map, map_part,
};
use crate::macro_line::MacroLine;
use crate::macros::{FixedPause, Pauses, PlayMode, PressChange, PressTimes};
use crate::setting_rows::{muted, named_row, short_rows, titled_row, warning, with_help};
use crate::shortcut_list::ShortcutLine;
use crate::work_names::{sign_forms, work_glyph, work_sign};

/// Digits of the longest time of a macro: a key can be held around many others.
const TIME_DIGITS: usize = 6;

/// Digits of the largest number of times that a macro plays.
const COUNT_DIGITS: usize = 3;

/// How many kinds of work stand in one row, and how many where they have the room.
const KIND_COLUMNS: usize = 4;
const WIDE_KIND_COLUMNS: usize = 8;
const WIDE_WHEEL_COLUMNS: usize = WheelAction::ALL.len();

/// The key of the button that starts to choose a key and of the one that gives it up, so the
/// keyboard focus goes from one to the other.
const CHOOSE_KEY: &str = "choose key";

/// How far an arrow key moves a time of a macro.
const TIME_STEP: Duration = Duration::from_millis(10);

/// What the tab shows of the keys. Whoever keeps what they do makes one, so
/// that the tab is the same for every keyboard.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeysView {
    /// Whether a key can be picked on the drawing.
    pub can_pick: bool,
    /// Whether the keyboard takes a change now.
    pub can_change: bool,
    /// Whether a macro is being recorded. Then only its end can be chosen.
    pub is_recording: bool,
    /// The layer in view, if there is more than one to choose from.
    pub layer: Option<KeyLayer>,
    /// What the keys look like that do not just show their label.
    pub faces: BTreeMap<PartId, KeyFace>,
    /// The parts with a dot: those with work of their own.
    pub marked: BTreeSet<PartId>,
    /// What is told of a key after its name: what it does, for those that are not as usual.
    pub told: BTreeMap<PartId, String>,
    /// What the drawing is for and how to use it.
    pub help: String,
    /// What the group says while nothing is picked.
    pub nothing_picked: NothingPicked,
    /// What is told of the picked part: that of [`KeyEditor::part`], which is
    /// filled on the drawing. Both must be the same part, or the group would change
    /// another key than the one that looks picked.
    pub picked: Option<PickedKey>,
    /// What the group shows in place of all that, for every key: nothing can be chosen
    /// before it is settled.
    pub problem: Option<Problem>,
}

impl KeysView {
    /// Returns the macro of the picked part and the number of its replay, while the group
    /// shows it.
    fn macro_line(&self) -> Option<(&MacroLine, Option<u64>)> {
        let picked = self.picked.iter().filter(|_| self.problem.is_none());
        let mut rows = picked.flat_map(|picked| &picked.rows);
        rows.find_map(|row| match row {
            KeyRow::Macro { line, replay, .. } => Some((line, *replay)),
            _ => None,
        })
    }
}

/// How a key on the drawing looks.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeyFace {
    /// What stands on it in place of its label.
    pub sign: Option<MapSign>,
    /// The sign for a key too small for the words of `sign`.
    pub stand_in: Option<Glyph>,
    /// How much it stands out.
    pub tone: PartTone,
}

impl KeyFace {
    /// Returns the look of a key of `layout` that does `work`.
    pub(crate) fn of_work(
        work: KeyWork,
        layout: &KeyboardLayout,
        strings: &Strings,
        tone: PartTone,
    ) -> Self {
        Self {
            sign: Some(work_sign(work, layout, strings)),
            stand_in: Some(work_glyph(work)),
            tone,
        }
    }

    /// Returns `part`, a key of a drawing of `layout`, with this look.
    fn on(&self, part: MapPart, layout: &KeyboardLayout) -> MapPart {
        let mut part = part.tone(self.tone);
        if let Some(icon) = self.stand_in {
            part = part.or_icon(icon);
        }
        match &self.sign {
            // A sign that is the label of another key has its shorter forms.
            Some(sign) => part.sign(sign.clone()).shorter(sign_forms(layout, sign)),
            None => part,
        }
    }
}

/// What the group shows while nothing is picked.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NothingPicked {
    /// What can be picked. While nothing can be, the group says so in its place.
    Hint(&'static str),
    /// Why there is nothing to pick.
    Line(&'static str),
    /// What the keys do with Fn.
    Shortcuts(Vec<ShortcutLine>),
}

impl Default for NothingPicked {
    fn default() -> Self {
        Self::Line("")
    }
}

/// What the tab tells of the picked part.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct PickedKey {
    /// Its name, after that of the key that is held with it, if any.
    pub names: Vec<String>,
    /// What it does now, in words; empty if the rows say it.
    pub work: String,
    /// The sign beside the words, if there is one.
    pub sign: Option<Glyph>,
    /// For a wheel, whether this is about pressing it (`true`) or turning it.
    pub is_pressing: Option<bool>,
    /// What can be chosen for it, from top to bottom.
    pub rows: Vec<KeyRow>,
}

/// How many tiles of a [`KeyRow::Tiles`] stand side by side in a wide panel. In a narrow one
/// four do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WideTiles {
    /// Eight, for the kinds of work.
    Kinds,
    /// All that turning a wheel can do.
    Wheel,
}

/// One group of choices for the picked part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum KeyRow {
    /// A line that says why there is no choice.
    Note(&'static str),
    /// What to know before choosing.
    Muted(&'static str),
    /// What to be careful with.
    Warning(String),
    /// Why there is no choice, and a button that goes where there is one.
    Link {
        /// Why.
        text: &'static str,
        /// The name of the button.
        name: &'static str,
        /// What a click on it sends.
        msg: Msg,
    },
    /// The one thing that can be done.
    Action {
        /// The name of its button.
        name: &'static str,
        /// What a click on it sends.
        msg: Msg,
        /// What follows from it.
        then: String,
    },
    /// Tiles of which one is chosen, each with its sign: the kinds of work, whose options
    /// are below, or what turning the wheel does. None is chosen if what the key does is
    /// none of them.
    Tiles {
        /// One for each tile.
        options: Vec<KeyOption>,
        /// How many stand side by side in a wide panel.
        wide: WideTiles,
    },
    /// Buttons of which one is chosen.
    Buttons(Vec<KeyOption>),
    /// The shortcut that is pressed.
    Press {
        /// What can be held with the key; empty while there is none to hold it
        /// with.
        modifiers: Vec<KeyOption>,
        /// The name of the key, once it is chosen.
        key: Option<String>,
    },
    /// The macro that is played.
    Macro {
        /// What it presses and when; empty before it is recorded.
        line: MacroLine,
        /// The number of its replay on the page, once the user asked for one. It goes
        /// when the replay does not belong to this macro any more.
        replay: Option<u64>,
        /// The press that is corrected, if one is picked.
        picked: Option<PickedPress>,
        /// How it plays.
        mode: PlayMode,
        /// The ways to play that the keyboard has, from left to right. One with a number
        /// has the number that it starts with.
        modes: Vec<PlayMode>,
        /// What to know about the macro and these ways; each line is a paragraph.
        modes_help: String,
        /// The pauses between its keys.
        pauses: Pauses,
        /// Whether there is room to record a key.
        can_record: bool,
    },
    /// The room for macros in the keyboard, and the button that stores the one above there.
    Stored(StoredMacro),
    /// What is in the way of any choice, and what can be done about it.
    Problem(Problem),
    /// The shortcuts that the lock on this key is for.
    LockedShortcuts(Vec<KeyOption>),
}

/// The macro of the picked part and the memory of the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StoredMacro {
    /// How many bytes all macros take with this one; `None` if that is not known until the
    /// keyboard is back.
    pub used: Option<usize>,
    /// How many there are.
    pub room: usize,
    /// What there is to say about it.
    pub status: Option<Status>,
    /// The button that stores it.
    pub save: SaveButton,
}

/// A line about something that goes on or went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    /// What it says.
    pub text: String,
    /// Whether something is wrong.
    pub is_warning: bool,
    /// Whether it is a failure, which a screen reader is told at once.
    pub is_failure: bool,
}

/// How the button looks that stores a macro. Its place is always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveButton {
    /// It is not there: there is nothing to store.
    Hidden,
    /// It cannot be clicked now.
    Disabled,
    /// It can be clicked.
    Enabled,
}

/// Something that has to be settled first.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Problem {
    /// What is wrong, in short.
    pub title: &'static str,
    /// What it means and what helps.
    pub text: &'static str,
    /// The texts that can take its place, which always have room.
    pub texts: Vec<&'static str>,
    /// What went wrong with the last try.
    pub failure: Option<String>,
    /// The button at the start of the line.
    pub left: Option<RowButton>,
    /// The button at its end.
    pub right: Option<RowButton>,
}

/// A button of a [`Problem`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RowButton {
    /// Its name.
    pub name: &'static str,
    /// Its sign.
    pub icon: Glyph,
    /// Whether it is what the user most likely wants.
    pub is_primary: bool,
    /// What a click on it sends.
    pub msg: Msg,
}

/// The press of a macro that is corrected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PickedPress {
    /// Its index in the [`MacroLine`].
    pub index: usize,
    /// How long it and the pause after it take; `None` if that cannot be changed.
    pub times: Option<PressTimes>,
}

/// One choice for the picked part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeyOption {
    /// Its name.
    pub name: &'static str,
    /// Its sign, if a common one exists.
    pub icon: Option<Glyph>,
    /// Whether it is chosen now.
    pub is_chosen: bool,
    /// What a click on it sends.
    pub msg: Msg,
}

/// Returns the tab with the `keys` of a keyboard. `editor` says where the user is on their
/// drawing, `layout`.
pub(crate) fn keys_tab(
    layout: &'static KeyboardLayout,
    keys: &KeysView,
    editor: &KeyEditor,
    state: TabState<'_>,
    strings: &'static Strings,
) -> TabContent {
    let page = KeysPage {
        tested: state.tested,
        layout,
        keys,
        editor,
        shows_animations: state.shows_animations,
        help: state.help,
        strings,
    };
    let layers = keys
        .layer
        .map(|layer| Group::new().child(page.layer_row(layer)).into());
    let replay = keys.macro_line().and_then(|(line, replay)| {
        let number = replay?;
        Some(line.replay(number))
    });
    TabContent {
        drawing: Some(page.drawing()),
        replay,
        ..TabContent::new(layers.into_iter().chain([page.key_group()]))
    }
}

/// Returns the keys and the wheel of `layout` as they are drawn on the tab "Keys".
pub(crate) fn drawn_keys(
    layout: &'static KeyboardLayout,
    strings: &'static Strings,
) -> impl Iterator<Item = (PartId, MapPart)> {
    // The ring is no key: here the wheel is as large as with it.
    let mut all = layout.parts();
    let ring = all.find(|part| part.label == PartLabel::Named(PartName::WheelRing));
    key_parts(layout).map(move |part| {
        let is_wheel = layout.wheel_button == Some(part.id);
        let place = ring
            .filter(|_| is_wheel)
            .map_or(part.place, |ring| ring.place);
        let drawn = KeyboardPart { place, ..*part };
        (part.id, map_part(layout, &drawn, strings))
    })
}

/// Everything the groups of the tab are made from.
#[derive(Clone, Copy)]
struct KeysPage<'a> {
    layout: &'static KeyboardLayout,
    keys: &'a KeysView,
    editor: &'a KeyEditor,
    /// Whether a replay can be seen.
    shows_animations: bool,
    /// See [`TabState::tested`].
    tested: Option<&'a KeyTest>,
    help: Option<HelpTopic>,
    strings: &'static Strings,
}

impl KeysPage<'_> {
    /// Returns whether something can be chosen.
    const fn is_enabled(&self) -> bool {
        self.keys.can_change && !self.keys.is_recording
    }

    /// Returns the drawing of the keys, to pick one on it.
    fn drawing(&self) -> Drawing {
        let editor = self.editor;
        let parts = drawn_keys(self.layout, self.strings)
            .map(|(part, shown)| {
                if let Some(test) = self.tested {
                    return tested_part(test, part, shown, self.strings);
                }
                let shown = shown
                    .marked(self.keys.marked.contains(&part))
                    .selected(self.keys.picked.is_some() && editor.part() == Some(part));
                let shown = match self.keys.told.get(&part) {
                    Some(work) => shown.says(work),
                    None => shown,
                };
                match self.keys.faces.get(&part) {
                    Some(face) => face.on(shown, self.layout),
                    None => shown,
                }
            })
            .collect();
        let map = PickingMap {
            map: keyboard_map(self.layout, parts).replayed(self.sinking()),
            cursor: editor.cursor(),
            has_pick: editor.part().is_some(),
            enabled: self.keys.can_pick && !self.keys.is_recording,
            clicked_only: editor.is_choosing(),
        };
        map.view("keys", |pick| Msg::Keys(KeysMsg::Pick(pick)))
    }

    /// Returns the keys that go down when the macro of the picked part is replayed.
    fn sinking(&self) -> Vec<(usize, Range<f32>)> {
        let place = |part| key_parts(self.layout).position(|key| key.id == part);
        let line = self.keys.macro_line().map(|(line, _)| line);
        line.map_or_default(|line| line.sinking(place).collect())
    }

    /// Returns the line that chooses between the layers, with `layer` chosen.
    fn layer_row(&self, layer: KeyLayer) -> Element<Msg> {
        let strings = self.strings;
        let layers = [
            (strings.layer_plain, KeyLayer::Plain),
            (strings.layer_with_fn, KeyLayer::WithFn),
        ];
        let selected = layers.iter().position(|&(_, it)| it == layer);
        let layers =
            layers.map(|(name, layer)| (name.to_owned(), Msg::Keys(KeysMsg::ShowLayer(layer))));
        titled_row(vec![
            Choices::new(layers, selected.unwrap_or_default()).into(),
            Element::spacer(),
            self.help_button(),
        ])
    }

    /// Returns the group with what the picked part does.
    fn key_group(&self) -> Element<Msg> {
        let shown = match (&self.keys.problem, &self.keys.picked) {
            (Some(problem), _) => problem_lines(problem),
            (None, Some(picked)) => self.group_body(self.title_row(picked), &picked.rows),
            (None, None) => return self.nothing_picked(),
        };
        Group::new().child(shown).into()
    }

    fn group_body(&self, title: Element<Msg>, rows: &[KeyRow]) -> Element<Msg> {
        let mut all = vec![title];
        all.extend(rows.iter().flat_map(|row| self.elements_of(row)));
        Element::column(all).spacing(Space::M)
    }

    /// Returns `hint`, which says what can be picked, or that nothing can be now.
    const fn or_cannot_change(&self, hint: &'static str) -> &'static str {
        if self.keys.can_pick {
            hint
        } else {
            self.strings.keys_cannot_change
        }
    }

    /// Returns what stands there while nothing is picked.
    fn nothing_picked(&self) -> Element<Msg> {
        let line = match &self.keys.nothing_picked {
            NothingPicked::Hint(hint) => {
                muted(self.or_cannot_change(hint)).room_for(vec![muted(hint)])
            }
            NothingPicked::Line(line) => muted(line),
            NothingPicked::Shortcuts(lines) => return self.shortcuts(lines),
        };
        let mut row = vec![line.width(Length::Fill)];
        if self.keys.layer.is_none() {
            row.push(self.help_button());
        }
        Group::new().child(titled_row(row)).into()
    }

    /// Returns the list of what the keys do with Fn.
    fn shortcuts(&self, lines: &[ShortcutLine]) -> Element<Msg> {
        let strings = self.strings;
        let list = if lines.is_empty() {
            muted(strings.no_shortcuts)
        } else {
            short_rows(lines.iter().map(shortcut_line).collect())
        };
        Group::new()
            .title(strings.shortcuts_with_fn)
            .note(self.or_cannot_change(strings.pick_a_shortcut))
            .child(list)
            .into()
    }

    fn help_button(&self) -> Element<Msg> {
        help_button(
            HelpTopic::Keys,
            (self.strings.help_for)(self.strings.keys),
            self.keys.help.as_str(),
            self.help,
        )
        .into()
    }

    /// Returns the line with the `picked` part, drawn as a key, and what it does
    /// now. For a wheel it chooses between turning and pressing (`true`).
    fn title_row(&self, picked: &PickedKey) -> Element<Msg> {
        let strings = self.strings;
        let sides = |is_pressing| {
            let sides = [
                (strings.wheel_turning, false),
                (strings.wheel_pressing, true),
            ]
            .map(|(name, side)| (name.to_owned(), Msg::Keys(KeysMsg::ShowPressing(side))));
            let sides = Choices::new(sides, usize::from(is_pressing));
            Element::from(sides.enabled(!self.keys.is_recording))
        };
        let mut row: Vec<Element<Msg>> = vec![KeyCaps::new(picked.names.clone()).into()];
        if !picked.work.is_empty() {
            let arrow = Icon::new(Glyph::CHEVRON_RIGHT).tone(IconTone::Muted);
            row.push(arrow.into());
        }
        let sign = picked.sign.map(|sign| {
            let is_warning = sign == Glyph::WARNING;
            Icon::new(sign).tone(if is_warning {
                IconTone::Warning
            } else {
                IconTone::Normal
            })
        });
        row.extend(sign.map(Element::from));
        let work = Label::new(picked.work.as_str()).role(TextRole::Heading);
        row.push(Element::from(work).width(Length::Fill));
        if self.keys.layer.is_none() {
            row.push(self.help_button());
        }
        if self.keys.layer == Some(KeyLayer::WithFn) {
            let list = Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn));
            row.push(button_when(true, strings.all_shortcuts, list));
        }
        row.extend(picked.is_pressing.map(sides));
        titled_row(row).room_for(vec![sides(false)])
    }

    /// Returns the lines of `row`.
    fn elements_of(&self, row: &KeyRow) -> Vec<Element<Msg>> {
        match row {
            KeyRow::Note(text) => vec![Label::new(*text).into()],
            KeyRow::Muted(text) => vec![muted(text)],
            KeyRow::Warning(text) => vec![warning(text)],
            KeyRow::Link { text, name, msg } => vec![titled_row(vec![
                muted(text).width(Length::Fill),
                button_when(true, name, msg.clone()),
            ])],
            KeyRow::Action { name, msg, then } => vec![titled_row(vec![
                button_when(self.is_enabled(), name, msg.clone()).once_per_press(),
                muted(then).width(Length::Fill),
            ])],
            KeyRow::Tiles { options, wide } => vec![self.tiles(options, *wide)],
            KeyRow::Buttons(options) => {
                let buttons = options.iter().map(|option| self.button(option));
                vec![Element::wrapping_row(buttons.collect()).spacing(Space::Xs)]
            }
            KeyRow::Press { modifiers, key } => self.press_lines(modifiers, key.as_deref()),
            KeyRow::Macro {
                line,
                picked,
                mode,
                modes,
                modes_help,
                pauses,
                can_record,
                ..
            } => vec![
                self.recording_line(line, *can_record),
                self.time_line(line, *picked),
                self.correction(line, *picked, *pauses),
                self.playback_line(*mode, modes, modes_help),
                self.pauses_line(*pauses),
            ],
            KeyRow::Stored(stored) => vec![self.room_line(stored), self.save_line(stored)],
            KeyRow::Problem(problem) => vec![problem_lines(problem)],
            KeyRow::LockedShortcuts(shortcuts) => vec![self.locked_shortcuts(shortcuts)],
        }
    }

    /// Returns the bar with the room that the macros of the keyboard take.
    fn room_line(&self, stored: &StoredMacro) -> Element<Msg> {
        let strings = self.strings;
        let room = stored.room;
        // The numbers are small: a keyboard has a few hundred bytes.
        let part = |bytes| u16::try_from(bytes).map_or(f32::INFINITY, f32::from);
        let line = if let Some(used) = stored.used {
            let bar = ProgressBar::new(part(used) / part(room)).warning(used > room);
            let count = Label::new((strings.macro_bytes)(used, room))
                .role(TextRole::Muted)
                .align(TextAlign::End);
            let line = Element::row(vec![
                Element::from(bar),
                Element::from(count).width_from_theme(bytes_width),
            ]);
            line.align(Align::Center).spacing(Space::M)
        } else {
            muted(strings.macros_read_when_back)
        };
        macro_row(strings.macro_space, line.width(Length::Fill))
    }

    /// Returns the line that says whether the macro is in the keyboard, with the button that
    /// stores it there. Only what went wrong may make it higher, and the button stays where it is then.
    fn save_line(&self, stored: &StoredMacro) -> Element<Msg> {
        let button = Button::primary(self.strings.save_macro).icon(Glyph::SAVE);
        let is_enabled = stored.save == SaveButton::Enabled && self.is_enabled();
        let button = Element::from(if is_enabled {
            button.on_click(Msg::Keys(KeysMsg::SaveMacro))
        } else {
            button
        });
        let button = match stored.save {
            SaveButton::Hidden => button.only_place(),
            _ => button.once_per_press().leaves_focus_near(),
        };
        let text = match &stored.status {
            Some(status) if status.is_failure => {
                warning(&status.text).announced(Tone::Urgent, None)
            }
            Some(status) if status.is_warning => warning(&status.text),
            Some(status) => muted(&status.text),
            None => Element::spacer().height(Length::Hug),
        };
        // In the middle of the button. Beside the drawing this text needs two lines.
        let highest = vec![
            Button::<Msg>::primary("").into(),
            muted(self.strings.macro_not_saved),
        ];
        let text = titled_row(vec![text.width(Length::Fill)]).room_for(highest);
        let line = Element::row(vec![text.width(Length::Fill), button]);
        line.align(Align::Start).spacing(Space::M)
    }

    /// Returns the button of `option`, for a choice or one of several that are on.
    fn button(&self, option: &KeyOption) -> Element<Msg> {
        Element::from(self.choice_button(option)).once_per_press()
    }

    fn choice_button(&self, option: &KeyOption) -> ChoiceButton<Msg> {
        let button = ChoiceButton::new(option.name, option.is_chosen);
        let button = match option.icon {
            Some(glyph) => button.icon(glyph),
            None => button,
        };
        if self.is_enabled() {
            button.on_click(option.msg.clone())
        } else {
            button
        }
    }

    fn switch(&self, option: &KeyOption) -> Switch<Msg> {
        let switch = Switch::new(option.name, option.is_chosen);
        if self.is_enabled() {
            switch.on_toggle(option.msg.clone())
        } else {
            switch
        }
    }

    /// Returns one tile for each of `options`.
    fn tiles(&self, options: &[KeyOption], wide: WideTiles) -> Element<Msg> {
        let options = options
            .iter()
            .filter_map(|option| Some((option.icon?, option)));
        let chosen = options.clone().position(|(_, option)| option.is_chosen);
        let tiles =
            options.map(|(sign, option)| (Tile::new(sign, option.name), option.msg.clone()));
        let tiles = Tiles::new(tiles, KIND_COLUMNS, chosen.unwrap_or(usize::MAX))
            .enabled(self.is_enabled())
            .once_per_press();
        let tiles = Element::from(tiles);
        match wide {
            WideTiles::Kinds => {
                tiles.widens_to(WIDE_KIND_COLUMNS, |theme| theme.metrics.kind_tile_width)
            }
            WideTiles::Wheel => {
                tiles.widens_to(WIDE_WHEEL_COLUMNS, |theme| theme.metrics.wheel_tile_width)
            }
        }
    }

    /// Returns the lines with the `modifiers` and the `key` of a shortcut, and
    /// what to do while its key is chosen.
    fn press_lines(&self, modifiers: &[KeyOption], key: Option<&str>) -> Vec<Element<Msg>> {
        let strings = self.strings;
        let editor = self.editor;
        let mut lines = Vec::new();
        if editor.is_choosing() {
            // Above the rest, so it is in view in the smallest window.
            let hint = if editor.has_missed() {
                strings.key_cannot_be_chosen
            } else {
                strings.choose_key_hint
            };
            let cancel = button_when(true, strings.cancel, Msg::Keys(KeysMsg::Choose(false)));
            lines.push(
                titled_row(vec![
                    Element::from(Label::new(hint))
                        .width(Length::Fill)
                        .key("choose key hint")
                        .kept_in_view(),
                    cancel.key(CHOOSE_KEY).once_per_press(),
                ])
                .spacing(Space::M),
            );
        }
        if !modifiers.is_empty() {
            let modifiers = modifiers.iter().map(|option| {
                // Several can be held at once.
                Element::from(self.choice_button(option).switched()).once_per_press()
            });
            let modifiers = Element::row(modifiers.collect()).spacing(Space::S);
            lines.push(named_row(strings.press_modifiers, modifiers, true));
        }
        let name = key.map(|name| KeyCaps::new(vec![name.to_owned()]).into());
        let mut key: Vec<Element<Msg>> = name.into_iter().collect();
        let choose = Msg::Keys(KeysMsg::Choose(true));
        let choose = button_when(self.is_enabled(), strings.choose_key, choose);
        key.push(if editor.is_choosing() {
            choose.only_place()
        } else {
            choose.key(CHOOSE_KEY).once_per_press()
        });
        let key = Element::row(key).spacing(Space::M);
        // Without a key of its own, so the focus finds "Cancel" above.
        lines.push(Element::named(Label::new(strings.press_key).into(), key));
        lines
    }

    /// Returns the time line of a macro, on which a press is picked to correct it, but not
    /// while it is recorded.
    fn time_line(&self, line: &MacroLine, picked: Option<PickedPress>) -> Element<Msg> {
        let name = self.strings.macro_line;
        let element = self.time_line_element(line, picked);
        let picked = picked.filter(|_| !self.keys.is_recording);
        let picked = picked.map(|press| press.index);
        let spoken = |id| {
            let part = key_part(self.layout, id)?;
            Some(told_name(self.layout, part, self.strings))
        };
        element
            .told(name)
            .told_value(line.told(self.strings, picked, spoken))
    }

    fn time_line_element(&self, line: &MacroLine, picked: Option<PickedPress>) -> Element<Msg> {
        let shown = line.time_line(self.strings);
        if self.keys.is_recording {
            return shown.enabled(!line.is_empty()).into();
        }
        let shown = shown.picked(picked.map(|press| press.index));
        if !self.is_enabled() || line.is_empty() {
            return shown.enabled(self.is_enabled()).into();
        }
        shown.on_pick(|press| Some(Msg::Keys(KeysMsg::PickPress(press))))
    }

    /// Returns the line that corrects the `picked` press of the macro `line`. It has the
    /// same height whatever is picked.
    fn correction(
        &self,
        line: &MacroLine,
        picked: Option<PickedPress>,
        pauses: Pauses,
    ) -> Element<Msg> {
        // In a column it stands at the top of the kept room.
        let hint = |text| Element::column(vec![macro_row("", muted(text).width(Length::Fill))]);
        let (correct, remove) = (self.strings.macro_pick_hint, self.strings.macro_remove_hint);
        let picked = picked.filter(|_| !self.keys.is_recording);
        let shown = match picked {
            Some(press) => self.press_line(line.key_of(press.index).unwrap_or_default(), press),
            None if line.is_empty() || self.keys.is_recording => {
                Element::spacer().height(Length::Hug)
            }
            None => hint(if pauses == Pauses::Recorded {
                correct
            } else {
                remove
            }),
        };
        let fullest = PickedPress {
            index: 0,
            times: Some(PressTimes {
                held: Duration::ZERO,
                pause_after: Some(Duration::ZERO),
            }),
        };
        shown.room_for(vec![
            self.press_line("", fullest),
            hint(correct),
            hint(remove),
        ])
    }

    /// Returns the line with the key `name` of a `press`, its times and the button that
    /// removes it.
    fn press_line(&self, name: &str, press: PickedPress) -> Element<Msg> {
        let strings = self.strings;
        let held = press.times.map(|times| times.held);
        let pause = press.times.and_then(|times| times.pause_after);
        let times = [
            (strings.macro_held, held, PressChange::HeldFor as fn(_) -> _),
            (strings.macro_pause_after, pause, PressChange::PauseAfter),
        ];
        let times = times.into_iter().filter_map(|(name, time, change)| {
            let field = self.time_field(time?, move |time| KeysMsg::ChangePress(change(time)));
            let field = field.told(name);
            let label = Element::from(Label::new(name)).width_from_theme(time_name_width);
            Some(Element::row(vec![label, field]).spacing(Space::S).key(name))
        });
        let times = Element::grid(1, Space::L, times.collect())
            .spacing(Space::S)
            .widens_to(2, |theme| 1.3 * theme.metrics.row_label_width);
        let remove = Button::secondary(strings.macro_remove).icon(Glyph::DELETE);
        let remove = if self.is_enabled() {
            remove.on_click(Msg::Keys(KeysMsg::ChangePress(PressChange::Remove)))
        } else {
            remove
        };
        let key = Element::from(KeyCaps::new(vec![name.to_owned()]));
        Element::row(vec![
            key.width_from_theme(name_width),
            // A number typed for one press is not for the next one, but the button is the
            // same for all.
            times.width(Length::Fill).key(("press", press.index)),
            Element::from(remove).leaves_focus_near(),
        ])
        .align(Align::Start)
        .spacing(Space::M)
    }

    /// Returns the field with a `time` in milliseconds, which sends what `msg` makes of
    /// another one.
    fn time_field(
        &self,
        time: Duration,
        msg: impl Fn(Duration) -> KeysMsg + Clone + 'static,
    ) -> Element<Msg> {
        let stepped = msg.clone();
        NumberField::new(u32::try_from(time.as_millis()).unwrap_or(u32::MAX))
            .digits(TIME_DIGITS)
            .unit("ms")
            .enabled(self.is_enabled())
            .once_per_press()
            .on_commit(move |millis| {
                let asked = Duration::from_millis(millis.into());
                (asked != time).then(|| Msg::Keys(msg(asked)))
            })
            .on_step(move |steps| {
                let step = TIME_STEP * steps.unsigned_abs();
                let asked = if steps > 0 {
                    time.saturating_add(step)
                } else {
                    time.saturating_sub(step)
                };
                Some(Msg::Keys(stepped(asked)))
            })
            .into()
    }

    /// Returns how a macro plays: one of `modes`, now `mode`. They have the whole width, or
    /// they would take more than two lines beside the drawing. `help` explains them.
    fn playback_line(&self, mode: PlayMode, modes: &[PlayMode], help: &str) -> Element<Msg> {
        let strings = self.strings;
        let help = help_button(
            HelpTopic::Macro,
            (strings.help_for)(strings.macro_playback),
            help,
            self.help,
        );
        let name = titled_row(vec![Label::new(strings.macro_playback).into(), help.into()]);
        let modes = modes.iter().map(|&offered| self.mode_choice(mode, offered));
        let modes = Element::wrapping_row(modes.collect()).spacing(Space::S);
        Element::column(vec![name, modes])
            .spacing(Space::Xs)
            .key(strings.macro_playback)
            .told_group(strings.macro_playback)
    }

    /// Returns the button for the `offered` way to play a macro, which plays as `mode`
    /// now. A number of times stands beside its button. The place for it is always there,
    /// so nothing moves when it comes.
    fn mode_choice(&self, mode: PlayMode, offered: PlayMode) -> Element<Msg> {
        let is_chosen = mem::discriminant(&mode) == mem::discriminant(&offered);
        let offered = if is_chosen { mode } else { offered };
        let button = self.button(&KeyOption {
            name: mode_name(offered, self.strings),
            icon: None,
            is_chosen,
            msg: Msg::Keys(KeysMsg::SetMode(offered)),
        });
        let PlayMode::Times(count) = offered else {
            return button;
        };
        let field = self.count_field(count).told(self.strings.macro_times);
        let field = if is_chosen { field } else { field.only_place() };
        Element::row(vec![button, field]).spacing(Space::S)
    }

    /// Returns the field with the number of times that a macro plays.
    fn count_field(&self, count: PlayCount) -> Element<Msg> {
        let change = move |asked: u32| {
            let asked = nearest_count(asked);
            (asked != count).then_some(Msg::Keys(KeysMsg::SetMode(PlayMode::Times(asked))))
        };
        let shown = u32::from(count.get());
        let field = NumberField::new(shown)
            .digits(COUNT_DIGITS)
            .unit("×")
            .enabled(self.is_enabled())
            .once_per_press()
            .on_commit(change)
            .on_step(move |steps| change(shown.saturating_add_signed(steps)));
        // The sign says "times" only to the eye.
        Element::from(field).told_value(shown.to_string())
    }

    /// Returns the line that chooses the `pauses` of a macro.
    fn pauses_line(&self, pauses: Pauses) -> Element<Msg> {
        let strings = self.strings;
        let fixed = match pauses {
            Pauses::Recorded => None,
            Pauses::Fixed(pause) => Some(pause),
        };
        let choices = [
            (strings.macro_pauses_recorded, Pauses::Recorded),
            (
                strings.macro_pauses_fixed,
                Pauses::Fixed(fixed.unwrap_or_default()),
            ),
        ];
        let choices =
            choices.map(|(name, pauses)| (name.to_owned(), Msg::Keys(KeysMsg::SetPauses(pauses))));
        let choices = Choices::new(choices, usize::from(fixed.is_some()))
            .enabled(self.is_enabled())
            .once_per_press();
        let mut row: Vec<Element<Msg>> = vec![choices.into()];
        row.extend(fixed.map(|pause| {
            self.time_field(pause.get(), |time| {
                KeysMsg::SetPauses(Pauses::Fixed(FixedPause::nearest(time)))
            })
        }));
        macro_row(strings.macro_pauses, Element::row(row).spacing(Space::S))
    }

    /// Returns the line with the keys of the macro `line` that replays it or records it
    /// again, if it `can_record`.
    fn recording_line(&self, line: &MacroLine, can_record: bool) -> Element<Msg> {
        let strings = self.strings;
        let row = |text: Element<Msg>, buttons: Vec<Element<Msg>>| {
            let mut row = vec![text.width(Length::Fill)];
            row.extend(buttons);
            let row = Element::row(row).spacing(Space::S).width(Length::Fill);
            macro_row(strings.macro_recording, row)
        };
        let stop = Button::primary(strings.stop_recording)
            .icon(Glyph::STOP)
            .on_click(Msg::Keys(KeysMsg::StopRecording));
        let recording = row(Label::new(strings.recording_hint).into(), vec![stop.into()]);
        // Both are news of one place, so the end is told only after the start was.
        let recording = recording.announced(Tone::Polite, Some(strings.recording_hint.to_owned()));
        if self.keys.is_recording {
            return recording;
        }
        let keys = if line.is_empty() {
            Element::from(Label::new(strings.macro_is_empty).trimmed())
        } else {
            // The time line below says what the keys are.
            Element::from(Label::new(line.keys()).trimmed()).untold()
        };
        let mut buttons = Vec::new();
        if self.is_enabled() && self.shows_animations && !line.is_empty() {
            let play = Button::secondary(strings.macro_play).icon(Glyph::PLAY);
            let play = play.on_click(Msg::Keys(KeysMsg::Play));
            buttons.push(Element::from(play).once_per_press());
        }
        let record = Button::secondary(strings.record).icon(Glyph::RECORD);
        buttons.push(if self.is_enabled() && can_record {
            // The focus may come here while Enter is held on "Remove".
            Element::from(record.on_click(Msg::Keys(KeysMsg::Record))).once_per_press()
        } else {
            record.into()
        });
        // The hint takes two lines in a small window.
        let ended = Some(strings.recording_ended.to_owned());
        let keys = row(keys, buttons).announced(Tone::Over, ended);
        keys.room_for(vec![recording])
    }

    /// Returns the switches for the `shortcuts` that the lock is for.
    fn locked_shortcuts(&self, shortcuts: &[KeyOption]) -> Element<Msg> {
        let strings = self.strings;
        let rows = shortcuts.chunks(2).map(|shortcuts| {
            let switches = shortcuts.iter();
            let switches =
                switches.map(|shortcut| Element::from(self.switch(shortcut)).width(Length::Fill));
            Element::row(switches.collect())
                .spacing(Space::Xl)
                .width(Length::Fill)
        });
        let (topic, text) = (HelpTopic::ShortcutLock, strings.shortcut_lock_hint);
        let help = help_button(
            topic,
            (strings.help_for)(strings.shortcut_lock_what),
            text,
            self.help,
        );
        let title = titled_row(vec![
            Label::new(strings.shortcut_lock_what)
                .role(TextRole::SectionTitle)
                .into(),
            help.into(),
        ]);
        let mut parts = vec![title];
        parts.extend(rows);
        Element::column(parts)
            .spacing(Space::Xs)
            .key(strings.shortcut_lock_what)
    }
}

/// Returns the group with how strictly the keyboard `view` filters double presses, with
/// one bar for each of its `levels`. No bar is filled while the `level` is unknown.
pub(crate) fn debounce_group(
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
    let mut steps = Element::from(steps).told(strings.debounce_of_all_keys);
    if level.is_some() {
        let count = usize::from(levels);
        steps = steps.told_value((strings.level_of)(position + 1, count));
    }
    let row = titled_row(vec![
        muted(strings.debounce_faster),
        steps,
        muted(strings.debounce_safer),
    ]);
    let group = Group::new().title(strings.debounce_of_all_keys).child(row);
    with_help(
        group,
        HelpTopic::Debounce,
        (strings.help_for)(strings.debounce_of_all_keys),
        strings.debounce_help,
        help,
    )
    .into()
}

/// Returns what is wrong, what that means, and the buttons that settle it.
fn problem_lines(problem: &Problem) -> Element<Msg> {
    let title = titled_row(vec![
        Icon::new(Glyph::WARNING).tone(IconTone::Warning).into(),
        Label::new(problem.title).role(TextRole::Heading).into(),
    ]);
    // The text of the question is shorter, but its buttons stay on the same line.
    let texts = problem.texts.iter().map(|text| Label::new(*text).into());
    let text = Element::from(Label::new(problem.text)).room_for(texts.collect());
    let failure = problem.failure.as_deref();
    let failure = failure.map(|text| warning(text).announced(Tone::Urgent, None));
    let button = |button: &RowButton| {
        let face = if button.is_primary {
            Button::primary(button.name)
        } else {
            Button::secondary(button.name)
        };
        Element::from(face.icon(button.icon).on_click(button.msg.clone())).once_per_press()
    };
    let has_buttons = problem.left.is_some() || problem.right.is_some();
    let buttons = has_buttons.then(|| {
        let left = problem.left.iter().map(button);
        let right = problem.right.iter().map(button);
        // With a key of its own for each button, the keyboard focus does not go from one to
        // another.
        titled_row(
            left.chain([Element::spacer().height(Length::Hug)])
                .chain(right)
                .collect(),
        )
    });
    let lines = [title, text].into_iter().chain(failure).chain(buttons);
    Element::column(lines.collect()).spacing(Space::M)
}

const fn mode_name(mode: PlayMode, strings: &'static Strings) -> &'static str {
    match mode {
        PlayMode::Once => strings.macro_once,
        PlayMode::WhileHeld => strings.macro_while_held,
        PlayMode::UntilPressed => strings.macro_until_pressed,
        PlayMode::HeldDown => strings.macro_hold,
        PlayMode::Times(_) => strings.macro_times,
    }
}

/// Returns the number of times for the typed `count`: the smallest or the largest one if
/// it is outside.
fn nearest_count(count: u32) -> PlayCount {
    let count = u8::try_from(count).unwrap_or(u8::MAX);
    PlayCount::new(count).unwrap_or(PlayCount::MIN)
}

/// Returns how wide the names of the rows of a macro are, so that what follows starts in one
/// line.
const fn name_width(theme: &Theme) -> f32 {
    theme.metrics.row_label_width_narrow
}

/// Returns `control` after its name, as [`named_row`] with the narrow names of a macro.
fn macro_row(name: &str, control: Element<Msg>) -> Element<Msg> {
    let label = Element::from(Label::new(name)).width_from_theme(name_width);
    Element::named(label, control).key(name)
}

/// Returns how wide the names of the times of a macro are, so that their fields stand in
/// one line.
fn time_name_width(theme: &Theme) -> f32 {
    0.65 * theme.metrics.row_label_width
}

/// Returns how wide the number of bytes beside the bar is, so that the bar always ends at the
/// same place.
fn bytes_width(theme: &Theme) -> f32 {
    0.8 * theme.metrics.row_label_width
}

/// Returns one line of the list of shortcuts: the keys, and what they do.
fn shortcut_line(line: &ShortcutLine) -> Element<Msg> {
    let sign = Icon::new(Glyph::WARNING).tone(IconTone::Warning);
    let sign = line.is_warning.then(|| sign.into());
    let work = muted(&line.work).width(Length::Fill);
    let work = titled_row(sign.into_iter().chain([work]).collect());
    named_row(&line.keys, work.width(Length::Fill), true)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use mygearpanel_core::{KeyUsage, KeyWork, KeyboardFunction, MediaKey, Modifiers, MouseAction};
    use mygearpanel_devices::{ALU104_LAYOUT as LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT};
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::canvas::DrawCall;
    use mygearpanel_ui::element::Interaction;
    use mygearpanel_ui::widget::MapPick;
    use mygearpanel_ui::{InputEvent, Program, RecordingCanvas, Rect, Size};

    use super::*;
    use crate::blend_picker::BlendEdit;
    use crate::control::ControlChange;
    use crate::gradient::Gradient;
    use crate::key_editor::ActionKind;
    use crate::sample::{SampleState, devices_in};
    use crate::work_names::kind_name_and_sign;

    /// Returns what a key as wide as a letter shows with `work` on it, on the narrowest
    /// drawing of `layout`: its words, and how many signs.
    fn shown_work(layout: &'static KeyboardLayout, work: KeyWork) -> (Vec<String>, usize) {
        let strings = Language::English.strings();
        let face = KeyFace::of_work(work, layout, strings, PartTone::Tinted);
        let rect = Rect::new(500.0, 500.0, 100.0, 100.0);
        let part = face.on(MapPart::new(rect, "Q"), layout);
        let mut element = Element::<()>::from(keyboard_map(layout, vec![part]));
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let place = Rect::new(0.0, 0.0, 602.0, 602.0);
        element.layout(place, &mut canvas, &theme);
        element.paint(&mut canvas, &theme, &Interaction::default());
        let icons = canvas.calls().iter();
        let icons = icons.filter(|call| matches!(call, DrawCall::Icon { .. }));
        let texts = canvas.texts().into_iter().map(str::to_owned);
        // What the screen of a keyboard says is not on a key.
        let texts = texts.filter(|text| text != "OLED");
        (texts.collect(), icons.count())
    }

    #[test]
    fn keys_tab_shows_a_word_or_a_sign_for_every_work_a_key_can_get() {
        for layout in [&LAYOUT, &APEX_PRO_LAYOUT, &K100_LAYOUT] {
            let presses = key_parts(layout).flat_map(|part| {
                let key = KeyUsage(part.id.0);
                [Modifiers::NONE, Modifiers::CTRL]
                    .map(|modifiers| KeyWork::Press { modifiers, key })
            });
            let works = presses
                .chain(MediaKey::ALL.map(KeyWork::Media))
                .chain(MouseAction::ALL.map(KeyWork::Mouse))
                .chain(KeyboardFunction::ALL.map(KeyWork::Keyboard))
                .chain([KeyWork::Nothing]);
            for work in works {
                let (texts, icons) = shown_work(layout, work);

                assert_eq!(texts.len() + icons, 1, "{work:?}: {texts:?}");
                assert!(texts.iter().all(|text| !text.is_empty()), "{work:?}");
            }
        }
    }

    #[test]
    fn keys_tab_writes_the_short_form_of_the_key_that_another_one_types() {
        for (key, short) in [(0x2C, "Spc"), (0x28, "Ent"), (0xE1, "Shf")] {
            let work = KeyWork::Press {
                modifiers: Modifiers::NONE,
                key: KeyUsage(key),
            };

            let shown = shown_work(&LAYOUT, work);

            assert_eq!(shown, (vec![short.to_owned()], 0));
        }
    }

    const A: PartId = PartId(4);
    const G: PartId = PartId(10);

    /// The tab on the drawing of a keyboard, and what it was asked for.
    struct Tab {
        program: Program<(), Msg>,
        sent: Rc<RefCell<Vec<Msg>>>,
    }

    impl Tab {
        /// Shows `keys` with `picked` picked.
        fn new(keys: KeysView, picked: Option<PartId>) -> Self {
            let mut editor = KeyEditor::default();
            if let Some(part) = picked {
                let index = key_parts(&LAYOUT).position(|key| key.id == part).unwrap();
                editor.pick(&LAYOUT, &MapPick::Part(index), Some);
            }
            let show = move |(): &()| {
                let state = TabState {
                    tested: None,
                    gradient: &Gradient::default(),
                    own_gradient: None,
                    last_fills: &crate::own_keys::LastFills::default(),
                    blend: &BlendEdit::default(),
                    takes_color: false,
                    effect_filter: &crate::effects_box::EffectFilter::default(),
                    shows_animations: true,
                    help: None,
                    pick: None,
                    last_colors: &[],
                };
                let strings = Language::English.strings();
                let mut tab = keys_tab(&LAYOUT, &keys, &editor, state, strings);
                let (drawing, _) = tab.drawing.take().expect("the drawing of the keys");
                Element::column(vec![drawing, tab.options()])
            };
            let sent = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&sent);
            let update = move |(): &mut (), msg| sink.borrow_mut().push(msg);
            let mut program = Program::new((), update, show, Theme::dark());
            program.resize(Size::new(1200.0, 900.0), &mut RecordingCanvas::new());
            Self { program, sent }
        }

        fn painted(&self) -> RecordingCanvas {
            let mut canvas = RecordingCanvas::new();
            self.program.paint(&mut canvas);
            canvas
        }

        fn shows(&self, text: &str) -> bool {
            self.painted().texts().contains(&text)
        }

        /// Returns how many dots are on the keys.
        fn dots(&self) -> usize {
            let painted = self.painted();
            let calls = painted.calls().iter();
            calls
                .filter(|call| {
                    matches!(call, DrawCall::FillRect { rect, .. } if rect.width.max(rect.height) < 8.0)
                })
                .count()
        }

        /// Clicks `text` and returns what that sent.
        fn click(&mut self, text: &str) -> Vec<Msg> {
            let painted = self.painted();
            let mut calls = painted.calls().iter();
            let at = calls.find_map(|call| match call {
                DrawCall::Text {
                    text: shown, rect, ..
                } => (&**shown == text).then(|| rect.center()),
                _ => None,
            });
            let at = at.expect("the text is painted");
            for event in [
                InputEvent::PointerMoved(at),
                InputEvent::PointerPressed(at),
                InputEvent::PointerReleased(at),
            ] {
                self.program.handle(event, &mut RecordingCanvas::new());
            }
            self.sent.take()
        }
    }

    fn option(name: &'static str, part: PartId) -> KeyOption {
        KeyOption {
            name,
            icon: None,
            is_chosen: false,
            msg: option_msg(part),
        }
    }

    /// Returns a message that tells the options apart.
    fn option_msg(part: PartId) -> Msg {
        let device = devices_in(SampleState::Keyboard).remove(0).key;
        Msg::ChangeControl(device, ControlChange::Key(part, None))
    }

    /// Returns a view with G picked, which has two kinds and two options.
    fn view() -> KeysView {
        let strings = Language::English.strings();
        let kinds = [ActionKind::Usual, ActionKind::Media].map(|kind| {
            let (name, icon) = kind_name_and_sign(kind, strings);
            KeyOption {
                name,
                icon: Some(icon),
                is_chosen: kind == ActionKind::Media,
                msg: Msg::Keys(KeysMsg::Open(kind)),
            }
        });
        let rows = vec![
            KeyRow::Tiles {
                options: kinds.into(),
                wide: WideTiles::Kinds,
            },
            KeyRow::Buttons(vec![option("one", A), option("two", G)]),
        ];
        KeysView {
            can_pick: true,
            can_change: true,
            is_recording: false,
            problem: None,
            marked: BTreeSet::new(),
            told: BTreeMap::new(),
            help: String::new(),
            nothing_picked: NothingPicked::Line("nothing is picked"),
            layer: None,
            faces: BTreeMap::new(),
            picked: Some(PickedKey {
                names: vec!["held key".to_owned(), "G".to_owned()],
                sign: None,
                work: "work of now".to_owned(),
                is_pressing: None,
                rows,
            }),
        }
    }

    #[test]
    fn tiles_mark_the_chosen_option_after_one_without_a_sign() {
        let mut view = view();
        let KeyRow::Tiles { options, .. } = &mut view.picked.as_mut().unwrap().rows[0] else {
            panic!("the kinds come first");
        };
        options[0].icon = None;
        let tab = Tab::new(view, Some(G));

        let nodes = tab.program.describe().nodes;
        let mut tellings = nodes.iter().map(|node| &node.telling);
        let media = Language::English.strings().key_media;
        let tile = tellings.find(|telling| telling.name == media).unwrap();
        assert_eq!(tile.is_on, Some(true));
    }

    #[test]
    fn tab_shows_only_the_kinds_and_options_of_the_view() {
        let tab = Tab::new(view(), Some(G));

        let strings = Language::English.strings();
        for shown in [
            "held key",
            "work of now",
            strings.key_default,
            strings.key_media,
            "one",
            "two",
        ] {
            assert!(tab.shows(shown), "{shown}");
        }
        for hidden in [
            strings.key_macro,
            strings.wheel_nothing,
            strings.wheel_pressing,
            "nothing is picked",
        ] {
            assert!(!tab.shows(hidden), "{hidden}");
        }
    }

    #[test]
    fn tab_sends_what_the_clicked_option_says_only_while_the_view_can_change() {
        let mut tab = Tab::new(view(), Some(G));
        assert_eq!(tab.click("two"), [option_msg(G)]);
        let open = Msg::Keys(KeysMsg::Open(ActionKind::Media));
        let media = Language::English.strings().key_media;
        assert_eq!(tab.click(media), [open]);

        let asleep = KeysView {
            can_pick: false,
            can_change: false,
            ..view()
        };
        let mut tab = Tab::new(asleep, Some(G));
        for text in ["two", media, "A"] {
            assert_eq!(tab.click(text), [], "{text}");
        }
    }

    #[test]
    fn tab_has_a_dot_on_each_marked_key() {
        let marked = KeysView {
            marked: [A, G].into(),
            ..view()
        };

        let plain = Tab::new(view(), None).dots();
        assert_eq!(Tab::new(marked, None).dots(), plain + 2);
    }

    #[test]
    fn tab_says_what_can_be_picked() {
        let nothing = KeysView {
            picked: None,
            ..view()
        };

        assert!(Tab::new(nothing, None).shows("nothing is picked"));
    }
}
