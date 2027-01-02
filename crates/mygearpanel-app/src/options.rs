//! Command line options of the app.

use std::path::PathBuf;

use mygearpanel_i18n::Language;
use mygearpanel_ui::Size;

use crate::app::Page;
use crate::sample::SampleState;
use crate::updates::UPDATED_TO_ARGUMENT;

/// What the app was asked to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The page to show.
    pub page: Page,
    /// The language chosen with `--lang`; `None` means the language of
    /// Windows.
    pub language: Option<Language>,
    /// Render the page to this PNG file and exit instead of opening a
    /// window.
    pub screenshot: Option<PathBuf>,
    /// Use sample devices instead of the connected ones
    /// (`--sample-devices [state]`), so no hardware is needed. With
    /// `--screenshot` the main page shows them in this state; without a
    /// state it is the connected mouse. Without `--screenshot` the app runs
    /// with simulated devices ([`crate::simulated`]) and only that state is
    /// allowed.
    pub sample_devices: Option<SampleState>,
    /// The tab of the sample device to show (`--tab <number>`, from 0); only
    /// with `--screenshot`.
    pub tab: usize,
    /// The size of the page in DIPs (`--size <width>x<height>`), instead of
    /// that of a new window; a large one makes the content larger, as in a
    /// window; only with `--screenshot`.
    pub size: Option<Size>,
    /// The scale of the screen (`--scale <percent>`), 1.0 for 100 %; only with
    /// `--screenshot`.
    pub scale: f32,
    /// Draw only what a window shows, not the whole page (`--window`); only with
    /// `--screenshot`.
    pub window: bool,
    /// Start with the window hidden (`--hidden`), as when Windows starts the
    /// app at sign-in.
    pub hidden: bool,
    /// The version the updater tried to install before it started the app
    /// (`--updated-to <version>`). The settings page then says whether that
    /// worked.
    pub updated_to: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            page: Page::default(),
            language: None,
            screenshot: None,
            sample_devices: None,
            tab: 0,
            size: None,
            scale: 1.0,
            window: false,
            hidden: false,
            updated_to: None,
        }
    }
}

impl Options {
    /// Parses the arguments after the program name.
    ///
    /// Arguments starting with `--veloapp` belong to the installer and
    /// updater (Velopack) and are skipped, together with a value after
    /// them (e.g. a version).
    ///
    /// # Errors
    ///
    /// Returns a message for an unknown argument, a `--screenshot` without
    /// a path, a `--tab`, `--size` or `--scale` without a number or without
    /// `--screenshot`, a `--window` without it, a
    /// `--lang` without a supported language, an `--updated-to`
    /// without a version, an unknown sample state, a sample state other
    /// than `connected` without `--screenshot`, or a `--screenshot` of
    /// `--desk` without `--sample-devices`.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter().peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--gallery" => options.page = Page::Gallery,
                "--settings" => options.page = Page::Settings,
                "--desk" => options.page = Page::Home,
                "--sample-devices" => {
                    options.sample_devices = Some(parse_sample_state(
                        args.next_if(|value| !value.starts_with("--")),
                    )?);
                }
                "--tab" => {
                    options.tab = args
                        .next()
                        .and_then(|value| value.parse().ok())
                        .ok_or_else(|| "--tab needs a number, from 0".to_owned())?;
                }
                "--size" => options.size = Some(parse_size(args.next().as_deref())?),
                "--scale" => {
                    let percent = args.next().and_then(|value| value.parse::<u16>().ok());
                    let percent = percent.filter(|percent| (100..=500).contains(percent));
                    options.scale = percent
                        .map(|percent| f32::from(percent) / 100.0)
                        .ok_or_else(|| "--scale needs a percentage from 100 to 500".to_owned())?;
                }
                "--window" => options.window = true,
                "--hidden" => options.hidden = true,
                "--screenshot" => {
                    let path = args
                        .next()
                        .ok_or_else(|| "--screenshot needs a file path".to_owned())?;
                    options.screenshot = Some(PathBuf::from(path));
                }
                "--lang" => options.language = Some(parse_language(args.next())?),
                UPDATED_TO_ARGUMENT => {
                    let version = args
                        .next()
                        .ok_or_else(|| format!("{UPDATED_TO_ARGUMENT} needs a version"))?;
                    options.updated_to = Some(version);
                    options.page = Page::Settings;
                }
                _ if arg.starts_with("--veloapp") => {
                    args.next_if(|value| !value.starts_with("--"));
                }
                _ => return Err(format!("unknown argument: {arg}")),
            }
        }
        // The running app starts with one connected mouse; typed commands
        // change it.
        if let Some(state) = options.sample_devices
            && state != SampleState::Connected
            && options.screenshot.is_none()
        {
            let name = state.name();
            return Err(format!("--sample-devices {name} needs --screenshot"));
        }
        // A picture without samples lists the devices only for the page of a device.
        let has_desk_picture = options.page == Page::Home && options.screenshot.is_some();
        if has_desk_picture && options.sample_devices.is_none() {
            return Err("--screenshot of --desk needs --sample-devices".to_owned());
        }
        if options.tab != 0 && options.screenshot.is_none() {
            return Err("--tab needs --screenshot".to_owned());
        }
        let has_look = options.size.is_some() || options.scale > 1.0 || options.window;
        if has_look && options.screenshot.is_none() {
            return Err("--size, --scale and --window need --screenshot".to_owned());
        }
        Ok(options)
    }
}

