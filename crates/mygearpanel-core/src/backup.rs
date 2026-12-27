//! The text of a backup: what a device has stored, for a file.
//!
//! The first line names the format, its version and the device. Then comes one
//! line per block: its name and its contents in hexadecimal digits. The last line
//! is `end`, so a file that was cut off can be told from a whole one.

use std::fmt::Write;

use crate::DeviceInfo;

/// The last line of a whole backup.
const LAST_LINE: &str = "end";

/// Returns the backup of the device `info` with `blocks`, each a name without
/// spaces and its contents.
#[must_use]
pub fn backup_text(info: &DeviceInfo, blocks: &[(&str, Vec<u8>)]) -> String {
    let mut text = first_line(info);
    text.push('\n');
    for (name, contents) in blocks {
        text.push_str(name);
        text.push(' ');
        for byte in contents {
            // Writing to a string cannot fail.
            let _ = write!(text, "{byte:02x}");
        }
        text.push('\n');
    }
    text.push_str(LAST_LINE);
    text.push('\n');
    text
}

/// Tells whether `content`, read from a file, is a backup of the device `info`
/// from its first line to its last. The lines between are not checked.
#[must_use]
pub fn is_whole_backup(content: &[u8], info: &DeviceInfo) -> bool {
    std::str::from_utf8(content).is_ok_and(|text| {
        let mut lines = text.lines();
        text.ends_with('\n')
            && lines.next() == Some(first_line(info).as_str())
            && lines.next_back() == Some(LAST_LINE)
    })
}

/// Returns the first line of a backup of the device `info`.
fn first_line(info: &DeviceInfo) -> String {
    format!(
        "mygearpanel-{}-backup 1 {:04x}:{:04x}",
        info.kind.name(),
        info.vendor_id,
        info.product_id
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceKind;

    fn info(product_id: u16) -> DeviceInfo {
        DeviceInfo {
            vendor_id: 0x0C45,
            product_id,
            name: "Keyboard".to_owned(),
            kind: DeviceKind::Keyboard,
        }
    }

    #[test]
    fn backup_text_has_a_first_line_the_blocks_and_an_end() {
        let blocks = [("settings", vec![0x00, 0xAB]), ("keys", vec![0x0C])];

        let text = backup_text(&info(0x80CC), &blocks);

        assert_eq!(
            text,
            "mygearpanel-keyboard-backup 1 0c45:80cc\nsettings 00ab\nkeys 0c\nend\n"
        );
        assert!(is_whole_backup(text.as_bytes(), &info(0x80CC)));
    }

    #[test]
    fn backup_text_names_the_kind_of_the_device() {
        let mut headset = info(0x80CC);
        headset.kind = DeviceKind::Headset;

        let text = backup_text(&headset, &[]);

        assert_eq!(text, "mygearpanel-headset-backup 1 0c45:80cc\nend\n");
        assert!(is_whole_backup(text.as_bytes(), &headset));
        assert!(!is_whole_backup(text.as_bytes(), &info(0x80CC)));
    }

    #[test]
    fn backup_cut_off_anywhere_is_not_whole() {
        let blocks = [("settings", vec![0x00, 0xAB]), ("keys", vec![0x0C])];
        let text = backup_text(&info(0x80CC), &blocks);

        for len in 0..text.len() {
            assert!(!is_whole_backup(&text.as_bytes()[..len], &info(0x80CC)));
        }
        assert!(!is_whole_backup(&vec![0; text.len()], &info(0x80CC)));
    }

    #[test]
    fn backup_of_another_device_or_version_does_not_count() {
        let text = backup_text(&info(0x80CC), &[]);

        assert!(!is_whole_backup(text.as_bytes(), &info(0x80CD)));
        let newer = text.replace("backup 1", "backup 2");
        assert!(!is_whole_backup(newer.as_bytes(), &info(0x80CC)));
    }
}
