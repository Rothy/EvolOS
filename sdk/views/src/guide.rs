//! Looks at a view while a model writes it.
//!
//! What is still to come is a stack of goals. The goal on top gets the next
//! byte. It takes it, refuses it, or is over and leaves it to the goal below.

mod code;
mod parts;
#[cfg(test)]
pub(crate) mod tests;

use alloc::vec::Vec;
use core::mem;

use code::{First, Role};
use parts::{Entry, Pairs, Set};

/// The most of everything, for models that write on this PC.
mod most {
    pub const GOALS: usize = 112;
    pub const NAMES: usize = 128;
    pub const NAME: u8 = 20;
    /// Bytes of a description, before it has to come to an end.
    pub const DESCRIPTION: usize = 4000;
    /// Bytes of a text or calculation, before it has to come to an end.
    pub const TEXT: usize = 300;
    pub const CODE: usize = 600;
    pub const PATIENCE: u8 = 3;
}

const NONE: u8 = u8::MAX;
const NO_LIMIT: usize = usize::MAX;

/// Follows the text of a model and only lets a valid view pass.
///
/// It is stricter than [`check`](crate::check): it wants one way to write a
/// view, and names have to come before their use.
#[derive(Clone)]
pub struct Guide {
    text: Vec<u8>,
    /// Whether the end was refused since the last piece.
    was_refused: bool,
    state: State,
}

#[derive(Clone, Copy)]
struct State {
    goals: [Goal; most::GOALS],
    count: usize,
    names: [Name; most::NAMES],
    named: usize,
    /// One bit for each name whose value can be seen or is used by another.
    /// What somebody types in or chooses has to be read, a list has to be shown.
    used: u128,
    /// The value that the current statement changes.
    target: u8,
    /// One bit for each element that was chosen.
    chosen: u32,
    /// Those that are not there yet.
    wanted: u32,
    /// The end was refused, so what comes next has to be what is missing.
    is_held: bool,
    /// How often the end may still be refused because of a name without use.
    patience: u8,
    /// The list whose row is `item`.
    rows: u8,
    is_action: bool,
    /// Where the current text has to come to an end.
    limit: usize,
    letter: Letter,
    elements: u8,
    /// Blocks around the current statement.
    blocks: u8,
    statements: u8,
    /// Brackets and values of the current statement.
    opened: u8,
    operands: u8,
}

/// What is missing of a letter with several bytes.
#[derive(Clone, Copy, Default)]
struct Letter {
    missing: u8,
    lead: u8,
    is_second: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Single,
    List,
    Computed,
    /// A computed value that is not complete yet.
    Pending,
    /// A field of this list.
    Field(u8),
}

#[derive(Clone, Copy)]
struct Name {
    start: u16,
    length: u8,
    sort: Sort,
}

/// What comes in quotes.
#[derive(Clone, Copy)]
enum Inside {
    Plain {
        needs_text: bool,
    },
    Template {
        needs_text: bool,
    },
    Expression,
    /// A calculation that starts with a name.
    Varying,
    /// Starts with a field of the row.
    OfRow {
        is_text: bool,
    },
    Statements {
        needs_one: bool,
    },
    /// Statements that only run while something is on.
    EachSecond,
    Value {
        is_use: bool,
    },
    List,
    One(&'static [&'static str]),
}

#[derive(Clone, Copy)]
enum Digits {
    /// At least one has to follow.
    Needed,
    Zero,
    Whole(u8),
    Point,
    Decimals(u8),
}

