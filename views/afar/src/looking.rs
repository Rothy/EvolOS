//! One session at the computer that looks, and the view that shows it. It gets what the
//! cells around it say, and says what has to leave. It knows no channel, so tests can
//! play all of them.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_protocol::{RemoteEnd, SessionEvent, SessionRequest, SessionStart, ToView};
use evolos_remote_sdk::{CAME, News, Random, Receiver, Session, ToLooker, ToShown};

use crate::Viewer;

pub struct Looking {
    random: Random,
    session: Option<Session<ToShown, ToLooker>>,
    /// Stays after the end, with the last whole picture.
    receiver: Receiver,
    pub viewer: Viewer,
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
            came: 0,
            shown: 0,
            works: false,
            events: VecDeque::new(),
            is_over: false,
        }
    }

    /// From the program with the window.
    pub fn take(&mut self, event: ToView, _now: Duration) {
        self.viewer.take(event, self.receiver.screen());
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
            Ok(session) => self.session = Some(session),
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
            match self.receiver.take(message) {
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
        if let Some(screen) = self.receiver.screen() {
            self.viewer.draw(screen, memory, now);
        }
    }

    /// The next bytes for the other computer. Only while the connection is not behind:
    /// then only the newest number leaves, and nothing piles up here.
    pub fn next_bytes(&mut self, now: Duration) -> Option<Vec<u8>> {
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
        [session, self.viewer.rest(now)].into_iter().flatten().min()
    }
}

#[cfg(test)]
mod tests;
