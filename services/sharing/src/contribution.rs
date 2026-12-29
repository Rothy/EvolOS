//! What everybody will see: an issue with a view, with parts of one, with a
//! driver or with what is known about an old device.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::{MAX_ISSUE, SharingProblem};
use evolos_view_parts::Parts;
use serde_json::{Value, json};

mod driver;
mod old_device;

/// GitHub allows more, but nobody reads more.
const MOST_TITLE: usize = 200;

/// The number says how to read the rest.
const ONE_JSON: &str = "<!-- evolos:view:1 -->";
const IN_PARTS: &str = "<!-- evolos:view:2 -->";
const HEAD: &str = "

Built with EvolOS and shared by the person who signed in.

";
const CONSENT: &str = "I may pass this on and share it under the GPL 3 or later, as the \
[Developer Certificate of Origin](https://developercertificate.org) says.";

/// Something that EvolOS can show, ready to be sent.
pub struct Contribution {
    title: String,
    body: String,
}

impl Contribution {
    /// Takes a view as one JSON object, or parts as `Parts::write` writes them.
    /// The view can be missing there.
    pub fn new(text: &str) -> Result<Contribution, SharingProblem> {
        // Some programs also break lines here, and JSON allows these in texts.
        let breaks = ['\u{85}', '\u{2028}', '\u{2029}'];
        if text.contains(breaks) {
            return Err(SharingProblem::View);
        }
        let made = if text.starts_with('{') && text.ends_with('}') {
            one_json(text)
        } else {
            in_parts(text)
        };
        made.ok_or(SharingProblem::View)?.if_short()
    }

    fn if_short(self) -> Result<Contribution, SharingProblem> {
        if self.body.chars().count() > MAX_ISSUE {
            return Err(SharingProblem::TooLong);
        }
        Ok(self)
    }

    pub fn issue(&self) -> Vec<u8> {
        let issue = json!({"title": self.title, "body": self.body});
        issue.to_string().into_bytes()
    }
}

/// No line in it can end the block: JSON has the sign for that only in texts,
/// and a text in JSON has no line breaks.
fn one_json(view: &str) -> Option<Contribution> {
    let title = evolos_views::check(view).ok()?.title;
    let view = block("json", view, "```");
    Some(Contribution {
        title: titled("View", &[&title]),
        body: [ONE_JSON, HEAD, &view, CONSENT].concat(),
    })
}

fn in_parts(text: &str) -> Option<Contribution> {
    // `Parts` also reads the untidy answers of models.
    if text.contains('\r') || !text.starts_with("=== ") {
        return None;
    }
    let parts = Parts::default().changed_by(text).ok()?;
    let title = if !parts.view.is_empty() {
        let checked = evolos_view_parts::check(&parts).ok()?;
        titled("View", &[checked.title()])
    } else if !parts.elements.is_empty() {
        let names = parts.elements.iter().map(|(name, _)| &**name);
        titled("Elements", &names.collect::<Vec<_>>())
    } else {
        let names = functions(&parts.processes);
        names.first()?;
        titled("Processes", &names)
    };

    let texts = parts.elements.iter().map(|(_, text)| &**text);
    let fence = fence(texts.chain([&*parts.view, &*parts.processes]));
    let mut body = [IN_PARTS, HEAD].concat();
    if !parts.view.is_empty() {
        is_object(&parts.view).then_some(())?;
        body += "## View\n\n";
        body += &block("json", &parts.view, &fence);
    }
    for (name, element) in &parts.elements {
        (is_name(name) && is_object(element)).then_some(())?;
        body += &format!("## Element `{name}`\n\n");
        body += &block("json", element, &fence);
    }
    if !parts.processes.is_empty() {
        body += "## Processes\n\n";
        body += &block("js", &parts.processes, &fence);
    }
    if !parts.abilities.is_empty() {
        body += "## Abilities\n\n";
        for name in &parts.abilities {
            is_name(name).then_some(())?;
            body += &format!("- `{name}`\n");
        }
        body += "\n";
    }
    body += CONSENT;
    Some(Contribution { title, body })
}