#[derive(Clone, Copy)]
enum Goal {
    Exactly(&'static str),
    MaybeSpace,
    Maybe(u8),
    Quote(Inside),
    EndQuote,
    Letters {
        has_braces: bool,
        needs_text: bool,
        in_code: bool,
    },
    /// What follows a backslash.
    Escaped,
    Number(Digits),

    Key {
        set: Set,
        typed: u8,
    },
    Blocks {
        has_more: bool,
    },
    Entries {
        entry: Entry,
        has_more: bool,
    },
    NewName {
        entry: Entry,
        typed: u8,
    },
    /// What a value starts with.
    Start {
        name: u8,
    },
    Single,
    MoreRows {
        list: u8,
        count: u8,
    },
    SameField {
        name: u8,
        typed: u8,
    },
    MoreFields {
        name: u8,
    },
    /// This computed value can be used from now on.
    Known(u8),
    MoreElement {
        element: u8,
        used: u8,
        list: u8,
        depth: u8,
    },
    MoreElements {
        depth: u8,
    },
    LastParts,
    MoreOptions(u8),
    MorePairs {
        count: u8,
        of: Pairs,
    },
    MoreTabs {
        count: u8,
        depth: u8,
    },
    NumberOrQuote,
    /// The name of a value, which may be new.
    Target {
        typed: u8,
        /// Whether naming it is enough, or something has to read it as well.
        is_use: bool,
    },
    /// The row that is meant from now on.
    Rows(u8),

    Operand {
        can_be_text: bool,
        has_sign: bool,
        first: First,
    },
    AfterOperand {
        is_text: bool,
        has_space: bool,
    },
    Word {
        role: Role,
        typed: u8,
    },
    AfterList(u8),
    MoreArguments {
        calculation: u8,
        count: u8,
    },
    FirstArgument(u8),
    MoreSummary {
        has_condition: bool,
        rows: u8,
    },
    Statement {
        is_needed: bool,
    },
    MoreStatements {
        in_block: bool,
    },
    AfterBlock {
        can_else: bool,
        has_space: bool,
    },
    ElseBody,
    LeaveBlock,
    Assign {
        has_space: bool,
    },
    AssignAfter(u8),
    /// A value that becomes itself does nothing. Knows where the `=` is.
    Changed(u16),
    MorePushed {
        list: u8,
        used: u8,
        needs_all: bool,
    },
}

enum Step {
    Took,
    Refused,
    /// The goal is over, so the byte belongs to the next one.
    Over,
}

use Goal::*;

impl Default for Guide {
    fn default() -> Self {
        let mut guide = Guide {
            text: Vec::new(),
            was_refused: false,
            state: State {
                goals: [MaybeSpace; most::GOALS],
                count: 0,
                names: [Name {
                    start: 0,
                    length: 0,
                    sort: Sort::Single,
                }; most::NAMES],
                named: 0,
                used: 0,
                target: NONE,
                chosen: 0,
                wanted: 0,
                is_held: false,
                patience: most::PATIENCE,
                rows: NONE,
                is_action: false,
                limit: NO_LIMIT,
                letter: Letter::default(),
                elements: 0,
                blocks: 0,
                statements: 0,
                opened: 0,
                operands: 0,
            },
        };
        guide.push(&[
            Exactly("{\"title\":"),
            MaybeSpace,
            Quote(Inside::Plain { needs_text: true }),
            Exactly(","),
            MaybeSpace,
            Exactly("\"plan\":"),
            MaybeSpace,
            Quote(Inside::Plain { needs_text: true }),
            Exactly(","),
            MaybeSpace,
            Exactly("\"blocks\":"),
            MaybeSpace,
            Exactly("["),
            Blocks { has_more: false },
            Exactly(","),
            MaybeSpace,
            Exactly("\"values\":"),
            MaybeSpace,
            Exactly("{"),
            Entries {
                entry: Entry::Value,
                has_more: false,
            },
            Exactly(","),
            MaybeSpace,
            Exactly("\""),
            Key {
                set: Set::Parts(4),
                typed: 0,
            },
        ]);
        guide
    }
}

impl Guide {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a model may go on with these bytes. Small models would call a
    /// view "D" after the examples A, B and C.
    pub fn allows(&mut self, bytes: &[u8]) -> bool {
        if bytes == b"D" && self.text.ends_with(br#""title":""#) {
            return false;
        }
        let state = self.state;
        let length = self.text.len();
        let is_allowed = bytes.iter().all(|byte| self.byte(*byte));
        self.state = state;
        self.text.truncate(length);
        is_allowed
    }

    /// Goes on with these bytes. If they are not allowed, nothing changes.
    pub fn add(&mut self, bytes: &[u8]) -> bool {
        let state = self.state;
        let length = self.text.len();
        let is_allowed = bytes.iter().all(|byte| self.byte(*byte));
        if !is_allowed {
            self.state = state;
            self.text.truncate(length);
        } else if mem::take(&mut self.was_refused) {
            self.state.patience = self.state.patience.saturating_sub(1);
            self.state.is_held = true;
        }
        is_allowed
    }

