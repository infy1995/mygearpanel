//! The `hid` developer commands: list HID interfaces and send one raw report.
//!
//! Windows only. The parsing and formatting are pure; only `interfaces` and
//! `hid_send` touch hardware.

use crate::CliError;

/// One HID interface, as the `hid` commands see it.
///
/// Mirrors the Windows backend's type, so the formatting and matching below
/// do not depend on the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HidInterface {
    vendor_id: u16,
    product_id: u16,
    usage_page: u16,
    usage: u16,
    path: String,
}

/// How long `hid send` keeps reading reports after the write.
const HID_READ_WINDOW: std::time::Duration = std::time::Duration::from_millis(500);

/// Largest report `hid send` reads (HID++ long reports are 20 bytes).
const HID_READ_BUFFER: usize = 64;

/// Runs `hid <list|caps|send|feature>`; `args` are the words after `hid`.
pub(crate) fn hid(args: &[String]) -> Result<String, CliError> {
    match args.first().map(String::as_str) {
        Some("list") => {
            no_extra(&args[1..])?;
            Ok(format_hid_list(&interfaces()?))
        }
        Some("caps") => hid_caps(&args[1..]),
        Some("send") => hid_send(&args[1..]),
        Some("feature") => hid_feature(&args[1..]),
        Some(other) => Err(CliError::Usage(format!("unknown hid command: {other}"))),
        None => Err(CliError::Usage(
            "hid needs a command: list, caps, send or feature".to_owned(),
        )),
    }
}

/// Fails on a leftover argument.
fn no_extra(rest: &[String]) -> Result<(), CliError> {
    match rest.first() {
        Some(extra) => Err(CliError::Usage(format!("unexpected argument: {extra}"))),
        None => Ok(()),
    }
}

/// Lists the HID interfaces of the machine.
fn interfaces() -> Result<Vec<HidInterface>, CliError> {
    let devices = mygearpanel_win::hid_devices()
        .map_err(|err| CliError::Failed(format!("cannot list HID interfaces: {err}")))?;
    Ok(devices
        .into_iter()
        .map(|device| HidInterface {
            vendor_id: device.vendor_id,
            product_id: device.product_id,
            usage_page: device.usage_page,
            usage: device.usage,
            path: device.path,
        })
        .collect())
}

/// `hid caps <VID:PID> <usage_page[:usage]>`: opens the collection read-only
/// and prints its declared input, output and feature report lengths in bytes.
fn hid_caps(args: &[String]) -> Result<String, CliError> {
    let [ids, page] = args else {
        return Err(CliError::Usage(
            "usage: hid caps <VID:PID> <USAGE_PAGE[:USAGE]>".to_owned(),
        ));
    };
    let (vendor_id, product_id) = parse_vid_pid(ids)?;
    let (usage_page, usage) = parse_usage(page)?;

    let all = interfaces()?;
    let interface = find_interface(&all, vendor_id, product_id, usage_page, usage)?;
    let transport = mygearpanel_win::HidTransport::open(&interface.path)
        .map_err(|err| CliError::Failed(format!("cannot open {}: {err}", interface.path)))?;

    Ok(format!(
        "using {}\ninput={} output={} feature={}",
        interface.path,
        transport.input_report_length(),
        transport.output_report_length(),
        transport.feature_report_length(),
    ))
}

/// `hid feature <VID:PID> <usage_page[:usage]> <hex bytes>`: sends one HID
/// feature report to the chosen collection.
fn hid_feature(args: &[String]) -> Result<String, CliError> {
    use mygearpanel_core::Transport;

    let [ids, page, bytes @ ..] = args else {
        return Err(CliError::Usage(
            "usage: hid feature <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES>".to_owned(),
        ));
    };
    let (vendor_id, product_id) = parse_vid_pid(ids)?;
    let (usage_page, usage) = parse_usage(page)?;
    let report = parse_hex_bytes(&bytes.join(" "))?;

    let all = interfaces()?;
    let interface = find_interface(&all, vendor_id, product_id, usage_page, usage)?;
    let mut transport = mygearpanel_win::HidTransport::open(&interface.path)
        .map_err(|err| CliError::Failed(format!("cannot open {}: {err}", interface.path)))?;

    transport
        .write_feature(&report)
        .map_err(|err| CliError::Failed(format!("feature write failed: {err}")))?;
    Ok(format!(
        "using {}\n> {} ({} bytes)",
        interface.path,
        format_hex(&report),
        report.len(),
    ))
}

