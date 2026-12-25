//! Looks at a choice while a model writes it. Everything that is certain is
//! already decided, so the model only chooses and fills in.

use alloc::{format, string::String, vec, vec::Vec};

use crate::{
    Rules,
    offers::{Column, NONE, Offers, Takes, most, quoted},
};

enum Step {
    Exactly(String),
    /// None of them begins with another.
    OneOf(Vec<String>),
    /// The value begins with the next step, unless it stays as it is.
    ValueOrNull {
        end: u16,
    },
    Number,
    /// Up to the quote at its end.
    Letters,
    /// The next step opens a row, unless the list ends here.
    FirstRow {
        end: u16,
    },
    NextRow {
        open: u16,
    },
}

use Step::*;

/// Stands for a value that the wish says nothing about.
const NULL: &[u8] = b"null";

/// Follows the text of a model and only lets a valid [`Choice`](crate::Choice)
/// pass.
pub struct Form {
    /// The first one chooses the view. Each view has one of the others.
    parts: Vec<Vec<Step>>,
    text: Vec<u8>,
    state: State,
}

#[derive(Clone, Copy, Default)]
struct State {
    part: u16,
    step: u16,
    /// Bytes in this step.
    typed: u16,
    letters: u16,
    /// Bytes that the current letter still needs, and its first one.
    missing: u8,
    lead: u8,
    rows: u8,
}

impl Form {
    pub fn new(offers: &Offers) -> Self {
        let ids = offers.views.iter().map(|view| &*view.id).chain([NONE]);
        let ids = ids.map(|id| format!("{id}\"")).collect();
        let mut parts = vec![vec![Exactly("{\"view\":\"".into()), OneOf(ids)]];
        for view in &offers.views {
            let mut steps = vec![Exactly(",\"values\":{".into())];
            for (at, field) in view.fields.iter().enumerate() {
                let start = if at == 0 { "" } else { "," };
                steps.push(Exactly(format!("{start}\"{}\":", field.name)));
                let start = steps.len();
                steps.push(ValueOrNull { end: 0 });
                field.takes.add_to(&mut steps);
                steps[start] = ValueOrNull {
                    end: steps.len() as u16,
                };
            }
            steps.push(Exactly("}}".into()));
            parts.push(steps);
        }
        parts.push(vec![Exactly("}".into())]);
        Form {
            parts,
            text: Vec::new(),
            state: State::default(),
        }
    }

    fn step(&self) -> Option<&Step> {
        self.parts[usize::from(self.state.part)].get(usize::from(self.state.step))
    }

    fn typed(&self) -> &[u8] {
        &self.text[self.text.len() - usize::from(self.state.typed)..]
    }

    fn go_to(&mut self, step: u16) {
        self.state.step = step;
        self.state.typed = 0;
        self.state.letters = 0;
    }

    fn byte(&mut self, byte: u8) -> bool {
        self.text.push(byte);
        self.state.typed += 1;
        let typed = self.typed();
        let next = self.state.step + 1;
        let Some(step) = self.step() else {
            return false;
        };
        match step {
            Exactly(text) => {
                if !text.as_bytes().starts_with(typed) {
                    return false;
                }
                if text.len() == typed.len() {
                    self.go_to(next);
                }
            }
            OneOf(all) => {
                let fits = |one: &String| one.as_bytes().starts_with(typed);
                let Some(at) = all.iter().position(fits) else {
                    return false;
                };
                if all[at].len() > typed.len() {
                    return true;
                }
                if self.state.part == 0 {
                    self.state.part = at as u16 + 1;
                    self.go_to(0);
                } else {
                    self.go_to(next);
                }
            }
            ValueOrNull { end } => {
                if NULL.starts_with(typed) {
                    if NULL.len() == typed.len() {
                        self.go_to(*end);
                    }
                    return true;
                }
                if typed.len() > 1 {
                    return false;
                }
                self.text.pop();
                self.go_to(next);
                return self.byte(byte);
            }
            Number if may_become_number(typed) => {}
            Number => {
                let is_over = is_number(&typed[..typed.len() - 1]);
                self.text.pop();
                self.go_to(next);
                return is_over && self.byte(byte);
            }
            Letters => return self.letter(byte),
            FirstRow { end } => {
                let end = *end;
                self.state.rows = 1;
                match byte {
                    b']' => self.go_to(end),
                    _ => {
                        self.text.pop();
                        self.go_to(next);
                        return self.byte(byte);
                    }
                }
            }
            NextRow { open } => match byte {
                b',' if usize::from(self.state.rows) < most::ROWS => {
                    let open = *open;
                    self.state.rows += 1;
                    self.go_to(open);
                }
                b']' => self.go_to(next),
                _ => return false,
            },
        }
        true
    }

