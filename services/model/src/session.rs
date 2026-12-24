//! The conversation: takes requests, works in small steps and tells what
//! happened. Outlives the program that shows it.

use alloc::{string::String, vec::Vec};
use core::{mem, time::Duration};
use evolos_protocol::{End, ModelEvent, ModelRequest, Speed, parts};
use nr_token::flush_utf8;

use crate::engine::{BATCH, Engine};

/// An answer needs at least this much room to begin.
const SHORTEST_ANSWER: usize = 32;

/// Models sometimes repeat themselves without end. An answer also leaves half
/// of the room for the rest of the conversation.
const LONGEST_ANSWER: usize = 1024;

/// Longer questions never fit into the memory of the model.
const LONGEST_QUESTION: usize = 64 << 10;

enum Work {
    Waiting,
    Reading {
        tokens: Vec<u32>,
        done: usize,
    },
    Writing {
        /// The start of a letter whose rest comes with the next token.
        pending: Vec<u8>,
        tokens: u32,
        limit: u32,
        began: Duration,
    },
}

struct Message {
    user: bool,
    text: String,
    end: End,
}

pub struct Session<E> {
    engine: E,
    clock: fn() -> Duration,
    chat: u32,
    messages: Vec<Message>,
    /// The parts of a question so far.
    incoming: String,
    facts: String,
    work: Work,
    events: Vec<ModelEvent>,
}

