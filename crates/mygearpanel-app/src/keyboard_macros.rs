//! Our copy of the macros that keyboards store: one file per keyboard, such as
//! `%APPDATA%\MyGearPanel\macros\keyboard-0c45-80cc.dat`.
//!
//! A keyboard does not tell whose macros it holds, and what somebody else recorded is not
//! read. So the macros in it count as ours only if they are those of its file. That also
//! says which change of them was begun, before the keyboard gets its first packet, so that a
//! change that broke off can be finished after a restart:
//!
//! ```text
//! macro 0 0 plain 48 once quick 7c+0 7c-85
//! after 1 0 plain 48 times:3 quick 7d+0 7d-85
//! change plain 48 macro:0:once macro:1:times:3
//! ```
//!
//! `macro` is one that the keyboard holds: its number, its place, the layer (`plain` or
//! `fn`) and the key that it was recorded for, and the [`Macro`]. The other lines are there
//! only while a change is not finished: `after` is one that the keyboard holds then, and
//! `change` tells the key, what it did before and what it is to do. `cleared` says that the
//! keyboard held no macro when the change began, `removing` that all of them were
//! being removed, and `unclear` that a change broke off which cannot be finished any more.
//!
//! It is what the user typed. So nothing of it is ever shown in an error or a log, and a
//! damaged file is removed without a copy of it. Then the macros in that keyboard count as
//! those of another program. A keyboard without macros of ours has no file. Two keyboards
//! of one model share theirs, because nothing tells them apart.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use mygearpanel_core::{
    DeviceKind, KeyLayer, KeyUsage, KeyWork, KeyboardFunction, MacroId, MacroPlay, MacroSlot,
    MacroSpec, MediaKey, Modifiers, MouseAction, PartId, PlayCount, StoredMacro, StoredWork,
};

use crate::data_file::{DataFile, FileProblem, sweep_temp_files};
use crate::macros::Macro;
use crate::settings_store::DeviceKey;

/// What the name of a file ends with.
const ENDING: &str = ".dat";

/// The names of the media keys in the file.
pub(crate) const MEDIA_KEYS: [(MediaKey, &str); 7] = [
    (MediaKey::VolumeDown, "volume_down"),
    (MediaKey::VolumeUp, "volume_up"),
    (MediaKey::Mute, "mute"),
    (MediaKey::PreviousTrack, "previous_track"),
    (MediaKey::PlayPause, "play_pause"),
    (MediaKey::NextTrack, "next_track"),
    (MediaKey::Calculator, "calculator"),
];

/// The names of what a key does as a mouse.
pub(crate) const MOUSE_ACTIONS: [(MouseAction, &str); 10] = [
    (MouseAction::Left, "left"),
    (MouseAction::Right, "right"),
    (MouseAction::Middle, "middle"),
    (MouseAction::Back, "back"),
    (MouseAction::Forward, "forward"),
    (MouseAction::WheelUp, "wheel_up"),
    (MouseAction::WheelDown, "wheel_down"),
    (MouseAction::WheelLeft, "wheel_left"),
    (MouseAction::WheelRight, "wheel_right"),
    (MouseAction::DoubleClick, "double_click"),
];

/// The names of the functions of the keyboard itself.
const FUNCTIONS: [(KeyboardFunction, &str); 16] = [
    (KeyboardFunction::Brighter, "brighter"),
    (KeyboardFunction::Dimmer, "dimmer"),
    (KeyboardFunction::NextEffect, "next_effect"),
    (KeyboardFunction::NextColor, "next_color"),
    (KeyboardFunction::Faster, "faster"),
    (KeyboardFunction::Slower, "slower"),
    (KeyboardFunction::LightOff, "light_off"),
    (KeyboardFunction::ShowBattery, "show_battery"),
    (KeyboardFunction::Bluetooth1, "bluetooth_1"),
    (KeyboardFunction::Bluetooth2, "bluetooth_2"),
    (KeyboardFunction::Bluetooth3, "bluetooth_3"),
    (KeyboardFunction::ConnectAgain, "connect_again"),
    (KeyboardFunction::LockWindowsKey, "lock_windows_key"),
    (KeyboardFunction::LockCommandKey, "lock_command_key"),
    (KeyboardFunction::SwitchPairs, "switch_pairs"),
    (KeyboardFunction::OpenMakerPage, "open_maker_page"),
];