    fn letter(&mut self, byte: u8) -> bool {
        let state = &mut self.state;
        if state.missing > 0 {
            let allowed = match (state.lead, state.missing) {
                (0xc2, _) => 0xa1..=0xbf,
                (0xe0, 2) => 0xa0..=0xbf,
                (0xed, 2) => 0x80..=0x9f,
                _ => 0x80..=0xbf,
            };
            state.missing -= 1;
            return allowed.contains(&byte);
        }
        if byte == b'"' {
            self.go_to(self.state.step + 1);
            return true;
        }
        state.lead = byte;
        state.missing = match byte {
            b'\\' | b'{' | b'}' => return false,
            0x20..=0x7e => 0,
            0xc2..=0xdf => 1,
            0xe0..=0xef => 2,
            _ => return false,
        };
        state.letters += 1;
        usize::from(state.letters) <= most::TEXT
    }
}

impl Rules for Form {
    fn allows(&mut self, bytes: &[u8]) -> bool {
        let (state, length) = (self.state, self.text.len());
        let is_allowed = bytes.iter().all(|byte| self.byte(*byte));
        self.state = state;
        self.text.truncate(length);
        is_allowed
    }

    fn add(&mut self, bytes: &[u8]) -> bool {
        let (state, length) = (self.state, self.text.len());
        let is_allowed = bytes.iter().all(|byte| self.byte(*byte));
        if !is_allowed {
            self.state = state;
            self.text.truncate(length);
        }
        is_allowed
    }

    fn is_complete(&self) -> bool {
        self.step().is_none()
    }

    fn close(&mut self) -> Vec<u8> {
        let length = self.text.len();
        while let Some(step) = self.step() {
            let typed = self.typed();
            let byte = match step {
                Exactly(text) => text.as_bytes()[typed.len()],
                OneOf(all) => {
                    let mut fitting = all.iter().filter(|one| one.as_bytes().starts_with(typed));
                    let one = fitting.next_back().map_or("", |one| one);
                    one.as_bytes().get(typed.len()).copied().unwrap_or(b'"')
                }
                ValueOrNull { .. } => NULL[typed.len()],
                Number if is_number(typed) => {
                    self.go_to(self.state.step + 1);
                    continue;
                }
                Number => b'0',
                Letters if self.state.missing == 0 => b'"',
                Letters if self.state.lead == 0xed => 0x80,
                Letters => 0xa1,
                FirstRow { .. } | NextRow { .. } => b']',
            };
            if !self.add(&[byte]) {
                break;
            }
        }
        self.text[length..].to_vec()
    }
}

impl Takes {
    fn add_to(&self, steps: &mut Vec<Step>) {
        match self {
            Takes::Number { .. } => steps.push(Number),
            Takes::Text { .. } => steps.extend([Exactly("\"".into()), Letters]),
            Takes::OneOf { all, .. } => {
                steps.push(OneOf(all.iter().map(|one| quoted(one)).collect()));
            }
            Takes::Flag { .. } => steps.push(OneOf(vec!["true".into(), "false".into()])),
            Takes::Rows { columns, .. } => add_rows(columns, steps),
        }
    }
}

fn add_rows(columns: &[Column], steps: &mut Vec<Step>) {
    steps.push(Exactly("[".into()));
    let first = steps.len();
    steps.push(FirstRow { end: 0 });
    for (at, column) in columns.iter().enumerate() {
        let start = if at == 0 { "{" } else { "," };
        let name = &column.name;
        if column.is_number {
            steps.extend([Exactly(format!("{start}\"{name}\":")), Number]);
        } else {
            steps.extend([Exactly(format!("{start}\"{name}\":\"")), Letters]);
        }
    }
    steps.push(Exactly("}".into()));
    steps.push(NextRow {
        open: first as u16 + 1,
    });
    steps[first] = FirstRow {
        end: steps.len() as u16,
    };
}

fn is_number(text: &[u8]) -> bool {
    text.last().is_some_and(u8::is_ascii_digit)
}

fn may_become_number(text: &[u8]) -> bool {
    const WHOLE: usize = 12;
    const DECIMALS: usize = 6;
    let text = text.strip_prefix(b"-").unwrap_or(text);
    let mut parts = text.splitn(2, |byte| *byte == b'.');
    let whole = parts.next().unwrap_or_default();
    let has_digits = |text: &[u8], most| text.len() <= most && text.iter().all(u8::is_ascii_digit);
    let has_zero_before = whole.len() > 1 && whole[0] == b'0';
    has_digits(whole, WHOLE)
        && !has_zero_before
        && parts
            .next()
            .is_none_or(|rest| !whole.is_empty() && has_digits(rest, DECIMALS))
}
