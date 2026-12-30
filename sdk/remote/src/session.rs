//! What is the same on both sides of a session: how it begins, that nobody falls silent,
//! and how it ends. Each side has one of these, and gives it the bytes and the time.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_protocol::{RemoteEnd, RemoteSecret};
use evolos_secure::{Error, Random};
use serde::{Serialize, de::DeserializeOwned};

use crate::{ALIVE, Heard, SILENCE, Talk, ToLooker, ToShown};

/// So long the goodbye may take to leave. Whoever asked for the end waits for a second.
const GOODBYE: Duration = Duration::from_millis(500);

/// What both sides can say.
pub trait Message: Serialize + DeserializeOwned {
    fn alive() -> Self;
    fn bye(end: RemoteEnd) -> Self;
    /// The reason, if this is a goodbye.
    fn end(&self) -> Option<&RemoteEnd>;
}

impl Message for ToLooker {
    fn alive() -> Self {
        ToLooker::Alive
    }

    fn bye(end: RemoteEnd) -> Self {
        ToLooker::Bye(end)
    }

    fn end(&self) -> Option<&RemoteEnd> {
        match self {
            ToLooker::Bye(end) => Some(end),
            _ => None,
        }
    }
}

impl Message for ToShown {
    fn alive() -> Self {
        ToShown::Alive
    }

    fn bye(end: RemoteEnd) -> Self {
        ToShown::Bye(end)
    }

    fn end(&self) -> Option<&RemoteEnd> {
        match self {
            ToShown::Bye(end) => Some(end),
            _ => None,
        }
    }
}

enum Stage {
    /// The other side has not proved yet that it knows the secret.
    Greeting,
    Open,
    /// For this reason. By this time, the goodbye has left or never will.
    Ending(RemoteEnd, Duration),
    Over,
}

/// [`Session::look`] at the one that looks, [`Session::show`] at the one that is shown.
pub struct Session<Out, In> {
    talk: Talk<Out, In>,
    stage: Stage,
    /// Whole records, in their order.
    leaving: VecDeque<Vec<u8>>,
    /// When the last message came, and when one was said here.
    heard: Duration,
    said: Duration,
}

impl Session<ToShown, ToLooker> {
    /// Speaks at once.
    pub fn look(secret: &RemoteSecret, random: Random, now: Duration) -> Result<Self, Error> {
        let (talk, first) = Talk::look(secret, random)?;
        let mut session = Session::new(talk, now);
        session.leaving.push_back(first);
        Ok(session)
    }
}

impl Session<ToLooker, ToShown> {
    /// Waits for the other side.
    pub fn show(secret: RemoteSecret, random: Random, now: Duration) -> Self {
        Session::new(Talk::show(secret, random), now)
    }
}

impl<Out: Message, In: Message> Session<Out, In> {
    fn new(talk: Talk<Out, In>, now: Duration) -> Self {
        Session {
            talk,
            stage: Stage::Greeting,
            leaving: VecDeque::new(),
            heard: now,
            said: now,
        }
    }

    /// Whether both sides can talk now.
    pub fn is_open(&self) -> bool {
        matches!(self.stage, Stage::Open)
    }

    /// Bytes from the other side. Then ask [`Session::hear`] until it has nothing more.
    pub fn arrived(&mut self, bytes: &[u8]) {
        if !self.is_ending() {
            self.talk.arrived(bytes);
        }
    }

    /// The next message. What both sides have in common is already done here: it answers
    /// the greeting, skips what only a newer EvolOS knows, and ends the session after a
    /// goodbye or anything that makes no sense.
    pub fn hear(&mut self, now: Duration) -> Option<In> {
        while !self.is_ending() {
            match self.talk.hear() {
                Ok(None) => return None,
                Ok(Some(Heard::Open(answer))) => {
                    self.stage = Stage::Open;
                    if !answer.is_empty() {
                        self.leaving.push_back(answer);
                    }
                    (self.heard, self.said) = (now, now);
                }
                Ok(Some(Heard::Unknown)) => self.heard = now,
                Ok(Some(Heard::Message(message))) => {
                    self.heard = now;
                    let Some(end) = message.end() else {
                        return Some(message);
                    };
                    self.ends(end.clone().heard(), now);
                }
                Err(_) => self.end(RemoteEnd::Fault, now),
            }
        }
        None
    }

    /// Only while it is open. Everything else is too early or too late, and is dropped.
    pub fn say(&mut self, message: &Out, now: Duration) {
        if !self.is_open() {
            return;
        }
        match self.talk.write(message) {
            Ok(bytes) => {
                self.leaving.push_back(bytes);
                self.said = now;
            }
            Err(_) => self.ends(RemoteEnd::Fault, now),
        }
    }

