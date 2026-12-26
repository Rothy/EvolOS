//! A program as a tree. Long chains are lists, so that the tree stays flat.

use alloc::{boxed::Box, rc::Rc, vec::Vec};

/// A calculation.
#[derive(Debug)]
pub struct Node {
    /// Where it is in the source, in bytes.
    pub at: usize,
    pub what: What,
}

#[derive(Debug)]
pub enum What {
    Undefined,
    Null,
    Flag(bool),
    Number(f64),
    Text(Rc<str>),
    Template {
        first: Rc<str>,
        rest: Vec<(Node, Rc<str>)>,
    },
    Name(Rc<str>),
    List(Vec<Item>),
    Object(Vec<Entry>),
    Function(Rc<Function>),
    Unary(Unary, Box<Node>),
    Delete(Box<Node>),
    /// `++` and `--`
    Step {
        place: Box<Node>,
        up: bool,
        /// Whether the result is the value before.
        is_after: bool,
    },
    /// Operators of the same rank, from left to right.
    Chain {
        first: Box<Node>,
        rest: Vec<(Binary, Node)>,
    },
    Logic(Logic, Vec<Node>),
    /// `a ? b : c ? d : e`
    Choice {
        branches: Vec<(Node, Node)>,
        otherwise: Box<Node>,
    },
    Assign {
        place: Box<Pattern>,
        with: With,
        value: Box<Node>,
    },
    /// `first.name[index](arguments)`
    Links {
        first: Box<Node>,
        links: Vec<Link>,
    },
    Comma(Vec<Node>),
}

#[derive(Debug)]
pub enum Item {
    Gap,
    One(Node),
    Spread(Node),
}

#[derive(Debug)]
pub enum Entry {
    One(Key, Node),
    Spread(Node),
}

#[derive(Debug)]
pub enum Key {
    Name(Rc<str>),
    Computed(Node),
}

#[derive(Debug)]
pub struct Link {
    pub at: usize,
    /// Whether `?.` is before it.
    pub is_optional: bool,
    pub what: Step,
}

#[derive(Debug)]
pub enum Step {
    Name(Rc<str>),
    Index(Node),
    Call(Vec<Item>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
    Not,
    Minus,
    Plus,
    Invert,
    TypeOf,
    Void,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binary {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
    Same,
    NotSame,
    Equal,
    NotEqual,
    Less,
    LessOrSame,
    More,
    MoreOrSame,
    In,
    InstanceOf,
    And,
    Or,
    Xor,
    Left,
    Right,
    RightUnsigned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Logic {
    And,
    Or,
    /// `??`
    Else,
}

/// What an assignment does with the value before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum With {
    Nothing,
    Binary(Binary),
    Logic(Logic),
}

/// Where values go.
#[derive(Debug)]
pub enum Pattern {
    Name(usize, Rc<str>),
    /// Only in assignments, such as `a.b`.
    Place(Node),
    List {
        at: usize,
        items: Vec<Option<(Pattern, Option<Node>)>>,
        rest: Option<Box<Pattern>>,
    },
    Object {
        at: usize,
        entries: Vec<(Key, Pattern, Option<Node>)>,
        rest: Option<Box<Pattern>>,
    },
}

#[derive(Debug)]
pub struct Function {
    pub at: usize,
    /// Empty if it has none.
    pub name: Rc<str>,
    /// Whether only the function itself knows its name.
    pub is_own_name: bool,
    pub parameters: Vec<(Pattern, Option<Node>)>,
    pub rest: Option<Pattern>,
    pub body: Body,
}

#[derive(Debug)]
pub enum Body {
    Statements(Vec<Statement>),
    /// `x => value`
    Value(Node),
}

#[derive(Debug)]
pub struct Statement {
    pub at: usize,
    pub end: usize,
    pub what: Do,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declare {
    Let,
    Const,
    Var,
}

#[derive(Debug)]
pub enum Do {
    Nothing,
    Value(Node),
    Declare(Declare, Vec<(Pattern, Option<Node>)>),
    Function(Rc<Function>),
    Return(Option<Node>),
    If {
        branches: Vec<(Node, Statement)>,
        otherwise: Option<Box<Statement>>,
    },
    For {
        first: Option<Box<Statement>>,
        check: Option<Node>,
        step: Option<Node>,
        body: Box<Statement>,
    },
    Each {
        declare: Option<Declare>,
        pattern: Pattern,
        /// `in` instead of `of`
        names: bool,
        what: Node,
        body: Box<Statement>,
    },
    While(Node, Box<Statement>),
    Repeat(Box<Statement>, Node),
    Switch {
        value: Node,
        cases: Vec<(Option<Node>, Vec<Statement>)>,
    },
    Try {
        body: Vec<Statement>,
        catch: Option<(Option<Pattern>, Vec<Statement>)>,
        finally: Option<Rc<[Statement]>>,
    },
    Throw(Node),
    Break(Option<Rc<str>>),
    Continue(Option<Rc<str>>),
    Block(Vec<Statement>),
    Labeled(Rc<str>, Box<Statement>),
}

impl Pattern {
    pub fn at(&self) -> usize {
        match self {
            Pattern::Name(at, _) | Pattern::List { at, .. } | Pattern::Object { at, .. } => *at,
            Pattern::Place(node) => node.at,
        }
    }

    /// All names that it declares.
    pub fn names(&self, found: &mut dyn FnMut(usize, &Rc<str>)) {
        match self {
            Pattern::Name(at, name) => found(*at, name),
            Pattern::Place(_) => {}
            Pattern::List { items, rest, .. } => {
                for (pattern, _) in items.iter().flatten() {
                    pattern.names(found);
                }
                if let Some(rest) = rest {
                    rest.names(found);
                }
            }
            Pattern::Object { entries, rest, .. } => {
                for (_, pattern, _) in entries {
                    pattern.names(found);
                }
                if let Some(rest) = rest {
                    rest.names(found);
                }
            }
        }
    }
}
