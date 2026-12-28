//! The text of a backup: what a device has stored, for a file.
//!
//! The first line names the format, its version and the device. Then comes one
//! line per block: its name and its contents in hexadecimal digits. The last line
//! is `end`, so a file that was cut off can be told from a whole one. [`Backup`] is such a
//! text that was read again, to put back what is in it.

use std::fmt::Write;

use crate::{DeviceInfo, Equalizer, Error, KeyColors, KeyLayer, Result, Setting, SettingKind};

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

/// The blocks of a backup that was read from a file. What is in them, only the driver
/// knows ([`Device::decode_backup`](crate::Device::decode_backup)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    /// The name of each block and its contents, in the order of the file.
    blocks: Vec<(String, Vec<u8>)>,
}

impl Backup {
    /// Reads `content`, a whole backup of the device `info`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if it is not one from its first line to its last, if a
    /// line between them is not a block, or if a block is there twice.
    pub fn parse(content: &[u8], info: &DeviceInfo) -> Result<Self> {
        if !is_whole_backup(content, info) {
            return Err(damaged("it is not a whole backup of this model"));
        }
        let text = std::str::from_utf8(content).unwrap_or_default();
        let mut blocks: Vec<(String, Vec<u8>)> = Vec::new();
        // The first line and the last one were checked.
        let lines = text.lines().skip(1).take_while(|line| *line != LAST_LINE);
        for line in lines {
            let block = line.split_once(' ');
            let block = block.and_then(|(name, digits)| Some((name, bytes_of(digits)?)));
            let (name, contents) = block.ok_or_else(|| damaged("a line is not a block"))?;
            if blocks.iter().any(|(other, _)| other == name) {
                return Err(damaged("a block is there twice"));
            }
            blocks.push((name.to_owned(), contents));
        }
        // An end in the middle would leave out the blocks after it.
        if text.lines().count() != blocks.len() + 2 {
            return Err(damaged("it ends in the middle"));
        }
        Ok(Self { blocks })
    }

    /// Returns the contents of the block `name`, or `None` if it is not there.
    #[must_use]
    pub fn block(&self, name: &str) -> Option<&[u8]> {
        let block = self.blocks.iter().find(|(other, _)| other == name);
        block.map(|(_, contents)| contents.as_slice())
    }

    /// Returns the names of all blocks.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.blocks.iter().map(|(name, _)| name.as_str())
    }
}

/// What a backup holds that can be put back, each in the form that a change of it takes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupContents {
    /// Single settings. What the device cannot tell is unknown in them too, such as the
    /// [color of a light](crate::StoredColor::Unknown).
    pub settings: Vec<Setting>,
    /// The settings that have a value in the backup that is not known, so they cannot be
    /// put back.
    pub unknown: Vec<SettingKind>,
    /// What the keys do, for [`Device::restore_keys`](crate::Device::restore_keys).
    pub keys: Vec<(KeyLayer, KeyTable)>,
    /// The colors of the keys.
    pub key_colors: Option<KeyColors>,
    /// The curves of the equalizers that use none of the presets, each for
    /// [`Device::set_custom_curve`](crate::Device::set_custom_curve).
    pub curves: Vec<(Equalizer, String)>,
}

/// What all keys do on one layer, in the form of the device. Only its driver can read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyTable(pub Vec<u8>);

/// What a [`KeyTable`] would change in a keyboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyTableChanges {
    /// How many keys would do something else.
    pub changed: usize,
    /// How many keys play a macro now and keep it, although the table has other work.
    pub kept_macros: usize,
    /// How many keys play a macro in the table and get their default: a table does not
    /// hold the macros.
    pub lost_macros: usize,
    /// How many keys get their default because the other key of their pair in the table
    /// plays a macro now.
    pub lost_pairs: usize,
    /// Whether the table has the factory reset on its key, which does something else now
    /// and keeps that.
    pub leaves_out_reset: bool,
}

/// Returns the bytes that `digits`, two for each, stand for, or `None` if they do not.
fn bytes_of(digits: &str) -> Option<Vec<u8>> {
    let (pairs, []) = digits.as_bytes().as_chunks::<2>() else {
        return None;
    };
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let bytes = pairs.iter().map(|&[high, low]| {
        let byte = digit(high)? * 16 + digit(low)?;
        u8::try_from(byte).ok()
    });
    bytes.collect()
}

/// Returns the error for a backup that cannot be used because of `reason`.
fn damaged(reason: &str) -> Error {
    Error::Protocol {
        message: format!("the backup cannot be used: {reason}"),
    }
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
    fn backup_that_was_written_is_read_again() {
        let blocks = [("settings", vec![0x00, 0xAB]), ("keys", vec![0x0C])];
        let text = backup_text(&info(0x80CC), &blocks);

        let backup = Backup::parse(text.as_bytes(), &info(0x80CC)).unwrap();

        assert_eq!(backup.names().collect::<Vec<_>>(), ["settings", "keys"]);
        assert_eq!(backup.block("settings"), Some(&[0x00, 0xAB][..]));
        assert_eq!(backup.block("keys"), Some(&[0x0C][..]));
        assert_eq!(backup.block("lighting"), None);
    }

    #[test]
    fn backup_with_anything_wrong_in_it_is_not_read() {
        let first = "mygearpanel-keyboard-backup 1 0c45:80cc";
        for lines in [
            "keys 0\n",
            "keys 0g\n",
            "keys +1\n",
            "keys é\n",
            "keys\n",
            "\n",
            "keys 00\nkeys 00\n",
            "keys 00\nend\nsettings 00\n",
        ] {
            let text = format!("{first}\n{lines}end\n");

            let result = Backup::parse(text.as_bytes(), &info(0x80CC));

            assert!(matches!(result, Err(Error::Protocol { .. })), "{lines:?}");
        }
        let text = backup_text(&info(0x80CC), &[("keys", vec![0x0C])]);
        assert!(Backup::parse(text.as_bytes(), &info(0x80CD)).is_err());
        assert!(Backup::parse(&text.as_bytes()[..text.len() - 1], &info(0x80CC)).is_err());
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
