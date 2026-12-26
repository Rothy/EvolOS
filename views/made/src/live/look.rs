//! What can be seen of a view in parts right now, and what each part of it
//! does.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    rc::Rc,
    string::String,
    vec::Vec,
};
use evolos_script::{Budget, Expression, LOOK_STEPS, Machine, Value};
use evolos_view_parts::{
    Checked, Problem,
    description::{
        Calc, Code, Column, Each, Element, Field, Options, Piece, Range as Between, Text, What,
    },
};

use super::{
    act::{Act, Deed, Kind},
    fault::{at_fault, quoted},
    things::Paths,
};
use crate::{
    AlertLook, Bar, ButtonLook, ChoiceLook, Id, Node, Range, Row, Shown,
    board::work,
    single::{self, read_number, shown},
};

/// Elements, cells and shapes that can be seen at once.
const ROOM: u32 = 8_000;
/// Bytes that count as much as one of them.
const LETTERS: usize = 200;
const LONGEST: usize = 20_000;
/// More would only repeat themselves.
const MOST_PROBLEMS: usize = 8;
const MENU_ABOVE: usize = 4;

/// A number as it was typed, such as `7.` for the number 7.
#[derive(Clone, Debug)]
pub struct Draft {
    pub id: Id,
    pub text: String,
    pub value: Value,
}

/// Looks at the view once.
pub struct Look<'a> {
    pub view: &'a Checked,
    pub machine: &'a mut Machine,
    pub budget: Budget,
    pub chosen: &'a BTreeMap<Id, usize>,
    pub draft: Option<&'a Draft>,
    pub paths: &'a mut Paths,
    pub acts: BTreeMap<Id, Rc<Act>>,
    /// What stopped a program.
    pub problems: Vec<Problem>,
    /// What could only not be shown.
    pub hints: Vec<Problem>,
    /// The part that is read, and where it lies in all repetitions.
    pub part: String,
    pub row: u32,
    pub names: BTreeSet<String>,
    /// What is left of the time for drawing.
    pub work: u64,
    locals: Vec<Value>,
    shared: Option<Rc<[Value]>>,
    room: u32,
    /// Nothing more can be calculated.
    is_over: bool,
}

impl<'a> Look<'a> {
    pub fn new(
        view: &'a Checked,
        machine: &'a mut Machine,
        chosen: &'a BTreeMap<Id, usize>,
        draft: Option<&'a Draft>,
        paths: &'a mut Paths,
    ) -> Self {
        Look {
            view,
            machine,
            budget: Budget::new(LOOK_STEPS),
            chosen,
            draft,
            paths,
            acts: BTreeMap::new(),
            problems: Vec::new(),
            hints: Vec::new(),
            part: "view".into(),
            row: 0,
            names: BTreeSet::new(),
            work: work::MOST,
            locals: Vec::new(),
            shared: None,
            room: ROOM,
            is_over: false,
        }
    }

    pub fn is_over(&self) -> bool {
        self.is_over
    }

    /// Whether there is room for one more.
    pub fn take(&mut self, line: u32, size: usize) -> bool {
        let size = 1 + (size / LETTERS) as u32;
        if self.is_over {
            return false;
        }
        match self.room.checked_sub(size) {
            Some(room) => self.room = room,
            None => {
                self.is_over = true;
                self.wrong(line, "This shows too much at once. Show fewer things.");
            }
        }
        !self.is_over
    }

    pub fn wrong(&mut self, line: u32, text: impl Into<String>) {
        let problem = Problem::new(&*self.part, Some(line), text);
        note(&mut self.problems, problem);
    }

    pub fn hint(&mut self, line: u32, text: impl Into<String>) {
        let problem = Problem::new(&*self.part, Some(line), text);
        note(&mut self.hints, problem);
    }

