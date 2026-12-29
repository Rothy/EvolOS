//! Uses a view the way a curious user would, to find what is broken in it.

use alloc::{
    collections::BTreeSet,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};
use evolos_elements::font;
use evolos_script::{EVENT_STEPS, Snapshot};
use evolos_view_parts::{Checked, Problem};

use super::{Live, Pointer, look::note};
use crate::{Event, Id, Node, Shown, board::Board, walk};

/// A Thursday morning, for everybody the same.
const NOW: f64 = 1_798_189_200.0;
const SEED: u64 = 7;
/// After so many, everything counts as tried. Half of them are for the walk.
const STEPS: u64 = 2 * EVENT_STEPS as u64;
/// An event may only take this part of its steps, because later there is
/// often more to calculate.
const RESERVE: u32 = 2;
/// Elements that look alike in many rows do the same.
const ALIKE: usize = 3;
const MOST_THINGS: usize = 12;
const BEATS: usize = 5;
/// How long the user waits for an answer, in seconds.
const PATIENCE: f64 = 1.0;
const WALK: usize = 100;
/// How often the user goes on where something changed.
const FOLLOWING: usize = 2;
/// How far a piece of a board can be from its former place in the list.
const NEAR: usize = 100;

#[derive(Clone, Debug)]
enum Deed {
    Event(Event),
    Drag(Id, Id),
    Key(String),
    Pointer(Id, (f32, f32)),
    Wait,
}

struct Trial<'a> {
    live: Live,
    /// Hears about each step.
    at_work: &'a dyn Fn(),
    problems: Vec<Problem>,
    random: u64,
    /// Steps that may be spent.
    most: u64,
}

type Boards = Vec<(Id, Rc<Board>)>;

impl Live {
    /// Opens the view, draws it, presses and drags everything once and lets
    /// time pass. Nothing of it stays.
    pub fn trial(view: &Checked) -> Result<(), Vec<Problem>> {
        Live::trial_while(view, &|| {})
    }

    /// On a slow PC, that can take minutes, so it calls `at_work` before each step.
    pub fn trial_while(view: &Checked, at_work: &dyn Fn()) -> Result<(), Vec<Problem>> {
        at_work();
        let mut trial = Trial {
            live: Live::new(view.clone(), NOW, SEED),
            at_work,
            problems: Vec::new(),
            random: SEED,
            most: STEPS / 2,
        };
        trial.live.steps = EVENT_STEPS / RESERVE;
        trial.symbols(view);
        trial.all();
        if trial.problems.is_empty() {
            Ok(())
        } else {
            Err(trial.problems)
        }
    }
}