/// A macro that we have stored in a keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnMacro {
    /// Its number in the keyboard.
    pub id: MacroId,
    /// Its place there, see [`MacroSlot::offset`].
    pub offset: usize,
    /// The layer of the key that it was recorded for.
    pub layer: KeyLayer,
    /// That key.
    pub part: PartId,
    /// What was recorded.
    pub played: Macro,
}

/// A change of the macros in a keyboard that was begun and is not known to be finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Journal {
    /// The macros that the keyboard holds after it.
    pub after: Vec<OwnMacro>,
    /// Whether the keyboard held no macro when it began, although we had stored some.
    pub was_cleared: bool,
    /// The layer of the key that is changed.
    pub layer: KeyLayer,
    /// That key.
    pub part: PartId,
    /// What the key did before.
    pub seen: StoredWork,
    /// What it is to do in the end, or `None` for its default.
    pub wanted: Option<KeyWork>,
}

/// What is known of the macros in one keyboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnMacros {
    /// Those that we have stored in it, without the change in [`Self::journal`].
    pub slots: Vec<OwnMacro>,
    /// The change that is not finished.
    pub journal: Option<Journal>,
    /// Whether the user has asked to remove all macros, and that is not known to be finished.
    pub is_removing: bool,
    /// Whether a change broke off that cannot be finished any more, and a part of it can
    /// still lie in the keyboard. Only a removal ends that.
    pub is_unclear: bool,
}

impl OwnMacros {
    /// Returns what a keyboard with this `room` that belongs to this holds before and after
    /// the change that is not finished. Without one both are the same.
    #[must_use]
    pub fn to_slots(&self, room: &MacroSpec) -> (Vec<MacroSlot>, Vec<MacroSlot>) {
        let slots = to_slots(&self.slots, room);
        match &self.journal {
            Some(journal) if journal.was_cleared => (Vec::new(), to_slots(&journal.after, room)),
            Some(journal) => (slots, to_slots(&journal.after, room)),
            None => (slots.clone(), slots),
        }
    }

    /// Tells whether a keyboard with this `room` can hold the macros, before and after the
    /// change.
    fn fits(&self, room: &MacroSpec) -> bool {
        let after = self.journal.as_ref().map(|journal| &journal.after);
        [Some(&self.slots), after]
            .into_iter()
            .flatten()
            .all(|macros| fits(macros, room))
    }

    /// Returns the lines of the file.
    fn to_text(&self) -> String {
        let mut text = String::new();
        let mut add = |line: String| {
            // Writing to a string cannot fail.
            let _ = writeln!(text, "{line}");
        };
        for slot in &self.slots {
            add(format!("macro {}", slot_text(slot)));
        }
        if let Some(journal) = &self.journal {
            for slot in &journal.after {
                add(format!("after {}", slot_text(slot)));
            }
            if journal.was_cleared {
                add("cleared".to_owned());
            }
            let wanted = journal.wanted.map_or(StoredWork::Default, StoredWork::Set);
            add(format!(
                "change {} {} {}",
                key_text(journal.layer, journal.part),
                stored_text(journal.seen),
                stored_text(wanted)
            ));
        }
        if self.is_removing {
            add("removing".to_owned());
        }
        if self.is_unclear {
            add("unclear".to_owned());
        }
        text
    }

    /// Tells whether something was begun and is not known to be finished.
    #[must_use]
    pub const fn is_unfinished(&self) -> bool {
        self.journal.is_some() || self.is_removing || self.is_unclear
    }

    /// Tells whether there is nothing to remember.
    fn is_empty(&self) -> bool {
        self.slots.is_empty() && !self.is_unfinished()
    }
}

/// Our macros in all keyboards, with their files.
#[derive(Debug, Default)]
pub struct KeyboardMacros {
    /// The folder of the files; `None` if they cannot be saved.
    folder: Option<PathBuf>,
    keyboards: BTreeMap<DeviceKey, OwnMacros>,
    /// The keyboards whose file does not hold what `keyboards` does.
    unsaved: BTreeSet<DeviceKey>,
    /// The keyboards whose file was read, or that had none.
    read: BTreeSet<DeviceKey>,
}