    pub fn act(&mut self, mut id: Id, deed: Deed) -> Id {
        while self.acts.contains_key(&id) {
            id.row = id.row.wrapping_add(1);
        }
        let locals = &self.locals;
        let locals = self.shared.get_or_insert_with(|| locals.as_slice().into());
        let locals = Rc::clone(locals);
        self.acts.insert(id, Rc::new(Act { locals, deed }));
        id
    }

    /// Nothing if it cannot be calculated.
    fn run(&mut self, code: &Code<Expression>) -> Option<Value> {
        if self.is_over {
            return None;
        }
        let result = self
            .machine
            .value(&code.run, &self.locals, &mut self.budget);
        match result {
            Ok(value) => Some(value),
            Err(fault) => {
                self.is_over = fault.limit;
                let problem = at_fault(&fault, &self.part, code.line, &code.source);
                note(&mut self.problems, problem);
                None
            }
        }
    }

    pub fn calc(&mut self, calc: &Calc) -> Value {
        match calc {
            Calc::Number(number) => Value::Number(*number),
            Calc::Flag(flag) => Value::Flag(*flag),
            Calc::Nothing => Value::Null,
            Calc::Text(text) => Value::new_text(&self.text(text)),
            Calc::List(items) => {
                let items = items.iter().map(|item| self.calc(item));
                Value::new_list(items.collect())
            }
            Calc::Object(entries) => {
                let entries = entries.iter();
                let entries = entries.map(|(name, calc)| (name.clone(), self.calc(calc)));
                Value::new_object(entries.collect())
            }
            Calc::Run(code) => self.run(code).unwrap_or(Value::Undefined),
        }
    }

    pub fn is_true(&mut self, condition: Option<&Calc>) -> bool {
        condition.is_none_or(|condition| self.calc(condition).truthy())
    }

    pub fn text(&mut self, text: &Text) -> String {
        let mut whole = String::new();
        for piece in &text.0 {
            match piece {
                Piece::Plain(text) => whole.push_str(text),
                Piece::Run(code) => match self.run(code) {
                    Some(value) => write(&value, &mut whole),
                    None => whole.push('-'),
                },
            }
            if whole.len() > LONGEST {
                whole.truncate(whole.floor_char_boundary(LONGEST));
                break;
            }
        }
        whole
    }

    /// Repeats something for each entry that is to be seen.
    pub fn each(&mut self, number: u16, line: u32, each: &Each, mut draw: impl FnMut(&mut Self)) {
        let list = self.calc(&each.list);
        let entries = self.entries(&list, &each.list, line);
        let (row, depth) = (self.row, self.locals.len());
        for (index, entry) in entries.into_iter().enumerate() {
            if self.is_over {
                break;
            }
            self.locals.push(entry);
            if each.has_index {
                self.locals.push(Value::Number(index as f64));
            }
            self.shared = None;
            self.row = mixed(mixed(row, number.into()), index as u32 + 1);
            if self.is_true(each.filter.as_ref()) {
                draw(self);
            }
            self.locals.truncate(depth);
            self.shared = None;
        }
        self.row = row;
    }

    /// The inside of an own element knows nothing but its parameters.
    pub fn inside(&mut self, part: String, with: Vec<Value>, draw: impl FnOnce(&mut Self)) {
        let part = core::mem::replace(&mut self.part, part);
        let locals = core::mem::replace(&mut self.locals, with);
        let shared = self.shared.take();
        draw(self);
        (self.part, self.locals, self.shared) = (part, locals, shared);
    }

    pub fn entries(&mut self, list: &Value, calc: &Calc, line: u32) -> Vec<Value> {
        match list {
            Value::List(list) => list.items(),
            Value::Object(object) => {
                let entries = object.entries().into_iter();
                entries.map(|(_, value)| value).collect()
            }
            Value::Number(count) if *count >= 0.0 => {
                let count = count.min(f64::from(ROOM)) as u32;
                (0..count).map(|at| Value::Number(at.into())).collect()
            }
            Value::Text(text) => {
                let letters = text.as_str().chars();
                letters
                    .map(|letter| Value::new_text(letter.encode_utf8(&mut [0; 4])))
                    .collect()
            }
            _ if self.is_over => Vec::new(),
            _ => {
                let more = match list {
                    Value::Function(_) => " Write [...x] to make one of a Set or a Map.",
                    _ => "",
                };
                let text = format!("This gives no list: {}.{more}", source(calc));
                self.hint(line, text);
                Vec::new()
            }
        }
    }

