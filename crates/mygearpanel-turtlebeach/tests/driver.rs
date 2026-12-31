//! Driver tests for [`TurtleBeachHeadset`] with a simulated headset.

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, VecDeque};
    use std::rc::Rc;
    use std::time::Duration;

    use mygearpanel_core::{
        Backup, BackupContents, Band, Battery, Device, Equalizer, Error, FirmwarePart, Gain,
        GamePreset, HeadsetSetting, HeadsetSettingKind, HubLight, Level, MockTransport, Result,
        Setting, SettingKind, SpareBattery, Transport, WaitHandle,
    };
    use mygearpanel_turtlebeach::{MODELS, TurtleBeachHeadset, find_headsets_noting};

    /// Bytes of a frame that one input report carries.
    const PAYLOAD_LEN: usize = 59;

    /// How the simulated headset behaves.
    #[derive(Clone, Copy, Default, PartialEq)]
    enum State {
        #[default]
        Ready,
        /// It is switched off, so nothing is answered.
        Off,
        /// It refuses every write.
        Refuses,
        /// Its transmitter was unplugged.
        Unplugged,
    }

    /// A headset as `docs/protocols/turtle-beach.md` describes it: it answers
    /// requests, but hands out its reports only when it is asked.
    #[derive(Default)]
    struct Headset {
        /// The content of every record, by its name.
        records: BTreeMap<String, String>,
        /// Reports waiting to be asked for.
        reports: VecDeque<Vec<u8>>,
        /// The requests received: the name of a record, or the JSON of a write.
        requests: Vec<String>,
        /// The notification that follows the next write or answered read.
        notification: Option<String>,
        state: State,
        /// The records whose requests it leaves without an answer.
        unanswered: Vec<&'static str>,
        /// After how many writes it is switched off, if it is.
        writes_left: Option<u32>,
        /// How often it was asked for a report.
        asks: u32,
        /// Whether it was switched on and got no request yet.
        switched_on: bool,
    }

    #[derive(Clone, Default)]
    struct Link(Rc<RefCell<Headset>>);

    impl Link {
        /// Returns a headset with the records of the capture.
        fn new() -> Self {
            let link = Self::default();
            // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, records
            for (name, values) in [
                (
                    "GSI",
                    r#""220":"xx","240":"99","250":"0","280":"1","2e0":"1""#,
                ),
                ("Mic", r#""600":"0","610":"100","620":"0""#),
                (
                    "SAF",
                    r#""700":"0","710":"0","720":"0","730":"0","740":"70","750":"0","760":"100""#,
                ),
                ("Enc", r#""a00":"1","a10":"2","a20":"2","a30":"50""#),
                ("Btn", r#""b20":"0""#),
                ("AQG", r#""1210":"1","1220":"0","1230":"0","1240":"0""#),
                ("AQM", r#""1310":"1","1320":"0","1330":"0""#),
                (
                    "TX1",
                    r#""400":{"info":["2","17","0","100","1","","2287"],"control":["0","51","100"]}"#,
                ),
            ] {
                link.set_record(name, values);
            }
            link
        }

        fn set_record(&self, name: &str, values: &str) {
            self.0.borrow_mut().records.insert(
                name.to_owned(),
                format!(r#"{{"OR":"{name}","KVP":{{{values}}}}}"#),
            );
        }

        fn driver(&self) -> TurtleBeachHeadset<Self> {
            TurtleBeachHeadset::new(self.clone(), &MODELS[0], 0x2287)
        }

        /// Queues a notification with `values` of the record `name`.
        fn notify(&self, name: &str, values: &str) {
            let content = format!(r#"{{"UP":"{name}","KVP":{{{values}}}}}"#);
            self.0.borrow_mut().queue(0x58, 0x45, &[0, 9, 9], &content);
        }

        fn take_requests(&self) -> Vec<String> {
            std::mem::take(&mut self.0.borrow_mut().requests)
        }
    }

    impl Headset {
        /// Queues a message as reports. `ids` is the message ID and the token.
        fn queue(&mut self, first: u8, code: u8, ids: &[u8], content: &str) {
            let mut message = vec![first & 0xF0 | u8::try_from(ids.len() - 2).unwrap(), code];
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
            for part in frame.chunks(PAYLOAD_LEN) {
                self.reports.push_back(part.to_vec());
            }
        }

        /// Answers one output report.
        fn receive(&mut self, report: &[u8]) {
            self.switched_on = false;
            let message = &report[9..5 + 2 + usize::from(report[5])];
            let ids = &message[2..12];
            if message[1] == 0x01 {
                let name = name_in(message);
                self.requests.push(name.clone());
                let is_silent = matches!(self.state, State::Off | State::Unplugged);
                if !is_silent && !self.unanswered.contains(&name.as_str()) {
                    match self.records.get(&name).cloned() {
                        Some(content) => self.queue(0x68, 0x45, ids, &content),
                        None => self.queue(0x68, 0x84, ids, ""),
                    }
                    if let Some(content) = self.notification.take() {
                        self.queue(0x58, 0x45, &[0, 9, 9], &content);
                    }
                }
                return;
            }
            self.requests
                .push(String::from_utf8(message[21..].to_vec()).unwrap());
            if let Some(left) = self.writes_left.as_mut() {
                match left.checked_sub(1) {
                    Some(fewer) => *left = fewer,
                    None => self.state = State::Off,
                }
            }
            if self.state == State::Off {
                return;
            }
            let code = if self.state == State::Refuses {
                0x80
            } else {
                0x43
            };
            self.queue(0x68, code, ids, "");
            if let Some(content) = self.notification.take() {
                self.queue(0x58, 0x45, &[0, 9, 9], &content);
            }
        }
    }

    /// Returns the name of the record that a request reads and observes.
    fn name_in(message: &[u8]) -> String {
        assert_eq!(message[12..15], [0x61, 0x00, 0x53], "not observed");
        String::from_utf8(message[15..18].to_vec()).unwrap()
    }

    /// Returns the value of a place for a transmitter with the product ID `id`.
    fn place(key: &str, battery: &str, id: &str) -> String {
        format!(
            r#""{key}":{{"info":["1","17","02:00:00:00:00:01","{battery}","1","","{id}"],"control":["0","51","100"]}}"#
        )
    }

    /// Returns a headset that tells its version `own` and that of its `transmitter`, with
    /// made-up numbers in place of what else the records hold.
    fn link_with_versions(own: &str, transmitter: &str) -> Link {
        let link = Link::new();
        link.set_record("Inf", &info_record(own));
        link.set_record("TX1", &hub_record(transmitter));
        link
    }

    // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Firmware versions
    fn info_record(version: &str) -> String {
        format!(
            r#""100":"10F5","110":"2289","120":"00112233","130":"{version}","140":"1","150":"1""#
        )
    }

    // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Firmware versions
    fn hub_record(version: &str) -> String {
        format!(
            r#""400":{{"info":["2","17","02:00:00:00:00:01","100","1","10F5","2287","{version}"],"control":["0","51","100"]}}"#
        )
    }

    /// Returns the versions that `headset` tells now, each with its part.
    fn versions(headset: &mut TurtleBeachHeadset<Link>) -> Vec<(FirmwarePart, String)> {
        let told = headset.firmware().unwrap();
        told.into_iter().map(|it| (it.part, it.version)).collect()
    }

    fn own(version: &str) -> (FirmwarePart, String) {
        (FirmwarePart::Device, version.to_owned())
    }

    fn of_transmitter(version: &str) -> (FirmwarePart, String) {
        (FirmwarePart::Receiver, version.to_owned())
    }

    impl Transport for Link {
        fn write(&mut self, report: &[u8]) -> Result<()> {
            self.0.borrow_mut().receive(report);
            Ok(())
        }

        fn read(&mut self, _buf: &mut [u8], _timeout: Duration) -> Result<usize> {
            if self.0.borrow().state == State::Unplugged {
                return Err(Error::Disconnected);
            }
            Err(Error::Timeout)
        }

        fn ask_input_report(&mut self, buf: &mut [u8]) -> Result<usize> {
            self.0.borrow_mut().asks += 1;
            assert_eq!(buf[0], 0x07);
            let mut headset = self.0.borrow_mut();
            let part = headset.reports.pop_front().unwrap_or_default();
            buf[1] = u8::try_from(part.len()).unwrap();
            buf[2] = if headset.switched_on { 0x80 } else { 0 };
            buf[3..3 + part.len()].copy_from_slice(&part);
            Ok(buf.len())
        }

        fn wait_handles(&self) -> Vec<WaitHandle> {
            vec![WaitHandle(7)]
        }
    }

    fn level(percent: u8) -> Level {
        Level::new(percent).unwrap()
    }

    fn first_band() -> Band {
        Band::all().next().unwrap()
    }

    fn first_band_gain(tenths: i8) -> HeadsetSetting {
        HeadsetSetting::EqualizerBand {
            equalizer: Equalizer::Game,
            band: first_band(),
            gain: Gain::new(tenths).unwrap(),
            frequency_hz: None,
        }
    }

    fn read(headset: &mut TurtleBeachHeadset<Link>, kind: HeadsetSettingKind) -> HeadsetSetting {
        match headset.read(SettingKind::Headset(kind)).unwrap().unwrap() {
            Setting::Headset(setting) => setting,
            other => unreachable!("{other:?}"),
        }
    }

    #[test]
    fn find_headsets_sends_nothing() {
        let link = Link::new();

        let found = find_headsets_noting(0x2287, || Ok(link.clone()), |_| false, |_| {});

        assert_eq!(found.len(), 1);
        assert!(found[0].must_be_asked());
        assert!(found[0].tells_firmware());
        assert!(found[0].keeps_settings());
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    #[test]
    fn find_headsets_leaves_out_skipped_and_failed() {
        let mut notes = Vec::new();
        let open = || Ok(Link::new());
        let fail = || -> Result<Link> { Err(Error::Timeout) };
        let skip = |id| id == 0x2287;

        for transmitter in [0x2287, 0x2288] {
            let found = find_headsets_noting(transmitter, open, skip, |_| {});
            assert!(found.is_empty());
        }
        let failed = find_headsets_noting(0x2288, fail, |_| false, |note| notes.push(note));
        assert!(failed.is_empty());
        assert_eq!(notes, ["probe of 2288: open failed: timed out"]);
    }

    #[test]
    fn small_transmitter_gives_the_same_headset_without_lights() {
        let link = whole_link(1, [0; 10]);
        link.set_record(
            "TX1",
            r#""400":{"info":["2","33","0","0","1","","2288"],"control":["0","100","100"]}"#,
        );
        let model = &MODELS[0];
        let mut headset = TurtleBeachHeadset::new(link.clone(), model, 0x2288);

        assert_eq!(headset.info(), link.driver().info());
        assert!(headset.answers_one_computer());
        assert_eq!(headset.take_notes(), ["through transmitter 10F5:2288"]);
        let backup = headset.backup().unwrap().unwrap();
        assert!(!backup.contains("\n401 ") && !backup.contains("\n402 "));
        let light = SettingKind::Headset(HeadsetSettingKind::HubLight(HubLight::First));
        assert_eq!(headset.read(light).unwrap(), None);
    }

    #[test]
    fn spare_battery_of_the_hub_that_answers_needs_no_other_record() {
        let link = Link::new();
        link.set_record("TX1", &place("400", "85", "2287"));
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.take_requests();

        let spare = headset.spare_battery().unwrap();

        assert_eq!(spare, Some(SpareBattery::Charge(level(85))));
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    #[test]
    fn spare_battery_is_that_of_the_hub_in_another_place() {
        let link = Link::new();
        link.set_record("TX1", &place("400", "0", "2288"));
        link.set_record("TX2", &place("420", "100", "2287"));
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.take_requests();

        let first = headset.spare_battery().unwrap();
        assert_eq!(link.take_requests(), ["TX2", "TX3", "TX4"]);
        link.notify("TX2", &place("420", "255", "2287"));
        headset.take_changes().unwrap();
        let taken_out = headset.spare_battery().unwrap();
        // The headset has paired another transmitter in its place.
        link.notify("TX2", &place("420", "0", "2288"));
        headset.take_changes().unwrap();
        let replaced = headset.spare_battery().unwrap();

        assert_eq!(first, Some(SpareBattery::Charge(level(100))));
        assert_eq!(taken_out, Some(SpareBattery::Empty));
        assert_eq!(replaced, None);
        // The places are read once, their changes are told.
        assert_eq!(link.take_requests(), Vec::<String>::new());
        headset.refresh().unwrap();
        link.take_requests();
        headset.spare_battery().unwrap();
        assert_eq!(link.take_requests(), ["TX2", "TX3", "TX4"]);
    }

    #[test]
    fn spare_battery_that_the_headset_does_not_tell_is_none_or_an_error() {
        let link = Link::new();
        link.set_record("TX1", &place("400", "0", "2288"));
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.0.borrow_mut().state = State::Off;
        assert!(matches!(headset.spare_battery(), Err(Error::Timeout)));
        link.0.borrow_mut().state = State::Unplugged;
        assert!(matches!(headset.spare_battery(), Err(Error::Disconnected)));
        link.0.borrow_mut().state = State::Ready;
        assert_eq!(headset.spare_battery().unwrap(), None);
    }

    #[test]
    fn lights_go_when_the_hub_does_not_answer_any_more() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        let kind = SettingKind::Headset(HeadsetSettingKind::HubLight(HubLight::First));
        assert!(headset.read(kind).unwrap().is_some());

        link.notify("TX1", &place("400", "0", "2288"));
        headset.take_changes().unwrap();
        link.take_requests();

        assert_eq!(headset.read(kind).unwrap(), None);
        let setting = Setting::Headset(HeadsetSetting::HubLight {
            light: HubLight::First,
            level: level(10),
        });
        let refused = headset.apply(setting);
        assert!(matches!(refused, Err(Error::UnsupportedSetting(_))));
        assert_eq!(link.take_requests(), Vec::<String>::new());
        assert_eq!(headset.read(kind).unwrap(), None);
    }

    #[test]
    fn spare_battery_without_an_answer_leaves_the_next_question_its_time() {
        let link = Link::new();
        link.set_record("TX1", &place("400", "0", "2288"));
        let mut headset = link.driver();
        headset.refresh().unwrap();
        let asks_until_off = |headset: &mut TurtleBeachHeadset<Link>| {
            let before = link.0.borrow().asks;
            assert!(matches!(headset.battery(), Err(Error::Timeout)));
            link.0.borrow().asks - before
        };
        link.0.borrow_mut().state = State::Off;

        assert!(headset.spare_battery().is_err());

        let first = asks_until_off(&mut headset);
        let later = asks_until_off(&mut headset);
        assert!(first > later, "{first} and {later}");
    }

    #[test]
    fn failed_refresh_keeps_the_spare_battery() {
        let link = Link::new();
        link.set_record("TX1", &place("400", "85", "2287"));
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.0.borrow_mut().state = State::Off;
        assert!(headset.refresh().is_err());
        link.0.borrow_mut().state = State::Ready;
        link.take_requests();

        let spare = headset.spare_battery().unwrap();

        assert_eq!(spare, Some(SpareBattery::Charge(level(85))));
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    #[test]
    fn errors_and_notes_hold_no_text_of_the_headset() {
        let link = Link::new();
        link.set_record("GSI", r#""220":"SECRET""#);
        link.set_record(
            "TX1",
            r#""400":{"info":["2","SECRET","SECRET"],"control":"SECRET"}"#,
        );
        let mut headset = link.driver();
        headset.refresh().unwrap();

        let error = headset.battery().unwrap_err();
        let backup = headset.backup();

        let told = format!("{error} {error:?} {backup:?} {:?}", headset.take_notes());
        assert!(!told.contains("SECRET"), "{told}");
    }

    #[test]
    fn firmware_is_that_of_the_headset_and_of_the_transmitter_that_answers() {
        let link = link_with_versions("4.107.703.0", "4.107.702.0");
        let mut headset = link.driver();

        let told = versions(&mut headset);

        assert_eq!(told, [own("4.107.703"), of_transmitter("4.107.702")]);
        assert_eq!(link.take_requests(), ["Inf", "TX1"]);
    }

    #[test]
    fn firmware_of_the_small_transmitter_is_told_too() {
        let link = link_with_versions("4.107.703.0", "");
        let small = hub_record("4.100.5.1").replace("2287", "2288");
        link.set_record("TX1", &small);

        let told = versions(&mut link.driver());

        assert_eq!(told, [own("4.107.703"), of_transmitter("4.100.5.1")]);
    }

    #[test]
    fn firmware_without_one_answer_has_the_other_version() {
        for (missing, rest) in [
            ("Inf", of_transmitter("4.107.702")),
            ("TX1", own("4.107.703")),
        ] {
            let refused = link_with_versions("4.107.703.0", "4.107.702.0");
            refused.0.borrow_mut().records.remove(missing);
            let silent = link_with_versions("4.107.703.0", "4.107.702.0");
            silent.0.borrow_mut().unanswered.push(missing);

            let expected = [rest];
            for link in [refused, silent] {
                assert_eq!(versions(&mut link.driver()), expected, "{missing}");
            }
        }
    }

    #[test]
    fn firmware_never_tells_a_version_of_an_earlier_read() {
        let link = link_with_versions("4.107.703.0", "4.107.702.0");
        let mut headset = link.driver();
        assert_eq!(versions(&mut headset).len(), 2);

        link.0.borrow_mut().unanswered.push("Inf");
        assert_eq!(versions(&mut headset), [of_transmitter("4.107.702")]);

        // A notification from before still waits, and the answer tells none.
        link.0.borrow_mut().unanswered.clear();
        link.notify("TX1", &hub_record("4.107.702.0"));
        link.set_record("TX1", &hub_record(""));
        assert_eq!(versions(&mut headset), [own("4.107.703")]);

        link.notify("TX1", &hub_record("4.107.702.0"));
        link.0.borrow_mut().state = State::Off;
        assert!(matches!(headset.firmware(), Err(Error::Timeout)));
    }

    #[test]
    fn firmware_told_twice_counts_once_as_it_was_told_last() {
        let link = link_with_versions("4.107.703.0", "4.107.702.0");
        // It comes between the two answers.
        let notification = format!(r#"{{"UP":"TX1","KVP":{{{}}}}}"#, hub_record("4.107.701.0"));
        link.0.borrow_mut().notification = Some(notification);

        let told = versions(&mut link.driver());

        assert_eq!(told, [own("4.107.703"), of_transmitter("4.107.702")]);
    }

    #[test]
    fn firmware_that_is_no_version_is_not_told() {
        for text in ["", "SECRET", "4.107.beta"] {
            let told = versions(&mut link_with_versions(text, text).driver());

            assert_eq!(told, [], "{text}");
        }
    }

    #[test]
    fn firmware_of_a_headset_that_is_off_or_unplugged_is_an_error() {
        let link = link_with_versions("4.107.703.0", "4.107.702.0");
        let mut headset = link.driver();

        link.0.borrow_mut().state = State::Off;
        assert!(matches!(headset.firmware(), Err(Error::Timeout)));
        link.0.borrow_mut().state = State::Unplugged;
        assert!(matches!(headset.firmware(), Err(Error::Disconnected)));
    }

    #[test]
    fn firmware_without_an_answer_leaves_the_next_question_its_time() {
        let link = link_with_versions("4.107.703.0", "4.107.702.0");
        let mut headset = link.driver();
        let asks_until_off = |headset: &mut TurtleBeachHeadset<Link>| {
            let before = link.0.borrow().asks;
            assert!(matches!(headset.battery(), Err(Error::Timeout)));
            link.0.borrow().asks - before
        };
        link.0.borrow_mut().state = State::Off;

        assert!(headset.firmware().is_err());

        let first = asks_until_off(&mut headset);
        let later = asks_until_off(&mut headset);
        assert!(first > later, "{first} and {later}");

        // One answer is enough to know that it is on again.
        link.0.borrow_mut().state = State::Ready;
        link.0.borrow_mut().unanswered.push("Inf");
        assert_eq!(headset.firmware().unwrap().len(), 1);
        link.0.borrow_mut().state = State::Off;
        assert_eq!(asks_until_off(&mut headset), first);
    }

    #[test]
    fn firmware_read_leaves_the_settings_and_a_write_after_it_alone() {
        let link = link_with_versions("4.107.703.0", "4.107.702.0");
        let mut headset = link.driver();
        headset.refresh().unwrap();
        let kinds = headset.supported_settings().to_vec();
        let settings = |headset: &mut TurtleBeachHeadset<Link>| -> Vec<Option<Setting>> {
            let read = kinds.iter().map(|&kind| headset.read(kind).unwrap());
            read.collect()
        };
        let before = settings(&mut headset);
        link.0.borrow_mut().unanswered.push("Inf");
        link.take_requests();

        headset.firmware().unwrap();

        assert_eq!(settings(&mut headset), before);
        assert!(!headset.take_changes().unwrap());
        let setting = HeadsetSetting::MicMonitoring(level(30));
        headset.apply(Setting::Headset(setting)).unwrap();
        assert_eq!(link.take_requests(), ["Inf", "TX1", r#"{"0x620":"30"}"#]);
        let kind = HeadsetSettingKind::MicMonitoring;
        assert_eq!(read(&mut headset, kind), setting);
    }

    #[test]
    fn firmware_notes_and_errors_hold_nothing_else_of_the_records() {
        let link = link_with_versions("4.107.703.0", "4.107.702.0");
        let mut headset = link.driver();

        let told = headset.firmware();
        link.0.borrow_mut().unanswered = vec!["Inf", "TX1"];
        let failed = headset.firmware();

        let text = format!("{told:?} {failed:?} {:?}", headset.take_notes());
        for private in ["00112233", "02:00:00", "2289"] {
            assert!(!text.contains(private), "{text}");
        }
    }

    #[test]
    fn refresh_reads_every_record_once() {
        let link = Link::new();
        let mut headset = link.driver();

        headset.refresh().unwrap();

        let mut requests = link.take_requests();
        requests.sort_unstable();
        assert_eq!(
            requests,
            ["AQG", "AQM", "Btn", "Enc", "GSI", "Mic", "SAF", "TX1"]
        );
        assert_eq!(
            read(&mut headset, HeadsetSettingKind::HearingBoostLevel),
            HeadsetSetting::HearingBoostLevel(level(70))
        );
        assert_eq!(
            read(&mut headset, HeadsetSettingKind::HubLight(HubLight::First)),
            HeadsetSetting::HubLight {
                light: HubLight::First,
                level: level(51)
            }
        );
        // Reading after a refresh asks for nothing, also when the headset did
        // not send the value.
        let kind = HeadsetSettingKind::EqualizerBand(Equalizer::Mic, Band::all().last().unwrap());
        assert_eq!(headset.read(SettingKind::Headset(kind)).unwrap(), None);
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    #[test]
    fn refresh_without_one_record_reads_the_others() {
        let link = Link::new();
        link.0.borrow_mut().records.remove("TX1");
        let mut headset = link.driver();

        headset.refresh().unwrap();

        assert_eq!(
            read(&mut headset, HeadsetSettingKind::GamePreset),
            HeadsetSetting::GamePreset(GamePreset::Signature)
        );
    }

    #[test]
    fn headset_that_is_off_times_out() {
        let link = Link::new();
        link.0.borrow_mut().state = State::Off;

        let battery = link.driver().battery();
        let refresh = link.driver().refresh();

        assert!(matches!(battery, Err(Error::Timeout)), "{battery:?}");
        assert!(matches!(refresh, Err(Error::Timeout)), "{refresh:?}");
    }

    #[test]
    fn read_without_refresh_asks_for_one_record() {
        let link = Link::new();

        let setting = read(&mut link.driver(), HeadsetSettingKind::MicSensitivity);

        assert_eq!(setting, HeadsetSetting::MicSensitivity(level(100)));
        assert_eq!(link.take_requests(), ["Mic"]);
    }

    #[test]
    fn battery_is_read_again_every_time() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.set_record("GSI", r#""240":"98","250":"1""#);

        let battery = headset.battery().unwrap();

        assert_eq!(battery, Some(Battery::new(98, true).unwrap()));
    }

    #[test]
    fn battery_after_lost_reports_is_read() {
        let link = Link::new();
        // The rest of a frame whose start was lost, the start of one whose rest
        // was lost, and a change that waited.
        let lost = [
            b"0\",\"250\":\"0\"}}".to_vec(),
            vec![0x05, 0x5B, 0xFF, 0x01],
        ];
        link.0.borrow_mut().reports.extend(lost);
        link.notify("Mic", r#""620":"30""#);

        let battery = link.driver().battery().unwrap();

        assert_eq!(battery, Some(Battery::new(99, false).unwrap()));
    }

    #[test]
    fn headset_that_is_off_is_asked_briefly_until_it_answers() {
        let link = Link::new();
        let mut headset = link.driver();
        link.0.borrow_mut().state = State::Off;
        let mut asks = || {
            link.0.borrow_mut().asks = 0;
            assert!(matches!(headset.battery(), Err(Error::Timeout)));
            link.0.borrow().asks
        };

        let first = asks();
        let second = asks();

        assert!(first <= 34, "{first}");
        assert!(second <= 18, "{second}");
        link.0.borrow_mut().state = State::Ready;
        assert!(headset.battery().unwrap().is_some());
    }

    #[test]
    fn battery_after_switching_on_is_read() {
        let link = Link::new();
        link.0.borrow_mut().switched_on = true;
        // A frame of another kind waits then.
        let frame = vec![0x05, 0x5D, 0x02, 0x00, 0xAA, 0xBB];
        link.0.borrow_mut().reports.push_back(frame);

        let battery = link.driver().battery().unwrap();

        assert_eq!(battery, Some(Battery::new(99, false).unwrap()));
    }

    #[test]
    fn waiting_notification_changes_the_value() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.notify("Enc", r#""a20":"5""#);
        link.notify("Mic", r#""620":"30""#);

        headset.battery().unwrap();

        assert_eq!(
            read(&mut headset, HeadsetSettingKind::MicMonitoring),
            HeadsetSetting::MicMonitoring(level(30))
        );
    }

    #[test]
    fn mic_muted_is_read_and_followed_but_never_written() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.take_requests();
        assert_eq!(
            read(&mut headset, HeadsetSettingKind::MicMuted),
            HeadsetSetting::MicMuted(false)
        );

        link.notify("Mic", r#""600":"1""#);
        headset.battery().unwrap();
        link.take_requests();
        let muted = read(&mut headset, HeadsetSettingKind::MicMuted);
        let result = headset.apply(Setting::Headset(HeadsetSetting::MicMuted(false)));

        assert_eq!(muted, HeadsetSetting::MicMuted(true));
        assert!(matches!(result, Err(Error::InvalidValue { .. })));
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    #[test]
    fn take_changes_follows_notifications_and_sends_nothing() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.take_requests();
        link.notify("Mic", r#""600":"1""#);
        // The end of this one has not arrived yet.
        link.notify("SAF", r#""700":"1","710":"40","720":"1","730":"2""#);
        let rest = link.0.borrow_mut().reports.pop_back().unwrap();

        assert!(!headset.take_changes().unwrap());
        assert_eq!(
            read(&mut headset, HeadsetSettingKind::MicMuted),
            HeadsetSetting::MicMuted(true)
        );
        link.0.borrow_mut().reports.push_back(rest);
        headset.take_changes().unwrap();

        assert_eq!(
            read(&mut headset, HeadsetSettingKind::NoiseGate),
            HeadsetSetting::NoiseGate(true)
        );
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    #[test]
    fn take_changes_notices_an_answer_to_another_program() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        assert!(!headset.take_changes().unwrap());

        let answer = r#"{"OR":"Btn","KVP":{"b20":"0"}}"#;
        link.0
            .borrow_mut()
            .queue(0x68, 0x45, &[0, 9, 1, 2, 3, 4, 5, 6, 7, 8], answer);

        assert!(headset.take_changes().unwrap());
        assert!(!headset.take_changes().unwrap());
    }

    /// The answer to a request of another program, which takes several
    /// reports.
    fn answer_to_another_program(link: &Link) {
        let content = link.0.borrow().records["SAF"].clone();
        let ids = [0, 9, 1, 2, 3, 4, 5, 6, 7, 8];
        link.0.borrow_mut().queue(0x68, 0x45, &ids, &content);
        assert!(link.0.borrow().reports.len() > 1);
    }

    #[test]
    fn take_changes_with_only_the_start_of_a_foreign_answer_wants_a_new_read() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        assert!(!headset.take_changes().unwrap());

        answer_to_another_program(&link);
        link.0.borrow_mut().reports.truncate(1);

        assert!(headset.take_changes().unwrap());
        assert!(!headset.take_changes().unwrap());
    }

    #[test]
    fn take_changes_without_the_start_of_an_answer_wants_a_new_read() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();

        answer_to_another_program(&link);
        link.0.borrow_mut().reports.pop_front();

        assert!(headset.take_changes().unwrap());
        assert!(!headset.take_changes().unwrap());
    }

    #[test]
    fn take_changes_does_not_mind_a_late_answer_to_the_driver() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();

        let mut ids = vec![0, 9];
        ids.extend_from_slice(&0x4D47_5000_0053_4146_u64.to_le_bytes());
        let content = link.0.borrow().records["SAF"].clone();
        link.0.borrow_mut().queue(0x68, 0x45, &ids, &content);
        let rest = link.0.borrow_mut().reports.split_off(1);

        assert!(!headset.take_changes().unwrap());
        link.0.borrow_mut().reports.extend(rest);
        assert!(!headset.take_changes().unwrap());
    }

    #[test]
    fn take_changes_after_switching_on_wants_a_new_read() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        assert!(!headset.take_changes().unwrap());

        link.0.borrow_mut().switched_on = true;
        assert!(headset.take_changes().unwrap());

        headset.battery().unwrap();
        headset.refresh().unwrap();
        assert!(!headset.take_changes().unwrap());
    }

    #[test]
    fn apply_twice_keeps_the_second_value_when_the_first_notification_is_late() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        for (percent, values) in [(30, r#""620":"30""#), (60, r#""620":"60""#)] {
            link.0.borrow_mut().notification =
                Some(format!(r#"{{"UP":"Mic","KVP":{{{values}}}}}"#));
            let setting = HeadsetSetting::MicMonitoring(level(percent));

            headset.apply(Setting::Headset(setting)).unwrap();

            assert_eq!(
                read(&mut headset, HeadsetSettingKind::MicMonitoring),
                setting
            );
        }
    }

    #[test]
    fn apply_writes_one_value_and_remembers_it() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.take_requests();
        let setting = HeadsetSetting::MicMonitoring(level(30));

        headset.apply(Setting::Headset(setting)).unwrap();

        // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Microphone monitoring, `620` = 30
        assert_eq!(link.take_requests(), [r#"{"0x620":"30"}"#]);
        assert_eq!(
            read(&mut headset, HeadsetSettingKind::MicMonitoring),
            setting
        );
    }

    #[test]
    fn apply_band_shows_the_value_the_headset_took() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.0.borrow_mut().notification =
            Some(r#"{"UP":"AQG","KVP":{"1210":"0","1220":"50","12c0":""}}"#.to_owned());

        link.set_record("AQG", r#""1210":"0","1220":"50""#);

        headset
            .apply(Setting::Headset(first_band_gain(51)))
            .unwrap();

        let kind = HeadsetSettingKind::EqualizerBand(Equalizer::Game, first_band());
        assert_eq!(read(&mut headset, kind), first_band_gain(50));
        assert_eq!(
            read(&mut headset, HeadsetSettingKind::GamePreset),
            HeadsetSetting::GamePreset(GamePreset::Custom)
        );
    }

    #[test]
    fn apply_preset_reads_the_bands_it_changed() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.take_requests();
        link.set_record("AQG", r#""1210":"2","1220":"60""#);

        headset
            .apply(Setting::Headset(HeadsetSetting::GamePreset(
                GamePreset::Bass,
            )))
            .unwrap();

        assert_eq!(link.take_requests(), [r#"{"0x1210":"2"}"#, "AQG"]);
        let kind = HeadsetSettingKind::EqualizerBand(Equalizer::Game, first_band());
        assert_eq!(read(&mut headset, kind), first_band_gain(60));
    }

    #[test]
    fn apply_that_fails_keeps_the_old_value() {
        let link = Link::new();
        let mut headset = link.driver();
        headset.refresh().unwrap();
        let setting = Setting::Headset(HeadsetSetting::MicMonitoring(level(30)));

        link.0.borrow_mut().state = State::Refuses;
        let refused = headset.apply(setting);
        link.0.borrow_mut().state = State::Off;
        let unanswered = headset.apply(setting);

        assert!(matches!(refused, Err(Error::Protocol { .. })));
        assert!(matches!(unanswered, Err(Error::Timeout)));
        assert_eq!(
            read(&mut headset, HeadsetSettingKind::MicMonitoring),
            HeadsetSetting::MicMonitoring(level(0))
        );
    }

    #[test]
    fn apply_custom_preset_or_mouse_setting_sends_nothing() {
        let link = Link::new();
        let mut headset = link.driver();
        let custom = HeadsetSetting::GamePreset(GamePreset::Custom);

        let preset = headset.apply(Setting::Headset(custom));
        let lift_off = headset.apply(Setting::LiftOff(mygearpanel_core::LiftOff::Low));

        assert!(matches!(preset, Err(Error::InvalidValue { .. })));
        assert!(matches!(lift_off, Err(Error::UnsupportedSetting(_))));
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    /// The game equalizer with the preset `preset` and `gains`, as the headset
    /// tells it.
    fn game_record(preset: u8, gains: [i8; 10]) -> String {
        let keys = [
            "1220", "1230", "1240", "1250", "1260", "1270", "1280", "1290", "12a0", "12b0",
        ];
        let bands = keys.iter().zip(gains);
        let bands: Vec<String> = bands
            .map(|(key, gain)| format!(r#","{key}":"{gain}""#))
            .collect();
        let bands = bands.concat();
        format!(r#""1210":"{preset}"{bands}"#)
    }

    #[test]
    fn custom_curve_is_asked_for_anew_and_only_while_no_preset_is_chosen() {
        let link = Link::new();
        let mut headset = link.driver();
        link.set_record("AQG", &game_record(1, [0; 10]));
        headset.refresh().unwrap();
        assert_eq!(headset.custom_curve(Equalizer::Game).unwrap(), None);
        link.take_requests();
        link.set_record("AQG", &game_record(0, [60, 45, -11, 0, 0, 0, 0, 0, 0, -90]));

        let curve = headset.custom_curve(Equalizer::Game).unwrap();

        assert_eq!(curve.as_deref(), Some("60,45,-10,0,0,0,0,0,0,-90"));
        assert_eq!(link.take_requests(), ["AQG"]);
    }

    #[test]
    fn custom_curve_without_a_whole_answer_is_an_error() {
        let link = Link::new();
        let mut headset = link.driver();
        link.set_record("AQG", &game_record(2, [60, 50, 40, 20, 0, 0, 0, 0, 0, 0]));
        headset.refresh().unwrap();

        // What it told before is no answer to the new question.
        link.set_record("AQG", r#""1210":"0","1220":"5""#);
        let missing_band = headset.custom_curve(Equalizer::Game);
        link.0.borrow_mut().records.remove("AQG");
        let refused = headset.custom_curve(Equalizer::Game);
        link.0.borrow_mut().state = State::Off;
        let silent = headset.custom_curve(Equalizer::Game);

        for result in [missing_band, refused] {
            assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
        }
        assert!(matches!(silent, Err(Error::Timeout)), "{silent:?}");
        // The page still has every band.
        let kind = HeadsetSettingKind::EqualizerBand(Equalizer::Game, Band::all().last().unwrap());
        assert!(headset.read(SettingKind::Headset(kind)).unwrap().is_some());
    }

    #[test]
    fn set_custom_curve_writes_only_the_bands_that_differ() {
        let link = Link::new();
        link.set_record("AQG", &game_record(2, [60, 50, 40, 20, 0, 0, 0, 0, 0, 0]));
        let mut headset = link.driver();

        let result = headset.set_custom_curve(Equalizer::Game, "60,45,40,20,0,0,0,0,0,-90");

        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            link.take_requests(),
            ["AQG", r#"{"0x1230":"45"}"#, r#"{"0x12b0":"-90"}"#, "AQG"]
        );
    }

    #[test]
    fn set_custom_curve_that_is_damaged_sends_nothing() {
        for curve in [
            "",
            "0,0,0,0,0,0,0,0,0",
            "0,0,0,0,0,0,0,0,0,0,0",
            "0,0,0,0,0,0,0,0,0,95",
            "0,0,0,0,x,0,0,0,0,0",
        ] {
            let link = Link::new();

            let result = link.driver().set_custom_curve(Equalizer::Game, curve);

            assert!(
                matches!(result, Err(Error::InvalidValue { .. })),
                "{curve:?}: {result:?}"
            );
            assert_eq!(link.take_requests(), Vec::<String>::new());
        }
    }

    #[test]
    fn set_custom_curve_with_the_gains_of_the_preset_still_leaves_the_preset() {
        let gains = [60, 50, 40, 20, 0, 0, 0, 0, 0, 0];
        for (preset, written) in [(2, vec![r#"{"0x1220":"60"}"#]), (0, vec![])] {
            let link = Link::new();
            link.set_record("AQG", &game_record(preset, gains));

            let result = link
                .driver()
                .set_custom_curve(Equalizer::Game, "60,50,40,20,0,0,0,0,0,0");

            assert!(result.is_ok(), "{result:?}");
            let requests = link.take_requests();
            assert_eq!(requests[1..requests.len() - 1], written, "{preset}");
        }
    }

    #[test]
    fn set_custom_curve_ends_with_the_first_band_that_is_not_answered() {
        let link = Link::new();
        link.set_record("AQG", &game_record(1, [0; 10]));
        link.0.borrow_mut().writes_left = Some(1);

        let result = link
            .driver()
            .set_custom_curve(Equalizer::Game, "10,20,30,0,0,0,0,0,0,0");

        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
        assert_eq!(
            link.take_requests(),
            ["AQG", r#"{"0x1220":"10"}"#, r#"{"0x1230":"20"}"#]
        );
    }

    /// Returns a headset that gives every setting, with this game equalizer.
    fn whole_link(preset: u8, gains: [i8; 10]) -> Link {
        let link = Link::new();
        link.set_record("AQG", &game_record(preset, gains));
        let mic = game_record(2, [0, 0, 5, 0, 0, 0, 0, 0, 0, 0]);
        link.set_record("AQM", &mic.replace("\"12", "\"13"));
        link
    }

    fn decode(headset: &TurtleBeachHeadset<Link>, text: &str) -> Result<BackupContents> {
        headset.decode_backup(&Backup::parse(text.as_bytes(), headset.info())?)
    }

    #[test]
    fn backup_holds_every_setting_that_can_be_written_and_nothing_else() {
        let link = whole_link(1, [0; 10]);
        let mut headset = link.driver();

        let text = headset.backup().unwrap().unwrap();

        // No name (`220`), no battery, no mute (`600`) and no microphone level (`610`).
        let expected = "\
mygearpanel-headset-backup 1 10f5:2287
280 0001
2e0 0001
620 0000
700 0000
710 0000
720 0000
730 0000
740 0046
750 0000
760 0064
a20 0002
b20 0000
1210 0001
1310 0002
1220 0000
1230 0000
1240 0000
1250 0000
1260 0000
1270 0000
1280 0000
1290 0000
12a0 0000
12b0 0000
1320 0000
1330 0000
1340 0005
1350 0000
1360 0000
1370 0000
1380 0000
1390 0000
13a0 0000
13b0 0000
401 0033
402 0064
end
";
        assert_eq!(text, expected);
        assert!(headset.has_backup() && headset.can_restore());
    }

    #[test]
    fn backup_is_read_back_as_settings_in_the_order_of_the_driver() {
        let mut headset = whole_link(1, [0; 10]).driver();
        let text = headset.backup().unwrap().unwrap();

        let contents = decode(&headset, &text).unwrap();

        // A preset brings its bands with it.
        assert_eq!(contents.settings.len(), 16);
        assert_eq!(contents.curves, []);
        assert_eq!(contents.unknown, []);
        let kinds: Vec<SettingKind> = contents.settings.iter().map(Setting::kind).collect();
        let mut order = headset.supported_settings().to_vec();
        order.retain(|kind| kinds.contains(kind));
        assert_eq!(kinds, order);
        for setting in contents.settings {
            assert_eq!(headset.read(setting.kind()).unwrap(), Some(setting));
        }
    }

    #[test]
    fn curve_and_own_preset_in_a_backup_are_curves_rounded_like_the_headset() {
        // docs/protocols/turtle-beach.md, "Settings": what the headset made of the gains.
        let gains = [60, 14, -11, -10, 4, 6, 0, 0, 0, -90];
        for preset in [0, 16, 20] {
            let mut headset = whole_link(preset, gains).driver();
            let text = headset.backup().unwrap().unwrap();

            let contents = decode(&headset, &text).unwrap();

            let curve = "60,15,-10,-10,5,5,0,0,0,-90".to_owned();
            assert_eq!(contents.curves, [(Equalizer::Game, curve)], "{preset}");
            assert_eq!(contents.settings.len(), 15);
            assert_eq!(contents.unknown, []);
        }
    }

    #[test]
    fn unknown_value_in_a_backup_is_named() {
        let mut headset = whole_link(9, [0; 10]).driver();
        let text = headset.backup().unwrap().unwrap();
        let text = text.replace("a20 0002", "a20 0007");

        let contents = decode(&headset, &text).unwrap();

        let unknown = [HeadsetSettingKind::Wheel, HeadsetSettingKind::GamePreset];
        assert_eq!(contents.unknown, unknown.map(SettingKind::Headset));
        assert_eq!(contents.settings.len(), 14);
    }

    #[test]
    fn decode_backup_refuses_missing_unknown_and_damaged_blocks() {
        let mut headset = whole_link(1, [0; 10]).driver();
        let text = headset.backup().unwrap().unwrap();
        for (block, replaced) in [
            ("12b0 0000\n", ""),
            ("1310 0002\n", ""),
            ("620 0000\n", "620 00\n"),
            ("620 0000\n", "620 0000\n610 0064\n"),
            ("a20 0002\n", "A20 0002\n"),
        ] {
            let damaged = text.replacen(block, replaced, 1);
            assert_ne!(damaged, text);

            let result = decode(&headset, &damaged);

            assert!(matches!(result, Err(Error::Protocol { .. })), "{block:?}");
        }
        let without_hub = text.replace("401 0033\n402 0064\n", "");
        assert_eq!(decode(&headset, &without_hub).unwrap().settings.len(), 14);
    }

    #[test]
    fn backup_without_a_whole_answer_is_an_error() {
        for name in ["GSI", "SAF", "AQM"] {
            let link = whole_link(1, [0; 10]);
            let mut headset = link.driver();
            headset.refresh().unwrap();
            link.0.borrow_mut().records.remove(name);

            // What it told before does not count.
            let result = headset.backup();

            assert!(matches!(result, Err(Error::Protocol { .. })), "{name}");
        }
        let link = whole_link(1, [0; 10]);
        let mut headset = link.driver();
        headset.refresh().unwrap();
        link.0.borrow_mut().state = State::Off;
        assert!(matches!(headset.backup(), Err(Error::Timeout)));
        // The page keeps what it had.
        let kind = SettingKind::Headset(HeadsetSettingKind::Wheel);
        assert!(headset.read(kind).unwrap().is_some());
    }

    #[test]
    fn setting_that_the_headset_does_not_have_is_left_out_of_the_backup() {
        let without_wake = r#""220":"xx","240":"99","250":"0","280":"1""#;
        for (record, values, block) in [
            ("GSI", without_wake, "\n2e0 "),
            ("Btn", r#""b00":"0""#, "\nb20 "),
        ] {
            let link = whole_link(1, [0; 10]);
            link.set_record(record, values);
            let mut headset = link.driver();

            let text = headset.backup().unwrap().unwrap();

            assert!(!text.contains(block));
            assert_eq!(decode(&headset, &text).unwrap().settings.len(), 15);
        }
    }

    #[test]
    fn notification_does_not_stand_for_a_refused_record_in_a_backup() {
        let link = whole_link(1, [0; 10]);
        link.0.borrow_mut().records.remove("Mic");
        link.notify("Mic", r#""600":"1""#);

        let result = link.driver().backup();

        assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
    }

    #[test]
    fn gain_out_of_range_in_a_backup_is_an_unknown_equalizer() {
        for gain in ["7fff", "8000", "0060"] {
            let mut headset = whole_link(0, [0; 10]).driver();
            let text = headset.backup().unwrap().unwrap();
            let text = text.replace("1220 0000", &format!("1220 {gain}"));

            let contents = decode(&headset, &text).unwrap();

            let preset = SettingKind::Headset(HeadsetSettingKind::GamePreset);
            assert_eq!(contents.unknown, [preset], "{gain}");
            assert_eq!(contents.curves, []);
        }
    }

    #[test]
    fn set_custom_curve_leaves_an_own_preset_before_the_first_band() {
        let link = Link::new();
        link.set_record("AQG", &game_record(16, [60, 0, 0, 0, 0, 0, 0, 0, 0, 0]));

        let curve = "0,45,0,0,0,0,0,0,0,0";
        let result = link.driver().set_custom_curve(Equalizer::Game, curve);

        assert!(result.is_ok(), "{result:?}");
        let requests = link.take_requests();
        assert_eq!(requests[..3], ["AQG", r#"{"0x1210":"1"}"#, "AQG"]);
    }

    #[test]
    fn backup_without_a_hub_leaves_out_its_lights() {
        let link = whole_link(1, [0; 10]);
        link.set_record("TX1", "");
        let mut headset = link.driver();

        let text = headset.backup().unwrap().unwrap();

        assert!(!text.contains("\n401 ") && !text.contains("\n402 "));
    }

    #[test]
    fn refresh_forgets_a_written_value_that_the_headset_does_not_give() {
        let link = whole_link(1, [0; 10]);
        let mut headset = link.driver();
        headset.refresh().unwrap();
        let setting = HeadsetSetting::MicMonitoring(level(30));
        headset.apply(Setting::Headset(setting)).unwrap();
        link.0.borrow_mut().records.remove("Mic");

        headset.refresh().unwrap();

        let kind = SettingKind::Headset(HeadsetSettingKind::MicMonitoring);
        assert_eq!(headset.read(kind).unwrap(), None);
    }

    #[test]
    fn poll_event_only_tells_when_the_transmitter_is_gone() {
        let link = Link::new();
        let mut headset = link.driver();
        link.notify("Mic", r#""620":"30""#);

        assert_eq!(headset.poll_event(Duration::ZERO).unwrap(), None);
        assert_eq!(link.0.borrow().reports.len(), 1, "nothing is asked");
        link.0.borrow_mut().state = State::Unplugged;

        assert!(headset.poll_event(Duration::ZERO).is_err());
        assert_eq!(headset.wait_handles(), [WaitHandle(7)]);
    }

    #[test]
    fn every_known_model_has_a_short_name() {
        let names: Vec<_> = MODELS
            .iter()
            .map(|model| {
                let transmitter = model.transmitters[0];
                TurtleBeachHeadset::new(MockTransport::new(), model, transmitter).short_name()
            })
            .collect();

        assert_eq!(names, [Some("Stealth Pro II")]);
    }
}
