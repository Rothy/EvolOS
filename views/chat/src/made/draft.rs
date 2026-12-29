//! What the model has written of a view so far, and what is wrong with it.

use alloc::{format, string::String, vec::Vec};
use evolos_made::{Live, is_in_parts};
use evolos_protocol::Format;
use evolos_view_parts::{Parts, Problem};

pub(super) struct Draft {
    pub format: Format,
    pub title: String,
    pub is_thinking: bool,
    /// Of a view in parts that is complete.
    pub problems: Vec<Problem>,
    /// What the answer changes, if it consists of parts.
    before: Parts,
    /// What is there so far.
    count: Count,
}

enum Count {
    /// Elements of a view that is one JSON object.
    Json(usize),
    Parts {
        elements: usize,
        processes: usize,
    },
}

impl Draft {
    pub fn new() -> Self {
        Draft {
            format: Format::Json,
            title: String::new(),
            is_thinking: false,
            problems: Vec::new(),
            before: Parts::default(),
            count: Count::Json(0),
        }
    }

    pub fn is_in_parts(&self) -> bool {
        self.format != Format::Json
    }

    /// An answer begins. `open` is the view that it may change.
    pub fn begin(&mut self, format: Format, open: Option<&str>) {
        if format != Format::Repair {
            let open = open.filter(|open| format == Format::Parts && is_in_parts(open));
            let open = open.and_then(|open| Parts::read(open).ok());
            *self = Draft {
                before: open.unwrap_or_default(),
                ..Draft::new()
            };
        }
        self.format = format;
        self.is_thinking = false;
        self.read("");
    }

    pub fn read(&mut self, text: &str) {
        if is_in_parts(text) && !self.is_in_parts() {
            self.format = Format::Parts;
        }
        let title = if self.is_in_parts() {
            let begun = evolos_view_parts::begun(text);
            self.count = Count::Parts {
                elements: begun.elements,
                processes: begun.processes,
            };
            begun.title.unwrap_or_default()
        } else {
            let begun = evolos_views::begun(text);
            self.count = Count::Json(begun.parts);
            begun.title
        };
        // A correction only has a title if it changes the view itself.
        if !title.trim().is_empty() {
            self.title = title;
        }
    }

    /// The answer is complete. Puts it into the view, and tries that. This can take
    /// long, so it calls `at_work` between the steps.
    pub fn finish(&mut self, text: &mut String, at_work: &dyn Fn()) {
        self.problems = match self.before.changed_by(text) {
            Ok(parts) => {
                *text = parts.write();
                self.before = parts;
                self.test(Some(at_work)).err().unwrap_or_default()
            }
            Err(problem) => Vec::from([problem]),
        };
    }

    /// A view from before this program was started again.
    pub fn recall(&mut self, text: &str) {
        self.problems = match Parts::read(text) {
            Ok(parts) => {
                self.before = parts;
                self.test(None).err().unwrap_or_default()
            }
            Err(problem) => Vec::from([problem]),
        };
    }

    /// The model chose a ready-made view instead of writing one.
    pub fn choose(&mut self, text: &str) {
        if is_in_parts(text) {
            self.begin(Format::Parts, None);
            self.recall(text);
        }
    }

    /// Uses the view as well, if it can say so meanwhile.
    fn test(&mut self, at_work: Option<&dyn Fn()>) -> Result<(), Vec<Problem>> {
        let view = evolos_view_parts::check(&self.before)?;
        self.title = view.title().into();
        at_work.map_or(Ok(()), |at_work| Live::trial_while(&view, at_work))
    }

    /// Why there is no view, for the user.
    pub fn failure(&self) -> String {
        match &*self.problems {
            [] => "No model that is there can build this. It needs a larger one.".into(),
            [one] => format!("The view does not work: {one}"),
            [first, rest @ ..] => {
                let more = rest.len();
                format!("The view does not work: {first} (and {more} more)")
            }
        }
    }

    /// How much is there, or nothing if there is nothing to count yet.
    pub fn so_far(&self) -> String {
        let several = |count: usize, one: &str, more: &str| match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            _ => Some(format!("{count} {more}")),
        };
        let counts = match self.count {
            Count::Json(parts) => [several(parts, "part", "parts"), None],
            Count::Parts {
                elements,
                processes,
            } => [
                several(elements, "element", "elements"),
                several(processes, "process", "processes"),
            ],
        };
        let counts: Vec<String> = counts.into_iter().flatten().collect();
        match counts.is_empty() {
            true => String::new(),
            false => format!("{} so far", counts.join(" and ")),
        }
    }
}
