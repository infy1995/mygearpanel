//! The language of the Windows user interface.

use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::core::PWSTR;

/// Returns the user's preferred display language as a BCP 47 tag, e.g.
/// `pl-PL`.
///
/// This is the language Windows itself is shown in (Settings, "Windows
/// display language"), not the regional format. Returns `None` if Windows
/// does not answer; callers then fall back to a default language.
#[must_use]
pub fn user_language() -> Option<String> {
    let mut count = 0;
    let mut length = 0;
    // SAFETY: without a buffer the call only writes the needed length (in
    // UTF-16 units) and the language count to the two live locals.
    let sized = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, None, &raw mut length)
    };
    sized.ok()?;
    let mut buffer = vec![0_u16; usize::try_from(length).ok()?];
    // SAFETY: `buffer` holds exactly `length` UTF-16 units, the size Windows
    // asked for above, and lives until the call returns.
    let filled = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &raw mut count,
            Some(PWSTR(buffer.as_mut_ptr())),
            &raw mut length,
        )
    };
    filled.ok()?;
    // The buffer holds null-terminated names, most preferred first, and ends
    // with an empty name.
    let first = buffer.split(|&unit| unit == 0).next()?;
    (!first.is_empty()).then(|| String::from_utf16_lossy(first))
}
