//! What the format consists of. The checkers, the schema and the tests of the
//! instructions all read these tables.

use crate::description::{Function, Rows};

/// The parts of a view, in the order in which a model writes them.
pub const PARTS: [Part; 7] = [
    Part::new("title", true),
    // Nobody sees it, but small models calculate better after it.
    Part::new("plan", true),
    // Nobody needs it either, but what a small model chose here, it has to use.
    Part::new("blocks", true),
    Part::new("values", true),
    Part::new("computed", true),
    Part::new("content", true),
    Part::new("every second", false),
];

/// One symbol for the menu. The catalog has it, small models are not asked.
pub const ICON: &str = "icon";

pub struct Part {
    pub name: &'static str,
    pub required: bool,
}

impl Part {
    const fn new(name: &'static str, required: bool) -> Self {
        Part { name, required }
    }
}

/// What a property contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Text with calculations in braces.
    Text,
    Expression,
    /// A calculation that can change its result, so no single number.
    Varying,
    Statements,
    /// The name of the value that the user changes.
    Value(Holds),
    /// The name of a list.
    List,
    Number,
    /// The texts of a choice.
    Options,
    One(&'static [&'static str]),
    /// Titles and texts.
    Pairs,
    /// Names and calculations.
    Amounts,
    Content,
    Tabs,
    Nothing,
}

/// What a value starts with if only an element names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Number,
    Text,
    Flag,
    /// A number that the element shows by itself.
    Shown,
}

pub struct Element {
    pub name: &'static str,
    /// What stands behind the name.
    pub kind: Kind,
    pub properties: &'static [Property],
}

pub struct Property {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    /// Whether it is calculated for every row of the list, which is `item`.
    pub per_row: bool,
}

const fn must(name: &'static str, kind: Kind) -> Property {
    Property {
        name,
        kind,
        required: true,
        per_row: false,
    }
}

const fn may(name: &'static str, kind: Kind) -> Property {
    Property {
        required: false,
        ..must(name, kind)
    }
}

const fn per_row(name: &'static str, kind: Kind) -> Property {
    Property {
        per_row: true,
        ..must(name, kind)
    }
}

const fn may_per_row(name: &'static str, kind: Kind) -> Property {
    Property {
        required: false,
        ..per_row(name, kind)
    }
}

const fn element(name: &'static str, kind: Kind, properties: &'static [Property]) -> Element {
    Element {
        name,
        kind,
        properties,
    }
}

pub const ALERTS: &[&str] = &["info", "good", "warning", "error"];
pub const BUTTONS: &[&str] = &["normal", "main", "danger"];
pub const CHOICES: &[&str] = &["buttons", "radio", "menu"];
/// How a timer counts.
pub const MODES: &[&str] = &["up", "down", "phases"];
pub const ICONS: &[&str] = &[
    "plus", "minus", "check", "trash", "close", "up", "down", "left", "right", "search", "clock",
    "edit",
];

/// The elements that a model chooses before it writes values. The others only
/// show or arrange something.
pub const BLOCKS: [&str; 15] = [
    "entries", "counter", "timer", "slides", "list", "table", "chart", "progress", "input",
    "number", "slider", "checkbox", "switch", "choice", "button",
];

/// Every element may have this property too. It is only about the rows for
/// elements with a list.
pub const IF: Property = may_per_row("if", Kind::Varying);

const LABEL: Property = must("label", Kind::Text);
const DO: Property = may("do", Kind::Statements);
const EMPTY: Property = may("empty", Kind::Text);

