//! What can be seen of a view right now.

use alloc::{rc::Rc, string::String, vec::Vec};
use evolos_views::description::{
    AlertLook, ButtonLook, ChoiceLook, Element, Expression, Icon, Range, Single, Target, Text, What,
};

use crate::{
    Id, Made,
    board::Board,
    calculate::{Evaluator, Steps},
    single::{is_equal, is_true, number, shown},
    state,
};

/// One element with its current content.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: Id,
    pub what: Shown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Heading(String),
    Text(String),
    Note(String),
    /// Large text in letters of the same width.
    Big(String),
    Badge(String),
    Alert {
        text: String,
        look: AlertLook,
    },
    /// Titles and texts.
    Facts(Vec<(String, String)>),
    /// From 0 to 1.
    Progress(f32),
    Divider,
    Input {
        label: String,
        text: String,
        lines: u8,
    },
    /// A field with minus and plus.
    Number {
        label: String,
        text: String,
        range: Range,
    },
    /// Minus and plus around a number.
    Counter {
        label: String,
        text: String,
        value: f64,
        range: Range,
    },
    Slider {
        label: String,
        text: String,
        value: f64,
        /// Always with both ends.
        range: Range,
    },
    Checkbox {
        label: String,
        is_on: bool,
    },
    Switch {
        label: String,
        is_on: bool,
    },
    Choice {
        label: String,
        options: Vec<String>,
        chosen: Option<usize>,
        look: ChoiceLook,
    },
    Button {
        label: String,
        look: ButtonLook,
        icon: Option<Icon>,
    },
    List {
        /// How many rows stand side by side.
        across: u8,
        rows: Vec<Row>,
        /// What to show without rows. Can be empty.
        empty: String,
    },
    Table {
        titles: Vec<String>,
        rows: Vec<Vec<String>>,
        empty: String,
    },
    Chart {
        bars: Vec<Bar>,
        empty: String,
    },
    Row(Vec<Node>),
    Column(Vec<Node>),
    Card {
        title: String,
        content: Vec<Node>,
    },
    /// Without content while it is closed.
    Section {
        title: String,
        is_open: bool,
        content: Vec<Node>,
    },
    /// Only with the content of the chosen tab.
    Tabs {
        titles: Vec<String>,
        chosen: usize,
        content: Vec<Node>,
    },
    /// Shapes at free places.
    Board(Rc<Board>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Stays the same as long as the row exists.
    pub key: u32,
    pub content: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub label: String,
    /// All rows with this label together, rounded like in a text. Without a value, it is not a number.
    pub amount: f64,
}

/// Goes through the elements from top to bottom, with those inside of others.
pub fn walk<'a>(nodes: &'a [Node], look: &mut impl FnMut(&'a Node)) {
    for node in nodes {
        look(node);
        match &node.what {
            Shown::Row(content)
            | Shown::Column(content)
            | Shown::Card { content, .. }
            | Shown::Section { content, .. }
            | Shown::Tabs { content, .. } => walk(content, look),
            Shown::List { rows, .. } => rows.iter().for_each(|row| walk(&row.content, look)),
            _ => {}
        }
    }
}

/// Whether there is a board that wants more space, not only an own element.
pub fn has_board(node: &Node) -> bool {
    let mut has_board = false;
    walk(core::slice::from_ref(node), &mut |node| {
        has_board |= matches!(&node.what, Shown::Board(board) if !board.is_element);
    });
    has_board
}

pub fn button(id: Id, label: &str, look: ButtonLook, icon: Option<Icon>) -> Node {
    let what = Shown::Button {
        label: label.into(),
        look,
        icon,
    };
    Node { id, what }
}

/// Counts elements in the order of the description.
pub fn count(content: &[Element]) -> u16 {
    let below = |element: &Element| match &element.what {
        What::List { content, .. }
        | What::Row(content)
        | What::Column(content)
        | What::Card { content, .. }
        | What::Section { content, .. } => count(content),
        What::Tabs(tabs) => tabs.iter().map(|(_, content)| count(content)).sum(),
        _ => 0,
    };
    content.iter().map(|element| 1 + below(element)).sum()
}

