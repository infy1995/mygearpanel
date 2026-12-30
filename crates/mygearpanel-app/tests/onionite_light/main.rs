//! The light, the key colors, the pairs of keys and the keys of the ALU104 Onionite from
//! the page to the bytes: the app, the device worker and the real driver over a keyboard in
//! memory.
//!
//! The bytes that the keyboard gives come from
//! docs/protocols/captures/sonix-alu104-onionite.md, and how it answers a write
//! from docs/protocols/sonix.md, "Settings", "Keys", "Lighting" and "Key colors".

#[cfg(test)]
mod restore;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mygearpanel_app::app::{self, Effect, Model, Msg, Page};
use mygearpanel_app::data_file::DataFile;
use mygearpanel_app::devices::{
    Command, DeviceView, Environment, PairChange, Shown, VendorApp, WaitOutcome, Worker,
};
use mygearpanel_app::preferences::Preferences;
use mygearpanel_app::sample::{SampleState, devices_in};
use mygearpanel_app::settings_store::{DeviceKey, SettingsStore};
use mygearpanel_core::{
    Connection, DebounceLevel, Device, Error, KeyChange, KeyColors, KeyLayer, KeyPair, KeyWork,
    MediaKey, PairRule, PartId, Result, RgbColor, Setting, SettingKind, StoredLight, StoredWork,
    Transport, WaitHandle, is_whole_backup,
};
use mygearpanel_i18n::Language;
use mygearpanel_sonix::{Link, ONIONITE_LIGHT, SonixKeyboard};
use mygearpanel_ui::shell::SessionState;

const KEY: DeviceKey = DeviceKey::new(0x0C45, 0x80CC);

const READ_INFO: u8 = 0x10;
const READ_SETTINGS: u8 = 0x11;
const READ_KEYS: u8 = 0x12;
const READ_LIGHTING: u8 = 0x13;
const READ_KEY_COLORS: u8 = 0x14;
const READ_MACROS: u8 = 0x15;
const READ_FN_KEYS: u8 = 0x16;
const WRITE_SETTINGS: u8 = 0x21;
const WRITE_KEYS: u8 = 0x22;
const WRITE_LIGHTING: u8 = 0x23;
const WRITE_KEY_COLORS: u8 = 0x24;
const WRITE_FN_KEYS: u8 = 0x26;
/// The commands that read the keys, the keys with Fn and the key colors.
const READ_TABLES: [u8; 3] = [READ_KEYS, READ_FN_KEYS, READ_KEY_COLORS];
/// No commands.
const NOTHING: [u8; 0] = [];

// capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info,
// receiver
const INFO: [u8; 24] = [
    0x40, 0x00, 0x00, 0x0C, 0x45, 0x0C, 0xCC, 0x80, 0x25, 0x01, 0xFF, 0xFF, 0x07, 0x00, 0x1B, 0x00,
    0x02, 0x23, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
// capture: docs/protocols/captures/sonix-alu104-onionite.md, Lighting
const WAVE: [u8; 16] = [
    0x0B, 0xFD, 0xFD, 0xFD, 0, 0, 0, 0, 0x01, 0x05, 0x03, 0, 0, 0, 0, 0,
];

/// What a keyboard has stored and what it was sent.
struct Memory {
    /// The blocks, by the command that reads them.
    blocks: BTreeMap<u8, Vec<u8>>,
    /// The command of every request.
    commands: Vec<u8>,
    /// The contents of every write of the light.
    lights: Vec<Vec<u8>>,
    /// The bytes of the light, by their offset, that it keeps in its own way
    /// whatever is written.
    own_bytes: Vec<(usize, u8)>,
    /// The command at which the connection breaks off, until the keyboard is found again.
    breaks_at: Option<u8>,
    is_gone: bool,
    /// The command that it does not follow and answers with something else.
    refuses: Option<u8>,
    /// The answer to the last request.
    reply: Option<Vec<u8>>,
}

/// A keyboard on its receiver that answers every request at once. It outlives
/// the driver, like a real one.
#[derive(Clone)]
struct FakeKeyboard(Arc<Mutex<Memory>>);

impl FakeKeyboard {
    fn new(light: [u8; 16]) -> Self {
        let tables = READ_TABLES.map(|command| (command, vec![0; 512]));
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Settings
        let mut settings = vec![0; 56];
        settings[3..5].copy_from_slice(&[3, 2]);
        let blocks = [
            (READ_INFO, INFO.to_vec()),
            (READ_SETTINGS, settings),
            (READ_LIGHTING, light.to_vec()),
            (READ_MACROS, vec![0; 512]),
        ];
        Self(Arc::new(Mutex::new(Memory {
            blocks: blocks.into_iter().chain(tables).collect(),
            commands: Vec::new(),
            lights: Vec::new(),
            own_bytes: Vec::new(),
            breaks_at: None,
            is_gone: false,
            refuses: None,
            reply: None,
        })))
    }

    /// Changes the light with Fn, which the keyboard does not report.
    fn press_fn(&self, light: [u8; 16]) {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.blocks.insert(READ_LIGHTING, light.to_vec());
    }

    /// Returns the records of the key colors that are not dark, and how many do not
    /// begin with their position.
    fn key_colors(&self) -> (Vec<[u8; 4]>, usize) {
        let memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (records, _) = memory.blocks[&READ_KEY_COLORS].as_chunks::<4>();
        let lit = records.iter().filter(|record| record[1..] != [0; 3]);
        let without_position = records
            .iter()
            .zip(0_u8..)
            .filter(|(record, position)| record[0] != *position);
        (lit.copied().collect(), without_position.count())
    }

    /// Returns the records of the keys that are not empty, with their positions.
    fn keys(&self) -> Vec<(usize, [u8; 4])> {
        self.records(READ_KEYS)
    }

    /// Returns those of the block that `command` reads.
    fn records(&self, command: u8) -> Vec<(usize, [u8; 4])> {
        let memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (records, _) = memory.blocks[&command].as_chunks::<4>();
        let records = records.iter().copied().enumerate();
        records.filter(|(_, record)| *record != [0; 4]).collect()
    }

    /// Returns the first bytes of the settings.
    fn settings(&self) -> Vec<u8> {
        let memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.blocks[&READ_SETTINGS][..8].to_vec()
    }

    /// Lets the keyboard keep `bytes` of the light in its own way from now on.
    fn keep_own(&self, bytes: &[(usize, u8)]) {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.own_bytes = bytes.to_vec();
    }

    /// Returns the commands since the last call that change something. All
    /// others only read.
    fn take_writes(&self) -> Vec<u8> {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let commands = std::mem::take(&mut memory.commands);
        let is_read = |command: &u8| memory.blocks.contains_key(command);
        commands.into_iter().filter(|it| !is_read(it)).collect()
    }

    /// Returns the commands since the last call, each only once in a row.
    fn take_commands(&self) -> Vec<u8> {
        let mut commands = self.take_requests();
        commands.dedup();
        commands
    }

    /// Returns the command of every request since the last call.
    fn take_requests(&self) -> Vec<u8> {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut memory.commands)
    }

    /// Returns what was written to the light since the last call.
    fn take_lights(&self) -> Vec<Vec<u8>> {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut memory.lights)
    }
}

