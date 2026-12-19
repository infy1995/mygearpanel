//! `omnigear` command line tool.
//!
//! All logic lives in [`run`], which takes the arguments and returns the text
//! to print. `main` only does I/O and picks the exit code, so `run` can be
//! unit tested without spawning a process.

#![forbid(unsafe_code)]

use std::fmt;
use std::process::ExitCode;

use omnigear_core::{Device, connected_devices};

#[cfg(windows)]
mod hid_cmd;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
omnigear - one tool for the settings of your mouse, keyboard and headset

USAGE:
    omnigear <COMMAND>

COMMANDS:
    list            List supported devices that are connected
    hid list        List HID interfaces (developer tool, Windows only)
    hid send <VID:PID> <USAGE_PAGE> <HEX BYTES>
                    Write one report, print the reports read for 500 ms

OPTIONS:
    -h, --help      Print this help
    -V, --version   Print the version";

/// Errors the CLI reports to the user.
#[derive(Debug, PartialEq, Eq)]
enum CliError {
    /// The arguments did not make sense. Exit code 2, like most CLI tools.
    Usage(String),
    /// The arguments were fine, but talking to the hardware failed. Exit code 1.
    #[cfg(windows)]
    Failed(String),
}

impl CliError {
    /// Returns the process exit code for this error.
    fn exit_code(&self) -> ExitCode {
        match self {
            Self::Usage(_) => ExitCode::from(2),
            #[cfg(windows)]
            Self::Failed(_) => ExitCode::FAILURE,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(f, "{message}\n\nRun `omnigear --help` for usage."),
            #[cfg(windows)]
            Self::Failed(message) => f.write_str(message),
        }
    }
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            err.exit_code()
        }
    }
}

/// The `hid` commands exist only on Windows.
#[cfg(not(windows))]
fn hid(_args: &[String]) -> Result<String, CliError> {
    Err(CliError::Usage(
        "the hid commands work only on Windows".to_owned(),
    ))
}

#[cfg(windows)]
use hid_cmd::hid;

/// Executes the command given by `args` (without the program name).
///
/// Returns what should be printed on stdout.
fn run<I, S>(args: I) -> Result<String, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(HELP.to_owned());
    };

    let output = match command.as_ref() {
        "-h" | "--help" => HELP.to_owned(),
        "-V" | "--version" => format!("omnigear {VERSION}"),
        "list" => list(&connected_devices()),
        "hid" => {
            let rest: Vec<String> = args.map(|arg| arg.as_ref().to_owned()).collect();
            return hid(&rest);
        }
        other => return Err(CliError::Usage(format!("unknown command: {other}"))),
    };

    // No command takes arguments yet, so anything left over is a mistake.
    if let Some(extra) = args.next() {
        return Err(CliError::Usage(format!(
            "unexpected argument: {}",
            extra.as_ref()
        )));
    }
    Ok(output)
}

/// Formats the output of the `list` command.
fn list(devices: &[Box<dyn Device>]) -> String {
    if devices.is_empty() {
        return "No supported devices found (no device drivers are implemented yet).".to_owned();
    }
    devices
        .iter()
        .map(|device| {
            let info = device.info();
            format!(
                "{:04x}:{:04x}  {:?}  {}",
                info.vendor_id, info.product_id, info.kind, info.name
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use omnigear_core::{
        Battery, Capabilities, Connection, DeviceEvent, DeviceInfo, DeviceKind, Setting,
        SettingKind,
    };

    use super::*;

    /// A do-nothing device, only to test how `list` formats devices.
    struct FakeMouse(DeviceInfo);

    impl Device for FakeMouse {
        fn info(&self) -> &DeviceInfo {
            &self.0
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[]
        }

        fn apply(&mut self, setting: Setting) -> omnigear_core::Result<()> {
            Err(omnigear_core::Error::UnsupportedSetting(setting.kind()))
        }

        fn connection(&self) -> Connection {
            Connection::Wired
        }

        fn capabilities(&mut self) -> omnigear_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                lift_off: false,
                dpi_xy: false,
                battery: false,
            })
        }

        fn read(&mut self, kind: SettingKind) -> omnigear_core::Result<Setting> {
            Err(omnigear_core::Error::UnsupportedSetting(kind))
        }

        fn battery(&mut self) -> omnigear_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(&mut self, _timeout: Duration) -> omnigear_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    #[test]
    fn run_without_arguments_prints_help() {
        assert_eq!(run(Vec::<String>::new()), Ok(HELP.to_owned()));
    }

    #[test]
    fn run_with_help_flag_prints_help() {
        assert_eq!(run(["--help"]), Ok(HELP.to_owned()));
        assert_eq!(run(["-h"]), Ok(HELP.to_owned()));
    }

    #[test]
    fn run_with_version_flag_prints_version() {
        let expected = format!("omnigear {VERSION}");

        assert_eq!(run(["--version"]), Ok(expected.clone()));
        assert_eq!(run(["-V"]), Ok(expected));
    }

    #[test]
    fn run_list_without_drivers_says_no_drivers_yet() {
        let output = run(["list"]).unwrap();

        assert!(output.contains("no device drivers"), "output: {output}");
    }

    #[test]
    fn run_with_unknown_command_is_usage_error() {
        let err = run(["frobnicate"]).unwrap_err();

        assert_eq!(
            err,
            CliError::Usage("unknown command: frobnicate".to_owned())
        );
        assert_eq!(err.exit_code(), ExitCode::from(2));
    }

    #[test]
    fn run_with_extra_argument_is_usage_error() {
        let result = run(["list", "now"]);

        assert!(matches!(result, Err(CliError::Usage(_))));
    }

    #[test]
    fn list_with_device_shows_ids_kind_and_name() {
        let mouse = FakeMouse(DeviceInfo {
            vendor_id: 0x046d,
            product_id: 0xc547,
            name: "Test Mouse".to_owned(),
            kind: DeviceKind::Mouse,
        });
        let devices: Vec<Box<dyn Device>> = vec![Box::new(mouse)];

        let output = list(&devices);

        assert_eq!(output, "046d:c547  Mouse  Test Mouse");
    }

    #[test]
    fn run_hid_without_subcommand_is_usage_error() {
        assert!(matches!(run(["hid"]), Err(CliError::Usage(_))));
        assert!(matches!(run(["hid", "frob"]), Err(CliError::Usage(_))));
    }

    #[test]
    fn run_hid_send_with_bad_arguments_is_usage_error() {
        assert!(matches!(
            run(["hid", "send", "046d", "ff00", "10"]),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            run(["hid", "send", "046d:c54d", "ff00"]),
            Err(CliError::Usage(_))
        ));
    }
}
