//! Runs views that a model described. Holds their values, applies what the
//! user does, and draws them.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod board;
mod calculate;
mod draw;
mod entries;
mod guest;
mod hand;
mod live;
mod screen;
mod single;
mod slides;
mod state;
#[cfg(test)]
mod tests;
mod time;
mod timer;
mod tree;

use alloc::{rc::Rc, string::String, vec::Vec};
pub use evolos_views::description::{AlertLook, ButtonLook, ChoiceLook, Icon, Range};
use evolos_views::description::{
    Description, Element, Entry, Expression, Single, Statement, Target, Value, What,
};

use calculate::{Evaluator, Steps};
pub use guest::{ENGINE, Guest, Ready, is_in_parts};
pub use live::Live;
pub use screen::Screen;
use state::{Place, State};
use timer::Clock;
pub use tree::{Bar, Node, Row, Shown, walk};

/// How much one event may cost, and one look at the view.
const EVENT_STEPS: u32 = 1_000_000;
const LOOK_STEPS: u32 = 200_000;
/// How much can be seen at once: several thousand elements, or 1 MiB of text.
const LOOK_ROOM: u32 = 65_536;
/// After a longer break, the view was closed. Its seconds stood still.
const LONGEST_BREAK: f64 = 10.0;
/// Elements that remember what the user chose.
const MOST_CHOICES: usize = 200;

/// Names an element as long as the view is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id {
    pub element: u16,
    /// The key of the row in a list, 0 outside of lists.
    pub row: u32,
    /// A button or field inside of the element, 0 for all of it.
    pub part: u8,
}

impl Id {
    fn part(self, part: u8) -> Self {
        Id { part, ..self }
    }
}

/// What the user did, or that time passed.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A button, a checkbox, a switch, or the title of a section.
    Press(Id),
    /// The complete text that is now in an input or number field.
    Edit(Id, String),
    /// Plus and minus of a number.
    More(Id),
    Less(Id),
    /// The new value of a slider.
    Slide(Id, f64),
    /// An option of a choice, or a tab.
    Choose(Id, usize),
    /// Seconds since 1970, in the time of the user.
    Time(f64),
}

/// A text as it was typed, such as `7.` for the number 7.
#[derive(Debug)]
struct Draft {
    id: Id,
    text: String,
    value: Single,
}

/// An open view.
#[derive(Debug)]
pub struct Made {
    view: Rc<Description>,
    state: State,
    draft: Option<Draft>,
    /// Chosen tabs and rows, and with 1 what is closed, revealed or corrected.
    choices: Vec<(Id, usize)>,
    clocks: Vec<Clock>,
    /// What was typed for rows that are not there yet.
    new_texts: Vec<(Id, String)>,
}

/// An element, and what must be true for it to be seen.
struct Found<'a> {
    element: &'a Element,
    conditions: Vec<&'a Expression>,
    list: Option<usize>,
}

impl Made {
    /// `now` is in seconds since 1970, in the time of the user.
    pub fn new(view: Description, now: f64, seed: u64) -> Self {
        let now = if now.is_finite() {
            libm::floor(now)
        } else {
            0.0
        };
        let view = Rc::new(view);
        let mut made = Made {
            view: Rc::clone(&view),
            state: State::new(&view, now, seed),
            draft: None,
            choices: Vec::new(),
            clocks: timer::clocks(&view.content),
            new_texts: Vec::new(),
        };
        made.follow_lengths(&view, &Steps::new(EVENT_STEPS));
        made
    }

    pub fn title(&self) -> &str {
        &self.view.title
    }

    pub fn icon(&self) -> &str {
        &self.view.icon
    }

    /// What the user made out of the values of the description.
    pub fn values(&self) -> Vec<Value> {
        self.state.present(&self.view)
    }

    /// Whether the view wants to hear of every second.
    pub fn needs_time(&self) -> bool {
        self.view.needs_time
    }

    /// Everything that can be seen, from top to bottom.
    pub fn tree(&self) -> Vec<Node> {
        let (steps, room) = (Steps::new(LOOK_STEPS), Steps::new(LOOK_ROOM));
        let writer = tree::Writer {
            made: self,
            evaluator: self.evaluator(None, &steps),
            room: &room,
            key: 0,
        };
        writer.nodes(&self.view.content, 0)
    }