impl Transport for FakeKeyboard {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let command = report[2];
        let data_len = usize::from(report[3]);
        let offset = usize::from(u16::from_le_bytes([report[4], report[5]]));
        memory.is_gone |= memory.breaks_at == Some(command);
        if memory.is_gone {
            return Err(Error::Disconnected);
        }
        memory.commands.push(command);
        if memory.refuses == Some(command) {
            let mut reply = report.to_vec();
            reply[1] = 0x55;
            reply[9..].fill(0xEE);
            memory.reply = Some(reply);
            return Ok(());
        }
        let data = if let Some(block) = memory.blocks.get(&command) {
            block[offset..offset + data_len].to_vec()
        } else if [WRITE_SETTINGS, WRITE_KEYS, WRITE_KEY_COLORS, WRITE_FN_KEYS].contains(&command) {
            let written = report[9..9 + data_len].to_vec();
            // It reads back as it was written.
            if let Some(table) = memory.blocks.get_mut(&(command - 0x10)) {
                table[offset..offset + data_len].copy_from_slice(&written);
            }
            written
        } else {
            assert_eq!(command, WRITE_LIGHTING, "nothing else may be written");
            let written = report[9..9 + data_len].to_vec();
            memory.lights.push(written.clone());
            let mut kept = as_it_is_read(&written);
            for &(offset, byte) in &memory.own_bytes {
                kept[offset] = byte;
            }
            memory.blocks.insert(READ_LIGHTING, kept);
            written
        };
        let mut reply = report[..9].to_vec();
        reply[1] = 0x55;
        reply.extend(data);
        memory.reply = Some(reply);
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let reply = memory.reply.take().ok_or(Error::Timeout)?;
        buf[..reply.len()].copy_from_slice(&reply);
        Ok(reply.len())
    }
}

/// Returns the light that was `written` as the keyboard gives it: with other
/// numbers for two modes and without the color.
fn as_it_is_read(written: &[u8]) -> Vec<u8> {
    let mut read = written.to_vec();
    read[0] = match written[0] {
        0x00 => 0x15,
        0x80 => 0x14,
        mode => mode,
    };
    read[1..5].copy_from_slice(&[0xFD, 0xFD, 0xFD, 0]);
    read[14..].fill(0);
    read
}

/// A keyboard that was plugged in and is not found yet.
type Plugged = Arc<Mutex<Option<Box<dyn Device + Send>>>>;

/// Finds the keyboard once each time it is plugged in; no vendor application runs.
struct OneKeyboard(Plugged);

impl Environment for OneKeyboard {
    fn discover(
        &mut self,
        _skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        _note: &mut dyn FnMut(String),
        _unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        let mut plugged = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        plugged.take().into_iter().collect()
    }

    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
        Vec::new()
    }

    // The keyboard answers at once; nothing to wait for.
    fn wait(&mut self, _handles: &[WaitHandle], _timeout: Option<Duration>) -> WaitOutcome {
        WaitOutcome::Timeout
    }
}

/// A folder that is deleted at the end of a test.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let name = format!("mygearpanel-onionite-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn settings(&self) -> PathBuf {
        self.0.join("settings.ini")
    }

    fn backup(&self) -> PathBuf {
        self.0.join("keyboard-0c45-80cc.bak")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Lets the next search find `keyboard`.
fn plug_in(plugged: &Plugged, keyboard: &FakeKeyboard) -> Result<()> {
    let device = SonixKeyboard::connect(keyboard.clone(), Link::Receiver, None)?;
    *plugged.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(device));
    Ok(())
}

/// One run of the app: its model and its worker, without a window.
struct Run {
    model: Model,
    worker: Worker<OneKeyboard, Box<dyn FnMut(Msg) -> bool>>,
    commands: Sender<Command>,
    receiver: Receiver<Command>,
    messages: Receiver<Msg>,
    plugged: Plugged,
    now: Instant,
}

impl Run {
    /// Starts the app with its files in `dir` and opens the page of `keyboard`.
    fn start(dir: &TempDir, keyboard: &FakeKeyboard) -> Result<Self> {
        let mut run = Self::start_hidden(dir, keyboard)?;
        run.send(Command::SetShown(Shown::Device(KEY)));
        Ok(run)
    }

