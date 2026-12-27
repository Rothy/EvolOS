//! Text that the user writes.

use alloc::{string::String, vec::Vec};
use core::ops::Range;
use evolos_protocol::{Key, keys};

use crate::{
    font::{Face, Fonts, wrap},
    paint::Rect,
    scene::Scene,
    style::{BODY, LIVING, MUTED, NEAR, STROKE, TEXT},
};

/// What a key does, whatever the keyboard looks like. With `word`, it goes to
/// the next word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Insert(char),
    Backspace { word: bool },
    Delete { word: bool },
    Left { word: bool },
    Right { word: bool },
    Home,
    End,
    Up,
    Down,
}

impl Edit {
    /// `letter` is what the key writes on the keyboard of the user.
    pub fn of(key: Key, letter: Option<char>) -> Option<Edit> {
        let word = key.control;
        Some(match key.usage {
            keys::BACKSPACE => Edit::Backspace { word },
            keys::DELETE => Edit::Delete { word },
            keys::LEFT => Edit::Left { word },
            keys::RIGHT => Edit::Right { word },
            keys::UP => Edit::Up,
            keys::DOWN => Edit::Down,
            keys::HOME => Edit::Home,
            keys::END => Edit::End,
            _ => Edit::Insert(letter?),
        })
    }
}

/// A text with a cursor. It remembers where it was drawn, for the pointer and
/// for the way from line to line.
#[derive(Default)]
pub struct Editor {
    letters: Vec<char>,
    cursor: usize,
    /// The most letters.
    limit: usize,
    is_line: bool,
    /// Shows dots.
    is_secret: bool,
    area: Rect,
    /// Lines that are scrolled out at the top, and pixels at the left.
    skipped: usize,
    shift: f32,
}

/// Drawn for every letter of a secret.
const DOT: char = '\u{2022}';

/// Letters with their widths.
type Measured = Vec<(char, f32)>;

impl Editor {
    /// For text on any number of lines.
    pub fn new(limit: usize) -> Self {
        Editor {
            limit,
            ..Editor::default()
        }
    }

    /// For text on one line.
    pub fn line(limit: usize) -> Self {
        Editor {
            is_line: true,
            ..Editor::new(limit)
        }
    }