impl<E: Engine> Session<E> {
    pub fn new(engine: E, clock: fn() -> Duration) -> Self {
        Session {
            engine,
            clock,
            chat: 0,
            messages: Vec::new(),
            incoming: String::new(),
            facts: String::new(),
            work: Work::Waiting,
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        mem::take(&mut self.events)
    }

    pub fn is_busy(&self) -> bool {
        !matches!(self.work, Work::Waiting)
    }

    /// A program connected and learns what was said before.
    pub fn connected(&mut self) {
        self.disconnected();
        for message in &self.messages {
            let mut rest = parts(&message.text).peekable();
            while let Some(part) = rest.next() {
                self.events.push(ModelEvent::History {
                    user: message.user,
                    text: part.into(),
                    last: rest.peek().is_none(),
                    end: message.end,
                });
            }
        }
        self.ready();
    }

    /// Nobody listens any more, so there is no reason to go on.
    pub fn disconnected(&mut self) {
        self.incoming.clear();
        self.facts.clear();
        self.work = Work::Waiting;
        self.events.clear();
    }

    fn ready(&mut self) {
        self.events.push(ModelEvent::Ready {
            name: self.engine.name().into(),
            chat: self.chat,
            left: self.left(),
        });
    }

    fn left(&self) -> u8 {
        let room = self.engine.room();
        if room <= SHORTEST_ANSWER {
            return 0;
        }
        (room * 100 / self.engine.size()).max(1) as u8
    }

    pub fn request(&mut self, request: ModelRequest) {
        match request {
            ModelRequest::Say { chat, text, last } => {
                if chat != self.chat || self.is_busy() {
                    return;
                }
                if self.incoming.len() + text.len() <= LONGEST_QUESTION {
                    self.incoming.push_str(&text);
                }
                if last {
                    let question = mem::take(&mut self.incoming);
                    self.ask(question);
                }
            }
            ModelRequest::View { .. } => {}
            ModelRequest::Facts { chat, text } => {
                if chat == self.chat
                    && !self.is_busy()
                    && self.facts.len() + text.len() <= LONGEST_QUESTION
                {
                    self.facts.push_str(&text);
                }
            }
            ModelRequest::Stop => {
                if self.is_busy() {
                    self.finish(End::Stopped);
                }
            }
            ModelRequest::NewChat { chat } => {
                self.disconnected();
                self.messages.clear();
                self.engine.reset();
                self.chat = chat;
                self.ready();
            }
        }
    }

    fn ask(&mut self, question: String) {
        let facts = mem::take(&mut self.facts);
        let tokens = self.engine.question(&(facts + &question));
        self.messages.push(Message {
            user: true,
            text: question,
            end: End::Finished,
        });
        self.messages.push(Message {
            user: false,
            text: String::new(),
            end: End::Stopped,
        });
        if tokens.len() + SHORTEST_ANSWER > self.engine.room() {
            self.finish(End::Full);
            return;
        }
        self.work = Work::Reading { tokens, done: 0 };
        self.tell_reading();
    }

    fn tell_reading(&mut self) {
        if let Work::Reading { tokens, done } = &self.work {
            self.events.push(ModelEvent::Reading {
                chat: self.chat,
                done: *done as u32,
                total: tokens.len() as u32,
            });
        }
    }

    /// Reads some tokens or writes one.
    pub fn step(&mut self) {
        match &mut self.work {
            Work::Waiting => {}
            Work::Reading { tokens, done } => {
                let end = tokens.len().min(*done + BATCH);
                self.engine.read(&tokens[*done..end]);
                *done = end;
                if end < tokens.len() {
                    self.tell_reading();
                } else {
                    let limit = (self.engine.room() / 2).clamp(SHORTEST_ANSWER, LONGEST_ANSWER);
                    self.work = Work::Writing {
                        pending: Vec::new(),
                        tokens: 0,
                        limit: limit as u32,
                        began: (self.clock)(),
                    };
                }
            }
            Work::Writing {
                pending,
                tokens,
                limit,
                ..
            } => {
                if tokens == limit {
                    return self.finish(End::TooLong);
                }
                let Some(bytes) = self.engine.write() else {
                    return self.finish(End::Finished);
                };
                *tokens += 1;
                pending.extend_from_slice(bytes);
                let mut text = String::new();
                flush_utf8(pending, &mut text);
                if text.is_empty() {
                    return;
                }
                if let Some(answer) = self.messages.last_mut() {
                    answer.text.push_str(&text);
                }
                self.events.push(ModelEvent::Text {
                    chat: self.chat,
                    text,
                });
            }
        }
    }

    fn finish(&mut self, end: End) {
        let speed = match mem::replace(&mut self.work, Work::Waiting) {
            Work::Writing { tokens, began, .. } => Speed {
                tokens,
                milliseconds: (self.clock)().saturating_sub(began).as_millis() as u32,
            },
            _ => Speed::default(),
        };
        if let Some(answer) = self.messages.last_mut() {
            answer.end = end;
        }
        self.events.push(ModelEvent::Done {
            chat: self.chat,
            end,
            left: self.left(),
            speed,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::MAX_TEXT;
    use std::collections::VecDeque;

    const ROOM: usize = 500;

    /// Has one token for each byte of a question and answers with a script.
    struct Script {
        used: usize,
        answer: VecDeque<&'static [u8]>,
    }

    impl Engine for Script {
        fn name(&self) -> &str {
            "script"
        }

        fn reset(&mut self) {
            self.used = 0;
        }

        fn question(&self, text: &str) -> Vec<u32> {
            text.bytes().map(u32::from).collect()
        }

        fn read(&mut self, tokens: &[u32]) {
            assert!((1..=BATCH).contains(&tokens.len()) && tokens.len() <= self.room());
            self.used += tokens.len();
        }

        fn write(&mut self) -> Option<&[u8]> {
            assert!(self.room() > 0);
            let bytes = self.answer.pop_front()?;
            self.used += 1;
            Some(bytes)
        }

        fn room(&self) -> usize {
            ROOM - self.used
        }

        fn size(&self) -> usize {
            ROOM
        }
    }

    fn session(answer: &[&'static [u8]]) -> Session<Script> {
        let engine = Script {
            used: 0,
            answer: answer.iter().copied().collect(),
        };
        let mut session = Session::new(engine, || Duration::ZERO);
        session.connected();
        session.take_events();
        session
    }

    fn say(session: &mut Session<Script>, text: &str) {
        let mut rest = parts(text).peekable();
        while let Some(part) = rest.next() {
            session.request(ModelRequest::Say {
                chat: session.chat,
                text: part.into(),
                last: rest.peek().is_none(),
            });
        }
    }

    fn work(session: &mut Session<Script>) -> Vec<ModelEvent> {
        while session.is_busy() {
            session.step();
        }
        session.take_events()
    }

    fn text(events: &[ModelEvent]) -> String {
        let part = |event: &ModelEvent| match event {
            ModelEvent::Text { text, .. } => text.clone(),
            _ => String::new(),
        };
        events.iter().map(part).collect()
    }

    fn end(events: &[ModelEvent]) -> (End, u8, u32) {
        match events.last() {
            Some(ModelEvent::Done {
                end, left, speed, ..
            }) => (*end, *left, speed.tokens),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_question_gets_an_answer() {
        let mut session = session(&[b"He", b"llo"]);
        say(&mut session, &"q".repeat(BATCH + 1));
        let events = work(&mut session);
        let reading = |done| ModelEvent::Reading {
            chat: 0,
            done,
            total: BATCH as u32 + 1,
        };
        assert_eq!(events[..2], [reading(0), reading(BATCH as u32)]);
        assert_eq!(text(&events), "Hello");
        assert_eq!(end(&events), (End::Finished, 86, 2));
    }

    #[test]
    fn facts_belong_to_one_question_and_stay_invisible() {
        let mut session = session(&[]);
        let facts = |chat| ModelRequest::Facts {
            chat,
            text: "facts: ".into(),
        };
        session.request(facts(1));
        say(&mut session, "x");
        assert_eq!(ROOM - 1, {
            work(&mut session);
            session.engine.room()
        });
        session.request(facts(0));
        say(&mut session, "x");
        work(&mut session);
        say(&mut session, "x");
        work(&mut session);
        assert_eq!(session.engine.room(), ROOM - 1 - 8 - 1);
        let texts: Vec<&str> = session.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["x", "", "x", "", "x", ""]);
    }

    #[test]
    fn several_facts_add_up_to_a_limit() {
        let mut session = session(&[]);
        for text in ["one, ".into(), "x".repeat(LONGEST_QUESTION), "two, ".into()] {
            session.request(ModelRequest::Facts { chat: 0, text });
        }
        assert_eq!(session.facts, "one, two, ");
    }

    #[test]
    fn letters_are_never_torn() {
        let mut session = session(&[b"\xF0\x9F", b"\x98\x80!", b"\xFF", b"ok", b"\xC3"]);
        say(&mut session, "x");
        assert_eq!(text(&work(&mut session)), "😀!ok");
    }

    #[test]
    fn stopping_keeps_what_was_said() {
        let mut session = session(&[b"one", b"two", b"three"]);
        session.request(ModelRequest::Stop);
        assert_eq!(session.take_events(), []);
        say(&mut session, "x");
        session.step();
        session.step();
        session.request(ModelRequest::Stop);
        assert!(!session.is_busy());
        let events = session.take_events();
        assert_eq!(end(&events).0, End::Stopped);
        session.connected();
        let history = |user, text: &str, end| ModelEvent::History {
            user,
            text: text.into(),
            last: true,
            end,
        };
        let events = session.take_events();
        let expected = [
            history(true, "x", End::Finished),
            history(false, "one", End::Stopped),
        ];
        assert_eq!(events[..2], expected);
        let ModelEvent::Ready { chat, left, .. } = events[2] else {
            panic!("{events:?}");
        };
        assert_eq!((chat, left), (0, 99));
    }

    #[test]
    fn long_history_comes_in_parts() {
        let mut session = session(&[]);
        let long = "ä".repeat(MAX_TEXT);
        say(&mut session, &long);
        assert_eq!(end(&session.take_events()).0, End::Full);
        session.connected();
        let mut all = String::new();
        for event in session.take_events() {
            if let ModelEvent::History {
                user: true, text, ..
            } = event
            {
                assert!(text.len() <= MAX_TEXT);
                all.push_str(&text);
            }
        }
        assert_eq!(all, long);
    }

    #[test]
    fn a_lost_connection_ends_the_work() {
        let mut session = session(&[b"a", b"b"]);
        say(&mut session, "x");
        session.step();
        session.step();
        session.disconnected();
        assert!(!session.is_busy());
        assert_eq!(session.take_events(), []);
        session.step();
        assert_eq!(session.take_events(), []);
    }

    #[test]
    fn a_new_chat_forgets_everything() {
        let mut session = session(&[b"a", b"b"]);
        say(&mut session, "x");
        session.step();
        session.request(ModelRequest::NewChat { chat: 5 });
        let ready = ModelEvent::Ready {
            name: "script".into(),
            chat: 5,
            left: 100,
        };
        assert_eq!(session.take_events(), std::slice::from_ref(&ready));
        assert_eq!(session.engine.room(), ROOM);
        session.connected();
        assert_eq!(session.take_events(), [ready]);
        session.request(ModelRequest::Say {
            chat: 4,
            text: "late".into(),
            last: true,
        });
        assert!(!session.is_busy());
    }

    #[test]
    fn a_question_that_does_not_fit_is_refused() {
        let mut session = session(&[b"a"]);
        say(&mut session, &"q".repeat(ROOM - SHORTEST_ANSWER + 1));
        assert_eq!(end(&work(&mut session)).0, End::Full);
        assert_eq!(session.engine.room(), ROOM, "nothing was read");
        say(&mut session, &"q".repeat(LONGEST_QUESTION * 2));
        assert_eq!(end(&work(&mut session)).0, End::Full);
    }

    #[test]
    fn an_endless_answer_leaves_room_for_more_questions() {
        let mut session = session(&[b"a".as_slice(); ROOM]);
        say(&mut session, "question");
        let events = work(&mut session);
        assert_eq!(end(&events), (End::TooLong, 49, (ROOM as u32 - 8) / 2));
        for _ in 0..3 {
            say(&mut session, "question");
            assert_eq!(end(&work(&mut session)).0, End::TooLong);
        }
        say(&mut session, "question");
        assert_eq!(end(&work(&mut session)), (End::Full, 0, 0));
    }

    #[test]
    fn a_second_question_waits_for_its_turn() {
        let mut session = session(&[b"a"]);
        say(&mut session, "one");
        say(&mut session, "two");
        work(&mut session);
        assert_eq!(session.messages.len(), 2);
    }
}