    /// Starts the app with its files in `dir`, without a window.
    fn start_hidden(dir: &TempDir, keyboard: &FakeKeyboard) -> Result<Self> {
        let plugged = Plugged::default();
        plug_in(&plugged, keyboard)?;
        let (sink, messages) = mpsc::channel();
        let send: Box<dyn FnMut(Msg) -> bool> = Box::new(move |msg| sink.send(msg).is_ok());
        let mut worker = Worker::new(
            OneKeyboard(Arc::clone(&plugged)),
            send,
            SettingsStore::load(&dir.settings()).content,
            Some(DataFile::new(dir.settings())),
        );
        worker.set_backup_folder(dir.0.clone());
        let now = Instant::now();
        worker.start(now);
        let (commands, receiver) = mpsc::channel();
        let preferences = Preferences::default();
        Ok(Self {
            model: Model::new(Page::Main, Language::English, Vec::new(), preferences),
            worker,
            commands,
            receiver,
            messages,
            plugged,
            now,
        })
    }

    /// Lets the worker do `command` and tells the app what came of it.
    fn send(&mut self, command: Command) {
        assert!(self.commands.send(command).is_ok());
        self.turn();
    }

    /// Lets the worker go on for one turn.
    fn turn(&mut self) {
        self.now += Duration::from_secs(1);
        assert!(self.worker.turn(&self.receiver, self.now));
        for msg in self.messages.try_iter() {
            assert!(!matches!(msg, Msg::ApplyFailed(_)), "{msg:?}");
            app::update(&mut self.model, msg);
        }
    }

    /// Does what a control on the page does that chooses `light`.
    fn choose(&mut self, light: &str) -> Result<()> {
        let light = light.parse()?;
        match app::update(&mut self.model, Msg::ChooseLight(KEY, light)) {
            Effect::ApplySetting(key, setting) => self.send(Command::Apply(key, setting)),
            effect => assert_eq!(effect, Effect::None),
        }
        Ok(())
    }

    fn view(&self) -> &DeviceView {
        &self.model.device_views[0]
    }

    /// Returns the light that the page shows.
    fn light(&self) -> Option<String> {
        self.view()
            .settings
            .iter()
            .find_map(|setting| match setting {
                Setting::StoredLight(light) => Some(StoredLight::to_string(light)),
                _ => None,
            })
    }
}

#[test]
fn page_gets_from_the_driver_what_its_sample_has() {
    let dir = TempDir::new("sample");
    let run = Run::start(&dir, &FakeKeyboard::new(WAVE)).unwrap();
    let sample = devices_in(SampleState::KeyboardLight).remove(0);

    let view = run.view();

    // So the checks of the page with the sample hold for the keyboard too.
    assert_eq!(view.capabilities, sample.capabilities);
    assert_eq!(view.supported, sample.supported);
    assert_eq!(view.layout, sample.layout);
    assert_eq!(view.settings, sample.settings);
    assert!(view.control.is_none() && view.keeps_settings);
}

#[test]
fn connecting_looking_and_unlocking_write_nothing() {
    let red = as_it_is_read(&[
        0x01, 0xFF, 0, 0, 0xFF, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0xAA, 0x55,
    ]);
    let red = red.try_into().unwrap();
    for (light, saved) in [
        (WAVE, ""),
        (red, ""),
        // Another light than the one that was set last stays too.
        (red, "0c45:80cc.stored_light = on wave 100 3 right 00ccff\n"),
        (WAVE, "0c45:80cc.stored_light = off snow 25 1 - ff0000\n"),
    ] {
        let dir = TempDir::new("quiet");
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(dir.settings(), saved).unwrap();
        let keyboard = FakeKeyboard::new(light);

        let mut run = Run::start(&dir, &keyboard).unwrap();
        for command in [
            Command::SetShown(Shown::Nothing),
            Command::SetSession(SessionState::Locked),
            Command::SetSession(SessionState::Asleep),
            Command::SetSession(SessionState::Active),
            Command::WindowShown,
            Command::SetShown(Shown::Device(KEY)),
        ] {
            run.send(command);
        }
        run.worker.finish();

        assert!(run.light().is_some());
        assert_eq!(keyboard.take_writes(), NOTHING, "{saved:?}");
        assert!(!dir.backup().exists());
    }
}

