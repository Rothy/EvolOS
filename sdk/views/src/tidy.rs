//! Takes out of a complete view what does nothing or works against itself.

use alloc::{format, string::String, vec::Vec};

use crate::{
    check::{self, check},
    code::{is_about_item, is_alike, walk},
    description::{
        Description, Element, Entry, Expression, Function, Operator, Piece, Single, Start,
        Statement, Target, Text, What,
    },
    json::Json,
};

/// The same view without its mistakes, or `None` if there is nothing to do.
pub fn tidy(text: &str) -> Option<String> {
    let mut json = check::read(text).ok()?;
    let mut view = check::view(&json).ok()?;
    let mut is_changed = false;
    loop {
        let mut next = json.clone();
        Changes::of(&view).make(&mut next);
        if next == json {
            break;
        }
        match check::view(&next) {
            Ok(better) if !better.is_blank() => (json, view) = (next, better),
            _ => break,
        }
        is_changed = true;
    }
    if !is_changed {
        return None;
    }
    forget_blocks(&mut json);
    let text = serde_json::to_string(&json).ok()?;
    check(&text).is_ok().then_some(text)
}

/// What a calculation reads.
#[derive(Clone, Copy, PartialEq)]
enum Name {
    Value(usize),
    Computed(usize),
    Item(usize),
    Now,
}

/// Elements are counted from the top, before the ones inside of them.
#[derive(Default)]
struct Changes {
    drop: Vec<usize>,
    always_show: Vec<usize>,
    /// The new names of the values of timers.
    rename: Vec<(usize, String)>,
    /// Names of values and results.
    forget: Vec<String>,
    stop_counting: bool,
}

/// What can happen where, of one element or of every second.
struct Action<'a> {
    element: Option<usize>,
    statement: &'a Statement,
}

struct Reader<'a> {
    view: &'a Description,
    elements: Vec<&'a Element>,
    /// The element that shows it, if it is not a computed value.
    shown: Vec<(Option<usize>, &'a Expression)>,
    actions: Vec<Action<'a>>,
}

