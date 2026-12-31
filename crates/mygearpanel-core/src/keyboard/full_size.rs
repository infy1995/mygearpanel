//! The keys that every full-size US keyboard has at the same places.

use super::KeyboardPart;
use crate::control::PartId;

/// Where the blocks of keys of a full-size US keyboard (ANSI) are, in the unit
/// of [`Place`](super::Place). A letter key is 100 wide and high.
///
/// The keys have the numbers of their HID usages. What differs between
/// keyboards is not here: the row with the space bar, extra keys and the
/// numbers of the Shift keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FullSizeKeys {
    /// Left end of the letters.
    pub letters: u16,
    /// Left end of the arrow keys and the keys above them.
    pub arrows: u16,
    /// Left end of the number pad.
    pub numbers: u16,
    /// Top of the row with Esc.
    pub function: u16,
    /// Top of the row with the digits; the others follow without a gap.
    pub digits: u16,
}

impl FullSizeKeys {
    /// Returns the top of the row with the space bar.
    #[must_use]
    pub const fn bottom(self) -> u16 {
        self.digits + 400
    }

    /// Returns the row from Esc to Pause.
    #[must_use]
    pub const fn function_row(self) -> [KeyboardPart; 16] {
        let (y, letters, arrows) = (self.function, self.letters, self.arrows);
        [
            key(41, "Esc", letters, y),
            key(58, "F1", letters + 200, y),
            key(59, "F2", letters + 300, y),
            key(60, "F3", letters + 400, y),
            key(61, "F4", letters + 500, y),
            key(62, "F5", letters + 650, y),
            key(63, "F6", letters + 750, y),
            key(64, "F7", letters + 850, y),
            key(65, "F8", letters + 950, y),
            key(66, "F9", letters + 1100, y),
            key(67, "F10", letters + 1200, y),
            key(68, "F11", letters + 1300, y),
            key(69, "F12", letters + 1400, y),
            key(70, "Prt", arrows, y),
            key(71, "Scr", arrows + 100, y),
            key(72, "Pau", arrows + 200, y),
        ]
    }

    /// Returns the row with the digits.
    #[must_use]
    pub const fn digit_row(self) -> [KeyboardPart; 21] {
        let y = self.digits;
        let (letters, arrows, numbers) = (self.letters, self.arrows, self.numbers);
        [
            key(53, "`", letters, y),
            key(30, "1", letters + 100, y),
            key(31, "2", letters + 200, y),
            key(32, "3", letters + 300, y),
            key(33, "4", letters + 400, y),
            key(34, "5", letters + 500, y),
            key(35, "6", letters + 600, y),
            key(36, "7", letters + 700, y),
            key(37, "8", letters + 800, y),
            key(38, "9", letters + 900, y),
            key(39, "0", letters + 1000, y),
            key(45, "-", letters + 1100, y),
            key(46, "=", letters + 1200, y),
            KeyboardPart::key(42, "Back", letters + 1300, y, 200, 100).shorter(&["Bsp"]),
            key(73, "Ins", arrows, y),
            key(74, "Home", arrows + 100, y).shorter(&["Hom", "Hm"]),
            key(75, "PgUp", arrows + 200, y).shorter(&["PgU"]),
            key(83, "Num", numbers, y).shorter(&["Nm"]),
            key(84, "/", numbers + 100, y),
            key(85, "*", numbers + 200, y),
            key(86, "-", numbers + 300, y),
        ]
    }

    /// Returns the row with Q, and the plus that reaches into the next row.
    #[must_use]
    pub const fn upper_row(self) -> [KeyboardPart; 21] {
        let y = self.digits + 100;
        let (letters, arrows, numbers) = (self.letters, self.arrows, self.numbers);
        [
            KeyboardPart::key(43, "Tab", letters, y, 150, 100),
            key(20, "Q", letters + 150, y),
            key(26, "W", letters + 250, y),
            key(8, "E", letters + 350, y),
            key(21, "R", letters + 450, y),
            key(23, "T", letters + 550, y),
            key(28, "Y", letters + 650, y),
            key(24, "U", letters + 750, y),
            key(12, "I", letters + 850, y),
            key(18, "O", letters + 950, y),
            key(19, "P", letters + 1050, y),
            key(47, "[", letters + 1150, y),
            key(48, "]", letters + 1250, y),
            KeyboardPart::key(49, "\\", letters + 1350, y, 150, 100),
            key(76, "Del", arrows, y),
            key(77, "End", arrows + 100, y),
            key(78, "PgDn", arrows + 200, y).shorter(&["PgD"]),
            key(95, "7", numbers, y),
            key(96, "8", numbers + 100, y),
            key(97, "9", numbers + 200, y),
            KeyboardPart::key(87, "+", numbers + 300, y, 100, 200),
        ]
    }

