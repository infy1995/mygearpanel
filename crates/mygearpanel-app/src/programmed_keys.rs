//! What the tab "Keys" shows of a keyboard that stores what its keys do: the
//! [`KeysView`] of its [`ShownWorks`].
//!
//! Everything comes from the [`StoredKeysSpec`] of the keyboard, its drawing and what was
//! read from it, so a new keyboard gets the tab with its driver alone.

use std::collections::{BTreeMap, BTreeSet};

use mygearpanel_core::{
    KeyChange, KeyLayer, KeyUsage, KeyWork, KeyWorkKind, KeyboardFunction, KeyboardLayout,
    KeyboardPart, MediaKey, Modifiers, MouseAction, PartId, PartKind, StoredKeys, StoredKeysSpec,
    StoredWork,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{MapSign, PartTone};

use crate::app::Msg;
use crate::devices::DeviceView;
use crate::key_actions::key_parts;
use crate::key_editor::{ActionKind, KeyEditor, KeysMsg};
use crate::key_names::{full_name, key_part};
use crate::keys_page::{KeyFace, KeyOption, KeyRow, KeysView, NothingPicked, PickedKey};
use crate::macro_rows::MacroRows;
use crate::shortcut_list::shortcut_lines;
use crate::stored_works::ShownWorks;
use crate::work_names::{
    MODIFIERS, function_name, media_icon, media_name, mouse_name, work_glyph, work_name,
};

/// How many media keys, whose signs need room, or functions with long names stand in one row.
const WIDE_COLUMNS: usize = 3;
/// How many of the other options stand in one row.
const COLUMNS: usize = 4;

/// The functions whose effect stays when no key has them any more.
const SWITCHES: [KeyboardFunction; 3] = [
    KeyboardFunction::LockWindowsKey,
    KeyboardFunction::LockCommandKey,
    KeyboardFunction::SwitchPairs,
];

/// The media keys in the order of the page.
const MEDIA: [MediaKey; 7] = [
    MediaKey::VolumeUp,
    MediaKey::VolumeDown,
    MediaKey::Mute,
    MediaKey::PlayPause,
    MediaKey::PreviousTrack,
    MediaKey::NextTrack,
    MediaKey::Calculator,
];

/// Everything the view of the keys is made from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ProgrammedKeys<'a> {
    /// The keyboard.
    pub device: &'a DeviceView,
    /// What can be chosen for its keys.
    pub spec: StoredKeysSpec,
    /// The drawing of its keys.
    pub layout: &'static KeyboardLayout,
    /// What the keys do on the layer in view, once it is read.
    pub works: Option<&'a ShownWorks>,
    /// What the keys do on the other layer, if that was read.
    pub others: Option<&'a ShownWorks>,
    /// The key being changed.
    pub editor: &'a KeyEditor,
    /// Whether a key can be changed now.
    pub can_change: bool,
    /// What there is to show of the macros, if the keyboard stores any.
    pub macros: Option<MacroRows<'a>>,
    /// The texts.
    pub strings: &'static Strings,
}

