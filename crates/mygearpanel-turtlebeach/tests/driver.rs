//! Driver tests for [`TurtleBeachHeadset`] with a simulated headset.

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, VecDeque};
    use std::rc::Rc;
    use std::time::Duration;

    use mygearpanel_core::{
        Band, Battery, Device, Equalizer, Error, Gain, GamePreset, HeadsetSetting,
        HeadsetSettingKind, HubLight, Level, Result, Setting, SettingKind, Transport, WaitHandle,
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
        /// The notification that follows the next write.
        notification: Option<String>,
        state: State,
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
                ("TX1", r#""400":{"info":[],"control":["0","51","100"]}"#),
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
            TurtleBeachHeadset::new(self.clone(), &MODELS[0])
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
                let name = String::from_utf8(message[15..18].to_vec()).unwrap();
                self.requests.push(name.clone());
                if self.state != State::Off {
                    match self.records.get(&name).cloned() {
                        Some(content) => self.queue(0x68, 0x45, ids, &content),
                        None => self.queue(0x68, 0x84, ids, ""),
                    }
                }
                return;
            }
            self.requests
                .push(String::from_utf8(message[21..].to_vec()).unwrap());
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
        assert!(found[0].keeps_settings());
        assert_eq!(link.take_requests(), Vec::<String>::new());
    }

    #[test]
    fn find_headsets_leaves_out_unknown_skipped_and_failed() {
        let mut notes = Vec::new();
        let open = || Ok(Link::new());
        let fail = || -> Result<Link> { Err(Error::Timeout) };

        assert!(find_headsets_noting(0x0001, open, |_| false, |_| {}).is_empty());
        assert!(find_headsets_noting(0x2287, open, |id| id == 0x2287, |_| {}).is_empty());
        assert!(find_headsets_noting(0x2287, fail, |_| false, |note| notes.push(note)).is_empty());
        assert_eq!(notes, ["probe of 2287: open failed: timed out"]);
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
}
