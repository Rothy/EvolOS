//! What the view knows and what a person does in it, without drawing it.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{mem::take, time::Duration};
use evolos_actions::Layout;
use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Scroll, Stop, is_at_end, next_stop},
    font::Fonts,
    paint::Rect,
    scene::hit_at,
};
use evolos_protocol::{
    AutomationEvent, AutomationRequest, ControlProblem, DevicesState, Key, MAX_THINGS, Thing,
    ThingId, ThingKind, keys,
};
use evolos_setup::keyboard;

use crate::{
    rooms::{Room, searchable},
    words::plain,
};

/// Letters in the search.
const MAX_SEARCH: usize = 40;
/// In bytes. A name comes back with each wish, so a longer one is not cut. Its
/// thing is ignored.
const MAX_NAME: usize = 120;
/// A question belongs to what a person wanted just now, not long ago.
const JUST: Duration = Duration::from_secs(30);

/// A thing is named by the number that it has in this view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    Search,
    Switch(u32, bool),
    /// Opens the devices. The program does it.
    ShowDevices,
    /// Opens the cells. The program does it.
    ShowCells,
}

impl Action {
    /// What is at the same place once it has worked.
    fn turned(self) -> Option<Action> {
        match self {
            Action::Switch(number, on) => Some(Action::Switch(number, !on)),
            _ => None,
        }
    }
}

/// What the program knows about the devices of this EvolOS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paired {
    #[default]
    Nothing,
    /// There are some, but no person has accepted a function yet.
    NothingAccepted,
    Accepted,
}

pub(crate) struct Kept {
    pub thing: Thing,
    /// Its name, for people.
    pub name: String,
    /// Everything that the search looks at, in small letters.
    pub words: String,
    /// Why the last wish did not work.
    pub problem: Option<ControlProblem>,
}

/// Something that a person wanted and that has no answer yet.
pub(crate) struct Wish {
    id: u32,
    pub number: u32,
    pub on: bool,
    at: Duration,
    /// Device management has asked the person about it.
    was_asked: bool,
    /// The person has to answer.
    pub waits: bool,
    was_answered: bool,
}

pub struct Automation {
    pub(crate) things: BTreeMap<u32, Kept>,
    numbers: BTreeMap<ThingId, u32>,
    last_number: u32,
    /// `None` as long as nobody has sorted them again.
    pub(crate) rooms: Option<Vec<Room>>,
    pub(crate) devices: DevicesState,
    /// The cell with the things is there.
    pub(crate) is_there: bool,
    pub(crate) paired: Paired,
    pub(crate) wishes: Vec<Wish>,
    last_id: u32,
    /// The names of things whose wishes were lost with the cell.
    pub(crate) unanswered: Vec<String>,
    pub(crate) now: Duration,
    effects: Vec<AutomationRequest>,

    pub(crate) search: Editor,
    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
    pub(crate) list: Scroll,
}

impl Default for Automation {
    fn default() -> Self {
        Automation {
            things: BTreeMap::new(),
            numbers: BTreeMap::new(),
            last_number: 0,
            rooms: None,
            devices: DevicesState::Missing,
            is_there: false,
            paired: Paired::Nothing,
            wishes: Vec::new(),
            last_id: 0,
            unanswered: Vec::new(),
            now: Duration::ZERO,
            effects: Vec::new(),
            search: Editor::new(MAX_SEARCH),
            focus: None,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            list: Scroll::default(),
        }
    }
}

/// What the cells say.
impl Automation {
    pub fn tick(&mut self, now: Duration) {
        self.now = now;
    }

    pub fn set_paired(&mut self, paired: Paired) {
        self.paired = paired;
    }

    /// A new cell sends everything again.
    pub fn connected(&mut self) {
        self.lost();
        self.is_there = true;
    }

    /// The cell is gone, and with it every answer.
    pub fn lost(&mut self) {
        self.is_there = false;
        self.devices = DevicesState::Missing;
        let names = self.wishes.iter().map(|wish| wish.number);
        let names = names.filter_map(|number| self.things.get(&number));
        self.unanswered.extend(names.map(|one| one.name.clone()));
        self.wishes.clear();
        self.effects.clear();
        self.things.clear();
        self.numbers.clear();
        self.rooms = None;
    }

