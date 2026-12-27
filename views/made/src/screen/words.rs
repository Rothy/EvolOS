//! What a view shows, in words. A model reads it, and uses the elements by the
//! names that stand here.

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::Screen;
use crate::{
    Event, Id, Node, Range, Shown,
    board::{Board, Form},
    draw::limits,
};

/// Of one text. A view can hold whole letters.
const LONGEST_TEXT: usize = 400;
/// What stands side by side is one line up to this length.
const LONGEST_ROW: usize = 160;
const MOST_OPTIONS: usize = 20;
/// How often one step presses plus or minus.
const MOST_PRESSES: f64 = 100.0;

enum Way {
    Press,
    Flag(bool),
    Write,
    Count(f64, f64),
    Slide(Range),
    Choose(Vec<String>),
    /// This tab of the element.
    Tab(usize),
}

struct Control {
    name: String,
    id: Id,
    way: Way,
}

#[derive(Default)]
struct Words {
    controls: Vec<Control>,
    /// How often each name was there.
    names: BTreeMap<String, usize>,
}

impl Words {
    /// The name in quotes. One that was there before gets a number.
    fn control(&mut self, label: &str, instead: &str, id: Id, way: Way) -> String {
        let label = one_line(label);
        let name = if label.is_empty() {
            instead.to_lowercase()
        } else {
            label
        };
        let times = self.names.entry(name.to_lowercase()).or_default();
        *times += 1;
        let name = if *times > 1 {
            format!("{name} ({times})")
        } else {
            name
        };
        let shown = quoted(&name);
        self.controls.push(Control { name, id, way });
        shown
    }

    fn all(&mut self, nodes: &[Node]) -> Vec<String> {
        let mut lines = Vec::new();
        for node in nodes {
            self.one(node, &mut lines);
        }
        lines.retain(|line| !line.is_empty());
        lines
    }

    fn one(&mut self, node: &Node, lines: &mut Vec<String>) {
        let id = node.id;
        match &node.what {
            Shown::Heading(text) => lines.push(titled(text)),
            Shown::Text(text)
            | Shown::Note(text)
            | Shown::Big(text)
            | Shown::Badge(text)
            | Shown::Alert { text, .. } => lines.push(one_line(text)),
            Shown::Facts(facts) => lines.extend(
                facts
                    .iter()
                    .map(|(title, text)| format!("{}: {}", one_line(title), one_line(text))),
            ),
            Shown::Progress(part) => {
                lines.push(format!("progress: {} percent", libm::roundf(part * 100.0)));
            }
            Shown::Divider => {}
            Shown::Input { label, text, .. } | Shown::Number { label, text, .. } => {
                let name = self.control(label, "field", id, Way::Write);
                lines.push(format!("field {name}: {}", quoted(text)));
            }
            Shown::Counter {
                label,
                text,
                value,
                range,
            } => {
                let name = self.control(label, "number", id, Way::Count(*value, range.step));
                lines.push(format!("number {name}: {text}"));
            }
            Shown::Slider {
                label, text, range, ..
            } => {
                let name = self.control(label, "slider", id, Way::Slide(*range));
                let (min, max) = (range.min.unwrap_or(0.0), range.max.unwrap_or(0.0));
                lines.push(format!("slider {name}: {text}, from {min} to {max}"));
            }
            Shown::Checkbox { label, is_on } | Shown::Switch { label, is_on } => {
                let name = self.control(label, "switch", id, Way::Flag(*is_on));
                let state = if *is_on { "on" } else { "off" };
                lines.push(format!("switch {name}: {state}"));
            }
            Shown::Choice {
                label,
                options,
                chosen,
                ..
            } => {
                let name = self.control(label, "choice", id, Way::Choose(options.clone()));
                let chosen = chosen.and_then(|chosen| options.get(chosen));
                let chosen = chosen.map_or("nothing".into(), |one| quoted(one));
                let all = options.iter().take(MOST_OPTIONS);
                let all: Vec<String> = all.map(|one| quoted(one)).collect();
                lines.push(format!("choice {name}: {chosen} of {}", all.join(", ")));
            }
            Shown::Button { label, icon, .. } => {
                let icon = icon.map_or("button".into(), |icon| format!("{icon:?}"));
                let name = self.control(label, &icon, id, Way::Press);
                lines.push(format!("button {name}"));
            }
            Shown::List { rows, empty, .. } => {
                lines.push(one_line(empty));
                for row in rows {
                    let row = self.all(&row.content).join(", ");
                    lines.push(format!("- {row}"));
                }
            }
            Shown::Table {
                titles,
                rows,
                empty,
            } => {
                for row in core::iter::once(titles).chain(rows) {
                    let cells: Vec<String> = row.iter().map(|cell| one_line(cell)).collect();
                    lines.push(cells.join(" | "));
                }
                lines.push(one_line(empty));
            }
            Shown::Chart { bars, empty } => {
                let bars = bars.iter();
                lines.extend(bars.map(|bar| format!("{}: {}", one_line(&bar.label), bar.amount)));
                lines.push(one_line(empty));
            }
            Shown::Row(content) => {
                let parts = self.all(content);
                if parts.iter().map(String::len).sum::<usize>() > LONGEST_ROW {
                    lines.extend(parts);
                } else {
                    lines.push(parts.join(", "));
                }
            }
            Shown::Column(content) => lines.extend(self.all(content)),
            Shown::Card { title, content } => {
                lines.push(titled(title));
                lines.extend(self.all(content));
            }
            Shown::Section {
                title,
                is_open,
                content,
            } => {
                let name = self.control(title, "section", id, Way::Press);
                let state = if *is_open { "open" } else { "closed" };
                lines.push(format!("section {name}, {state}"));
                lines.extend(self.all(content));
            }
            Shown::Tabs {
                titles,
                chosen,
                content,
            } => {
                let tabs = titles.iter().enumerate().map(|(place, title)| {
                    let name = self.control(title, "tab", id, Way::Tab(place));
                    let state = if place == *chosen { ", open" } else { "" };
                    format!("tab {name}{state}")
                });
                let tabs: Vec<String> = tabs.collect();
                lines.push(tabs.join(", "));
                lines.extend(self.all(content));
            }
            Shown::Board(board) => lines.push(self.board(board)),
        }
    }

