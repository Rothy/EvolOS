//! The goals of the JSON: parts, values, elements and their properties.

use super::{
    Digits,
    Goal::{self, *},
    Guide, Inside, NONE, Sort, Step,
    most::{NAME, NAMES},
};
use crate::format::{
    self, ELEMENTS, Holds, Kind, MODES, PARTS, RESERVED, is_name_byte, is_name_start,
};

const VALUES: usize = 40;
const LISTS: usize = 5;
const COMPUTED: usize = 24;
const FIELDS: usize = 8;
const ROWS: u8 = 12;
const ELEMENTS_IN_ALL: u8 = 40;
const DEPTH: u8 = 5;
const OPTIONS: u8 = 16;
const PAIRS: u8 = 10;
const TABS: u8 = 6;
const BLOCKS: u32 = 4;
/// The bit of the first property of a timer.
const MODE: u8 = 1;

/// Keys and other fixed texts in quotes.
#[derive(Clone, Copy)]
pub enum Set {
    /// The parts from this one up to the next one that is required.
    Parts(u8),
    /// The elements that a model wants to use.
    Blocks,
    Elements {
        depth: u8,
    },
    Properties {
        element: u8,
        used: u8,
        list: u8,
        depth: u8,
    },
    One(&'static [&'static str]),
}

/// What stands behind the titles.
#[derive(Clone, Copy)]
pub enum Pairs {
    Texts,
    OfRows,
    Amounts,
}

/// What a new name stands for.
#[derive(Clone, Copy, PartialEq)]
pub enum Entry {
    Value,
    Computed,
    Field(u8),
}

