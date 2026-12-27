//! A view in parts while it is open.

mod act;
mod beat;
mod fault;
mod look;
mod print;
mod things;
mod trial;

use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use core::fmt;
use evolos_script::{Budget, EVENT_STEPS, Machine, Value, json::Json};
use evolos_view_parts::{Checked, Problem};

use crate::{
    Event, Id, Node, Shown,
    board::{Point, Thing},
    single,
    time::Clock,
    walk,
};
use act::{Act, Broken, Deed, Kind, Program};
use beat::Beat;
use look::{Draft, Look};
use things::Paths;

const MOST_CHOICES: usize = 200;

/// Runs the program of a view, and knows what there is to see.
pub struct Live {
    view: Rc<Checked>,
    /// Missing if not even the first line of the program ran.
    machine: Option<Machine>,
    clock: Clock,
    seed: u64,
    nodes: Rc<Vec<Node>>,
    acts: BTreeMap<Id, Rc<Act>>,
    shows_time: bool,
    is_stale: bool,
    beats: Vec<Beat>,
    /// Chosen tabs, and with 1 the closed sections.
    chosen: BTreeMap<Id, usize>,
    draft: Option<Draft>,
    /// What went wrong in the last event, and in the last look.
    problem: Option<Problem>,
    look_problem: Option<Problem>,
    hints: Vec<Problem>,
    paths: Paths,
    /// How many steps an event may take, and how many were taken so far.
    steps: u32,
    spent: u64,
}

impl fmt::Debug for Live {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut live = to.debug_struct("Live");
        live.field("title", &self.title());
        live.finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Same,
    Changed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Down,
    Move,
    Up,
}

impl Live {
    /// `now` is in seconds since 1970, in the time of the user.
    pub fn new(view: Checked, now: f64, seed: u64) -> Self {
        let values = first_values(&view);
        Live::open(Rc::new(view), values, true, now, seed)
    }

    fn open(
        view: Rc<Checked>,
        values: Vec<(String, Value)>,
        with_start: bool,
        now: f64,
        seed: u64,
    ) -> Self {
        let clock = Clock::default();
        clock.now.set(if now.is_finite() { now } else { 0.0 });
        let host = clock.host(&view.parts().abilities, seed);
        let mut budget = Budget::new(EVENT_STEPS);
        let machine = Machine::new(view.program(), values, host, &mut budget);
        let (machine, problem) = match machine {
            Ok(machine) => (Some(machine), None),
            Err(fault) => {
                let problem = fault::at_fault(&fault, "processes", fault.line, "the first lines");
                (None, Some(problem))
            }
        };
        let mut live = Live {
            beats: view.view().every.iter().map(|_| Beat::new()).collect(),
            view,
            machine,
            clock,
            seed,
            nodes: Rc::new(Vec::new()),
            acts: BTreeMap::new(),
            shows_time: false,
            is_stale: true,
            chosen: BTreeMap::new(),
            draft: None,
            problem,
            look_problem: None,
            hints: Vec::new(),
            paths: Paths::default(),
            steps: EVENT_STEPS,
            spent: 0,
        };
        if with_start && let Some(start) = live.view.view().start.clone() {
            live.run(&start, &[]);
        }
        live.set_beats();
        live
    }

    pub fn title(&self) -> &str {
        self.view.title()
    }

    pub fn icon(&self) -> &str {
        &self.view.view().icon
    }

    pub fn is_wide(&self) -> bool {
        self.view.view().is_wide
    }

    /// The place of an own element in the list of all.
    pub fn element(&self, name: &str) -> Option<usize> {
        let mut elements = self.view.elements().iter();
        elements.position(|element| element.name == name)
    }

    /// The values as they are now, as JSON.
    pub fn values(&self) -> String {
        let values = self.machine.as_ref().map(Machine::values);
        Json::of(&Value::new_object(values.unwrap_or_default())).write(false)
    }

    fn print(&self) -> Option<u64> {
        print::fingerprint(self.machine.as_ref()?.values())
    }

