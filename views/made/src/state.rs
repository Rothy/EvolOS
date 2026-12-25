//! The values of an open view, and the statements that change them.

use alloc::{vec, vec::Vec};
use core::cell::Cell;
use evolos_views::description::{
    Description, Expression, List, Single, Start, Statement, Target, Value,
};

use crate::{
    calculate::{Evaluator, Steps, fields_of, refresh},
    single::{self, blank},
};

/// Rows of all lists together.
pub const MOST_ROWS: usize = 500;
/// Bytes of all texts together.
const MOST_TEXT: usize = 256 * 1024;

#[derive(Debug)]
pub struct State {
    pub values: Vec<Held>,
    pub computed: Vec<Single>,
    /// Whole seconds since 1970, in the time of the user.
    pub now: f64,
    /// Whether computed values have to be calculated again.
    pub is_stale: bool,
    random: Cell<u64>,
    last_key: u32,
}

#[derive(Debug)]
pub enum Held {
    Single(Single),
    List(Vec<Row>),
}

#[derive(Debug)]
pub struct Row {
    /// Stays the same as long as the row exists. Never 0.
    pub key: u32,
    pub fields: Vec<Single>,
}

/// The row to which an element belongs.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub list: usize,
    pub key: u32,
}

impl State {
    pub fn new(view: &Description, now: f64, seed: u64) -> Self {
        let mut state = State {
            values: Vec::new(),
            computed: vec![blank(); view.computed.len()],
            now,
            is_stale: true,
            random: Cell::new(seed),
            last_key: 0,
        };
        for value in &view.values {
            let held = match &value.start {
                Start::Single(single) => Held::Single(single.clone()),
                Start::List(list) => {
                    let rows = list.rows.iter().cloned();
                    Held::List(rows.map(|fields| state.row(fields)).collect())
                }
            };
            state.values.push(held);
        }
        state
    }

    /// The values as they are now.
    pub fn present(&self, view: &Description) -> Vec<Value> {
        let all = view.values.iter().zip(&self.values);
        let all = all.map(|(value, held)| Value {
            name: value.name.clone(),
            start: match (held, &value.start) {
                (Held::Single(single), _) => Start::Single(single.clone()),
                (Held::List(rows), Start::List(list)) => Start::List(List {
                    fields: list.fields.clone(),
                    rows: rows.iter().map(|row| row.fields.clone()).collect(),
                }),
                (Held::List(_), start) => start.clone(),
            },
        });
        all.collect()
    }

    fn row(&mut self, fields: Vec<Single>) -> Row {
        self.last_key = self.last_key.checked_add(1).unwrap_or(1);
        Row {
            key: self.last_key,
            fields,
        }
    }

    pub fn rows(&self, list: usize) -> &[Row] {
        match self.values.get(list) {
            Some(Held::List(rows)) => rows,
            _ => &[],
        }
    }

    fn rows_mut(&mut self, list: usize) -> Option<&mut Vec<Row>> {
        self.is_stale = true;
        match self.values.get_mut(list) {
            Some(Held::List(rows)) => Some(rows),
            _ => None,
        }
    }

    pub fn row_at(&self, place: Option<Place>) -> Option<(usize, &[Single])> {
        let Place { list, key } = place?;
        let row = self.rows(list).iter().find(|row| row.key == key)?;
        Some((list, &row.fields))
    }

