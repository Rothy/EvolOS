//! What is on the screen, and who sees it from another computer:
//! docs/adr/0073-operate-another-evolos.md
//!
//! Nothing in here waits for another cell. So a person here can always end it.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::api::Error;
use evolos_protocol::{
    Area, Hand, InputEvent, Key, Missed, ROUND, Scene, Screen, ShowEvent, ShowRequest, What,
    WindowEvent, keys,
};

use crate::{
    canvas::{Canvas, Points},
    far::{Answer, Far, join},
    here::Here,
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
    /// The next thing that the cell says, if there is one. An error as soon as it has
    /// ended.
    fn receive(&mut self) -> Result<Option<ShowRequest>, Error>;
}

/// What the viewer has not heard yet. However long it does not read, this stays small.
#[derive(Default)]
struct Unsaid {
    /// Whether somebody here uses mouse or keyboard, and what the viewer knows of it.
    is_here: bool,
    knows_here: bool,
    took: Option<Answer>,
    drawn: Option<(Area, Scene)>,
    pointer: Option<(u32, u32)>,
}

impl Unsaid {
    fn draw(&mut self, area: Area, scene: Scene) {
        let before = self.drawn.map_or(Area::default(), |(area, _)| area);
        self.drawn = Some((before.union(area), scene));
    }

    fn is_empty(&self) -> bool {
        self.is_here == self.knows_here
            && self.took.is_none()
            && self.drawn.is_none()
            && self.pointer.is_none()
    }

    /// The answers come first, because they say how fast the way is.
    fn next(&mut self) -> Option<ShowEvent> {
        if self.is_here != self.knows_here {
            self.knows_here = self.is_here;
            return Some(ShowEvent::HandHere(self.is_here));
        }
        if let Some((count, missed)) = self.took.take() {
            return Some(ShowEvent::Took { count, missed });
        }
        if let Some((area, scene)) = self.drawn.take() {
            return Some(ShowEvent::Drawn { area, scene });
        }
        let (x, y) = self.pointer.take()?;
        Some(ShowEvent::Pointer { x, y })
    }
}

struct Session<V> {
    viewer: V,
    /// Only with [`What::Operate`], anything from there counts.
    what: What,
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
    here: Here,
    /// Stays after a session, because the window still has to hear its end.
    far: Far,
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
            here: Here::default(),
            far: Far::default(),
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
    /// it. Returns whether that worked. `what` is [`What::Operate`] for a channel that came
    /// as [`evolos_protocol::Service::Operate`], and then the sign shows a hand as well.
    pub fn begin(&mut self, mut viewer: V, what: What) -> bool {
        self.end();
        self.refused = None;
        let is_operated = what == What::Operate;
        let make = |points| viewer.make_copy(points);
        let copy = self.canvas.share(is_operated, make);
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
        self.input.set_operated(is_operated);
        self.session = Some(Session {
            viewer,
            what,
            unsaid,
        });
        self.say();
        true
    }