    /// Says something before the other side takes this one for gone, and notices if the
    /// other side is gone.
    pub fn tick(&mut self, now: Duration) {
        if self.is_ending() {
            return;
        }
        if now.saturating_sub(self.heard) >= SILENCE {
            self.end(RemoteEnd::Line, now);
        } else if self.is_silent(now) {
            self.say(&Out::alive(), now);
        }
    }

    /// While something still waits to leave, more would not help.
    fn is_silent(&self, now: Duration) -> bool {
        self.is_open() && self.leaving.is_empty() && now.saturating_sub(self.said) >= ALIVE
    }

    /// The next bytes for the other side, one whole record.
    pub fn next_bytes(&mut self) -> Option<Vec<u8>> {
        self.leaving.pop_front()
    }

    /// Ends it from here, with a goodbye if the other side can understand one.
    pub fn end(&mut self, end: RemoteEnd, now: Duration) {
        self.say(&Out::bye(end.clone()), now);
        self.ends(end, now);
    }

    /// The connection is gone, so nothing can leave any more, and nobody waits for it.
    pub fn lost(&mut self, now: Duration) {
        self.ends(RemoteEnd::Line, now);
        self.leaving.clear();
        if let Stage::Ending(_, limit) = &mut self.stage {
            *limit = now;
        }
    }

    /// Only the first reason counts.
    fn ends(&mut self, end: RemoteEnd, now: Duration) {
        if !self.is_ending() {
            self.stage = Stage::Ending(end, now + GOODBYE);
        }
    }

    fn is_ending(&self) -> bool {
        matches!(self.stage, Stage::Ending(..) | Stage::Over)
    }

    /// Why it is over. It says so once, as soon as the goodbye has left. `is_behind`: the
    /// connection has not taken everything yet that came from [`Session::next_bytes`].
    pub fn ended(&mut self, is_behind: bool, now: Duration) -> Option<RemoteEnd> {
        let Stage::Ending(end, limit) = &self.stage else {
            return None;
        };
        if (is_behind || !self.leaving.is_empty()) && now < *limit {
            return None;
        }
        let end = end.clone();
        self.stage = Stage::Over;
        self.leaving.clear();
        Some(end)
    }

