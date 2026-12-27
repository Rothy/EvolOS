//! A checked view. All names are resolved, so every number points to something.

use alloc::{boxed::Box, string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    pub title: String,
    /// What a model or a person wrote, so it can be anything.
    pub icon: String,
    pub values: Vec<Value>,
    pub computed: Vec<Computed>,
    /// The order in which computed values can be calculated.
    pub order: Vec<usize>,
    pub every_second: Vec<Statement>,
    /// Whether something happens every second or depends on the time.
    pub needs_time: bool,
    pub content: Vec<Element>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub name: String,
    pub start: Start,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    Single(Single),
    List(List),
}

/// A value that is no list.
#[derive(Clone, Debug, PartialEq)]
pub enum Single {
    Number(f64),
    Text(String),
    Flag(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub fields: Vec<Field>,
    /// As many values in each row as there are fields.
    pub rows: Vec<Vec<Single>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// What it contains if nothing else is said.
    pub blank: Single,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Computed {
    pub name: String,
    pub expression: Expression,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expression {
    Single(Single),
    /// Seconds since 1970, in the time of the user.
    Now,
    Value(usize),
    Computed(usize),
    /// A field of the row this is about.
    Item(usize),
    Cell {
        list: usize,
        row: Box<Expression>,
        field: usize,
    },
    Not(Box<Expression>),
    Negative(Box<Expression>),
    Two(Operator, Box<Expression>, Box<Expression>),
    /// Condition, then, otherwise.
    Choose(Box<Expression>, Box<Expression>, Box<Expression>),
    Call(Function, Vec<Expression>),
    /// Goes through a list. Both expressions are about its rows.
    Rows {
        function: Rows,
        list: usize,
        value: Option<Box<Expression>>,
        condition: Option<Box<Expression>>,
    },
    Text(Text),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Plus,
    Minus,
    Times,
    Divide,
    Rest,
    Equal,
    Unequal,
    Less,
    LessOrEqual,
    More,
    MoreOrEqual,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Round,
    Floor,
    Ceil,
    Abs,
    Sqrt,
    Pow,
    Min,
    Max,
    Random,
    Number,
    Text,
    Length,
    Upper,
    Lower,
    Trim,
    Contains,
    Fixed,
    Minutes,
    Time,
    Date,
    Days,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    Count,
    Sum,
    Average,
    Min,
    Max,
}

/// Text with calculations between its pieces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text(pub Vec<Piece>);

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Plain(String),
    Calculated(Expression),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Statement {
    Set(Target, Expression),
    Push {
        list: usize,
        fields: Vec<(usize, Expression)>,
    },
    /// Removes all rows for which this is true.
    Remove {
        list: usize,
        condition: Expression,
    },
    /// Removes the row to which the element belongs.
    RemoveItem {
        list: usize,
    },
    SetAll {
        list: usize,
        fields: Vec<(usize, Expression)>,
    },
    Clear {
        list: usize,
    },
    If {
        condition: Expression,
        then: Vec<Statement>,
        otherwise: Vec<Statement>,
    },
    Return,
}

/// A single value that can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Value(usize),
    /// A field of the row to which the element belongs.
    Item(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// The element is only there while this is true. For a list, it chooses
    /// the rows if it is about `item`.
    pub condition: Option<Expression>,
    pub what: What,
}

impl Description {
    /// Whether nobody could ever see or press anything in it. This is what is
    /// left when a model ends before the first element.
    pub fn is_blank(&self) -> bool {
        are_blank(&self.content)
    }
}

fn are_blank(elements: &[Element]) -> bool {
    elements.iter().all(|element| match &element.what {
        What::Heading(text)
        | What::Text(text)
        | What::Note(text)
        | What::Big(text)
        | What::Badge(text) => text.is_blank(),
        What::Divider => true,
        What::Row(content) | What::Column(content) => are_blank(content),
        What::Card { title, content } | What::Section { title, content } => {
            title.is_blank() && are_blank(content)
        }
        _ => false,
    })
}

impl Text {
    fn is_blank(&self) -> bool {
        let is_blank =
            |piece: &Piece| matches!(piece, Piece::Plain(text) if text.trim().is_empty());
        self.0.iter().all(is_blank)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Heading(Text),
    Text(Text),
    Note(Text),
    Big(Text),
    Badge(Text),
    Alert {
        text: Text,
        look: AlertLook,
    },
    Facts(Vec<(String, Text)>),
    Progress {
        value: Expression,
        max: Expression,
    },
    Divider,
    Input {
        field: Entry,
        lines: u8,
    },
    Number {
        field: Entry,
        range: Range,
    },
    Slider {
        field: Entry,
        range: Range,
    },
    Checkbox(Entry),
    Switch(Entry),
    Choice {
        field: Entry,
        options: Vec<String>,
        look: ChoiceLook,
    },
    Button {
        label: Text,
        look: ButtonLook,
        icon: Option<Icon>,
        press: Vec<Statement>,
    },
    List {
        list: usize,
        /// How many rows stand side by side.
        across: u8,
        content: Vec<Element>,
        empty: Text,
        filter: Option<Expression>,
    },
    Table {
        list: usize,
        columns: Vec<(String, Text)>,
        empty: Text,
        filter: Option<Expression>,
    },
    Chart {
        list: usize,
        label: Text,
        amount: Expression,
        empty: Text,
        filter: Option<Expression>,
    },
    Row(Vec<Element>),
    Column(Vec<Element>),
    Card {
        title: Text,
        content: Vec<Element>,
    },
    Section {
        title: Text,
        content: Vec<Element>,
    },
    Tabs(Vec<(Text, Vec<Element>)>),
    /// A list that the user fills and corrects.
    Entries {
        list: usize,
        empty: Text,
        filter: Option<Expression>,
    },
    /// A number with minus and plus.
    Counter {
        field: Entry,
        range: Range,
    },
    /// Changes its value every second while it runs. What `field` does after
    /// a change happens whenever a phase is over.
    Timer {
        field: Entry,
        /// Names and seconds. It counts up without any, and goes around with
        /// several ones.
        phases: Vec<(String, Expression)>,
        has_laps: bool,
    },
    /// The rows of a list one after the other.
    Slides {
        list: usize,
        front: Text,
        /// Hidden until the user wants to see it.
        back: Option<Text>,
        empty: Text,
        filter: Option<Expression>,
    },
}

/// What all elements have with which the user changes a value.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub target: Target,
    pub label: Text,
    /// Happens after the value changed.
    pub change: Vec<Statement>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Always larger than 0.
    pub step: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertLook {
    #[default]
    Info,
    Good,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonLook {
    #[default]
    Normal,
    Main,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceLook {
    Buttons,
    Radio,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Plus,
    Minus,
    Check,
    Trash,
    Close,
    Up,
    Down,
    Left,
    Right,
    Search,
    Clock,
    Edit,
}