impl Trial<'_> {
    fn symbols(&mut self, view: &Checked) {
        let parts = view.parts();
        let processes = ("processes".to_string(), &parts.processes);
        let elements = parts.elements.iter();
        let elements = elements.map(|(name, text)| (format!("element {name}"), text));
        let all = [("view".to_string(), &parts.view), processes];
        for (part, text) in all.into_iter().chain(elements) {
            for (line, text) in (1..).zip(text.lines()) {
                if text.trim_start().starts_with("//") {
                    continue;
                }
                for symbol in font::missing(text) {
                    let text = format!(
                        "The font has no `{symbol}`, so nobody would see it. Use a more common symbol, or draw it with shapes."
                    );
                    note(&mut self.problems, Problem::new(&*part, Some(line), text));
                }
            }
        }
    }

    fn all(&mut self) {
        self.look();
        let Some(first) = self.live.machine.as_ref().map(|machine| machine.snapshot()) else {
            return;
        };
        for deed in self.deeds(ALIKE * 4) {
            if self.is_tired() {
                break;
            }
            self.back_to(&first);
            let mut before = self.boards();
            self.act(&deed);
            for _ in 0..FOLLOWING {
                self.wait_for_an_answer();
                let Some(next) = self.going_on(&before) else {
                    break;
                };
                before = self.boards();
                self.act(&next);
            }
        }
        self.back_to(&first);
        for _ in 0..BEATS {
            self.act(&Deed::Wait);
        }
        self.back_to(&first);
        self.most = STEPS;
        let mut before = Boards::new();
        for _ in 0..WALK {
            if self.is_tired() {
                break;
            }
            let next = self.going_on(&before).filter(|_| self.next(4) > 0);
            before = self.boards();
            let deed = next.unwrap_or_else(|| {
                let mut deeds = self.deeds(usize::MAX);
                let next = self.next(deeds.len());
                deeds.swap_remove(next)
            });
            self.act(&deed);
            self.wait_for_an_answer();
        }
    }

    /// What just appeared or changed on a board invites to press it.
    fn going_on(&mut self, before: &Boards) -> Option<Deed> {
        let (mut new, mut changed) = (Vec::new(), Vec::new());
        for (id, board) in self.boards() {
            let Some((_, old)) = before.iter().find(|(one, _)| *one == id) else {
                continue;
            };
            let old_things: BTreeSet<Id> = old.things.iter().map(|thing| thing.id).collect();
            let things = board.things.iter().filter(|thing| thing.has_press);
            new.extend(
                things
                    .map(|one| one.id)
                    .filter(|id| !old_things.contains(id)),
            );
            changed.extend(changed_things(old, &board));
        }
        let all = if new.is_empty() { changed } else { new };
        let next = self.next(all.len());
        all.get(next).map(|id| Deed::Event(Event::Press(*id)))
    }

    fn is_tired(&self) -> bool {
        self.live.spent > self.most
    }

    fn wait_for_an_answer(&mut self) {
        let from = self.live.clock.now.get();
        for _ in 0..BEATS {
            let waited = self.live.clock.now.get() - from;
            let rest = self.live.rest();
            if !rest.is_some_and(|rest| waited + rest <= PATIENCE) {
                break;
            }
            self.act(&Deed::Wait);
        }
    }

    fn boards(&mut self) -> Boards {
        let mut boards = Boards::new();
        walk(&self.live.nodes(), &mut |node| {
            if let Shown::Board(board) = &node.what {
                boards.push((node.id, Rc::clone(board)));
            }
        });
        boards
    }

    fn next(&mut self, count: usize) -> usize {
        self.random = self.random.wrapping_mul(6_364_136_223_846_793_005);
        self.random = self.random.wrapping_add(1);
        (self.random >> 33) as usize % count.max(1)
    }

    fn back_to(&mut self, first: &Snapshot) {
        if let Some(machine) = &mut self.live.machine {
            machine.restore(first);
        }
        self.live.chosen.clear();
        self.live.draft = None;
        self.live.is_stale = true;
        self.live.set_beats();
    }

    fn look(&mut self) {
        self.live.nodes();
        let live = &self.live;
        let problems = [&live.problem, &live.look_problem].into_iter().flatten();
        for problem in problems.chain(&live.hints) {
            note(&mut self.problems, problem.clone());
        }
    }

    fn act(&mut self, deed: &Deed) {
        if self.is_tired() {
            return;
        }
        (self.at_work)();
        let live = &mut self.live;
        match deed {
            Deed::Event(event) => live.handle(event),
            Deed::Drag(dragged, place) => {
                live.drop_on(*dragged, &[*place]);
            }
            Deed::Key(key) => {
                live.key(key);
            }
            Deed::Pointer(board, (x, y)) => {
                live.pointer(*board, Pointer::Down, (*x, *y));
                live.pointer(*board, Pointer::Move, (x * 0.5, y * 0.5));
                live.pointer(*board, Pointer::Up, (x * 0.5, y * 0.5));
            }
            Deed::Wait => {
                live.nodes();
                // The first tick only starts what waits for one.
                live.tick(live.clock.now.get());
                let rest = live.rest().unwrap_or(1.0);
                live.tick(live.clock.now.get() + rest);
            }
        }
        self.look();
    }

    /// Everything that can be done now, with at most so many alike.
    fn deeds(&mut self, alike: usize) -> Vec<Deed> {
        let nodes: Rc<Vec<Node>> = self.live.nodes();
        let mut events: Vec<Event> = Vec::new();
        let mut boards: Vec<(Id, Rc<Board>)> = Vec::new();
        walk(&nodes, &mut |node| {
            let id = node.id;
            let new = match &node.what {
                Shown::Button { .. } | Shown::Checkbox { .. } | Shown::Switch { .. } => {
                    Vec::from([Event::Press(id)])
                }
                Shown::Input { .. } => ["Anna 7", ""]
                    .map(|text| Event::Edit(id, text.into()))
                    .into(),
                Shown::Number { .. } => {
                    let mut events: Vec<_> = ["12", "0", ""]
                        .map(|text| Event::Edit(id, text.into()))
                        .into();
                    events.push(Event::More(id));
                    events
                }
                Shown::Slider { range, .. } => {
                    let ends = [range.min, range.max].into_iter().flatten();
                    ends.map(|end| Event::Slide(id, end)).collect()
                }
                Shown::Choice { options, .. } => {
                    let options = 0..options.len().min(MOST_THINGS);
                    options.map(|option| Event::Choose(id, option)).collect()
                }
                Shown::Tabs { titles, .. } => {
                    let tabs = 0..titles.len();
                    tabs.map(|tab| Event::Choose(id, tab)).collect()
                }
                Shown::Board(board) => {
                    boards.push((id, Rc::clone(board)));
                    Vec::new()
                }
                _ => Vec::new(),
            };
            events.extend(new);
        });
        for (_, board) in &boards {
            let things = board.things.iter().filter(|thing| thing.has_press);
            events.extend(things.map(|thing| Event::Press(thing.id)));
        }
        let mut deeds = Vec::from([Deed::Wait]);
        deeds.extend(few(events, alike, event_id).into_iter().map(Deed::Event));
        let keys = self.live.view.view().keys.iter();
        deeds.extend(keys.map(|(key, _)| Deed::Key(key.clone())));
        for (id, board) in boards {
            if board.hears_pointer {
                deeds.push(Deed::Pointer(id, (board.size.0 * 0.8, board.size.1 * 0.8)));
            }
            let things = board.things.iter();
            let dragged = things.filter(|thing| thing.is_draggable);
            let dragged: Vec<Id> = dragged.map(|thing| thing.id).collect();
            for dragged in few(dragged, MOST_THINGS, |id| *id) {
                let places = super::drops(&nodes, dragged);
                let places = few(places, MOST_THINGS, |id| *id);
                deeds.extend(places.into_iter().map(|place| Deed::Drag(dragged, place)));
            }
        }
        deeds
    }
}