#[test]
fn saved_debounce_level_is_not_sent_to_a_keyboard_with_another_one() {
    let dir = TempDir::new("debounce");
    fs::create_dir_all(&dir.0).unwrap();
    fs::write(dir.settings(), "0c45:80cc.debounce = 5\n").unwrap();
    let saved = SettingsStore::load(&dir.settings()).content;
    let level = |level| Setting::Debounce(DebounceLevel::new(level).unwrap());
    let read = saved.get(KEY, SettingKind::Debounce, None);
    assert_eq!(read, Some(level(5)));
    let keyboard = FakeKeyboard::new(WAVE);

    let run = Run::start(&dir, &keyboard).unwrap();

    assert_eq!(keyboard.take_writes(), NOTHING);
    assert!(run.view().settings.contains(&level(2)));
}

#[test]
fn chosen_light_is_backed_up_completed_sent_once_and_read_back() {
    let dir = TempDir::new("change");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    keyboard.take_commands();

    // What is shown already is not sent.
    run.choose("on wave 100 3 right rainbow").unwrap();
    assert_eq!(keyboard.take_writes(), NOTHING);
    run.choose("on snow 50 4 - 00ccff").unwrap();

    // The backup, the block as it is now, the write and the read back. Then the
    // worker reads what the page shows.
    let [keys, fn_keys, key_colors] = READ_TABLES;
    let expected = [
        [READ_SETTINGS, READ_LIGHTING].as_slice(),
        &[keys, fn_keys, key_colors],
        &[READ_LIGHTING, WRITE_LIGHTING, READ_LIGHTING],
    ]
    .concat();
    let commands = keyboard.take_commands();
    assert!(commands.starts_with(&expected), "{commands:02x?}");
    assert!(!commands[expected.len()..].contains(&WRITE_LIGHTING));
    let snow = [
        0x05, 0x00, 0xCC, 0xFF, 0xFF, 0, 0, 0, 0, 3, 4, 0, 0, 0, 0xAA, 0x55,
    ];
    assert_eq!(keyboard.take_lights(), [snow]);
    // It holds the light from before.
    let backup = fs::read_to_string(dir.backup()).unwrap();
    assert!(is_whole_backup(backup.as_bytes(), &run.view().info));
    assert!(backup.contains("\nlighting 0bfdfdfd"));
    // The keyboard does not tell the color, the app does.
    assert_eq!(run.light().unwrap(), "on snow 50 4 - 00ccff");

    run.choose("off snow 50 4 - 00ccff").unwrap();
    let off = [
        0x00, 0x00, 0xCC, 0xFF, 0xFF, 0, 0, 0, 0, 3, 4, 0, 0, 0, 0xAA, 0x55,
    ];
    assert_eq!(keyboard.take_lights(), [off]);
    assert_eq!(fs::read_to_string(dir.backup()).unwrap(), backup);
    run.worker.finish();
    keyboard.take_commands();

    // After a restart the effect and the color are known, and nothing was sent.
    let mut run = Run::start(&dir, &keyboard).unwrap();
    assert_eq!(run.light().unwrap(), "off snow 50 4 - 00ccff");
    assert_eq!(keyboard.take_writes(), NOTHING);
    run.choose("on snow 75 4 - 00ccff").unwrap();
    let brighter = [
        0x05, 0x00, 0xCC, 0xFF, 0xFF, 0, 0, 0, 0, 4, 4, 0, 0, 0, 0xAA, 0x55,
    ];
    assert_eq!(keyboard.take_lights(), [brighter]);
}