impl KeyboardMacros {
    /// Loads the files in `folder`; a missing folder is empty. What earlier saves left
    /// behind is removed, and so is a damaged file, at once. One that cannot be read now is
    /// left for [`Self::read`].
    #[must_use]
    pub fn load(folder: &Path) -> Self {
        let mut macros = Self {
            folder: Some(folder.to_owned()),
            ..Self::default()
        };
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let names = entries.map(|entry| entry.file_name());
        // With the leftovers of a file that was never there.
        let keys: BTreeSet<DeviceKey> = names.filter_map(|name| key_of(name.to_str()?)).collect();
        for key in keys {
            macros.load_file(key, &folder.join(file_name(key)));
        }
        macros.save_again();
        macros
    }

    /// Makes sure that the file of the keyboard `key` was read, which another program can
    /// have held at the start. Returns whether it was: without that nobody knows whether the
    /// macros in the keyboard are ours. One with macros for which the keyboard has no `room`
    /// is damaged.
    pub fn read(&mut self, key: DeviceKey, room: &MacroSpec) -> bool {
        // Without a folder nothing is ever saved, so nothing can be ours.
        if self.folder.is_some() && !self.read_file(key) {
            return false;
        }
        if self.get(key).is_some_and(|macros| !macros.fits(room)) {
            self.set(key, &OwnMacros::default());
        }
        self.save_again();
        true
    }

    /// Returns what is known of the macros in the keyboard `key`.
    #[must_use]
    pub fn get(&self, key: DeviceKey) -> Option<&OwnMacros> {
        self.keyboards.get(&key)
    }

    /// Takes over `macros` for the keyboard `key` once they are in its file.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if they cannot be written. Everything stays as it was then.
    pub fn save(&mut self, key: DeviceKey, macros: OwnMacros) -> io::Result<()> {
        if !self.read_file(key) {
            return Err(io::Error::other("the file cannot be read"));
        }
        let old = self.put(key, macros);
        let result = self.write(key);
        if result.is_err() {
            self.put(key, old);
        }
        result
    }

    /// Takes over `macros` for the keyboard `key`, which are true now. If they cannot be
    /// written, [`Self::save_again`] tries it once more.
    pub fn set(&mut self, key: DeviceKey, macros: &OwnMacros) {
        // What the file held is not true any more, also if nobody could read it.
        let is_first = self.read.insert(key);
        if self.put(key, macros.clone()) != *macros || is_first {
            self.unsaved.insert(key);
        }
        self.save_again();
    }

    /// Writes the files that do not hold what is known.
    pub fn save_again(&mut self) {
        for key in self.unsaved.clone() {
            if let Err(error) = self.write(key) {
                eprintln!("mygearpanel: cannot save the macros of a keyboard: {error}");
            }
        }
    }

    /// Reads the file of the keyboard `key` unless it was read. Returns whether it is now.
    fn read_file(&mut self, key: DeviceKey) -> bool {
        if !self.read.contains(&key)
            && let Some(path) = self.path_of(key)
        {
            self.load_file(key, &path);
        }
        self.read.contains(&key)
    }

    /// Loads the file at `path`, that of the keyboard `key`.
    fn load_file(&mut self, key: DeviceKey, path: &Path) {
        sweep_temp_files(path);
        // The file that comes along is not used: it would keep a copy.
        let loaded = DataFile::read(path);
        if loaded.problem == Some(FileProblem::Unreadable) {
            return;
        }
        self.read.insert(key);
        let macros = match loaded.problem {
            None => parse(&loaded.content).filter(|macros| !macros.is_empty()),
            Some(_) => None,
        };
        match macros {
            Some(macros) => {
                self.keyboards.insert(key, macros);
            }
            // It is removed.
            None if path.exists() => {
                self.unsaved.insert(key);
            }
            None => {}
        }
    }