fn block(language: &str, text: &str, fence: &str) -> String {
    format!("{fence}{language}\n{text}\n{fence}\n\n")
}

/// Longer than anything like it in the texts, so none of them can end the block
/// that it stands in.
fn fence<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    let runs = texts.flat_map(|text| text.split(|letter| letter != '`').map(str::len));
    "`".repeat(runs.max().unwrap_or(0).max(2) + 1)
}

fn is_object(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|value| value.is_object())
}

fn is_name(name: &str) -> bool {
    let is_fine = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_');
    (1..=40).contains(&name.len()) && name.chars().all(is_fine)
}

fn functions(code: &str) -> Vec<&str> {
    let named = code
        .lines()
        .filter_map(|line| line.strip_prefix("function "));
    let names = named.filter_map(|rest| rest.split('(').next());
    names.map(str::trim).collect()
}

fn titled(kind: &str, names: &[&str]) -> String {
    let in_one_line = |name: &&str| {
        let words = name.split(|letter: char| letter.is_whitespace() || letter.is_control());
        let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
        words.join(" ")
    };
    let names: Vec<String> = names.iter().map(in_one_line).collect();
    let mut title = format!("{kind}: {}", names.join(", "));
    title.truncate(title.floor_char_boundary(MOST_TITLE));
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLITAIRE: &str = include_str!("../../../sdk/parts/examples/solitaire.txt");

    fn body(text: &str) -> String {
        Contribution::new(text).ok().unwrap().body
    }

    #[test]
    fn every_part_has_its_own_section() {
        let parts = Parts::read(SOLITAIRE).unwrap();
        // The chat sends the parts one by one.
        let sent = evolos_view_parts::together(&evolos_view_parts::list(&parts));
        let made = Contribution::new(&sent.write()).ok().unwrap();
        assert!(made.title.starts_with("View: "), "{}", made.title);
        let sections = made.body.lines().filter(|line| line.starts_with("## "));
        let sections: Vec<&str> = sections.collect();
        assert_eq!(sections[0], "## View");
        assert_eq!(sections.last(), Some(&"## Abilities"));
        assert_eq!(sections.len(), 3 + parts.elements.len());
        assert!(made.body.starts_with(IN_PARTS) && made.body.ends_with(CONSENT));
    }

    #[test]
    fn elements_and_processes_can_go_alone() {
        let text = "=== element card\n{\"size\":[1,2]}\n=== abilities\n[\"time\"]";
        let made = Contribution::new(text).ok().unwrap();
        assert_eq!(made.title, "Elements: card");
        assert!(!made.body.contains("## View") && made.body.contains("\n- `time`\n"));
        let text = "=== processes\n// Adds.\nfunction add(a, b) { return a + b; }";
        let made = Contribution::new(text).ok().unwrap();
        assert_eq!(made.title, "Processes: add");
        for text in [
            "",
            "Hello",
            "```\n{\"title\":\"T\",\"content\":[]}\n```",
            "=== abilities\n[\"time\"]",
            "=== element a/../b\n{}",
            "=== element a\n[1]",
            "=== element a\n{\"a\":\"\u{2028}\"}",
        ] {
            let made = Contribution::new(text).map(|made| made.title);
            assert_eq!(made, Err(SharingProblem::View), "{text}");
        }
    }

    #[test]
    fn code_cannot_leave_its_block() {
        let text = "=== processes\nfunction f() {\n  return `\n````\n## View\n`;\n}";
        assert!(body(text).contains("\n`````js\n") && body(text).contains("\n}\n`````\n"));
    }

    #[test]
    fn github_takes_the_longest() {
        let long = |letters: usize| {
            let text = "ä".repeat(letters);
            Contribution::new(&format!("=== element a\n{{\"a\":\"{text}\"}}"))
        };
        let rest = MAX_ISSUE - long(0).ok().unwrap().body.chars().count();
        assert!(long(rest).is_ok());
        assert_eq!(long(rest + 1).err(), Some(SharingProblem::TooLong));
    }
}