    /// For a line that nobody should read on the screen.
    pub fn secret(limit: usize) -> Self {
        Editor {
            is_secret: true,
            // Never moves, and so leaves no copy behind.
            letters: Vec::with_capacity(limit),
            ..Editor::line(limit)
        }
    }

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
        self.set("");
    }

    /// Replaces the text and puts the cursor at its end.
    pub fn set(&mut self, text: &str) {
        let is_line = self.is_line;
        self.letters.fill('\0');
        self.letters.clear();
        self.letters.extend(
            text.chars()
                .filter_map(|letter| allowed(letter, is_line))
                .take(self.limit),
        );
        self.cursor = self.letters.len();
    }

    pub fn insert(&mut self, letter: char) {
        if let Some(letter) = allowed(letter, self.is_line)
            && self.letters.len() < self.limit
        {
            self.letters.insert(self.cursor, letter);
            self.cursor += 1;
        }
    }

    pub fn place(&mut self, cursor: usize) {
        self.cursor = cursor.min(self.letters.len());
    }

    pub fn edit(&mut self, fonts: &mut Fonts, edit: Edit) {
        match edit {
            Edit::Insert(letter) => self.insert(letter),
            Edit::Backspace { word } => {
                let start = self.before(word);
                self.letters.drain(start..self.cursor);
                self.cursor = start;
            }
            Edit::Delete { word } => {
                let end = self.after(word);
                self.letters.drain(self.cursor..end);
            }
            Edit::Left { word } => self.cursor = self.before(word),
            Edit::Right { word } => self.cursor = self.after(word),
            Edit::Home | Edit::End => {
                let lines = self.lines(fonts);
                let line = &lines[cursor_line(&lines, self.cursor)];
                self.cursor = if edit == Edit::Home {
                    line.start
                } else {
                    self.end_of(line)
                };
            }
            Edit::Up | Edit::Down => self.move_line(fonts, edit == Edit::Down),
        }
    }

    /// Puts the cursor where the pointer is.
    pub fn point(&mut self, fonts: &mut Fonts, (x, y): (i32, i32)) {
        let (letters, lines) = self.measured(fonts);
        let row = (y - self.area.y).max(0) / BODY.1;
        let line = (row as usize + self.skipped).min(lines.len() - 1);
        self.place_near(
            &letters,
            &lines[line],
            (x - self.area.x) as f32 + self.shift,
        );
    }

    /// The lines as they were drawn last.
    pub fn lines(&self, fonts: &mut Fonts) -> Vec<Range<usize>> {
        self.measured(fonts).1
    }

    /// Sets the width and returns how many lines the text needs.
    pub fn fit(&mut self, fonts: &mut Fonts, width: i32) -> usize {
        self.area.width = width;
        self.lines(fonts).len()
    }

    fn measured(&self, fonts: &mut Fonts) -> (Measured, Vec<Range<usize>>) {
        let style = BODY.style(Face::Regular);
        let width = |&letter: &char| match letter {
            _ if self.is_secret => (DOT, fonts.glyph(style, DOT).advance),
            '\n' => (letter, 0.0),
            _ => (letter, fonts.glyph(style, letter).advance),
        };
        let letters: Measured = self.letters.iter().map(width).collect();
        let limit = if self.is_line {
            f32::INFINITY
        } else {
            self.area.width as f32
        };
        let lines = wrap(&letters, limit);
        (letters, lines)
    }

    fn before(&self, word: bool) -> usize {
        if !word {
            return self.cursor.saturating_sub(1);
        }
        if self.is_secret {
            return 0;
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
        if self.is_secret {
            return self.letters.len();
        }
        let mut place = self.cursor;
        for blank in [false, true] {
            while place < self.letters.len() && self.letters[place].is_whitespace() == blank {
                place += 1;
            }
        }
        place
    }

    /// The last place on a line. At a soft break, the place behind the last
    /// letter already belongs to the next line.
    fn end_of(&self, line: &Range<usize>) -> usize {
        let hard = line.end == self.letters.len() || self.letters[line.end] == '\n';
        if hard || line.is_empty() {
            line.end
        } else {
            line.end - 1
        }
    }

    fn move_line(&mut self, fonts: &mut Fonts, down: bool) {
        let (letters, lines) = self.measured(fonts);
        let line = cursor_line(&lines, self.cursor);
        let x = width_of(&letters[lines[line].start..self.cursor]);
        let target = if down { line + 1 } else { line.wrapping_sub(1) };
        match lines.get(target) {
            Some(target) => self.place_near(&letters, target, x),
            None if down => self.place(letters.len()),
            None => self.place(0),
        }
    }

    fn place_near(&mut self, letters: &Measured, line: &Range<usize>, x: f32) {
        let mut left = 0.0;
        let end = self.end_of(line);
        let place = (line.start..end)
            .find(|&index| {
                let width = letters[index].1;
                left += width;
                left - width / 2.0 > x
            })
            .unwrap_or(end);
        self.place(place);
    }
}

fn allowed(letter: char, is_line: bool) -> Option<char> {
    match letter {
        '\n' if is_line => Some(' '),
        '\n' => Some(letter),
        _ => (!letter.is_control()).then_some(letter),
    }
}

fn width_of(letters: &[(char, f32)]) -> f32 {
    letters.iter().map(|(_, width)| width).sum()
}

