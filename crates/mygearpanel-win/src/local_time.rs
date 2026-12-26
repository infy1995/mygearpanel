//! The local clock for any moment, with the summer time of that day.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
};

use crate::Error;

/// The seconds from 1601, where the time of Windows starts, to 1970.
const SECONDS_TO_1970: u64 = 11_644_473_600;

/// Windows counts in steps of 100 ns.
const STEPS_PER_SECOND: u64 = 10_000_000;

/// Returns what the clock on the wall shows at `unix` (seconds since 1970, UTC),
/// also as seconds since 1970. If Windows cannot tell, that is `unix` itself.
#[must_use]
pub fn local_time(unix: u64) -> u64 {
    to_local(unix).unwrap_or(unix)
}

fn to_local(unix: u64) -> Result<u64, Error> {
    let steps = unix
        .saturating_add(SECONDS_TO_1970)
        .saturating_mul(STEPS_PER_SECOND);
    let time = file_time(steps);
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let mut local_time = FILETIME::default();
    // SAFETY: both pointers are to locals that outlive the call.
    unsafe { FileTimeToSystemTime(&raw const time, &raw mut utc) }?;
    // SAFETY: as above; no time zone means the one of the computer.
    unsafe { SystemTimeToTzSpecificLocalTimeEx(None, &raw const utc, &raw mut local) }?;
    // SAFETY: as above.
    unsafe { SystemTimeToFileTime(&raw const local, &raw mut local_time) }?;
    let steps = u64::from(local_time.dwHighDateTime) << 32 | u64::from(local_time.dwLowDateTime);
    Ok((steps / STEPS_PER_SECOND).saturating_sub(SECONDS_TO_1970))
}

/// Splits `steps` of 100 ns into the two halves Windows wants.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the lower half is what is wanted"
)]
const fn file_time(steps: u64) -> FILETIME {
    FILETIME {
        dwLowDateTime: steps as u32,
        dwHighDateTime: (steps >> 32) as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_is_whole_minutes_and_at_most_a_day_away() {
        for unix in [1_767_225_600, 1_782_864_000] {
            let shift = local_time(unix).abs_diff(unix);

            assert!(shift <= 14 * 3600, "{shift}");
            assert_eq!(shift % 60, 0);
        }
    }

    #[test]
    fn local_time_that_windows_cannot_tell_stays() {
        assert_eq!(local_time(u64::MAX), u64::MAX);
    }
}
