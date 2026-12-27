//! Texts that come from the files of the user, ready to be shown.

/// Letters of a text that are kept: many more than fit in a window.
pub const LETTERS: usize = 500;

/// A text in one line and without letters that change how the others are written, such as those that turn the
/// direction of the text. Nothing if it is empty.
pub fn cleaned(text: &str) -> Option<String> {
    cleaned_to(text, LETTERS)
}

/// The same, with up to that many letters.
pub fn cleaned_to(text: &str, letters: usize) -> Option<String> {
    let text: String = text
        .split(|letter: char| letter.is_whitespace() || letter.is_control())
        .filter(|word| !word.is_empty())
        .flat_map(|word| [" ", word])
        .flat_map(str::chars)
        .skip(1)
        .filter(|letter| !changes_others(*letter))
        .take(letters)
        .collect();
    (!text.trim().is_empty()).then_some(text)
}

/// A text that has to stay as it is, such as the path of a folder, but without the letters that change how the others
/// are written.
pub fn steady(text: &str) -> String {
    text.chars()
        .filter(|letter| !letter.is_control() && !changes_others(*letter))
        .collect()
}

/// The marks of direction, those that open and close a part with another one, and the one of the order of bytes.
fn changes_others(letter: char) -> bool {
    matches!(
        letter,
        '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_in_one_line_and_not_endless() {
        assert_eq!(cleaned("  Marea\r\n baja\0").as_deref(), Some("Marea baja"));
        assert_eq!(cleaned("\u{FEFF} \t\0"), None);
        assert_eq!(cleaned("\u{200E}"), None);
        assert_eq!(cleaned(&"ñ".repeat(LETTERS + 1)), Some("ñ".repeat(LETTERS)));
    }

    #[test]
    fn a_path_keeps_its_spaces() {
        assert_eq!(steady("D:\\My  Photos\\a\u{202E}b"), "D:\\My  Photos\\ab");
    }

    #[test]
    fn nothing_turns_the_direction_of_the_text() {
        for mark in [
            '\u{061C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}',
        ] {
            let text = format!("a{mark}b");
            assert_eq!(cleaned(&text).as_deref(), Some("ab"), "{mark:?}");
        }
        // Texts that are written from right to left stay as they are.
        assert_eq!(cleaned("שיר ערב").as_deref(), Some("שיר ערב"));
    }
}