/// The line that shows the cursor. At a soft break that is the next one.
fn cursor_line(lines: &[Range<usize>], cursor: usize) -> usize {
    lines
        .iter()
        .rposition(|line| line.start <= cursor)
        .unwrap_or(0)
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// Only the text and its cursor, for a view that has its own frame.
    pub fn editor(&mut self, area: Rect, editor: &mut Editor, placeholder: &str, focused: bool) {
        editor.area = area;
        let (letters, lines) = editor.measured(self.fonts);
        let line = cursor_line(&lines, editor.cursor);
        let shown = (area.height / BODY.1).max(1) as usize;
        editor.skipped = editor
            .skipped
            .clamp((line + 1).saturating_sub(shown), line)
            .min(lines.len().saturating_sub(shown));
        let before = width_of(&letters[lines[line].start..editor.cursor]);
        if editor.is_line {
            let room = (area.width - STROKE).max(0) as f32;
            let most = (width_of(&letters) - room).max(0.0);
            let least = if focused { before - room } else { 0.0 };
            editor.shift = editor.shift.min(before).min(most).max(least);
        }

        if letters.is_empty() && !placeholder.is_empty() {
            let text = self.shortened(BODY, Face::Regular, placeholder, area.width - NEAR);
            let place = (area.x + NEAR, area.y);
            self.text(place, BODY, Face::Regular, MUTED, &text);
        }
        let clip = self.clip;
        self.clip = area.grown(3).intersection(clip);
        let visible = lines.iter().enumerate().skip(editor.skipped).take(shown);
        for (row, (index, line)) in visible.enumerate() {
            let y = area.y + row as i32 * BODY.1;
            let mut left = -editor.shift;
            let mut line = line.clone();
            while line.start < line.end && left + letters[line.start].1 < -(BODY.0 as f32) {
                left += letters[line.start].1;
                line.start += 1;
            }
            let mut right = left;
            let part: String = letters[line]
                .iter()
                .take_while(|(_, width)| {
                    right += width;
                    right - width <= (area.width + 3) as f32
                })
                .map(|(letter, _)| letter)
                .collect();
            let place = (area.x + libm::roundf(left) as i32, y);
            self.text(place, BODY, Face::Regular, TEXT, &part);
            if index == cursor_line(&lines, editor.cursor) && focused {
                let x = area.x + libm::roundf(before - editor.shift) as i32;
                let cursor = Rect::new(x.min(area.right()), y + 3, STROKE, 20);
                self.fill(cursor, 0, LIVING);
            }
        }
        self.clip = clip;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    const WORD: bool = true;
    const LETTER: bool = false;

    struct Writer(Editor, Fonts);

    impl Writer {
        fn new(text: &str) -> Self {
            let mut editor = Editor::new(6000);
            text.chars().for_each(|letter| editor.insert(letter));
            Writer(editor, Fonts::new())
        }

        fn edit(&mut self, edit: Edit) {
            self.0.edit(&mut self.1, edit);
        }

        fn draw(&mut self, area: Rect) -> Vec<crate::paint::Item> {
            let mut scene: Scene<u8> = Scene::new(&mut self.1, Rect::new(0, 0, 900, 900));
            scene.editor(area, &mut self.0, "Nothing yet", true);
            scene.finish().items
        }
    }

    #[test]
    fn text_changes_at_the_cursor() {
        let mut writer = Writer::new("helo");
        writer.edit(Edit::Left { word: LETTER });
        writer.edit(Edit::Insert('l'));
        assert_eq!((writer.0.text().as_str(), writer.0.cursor()), ("hello", 4));
        writer.edit(Edit::Delete { word: LETTER });
        writer.edit(Edit::Backspace { word: LETTER });
        assert_eq!(writer.0.text(), "hel");
    }

    #[test]
    fn words_go_at_once() {
        let mut writer = Writer::new("one two  ");
        writer.edit(Edit::Backspace { word: WORD });
        assert_eq!(writer.0.text(), "one ");
        writer.edit(Edit::Left { word: WORD });
        assert_eq!(writer.0.cursor(), 0);
        writer.edit(Edit::Right { word: WORD });
        assert_eq!(writer.0.cursor(), 4);
        writer.0.place(0);
        writer.edit(Edit::Delete { word: WORD });
        assert_eq!(writer.0.text(), "");
    }

    #[test]
    fn the_ends_are_safe() {
        let mut writer = Writer::new("");
        for word in [LETTER, WORD] {
            writer.edit(Edit::Backspace { word });
            writer.edit(Edit::Delete { word });
            writer.edit(Edit::Left { word });
            writer.edit(Edit::Right { word });
        }
        for edit in [Edit::Home, Edit::End, Edit::Up, Edit::Down] {
            writer.edit(edit);
        }
        writer.0.place(99);
        assert_eq!((writer.0.text().as_str(), writer.0.cursor()), ("", 0));
        let long = Writer::new(&"x".repeat(6005));
        assert_eq!(long.0.letters().len(), 6000);
    }

    #[test]
    fn the_cursor_is_on_the_next_line_after_a_break() {
        let lines = [0..4, 4..9, 10..10];
        assert_eq!(
            [0, 4, 9, 10].map(|at| cursor_line(&lines, at)),
            [0, 1, 1, 2]
        );
    }

    #[test]
    fn a_line_has_no_breaks_and_shows_its_cursor() {
        let mut writer = Writer(Editor::line(500), Fonts::new());
        writer.0.set("one\ntwo\r\t");
        assert_eq!(writer.0.text(), "one two");
        writer.0.set(&"word ".repeat(200));
        assert_eq!(writer.0.letters().len(), 500);

        let area = Rect::new(100, 100, 200, 26);
        let cursor = |items: &[crate::paint::Item]| items.last().unwrap().visible;
        let drawn = writer.draw(area);
        assert!(cursor(&drawn).x > 280 && cursor(&drawn).right() <= 303);
        for item in &drawn {
            let crate::paint::Shape::Text { text, .. } = &item.shape else {
                continue;
            };
            assert!(text.len() < 60, "{text}");
        }
        writer.edit(Edit::Home);
        assert_eq!(cursor(&writer.draw(area)).x, 100);
        writer.0.point(&mut writer.1, (200, 0));
        assert!((8..16).contains(&writer.0.cursor()));
        writer.edit(Edit::End);
        writer.draw(area);
        writer.0.point(&mut writer.1, (100, 110));
        assert!((470..490).contains(&writer.0.cursor()));
    }

    #[test]
    fn a_secret_shows_nothing_but_its_length() {
        let fonts = Fonts::new();
        assert_eq!(fonts.replacement(Face::Regular, DOT), None);
        let mut editor = Editor::secret(20);
        "one two\nill".chars().for_each(|it| editor.insert(it));
        let mut writer = Writer(editor, fonts);
        let area = Rect::new(0, 0, 400, 24);
        let first = writer.draw(area);
        assert_eq!(writer.0.text(), "one two ill");
        writer.0.set("WWW.WWW.WWW");
        assert_eq!(writer.draw(area), first);
        writer.0.set("a b c");
        writer.edit(Edit::Left { word: WORD });
        assert_eq!(writer.0.cursor(), 0, "blanks stay secret, too");
        writer.edit(Edit::Right { word: WORD });
        assert_eq!(writer.0.cursor(), 5);
        writer.0.clear();
        assert!(writer.0.letters().is_empty());
    }

    #[test]
    fn many_lines_scroll_with_the_cursor() {
        let mut writer = Writer::new(&"line\n".repeat(50));
        let area = Rect::new(0, 0, 200, 4 * 26);
        writer.draw(area);
        assert_eq!(writer.0.skipped, 47);
        for _ in 0..3 {
            writer.edit(Edit::Up);
        }
        writer.draw(area);
        assert_eq!(writer.0.skipped, 47);
        writer.edit(Edit::Up);
        writer.draw(area);
        assert_eq!(writer.0.skipped, 46);
        writer.0.point(&mut writer.1, (900, 27));
        assert_eq!(writer.0.cursor(), 47 * 5 + 4);
        writer.0.set(&'a'.to_string());
        writer.draw(area);
        assert_eq!(writer.0.skipped, 0);
    }
}
