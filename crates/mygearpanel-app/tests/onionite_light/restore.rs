//! Putting the backup back, from the command to the bytes.

use mygearpanel_app::devices::{
    BackupState, Comparison, FailedAction, FailureReason, LightNote, RestorePart, RestoreProblem,
    RestoreState, RestoreTask,
};

use super::*;

const KEYS: RestorePart = RestorePart::Keys(KeyLayer::Plain);
const FN_KEYS: RestorePart = RestorePart::Keys(KeyLayer::WithFn);
const SLEEP: RestorePart = RestorePart::Setting(SettingKind::Sleep);
const DEBOUNCE: RestorePart = RestorePart::Setting(SettingKind::Debounce);
const LIGHT: RestorePart = RestorePart::Setting(SettingKind::StoredLight);

const G: PartId = PartId(0x0A);
/// The position of G in the tables.
const G_POSITION: usize = 53;
/// The record with which G does what it does from the factory. The keyboard also takes zeros
/// for that, but we never write them where something else was.
const G_DEFAULT: [u8; 4] = [0x02, 0x00, 0x0A, 0x00];
/// A record that presses the media key for the next track.
const NEXT: [u8; 4] = [0x03, 0xB5, 0x00, 0x00];
/// One that plays a macro.
const MACRO: [u8; 4] = [0x06, 0x07, 0x00, 0x00];

impl FakeKeyboard {
    fn block(&self, command: u8) -> Vec<u8> {
        let memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.blocks[&command].clone()
    }

    /// Returns the settings, the light and what the keys do, with zeros for a default.
    fn stored(&self) -> [Vec<u8>; 4] {
        let blocks = [READ_SETTINGS, READ_LIGHTING, READ_KEYS, READ_FN_KEYS];
        blocks.map(|command| {
            let mut block = self.block(command);
            if [READ_KEYS, READ_FN_KEYS].contains(&command) {
                let record = &mut block[G_POSITION * 4..][..4];
                if record == G_DEFAULT {
                    record.fill(0);
                }
            }
            block
        })
    }

    /// Lets the keyboard hold `record` at `position`, as another program would.
    fn set_record(&self, command: u8, position: usize, record: [u8; 4]) {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let block = memory.blocks.get_mut(&command).unwrap();
        block[position * 4..][..4].copy_from_slice(&record);
    }

    /// Lets the keyboard hold `value` at `offset` of its settings.
    fn set_setting(&self, offset: usize, value: u8) {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.blocks.get_mut(&READ_SETTINGS).unwrap()[offset] = value;
    }

    /// Lets the keyboard answer `command` with nonsense, or none any more.
    fn refuse(&self, command: Option<u8>) {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.refuses = command;
    }

    /// Breaks the connection at the next request with `command`, or no more.
    fn break_at(&self, command: Option<u8>) {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.breaks_at = command;
        memory.is_gone = false;
    }
}

impl Run {
    /// Asks for `task` and waits until it is over.
    fn restore(&mut self, task: RestoreTask) -> RestoreState {
        self.send(Command::Restore { device: KEY, task });
        for _ in 0..30 {
            if !matches!(
                self.restore_state(),
                RestoreState::Comparing | RestoreState::Restoring { .. }
            ) {
                return self.restore_state();
            }
            self.turn();
        }
        panic!("the restore does not end");
    }

    fn restore_state(&self) -> RestoreState {
        self.view().restore.as_ref().unwrap().state.clone()
    }

    fn backup(&self) -> BackupState {
        self.view().restore.as_ref().unwrap().backup.clone()
    }

    /// Restores what was found, and tells whether all of it is back.
    fn puts_back(&mut self) -> bool {
        matches!(
            self.restore(RestoreTask::Restore),
            RestoreState::Restored(_)
        )
    }

    /// Compares and returns what was found.
    fn compare(&mut self) -> Comparison {
        assert_eq!(self.restore(RestoreTask::Compare), RestoreState::Compared);
        self.view().restore.as_ref().unwrap().found.clone()
    }

    /// Compares and returns the parts that differ.
    fn differing(&mut self) -> Vec<RestorePart> {
        self.compare().parts
    }
}

const fn debounce(level: DebounceLevel) -> Command {
    Command::Apply(KEY, Setting::Debounce(level))
}

const fn change_g(layer: KeyLayer) -> Command {
    Command::ChangeStoredKey {
        device: KEY,
        change: KeyChange {
            layer,
            part: G,
            seen: StoredWork::Default,
            wanted: Some(KeyWork::Media(MediaKey::Mute)),
        },
    }
}

