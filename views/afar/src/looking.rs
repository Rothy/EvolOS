//! One session at the computer that looks, and the view that shows it. It gets what the
//! cells around it say, and says what has to leave. It knows no channel, so tests can
//! play all of them.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    FromView, RemoteEnd, SessionEvent, SessionRequest, SessionStart, ToView, What,
};
use evolos_remote_sdk::{CAME, News, Random, Receiver, Session, ToLooker, ToShown};

use crate::{Viewer, operating::Operating};

pub struct Looking {
    random: Random,
    session: Option<Session<ToShown, ToLooker>>,
    /// Stays after the end, with the last whole picture.
    receiver: Receiver,
    pub viewer: Viewer,
    /// `None` if the person only looks. Then nothing that they do leaves.
    operating: Option<Operating>,
    /// The mouse in the window, and whether its button is down.
    pointer: Option<((i32, i32), bool)>,
    /// What the other side knows: how many bytes came, and which picture was seen.
    came: u32,
    shown: u32,
    works: bool,
    events: VecDeque<SessionEvent>,
    is_over: bool,
}

impl Looking {
    pub fn new(random: Random) -> Looking {
        Looking {
            random,
            session: None,
            receiver: Receiver::default(),
            viewer: Viewer::default(),
            operating: None,
            pointer: None,
            came: 0,
            shown: 0,
            works: false,
            events: VecDeque::new(),
            is_over: false,
        }
    }

    /// From the program with the window.
    pub fn take(&mut self, event: ToView, now: Duration) {
        // First what the person did with the picture in front of them.
        self.operate(&event, now);
        let is_shown = matches!(event, ToView::Shown);
        self.viewer.take(event, self.receiver.screen());
        self.look(now);
        // In real size, the same place of the window can show another point now.
        if is_shown {
            self.point(now);
        }
    }

    fn operate(&mut self, event: &ToView, now: Duration) {
        let is_open = self.is_open() && self.viewer.is_visible();
        if let ToView::Pointer { x, y, pressed } = *event {
            self.pointer = Some(((x, y), pressed));
            self.point(now);
        }
        let Some(operating) = &mut self.operating else {
            return;
        };
        match event {
            ToView::Key { key, .. } if is_open => operating.key(*key, now),
            ToView::Wheel(steps) if is_open => operating.wheel(*steps, now),
            ToView::Leave => operating.leave(now),
            ToView::Visible(true) if !self.viewer.is_visible() => operating.uncovered(now),
            ToView::Visible(false) => {
                operating.leave(now);
                self.pointer = None;
            }
            _ => {}
        }
    }

    fn point(&mut self, now: Duration) {
        let is_open = self.is_open();
        let (Some(operating), Some((place, pressed))) = (&mut self.operating, self.pointer) else {
            return;
        };
        if !is_open || (pressed && !self.viewer.is_visible()) {
            return operating.ignore(pressed);
        }
        match self.viewer.there(place) {
            Some((there, is_on_picture)) => {
                operating.point(Some(there), is_on_picture, pressed, now);
            }
            None => operating.point(None, true, pressed, now),
        }
    }

    fn is_open(&self) -> bool {
        self.session.as_ref().is_some_and(Session::is_open)
    }

    /// Which picture is in front of the person, whose pointer that one there is, and how
    /// mouse and keyboard get on.
    fn look(&mut self, now: Duration) {
        let is_open = self.is_open();
        let Some(operating) = &mut self.operating else {
            return;
        };
        operating.in_front(self.viewer.front(), now);
        let there = self.pointer.and_then(|(place, _)| self.viewer.there(place));
        // After a new size, nobody knows it for a moment.
        let is_over = there.map_or(self.viewer.is_led(), |(_, is_on_picture)| is_on_picture);
        let is_led = self.pointer.is_some() && is_over || operating.is_held();
        self.viewer
            .lead(is_open && is_led && !operating.is_hand_there());
        while is_open && let Some(news) = operating.news(now) {
            self.viewer.say(FromView::Hands(news));
        }
    }

    /// From `devices`.
    pub fn request(&mut self, request: SessionRequest, now: Duration) {
        match request {
            SessionRequest::Start(start) => self.start(&start, now),
            SessionRequest::End(end) => self.end(end, now),
        }
    }

    /// Only the first one counts.
    fn start(&mut self, start: &SessionStart, now: Duration) {
        if self.session.is_some() || self.is_over {
            return;
        }
        match Session::look(&start.secret, self.random, now) {
            Ok(session) => {
                self.session = Some(session);
                let operates = start.what == What::Operate;
                self.operating = operates.then(Operating::default);
            }
            Err(_) => self.end(RemoteEnd::Fault, now),
        }
    }

