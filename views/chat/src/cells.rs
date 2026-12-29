//! The channels and the memory of the cells that show views, and the
//! connections that load for them.

use core::{
    slice,
    sync::atomic::{AtomicU32, Ordering},
};
use evolos_cell::{
    Handle,
    api::{Error, Rights},
    log,
};
use evolos_chat::{app::App, hosted::Order, web::LOADERS};
use evolos_protocol::{
    FromManager, FromView, Link, MOST_VIEWS, ROUND, ToManager, ToView, WebEvent, WebRequest,
};

type View = Link<ToView, FromView>;
type Web = Link<WebRequest, WebEvent>;

const SHARED: Rights = Rights::READ.union(Rights::WRITE);
const PASSED_ON: Rights = SHARED.union(Rights::TRANSFER);

/// The cells one after the other at a place write into the same memory.
#[derive(Default)]
struct Place {
    link: Option<View>,
    memory: Option<(Handle, &'static [AtomicU32])>,
    /// The cell knows this memory.
    is_given: bool,
    /// The button of the mouse, as the cell knows it.
    is_pressed: bool,
}

#[derive(Default)]
pub struct Cells {
    places: [Place; MOST_VIEWS],
    web: [Option<Web>; LOADERS],
    /// The connection that the next channel is for.
    next: usize,
}

impl Cells {
    pub fn handles(&self, app: &App) -> impl Iterator<Item = &Handle> {
        let views = self.places.iter().filter_map(|place| place.link.as_ref());
        let web = self.web.iter().enumerate();
        let web = web.filter(|(index, _)| !self.is_view_behind(app, *index));
        let web = web.filter_map(|(_, web)| web.as_ref());
        views.map(Link::handle).chain(web.map(Link::handle))
    }

    /// What comes faster than the view reads waits in the channel.
    fn is_view_behind(&self, app: &App, web: usize) -> bool {
        let place = app.place_of_loader(web);
        let link = place.and_then(|place| self.places[place].link.as_ref());
        link.is_some_and(Link::is_behind)
    }

    pub fn is_behind(&self) -> bool {
        let mut views = self.places.iter().filter_map(|place| place.link.as_ref());
        views.any(Link::is_behind) || self.web.iter().flatten().any(Link::is_behind)
    }

    pub fn web_connected(&mut self, app: &mut App, channel: Handle) {
        let index = self.next;
        self.next = (index + 1) % LOADERS;
        self.web[index] = Some(Link::new(channel));
        app.web_connected(index);
    }

    pub fn serve(&mut self, app: &mut App) {
        for index in 0..MOST_VIEWS {
            self.serve_view(app, index);
        }
        for index in 0..LOADERS {
            self.serve_web(app, index);
        }
    }

    fn serve_view(&mut self, app: &mut App, index: usize) {
        for _ in 0..ROUND {
            let Some(link) = &mut self.places[index].link else {
                return;
            };
            match link.flush().and_then(|()| link.receive()) {
                Ok(Some((event, _))) => app.view_event(index, event),
                Ok(None) => return,
                Err(_) => {
                    self.places[index].link = None;
                    app.view_lost(index);
                }
            }
        }
    }

    fn serve_web(&mut self, app: &mut App, index: usize) {
        if self.is_view_behind(app, index) {
            return;
        }
        for _ in 0..ROUND {
            let Some(web) = &mut self.web[index] else {
                return;
            };
            match web.flush().and_then(|()| web.receive()) {
                Ok(Some((event, _))) => app.web(index, event),
                Ok(None) => return,
                Err(_) => {
                    self.web[index] = None;
                    app.web_lost(index);
                }
            }
        }
    }

    pub fn load(&mut self, app: &mut App, index: usize, request: &WebRequest) {
        let sent = self.web[index].as_mut().map(|web| web.send(request));
        if !matches!(sent, Some(Ok(()))) {
            self.web[index] = None;
            app.web_lost(index);
        }
    }

    fn open(
        &mut self,
        app: &mut App,
        manager: &mut Link<ToManager, FromManager>,
        place: usize,
        message: &ToManager,
    ) {
        self.places[place].link = None;
        self.places[place].is_given = false;
        self.places[place].is_pressed = false;
        match Handle::channel() {
            Ok((ours, theirs)) => {
                self.places[place].link = Some(Link::new(ours));
                manager
                    .give(message, theirs, PASSED_ON)
                    .expect("the manager is gone");
            }
            Err(error) => {
                log!("no channel for a view: {error:?}");
                app.view_lost(place);
            }
        }
    }

    /// `points` is how many the window has.
    pub fn apply(
        &mut self,
        app: &mut App,
        manager: &mut Link<ToManager, FromManager>,
        order: Order,
        points: usize,
    ) {
        match order {
            Order::Open { place, kind } => {
                let message = ToManager::OpenView {
                    place: place as u8,
                    kind,
                };
                self.open(app, manager, place, &message);
            }
            Order::Camera { place, device } => {
                let message = ToManager::OpenCamera {
                    place: place as u8,
                    device,
                };
                self.open(app, manager, place, &message);
            }
            Order::Close { place } => {
                self.places[place].link = None;
                let place = place as u8;
                manager
                    .send(&ToManager::CloseView { place })
                    .expect("the manager is gone");
            }
            Order::Tell { place, message } => {
                if let Err(error) = self.places[place].tell(app, place, &message, points) {
                    log!("view {} is lost: {error:?}", place + 1);
                    self.places[place].link = None;
                    app.view_lost(place);
                }
            }
        }
    }
}

impl Place {
    fn tell(
        &mut self,
        app: &mut App,
        place: usize,
        message: &ToView,
        points: usize,
    ) -> Result<(), Error> {
        let link = self.link.as_mut().ok_or(Error::Closed)?;
        // A view that is busy for a while must not drown in movements.
        let is_movement = match *message {
            ToView::Pointer { pressed, .. } => {
                core::mem::replace(&mut self.is_pressed, pressed) == pressed
            }
            ToView::Wheel(_) => true,
            _ => false,
        };
        if is_movement && link.is_behind() {
            return Ok(());
        }
        let ToView::Size { width, height } = *message else {
            return link.send(message);
        };
        let points = points.max(width as usize * height as usize);
        if let Some((_, memory)) = &self.memory
            && memory.len() >= points
        {
            if self.is_given {
                return link.send(message);
            }
            // The next view must not see the last one.
            for point in *memory {
                point.store(0, Ordering::Relaxed);
            }
        } else {
            self.memory = Some(memory_for(points)?);
        }
        let Some((handle, memory)) = &self.memory else {
            return Err(Error::Closed);
        };
        link.give(message, handle.duplicate(PASSED_ON)?, SHARED)?;
        self.is_given = true;
        app.view_memory(place, memory);
        Ok(())
    }
}

fn memory_for(points: usize) -> Result<(Handle, &'static [AtomicU32]), Error> {
    let memory = Handle::memory((points * size_of::<u32>()) as u64)?;
    let start = memory.map(true)?.cast::<AtomicU32>();
    // SAFETY: The memory is this large, zeroed and mapped until this cell ends.
    // The cell of the view writes to it, so it is only read as atomic values.
    Ok((memory, unsafe { slice::from_raw_parts(start, points) }))
}
