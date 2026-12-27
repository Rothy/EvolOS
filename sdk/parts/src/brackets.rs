//! Closes a bracket that a model forgot, if the lines show where.

use alloc::{string::String, vec::Vec};
use evolos_script::Program;

/// A `{` that is open.
struct Open {
    line: u32,
    indent: usize,
    /// It belongs to a template string, which goes on after its end.
    is_in_text: bool,
}

/// The line of a `{` that is never closed, and the program with its end.
pub fn missing(source: &str) -> Option<(u32, Option<String>)> {
    let mut open: Vec<Open> = Vec::new();
    // Lines of the forgotten ones, and where their ends belong.
    let mut missing: Vec<(u32, usize)> = Vec::new();
    let (mut line, mut indent, mut is_start) = (1, 0, true);
    let mut end = 0;
    let mut letters = source.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let next = letters.peek().map(|(_, letter)| *letter);
        match letter {
            '\n' => {
                (line, indent, is_start) = (line + 1, 0, true);
                continue;
            }
            _ if letter.is_whitespace() => {
                indent += usize::from(is_start);
                continue;
            }
            '/' if next == Some('/') => {
                while letters.next_if(|(_, letter)| *letter != '\n').is_some() {}
                continue;
            }
            '/' if next == Some('*') => {
                let length = source[at..].find("*/").map_or(source.len(), |end| end + 2);
                while let Some((_, letter)) = letters.next_if(|(next, _)| *next < at + length) {
                    line += u32::from(letter == '\n');
                }
                continue;
            }
            _ => {}
        }
        if is_start {
            let closes = usize::from("}])".contains(letter));
            while let Some(last) = open.pop_if(|last| last.indent >= indent + closes) {
                missing.push((last.line, end));
            }
        }
        is_start = false;
        let mut quote = None;
        match letter {
            '{' => open.push(Open {
                line,
                indent,
                is_in_text: false,
            }),
            '}' => quote = open.pop().and_then(|last| last.is_in_text.then_some('`')),
            '"' | '\'' | '`' => quote = Some(letter),
            _ => {}
        }
        end = at + 1;
        while let Some(open_quote) = quote {
            let (at, letter) = letters.next()?;
            end = at + letter.len_utf8();
            match letter {
                '\\' => drop(letters.next()),
                '\n' => line += 1,
                '$' if open_quote == '`' && letters.next_if(|(_, next)| *next == '{').is_some() => {
                    open.push(Open {
                        line,
                        indent,
                        is_in_text: true,
                    });
                    quote = None;
                }
                _ if letter == open_quote => quote = None,
                _ => {}
            }
        }
    }
    missing.extend(open.pop_if(|_| true).map(|last| (last.line, end)));
    let (first, place) = *missing.first()?;
    let closed = [&source[..place], "\n}", &source[place..]].concat();
    // Without any content, more than the bracket is missing.
    let is_empty = source[..place].ends_with('{');
    let is_clear = missing.len() == 1 && !is_empty && Program::read(&closed).is_ok();
    Some((first, is_clear.then_some(closed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: &str = "// A.\nfunction a(b) {\n  if (b) {\n    c(`{${b}`);\n  }\n  return '{';\n}\n\n// D.\nfunction d() {\n  return 1;\n}\n";

    #[test]
    fn a_forgotten_end_is_added_where_the_lines_show_it() {
        for (place, line) in [("\n  }", 3), ("\n}\n\n", 2), ("\n}\n", 10)] {
            let at = if line == 10 {
                WHOLE.rfind(place).unwrap()
            } else {
                WHOLE.find(place).unwrap()
            };
            let end = at + place.trim_end().len();
            let broken = [&WHOLE[..at], &WHOLE[end..]].concat();
            let (first, closed) = missing(&broken).unwrap();
            assert_eq!(first, line);
            let words = |text: &str| text.split_whitespace().collect::<String>();
            assert_eq!(words(&closed.expect("it is clear")), words(WHOLE));
        }
    }

    #[test]
    fn unclear_places_only_have_a_line() {
        let two = "function a() {\n  if (b) {\n    c();\n}\n\nfunction d() {\n  e();\n";
        assert_eq!(missing(two), Some((2, None)));
        let flat = "function a() {\nif (b) {\nc();\n}";
        assert!(missing(flat).is_none_or(|(_, closed)| closed.is_none()));
    }

    #[test]
    fn whole_programs_miss_nothing() {
        assert_eq!(missing(WHOLE), None);
        for text in [
            "",
            "`",
            "'",
            "/*",
            "}",
            "function a(b) {",
            "`${",
            "function a() { return {\n}; }",
        ] {
            assert!(missing(text).is_none_or(|(_, closed)| closed.is_none()));
        }
    }
}
