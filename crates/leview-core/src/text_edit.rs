//! What happens to the text of a field while the user writes in it. It knows nothing of windows or keys.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// How far the cursor goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

/// A text with a cursor, of one line unless it is said otherwise. Positions are bytes, always between two characters as a person sees them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    text: String,
    /// Where the selection began. Without a selection, it is the same as the cursor.
    anchor: usize,
    cursor: usize,
    /// What an input method is still composing.
    marked: Option<Range<usize>>,
    has_lines: bool,
}

impl TextEdit {
    /// The cursor is at the end.
    pub fn new(text: &str) -> Self {
        let text = one_line(text);
        let end = text.len();
        Self {
            text,
            anchor: end,
            cursor: end,
            marked: None,
            has_lines: false,
        }
    }

    /// One in which the user can write several lines. The cursor is at the end.
    pub fn with_lines(text: &str) -> Self {
        let text = lines(text);
        let end = text.len();
        Self {
            text,
            anchor: end,
            cursor: end,
            marked: None,
            has_lines: true,
        }
    }

    fn clean(&self, text: &str) -> String {
        if self.has_lines {
            lines(text)
        } else {
            one_line(text)
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Whether the cursor is at the beginning of the selection.
    pub fn is_reversed(&self) -> bool {
        self.cursor < self.anchor
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Takes the cursor to a position. `selecting` leaves the other end of the selection where it was.
    pub fn move_to(&mut self, position: usize, selecting: bool) {
        self.cursor = self.boundary(position);
        if !selecting {
            self.anchor = self.cursor;
        }
    }

    pub fn move_by(&mut self, motion: Motion, selecting: bool) {
        let selection = self.selection();
        let to = match motion {
            // The arrows leave a selection by its side.
            Motion::Left if !selecting && !selection.is_empty() => selection.start,
            Motion::Right if !selecting && !selection.is_empty() => selection.end,
            _ => self.after(motion),
        };
        self.move_to(to, selecting);
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.move_to(range.start, false);
        self.move_to(range.end, true);
    }

    pub fn select_all(&mut self) {
        self.select(0..self.text.len());
    }

    pub fn select_word_at(&mut self, position: usize) {
        let position = position.min(self.text.len());
        let word = self
            .text
            .split_word_bound_indices()
            .map(|(start, word)| start..start + word.len())
            .find(|word| word.contains(&position) || word.end == self.text.len());
        if let Some(word) = word {
            self.select(word);
        }
    }

    /// Puts a text in a range. Without one, in the place of what is being composed or selected.
    pub fn replace(&mut self, range: Option<Range<usize>>, text: &str) {
        let text = self.clean(text);
        let range = self.target(range);
        self.text.replace_range(range.clone(), &text);
        self.marked = None;
        // What is inserted may join what follows in one character.
        self.move_to(range.start + text.len(), false);
    }

    /// The same with a text that is still being composed. `selection` is inside of it.
    pub fn compose(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
    ) {
        let text = self.clean(text);
        let start = self.target(range.clone()).start;
        self.replace(range, &text);
        if text.is_empty() {
            return;
        }
        self.marked = Some(start..start + text.len());
        if let Some(selection) = selection {
            self.select(start + selection.start..start + selection.end);
        }
    }

    /// Removes the selection, or what there is up to where the cursor would go.
    pub fn delete(&mut self, motion: Motion) {
        if self.selection().is_empty() {
            self.move_by(motion, true);
        }
        let selection = self.selection();
        self.replace(Some(selection), "");
    }

    /// The position of a number of UTF-16 units, which is how Windows counts.
    pub fn from_utf16(&self, units: usize) -> usize {
        let mut count = 0;
        for (position, character) in self.text.char_indices() {
            if count >= units {
                return position;
            }
            count += character.len_utf16();
        }
        self.text.len()
    }

    pub fn to_utf16(&self, position: usize) -> usize {
        self.text[..position].encode_utf16().count()
    }

    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        let range = range
            .or_else(|| self.marked())
            .unwrap_or_else(|| self.selection());
        let start = self.character_boundary(range.start);
        start..self.character_boundary(range.end).max(start)
    }

    fn after(&self, motion: Motion) -> usize {
        let (text, at) = (&self.text, self.cursor);
        match motion {
            Motion::Left => text[..at]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(start, _)| start),
            Motion::Right => text[at..]
                .graphemes(true)
                .next()
                .map_or(at, |character| at + character.len()),
            Motion::WordLeft => text[..at]
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(start, _)| start),
            Motion::WordRight => text[at..]
                .unicode_word_indices()
                .map(|(start, _)| at + start)
                .find(|start| *start > at)
                .unwrap_or(text.len()),
            Motion::Start => 0,
            Motion::End => text.len(),
        }
    }

    /// The nearest place before this one where the text can be cut without breaking a character.
    fn character_boundary(&self, position: usize) -> usize {
        self.text.floor_char_boundary(position.min(self.text.len()))
    }

