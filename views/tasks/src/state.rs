//! What the view knows and what a person does in it, without drawing it.

use alloc::{collections::BTreeMap, vec::Vec};
use core::{cmp::Reverse, mem::take};
use evolos_elements::{
    flow::{Scroll, Stop, is_at_end, next_stop},
    paint::Rect,
    scene::hit_at,
};
use evolos_protocol::{
    Key, MAX_TASKS, Task, TaskKeeping, TaskState, TasksEvent, TasksRequest, keys,
};
use evolos_zones::{ZONES, Zone};

use crate::words::plain;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    /// A person says this about the task with this number.
    Set(u32, TaskState),
    /// Opens the cells. The program does it.
    ShowCells,
}

pub struct Tasks {
    all: BTreeMap<u32, Task>,
    pub(crate) keeping: TaskKeeping,
    /// The cell with the tasks is there.
    pub(crate) is_there: bool,
    pub(crate) zone: &'static Zone,
    effects: Vec<TasksRequest>,

    pub(crate) focus: Option<Action>,
    /// Where the focus was among the stops, if its button is gone. From there, the
    /// next key goes on. The focus itself moves to no other button: whoever presses
    /// Enter twice would say something about another task.
    pub(crate) place: Option<usize>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
    pub(crate) list: Scroll,
}

impl Default for Tasks {
    fn default() -> Self {
        Tasks {
            all: BTreeMap::new(),
            keeping: TaskKeeping::Starting,
            is_there: false,
            zone: &ZONES[0],
            effects: Vec::new(),
            focus: None,
            place: None,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            list: Scroll::default(),
        }
    }
}

/// What the program around it and the cell with the tasks say.
impl Tasks {
    /// The zone in which times are shown.
    pub fn set_zone(&mut self, zone: &'static Zone) {
        self.zone = zone;
    }

    /// A new cell sends everything again.
    pub fn connected(&mut self) {
        self.lost();
        self.is_there = true;
    }

    pub fn lost(&mut self) {
        self.is_there = false;
        self.keeping = TaskKeeping::Starting;
        self.all.clear();
        self.effects.clear();
    }

    pub fn event(&mut self, event: TasksEvent) {
        match event {
            TasksEvent::Keeping(keeping) => self.keeping = keeping,
            TasksEvent::Gone(id) => _ = self.all.remove(&id),
            TasksEvent::Task(mut task) => {
                if self.all.len() < MAX_TASKS || self.all.contains_key(&task.id) {
                    for text in [
                        &mut task.title,
                        &mut task.text,
                        &mut task.step,
                        &mut task.thing,
                    ] {
                        *text = plain(text);
                    }
                    self.all.insert(task.id, task);
                }
            }
        }
    }

    /// In the order in which they are shown: the newest first, and those without a
    /// time last.
    pub(crate) fn with(&self, state: TaskState) -> Vec<&Task> {
        let all = self.all.values().filter(|task| task.state == state);
        let mut all: Vec<&Task> = all.collect();
        all.sort_by_key(|task| {
            let time = match state {
                TaskState::Done => task.finished,
                TaskState::Open | TaskState::NotNow => task.since,
            };
            Reverse((time, task.id))
        });
        all
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// What a person does. The program around it carries out what these return.
impl Tasks {
    pub fn take_effects(&mut self) -> Vec<TasksRequest> {
        take(&mut self.effects)
    }

    /// What `Close` and the other views mean is up to the program around it.
    pub fn act(&mut self, action: Action) {
        if let Action::Set(id, state) = action {
            let task = self.all.get(&id);
            if task.is_some_and(|task| !task.is_over && task.state != state) {
                self.effects.push(TasksRequest::Set { id, state });
            }
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        self.list.wheel(steps);
    }

    pub fn point(&mut self, place: (i32, i32), button: bool) -> Option<Action> {
        let hit = hit_at(&self.hits, place);
        self.hover = hit;
        let was_pressed = core::mem::replace(&mut self.button, button);
        if button && !was_pressed {
            self.pressed = hit;
        }
        if button || !was_pressed {
            return None;
        }
        let action = self.pressed.take().filter(|&action| hit == Some(action))?;
        self.leave_focus();
        Some(action)
    }

    pub fn key(&mut self, key: Key) -> Option<Action> {
        match key.usage {
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => self.list.page(key.usage == keys::PAGE_DOWN),
            keys::UP | keys::DOWN => self.move_focus(key.usage == keys::DOWN),
            keys::LEFT | keys::RIGHT => self.move_focus(key.usage == keys::RIGHT),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE => return self.focus,
            _ => {}
        }
        None
    }

    /// Whether the Tab key would leave the view.
    pub fn is_at_end(&self, forward: bool) -> bool {
        match self.place {
            Some(place) => self.beside(place, forward).is_none(),
            None => is_at_end(&self.stops, self.focus, forward),
        }
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        (self.focus, self.place) = (None, None);
    }

    pub fn move_focus(&mut self, forward: bool) {
        let place = self.place.take();
        let beside = place.and_then(|place| self.beside(place, forward));
        let next = beside.or_else(|| next_stop(&self.stops, self.focus, forward));
        if let Some(stop) = next {
            self.focus = Some(stop.action);
            self.list.show(&stop);
        }
    }

    /// The stop after or before a place whose own one is gone.
    fn beside(&self, place: usize, forward: bool) -> Option<Stop<Action>> {
        let place = if forward {
            place
        } else {
            place.checked_sub(1)?
        };
        self.stops.get(place).copied()
    }

    /// Call it with the new stops, before the old ones are gone.
    pub(crate) fn settle_focus(&mut self, new: &[Stop<Action>]) {
        let is_same = |stop: &Stop<Action>| Some(stop.action) == self.focus;
        if self.focus.is_some() && !new.iter().any(is_same) {
            self.place = self.stops.iter().position(is_same);
            self.focus = None;
        }
    }
}
