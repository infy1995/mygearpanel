//! A keyboard in memory, the devices beside it, the folder of the app and a run of the app.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mygearpanel_app::app::Msg;
use mygearpanel_app::devices::{
    Command, DeviceView, Environment, MacroFailureReason, MacroSave, MacroTask, MacrosView,
    VendorApp, WaitOutcome, Worker,
};
use mygearpanel_app::keyboard_macros::KeyboardMacros;
use mygearpanel_app::macros::{Macro, PlayMode};
use mygearpanel_app::settings_store::{DeviceKey, SettingsStore};
use mygearpanel_core::{
    Backup, BackupContents, Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo,
    DeviceKind, Error, KeyChange, KeyLayer, KeyPair, KeyPairs, KeyTable, KeyTableChanges, KeyWork,
    MacroId, MacroPlay, MacroSlot, MacroState, MacroWriteError, MediaKey, PartId, PollingRate,
    Result, Setting, SettingKind, StoredKeys, StoredMacro, StoredMacros, StoredWork, TableOutcome,
    Transport, WaitHandle, backup_text,
};
use mygearpanel_sonix::{Link, ONIONITE_MACROS, SonixKeyboard};

pub(crate) const KEY: DeviceKey = DeviceKey::new(0x0C45, 0x80CC);
pub(crate) const MOUSE: DeviceKey = DeviceKey::new(0x046D, 0x40A9);

pub(crate) const READ_INFO: u8 = 0x10;
pub(crate) const READ_KEYS: u8 = 0x12;
pub(crate) const READ_MACROS: u8 = 0x15;
pub(crate) const READ_FN_KEYS: u8 = 0x16;
/// What a command that writes a block has more than the one that reads it.
pub(crate) const TO_WRITE: u8 = 0x10;
/// The command that stands for a change of the other device.
pub(crate) const OTHER_DEVICE: u8 = 0xFF;

pub(crate) const PLAIN: KeyLayer = KeyLayer::Plain;
pub(crate) const WITH_FN: KeyLayer = KeyLayer::WithFn;

pub(crate) const G: PartId = PartId(0x0A);
pub(crate) const H: PartId = PartId(0x0B);
pub(crate) const J: PartId = PartId(0x0D);
/// The position of G in the tables.
pub(crate) const G_POSITION: usize = 53;
/// That of H.
pub(crate) const H_POSITION: usize = 54;

pub(crate) const MUTE: Option<KeyWork> = Some(KeyWork::Media(MediaKey::Mute));

/// Macros of F13, F14 and F15, whose pauses are in no other text.
pub(crate) const ONE: &str = "once recorded 7c+0 7c-1771";
pub(crate) const TWO: &str = "until_pressed recorded 7d+0 7d-1772 7d+1773 7d-1774";
pub(crate) const THREE: &str = "held_down fixed:1775 7e+0 7e-0";
/// Twelve taps of F13, so 96 bytes.
macro_rules! taps {
    () => {
        concat!(
            " 7c+20 7c-20 7c+20 7c-20 7c+20 7c-20 7c+20 7c-20",
            " 7c+20 7c-20 7c+20 7c-20 7c+20 7c-20 7c+20 7c-20",
            " 7c+20 7c-20 7c+20 7c-20 7c+20 7c-20 7c+20 7c-20",
        )
    };
}

/// The keyboard has 512 bytes for macros, and this one takes 196 of them.
pub(crate) const LONG: &str = concat!("once recorded", taps!(), taps!());
/// It takes 292 bytes.
pub(crate) const LONGER: &str = concat!("once recorded", taps!(), taps!(), taps!());
/// What must not be in a log.
pub(crate) const TYPED: [&str; 7] = [
    "+177",
    "-177",
    "1.771s",
    "1.772s",
    "7c+",
    "7d+",
    "KeyUsage(",
];

/// The blocks of a keyboard, by the command that reads them.
pub(crate) type Blocks = BTreeMap<u8, Vec<u8>>;

