//! Reads the JSON of models, with the slips they make.

use alloc::{format, string::String};
use evolos_script::json::{self, Json};

use crate::Problem;

/// Names that can follow in the object after a text.
const PROPERTIES: &[&str] = &[
    "about",
    "across",
    "align",
    "amount",
    "as",
    "at",
    "background",
    "bold",
    "columns",
    "content",
    "do",
    "down",
    "drag",
    "drop",
    "every",
    "fill",
    "if",
    "index",
    "key",
    "keys",
    "label",
    "lines",
    "look",
    "max",
    "min",
    "move",
    "opacity",
    "options",
    "press",
    "round",
    "seconds",
    "shadow",
    "size",
    "start",
    "step",
    "stroke",
    "takes",
    "thick",
    "title",
    "up",
    "values",
    "width",
    "with",
    "with rest",
];

/// Reads a part. `text` should come from [`tidy`].
pub fn read(part: &str, text: &str) -> Result<Json, Problem> {
    json::read_kindly(text).map_err(|problem| {
        let line = text.lines().nth(problem.line.saturating_sub(1) as usize);
        let near = near(line.unwrap_or(""), problem.column as usize);
        let text = format!(
            "This is no JSON: {} Near `{near}`.",
            sentence(&problem.text)
        );
        Problem::new(part, Some(problem.line), text)
    })
}

pub fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.into()
    } else {
        format!("{text}.")
    }
}

/// A few letters around a column.
fn near(line: &str, column: usize) -> String {
    let start = column.saturating_sub(25);
    line.chars().skip(start).take(50).collect()
}

/// The same for people: in lines, with room at the left.
pub fn pretty(text: &str) -> String {
    match json::read_kindly(&tidy(text)) {
        Ok(json) => format!("{}\n", json.write(true).trim_end()),
        Err(_) => format!("{}\n", text.trim()),
    }
}

/// Models forget to end a text and go on as if they were inside of another
/// one: `"fill": "{color}\", \"thick\": 2`. Every such place gets its end.
/// They also close more brackets than they opened.
pub fn tidy(text: &str) -> String {
    let mut tidy = String::with_capacity(text.len());
    let mut rest = text;
    let mut now = Inside::Nothing;
    let mut open = 0;
    while let Some(letter) = rest.chars().next() {
        let (mut length, mut end) = (letter.len_utf8(), None);
        match now {
            Inside::Nothing if letter == '"' => now = Inside::Text(0),
            Inside::Nothing if rest.starts_with("\\\"") => {
                (length, end) = (2, Some('"'));
                now = Inside::Escaped(0);
            }
            Inside::Nothing => match letter {
                '{' | '[' => open += 1,
                '}' | ']' => {
                    open -= 1;
                    let is_closing =
                        |letter: char| letter.is_whitespace() || "}],".contains(letter);
                    if open == 0 && rest[1..].chars().all(is_closing) {
                        tidy.push(letter);
                        return tidy;
                    }
                }
                _ => {}
            },
            Inside::Escaped(_) if letter == '"' => now = Inside::Nothing,
            Inside::Escaped(depth) if rest.starts_with("\\\"") && depth <= 0 => {
                (length, end) = (2, Some('"'));
                now = Inside::Nothing;
            }
            Inside::Text(_) if letter == '"' => now = Inside::Nothing,
            Inside::Text(depth)
                if rest.starts_with("\\\"") && depth <= 0 && begins_property(&rest[2..]) =>
            {
                (length, end) = (2, Some('"'));
                now = Inside::Nothing;
            }
            Inside::Text(_) | Inside::Escaped(_) if letter == '\\' => {
                length += rest[1..].chars().next().map_or(0, char::len_utf8);
            }
            Inside::Text(ref mut depth) | Inside::Escaped(ref mut depth) => match letter {
                '(' | '[' | '{' => *depth += 1,
                ')' | ']' | '}' => *depth -= 1,
                _ => {}
            },
        }
        match end {
            Some(letter) => tidy.push(letter),
            None => tidy.push_str(&rest[..length]),
        }
        rest = &rest[length..];
    }
    tidy
}

/// Where a letter is, with the brackets that are open in the text.
#[derive(Clone, Copy)]
enum Inside {
    Nothing,
    Text(i32),
    /// A text that began with an escaped quote.
    Escaped(i32),
}

/// Whether `, "name":` comes next, with quotes that may be escaped.
fn begins_property(text: &str) -> bool {
    let text = text
        .trim_start()
        .strip_prefix(',')
        .unwrap_or("")
        .trim_start();
    let text = text.strip_prefix('\\').unwrap_or(text);
    let Some((name, rest)) = text.strip_prefix('"').and_then(|text| text.split_once('"')) else {
        return false;
    };
    let name = name.strip_suffix('\\').unwrap_or(name);
    PROPERTIES.contains(&name) && rest.trim_start().starts_with(':')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgotten_ends_of_texts_are_added() {
        let all = [
            (
                r#"{"fill":"{up ? '#fff' : '#137'}\", \"stroke\": \"{a}\", \"thick\": 2, \"shadow\": true}"#,
                r#"{"fill":"{up ? '#fff' : '#137'}", "stroke": "{a}", "thick": 2, "shadow": true}"#,
            ),
            (
                r#"{"stroke":"{f('a', -1) ? 1 : 2}\", \"thick\": \"{f('b') ? 4 : 2}"}, {"text":"K"}"#,
                r#"{"stroke":"{f('a', -1) ? 1 : 2}", "thick": "{f('b') ? 4 : 2}"}, {"text":"K"}"#,
            ),
        ];
        for (text, expected) in all {
            assert_eq!(tidy(text), expected);
            assert_eq!(tidy(expected), expected);
        }
    }

    #[test]
    fn too_many_closed_brackets_are_removed() {
        assert_eq!(tidy(r#"{"a":[1,"}"]}]}"#), r#"{"a":[1,"}"]}"#);
        assert_eq!(tidy("[{}],\n"), "[{}]");
        assert_eq!(tidy("{}{}"), "{}{}");
    }

    #[test]
    fn correct_texts_stay() {
        for text in [
            r#"{"do":"add({\"title\":\"a\", \"text\": \"b\", \"size\": 1})"}"#,
            r#"{"text":"He said \"yes\", and left \\"}"#,
            r#"{"text":"a \"b\"", "size": 2}"#,
            "{\"a\":\"",
            "\\",
            "",
        ] {
            assert_eq!(tidy(text), text);
        }
    }

    #[test]
    fn a_problem_has_a_line_and_the_place() {
        let problem = read("view", "{\n\"a\": 1,\n\"b\" 2}").unwrap_err();
        assert_eq!((&*problem.part, problem.line), ("view", Some(3)));
        assert!(problem.text.contains("\"b\" 2"), "{problem}");
    }
}
