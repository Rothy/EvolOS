//! The parts of a view, and the texts that hold them.

use alloc::{format, string::String, vec::Vec};

use crate::{Problem, json};

const LONGEST_NAME: usize = 40;
const ELEMENTS: &str = "elements/";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub view: String,
    /// Names and texts.
    pub elements: Vec<(String, String)>,
    /// Can be empty.
    pub processes: String,
    pub abilities: Vec<String>,
}

/// A line that begins a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    View,
    Element(String),
    Processes,
    Abilities,
}

impl Parts {
    /// Takes the answer of a model apart. Text around the parts is ignored.
    pub fn read(answer: &str) -> Result<Parts, Problem> {
        let mut parts = Parts::default();
        let (before, found) = split(answer);
        parts.take(found);
        if parts.view.is_empty() {
            parts.view = object(before).into();
        }
        if parts.view.is_empty() {
            return Err(Problem::new("", None, "the part `=== view` is missing"));
        }
        Ok(parts)
    }

    /// Puts texts where they belong. Returns whether there were any.
    fn take(&mut self, found: Vec<(Header, String)>) -> bool {
        let mut any = false;
        let mut has_processes = false;
        for (header, text) in found {
            any = true;
            match header {
                Header::View => self.view = text,
                Header::Element(name) => {
                    match self.elements.iter_mut().find(|(one, _)| *one == name) {
                        Some((_, old)) => *old = text,
                        None => self.elements.push((name, text)),
                    }
                }
                Header::Processes if has_processes => {
                    self.processes.push_str("\n\n");
                    self.processes.push_str(&text);
                }
                Header::Processes => {
                    has_processes = true;
                    self.processes = text;
                }
                Header::Abilities => self.abilities = abilities(&text),
            }
        }
        any
    }

    /// The text that [`Parts::read`] takes apart.
    pub fn write(&self) -> String {
        let mut text = format!("=== view\n{}\n", self.view.trim());
        for (name, element) in &self.elements {
            text += &format!("=== element {name}\n{}\n", element.trim());
        }
        if !self.processes.trim().is_empty() {
            text += &format!("=== processes\n{}\n", self.processes.trim());
        }
        if !self.abilities.is_empty() {
            text += &format!("=== abilities\n{}\n", list_of(&self.abilities));
        }
        text
    }

    /// Replaces the parts that the answer brings.
    pub fn changed_by(&self, answer: &str) -> Result<Parts, Problem> {
        let mut parts = self.clone();
        let (before, found) = split(answer);
        if !parts.take(found) {
            let view = object(before);
            if view.is_empty() {
                return Err(Problem::new("", None, "the answer has no part"));
            }
            parts.view = view.into();
        }
        parts.forget_unused(&self.elements);
        Ok(parts)
    }

    /// Nobody asks a model to clean up, so old elements go with their last use.
    fn forget_unused(&mut self, old: &[(String, String)]) {
        let (mut unused, new): (Vec<_>, Vec<_>) =
            (self.elements.iter()).partition(|element| old.contains(element));
        let mut texts = Vec::from([&*self.view]);
        texts.extend(new.iter().map(|(_, text)| &**text));
        while let Some(text) = texts.pop() {
            unused.retain(|(name, element)| {
                let is_used = text.contains(&format!("\"{name}\""));
                if is_used {
                    texts.push(element);
                }
                !is_used
            });
        }
        let unused: Vec<String> = unused.into_iter().map(|(name, _)| name.clone()).collect();
        self.elements.retain(|(name, _)| !unused.contains(name));
    }

    /// Path and content of each file, as the catalog keeps them: `view.json`,
    /// `elements/NAME.json`, `processes.js` and `abilities.json`.
    pub fn files(&self) -> Vec<(String, String)> {
        let mut files = Vec::from([("view.json".into(), json::pretty(&self.view))]);
        for (name, text) in &self.elements {
            files.push((format!("{ELEMENTS}{name}.json"), json::pretty(text)));
        }
        if !self.processes.trim().is_empty() {
            let text = format!("{}\n", self.processes.trim());
            files.push(("processes.js".into(), text));
        }
        if !self.abilities.is_empty() {
            let text = format!("{}\n", list_of(&self.abilities));
            files.push(("abilities.json".into(), text));
        }
        files
    }