#[test]
fn light_whose_missing_options_come_back_differently_is_taken_and_can_be_changed() {
    let dir = TempDir::new("own-bytes");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    // A change that fails would end the test in `Run::send`.
    for (chosen, own_bytes, shown) in [
        (
            "on static 100 3 - ff0000",
            &[(10, 0), (11, 9)][..],
            "on static 100 1 - ff0000",
        ),
        (
            "on color_cycle 100 3 - rainbow",
            &[(8, 0), (11, 1)],
            "on color_cycle 100 3 - unknown",
        ),
        (
            "off color_cycle 100 3 - rainbow",
            &[(8, 0), (9, 0), (10, 0), (11, 9)],
            "off color_cycle 25 1 - unknown",
        ),
        (
            "on wave 25 1 right 00ccff",
            &[],
            "on wave 25 1 right 00ccff",
        ),
    ] {
        keyboard.keep_own(own_bytes);

        run.choose(chosen).unwrap();

        assert_eq!(keyboard.take_lights().len(), 1, "{chosen}");
        assert_eq!(run.light().unwrap(), shown);
        assert!(ONIONITE_LIGHT.check(shown.parse().unwrap()).is_ok());
    }
}

/// Returns the command that gives the keys in `colors` their colors and turns them on.
fn color_keys(colors: impl IntoIterator<Item = (PartId, RgbColor)>) -> Command {
    Command::ChangeKeyColors {
        device: KEY,
        colors: KeyColors::from_iter(colors),
        turns_on: true,
    }
}

#[test]
fn chosen_key_colors_are_backed_up_sent_with_the_light_and_read_back() {
    let dir = TempDir::new("key-colors");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    // The usages of A and Esc on the keyboard, at the positions 49 and 0.
    let (a, esc) = (PartId(0x04), PartId(0x29));
    let red = RgbColor::new(0xFF, 0, 0);
    let blue = RgbColor::new(0, 0, 0xFF);
    keyboard.take_commands();

    run.send(Command::SetStoredLightInView(Some(KEY)));
    // The whole table once, in packets of 24 bytes.
    let is_table = |command: &&u8| **command == READ_KEY_COLORS;
    let requests = keyboard.take_requests();
    assert_eq!(requests.iter().filter(is_table).count(), 22);
    let dark = RgbColor::new(0, 0, 0);
    let shown = run.view().key_colors.as_ref().unwrap();
    assert!(shown.iter().count() == 108 && shown.iter().all(|(_, color)| color == dark));

    run.send(color_keys([(a, red), (esc, blue)]));

    // The backup; the table as it is now, the write and the read back; the light as
    // it is now, for the worker and then for the write, the write and the read back.
    let [keys, fn_keys, key_colors] = READ_TABLES;
    let expected = [
        &[READ_SETTINGS, READ_LIGHTING, keys, fn_keys, key_colors][..],
        &[WRITE_KEY_COLORS, READ_KEY_COLORS],
        &[READ_LIGHTING, WRITE_LIGHTING, READ_LIGHTING],
    ]
    .concat();
    let commands = keyboard.take_commands();
    assert!(commands.starts_with(&expected), "{commands:02x?}");
    let writes = |commands: &[u8]| commands.iter().filter(|it| **it >= 0x20).count();
    assert_eq!(writes(&commands), 2);
    let records = vec![[0, 0, 0, 0xFF], [49, 0xFF, 0, 0]];
    assert_eq!(keyboard.key_colors(), (records, 0));
    let rainbow = [
        0x80, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 1, 5, 3, 0, 0, 0, 0xAA, 0x55,
    ];
    assert_eq!(keyboard.take_lights(), [rainbow]);
    assert_eq!(run.light().unwrap(), "on key_colors 100 3 - rainbow");
    let shown = run.view().key_colors.as_ref().unwrap();
    assert_eq!((shown.color(a), shown.color(esc)), (Some(red), Some(blue)));
    let backup = fs::read_to_string(dir.backup()).unwrap();
    assert!(is_whole_backup(backup.as_bytes(), &run.view().info));

    // The same colors again: nothing is written while they are shown.
    run.send(color_keys([(a, red)]));
    assert_eq!(keyboard.take_writes(), NOTHING);

    // Fn has turned an effect on meanwhile, so only the light is written.
    keyboard.press_fn(WAVE);
    run.send(color_keys([(a, red)]));
    assert_eq!(keyboard.take_writes(), [WRITE_LIGHTING]);
    assert_eq!(keyboard.take_lights(), [rainbow]);

    // Another color writes the 22 packets of the table once, and no light.
    run.send(color_keys([(a, blue)]));
    assert_eq!(keyboard.take_writes(), [WRITE_KEY_COLORS; 22]);
    assert_eq!(fs::read_to_string(dir.backup()).unwrap(), backup);
    run.worker.finish();
    let saved = fs::read_to_string(dir.settings()).unwrap();
    let light = "0c45:80cc.stored_light = on key_colors 100 3 - rainbow\n";
    assert_eq!(saved, light, "the colors live in the keyboard");
}

