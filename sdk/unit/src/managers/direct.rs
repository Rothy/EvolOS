//! Calls from one EvolOS of the unit to another one, with one question and its
//! answer. What they say is in [`crate::direct`].
//!
//! Such a connection never becomes a line of the unit: it has a state of its own, so
//! nothing that looks for a [`State::Open`] finds it, and it never carries the list.
//!
//! After a yes to a session, the connection is passed on. From then on, others carry
//! its bytes, and this side only knows that it is there.

use super::{places::is_member, *};
use crate::{direct::MOST_PLACES, direct::NoPlace};

/// The number of a call, and what has to happen for it.
pub type Called<T> = (u32, Vec<Act<T>>);

/// The first byte of such a connection.
pub(super) const DIRECT: u8 = 3;
/// At the same time, from here.
const MOST_CALLS: usize = 4;
/// Of the caller, after [`Answer::Asks`]. The card there is open for a minute.
const AGREEING: Duration = Duration::from_secs(70);
/// Of the other side, from the question to the last answer. It is longer, so that
/// the caller ends it.
const HOLDING: Duration = Duration::from_secs(80);
/// Whoever is there and does not listen says so within this time. The network gives
/// up on somebody who is not there later.
const AT_ONCE: Duration = Duration::from_secs(2);
/// After the end of a session, for the goodbye on a connection that was passed on.
const GOODBYE: Duration = Duration::from_secs(2);

pub(super) enum Direct {
    Asking(Asking),
    Asked(Asked),
    Passed(Passed),
}

/// This side calls.
pub(super) struct Asking {
    /// Stays the same if another address is tried.
    number: u32,
    to: PublicKey,
    question: Vec<u8>,
    /// Where it was not tried yet, the best one last. The question is sent only
    /// once, so after that nothing is tried any more.
    places: Vec<SocketAddr>,
    stage: Stage,
    /// Somebody was there and did not want to talk.
    is_refused: bool,
    /// The answer can still be that somebody has to agree first. It counts once, and
    /// only for an order or a session: whoever waits keeps one of the few places for
    /// calls.
    can_ask: bool,
    /// It asks for a session, so after a yes the connection stays.
    is_session: bool,
    until: Duration,
}

enum Stage {
    Opening,
    Calling(Box<Call>),
    /// The other side has the question, or will in a moment.
    Waiting(Secured),
}

/// Another manager calls.
pub(super) struct Asked {
    secured: Secured,
    turn: Turn,
    /// See [`Asking::is_session`].
    is_session: bool,
    until: Duration,
}

/// The connection of a session. The small cells of both sides use it.
pub(super) struct Passed {
    /// Of the call or the question that led to it.
    number: u32,
    other: PublicKey,
    /// Both are not in the same unit any more, and somebody was told.
    is_stranger: bool,
    /// `None` as long as the session goes on.
    until: Option<Duration>,
}

#[derive(PartialEq, Eq)]
enum Turn {
    Question,
    Answer,
    /// All is said, and the caller ends the connection. If this side did it, the
    /// network would drop what is still on its way.
    Over,
}

impl Direct {
    /// `None`: only somebody else ends it.
    pub fn ends(&self, since: Duration) -> Option<Duration> {
        let ends = match self {
            // The other address needs some of the time too.
            Direct::Asking(asking) if !asking.places.is_empty() => {
                asking.until.min(since + GREETING / MOST_PLACES as u32)
            }
            Direct::Asking(asking) => asking.until,
            Direct::Asked(asked) => asked.until,
            Direct::Passed(passed) => return passed.until,
        };
        Some(ends)
    }

    fn other(&self) -> PublicKey {
        match self {
            Direct::Asking(asking) => asking.to,
            Direct::Asked(asked) => asked.secured.other,
            Direct::Passed(passed) => passed.other,
        }
    }
}

impl Line {
    pub(super) fn is_direct(&self) -> bool {
        matches!(self.state, State::Direct(_))
    }

    pub(super) fn is_passed(&self) -> bool {
        matches!(&self.state, State::Direct(direct) if matches!(**direct, Direct::Passed(_)))
    }
}

