//! A view in parts as it is after reading: everything that can run was read.

use alloc::{rc::Rc, string::String, vec::Vec};
use evolos_script::{Expression, Statements, json::Json};

/// Names of repeated entries and of parameters are given to the programs by
/// their place. They are in the order in which they appear around it.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub title: String,
    /// What a model or a person wrote, so it can be anything.
    pub icon: String,
    pub values: Vec<(String, Json)>,
    pub start: Option<Rc<Code<Statements>>>,
    pub every: Vec<Every>,
    pub keys: Vec<(String, Rc<Code<Statements>>)>,
    pub content: Vec<Element>,
    pub is_wide: bool,
}

#[derive(Clone, Debug)]
pub struct Every {
    pub seconds: Calc,
    pub condition: Option<Calc>,
    pub code: Rc<Code<Statements>>,
}

/// Code that was read, and how its author wrote it.
#[derive(Clone, Debug)]
pub struct Code<T> {
    /// In its part.
    pub line: u32,
    pub source: String,
    pub run: T,
}

/// Something that gives a value.
#[derive(Clone, Debug)]
pub enum Calc {
    Number(f64),
    Flag(bool),
    Nothing,
    Text(Text),
    List(Vec<Calc>),
    Object(Vec<(String, Calc)>),
    Run(Rc<Code<Expression>>),
}

#[derive(Clone, Debug, Default)]
pub struct Text(pub Vec<Piece>);

#[derive(Clone, Debug)]
pub enum Piece {
    Plain(String),
    Run(Rc<Code<Expression>>),
}

#[derive(Clone, Debug)]
pub enum Paint {
    /// As [`crate::color()`] gives it.
    Color(u32),
    /// A text with the name of a color.
    Calc(Calc),
}

#[derive(Clone, Debug)]
pub struct Element {
    pub line: u32,
    /// Different for each one in its part.
    pub number: u16,
    pub condition: Option<Calc>,
    pub what: What,
}

#[derive(Clone, Debug)]
pub enum What {
    Heading(Text),
    Text(Text),
    Note(Text),
    Big(Text),
    Badge(Text),
    Alert {
        text: Text,
        look: Text,
    },
    Facts(Vec<(Text, Text)>),
    Progress {
        amount: Calc,
        max: Option<Calc>,
    },
    Divider,
    Button {
        label: Text,
        look: Text,
        code: Rc<Code<Statements>>,
    },
    Input {
        field: Field,
        lines: u8,
    },
    Number {
        field: Field,
        range: Range,
    },
    Slider {
        field: Field,
        range: Range,
    },
    Checkbox(Field),
    Switch(Field),
    Choice {
        field: Field,
        options: Options,
        look: Text,
    },
    Table {
        rows: Calc,
        columns: Vec<Column>,
    },
    Chart {
        rows: Calc,
        label: Text,
        amount: Calc,
    },
    Row(Vec<Element>),
    Column(Vec<Element>),
    Panel(Text, Vec<Element>),
    Section(Text, Vec<Element>),
    Tabs(Vec<(Text, Vec<Element>)>),
    Each {
        each: Each,
        across: Option<Calc>,
        content: Vec<Element>,
    },
    Board(Board),
}

/// What the user changes.
#[derive(Clone, Debug)]
pub struct Field {
    pub place: Rc<Code<Expression>>,
    pub label: Text,
    /// Runs after the change.
    pub code: Option<Rc<Code<Statements>>>,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub title: Text,
    pub cell: Text,
    /// Models also write `"name": "Heading"`. Then this is the name, which
    /// counts if the rows have it.
    pub field: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Range {
    pub min: Option<Calc>,
    pub max: Option<Calc>,
    pub step: Option<Calc>,
}

#[derive(Clone, Debug)]
pub enum Options {
    Texts(Vec<Text>),
    Calc(Calc),
}

/// A repetition. The entry is a name in its content, and the index if it was
/// named.
#[derive(Clone, Debug)]
pub struct Each {
    pub list: Calc,
    pub has_index: bool,
    /// Which entries are seen.
    pub filter: Option<Calc>,
}

#[derive(Clone, Debug)]
pub struct Board {
    pub size: [Calc; 2],
    pub background: Option<Paint>,
    /// An own element between others. It keeps its size.
    pub is_element: bool,
    pub content: Vec<Thing>,
    /// These know `x` and `y`.
    pub down: Option<Rc<Code<Statements>>>,
    pub moved: Option<Rc<Code<Statements>>>,
    pub up: Option<Rc<Code<Statements>>>,
}

/// Something on a board or in an own element.
#[derive(Clone, Debug)]
pub struct Thing {
    pub line: u32,
    /// Different for each one in its part.
    pub number: u16,
    pub condition: Option<Calc>,
    pub shape: Shape,
    pub look: Look,
    pub press: Option<Rc<Code<Statements>>>,
    pub drag: Option<Calc>,
    pub takes_rest: bool,
    /// Knows `dropped`.
    pub drop: Option<Rc<Code<Statements>>>,
    pub key: Option<Calc>,
}

#[derive(Clone, Debug, Default)]
pub struct Look {
    pub fill: Option<Paint>,
    pub stroke: Option<Paint>,
    pub thick: Option<Calc>,
    pub opacity: Option<Calc>,
    pub shadow: Option<Calc>,
}

#[derive(Clone, Debug)]
pub enum Shape {
    Rect {
        place: Numbers,
        round: Option<Calc>,
    },
    Circle(Numbers),
    Ellipse(Numbers),
    Line(Numbers),
    Polygon(Numbers),
    Path {
        data: Text,
        at: Option<Numbers>,
    },
    Text(Writing),
    Element {
        element: usize,
        with: Vec<Calc>,
        at: Option<Numbers>,
    },
    Group {
        content: Vec<Thing>,
        at: Option<Numbers>,
    },
    Each {
        each: Each,
        content: Vec<Thing>,
    },
}

#[derive(Clone, Debug)]
pub struct Writing {
    pub text: Text,
    pub at: Option<Numbers>,
    pub size: Option<Calc>,
    pub align: Text,
    pub is_bold: Option<Calc>,
    /// Longer lines break.
    pub width: Option<Calc>,
    /// What does not fit into so many lines is cut off.
    pub lines: Option<Calc>,
}

#[derive(Clone, Debug)]
pub enum Numbers {
    Each(Vec<Calc>),
    /// Gives the whole list.
    List(Calc),
}

#[derive(Clone, Debug)]
pub struct OwnElement {
    pub name: String,
    pub takes: Vec<String>,
    pub size: [f64; 2],
    pub content: Vec<Thing>,
}