    pub fn is_complete(&self) -> bool {
        self.state.count == 0
    }

    /// Makes the view complete and returns what was missing.
    pub fn close(&mut self) -> Vec<u8> {
        let length = self.text.len();
        self.state.patience = 0;
        while let Some(byte) = self.hint() {
            if !self.byte(byte) {
                break;
            }
        }
        self.text[length..].to_vec()
    }

    fn byte(&mut self, byte: u8) -> bool {
        let has_to_end = self.text.len() >= self.state.limit.min(most::DESCRIPTION);
        if has_to_end {
            self.state.patience = 0;
            if self.hint() != Some(byte) {
                return false;
            }
        }
        if self.state.letter.missing > 0 {
            return self.middle_of_letter(byte);
        }
        while let Some(goal) = self.pop() {
            match self.step(goal, byte) {
                Step::Took => {
                    self.text.push(byte);
                    return true;
                }
                Step::Refused => return false,
                Step::Over => {}
            }
        }
        false
    }

    fn pop(&mut self) -> Option<Goal> {
        self.state.count = self.state.count.checked_sub(1)?;
        Some(self.state.goals[self.state.count])
    }

    /// The first goal ends up on top.
    fn push(&mut self, goals: &[Goal]) {
        for goal in goals.iter().rev() {
            // The limits of brackets, blocks and groups keep it far below.
            if let Some(place) = self.state.goals.get_mut(self.state.count) {
                *place = *goal;
                self.state.count += 1;
            }
        }
    }

    fn take(&mut self, goals: &[Goal]) -> Step {
        self.push(goals);
        Step::Took
    }

    fn typed(&self, count: u8) -> &[u8] {
        &self.text[self.text.len() - usize::from(count)..]
    }

    fn letters_of(&self, name: Name) -> &[u8] {
        let start = usize::from(name.start);
        &self.text[start..start + usize::from(name.length)]
    }

    fn names(&self) -> impl Iterator<Item = (u8, Name)> + '_ {
        let names = &self.state.names[..self.state.named];
        names.iter().enumerate().map(|(at, name)| (at as u8, *name))
    }

    fn count_names(&self, is_meant: impl Fn(Sort) -> bool) -> usize {
        self.names().filter(|(_, name)| is_meant(name.sort)).count()
    }

    /// The value with the last typed letters as its name.
    fn typed_value(&self, typed: u8) -> Option<u8> {
        let letters = self.typed(typed);
        let is_meant =
            |name: Name| !matches!(name.sort, Sort::Field(_)) && self.letters_of(name) == letters;
        let (at, _) = self.names().find(|(_, name)| is_meant(*name))?;
        Some(at)
    }

    fn use_typed(&mut self, typed: u8) {
        if let Some(at) = self.typed_value(typed)
            && at != self.state.target
        {
            self.state.used |= 1 << at;
        }
    }

    /// A condition may only matter to the statements of each second, which
    /// come last. So it is enough to change it.
    fn is_condition(&self, value: u8) -> bool {
        let name = self.state.names[usize::from(value)];
        let start = usize::from(name.start) + usize::from(name.length) + 2;
        let text = self.text[start..].trim_ascii_start();
        text.starts_with(b"true") || text.starts_with(b"false")
    }

    /// Whether a value would exist for nothing.
    fn has_unused(&self) -> bool {
        self.names().any(|(at, name)| {
            !matches!(name.sort, Sort::Field(_)) && self.state.used & (1 << at) == 0
        })
    }

    /// Makes the last typed letters a name.
    fn add_name(&mut self, typed: u8, sort: Sort) -> u8 {
        let at = self.state.named.min(most::NAMES - 1);
        self.state.names[at] = Name {
            start: (self.text.len() - usize::from(typed)) as u16,
            length: typed,
            sort,
        };
        self.state.named = at + 1;
        at as u8
    }