impl<'a> Reader<'a> {
    fn new(view: &'a Description) -> Self {
        let mut elements = Vec::new();
        collect(&view.content, &mut elements);
        let computed = view.computed.iter().map(|one| (None, &one.expression));
        let mut shown: Vec<_> = computed.collect();
        let mut actions = Vec::new();
        let mut act = |element, statements: &'a [Statement]| {
            each(statements, &mut |statement| {
                actions.push(Action { element, statement });
            });
        };
        act(None, &view.every_second);
        for (at, element) in elements.iter().enumerate() {
            let expressions = expressions(element).into_iter();
            shown.extend(expressions.map(|one| (Some(at), one)));
            act(Some(at), statements(&element.what));
        }
        Reader {
            view,
            elements,
            shown,
            actions,
        }
    }

    /// Whether something else than this element shows or calculates with it.
    fn is_read(&self, name: Name, except: Option<usize>) -> bool {
        let is_other = |element: Option<usize>| element.is_none() || element != except;
        let mut shown = self.shown.iter().filter(|(element, _)| is_other(*element));
        let mut actions = self.actions.iter().filter(|one| is_other(one.element));
        shown.any(|(_, expression)| reads(expression).contains(&name))
            || self.shows_list(name, except)
            || actions.any(|one| {
                // `x = x + 1` alone is no reason to know x.
                let is_own = matches!(one.statement, Statement::Set(Target::Value(at), _) if Name::Value(*at) == name);
                let read = calculations(one.statement);
                !is_own && read.into_iter().any(|one| reads(one).contains(&name))
            })
    }

    fn shows_list(&self, name: Name, except: Option<usize>) -> bool {
        let mut elements = self.elements.iter().enumerate();
        elements.any(|(at, element)| {
            Some(at) != except
                && matches!(
                    element.what,
                    What::List { list, .. }
                        | What::Table { list, .. }
                        | What::Chart { list, .. }
                        | What::Slides { list, .. } if Name::Value(list) == name
                )
        })
    }

    fn is_edited(&self, name: Name) -> bool {
        let mut elements = self.elements.iter();
        elements.any(|element| edited(&element.what) == Some(name))
    }

    fn is_set(&self, name: Name) -> bool {
        let mut actions = self.actions.iter();
        actions.any(|one| changed(one.statement) == Some(name))
    }

    /// A field whose value nothing uses, next to others that are used.
    /// Alone, it may be all that somebody wants to write down.
    fn useless_fields(&self) -> Vec<usize> {
        let edits = |at: usize| edited(&self.elements[at].what);
        let is_useless = |at: usize| {
            let field = match &self.elements[at].what {
                What::Input { field, lines: 1 }
                | What::Number { field, .. }
                | What::Slider { field, .. }
                | What::Counter { field, .. }
                | What::Choice { field, .. } => field,
                _ => return false,
            };
            matches!(field.target, Target::Value(_))
                && field.change.is_empty()
                && edits(at).is_some_and(|name| !self.is_read(name, Some(at)) && !self.is_set(name))
        };
        let all = 0..self.elements.len();
        let has_other =
            |at| edits(at).is_some_and(|name| self.is_read(name, Some(at)) && !is_useless(at));
        if !all.clone().any(has_other) {
            return Vec::new();
        }
        all.filter(|at| is_useless(*at)).collect()
    }

    fn is_useless_button(&self, at: usize) -> bool {
        if !matches!(self.elements[at].what, What::Button { .. }) {
            return false;
        }
        let mut own = self.actions.iter().filter(|one| one.element == Some(at));
        own.all(|one| match changed(one.statement) {
            None => matches!(one.statement, Statement::If { .. } | Statement::Return),
            Some(name) => {
                !self.is_read(name, None) && !self.is_edited(name) || self.repeats(one.statement)
            }
        })
    }

    /// Whether a field is converted by hand although a calculation does the
    /// same on its way: `x = x / 100` next to `y * (x / 100)`.
    fn repeats(&self, statement: &Statement) -> bool {
        let Statement::Set(Target::Value(at), step) = statement else {
            return false;
        };
        let is_step = match step {
            Expression::Two(Operator::Times | Operator::Divide, left, right) => {
                **left == Expression::Value(*at) && matches!(**right, Expression::Single(_))
            }
            _ => false,
        };
        is_step
            && self.is_edited(Name::Value(*at))
            && self.shown.iter().any(|(_, whole)| {
                let mut is_inside = false;
                walk(whole, &mut |one| is_inside |= one == step);
                is_inside && *whole != step
            })
    }

    /// Whether somebody who uses the element could make it disappear.
    fn hides_itself(&self, element: &Element) -> bool {
        let is_kept = !matches!(
            element.what,
            What::Input { .. }
                | What::Number { .. }
                | What::Slider { .. }
                | What::Counter { .. }
                | What::Timer { .. }
                | What::Entries { .. }
        );
        if is_kept {
            return false;
        }
        if let What::Entries { list, filter, .. } = &element.what
            && let Some(filter) = filter
        {
            return self.asks_for_name(filter, *list);
        }
        let (Some(condition), Some(own)) = (&element.condition, edited(&element.what)) else {
            return false;
        };
        let mut corrects_itself = false;
        each(statements(&element.what), &mut |one| {
            corrects_itself |= matches!(one, Statement::Set(target, _) if name_of(*target) == own);
        });
        if corrects_itself {
            return false;
        }
        // Items inside of a sum are part of their list.
        let is_own_item = matches!(own, Name::Item(_));
        if is_about_item(condition) != is_own_item {
            return false;
        }
        let mut names = reads(condition);
        let mut at = 0;
        while let Some(name) = names.get(at).copied() {
            if let Name::Computed(computed) = name {
                for name in reads(&self.view.computed[computed].expression) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            at += 1;
        }
        names.contains(&own)
            && names.iter().all(|name| match name {
                Name::Computed(_) => true,
                Name::Item(_) if !is_own_item => true,
                name => *name == own,
            })
    }

    /// Whether a condition only asks if a row has its first text, which every
    /// new row still lacks.
    fn asks_for_name(&self, condition: &Expression, list: usize) -> bool {
        use Expression::*;
        let Start::List(rows) = &self.view.values[list].start else {
            return false;
        };
        let is_text = |field: usize| matches!(rows.fields[field].blank, self::Single::Text(_));
        let first = (0..rows.fields.len()).find(|field| is_text(*field));
        match condition {
            Item(field) => Some(*field) == first,
            Not(one) => self.asks_for_name(one, list),
            Call(Function::Length | Function::Trim, all) => {
                all.iter().all(|one| self.asks_for_name(one, list))
            }
            Two(Operator::And | Operator::Or, left, right) => {
                self.asks_for_name(left, list) && self.asks_for_name(right, list)
            }
            Two(_, left, right) => {
                let is_blank = match &**right {
                    Single(self::Single::Text(text)) => text.is_empty(),
                    Single(self::Single::Number(number)) => *number == 0.0,
                    _ => false,
                };
                is_blank && self.asks_for_name(left, list)
            }
            _ => false,
        }
    }

    /// New names for the values of timers that would count the same one.
    fn other_timers(&self) -> Vec<(usize, String)> {
        let mut timed = Vec::new();
        let mut names: Vec<String> = (self.view.values.iter().map(|one| &one.name))
            .chain(self.view.computed.iter().map(|one| &one.name))
            .cloned()
            .collect();
        let mut renamed = Vec::new();
        for (at, element) in self.elements.iter().enumerate() {
            let What::Timer { field, .. } = &element.what else {
                continue;
            };
            let Target::Value(value) = field.target else {
                continue;
            };
            if !timed.contains(&value) {
                timed.push(value);
                continue;
            }
            let numbers = 2..=names.len() + 2;
            let mut new = numbers.map(|number| format!("{}{number}", self.view.values[value].name));
            let is_free = |new: &String| !names.iter().any(|name| is_alike(name, new));
            if let Some(new) = new.find(is_free) {
                names.push(new.clone());
                renamed.push((at, new));
            }
        }
        renamed
    }

    /// Whether all that happens every second is what a timer already does.
    fn counts_twice(&self) -> bool {
        let is_timed = |value: usize| {
            self.elements.iter().any(|element| {
                matches!(&element.what, What::Timer { field, .. } if field.target == Target::Value(value))
            })
        };
        let mut counts = false;
        let every_second = self.actions.iter().filter(|one| one.element.is_none());
        for Action { statement, .. } in every_second {
            match statement {
                Statement::If { .. } | Statement::Return => {}
                Statement::Set(
                    Target::Value(at),
                    Expression::Two(Operator::Plus | Operator::Minus, left, right),
                ) if is_timed(*at)
                    && **left == Expression::Value(*at)
                    && matches!(**right, Expression::Single(_)) =>
                {
                    counts = true;
                }
                _ => return false,
            }
        }
        counts
    }
}

