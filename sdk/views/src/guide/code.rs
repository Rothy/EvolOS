//! The goals of calculations and statements.

use super::{
    Goal::{self, *},
    Guide, NONE, Name, Sort, Step,
};
use crate::{
    description::Function,
    format::{CALCULATIONS, SUMMARIES, is_name_byte},
};

const OPENED: u8 = 12;
const OPERANDS: u8 = 40;
const BLOCKS: u8 = 4;
const STATEMENTS: u8 = 24;

/// Where a value stands, if that gives it more meanings.
#[derive(Clone, Copy)]
pub enum First {
    /// The first argument of this calculation.
    Argument(u8),
    /// What a list removes.
    Removed {
        can_be_item: bool,
    },
    /// It has to be a name, so that the result can change.
    Varying,
    Other,
}

/// What a word is used for.
#[derive(Clone, Copy)]
pub enum Role {
    Operand(First),
    Statement {
        can_else: bool,
    },
    List,
    ListOfSummary(u8),
    Field(u8),
    Pushed {
        list: u8,
        used: u8,
        needs_all: bool,
    },
    Action(u8),
    /// What an element in the rows of a list changes.
    Row,
    /// A value that is yes or no.
    Switch,
}

#[derive(Clone, Copy)]
enum Meaning {
    Single,
    List(u8),
    /// The field with this number.
    Field(u8),
    Item,
    Calculation(u8),
    Summary(u8),
    If,
    Else,
    Return,
    Push,
    Remove,
    Clear,
    SetAll,
}

impl Guide {
    fn can_open(&self) -> bool {
        self.state.opened < OPENED
    }

    fn is_switch(&self, at: u8, name: Name) -> bool {
        name.sort == Sort::Single && self.is_condition(at)
    }

    pub(super) fn has_switch(&self) -> bool {
        self.names().any(|(at, name)| self.is_switch(at, name))
    }

    pub(super) fn while_on(&mut self) -> Step {
        self.state.blocks = 1;
        self.push(&block(true));
        self.take(&[
            Exactly("if"),
            MaybeSpace,
            Exactly("("),
            Maybe(b'!'),
            Goal::word(Role::Switch),
            Goal::after(),
            Exactly(")"),
            MaybeSpace,
        ])
    }