/// Writes elements down, from a view with its current values.
#[derive(Clone, Copy)]
pub struct Writer<'a> {
    pub made: &'a Made,
    pub evaluator: Evaluator<'a>,
    /// What is seen may only need so much memory, together with all pictures.
    pub room: &'a Steps,
    /// The key of the row, 0 outside of lists.
    pub key: u32,
}

impl Writer<'_> {
    /// `first` is the number of the first element.
    pub fn nodes(&self, content: &[Element], first: u16) -> Vec<Node> {
        let mut nodes = Vec::new();
        let mut element = first;
        for one in content {
            let id = Id {
                element,
                row: self.key,
                part: 0,
            };
            element += count(core::slice::from_ref(one));
            if !self.evaluator.steps.take(0) {
                break;
            }
            let condition = one.condition.as_ref();
            if condition.is_none_or(|condition| self.evaluator.is_true(condition)) {
                if !self.take_room(128) {
                    break;
                }
                let what = self.shown(&one.what, id);
                nodes.push(Node { id, what });
            }
        }
        nodes
    }

    /// Returns whether enough is left.
    pub fn take_room(&self, bytes: usize) -> bool {
        self.room.take(bytes)
    }

    pub fn text(&self, text: &Text) -> String {
        let text = self.evaluator.text(text);
        self.take_room(text.len());
        text
    }

    fn typed(&self, id: Id, target: Target) -> String {
        let text = self.made.typed(id, self.evaluator.target(target));
        self.take_room(text.len());
        text
    }

    /// Names from the description, as many as there is room for.
    fn names<'b>(&self, names: impl Iterator<Item = &'b String>) -> Vec<String> {
        let names = names.take_while(|name| self.take_room(128 + name.len()));
        names.cloned().collect()
    }

    fn pairs(&self, pairs: &[(String, Text)]) -> Vec<(String, String)> {
        let pairs = pairs.iter();
        pairs
            .take_while(|(title, _)| self.take_room(128 + title.len()))
            .map(|(title, text)| (title.clone(), self.text(text)))
            .collect()
    }

    /// The rows of a list that are to be seen.
    pub fn rows(&self, list: usize, filter: Option<&Expression>) -> impl Iterator<Item = Self> {
        let rows = self.evaluator.state.rows(list).iter();
        rows.take_while(|_| self.evaluator.steps.take(0))
            .map(move |row: &state::Row| Writer {
                evaluator: self.evaluator.in_row(list, &row.fields),
                key: row.key,
                ..*self
            })
            .filter(move |row| filter.is_none_or(|filter| row.evaluator.is_true(filter)))
            .take_while(|_| self.take_room(128))
    }

    pub fn empty(&self, is_empty: bool, text: &Text) -> String {
        if is_empty {
            self.text(text)
        } else {
            String::new()
        }
    }

    fn shown(&self, what: &What, id: Id) -> Shown {
        let first = id.element + 1;
        match what {
            What::Heading(text) => Shown::Heading(self.text(text)),
            What::Text(text) => Shown::Text(self.text(text)),
            What::Note(text) => Shown::Note(self.text(text)),
            What::Big(text) => Shown::Big(self.text(text)),
            What::Badge(text) => Shown::Badge(self.text(text)),
            What::Alert { text, look } => Shown::Alert {
                text: self.text(text),
                look: *look,
            },
            What::Facts(facts) => Shown::Facts(self.pairs(facts)),
            What::Progress { value, max } => {
                let part = self.evaluator.number(value) / self.evaluator.number(max);
                Shown::Progress(if part.is_nan() {
                    0.0
                } else {
                    part.clamp(0.0, 1.0) as f32
                })
            }
            What::Divider => Shown::Divider,
            What::Input { field, lines } => Shown::Input {
                label: self.text(&field.label),
                text: self.typed(id, field.target),
                lines: *lines,
            },
            What::Number { field, range } => Shown::Number {
                label: self.text(&field.label),
                text: self.typed(id, field.target),
                range: *range,
            },
            What::Counter { field, range } => {
                let value = number(&self.evaluator.target(field.target));
                Shown::Counter {
                    label: self.text(&field.label),
                    text: shown(value),
                    value,
                    range: *range,
                }
            }
            What::Entries {
                list,
                empty,
                filter,
            } => self.entries(*list, empty, filter.as_ref(), id),
            What::Timer {
                field,
                phases,
                has_laps,
            } => self.timer(field, phases, *has_laps, id),
            What::Slides {
                list,
                front,
                back,
                empty,
                filter,
            } => {
                let sides = (front, back.as_ref());
                self.slides((*list, filter.as_ref()), sides, empty, id)
            }
            What::Slider { field, range } => {
                let value = number(&self.evaluator.target(field.target));
                let (min, max) = (range.min.unwrap_or(0.0), range.max.unwrap_or(100.0));
                Shown::Slider {
                    label: self.text(&field.label),
                    text: shown(value),
                    value: if value.is_nan() {
                        min
                    } else {
                        value.max(min).min(max)
                    },
                    range: Range {
                        min: Some(min),
                        max: Some(max),
                        ..*range
                    },
                }
            }
            What::Checkbox(field) => Shown::Checkbox {
                label: self.text(&field.label),
                is_on: is_true(&self.evaluator.target(field.target)),
            },
            What::Switch(field) => Shown::Switch {
                label: self.text(&field.label),
                is_on: is_true(&self.evaluator.target(field.target)),
            },
            What::Choice {
                field,
                options,
                look,
            } => {
                let value = self.evaluator.target(field.target);
                let is_chosen = |option: &String| is_equal(&Single::Text(option.clone()), &value);
                Shown::Choice {
                    label: self.text(&field.label),
                    options: self.names(options.iter()),
                    chosen: options.iter().position(is_chosen),
                    look: *look,
                }
            }
            What::Button {
                label, look, icon, ..
            } => Shown::Button {
                label: self.text(label),
                look: *look,
                icon: *icon,
            },
            What::List {
                list,
                across,
                content,
                empty,
                filter,
            } => {
                let rows: Vec<Row> = self
                    .rows(*list, filter.as_ref())
                    .map(|row| Row {
                        key: row.key,
                        content: row.nodes(content, first),
                    })
                    .collect();
                Shown::List {
                    across: *across,
                    empty: self.empty(rows.is_empty(), empty),
                    rows,
                }
            }
            What::Table {
                list,
                columns,
                empty,
                filter,
            } => {
                let rows: Vec<Vec<String>> = self
                    .rows(*list, filter.as_ref())
                    .map(|row| {
                        let columns = columns.iter().take_while(|_| self.take_room(32));
                        columns.map(|(_, text)| row.text(text)).collect()
                    })
                    .collect();
                Shown::Table {
                    titles: self.names(columns.iter().map(|(title, _)| title)),
                    empty: self.empty(rows.is_empty(), empty),
                    rows,
                }
            }
            What::Chart {
                list,
                label,
                amount,
                empty,
                filter,
            } => {
                let mut bars: Vec<Bar> = Vec::new();
                for row in self.rows(*list, filter.as_ref()) {
                    let (label, amount) = (row.text(label), row.evaluator.number(amount));
                    match bars.iter_mut().find(|bar| bar.label == label) {
                        Some(bar) => bar.amount += amount,
                        None => bars.push(Bar { label, amount }),
                    }
                }
                for bar in &mut bars {
                    bar.amount = shown(bar.amount).parse().unwrap_or(f64::NAN);
                }
                Shown::Chart {
                    empty: self.empty(bars.is_empty(), empty),
                    bars,
                }
            }
            What::Row(content) => Shown::Row(self.nodes(content, first)),
            What::Column(content) => Shown::Column(self.nodes(content, first)),
            What::Card { title, content } => Shown::Card {
                title: self.text(title),
                content: self.nodes(content, first),
            },
            What::Section { title, content } => {
                let is_open = self.made.chosen(id) == 0;
                Shown::Section {
                    title: self.text(title),
                    is_open,
                    content: if is_open {
                        self.nodes(content, first)
                    } else {
                        Vec::new()
                    },
                }
            }
            What::Tabs(tabs) => {
                let chosen = self.made.chosen(id);
                let before = tabs.iter().take(chosen);
                let first = first + before.map(|(_, content)| count(content)).sum::<u16>();
                Shown::Tabs {
                    titles: tabs.iter().map(|(title, _)| self.text(title)).collect(),
                    chosen,
                    content: tabs
                        .get(chosen)
                        .map(|(_, content)| self.nodes(content, first))
                        .unwrap_or_default(),
                }
            }
        }
    }
}