impl ProgrammedKeys<'_> {
    /// Returns what the tab shows.
    pub fn view(&self) -> KeysView {
        let layer = self.editor.layer();
        let known = self.works.map(|works| self.known(works));
        let known = known.unwrap_or_else(|| Known {
            nothing_picked: NothingPicked::Line(self.not_read()),
            ..Known::default()
        });
        KeysView {
            can_pick: self.works.is_some() && self.device.can_change(),
            can_change: self.works.is_some() && self.can_change,
            is_recording: self.macros.is_some_and(|macros| macros.is_recording()),
            layer: self.spec.has_fn_layer.then_some(layer),
            faces: known.faces,
            marked: known.marked,
            help: self.help(),
            nothing_picked: known.nothing_picked,
            picked: known.picked,
            // On Bluetooth nothing can be settled.
            problem: self
                .macros
                .filter(|_| self.device.can_change())
                .and_then(|macros| macros.problem_of_all()),
            tallest: self.tallest(layer),
        }
    }

    /// Returns what is only known once the layer was read.
    fn known(&self, works: &ShownWorks) -> Known {
        let picked = self.editor.part();
        let picked = picked.and_then(|part| key_part(self.layout, part));
        let picked = picked.map(|part| self.picked(works, part));
        match works.layer() {
            KeyLayer::Plain => Known {
                faces: self.missing_faces(works.layer()),
                marked: works.changed().collect(),
                nothing_picked: NothingPicked::Line(self.strings.pick_a_stored_key),
                picked,
            },
            KeyLayer::WithFn => Known {
                faces: self.shortcut_faces(works),
                nothing_picked: NothingPicked::Shortcuts(shortcut_lines(works, self.strings)),
                picked,
                ..Known::default()
            },
        }
    }

    /// Returns what the user can do on the drawing.
    fn help(&self) -> String {
        let strings = self.strings;
        let mut help = strings.stored_keys_hint.to_owned();
        let has_pairs = self.device.capabilities.key_pairs.is_some();
        let more = [
            has_pairs.then_some(strings.stored_keys_snap_tap_hint),
            self.spec
                .has_fn_layer
                .then_some(strings.stored_keys_fn_hint),
        ];
        for sentence in more.into_iter().flatten() {
            help.push(' ');
            help.push_str(sentence);
        }
        help
    }

    /// Returns why the keys are not there.
    const fn not_read(&self) -> &'static str {
        if self.device.connection.is_none() {
            self.strings.stored_keys_not_read_asleep
        } else if self.device.takes_settings {
            // The view does not tell whether they are still being read.
            self.strings.stored_keys_not_read_open_again
        } else {
            self.strings.stored_keys_not_read
        }
    }

    /// Returns the look of the keys whose macro on `layer` is missing.
    fn missing_faces(&self, layer: KeyLayer) -> BTreeMap<PartId, KeyFace> {
        let macros = self.macros.iter();
        let missing = macros.flat_map(|macros| macros.missing_on(layer));
        let face = KeyFace {
            sign: Some(MapSign::Icon(Glyph::WARNING)),
            stand_in: None,
            tone: PartTone::Plain,
        };
        missing.map(|part| (part, face.clone())).collect()
    }

    /// Returns the look of the keys with Fn: the sign of each shortcut, and all others dim.
    fn shortcut_faces(&self, works: &ShownWorks) -> BTreeMap<PartId, KeyFace> {
        let faces = key_parts(self.layout).map(|part| {
            let signed = |sign| KeyFace {
                sign: Some(sign),
                stand_in: None,
                tone: PartTone::Tinted,
            };
            let face = match works.stored(part.id) {
                StoredWork::Reset => Some(signed(MapSign::Icon(Glyph::WARNING))),
                StoredWork::Other(_) => Some(signed(MapSign::Text("?".to_owned()))),
                _ => works.work(part.id).map(|work| {
                    KeyFace::of_work(work, self.layout, self.strings, PartTone::Tinted)
                }),
            };
            let face = face.unwrap_or_else(|| KeyFace {
                sign: None,
                stand_in: None,
                // Fn itself is held.
                tone: if part.kind == PartKind::Fixed {
                    PartTone::Plain
                } else {
                    PartTone::Dim
                },
            });
            (part.id, face)
        });
        faces.chain(self.missing_faces(works.layer())).collect()
    }

    /// Returns what is told of the picked `part`.
    fn picked(&self, works: &ShownWorks, part: &KeyboardPart) -> PickedKey {
        let strings = self.strings;
        let layer = works.layer();
        let name = full_name(self.layout, part, strings);
        let names = match layer {
            KeyLayer::WithFn if part.kind != PartKind::Fixed => vec!["Fn".to_owned(), name],
            _ => vec![name],
        };
        let card = |work: String, rows| PickedKey {
            names,
            sign: self.sign_of(works, part.id).filter(|_| !work.is_empty()),
            work,
            is_pressing: None,
            rows,
        };
        if part.kind == PartKind::Fixed {
            return card(String::new(), vec![KeyRow::Note(strings.key_is_fixed)]);
        }
        if self.spec.fixed.contains(&(layer, part.id)) {
            return card(String::new(), vec![KeyRow::Note(strings.cannot_be_changed)]);
        }
        let work = self.work_text(works, part.id);
        let rows = match works.stored(part.id) {
            StoredWork::Paired(partner) => vec![KeyRow::Link {
                text: strings.key_is_in_pair,
                name: strings.open_snap_tap,
                msg: Msg::Keys(KeysMsg::OpenPair([part.id, partner])),
            }],
            StoredWork::Reset => {
                let has_usual_work = layer == KeyLayer::Plain || works.has_factory_work(part.id);
                let then = if has_usual_work {
                    strings.usual_after_reset.to_owned()
                } else {
                    (strings.reset_off_then)(&full_name(self.layout, part, strings))
                };
                self.reset_rows(self.change(works, part.id, None), then)
            }
            StoredWork::Default | StoredWork::Set(_) | StoredWork::Other(_) => {
                self.key_rows(works, part.id)
            }
        };
        card(work, rows)
    }

    /// Returns what `part` does now, in words.
    fn work_text(&self, works: &ShownWorks, part: PartId) -> String {
        let strings = self.strings;
        match works.stored(part) {
            StoredWork::Paired(partner) => {
                let partner = key_part(self.layout, partner);
                let name = partner.map(|part| full_name(self.layout, part, strings));
                (strings.pair_with)(&name.unwrap_or_default())
            }
            StoredWork::Reset => strings.keyboard_reset.to_owned(),
            StoredWork::Other(_) => strings.work_unknown.to_owned(),
            StoredWork::Set(KeyWork::Macro { .. }) => {
                let macros = self.macros.as_ref();
                let text = macros.and_then(|macros| macros.work_text(works.layer(), part));
                text.unwrap_or(strings.key_macro).to_owned()
            }
            StoredWork::Default | StoredWork::Set(_) => match works.work(part) {
                Some(work) => work_name(work, self.layout, strings),
                None if works.layer() == KeyLayer::WithFn => strings.no_shortcut.to_owned(),
                None => strings.key_as_usual.to_owned(),
            },
        }
    }

    /// Returns the kinds of work for `part` and the options of the one that is open.
    fn key_rows(&self, works: &ShownWorks, part: PartId) -> Vec<KeyRow> {
        let stored = works.stored(part);
        let kind = self.editor.opened().or(match stored {
            StoredWork::Default => Some(ActionKind::Usual),
            StoredWork::Set(work) => Some(kind_of(work)),
            _ => None,
        });
        let is_lost = match stored {
            StoredWork::Set(work) => !self.is_offered(work),
            StoredWork::Other(_) => true,
            _ => false,
        };
        let busy = self.macros.and_then(|macros| macros.busy_text());
        let note = if let Some(busy) = busy.filter(|_| kind != Some(ActionKind::Macro)) {
            Some(busy)
        } else if kind == Some(ActionKind::Macro)
            && self.macros.is_some_and(|macros| macros.asks_remove())
        {
            // The question is not about this key alone.
            None
        } else if is_lost {
            Some(self.strings.unknown_work_is_lost)
        } else {
            self.stays_switched(works, part)
        };
        self.rows_of(works, part, kind, note)
    }

    /// Tells whether the page offers `work` for a key, so that it can come back. A macro
    /// that is not ours cannot.
    fn is_offered(&self, work: KeyWork) -> bool {
        let spec = self.spec;
        spec.kinds.contains(&work.kind())
            && match work {
                KeyWork::Keyboard(function) => spec.functions.contains(&function),
                KeyWork::Macro { .. } => self.macros.is_some_and(|macros| macros.are_ours()),
                _ => true,
            }
    }

    /// Returns the rows for a key that resets the keyboard: only `turn_off`, and what the
    /// key does `then`.
    fn reset_rows(&self, turn_off: Msg, then: String) -> Vec<KeyRow> {
        vec![
            KeyRow::Warning(self.strings.keyboard_reset_warning.to_owned()),
            KeyRow::Action {
                name: self.strings.turn_reset_off,
                msg: turn_off,
                then,
            },
        ]
    }

    /// Returns the rows for `part` with `kind` open and `note` as the last line.
    fn rows_of(
        &self,
        works: &ShownWorks,
        part: PartId,
        kind: Option<ActionKind>,
        note: Option<&'static str>,
    ) -> Vec<KeyRow> {
        let offered = self.spec.kinds;
        let mut kinds = vec![(ActionKind::Usual, self.change(works, part, None))];
        for (kind, needs, msg) in [
            (
                ActionKind::Press,
                KeyWorkKind::Press,
                Msg::Keys(KeysMsg::Choose(true)),
            ),
            (
                ActionKind::Macro,
                KeyWorkKind::Macro,
                Msg::Keys(KeysMsg::Open(ActionKind::Macro)),
            ),
            (
                ActionKind::Media,
                KeyWorkKind::Media,
                Msg::Keys(KeysMsg::Open(ActionKind::Media)),
            ),
            (
                ActionKind::Mouse,
                KeyWorkKind::Mouse,
                Msg::Keys(KeysMsg::Open(ActionKind::Mouse)),
            ),
            (
                ActionKind::Keyboard,
                KeyWorkKind::Keyboard,
                Msg::Keys(KeysMsg::Open(ActionKind::Keyboard)),
            ),
            (
                ActionKind::Nothing,
                KeyWorkKind::Nothing,
                self.change(works, part, Some(KeyWork::Nothing)),
            ),
        ] {
            if offered.contains(&needs) {
                kinds.push((kind, msg));
            }
        }
        let options = match kind {
            Some(ActionKind::Press) => vec![self.press_row(works, part)],
            Some(ActionKind::Macro) => {
                let macros = self.macros.as_ref();
                let stored = works.stored(part);
                macros.map_or_default(|macros| macros.rows(works.layer(), part, stored))
            }
            Some(ActionKind::Media) => {
                let media = MEDIA.map(|key| {
                    let icon = Some(media_icon(key));
                    (KeyWork::Media(key), media_name(key, self.strings), icon)
                });
                vec![self.options(works, part, media, WIDE_COLUMNS)]
            }
            Some(ActionKind::Mouse) => {
                let mouse = MouseAction::ALL
                    .map(|it| (KeyWork::Mouse(it), mouse_name(it, self.strings), None));
                vec![self.options(works, part, mouse, COLUMNS)]
            }
            Some(ActionKind::Keyboard) => {
                // Four names with signs have no room in the smallest window.
                let functions = self.spec.functions.iter();
                let functions = functions
                    .map(|&it| (KeyWork::Keyboard(it), function_name(it, self.strings), None));
                vec![self.options(works, part, functions, WIDE_COLUMNS)]
            }
            Some(ActionKind::Usual | ActionKind::Nothing) | None => Vec::new(),
        };
        let mut rows = vec![KeyRow::Kinds {
            kinds,
            chosen: kind,
        }];
        rows.extend(options);
        rows.extend(note.map(KeyRow::Muted));
        rows
    }

    /// Returns the options with these works for `part`.
    fn options(
        &self,
        works: &ShownWorks,
        part: PartId,
        options: impl IntoIterator<Item = (KeyWork, &'static str, Option<Glyph>)>,
        columns: usize,
    ) -> KeyRow {
        let options = options.into_iter().map(|(work, name, icon)| KeyOption {
            name,
            icon,
            is_chosen: works.work(part) == Some(work),
            msg: self.change(works, part, Some(work)),
        });
        KeyRow::Grid {
            options: options.collect(),
            columns,
        }
    }

    /// Returns the modifiers and the key that `part` presses.
    fn press_row(&self, works: &ShownWorks, part: PartId) -> KeyRow {
        let Some((modifiers, key)) = works.press(part) else {
            return KeyRow::Press {
                modifiers: Vec::new(),
                key: None,
            };
        };
        let name = key_part(self.layout, PartId(key.0));
        let options = MODIFIERS.map(|(modifier, bit)| {
            let modifiers = modifiers.toggled(bit);
            KeyOption {
                name: modifier.name(),
                icon: None,
                is_chosen: !modifiers.has(bit),
                msg: self.change(works, part, Some(KeyWork::Press { modifiers, key })),
            }
        });
        KeyRow::Press {
            modifiers: options.into(),
            key: name.map(|part| full_name(self.layout, part, self.strings)),
        }
    }

    /// Returns what to know before `part` gets other work, if it is the last key known to
    /// have a function that switches something: that then stays as it is.
    fn stays_switched(&self, works: &ShownWorks, part: PartId) -> Option<&'static str> {
        let KeyWork::Keyboard(function) = works.work(part)? else {
            return None;
        };
        let others = self.others.into_iter().flat_map(ShownWorks::working);
        let here = works.working().filter(|(other, _)| other.id != part);
        let mut works = here.chain(others);
        let is_last = works.all(|(_, work)| work != KeyWork::Keyboard(function));
        if is_last {
            self.switch_note(function)
        } else {
            None
        }
    }

    /// Returns what stays as it is when no key has `function` any more.
    const fn switch_note(&self, function: KeyboardFunction) -> Option<&'static str> {
        match function {
            KeyboardFunction::LockWindowsKey => Some(self.strings.lock_may_stay_on),
            KeyboardFunction::LockCommandKey => Some(self.strings.command_lock_may_stay_on),
            KeyboardFunction::SwitchPairs => Some(self.strings.pairs_may_stay_off),
            _ => None,
        }
    }

    /// Returns the rows of the tallest cards: all functions, and choosing the key of a
    /// shortcut, with each note, and the reset.
    fn tallest(&self, layer: KeyLayer) -> Vec<Vec<KeyRow>> {
        let empty = ShownWorks::new(self.layout, layer, &StoredKeys::default(), []);
        let mut parts = key_parts(self.layout).map(|part| part.id);
        // Only of a key that types something the modifiers can be chosen at once.
        let part = parts.find(|&part| empty.press(part).is_some());
        let part = part.unwrap_or(PartId(0));
        let offered = [
            (KeyWorkKind::Keyboard, ActionKind::Keyboard),
            (KeyWorkKind::Media, ActionKind::Media),
            (KeyWorkKind::Press, ActionKind::Press),
        ];
        let offered = offered.map(|(needs, kind)| self.spec.kinds.contains(&needs).then_some(kind));
        let notes = SWITCHES.map(|function| self.switch_note(function));
        let notes = notes.into_iter().flatten();
        let notes = notes.chain([self.strings.unknown_work_is_lost]);
        let mut cards = Vec::new();
        for note in notes {
            for kind in offered.into_iter().flatten() {
                let mut rows = self.rows_of(&empty, part, Some(kind), Some(note));
                // While choosing the row has its hint itself.
                if kind == ActionKind::Press && !self.editor.is_choosing() {
                    rows.push(KeyRow::Note(self.strings.choose_key_hint));
                }
                cards.push(rows);
            }
        }
        if let Some(macros) = &self.macros {
            let mut rows = self.rows_of(&empty, part, None, None);
            rows.extend(macros.tallest());
            cards.push(rows);
        }
        let nothing = Msg::Keys(KeysMsg::Choose(false));
        for then in [
            self.strings.usual_after_reset.to_owned(),
            (self.strings.reset_off_then)(self.strings.key_as_usual),
        ] {
            cards.push(self.reset_rows(nothing.clone(), then));
        }
        cards
    }

    /// Returns the message that asks for the `wanted` work of `part`, in place of what the
    /// page shows now.
    fn change(&self, works: &ShownWorks, part: PartId, wanted: Option<KeyWork>) -> Msg {
        let change = KeyChange {
            layer: works.layer(),
            part,
            seen: works.stored(part),
            wanted,
        };
        Msg::ChangeStoredKey(self.device.key, change)
    }

    /// Returns the sign beside what `part` does now.
    fn sign_of(&self, works: &ShownWorks, part: PartId) -> Option<Glyph> {
        let macros = self.macros.as_ref();
        if macros.is_some_and(|macros| macros.is_missing(works.layer(), part)) {
            return Some(Glyph::WARNING);
        }
        match works.stored(part) {
            StoredWork::Paired(_) => Some(Glyph::PAIR),
            StoredWork::Reset => Some(Glyph::WARNING),
            StoredWork::Other(_) => None,
            StoredWork::Default | StoredWork::Set(_) => works.work(part).map(work_glyph),
        }
    }
}

/// The parts of the view that need what was read.
#[derive(Debug, Default)]
struct Known {
    faces: BTreeMap<PartId, KeyFace>,
    marked: BTreeSet<PartId>,
    nothing_picked: NothingPicked,
    picked: Option<PickedKey>,
}

/// Returns what `part` does after its new key was chosen on the drawing: the modifiers were
/// chosen for the shortcut, not for its key.
pub(crate) fn press_with(works: &ShownWorks, part: PartId, key: KeyUsage) -> KeyWork {
    let held = works.press(part);
    let modifiers = held.map_or(Modifiers::NONE, |(modifiers, _)| modifiers);
    KeyWork::Press { modifiers, key }
}

/// Returns the kind of `work`.
const fn kind_of(work: KeyWork) -> ActionKind {
    match work {
        KeyWork::Press { .. } => ActionKind::Press,
        KeyWork::Media(_) => ActionKind::Media,
        KeyWork::Mouse(_) => ActionKind::Mouse,
        KeyWork::Keyboard(_) => ActionKind::Keyboard,
        KeyWork::Macro { .. } => ActionKind::Macro,
        KeyWork::Nothing => ActionKind::Nothing,
    }
}
