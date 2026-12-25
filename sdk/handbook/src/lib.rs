//! What the AI knows about EvolOS. A model cannot know it by itself, and it
//! reads too slowly to get all of it with every question. So a question
//! brings the topics it is about. See [`README`](../README.md).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::{format, string::String, vec::Vec};
use evolos_search::{likeness, words};

/// File names and their content.
const FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/topics.rs"));

/// More would keep the user waiting.
const MOST: usize = 3;

/// With one of them, a question is about EvolOS, so a part of a search term is
/// enough.
const HERE: [&str; 12] = [
    "evolos",
    "this pc",
    "this computer",
    "this system",
    "this machine",
    "this os",
    "diesem pc",
    "diesem computer",
    "dieser pc",
    "dieser computer",
    "diesen pc",
    "diesen computer",
];

/// They say where, not what. So they are no part of a search term.
const PLACES: [&str; 6] = ["pc", "computer", "system", "machine", "os", "evolos"];

pub struct Topic {
    /// Its file, without the ending.
    pub name: &'static str,
    pub title: &'static str,
    search: &'static str,
    covers: &'static str,
    /// In Markdown.
    pub text: &'static str,
}

impl Topic {
    /// `None` if the file does not look like the others.
    fn read(name: &'static str, file: &'static str) -> Option<Topic> {
        let (title, rest) = file.strip_prefix("# ")?.split_once("\n\n> Search: ")?;
        let (head, text) = rest.split_once("\n\n")?;
        let (search, covers) = head.split_once("\n>\n> Covers: ").unwrap_or((head, ""));
        let text = text.strip_suffix('\n')?;
        let is_line = |line: &str| !line.is_empty() && !line.contains('\n');
        let is_fine = [title, search, text].into_iter().all(is_line) && !covers.contains('\n');
        is_fine.then_some(Topic {
            name,
            title,
            search,
            covers,
            text,
        })
    }

    /// The sections of Setup and the actions that it explains.
    pub fn covers(&self) -> impl Iterator<Item = &'static str> + use<> {
        list(self.covers)
    }

    /// How many words of a search term the question has. All of them, or, if
    /// the question is about this computer, some of them.
    fn fits(&self, question: &Question) -> f32 {
        list(self.search)
            .map(|term| question.has(term))
            .fold(0.0, f32::max)
    }
}

fn list(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.split(", ").filter(|one| !one.is_empty())
}

struct Question {
    /// All words with one space around each.
    whole: String,
    words: Vec<String>,
    is_about_here: bool,
}

impl Question {
    fn new(text: &str) -> Self {
        let whole = spaced(text);
        let is_about_here = HERE.iter().any(|here| whole.contains(&spaced(here)));
        Question {
            words: words(text),
            is_about_here,
            whole,
        }
    }

    fn has(&self, term: &str) -> f32 {
        if let Some(exact) = term.strip_prefix('"') {
            let is_there = self.whole.contains(&spaced(exact));
            return if is_there { 2.0 } else { 0.0 };
        }
        let term = words(term);
        // "Wifi-Adapter" is about "wifi", but "time" not about "timezone".
        let is_like = |one: &str, word: &str| word.len() >= one.len() && likeness(one, word) > 0.0;
        let is_there = |one: &&String| self.words.iter().any(|word| is_like(one, word));
        let found = term.iter().filter(is_there).count();
        if found == term.len() {
            found as f32
        } else if self.is_about_here {
            let is_place = |one: &&String| PLACES.contains(&one.as_str());
            let places = term.iter().filter(is_there).filter(is_place).count();
            (found - places) as f32 / 2.0
        } else {
            0.0
        }
    }
}

fn spaced(text: &str) -> String {
    let mut spaced = String::from(" ");
    for word in text.split(|letter: char| !letter.is_alphanumeric()) {
        if !word.is_empty() {
            spaced.extend(word.chars().flat_map(char::to_lowercase));
            spaced.push(' ');
        }
    }
    spaced
}

pub fn topics() -> impl Iterator<Item = Topic> {
    let files = FILES.iter();
    files.filter_map(|(name, file)| Topic::read(name, file))
}

/// The topics that fit a question best. For most questions there is none.
pub fn find(question: &str) -> Vec<Topic> {
    let question = Question::new(question);
    let found: Vec<(f32, Topic)> = topics()
        .map(|topic| (topic.fits(&question), topic))
        .collect();
    let best = found.iter().map(|(fits, _)| *fits).fold(0.5, f32::max);
    let found = found.into_iter().filter(|(fits, _)| *fits == best);
    found.map(|(_, topic)| topic).take(MOST).collect()
}

/// Comes before a question about EvolOS.
pub fn facts(question: &str) -> Option<String> {
    let found = find(question);
    if found.is_empty() {
        return None;
    }
    let mut facts = String::from("From the handbook of EvolOS, the system of this computer:\n");
    for topic in found {
        facts += &format!("{}: {}\n", topic.title, plain(topic.text));
    }
    facts += "If my question is about this computer, answer it only from the handbook.\n";
    Some(facts)
}

/// The chat shows no Markdown.
fn plain(text: &str) -> String {
    text.replace("**", "").replace('`', "\"")
}

#[cfg(test)]
mod tests;