    /// Goes through all words that are possible here, the most likely meaning
    /// of a word first.
    fn words(&self, role: Role, mut see: impl FnMut(&[u8], Meaning)) {
        let rows = self.state.rows;
        let values = |is_meant: fn(Sort) -> bool, see: &mut dyn FnMut(&[u8], Meaning)| {
            for (at, name) in self.names().filter(|(_, name)| is_meant(name.sort)) {
                let meaning = match name.sort {
                    Sort::List => Meaning::List(at),
                    _ => Meaning::Single,
                };
                see(self.letters_of(name), meaning);
            }
        };
        let fields = |list: u8, see: &mut dyn FnMut(&[u8], Meaning)| {
            let fields = self
                .names()
                .filter(|(_, name)| name.sort == Sort::Field(list));
            for (at, (_, name)) in fields.enumerate() {
                see(self.letters_of(name), Meaning::Field(at as u8));
            }
        };
        match role {
            Role::Operand(first) => {
                let is_meant = |sort| matches!(sort, Sort::Single | Sort::List | Sort::Computed);
                values(is_meant, &mut see);
                if rows != NONE {
                    fields(rows, &mut see);
                    see(b"item", Meaning::Item);
                }
                see(b"now", Meaning::Single);
                if !matches!(first, First::Varying) {
                    see(b"true", Meaning::Single);
                    see(b"false", Meaning::Single);
                }
                if !self.can_open() {
                    return;
                }
                for (at, one) in CALCULATIONS.iter().enumerate() {
                    if one.function != Function::Random || self.state.is_action {
                        see(one.name.as_bytes(), Meaning::Calculation(at as u8));
                    }
                }
                if self.count_names(|sort| sort == Sort::List) > 0 {
                    for (at, one) in SUMMARIES.iter().enumerate() {
                        see(one.name.as_bytes(), Meaning::Summary(at as u8));
                    }
                }
            }
            Role::Statement { can_else } => {
                values(|sort| matches!(sort, Sort::Single | Sort::List), &mut see);
                if rows != NONE {
                    fields(rows, &mut see);
                    see(b"item", Meaning::Item);
                }
                if self.state.blocks < BLOCKS {
                    see(b"if", Meaning::If);
                }
                if self.state.blocks > 0 {
                    see(b"return", Meaning::Return);
                }
                if can_else {
                    see(b"else", Meaning::Else);
                }
            }
            Role::List | Role::ListOfSummary(_) => values(|sort| sort == Sort::List, &mut see),
            Role::Field(list) => fields(list, &mut see),
            Role::Pushed { list, used, .. } => fields(list, &mut |name, meaning| {
                if matches!(meaning, Meaning::Field(at) if used & (1 << at) == 0) {
                    see(name, meaning);
                }
            }),
            Role::Action(_) => {
                see(b"push", Meaning::Push);
                see(b"remove", Meaning::Remove);
                see(b"clear", Meaning::Clear);
                see(b"setAll", Meaning::SetAll);
            }
            Role::Switch => {
                for (_, name) in self.names().filter(|(at, name)| self.is_switch(*at, *name)) {
                    see(self.letters_of(name), Meaning::Single);
                }
            }
            Role::Row => {
                see(b"item", Meaning::Item);
                fields(rows, &mut |name, meaning| {
                    let is_hidden = self.names().any(|(_, other)| {
                        !matches!(other.sort, Sort::Field(_)) && self.letters_of(other) == name
                    });
                    if !is_hidden {
                        see(name, meaning);
                    }
                });
            }
        }
    }