    /// The same for what a person sees as one character.
    fn boundary(&self, position: usize) -> usize {
        if position >= self.text.len() {
            return self.text.len();
        }
        self.text
            .grapheme_indices(true)
            .map(|(start, _)| start)
            .take_while(|start| *start <= position)
            .last()
            .unwrap_or(0)
    }
}

/// The text with only one kind of break between its lines, and nothing else that is not seen.
fn lines(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace(|letter: char| letter.is_control() && letter != '\n', " ")
}

/// The text without what does not fit in one line.
fn one_line(text: &str) -> String {
    text.trim_end_matches(['\r', '\n'])
        .replace("\r\n", " ")
        .replace(char::is_control, " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_replaces_the_selection() {
        let mut edit = TextEdit::new("#017F89");
        assert_eq!((edit.cursor(), edit.selected()), (7, ""));
        edit.replace(None, "!");
        assert_eq!(edit.text(), "#017F89!");
        edit.select(1..8);
        edit.replace(None, "FFF");
        assert_eq!((edit.text(), edit.cursor()), ("#FFF", 4));
        edit.select_all();
        edit.replace(None, "two\r\nlines\n");
        assert_eq!(edit.text(), "two lines");
    }

    #[test]
    fn a_text_with_lines_keeps_them() {
        let mut edit = TextEdit::with_lines("one\r\ntwo\n");
        assert_eq!((edit.text(), edit.cursor()), ("one\ntwo\n", 8));
        edit.replace(None, "three\rfour\tfive\u{7}");
        assert_eq!(edit.text(), "one\ntwo\nthree\nfour five ");
        edit.move_to(4, false);
        edit.delete(Motion::Left);
        assert_eq!(edit.text(), "onetwo\nthree\nfour five ");
        edit.compose(None, "a\nb", None);
        assert_eq!(edit.marked(), Some(3..6));
    }

    #[test]
    fn the_cursor_never_stops_inside_a_character() {
        // A letter with its accent apart, a family of four and a flag.
        let mut edit = TextEdit::new("e\u{301}👨‍👩‍👧‍👦🇦🇷");
        let mut stops = vec![edit.cursor()];
        while edit.cursor() > 0 {
            edit.move_by(Motion::Left, false);
            stops.push(edit.cursor());
        }
        assert_eq!(stops, [36, 28, 3, 0]);
        edit.move_to(10, false);
        assert_eq!(edit.cursor(), 3);
        edit.delete(Motion::Right);
        assert_eq!(edit.text(), "e\u{301}🇦🇷");
        edit.delete(Motion::Left);
        assert_eq!(edit.text(), "🇦🇷");
    }

    #[test]
    fn the_arrows_select_with_shift_and_leave_the_selection_without_it() {
        let mut edit = TextEdit::new("uno dos tres");
        edit.move_by(Motion::WordLeft, true);
        assert_eq!((edit.selected(), edit.is_reversed()), ("tres", true));
        edit.move_by(Motion::WordLeft, true);
        assert_eq!(edit.selected(), "dos tres");
        edit.move_by(Motion::Right, false);
        assert_eq!(edit.cursor(), 12);
        edit.move_by(Motion::Start, false);
        edit.move_by(Motion::WordRight, true);
        assert_eq!(edit.selected(), "uno ");
        edit.move_by(Motion::Left, false);
        assert_eq!(edit.cursor(), 0);
        edit.move_by(Motion::Left, false);
        assert_eq!(edit.cursor(), 0);
        edit.move_by(Motion::End, true);
        assert_eq!(edit.selected(), "uno dos tres");
        edit.select_word_at(5);
        assert_eq!(edit.selected(), "dos");
        edit.select_word_at(99);
        assert_eq!(edit.selected(), "tres");
        edit.delete(Motion::WordLeft);
        edit.delete(Motion::WordLeft);
        assert_eq!(edit.text(), "uno ");
    }

    #[test]
    fn what_is_being_composed_is_replaced_until_it_is_ready() {
        let mut edit = TextEdit::new("ab");
        edit.move_to(1, false);
        edit.compose(None, "ni", None);
        assert_eq!((edit.text(), edit.marked()), ("anib", Some(1..3)));
        edit.compose(None, "に", Some(0..3));
        assert_eq!((edit.text(), edit.selected()), ("aにb", "に"));
        edit.replace(None, "二");
        assert_eq!((edit.text(), edit.marked()), ("a二b", None));
        edit.compose(None, "x", None);
        edit.compose(None, "", None);
        assert_eq!((edit.text(), edit.marked()), ("a二b", None));
    }

    #[test]
    fn windows_counts_in_utf_16() {
        let edit = TextEdit::new("a👍ñ");
        for (bytes, units) in [(0, 0), (1, 1), (5, 3), (7, 4)] {
            assert_eq!(edit.to_utf16(bytes), units);
            assert_eq!(edit.from_utf16(units), bytes);
        }
        assert_eq!(edit.from_utf16(99), 7);
        // A range that Windows gives half inside a character does not break anything.
        let mut edit = edit;
        edit.replace(Some(3..99), "");
        assert_eq!(edit.text(), "a");
    }
}