    /// Applies an event. One that does not fit changes nothing.
    pub fn handle(&mut self, event: Event) {
        let steps = Steps::new(EVENT_STEPS);
        let view = &*Rc::clone(&self.view);
        match event {
            Event::Time(now) => self.pass_time(view, now, &steps),
            Event::Edit(id, text) => {
                self.finish_draft(view, Some(id), &steps);
                self.edit(view, id, &text, &steps);
            }
            Event::Press(id)
            | Event::More(id)
            | Event::Less(id)
            | Event::Slide(id, _)
            | Event::Choose(id, _) => {
                self.finish_draft(view, None, &steps);
                self.change(view, id, &event, &steps);
            }
        }
        self.follow_lengths(view, &steps);
    }

    fn pass_time(&mut self, view: &Description, now: f64, steps: &Steps) {
        let now = libm::floor(now);
        let passed = now - self.state.now;
        if !passed.is_finite() || passed == 0.0 {
            return;
        }
        let ticks = match passed {
            ..0.0 => 0,
            0.0..=LONGEST_BREAK => passed as u32,
            _ => 1,
        };
        self.state.now = now - f64::from(ticks);
        self.state.is_stale = true;
        for _ in 0..ticks {
            self.state.now += 1.0;
            self.state.is_stale = true;
            self.tick(view, steps);
            self.state.run(view, &view.every_second, None, steps);
        }
    }

    /// Finds an element that can be seen, and the row it belongs to.
    fn find<'a>(
        &self,
        view: &'a Description,
        id: Id,
        steps: &Steps,
    ) -> Option<(&'a Element, Option<Place>)> {
        let mut found = find(&view.content, id.element)?;
        if let What::Entries { list, filter, .. } = &found.element.what
            && id.row != 0
        {
            found.list = Some(*list);
            found.conditions.extend(filter);
        }
        let place = found.list.map(|list| Place { list, key: id.row });
        let is_there = match place {
            Some(_) => self.state.row_at(place).is_some(),
            None => id.row == 0,
        };
        let evaluator = self.evaluator(place, steps);
        let mut conditions = found.conditions.iter();
        (is_there && conditions.all(|condition| evaluator.is_true(condition)))
            .then_some((found.element, place))
    }

    fn change(&mut self, view: &Description, id: Id, event: &Event, steps: &Steps) {
        let Some((element, place)) = self.find(view, id, steps) else {
            return;
        };
        let current = |field: &Entry| self.evaluator(place, steps).target(field.target);
        let (field, new) = match (&element.what, event) {
            (What::Button { press, .. }, Event::Press(_)) => {
                self.state.run(view, press, place, steps);
                return;
            }
            (What::Entries { list, .. }, _) => {
                self.change_entries(view, (*list, id), place, event, steps);
                return;
            }
            (What::Timer { .. }, Event::Press(_)) => {
                self.press_timer(view, id, steps);
                return;
            }
            (What::Slides { list, filter, .. }, Event::Press(_)) => {
                self.press_slides(*list, filter.as_ref(), id, steps);
                return;
            }
            (What::Section { .. }, Event::Press(_)) => {
                let other = 1 - self.chosen(id).min(1);
                self.choose(id, other);
                return;
            }
            (What::Tabs(tabs), Event::Choose(_, tab)) => {
                if *tab < tabs.len() {
                    self.choose(id, *tab);
                }
                return;
            }
            (What::Checkbox(field) | What::Switch(field), Event::Press(_)) => {
                (field, Single::Flag(!single::is_true(&current(field))))
            }
            (What::Choice { field, options, .. }, Event::Choose(_, option)) => {
                let Some(option) = options.get(*option) else {
                    return;
                };
                (field, Single::Text(option.clone()))
            }
            (What::Slider { field, range }, Event::Slide(_, value)) if value.is_finite() => {
                let min = range.min.unwrap_or(0.0);
                let steps = libm::round((value - min) / range.step);
                (field, within(range, min + steps * range.step))
            }
            (
                What::Number { field, range } | What::Counter { field, range },
                Event::More(_) | Event::Less(_),
            ) => {
                let now = single::number(&current(field));
                let now = if now.is_finite() { now } else { 0.0 };
                let step = if matches!(event, Event::More(_)) {
                    range.step
                } else {
                    -range.step
                };
                (field, within(range, now + step))
            }
            _ => return,
        };
        self.state.set(view, field.target, place, new);
        self.state.run(view, &field.change, place, steps);
    }

    fn edit(&mut self, view: &Description, id: Id, text: &str, steps: &Steps) {
        let Some((element, place)) = self.find(view, id, steps) else {
            return;
        };
        let (target, change, (typed, new)): (Target, &[Statement], _) = match &element.what {
            What::Input { field, lines } => (field.target, &field.change, typed_text(text, *lines)),
            What::Number { field, range } => {
                (field.target, &field.change, typed_number(text, range))
            }
            What::Entries { list, .. } => match self.edit_entries(view, (*list, id), place, text) {
                Some((target, typed, new)) => (target, &[], (typed, new)),
                None => return,
            },
            _ => return,
        };
        let is_as_typed = match &new {
            Single::Number(number) => single::read_number(&typed) == Some(*number),
            _ => true,
        };
        self.state.set(view, target, place, new);
        let value = self.evaluator(place, steps).target(target);
        self.state.run(view, change, place, steps);
        self.draft = is_as_typed.then_some(Draft {
            id,
            text: typed,
            value,
        });
    }

    /// While someone types, a number may be too small. Not any longer.
    fn finish_draft(&mut self, view: &Description, next: Option<Id>, steps: &Steps) {
        let Some(draft) = self.draft.take_if(|draft| next != Some(draft.id)) else {
            return;
        };
        let Some((element, place)) = self.find(view, draft.id, steps) else {
            return;
        };
        let (What::Number { field, range }, Single::Number(number)) = (&element.what, &draft.value)
        else {
            return;
        };
        let is_too_small = range.min.is_some_and(|min| *number < min);
        if is_too_small && self.evaluator(place, steps).target(field.target) == draft.value {
            let new = within(range, *number);
            self.state.set(view, field.target, place, new);
            self.state.run(view, &field.change, place, steps);
        }
    }

    fn evaluator<'a>(&'a self, place: Option<Place>, steps: &'a Steps) -> Evaluator<'a> {
        Evaluator {
            view: &self.view,
            state: &self.state,
            steps,
            row: self.state.row_at(place),
        }
    }

    /// The text in a field, as the user typed it if it still means the same.
    fn typed(&self, id: Id, value: Single) -> String {
        match &self.draft {
            Some(draft) if draft.id == id && draft.value == value => draft.text.clone(),
            _ => single::text(value),
        }
    }

    fn chosen(&self, id: Id) -> usize {
        let choice = self.choices.iter().find(|(one, _)| *one == id);
        choice.map_or(0, |(_, choice)| *choice)
    }

    fn choose(&mut self, id: Id, choice: usize) {
        self.choices.retain(|(one, _)| *one != id);
        if self.choices.len() == MOST_CHOICES {
            self.choices.remove(0);
        }
        self.choices.push((id, choice));
    }
}