    /// The texts of a board, each with what a press on it would mean.
    fn board(&mut self, board: &Board) -> String {
        let mut texts: Vec<(Option<Id>, String)> = Vec::new();
        for piece in board.pieces.iter().filter(|piece| piece.is_visible()) {
            let Form::Text(writing) = &piece.form else {
                continue;
            };
            let inner = piece.thing.map(|thing| board.things[thing].id);
            let pressed = inner.and_then(|id| board.nearest(id, |thing| thing.has_press));
            let pressed = pressed.map(|thing| thing.id);
            let mut before = texts.iter_mut();
            match before.find(|(id, _)| id.is_some() && *id == pressed) {
                Some((_, text)) => *text = format!("{text} {}", writing.text),
                None => texts.push((pressed, writing.text.clone())),
            }
        }
        let words = texts.into_iter().map(|(pressed, text)| match pressed {
            Some(id) => format!("button {}", self.control(&text, "button", id, Way::Press)),
            None => one_line(&text),
        });
        let words: Vec<String> = words.filter(|text| !text.is_empty()).collect();
        words.join(", ")
    }
}

fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut line = words.join(" ");
    if let Some((end, _)) = line.char_indices().nth(LONGEST_TEXT) {
        line.truncate(end);
        line.push_str(" (and more)");
    }
    line
}