pub const ELEMENTS: [Element; 28] = [
    element("heading", Kind::Text, &[]),
    element("text", Kind::Text, &[]),
    element("note", Kind::Text, &[]),
    element("big", Kind::Text, &[]),
    element("badge", Kind::Text, &[]),
    element("alert", Kind::Text, &[may("look", Kind::One(ALERTS))]),
    element("facts", Kind::Pairs, &[]),
    element("progress", Kind::Varying, &[must("max", Kind::Expression)]),
    element("divider", Kind::Nothing, &[]),
    element(
        "input",
        Kind::Value(Holds::Text),
        &[LABEL, may("lines", Kind::Number), DO],
    ),
    element(
        "number",
        Kind::Value(Holds::Number),
        &[
            LABEL,
            may("min", Kind::Number),
            may("max", Kind::Number),
            may("step", Kind::Number),
            DO,
        ],
    ),
    element(
        "slider",
        Kind::Value(Holds::Number),
        &[
            LABEL,
            must("min", Kind::Number),
            must("max", Kind::Number),
            may("step", Kind::Number),
            DO,
        ],
    ),
    element("checkbox", Kind::Value(Holds::Flag), &[LABEL, DO]),
    element("switch", Kind::Value(Holds::Flag), &[LABEL, DO]),
    element(
        "choice",
        Kind::Value(Holds::Text),
        &[
            LABEL,
            must("options", Kind::Options),
            may("look", Kind::One(CHOICES)),
            DO,
        ],
    ),
    element(
        "button",
        Kind::Text,
        &[
            must("do", Kind::Statements),
            may("look", Kind::One(BUTTONS)),
            may("icon", Kind::One(ICONS)),
        ],
    ),
    element(
        "list",
        Kind::List,
        &[
            per_row("content", Kind::Content),
            may("across", Kind::Number),
            EMPTY,
        ],
    ),
    element(
        "table",
        Kind::List,
        &[per_row("columns", Kind::Pairs), EMPTY],
    ),
    element(
        "chart",
        Kind::List,
        &[
            per_row("label", Kind::Text),
            per_row("amount", Kind::Expression),
            EMPTY,
        ],
    ),
    element("row", Kind::Content, &[]),
    element("column", Kind::Content, &[]),
    element("card", Kind::Text, &[must("content", Kind::Content)]),
    element("section", Kind::Text, &[must("content", Kind::Content)]),
    element("tabs", Kind::Tabs, &[]),
    element("entries", Kind::List, &[EMPTY]),
    element(
        "counter",
        Kind::Value(Holds::Shown),
        &[
            LABEL,
            may("min", Kind::Number),
            may("max", Kind::Number),
            may("step", Kind::Number),
            DO,
        ],
    ),
    element(
        "timer",
        Kind::Value(Holds::Shown),
        &[
            may("mode", Kind::One(MODES)),
            may("label", Kind::Text),
            may("seconds", Kind::Expression),
            may("phases", Kind::Amounts),
            may("laps", Kind::Nothing),
            DO,
        ],
    ),
    element(
        "slides",
        Kind::List,
        &[
            per_row("front", Kind::Text),
            may_per_row("back", Kind::Text),
            EMPTY,
        ],
    ),
];

impl Element {
    /// The property with this number. The last one is [`IF`].
    pub fn property(&self, number: usize) -> Option<&'static Property> {
        match number {
            _ if number == self.properties.len() => Some(&IF),
            _ => self.properties.get(number),
        }
    }

    pub fn all_properties(&self) -> impl Iterator<Item = &'static Property> {
        self.properties.iter().chain([&IF])
    }

    pub fn is_timer(&self) -> bool {
        self.name == "timer"
    }

    pub fn is_block(&self) -> bool {
        BLOCKS.contains(&self.name)
    }

    /// Whether other elements belong into it.
    pub fn is_group(&self) -> bool {
        let holds_elements = |kind| matches!(kind, Kind::Content | Kind::Tabs);
        holds_elements(self.kind) || self.properties.iter().any(|one| holds_elements(one.kind))
    }
}

/// A function that calculates with single values.
pub struct Calculation {
    pub name: &'static str,
    pub function: Function,
    pub least: usize,
    pub most: usize,
}

const fn calculation(
    name: &'static str,
    function: Function,
    least: usize,
    most: usize,
) -> Calculation {
    Calculation {
        name,
        function,
        least,
        most,
    }
}