/// Starts the app and changes everything that a backup holds but the sleep time.
fn changed(dir: &TempDir, keyboard: &FakeKeyboard) -> Run {
    let mut run = Run::start(dir, keyboard).unwrap();
    run.send(debounce(DebounceLevel::new(4).unwrap()));
    run.send(change_g(KeyLayer::Plain));
    run.send(change_g(KeyLayer::WithFn));
    run.send(color_keys([(G, RgbColor::new(0xFF, 0, 0))]));
    run.choose("on snow 50 4 - 00ccff").unwrap();
    keyboard.take_commands();
    run
}

#[test]
fn backup_is_offered_once_it_was_saved_and_survives_a_restart() {
    let dir = TempDir::new("restore-offer");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    assert_eq!(run.backup(), BackupState::Missing);

    // Without one there is nothing to compare.
    keyboard.take_commands();
    assert_eq!(run.restore(RestoreTask::Compare), RestoreState::Idle);
    assert_eq!(keyboard.take_requests(), NOTHING);
    run.choose("on snow 50 4 - 00ccff").unwrap();

    let BackupState::Saved {
        at,
        parts,
        follows_damaged,
    } = run.backup()
    else {
        panic!("{:?}", run.backup());
    };
    assert!(at.is_some() && !follows_damaged);
    let all = [
        KEYS,
        FN_KEYS,
        RestorePart::KeyColors,
        SLEEP,
        DEBOUNCE,
        LIGHT,
    ];
    assert_eq!(parts, all);
    let saved = run.backup();
    run.worker.finish();
    let run = Run::start(&dir, &keyboard).unwrap();
    assert_eq!(run.backup(), saved);
}

#[test]
fn everything_that_was_changed_comes_back_and_nothing_else_is_written() {
    let dir = TempDir::new("restore-all");
    let keyboard = FakeKeyboard::new(WAVE);
    keyboard.set_record(READ_KEYS, G_POSITION + 1, NEXT);
    let before = keyboard.stored();
    let mut run = changed(&dir, &keyboard);
    let file = fs::read(dir.backup()).unwrap();
    assert_ne!(keyboard.stored(), before);

    // Comparing only reads.
    let differing = run.differing();
    assert_eq!(keyboard.take_writes(), NOTHING);
    let changed = [KEYS, FN_KEYS, RestorePart::KeyColors, DEBOUNCE, LIGHT];
    assert_eq!(differing, changed);

    assert!(run.puts_back());
    let mut writes = keyboard.take_writes();
    writes.dedup();
    let expected = [
        WRITE_KEYS,
        WRITE_FN_KEYS,
        WRITE_KEY_COLORS,
        WRITE_SETTINGS,
        WRITE_LIGHTING,
    ];
    assert_eq!(writes, expected);
    assert_eq!(keyboard.stored(), before);
    assert_eq!(keyboard.key_colors().0, <[[u8; 4]; 0]>::default());

    // The page shows it, and the file is as it was.
    assert_eq!(run.light().unwrap(), "on wave 100 3 right rainbow");
    let works = &run.view().stored_keys[&KeyLayer::Plain].works;
    assert_eq!(works[&G], StoredWork::Default);
    assert_eq!(run.differing(), []);
    assert_eq!(fs::read(dir.backup()).unwrap(), file);
}

#[test]
fn key_that_plays_a_macro_now_keeps_it_and_the_user_is_told() {
    let dir = TempDir::new("restore-macro");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    keyboard.set_record(READ_KEYS, G_POSITION, MACRO);

    let found = run.compare();
    let kept = Comparison {
        parts: vec![FN_KEYS, RestorePart::KeyColors, DEBOUNCE, LIGHT],
        left_out: vec![KEYS],
        kept_macros: 1,
        ..Comparison::default()
    };
    assert_eq!(found, kept);
    assert!(run.puts_back());
    assert_eq!(keyboard.keys(), [(G_POSITION, MACRO)]);
}

