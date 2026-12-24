//! What several end-to-end tests share.

use leview_win::locale::display_languages;

/// The text that Leview must show with the language that Windows has now.
pub fn expected<'a>(spanish: &'a str, english: &'a str) -> &'a str {
    let in_spanish = display_languages()
        .first()
        .is_some_and(|name| name.starts_with("es"));
    if in_spanish { spanish } else { english }
}