    pub(super) fn step_of_code(&mut self, goal: Goal, byte: u8) -> Step {
        match goal {
            Operand {
                can_be_text,
                has_sign,
                first,
            } => self.operand(can_be_text, has_sign, first, byte),
            AfterOperand { is_text, has_space } => self.after_operand(is_text, has_space, byte),
            Word { role, typed } => self.word(role, typed, byte),
            AfterList(list) => match byte {
                b'.' => self.take(&[Exactly("length"), Goal::after()]),
                b'[' if self.can_open() => {
                    self.state.opened += 1;
                    self.take(&[
                        Goal::operand(),
                        Exactly("]."),
                        Goal::word(Role::Field(list)),
                        Goal::after(),
                    ])
                }
                _ => Step::Refused,
            },
            FirstArgument(calculation) => {
                let least = CALCULATIONS[usize::from(calculation)].least;
                if least == 0 && byte == b')' {
                    return self.take(&[Goal::after()]);
                }
                self.push(&[MoreArguments {
                    calculation,
                    count: 1,
                }]);
                self.operand(true, false, First::Argument(calculation), byte)
            }
            MoreArguments { calculation, count } => {
                let function = &CALCULATIONS[usize::from(calculation)];
                match byte {
                    b',' if usize::from(count) < function.most => self.take(&[
                        MaybeSpace,
                        Goal::operand(),
                        MoreArguments {
                            calculation,
                            count: count + 1,
                        },
                    ]),
                    b')' if usize::from(count) >= function.least => self.take(&[Goal::after()]),
                    _ => Step::Refused,
                }
            }
            MoreSummary {
                has_condition,
                rows,
            } => match byte {
                b',' if !has_condition => self.take(&[
                    MaybeSpace,
                    Goal::operand(),
                    MoreSummary {
                        has_condition: true,
                        rows,
                    },
                ]),
                b')' => {
                    self.state.rows = rows;
                    self.take(&[Goal::after()])
                }
                _ => Step::Refused,
            },
            Statement { is_needed } => {
                if byte.is_ascii_alphabetic() || byte == b'_' {
                    return self.statement(false, byte);
                }
                if is_needed { Step::Refused } else { Step::Over }
            }
            MoreStatements { in_block } => match byte {
                b';' => self.take(&[MaybeSpace, Statement { is_needed: false }, goal]),
                b' ' if in_block => self.take(&[goal]),
                b'}' if in_block => {
                    self.state.blocks -= 1;
                    Step::Took
                }
                _ if in_block => Step::Refused,
                _ => Step::Over,
            },
            AfterBlock {
                can_else,
                has_space,
            } => match byte {
                b' ' if !has_space => self.take(&[AfterBlock {
                    can_else,
                    has_space: true,
                }]),
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.statement(can_else, byte),
                _ => Step::Over,
            },
            ElseBody => match byte {
                b'{' => {
                    self.state.blocks += 1;
                    self.push(&block(false)[1..]);
                    Step::Took
                }
                b'i' if self.state.blocks < BLOCKS => {
                    self.state.blocks += 2;
                    self.push(&[LeaveBlock]);
                    self.push(&block(true));
                    self.push(&condition());
                    self.take(&[Exactly("f")])
                }
                _ => Step::Refused,
            },
            LeaveBlock => {
                self.state.blocks -= 1;
                Step::Over
            }
            Assign { has_space } => match byte {
                b' ' if !has_space => self.take(&[Assign { has_space: true }]),
                b'=' => {
                    let sign = self.text.len() as u16;
                    self.take(&[MaybeSpace, Goal::operand(), Changed(sign)])
                }
                b'+' | b'-' => self.take(&[AssignAfter(byte)]),
                b'*' | b'/' => self.take(&[Exactly("="), MaybeSpace, Goal::operand()]),
                _ => Step::Refused,
            },
            AssignAfter(sign) => match byte {
                b'=' => self.take(&[MaybeSpace, Goal::operand()]),
                _ if byte == sign => Step::Took,
                _ => Step::Refused,
            },
            Changed(_) if self.state.patience == 0 => Step::Over,
            Changed(sign) => {
                let (left, right) = self.text.split_at(sign.into());
                let left = left.trim_ascii_end();
                let is_name = |byte: &u8| is_name_byte(*byte) || *byte == b'.';
                let start = left.iter().rposition(|byte| !is_name(byte));
                if left[start.map_or(0, |at| at + 1)..] == *right[1..].trim_ascii() {
                    self.was_refused = true;
                    return Step::Refused;
                }
                Step::Over
            }
            MorePushed {
                list,
                used,
                needs_all,
            } => {
                let has_free = (used.count_ones() as usize) < self.fields_of(list);
                match byte {
                    b',' if has_free => self.take(&[
                        MaybeSpace,
                        Goal::word(Role::Pushed {
                            list,
                            used,
                            needs_all,
                        }),
                    ]),
                    b'}' if !has_free || !needs_all => Step::Took,
                    _ => Step::Refused,
                }
            }
            _ => Step::Refused,
        }
    }

    fn fields_of(&self, list: u8) -> usize {
        self.count_names(|sort| sort == Sort::Field(list))
    }

    fn operand(&mut self, can_be_text: bool, has_sign: bool, first: First, byte: u8) -> Step {
        match byte {
            b'(' if self.can_open() => {
                self.state.opened += 1;
                let inner = Operand {
                    can_be_text: !matches!(first, First::Varying),
                    has_sign: false,
                    first: first.inside(),
                };
                self.take(&[MaybeSpace, inner, Exactly(")"), Goal::after()])
            }
            b'!' | b'-' if !has_sign && self.can_open() => {
                self.state.opened += 1;
                self.take(&[Operand {
                    can_be_text: byte == b'!' && !matches!(first, First::Varying),
                    has_sign: true,
                    first: first.inside(),
                }])
            }
            b'\'' if can_be_text => {
                self.state.operands += 1;
                self.take(&[
                    Letters {
                        has_braces: false,
                        needs_text: false,
                        in_code: true,
                    },
                    Exactly("'"),
                    AfterOperand {
                        is_text: true,
                        has_space: false,
                    },
                ])
            }
            b'0'..=b'9' if !matches!(first, First::Varying) => {
                self.state.operands += 1;
                self.push(&[Goal::after()]);
                self.number(byte, false)
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                self.state.operands += 1;
                self.word(Role::Operand(first), 0, byte)
            }
            _ => Step::Refused,
        }
    }