#[test]
fn turning_the_key_colors_on_writes_the_light_alone_and_keeps_its_known_color() {
    let dir = TempDir::new("turn-on");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    run.choose("off snow 50 4 - 00ccff").unwrap();
    run.choose("on snow 50 4 - 00ccff").unwrap();
    run.choose("off snow 50 4 - 00ccff").unwrap();
    keyboard.take_commands();
    keyboard.take_lights();

    run.send(color_keys([]));

    assert_eq!(keyboard.take_writes(), [WRITE_LIGHTING]);
    let written = [
        0x80, 0x00, 0xCC, 0xFF, 0xFF, 0, 0, 0, 0, 3, 4, 0, 0, 0, 0xAA, 0x55,
    ];
    assert_eq!(keyboard.take_lights(), [written]);
    assert_eq!(run.light().unwrap(), "on key_colors 50 4 - 00ccff");
}

/// Returns the command that makes `change` to the pairs.
const fn change_pair(change: PairChange) -> Command {
    Command::ChangeKeyPair {
        device: KEY,
        change,
    }
}

/// Returns the requests with the commands in `parts`, each as often as it says.
fn requests(parts: &[(u8, usize)]) -> Vec<u8> {
    let parts = parts.iter();
    parts
        .flat_map(|&(command, count)| vec![command; count])
        .collect()
}

#[test]
fn chosen_pair_and_debounce_level_are_backed_up_stored_and_read_back() {
    let dir = TempDir::new("key-pairs");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    // The usages of A and D on the keyboard, at the positions 49 and 51.
    let (a, d) = (PartId(0x04), PartId(0x07));
    let pair = KeyPair {
        first: a,
        second: d,
        rule: PairRule::Latest,
    };
    assert_eq!(run.view().key_pairs, None);
    keyboard.take_commands();

    run.send(Command::SetKeyPairsInView(Some(KEY)));
    // The whole table once, in packets of 24 bytes.
    assert_eq!(keyboard.take_requests(), requests(&[(READ_KEYS, 22)]));
    assert_eq!(run.view().key_pairs.as_ref().unwrap().pairs, []);

    // Both wait together.
    let level = Setting::Debounce(DebounceLevel::new(4).unwrap());
    let change = change_pair(PairChange::Set(pair));
    assert!(run.commands.send(change).is_ok());
    run.send(Command::Apply(KEY, level));

    // The backup; the table as it is now, the write, the read back and the pairs for
    // the page; the settings as they are now, the write and the read back.
    let [keys, fn_keys, key_colors] = READ_TABLES;
    let expected = requests(&[
        (READ_SETTINGS, 3),
        (READ_LIGHTING, 1),
        (keys, 22),
        (fn_keys, 22),
        (key_colors, 22),
        (READ_KEYS, 22),
        (WRITE_KEYS, 22),
        (READ_KEYS, 22 + 22),
        (READ_SETTINGS, 3),
        (WRITE_SETTINGS, 3),
        (READ_SETTINGS, 3),
    ]);
    let sent = keyboard.take_requests();
    assert!(sent.starts_with(&expected), "{sent:02x?}");
    assert!(sent[expected.len()..].iter().all(|it| *it < 0x20));
    let record = [0x0B, 0x03, 0x04, 0x07];
    assert_eq!(keyboard.keys(), [(49, record), (51, record)]);
    assert_eq!(keyboard.settings(), [0, 0, 0, 3, 4, 0, 0, 0]);
    assert_eq!(run.view().key_pairs.as_ref().unwrap().pairs, [pair]);
    assert!(run.view().settings.contains(&level));
    let backup = fs::read_to_string(dir.backup()).unwrap();
    assert!(is_whole_backup(backup.as_bytes(), &run.view().info));

    // The same pair again is read, but not written.
    run.send(change_pair(PairChange::Set(pair)));
    assert_eq!(keyboard.take_writes(), NOTHING);

    run.send(change_pair(PairChange::Separate(a, d)));
    assert_eq!(keyboard.take_writes(), [WRITE_KEYS; 22]);
    let plain = [(49, [0x02, 0, 0x04, 0]), (51, [0x02, 0, 0x07, 0])];
    assert_eq!(keyboard.keys(), plain);
    assert_eq!(run.view().key_pairs.as_ref().unwrap().pairs, []);
    assert_eq!(fs::read_to_string(dir.backup()).unwrap(), backup);
    run.worker.finish();
    assert!(!dir.settings().exists(), "both live in the keyboard");
}