/// The keys that play a macro.
pub(crate) type Players = &'static [(KeyLayer, PartId, &'static str)];

/// Something that somebody else does to the blocks.
pub(crate) type Meddling = fn(&mut Blocks);

/// The keyboard and what happens to it.
#[derive(Clone, Default)]
pub(crate) struct Board {
    pub(crate) blocks: Blocks,
    /// What it still holds after it was switched off, if that is not simply `blocks`: a block
    /// is kept only when its packet with the last-packet mark came.
    pub(crate) kept: Option<Blocks>,
    /// The command and the offset of every request.
    pub(crate) requests: Vec<(u8, usize)>,
    /// The number of the request at which everything breaks off.
    pub(crate) breaks_at: Option<usize>,
    /// Whether it did.
    pub(crate) is_gone: bool,
    /// The file of the app, and what it held at that moment.
    pub(crate) file: PathBuf,
    pub(crate) file_then: Option<String>,
    pub(crate) answer: Option<Vec<u8>>,
    /// The macros that keys named without having them at the start.
    pub(crate) missing: BTreeSet<u8>,
}

impl Board {
    /// Returns a keyboard without macros whose keys do what they do from the factory.
    pub(crate) fn new(keeps_only_whole_blocks: bool) -> Self {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info: the
        // product ID
        let mut info = vec![0; 56];
        info[6..8].copy_from_slice(&[0xCC, 0x80]);
        let blocks: Blocks = [
            (READ_INFO, info),
            (READ_KEYS, vec![0; 512]),
            (READ_FN_KEYS, vec![0; 512]),
            (READ_MACROS, vec![0; 912]),
        ]
        .into();
        Self {
            kept: keeps_only_whole_blocks.then(|| blocks.clone()),
            blocks,
            ..Self::default()
        }
    }

    /// Lets somebody else change the keyboard, which keeps it.
    pub(crate) fn meddle(&mut self, change: Meddling) {
        change(&mut self.blocks);
        if let Some(kept) = &mut self.kept {
            change(kept);
        }
        self.missing = self.missing_macros();
    }

    /// Switches it off and on, so that it is there again.
    pub(crate) fn restart(&mut self) {
        self.come_back(true);
    }

    /// Makes it answer again, after it was switched off or only out of reach.
    pub(crate) fn come_back(&mut self, was_off: bool) {
        if was_off && let Some(kept) = &self.kept {
            self.blocks.clone_from(kept);
        }
        self.breaks_at = None;
        self.is_gone = false;
    }

    /// Returns the numbers that a key names without an entry in the index, now or after the
    /// keyboard was switched off.
    pub(crate) fn missing_macros(&self) -> BTreeSet<u8> {
        let kept = self.kept.iter().flat_map(missing_in);
        missing_in(&self.blocks).into_iter().chain(kept).collect()
    }

    fn take(&mut self, request: &[u8]) -> Result<()> {
        let (command, len) = (request[2], usize::from(request[3]));
        let offset = usize::from(u16::from_le_bytes([request[4], request[5]]));
        if !self.is_gone && self.breaks_at == Some(self.requests.len()) {
            self.is_gone = true;
            self.file_then = fs::read_to_string(&self.file).ok();
        }
        if self.is_gone {
            return Err(Error::Disconnected);
        }
        self.requests.push((command, offset));
        let is_write = command >= 0x20;
        let read_by = if is_write {
            command - TO_WRITE
        } else {
            command
        };
        let block = self.blocks.entry(read_by).or_default();
        let mut answer = request.to_vec();
        answer[1] = 0x55;
        if is_write {
            block[offset..offset + len].copy_from_slice(&request[9..9 + len]);
            if request[7] == 1
                && let Some(kept) = &mut self.kept
            {
                kept.insert(read_by, block.clone());
            }
            let missing = self.missing_macros();
            assert!(missing.is_subset(&self.missing), "new: {missing:?}");
        } else {
            answer[9..9 + len].copy_from_slice(&block[offset..offset + len]);
        }
        self.answer = Some(answer);
        Ok(())
    }