#[test]
fn restore_that_breaks_off_in_any_part_goes_on_where_it_stopped() {
    let order = [KEYS, FN_KEYS, RestorePart::KeyColors, DEBOUNCE, LIGHT];
    let writes = [
        WRITE_KEYS,
        WRITE_FN_KEYS,
        WRITE_KEY_COLORS,
        WRITE_SETTINGS,
        WRITE_LIGHTING,
    ];
    for (place, command) in writes.into_iter().enumerate() {
        let dir = TempDir::new("restore-break");
        let keyboard = FakeKeyboard::new(WAVE);
        let before = keyboard.stored();
        let mut run = changed(&dir, &keyboard);
        assert_eq!(run.differing(), order);

        keyboard.break_at(Some(command));
        let RestoreState::Failed(failure) = run.restore(RestoreTask::Restore) else {
            panic!("{:?}", run.restore_state());
        };
        assert_eq!(failure.restored, order[..place]);
        assert_eq!(failure.missing, order[place..]);
        assert!(matches!(failure.problem, RestoreProblem::Device(_)));

        // Away it cannot go on, and nothing is forgotten.
        let RestoreState::Failed(again) = run.restore(RestoreTask::Restore) else {
            panic!("{:?}", run.restore_state());
        };
        let reason = RestoreProblem::Device(FailureReason::NotConnected);
        assert_eq!(again.problem, reason);
        assert_eq!(again.missing, order[place..]);

        keyboard.break_at(None);
        plug_in(&run.plugged, &keyboard).unwrap();
        run.send(Command::WindowShown);
        assert!(run.view().connection.is_some());
        assert!(run.puts_back());
        assert_eq!(keyboard.stored(), before);
        assert_eq!(run.differing(), []);
    }
}

#[test]
fn change_asked_for_during_a_restore_is_made_after_it() {
    let dir = TempDir::new("restore-meanwhile");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    run.differing();
    let level = DebounceLevel::new(5).unwrap();

    let task = RestoreTask::Restore;
    run.send(Command::Restore { device: KEY, task });
    run.send(debounce(level));
    for _ in 0..10 {
        run.turn();
    }

    assert_eq!(run.restore_state(), RestoreState::Idle);
    assert_eq!(keyboard.settings()[4], 5);
    assert_eq!(keyboard.keys(), [(G_POSITION, G_DEFAULT)]);
}

#[test]
fn change_after_a_comparison_makes_it_void() {
    let dir = TempDir::new("restore-void");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    run.differing();

    run.send(debounce(DebounceLevel::new(5).unwrap()));
    assert_eq!(run.restore_state(), RestoreState::Idle);
    keyboard.take_commands();
    assert_eq!(run.restore(RestoreTask::Restore), RestoreState::Idle);
    assert_eq!(keyboard.take_writes(), NOTHING);

    run.differing();
    assert_eq!(run.restore(RestoreTask::Close), RestoreState::Idle);
}

#[test]
fn light_of_one_color_that_nobody_knows_is_left_out() {
    let red = as_it_is_read(&[
        0x01, 0xFF, 0, 0, 0xFF, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0xAA, 0x55,
    ]);
    let dir = TempDir::new("restore-color");
    let keyboard = FakeKeyboard::new(red.try_into().unwrap());
    let mut run = Run::start(&dir, &keyboard).unwrap();
    // The app knows no color from this one.
    run.choose("on wave 100 3 right rainbow").unwrap();

    let found = run.compare();
    assert_eq!(found.light, Some(LightNote::LacksColor));
    assert_eq!((found.parts, found.left_out), (vec![], vec![LIGHT]));

    // With a color that was chosen since then it can go back.
    run.choose("on snow 50 4 - 00ccff").unwrap();
    let found = run.compare();
    assert_eq!(found.light, Some(LightNote::GetsLastColor));
    assert_eq!(found.parts, [LIGHT]);
    assert!(run.puts_back());
    assert_eq!(run.light().unwrap(), "on static 100 3 - 00ccff");
    assert_eq!(run.compare().light, Some(LightNote::ColorNotSaved));
}

#[test]
fn light_with_a_color_from_fn_gets_the_color_of_the_backup_back() {
    let mut red = one_color(0x09);
    red[1..4].copy_from_slice(&[0xFF, 0x00, 0x00]);
    let mut orange = red;
    orange[2] = 0x80;
    let dir = TempDir::new("restore-fn-color");
    let keyboard = FakeKeyboard::new(red);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    run.choose("on snow 50 4 - 00ccff").unwrap();
    keyboard.press_fn(red);
    assert_eq!(run.compare(), Comparison::default());

    keyboard.press_fn(orange);
    let found = run.compare();
    assert_eq!((found.parts, found.light), (vec![LIGHT], None));
    keyboard.take_lights();
    assert!(run.puts_back());

    let written = [
        0x09, 0xFF, 0, 0, 0xFF, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0xAA, 0x55,
    ];
    assert_eq!(keyboard.take_lights(), [written]);
    assert_eq!(run.light().unwrap(), "on fountain 100 3 - ff0000");
    // The keyboard does not tell the color that was written, the app remembers it.
    let found = run.compare();
    assert_eq!(found.parts, []);
    assert_eq!(found.light, Some(LightNote::ColorNotCompared));

    // Another color that it does not tell either differs from the backup.
    run.choose("on fountain 100 3 - 00ff00").unwrap();
    let found = run.compare();
    assert_eq!((found.parts, found.light), (vec![LIGHT], None));
}

