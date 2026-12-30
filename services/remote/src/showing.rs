//! One session at the computer that is shown. It gets what the cells around it say, and
//! says what has to leave. It knows no channel, so tests can play all of them.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    Hand, RemoteEnd, RemoteSecret, SessionEvent, SessionRequest, ShowEvent, ShowRequest, What,
};
use evolos_remote_sdk::{Grid, Random, Sender, Session, Step, ToLooker, ToShown};

use crate::hands::Hands;

/// What [`Showing::next`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Goes to the other computer.
    Bytes(Vec<u8>),
    /// There may be more to do.
    Again,
    /// There is nothing to do until something happens, or until [`Showing::rest`].
    Nothing,
}

pub struct Showing {
    random: Random,
    /// Waits here for the copy of the screen.
    secret: Option<RemoteSecret>,
    /// `None` until the copy is there.
    sender: Option<Sender>,
    session: Option<Session<ToLooker, ToShown>>,
    /// `None` if the other side only sees this screen. Then nothing that it does counts.
    hands: Option<Hands>,
    events: VecDeque<SessionEvent>,
    is_over: bool,
    pictures: u32,
    bytes: u64,
}

impl Showing {
    pub fn new(random: Random) -> Showing {
        Showing {
            random,
            secret: None,
            sender: None,
            session: None,
            hands: None,
            events: VecDeque::new(),
            is_over: false,
            pictures: 0,
            bytes: 0,
        }
    }

    /// From `devices`.
    pub fn request(&mut self, request: SessionRequest, now: Duration) {
        match (request, &mut self.session) {
            // Only the first one counts.
            (SessionRequest::Start(_), Some(_)) => {}
            (SessionRequest::Start(start), None) => {
                if self.secret.is_none() && start.what == What::Operate {
                    self.hands = Some(Hands::default());
                }
                self.secret.get_or_insert(start.secret);
                self.begin(now);
            }
            (SessionRequest::End(end), Some(session)) => session.end(end, now),
            (SessionRequest::End(end), None) => self.finish(SessionEvent::Ended(end)),
        }
    }

    /// From the display.
    pub fn show(&mut self, event: ShowEvent, now: Duration) {
        match (event, &mut self.sender) {
            (ShowEvent::Screen { width, height }, None) => match Grid::new(width, height) {
                Some(grid) => {
                    self.sender = Some(Sender::new(grid));
                    self.begin(now);
                }
                None => self.finish(SessionEvent::TooLarge),
            },
            (ShowEvent::TooLarge, None) => self.finish(SessionEvent::TooLarge),
            (ShowEvent::Drawn { area, scene }, Some(sender)) => sender.drawn(area, scene, now),
            (ShowEvent::Pointer { x, y }, Some(sender)) => sender.pointer(x, y),
            (ShowEvent::Took { count, missed }, _) => {
                if let Some(hands) = &mut self.hands {
                    hands.took(count, missed);
                }
            }
            (ShowEvent::HandHere(is_here), _) => {
                if let Some(hands) = &mut self.hands {
                    hands.hand_there(is_here);
                }
            }
            _ => {}
        }
    }

    fn begin(&mut self, now: Duration) {
        if !self.is_over
            && self.sender.is_some()
            && let Some(secret) = self.secret.take()
        {
            self.session = Some(Session::show(secret, self.random, now));
            self.events.push_back(SessionEvent::Works);
        }
    }

    /// There is no session yet, so there is nobody to say goodbye to.
    fn finish(&mut self, event: SessionEvent) {
        if self.session.is_none() && !self.is_over {
            self.is_over = true;
            self.events.push_back(event);
        }
    }