    pub fn number(&mut self, calc: &Calc, line: u32) -> Option<f64> {
        let number = self.calc(calc).number();
        if number.is_finite() {
            return Some(number);
        }
        if !self.is_over {
            self.hint(line, format!("This gives no number: {}.", source(calc)));
        }
        None
    }

    pub fn nodes(&mut self, content: &[Element]) -> Vec<Node> {
        self.collect(content, false)
    }

    fn collect(&mut self, content: &[Element], is_row: bool) -> Vec<Node> {
        let mut nodes = Vec::new();
        for element in content {
            self.add(element, is_row, &mut nodes);
        }
        nodes
    }

    fn add(&mut self, element: &Element, is_row: bool, nodes: &mut Vec<Node>) {
        let line = element.line;
        if !self.take(line, 0) {
            return;
        }
        // The condition of a repetition knows the entry, so it is its filter.
        if !self.is_true(element.condition.as_ref()) {
            return;
        }
        let id = Id {
            element: element.number,
            row: self.row,
            part: 0,
        };
        if let What::Each {
            each,
            across,
            content,
        } = &element.what
        {
            let across = across.as_ref();
            let across = across.and_then(|across| self.number(across, line));
            self.repeat(id, line, each, across, content, is_row, nodes);
        } else if let Some((id, what)) = self.shown(id, element) {
            nodes.push(Node { id, what });
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "all of it belongs to one element"
    )]
    fn repeat(
        &mut self,
        id: Id,
        line: u32,
        each: &Each,
        across: Option<f64>,
        content: &[Element],
        is_row: bool,
        nodes: &mut Vec<Node>,
    ) {
        let mut rows = Vec::new();
        self.each(id.element, line, each, |look| {
            let content = look.collect(content, false);
            if !content.is_empty() {
                rows.push(Row {
                    key: look.row,
                    content,
                });
            }
        });
        let stands_alone = |row: &Row| {
            let what = |node: &Node| {
                matches!(
                    node.what,
                    Shown::Button { .. }
                        | Shown::Badge(_)
                        | Shown::Alert { .. }
                        | Shown::Card { .. }
                        | Shown::Section { .. }
                        | Shown::Board(_)
                )
            };
            row.content.iter().all(what)
        };
        match across {
            None if is_row || rows.iter().all(stands_alone) => {
                nodes.extend(rows.into_iter().flat_map(|row| row.content));
            }
            _ if rows.is_empty() => {}
            _ => {
                let across = across.unwrap_or(1.0).clamp(1.0, 100.0) as u8;
                let empty = String::new();
                let what = Shown::List {
                    across,
                    rows,
                    empty,
                };
                nodes.push(Node { id, what });
            }
        }
    }

