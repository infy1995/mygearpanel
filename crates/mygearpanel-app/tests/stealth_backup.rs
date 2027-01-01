//! The backup of the Stealth Pro II and putting it back, from the command to the bytes: the
//! device worker and the real driver over a headset in memory.
//!
//! How the headset answers is written in docs/protocols/turtle-beach.md.

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant};

    use mygearpanel_app::app::Msg;
    use mygearpanel_app::data_file::DataFile;
    use mygearpanel_app::devices::{
        BackupState, Command, Comparison, DeviceView, Environment, FailureReason, RestoreFailure,
        RestorePart, RestoreProblem, RestoreState, RestoreTask, Shown, VendorApp, WaitOutcome,
        Worker,
    };
    use mygearpanel_app::settings_store::{DeviceKey, SettingsStore};
    use mygearpanel_core::{
        Band, Connection, Device, Equalizer, Error, Gain, GamePreset, HeadsetSetting,
        HeadsetSettingKind, HubLight, Level, Result, Setting, SettingKind, Transport, WaitHandle,
    };
    use mygearpanel_turtlebeach::{MODELS, TurtleBeachHeadset};

    const KEY: DeviceKey = DeviceKey::new(0x10F5, 0x2287);

    const GAME_CURVE: RestorePart = RestorePart::Curve(Equalizer::Game);
    const MONITORING: RestorePart =
        RestorePart::Setting(SettingKind::Headset(HeadsetSettingKind::MicMonitoring));
    const WHEEL: RestorePart =
        RestorePart::Setting(SettingKind::Headset(HeadsetSettingKind::Wheel));
    const GAME_PRESET: RestorePart =
        RestorePart::Setting(SettingKind::Headset(HeadsetSettingKind::GamePreset));
    const FIRST_LIGHT: RestorePart = hub_light(HubLight::First);
    const SECOND_LIGHT: RestorePart = hub_light(HubLight::Second);

    const fn hub_light(light: HubLight) -> RestorePart {
        RestorePart::Setting(SettingKind::Headset(HeadsetSettingKind::HubLight(light)))
    }

    const KEY_MONITORING: u16 = 0x620;
    const KEY_HEARING: u16 = 0x720;
    const KEY_WHEEL: u16 = 0xA20;
    const KEY_GAME: u16 = 0x1210;
    const KEY_MIC: u16 = 0x1310;
    const KEYS_HUB: [u16; 2] = [0x401, 0x402];

    /// Bytes of a frame that one input report carries.
    const PAYLOAD_LEN: usize = 59;

    fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
        shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the headset holds and was told.
    #[derive(Default)]
    struct Memory {
        values: BTreeMap<u16, i16>,
        has_no_hub: bool,
        /// Whether it answers through the small transmitter.
        is_small: bool,
        /// Reports waiting to be asked for.
        reports: VecDeque<Vec<u8>>,
        /// Every key and value written, oldest first.
        writes: Vec<(u16, i16)>,
        is_off: bool,
        /// How many requests it does not answer from now on.
        misses: u32,
        /// After how many writes that it takes it is switched off, if it is.
        writes_left: Option<usize>,
        /// What changes together with the next write, as from another computer.
        meanwhile: Option<(u16, i16)>,
        /// The settings file, and what it held at every write.
        file: PathBuf,
        file_at_write: Vec<String>,
        /// A setting that it accepts, but does not keep.
        forgets: Option<u16>,
    }

    impl Memory {
        /// Returns the content of the record `name`.
        fn record(&self, name: &str) -> Option<String> {
            let pairs = |keys: &mut dyn Iterator<Item = (&u16, &i16)>| {
                let pairs: Vec<String> = keys
                    .map(|(key, it)| format!(r#""{key:x}":"{it}""#))
                    .collect();
                pairs.join(",")
            };
            let range = |from: u16, to: u16| pairs(&mut self.values.range(from..to));
            let content = match name {
                "GSI" => format!(r#""220":"xx","240":"99","250":"0",{}"#, range(0x280, 0x2F0)),
                "Mic" => range(0x600, 0x630),
                "SAF" => range(0x700, 0x770),
                "Enc" => range(0xA00, 0xA40),
                "Btn" => range(0xB00, 0xB30),
                "AQG" => range(KEY_GAME, 0x12C0),
                "AQM" => range(KEY_MIC, 0x13C0),
                "TX1" if self.has_no_hub => String::new(),
                "TX1" => {
                    let transmitter = if self.is_small { 0x2288 } else { 0x2287 };
                    let [first, second] = KEYS_HUB.map(|key| self.values[&key]);
                    format!(
                        r#""400":{{"info":["2","17","0","100","1","","{transmitter:x}"],"control":["0","{first}","{second}"]}}"#
                    )
                }
                _ => return None,
            };
            Some(format!(r#"{{"OR":"{name}","KVP":{{{content}}}}}"#))
        }

        /// Keeps `value`: a preset brings its bands, and a band ends the preset.
        fn keep(&mut self, key: u16, value: i16) {
            for preset in [KEY_GAME, KEY_MIC] {
                let bands = preset + 0x10..=preset + 0xA0;
                if key == preset {
                    for (_, gain) in self.values.range_mut(bands) {
                        *gain = value * 5;
                    }
                } else if bands.contains(&key) {
                    self.values.insert(preset, 0);
                }
            }
            self.values.insert(key, value);
            // docs/protocols/turtle-beach.md, "Settings"
            if (KEY_GAME..=KEY_GAME + 0xA0).contains(&key) {
                self.values.insert(KEY_HEARING, 0);
            }
        }

        /// Queues a message as reports. `ids` is the message ID and the token.
        fn queue(&mut self, code: u8, ids: &[u8], content: &str) {
            let mut message = vec![0x68, code];
            message.extend_from_slice(ids);
            if !content.is_empty() {
                message.push(0xFF);
                message.extend_from_slice(content.as_bytes());
            }
            let len = u16::try_from(message.len() + 2).unwrap();
            let mut frame = vec![0x05, 0x5B];
            frame.extend_from_slice(&len.to_le_bytes());
            frame.extend_from_slice(&[0x02, 0x99]);
            frame.extend_from_slice(&message);
            let parts = frame.chunks(PAYLOAD_LEN).map(<[u8]>::to_vec);
            self.reports.extend(parts);
        }

        /// Answers one output report.
        fn receive(&mut self, report: &[u8]) {
            let message = &report[9..5 + 2 + usize::from(report[5])];
            let ids = &message[2..12];
            if self.misses > 0 {
                self.misses -= 1;
                return;
            }
            if message[1] == 0x01 {
                assert_eq!(message[12..15], [0x61, 0x00, 0x53], "not observed");
                let name = String::from_utf8(message[15..18].to_vec()).unwrap();
                if !self.is_off {
                    match self.record(&name) {
                        Some(content) => self.queue(0x45, ids, &content),
                        None => self.queue(0x84, ids, ""),
                    }
                }
                return;
            }
            // {"0x620":"30"}
            let text = String::from_utf8(message[21..].to_vec()).unwrap();
            let parts: Vec<&str> = text.split('"').collect();
            let key = u16::from_str_radix(parts[1].trim_start_matches("0x"), 16).unwrap();
            let value = parts[3].parse().unwrap();
            if self.is_off {
                return;
            }
            self.writes_left = self.writes_left.map(|left| left - 1);
            self.is_off = self.writes_left == Some(0);
            self.writes.push((key, value));
            let file = fs::read_to_string(&self.file).unwrap_or_default();
            self.file_at_write.push(file);
            if let Some((key, value)) = self.meanwhile.take() {
                self.keep(key, value);
            }
            if self.forgets != Some(key) {
                self.keep(key, value);
            }
            self.queue(0x43, ids, "");
        }
    }

    #[derive(Clone)]
    struct FakeHeadset(Arc<Mutex<Memory>>);

    impl FakeHeadset {
        /// Returns a headset with other values than 0 in some settings and a curve of the
        /// user's own for the game.
        fn new() -> Self {
            let bands = |preset: u16| (1..=10).map(move |band| (preset + band * 0x10, 0));
            let mut values: BTreeMap<u16, i16> = [
                (0x280, 1),
                (0x2E0, 1),
                (0x600, 0),
                (0x610, 100),
                (KEY_MONITORING, 30),
                (0x700, 0),
                (0x710, 0),
                (KEY_HEARING, 0),
                (0x730, 0),
                (0x740, 70),
                (0x750, 0),
                (0x760, 100),
                (KEY_WHEEL, 2),
                (0xB20, 0),
                (KEY_GAME, 0),
                (KEY_MIC, 1),
                (KEYS_HUB[0], 51),
                (KEYS_HUB[1], 100),
            ]
            .into_iter()
            .chain(bands(KEY_GAME))
            .chain(bands(KEY_MIC))
            .collect();
            values.extend([(0x1220, 60), (0x1230, 45)]);
            Self(Arc::new(Mutex::new(Memory {
                values,
                ..Memory::default()
            })))
        }

        fn values(&self) -> BTreeMap<u16, i16> {
            lock(&self.0).values.clone()
        }

        /// Lets the headset hold `value`, as after a change on another computer.
        fn set(&self, key: u16, value: i16) {
            lock(&self.0).keep(key, value);
        }

        /// Switches the headset on again.
        fn switch_on(&self) {
            let mut memory = lock(&self.0);
            memory.is_off = false;
            memory.writes_left = None;
        }

        fn take_writes(&self) -> Vec<(u16, i16)> {
            std::mem::take(&mut lock(&self.0).writes)
        }
    }

    impl Transport for FakeHeadset {
        fn write(&mut self, report: &[u8]) -> Result<()> {
            lock(&self.0).receive(report);
            Ok(())
        }

        fn read(&mut self, _buf: &mut [u8], _timeout: Duration) -> Result<usize> {
            Err(Error::Timeout)
        }

        fn ask_input_report(&mut self, buf: &mut [u8]) -> Result<usize> {
            let part = lock(&self.0).reports.pop_front().unwrap_or_default();
            buf[1] = u8::try_from(part.len()).unwrap();
            buf[2] = 0;
            buf[3..3 + part.len()].copy_from_slice(&part);
            Ok(buf.len())
        }
    }

    /// Finds the headset once; no vendor application runs.
    struct OneHeadset(Option<Box<dyn Device + Send>>);

    impl Environment for OneHeadset {
        fn discover(
            &mut self,
            _skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
            _note: &mut dyn FnMut(String),
            _unsupported: &mut dyn FnMut(String),
        ) -> Vec<Box<dyn Device + Send>> {
            self.0.take().into_iter().collect()
        }

        fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
            Vec::new()
        }

        fn wait(&mut self, _handles: &[WaitHandle], _timeout: Option<Duration>) -> WaitOutcome {
            WaitOutcome::Timeout
        }
    }

    /// One run of the device worker with its files in a folder, which is deleted at the end.
    struct Run {
        folder: PathBuf,
        worker: Worker<OneHeadset, Box<dyn FnMut(Msg) -> bool>>,
        commands: Sender<Command>,
        receiver: Receiver<Command>,
        messages: Receiver<Msg>,
        views: Vec<DeviceView>,
        failures: Vec<FailureReason>,
        now: Instant,
    }

    impl Drop for Run {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    impl Run {
        /// Connects `headset`, with `saved` in the settings file.
        fn start(name: &str, headset: &FakeHeadset, saved: &str) -> Self {
            let folder = format!("mygearpanel-stealth-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            let settings = folder.join("settings.ini");
            fs::write(&settings, saved).unwrap();
            lock(&headset.0).file.clone_from(&settings);
            let device = TurtleBeachHeadset::new(headset.clone(), &MODELS[0], 0x2287);
            let (sink, messages) = mpsc::channel();
            let send: Box<dyn FnMut(Msg) -> bool> = Box::new(move |msg| sink.send(msg).is_ok());
            let mut worker = Worker::new(
                OneHeadset(Some(Box::new(device))),
                send,
                SettingsStore::load(&settings).content,
                Some(DataFile::new(settings)),
            );
            worker.set_backup_folder(folder.clone());
            let now = Instant::now();
            worker.start(now);
            let (commands, receiver) = mpsc::channel();
            let mut run = Self {
                folder,
                worker,
                commands,
                receiver,
                messages,
                views: Vec::new(),
                failures: Vec::new(),
                now,
            };
            run.send(Command::SetShown(Shown::Device(KEY)));
            run
        }

        /// Connects `headset` and lets the first change of the user make the backup.
        fn with_backup(name: &str, headset: &FakeHeadset) -> Self {
            let mut run = Self::start(name, headset, "");
            run.apply(HeadsetSetting::MicMonitoring(Level::new(50).unwrap()));
            assert_eq!(headset.take_writes(), [(KEY_MONITORING, 50)]);
            assert!(run.backup_file().is_some());
            run
        }

        fn send(&mut self, command: Command) {
            self.commands.send(command).unwrap();
            self.turn();
        }

        fn turn(&mut self) {
            self.now += Duration::from_millis(100);
            assert!(self.worker.turn(&self.receiver, self.now));
            for msg in self.messages.try_iter() {
                match msg {
                    Msg::DevicesChanged(views) => self.views = views,
                    Msg::ApplyFailed(failure) => self.failures.push(failure.reason),
                    _ => {}
                }
            }
        }

        fn apply(&mut self, setting: HeadsetSetting) {
            self.send(Command::Apply(KEY, Setting::Headset(setting)));
        }

        fn view(&self) -> &DeviceView {
            &self.views[0]
        }

        fn state(&self) -> RestoreState {
            self.view().restore.as_ref().unwrap().state.clone()
        }

        fn backup_file(&self) -> Option<String> {
            fs::read_to_string(self.folder.join("headset-10f5-2287.bak")).ok()
        }

        /// Returns the settings once they are saved.
        fn settings_file(&mut self) -> String {
            for _ in 0..50 {
                self.turn();
            }
            fs::read_to_string(self.folder.join("settings.ini")).unwrap()
        }

        /// Asks for `task` and waits until it is over.
        fn restore(&mut self, task: RestoreTask) -> RestoreState {
            self.send(Command::Restore { device: KEY, task });
            for _ in 0..60 {
                if !matches!(
                    self.state(),
                    RestoreState::Comparing | RestoreState::Restoring { .. }
                ) {
                    return self.state();
                }
                self.turn();
            }
            panic!("the restore does not end");
        }

        /// Lets a minute pass.
        fn wait(&mut self) {
            for _ in 0..600 {
                self.turn();
            }
        }

        /// Clicks "Try again" after a failure, and returns what was found.
        fn try_again(&mut self) -> Comparison {
            assert_eq!(self.restore(RestoreTask::Restore), RestoreState::Compared);
            self.view().restore.as_ref().unwrap().found.clone()
        }

        /// Compares and returns what was found.
        fn compare(&mut self) -> Comparison {
            assert_eq!(self.restore(RestoreTask::Compare), RestoreState::Compared);
            self.view().restore.as_ref().unwrap().found.clone()
        }
    }

    /// Returns the parts that are missing after a restore that failed.
    fn missing_of(state: &RestoreState) -> Vec<RestorePart> {
        match state {
            RestoreState::Failed(failure) => failure.missing.clone(),
            state => panic!("{state:?}"),
        }
    }

    #[test]
    fn everything_comes_back_and_the_curve_is_written_last() {
        let headset = FakeHeadset::new();
        let before = headset.values();
        let mut run = Run::with_backup("all", &headset);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        for (key, value) in [(KEY_WHEEL, 1), (0x700, 1), (KEYS_HUB[0], 10)] {
            headset.set(key, value);
        }
        headset.take_writes();

        // What another computer changed is seen too, though the headset told nothing.
        let found = run.compare();
        assert_eq!(found.parts.len(), 5, "{found:?}");
        assert_eq!(found.parts.last(), Some(&GAME_CURVE));
        assert_eq!(found.lost_curves, []);
        assert!(!found.is_hub_missing);
        assert_eq!(headset.take_writes(), []);
        let state = run.restore(RestoreTask::Restore);

        assert_eq!(state, RestoreState::Restored(found.parts));
        assert_eq!(headset.values(), before);
        let writes = headset.take_writes();
        let is_light = |it: &(u16, i16)| *it == (KEYS_HUB[0], 51);
        let light = writes.iter().position(is_light).unwrap();
        // The curve: every band of the preset differs from it.
        let curve = &writes[light + 1..];
        assert_eq!(curve.len(), 10);
        assert!(curve.iter().all(|(key, _)| *key > KEY_GAME));
        assert_eq!(run.compare(), Comparison::default());
        assert_eq!(run.failures, []);
    }

    #[test]
    fn setting_that_the_equalizer_switches_off_is_on_again_at_the_end() {
        for (preset, is_on) in [(0, false), (0, true), (1, false), (1, true)] {
            let headset = FakeHeadset::new();
            if preset > 0 {
                headset.set(KEY_GAME, preset);
            }
            headset.set(KEY_HEARING, 1);
            let before = headset.values();
            let name = format!("hearing-{preset}-{is_on}");
            let mut run = Run::with_backup(&name, &headset);
            run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
            assert_eq!(headset.values()[&KEY_HEARING], 0);
            // It can be the same as in the backup when it is compared.
            headset.set(KEY_HEARING, i16::from(is_on));
            run.compare();

            let state = run.restore(RestoreTask::Restore);

            assert!(matches!(state, RestoreState::Restored(_)), "{state:?}");
            assert_eq!(headset.values(), before, "{preset} {is_on}");
        }
    }

    #[test]
    fn curve_of_the_backup_takes_the_place_of_the_kept_one() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("curve", &headset);
        // Another curve, which a preset then overwrites.
        headset.set(0x1220, -20);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        assert!(run.settings_file().contains("custom_curve.game = -20,45,"));

        assert_eq!(run.compare().lost_curves, [Equalizer::Game]);
        let state = run.restore(RestoreTask::Restore);

        assert!(matches!(state, RestoreState::Restored(_)), "{state:?}");
        assert_eq!(headset.values()[&0x1220], 60);
        let file = run.settings_file();
        assert!(file.contains("custom_curve.game = 60,45,"), "{file}");
        assert!(!file.contains("unfinished"), "{file}");
    }

    #[test]
    fn curve_of_a_backup_is_in_use() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("in-use", &headset);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        let unused = "custom_curve.game.in_use = no";
        assert!(run.settings_file().contains(unused));
        run.compare();

        let state = run.restore(RestoreTask::Restore);

        assert!(matches!(state, RestoreState::Restored(_)), "{state:?}");
        let file = run.settings_file();
        assert!(!file.contains(unused), "{file}");
    }

    #[test]
    fn curve_saved_while_the_backup_is_busy_waits_and_never_replaces_the_restored_one() {
        for (task, saved) in [
            (RestoreTask::Compare, "-20,10,"),
            (RestoreTask::Restore, "60,45,"),
        ] {
            let headset = FakeHeadset::new();
            let mut run = Run::with_backup("busy", &headset);
            run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
            let band = HeadsetSetting::EqualizerBand {
                equalizer: Equalizer::Game,
                band: Band::all().next().unwrap(),
                gain: Gain::new(-20).unwrap(),
                frequency_hz: None,
            };
            run.apply(band);
            assert_eq!(run.view().changed_presets, [Equalizer::Game]);
            if task == RestoreTask::Restore {
                run.compare();
            }

            run.send(Command::Restore { device: KEY, task });
            assert!(matches!(
                run.state(),
                RestoreState::Comparing | RestoreState::Restoring { .. }
            ));
            run.send(Command::SaveCurve(KEY, Equalizer::Game));

            let file = run.settings_file();
            let curve = format!("custom_curve.game = {saved}");
            assert!(file.contains(&curve), "{task:?} {file}");
        }
    }

    #[test]
    fn curve_that_breaks_off_is_marked_and_finished_by_the_next_try() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("half", &headset);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        assert_eq!(run.compare().parts, [MONITORING, GAME_CURVE]);
        headset.take_writes();
        // The setting and two of the bands.
        lock(&headset.0).writes_left = Some(3);

        let state = run.restore(RestoreTask::Restore);

        assert_eq!(missing_of(&state), [GAME_CURVE]);
        // The mark was in the file before the first band.
        let files = std::mem::take(&mut lock(&headset.0).file_at_write);
        let marked = "custom_curve.game.unfinished = yes";
        assert!(!files[files.len() - 3].contains(marked));
        assert!(files[files.len() - 2].contains(marked));
        headset.switch_on();
        run.wait();

        // Nobody can tell the part of the curve in the headset from a new one.
        let found = run.try_again();
        assert_eq!(found.parts, [GAME_CURVE]);
        assert_eq!(found.lost_curves, [Equalizer::Game]);
        let state = run.restore(RestoreTask::Restore);

        assert_eq!(state, RestoreState::Restored(vec![GAME_CURVE]));
        assert_eq!(headset.values()[&0x1220], 60);
        assert!(!run.settings_file().contains("unfinished"));
    }

    #[test]
    fn curve_made_after_a_failure_is_told_before_it_is_replaced() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("anew", &headset);
        assert_eq!(run.compare().parts, [MONITORING]);
        lock(&headset.0).is_off = true;
        let state = run.restore(RestoreTask::Restore);
        assert_eq!(missing_of(&state), [MONITORING]);
        headset.switch_on();
        run.wait();
        headset.set(0x1220, -20);
        headset.take_writes();

        let found = run.try_again();

        assert_eq!(found.parts, [MONITORING, GAME_CURVE]);
        assert_eq!(found.lost_curves, [Equalizer::Game]);
        assert_eq!(headset.take_writes(), []);
    }

    #[test]
    fn curve_changed_since_the_comparison_stays() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("changed", &headset);
        // The kept curve is lost, and that is told, but not the one that comes later.
        headset.set(0x1220, 10);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        let found = run.compare();
        assert_eq!(found.parts, [MONITORING, GAME_CURVE]);
        assert_eq!(found.lost_curves, [Equalizer::Game]);
        // With the write of the first part.
        lock(&headset.0).meanwhile = Some((0x1220, -20));
        headset.take_writes();

        let state = run.restore(RestoreTask::Restore);

        let RestoreState::Failed(failure) = &state else {
            panic!("{state:?}");
        };
        assert_eq!(failure.missing, [GAME_CURVE]);
        assert_eq!(failure.problem, RestoreProblem::CurveChanged);
        assert_eq!(headset.take_writes(), [(KEY_MONITORING, 30)]);
        assert!(run.settings_file().contains("custom_curve.game = 10,45,"));
    }

    #[test]
    fn curve_without_an_answer_before_it_leaves_the_kept_one() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("silent", &headset);
        headset.set(0x1220, -20);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        assert_eq!(run.compare().parts, [MONITORING, GAME_CURVE]);
        lock(&headset.0).writes_left = Some(1);

        let state = run.restore(RestoreTask::Restore);

        assert_eq!(missing_of(&state), [GAME_CURVE]);
        let file = run.settings_file();
        assert!(file.contains("custom_curve.game = -20,45,"), "{file}");
        assert!(!file.contains("unfinished"), "{file}");
    }

    #[test]
    fn check_without_an_answer_is_told_and_another_change_is_put_right() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("check", &headset);
        run.compare();
        lock(&headset.0).writes_left = Some(1);
        let state = run.restore(RestoreTask::Restore);
        let RestoreState::Failed(failure) = &state else {
            panic!("{state:?}");
        };
        assert_eq!(failure.restored, [MONITORING]);
        assert_eq!(failure.missing, []);
        headset.switch_on();
        run.wait();

        headset.set(KEY_MONITORING, 50);
        run.compare();
        lock(&headset.0).meanwhile = Some((KEY_WHEEL, 1));
        let state = run.restore(RestoreTask::Restore);

        assert_eq!(state, RestoreState::Restored(vec![MONITORING, WHEEL]));
        assert_eq!(headset.values()[&KEY_WHEEL], 2);
    }

    #[test]
    fn curve_that_was_not_kept_is_told_also_without_a_second_check() {
        let headset = FakeHeadset::new();
        headset.set(KEY_HEARING, 1);
        let mut run = Run::with_backup("second-check", &headset);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        headset.set(KEY_HEARING, 1);
        assert_eq!(run.compare().parts, [MONITORING, GAME_CURVE]);
        // The monitoring, ten bands and the setting that they switched off.
        lock(&headset.0).writes_left = Some(12);
        lock(&headset.0).forgets = Some(0x12B0);

        let state = run.restore(RestoreTask::Restore);

        let RestoreState::Failed(failure) = &state else {
            panic!("{state:?}");
        };
        assert_eq!(headset.values()[&KEY_HEARING], 1);
        assert_eq!(failure.missing, [GAME_CURVE]);
        assert_eq!(failure.problem, RestoreProblem::NotKept);
    }

    #[test]
    fn comparison_is_forgotten_when_the_headset_was_away() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("away", &headset);
        run.compare();
        lock(&headset.0).is_off = true;
        run.wait();
        assert_eq!(run.view().connection, None);
        assert_eq!(run.state(), RestoreState::Compared);

        headset.switch_on();
        run.wait();

        assert!(run.view().connection.is_some());
        assert_eq!(run.state(), RestoreState::Idle);
    }

    #[test]
    fn part_that_the_headset_does_not_keep_is_told_and_can_be_tried_again() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("forgets", &headset);
        headset.set(KEY_WHEEL, 1);
        assert_eq!(run.compare().parts, [MONITORING, WHEEL]);
        lock(&headset.0).forgets = Some(KEY_WHEEL);

        let state = run.restore(RestoreTask::Restore);

        assert_eq!(
            state,
            RestoreState::Failed(RestoreFailure {
                restored: vec![MONITORING],
                missing: vec![WHEEL],
                problem: RestoreProblem::NotKept,
            })
        );
        lock(&headset.0).forgets = None;
        assert_eq!(run.try_again().parts, [WHEEL]);
        let state = run.restore(RestoreTask::Restore);
        assert_eq!(state, RestoreState::Restored(vec![WHEEL]));
    }

    #[test]
    fn lights_without_their_hub_stay_and_are_not_written() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("hub", &headset);
        lock(&headset.0).has_no_hub = true;

        let found = run.compare();

        assert!(found.is_hub_missing);
        assert_eq!(found.parts, [MONITORING]);
        assert_eq!(found.left_out, [FIRST_LIGHT, SECOND_LIGHT]);
        let state = run.restore(RestoreTask::Restore);
        assert_eq!(state, RestoreState::Restored(vec![MONITORING]));
        assert_eq!(headset.take_writes(), [(KEY_MONITORING, 30)]);
        // The notes stay.
        assert!(run.view().restore.as_ref().unwrap().found.is_hub_missing);
    }

    #[test]
    fn lights_of_the_hub_stay_after_a_move_to_the_small_transmitter() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("small", &headset);
        lock(&headset.0).is_small = true;

        let found = run.compare();

        assert_eq!(found.left_out, [FIRST_LIGHT, SECOND_LIGHT]);
        run.restore(RestoreTask::Restore);
        assert_eq!(headset.take_writes(), [(KEY_MONITORING, 30)]);
        let is_light =
            |it: &Setting| matches!(it, Setting::Headset(HeadsetSetting::HubLight { .. }));
        assert!(!run.view().settings.iter().any(is_light));
    }

    #[test]
    fn backup_from_the_small_transmitter_lets_the_lights_be_changed_later() {
        let headset = FakeHeadset::new();
        lock(&headset.0).is_small = true;
        let mut run = Run::with_backup("small-first", &headset);
        assert!(!run.backup_file().unwrap().contains("\n401 "));
        // It is switched off and on while the small transmitter is unplugged.
        lock(&headset.0).is_off = true;
        run.wait();
        lock(&headset.0).is_small = false;
        headset.switch_on();
        run.wait();
        run.apply(HeadsetSetting::HubLight {
            light: HubLight::First,
            level: Level::new(20).unwrap(),
        });

        assert_eq!(headset.take_writes(), [(KEYS_HUB[0], 20)]);
        let found = run.compare();

        assert_eq!(found.parts, [MONITORING]);
        assert!(!found.is_hub_missing);
    }

    #[test]
    fn own_preset_of_the_headset_comes_back_as_a_curve() {
        let headset = FakeHeadset::new();
        // Choosing it changes no band here.
        lock(&headset.0).values.insert(KEY_GAME, 16);
        let mut run = Run::with_backup("slot", &headset);
        run.apply(HeadsetSetting::GamePreset(GamePreset::Bass));
        assert_eq!(run.compare().parts, [MONITORING, GAME_CURVE]);

        let state = run.restore(RestoreTask::Restore);

        assert!(matches!(state, RestoreState::Restored(_)), "{state:?}");
        assert_eq!(headset.values()[&KEY_GAME], 0);
        assert_eq!(headset.values()[&0x1220], 60);
    }

    #[test]
    fn preset_in_the_backup_comes_back_without_its_bands() {
        let headset = FakeHeadset::new();
        headset.set(KEY_GAME, 1);
        let mut run = Run::with_backup("preset", &headset);
        headset.set(0x1220, 35);
        headset.take_writes();
        assert_eq!(run.compare().parts, [MONITORING, GAME_PRESET]);

        let state = run.restore(RestoreTask::Restore);

        assert!(matches!(state, RestoreState::Restored(_)), "{state:?}");
        let writes = headset.take_writes();
        assert_eq!(writes, [(KEY_MONITORING, 30), (KEY_GAME, 1)]);
        // A curve that the user made meanwhile can be chosen again.
        assert!(run.settings_file().contains("custom_curve.game = 35,"));
    }

    #[test]
    fn first_change_needs_a_whole_backup_and_one_lost_answer_is_asked_for_again() {
        for (misses, is_sent) in [(2, true), (200, false)] {
            let headset = FakeHeadset::new();
            let mut run = Run::start(&format!("lost-{misses}"), &headset, "");
            lock(&headset.0).misses = misses;

            run.apply(HeadsetSetting::MicMonitoring(Level::new(50).unwrap()));

            assert_eq!(headset.take_writes().len(), usize::from(is_sent));
            assert_eq!(run.backup_file().is_some(), is_sent);
            assert_eq!(run.failures.is_empty(), is_sent);
        }
    }

    #[test]
    fn connecting_and_comparing_write_nothing() {
        let headset = FakeHeadset::new();
        let mut run = Run::start("quiet", &headset, "");
        assert_eq!(
            run.view().restore.as_ref().unwrap().backup,
            BackupState::Missing
        );
        run.restore(RestoreTask::Compare);
        run.restore(RestoreTask::Restore);
        assert_eq!(headset.take_writes(), []);
        assert_eq!(run.backup_file(), None);
    }

    #[test]
    fn headset_that_is_off_is_not_compared() {
        let headset = FakeHeadset::new();
        let mut run = Run::with_backup("off", &headset);
        lock(&headset.0).is_off = true;

        let state = run.restore(RestoreTask::Compare);

        let RestoreState::Failed(failure) = state else {
            panic!("{state:?}");
        };
        assert_eq!(failure.missing, []);
        assert_eq!(headset.take_writes(), []);
    }
}