    /// Returns how many records of macros both tables have, also where no key is.
    pub(crate) fn macro_records(&self) -> usize {
        let tables = [READ_KEYS, READ_FN_KEYS].map(|command| &self.blocks[&command]);
        let records = tables.into_iter().flat_map(|table| table.chunks(4));
        records.filter(|record| record[0] == 0x06).count()
    }
}

/// The transport to a [`Board`], which the test holds too.
#[derive(Clone, Default)]
pub(crate) struct Keyboard(pub(crate) Arc<Mutex<Board>>);

impl Keyboard {
    pub(crate) fn over(board: Board) -> Self {
        Self(Arc::new(Mutex::new(board)))
    }

    pub(crate) fn board(&self) -> MutexGuard<'_, Board> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn driver(&self) -> SonixKeyboard<Self> {
        SonixKeyboard::connect(self.clone(), Link::Cable, None).unwrap()
    }

    /// Returns what a key does.
    pub(crate) fn work(&self, layer: KeyLayer, part: PartId) -> StoredWork {
        self.driver().stored_keys(layer).unwrap().works[&part]
    }

    pub(crate) fn take_requests(&self) -> Vec<(u8, usize)> {
        mem::take(&mut self.board().requests)
    }
}

impl Transport for Keyboard {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.board().take(report)
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let answer = self.board().answer.take().ok_or(Error::Timeout)?;
        buf[..answer.len()].copy_from_slice(&answer);
        Ok(answer.len())
    }
}

/// Returns the numbers that a key names in `blocks` without an entry in the index.
pub(crate) fn missing_in(blocks: &Blocks) -> BTreeSet<u8> {
    let index = &blocks[&READ_MACROS][..400];
    let tables = [READ_KEYS, READ_FN_KEYS].map(|command| &blocks[&command]);
    let records = tables.into_iter().flat_map(|table| table.chunks(4));
    let named = records.filter(|record| record[0] == 0x06);
    let named = named.map(|record| record[1]);
    named
        .filter(|&number| {
            let entry = index.chunks(4).nth(number.into());
            entry.is_none_or(|entry| entry == [0; 4])
        })
        .collect()
}

/// The real driver, which already offers macros. It has no settings, so that the worker
/// asks for nothing else.
pub(crate) struct MacroKeyboard(SonixKeyboard<Keyboard>);

impl Device for MacroKeyboard {
    fn info(&self) -> &DeviceInfo {
        self.0.info()
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &[]
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        Err(Error::UnsupportedSetting(setting.kind()))
    }

    fn connection(&self) -> Connection {
        self.0.connection()
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            battery: false,
            lighting: None,
            ..self.0.capabilities()?
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        Err(Error::UnsupportedSetting(kind))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(None)
    }

    fn poll_event(&mut self, _timeout: Duration) -> Result<Option<DeviceEvent>> {
        Ok(None)
    }

    fn key_pairs(&mut self) -> Result<KeyPairs> {
        self.0.key_pairs()
    }

    fn set_key_pair(&mut self, pair: &KeyPair) -> Result<TableOutcome> {
        self.0.set_key_pair(pair)
    }

    fn stored_keys(&mut self, layer: KeyLayer) -> Result<StoredKeys> {
        self.0.stored_keys(layer)
    }

    fn change_key(&mut self, change: &KeyChange) -> Result<TableOutcome> {
        self.0.change_key(change)
    }

    fn check_macros(&mut self, before: &[MacroSlot], after: &[MacroSlot]) -> Result<StoredMacros> {
        self.0.check_macros(before, after)
    }

    fn set_macros(
        &mut self,
        before: &[MacroSlot],
        after: &[MacroSlot],
    ) -> std::result::Result<TableOutcome, MacroWriteError> {
        self.0.set_macros(before, after)
    }

    fn remove_macros(&mut self) -> Result<()> {
        self.0.remove_macros()
    }

    fn can_restore(&self) -> bool {
        self.0.can_restore()
    }

