//! What of a part is given away.

use alloc::{string::String, vec::Vec};

/// A part that is ready for everybody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shareable {
    /// Every letter that others will see. None of them is invisible.
    pub text: String,
    /// It may contain an e-mail address or a phone number.
    pub looks_personal: bool,
}

pub fn shareable(text: &str) -> Shareable {
    let text = evolos_views::visible(text);
    let has_number = words(&text)
        .into_iter()
        .any(|words| !is_drawing(words) && evolos_views::looks_personal(words));
    Shareable {
        looks_personal: has_number
            || has_long_number(&text)
            || text.split(['"', '\'', '`']).any(has_address),
        text,
    }
}

fn has_address(text: &str) -> bool {
    text.contains('@') && evolos_views::looks_personal(text)
}

/// Colors and paths of shapes are full of digits.
fn is_drawing(text: &str) -> bool {
    let text = text.trim();
    let is_color =
        |digits: &str| digits.len() <= 8 && digits.chars().all(|d| d.is_ascii_hexdigit());
    let is_path = |letter: char| {
        letter.is_ascii_digit()
            || " ,.-+\n".contains(letter)
            || "MLHVCSQTAZE".contains(letter.to_ascii_uppercase())
    };
    text.strip_prefix('#').is_some_and(is_color)
        || text.starts_with(['M', 'm']) && text.chars().all(is_path)
}

/// A property such as `phone: 1712345678`.
fn has_long_number(text: &str) -> bool {
    text.split(':').skip(1).any(|value| {
        let value = value.trim_start();
        let digits = value.chars().take_while(char::is_ascii_digit).count();
        (9..=15).contains(&digits) && !value[digits..].starts_with('.')
    })
}

/// Texts in quotes and comments. The rest is code.
fn words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['"', '\'', '`', '/']) {
        rest = &rest[at..];
        let (start, end) = if rest.starts_with("//") {
            (2, rest.find('\n'))
        } else if let Some(comment) = rest.strip_prefix("/*") {
            (2, comment.find("*/").map(|end| end + 2))
        } else if rest.starts_with('/') {
            rest = &rest[1..];
            continue;
        } else {
            (1, end_of_quote(rest))
        };
        let end = end.unwrap_or(rest.len());
        words.push(&rest[start..end]);
        rest = rest.get(end + 1..).unwrap_or_default();
    }
    words
}

fn end_of_quote(text: &str) -> Option<usize> {
    let quote = text.chars().next()?;
    let mut is_escaped = false;
    text.char_indices().skip(1).find_map(|(at, letter)| {
        let is_end = letter == quote && !is_escaped || letter == '\n' && quote != '`';
        is_escaped = letter == '\\' && !is_escaped;
        is_end.then_some(at)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_words_are_found_in_texts_and_comments() {
        for text in [
            r#"{"text":"Write to anna@example.org"}"#,
            "const phone = '0171 2345678';",
            "// Made by bob@example.org",
            r#"{"text":"Mobil 0171 2345678"}"#,
            r##"{"text":"#Anna 0171 2345678"}"##,
            r#"{"text":"It's Anna, call 0171 2345678"}"#,
            r#"{"text":"It's Anna, anna@example.org"}"#,
            r#"{"text":"She said \"hi\" on 0171 2345678"}"#,
            "/* Anna,\n0171 2345678 */",
            "const t = `Hello\nanna@example.org`;",
            r#"{"values":{"phone": 1712345678}}"#,
            r#"{"values":{"anna@example.org":1}}"#,
        ] {
            assert!(shareable(text).looks_personal, "{text}");
        }
        for text in [
            r##"{"rect":[100,2000,3000,4000],"fill":"#1234567"}"##,
            "const all = [1000, 2000, 3000];",
            r#"{"path":"M 1000 2000 L 3000 4000 Z"}"#,
            "const half = (1000 - 2000) / 3000; // Half of it",
            "const seed = (last * 1103515245 + 12345) % 2147483648;",
        ] {
            assert!(!shareable(text).looks_personal, "{text}");
        }
        for text in [
            include_str!("../examples/tasks.txt"),
            include_str!("../examples/solitaire.txt"),
        ] {
            assert!(!shareable(text).looks_personal);
            assert_eq!(shareable(text).text, text);
        }
    }

    #[test]
    fn nothing_invisible_is_sent() {
        assert_eq!(shareable("a\u{200b}b\u{202e}c").text, "abc");
    }
}
