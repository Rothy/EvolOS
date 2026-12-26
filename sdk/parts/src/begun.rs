//! What can be said about an answer that is still being written.

use alloc::string::String;

use crate::{
    parts::{Header, header},
    view,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Begun {
    pub title: Option<String>,
    pub has_view: bool,
    pub elements: usize,
    /// Functions.
    pub processes: usize,
}

pub fn begun(text: &str) -> Begun {
    let mut begun = Begun::default();
    let mut now = None;
    for line in text.lines() {
        if let Some(header) = header(line) {
            begun.has_view |= header == Header::View;
            begun.elements += usize::from(matches!(header, Header::Element(_)));
            now = Some(header);
            continue;
        }
        match now {
            Some(Header::View) if begun.title.is_none() => begun.title = title(line),
            Some(Header::Processes) => {
                begun.processes += usize::from(line.starts_with("function "));
            }
            _ => {}
        }
    }
    begun
}

/// Only a title that is complete.
fn title(line: &str) -> Option<String> {
    let (_, rest) = line.split_once("\"title\"")?;
    let text = rest.trim_start().strip_prefix(':')?.trim_start();
    let text = text.strip_prefix('"')?;
    let mut title = String::new();
    let mut letters = text.chars();
    loop {
        match letters.next()? {
            '"' => return Some(view::title(&title).into()),
            '\\' => title.push(letters.next().filter(|letter| !letter.is_alphanumeric())?),
            letter => title.push(letter),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_grows_with_the_answer() {
        let answer = include_str!("../examples/solitaire.txt");
        let mut last = Begun::default();
        for end in (0..answer.len())
            .filter(|end| answer.is_char_boundary(*end))
            .step_by(97)
        {
            let now = begun(&answer[..end]);
            assert!(now.elements >= last.elements && now.processes >= last.processes);
            assert!(last.title.is_none() || now.title == last.title);
            last = now;
        }
        assert_eq!(last.title.as_deref(), Some("Klondike Solitaire"));
        assert!(
            last.has_view && last.elements == 1 && last.processes > 20,
            "{last:?}"
        );
    }

    #[test]
    fn a_title_counts_when_it_is_complete() {
        let title = |text: &str| begun(&("=== view\n".to_string() + text)).title;
        assert_eq!(title(r#"{"title":"A"#), None);
        assert_eq!(title(r#"{"title": "A \"b\"","#), Some("A \"b\"".into()));
    }
}
