//! Which open view runs in which cell.

use core::{sync::atomic::AtomicU32, time::Duration};
use evolos_protocol::{FromView, MOST_VIEWS, ToView, ViewKind};

use super::{Hosted, Life};
use crate::app::{App, Effect, View};

/// What the cells of the views need from the kernel and the manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Replaces the last cell at this place.
    Open {
        place: usize,
        kind: ViewKind,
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
        let mut views = self.open.iter_mut().filter_map(|open| open.hosted_mut());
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
        let serial = view.serial;
        match view.event(event) {
            Some(FromView::Unused(key)) => self.unused_key(serial, key),
            Some(event) => self.page_event(serial, event),
            None => {}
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
        let last = self.open.len().wrapping_sub(1);
        let views = self.open.iter_mut().enumerate();
        let mut views: alloc::vec::Vec<(bool, &mut Hosted)> = views
            .filter_map(|(index, open)| Some((index == last && shows_view, open.hosted_mut()?)))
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
                let kind = view.kind;
                orders.push(Order::Open { place, kind });
            }
            view.set_visible(*is_shown);
            if let Some(place) = self.places.of(view.serial) {
                let messages = view.take_messages().into_iter();
                orders.extend(messages.map(|message| Order::Tell { place, message }));
            }
        }
        self.effects.extend(orders.into_iter().map(Effect::Cells));
    }

    pub(crate) fn rest_of_cells(&self) -> Option<Duration> {
        let views = self.open.iter().filter_map(|open| open.hosted());
        views.filter_map(Hosted::rest).min()
    }

    /// What the panel says about the cell of a view.
    pub(crate) fn view_in(&self, cell: &str) -> Option<&Hosted> {
        let mut cells = evolos_protocol::VIEW_CELLS.iter();
        let place = cells.position(|name| *name == cell)?;
        let serial = self.places.running[place]?;
        let mut views = self.open.iter().filter_map(|open| open.hosted());
        views.find(|view| view.serial == serial)
    }
}