    /// Puts `macros` in the place of those of `key` and returns the old ones.
    fn put(&mut self, key: DeviceKey, macros: OwnMacros) -> OwnMacros {
        let old = if macros.is_empty() {
            self.keyboards.remove(&key)
        } else {
            self.keyboards.insert(key, macros)
        };
        old.unwrap_or_default()
    }

    fn path_of(&self, key: DeviceKey) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?;
        Some(folder.join(file_name(key)))
    }

    /// Writes the file of the keyboard `key`, or removes it if there is nothing to remember.
    fn write(&mut self, key: DeviceKey) -> io::Result<()> {
        let path = self.path_of(key);
        let path = path.ok_or_else(|| io::Error::other("there is no folder for them"))?;
        match self.keyboards.get(&key) {
            Some(macros) => DataFile::new(path).write(&macros.to_text())?,
            None => match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            },
        }
        self.unsaved.remove(&key);
        Ok(())
    }
}

/// Tells whether a keyboard with this `room` can store all `macros`, each at a place of its
/// own.
fn fits(macros: &[OwnMacro], room: &MacroSpec) -> bool {
    let mut slots = to_slots(macros, room);
    slots.sort_by_key(|slot| slot.offset);
    let mut end = 0;
    let have_places = slots.iter().all(|slot| {
        let is_free = slot.offset >= end && slot.offset.is_multiple_of(room.bytes_per_event);
        let next = slot.offset.checked_add(room.len_of(&slot.contents));
        end = next.unwrap_or(usize::MAX);
        is_free && slot.id.0 < room.count && end <= room.bytes
    });
    have_places && slots.len() == macros.len()
}

/// Returns the name of the file of the keyboard `key`.
fn file_name(key: DeviceKey) -> String {
    format!("{}{ENDING}", key.file_stem(DeviceKind::Keyboard))
}

/// Returns the keyboard whose file, or a leftover of it, is called `name`.
fn key_of(name: &str) -> Option<DeviceKey> {
    let (stem, _) = name.split_once(ENDING)?;
    let ids = stem.rsplitn(3, '-').collect::<Vec<_>>();
    let [product, vendor, _] = ids[..] else {
        return None;
    };
    let key: DeviceKey = format!("{vendor}:{product}").parse().ok()?;
    name.starts_with(&file_name(key)).then_some(key)
}

/// Returns `slots` as a keyboard with this `room` stores them.
#[must_use]
pub fn to_slots(slots: &[OwnMacro], room: &MacroSpec) -> Vec<MacroSlot> {
    let stored = slots.iter().filter_map(|slot| {
        // Neither the planner nor `KeyboardMacros::read` lets one through that cannot be
        // stored.
        let (contents, _) = slot.played.to_stored(room).ok()?;
        Some(MacroSlot {
            id: slot.id,
            offset: slot.offset,
            contents,
        })
    });
    stored.collect()
}

/// Returns what `text` says, or `None` if a line of it is damaged.
fn parse(text: &str) -> Option<OwnMacros> {
    let mut lines = Lines::default();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        match kind {
            "macro" => lines.slots.push(parse_slot(rest)?),
            "after" => lines.after.push(parse_slot(rest)?),
            "change" if lines.change.is_none() => lines.change = Some(parse_change(rest)?),
            "cleared" => lines.was_cleared = true,
            "removing" => lines.is_removing = true,
            "unclear" => lines.is_unclear = true,
            _ => return None,
        }
    }
    lines.into_macros()
}

/// The lines of a file.
#[derive(Default)]
struct Lines {
    slots: Vec<OwnMacro>,
    after: Vec<OwnMacro>,
    was_cleared: bool,
    change: Option<Change>,
    is_removing: bool,
    is_unclear: bool,
}

/// What the line `change` says: the key, what it did and what it is to do.
type Change = (KeyLayer, PartId, StoredWork, Option<KeyWork>);