impl<P: Part> Managers<P> {
    /// Calls this manager of the unit directly, also if neither of both is the
    /// active one. The number comes back with each [`Act::Answered`], and one of
    /// them is the last one, whatever happens. If four calls are on their way
    /// already, or if the network has no room for one more, it says
    /// [`RemoteRefusal::NotNow`] at once.
    pub fn call(
        &mut self,
        to: PublicKey,
        call: &Question,
        me: &Identity,
        now: Duration,
    ) -> Result<Called<P::Told>, NoPlace> {
        let mut places: Vec<SocketAddr> = self.places_of(to).iter().rev().copied().collect();
        let first = places.pop().filter(|_| to.0 != *me.public());
        let first = first.ok_or(NoPlace)?;
        let number = self.number();
        let is_own =
            |line: &&Line| line.is_direct() && !line.is_passed() && line.id < FIRST_ACCEPTED;
        let has_room =
            self.lines.iter().filter(is_own).count() < MOST_CALLS && self.lines.len() < MOST_LINES;
        if !self.has_network {
            self.finish(number, to, Err(RemoteRefusal::Unreachable));
        } else if !has_room {
            self.finish(number, to, Err(RemoteRefusal::NotNow));
        } else {
            let asking = Asking {
                number,
                to,
                question: postcard::to_allocvec(call).expect("a call can always be written"),
                places,
                stage: Stage::Opening,
                is_refused: false,
                can_ask: matches!(call, Question::Order(_) | Question::Open { .. }),
                is_session: matches!(call, Question::Open { .. }),
                until: now + GREETING,
            };
            self.open_with(first, State::Direct(Direct::Asking(asking).into()), now);
        }
        Ok((number, self.acts()))
    }

    fn finish(&mut self, id: u32, from: PublicKey, answer: Result<Answer, RemoteRefusal>) {
        self.acts.push(Act::Answered { id, from, answer });
    }

    /// Answers the [`Act::Asked`] with this number. After the last answer, the call
    /// is over as soon as the other side has it, see [`Answer::is_last`]. After an
    /// [`Answer::Yes`] to a session, the connection is passed on, and [`Act::Over`] tells
    /// of its end. A number that nobody waits for does nothing.
    pub fn answer(&mut self, id: u32, answer: &Answer, now: Duration) -> Vec<Act<P::Told>> {
        let line = self.lines.iter_mut().find(|line| line.id == id);
        let asked = line.and_then(|line| match &mut line.state {
            State::Direct(direct) => match &mut **direct {
                Direct::Asked(asked) if asked.turn == Turn::Answer => Some(asked),
                _ => None,
            },
            _ => None,
        });
        let mut session = None;
        let message = asked.map(|asked| {
            session = (asked.is_session && *answer == Answer::Yes).then_some(asked.secured.other);
            asked.answer(answer, now)
        });
        self.send(id, message);
        if let Some(other) = session {
            self.pass(id, id, other);
        }
        self.acts()
    }

