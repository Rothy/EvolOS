//! The small part of Markdown that language models use in a chat.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};

use crate::font::Face;

#[derive(Debug, Default, PartialEq)]
pub struct Block {
    /// A bullet or a number in front of the text.
    pub marker: Option<String>,
    /// Steps of indentation.
    pub level: usize,
    pub code: bool,
    /// Starts a new paragraph.
    pub gap: bool,
    pub spans: Vec<(Face, String)>,
}

pub fn parse(text: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut code = false;
    let mut gap = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if starts_code(trimmed) {
            code = !code;
            gap = true;
            continue;
        }
        if trimmed.is_empty() && !code {
            gap = true;
            continue;
        }
        let mut block = Block {
            code,
            gap: core::mem::take(&mut gap) && !blocks.is_empty(),
            ..Block::default()
        };
        if code {
            block.spans.push((Face::Mono, line.replace('\t', "    ")));
            blocks.push(block);
            continue;
        }
        let mut rest = trimmed.trim_end();
        let heading = rest.trim_start_matches('#');
        if heading.len() < rest.len() && heading.starts_with(' ') {
            block.gap = !blocks.is_empty();
            let heading = heading.trim().replace("**", "");
            block.spans.push((Face::Bold, heading));
            blocks.push(block);
            continue;
        }
        if let Some((marker, after)) = marker(rest) {
            block.marker = Some(marker);
            block.level = (line.len() - trimmed.len()) / 2;
            rest = after;
            if starts_code(rest) {
                code = true;
                gap = true;
                rest = "";
            }
        }
        block.spans = spans(rest);
        blocks.push(block);
    }
    blocks
}

/// The marks can also surround code within a line.
fn starts_code(line: &str) -> bool {
    line.strip_prefix("```")
        .is_some_and(|rest| !rest.contains("```"))
}

fn marker(line: &str) -> Option<(String, &str)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            return Some(("•".to_string(), rest.trim_start()));
        }
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line[digits..].strip_prefix(". ")?;
    (1..=3)
        .contains(&digits)
        .then(|| (line[..=digits].to_string(), rest.trim_start()))
}

/// A mark without a partner is text. It can still arrive while the model
/// writes, so nothing disappears for long.
fn spans(text: &str) -> Vec<(Face, String)> {
    let mut spans = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        let found = [("**", Face::Bold), ("```", Face::Mono), ("`", Face::Mono)]
            .into_iter()
            .find_map(|(mark, face)| {
                let (inside, after) = rest.strip_prefix(mark)?.split_once(mark)?;
                (!inside.is_empty()).then_some((face, inside, after))
            });
        if let Some((face, inside, after)) = found {
            if !plain.is_empty() {
                spans.push((Face::Regular, core::mem::take(&mut plain)));
            }
            spans.push((face, inside.to_string()));
            rest = after;
        } else {
            plain.push(letter);
            rest = &rest[letter.len_utf8()..];
        }
    }
    if !plain.is_empty() {
        spans.push((Face::Regular, plain));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regular(text: &str) -> (Face, String) {
        (Face::Regular, text.into())
    }

    #[test]
    fn marks_become_faces() {
        let bold = (Face::Bold, "big".to_string());
        let code = (Face::Mono, "a*b".to_string());
        assert_eq!(
            spans("a **big** `a*b`!"),
            [regular("a "), bold, regular(" "), code, regular("!")]
        );
    }

    #[test]
    fn unfinished_marks_stay_visible() {
        for text in ["2 ** 3", "**open", "`", "****", "a * b"] {
            assert_eq!(spans(text), [regular(text)]);
        }
    }

    #[test]
    fn lists_and_paragraphs() {
        let blocks = parse("Intro:\n1. **One**: x\n  - y\n\nEnd\n");
        let markers: Vec<_> = blocks.iter().map(|b| b.marker.as_deref()).collect();
        assert_eq!(markers, [None, Some("1."), Some("•"), None]);
        assert_eq!((blocks[2].level, blocks[3].gap), (1, true));
        assert_eq!(parse("3.5 is a number")[0].marker, None);
        assert_eq!(parse("-5")[0].marker, None);
    }

    #[test]
    fn code_keeps_its_form() {
        let blocks = parse("Look:\n```rust\nif a {\n\n    b\n");
        let lines: Vec<&str> = blocks.iter().map(|b| b.spans[0].1.as_str()).collect();
        assert_eq!(lines, ["Look:", "if a {", "", "    b"]);
        assert!(blocks[1..].iter().all(|block| block.code));
    }

    #[test]
    fn code_can_be_anywhere() {
        let blocks = parse("Use ```ls -l``` now\n```ls```\nand\n1. ```sh\n   ls\n   ```\n2. End");
        assert!(blocks[..3].iter().all(|block| !block.code));
        assert_eq!(blocks[0].spans[1], (Face::Mono, "ls -l".into()));
        assert_eq!(blocks[1].spans, [(Face::Mono, "ls".into())]);
        assert_eq!(blocks[3].marker.as_deref(), Some("1."));
        assert_eq!((blocks[4].code, blocks[5].code), (true, false));
        assert_eq!(blocks[5].marker.as_deref(), Some("2."));
        assert_eq!(blocks.len(), 6);
    }

    #[test]
    fn headings_are_bold() {
        assert_eq!(parse("## A **b**")[0].spans, [(Face::Bold, "A b".into())]);
        assert_eq!(parse("#hashtag")[0].spans, [regular("#hashtag")]);
    }
}