    /// Until then, nothing has to be done if nothing happens.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let next = match &self.stage {
            Stage::Greeting => self.heard + SILENCE,
            Stage::Open => (self.heard + SILENCE).min(self.said + ALIVE),
            Stage::Ending(_, limit) => *limit,
            Stage::Over => return None,
        };
        Some(next.saturating_sub(now))
    }

    /// See [`Talk::received`].
    pub fn received(&self) -> u32 {
        self.talk.received()
    }

    /// See [`Talk::sent`]. It counts what [`Session::next_bytes`] still has as well.
    pub fn sent(&self) -> u32 {
        self.talk.sent()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::MAX_UNIT_NAME;

    type Looker = Session<ToShown, ToLooker>;
    type Shown = Session<ToLooker, ToShown>;

    fn random(bytes: &mut [u8]) -> bool {
        getrandom::fill(bytes).is_ok()
    }

    fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn new(looks_with: u8) -> (Looker, Shown) {
        let looker = Session::look(&RemoteSecret([looks_with; 32]), random, at(0)).unwrap();
        (looker, Session::show(RemoteSecret([5; 32]), random, at(0)))
    }

    /// Everything that one side has to say arrives at the other one.
    fn pass<A: Message, B: Message>(
        from: &mut Session<A, B>,
        to: &mut Session<B, A>,
        now: Duration,
    ) -> Vec<A> {
        let mut heard = Vec::new();
        while let Some(bytes) = from.next_bytes() {
            to.arrived(&bytes);
            heard.extend(core::iter::from_fn(|| to.hear(now)));
        }
        heard
    }

    fn open() -> (Looker, Shown) {
        let (mut looker, mut shown) = new(5);
        shown.say(&ToLooker::Alive, at(1));
        assert!(shown.next_bytes().is_none(), "it is too early");
        assert_eq!(pass(&mut looker, &mut shown, at(1)), []);
        assert!(shown.is_open() && !looker.is_open());
        assert_eq!(pass(&mut shown, &mut looker, at(1)), []);
        assert!(looker.is_open());
        (looker, shown)
    }

    #[test]
    fn whoever_is_quiet_still_says_that_it_is_alive() {
        let (mut looker, mut shown) = open();
        for second in 2..100 {
            for side in 0..2 {
                looker.tick(at(second));
                shown.tick(at(second));
                if side == 0 {
                    pass(&mut looker, &mut shown, at(second));
                } else {
                    pass(&mut shown, &mut looker, at(second));
                }
            }
            assert!(looker.is_open() && shown.is_open(), "{second}");
        }
        assert!(shown.sent() > 40 * 20, "{}", shown.sent());
        assert_eq!(looker.received(), shown.sent());
        // Nothing piles up if the connection takes nothing.
        for second in 100..105 {
            shown.tick(at(second));
        }
        assert!(shown.next_bytes().is_some() && shown.next_bytes().is_none());
    }

    #[test]
    fn silence_ends_it_before_and_after_the_beginning() {
        let (mut looker, _) = new(5);
        assert_eq!(looker.rest(at(1)), Some(at(9)));
        looker.tick(at(9));
        assert_eq!(looker.ended(true, at(9)), None);
        looker.tick(at(10));
        looker.next_bytes();
        assert_eq!(looker.ended(false, at(10)), Some(RemoteEnd::Line));

        let (mut looker, mut shown) = open();
        shown.say(&ToLooker::Alive, at(3));
        let bytes = shown.next_bytes().unwrap();
        // Half a message is none.
        looker.arrived(&bytes[..9]);
        assert_eq!(looker.hear(at(10)), None);
        looker.tick(at(11));
        assert!(!looker.is_open());
    }

    #[test]
    fn the_other_side_hears_why_it_ended() {
        let (mut looker, mut shown) = open();
        shown.say(&ToLooker::Alive, at(2));
        shown.end(RemoteEnd::Choice, at(2));
        shown.end(RemoteEnd::Fault, at(2));
        assert_eq!(shown.ended(false, at(2)), None, "the goodbye is still here");
        assert_eq!(pass(&mut shown, &mut looker, at(2)), [ToLooker::Alive]);
        assert_eq!(shown.ended(true, at(2)), None);
        assert_eq!(shown.ended(false, at(2)), Some(RemoteEnd::Choice));
        assert_eq!(shown.ended(false, at(2)), None, "once");
        assert_eq!(looker.ended(false, at(2)), Some(RemoteEnd::Choice));
        assert!(looker.next_bytes().is_none(), "no goodbye after a goodbye");
        for side in [looker.rest(at(2)), shown.rest(at(2))] {
            assert_eq!(side, None);
        }
        looker.arrived(&[0xFF; 40]);
        looker.say(&ToShown::Alive, at(3));
        looker.tick(at(90));
        assert!(looker.hear(at(90)).is_none() && looker.next_bytes().is_none());
    }

    #[test]
    fn a_goodbye_that_cannot_leave_does_not_hold_anybody() {
        let (_, mut shown) = open();
        shown.end(RemoteEnd::StoppedThere, at(2));
        let limit = at(2) + shown.rest(at(2)).unwrap();
        assert!(limit < at(3));
        assert_eq!(shown.ended(true, limit), Some(RemoteEnd::StoppedThere));
    }

    #[test]
    fn a_line_that_ends_leaves_nothing_behind() {
        let (mut looker, mut shown) = open();
        shown.say(&ToLooker::Alive, at(2));
        shown.lost(at(2));
        assert!(shown.next_bytes().is_none());
        assert_eq!(shown.ended(true, at(2)), Some(RemoteEnd::Line));
        // What it said before counts more.
        shown = open().1;
        shown.end(RemoteEnd::Unit, at(2));
        shown.lost(at(2));
        assert_eq!(shown.ended(false, at(2)), Some(RemoteEnd::Unit));
        looker.lost(at(2));
        assert_eq!(looker.ended(false, at(2)), Some(RemoteEnd::Line));
    }

    #[test]
    fn whatever_makes_no_sense_ends_it() {
        let (mut looker, mut shown) = open();
        looker.arrived(&[0, 20]);
        looker.arrived(&[7; 20]);
        assert_eq!(looker.hear(at(2)), None);
        assert_eq!(looker.ended(false, at(2)), Some(RemoteEnd::Fault));
        shown.arrived(&[0xFF; 2]);
        assert_eq!(shown.hear(at(2)), None);
        assert_eq!(shown.ended(false, at(2)), Some(RemoteEnd::Fault));
        // Somebody without the secret.
        let (mut looker, mut shown) = new(6);
        pass(&mut looker, &mut shown, at(1));
        assert_eq!(shown.ended(false, at(1)), Some(RemoteEnd::Fault));
        assert!(!shown.is_open() && shown.next_bytes().is_none());
    }

    #[test]
    fn a_name_in_a_goodbye_is_cut() {
        let (mut looker, mut shown) = open();
        let name = "x\n".repeat(5000);
        shown.end(RemoteEnd::Replaced(name), at(2));
        pass(&mut shown, &mut looker, at(2));
        let short = "x".repeat(MAX_UNIT_NAME);
        let end = Some(RemoteEnd::Replaced(short));
        assert_eq!(looker.ended(false, at(2)), end);
    }
}