    fn step(&mut self, goal: Goal, byte: u8) -> Step {
        match goal {
            Exactly(text) => {
                if text.as_bytes()[0] != byte {
                    return Step::Refused;
                }
                match &text[1..] {
                    "" => Step::Took,
                    rest => self.take(&[Exactly(rest)]),
                }
            }
            MaybeSpace if byte == b' ' => Step::Took,
            Maybe(wanted) if byte == wanted => Step::Took,
            MaybeSpace | Maybe(_) => Step::Over,
            Quote(inside) if byte == b'"' => self.quote(inside),
            Quote(_) => Step::Refused,
            EndQuote if byte == b'"' => {
                self.state.limit = NO_LIMIT;
                self.state.is_action = false;
                Step::Took
            }
            EndQuote => Step::Refused,
            Letters { .. } => self.letter(goal, byte),
            Escaped if matches!(byte, b'n' | b'"') => Step::Took,
            Escaped => Step::Refused,
            Number(digits) => self.digit(digits, byte),
            NumberOrQuote => match byte {
                b'"' => self.quote(Inside::Expression),
                _ => self.number(byte, true),
            },
            Rows(list) => {
                self.state.rows = list;
                Step::Over
            }
            Key { .. }
            | Blocks { .. }
            | Entries { .. }
            | NewName { .. }
            | Start { .. }
            | Single
            | MoreRows { .. }
            | SameField { .. }
            | MoreFields { .. }
            | Known(_)
            | MoreElement { .. }
            | MoreElements { .. }
            | LastParts
            | MoreOptions(_)
            | MorePairs { .. }
            | MoreTabs { .. }
            | Target { .. } => self.step_of_parts(goal, byte),
            _ => self.step_of_code(goal, byte),
        }
    }

    fn quote(&mut self, inside: Inside) -> Step {
        let state = &mut self.state;
        state.blocks = 0;
        state.statements = 0;
        state.target = NONE;
        state.opened = 0;
        state.operands = 0;
        state.is_action = matches!(inside, Inside::Statements { .. } | Inside::EachSecond);
        state.limit = match inside {
            Inside::Expression
            | Inside::Varying
            | Inside::Statements { .. }
            | Inside::EachSecond => self.text.len() + most::CODE,
            Inside::Plain { .. } | Inside::Template { .. } | Inside::OfRow { .. } => {
                self.text.len() + most::TEXT
            }
            Inside::Value { .. } | Inside::List | Inside::One(_) => NO_LIMIT,
        };
        if let Inside::One(all) = inside {
            // The key takes the quote at the end.
            return self.take(&[Key {
                set: Set::One(all),
                typed: 0,
            }]);
        }
        self.push(&[EndQuote]);
        match inside {
            Inside::Plain { needs_text } | Inside::Template { needs_text } => {
                self.take(&[Letters {
                    has_braces: matches!(inside, Inside::Template { .. }),
                    needs_text,
                    in_code: false,
                }])
            }
            Inside::Expression => self.take(&[Goal::operand()]),
            Inside::Varying => self.take(&[Operand {
                can_be_text: false,
                has_sign: false,
                first: First::Varying,
            }]),
            Inside::OfRow { is_text } => {
                let field = Goal::word(Role::Field(self.state.rows));
                if is_text {
                    let more = Letters {
                        has_braces: true,
                        needs_text: false,
                        in_code: false,
                    };
                    self.push(&[Exactly("{item."), field, Goal::after(), Exactly("}"), more]);
                } else {
                    self.push(&[Exactly("item."), field, Goal::after()]);
                }
                Step::Took
            }
            Inside::Statements { needs_one } => self.take(&[
                Statement {
                    is_needed: needs_one,
                },
                MoreStatements { in_block: false },
            ]),
            Inside::EachSecond => {
                self.push(&[MoreStatements { in_block: false }]);
                self.while_on()
            }
            Inside::Value { is_use } if self.state.rows == NONE => {
                self.take(&[Target { typed: 0, is_use }])
            }
            Inside::Value { .. } => self.take(&[Goal::word(Role::Row)]),
            Inside::List | Inside::One(_) => self.take(&[Goal::word(Role::List)]),
        }
    }