    pub fn end(&mut self, end: RemoteEnd, now: Duration) {
        match &mut self.session {
            Some(session) => session.end(end, now),
            None => self.finish(end),
        }
    }

    pub fn line_is_gone(&mut self, now: Duration) {
        match &mut self.session {
            Some(session) => session.lost(now),
            None => self.finish(RemoteEnd::Line),
        }
    }

    /// Before a session, there is nobody to say goodbye to.
    fn finish(&mut self, end: RemoteEnd) {
        if !self.is_over {
            self.is_over = true;
            self.events.push_back(SessionEvent::Ended(end));
        }
    }

    /// From the other computer. Anything can be in it.
    pub fn arrived(&mut self, bytes: &[u8], now: Duration) {
        let Some(session) = &mut self.session else {
            return;
        };
        session.arrived(bytes);
        while let Some(message) = session.hear(now) {
            let heard = match (&message, &mut self.operating) {
                (ToLooker::Took(count), Some(operating)) => operating.took(*count),
                (ToLooker::Missed(missed), Some(operating)) => {
                    operating.missed(*missed);
                    Ok(())
                }
                (ToLooker::HandThere(is_there), Some(operating)) => {
                    operating.hand_there(*is_there);
                    Ok(())
                }
                _ => Ok(()),
            };
            match heard.and_then(|()| self.receiver.take(message)) {
                Ok(News::Picture(places)) => self.viewer.changed(&places),
                Ok(News::Screen | News::Pointer | News::Nothing) => {}
                Err(_) => session.end(RemoteEnd::Fault, now),
            }
        }
        if session.is_open() && !self.works {
            self.works = true;
            self.events.push_back(SessionEvent::Works);
        }
    }

    /// Draws into the memory that the program shows, if something is new.
    pub fn draw(&mut self, memory: &mut [u32], now: Duration) {
        self.look(now);
        if let Some(screen) = self.receiver.screen() {
            self.viewer.draw(screen, memory, now);
        }
        self.look(now);
    }

    /// The next bytes for the other computer. Only while the connection is not behind:
    /// then only the newest number leaves, and nothing piles up here.
    pub fn next_bytes(&mut self, now: Duration) -> Option<Vec<u8>> {
        let bytes = self.next_message(now);
        if bytes.is_none() {
            // What has waited has left.
            self.look(now);
        }
        bytes
    }

    fn next_message(&mut self, now: Duration) -> Option<Vec<u8>> {
        let session = self.session.as_mut()?;
        session.tick(now);
        if let Some(bytes) = session.next_bytes() {
            return Some(bytes);
        }
        if session.received().wrapping_sub(self.came) >= CAME {
            self.came = session.received();
            session.say(&ToShown::Came(self.came), now);
        } else if self.viewer.seen() != self.shown {
            self.shown = self.viewer.seen();
            session.say(&ToShown::Shown(self.shown), now);
        } else if session.is_open()
            && let Some(operating) = &mut self.operating
            && let Some((count, picture, hand)) = operating.next(now)
        {
            let hand = ToShown::Hand {
                count,
                picture,
                hand,
            };
            session.say(&hand, now);
        }
        session.next_bytes()
    }

    /// The next message to `devices`. `is_behind`: the connection has not taken
    /// everything yet.
    pub fn next_event(&mut self, is_behind: bool, now: Duration) -> Option<SessionEvent> {
        if let Some(event) = self.events.pop_front() {
            return Some(event);
        }
        let end = self.session.as_mut()?.ended(is_behind, now)?;
        self.is_over = true;
        Some(SessionEvent::Ended(end))
    }

    /// After the last message to `devices`, only the last picture is left.
    pub fn is_over(&self) -> bool {
        self.is_over && self.events.is_empty()
    }

    /// Whether what the other computer says can be read already.
    pub fn can_hear(&self) -> bool {
        self.session.is_some()
    }

    /// Until then, nothing has to be done if nothing happens.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let session = self.session.as_ref().and_then(|it| it.rest(now));
        let operating = self.operating.as_ref().filter(|_| self.is_open());
        let operating = operating.and_then(|it| it.rest(now));
        let all = [session, self.viewer.rest(now), operating];
        all.into_iter().flatten().min()
    }
}

#[cfg(test)]
mod tests;
