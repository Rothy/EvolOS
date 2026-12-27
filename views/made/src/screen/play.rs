//! The pointer and the keys on a board.

use alloc::{rc::Rc, vec::Vec};
use evolos_elements::editor::Edit;
use evolos_protocol::{Key, keys};

use super::Screen;
use crate::{
    Event, Id,
    board::{Board, Spot, Thing, moved},
    draw::Action,
    hand::{Grip, Held},
    live::Pointer,
};

/// Pixels beside something small that still count.
const REACH: f32 = 2.0;
/// A drag that ends this near may have been a press with a restless hand.
const RESTLESS: f32 = 16.0;
/// Places below something that are tried.
const MOST_PLACES: usize = 12;

/// A board where it was drawn.
#[derive(Clone, Debug)]
pub struct Placed {
    pub id: Id,
    pub board: Rc<Board>,
    pub spot: Spot,
}

impl Screen {
    fn placed(&self, board: Id) -> Option<&Placed> {
        self.boards.iter().find(|placed| placed.id == board)
    }

    fn with_thing(&self, thing: Id) -> Option<(&Placed, &Thing)> {
        let mut boards = self.boards.iter();
        boards.find_map(|placed| Some((placed, placed.board.find(thing)?)))
    }

    /// What the pointer means at a place.
    pub(super) fn hit_at(&self, place: (i32, i32)) -> Option<Action> {
        let mut hits = self.hits.iter().rev();
        let &(_, hit) = hits.find(|(area, _)| area.contains(place))?;
        let Action::Board(id) = hit else {
            return Some(hit);
        };
        let Placed { board, spot, .. } = self.placed(id)?;
        match board.at(spot.to_board(place), REACH / spot.scale) {
            Some(thing) => thing.is_usable().then_some(Action::Thing(thing.id)),
            None => board.hears_pointer.then_some(hit),
        }
    }

    /// The button went down.
    pub(super) fn grasp(&mut self, place: (i32, i32)) {
        self.hand.held = None;
        match self.pressed {
            Some(Action::Thing(id)) => {
                let found = self.with_thing(id);
                let board = found.filter(|(_, thing)| thing.is_draggable);
                let board = board.map(|(placed, _)| placed.id);
                self.hand.held = board.map(|board| Held {
                    board,
                    thing: id,
                    grip: Grip::Pointer {
                        from: place,
                        by: None,
                    },
                });
            }
            Some(Action::Board(id)) => self.tell(id, Pointer::Down, place),
            _ => {}
        }
    }

    /// The pointer moved with the button down.
    pub(super) fn pull(&mut self, place: (i32, i32)) {
        self.hand.pull(place);
        if let Some(Action::Board(id)) = self.pressed
            && self.told != place
        {
            self.tell(id, Pointer::Move, place);
        }
    }

    /// The button went up. Returns whether that was the end of a movement and
    /// not of a press.
    pub(super) fn let_go(&mut self, place: (i32, i32)) -> bool {
        if let Some(Action::Board(id)) = self.pressed {
            self.tell(id, Pointer::Up, place);
            return true;
        }
        if !self.hand.held.as_ref().is_some_and(Held::is_moving) {
            self.hand.held = None;
            return false;
        }
        self.drop_held();
        true
    }

    fn tell(&mut self, board: Id, pointer: Pointer, place: (i32, i32)) {
        self.told = place;
        let Some(at) = self.placed(board).map(|placed| placed.spot.to_board(place)) else {
            return;
        };
        if let Some(live) = self.source.live_mut() {
            live.pointer(board, pointer, at);
        }
    }

    fn drop_held(&mut self) {
        let Some(held) = self.hand.held.take() else {
            return;
        };
        let Some(Placed { board, spot, .. }) = self.placed(held.board).cloned() else {
            return;
        };
        let Some(thing) = board.find(held.thing) else {
            return;
        };
        let by = held.by(&board, spot.scale);
        let places: Vec<Id> = match held.place() {
            Some(place) => Vec::from([place]),
            None => {
                let moving = thing.moving(thing.takes_rest);
                let mut places = board.below(moved(thing.bounds, by), &moving);
                places.truncate(MOST_PLACES);
                places
            }
        };
        self.hand.release(&held, thing, by);
        let Some(live) = self.source.live_mut() else {
            return;
        };
        let is_taken = live.drop_on(held.thing, &places);
        let way = libm::hypotf(by.0, by.1) * spot.scale;
        if !is_taken && thing.has_press && held.place().is_none() && way < RESTLESS {
            live.handle(&Event::Press(held.thing));
        }
    }

    /// Lays back what the user holds. Returns whether there was something.
    pub(super) fn lay_back(&mut self) -> bool {
        let Some(held) = self.hand.held.take() else {
            return false;
        };
        self.pressed = None;
        if held.is_moving()
            && let Some(Placed { board, spot, .. }) = self.placed(held.board).cloned()
            && let Some(thing) = board.find(held.thing)
        {
            let by = held.by(&board, spot.scale);
            self.hand.release(&held, thing, by);
        }
        true
    }

    /// Enter picks up what can be dragged. Anything else is a press.
    pub(super) fn use_thing(&mut self, id: Id, can_pick_up: bool) {
        let Some((placed, thing)) = self.with_thing(id) else {
            return;
        };
        let (board, is_draggable) = (placed.id, thing.is_draggable && can_pick_up);
        let Some(live) = self.source.live_mut() else {
            return;
        };
        let places = if is_draggable {
            live.offers(id)
        } else {
            Vec::new()
        };
        if places.is_empty() {
            live.handle(&Event::Press(id));
            return;
        }
        self.hand.held = Some(Held {
            board,
            thing: id,
            grip: Grip::Keys { places, chosen: 0 },
        });
    }

    /// Nothing if the user holds nothing. The keys belong to it until then.
    pub(super) fn key_with_held(&mut self, key: Key) -> Option<bool> {
        let held = self.hand.held.as_mut()?;
        let Grip::Keys { places, chosen } = &mut held.grip else {
            if key.usage == keys::ESCAPE {
                return Some(self.lay_back());
            }
            return None;
        };
        let count = places.len().max(1);
        match key.usage {
            keys::TAB if key.shift => *chosen = (*chosen + count - 1) % count,
            keys::TAB | keys::RIGHT | keys::DOWN => *chosen = (*chosen + 1) % count,
            keys::LEFT | keys::UP => *chosen = (*chosen + count - 1) % count,
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE => self.drop_held(),
            keys::ESCAPE => _ = self.lay_back(),
            _ => {}
        }
        Some(true)
    }

    /// Gives a key to the view, if it asked for it.
    pub(super) fn key_of_view(&mut self, key: Key, edit: Option<Edit>) -> bool {
        let mut letter = [0; 8];
        let name = match (key.usage, edit) {
            (keys::LEFT, _) => "left",
            (keys::RIGHT, _) => "right",
            (keys::UP, _) => "up",
            (keys::DOWN, _) => "down",
            (keys::SPACE, _) => "space",
            (keys::ENTER | keys::KEYPAD_ENTER, _) => "enter",
            (keys::ESCAPE, _) => "escape",
            (keys::BACKSPACE, _) => "backspace",
            (_, Some(Edit::Insert(one))) => {
                let lower = one.to_lowercase().next().unwrap_or(one);
                lower.encode_utf8(&mut letter)
            }
            _ => return false,
        };
        self.source.live_mut().is_some_and(|live| live.key(name))
    }
}

#[cfg(test)]
mod tests;