impl Lines {
    /// Returns what they say together, or `None` if they contradict each other.
    fn into_macros(self) -> Option<OwnMacros> {
        let has_numbers_once = |slots: &[OwnMacro]| {
            let ids: BTreeSet<MacroId> = slots.iter().map(|slot| slot.id).collect();
            ids.len() == slots.len()
        };
        if !has_numbers_once(&self.slots) || !has_numbers_once(&self.after) {
            return None;
        }
        let journal = match self.change {
            Some((layer, part, seen, wanted)) => Some(Journal {
                after: self.after,
                was_cleared: self.was_cleared,
                layer,
                part,
                seen,
                wanted,
            }),
            None if self.after.is_empty() && !self.was_cleared => None,
            None => return None,
        };
        Some(OwnMacros {
            slots: self.slots,
            journal,
            is_removing: self.is_removing,
            is_unclear: self.is_unclear,
        })
    }
}

fn slot_text(slot: &OwnMacro) -> String {
    format!(
        "{} {} {} {}",
        slot.id.0,
        slot.offset,
        key_text(slot.layer, slot.part),
        slot.played
    )
}

fn parse_slot(text: &str) -> Option<OwnMacro> {
    let mut words = text.splitn(5, ' ');
    Some(OwnMacro {
        id: MacroId(words.next()?.parse().ok()?),
        offset: words.next()?.parse().ok()?,
        layer: parse_layer(words.next()?)?,
        part: parse_part(words.next()?)?,
        played: words.next()?.parse().ok()?,
    })
}

fn parse_change(text: &str) -> Option<Change> {
    let words: Vec<&str> = text.split(' ').collect();
    let [layer, part, seen, wanted] = words[..] else {
        return None;
    };
    let wanted = match parse_stored(wanted)? {
        StoredWork::Default => None,
        StoredWork::Set(work) => Some(work),
        _ => return None,
    };
    Some((
        parse_layer(layer)?,
        parse_part(part)?,
        parse_stored(seen)?,
        wanted,
    ))
}

/// Returns a key as `plain 04` or `fn 04`, with its part in hexadecimal.
fn key_text(layer: KeyLayer, part: PartId) -> String {
    let layer = match layer {
        KeyLayer::Plain => "plain",
        KeyLayer::WithFn => "fn",
    };
    format!("{layer} {:02x}", part.0)
}

fn parse_layer(text: &str) -> Option<KeyLayer> {
    match text {
        "plain" => Some(KeyLayer::Plain),
        "fn" => Some(KeyLayer::WithFn),
        _ => None,
    }
}

fn parse_part(text: &str) -> Option<PartId> {
    parse_hex(text).map(PartId)
}

fn parse_hex(text: &str) -> Option<u8> {
    u8::from_str_radix(text, 16).ok()
}

/// Returns `work` as one word: `default`, `reset`, `paired:07`, `other:06010203` or the
/// [text of a work](work_text).
fn stored_text(work: StoredWork) -> String {
    match work {
        StoredWork::Default => "default".to_owned(),
        StoredWork::Reset => "reset".to_owned(),
        StoredWork::Paired(part) => format!("paired:{:02x}", part.0),
        StoredWork::Other(record) => format!("other:{:08x}", u32::from_be_bytes(record)),
        StoredWork::Set(work) => work_text(work),
    }
}

fn parse_stored(text: &str) -> Option<StoredWork> {
    match text.split_once(':') {
        None if text == "default" => Some(StoredWork::Default),
        None if text == "reset" => Some(StoredWork::Reset),
        Some(("paired", part)) => parse_part(part).map(StoredWork::Paired),
        Some(("other", record)) => {
            let record = u32::from_str_radix(record, 16).ok()?;
            Some(StoredWork::Other(record.to_be_bytes()))
        }
        _ => parse_work(text).map(StoredWork::Set),
    }
}

/// Returns `work` as one word: `nothing`, `press:02:68` with the modifiers and the usage in
/// hexadecimal, `media:mute`, `mouse:left`, `keyboard:dimmer` or `macro:3:times:2`.
fn work_text(work: KeyWork) -> String {
    match work {
        KeyWork::Press { modifiers, key } => {
            format!("press:{:02x}:{:02x}", modifiers.as_bits(), key.0)
        }
        KeyWork::Media(key) => format!("media:{}", name_in(&MEDIA_KEYS, &key)),
        KeyWork::Mouse(action) => format!("mouse:{}", name_in(&MOUSE_ACTIONS, &action)),
        KeyWork::Keyboard(function) => format!("keyboard:{}", name_in(&FUNCTIONS, &function)),
        KeyWork::Macro(StoredMacro { id, play }) => match play {
            MacroPlay::Once => format!("macro:{}:once", id.0),
            MacroPlay::Times(count) => format!("macro:{}:times:{}", id.0, count.get()),
            MacroPlay::UntilPressed => format!("macro:{}:until_pressed", id.0),
        },
        KeyWork::Nothing => "nothing".to_owned(),
    }
}

