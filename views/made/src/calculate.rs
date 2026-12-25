//! Calculates with the values of a view, for a limited number of steps.

use alloc::string::String;
use core::cell::Cell;
use evolos_views::description::{
    Computed, Description, Expression, Field, Function, Operator, Piece, Rows, Single, Start,
    Target, Text,
};

use crate::{
    single::{self, blank, cut, is_equal, is_true, number, order},
    state::{Held, State},
};

/// What is left of the steps.
#[derive(Debug)]
pub struct Steps(Cell<u32>);

impl Steps {
    pub fn new(count: u32) -> Self {
        Steps(Cell::new(count))
    }

    /// Returns whether enough are left. Longer texts cost more.
    pub fn take(&self, bytes: usize) -> bool {
        let cost = 1 + bytes as u32 / 16;
        self.0.set(self.0.get().saturating_sub(cost));
        self.0.get() > 0
    }

    pub fn are_left(&self) -> bool {
        self.0.get() > 0
    }
}

/// Everything a calculation can see.
#[derive(Clone, Copy)]
pub struct Evaluator<'a> {
    pub view: &'a Description,
    pub state: &'a State,
    pub steps: &'a Steps,
    /// The row it belongs to, with its list.
    pub row: Option<(usize, &'a [Single])>,
}

/// The fields of a list, or none for a single value.
pub fn fields_of(view: &Description, list: usize) -> &[Field] {
    match view.values.get(list).map(|value| &value.start) {
        Some(Start::List(list)) => &list.fields,
        _ => &[],
    }
}

impl<'a> Evaluator<'a> {
    pub fn in_row(self, list: usize, row: &'a [Single]) -> Self {
        Evaluator {
            row: Some((list, row)),
            ..self
        }
    }

    pub fn is_true(&self, expression: &Expression) -> bool {
        is_true(&self.single(expression))
    }

    pub fn number(&self, expression: &Expression) -> f64 {
        number(&self.single(expression))
    }

    /// The current content of a value that the user can change.
    pub fn target(&self, target: Target) -> Single {
        match target {
            Target::Value(at) => self.single(&Expression::Value(at)),
            Target::Item(field) => self.single(&Expression::Item(field)),
        }
    }

    pub fn text(&self, text: &Text) -> String {
        let mut all = String::new();
        for piece in &text.0 {
            match piece {
                Piece::Plain(plain) => {
                    self.steps.take(plain.len());
                    all.push_str(plain);
                }
                Piece::Calculated(expression) => {
                    all.push_str(&self.shown(expression, self.single(expression)));
                }
            }
            if all.len() > single::LONGEST {
                break;
            }
        }
        cut(all)
    }

    /// The result of a calculation as text. A rounded one keeps its zeros.
    fn shown(&self, expression: &Expression, result: Single) -> String {
        match (self.rounding(expression), &result) {
            (Some(places), Single::Number(number)) => single::fixed(*number, places),
            _ => single::text(result),
        }
    }

