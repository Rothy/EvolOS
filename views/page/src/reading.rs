//! The text and the links of a page, for the AI.

use blitz_dom::{BaseDocument, CopyStyleGetters as _, Node, NodeData, local_name};
use blitz_traits::net::Url;

/// Enough for a long article.
const MOST_TEXT: usize = 32 << 10;
const MOST_LINKS: usize = 200;
/// Elements that go on in the same line.
const IN_LINE: &[&str] = &[
    "a", "abbr", "b", "cite", "code", "em", "font", "i", "kbd", "label", "mark", "q", "s", "small",
    "span", "strong", "sub", "sup", "time", "u", "var",
];
const NOT_TEXT: &[&str] = &["head", "noscript", "script", "style", "svg", "template"];

pub struct Content<'a> {
    page: &'a BaseDocument,
    address: &'a Url,
    pub text: String,
    /// What a link says, and where it leads.
    pub links: Vec<(String, String)>,
}

/// Takes only what a person can see.
pub fn read<'a>(page: &'a BaseDocument, address: &'a Url) -> Content<'a> {
    let mut content = Content {
        page,
        address,
        text: String::new(),
        links: Vec::new(),
    };
    if let Some(root) = page.try_root_element() {
        content.add(root);
    }
    content.text.truncate(content.text.trim_end().len());
    content
}

impl Content<'_> {
    fn add(&mut self, node: &Node) {
        if self.text.len() >= MOST_TEXT {
            return;
        }
        if let NodeData::Text(text) = &node.data {
            return self.write(&text.content);
        }
        let Some(element) = node.element_data() else {
            return;
        };
        let name = &*element.name.local;
        let is_shown = node
            .primary_styles()
            .is_some_and(|style| !style.clone_display().is_none());
        if !is_shown || NOT_TEXT.contains(&name) {
            return;
        }
        let is_block = !IN_LINE.contains(&name);
        if is_block {
            self.end_line();
        }
        for child in &node.children {
            if let Some(child) = self.page.get_node(*child) {
                self.add(child);
            }
        }
        if is_block {
            self.end_line();
        }
        if name == "a"
            && let Some(to) = element.attr(local_name!("href"))
        {
            self.link(node, to);
        }
    }

    fn link(&mut self, node: &Node, to: &str) {
        let Ok(to) = self.address.join(to) else {
            return;
        };
        let is_page = matches!(to.scheme(), "http" | "https");
        let link = (in_one_line(&node.text_content()), String::from(to));
        let is_new = !link.0.is_empty() && !self.links.contains(&link);
        if is_page && is_new && self.links.len() < MOST_LINKS {
            self.links.push(link);
        }
    }

    fn write(&mut self, text: &str) {
        for piece in text.split_inclusive(char::is_whitespace) {
            let word = piece.trim_end();
            self.text += word;
            let is_apart = self.text.is_empty() || self.text.ends_with([' ', '\n']);
            if piece.len() > word.len() && !is_apart {
                self.text.push(' ');
            }
        }
    }

    fn end_line(&mut self) {
        self.text.truncate(self.text.trim_end_matches(' ').len());
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }
}

pub fn in_one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}