    /// From now on, the small cell of a session has this connection.
    fn pass(&mut self, id: u32, number: u32, other: PublicKey) {
        self.network(UnitConnectionRequest::Pass { id });
        let passed = Passed {
            number,
            other,
            is_stranger: false,
            until: None,
        };
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            line.received.clear();
            line.state = State::Direct(Direct::Passed(passed).into());
        }
    }

    /// Ends the [`Managers::call`] with this number, or the connection that came of it or
    /// of the [`Act::Asked`] with this number. A question that waits for its answer here
    /// stays. After it, nothing more is said about a call. With `has_goodbye`, a
    /// connection that was passed on ends in two seconds at the latest, so that the last
    /// words still arrive, and [`Act::Over`] comes. Otherwise it ends at once.
    pub fn end_call(&mut self, number: u32, has_goodbye: bool, now: Duration) -> Vec<Act<P::Told>> {
        let line = self.lines.iter_mut().find(|line| match &line.state {
            State::Direct(direct) => match &**direct {
                Direct::Asking(asking) => asking.number == number,
                Direct::Passed(passed) => passed.number == number,
                Direct::Asked(_) => false,
            },
            _ => false,
        });
        if let Some(line) = line {
            let id = line.id;
            let fades = match &mut line.state {
                State::Direct(direct) => has_goodbye && direct.fades(now),
                _ => false,
            };
            if !fades {
                self.close(id);
            }
        }
        self.acts()
    }

    /// The network has reached the other side.
    pub(super) fn direct_opened(&mut self, id: u32, part: &mut P, me: &Identity, now: Duration) {
        let Some(at) = self.lines.iter().position(|line| line.id == id) else {
            return;
        };
        let State::Direct(direct) = &mut self.lines[at].state else {
            return;
        };
        let Direct::Asking(asking) = &mut **direct else {
            return;
        };
        match Call::new(me, &asking.to.0, self.random) {
            Ok((call, first)) => {
                asking.stage = Stage::Calling(call.into());
                self.send(id, [frame(&[&[DIRECT], &first[..]].concat())]);
            }
            Err(_) => self.break_off(at, part, now),
        }
    }

    /// A manager of the unit has called and proved who it is, but it can still be an
    /// old call that somebody repeats.
    pub(super) fn direct_called(&mut self, id: u32, secured: Secured, now: Duration) {
        let asked = Asked {
            secured,
            turn: Turn::Question,
            is_session: false,
            until: now + GREETING,
        };
        self.set(id, State::Direct(Direct::Asked(asked).into()));
    }

    /// The next message on such a connection.
    pub(super) fn direct(
        &mut self,
        id: u32,
        mut direct: Box<Direct>,
        message: &[u8],
        part: &P,
        now: Duration,
    ) -> bool {
        let is_fine = match &mut *direct {
            Direct::Asking(asking) => match core::mem::replace(&mut asking.stage, Stage::Opening) {
                Stage::Opening => false,
                Stage::Calling(call) => self.direct_answered(id, asking, *call, message, part),
                Stage::Waiting(mut secured) => {
                    let answer = read::<Answer>(&mut secured, message).flatten();
                    asking.stage = Stage::Waiting(secured);
                    let is_next = |it: &Answer| it.is_last() || asking.can_ask;
                    if let Some(answer) = answer.filter(is_next) {
                        return self.take_answer(id, direct, answer, now);
                    }
                    false
                }
            },
            Direct::Asked(asked) if asked.turn == Turn::Question => {
                self.hear_question(id, asked, message, part, now)
            }
            Direct::Asked(_) => false,
            // It came before the network knew who has it now, and nobody waits for it:
            // the one that called speaks first.
            Direct::Passed(_) => true,
        };
        self.set(id, State::Direct(direct));
        is_fine
    }

    /// The other side proves who it is and gets the question.
    fn direct_answered(
        &mut self,
        id: u32,
        asking: &mut Asking,
        call: Call,
        message: &[u8],
        part: &P,
    ) -> bool {
        let second = <&[u8; SECOND]>::try_from(message).ok();
        let Some(Ok(connection)) = second.map(|second| call.answered(second)) else {
            return false;
        };
        self.is_there(id, asking.to, part);
        self.has_called(asking.to);
        asking.places.clear();
        let mut secured = Secured::new(connection, asking.to);
        self.send(id, [secured.encrypt(&asking.question)]);
        asking.stage = Stage::Waiting(secured);
        true
    }

    fn take_answer(
        &mut self,
        id: u32,
        mut direct: Box<Direct>,
        answer: Answer,
        now: Duration,
    ) -> bool {
        let Direct::Asking(asking) = &mut *direct else {
            return false;
        };
        let (number, to) = (asking.number, asking.to);
        if asking.is_session && answer == Answer::Yes {
            self.pass(id, number, to);
        } else if answer.is_last() {
            self.close(id);
        } else {
            asking.can_ask = false;
            asking.until = now + AGREEING;
            self.set(id, State::Direct(direct));
        }
        self.finish(number, to, Ok(answer));
        true
    }

    fn hear_question(
        &mut self,
        id: u32,
        asked: &mut Asked,
        message: &[u8],
        part: &P,
        now: Duration,
    ) -> bool {
        let from = asked.secured.other;
        let Some(question) = read(&mut asked.secured, message) else {
            return false;
        };
        // The unit can have ended since the first message.
        if !is_member(part, from) {
            return false;
        }
        self.is_there(id, from, part);
        self.has_called(from);
        match question {
            Some(call) => {
                asked.turn = Turn::Answer;
                asked.is_session = matches!(call, Question::Open { .. });
                asked.until = now + HOLDING;
                self.acts.push(Act::Asked { id, from, call });
            }
            None => {
                let answer = Answer::Refused(RemoteRefusal::TooOld);
                self.send(id, [asked.answer(&answer, now)]);
            }
        }
        true
    }

    /// Its connection is gone already.
    pub(super) fn direct_ended(
        &mut self,
        line: (u32, Duration),
        mut direct: Box<Direct>,
        why: JoinProblem,
        now: Duration,
    ) {
        let (id, since) = line;
        let asking = match &mut *direct {
            Direct::Asking(asking) => asking,
            Direct::Asked(asked) => {
                if asked.turn == Turn::Answer {
                    self.acts.push(Act::Gone { id });
                }
                return;
            }
            Direct::Passed(passed) => {
                let (id, why) = (passed.number, RemoteEnd::Line);
                self.acts.push(Act::Over { id, why });
                return;
            }
        };
        let is_closed = why == JoinProblem::Stopped && self.has_network;
        asking.is_refused |= is_closed
            && match asking.stage {
                Stage::Opening => now < since + AT_ONCE,
                Stage::Calling(_) => true,
                // A new one, and nobody knows what it still did.
                Stage::Waiting(_) => false,
            };
        if self.has_network
            && now < asking.until
            && let Some(next) = asking.places.pop()
        {
            asking.stage = Stage::Opening;
            self.open_with(next, State::Direct(direct), now);
            return;
        }
        let (number, to) = (asking.number, asking.to);
        // One that has answered before is not too old. It is only starting again.
        let is_too_old = asking.is_refused
            && !self.knows_calls(to)
            && self.lines.iter().any(|line| line.other() == Some(to));
        let problem = match is_too_old {
            true => RemoteRefusal::TooOld,
            false => RemoteRefusal::Unreachable,
        };
        self.finish(number, to, Err(problem));
    }

    /// Whoever is not in the unit any more gets no answer and no question, whatever
    /// the reason is: somebody removed it, or this EvolOS has left. In a session, both
    /// sides can still say goodbye.
    pub(super) fn settle_calls(&mut self, part: &P, now: Duration) {
        self.forget_strangers(part);
        for line in &mut self.lines {
            if let State::Direct(direct) = &mut line.state
                && let Direct::Passed(passed) = &mut **direct
                && !is_member(part, passed.other)
                && !core::mem::replace(&mut passed.is_stranger, true)
            {
                let (id, why) = (passed.number, RemoteEnd::Unit);
                self.acts.push(Act::Over { id, why });
                direct.fades(now);
            }
        }
        let is_over = |line: &mut Line| match &line.state {
            State::Direct(direct) => !line.is_passed() && !is_member(part, direct.other()),
            _ => false,
        };
        let over: Vec<Line> = self.lines.extract_if(.., is_over).collect();
        for line in over {
            self.network(UnitConnectionRequest::Close { id: line.id });
            if let State::Direct(mut direct) = line.state {
                if let Direct::Asking(asking) = &mut *direct {
                    asking.places.clear();
                }
                let why = JoinProblem::Unreachable;
                self.direct_ended((line.id, line.since), direct, why, now);
            }
        }
    }
}

impl Direct {
    /// A connection that was passed on ends soon now. False if it is none.
    fn fades(&mut self, now: Duration) -> bool {
        let Direct::Passed(passed) = self else {
            return false;
        };
        passed.until.get_or_insert(now + GOODBYE);
        true
    }
}

impl Asked {
    /// Returns the bytes for the network.
    fn answer(&mut self, answer: &Answer, now: Duration) -> Vec<u8> {
        if answer.is_last() {
            self.turn = Turn::Over;
            self.until = now + GREETING;
        }
        let plain = postcard::to_allocvec(answer).expect("an answer can always be written");
        self.secured.encrypt(&plain)
    }
}

/// `None` if it was changed on its way, and `Some(None)` if only a newer EvolOS
/// understands it. All of it has to fit: a line of the unit looks the same to somebody
/// in between, and what it says must never count as an order.
fn read<T: serde::de::DeserializeOwned>(
    secured: &mut Secured,
    message: &[u8],
) -> Option<Option<T>> {
    let plain = secured.decrypt(message)?;
    let read = postcard::take_from_bytes(&plain).ok();
    Some(read.and_then(|(it, rest)| rest.is_empty().then_some(it)))
}

#[cfg(test)]
mod tests;