    /// Returns the row with A.
    #[must_use]
    pub const fn home_row(self) -> [KeyboardPart; 16] {
        let (y, letters, numbers) = (self.digits + 200, self.letters, self.numbers);
        [
            KeyboardPart::key(57, "Caps", letters, y, 175, 100).shorter(&["Cap"]),
            key(4, "A", letters + 175, y),
            key(22, "S", letters + 275, y),
            key(7, "D", letters + 375, y),
            key(9, "F", letters + 475, y),
            key(10, "G", letters + 575, y),
            key(11, "H", letters + 675, y),
            key(13, "J", letters + 775, y),
            key(14, "K", letters + 875, y),
            key(15, "L", letters + 975, y),
            key(51, ";", letters + 1075, y),
            key(52, "'", letters + 1175, y),
            KeyboardPart::key(40, "Enter", letters + 1275, y, 225, 100).shorter(&["Ent"]),
            key(92, "4", numbers, y),
            key(93, "5", numbers + 100, y),
            key(94, "6", numbers + 200, y),
        ]
    }

    /// Returns the row with Z between the left and the right one of `shifts`,
    /// and the Enter of the number pad that reaches into the next row.
    #[must_use]
    pub const fn lower_row(self, shifts: [PartId; 2]) -> [KeyboardPart; 17] {
        let y = self.digits + 300;
        let (letters, arrows, numbers) = (self.letters, self.arrows, self.numbers);
        [
            KeyboardPart::key(shifts[0].0, "Shift", letters, y, 225, 100).shorter(&["Shf"]),
            key(29, "Z", letters + 225, y),
            key(27, "X", letters + 325, y),
            key(6, "C", letters + 425, y),
            key(25, "V", letters + 525, y),
            key(5, "B", letters + 625, y),
            key(17, "N", letters + 725, y),
            key(16, "M", letters + 825, y),
            key(54, ",", letters + 925, y),
            key(55, ".", letters + 1025, y),
            key(56, "/", letters + 1125, y),
            KeyboardPart::key(shifts[1].0, "Shift", letters + 1225, y, 275, 100).shorter(&["Shf"]),
            key(82, "↑", arrows + 100, y),
            key(89, "1", numbers, y),
            key(90, "2", numbers + 100, y),
            key(91, "3", numbers + 200, y),
            KeyboardPart::key(88, "Ent", numbers + 300, y, 100, 200),
        ]
    }

    /// Returns what is right of the row with the space bar: the arrows and the
    /// last keys of the number pad.
    #[must_use]
    pub const fn bottom_right(self) -> [KeyboardPart; 5] {
        let (y, arrows, numbers) = (self.bottom(), self.arrows, self.numbers);
        [
            key(80, "←", arrows, y),
            key(81, "↓", arrows + 100, y),
            key(79, "→", arrows + 200, y),
            KeyboardPart::key(98, "0", numbers, y, 200, 100),
            key(99, ".", numbers + 200, y),
        ]
    }
}

/// Returns a key as wide as a letter.
const fn key(id: u8, label: &'static str, x: u16, y: u16) -> KeyboardPart {
    KeyboardPart::key(id, label, x, y, 100, 100)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::super::PartLabel;
    use super::*;

    #[test]
    fn full_size_keys_are_all_but_the_row_of_the_space_bar_once() {
        let keys = FullSizeKeys {
            letters: 0,
            arrows: 1525,
            numbers: 1850,
            function: 0,
            digits: 125,
        };

        let mut ids: Vec<u8> = keys.function_row().map(|part| part.id.0).into();
        ids.extend(keys.digit_row().map(|part| part.id.0));
        ids.extend(keys.upper_row().map(|part| part.id.0));
        ids.extend(keys.home_row().map(|part| part.id.0));
        let shifts = [PartId(0xE1), PartId(0xE5)];
        ids.extend(keys.lower_row(shifts).map(|part| part.id.0));
        ids.extend(keys.bottom_right().map(|part| part.id.0));

        // A US keyboard has 104 keys, 8 of them in the row of the space bar.
        assert_eq!(ids.len(), 96);
        assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), 96);
    }

    #[test]
    fn full_size_keys_with_a_long_label_have_shorter_ones() {
        let keys = FullSizeKeys {
            letters: 0,
            arrows: 1525,
            numbers: 1850,
            function: 0,
            digits: 125,
        };
        let parts: Vec<KeyboardPart> = keys
            .digit_row()
            .into_iter()
            .chain(keys.upper_row())
            .collect();

        for (label, shorter) in [
            ("Home", &["Hom", "Hm"][..]),
            ("Back", &["Bsp"]),
            ("Num", &["Nm"]),
            ("PgUp", &["PgU"]),
            ("PgDn", &["PgD"]),
            ("Ins", &[]),
        ] {
            let part = parts
                .iter()
                .find(|part| part.label == PartLabel::Printed(label));
            assert_eq!(part.map(|part| part.short), Some(shorter), "{label}");
        }
    }
}