fn parse_work(text: &str) -> Option<KeyWork> {
    let words: Vec<&str> = text.split(':').collect();
    Some(match words[..] {
        ["nothing"] => KeyWork::Nothing,
        ["press", modifiers, key] => KeyWork::Press {
            modifiers: Modifiers::from_bits(parse_hex(modifiers)?)?,
            key: KeyUsage(parse_hex(key)?),
        },
        ["media", name] => KeyWork::Media(named_in(&MEDIA_KEYS, name)?),
        ["mouse", name] => KeyWork::Mouse(named_in(&MOUSE_ACTIONS, name)?),
        ["keyboard", name] => KeyWork::Keyboard(named_in(&FUNCTIONS, name)?),
        ["macro", id, ref play @ ..] => KeyWork::Macro(StoredMacro {
            id: MacroId(id.parse().ok()?),
            play: match *play {
                ["once"] => MacroPlay::Once,
                ["times", count] => MacroPlay::Times(PlayCount::new(count.parse().ok()?)?),
                ["until_pressed"] => MacroPlay::UntilPressed,
                _ => return None,
            },
        }),
        _ => return None,
    })
}

/// Returns the name of `value` in `names`, which has one for each.
pub(crate) fn name_in<T: PartialEq>(names: &[(T, &'static str)], value: &T) -> &'static str {
    let mut names = names.iter();
    names
        .find(|(named, _)| named == value)
        .map_or("unknown", |(_, name)| name)
}

pub(crate) fn named_in<T: Copy>(names: &[(T, &'static str)], name: &str) -> Option<T> {
    let mut names = names.iter();
    names.find(|(_, known)| *known == name).map(|&(it, _)| it)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    use mygearpanel_core::MacroMode;

    use super::*;

    const KEY: DeviceKey = DeviceKey::new(0x0C45, 0x80CC);
    const ROOM: MacroSpec = MacroSpec {
        bytes: 512,
        count: 100,
        bytes_per_macro: 4,
        bytes_per_event: 4,
        modes: &[
            MacroMode::Once,
            MacroMode::Times,
            MacroMode::UntilPressed,
            MacroMode::Held,
        ],
        longest_pause: Duration::from_secs(60),
        pause_between_plays: Duration::from_millis(12),
        stops_when_read: true,
    };
    const OTHER: DeviceKey = DeviceKey::new(0x0C45, 0x0001);

    /// A folder that is deleted at the end of a test.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let name = format!("mygearpanel-macros-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("keyboard-0c45-80cc.dat")
        }

        /// Returns the names of all files in it, in order.
        fn names(&self) -> Vec<String> {
            let entries = fs::read_dir(&self.0).unwrap();
            let names = entries.map(|entry| entry.unwrap().file_name());
            let mut names: Vec<_> = names.map(|it| it.into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn own(id: u8, layer: KeyLayer, text: &str) -> OwnMacro {
        OwnMacro {
            id: MacroId(id),
            offset: usize::from(id) * 12,
            layer,
            part: PartId(0x48),
            played: text.parse().unwrap(),
        }
    }

    fn some_macros() -> OwnMacros {
        OwnMacros {
            slots: vec![
                own(0, KeyLayer::Plain, "once quick 7c+0 7c-85"),
                own(1, KeyLayer::WithFn, "held_down recorded 7d+0 7d-85"),
            ],
            journal: None,
            is_removing: false,
            is_unclear: false,
        }
    }

    fn with_journal() -> OwnMacros {
        OwnMacros {
            journal: Some(Journal {
                after: vec![own(2, KeyLayer::Plain, "times:3 fixed:25 7e+0 7e-85")],
                was_cleared: true,
                layer: KeyLayer::Plain,
                part: PartId(0x48),
                seen: StoredWork::Default,
                wanted: Some(KeyWork::Macro(StoredMacro {
                    id: MacroId(2),
                    play: MacroPlay::Times(PlayCount::new(3).unwrap()),
                })),
            }),
            ..some_macros()
        }
    }

    #[test]
    fn macros_and_a_begun_change_are_read_back_from_the_file() {
        let dir = TempDir::new("round");
        for macros in [
            some_macros(),
            with_journal(),
            OwnMacros {
                is_removing: true,
                ..OwnMacros::default()
            },
            OwnMacros {
                is_unclear: true,
                ..some_macros()
            },
        ] {
            let mut file = KeyboardMacros::load(&dir.0);
            file.save(KEY, macros.clone()).unwrap();
            file.save(OTHER, some_macros()).unwrap();

            let read = KeyboardMacros::load(&dir.0);

            assert_eq!(read.get(KEY), Some(&macros));
            assert_eq!(read.get(OTHER), Some(&some_macros()));
            assert_eq!(
                dir.names(),
                ["keyboard-0c45-0001.dat", "keyboard-0c45-80cc.dat"]
            );
        }

        let mut file = KeyboardMacros::load(&dir.0);
        file.set(KEY, &OwnMacros::default());
        file.set(OTHER, &OwnMacros::default());

        assert_eq!(dir.names(), [""; 0]);
    }

    #[test]
    fn every_work_of_a_key_is_read_back_from_its_text() {
        let press = KeyWork::Press {
            modifiers: Modifiers::CTRL.toggled(Modifiers::WIN),
            key: KeyUsage(0x68),
        };
        let plays = [
            MacroPlay::Once,
            MacroPlay::Times(PlayCount::MAX),
            MacroPlay::UntilPressed,
        ];
        let macros = plays.map(|play| {
            KeyWork::Macro(StoredMacro {
                id: MacroId(99),
                play,
            })
        });
        let works: Vec<KeyWork> = [press, KeyWork::Nothing]
            .into_iter()
            .chain(macros)
            .chain(MediaKey::ALL.map(KeyWork::Media))
            .chain(MouseAction::ALL.map(KeyWork::Mouse))
            .chain(FUNCTIONS.map(|(function, _)| KeyWork::Keyboard(function)))
            .collect();
        let others = [
            StoredWork::Default,
            StoredWork::Reset,
            StoredWork::Paired(PartId(0xE0)),
            StoredWork::Other([0x06, 0x01, 0x07, 0x00]),
        ];

        let mut texts = BTreeSet::new();
        for work in works.into_iter().map(StoredWork::Set).chain(others) {
            let text = stored_text(work);
            assert!(parse_stored(&text) == Some(work), "{text}");
            assert!(!text.contains([' ', '\n']) && !text.contains("unknown"));
            assert!(texts.insert(text));
        }
        assert_eq!(parse_stored("press:10:68"), None);
        assert_eq!(parse_stored("macro:1:times:1"), None);
        // Only MyGearPanel itself can do it.
        assert_eq!(parse_stored("keyboard:next_profile"), None);
        assert_eq!(parse_stored(""), None);
    }

    #[test]
    fn damaged_file_is_removed_at_once_and_affects_only_its_keyboard() {
        let good = "macro 0 0 plain 48 once quick 7c+0 7c-85\n";
        for damage in [
            "macro 1 12 plain 48 once quick 7c+0 7c-",
            // It has the same number.
            good,
            "after 1 12 plain 48 once quick 7c+0 7c-85",
            "change plain 48 default",
            "change plain 48 default reset",
            "newer",
            "\0\0\0",
        ] {
            let dir = TempDir::new("damaged");
            fs::write(dir.file(), format!("{good}{damage}\n")).unwrap();
            fs::write(dir.0.join("keyboard-0c45-0001.dat"), good).unwrap();

            let read = KeyboardMacros::load(&dir.0);

            assert_eq!(read.get(KEY), None, "{damage:?}");
            assert!(read.get(OTHER).is_some());
            assert_eq!(dir.names(), ["keyboard-0c45-0001.dat"], "{damage:?}");
        }
    }

    #[test]
    fn leftover_of_an_unfinished_save_is_removed_at_the_start() {
        let dir = TempDir::new("sweep");
        let left = dir.0.join("keyboard-0c45-80cc.dat.1.0.tmp");
        fs::write(dir.0.join("keyboard-0c45-80cc-2.dat"), "not ours").unwrap();
        fs::write(&left, "macro 0 0 plain 48 once").unwrap();

        let _ = KeyboardMacros::load(&dir.0);

        assert_eq!(dir.names(), ["keyboard-0c45-80cc-2.dat"]);
    }

    #[test]
    fn file_that_cannot_be_read_is_left_alone_and_nothing_is_saved_for_its_keyboard() {
        let dir = TempDir::new("unreadable");
        // A folder cannot be read like a file.
        fs::create_dir_all(dir.file()).unwrap();

        let mut file = KeyboardMacros::load(&dir.0);

        assert!(file.save(KEY, some_macros()).is_err());
        assert_eq!(file.get(KEY), None);
        file.save(OTHER, some_macros()).unwrap();
        assert!(dir.file().is_dir());
        assert!(!file.read(KEY, &ROOM));

        // The other program is done with it.
        fs::remove_dir(dir.file()).unwrap();
        fs::write(dir.file(), some_macros().to_text()).unwrap();
        assert!(file.read(KEY, &ROOM));
        assert_eq!(file.get(KEY), Some(&some_macros()));
    }

    #[test]
    fn macros_that_cannot_lie_in_the_keyboard_are_damaged() {
        let slot =
            |id: u8, offset: usize| format!("macro {id} {offset} plain 48 once quick 7c+0 7c-85\n");
        // The last place of all, for a macro of 12 bytes.
        let good = slot(0, 0) + &slot(99, 500);
        let journal = "change plain 48 default nothing\n";
        for (text, is_good) in [
            (good.clone(), true),
            (slot(0, 0) + &slot(1, 504), false),
            (slot(0, usize::MAX - 3), false),
            (slot(100, 0), false),
            (slot(0, 2), false),
            (slot(0, 0) + &slot(1, 8), false),
            // The keyboard cannot store such a macro.
            (
                slot(0, 0) + &slot(1, 12).replace("once", "while_held"),
                false,
            ),
            (slot(0, 0) + "macro 1 12 plain 48 once quick\n", false),
            (
                good + &slot(1, 504).replace("macro", "after") + journal,
                false,
            ),
        ] {
            let dir = TempDir::new("places");
            fs::write(dir.file(), &text).unwrap();
            let mut file = KeyboardMacros::load(&dir.0);

            assert!(file.read(KEY, &ROOM));

            assert_eq!(file.get(KEY).is_some(), is_good, "{text}");
            assert_eq!(dir.file().exists(), is_good, "{text}");
        }
    }

    #[test]
    fn folder_is_made_with_the_first_macro() {
        let dir = TempDir::new("folder");
        let folder = dir.0.join("macros");
        let mut file = KeyboardMacros::load(&folder);
        file.set(KEY, &OwnMacros::default());
        assert!(!folder.exists());

        file.save(KEY, some_macros()).unwrap();

        assert!(folder.join("keyboard-0c45-80cc.dat").is_file());
    }

    #[test]
    fn macros_that_cannot_be_written_are_refused_or_written_later() {
        let dir = TempDir::new("unwritable");
        let mut file = KeyboardMacros::load(&dir.0);
        file.save(KEY, some_macros()).unwrap();
        // Nothing can be renamed over a folder.
        fs::remove_file(dir.file()).unwrap();
        fs::create_dir_all(dir.file().join("in the way")).unwrap();

        assert!(file.save(KEY, with_journal()).is_err());
        assert_eq!(file.get(KEY), Some(&some_macros()));
        file.set(KEY, &OwnMacros::default());
        assert_eq!(file.get(KEY), None);

        fs::remove_dir_all(dir.file()).unwrap();
        fs::write(dir.file(), "old").unwrap();
        file.save_again();
        assert!(!dir.file().exists());
        // Without a folder nothing is taken over either.
        assert!(KeyboardMacros::default().save(KEY, some_macros()).is_err());
    }
}
