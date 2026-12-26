//! Days and dates of a time in seconds since 1970, without asking the system.

/// The seconds of a day.
pub(crate) const SECONDS_PER_DAY: u64 = 86_400;

/// A day of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Date {
    /// The year, e.g. 2026.
    pub year: u64,
    /// The month from 1 to 12.
    pub month: usize,
    /// The day of the month from 1.
    pub day: u64,
}

impl Date {
    /// Returns the date `unix` seconds after 1970-01-01.
    pub(crate) fn of(unix: u64) -> Self {
        const DAYS_PER_400_YEARS: u64 = 146_097;
        // Days from 0000-03-01 to 1970-01-01. Counting years from March puts
        // the leap day at the end of a year, which keeps the month sums simple.
        const DAYS_TO_EPOCH: u64 = 719_468;
        // The months in the order of such a year, with their first days in it.
        const MONTHS: [(usize, u64); 12] = [
            (3, 0),
            (4, 31),
            (5, 61),
            (6, 92),
            (7, 122),
            (8, 153),
            (9, 184),
            (10, 214),
            (11, 245),
            (12, 275),
            (1, 306),
            (2, 337),
        ];

        let days = unix / SECONDS_PER_DAY + DAYS_TO_EPOCH;
        let era = days / DAYS_PER_400_YEARS;
        let day_of_era = days % DAYS_PER_400_YEARS;
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524
            - day_of_era / (DAYS_PER_400_YEARS - 1))
            / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let begun = MONTHS.iter().rev().find(|(_, first)| *first <= day_of_year);
        let (month, first) = begun.copied().unwrap_or(MONTHS[0]);
        Self {
            year: era * 400 + year_of_era + u64::from(month <= 2),
            month,
            day: day_of_year - first + 1,
        }
    }

    /// Returns the date without its year, with the name of its month from
    /// `months`: "2 Dec".
    pub(crate) fn day_and_month(self, months: &[&str; 12]) -> String {
        format!("{} {}", self.day, months[self.month - 1])
    }
}

/// Returns the day of the week of `unix`: 0 is Monday, 6 is Sunday.
pub(crate) fn weekday(unix: u64) -> usize {
    // 1970-01-01 was a Thursday.
    let day = (unix / SECONDS_PER_DAY + 3) % 7;
    usize::try_from(day).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_and_weekday_of_known_days() {
        for (days, date, day) in [
            (0, (1970, 1, 1), 3),
            (59, (1970, 3, 1), 6),
            (11_016, (2000, 2, 29), 1),
            (11_017, (2000, 3, 1), 2),
            (20_818, (2026, 12, 31), 3),
            (20_819, (2027, 1, 1), 4),
        ] {
            let unix = days * SECONDS_PER_DAY + 86_399;
            let Date {
                year,
                month,
                day: day_of_month,
            } = Date::of(unix);

            assert_eq!((year, month, day_of_month), date, "{days}");
            assert_eq!(weekday(unix), day, "{days}");
        }
    }
}
