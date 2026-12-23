//! The text the user is writing.

use alloc::{string::String, vec::Vec};
use core::ops::Range;

/// More would not fit into the memory of the model anyway.
const MAX_LETTERS: usize = 6000;

#[derive(Default)]
pub struct Editor {
    letters: Vec<char>,
    cursor: usize,
}

impl Editor {
    pub fn letters(&self) -> &[char] {
        &self.letters
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn text(&self) -> String {
        self.letters.iter().collect()
    }

    pub fn is_blank(&self) -> bool {
        self.letters.iter().all(|letter| letter.is_whitespace())
    }

    pub fn clear(&mut self) {
        *self = Editor::default();
    }

    pub fn insert(&mut self, letter: char) {
        if self.letters.len() < MAX_LETTERS {
            self.letters.insert(self.cursor, letter);
            self.cursor += 1;
        }
    }

    pub fn place(&mut self, cursor: usize) {
        self.cursor = cursor.min(self.letters.len());
    }

    /// Removes a letter or, with `word`, everything back to its beginning.
    pub fn backspace(&mut self, word: bool) {
        let start = self.before(word);
        self.letters.drain(start..self.cursor);
        self.cursor = start;
    }

    pub fn delete(&mut self, word: bool) {
        let end = self.after(word);
        self.letters.drain(self.cursor..end);
    }

    pub fn left(&mut self, word: bool) {
        self.cursor = self.before(word);
    }

    pub fn right(&mut self, word: bool) {
        self.cursor = self.after(word);
    }

    fn before(&self, word: bool) -> usize {
        if !word {
            return self.cursor.saturating_sub(1);
        }
        let mut place = self.cursor;
        for blank in [true, false] {
            while place > 0 && self.letters[place - 1].is_whitespace() == blank {
                place -= 1;
            }
        }
        place
    }

    fn after(&self, word: bool) -> usize {
        if !word {
            return (self.cursor + 1).min(self.letters.len());
        }
        let mut place = self.cursor;
        for blank in [false, true] {
            while place < self.letters.len() && self.letters[place].is_whitespace() == blank {
                place += 1;
            }
        }
        place
    }
}

/// The line that shows the cursor. At a soft break that is the next one.
pub fn cursor_line(lines: &[Range<usize>], cursor: usize) -> usize {
    lines
        .iter()
        .rposition(|line| line.start <= cursor)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &str) -> Editor {
        let mut editor = Editor::default();
        text.chars().for_each(|letter| editor.insert(letter));
        editor
    }

    #[test]
    fn text_changes_at_the_cursor() {
        let mut editor = written("helo");
        editor.left(false);
        editor.insert('l');
        assert_eq!((editor.text().as_str(), editor.cursor()), ("hello", 4));
        editor.delete(false);
        editor.backspace(false);
        assert_eq!(editor.text(), "hel");
    }

    #[test]
    fn words_go_at_once() {
        let mut editor = written("one two  ");
        editor.backspace(true);
        assert_eq!(editor.text(), "one ");
        editor.left(true);
        assert_eq!(editor.cursor(), 0);
        editor.right(true);
        assert_eq!(editor.cursor(), 4);
        editor.place(0);
        editor.delete(true);
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn the_ends_are_safe() {
        let mut editor = Editor::default();
        editor.backspace(false);
        editor.backspace(true);
        editor.delete(false);
        editor.delete(true);
        editor.left(true);
        editor.right(false);
        editor.place(99);
        assert_eq!((editor.text().as_str(), editor.cursor()), ("", 0));
        let long = written(&"x".repeat(MAX_LETTERS + 5));
        assert_eq!(long.letters().len(), MAX_LETTERS);
    }

    #[test]
    fn the_cursor_is_on_the_next_line_after_a_break() {
        let lines = [0..4, 4..9, 10..10];
        assert_eq!(
            [0, 4, 9, 10].map(|at| cursor_line(&lines, at)),
            [0, 1, 1, 2]
        );
    }
}