impl Changes {
    fn of(view: &Description) -> Self {
        let reader = Reader::new(view);
        let rename = reader.other_timers();
        let all = 0..reader.elements.len();
        let mut drop = reader.useless_fields();
        drop.extend(all.clone().filter(|at| reader.is_useless_button(*at)));
        let is_renamed = |at: usize| rename.iter().any(|(other, _)| *other == at);
        let always_show = all
            .filter(|at| !is_renamed(*at) && reader.hides_itself(reader.elements[*at]))
            .collect();
        let is_known =
            |name| reader.is_read(name, None) || reader.is_edited(name) || reader.is_set(name);
        let values = view.values.iter().enumerate();
        let values = values.filter(|(at, _)| !is_known(Name::Value(*at)));
        let computed = view.computed.iter().enumerate();
        let computed = computed.filter(|(at, _)| !is_known(Name::Computed(*at)));
        Changes {
            drop,
            always_show,
            forget: (values.map(|(_, one)| one.name.clone()))
                .chain(computed.map(|(_, one)| one.name.clone()))
                .collect(),
            stop_counting: reader.counts_twice(),
            rename,
        }
    }

    fn make(&self, json: &mut Json) {
        let Json::Object(parts) = json else {
            return;
        };
        for (name, part) in parts.iter_mut() {
            match (name.as_str(), part) {
                ("content", Json::Array(content)) => self.make_in(content, &mut 0),
                ("values" | "computed", Json::Object(entries)) => {
                    entries.retain(|(name, _)| !self.forget.contains(name));
                }
                _ => {}
            }
        }
        if self.stop_counting {
            parts.retain(|(name, _)| name != "every second");
        }
    }