#[test]
fn chosen_work_of_a_key_with_fn_is_backed_up_stored_and_read_back() {
    let dir = TempDir::new("stored-keys");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    // The usage of A on the keyboard, at the position 49.
    let a = PartId(0x04);
    let layer = KeyLayer::WithFn;
    let mute = KeyWork::Media(MediaKey::Mute);
    let change = |seen, wanted| Command::ChangeStoredKey {
        device: KEY,
        change: KeyChange {
            layer,
            part: a,
            seen,
            wanted,
        },
    };
    keyboard.take_commands();

    run.send(Command::SetStoredKeysInView(Some((KEY, layer))));
    // Only this layer, once, in packets of 24 bytes, and the macros of all keys.
    let expected = requests(&[(READ_FN_KEYS, 22), (READ_MACROS, 17)]);
    assert_eq!(keyboard.take_requests(), expected);
    let work = |run: &Run| run.view().stored_keys[&layer].works[&a];
    assert_eq!(work(&run), StoredWork::Default);
    assert_eq!(run.view().stored_keys.len(), 1);

    run.send(change(StoredWork::Default, Some(mute)));

    assert!(dir.backup().exists());
    let sent = keyboard.take_requests();
    // The table as it is now, the write, the read back and the keys for the page.
    let expected = requests(&[
        (READ_FN_KEYS, 22),
        (WRITE_FN_KEYS, 22),
        (READ_FN_KEYS, 22 + 22),
    ]);
    let without_backup = sent.iter().position(|it| *it == WRITE_FN_KEYS).unwrap() - 22;
    assert!(sent[without_backup..].starts_with(&expected), "{sent:02x?}");
    let record = (49, [0x03, 0xE2, 0, 0]);
    assert_eq!(keyboard.records(READ_FN_KEYS), [record]);
    assert_eq!(keyboard.keys(), []);
    assert_eq!(work(&run), StoredWork::Set(mute));

    // The same choice again is read, but not written.
    run.send(change(StoredWork::Set(mute), Some(mute)));
    assert_eq!(keyboard.take_writes(), NOTHING);

    run.send(change(StoredWork::Set(mute), None));
    assert_eq!(keyboard.take_writes(), [WRITE_FN_KEYS; 22]);
    assert_eq!(work(&run), StoredWork::Default);
    run.worker.finish();
    assert!(!dir.settings().exists(), "they live in the keyboard");
}