fn titled(text: &str) -> String {
    let text = one_line(text);
    if text.is_empty() {
        text
    } else {
        format!("# {text}")
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", one_line(text))
}

fn is_on(value: &str) -> Option<bool> {
    match value.to_lowercase().as_str() {
        "on" | "true" | "yes" | "checked" | "1" => Some(true),
        "off" | "false" | "no" | "unchecked" | "0" => Some(false),
        _ => None,
    }
}

/// The place of an option, whatever its letters look like.
fn option(options: &[String], value: &str) -> Option<usize> {
    let small = value.to_lowercase();
    let exact = options.iter().position(|one| one == value);
    exact.or_else(|| {
        let mut all = options.iter();
        all.position(|one| one_line(one).to_lowercase() == small)
    })
}

impl Screen {
    /// What there is to see, one thing in each line.
    pub fn in_words(&mut self) -> String {
        Words::default().all(&self.source.tree()).join("\n")
    }

    /// Does what a person could do with this element, and says what became of
    /// it. The name is one that `in_words` uses. A button needs no value.
    pub fn use_element(&mut self, name: &str, value: Option<&str>) -> Result<String, String> {
        let mut words = Words::default();
        words.all(&self.source.tree());
        let name = one_line(name);
        let small = name.to_lowercase();
        let small = small.strip_suffix(" (1)").unwrap_or(&small);
        let mut all = words.controls.iter();
        let exact = all.position(|control| control.name == name);
        let place = exact.or_else(|| {
            let mut all = words.controls.iter();
            all.position(|control| control.name.to_lowercase() == small)
        });
        let Some(place) = place else {
            return Err(format!("There is no {} here.", quoted(&name)));
        };
        let Control { name, id, way } = words.controls.swap_remove(place);
        let name = quoted(&name);
        let value = value.map(str::trim);
        let Some(events) = events(id, &way, value) else {
            return Err(match value {
                Some(value) => format!("{name} cannot be {}.", quoted(value)),
                None => format!("{name} needs a value."),
            });
        };
        for event in events {
            self.source.handle(event);
        }
        Ok(match way {
            Way::Press => format!("Pressed {name}."),
            Way::Tab(_) => format!("Opened {name}."),
            _ => {
                let now = self.value_of(id).unwrap_or_default();
                format!("{name} is {} now.", quoted(&now))
            }
        })
    }

    /// Limits can make something else of a value.
    fn value_of(&mut self, id: Id) -> Option<String> {
        let mut found = None;
        crate::walk(&self.source.tree(), &mut |node| {
            if node.id != id {
                return;
            }
            found = match &node.what {
                Shown::Input { text, .. }
                | Shown::Number { text, .. }
                | Shown::Counter { text, .. }
                | Shown::Slider { text, .. } => Some(text.clone()),
                Shown::Checkbox { is_on, .. } | Shown::Switch { is_on, .. } => {
                    Some(if *is_on { "on" } else { "off" }.into())
                }
                Shown::Choice {
                    options, chosen, ..
                } => chosen.and_then(|chosen| options.get(chosen).cloned()),
                _ => None,
            };
        });
        found
    }
}

/// What a person would do for this value. `None` if it makes no sense there.
fn events(id: Id, way: &Way, value: Option<&str>) -> Option<Vec<Event>> {
    let number = || {
        let number = value?.replace(',', ".").parse::<f64>().ok()?;
        number.is_finite().then_some(number)
    };
    let event = match way {
        Way::Press => Event::Press(id),
        Way::Tab(tab) => Event::Choose(id, *tab),
        Way::Flag(was_on) => {
            if value.map_or(Some(!was_on), is_on)? == *was_on {
                return Some(Vec::new());
            }
            Event::Press(id)
        }
        Way::Write => Event::Edit(id, value?.to_string()),
        Way::Choose(options) => Event::Choose(id, option(options, value?)?),
        Way::Slide(range) => Event::Slide(id, limits(range).clean(number()?)),
        Way::Count(now, step) => {
            let step = if *step > 0.0 { *step } else { 1.0 };
            let steps = libm::round((number()? - now) / step);
            let event = if steps > 0.0 {
                Event::More(id)
            } else {
                Event::Less(id)
            };
            let times = libm::fabs(steps).min(MOST_PRESSES) as usize;
            return Some(alloc::vec![event; times]);
        }
    };
    Some(Vec::from([event]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{made, open};

    const EVERY_ELEMENT: &str = include_str!("../../examples/every-element.json");

    fn shows(screen: &mut Screen, line: &str) {
        let told = screen.in_words();
        assert!(told.lines().any(|one| one == line), "{line}\n\n{told}");
    }

    fn uses(screen: &mut Screen, name: &str, value: Option<&str>, said: &str) {
        assert_eq!(screen.use_element(name, value).as_deref(), Ok(said));
    }

    #[test]
    fn tells_what_every_element_shows() {
        let mut screen = Screen::new(open(EVERY_ELEMENT));
        for line in [
            "A text with a result: 15.5 in 3 rows.",
            "field \"Word\": \"one\", field \"Factor\": \"3\", button \"Add\"",
            "- switch \"First\": on, 12, button \"trash\"",
            "- switch \"Second\": off, 7.5, new, button \"trash (2)\"",
            "# Choices",
            "choice \"Way\": \"Left\" of \"Left\", \"Middle\", \"Right\"",
            "slider \"Part\": 40, from 0 to 100",
            "progress: 40 percent",
            "switch \"Show more\": on",
            "Something needs a look.",
            "# Card",
            "Rows: 3",
            "field \"Text\": \"First line Second line\"",
            "tab \"Table\", open, tab \"Chart\"",
            "Name | Amount",
            "Second | 7.5",
            "section \"Fields\", open",
            "number \"Count\": 5",
        ] {
            shows(&mut screen, line);
        }
    }

    #[test]
    fn uses_every_kind_of_element() {
        let mut screen = Screen::new(open(EVERY_ELEMENT));
        uses(
            &mut screen,
            "Word",
            Some("Milk"),
            "\"Word\" is \"Milk\" now.",
        );
        uses(&mut screen, "add", None, "Pressed \"Add\".");
        shows(
            &mut screen,
            "- switch \"Milk\": off, 3, new, button \"trash (4)\"",
        );
        uses(&mut screen, "trash (2)", None, "Pressed \"trash (2)\".");
        shows(
            &mut screen,
            "- switch \"Milk\": off, 3, new, button \"trash (3)\"",
        );
        uses(&mut screen, "Milk", Some("on"), "\"Milk\" is \"on\" now.");
        uses(&mut screen, "Milk", Some("yes"), "\"Milk\" is \"on\" now.");
        uses(&mut screen, "Milk", None, "\"Milk\" is \"off\" now.");
        uses(
            &mut screen,
            "Way",
            Some("right"),
            "\"Way\" is \"Right\" now.",
        );
        uses(
            &mut screen,
            "Place",
            Some("East"),
            "\"Place\" is \"East\" now.",
        );
        uses(&mut screen, "Part", Some("70"), "\"Part\" is \"70\" now.");
        uses(&mut screen, "Part", Some("900"), "\"Part\" is \"100\" now.");
        uses(&mut screen, "Count", Some("12"), "\"Count\" is \"12\" now.");
        uses(&mut screen, "Count", Some("-4"), "\"Count\" is \"0\" now.");
        uses(&mut screen, "Chart", None, "Opened \"Chart\".");
        shows(&mut screen, "tab \"Table\", tab \"Chart\", open");
        uses(&mut screen, "Fields", None, "Pressed \"Fields\".");
        let closed = Err("There is no \"C\" here.".into());
        assert_eq!(screen.use_element("C", None), closed);
        uses(&mut screen, "Fields", None, "Pressed \"Fields\".");
        uses(&mut screen, "C", None, "Pressed \"C\".");
        uses(&mut screen, "Word", Some("D"), "\"Word\" is \"D\" now.");
    }

    #[test]
    fn refuses_what_a_person_could_not_do() {
        let mut screen = Screen::new(open(EVERY_ELEMENT));
        let before = screen.in_words();
        for (name, value, problem) in [
            ("Nothing", None, "There is no \"Nothing\" here."),
            ("trash (9)", None, "There is no \"trash (9)\" here."),
            ("Way", Some("Up"), "\"Way\" cannot be \"Up\"."),
            ("Way", None, "\"Way\" needs a value."),
            ("Part", Some("much"), "\"Part\" cannot be \"much\"."),
            ("Count", Some("inf"), "\"Count\" cannot be \"inf\"."),
            ("First", Some("maybe"), "\"First\" cannot be \"maybe\"."),
        ] {
            assert_eq!(screen.use_element(name, value), Err(problem.into()));
        }
        assert_eq!(screen.in_words(), before);
    }

    #[test]
    fn a_long_text_is_cut_and_an_empty_view_says_nothing() {
        let long = "word ".repeat(90);
        let mut screen = Screen::new(made(&format!(r#"{{"text":"{long}"}}"#)));
        let told = screen.in_words();
        assert!(told.ends_with(" (and more)") && told.len() < 420, "{told}");
        let mut screen = Screen::new(made(r#"{"divider":true}"#));
        assert_eq!(screen.in_words(), "");
    }
}