/// `hid send <VID:PID> <usage_page[:usage]> <hex bytes>`: writes one report
/// and prints every report that arrives within [`HID_READ_WINDOW`].
///
/// Without a usage, the first collection with the usage page is used; a
/// usage picks one collection of several (a Logitech receiver has `ff00:0001`
/// for short and `ff00:0002` for long reports).
fn hid_send(args: &[String]) -> Result<String, CliError> {
    use std::time::Instant;

    use mygearpanel_core::{Error, Transport};

    let [ids, page, bytes @ ..] = args else {
        return Err(CliError::Usage(
            "usage: hid send <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES>".to_owned(),
        ));
    };
    let (vendor_id, product_id) = parse_vid_pid(ids)?;
    let (usage_page, usage) = parse_usage(page)?;
    let report = parse_hex_bytes(&bytes.join(" "))?;

    let all = interfaces()?;
    let interface = find_interface(&all, vendor_id, product_id, usage_page, usage)?;
    let mut transport = mygearpanel_win::HidTransport::open(&interface.path)
        .map_err(|err| CliError::Failed(format!("cannot open {}: {err}", interface.path)))?;

    let mut lines = vec![format!("using {}", interface.path)];
    transport
        .write(&report)
        .map_err(|err| CliError::Failed(format!("write failed: {err}")))?;
    lines.push(format!("> {}", format_hex(&report)));

    let start = Instant::now();
    let mut buf = [0_u8; HID_READ_BUFFER];
    while let Some(remaining) = HID_READ_WINDOW.checked_sub(start.elapsed()) {
        match transport.read(&mut buf, remaining) {
            Ok(len) => lines.push(format!("< {}", format_hex(&buf[..len]))),
            Err(Error::Timeout) => break,
            Err(err) => return Err(CliError::Failed(format!("read failed: {err}"))),
        }
    }
    Ok(lines.join("\n"))
}

/// Parses hex bytes such as `10 ff 00 1a` (spaces optional, any case).
fn parse_hex_bytes(text: &str) -> Result<Vec<u8>, CliError> {
    let digits: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.is_empty() {
        return Err(CliError::Usage("no hex bytes given".to_owned()));
    }
    if !digits.len().is_multiple_of(2) {
        return Err(CliError::Usage(format!(
            "hex bytes need two digits each, got an odd number of digits: {text}"
        )));
    }
    digits
        .chunks(2)
        .map(|pair| {
            let pair: String = pair.iter().collect();
            u8::from_str_radix(&pair, 16)
                .map_err(|_| CliError::Usage(format!("not a hex byte: {pair}")))
        })
        .collect()
}

/// Parses `046d:c54d` into vendor and product id.
fn parse_vid_pid(text: &str) -> Result<(u16, u16), CliError> {
    let usage = || {
        CliError::Usage(format!(
            "expected VID:PID in hex, like 046d:c54d, got: {text}"
        ))
    };
    let (vid, pid) = text.split_once(':').ok_or_else(usage)?;
    let vid = u16::from_str_radix(vid, 16).map_err(|_| usage())?;
    let pid = u16::from_str_radix(pid, 16).map_err(|_| usage())?;
    Ok((vid, pid))
}

/// Parses a usage page in hex with an optional usage, like `ff00` or
/// `ff00:0002`.
fn parse_usage(text: &str) -> Result<(u16, Option<u16>), CliError> {
    let usage = || {
        CliError::Usage(format!(
            "expected a usage page in hex with an optional usage, like ff00 or ff00:0002, got: {text}"
        ))
    };
    let (page, usage_text) = match text.split_once(':') {
        Some((page, usage)) => (page, Some(usage)),
        None => (text, None),
    };
    let page = u16::from_str_radix(page, 16).map_err(|_| usage())?;
    let usage_value = usage_text
        .map(|value| u16::from_str_radix(value, 16).map_err(|_| usage()))
        .transpose()?;
    Ok((page, usage_value))
}