#[test]
fn damaged_backup_is_told_and_stays_as_it_is() {
    let dir = TempDir::new("restore-damaged");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    let text = fs::read_to_string(dir.backup()).unwrap();
    // It has its first and last line, but a block is gone.
    let text: String = text
        .lines()
        .filter(|line| !line.starts_with("lighting"))
        .flat_map(|line| [line, "\n"])
        .collect();
    fs::write(dir.backup(), &text).unwrap();

    assert_eq!(run.restore(RestoreTask::Compare), RestoreState::Idle);
    assert_eq!(run.backup(), BackupState::Unreadable);
    assert_eq!(keyboard.take_requests(), NOTHING);
    assert_eq!(fs::read_to_string(dir.backup()).unwrap(), text);
}

/// Returns the light block of a keyboard whose light has `mode` and one color.
const fn one_color(mode: u8) -> [u8; 16] {
    let mut light = WAVE;
    light[0] = mode;
    light[8] = 0;
    light
}

#[test]
fn light_that_was_off_goes_off_again_without_a_color() {
    let dir = TempDir::new("restore-off");
    // The keyboard reads a light that is off as this mode.
    let keyboard = FakeKeyboard::new(one_color(0x15));
    let mut run = Run::start(&dir, &keyboard).unwrap();
    run.choose("on wave 100 3 right rainbow").unwrap();

    let found = run.compare();

    assert_eq!((found.parts, found.light), (vec![LIGHT], None));
    assert!(run.puts_back());
    assert!(run.light().unwrap().starts_with("off "));
    assert_eq!(run.compare(), Comparison::default());
}

#[test]
fn light_with_an_effect_that_is_not_known_is_left_out_and_told() {
    for light in [one_color(63), {
        let mut light = WAVE;
        light[0] = 63;
        light
    }] {
        let dir = TempDir::new("restore-effect");
        let keyboard = FakeKeyboard::new(light);
        let mut run = Run::start(&dir, &keyboard).unwrap();
        run.choose("on snow 50 4 - rainbow").unwrap();

        let found = run.compare();

        let expected = Comparison {
            left_out: vec![LIGHT],
            light: Some(LightNote::UnknownEffect),
            ..Comparison::default()
        };
        assert_eq!(found, expected);
    }
}

#[test]
fn light_of_the_key_colors_has_no_color_to_tell_about() {
    let dir = TempDir::new("restore-key-light");
    let keyboard = FakeKeyboard::new(one_color(0x14));
    let mut run = Run::start(&dir, &keyboard).unwrap();
    run.choose("on snow 50 4 - rainbow").unwrap();

    let found = run.compare();

    assert_eq!((found.parts, found.light), (vec![LIGHT], None));
}

#[test]
fn sleep_time_that_is_not_known_now_is_put_back() {
    let dir = TempDir::new("restore-sleep");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    keyboard.set_setting(3, 45);

    let found = run.compare();

    assert!(found.parts.contains(&SLEEP) && found.parts.contains(&LIGHT));
    assert!(run.puts_back());
    assert_eq!(keyboard.settings()[3..5], [3, 2]);
}

#[test]
fn values_of_the_backup_that_are_not_known_stay_out_of_the_restore() {
    let dir = TempDir::new("restore-unknown");
    let keyboard = FakeKeyboard::new(WAVE);
    keyboard.set_setting(4, 9);
    let mut run = Run::start(&dir, &keyboard).unwrap();
    run.send(debounce(DebounceLevel::new(4).unwrap()));

    let found = run.compare();

    assert_eq!((found.parts, found.left_out), (vec![], vec![DEBOUNCE]));
}

#[test]
fn comparison_is_void_when_the_keyboard_comes_back() {
    let dir = TempDir::new("restore-away");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    run.differing();

    // The next look at the battery finds that it is gone.
    keyboard.break_at(Some(READ_INFO));
    run.now += Duration::from_mins(10);
    run.turn();
    assert!(run.view().connection.is_none());
    assert_eq!(run.restore_state(), RestoreState::Compared);
    keyboard.break_at(None);
    plug_in(&run.plugged, &keyboard).unwrap();
    run.send(Command::WindowShown);

    assert!(run.view().connection.is_some());
    assert_eq!(run.restore_state(), RestoreState::Idle);
}