    fn after_operand(&mut self, is_text: bool, has_space: bool, byte: u8) -> Step {
        if byte == b' ' && !has_space {
            return self.take(&[AfterOperand {
                is_text,
                has_space: true,
            }]);
        }
        let has_room = self.state.operands < OPERANDS;
        let sign: &[Goal] = match byte {
            b'+' => &[],
            b'*' if !is_text => &[Maybe(b'*')],
            b'-' | b'/' | b'%' | b'^' if !is_text => &[],
            b'=' | b'!' => &[Exactly("="), Maybe(b'=')],
            b'<' | b'>' => &[Maybe(b'=')],
            b'&' => &[Exactly("&")],
            b'|' => &[Exactly("|")],
            b'?' if has_room && self.can_open() => {
                self.state.opened += 1;
                return self.take(&[
                    MaybeSpace,
                    Goal::operand(),
                    Exactly(":"),
                    MaybeSpace,
                    Goal::operand(),
                ]);
            }
            _ => return Step::Over,
        };
        if !has_room {
            return Step::Refused;
        }
        let needs_number = matches!(byte, b'-' | b'*' | b'/' | b'%' | b'^');
        self.push(&[
            MaybeSpace,
            Operand {
                can_be_text: !needs_number,
                has_sign: false,
                first: First::Other,
            },
        ]);
        self.take(sign)
    }

    fn statement(&mut self, can_else: bool, byte: u8) -> Step {
        if self.state.statements == STATEMENTS {
            return Step::Refused;
        }
        self.state.statements += 1;
        self.state.opened = 0;
        self.state.operands = 0;
        self.word(Role::Statement { can_else }, 0, byte)
    }

    fn word(&mut self, role: Role, typed: u8, byte: u8) -> Step {
        let letters = self.typed(typed);
        if byte.is_ascii() && is_name_byte(byte) {
            let mut is_possible = false;
            self.words(role, |word, _| {
                is_possible |= word.get(letters.len()) == Some(&byte) && word.starts_with(letters);
            });
            if !is_possible {
                return Step::Refused;
            }
            let typed = typed + 1;
            return self.take(&[Word { role, typed }]);
        }
        let mut found = None;
        self.words(role, |word, meaning| {
            if found.is_none() && word == letters && meaning.can_come_before(byte) {
                found = Some(meaning);
            }
        });
        match found {
            Some(meaning) => {
                match (role, meaning) {
                    (Role::Statement { .. }, _) => self.change_typed(typed),
                    (_, Meaning::Single) | (Role::List, _) => self.use_typed(typed),
                    (_, Meaning::List(_)) if byte == b'[' => self.use_typed(typed),
                    _ => {}
                }
                self.after_word(role, meaning, byte)
            }
            None => Step::Refused,
        }
    }

    fn change_typed(&mut self, typed: u8) {
        let value = self.typed_value(typed);
        self.state.target = value.unwrap_or(NONE);
        if let Some(value) = value
            && self.is_condition(value)
        {
            self.state.used |= 1 << value;
        }
    }