    pub fn event(&mut self, event: AutomationEvent) {
        match event {
            AutomationEvent::Devices(state) => self.devices = state,
            AutomationEvent::Thing(thing) => self.show(thing),
            AutomationEvent::Gone(id) => {
                if let Some(number) = self.numbers.remove(&id) {
                    self.things.remove(&number);
                    self.wishes.retain(|wish| wish.number != number);
                    self.rooms = None;
                }
            }
            AutomationEvent::Waiting { id } => {
                let wish = self.wishes.iter_mut().find(|wish| wish.id == id);
                if let Some(wish) = wish.filter(|wish| !wish.was_answered) {
                    wish.waits = true;
                }
            }
            // The state itself arrives with the thing.
            AutomationEvent::Switched { id, .. } => _ = self.end_wish(id),
            AutomationEvent::Failed { id, problem } => {
                if let Some(number) = self.end_wish(id) {
                    self.fail(number, problem);
                }
            }
        }
    }
}

/// Things, wishes and their questions.
impl Automation {
    fn show(&mut self, thing: Thing) {
        let known = self.numbers.get(&thing.id).copied();
        let has_room = self.numbers.len() < MAX_THINGS;
        if known.is_none() && (!has_room || thing.id.name.len() > MAX_NAME) {
            return;
        }
        let number = known.unwrap_or_else(|| {
            self.last_number = self.last_number.wrapping_add(1);
            self.numbers.insert(thing.id.clone(), self.last_number);
            self.last_number
        });
        let thing = Thing {
            about: plain(&thing.about),
            from: plain(&thing.from),
            room: thing.room.map(|room| plain(&room)),
            ..thing
        };
        let old = self.things.remove(&number);
        let is_same = old.as_ref().is_some_and(|old| {
            let old = &old.thing;
            (&old.about, &old.from, &old.room, old.kind)
                == (&thing.about, &thing.from, &thing.room, thing.kind)
        });
        if !is_same {
            self.rooms = None;
        }
        // A new measurement says more than an old problem.
        let is_measured =
            |old: &Kept| thing.reported.is_some() && thing.reported != old.thing.reported;
        let problem = old.filter(|old| !is_measured(old));
        let name = plain(&thing.id.name);
        let kept = Kept {
            words: searchable(&name, &thing),
            name,
            problem: problem.and_then(|old| old.problem),
            thing,
        };
        self.things.insert(number, kept);
    }

    fn end_wish(&mut self, id: u32) -> Option<u32> {
        let place = self.wishes.iter().position(|wish| wish.id == id)?;
        Some(self.wishes.remove(place).number)
    }

    fn fail(&mut self, number: u32, problem: ControlProblem) {
        if let Some(one) = self.things.get_mut(&number) {
            one.problem = Some(problem);
        }
    }

    pub(crate) fn wish_for(&self, number: u32) -> Option<&Wish> {
        self.wishes.iter().find(|wish| wish.number == number)
    }

    /// Whether a person waits for an answer.
    pub fn is_waiting(&self) -> bool {
        !self.wishes.is_empty()
    }

    /// Whether the person wanted exactly this just now. A wish can have only one
    /// question, so a second one gets no.
    pub fn may_ask(&mut self, thing: &ThingId, on: bool) -> bool {
        let (number, now) = (self.numbers.get(thing).copied(), self.now);
        let mut wishes = self.wishes.iter_mut();
        let wish = wishes.find(|wish| {
            let is_new = !wish.was_asked && now.saturating_sub(wish.at) <= JUST;
            Some(wish.number) == number && wish.on == on && is_new
        });
        if let Some(wish) = wish {
            wish.was_asked = true;
            return true;
        }
        false
    }