    fn letter(&mut self, goal: Goal, byte: u8) -> Step {
        let Letters {
            has_braces,
            needs_text,
            in_code,
        } = goal
        else {
            return Step::Refused;
        };
        let filled = Letters {
            has_braces,
            needs_text: false,
            in_code,
        };
        match byte {
            b'\'' if in_code => Step::Over,
            b'"' if in_code || needs_text => Step::Refused,
            b'"' => Step::Over,
            b'{' if has_braces => {
                self.state.opened = 0;
                self.state.operands = 0;
                self.take(&[Goal::operand(), Exactly("}"), filled])
            }
            b'\\' if !in_code => self.take(&[Escaped, goal]),
            b'{' | b'}' | b'\\' => Step::Refused,
            b' ' => self.take(&[goal]),
            0x21..=0x7e => self.take(&[filled]),
            // Four bytes are only needed for pictures, which the font lacks.
            0xc2..=0xef => {
                self.state.letter = Letter {
                    missing: if byte < 0xe0 { 1 } else { 2 },
                    lead: byte,
                    is_second: true,
                };
                // Blanks of other scripts begin with these.
                let may_be_blank = matches!(byte, 0xc2 | 0xe1 | 0xe2 | 0xe3 | 0xef);
                self.take(&[if may_be_blank { goal } else { filled }])
            }
            _ => Step::Refused,
        }
    }

    fn middle_of_letter(&mut self, byte: u8) -> bool {
        let Letter {
            missing,
            lead,
            is_second,
        } = self.state.letter;
        let allowed = match lead {
            0xe0 if is_second => 0xa0..=0xbf,
            0xed if is_second => 0x80..=0x9f,
            _ => 0x80..=0xbf,
        };
        let is_picture = is_second
            && match lead {
                0xe2 => (0x98..=0x9e).contains(&byte),
                0xef => byte == 0xb8,
                _ => false,
            };
        if !allowed.contains(&byte) || is_picture {
            return false;
        }
        self.state.letter = Letter {
            missing: missing - 1,
            lead,
            is_second: false,
        };
        let is_kana = lead == 0xe3 && is_second && byte > 0x80;
        if is_kana
            && let Some(at) = self.state.count.checked_sub(1)
            && let Letters { needs_text, .. } = &mut self.state.goals[at]
        {
            *needs_text = false;
        }
        self.text.push(byte);
        true
    }

    /// The first byte of a number.
    fn number(&mut self, byte: u8, can_be_negative: bool) -> Step {
        match byte {
            b'-' if can_be_negative => self.take(&[Number(Digits::Needed)]),
            b'0'..=b'9' => self.digit(Digits::Needed, byte),
            _ => Step::Refused,
        }
    }

    fn digit(&mut self, digits: Digits, byte: u8) -> Step {
        const WHOLE: u8 = 12;
        const DECIMALS: u8 = 6;
        use Digits::*;
        let is_digit = byte.is_ascii_digit();
        let next = match digits {
            Needed if byte == b'0' => Zero,
            Needed if is_digit => Whole(1),
            Needed => return Step::Refused,
            Zero | Whole(_) if byte == b'.' => Point,
            Whole(count) if is_digit && count < WHOLE => Whole(count + 1),
            Point if is_digit => Decimals(1),
            Decimals(count) if is_digit && count < DECIMALS => Decimals(count + 1),
            Point => return Step::Refused,
            Zero | Whole(_) | Decimals(_) if is_digit => return Step::Refused,
            Zero | Whole(_) | Decimals(_) => return Step::Over,
        };
        self.take(&[Number(next)])
    }

    /// The next byte on the shortest way to the end.
    fn hint(&self) -> Option<u8> {
        if self.state.letter.missing > 0 {
            let Letter {
                lead, is_second, ..
            } = self.state.letter;
            return Some(if lead == 0xe0 && is_second {
                0xa0
            } else {
                0x80
            });
        }
        let goals = &self.state.goals[..self.state.count];
        goals.iter().rev().find_map(|goal| self.hint_of(*goal))
    }

    /// Nothing if the goal can be over.
    fn hint_of(&self, goal: Goal) -> Option<u8> {
        match goal {
            Exactly(text) => Some(text.as_bytes()[0]),
            Quote(_) | EndQuote | NumberOrQuote => Some(b'"'),
            Letters { needs_text, .. } => needs_text.then_some(b'.'),
            Escaped => Some(b'n'),
            Number(Digits::Needed | Digits::Point) => Some(b'0'),
            MaybeSpace | Maybe(_) | Number(_) | Rows(_) => None,
            _ => (self.hint_of_parts(goal)).or_else(|| self.hint_of_code(goal)),
        }
    }
}

impl Goal {
    fn operand() -> Goal {
        Operand {
            can_be_text: true,
            has_sign: false,
            first: First::Other,
        }
    }

    fn word(role: Role) -> Goal {
        Word { role, typed: 0 }
    }
}
