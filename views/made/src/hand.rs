//! What the user holds, and what is on its way to its place.

use alloc::{collections::BTreeMap, rc::Rc, vec::Vec};

use crate::{
    Id, Node, Shown,
    board::{Board, Moved, Point, Thing},
    walk,
};

/// Pixels between a press and a drag.
const DRAG: f32 = 6.0;
/// Pixels that something held with the keys lies beside its place.
const BESIDE: f32 = 12.0;
const GLIDE: f64 = 0.15;
/// Less is no way.
const NEAR: f32 = 0.5;

#[derive(Debug, Default)]
pub struct Hand {
    pub held: Option<Held>,
    glides: Vec<Glide>,
    /// What was seen last, to notice what moved.
    nodes: Option<Rc<Vec<Node>>>,
}

#[derive(Clone, Debug)]
pub struct Held {
    pub board: Id,
    pub thing: Id,
    pub grip: Grip,
}

#[derive(Clone, Debug)]
pub enum Grip {
    /// The pointer went down here. Nothing until it moved far enough.
    Pointer {
        from: (i32, i32),
        by: Option<(f32, f32)>,
    },
    /// The places to choose from, and the chosen one.
    Keys { places: Vec<Id>, chosen: usize },
}

#[derive(Debug)]
struct Glide {
    board: Id,
    thing: Id,
    takes_rest: bool,
    from: Point,
    began: Option<f64>,
    /// How much of the way is left, from 1 to 0.
    left: f32,
}

impl Glide {
    fn by(&self) -> Point {
        let part = self.left * self.left * self.left;
        (self.from.0 * part, self.from.1 * part)
    }
}

impl Held {
    /// Whether it left its place.
    pub fn is_moving(&self) -> bool {
        !matches!(self.grip, Grip::Pointer { by: None, .. })
    }

    /// Where it would be dropped, if the keys hold it.
    pub fn place(&self) -> Option<Id> {
        match &self.grip {
            Grip::Keys { places, chosen } => places.get(*chosen).copied(),
            Grip::Pointer { .. } => None,
        }
    }

    pub fn by(&self, board: &Board, scale: f32) -> Point {
        match &self.grip {
            Grip::Pointer { by, .. } => {
                let (x, y) = by.unwrap_or_default();
                (x / scale, y / scale)
            }
            Grip::Keys { .. } => {
                let place = self.place().and_then(|place| board.find(place));
                let (Some(place), Some(thing)) = (place, board.find(self.thing)) else {
                    return (0.0, 0.0);
                };
                let beside = BESIDE / scale;
                (
                    place.bounds.left - thing.bounds.left + beside,
                    place.bounds.top - thing.bounds.top + beside,
                )
            }
        }
    }
}

impl Hand {
    /// Moves what the pointer holds.
    pub fn pull(&mut self, (x, y): (i32, i32)) {
        if let Some(held) = &mut self.held
            && let Grip::Pointer { from, by } = &mut held.grip
        {
            let way = (x.saturating_sub(from.0), y.saturating_sub(from.1));
            let way = (way.0 as f32, way.1 as f32);
            if by.is_some() || libm::hypotf(way.0, way.1) >= DRAG {
                *by = Some(way);
            }
        }
    }

    /// Lets go. From here, it goes to its place by itself.
    pub fn release(&mut self, held: &Held, thing: &Thing, by: Point) {
        self.glides.retain(|glide| glide.thing != held.thing);
        if libm::hypotf(by.0, by.1) > NEAR {
            self.glides.push(Glide {
                board: held.board,
                thing: held.thing,
                takes_rest: thing.takes_rest,
                from: by,
                began: None,
                left: 1.0,
            });
        }
    }

    pub fn is_gliding(&self) -> bool {
        !self.glides.is_empty()
    }

    pub fn tick(&mut self, now: f64) {
        self.glides.retain_mut(|glide| {
            let passed = now - *glide.began.get_or_insert(now);
            glide.left = 1.0 - (passed / GLIDE) as f32;
            (0.0..GLIDE).contains(&passed)
        });
    }