    fn decode_backup(&self, backup: &Backup) -> Result<BackupContents> {
        // Only what this keyboard gives.
        Ok(BackupContents {
            keys: self.0.decode_backup(backup)?.keys,
            ..BackupContents::default()
        })
    }

    fn compare_keys(&mut self, layer: KeyLayer, table: &KeyTable) -> Result<KeyTableChanges> {
        self.0.compare_keys(layer, table)
    }

    fn restore_keys(&mut self, layer: KeyLayer, table: &KeyTable) -> Result<()> {
        self.0.restore_keys(layer, table)
    }
}

/// A mouse that notes in the requests of the keyboard when it is asked for something.
pub(crate) struct Mouse(DeviceInfo, Keyboard);

impl Device for Mouse {
    fn info(&self) -> &DeviceInfo {
        &self.0
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &[SettingKind::PollingRate]
    }

    fn apply(&mut self, _setting: Setting) -> Result<()> {
        self.1.board().requests.push((OTHER_DEVICE, 0));
        Ok(())
    }

    fn connection(&self) -> Connection {
        Connection::Wired
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: vec![PollingRate::Hz500, PollingRate::Hz1000],
            battery: false,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: Vec::new(),
        })
    }

    fn read(&mut self, _kind: SettingKind) -> Result<Option<Setting>> {
        Ok(Some(Setting::PollingRate(PollingRate::Hz1000)))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(None)
    }

    fn poll_event(&mut self, _timeout: Duration) -> Result<Option<DeviceEvent>> {
        Ok(None)
    }
}

/// Finds the devices once, then nothing; no vendor application runs.
pub(crate) struct Desk(Vec<Box<dyn Device + Send>>);

impl Environment for Desk {
    fn discover(
        &mut self,
        _skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        _note: &mut dyn FnMut(String),
        _unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        mem::take(&mut self.0)
    }

    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
        Vec::new()
    }

    // Everything answers at once; nothing to wait for.
    fn wait(&mut self, _handles: &[WaitHandle], _timeout: Option<Duration>) -> WaitOutcome {
        WaitOutcome::Timeout
    }
}

/// A folder that is deleted at the end of a test.
pub(crate) struct TempDir(pub(crate) PathBuf);

impl TempDir {
    pub(crate) fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("mygearpanel-stored-macros-{number}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(crate) fn file(&self) -> PathBuf {
        self.macros().join("keyboard-0c45-80cc.dat")
    }

    pub(crate) fn macros(&self) -> PathBuf {
        self.0.join("macros")
    }

    /// Lets the file hold `text`, or takes it away if that is nothing.
    pub(crate) fn set_text(&self, text: &str) {
        if text.is_empty() {
            let _ = fs::remove_file(self.file());
        } else {
            fs::create_dir_all(self.macros()).unwrap();
            fs::write(self.file(), text).unwrap();
        }
    }

    /// Saves what the keys of `keyboard` do as its backup. The rest of it is empty.
    pub(crate) fn save_backup(&self, keyboard: &Keyboard) {
        let blocks = {
            let board = keyboard.board();
            [
                ("settings", vec![0; 56]),
                ("lighting", vec![0; 16]),
                ("keys", board.blocks[&READ_KEYS].clone()),
                ("fn-keys", board.blocks[&READ_FN_KEYS].clone()),
                ("key-colors", vec![0; 512]),
            ]
        };
        let text = backup_text(keyboard.driver().info(), &blocks);
        fs::write(self.0.join("keyboard-0c45-80cc.bak"), text).unwrap();
    }

    pub(crate) fn log(&self) -> PathBuf {
        self.0.join("test.log")
    }