    /// Nothing for what would only be an empty place.
    fn shown(&mut self, id: Id, element: &Element) -> Option<(Id, Shown)> {
        let line = element.line;
        let what = match &element.what {
            What::Heading(text) => Shown::Heading(self.written(text, line)?),
            What::Text(text) => Shown::Text(self.written(text, line)?),
            What::Note(text) => Shown::Note(self.written(text, line)?),
            What::Big(text) => Shown::Big(self.written(text, line)?),
            What::Badge(text) => Shown::Badge(self.written(text, line)?),
            What::Alert { text, look } => {
                let text = self.written(text, line)?;
                let look = match &*self.text(look) {
                    "good" => AlertLook::Good,
                    "warning" => AlertLook::Warning,
                    "error" => AlertLook::Error,
                    _ => AlertLook::Info,
                };
                Shown::Alert { text, look }
            }
            What::Facts(facts) => {
                let mut texts = Vec::new();
                for (name, value) in facts {
                    let (name, value) = (self.text(name), self.text(value));
                    if !self.take(line, name.len() + value.len()) {
                        break;
                    }
                    texts.push((name, value));
                }
                Shown::Facts(texts)
            }
            What::Progress { amount, max } => {
                let amount = self.number(amount, line).unwrap_or(0.0);
                let max = max.as_ref().and_then(|max| self.number(max, line));
                let max = match max {
                    Some(max) if max > 0.0 => max,
                    None if amount > 1.0 => 100.0,
                    _ => 1.0,
                };
                Shown::Progress((amount / max).clamp(0.0, 1.0) as f32)
            }
            What::Divider => Shown::Divider,
            What::Button { label, look, code } => {
                let label = self.text(label);
                let look = match &*self.text(look) {
                    "main" => ButtonLook::Main,
                    "danger" => ButtonLook::Danger,
                    _ => ButtonLook::Normal,
                };
                let id = self.act(id, Deed::Run(Rc::clone(code)));
                let icon = None;
                return Some((id, Shown::Button { label, look, icon }));
            }
            What::Input { field, .. }
            | What::Number { field, .. }
            | What::Slider { field, .. }
            | What::Checkbox(field)
            | What::Switch(field)
            | What::Choice { field, .. } => return self.field(id, element, field),
            What::Table { rows, columns } => self.table(rows, columns, line),
            What::Chart {
                rows,
                label,
                amount,
            } => {
                let bars = self.bars(rows, (label, amount), line);
                if bars.is_empty() {
                    return None;
                }
                let empty = String::new();
                Shown::Chart { bars, empty }
            }
            What::Row(content) => Shown::Row(some(self.collect(content, true))?),
            What::Column(content) => Shown::Column(some(self.nodes(content))?),
            What::Panel(title, content) => {
                let title = self.text(title);
                let content = self.nodes(content);
                Shown::Card { title, content }
            }
            What::Section(title, content) => {
                let title = self.text(title);
                let id = self.act(id, Deed::Choose(2));
                let is_open = self.chosen.get(&id).is_none_or(|&chosen| chosen == 0);
                let content = if is_open {
                    self.nodes(content)
                } else {
                    Vec::new()
                };
                let section = Shown::Section {
                    title,
                    is_open,
                    content,
                };
                return Some((id, section));
            }
            What::Tabs(tabs) => {
                let titles: Vec<_> = tabs.iter().map(|(title, _)| self.text(title)).collect();
                let id = self.act(id, Deed::Choose(tabs.len()));
                let chosen = self.chosen.get(&id).copied().unwrap_or(0);
                let chosen = chosen.min(tabs.len().checked_sub(1)?);
                let content = self.nodes(&tabs[chosen].1);
                let tabs = Shown::Tabs {
                    titles,
                    chosen,
                    content,
                };
                return Some((id, tabs));
            }
            What::Board(board) => {
                let shown = Shown::Board(Rc::new(self.board(board, line)));
                let (down, moved, up) = (&board.down, &board.moved, &board.up);
                let deed = Deed::Board {
                    down: down.clone(),
                    moved: moved.clone(),
                    up: up.clone(),
                };
                return Some((self.act(id, deed), shown));
            }
            What::Each { .. } => return None,
        };
        Some((id, what))
    }

    fn written(&mut self, text: &Text, line: u32) -> Option<String> {
        let text = self.text(text);
        let is_there = self.take(line, text.len()) && !text.trim().is_empty();
        is_there.then_some(text)
    }