    pub fn from_files<'a>(
        files: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Parts, Problem> {
        let mut parts = Parts::default();
        for (path, text) in files {
            let text: String = text.trim().into();
            let element = path.strip_prefix(ELEMENTS);
            match path {
                "view.json" => parts.view = text,
                "processes.js" => parts.processes = text,
                "abilities.json" => parts.abilities = abilities(&text),
                _ => match element.and_then(|name| name.strip_suffix(".json")) {
                    Some(name) if is_name(name) => parts.elements.push((name.into(), text)),
                    _ => return Err(Problem::new(path, None, "is no part of a view")),
                },
            }
        }
        if parts.view.is_empty() {
            return Err(Problem::new("view.json", None, "is missing"));
        }
        parts.elements.sort();
        Ok(parts)
    }

    /// The length of all parts.
    pub fn len(&self) -> usize {
        let elements = self.elements.iter();
        let elements: usize = elements.map(|(name, text)| name.len() + text.len()).sum();
        self.view.len() + elements + self.processes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The names of elements are also names of files.
pub fn is_name(name: &str) -> bool {
    let fits = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-');
    (1..=LONGEST_NAME).contains(&name.len()) && name.chars().all(fits)
}

fn list_of(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("{name:?}")).collect();
    format!("[{}]", names.join(", "))
}

/// A list in JSON, or names with anything between them.
fn abilities(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in text.split(|letter: char| !(letter.is_alphanumeric() || "_-.".contains(letter))) {
        if !name.is_empty() && !names.iter().any(|one| one == name) {
            names.push(name.into());
        }
    }
    names
}

/// The text before the first part, and all parts.
fn split(answer: &str) -> (&str, Vec<(Header, String)>) {
    let mut before = answer;
    let mut found: Vec<(Header, String)> = Vec::new();
    let mut place = 0;
    for line in answer.split_inclusive('\n') {
        if let Some(header) = header(line) {
            if found.is_empty() {
                before = &answer[..place];
            }
            found.push((header, String::new()));
        } else if let Some((_, text)) = found.last_mut() {
            text.push_str(line);
        }
        place += line.len();
    }
    for (_, text) in &mut found {
        *text = without_fences(text).into();
    }
    (before, found)
}

/// Models put marks of Markdown around a header, or close it like a heading.
pub fn header(line: &str) -> Option<Header> {
    let line = line.trim_matches(|letter: char| letter.is_whitespace() || "*#`".contains(letter));
    let name = line.strip_prefix("==")?.trim_matches(['=', ' ', ':', '*']);
    let (word, rest) = name.split_once(' ').unwrap_or((name, ""));
    let word = word.to_ascii_lowercase();
    match (&*word, rest.trim()) {
        ("view", "") => Some(Header::View),
        ("process" | "processes", "") => Some(Header::Processes),
        ("ability" | "abilities", "") => Some(Header::Abilities),
        ("element", name) if !name.is_empty() => {
            Some(Header::Element(name.trim_matches(['"', '\'', '`']).into()))
        }
        _ => None,
    }
}

fn without_fences(text: &str) -> &str {
    let mut text = text.trim();
    if text.starts_with("```") {
        text = text.split_once('\n').map_or("", |(_, rest)| rest);
        if let Some(end) = text.find("\n```") {
            text = &text[..end];
        }
    }
    text.strip_suffix("```").unwrap_or(text).trim()
}

/// The part of a text that could be an object in JSON.
fn object(text: &str) -> &str {
    match (text.find('{'), text.rfind('}')) {
        (Some(start), Some(end)) if start < end => &text[start..=end],
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASKS: &str = include_str!("../examples/tasks.txt");

    #[test]
    fn an_answer_falls_apart_and_comes_together() {
        let parts = Parts::read(TASKS).unwrap();
        assert!(parts.view.starts_with('{') && parts.view.ends_with('}'));
        let names: Vec<&str> = parts.elements.iter().map(|(name, _)| &**name).collect();
        assert_eq!(names, ["taskCard"]);
        assert!(parts.processes.contains("function "));
        assert_eq!(Parts::read(&parts.write()).unwrap(), parts);
    }

    #[test]
    fn headers_may_look_different() {
        let all = [
            ("=== view", Header::View),
            ("===view===\r\n", Header::View),
            ("**=== View ===**", Header::View),
            ("## === processes", Header::Processes),
            ("=== element card", Header::Element("card".into())),
            ("=== element \"card\" ===", Header::Element("card".into())),
            ("=== abilities:", Header::Abilities),
        ];
        for (line, expected) in all {
            assert_eq!(header(line), Some(expected), "{line}");
        }
        for line in [
            "view",
            "= view",
            "if (a === view)",
            "=== element",
            "=== viewer",
            "",
        ] {
            assert_eq!(header(line), None, "{line}");
        }
    }

    #[test]
    fn talk_and_fences_around_the_parts_are_ignored() {
        let answers = [
            "Sure!\n=== view\n```json\n{\"a\":1}\n```\n=== processes\n```js\nf()\n```\nHave fun!",
            "```\n=== view\n{\"a\":1}\n=== processes\nf()\n```",
            "Here it is: {\"a\":1}\n=== processes\nf()",
        ];
        for answer in answers {
            let parts = Parts::read(answer).unwrap();
            assert_eq!(
                (&*parts.view, &*parts.processes),
                ("{\"a\":1}", "f()"),
                "{answer}"
            );
        }
        assert!(Parts::read("I cannot do that.").is_err());
        assert!(Parts::read("").is_err());
    }

    #[test]
    fn a_change_replaces_only_what_it_brings() {
        let parts = Parts::read("=== view\n[\"a\"]\n=== element a\n1\n=== processes\nf()").unwrap();
        let new = parts.changed_by("=== element a\n2\n=== element b\n3\n=== abilities\n[\"time\"]");
        let new = new.unwrap();
        assert_eq!((&*new.view, &*new.processes), ("[\"a\"]", "f()"));
        assert_eq!(
            new.elements,
            [("a".into(), "2".into()), ("b".into(), "3".into())]
        );
        assert_eq!(new.abilities, ["time"]);
        assert!(parts.changed_by("Nothing to do").is_err());
    }

    #[test]
    fn a_change_takes_unused_elements_along() {
        let parts = "=== view\n[\"a\"]\n=== element a\n\"b\"\n=== element b\n1\n=== element c\n2";
        let parts = Parts::read(parts).unwrap();
        let names = |answer: &str| -> Vec<String> {
            let elements = parts.changed_by(answer).unwrap().elements;
            elements.into_iter().map(|(name, _)| name).collect()
        };
        assert_eq!(names("=== processes\nf()"), ["a", "b"]);
        assert_eq!(names("=== view\n[\"b\"]"), ["b"]);
        assert_eq!(names("=== view\n[]\n=== element d\n\"c\""), ["c", "d"]);
    }

    #[test]
    fn files_hold_the_same() {
        let parts = Parts::read(TASKS).unwrap();
        let files = parts.files();
        let paths: Vec<&str> = files.iter().map(|(path, _)| &**path).collect();
        assert_eq!(
            paths,
            ["view.json", "elements/taskCard.json", "processes.js"]
        );
        assert!(files[0].1.lines().count() > 20, "people can read it");
        let files = files.iter().map(|(path, text)| (&**path, &**text));
        let again = Parts::from_files(files).unwrap();
        assert_eq!(again.processes, parts.processes);
        assert_eq!(json::pretty(&again.view), json::pretty(&parts.view));
        for path in ["elements/../a.json", "elements/.json", "other.txt"] {
            assert!(Parts::from_files([("view.json", "{}"), (path, "")]).is_err());
        }
    }
}