fn shortest(
    all: impl Iterator<Item = (usize, &'static str)>,
    fits: impl Fn(&[u8]) -> bool,
) -> Option<(usize, &'static str)> {
    all.filter(|(_, name)| fits(name.as_bytes()))
        .min_by_key(|(_, name)| name.len())
}

impl Guide {
    fn key(&self, set: Set, fits: impl Fn(&[u8]) -> bool) -> Option<(usize, &'static str)> {
        match set {
            Set::Parts(from) => {
                let parts = PARTS.iter().enumerate().skip(from.into());
                let mut is_over = false;
                let next = parts.take_while(|(_, part)| {
                    let was_over = is_over;
                    is_over = part.required;
                    !was_over
                });
                // The one that is required leads to the end.
                next.filter(|(_, part)| fits(part.name.as_bytes()))
                    .last()
                    .map(|(at, part)| (at, part.name))
            }
            Set::Blocks => {
                let all = ELEMENTS.iter().enumerate();
                let free = all.filter(|(at, one)| one.is_block() && !self.is_wanted(*at));
                shortest(free.map(|(at, element)| (at, element.name)), fits)
            }
            Set::Elements { depth } => {
                let all = ELEMENTS.iter().enumerate();
                let possible = all.filter(|(at, _)| self.is_possible(*at, depth));
                shortest(possible.map(|(at, element)| (at, element.name)), fits)
            }
            Set::Properties { element, used, .. } => {
                let element = &ELEMENTS[usize::from(element)];
                let all = element.all_properties().enumerate();
                let has_mode = !element.is_timer() || used & MODE != 0;
                let free = all.filter(|(at, property)| {
                    used & (1 << at) == 0 && (has_mode || property.name == "mode")
                });
                free.filter(|(_, property)| fits(property.name.as_bytes()))
                    .min_by_key(|(at, property)| (!is_needed(element, *at), property.name.len()))
                    .map(|(at, property)| (at, property.name))
            }
            Set::One(all) => shortest(all.iter().copied().enumerate(), fits),
        }
    }

    fn is_possible(&self, at: usize, depth: u8) -> bool {
        let element = &ELEMENTS[at];
        let is_chosen =
            !element.is_block() || self.state.rows != NONE || self.state.chosen & (1 << at) != 0;
        let shows_rows = matches!(element.name, "entries" | "slides" | "list");
        self.has_place_for(element, depth)
            && match self.state.is_held && depth == 1 {
                true if self.owes_block() => self.is_wanted(at),
                true if self.has_unused_list() => shows_rows,
                _ => is_chosen,
            }
    }

    fn has_unused_list(&self) -> bool {
        self.names()
            .any(|(at, name)| name.sort == Sort::List && self.state.used & (1 << at) == 0)
    }

    fn is_wanted(&self, element: usize) -> bool {
        self.state.wanted & (1 << element) != 0
    }

    /// Whether an element was chosen, is missing and has a place.
    fn owes_block(&self) -> bool {
        let mut all = ELEMENTS.iter().enumerate();
        all.any(|(at, element)| self.is_wanted(at) && self.has_place_for(element, 1))
    }

    /// Whether a chosen element shows rows that do not exist.
    fn owes_list(&self) -> bool {
        let mut all = ELEMENTS.iter().enumerate();
        self.state.patience > 0
            && all.any(|(at, element)| self.is_wanted(at) && element.kind == Kind::List)
            && self.count_names(|sort| sort == Sort::List) == 0
    }

    fn has_place_for(&self, element: &format::Element, depth: u8) -> bool {
        let is_in_rows = self.state.rows != NONE;
        let has = |sort| self.count_names(|one| one == sort) > 0;
        let kind_fits = match element.kind {
            Kind::List => !is_in_rows && has(Sort::List),
            Kind::Value(_) => is_in_rows || self.can_add_value() || has(Sort::Single),
            // Without a value, there is nothing to do.
            Kind::Text if element.name == "button" => has(Sort::Single) || has(Sort::List),
            _ => true,
        };
        let place_fits = !element.is_timer() || !is_in_rows;
        kind_fits && place_fits && (depth < DEPTH || !element.is_group())
    }

    fn can_add_value(&self) -> bool {
        let values = self.count_names(|sort| matches!(sort, Sort::Single | Sort::List));
        values < VALUES && self.state.named < NAMES
    }

    fn has_room_for(&self, entry: Entry) -> bool {
        // Values that only an element names need some room too.
        let is_free = self.state.named + FIELDS < NAMES;
        is_free
            && match entry {
                Entry::Value => {
                    let is_value = |sort| matches!(sort, Sort::Single | Sort::List);
                    self.count_names(is_value) < VALUES * 3 / 4
                }
                Entry::Computed => self.count_names(|sort| sort == Sort::Computed) < COMPUTED,
                Entry::Field(list) => self.count_names(|sort| sort == Sort::Field(list)) < FIELDS,
            }
    }

    /// Whether the letters can be a new name of this kind.
    fn is_new(&self, name: &[u8], entry: Entry) -> bool {
        let is_other = |sort| match entry {
            Entry::Value => !matches!(sort, Sort::Field(_)),
            // It would change what earlier calculations with the field mean.
            Entry::Computed => true,
            Entry::Field(_) => sort == Sort::from(entry),
        };
        !name.is_empty()
            && !RESERVED.iter().any(|word| word.as_bytes() == name)
            && !(self.names()).any(|(_, one)| is_other(one.sort) && self.letters_of(one) == name)
    }

    /// The typed letters and this byte.
    fn with(&self, typed: u8, byte: u8) -> ([u8; NAME as usize + 1], usize) {
        let mut name = [0; NAME as usize + 1];
        let typed = self.typed(typed);
        name[..typed.len()].copy_from_slice(typed);
        name[typed.len()] = byte;
        (name, typed.len() + 1)
    }

    fn can_go_on(typed: u8, byte: u8) -> bool {
        typed < NAME && byte.is_ascii() && is_name_byte(byte) && (typed > 0 || is_name_start(byte))
    }

    pub(super) fn step_of_parts(&mut self, goal: Goal, byte: u8) -> Step {
        match goal {
            Key { set, typed } => {
                let letters = self.typed(typed);
                if byte == b'"' {
                    let Some((at, _)) = self.key(set, |key| key == letters) else {
                        return Step::Refused;
                    };
                    return self.choose(set, at);
                }
                let goes_on = |key: &[u8]| {
                    key.strip_prefix(letters)
                        .is_some_and(|rest| rest.first() == Some(&byte))
                };
                if self.key(set, goes_on).is_none() {
                    return Step::Refused;
                }
                let typed = typed + 1;
                self.take(&[Key { set, typed }])
            }
            Blocks { has_more } => match byte {
                b']' => Step::Took,
                b',' if has_more && self.state.wanted.count_ones() < BLOCKS => {
                    self.take(&[MaybeSpace, Exactly("\""), block()])
                }
                b'"' if !has_more => self.take(&[block()]),
                _ => Step::Refused,
            },
            Entries {
                entry: Entry::Value,
                ..
            } if byte == b'}' && self.owes_list() => {
                self.was_refused = true;
                Step::Refused
            }
            Entries { entry, has_more } => match byte {
                b'}' if has_more || !matches!(entry, Entry::Field(_)) => self.end_entries(entry),
                b',' if has_more && self.has_room_for(entry) => {
                    self.take(&[MaybeSpace, Exactly("\""), NewName { entry, typed: 0 }])
                }
                b'"' if !has_more => self.take(&[NewName { entry, typed: 0 }]),
                _ => Step::Refused,
            },
            NewName { entry, typed } => {
                if byte == b'"' {
                    if !self.is_new(self.typed(typed), entry) {
                        return Step::Refused;
                    }
                    let name = self.add_name(typed, entry.into());
                    let start: &[Goal] = match entry {
                        Entry::Value => &[Start { name }],
                        Entry::Computed => &[Quote(Inside::Expression), Known(name)],
                        Entry::Field(_) => &[Single],
                    };
                    self.push(&[Entries {
                        entry,
                        has_more: true,
                    }]);
                    self.push(start);
                    return self.take(&[Exactly(":"), MaybeSpace]);
                }
                let (name, length) = self.with(typed, byte);
                let is_last = typed + 1 == NAME;
                if !Self::can_go_on(typed, byte) || is_last && !self.is_new(&name[..length], entry)
                {
                    return Step::Refused;
                }
                let typed = typed + 1;
                self.take(&[NewName { entry, typed }])
            }
            Start { name } if byte == b'[' => {
                if self.count_names(|sort| sort == Sort::List) == LISTS {
                    return Step::Refused;
                }
                self.state.names[usize::from(name)].sort = Sort::List;
                self.state.is_held = false;
                self.take(&[
                    Exactly("{"),
                    Entries {
                        entry: Entry::Field(name),
                        has_more: false,
                    },
                ])
            }
            Start { .. } if self.state.is_held && self.owes_list() => Step::Refused,
            Start { .. } | Single => match byte {
                b'"' => self.quote(Inside::Plain { needs_text: false }),
                b't' => self.take(&[Exactly("rue")]),
                b'f' => self.take(&[Exactly("alse")]),
                _ => self.number(byte, true),
            },
            MoreRows { list, count } => match byte {
                b']' => Step::Took,
                b',' if count < ROWS => {
                    let count = count + 1;
                    let first = self
                        .names()
                        .find(|(_, name)| name.sort == Sort::Field(list));
                    let name = first.map_or(0, |(at, _)| at);
                    self.take(&[
                        MaybeSpace,
                        Exactly("{\""),
                        SameField { name, typed: 0 },
                        MoreRows { list, count },
                    ])
                }
                _ => Step::Refused,
            },
            SameField { name, typed } => {
                let letters = self.letters_of(self.state.names[usize::from(name)]);
                match letters.get(usize::from(typed)) {
                    Some(letter) if *letter == byte => {
                        let typed = typed + 1;
                        self.take(&[SameField { name, typed }])
                    }
                    None if byte == b'"' => {
                        self.take(&[Exactly(":"), MaybeSpace, Single, MoreFields { name }])
                    }
                    _ => Step::Refused,
                }
            }
            MoreFields { name } => match (self.next_field(name), byte) {
                (Some(name), b',') => {
                    self.take(&[MaybeSpace, Exactly("\""), SameField { name, typed: 0 }])
                }
                (None, b'}') => Step::Took,
                _ => Step::Refused,
            },
            Known(name) => {
                self.state.names[usize::from(name)].sort = Sort::Computed;
                Step::Over
            }
            MoreElement {
                element,
                used,
                list,
                depth,
            } => {
                let all = ELEMENTS[usize::from(element)].all_properties();
                let has_free = all.enumerate().any(|(at, _)| used & (1 << at) == 0);
                let set = Set::Properties {
                    element,
                    used,
                    list,
                    depth,
                };
                match byte {
                    b'}' if has_all(element, used) => Step::Took,
                    b',' if has_free => {
                        self.take(&[MaybeSpace, Exactly("\""), Key { set, typed: 0 }])
                    }
                    _ => Step::Refused,
                }
            }
            MoreElements { depth } => match byte {
                b']' if depth == 1
                    && self.state.patience > 0
                    && self.state.elements < ELEMENTS_IN_ALL
                    && (self.has_unused() || self.owes_block()) =>
                {
                    self.was_refused = true;
                    Step::Refused
                }
                b']' => Step::Took,
                b',' if self.state.elements < ELEMENTS_IN_ALL => {
                    self.push(&elements(depth));
                    self.take(&[MaybeSpace])
                }
                _ => Step::Refused,
            },
            LastParts => match byte {
                b'}' => Step::Took,
                b',' if self.has_switch() => {
                    let set = Set::Parts(PARTS.len() as u8 - 1);
                    self.take(&[
                        MaybeSpace,
                        Exactly("\""),
                        Key { set, typed: 0 },
                        Exactly("}"),
                    ])
                }
                _ => Step::Refused,
            },
            MoreOptions(count) => match byte {
                b']' => Step::Took,
                b',' if count < OPTIONS => self.take(&[
                    MaybeSpace,
                    Quote(Inside::Plain { needs_text: true }),
                    MoreOptions(count + 1),
                ]),
                _ => Step::Refused,
            },
            MorePairs { count, of } => match byte {
                b'}' => Step::Took,
                b',' if count < PAIRS => {
                    self.push(&pair(count + 1, of));
                    self.take(&[MaybeSpace])
                }
                _ => Step::Refused,
            },
            MoreTabs { count, depth } => match byte {
                b']' => Step::Took,
                b',' if count < TABS => {
                    self.push(&tab(count + 1, depth));
                    self.take(&[MaybeSpace])
                }
                _ => Step::Refused,
            },
            Target { typed, is_use } => {
                if byte == b'"' {
                    let is_known = self.is_single(|name| name == self.typed(typed));
                    if !is_known {
                        if !self.can_add_value() || !self.is_new(self.typed(typed), Entry::Value) {
                            return Step::Refused;
                        }
                        self.add_name(typed, Sort::Single);
                    }
                    if is_use {
                        self.use_typed(typed);
                    }
                    return Step::Over;
                }
                let (name, length) = self.with(typed, byte);
                let name = &name[..length];
                let is_last = typed + 1 == NAME;
                let can_be_new =
                    self.can_add_value() && (!is_last || self.is_new(name, Entry::Value));
                if !Self::can_go_on(typed, byte)
                    || !can_be_new && !self.is_single(|one| one.starts_with(name))
                {
                    return Step::Refused;
                }
                let typed = typed + 1;
                self.take(&[Target { typed, is_use }])
            }
            _ => Step::Refused,
        }
    }

    fn is_single(&self, is_meant: impl Fn(&[u8]) -> bool) -> bool {
        self.names()
            .any(|(_, name)| name.sort == Sort::Single && is_meant(self.letters_of(name)))
    }

    fn next_field(&self, name: u8) -> Option<u8> {
        let sort = self.state.names[usize::from(name)].sort;
        let next = self.names().nth(usize::from(name) + 1)?;
        (next.1.sort == sort).then_some(next.0)
    }

    fn end_entries(&mut self, entry: Entry) -> Step {
        match entry {
            Entry::Field(list) => self.take(&[MoreRows { list, count: 1 }]),
            _ => Step::Took,
        }
    }

    fn choose(&mut self, set: Set, at: usize) -> Step {
        match set {
            Set::One(MODES) => {
                self.choose_mode(MODES[at]);
                return Step::Took;
            }
            Set::One(_) => return Step::Took,
            Set::Blocks => {
                self.state.chosen |= 1 << at;
                self.state.wanted |= 1 << at;
                return self.take(&[Blocks { has_more: true }]);
            }
            Set::Parts(_) => match PARTS[at].name {
                "content" => {
                    self.push(&[LastParts]);
                    self.push_kind(Kind::Content, 0);
                }
                "computed" => self.push(&[
                    Exactly("{"),
                    Entries {
                        entry: Entry::Computed,
                        has_more: false,
                    },
                    Exactly(","),
                    MaybeSpace,
                    Exactly("\""),
                    Key {
                        set: Set::Parts(at as u8 + 1),
                        typed: 0,
                    },
                ]),
                _ => self.push(&[Quote(Inside::EachSecond)]),
            },
            Set::Elements { depth } => {
                self.state.elements += 1;
                self.state.wanted &= !(1 << at);
                self.state.is_held = false;
                let element = at as u8;
                self.push(&[MoreElement {
                    element,
                    used: 0,
                    list: NONE,
                    depth,
                }]);
                match ELEMENTS[at].name {
                    "button" => self.push(&[Quote(Inside::Template { needs_text: true })]),
                    _ => self.push_kind(ELEMENTS[at].kind, depth),
                }
            }
            Set::Properties {
                element,
                used,
                list,
                depth,
            } => {
                let number = at;
                let used = used | 1 << number;
                self.push(&[MoreElement {
                    element,
                    used,
                    list,
                    depth,
                }]);
                let element = &ELEMENTS[usize::from(element)];
                let Some(property) = element.property(number) else {
                    return Step::Refused;
                };
                if property.per_row && list != NONE {
                    self.push(&[Rows(self.state.rows)]);
                    self.state.rows = list;
                }
                match property.kind {
                    Kind::Statements if property.required => {
                        self.push(&[Quote(Inside::Statements { needs_one: true })]);
                    }
                    kind @ (Kind::Text | Kind::Expression) if property.per_row => {
                        let is_text = kind == Kind::Text;
                        self.push(&[Quote(Inside::OfRow { is_text })]);
                    }
                    Kind::Pairs if property.per_row => {
                        self.push(&pair(1, Pairs::OfRows));
                        self.push(&[Exactly("{")]);
                    }
                    kind => self.push_kind(kind, depth),
                }
            }
        }
        self.take(&[Exactly(":"), MaybeSpace])
    }

    fn push_kind(&mut self, kind: Kind, depth: u8) {
        let depth = depth + 1;
        match kind {
            Kind::Text => self.push(&[Quote(Inside::Template { needs_text: false })]),
            Kind::Expression => self.push(&[NumberOrQuote]),
            Kind::Varying => self.push(&[Quote(Inside::Varying)]),
            Kind::Statements => self.push(&[Quote(Inside::Statements { needs_one: false })]),
            Kind::Value(holds) => self.push(&[Quote(Inside::Value {
                is_use: matches!(holds, Holds::Flag | Holds::Shown),
            })]),
            Kind::List => self.push(&[Quote(Inside::List)]),
            Kind::Number => self.push(&[Maybe(b'-'), Number(Digits::Needed)]),
            Kind::Options => self.push(&[
                Exactly("["),
                Quote(Inside::Plain { needs_text: true }),
                MoreOptions(1),
            ]),
            Kind::One(all) => self.push(&[Quote(Inside::One(all))]),
            Kind::Pairs => {
                self.push(&pair(1, Pairs::Texts));
                self.push(&[Exactly("{")]);
            }
            Kind::Amounts => {
                self.push(&pair(1, Pairs::Amounts));
                self.push(&[Exactly("{")]);
            }
            Kind::Content => {
                self.push(&elements(depth));
                self.push(&[Exactly("[")]);
            }
            Kind::Tabs => {
                self.push(&tab(1, depth));
                self.push(&[Exactly("[")]);
            }
            Kind::Nothing => self.push(&[Exactly("true")]),
        }
    }

    /// The element whose name comes now belongs to this list.
    pub(super) fn set_list(&mut self, new: u8) {
        if let Some(MoreElement { list, .. }) = self.current_element() {
            *list = new;
        }
    }

    /// The properties for other modes cannot follow anymore.
    fn choose_mode(&mut self, mode: &str) {
        if let Some(MoreElement { element, used, .. }) = self.current_element() {
            let all = ELEMENTS[usize::from(*element)].properties.iter();
            for (at, property) in all.enumerate() {
                let is_other = match property.name {
                    "laps" => mode != "up",
                    "seconds" => mode != "down",
                    "phases" => mode != "phases",
                    _ => false,
                };
                *used |= u8::from(is_other) << at;
            }
        }
    }

    fn current_element(&mut self) -> Option<&mut Goal> {
        let mut goals = self.state.goals[..self.state.count].iter_mut().rev();
        goals.find(|goal| matches!(goal, MoreElement { .. }))
    }

    pub(super) fn hint_of_parts(&self, goal: Goal) -> Option<u8> {
        let byte = match goal {
            Key { set, typed } => {
                let letters = self.typed(typed);
                let (_, key) = self.key(set, |key| key.starts_with(letters))?;
                *key.as_bytes().get(usize::from(typed)).unwrap_or(&b'"')
            }
            Entries {
                entry: Entry::Field(_),
                has_more: false,
            } => b'"',
            Blocks { .. } => b']',
            Entries { .. } | MorePairs { .. } | LastParts => b'}',
            NewName { entry, typed } if self.is_new(self.typed(typed), entry) => b'"',
            NewName { .. } => b'x',
            Start { .. } | Single => b'"',
            MoreRows { .. } | MoreElements { .. } | MoreOptions(_) | MoreTabs { .. } => b']',
            SameField { name, typed } => {
                let letters = self.letters_of(self.state.names[usize::from(name)]);
                *letters.get(usize::from(typed)).unwrap_or(&b'"')
            }
            MoreFields { name } if self.next_field(name).is_some() => b',',
            MoreFields { .. } => b'}',
            MoreElement { element, used, .. } if has_all(element, used) => b'}',
            MoreElement { .. } => b',',
            Target { typed, .. } => {
                let letters = self.typed(typed);
                if self.is_single(|name| name == letters)
                    || self.can_add_value() && self.is_new(letters, Entry::Value)
                {
                    b'"'
                } else if self.can_add_value() {
                    b'x'
                } else {
                    let known = self.names().filter(|(_, one)| one.sort == Sort::Single);
                    let mut names = known.map(|(_, name)| self.letters_of(name));
                    let name = names.find(|name| name.starts_with(letters))?;
                    name[usize::from(typed)]
                }
            }
            _ => return None,
        };
        Some(byte)
    }
}

fn has_all(element: u8, used: u8) -> bool {
    let element = &ELEMENTS[usize::from(element)];
    (0..=element.properties.len()).all(|at| !is_needed(element, at) || used & (1 << at) != 0)
}

fn is_needed(element: &format::Element, property: usize) -> bool {
    match element.properties.get(property) {
        // The mode excludes what is not needed.
        Some(property) if element.is_timer() => {
            matches!(property.name, "mode" | "seconds" | "phases")
        }
        Some(property) => property.required,
        // A warning that is always there warns of nothing.
        None => element.name == "alert",
    }
}

fn block() -> Goal {
    Key {
        set: Set::Blocks,
        typed: 0,
    }
}

fn elements(depth: u8) -> [Goal; 3] {
    [
        Exactly("{\""),
        Key {
            set: Set::Elements { depth },
            typed: 0,
        },
        MoreElements { depth },
    ]
}

fn pair(count: u8, of: Pairs) -> [Goal; 5] {
    let content = match of {
        Pairs::Texts => Quote(Inside::Template { needs_text: false }),
        Pairs::OfRows => Quote(Inside::OfRow { is_text: true }),
        Pairs::Amounts => NumberOrQuote,
    };
    [
        Quote(Inside::Plain { needs_text: true }),
        Exactly(":"),
        MaybeSpace,
        content,
        MorePairs { count, of },
    ]
}

fn tab(count: u8, depth: u8) -> [Goal; 11] {
    let [first, key, more] = elements(depth);
    [
        Exactly("{\"tab\":"),
        MaybeSpace,
        Quote(Inside::Template { needs_text: true }),
        Exactly(","),
        MaybeSpace,
        Exactly("\"content\":["),
        first,
        key,
        more,
        Exactly("}"),
        MoreTabs { count, depth },
    ]
}

impl From<Entry> for Sort {
    fn from(entry: Entry) -> Sort {
        match entry {
            Entry::Value => Sort::Single,
            Entry::Computed => Sort::Pending,
            Entry::Field(list) => Sort::Field(list),
        }
    }
}