    /// From the other computer.
    pub fn arrived(&mut self, bytes: &[u8], now: Duration) {
        let (Some(session), Some(sender)) = (&mut self.session, &mut self.sender) else {
            return;
        };
        session.arrived(bytes);
        while let Some(message) = session.hear(now) {
            let mut makes_sense = sender.hear(&message, now).is_ok();
            if let (
                ToShown::Hand {
                    count,
                    picture,
                    hand,
                },
                Some(hands),
            ) = (message, &mut self.hands)
            {
                makes_sense = sender.has_sent(picture);
                if let Hand::Pointer { x, y, .. } = hand {
                    sender.point(x, y, now);
                }
                hands.arrived(count, picture, hand);
            }
            // Nobody can have seen or confirmed what never left.
            if !makes_sense {
                session.end(RemoteEnd::Fault, now);
            }
        }
    }

    pub fn line_is_gone(&mut self, now: Duration) {
        match &mut self.session {
            Some(session) => session.lost(now),
            None => self.finish(SessionEvent::Ended(RemoteEnd::Line)),
        }
    }

    /// One small step. Only while the connection is not behind, or it would send what is
    /// old by then. `copy` reads points of the screen, from the one with this number on.
    pub fn next(&mut self, now: Duration, copy: impl FnMut(usize, &mut [u32])) -> Next {
        let (Some(session), Some(sender)) = (&mut self.session, &mut self.sender) else {
            return Next::Nothing;
        };
        session.tick(now);
        if let Some(bytes) = session.next_bytes() {
            return self.leaves(bytes, now);
        }
        if !session.is_open() {
            return Next::Nothing;
        }
        // These do not wait until there is room for the picture.
        let said = self.hands.iter_mut().flat_map(Hands::says);
        said.for_each(|message| session.say(&message, now));
        if let Some(bytes) = session.next_bytes() {
            return self.leaves(bytes, now);
        }
        let message = match sender.next(now, copy) {
            Step::Say(message) => message,
            Step::Again => return Next::Again,
            Step::Nothing => return Next::Nothing,
        };
        if matches!(message, ToLooker::Picture { .. }) {
            self.pictures += 1;
        }
        session.say(&message, now);
        match session.next_bytes() {
            Some(bytes) => self.leaves(bytes, now),
            None => Next::Again,
        }
    }

    /// Everything counts, also what is no picture, because the other side counts it too.
    fn leaves(&mut self, bytes: Vec<u8>, now: Duration) -> Next {
        if let (Some(session), Some(sender)) = (&self.session, &mut self.sender) {
            sender.sent(session.sent(), now);
        }
        self.bytes += bytes.len() as u64;
        Next::Bytes(bytes)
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

    /// After the last message to `devices`, the cell ends.
    pub fn is_over(&self) -> bool {
        self.is_over && self.events.is_empty()
    }

    /// Whether what the other computer says can be read already.
    pub fn can_hear(&self) -> bool {
        self.session.is_some()
    }

    /// The next thing for the display that the person far away did, in its order. Only in a
    /// session with `What::Operate`, which `SessionRequest::Start` says. Ask only while the
    /// display reads.
    ///
    /// `copy` is the one of [`Showing::next`]. On a slow line, the tile below a new press can
    /// be new since a while and still wait for its turn. So whoever says `moved` has to look
    /// at the screen as it is now, and not only at what has left.
    pub fn next_request(
        &mut self,
        _now: Duration,
        copy: impl FnMut(usize, &mut [u32]),
    ) -> Option<ShowRequest> {
        let hands = self.hands.as_mut()?;
        let sender = self.sender.as_mut()?;
        if !self.session.as_ref().is_some_and(Session::is_open) {
            hands.end();
            return None;
        }
        sender.watch(copy);
        hands.next(sender)
    }

    /// How long [`Showing::next`] may wait after [`Next::Nothing`] if nothing happens.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let session = self.session.as_ref()?;
        let pointer = self.sender.as_ref().filter(|_| session.is_open());
        let pointer = pointer.and_then(|sender| sender.rest(now));
        [session.rest(now), pointer].into_iter().flatten().min()
    }

    /// Pictures and bytes that have left.
    pub fn sent(&self) -> (u32, u64) {
        (self.pictures, self.bytes)
    }
}

#[cfg(test)]
mod tests;
