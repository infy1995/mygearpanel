//! Command line options of the app.

use std::path::PathBuf;

use omnigear_i18n::Language;

use crate::app::Page;
use crate::sample::SampleState;

/// What the app was asked to do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// The page to show.
    pub page: Page,
    /// The language chosen with `--lang`; `None` means the language of
    /// Windows.
    pub language: Option<Language>,
    /// Render the page to this PNG file and exit instead of opening a
    /// window.
    pub screenshot: Option<PathBuf>,
    /// Show sample devices in this state instead of the connected devices
    /// (`--sample-devices [state]`, only with `--screenshot`), so the main
    /// page can be rendered without hardware. Without a state it is the
    /// connected mouse.
    pub sample_devices: Option<SampleState>,
    /// Start with the window hidden (`--hidden`), as when Windows starts the
    /// app at sign-in.
    pub hidden: bool,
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
    /// a path, a `--lang` without a supported language, an unknown sample
    /// state, or `--sample-devices` without `--screenshot`.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter().peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--gallery" => options.page = Page::Gallery,
                "--settings" => options.page = Page::Settings,
                "--sample-devices" => {
                    options.sample_devices = Some(parse_sample_state(
                        args.next_if(|value| !value.starts_with("--")),
                    )?);
                }
                "--hidden" => options.hidden = true,
                "--screenshot" => {
                    let path = args
                        .next()
                        .ok_or_else(|| "--screenshot needs a file path".to_owned())?;
                    options.screenshot = Some(PathBuf::from(path));
                }
                "--lang" => options.language = Some(parse_language(args.next())?),
                _ if arg.starts_with("--veloapp") => {
                    args.next_if(|value| !value.starts_with("--"));
                }
                _ => return Err(format!("unknown argument: {arg}")),
            }
        }
        if options.sample_devices.is_some() && options.screenshot.is_none() {
            return Err("--sample-devices needs --screenshot".to_owned());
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
    fn options_sample_devices_only_with_screenshot() {
        let options = parse(&["--screenshot", "out.png", "--sample-devices"]).unwrap();
        let alone = parse(&["--sample-devices"]);

        assert_eq!(options.sample_devices, Some(SampleState::Connected));
        assert_eq!(alone, Err("--sample-devices needs --screenshot".to_owned()));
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
            Err("unknown sample state: nope (known: connected, low-battery, charging, not-connected, several)".to_owned())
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
    fn options_velopack_arguments_are_skipped() {
        let options = parse(&["--veloapp-updated", "0.2.0", "--gallery"]).unwrap();

        assert_eq!(options.page, Page::Gallery);
    }
}
