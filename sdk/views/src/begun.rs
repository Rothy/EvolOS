//! What can be said about a view that a model still writes.

use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Begun {
    /// Empty as long as it is not complete.
    pub title: String,
    /// How many elements the content has so far.
    pub parts: usize,
}

/// Reads the beginning of a description. Only `check` knows whether it is right.
pub fn begun(text: &str) -> Begun {
    let mut begun = Begun::default();
    let text = &text[text.find('{').unwrap_or(text.len())..];
    let mut open = Vec::new();
    let (mut key, mut is_content) = ("", false);
    let mut letters = text.char_indices();
    while let Some((start, letter)) = letters.next() {
        match letter {
            '"' => {
                let Some(end) = end_of_text(&mut letters) else {
                    break;
                };
                if open.len() == 1 {
                    let quoted = &text[start..=end];
                    if key == "\"title\"" && begun.title.is_empty() {
                        begun.title = serde_json::from_str(quoted).unwrap_or_default();
                    }
                    key = quoted;
                }
            }
            '{' | '[' => {
                begun.parts +=
                    usize::from(is_content && letter == '{' && open.last() == Some(&'['));
                is_content |= letter == '[' && open.len() == 1 && key == "\"content\"";
                open.push(letter);
            }
            '}' | ']' => {
                open.pop();
                is_content &= open.len() > 1;
            }
            _ => {}
        }
    }
    begun
}

/// Whether a text is meant to be a view, even if it is not complete.
pub fn looks_like_view(text: &str) -> bool {
    let start = text.trim_start().strip_prefix('{').map(str::trim_start);
    start.is_some_and(|start| start.starts_with("\"title\""))
}

fn end_of_text(letters: &mut core::str::CharIndices) -> Option<usize> {
    while let Some((place, letter)) = letters.next() {
        match letter {
            '\\' => _ = letters.next(),
            '"' => return Some(place),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: &str = r#"{"title":"A \"b\"","plan":"no {part} [","values":{"content":[{"a":1}]},"content":[{"text":"{x"},{"facts":{"A":"1"}},{"card":"C","content":[{"note":"n"}]}],"every second":"a = 1"}"#;

    #[test]
    fn the_title_and_the_parts_appear_one_after_the_other() {
        let at = |end: &str| {
            let end = VIEW.find(end).unwrap() + end.len();
            let Begun { title, parts } = begun(&VIEW[..end]);
            (title, parts)
        };
        let title = String::from("A \"b\"");
        assert_eq!(at("\"A \\\"b"), (String::new(), 0));
        assert_eq!(at("\\\"\""), (title.clone(), 0));
        assert_eq!(at("\"content\":[{\"a\""), (title.clone(), 0));
        assert_eq!(at("{\"text\""), (title.clone(), 1));
        assert_eq!(at("{\"A\""), (title.clone(), 2));
        assert_eq!(at("{\"note\""), (title, 4));
        assert_eq!(begun(VIEW).parts, 4);
    }

    #[test]
    fn any_beginning_is_survived() {
        for (end, _) in VIEW.char_indices() {
            begun(&VIEW[..end]);
        }
        for text in [
            "",
            "}",
            "]]{",
            "ä{\"\\",
            "```json\n{\"title\": 7",
            "{\"title\":\"\\u12\"",
        ] {
            assert_eq!(begun(text), Begun::default(), "{text}");
        }
    }

    #[test]
    fn a_view_is_known_by_its_beginning() {
        assert!(looks_like_view(" {\n \"title\": \"A"));
        for text in ["", "{", "{\"name\": \"title\"}", "Say {\"title\": 1}"] {
            assert!(!looks_like_view(text), "{text}");
        }
    }
}