    fn after_word(&mut self, role: Role, meaning: Meaning, byte: u8) -> Step {
        let rows = self.state.rows;
        match (role, meaning) {
            (Role::Operand(_), Meaning::Single | Meaning::Field(_)) => self.push(&[Goal::after()]),
            (Role::Operand(First::Removed { can_be_item: true }), Meaning::Item)
                if byte == b')' => {}
            (Role::Operand(_), Meaning::Item) => {
                self.push(&[Exactly("."), Goal::word(Role::Field(rows)), Goal::after()])
            }
            (Role::Operand(first), Meaning::List(list)) => {
                self.list_as_operand(first, list, byte);
            }
            (_, Meaning::Calculation(at)) => {
                self.state.opened += 1;
                return self.take(&[FirstArgument(at)]);
            }
            (_, Meaning::Summary(at)) => {
                self.state.opened += 1;
                return self.take(&[Goal::word(Role::ListOfSummary(at))]);
            }
            (Role::ListOfSummary(summary), Meaning::List(list)) => self.summary(summary, list),
            (Role::List, Meaning::List(list)) => self.set_list(list),
            (Role::Statement { .. }, Meaning::Single | Meaning::Field(_)) => {
                self.push(&[Assign { has_space: false }]);
            }
            (Role::Statement { .. }, Meaning::Item) => self.push(&[
                Exactly("."),
                Goal::word(Role::Field(rows)),
                Assign { has_space: false },
            ]),
            (Role::Statement { .. }, Meaning::List(list)) if byte == b'.' => {
                self.push(&[Exactly("."), Goal::word(Role::Action(list))]);
            }
            (Role::Statement { .. }, Meaning::List(_)) => {
                self.push(&[MaybeSpace, Exactly("="), MaybeSpace, Exactly("[]")]);
            }
            (_, Meaning::If) => {
                self.state.blocks += 1;
                self.push(&block(true));
                self.push(&condition());
            }
            (_, Meaning::Else) => self.push(&[MaybeSpace, ElseBody]),
            (Role::Row, Meaning::Item) => {
                self.push(&[Exactly("."), Goal::word(Role::Field(rows))]);
            }
            (
                Role::Pushed {
                    list,
                    used,
                    needs_all,
                },
                Meaning::Field(at),
            ) => {
                if byte != b':' {
                    return Step::Refused;
                }
                return self.take(&[
                    MaybeSpace,
                    Goal::operand(),
                    MorePushed {
                        list,
                        used: used | 1 << at,
                        needs_all,
                    },
                ]);
            }
            (Role::Action(list), action) => return self.act(list, action),
            _ => {}
        }
        Step::Over
    }

    fn list_as_operand(&mut self, first: First, list: u8, byte: u8) {
        let function = match first {
            First::Argument(at) => Some(&CALCULATIONS[usize::from(at)]),
            _ => None,
        };
        let summary = function.and_then(|one| SUMMARIES.iter().position(|s| s.name == one.name));
        match (function, summary) {
            (_, Some(summary)) if byte == b',' => {
                // It is no calculation with single values after all.
                self.pop();
                self.summary(summary as u8, list);
            }
            (Some(one), _) if byte == b')' && one.function == Function::Length => {}
            _ => self.push(&[AfterList(list)]),
        }
    }

    fn summary(&mut self, summary: u8, list: u8) {
        self.push(&[MoreSummary {
            has_condition: false,
            rows: self.state.rows,
        }]);
        self.state.rows = list;
        if SUMMARIES[usize::from(summary)].takes_value {
            self.push(&[Exactly(","), MaybeSpace, Goal::operand()]);
        }
    }

    fn act(&mut self, list: u8, action: Meaning) -> Step {
        self.state.opened += 1;
        let rows = self.state.rows;
        let fields = |needs_all| {
            Goal::word(Role::Pushed {
                list,
                used: 0,
                needs_all,
            })
        };
        match action {
            Meaning::Push => self.take(&[Exactly("{"), MaybeSpace, fields(true), Exactly(")")]),
            Meaning::SetAll => {
                self.state.rows = list;
                self.take(&[
                    Exactly("{"),
                    MaybeSpace,
                    fields(false),
                    Rows(rows),
                    Exactly(")"),
                ])
            }
            Meaning::Remove => {
                self.state.rows = list;
                let first = First::Removed {
                    can_be_item: rows == list,
                };
                self.take(&[
                    Operand {
                        can_be_text: true,
                        has_sign: false,
                        first,
                    },
                    Rows(rows),
                    Exactly(")"),
                ])
            }
            _ => self.take(&[Exactly(")")]),
        }
    }