/// What a text field takes, and the value it means.
fn typed_text(text: &str, lines: u8) -> (String, Single) {
    let typed = if lines == 1 {
        text.replace(['\n', '\r'], " ")
    } else {
        text.into()
    };
    let typed = single::cut(typed);
    (typed.clone(), Single::Text(typed))
}

fn typed_number(text: &str, range: &Range) -> (String, Single) {
    let can_be_negative = range.min.is_none_or(|min| min < 0.0);
    let fits =
        |one: &char| matches!(one, '0'..='9' | '.' | ',') || (*one == '-' && can_be_negative);
    let typed: String = text.chars().filter(fits).take(30).collect();
    let new = match (single::read_number(&typed), range.max) {
        (Some(number), Some(max)) => Single::Number(number.min(max)),
        (Some(number), None) => Single::Number(number),
        (None, _) => single::blank(),
    };
    (typed, new)
}

fn within(range: &Range, number: f64) -> Single {
    let number = number.max(range.min.unwrap_or(f64::MIN));
    Single::Number(single::clean(number.min(range.max.unwrap_or(f64::MAX))))
}

fn find(content: &[Element], mut number: u16) -> Option<Found<'_>> {
    for element in content {
        let count = tree::count(core::slice::from_ref(element));
        if number >= count {
            number -= count;
            continue;
        }
        let mut list = None;
        let mut filter = None;
        let found = match (number.checked_sub(1), &element.what) {
            (None, _) => None,
            (Some(number), What::Tabs(tabs)) => {
                let mut number = number;
                let mut found = None;
                for (_, content) in tabs {
                    let count = tree::count(content);
                    if number < count {
                        found = find(content, number);
                        break;
                    }
                    number -= count;
                }
                found
            }
            (
                Some(number),
                What::List {
                    content,
                    list: of,
                    filter: only,
                    ..
                },
            ) => {
                list = Some(*of);
                filter = only.as_ref();
                find(content, number)
            }
            (
                Some(number),
                What::Row(content)
                | What::Column(content)
                | What::Card { content, .. }
                | What::Section { content, .. },
            ) => find(content, number),
            _ => None,
        };
        let mut found = found.unwrap_or(Found {
            element,
            conditions: Vec::new(),
            list: None,
        });
        found.list = found.list.or(list);
        found.conditions.extend(&element.condition);
        found.conditions.extend(filter);
        return Some(found);
    }
    None
}