/// Formats bytes as lowercase hex separated by spaces.
fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Formats the output of `hid list`: `VID:PID usage_page:usage path`.
fn format_hid_list(interfaces: &[HidInterface]) -> String {
    if interfaces.is_empty() {
        return "No HID interfaces found.".to_owned();
    }
    interfaces
        .iter()
        .map(|i| {
            format!(
                "{:04x}:{:04x} {:04x}:{:04x} {}",
                i.vendor_id, i.product_id, i.usage_page, i.usage, i.path
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Picks the first interface with the given ids, usage page and, if given,
/// usage.
fn find_interface(
    interfaces: &[HidInterface],
    vendor_id: u16,
    product_id: u16,
    usage_page: u16,
    usage: Option<u16>,
) -> Result<&HidInterface, CliError> {
    interfaces
        .iter()
        .find(|i| {
            i.vendor_id == vendor_id
                && i.product_id == product_id
                && i.usage_page == usage_page
                && usage.is_none_or(|usage| i.usage == usage)
        })
        .ok_or_else(|| {
            CliError::Failed(format!(
                "no HID interface {vendor_id:04x}:{product_id:04x} with usage page {usage_page:04x} (see `mygearpanel-cli hid list`)"
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_bytes_accepts_spaces_and_case() {
        assert_eq!(
            parse_hex_bytes("10 ff 00 1A"),
            Ok(vec![0x10, 0xff, 0x00, 0x1a])
        );
        assert_eq!(
            parse_hex_bytes("10ff001a"),
            Ok(vec![0x10, 0xff, 0x00, 0x1a])
        );
    }

    #[test]
    fn parse_hex_bytes_odd_digit_is_error() {
        assert!(matches!(parse_hex_bytes("10 f"), Err(CliError::Usage(_))));
        assert!(matches!(parse_hex_bytes("10 zz"), Err(CliError::Usage(_))));
        assert!(matches!(parse_hex_bytes(""), Err(CliError::Usage(_))));
    }

    #[test]
    fn parse_vid_pid_reads_hex_pair() {
        assert_eq!(parse_vid_pid("046d:C54d"), Ok((0x046d, 0xc54d)));
    }

    #[test]
    fn parse_vid_pid_rejects_missing_colon() {
        assert!(matches!(parse_vid_pid("046dc54d"), Err(CliError::Usage(_))));
        assert!(matches!(parse_vid_pid("046d:xyz"), Err(CliError::Usage(_))));
    }

    #[test]
    fn parse_usage_reads_hex_page_and_optional_usage() {
        assert_eq!(parse_usage("ff00"), Ok((0xff00, None)));
        assert_eq!(parse_usage("FF00:0002"), Ok((0xff00, Some(0x0002))));
        assert!(matches!(parse_usage("0xzz"), Err(CliError::Usage(_))));
        assert!(matches!(parse_usage("ff00:zz"), Err(CliError::Usage(_))));
    }

    #[test]
    fn format_hex_is_lowercase_spaced() {
        assert_eq!(format_hex(&[0x10, 0xFF, 0x00, 0x1a]), "10 ff 00 1a");
        assert_eq!(format_hex(&[]), "");
    }

    fn iface(vid: u16, pid: u16, page: u16, path: &str) -> HidInterface {
        HidInterface {
            vendor_id: vid,
            product_id: pid,
            usage_page: page,
            usage: 1,
            path: path.to_owned(),
        }
    }

    #[test]
    fn format_hid_list_shows_ids_usage_and_path() {
        let text = format_hid_list(&[iface(0x046d, 0xc54d, 0xff00, "\\\\?\\hid#a")]);

        assert_eq!(text, "046d:c54d ff00:0001 \\\\?\\hid#a");
    }

    #[test]
    fn format_hid_list_empty_says_none() {
        assert_eq!(format_hid_list(&[]), "No HID interfaces found.");
    }

    #[test]
    fn find_interface_takes_first_match_on_ids_and_page() {
        let all = [
            iface(0x046d, 0xc54d, 0x0001, "mouse"),
            iface(0x046d, 0xc54d, 0xff00, "first"),
            iface(0x046d, 0xc54d, 0xff00, "second"),
        ];

        let found = find_interface(&all, 0x046d, 0xc54d, 0xff00, None).unwrap();

        assert_eq!(found.path, "first");
    }

    #[test]
    fn find_interface_with_usage_picks_that_collection() {
        let mut long = iface(0x046d, 0xc54d, 0xff00, "long");
        long.usage = 2;
        let all = [iface(0x046d, 0xc54d, 0xff00, "short"), long];

        let found = find_interface(&all, 0x046d, 0xc54d, 0xff00, Some(2)).unwrap();

        assert_eq!(found.path, "long");
    }

    #[test]
    fn find_interface_without_match_is_runtime_error() {
        let all = [iface(0x046d, 0xc54d, 0x0001, "mouse")];

        let err = find_interface(&all, 0x046d, 0xc54d, 0xff00, None).unwrap_err();

        assert!(matches!(err, CliError::Failed(_)));
    }
}