    /// Groups in which nothing is left go too.
    fn make_in(&self, content: &mut Vec<Json>, at: &mut usize) {
        content.retain_mut(|element| {
            let own = *at;
            *at += 1;
            let Json::Object(entries) = element else {
                return true;
            };
            let new = self.rename.iter().find(|(at, _)| *at == own);
            let mut is_left = !self.drop.contains(&own);
            for (key, value) in entries.iter_mut() {
                match (key.as_str(), value) {
                    ("tabs", Json::Array(tabs)) => {
                        tabs.retain_mut(|tab| self.make_in_group(tab, at));
                        is_left &= !tabs.is_empty();
                    }
                    ("content" | "row" | "column" | "card" | "section", Json::Array(inside)) => {
                        let was_empty = inside.is_empty();
                        self.make_in(inside, at);
                        is_left &= was_empty || !inside.is_empty();
                    }
                    ("timer", Json::Text(name)) => {
                        if let Some((_, new)) = new {
                            name.clone_from(new);
                        }
                    }
                    _ => {}
                }
            }
            if self.always_show.contains(&own) {
                entries.retain(|(key, _)| key != "if");
            }
            is_left
        });
    }

    fn make_in_group(&self, tab: &mut Json, at: &mut usize) -> bool {
        let Json::Object(entries) = tab else {
            return true;
        };
        let mut entries = entries.iter_mut();
        let Some((_, Json::Array(content))) = entries.find(|(key, _)| key == "content") else {
            return true;
        };
        let was_empty = content.is_empty();
        self.make_in(content, at);
        was_empty || !content.is_empty()
    }
}

/// Chosen elements that are no longer there would come back with a change.
fn forget_blocks(json: &mut Json) {
    let Json::Object(parts) = json else {
        return;
    };
    let content = parts.iter().find(|(name, _)| name == "content");
    let content = content.and_then(|(_, content)| serde_json::to_string(content).ok());
    let blocks = parts.iter_mut().find(|(name, _)| name == "blocks");
    if let (Some(content), Some((_, Json::Array(blocks)))) = (content, blocks) {
        blocks.retain(|block| match block {
            Json::Text(block) => content.contains(&format!("\"{block}\":")),
            _ => false,
        });
    }
}

fn collect<'a>(content: &'a [Element], all: &mut Vec<&'a Element>) {
    for element in content {
        all.push(element);
        match &element.what {
            What::Row(content)
            | What::Column(content)
            | What::Card { content, .. }
            | What::Section { content, .. }
            | What::List { content, .. } => collect(content, all),
            What::Tabs(tabs) => tabs.iter().for_each(|(_, content)| collect(content, all)),
            _ => {}
        }
    }
}

fn each<'a>(statements: &'a [Statement], see: &mut dyn FnMut(&'a Statement)) {
    for statement in statements {
        see(statement);
        if let Statement::If {
            then, otherwise, ..
        } = statement
        {
            each(then, see);
            each(otherwise, see);
        }
    }
}

fn reads(expression: &Expression) -> Vec<Name> {
    let mut names = Vec::new();
    walk(expression, &mut |one| {
        names.extend(match one {
            Expression::Value(at) => Some(Name::Value(*at)),
            Expression::Cell { list, .. } | Expression::Rows { list, .. } => {
                Some(Name::Value(*list))
            }
            Expression::Computed(at) => Some(Name::Computed(*at)),
            Expression::Item(field) => Some(Name::Item(*field)),
            Expression::Now => Some(Name::Now),
            _ => None,
        });
    });
    names
}

/// The value or list that the user changes with this element.
fn edited(what: &What) -> Option<Name> {
    if let What::Entries { list, .. } = what {
        return Some(Name::Value(*list));
    }
    entry(what).map(|field| name_of(field.target))
}