    pub(super) fn hint_of_code(&self, goal: Goal) -> Option<u8> {
        let byte = match goal {
            Operand {
                first: first @ First::Varying,
                ..
            } => return self.hint_of_word(Role::Operand(first), 0),
            Operand { .. } => b'0',
            Word { role, typed } => return self.hint_of_word(role, typed),
            AfterList(_) => b'.',
            FirstArgument(at) if CALCULATIONS[usize::from(at)].least == 0 => b')',
            FirstArgument(_) => b'0',
            MoreArguments { calculation, count } => {
                let least = CALCULATIONS[usize::from(calculation)].least;
                if usize::from(count) < least {
                    b','
                } else {
                    b')'
                }
            }
            MoreSummary { .. } => b')',
            Statement { is_needed: true } => {
                return self.hint_of_word(Role::Statement { can_else: false }, 0);
            }
            MoreStatements { in_block: true } => b'}',
            ElseBody => b'{',
            Assign { .. } | AssignAfter(_) => b'=',
            MorePushed {
                list,
                used,
                needs_all,
            } => {
                let is_full = used.count_ones() as usize == self.fields_of(list);
                if is_full || !needs_all { b'}' } else { b',' }
            }
            _ => return None,
        };
        Some(byte)
    }

    fn hint_of_word(&self, role: Role, typed: u8) -> Option<u8> {
        let letters = self.typed(typed);
        let mut best: Option<((bool, usize), Option<u8>)> = None;
        self.words(role, |word, meaning| {
            if !word.starts_with(letters) {
                return;
            }
            let worth = (matches!(meaning, Meaning::If | Meaning::Else), word.len());
            if best.is_some_and(|(other, _)| other <= worth) {
                return;
            }
            let next = word.get(letters.len()).copied();
            best = Some((worth, next.or_else(|| meaning.hint(role))));
        });
        best?.1
    }
}

impl First {
    /// What it means for a value in brackets or behind a sign.
    fn inside(self) -> First {
        match self {
            First::Varying => First::Varying,
            _ => First::Other,
        }
    }
}

impl Meaning {
    fn can_come_before(self, byte: u8) -> bool {
        use Meaning::*;
        match self {
            Calculation(_) | Summary(_) | Push | Remove | Clear | SetAll => byte == b'(',
            If => matches!(byte, b' ' | b'('),
            Single | List(_) | Field(_) | Item | Else | Return => byte != b'(',
        }
    }

    /// What has to follow in this role, if anything.
    fn hint(self, role: Role) -> Option<u8> {
        use Meaning::*;
        match (role, self) {
            (_, Calculation(_) | Summary(_) | Push | Remove | Clear | SetAll | If) => Some(b'('),
            (_, Else) => Some(b'{'),
            (Role::Statement { .. }, Single | Field(_)) => Some(b'='),
            (Role::Pushed { .. }, _) => Some(b':'),
            (Role::ListOfSummary(at), _) if SUMMARIES[usize::from(at)].takes_value => Some(b','),
            (Role::ListOfSummary(_), _) => Some(b')'),
            (Role::List, _) => None,
            (_, Item | List(_)) => Some(b'.'),
            (_, Single | Field(_) | Return) => None,
        }
    }
}

fn condition() -> [Goal; 5] {
    [
        MaybeSpace,
        Exactly("("),
        Goal::operand(),
        Exactly(")"),
        MaybeSpace,
    ]
}

fn block(can_else: bool) -> [Goal; 5] {
    [
        Exactly("{"),
        MaybeSpace,
        Statement { is_needed: true },
        MoreStatements { in_block: true },
        AfterBlock {
            can_else,
            has_space: false,
        },
    ]
}

impl Goal {
    pub(super) fn after() -> Goal {
        AfterOperand {
            is_text: false,
            has_space: false,
        }
    }
}
