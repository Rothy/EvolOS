//! What is on the screen, and who sees it from another computer:
//! docs/adr/0073-operate-another-evolos.md
//!
//! Nothing in here waits for another cell. So a person here can always end it.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::api::Error;
use evolos_protocol::{Area, InputEvent, Key, Scene, Screen, ShowEvent, WindowEvent, keys};

use crate::{
    canvas::{Canvas, Points},
    input::{Input, SourceId},
};

/// The cell `remote`, which sends the copy to another computer.
pub trait Viewer {
    /// Memory that this cell can never write to.
    type Copy: Points;

    /// New memory for this many points, or `None` if there is not enough.
    fn make_copy(&self, points: usize) -> Option<Self::Copy>;
    /// Gives it the copy, with [`ShowEvent::Screen`].
    fn give(&mut self, copy: &Self::Copy, screen: Screen) -> Result<(), Error>;
    fn send(&mut self, event: &ShowEvent) -> Result<(), Error>;
    /// Sends what waits because the cell does not read.
    fn flush(&mut self) -> Result<(), Error>;
    fn is_behind(&self) -> bool;
    /// False as soon as the cell has ended.
    fn is_there(&mut self) -> bool;
}

/// What the viewer has not heard yet. However long it does not read, this stays small.
#[derive(Default)]
struct Unsaid {
    drawn: Option<(Area, Scene)>,
    pointer: Option<(u32, u32)>,
}

impl Unsaid {
    fn draw(&mut self, area: Area, scene: Scene) {
        let before = self.drawn.map_or(Area::default(), |(area, _)| area);
        self.drawn = Some((before.union(area), scene));
    }

    fn is_empty(&self) -> bool {
        self.drawn.is_none() && self.pointer.is_none()
    }

    fn next(&mut self) -> Option<ShowEvent> {
        if let Some((area, scene)) = self.drawn.take() {
            return Some(ShowEvent::Drawn { area, scene });
        }
        let (x, y) = self.pointer.take()?;
        Some(ShowEvent::Pointer { x, y })
    }
}

struct Session<V> {
    viewer: V,
    unsaid: Unsaid,
}

impl<V: Viewer> Session<V> {
    fn say(&mut self) -> Result<(), Error> {
        self.viewer.flush()?;
        while !self.viewer.is_behind()
            && let Some(event) = self.unsaid.next()
        {
            self.viewer.send(&event)?;
        }
        Ok(())
    }
}

/// What a person here did.
#[derive(Debug, PartialEq, Eq)]
pub enum Done {
    /// It is for the window.
    Window(WindowEvent),
    /// The person ended the session, and nothing is in the copy any more. The manager
    /// has to end the cell `remote`.
    Stopped,
}

pub struct Stage<P, V: Viewer> {
    screen: Screen,
    canvas: Canvas<P, V::Copy>,
    input: Input,
    session: Option<Session<V>>,
    /// There was no memory for a copy. It has heard so, and its channel stays open until
    /// the next one comes. Otherwise it could take the end for a stop by a person.
    refused: Option<V>,
    /// Of what is on the screen.
    scene: Scene,
    /// The next damage shows it. Until then, a click from elsewhere is for the last one.
    next_scene: Option<Scene>,
}