pub const CALCULATIONS: [Calculation; 21] = [
    calculation("round", Function::Round, 1, 2),
    calculation("floor", Function::Floor, 1, 1),
    calculation("ceil", Function::Ceil, 1, 1),
    calculation("abs", Function::Abs, 1, 1),
    calculation("sqrt", Function::Sqrt, 1, 1),
    calculation("pow", Function::Pow, 2, 2),
    calculation("min", Function::Min, 2, 4),
    calculation("max", Function::Max, 2, 4),
    calculation("random", Function::Random, 0, 2),
    calculation("number", Function::Number, 1, 1),
    calculation("string", Function::Text, 1, 1),
    calculation("length", Function::Length, 1, 1),
    calculation("upper", Function::Upper, 1, 1),
    calculation("lower", Function::Lower, 1, 1),
    calculation("trim", Function::Trim, 1, 1),
    calculation("contains", Function::Contains, 2, 2),
    calculation("fixed", Function::Fixed, 2, 2),
    calculation("minutes", Function::Minutes, 1, 1),
    calculation("time", Function::Time, 1, 1),
    calculation("date", Function::Date, 1, 1),
    calculation("days", Function::Days, 1, 1),
];

/// A function that goes through a list.
pub struct Summary {
    pub name: &'static str,
    pub function: Rows,
    /// Whether it needs to know what to take from each row.
    pub takes_value: bool,
}

const fn summary(name: &'static str, function: Rows, takes_value: bool) -> Summary {
    Summary {
        name,
        function,
        takes_value,
    }
}

pub const SUMMARIES: [Summary; 5] = [
    summary("count", Rows::Count, false),
    summary("sum", Rows::Sum, true),
    summary("average", Rows::Average, true),
    summary("min", Rows::Min, true),
    summary("max", Rows::Max, true),
];

/// Models write these behind a value out of habit. The number says how many
/// arguments follow, or `None` for no brackets at all.
pub const METHODS: [(&str, Function, Option<usize>); 7] = [
    ("length", Function::Length, None),
    ("toFixed", Function::Fixed, Some(1)),
    ("trim", Function::Trim, Some(0)),
    ("toUpperCase", Function::Upper, Some(0)),
    ("toLowerCase", Function::Lower, Some(0)),
    ("includes", Function::Contains, Some(1)),
    ("toString", Function::Text, Some(0)),
];

/// Other names that are understood, but never needed.
pub const OTHER_NAMES: [(&str, &str); 9] = [
    ("avg", "average"),
    ("mean", "average"),
    ("len", "length"),
    ("parseFloat", "number"),
    ("parseInt", "number"),
    ("Number", "number"),
    ("String", "string"),
    ("includes", "contains"),
    ("toFixed", "fixed"),
];

/// What can be done with a list.
pub const LIST_ACTIONS: [&str; 4] = ["push", "remove", "clear", "setAll"];

/// Words that cannot be the name of a value.
pub const RESERVED: [&str; 16] = [
    "true",
    "false",
    "null",
    "item",
    "now",
    "if",
    "else",
    "return",
    "and",
    "or",
    "not",
    "let",
    "const",
    "var",
    "Math",
    "undefined",
];

/// Whether a name can begin with this byte of UTF-8.
pub fn is_name_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || !byte.is_ascii()
}

pub fn is_name_byte(byte: u8) -> bool {
    is_name_start(byte) || byte.is_ascii_digit()
}

/// Pictures that the font of EvolOS does not know.
pub fn is_picture(letter: char) -> bool {
    letter >= '\u{10000}' || matches!(letter, '\u{2600}'..='\u{27BF}' | '\u{FE00}'..='\u{FE0F}')
}

/// The most of everything, for a view from any model.
pub mod most {
    /// Bytes of a description.
    pub const DESCRIPTION: usize = 32 << 10;
    pub const VALUES: usize = 60;
    pub const COMPUTED: usize = 60;
    pub const FIELDS: usize = 16;
    pub const START_ROWS: usize = 100;
    pub const ELEMENTS: usize = 200;
    pub const DEPTH: usize = 8;
    pub const PAIRS: usize = 24;
    pub const OPTIONS: usize = 30;
    pub const TABS: usize = 8;
    pub const NAME: usize = 40;
    /// Bytes of one text or calculation.
    pub const TEXT: usize = 2000;
    /// Steps of one calculation, one inside of the other.
    pub const STEPS_DEEP: usize = 100;
    pub const BLOCKS_DEEP: usize = 8;
    /// Statements of one text.
    pub const STATEMENTS: usize = 60;
}