    fn rounding(&self, mut expression: &'a Expression) -> Option<f64>
    where
        Self: 'a,
    {
        while let Expression::Computed(at) = expression {
            expression = &self.view.computed.get(*at)?.expression;
        }
        match expression {
            Expression::Call(Function::Round, arguments) => {
                arguments.get(1).map(|places| self.number(places))
            }
            _ => None,
        }
    }

    pub fn single(&self, expression: &Expression) -> Single {
        use Expression::*;
        if !self.steps.take(0) {
            return blank();
        }
        match expression {
            Single(single) => self.copy(Some(single)),
            Now => self::Single::Number(self.state.now),
            Value(at) => match self.state.values.get(*at) {
                Some(Held::Single(single)) => self.copy(Some(single)),
                _ => blank(),
            },
            Computed(at) => self.copy(self.state.computed.get(*at)),
            Item(field) => self.copy(self.row.and_then(|(_, row)| row.get(*field))),
            Cell { list, row, field } => {
                let row = single::floor(self.number(row));
                let rows = self.state.rows(*list);
                let is_there = row >= 0.0 && row < rows.len() as f64;
                let row = is_there.then(|| &rows[row as usize]);
                self.copy(row.and_then(|row| row.fields.get(*field)))
            }
            Not(one) => self::Single::Flag(!self.is_true(one)),
            Negative(one) => self::Single::Number(-self.number(one)),
            Two(operator, one, other) => self.two(*operator, one, other),
            Choose(condition, then, otherwise) => {
                let chosen = if self.is_true(condition) {
                    then
                } else {
                    otherwise
                };
                self.single(chosen)
            }
            Call(function, arguments) => self.call(*function, arguments),
            Rows {
                function,
                list,
                value,
                condition,
            } => self::Single::Number(self.rows(
                *function,
                *list,
                value.as_deref(),
                condition.as_deref(),
            )),
            Text(text) => self::Single::Text(self.text(text)),
        }
    }

    fn copy(&self, single: Option<&Single>) -> Single {
        if let Some(Single::Text(text)) = single
            && !self.steps.take(text.len())
        {
            return blank();
        }
        single.cloned().unwrap_or_else(blank)
    }

    fn two(&self, operator: Operator, one: &Expression, other: &Expression) -> Single {
        use Operator::*;
        let left = self.single(one);
        match operator {
            And if !is_true(&left) => {
                // Models write `condition && 'text'` for a text that is not always there.
                let is_text = matches!(
                    other,
                    Expression::Text(_) | Expression::Single(Single::Text(_))
                );
                return if is_text { blank() } else { left };
            }
            Or if is_true(&left) => return left,
            And | Or => return self.single(other),
            _ => {}
        }
        let right = self.single(other);
        let compare = |is_wanted: fn(core::cmp::Ordering) -> bool| {
            Single::Flag(order(&left, &right).is_some_and(is_wanted))
        };
        let calculate = |calculate: fn(f64, f64) -> f64| {
            Single::Number(calculate(number(&left), number(&right)))
        };
        match operator {
            Equal => Single::Flag(is_equal(&left, &right)),
            Unequal => Single::Flag(!is_equal(&left, &right)),
            Less => compare(|order| order.is_lt()),
            LessOrEqual => compare(|order| order.is_le()),
            More => compare(|order| order.is_gt()),
            MoreOrEqual => compare(|order| order.is_ge()),
            Minus => calculate(|one, other| single::add(one, -other)),
            Times => calculate(|one, other| one * other),
            Divide => calculate(|one, other| one / other),
            Rest => calculate(single::rest),
            Plus | And | Or => {
                if self.is_words(one, &left) || self.is_words(other, &right) {
                    let mut text = self.shown(one, left);
                    text.push_str(&self.shown(other, right));
                    self.steps.take(text.len());
                    Single::Text(cut(text))
                } else {
                    calculate(single::add)
                }
            }
        }
    }

    /// An empty number field contains a text too, but counts as 0.
    fn is_words(&self, expression: &Expression, single: &Single) -> bool {
        matches!(single, Single::Text(text) if !text.is_empty() || !self.is_number(expression))
    }

    /// Whether it is a value or a field that began as a number.
    fn is_number(&self, expression: &Expression) -> bool {
        let field = |list, field: usize| fields_of(self.view, list).get(field);
        let began = match expression {
            Expression::Value(at) => match self.view.values.get(*at).map(|value| &value.start) {
                Some(Start::Single(began)) => Some(began),
                _ => None,
            },
            Expression::Item(at) => self
                .row
                .and_then(|(list, _)| field(list, *at))
                .map(|field| &field.blank),
            Expression::Cell {
                list, field: at, ..
            } => field(*list, *at).map(|field| &field.blank),
            Expression::Computed(at) => {
                let computed = self.view.computed.get(*at);
                return self.steps.take(0)
                    && computed.is_some_and(|computed| self.is_number(&computed.expression));
            }
            Expression::Choose(_, one, other)
            | Expression::Two(Operator::And | Operator::Or, one, other) => {
                return self.steps.take(0) && (self.is_number(one) || self.is_number(other));
            }
            _ => None,
        };
        matches!(began, Some(Single::Number(_)))
    }

    fn call(&self, function: Function, arguments: &[Expression]) -> Single {
        use Function::*;
        let single = |at: usize| arguments.get(at).map_or_else(blank, |one| self.single(one));
        let number = |at: usize| number(&single(at));
        let text = |at: usize| {
            let text = single::text(single(at));
            self.steps.take(text.len());
            text
        };
        let result = match function {
            Round => single::round(number(0), if arguments.len() > 1 { number(1) } else { 0.0 }),
            Floor => single::floor(number(0)),
            Ceil => -single::floor(-number(0)),
            Abs => number(0).abs(),
            Sqrt => libm::sqrt(number(0)),
            Pow => libm::pow(number(0), number(1)),
            Min | Max => {
                let numbers = (0..arguments.len()).map(number);
                best(function == Min, numbers)
            }
            Random => match arguments.len() {
                0 => self.state.random(),
                1 => libm::floor(self.state.random() * number(0)),
                _ => {
                    let (one, other) = (number(0), number(1));
                    let least = -single::floor(-one.min(other));
                    let most = single::floor(one.max(other));
                    let count = (most - least + 1.0).max(1.0);
                    least + libm::floor(self.state.random() * count)
                }
            },
            Number => number(0),
            Length => match single(0) {
                Single::Text(text) => text.chars().count() as f64,
                other => single::text(other).len() as f64,
            },
            Days => single::days(&single(0)),
            Contains => {
                let (whole, part) = (text(0).to_lowercase(), text(1).to_lowercase());
                return Single::Flag(whole.contains(part.trim()));
            }
            Text => return Single::Text(self.shown(&arguments[0], single(0))),
            Upper => return Single::Text(cut(text(0).to_uppercase())),
            Lower => return Single::Text(cut(text(0).to_lowercase())),
            Trim => return Single::Text(text(0).trim().into()),
            Fixed => return Single::Text(single::fixed(number(0), number(1))),
            Minutes => return Single::Text(single::minutes(number(0))),
            Time => return Single::Text(single::time(number(0))),
            Date => return Single::Text(single::date(&single(0))),
        };
        Single::Number(result)
    }

    fn rows(
        &self,
        function: Rows,
        list: usize,
        value: Option<&Expression>,
        condition: Option<&Expression>,
    ) -> f64 {
        let rows = self.state.rows(list).iter();
        let chosen = rows
            .take_while(|_| self.steps.take(0))
            .map(|row| self.in_row(list, &row.fields))
            .filter(|row| condition.is_none_or(|condition| row.is_true(condition)));
        let numbers = chosen.map(|row| value.map_or(1.0, |value| row.number(value)));
        match function {
            Rows::Count => numbers.count() as f64,
            Rows::Sum => numbers.fold(0.0, single::add),
            Rows::Average => {
                let add = |(count, sum), one| (count + 1.0, single::add(sum, one));
                let (count, sum) = numbers.fold((0.0, 0.0), add);
                sum / count
            }
            Rows::Min => best(true, numbers),
            Rows::Max => best(false, numbers),
        }
    }
}

/// The least or the most, and no number if there is none or one is no number.
fn best(is_least: bool, numbers: impl Iterator<Item = f64>) -> f64 {
    let better = |one: f64, other: f64| {
        if one.is_nan() || other.is_nan() {
            f64::NAN
        } else if is_least {
            one.min(other)
        } else {
            one.max(other)
        }
    };
    numbers.reduce(better).unwrap_or(f64::NAN)
}

/// Calculates all computed values again if something changed.
pub fn refresh(view: &Description, state: &mut State, steps: &Steps) {
    if !core::mem::take(&mut state.is_stale) {
        return;
    }
    for at in &view.order {
        let Some(Computed { expression, .. }) = view.computed.get(*at) else {
            continue;
        };
        let evaluator = Evaluator {
            view,
            state,
            steps,
            row: None,
        };
        let result = evaluator.single(expression);
        if let Some(place) = state.computed.get_mut(*at) {
            *place = result;
        }
    }
}