impl<P: Points, V: Viewer> Stage<P, V> {
    pub fn new(screen: Screen, pixels: P, window: P) -> Stage<P, V> {
        Stage {
            screen,
            canvas: Canvas::new(screen, pixels, window),
            input: Input::new(screen.width, screen.height),
            session: None,
            refused: None,
            scene: Scene::default(),
            next_scene: None,
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn input(&self) -> &Input {
        &self.input
    }

    /// The only function that begins a session. The last one ends before. Frame and tab
    /// are on the screen first, then the window is in the copy, and then the viewer gets
    /// it. Returns whether that worked.
    pub fn begin(&mut self, mut viewer: V) -> bool {
        self.end();
        self.refused = None;
        let copy = self.canvas.share(|points| viewer.make_copy(points));
        let given = copy.map(|copy| viewer.give(copy, self.screen));
        if given != Some(Ok(())) {
            self.canvas.stop_sharing();
            let _ = viewer.send(&ShowEvent::TooLarge);
            self.refused = Some(viewer);
            return false;
        }
        let mut unsaid = Unsaid::default();
        unsaid.draw(self.canvas.whole(), self.scene);
        unsaid.pointer = self.canvas.pointer();
        self.session = Some(Session { viewer, unsaid });
        self.say();
        true
    }

    /// Closes the channel of the viewer, empties the copy and takes away the sign.
    fn end(&mut self) {
        self.session = None;
        self.canvas.stop_sharing();
    }

    pub fn is_shared(&self) -> bool {
        self.session.is_some()
    }

    /// To wait for its end.
    pub fn viewer(&self) -> Option<&V> {
        self.session.as_ref().map(|session| &session.viewer)
    }

    /// Whether the viewer has to hear more as soon as it reads again.
    pub fn is_behind(&self) -> bool {
        let session = self.session.as_ref();
        session.is_some_and(|it| it.viewer.is_behind() || !it.unsaid.is_empty())
    }

    /// Says what waits, and ends the session if the viewer is gone.
    pub fn serve_viewer(&mut self) {
        let session = self.session.as_mut();
        if session.is_some_and(|session| !session.viewer.is_there()) {
            self.end();
        }
        self.say();
    }

    fn say(&mut self) {
        let session = self.session.as_mut();
        if session.is_some_and(|session| session.say().is_err()) {
            self.end();
        }
    }

    /// Comes from the window right before the damage that shows it.
    pub fn next_scene(&mut self, scene: Scene) {
        self.next_scene = Some(scene);
    }

    /// This part of the window is new. Whoever sits here waits only for the copy.
    pub fn show(&mut self, area: Area) {
        let area = self.canvas.show(area);
        self.scene = self.next_scene.take().unwrap_or(self.scene);
        if let Some(session) = &mut self.session
            && !area.is_empty()
        {
            session.unsaid.draw(area, self.scene);
        }
        self.say();
    }

    /// Draws the pointer where it is now.
    pub fn show_pointer(&mut self) {
        let pointer = self.input.pointer();
        if pointer == self.canvas.pointer() {
            return;
        }
        self.canvas.move_pointer(pointer);
        if let Some(session) = &mut self.session {
            session.unsaid.pointer = pointer;
        }
        self.say();
    }

    /// From a keyboard or a mouse at this computer.
    pub fn event(&mut self, id: SourceId, event: InputEvent, now: Duration) -> Vec<Done> {
        let was_pressed = self.input.is_pressed();
        let events = self.input.event(id, event, now);
        let events = events.into_iter();
        events.map(|event| self.done(event, was_pressed)).collect()
    }

    /// The key that repeats at this time.
    pub fn repeat(&mut self, now: Duration) -> Option<Done> {
        let event = self.input.repeat(now)?;
        Some(self.done(event, true))
    }

    /// The driver has ended.
    pub fn remove(&mut self, id: SourceId) {
        self.input.remove(id);
    }

    fn done(&mut self, event: WindowEvent, was_pressed: bool) -> Done {
        if self.session.is_none() || !self.stops(event, was_pressed) {
            return Done::Window(event);
        }
        self.end();
        self.input.take_held();
        Done::Stopped
    }

    /// Control + Escape, or a new click on the tab.
    fn stops(&self, event: WindowEvent, was_pressed: bool) -> bool {
        match event {
            WindowEvent::Key(Key { usage, control, .. }) => control && usage == keys::ESCAPE,
            WindowEvent::Pointer {
                x,
                y,
                pressed: true,
            } if !was_pressed => {
                let point = Area {
                    x,
                    y,
                    width: 1,
                    height: 1,
                };
                let sign = self.canvas.sign();
                sign.is_some_and(|sign| !sign.tab().intersection(point).is_empty())
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
