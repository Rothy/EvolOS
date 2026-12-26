//! Uses a view the way a curious user would, to find what is broken in it.

use alloc::{rc::Rc, string::String, vec::Vec};
use evolos_parts::{Checked, Problem};
use evolos_script::Snapshot;

use super::{Live, Pointer, look::note};
use crate::{Event, Id, Node, Shown, board::Board, walk};

/// A Thursday morning, for everybody the same.
const NOW: f64 = 1_798_189_200.0;
const SEED: u64 = 7;
/// Together. After that, everything counts as tried.
const STEPS: u64 = 20_000_000;
/// Elements that look alike in many rows do the same.
const ALIKE: usize = 3;
const MOST_THINGS: usize = 12;
const BEATS: usize = 5;
const WALK: usize = 100;

#[derive(Clone, Debug)]
enum Deed {
    Event(Event),
    Drag(Id, Id),
    Key(String),
    Pointer(Id, (f32, f32)),
    Wait,
}

struct Trial {
    live: Live,
    problems: Vec<Problem>,
    random: u64,
}

impl Live {
    /// Opens the view, draws it, presses and drags everything once and lets
    /// time pass. Nothing of it stays.
    pub fn trial(view: &Checked) -> Result<(), Vec<Problem>> {
        let mut trial = Trial {
            live: Live::new(view.clone(), NOW, SEED),
            problems: Vec::new(),
            random: SEED,
        };
        trial.all();
        if trial.problems.is_empty() {
            Ok(())
        } else {
            Err(trial.problems)
        }
    }
}

impl Trial {
    fn all(&mut self) {
        self.look();
        let Some(first) = self.live.machine.as_ref().map(|machine| machine.snapshot()) else {
            return;
        };
        for deed in self.deeds() {
            self.back_to(&first);
            self.act(&deed);
        }
        self.back_to(&first);
        for _ in 0..BEATS {
            self.act(&Deed::Wait);
        }
        self.back_to(&first);
        for _ in 0..WALK {
            let deeds = self.deeds();
            let next = self.next(deeds.len());
            let Some(deed) = deeds.get(next) else {
                return;
            };
            self.act(deed);
        }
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
        if self.live.spent > STEPS {
            return;
        }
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

    /// Everything that can be done now.
    fn deeds(&mut self) -> Vec<Deed> {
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
        deeds.extend(
            few(events, ALIKE * 4, event_id)
                .into_iter()
                .map(Deed::Event),
        );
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

/// The first ones and the last one of those that belong to the same element.
fn few<T>(all: Vec<T>, most: usize, id: impl Fn(&T) -> Id) -> Vec<T> {
    let mut last: Option<u16> = None;
    let mut count = 0;
    let elements: Vec<u16> = all.iter().map(|one| id(one).element).collect();
    let mut few = Vec::new();
    for (at, one) in all.into_iter().enumerate() {
        let element = elements[at];
        count = if last == Some(element) { count + 1 } else { 0 };
        last = Some(element);
        if count < most || elements.get(at + 1) != Some(&element) {
            few.push(one);
        }
    }
    few
}
