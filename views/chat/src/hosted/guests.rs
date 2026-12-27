//! For tests: runs the made views as their cells do, only without cells.

use super::*;
use crate::app::{App, Effect};
use evolos_elements::paint::Shape;
use evolos_made::Guest;
use evolos_protocol::MOST_VIEWS;
use std::{boxed::Box, sync::OnceLock};

const ROOM: usize = 1920 * 1080;
const LONGEST: usize = 200;

pub(crate) type Guests = [Option<Guest>; MOST_VIEWS];

/// Never drawn into, because tests look at the shapes.
fn memory(place: usize) -> &'static [AtomicU32] {
    static MEMORY: OnceLock<[&[AtomicU32]; MOST_VIEWS]> = OnceLock::new();
    let room = |_| {
        let points = (0..ROOM).map(|_| AtomicU32::new(0));
        &*Box::leak(points.collect::<Vec<_>>().into_boxed_slice())
    };
    MEMORY.get_or_init(|| core::array::from_fn(room))[place]
}

impl App {
    /// The program of the view that is open.
    pub(crate) fn guest(&self) -> &Guest {
        let serial = self.open.last().expect("an open view").content.serial;
        let place = self.places.of(serial).expect("a cell");
        self.guests[place].as_ref().expect("a made view")
    }

    /// Goes on until nobody has anything to say. Returns whether something
    /// happened.
    pub(crate) fn run_guests(&mut self) -> bool {
        let is_made = |open: &crate::made::Open| open.content.kind == ViewKind::Made;
        if !self.open.iter().any(is_made) && self.guests.iter().all(Option::is_none) {
            return false;
        }
        for round in 0..LONGEST {
            self.orders_for_views();
            let mut is_quiet = true;
            for effect in core::mem::take(&mut self.effects) {
                match effect {
                    Effect::Cells(Order::Open {
                        place,
                        kind: ViewKind::Made,
                    }) => self.guests[place] = Some(Guest::default()),
                    Effect::Cells(Order::Close { place }) if self.guests[place].is_some() => {
                        self.guests[place] = None;
                    }
                    Effect::Cells(Order::Tell { place, message })
                        if self.guests[place].is_some() =>
                    {
                        if let ToView::Size { width, height } = message
                            && let Some(points) = memory(place).get(..(width * height) as usize)
                        {
                            self.view_memory(place, points);
                        }
                        let now = self.now;
                        self.guests[place].as_mut().unwrap().take(message, now);
                        is_quiet = false;
                    }
                    other => self.effects.push(other),
                }
            }
            for place in 0..MOST_VIEWS {
                let Some(guest) = &mut self.guests[place] else {
                    continue;
                };
                guest.look(ROOM, self.now);
                let said = core::iter::from_fn(|| guest.next_message());
                for message in said.collect::<Vec<_>>() {
                    self.view_event(place, message);
                    is_quiet = false;
                }
            }
            if is_quiet {
                return round > 0;
            }
        }
        panic!("the views never come to rest");
    }

    /// Draws again until the pictures are there, and puts the shapes in their
    /// place that they consist of.
    pub(crate) fn with_guests(&mut self, mut items: Vec<Item>) -> Vec<Item> {
        for _ in 0..LONGEST {
            if !self.run_guests() {
                break;
            }
            items = self.draw();
        }
        let mut shown = Vec::new();
        let mut last = None;
        for item in items {
            let Shape::Picture { place, pixels } = &item.shape else {
                shown.push(item);
                continue;
            };
            let is_of = |points: &&Hosted| {
                points.picture.is_some_and(|mut known| {
                    known.change = pixels.change;
                    known == *pixels
                })
            };
            let views = self.open.iter().map(|open| &open.content);
            let view = views.filter(|it| it.kind == ViewKind::Made).find(is_of);
            let at = view.and_then(|view| self.places.of(view.serial));
            let Some(guest) = at.and_then(|at| self.guests[at].as_ref()) else {
                shown.push(item);
                continue;
            };
            // The second one is only what is new in it.
            if last.replace(*place) == Some(*place) {
                continue;
            }
            let of_view = guest.items().iter().map(|one| moved(one, *place));
            shown.extend(of_view.filter_map(|one| {
                let visible = one.visible.intersection(item.visible);
                (!visible.is_empty()).then_some(Item { visible, ..one })
            }));
        }
        shown
    }
}

fn moved(item: &Item, (right, down): (i32, i32)) -> Item {
    let rect_at = |rect: &mut Rect| {
        rect.x += right;
        rect.y += down;
    };
    let point_at = |point: &mut (i32, i32)| {
        point.0 += right;
        point.1 += down;
    };
    let mut item = item.clone();
    rect_at(&mut item.visible);
    match &mut item.shape {
        Shape::Box { rect, .. } | Shape::Icon { rect, .. } | Shape::Shadow { rect, .. } => {
            rect_at(rect);
        }
        Shape::Line { from, to, .. } => [from, to].into_iter().for_each(point_at),
        Shape::Text { x, baseline, .. } => {
            *x += right;
            *baseline += down;
        }
        Shape::Path { outline, .. } => {
            let there = (**outline).clone().moved((right as f32, down as f32));
            *outline = there.into();
        }
        Shape::Picture { place, .. } => point_at(place),
    }
    item
}