    /// Closes the channel of the viewer, empties the copy and takes away the sign. A button
    /// that is held far away is let go with the next [`Stage::next_far`].
    fn end(&mut self) {
        self.session = None;
        self.canvas.stop_sharing();
        self.input.set_operated(false);
        self.far.end();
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

    /// Says what waits, and ends the session if the viewer is gone. Takes everything that
    /// it says, so nothing can hide its end. What somebody did far away waits here for
    /// [`Stage::next_far`], in its order. It never goes through [`Stage::event`], so it can
    /// neither stop the session nor count as a hand here.
    ///
    /// Ask in each round, also without a session: time passes here. It is not in
    /// [`Stage::next_far`], because the place of a held button can wait here unread.
    pub fn serve_viewer(&mut self, now: Duration) {
        for _ in 0..ROUND {
            let Some(session) = &mut self.session else {
                break;
            };
            match session.viewer.receive() {
                Ok(Some(request)) if session.what == What::Operate => self.hear(request, now),
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => self.end(),
            }
        }
        self.far.tick(now);
        let is_here = self.is_hand_here(now);
        if let Some(session) = &mut self.session {
            session.unsaid.is_here = is_here && session.what == What::Operate;
        }
        self.say();
    }

    fn hear(&mut self, request: ShowRequest, now: Duration) {
        let ShowRequest::Hand {
            count,
            scene,
            moved,
            mut hand,
        } = request;
        let mut is_on_sign = false;
        if let Hand::Pointer { x, y, .. } = &mut hand {
            (*x, *y) = self.input.on_screen(*x, *y);
            is_on_sign = self.is_on_sign(*x, *y);
        }
        let request = ShowRequest::Hand {
            count,
            scene,
            moved,
            hand,
        };
        let is_here = self.is_hand_here(now);
        self.far.hear(request, is_here, is_on_sign, now);
    }

    fn is_hand_here(&self, now: Duration) -> bool {
        self.here.is_here(now) || self.input.has_button_down()
    }

    /// The next [`WindowEvent::Far`] for the window, as soon as it has answered the last one
    /// with [`Stage::took`]. So a stop leaves at most one on its way. Ask only while the
    /// window reads, because what comes out here is not kept. While somebody here uses mouse
    /// or keyboard, there is none, and the viewer hears why. That lasts at least as long as a
    /// button here is down, or the next place from far away would say that it is up.
    ///
    /// The pointer goes to a place from far away when that comes out here, and not when it
    /// arrives. The main program asks before it hands on what [`Stage::event`] returns. So
    /// if somebody here takes over, [`evolos_protocol::Hand::LetGo`] comes first, and their
    /// click is a new one. That one waits for no answer. After it, a button that is still
    /// held far away does nothing until it was up once, also if that was dropped here.
    ///
    /// Nothing here depends on the time: a hand here has emptied the row at once.
    pub fn next_far(&mut self, _now: Duration) -> Option<WindowEvent> {
        let event = self.far.next()?;
        if let WindowEvent::Far {
            hand: Hand::Pointer { x, y, .. },
            ..
        } = event
        {
            self.input.go_to(x, y);
        }
        Some(event)
    }

    /// From the window, `WindowRequest::Took`: one for each [`Stage::next_far`], in the same
    /// order. The numbers begin anew with each session, so one for the last session must not
    /// reach the viewer of this one, who never sent it.
    pub fn took(&mut self, _count: u32, missed: Option<Missed>) {
        self.far.took(missed);
        self.say();
    }

    /// The window has ended or hangs, or a new one has come. Whoever operates this computer
    /// hears that nothing came of all that has no answer yet.
    pub fn window_is_gone(&mut self) {
        self.far.window_is_gone();
        self.say();
    }

    /// Until then, [`Stage::serve_viewer`] has nothing more to do by itself: let go of a button
    /// that was held far away, or say that nobody here uses mouse and keyboard any more.
    /// What only waits for the window does not count, because the window wakes the display.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let what = self.session.as_ref()?.what;
        if what != What::Operate {
            return None;
        }
        // As long as a button here is down, its end is what counts.
        let here = self.here.rest(now);
        let here = here.filter(|_| !self.input.has_button_down());
        [here, self.far.rest(now)].into_iter().flatten().min()
    }

    fn say(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        if let Some(answer) = self.far.take_answer() {
            session.unsaid.took = Some(join(session.unsaid.took, answer));
        }
        if session.say().is_err() {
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

    /// From a keyboard or a mouse at this computer. A hand here goes first. A mouse that only
    /// trembles does not move the pointer below the click of somebody far away.
    pub fn event(&mut self, id: SourceId, mut event: InputEvent, now: Duration) -> Vec<Done> {
        let way = self.input.way(id, event);
        let is_hand = match event {
            InputEvent::Devices { .. } => false,
            InputEvent::Move { .. } | InputEvent::Position { .. } => {
                way.is_some_and(|way| self.here.moves(way, now))
            }
            InputEvent::Key { .. } | InputEvent::Button { .. } | InputEvent::Wheel(_) => {
                self.here.touch(now);
                true
            }
        };
        if is_hand {
            self.far.give_way();
        } else if way.is_some() && !self.is_hand_here(now) && self.far.is_busy(now) {
            event = InputEvent::Move { x: 0, y: 0 };
        }
        let was_pressed = self.input.is_pressed();
        let events = self.input.event(id, event, now);
        let events = events.into_iter();
        events.map(|event| self.done(event, was_pressed)).collect()
    }

    /// The key that repeats at this time. Somebody still holds it.
    pub fn repeat(&mut self, now: Duration) -> Option<Done> {
        let event = self.input.repeat(now)?;
        self.here.touch(now);
        self.far.give_way();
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
            } if !was_pressed => self.is_on_sign(x, y),
            _ => false,
        }
    }

    fn is_on_sign(&self, x: u32, y: u32) -> bool {
        let sign = self.canvas.sign();
        sign.is_some_and(|sign| sign.is_on_tab(x, y))
    }
}

#[cfg(test)]
mod tests;
