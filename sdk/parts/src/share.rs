//! What of a part is given away.

use alloc::string::String;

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
    // Colors and paths of shapes are full of digits.
    let looks_personal = quoted(&text).any(|text| {
        let is_drawing = text.starts_with(['#', 'M', 'm']) && !text.contains('@');
        !is_drawing && evolos_views::looks_personal(text)
    });
    Shareable {
        looks_personal,
        text,
    }
}

/// Texts in quotes and comments, line by line. The rest is code.
fn quoted(text: &str) -> impl Iterator<Item = &str> {
    text.lines().flat_map(|line| {
        let comment = line.split_once("//").map(|(_, comment)| comment);
        let texts = line.split(['"', '\'', '`']).skip(1).step_by(2);
        texts.chain(comment)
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
        ] {
            assert!(shareable(text).looks_personal, "{text}");
        }
        for text in [
            r##"{"rect":[100,2000,3000,4000],"fill":"#1234567"}"##,
            "const all = [1000, 2000, 3000];",
            r#"{"path":"M 1000 2000 L 3000 4000 Z"}"#,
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