fn name_of(target: Target) -> Name {
    match target {
        Target::Value(at) => Name::Value(at),
        Target::Item(field) => Name::Item(field),
    }
}

fn entry(what: &What) -> Option<&Entry> {
    match what {
        What::Input { field, .. }
        | What::Number { field, .. }
        | What::Slider { field, .. }
        | What::Checkbox(field)
        | What::Switch(field)
        | What::Choice { field, .. }
        | What::Counter { field, .. }
        | What::Timer { field, .. } => Some(field),
        _ => None,
    }
}

fn statements(what: &What) -> &[Statement] {
    match what {
        What::Button { press, .. } => press,
        _ => entry(what).map_or(&[], |field| &field.change),
    }
}

/// What a statement changes, if that is a value or a list of the view.
fn changed(statement: &Statement) -> Option<Name> {
    match statement {
        Statement::Set(Target::Value(at), _) => Some(Name::Value(*at)),
        Statement::Push { list, .. }
        | Statement::Remove { list, .. }
        | Statement::RemoveItem { list }
        | Statement::SetAll { list, .. }
        | Statement::Clear { list } => Some(Name::Value(*list)),
        Statement::Set(Target::Item(_), _) | Statement::If { .. } | Statement::Return => None,
    }
}

/// What a statement calculates, without the statements inside.
fn calculations(statement: &Statement) -> Vec<&Expression> {
    match statement {
        Statement::Set(_, one)
        | Statement::Remove { condition: one, .. }
        | Statement::If { condition: one, .. } => Vec::from([one]),
        Statement::Push { fields, .. } | Statement::SetAll { fields, .. } => {
            fields.iter().map(|(_, one)| one).collect()
        }
        Statement::RemoveItem { .. } | Statement::Clear { .. } | Statement::Return => Vec::new(),
    }
}

/// Everything that an element shows, without the elements inside.
fn expressions(element: &Element) -> Vec<&Expression> {
    fn add<'a>(text: &'a Text, all: &mut Vec<&'a Expression>) {
        all.extend(text.0.iter().filter_map(|piece| match piece {
            Piece::Calculated(expression) => Some(expression),
            Piece::Plain(_) => None,
        }));
    }
    let mut all: Vec<&Expression> = element.condition.iter().collect();
    match &element.what {
        What::Heading(text)
        | What::Text(text)
        | What::Note(text)
        | What::Big(text)
        | What::Badge(text)
        | What::Alert { text, .. }
        | What::Button { label: text, .. }
        | What::Card { title: text, .. }
        | What::Section { title: text, .. } => add(text, &mut all),
        What::Facts(pairs) => pairs.iter().for_each(|(_, text)| add(text, &mut all)),
        What::Progress { value, max } => all.extend([value, max]),
        What::Tabs(tabs) => tabs.iter().for_each(|(title, _)| add(title, &mut all)),
        What::List { empty, filter, .. } | What::Entries { empty, filter, .. } => {
            add(empty, &mut all);
            all.extend(filter);
        }
        What::Table {
            columns,
            empty,
            filter,
            ..
        } => {
            columns.iter().for_each(|(_, text)| add(text, &mut all));
            add(empty, &mut all);
            all.extend(filter);
        }
        What::Chart {
            label,
            amount,
            empty,
            filter,
            ..
        } => {
            add(label, &mut all);
            add(empty, &mut all);
            all.push(amount);
            all.extend(filter);
        }
        What::Slides {
            front,
            back,
            empty,
            filter,
            ..
        } => {
            add(front, &mut all);
            back.iter().for_each(|text| add(text, &mut all));
            add(empty, &mut all);
            all.extend(filter);
        }
        What::Timer { field, phases, .. } => {
            add(&field.label, &mut all);
            all.extend(phases.iter().map(|(_, length)| length));
        }
        What::Input { field, .. }
        | What::Number { field, .. }
        | What::Slider { field, .. }
        | What::Counter { field, .. }
        | What::Choice { field, .. }
        | What::Checkbox(field)
        | What::Switch(field) => add(&field.label, &mut all),
        What::Divider | What::Row(_) | What::Column(_) => {}
    }
    all
}

#[cfg(test)]
mod tests;