    fn field(&mut self, id: Id, element: &Element, field: &Field) -> Option<(Id, Shown)> {
        let value = self.run(&field.place).unwrap_or(Value::Undefined);
        let label = self.text(&field.label);
        let line = element.line;
        let (kind, what) = match &element.what {
            What::Input { lines, .. } => {
                let mut text = String::new();
                write(&value, &mut text);
                let lines = *lines;
                (Kind::Text(lines), Shown::Input { label, text, lines })
            }
            What::Number { range, .. } => {
                let range = self.range(range, line);
                let draft = self.draft.filter(|draft| draft.id == id);
                let text = match draft.filter(|draft| draft.value.same(&value)) {
                    Some(draft) => draft.text.clone(),
                    None => {
                        let mut text = String::new();
                        write(&value, &mut text);
                        text
                    }
                };
                let what = Shown::Number { label, text, range };
                (Kind::Number(range), what)
            }
            What::Slider { range, .. } => {
                let has_step = range.step.is_some();
                let mut range = self.range(range, line);
                let min = range.min.unwrap_or(0.0);
                let max = range.max.unwrap_or(100.0).max(min);
                if !has_step && max - min <= 1.0 {
                    range.step = ((max - min) / 100.0).max(1e-9);
                }
                (range.min, range.max) = (Some(min), Some(max));
                let number = value.number();
                let number = if number.is_finite() { number } else { min };
                let number = number.clamp(min, max);
                let what = Shown::Slider {
                    label,
                    text: shown(number),
                    value: number,
                    range,
                };
                (Kind::Slider(range), what)
            }
            What::Choice { options, look, .. } => {
                let options = match options {
                    Options::Texts(texts) => {
                        let texts = texts.iter().map(|text| self.text(text));
                        texts.map(|text| Value::new_text(&text)).collect()
                    }
                    Options::Calc(calc) => {
                        let list = self.calc(calc);
                        self.entries(&list, calc, line)
                    }
                };
                self.choice(label, options, &value, look, line)
            }
            What::Switch(_) => {
                let is_on = value.truthy();
                (Kind::Flag, Shown::Switch { label, is_on })
            }
            _ => {
                let is_on = value.truthy();
                (Kind::Flag, Shown::Checkbox { label, is_on })
            }
        };
        let deed = Deed::Field {
            place: Rc::clone(&field.place),
            code: field.code.clone(),
            kind,
        };
        Some((self.act(id, deed), what))
    }

    fn choice(
        &mut self,
        label: String,
        mut values: Vec<Value>,
        value: &Value,
        look: &Text,
        line: u32,
    ) -> (Kind, Shown) {
        let mut options = Vec::new();
        for value in &values {
            let mut text = String::new();
            write(value, &mut text);
            if !self.take(line, text.len()) {
                break;
            }
            options.push(text);
        }
        values.truncate(options.len());
        let mut now = String::new();
        write(value, &mut now);
        let chosen = values.iter().position(|option| option.equal(value));
        let chosen = chosen.or_else(|| options.iter().position(|option| *option == now));
        let look = match &*self.text(look) {
            "radio" => ChoiceLook::Radio,
            "menu" => ChoiceLook::Menu,
            "buttons" => ChoiceLook::Buttons,
            _ if options.len() > MENU_ABOVE => ChoiceLook::Menu,
            _ => ChoiceLook::Buttons,
        };
        let shown = Shown::Choice {
            label,
            options,
            chosen,
            look,
        };
        (Kind::Choice(values), shown)
    }

    fn range(&mut self, range: &Between, line: u32) -> Range {
        let mut number =
            |calc: &Option<Calc>| calc.as_ref().and_then(|calc| self.number(calc, line));
        let (min, max) = (number(&range.min), number(&range.max));
        let step = number(&range.step).filter(|step| *step > 0.0);
        let is_turned = min.zip(max).is_some_and(|(min, max)| min > max);
        let (min, max) = if is_turned { (max, min) } else { (min, max) };
        Range {
            min,
            max,
            step: step.unwrap_or(1.0),
        }
    }