#[test]
fn part_that_the_keyboard_refuses_does_not_stop_the_others() {
    let dir = TempDir::new("restore-refused");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    run.differing();
    keyboard.refuse(Some(WRITE_FN_KEYS));

    let RestoreState::Failed(failure) = run.restore(RestoreTask::Restore) else {
        panic!("{:?}", run.restore_state());
    };

    assert_eq!(failure.missing, [FN_KEYS]);
    let restored = [KEYS, RestorePart::KeyColors, DEBOUNCE, LIGHT];
    assert_eq!(failure.restored, restored);
    keyboard.refuse(None);
    assert!(run.puts_back());
    assert_eq!(run.differing(), []);
}

#[test]
fn restore_takes_back_what_was_told_about_keys_that_failed() {
    let dir = TempDir::new("restore-notices");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    keyboard.refuse(Some(WRITE_KEYS));
    let command = Command::ChangeStoredKey {
        device: KEY,
        change: KeyChange {
            layer: KeyLayer::Plain,
            part: G,
            seen: StoredWork::Set(KeyWork::Media(MediaKey::Mute)),
            wanted: None,
        },
    };
    assert!(run.commands.send(command).is_ok());
    assert!(run.worker.turn(&run.receiver, run.now));
    let failed = run.messages.try_iter().find_map(|msg| match msg {
        Msg::ApplyFailed(failure) => Some(failure),
        _ => None,
    });
    let failed = failed.unwrap();
    assert_eq!(failed.action, FailedAction::ChangeStoredKey);
    keyboard.refuse(None);

    run.differing();
    let task = RestoreTask::Restore;
    assert!(
        run.commands
            .send(Command::Restore { device: KEY, task })
            .is_ok()
    );
    let mut told = Vec::new();
    for _ in 0..10 {
        assert!(run.worker.turn(&run.receiver, run.now));
        told.extend(run.messages.try_iter());
    }

    let is_over = |msg: &Msg| matches!(msg, Msg::FailureOver(over) if *over == failed);
    assert!(told.iter().any(is_over));
}

#[test]
fn exit_in_the_middle_begins_no_further_part() {
    let dir = TempDir::new("restore-exit");
    let keyboard = FakeKeyboard::new(WAVE);
    let mut run = changed(&dir, &keyboard);
    run.differing();
    keyboard.take_commands();
    let task = RestoreTask::Restore;
    run.send(Command::Restore { device: KEY, task });
    assert!(matches!(
        run.restore_state(),
        RestoreState::Restoring { .. }
    ));
    let before = keyboard.take_writes();

    run.worker.finish();

    assert_ne!(before, NOTHING);
    assert_eq!(keyboard.take_writes(), NOTHING);
}

#[test]
fn backup_that_was_cut_off_is_told_also_when_there_is_a_second_one() {
    let dir = TempDir::new("restore-cut");
    let keyboard = FakeKeyboard::new(WAVE);
    let run = changed(&dir, &keyboard);
    drop(run);
    let whole = fs::read(dir.backup()).unwrap();
    let cut = &whole[..whole.len() / 2];
    fs::write(dir.backup(), cut).unwrap();

    let mut run = Run::start(&dir, &keyboard).unwrap();
    assert_eq!(run.backup(), BackupState::Unreadable);
    run.send(debounce(DebounceLevel::new(5).unwrap()));

    let backup = run.backup();
    assert!(matches!(
        backup,
        BackupState::Saved {
            follows_damaged: true,
            ..
        }
    ));
    assert_eq!(run.differing(), [DEBOUNCE]);
    assert_eq!(fs::read(dir.backup()).unwrap(), cut);
}

#[test]
fn change_that_waits_for_the_comparison_does_not_hold_back_the_firmware_version() {
    let dir = TempDir::new("restore-firmware");
    let keyboard = FakeKeyboard::new(WAVE);
    changed(&dir, &keyboard).worker.finish();
    let mut run = Run::start_hidden(&dir, &keyboard).unwrap();
    let task = RestoreTask::Compare;
    run.send(Command::Restore { device: KEY, task });
    assert_eq!(run.restore_state(), RestoreState::Comparing);
    assert_eq!(run.view().firmware, []);

    let level = DebounceLevel::new(5).unwrap();
    assert!(run.commands.send(debounce(level)).is_ok());
    run.send(Command::SetShown(Shown::Device(KEY)));

    assert_eq!(run.restore_state(), RestoreState::Comparing);
    assert_eq!(keyboard.settings()[4], 4, "the change still waits");
    assert_eq!(run.view().firmware.len(), 1);
    for _ in 0..10 {
        run.turn();
    }
    assert_eq!(keyboard.settings()[4], 5);
}
