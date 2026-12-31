//! Which open view runs in which cell.

use core::{sync::atomic::AtomicU32, time::Duration};
use evolos_protocol::{FromView, MOST_VIEWS, ToView, ViewKind};

use super::{Hosted, Life};
use crate::app::{Action, App, Effect, View};

/// What the cells of the views need from the kernel and the manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Replaces the last cell at this place.
    Open {
        place: usize,
        kind: ViewKind,
    },
    /// The same for the camera with this place among the USB devices.
    Camera {
        place: usize,
        device: alloc::vec::Vec<u8>,
    },
    Close {
        place: usize,
    },
    /// A size comes with memory for the picture.
    Tell {
        place: usize,
        message: ToView,
    },
}

#[derive(Default)]
pub(crate) struct Places {
    /// The number of the view that runs at each place.
    running: [Option<u32>; MOST_VIEWS],
    last: u32,
}

impl Places {
    pub fn of(&self, serial: u32) -> Option<usize> {
        self.running.iter().position(|it| *it == Some(serial))
    }
}

impl App {
    /// The open view in the cell at this place.
    pub(crate) fn view_at(&mut self, place: usize) -> Option<&mut Hosted> {
        let serial = self.places.running.get(place).copied()??;
        let mut views = self.open.iter_mut().map(|open| &mut open.content);
        views.find(|view| view.serial == serial)
    }

    pub fn view_memory(&mut self, place: usize, points: &'static [AtomicU32]) {
        if let Some(view) = self.view_at(place) {
            view.give_memory(points);
        }
    }

    pub fn view_event(&mut self, place: usize, event: FromView) {
        let Some(view) = self.view_at(place) else {
            return;
        };
        let (serial, kind) = (view.serial, view.kind);
        match (view.event(event), kind) {
            (Some(FromView::Unused(key)), _) => self.unused_key(serial, key),
            (Some(FromView::Used { is_done, text }), _) => self.step_done(serial, is_done, &text),
            (Some(event), ViewKind::Page) => self.page_event(serial, event),
            (Some(event), ViewKind::Made) => self.made_event(serial, event),
            (Some(FromView::RealSize(real)), ViewKind::Remote) => self.real_size_is(serial, real),
            (Some(FromView::Hands(hands)), ViewKind::Remote) => self.hands_are(serial, hands),
            (Some(_), ViewKind::Camera | ViewKind::Remote) => {}
            (None, _) => {}
        }
    }

    /// Its cell ended by itself or could not start.
    pub fn view_lost(&mut self, place: usize) {
        if let Some(view) = self.view_at(place) {
            view.end();
        }
        if let Some(running) = self.places.running.get_mut(place) {
            *running = None;
        }
    }

    /// Whether the person sees the view at the end of the open ones.
    fn shows_view(&self) -> bool {
        matches!(self.view, View::Made(_)) && !self.is_covered()
    }

    pub(crate) fn orders_for_views(&mut self) {
        let (now, shows_view) = (self.now, self.shows_view());
        let is_read = shows_view && self.focus == Some(Action::Write);
        let wall = self.setup.clock.on_the_wall();
        let started = wall.map_or(0, |wall| wall.saturating_sub(now.as_millis() as u64));
        let camera = self.place_of_camera();
        let last = self.open.len().wrapping_sub(1);
        // Below a card, the other computer does not have to send its picture.
        let hides_screen = self.question.is_some();
        let views = self.open.iter_mut().enumerate();
        let mut views: alloc::vec::Vec<(bool, &mut Hosted)> = views
            .map(|(index, open)| (index == last && shows_view, &mut open.content))
            .collect();
        let mut orders = alloc::vec::Vec::new();
        for (place, running) in self.places.running.iter_mut().enumerate() {
            let is_needed =
                |view: &(bool, &mut Hosted)| Some(view.1.serial) == *running && !view.1.is_over();
            if running.is_some() && !views.iter().any(is_needed) {
                *running = None;
                orders.push(Order::Close { place });
            }
        }
        for (is_shown, view) in &mut views {
            if view.life == Life::Waiting
                && let Some(place) = self.places.running.iter().position(Option::is_none)
            {
                self.places.last += 1;
                view.start(self.places.last, now);
                self.places.running[place] = Some(view.serial);
                orders.push(match view.kind {
                    ViewKind::Camera => Order::Camera {
                        place,
                        device: camera.clone(),
                    },
                    kind => Order::Open { place, kind },
                });
            }
            view.set_started(started);
            view.show_elements();
            let is_hidden = view.kind == ViewKind::Remote && hides_screen;
            view.set_visible(*is_shown && !is_hidden || view.elements.are_shown());
            if view.words.ask(*is_shown && is_read, now) {
                view.tell(ToView::Read);
            }
            if let Some(place) = self.places.of(view.serial) {
                let messages = view.take_messages().into_iter();
                orders.extend(messages.map(|message| Order::Tell { place, message }));
            }
        }
        self.effects.extend(orders.into_iter().map(Effect::Cells));
    }

    pub(crate) fn rest_of_cells(&self) -> Option<Duration> {
        let views = self.open.iter().map(|open| &open.content);
        views.filter_map(Hosted::rest).min()
    }

    /// What the panel says about the cell of a view.
    pub(crate) fn view_in(&self, cell: &str) -> Option<&Hosted> {
        let mut cells = evolos_protocol::VIEW_CELLS.iter();
        let place = cells.position(|name| *name == cell)?;
        let serial = self.places.running[place]?;
        let mut views = self.open.iter().map(|open| &open.content);
        views.find(|view| view.serial == serial)
    }
}