fn event_id(event: &Event) -> Id {
    match event {
        Event::Press(id)
        | Event::Edit(id, _)
        | Event::More(id)
        | Event::Less(id)
        | Event::Slide(id, _)
        | Event::Choose(id, _) => *id,
        Event::Time(_) => unreachable!("nothing on the screen makes time pass"),
    }
}

/// What can be pressed where a board looks different now.
fn changed_things(old: &Board, new: &Board) -> Vec<Id> {
    let mut changed = Vec::new();
    let mut place = 0;
    for piece in &new.pieces {
        let mut rest = old.pieces[place..].iter().take(NEAR);
        if let Some(found) = rest.position(|one| one == piece) {
            place += found + 1;
            continue;
        }
        let own = piece.bounds;
        let (x, y) = ((own.left + own.right) / 2.0, (own.top + own.bottom) / 2.0);
        let things = new.things.iter().filter(|thing| {
            let around = thing.bounds;
            thing.has_press
                && (around.left..around.right).contains(&x)
                && (around.top..around.bottom).contains(&y)
        });
        changed.extend(things.map(|thing| thing.id));
    }
    changed
}

/// Some of those that belong to the same element, from the first to the last.
fn few<T>(all: Vec<T>, most: usize, id: impl Fn(&T) -> Id) -> Vec<T> {
    let elements: Vec<u16> = all.iter().map(|one| id(one).element).collect();
    let mut is_chosen = Vec::with_capacity(all.len());
    for alike in elements.chunk_by(|one, other| one == other) {
        let count = alike.len();
        is_chosen.extend((0..count).map(|at| {
            // One of each of `most` equal parts, and the last.
            count <= most || at * most / count != (at + 1) * most / count
        }));
    }
    let all = all.into_iter().zip(is_chosen);
    all.filter_map(|(one, is_chosen)| is_chosen.then_some(one))
        .collect()
}
