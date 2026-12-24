//! Language and regional settings of Windows.

use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::core::PWSTR;

/// The display languages of the user, preferred first, as names such as `es-MX`.
///
/// Empty if Windows does not answer.
pub fn display_languages() -> Vec<String> {
    let mut count = 0;
    let mut length = 0;
    // SAFETY: without a buffer, Windows only writes the length it needs.
    let measured =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) };
    if measured.is_err() {
        return Vec::new();
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: `buffer` holds the `length` units that Windows is told about.
    let filled = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
    };
    if filled.is_err() {
        return Vec::new();
    }
    // The names are separated by a zero and the list ends with two.
    buffer
        .split(|unit| *unit == 0)
        .filter(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::display_languages;

    #[test]
    fn windows_reports_at_least_one_language() {
        let languages = display_languages();
        assert!(!languages.is_empty());
        assert!(
            languages
                .iter()
                .all(|name| name.len() >= 2 && !name.contains('\0'))
        );
    }
}