    /// The question about this thing is over, with or without an answer.
    pub fn end_question(&mut self, thing: &ThingId) {
        let number = self.numbers.get(thing).copied();
        for wish in &mut self.wishes {
            if Some(wish.number) == number && wish.was_asked {
                (wish.waits, wish.was_answered) = (false, true);
            }
        }
    }

    pub(crate) fn may_switch(&self, thing: &Thing) -> bool {
        let is_active = self.devices == DevicesState::Active;
        is_active && thing.kind == ThingKind::Output && thing.is_reached && thing.may_switch
    }
}

/// What a person does. The program around it carries out what these return.
impl Automation {
    pub fn take_effects(&mut self) -> Vec<AutomationRequest> {
        take(&mut self.effects)
    }

    /// What `Close` and the other views mean is up to the program around it.
    pub fn act(&mut self, action: Action) {
        match action {
            Action::Search => self.focus = Some(action),
            Action::Switch(number, on) => self.switch(number, on),
            Action::Close => self.unanswered.clear(),
            Action::ShowDevices | Action::ShowCells => {}
        }
    }

    fn switch(&mut self, number: u32, on: bool) {
        let Some(one) = self.things.get(&number) else {
            return;
        };
        // One wish after the other, or nobody knows which one an answer means.
        if self.wish_for(number).is_some() || !self.may_switch(&one.thing) {
            return;
        }
        let thing = one.thing.id.clone();
        self.last_id = self.last_id.wrapping_add(1);
        let id = self.last_id;
        self.wishes.push(Wish {
            id,
            number,
            on,
            at: self.now,
            was_asked: false,
            waits: false,
            was_answered: false,
        });
        self.effects
            .push(AutomationRequest::Switch { id, thing, on });
        self.unanswered.clear();
        if let Some(one) = self.things.get_mut(&number) {
            one.problem = None;
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        self.list.wheel(steps);
    }

    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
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
        self.focus = None;
        if action == Action::Search {
            self.focus = Some(action);
            self.search.point(fonts, place);
            return None;
        }
        Some(action)
    }

    /// Something above the view gets the pointer now, also the end of a click.
    pub fn let_go(&mut self) {
        (self.button, self.pressed, self.hover) = (false, None, None);
    }

    pub fn key(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) -> Option<Action> {
        let writes = self.focus == Some(Action::Search);
        match key.usage {
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => self.list.page(key.usage == keys::PAGE_DOWN),
            keys::UP | keys::DOWN => self.move_focus(key.usage == keys::DOWN),
            // From the search to what it found.
            keys::ENTER | keys::KEYPAD_ENTER if writes => self.move_focus(true),
            keys::LEFT | keys::RIGHT if !writes => self.move_focus(key.usage == keys::RIGHT),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if !writes => return self.focus,
            _ => {
                if let Some(edit) = keyboard::edit(layout, key) {
                    self.edit(fonts, edit);
                }
            }
        }
        None
    }

    pub fn write(&mut self, fonts: &mut Fonts, letter: char) {
        self.edit(fonts, Edit::Insert(letter));
    }

    /// Whoever just begins to write means the search.
    fn edit(&mut self, fonts: &mut Fonts, edit: Edit) {
        let writes = self.focus == Some(Action::Search);
        let begins = matches!(edit, Edit::Insert(_)) && !self.things.is_empty();
        if !writes && !begins {
            return;
        }
        self.focus = Some(Action::Search);
        self.search.edit(fonts, edit);
        self.rooms = None;
        self.list = Scroll::default();
    }

    /// Whether the Tab key would leave the view.
    pub fn is_at_end(&self, forward: bool) -> bool {
        is_at_end(&self.stops, self.focus, forward)
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        self.focus = None;
    }

    pub fn move_focus(&mut self, forward: bool) {
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            self.list.show(&stop);
        }
    }

    /// Whoever just used a switch stays there.
    pub(crate) fn settle_focus(&mut self) -> bool {
        let is_there = |focus| self.stops.iter().any(|stop| stop.action == focus);
        let Some(focus) = self.focus.filter(|&focus| !is_there(focus)) else {
            return false;
        };
        self.focus = focus.turned().filter(|&turned| is_there(turned));
        true
    }
}