    pub(crate) fn text(&self) -> String {
        fs::read_to_string(self.file()).unwrap_or_default()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One run of the app: the worker with a keyboard and a mouse.
pub(crate) struct Run {
    pub(crate) worker: Worker<Desk, Box<dyn FnMut(Msg) -> bool>>,
    pub(crate) commands: Sender<Command>,
    pub(crate) receiver: Receiver<Command>,
    messages: Receiver<Msg>,
    view: Option<DeviceView>,
    /// The other messages about the keyboard.
    pub(crate) answers: Vec<Msg>,
    pub(crate) now: Instant,
}

impl Run {
    /// Starts the app, which shows the keys without Fn.
    pub(crate) fn start(dir: &TempDir, keyboard: &Keyboard) -> Self {
        let (sink, messages) = mpsc::channel();
        let send: Box<dyn FnMut(Msg) -> bool> = Box::new(move |msg| sink.send(msg).is_ok());
        let info = DeviceInfo {
            vendor_id: 0x046D,
            product_id: 0x40A9,
            name: "Mouse".to_owned(),
            kind: DeviceKind::Mouse,
        };
        let desk = Desk(vec![
            Box::new(MacroKeyboard(keyboard.driver())),
            Box::new(Mouse(info, keyboard.clone())),
        ]);
        let mut worker = Worker::new(desk, send, SettingsStore::default(), None);
        worker.log_to(&dir.log(), 1 << 20).unwrap();
        worker.load_keyboard_macros(&dir.macros());
        worker.set_backup_folder(dir.0.clone());
        let now = Instant::now();
        worker.start(now);
        let (commands, receiver) = mpsc::channel();
        let mut run = Self {
            worker,
            commands,
            receiver,
            messages,
            view: None,
            answers: Vec::new(),
            now,
        };
        run.send(Command::SetStoredKeysInView(Some((KEY, PLAIN))));
        run
    }

    /// Makes one turn with `command`.
    pub(crate) fn send(&mut self, command: Command) {
        self.commands.send(command).unwrap();
        self.turn();
    }

    pub(crate) fn turn(&mut self) {
        self.now += Duration::from_millis(1);
        let _ = self.worker.turn(&self.receiver, self.now);
        for msg in self.messages.try_iter() {
            match msg {
                Msg::DevicesChanged(views) => {
                    self.view = views.into_iter().find(|view| view.key == KEY);
                }
                msg => self.answers.push(msg),
            }
        }
    }

    /// Makes `task` and waits until it is over.
    pub(crate) fn change(&mut self, task: MacroTask) {
        self.send(macros(task));
        self.settle();
    }

    pub(crate) fn settle(&mut self) {
        for _ in 0..30 {
            if !self.macros().is_changing {
                return;
            }
            self.turn();
        }
        panic!("the change of the macros does not end");
    }

    /// Returns the keyboard as the page sees it.
    pub(crate) fn view(&self) -> &DeviceView {
        self.view.as_ref().unwrap()
    }

    pub(crate) fn macros(&self) -> &MacrosView {
        self.view().macros.as_ref().unwrap()
    }

    pub(crate) fn failure(&self) -> Option<MacroFailureReason> {
        self.macros().failure.map(|failure| failure.reason)
    }
}

pub(crate) const fn macros(task: MacroTask) -> Command {
    Command::ChangeMacros { device: KEY, task }
}

pub(crate) const fn change_key(change: KeyChange) -> Command {
    Command::ChangeStoredKey {
        device: KEY,
        change,
    }
}

/// Returns the task that gives a key, as it is now, the macro `text`.
pub(crate) fn save(keyboard: &Keyboard, layer: KeyLayer, part: PartId, text: &str) -> MacroTask {
    MacroTask::Save(MacroSave {
        layer,
        part,
        seen: keyboard.work(layer, part),
        played: text.parse().unwrap(),
    })
}

/// Returns the command that gives a key, as it is now, other work.
pub(crate) fn replace(keyboard: &Keyboard, part: PartId, wanted: Option<KeyWork>) -> Command {
    change_key(KeyChange {
        layer: PLAIN,
        part,
        seen: keyboard.work(PLAIN, part),
        wanted,
    })
}

/// Returns the work of a key that plays the macro `id` as `text` says.
pub(crate) fn plays(id: MacroId, text: &str) -> StoredWork {
    let played: Macro = text.parse().unwrap();
    let play = match played.mode {
        PlayMode::Once => MacroPlay::Once,
        PlayMode::Times(count) => MacroPlay::Times(count),
        _ => MacroPlay::UntilPressed,
    };
    StoredWork::Set(KeyWork::Macro(StoredMacro { id, play }))
}

/// Puts a macro of another program at the number 7, which H plays.
pub(crate) fn put_foreign(blocks: &mut Blocks) {
    let block = blocks.get_mut(&READ_MACROS).unwrap();
    block.fill(0);
    block[28..30].copy_from_slice(&[0x90, 0x01]);
    block[400..412].copy_from_slice(&[4, 0, 0, 0, 99, 0, 0x6E, 0xB0, 99, 0, 0x6E, 0x30]);
    for command in [READ_KEYS, READ_FN_KEYS] {
        let table = blocks.get_mut(&command).unwrap();
        table.fill(0);
        let record = if command == READ_KEYS {
            [6, 7, 0, 0]
        } else {
            [0; 4]
        };
        table[H_POSITION * 4..][..4].copy_from_slice(&record);
    }
}

/// Clears the macros, but not what the keys do.
pub(crate) fn clear_macros(blocks: &mut Blocks) {
    blocks.get_mut(&READ_MACROS).unwrap().fill(0);
}

/// Resets the keys, but not the macros.
pub(crate) fn reset_keys(blocks: &mut Blocks) {
    for command in [READ_KEYS, READ_FN_KEYS] {
        blocks.get_mut(&command).unwrap().fill(0);
    }
}

/// Lets G do something else, as another program would.
pub(crate) fn change_g(blocks: &mut Blocks) {
    let table = blocks.get_mut(&READ_KEYS).unwrap();
    table[G_POSITION * 4..][..4].copy_from_slice(&[0x01, 0x01, 0x01, 0]);
}

/// Checks that the keyboard, the file and the page agree that exactly these keys play a
/// macro, and that nothing else is left anywhere.
pub(crate) fn check_holds(
    dir: &TempDir,
    keyboard: &Keyboard,
    expected: &[(KeyLayer, PartId, &str)],
) {
    let own = KeyboardMacros::load(&dir.macros());
    let own = own.get(KEY).cloned().unwrap_or_default();
    assert_eq!(own.journal, None);
    assert!(!own.is_removing);
    assert_eq!(own.slots.len(), expected.len());
    for (layer, part, text) in expected {
        let mut slots = own.slots.iter();
        let slot = slots.find(|slot| (slot.layer, slot.part) == (*layer, *part));
        let slot = slot.unwrap();
        assert_eq!(slot.played.to_string(), *text);
        assert_eq!(keyboard.work(*layer, *part), plays(slot.id, text));
    }
    let (slots, _) = own.to_slots(&ONIONITE_MACROS);
    // It compares the whole block, also what nothing names.
    let stored = keyboard.driver().check_macros(&slots, &slots).unwrap();
    let state = if expected.is_empty() {
        MacroState::Empty
    } else {
        MacroState::After
    };
    assert_eq!(stored.state, state);
    let board = keyboard.board();
    if expected.is_empty() {
        assert!(board.blocks[&READ_MACROS].iter().all(|&byte| byte == 0));
    }
    let missing = board.missing_macros().len();
    assert_eq!(board.macro_records(), expected.len() + missing);
    if let Some(blocks) = &board.kept {
        assert!(*blocks == board.blocks, "a write lacks its end");
    }
}

/// Returns the numbers of the `requests` at which a change is broken off: the first one of
/// each call, and every packet of a write. Whether a block was read to its end changes nothing.
pub(crate) fn places_to_break(requests: &[(u8, usize)]) -> Vec<usize> {
    let places = (0..requests.len()).filter(|&place| {
        let command = requests[place].0;
        command >= 0x20 || place == 0 || requests[place - 1].0 != command
    });
    places.collect()
}