/// Parses the optional value after `--sample-devices`, e.g. `low-battery`.
fn parse_sample_state(value: Option<String>) -> Result<SampleState, String> {
    let Some(value) = value else {
        return Ok(SampleState::default());
    };
    SampleState::from_name(&value).ok_or_else(|| {
        let names = SampleState::ALL.map(SampleState::name).join(", ");
        format!("unknown sample state: {value} (known: {names})")
    })
}

/// Parses the value after `--size`, e.g. `880x520`.
fn parse_size(value: Option<&str>) -> Result<Size, String> {
    let side = |text: &str| text.parse::<u16>().ok().filter(|&side| side > 0);
    value
        .and_then(|value| value.split_once('x'))
        .and_then(|(width, height)| Some((side(width)?, side(height)?)))
        .map(|(width, height)| Size::new(f32::from(width), f32::from(height)))
        .ok_or_else(|| "--size needs a width and a height, e.g. 880x520".to_owned())
}

/// Parses the value after `--lang`, e.g. `pl`.
fn parse_language(value: Option<String>) -> Result<Language, String> {
    let tags = Language::ALL.map(Language::tag).join(", ");
    let value = value.ok_or_else(|| format!("--lang needs a language: {tags}"))?;
    Language::from_tag(&value)
        .ok_or_else(|| format!("unsupported language: {value} (supported: {tags})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn options_without_arguments_show_main_page() {
        let options = parse(&[]).unwrap();

        assert_eq!(options, Options::default());
        assert_eq!(options.page, Page::Main);
    }

    #[test]
    fn options_settings_page_is_parsed() {
        let options = parse(&["--screenshot", "out.png", "--settings"]).unwrap();

        assert_eq!(options.page, Page::Settings);
    }

    #[test]
    fn options_page_with_all_devices_is_parsed() {
        let options = parse(&["--desk"]).unwrap();

        assert_eq!(options.page, Page::Home);
    }

    #[test]
    fn options_screenshot_of_the_page_with_all_devices_needs_samples() {
        let error = parse(&["--screenshot", "out.png", "--desk"]).unwrap_err();

        assert!(error.contains("--sample-devices"), "{error}");
        let sampled = ["--screenshot", "out.png", "--desk", "--sample-devices"];
        assert!(parse(&sampled).is_ok());
    }

    #[test]
    fn options_screenshot_of_gallery_is_parsed() {
        let options = parse(&["--screenshot", "out.png", "--gallery"]).unwrap();

        assert_eq!(options.page, Page::Gallery);
        assert_eq!(options.screenshot, Some(PathBuf::from("out.png")));
    }

    #[test]
    fn options_screenshot_without_path_is_rejected() {
        let result = parse(&["--screenshot"]);

        assert_eq!(result, Err("--screenshot needs a file path".to_owned()));
    }

    #[test]
    fn options_sample_devices_alone_runs_the_app() {
        let options = parse(&["--sample-devices"]).unwrap();

        assert_eq!(options.sample_devices, Some(SampleState::Connected));
        assert_eq!(options.screenshot, None);
    }

    #[test]
    fn options_sample_state_needs_screenshot() {
        let result = parse(&["--sample-devices", "several"]);

        assert_eq!(
            result,
            Err("--sample-devices several needs --screenshot".to_owned())
        );
    }

    #[test]
    fn options_tab_needs_a_number_and_screenshot() {
        let options = parse(&["--screenshot", "o.png", "--tab", "2"]).unwrap();

        assert_eq!(options.tab, 2);
        assert_eq!(
            parse(&["--screenshot", "o.png", "--tab", "x"]),
            Err("--tab needs a number, from 0".to_owned())
        );
        assert_eq!(
            parse(&["--tab", "2"]),
            Err("--tab needs --screenshot".to_owned())
        );
    }

    #[test]
    fn options_size_and_scale_are_of_a_screenshot() {
        let options = parse(&[
            "--screenshot",
            "o.png",
            "--size",
            "880x520",
            "--scale",
            "150",
            "--window",
        ])
        .unwrap();

        assert_eq!(options.size, Some(Size::new(880.0, 520.0)));
        assert!((options.scale - 1.5).abs() < f32::EPSILON);
        assert!(options.window);
        for wrong in [["--size", "880"], ["--size", "0x9"], ["--scale", "50"]] {
            assert!(parse(&[&["--screenshot", "o.png"], &wrong[..]].concat()).is_err());
        }
        for alone in [&["--size", "880x520"][..], &["--window"]] {
            let error = "--size, --scale and --window need --screenshot";
            assert_eq!(parse(alone), Err(error.to_owned()));
        }
    }

    #[test]
    fn options_sample_devices_hidden_is_allowed() {
        let options = parse(&["--sample-devices", "--hidden"]).unwrap();

        assert_eq!(options.sample_devices, Some(SampleState::Connected));
        assert!(options.hidden);
    }

    #[test]
    fn options_sample_devices_with_a_state_is_parsed() {
        let options = parse(&["--screenshot", "o.png", "--sample-devices", "low-battery"]).unwrap();

        assert_eq!(options.sample_devices, Some(SampleState::LowBattery));
    }

    #[test]
    fn options_sample_devices_before_another_option_is_the_connected_one() {
        let options = parse(&["--sample-devices", "--screenshot", "o.png"]).unwrap();

        assert_eq!(options.sample_devices, Some(SampleState::Connected));
    }

    #[test]
    fn options_unknown_sample_state_is_rejected() {
        let result = parse(&["--screenshot", "o.png", "--sample-devices", "nope"]);

        assert_eq!(
            result,
            Err("unknown sample state: nope (known: connected, no-devices, low-battery, charging, not-connected, mouse-buttons-left-out, mouse-levels, mouse-memory, several, failure, start-blocked, headset, headset-attention, headset-spare-battery, headset-no-spare-battery, headset-off, headset-simple, headset-simple-off, headset-changed-preset, keyboard, keyboard-controlled, keyboard-usual, keyboard-blend, keyboard-own-keys, keyboard-own-blend, keyboard-mixed-colors, keyboard-take-color, keyboard-effect, keyboard-glow, keyboard-effect-help, keyboard-music, keyboard-indicators, keyboard-macro, keyboard-macro-replay, keyboard-macro-press, keyboard-macro-times, keyboard-wheel, keyboard-lock, keyboard-away, keyboard-restarting, keyboard-in-use, keyboard-one-color, keyboard-now-playing, keyboard-lights, keyboard-lights-first, keyboard-memory, keyboard-held-back, keyboard-wireless, keyboard-wireless-charging, keyboard-asleep, keyboard-messages, keyboard-light, keyboard-light-color, keyboard-light-unknown, keyboard-light-off, keyboard-light-keys, keyboard-light-keys-note, keyboard-effect-filter, keyboard-effects-all, keyboard-light-search, keyboard-light-not-found, keyboard-light-keys-picked, keyboard-light-keys-blend, keyboard-light-asleep, keyboard-light-bluetooth, keyboard-snap-tap, keyboard-snap-tap-held, keyboard-snap-tap-both, \
             keyboard-snap-tap-example, keyboard-snap-tap-none, keyboard-snap-tap-new-pair, keyboard-snap-tap-not-read, keyboard-snap-tap-on, keyboard-snap-tap-off, keyboard-keys, keyboard-keys-choosing, \
                 keyboard-keys-pair, keyboard-keys-unknown, keyboard-keys-fn, \
                 keyboard-keys-fn-key, keyboard-keys-fn-lock, keyboard-keys-reset, \
                 keyboard-keys-held, \
                 keyboard-key-test, keyboard-key-test-over, \
                 keyboard-key-test-controlled, \
                 keyboard-stored-macro, keyboard-stored-macro-saved, \
                 keyboard-stored-macro-press, keyboard-stored-macro-help, \
                 keyboard-stored-macro-recording, keyboard-stored-macro-draft, \
                 keyboard-stored-macro-left, keyboard-stored-macro-full, \
                 keyboard-stored-macro-too-long, keyboard-stored-macro-no-room, \
                 keyboard-stored-macro-saving, keyboard-stored-macro-failed, \
                 keyboard-stored-macro-away, \
                 keyboard-stored-macro-missing, \
                 keyboard-stored-macro-missing-unknown, \
                 keyboard-stored-macro-unreadable, \
                 keyboard-stored-macro-foreign, \
                 keyboard-stored-macro-foreign-ask, \
                 keyboard-stored-macro-unfinished, \
                 keyboard-stored-macro-unfinished-ask, \
                 keyboard-stored-macro-finishing, \
                 keyboard-stored-macro-unfinished-removal, \
                 keyboard-stored-macro-unclear, \
                 headset-backup-differs, headset-backup-failed, \
                 keyboard-backup-none, keyboard-backup-damaged, keyboard-backup, \
                 keyboard-backup-help, keyboard-backup-comparing, \
                 keyboard-backup-differs, keyboard-backup-left-out, keyboard-backup-same, \
                 keyboard-backup-not-compared, keyboard-backup-restoring, \
                 keyboard-backup-restored, keyboard-backup-failed, \
                 bar-1, bar-2, bar-4, bar-6, bar-10, bar-all-states)".to_owned())
        );
    }

    #[test]
    fn options_hidden_is_parsed() {
        let options = parse(&["--hidden"]).unwrap();

        assert!(options.hidden);
        assert!(!parse(&[]).unwrap().hidden);
    }

    #[test]
    fn options_unknown_argument_is_rejected() {
        let result = parse(&["--nope"]);

        assert_eq!(result, Err("unknown argument: --nope".to_owned()));
    }

    #[test]
    fn options_lang_is_parsed() {
        let options = parse(&["--lang", "pl"]).unwrap();

        assert_eq!(options.language, Some(Language::Polish));
    }

    #[test]
    fn options_lang_unsupported_is_rejected() {
        let result = parse(&["--lang", "de"]);

        assert_eq!(
            result,
            Err("unsupported language: de (supported: en, pl)".to_owned())
        );
    }

    #[test]
    fn options_lang_without_value_is_rejected() {
        let result = parse(&["--lang"]);

        assert_eq!(result, Err("--lang needs a language: en, pl".to_owned()));
    }

    #[test]
    fn options_updated_to_opens_settings() {
        let options = parse(&[UPDATED_TO_ARGUMENT, "0.2.0"]).unwrap();

        assert_eq!(options.updated_to, Some("0.2.0".to_owned()));
        assert_eq!(options.page, Page::Settings);
    }

    #[test]
    fn options_updated_to_without_version_is_rejected() {
        let result = parse(&["--updated-to"]);

        assert_eq!(result, Err("--updated-to needs a version".to_owned()));
    }

    #[test]
    fn options_velopack_arguments_are_skipped() {
        let options = parse(&["--veloapp-updated", "0.2.0", "--gallery"]).unwrap();

        assert_eq!(options.page, Page::Gallery);
    }
}
