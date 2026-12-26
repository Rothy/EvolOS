//! Corrects the slips that models make in JSON.

use alloc::{string::String, vec::Vec};
use evolos_script::{
    Expression, Statements,
    json::{self, Json, What as Is},
};

use crate::{things, view};

/// Names in objects that are no kinds of elements or things.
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
    "icon",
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
    "tab",
    "takes",
    "thick",
    "title",
    "up",
    "values",
    "width",
    "with",
    "with rest",
];
/// Here a calculation only counts in braces.
const TEXTS: &[&str] = &[
    "alert", "align", "badge", "big", "button", "heading", "label", "look", "note", "panel",
    "path", "section", "tab", "text",
];

pub fn is_property(name: &str) -> bool {
    PROPERTIES.contains(&name) || is_kind(name)
}

pub fn is_kind(name: &str) -> bool {
    view::KINDS.contains(&name) || things::KINDS.contains(&name)
}

/// Models forget to end a text and go on as if they were inside of another
/// one: `"fill": "{color}\", \"thick\": 2`. Every such place gets its end.
/// They also write calculations without quotes, and close more brackets than
/// they opened.
pub fn tidy(text: &str) -> String {
    let mut tidy = String::with_capacity(text.len());
    let mut rest = text;
    let mut now = Inside::Nothing;
    let mut open = Vec::new();
    // Where the last text begins, and the last letter outside of texts.
    let (mut start, mut last) = (0, ' ');
    while let Some(letter) = rest.chars().next() {
        let (mut length, mut end) = (letter.len_utf8(), None);
        match now {
            Inside::Nothing if letter.is_whitespace() => {}
            Inside::Nothing if letter == '"' => {
                (now, last) = (Inside::Text(0), letter);
                start = tidy.len() + 1;
            }
            Inside::Nothing if rest.starts_with("\\\"") => {
                (length, end) = (2, Some('"'));
                (now, last) = (Inside::Escaped(0), letter);
                start = tidy.len() + 1;
            }
            Inside::Nothing => {
                let is_value =
                    matches!(last, ':' | '[') || last == ',' && open.last() == Some(&'[');
                if is_value && let Some(source) = calculation(rest) {
                    let name = tidy[start..].split('"').next().unwrap_or("");
                    let is_text = last == ':' && TEXTS.contains(&name);
                    let what = Is::Text(match is_text {
                        true => ["{", source, "}"].concat(),
                        false => source.into(),
                    });
                    tidy.push_str(&Json { line: 0, what }.write(false));
                    rest = &rest[source.len()..];
                    last = '"';
                    continue;
                }
                last = letter;
                match letter {
                    '{' | '[' => open.push(letter),
                    '}' | ']' => {
                        let is_last = open.pop().is_some() && open.is_empty();
                        if is_last && only_closes(&rest[1..]) {
                            tidy.push(letter);
                            return tidy;
                        }
                    }
                    _ => {}
                }
            }
            Inside::Escaped(_) if letter == '"' => now = Inside::Nothing,
            Inside::Escaped(depth) if rest.starts_with("\\\"") && depth <= 0 => {
                (length, end) = (2, Some('"'));
                now = Inside::Nothing;
            }
            Inside::Text(_) if letter == '"' => now = Inside::Nothing,
            Inside::Text(depth)
                if rest.starts_with("\\\"")
                    && depth <= 0
                    && (ends_value(&rest[2..]) || ends_name(&tidy[start..], &rest[2..])) =>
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

fn only_closes(text: &str) -> bool {
    let is_closing = |letter: char| letter.is_whitespace() || "}],".contains(letter);
    text.chars().all(is_closing)
}

fn ends_name(name: &str, rest: &str) -> bool {
    is_property(name) && rest.trim_start().starts_with(':')
}

/// Whether `, "name":` comes next, with quotes that may be escaped, also in a
/// new object. A name that nobody knows needs a text behind it. Or nothing
/// comes but closing brackets.
fn ends_value(text: &str) -> bool {
    let is_between = |letter: char| letter.is_whitespace() || "}],[{".contains(letter);
    let next = text.trim_start_matches(is_between);
    let between = &text[..text.len() - next.len()];
    if next.is_empty() {
        return only_closes(text) && text.contains(['}', ']']);
    }
    let next = next.strip_prefix('\\').unwrap_or(next);
    let Some((name, rest)) = next.strip_prefix('"').and_then(|next| next.split_once('"')) else {
        return false;
    };
    let name = name.strip_suffix('\\').unwrap_or(name);
    let Some(value) = rest.trim_start().strip_prefix(':') else {
        return false;
    };
    let is_text = value.trim_start().starts_with(['"', '\\']);
    between.contains(',') && (is_property(name) || is_text)
}

/// The code at the beginning, if it is code and no JSON.
fn calculation(text: &str) -> Option<&str> {
    if text.starts_with(['{', '[', '/', '\'', ']', '}', ',']) {
        return None;
    }
    let (mut depth, mut quote) = (0, None);
    let mut letters = text.char_indices();
    let end = loop {
        let (place, letter) = letters.next()?;
        match (quote, letter) {
            (Some(_), '\\') => drop(letters.next()),
            (Some(open), _) if letter == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(letter),
            (None, ',' | ']' | '}') if depth == 0 => break place,
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            _ => {}
        }
    };
    let source = text[..end].trim_end();
    let is_code = json::read_kindly(source).is_err()
        && (Expression::read(source, &[]).is_ok() || Statements::read(source, &[]).is_ok());
    is_code.then_some(source)
}

/// Models forget to begin a new object between two elements:
/// `{"note": "A", "table": "rows"}`. Each kind gets its own.
pub fn apart(json: &Json, kinds: &[&str]) -> Option<Json> {
    let Is::List(items) = &json.what else {
        return None;
    };
    if !items.iter().any(|item| !further(item, kinds).is_empty()) {
        return None;
    }
    let mut all = Vec::new();
    for item in items {
        let Is::Object(entries) = &item.what else {
            all.push(item.clone());
            continue;
        };
        let mut from = 0;
        for to in further(item, kinds).into_iter().chain([entries.len()]) {
            all.push(Json {
                line: item.line,
                what: Is::Object(entries[from..to].to_vec()),
            });
            from = to;
        }
    }
    Some(Json {
        line: json.line,
        what: Is::List(all),
    })
}

/// Where further elements begin in an object, if that is clear.
fn further(json: &Json, kinds: &[&str]) -> Vec<usize> {
    let Is::Object(entries) = &json.what else {
        return Vec::new();
    };
    let names = entries.iter().enumerate();
    let begins = names.filter_map(|(at, (name, _))| kinds.contains(&&**name).then_some(at));
    let begins: Vec<usize> = begins.skip(1).collect();
    let ends = begins.iter().copied().chain([entries.len()]);
    let mut from = 0;
    let is_clear = ends.into_iter().all(|to| {
        let part = &entries[from..to];
        from = to;
        is_whole(part, kinds)
    });
    if is_clear { begins } else { Vec::new() }
}

/// Whether an element has what it needs.
fn is_whole(entries: &[(String, Json)], kinds: &[&str]) -> bool {
    let is_there = |name: &str| entries.iter().any(|(one, _)| one == name);
    let Some((kind, value)) = entries.iter().find(|(name, _)| kinds.contains(&&**name)) else {
        return false;
    };
    let needs = match &**kind {
        "each" => return false,
        "button" => "do",
        "choice" => "options",
        "table" => "columns",
        "chart" => "amount",
        "text" if kinds == things::KINDS => "at",
        _ => kind,
    };
    is_there(needs) && matches!(value.what, Is::Text(_) | Is::List(_))
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    fn becomes(all: &[(&str, &str)]) {
        for (text, expected) in all {
            assert_eq!(tidy(text), *expected);
            assert_eq!(tidy(expected), *expected);
            assert!(json::read(expected).is_ok(), "{expected}");
        }
    }

    #[test]
    fn forgotten_ends_of_texts_are_added() {
        becomes(&[
            (
                r#"{"fill":"{up ? '#fff' : '#137'}\", \"stroke\": \"{a}\", \"thick\": 2, \"shadow\": true}"#,
                r#"{"fill":"{up ? '#fff' : '#137'}", "stroke": "{a}", "thick": 2, "shadow": true}"#,
            ),
            (
                r#"[{"stroke":"{f('a', -1) ? 1 : 2}\", \"thick\": \"{f('b') ? 4 : 2}"}, {"text":"K"}]"#,
                r#"[{"stroke":"{f('a', -1) ? 1 : 2}", "thick": "{f('b') ? 4 : 2}"}, {"text":"K"}]"#,
            ),
            (
                r#"[{"note":"A.\",\"table\":\"f()\",\"columns\":{\"a\":\"A\",\"b\":\"B\"}}]"#,
                r#"[{"note":"A.","table":"f()","columns":{"a":"A","b":"B"}}]"#,
            ),
            (
                r#"[{"text":"{a}\"},{\"text\":\"B\"},{"text\":\"C\"}]"#,
                r#"[{"text":"{a}"},{"text":"B"},{"text":"C"}]"#,
            ),
            (r#"[{"text":"{a}\"}]"#, r#"[{"text":"{a}"}]"#),
            (
                r#"{"facts":{"First":"{a}\",\"Second\":\"{b}\"}}"#,
                r#"{"facts":{"First":"{a}","Second":"{b}"}}"#,
            ),
        ]);
    }

    #[test]
    fn calculations_get_quotes() {
        becomes(&[
            (
                r#"{"at":[8,70 + j*58], "rect":[f(a, [1, 2]) , -i, 3]}"#,
                r#"{"at":[8,"70 + j*58"], "rect":["f(a, [1, 2])" , "-i", 3]}"#,
            ),
            (
                r#"{"if": !done && a === "b", "do": f(); g(), "text": a.b}"#,
                r#"{"if": "!done && a === \"b\"", "do": "f(); g()", "text": "{a.b}"}"#,
            ),
        ]);
    }

    #[test]
    fn too_many_closed_brackets_are_removed() {
        assert_eq!(tidy(r#"{"a":[1,"}"]}]}"#), r#"{"a":[1,"}"]}"#);
        assert_eq!(tidy("[{}],\n"), "[{}]");
        assert_eq!(tidy("{}{}"), "{}{}");
    }

    #[test]
    fn other_texts_stay() {
        for text in [
            r#"{"do":"add({\"title\":\"a\", \"text\": \"b\", \"size\": 1})"}"#,
            r#"{"text":"He said \"yes\", and left \\"}"#,
            r#"{"text":"He said \"yes\", \"no\": both"}"#,
            r#"{"text":"a \"b\"", "size": 2}"#,
            r#"{"a": true, "b": [null, -1.5e3, false], "c": 'x', d: [1, /* a */ 2]}"#,
            r#"{"a": 3 "b": 4}"#,
            r#"{"a": 20px, "b": #fff}"#,
            "{\"a\":\"",
            "\\",
            "",
        ] {
            assert_eq!(tidy(text), text);
        }
    }

    #[test]
    fn two_elements_in_one_object_are_two() {
        let apart = |text: &str, kinds| {
            let json = json::read(text).unwrap();
            apart(&json, kinds).map_or(text.to_string(), |json| json.write(false))
        };
        assert_eq!(
            apart(
                r#"["a",{"if":"b","note":"A","table":"f()","columns":{}}]"#,
                view::KINDS
            ),
            r#"["a",{"if":"b","note":"A"},{"table":"f()","columns":{}}]"#
        );
        for text in [
            r#"[{"rect":[0,0,9,9],"text":"A"}]"#,
            r#"[{"each":"a","group":[]}]"#,
            r#"[{"rect":[0,0,9,9],"line":true}]"#,
        ] {
            assert_eq!(apart(text, things::KINDS), text);
        }
    }
}