    pub fn stop(&mut self) {
        self.held = None;
        self.glides.clear();
    }

    /// Whatever has a name goes from where it was to where it is now.
    pub fn follow(&mut self, nodes: &Rc<Vec<Node>>) {
        let before = self.nodes.replace(Rc::clone(nodes));
        let Some(before) = before.filter(|before| !Rc::ptr_eq(before, nodes)) else {
            return;
        };
        let (old, new) = (boards(&before), boards(nodes));
        let mut glides = Vec::new();
        for (id, board) in &new {
            let Some(old) = old.get(id) else {
                continue;
            };
            let moved = self.on_the_way(*id, old);
            let named = |board: &Board| -> BTreeMap<Id, Point> {
                let things = board.things.iter().filter(|thing| thing.is_named);
                things.map(|thing| (thing.id, thing.anchor)).collect()
            };
            let was = named(old);
            let shown = |thing: Id| -> Point {
                let start = old.find(thing).map_or(0, |thing| thing.pieces.start);
                let mut moved = moved.iter().rev();
                let moved = moved.find(|moved| moved.pieces.contains(&start));
                moved.map_or((0.0, 0.0), |moved| moved.by)
            };
            for (thing, now) in named(board) {
                let Some(&was) = was.get(&thing) else {
                    continue;
                };
                if was == now {
                    let own = self.glides.iter().position(|glide| glide.thing == thing);
                    glides.extend(own.map(|own| self.glides.swap_remove(own)));
                    continue;
                }
                let by = shown(thing);
                let from = (was.0 + by.0 - now.0, was.1 + by.1 - now.1);
                if libm::hypotf(from.0, from.1) > NEAR {
                    glides.push(Glide {
                        board: *id,
                        thing,
                        takes_rest: false,
                        from,
                        began: None,
                        left: 1.0,
                    });
                }
            }
        }
        self.glides = glides;
        self.keep_held(&new);
    }

    /// The program may take away what the user holds.
    fn keep_held(&mut self, boards: &BTreeMap<Id, &Rc<Board>>) {
        let Some(held) = &mut self.held else {
            return;
        };
        let board = boards.get(&held.board);
        let is_there = board.is_some_and(|board| {
            if let Grip::Keys { places, chosen } = &mut held.grip {
                places.retain(|place| board.find(*place).is_some());
                *chosen = (*chosen).min(places.len().saturating_sub(1));
                if places.is_empty() {
                    return false;
                }
            }
            let thing = board.find(held.thing);
            thing.is_some_and(|thing| thing.is_draggable)
        });
        if !is_there {
            self.held = None;
        }
    }

    /// Everything on a board that is not in its place, the held thing last.
    pub fn moved(&self, id: Id, board: &Board, scale: f32) -> Vec<Moved> {
        let mut moved = self.on_the_way(id, board);
        if let Some(held) = &self.held
            && held.board == id
            && held.is_moving()
            && let Some(thing) = board.find(held.thing)
        {
            moved.push(Moved {
                pieces: thing.moving(thing.takes_rest),
                by: held.by(board, scale),
                is_lifted: true,
            });
        }
        moved
    }

    fn on_the_way(&self, id: Id, board: &Board) -> Vec<Moved> {
        let glides = self.glides.iter().filter(|glide| glide.board == id);
        let moved = glides.filter_map(|glide| {
            let thing = board.find(glide.thing)?;
            Some(Moved {
                pieces: thing.moving(glide.takes_rest),
                by: glide.by(),
                is_lifted: false,
            })
        });
        let mut moved: Vec<Moved> = moved.collect();
        // What lies inside of something else knows better where it is.
        moved.sort_by_key(|moved| (moved.pieces.start, core::cmp::Reverse(moved.pieces.end)));
        moved
    }
}

fn boards(nodes: &[Node]) -> BTreeMap<Id, &Rc<Board>> {
    let mut boards = BTreeMap::new();
    walk(nodes, &mut |node| {
        if let Shown::Board(board) = &node.what {
            boards.insert(node.id, board);
        }
    });
    boards
}