    /// From 0 to below 1.
    pub fn random(&self) -> f64 {
        let state = self.random.get().wrapping_add(0x9E37_79B9_7F4A_7C15);
        self.random.set(state);
        let mixed = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn has_room(&self, new: &[Single]) -> bool {
        let size = |singles: &[Single]| -> usize {
            let sizes = singles.iter().map(|single| match single {
                Single::Text(text) => text.len(),
                _ => 0,
            });
            sizes.sum()
        };
        let held: usize = self
            .values
            .iter()
            .map(|held| match held {
                Held::Single(single) => size(core::slice::from_ref(single)),
                Held::List(rows) => rows.iter().map(|row| size(&row.fields)).sum(),
            })
            .sum();
        held + size(new) <= MOST_TEXT
    }

    /// Adds a row at the end. Returns whether there was room for it.
    pub fn push(&mut self, list: usize, fields: Vec<Single>) -> bool {
        let count: usize = (0..self.values.len()).map(|at| self.rows(at).len()).sum();
        if count >= MOST_ROWS || !self.has_room(&fields) {
            return false;
        }
        let row = self.row(fields);
        if let Some(rows) = self.rows_mut(list) {
            rows.push(row);
        }
        true
    }

    pub fn remove(&mut self, place: Place) {
        if let Some(rows) = self.rows_mut(place.list) {
            rows.retain(|row| row.key != place.key);
        }
    }

    /// Changes one value. It stays a number if it began as one.
    pub fn set(&mut self, view: &Description, target: Target, place: Option<Place>, new: Single) {
        let began = match (target, place) {
            (Target::Value(at), _) => match view.values.get(at).map(|value| &value.start) {
                Some(Start::Single(began)) => began,
                _ => return,
            },
            (Target::Item(field), Some(place)) => match fields_of(view, place.list).get(field) {
                Some(field) => &field.blank,
                None => return,
            },
            _ => return,
        };
        let new = like(began, new);
        if !self.has_room(core::slice::from_ref(&new)) {
            return;
        }
        self.is_stale = true;
        let old = match (target, place) {
            (Target::Value(at), _) => match self.values.get_mut(at) {
                Some(Held::Single(old)) => Some(old),
                _ => None,
            },
            (Target::Item(field), Some(Place { list, key })) => {
                let rows = self.rows_mut(list).into_iter().flatten();
                let mut rows = rows.filter(|row| row.key == key);
                rows.next().and_then(|row| row.fields.get_mut(field))
            }
            _ => None,
        };
        if let Some(old) = old {
            *old = new;
        }
    }

    /// Runs statements until the end, or until one says `return`.
    pub fn run(
        &mut self,
        view: &Description,
        statements: &[Statement],
        place: Option<Place>,
        steps: &Steps,
    ) -> bool {
        for statement in statements {
            refresh(view, self, steps);
            if !steps.are_left() {
                return false;
            }
            match statement {
                Statement::Return => return false,
                Statement::If {
                    condition,
                    then,
                    otherwise,
                } => {
                    let is_true = self.evaluator(view, place, steps).is_true(condition);
                    let chosen = if is_true { then } else { otherwise };
                    if !self.run(view, chosen, place, steps) {
                        return false;
                    }
                }
                Statement::Set(target, new) => {
                    let new = self.evaluator(view, place, steps).single(new);
                    self.set(view, *target, place, new);
                }
                Statement::Push { list, fields } => {
                    let blanks = fields_of(view, *list).iter();
                    let mut row: Vec<Single> = blanks.map(|field| field.blank.clone()).collect();
                    let evaluator = self.evaluator(view, place, steps);
                    fill(&evaluator, *list, fields, &mut row);
                    self.push(*list, row);
                }
                Statement::Clear { list } => {
                    if let Some(rows) = self.rows_mut(*list) {
                        rows.clear();
                    }
                }
                Statement::RemoveItem { list } => {
                    if let Some(Place { key, .. }) = place {
                        self.remove(Place { list: *list, key });
                    }
                }
                Statement::Remove { list, condition } => {
                    let evaluator = self.evaluator(view, place, steps);
                    let rows = self.rows(*list).iter();
                    let removed: Vec<u32> = rows
                        .filter(|row| evaluator.in_row(*list, &row.fields).is_true(condition))
                        .map(|row| row.key)
                        .collect();
                    // Half of an answer must not decide what is lost.
                    if let (true, Some(rows)) = (steps.are_left(), self.rows_mut(*list)) {
                        rows.retain(|row| !removed.contains(&row.key));
                    }
                }
                Statement::SetAll { list, fields } => {
                    let evaluator = self.evaluator(view, place, steps);
                    let mut new: Vec<Vec<Single>> = Vec::new();
                    for row in self.rows(*list) {
                        let mut changed = row.fields.clone();
                        let evaluator = evaluator.in_row(*list, &row.fields);
                        fill(&evaluator, *list, fields, &mut changed);
                        new.push(changed);
                    }
                    if !steps.are_left() || !self.has_room(&new.concat()) {
                        return false;
                    }
                    let rows = self.rows_mut(*list).into_iter().flatten();
                    for (row, new) in rows.zip(new) {
                        row.fields = new;
                    }
                }
            }
        }
        true
    }

    fn evaluator<'a>(
        &'a self,
        view: &'a Description,
        place: Option<Place>,
        steps: &'a Steps,
    ) -> Evaluator<'a> {
        Evaluator {
            view,
            state: self,
            steps,
            row: self.row_at(place),
        }
    }
}

fn fill(evaluator: &Evaluator, list: usize, fields: &[(usize, Expression)], row: &mut [Single]) {
    for (field, expression) in fields {
        let began = fields_of(evaluator.view, list).get(*field);
        if let (Some(began), Some(place)) = (began, row.get_mut(*field)) {
            *place = like(&began.blank, evaluator.single(expression));
        }
    }
}

/// Reads a text as a number or as yes or no if the value began as one.
pub fn like(began: &Single, new: Single) -> Single {
    match (began, new) {
        (Single::Number(_), Single::Text(text)) => match single::read_number(&text) {
            Some(number) => Single::Number(number),
            None => Single::Text(text),
        },
        (Single::Flag(_), Single::Text(text)) => match text.as_str() {
            "true" | "yes" => Single::Flag(true),
            "false" | "no" => Single::Flag(false),
            _ => Single::Text(text),
        },
        (_, new) => new,
    }
}
