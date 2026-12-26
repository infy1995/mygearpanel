//! A clock that stands still while the computer sleeps.

use std::time::Duration;

use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;

/// Windows counts in steps of 100 ns.
const NANOSECONDS_PER_STEP: u64 = 100;

/// Returns how long the computer has been awake since it started; `None` if
/// Windows cannot tell.
#[must_use]
pub fn awake_time() -> Option<Duration> {
    let mut steps = 0;
    // SAFETY: the pointer is to a local that outlives the call.
    let is_known = unsafe { QueryUnbiasedInterruptTime(&raw mut steps) }.as_bool();
    is_known.then(|| Duration::from_nanos(steps.saturating_mul(NANOSECONDS_PER_STEP)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn awake_time_goes_on() {
        let before = awake_time().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let passed = awake_time().unwrap().saturating_sub(before);

        assert!(passed >= Duration::from_millis(20), "{passed:?}");
        assert!(passed < Duration::from_secs(30), "{passed:?}");
    }
}