    /// Why something did not work, until it does.
    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref().or(self.look_problem.as_ref())
    }

    /// The same view with other parts. Keeps the values that still fit.
    pub fn changed(self, view: Checked) -> Self {
        let text = |view: &Checked| -> Vec<(String, String)> {
            let values = view.view().values.iter();
            let values = values.map(|(name, value)| (name.clone(), value.write(false)));
            values.collect()
        };
        let (old, new) = (text(&self.view), text(&view));
        let (now, seed) = (self.clock.now.get(), self.seed);
        let has_start = view.view().start.is_some();
        let Some(machine) = self.machine.filter(|_| old == new || !has_start) else {
            return Live::new(view, now, seed);
        };
        let mut values = first_values(&view);
        for (name, value) in machine.values() {
            let is_same = old.iter().any(|one| one.0 == name && new.contains(one));
            // Neither has a way through JSON.
            let is_plain = !matches!(value, Value::Function(_) | Value::Undefined);
            if is_same
                && is_plain
                && let Some((_, new)) = values.iter_mut().find(|(one, _)| *one == name)
            {
                *new = Json::of(&value).value();
            }
        }
        let view = Rc::new(view);
        let mut live = Live::open(Rc::clone(&view), values, false, now, seed);
        live.chosen = self.chosen;
        live.nodes();
        if live.problem().is_some() {
            return Live::new(Checked::clone(&view), now, seed);
        }
        live
    }

    /// Everything that can be seen, from top to bottom.
    pub fn nodes(&mut self) -> Rc<Vec<Node>> {
        if self.is_stale {
            self.look();
        }
        Rc::clone(&self.nodes)
    }

    fn look(&mut self) {
        self.is_stale = false;
        let Some(machine) = &mut self.machine else {
            return;
        };
        self.clock.asked.set(false);
        let draft = self.draft.as_ref();
        let mut look = Look::new(&self.view, machine, &self.chosen, draft, &mut self.paths);
        let nodes = look.nodes(&self.view.view().content);
        let Look {
            acts,
            problems,
            hints,
            budget,
            ..
        } = look;
        self.spent += u64::from(evolos_script::LOOK_STEPS - budget.steps);
        self.shows_time = self.clock.asked.get();
        self.nodes = Rc::new(nodes);
        self.acts = acts;
        self.look_problem = problems.into_iter().next();
        self.hints = hints;
    }

    /// A program that stops leaves everything as it was.
    fn attempt(
        &mut self,
        budget: &mut Budget,
        work: impl FnOnce(&mut Machine, &mut Budget) -> Result<(), Broken>,
    ) -> Outcome {
        let Some(machine) = &mut self.machine else {
            return Outcome::Failed;
        };
        let before = machine.snapshot();
        let steps = budget.steps;
        let result = work(machine, budget);
        self.spent += u64::from(steps - budget.steps);
        match result {
            Ok(()) if machine.changed(&before) => {
                self.is_stale = true;
                Outcome::Changed
            }
            Ok(()) => Outcome::Same,
            Err(broken) => {
                machine.restore(&before);
                self.is_stale = true;
                let problem = fault::at_fault(&broken.fault, "view", broken.line, &broken.source);
                self.problem = Some(problem);
                Outcome::Failed
            }
        }
    }

    fn run(&mut self, program: &Program, locals: &[Value]) -> Outcome {
        let mut budget = Budget::new(self.steps);
        self.attempt(&mut budget, |machine, budget| {
            act::run(machine, program, locals, budget)
        })
    }

    /// Everything a user does goes through here.
    fn user(&mut self, work: impl FnOnce(&mut Self) -> Outcome) -> Outcome {
        self.problem = None;
        let outcome = work(self);
        if outcome == Outcome::Changed {
            self.beats
                .iter_mut()
                .for_each(|beat| beat.is_broken = false);
            self.set_beats();
        }
        outcome
    }

    fn act(&mut self, id: Id) -> Option<Rc<Act>> {
        self.nodes();
        self.acts.get(&id).map(Rc::clone)
    }

    /// Applies an event. One that does not fit changes nothing.
    pub fn handle(&mut self, event: &Event) {
        let id = match *event {
            Event::Time(now) => return self.tick(now),
            Event::Press(id)
            | Event::Edit(id, _)
            | Event::More(id)
            | Event::Less(id)
            | Event::Slide(id, _)
            | Event::Choose(id, _) => id,
        };
        self.finish_draft(id, matches!(event, Event::Edit(..)));
        let Some(act) = self.act(id) else {
            return;
        };
        match (&act.deed, event) {
            (
                Deed::Run(program)
                | Deed::Thing {
                    press: Some(program),
                    ..
                },
                Event::Press(_),
            ) => {
                self.user(|live| live.run(program, &act.locals));
            }
            (Deed::Choose(count), Event::Choose(_, chosen)) if chosen < count => {
                self.choose(id, *chosen);
            }
            (Deed::Choose(_), Event::Press(_)) => {
                let other = 1 - self.chosen.get(&id).copied().unwrap_or(0).min(1);
                self.choose(id, other);
            }
            (Deed::Field { .. }, _) => {
                self.user(|live| live.change(id, &act, event));
            }
            _ => {}
        }
    }

    fn change(&mut self, id: Id, act: &Act, event: &Event) -> Outcome {
        let Deed::Field { kind, .. } = &act.deed else {
            return Outcome::Same;
        };
        let Some(now) = self.value(act) else {
            return Outcome::Failed;
        };
        let Some((value, typed)) = act::after(kind, event, &now) else {
            return Outcome::Same;
        };
        let mut budget = Budget::new(self.steps);
        let outcome = self.attempt(&mut budget, |machine, budget| {
            act::set(machine, act, value, budget)
        });
        self.draft = None;
        if outcome != Outcome::Failed
            && let Some(text) = typed
            && let Some(value) = self.value(act)
        {
            self.draft = Some(Draft { id, text, value });
            self.is_stale = true;
        }
        outcome
    }

    /// The value behind a field.
    fn value(&mut self, act: &Act) -> Option<Value> {
        let Deed::Field { place, .. } = &act.deed else {
            return None;
        };
        let mut budget = Budget::new(self.steps);
        let machine = self.machine.as_mut()?;
        let value = machine.value(&place.run, &act.locals, &mut budget);
        value.ok()
    }

    /// While someone types, a number may be too small. Not any longer.
    fn finish_draft(&mut self, next: Id, is_typing: bool) {
        let draft = self.draft.take_if(|draft| !is_typing || draft.id != next);
        let Some(draft) = draft else {
            return;
        };
        self.is_stale = true;
        let Some(act) = self.act(draft.id) else {
            return;
        };
        let Deed::Field { kind, .. } = &act.deed else {
            return;
        };
        if let Kind::Number(range) = kind
            && let (Some(number), Some(min)) = (draft.value.as_number(), range.min)
            && number < min
            && self.value(&act).is_some_and(|now| now.same(&draft.value))
        {
            let value = act::limited(range, number);
            self.user(|live| {
                let mut budget = Budget::new(live.steps);
                live.attempt(&mut budget, |machine, budget| {
                    act::set(machine, &act, value, budget)
                })
            });
        }
    }

    fn choose(&mut self, id: Id, chosen: usize) {
        if self.chosen.len() >= MOST_CHOICES && !self.chosen.contains_key(&id) {
            self.chosen.pop_first();
        }
        self.chosen.insert(id, chosen);
        self.is_stale = true;
    }

    /// Drops a thing on the first place that takes it.
    pub fn drop_on(&mut self, dragged: Id, places: &[Id]) -> bool {
        let mut budget = Budget::new(self.steps);
        self.user(|live| live.try_drops(dragged, places, &mut budget)) == Outcome::Changed
    }

    fn try_drops(&mut self, dragged: Id, places: &[Id], budget: &mut Budget) -> Outcome {
        let act = self.act(dragged);
        let Some(Deed::Thing {
            drag: Some(value), ..
        }) = act.as_deref().map(|act| &act.deed)
        else {
            return Outcome::Same;
        };
        for place in places {
            let Some(act) = self.acts.get(place).map(Rc::clone) else {
                continue;
            };
            let Deed::Thing {
                drop: Some(program),
                ..
            } = &act.deed
            else {
                continue;
            };
            let mut locals = act.locals.to_vec();
            locals.push(value.clone());
            let outcome = self.attempt(budget, |machine, budget| {
                act::run(machine, program, &locals, budget)
            });
            if outcome != Outcome::Same {
                return outcome;
            }
        }
        Outcome::Same
    }

    /// Where a thing can be dropped now, each result once. All places together
    /// may take as many steps as one event.
    pub fn offers(&mut self, dragged: Id) -> Vec<Id> {
        let Some(before) = self.machine.as_ref().map(Machine::snapshot) else {
            return Vec::new();
        };
        let problem = self.problem.take();
        let mut offers: Vec<Id> = Vec::new();
        let first = self.print();
        let mut results = Vec::new();
        let mut budget = Budget::new(self.steps);
        for place in drops(&self.nodes(), dragged) {
            if budget.steps == 0 {
                break;
            }
            match self.try_drops(dragged, &[place], &mut budget) {
                Outcome::Same => continue,
                Outcome::Changed => {
                    // Some views keep what changed in a place of their own.
                    let result = self.print().filter(|print| Some(*print) != first);
                    if result.is_none() || !results.contains(&result) {
                        results.push(result);
                        offers.push(place);
                    }
                }
                Outcome::Failed => {}
            }
            if let Some(machine) = &mut self.machine {
                machine.restore(&before);
            }
            // The values are as before, so what is there to see is as well.
            self.is_stale = false;
        }
        self.is_stale = true;
        self.problem = problem;
        offers
    }

    pub fn pointer(&mut self, board: Id, pointer: Pointer, (x, y): Point) {
        let Some(act) = self.act(board) else {
            return;
        };
        let Deed::Board { down, moved, up } = &act.deed else {
            return;
        };
        let program = match pointer {
            Pointer::Down => down,
            Pointer::Move => moved,
            Pointer::Up => up,
        };
        if let Some(program) = program {
            let short = |side: f32| Value::Number(single::round(side.into(), 1.0));
            let mut locals = act.locals.to_vec();
            locals.extend([short(x), short(y)]);
            self.user(|live| live.run(program, &locals));
        }
    }

    pub fn has_key(&self, name: &str) -> bool {
        self.view.view().keys.iter().any(|(key, _)| key == name)
    }

    pub fn has_keys(&self) -> bool {
        !self.view.view().keys.is_empty()
    }

    /// Whether the view does something with this key.
    pub fn key(&mut self, name: &str) -> bool {
        let keys = &self.view.view().keys;
        let program = keys.iter().find(|(key, _)| key == name);
        let Some((_, program)) = program else {
            return false;
        };
        let program = Rc::clone(program);
        self.user(|live| live.run(&program, &[]));
        true
    }
}

fn first_values(view: &Checked) -> Vec<(String, Value)> {
    let values = view.view().values.iter();
    values
        .map(|(name, value)| (name.clone(), value.value()))
        .collect()
}

/// All places where the user could drop something that lies elsewhere.
fn drops(nodes: &[Node], dragged: Id) -> Vec<Id> {
    let mut places = Vec::new();
    walk(nodes, &mut |node| {
        let Shown::Board(board) = &node.what else {
            return;
        };
        let Some(dragged) = board.find(dragged) else {
            return;
        };
        let moving = dragged.moving(dragged.takes_rest);
        let is_free = |thing: &&Thing| thing.has_drop && !moving.contains(&thing.pieces.start);
        places.extend(board.things.iter().filter(is_free).map(|thing| thing.id));
    });
    places
}

#[cfg(test)]
mod tests;