    fn table(&mut self, rows: &Calc, columns: &[Column], line: u32) -> Shown {
        let list = self.calc(rows);
        let entries = self.entries(&list, rows, line);
        let first = entries.first().cloned().unwrap_or(Value::Undefined);
        // `"name": "Heading"` instead of `"Heading": "{item.name}"`.
        let fields: Vec<Option<&str>> = columns
            .iter()
            .map(|column| {
                let field = column.field.as_deref()?;
                (entries.is_empty() || part(&first, field).is_some()).then_some(field)
            })
            .collect();
        let titles = self.with(first, |look| {
            let titles = columns.iter().zip(&fields);
            let titles = titles.map(|(column, field)| match field {
                Some(_) => look.text(&column.cell),
                None => look.text(&column.title),
            });
            titles.collect()
        });
        let mut rows = Vec::new();
        for entry in entries {
            let cells: Vec<String> = self.with(entry.clone(), |look| {
                let cells = columns.iter().zip(&fields);
                let cells = cells.map(|(column, field)| match field {
                    Some(field) => written(part(&entry, field)),
                    None => look.text(&column.cell),
                });
                cells.collect()
            });
            let size = cells.iter().map(|cell| LETTERS + cell.len()).sum();
            if !self.take(line, size) {
                break;
            }
            rows.push(cells);
        }
        let empty = String::new();
        Shown::Table {
            titles,
            rows,
            empty,
        }
    }

    fn bars(&mut self, rows: &Calc, (label, amount): (&Text, &Calc), line: u32) -> Vec<Bar> {
        let list = self.calc(rows);
        let mut bars = Vec::new();
        for entry in self.entries(&list, rows, line) {
            let bar = self.with(entry, |look| {
                let amount = look.calc(amount).number();
                Bar {
                    label: look.text(label),
                    amount: read_number(&shown(amount)).unwrap_or(f64::NAN),
                }
            });
            if !self.take(line, LETTERS + bar.label.len()) {
                break;
            }
            bars.push(bar);
        }
        bars
    }

    fn with<T>(&mut self, entry: Value, look: impl FnOnce(&mut Self) -> T) -> T {
        self.locals.push(entry);
        let result = look(self);
        self.locals.pop();
        result
    }
}

fn some(nodes: Vec<Node>) -> Option<Vec<Node>> {
    (!nodes.is_empty()).then_some(nodes)
}

/// The way a person would write it.
fn write(value: &Value, into: &mut String) {
    match value {
        Value::Undefined | Value::Null => {}
        Value::Number(number) => into.push_str(&single::shown(*number)),
        Value::Text(text) => into.push_str(text.as_str()),
        other => into.push_str(&other.text()),
    }
}

/// What an entry of a list has under a name or an index.
fn part(entry: &Value, name: &str) -> Option<Value> {
    match entry {
        Value::Object(object) => object.get(name),
        Value::List(list) => list.get(name.parse().ok()?),
        _ => None,
    }
}

fn written(value: Option<Value>) -> String {
    let mut text = String::new();
    write(&value.unwrap_or(Value::Undefined), &mut text);
    text.truncate(text.floor_char_boundary(LONGEST));
    text
}

/// Another number for each way through the repetitions.
pub fn mixed(hash: u32, next: u32) -> u32 {
    let hash = (hash.rotate_left(5) ^ next).wrapping_mul(0x9E37_79B1);
    hash ^ (hash >> 15)
}

pub fn note(problems: &mut Vec<Problem>, problem: Problem) {
    if problems.len() < MOST_PROBLEMS && !problems.contains(&problem) {
        problems.push(problem);
    }
}

/// How a problem names a calculation.
pub fn source(calc: &Calc) -> String {
    let code = match calc {
        Calc::Run(code) => Some(code),
        Calc::Text(text) => text.0.iter().find_map(|piece| match piece {
            Piece::Run(code) => Some(code),
            Piece::Plain(_) => None,
        }),
        _ => None,
    };
    code.map_or_else(|| "the value".into(), |code| quoted(&code.source))
}
