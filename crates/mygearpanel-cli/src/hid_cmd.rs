//! The `hid` developer commands: list HID interfaces, send one raw report and
//! listen to the reports a device sends on its own.
//!
//! Windows only. The parsing and formatting are pure; only `interfaces` and
//! the `hid_*` commands touch hardware.

use crate::{CliError, parse_vid_pid};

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

/// Room for the largest report the `hid` commands read: 1025 bytes with the
/// report ID, on a high speed keyboard.
const HID_READ_BUFFER: usize = 1025;

/// How long `hid listen` may run, in seconds.
const LISTEN_SECONDS: std::ops::RangeInclusive<u64> = 1..=600;

/// The first usage page of those that vendors define themselves. Below it are
/// keys, the mouse and media buttons.
const FIRST_VENDOR_PAGE: u16 = 0xFF00;

/// Runs `hid <list|caps|send|listen|feature>`; `args` are the words after `hid`.
pub(crate) fn hid(args: &[String]) -> Result<String, CliError> {
    match args.first().map(String::as_str) {
        Some("list") => {
            no_extra(&args[1..])?;
            Ok(format_hid_list(&interfaces()?))
        }
        Some("caps") => hid_caps(&args[1..]),
        Some("send") => hid_send(&args[1..]),
        Some("listen") => hid_listen(&args[1..]),
        Some("feature") => hid_feature(&args[1..]),
        Some(other) => Err(CliError::Usage(format!("unknown hid command: {other}"))),
        None => Err(CliError::Usage(
            "hid needs a command: list, caps, send, listen or feature".to_owned(),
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

/// Returns `args` without `--yes-write-raw`, which must be there: the bytes go
/// to the device unchecked.
fn allowed_raw_write(args: &[String]) -> Result<Vec<String>, CliError> {
    let (allowed, rest): (Vec<_>, Vec<_>) = args
        .iter()
        .cloned()
        .partition(|arg| arg == "--yes-write-raw");
    if allowed.is_empty() {
        return Err(CliError::Usage(
            "raw bytes can change or damage a device; add --yes-write-raw if you know what \
             they do"
                .to_owned(),
        ));
    }
    Ok(rest)
}

/// `hid feature <VID:PID> <usage_page[:usage]> <hex bytes>`: sends one HID
/// feature report to the chosen collection.
fn hid_feature(args: &[String]) -> Result<String, CliError> {
    use mygearpanel_core::Transport;

    let args = allowed_raw_write(args)?;
    let [ids, page, bytes @ ..] = args.as_slice() else {
        return Err(CliError::Usage(
            "usage: hid feature <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES> --yes-write-raw"
                .to_owned(),
        ));
    };
    let (vendor_id, product_id) = parse_vid_pid(ids)?;
    let (usage_page, usage) = parse_usage(page)?;
    let report = parse_hex_bytes(&bytes.join(" "))?;

    let all = interfaces()?;
    let interface = find_only_interface(&all, vendor_id, product_id, usage_page, usage)?;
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
/// Without a usage, the usage page must fit one collection only; a usage
/// picks one collection of several (a Logitech receiver has `ff00:0001`
/// for short and `ff00:0002` for long reports).
fn hid_send(args: &[String]) -> Result<String, CliError> {
    use std::time::Instant;

    use mygearpanel_core::{Error, Transport};

    let args = allowed_raw_write(args)?;
    let [ids, page, bytes @ ..] = args.as_slice() else {
        return Err(CliError::Usage(
            "usage: hid send <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES> --yes-write-raw".to_owned(),
        ));
    };
    let (vendor_id, product_id) = parse_vid_pid(ids)?;
    let (usage_page, usage) = parse_usage(page)?;
    let report = parse_hex_bytes(&bytes.join(" "))?;

    let all = interfaces()?;
    let interface = find_only_interface(&all, vendor_id, product_id, usage_page, usage)?;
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

/// What `hid listen` reads, and for how long.
#[derive(Debug, PartialEq, Eq)]
struct Listen {
    ids: (u16, u16),
    usages: Vec<(u16, Option<u16>)>,
    duration: std::time::Duration,
}

/// Parses the arguments of `hid listen`. Collections that carry what the user
/// types or clicks are refused.
fn parse_listen(args: &[String]) -> Result<Listen, CliError> {
    let [ids, usages @ .., seconds] = args else {
        return Err(listen_usage());
    };
    if usages.is_empty() {
        return Err(listen_usage());
    }
    let ids = parse_vid_pid(ids)?;
    let seconds = seconds
        .parse()
        .ok()
        .filter(|seconds| LISTEN_SECONDS.contains(seconds))
        .ok_or_else(|| {
            let (from, to) = (LISTEN_SECONDS.start(), LISTEN_SECONDS.end());
            CliError::Usage(format!("expected {from} to {to} seconds, got: {seconds}"))
        })?;
    let usages = usages
        .iter()
        .map(|text| match parse_usage(text)? {
            (page, _) if page < FIRST_VENDOR_PAGE => Err(CliError::Usage(format!(
                "{text} may carry what is typed; only usage pages from ff00 can be listened to"
            ))),
            usage => Ok(usage),
        })
        .collect::<Result<_, _>>()?;
    Ok(Listen {
        ids,
        usages,
        duration: std::time::Duration::from_secs(seconds),
    })
}

fn listen_usage() -> CliError {
    CliError::Usage("usage: hid listen <VID:PID> <USAGE_PAGE[:USAGE]>... <SECONDS>".to_owned())
}

/// The paths of the collections to listen to, each of them once: one that is
/// opened twice would print every report twice.
fn listen_paths<'a>(
    interfaces: &'a [HidInterface],
    (vendor_id, product_id): (u16, u16),
    usages: &[(u16, Option<u16>)],
) -> Result<Vec<&'a str>, CliError> {
    let mut paths = Vec::new();
    for &(page, usage) in usages {
        let interface = find_interface(interfaces, vendor_id, product_id, page, usage)?;
        if !paths.contains(&interface.path.as_str()) {
            paths.push(interface.path.as_str());
        }
    }
    Ok(paths)
}

/// `hid listen <VID:PID> <usage_page[:usage]>... <seconds>`: prints every
/// report of these collections as it arrives. Sends nothing.
fn hid_listen(args: &[String]) -> Result<String, CliError> {
    use std::io::Write;
    use std::time::Instant;

    use mygearpanel_core::{Error, Transport};

    let Listen {
        ids: (vendor_id, product_id),
        usages,
        duration,
    } = parse_listen(args)?;
    let all = interfaces()?;
    let paths = listen_paths(&all, (vendor_id, product_id), &usages)?;
    let Some((first, others)) = paths.split_first() else {
        return Err(listen_usage());
    };
    let mut transport = mygearpanel_win::HidInterfaceTransport::open(first, others)
        .map_err(|err| CliError::Failed(format!("cannot open the collections: {err}")))?;

    // Each line goes out at once: the reader follows what happens now.
    let print = |line: String| {
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "{line}")
            .and_then(|()| stdout.flush())
            .map_err(|err| CliError::Failed(format!("cannot print: {err}")))
    };
    print(format!("listening for {} s", duration.as_secs()))?;
    let start = Instant::now();
    let mut buf = [0_u8; HID_READ_BUFFER];
    let mut count = 0_usize;
    while let Some(remaining) = duration.checked_sub(start.elapsed()) {
        match transport.read(&mut buf, remaining) {
            Ok(len) => {
                count += 1;
                let seconds = start.elapsed().as_secs_f64();
                print(format!("+{seconds:.3} < {}", format_hex(&buf[..len])))?;
            }
            Err(Error::Timeout) => {}
            Err(err) => return Err(CliError::Failed(format!("read failed: {err}"))),
        }
    }
    let plural = if count == 1 { "" } else { "s" };
    Ok(format!("{count} report{plural}"))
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

/// Like [`find_interface`], but without a usage the usage page must fit one
/// collection only, so that nothing is written to one that was not meant.
fn find_only_interface(
    interfaces: &[HidInterface],
    vendor_id: u16,
    product_id: u16,
    usage_page: u16,
    usage: Option<u16>,
) -> Result<&HidInterface, CliError> {
    let fitting: Vec<HidInterface> = interfaces
        .iter()
        .filter(|i| {
            (i.vendor_id, i.product_id, i.usage_page) == (vendor_id, product_id, usage_page)
        })
        .cloned()
        .collect();
    if usage.is_none() && fitting.len() > 1 {
        return Err(CliError::Usage(format!(
            "usage page {usage_page:04x} fits several collections, add the usage of one:\n{}",
            format_hid_list(&fitting)
        )));
    }
    find_interface(interfaces, vendor_id, product_id, usage_page, usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args<const N: usize>(words: [&str; N]) -> Vec<String> {
        words.map(str::to_owned).to_vec()
    }

    #[test]
    fn listen_refuses_collections_that_carry_typing() {
        for usage in ["0001:0006", "0001:0002", "000c:0001", "0001", "feff"] {
            let result = parse_listen(&args(["0c45:fefe", "ff60", usage, "5"]));

            assert!(matches!(result, Err(CliError::Usage(_))), "{usage}");
        }
    }

    #[test]
    fn listen_takes_several_vendor_collections() {
        let listen = parse_listen(&args(["0c45:fefe", "ff60:0061", "ffff:0001", "30"])).unwrap();

        assert_eq!(listen.ids, (0x0C45, 0xFEFE));
        assert_eq!(listen.usages, [(0xFF60, Some(0x61)), (0xFFFF, Some(1))]);
        assert_eq!(listen.duration, std::time::Duration::from_secs(30));
    }

    #[test]
    fn listen_takes_the_first_vendor_page_and_the_longest_and_shortest_time() {
        for seconds in ["1", "600"] {
            let listen = parse_listen(&args(["0c45:fefe", "ff00", seconds])).unwrap();

            assert_eq!(listen.usages, [(0xFF00, None)]);
            assert_eq!(listen.duration.as_secs().to_string(), seconds);
        }
    }

    #[test]
    fn listen_opens_a_collection_named_twice_only_once() {
        let all = [
            iface(0x0c45, 0xfefe, 0xff60, "requests"),
            iface(0x0c45, 0xfefe, 0xffff, "status"),
        ];
        let usages = [(0xff60, None), (0xffff, None), (0xff60, Some(1))];

        let paths = listen_paths(&all, (0x0c45, 0xfefe), &usages).unwrap();

        assert_eq!(paths, ["requests", "status"]);
    }

    #[test]
    fn listen_without_a_collection_or_a_valid_time_is_a_usage_error() {
        for words in [
            args(["0c45:fefe", "ff60", "0"]),
            args(["0c45:fefe", "ff60", "601"]),
            args(["0c45:fefe", "ff60", "ffff"]),
            args(["0c45:fefe", "30"]),
            args(["0c45:fefe"]),
            Vec::new(),
        ] {
            let result = parse_listen(&words);

            assert!(matches!(result, Err(CliError::Usage(_))), "{words:?}");
        }
    }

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
    fn find_only_interface_refuses_a_page_that_fits_several() {
        let mut long = iface(0x046d, 0xc54d, 0xff00, "long");
        long.usage = 2;
        let all = [
            iface(0x046d, 0xc54d, 0xff00, "short"),
            long,
            iface(0x046d, 0xc54d, 0xff01, "single"),
        ];
        let find = |page, usage| find_only_interface(&all, 0x046d, 0xc54d, page, usage);

        let Err(CliError::Usage(text)) = find(0xff00, None) else {
            panic!("an unclear collection was taken");
        };
        assert!(
            text.contains("ff00:0001 short") && text.contains("ff00:0002 long"),
            "{text}"
        );
        assert_eq!(find(0xff00, Some(2)).unwrap().path, "long");
        assert_eq!(find(0xff01, None).unwrap().path, "single");
    }

    #[test]
    fn find_interface_without_match_is_runtime_error() {
        let all = [iface(0x046d, 0xc54d, 0x0001, "mouse")];

        let err = find_interface(&all, 0x046d, 0xc54d, 0xff00, None).unwrap_err();

        assert!(matches!(err, CliError::Failed(_)));
    }
}
