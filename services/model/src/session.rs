//! The conversation: takes requests, works in small steps and tells what
//! happened. Outlives the program that shows it.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{mem, time::Duration};
use evolos_actions::tree::is_question;
use evolos_protocol::{End, ModelEvent, ModelRequest, Speed, parts};
use evolos_views::{Choice, Form, Guide, INSTRUCTIONS, NOTHING, Offers, Rules};
use nr_token::flush_utf8;

use crate::engine::{BATCH, Climbed, Engine};

/// An answer needs at least this much room to begin.
const SHORTEST_ANSWER: usize = 32;

/// Models sometimes repeat themselves without end. An answer also leaves half
/// of the room for the rest of the conversation.
const LONGEST_ANSWER: usize = 1024;

/// Tokens of the description of a view, and how many have to fit at least.
const LONGEST_VIEW: usize = 1500;
const SHORTEST_VIEW: usize = 300;

/// Longer questions never fit into the memory of the model.
const LONGEST_QUESTION: usize = 64 << 10;

enum Work {
    Waiting,
    Reading {
        tokens: Vec<u32>,
        done: usize,
        then: Then,
    },
    Writing {
        /// The start of a letter whose rest comes with the next token.
        pending: Vec<u8>,
        tokens: u32,
        limit: u32,
        began: Duration,
    },
}

/// What comes after reading.
enum Then {
    Write,
    /// If it is no order, it asks the short questions about this text, or reads the words and
    /// answers them.
    ActOrRead {
        climbs: Option<String>,
        words: Vec<u32>,
    },
    /// The same, one short question after the other.
    Climb {
        words: Vec<u32>,
    },
}

/// The description of a view does not stay in the conversation. It would fill
/// it, and whoever changes a view sends its description again.
struct View {
    /// The room before it.
    room: usize,
    /// What was read for it. The next view begins with the same.
    read: Vec<u32>,
    /// Only while it is written.
    rules: Option<Box<dyn Rules>>,
}

/// A small model chooses better if it sees no fields yet, and then fills in
/// better if it sees only the ones it needs.
struct Choosing {
    offers: Offers,
    wish: String,
    /// Nobody sees it, unless it is the last word.
    answer: String,
}

struct Message {
    user: bool,
    text: String,
    end: End,
    is_view: bool,
}

pub struct Session<E> {
    engine: E,
    clock: fn() -> Duration,
    chat: u32,
    messages: Vec<Message>,
    /// The parts of a question so far.
    incoming: String,
    facts: String,
    /// The ready-made views to choose from, as text.
    form: String,
    wants_view: bool,
    wants_words: bool,
    view: Option<View>,
    choosing: Option<Choosing>,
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
            form: String::new(),
            wants_view: false,
            wants_words: false,
            view: None,
            choosing: None,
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
                    view: message.is_view,
                });
            }
        }
        self.ready();
    }

    /// Nobody listens any more, so there is no reason to go on.
    pub fn disconnected(&mut self) {
        self.incoming.clear();
        self.facts.clear();
        self.form.clear();
        self.wants_view = false;
        self.wants_words = false;
        self.engine.turn_to_conversation();
        self.leave_view();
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
            ModelRequest::View { chat } => {
                if chat == self.chat && !self.is_busy() {
                    self.wants_view = true;
                }
            }
            ModelRequest::Words { chat } => {
                if chat == self.chat && !self.is_busy() {
                    self.wants_words = true;
                }
            }
            ModelRequest::Facts { chat, text } => {
                if chat == self.chat
                    && !self.is_busy()
                    && self.facts.len() + text.len() <= LONGEST_QUESTION
                {
                    self.facts.push_str(&text);
                }
            }
            // Models on other computers write in parts, see and search, and the
            // picker tells this one about the open view.
            ModelRequest::Open { .. }
            | ModelRequest::Repair { .. }
            | ModelRequest::Ask { .. }
            | ModelRequest::Search { .. }
            | ModelRequest::See { .. } => {}
            ModelRequest::Form { chat, text } => {
                if chat == self.chat
                    && !self.is_busy()
                    && self.form.len() + text.len() <= LONGEST_QUESTION
                {
                    self.form.push_str(&text);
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
        let is_view = mem::take(&mut self.wants_view);
        let in_words = mem::take(&mut self.wants_words);
        let offers = Offers::read(&mem::take(&mut self.form));
        let wish = [&*facts, &question].concat();
        self.messages.push(Message {
            user: true,
            text: question.clone(),
            end: End::Finished,
            is_view: false,
        });
        self.messages.push(Message {
            user: false,
            text: String::new(),
            end: End::Stopped,
            is_view,
        });
        match offers {
            _ if !is_view => {
                let tokens = self.engine.question(&wish);
                if self.has_room(&tokens, SHORTEST_ANSWER) {
                    self.view = None;
                    let order = match in_words {
                        true => None,
                        false => self.engine.turn_to_orders(&question),
                    };
                    match order {
                        Some(order) => {
                            let is_answered = !facts.is_empty() && is_question(&question);
                            let then = Then::ActOrRead {
                                climbs: (!is_answered).then_some(question),
                                words: tokens,
                            };
                            self.read(order, 0, then);
                        }
                        None => self.read(tokens, 0, Then::Write),
                    }
                }
            }
            None => self.write_view(INSTRUCTIONS, &wish, Box::new(Guide::new())),
            Some(offers) if offers.is_open => self.choose(&offers, &wish),
            Some(offers) if offers.views.is_empty() => {
                self.add(NOTHING.into());
                self.finish(End::Finished);
            }
            Some(offers) => {
                self.choose(&offers.to_choose(), &wish);
                if self.is_busy() {
                    self.choosing = Some(Choosing {
                        offers,
                        wish,
                        answer: String::new(),
                    });
                }
            }
        }
    }

    fn choose(&mut self, offers: &Offers, wish: &str) {
        self.write_view(&offers.question(), wish, Box::new(Form::new(offers)));
    }

    fn write_view(&mut self, instructions: &str, wish: &str, rules: Box<dyn Rules>) {
        let tokens = self.engine.question(&[instructions, wish].concat());
        if self.has_room(&tokens, SHORTEST_VIEW) {
            let done = self.begin_view(&tokens, rules);
            self.read(tokens, done, Then::Write);
        }
    }

    fn has_room(&mut self, tokens: &[u32], shortest_answer: usize) -> bool {
        let has_room = tokens.len() + shortest_answer <= self.engine.room();
        if !has_room {
            self.finish(End::Full);
        }
        has_room
    }

    fn read(&mut self, tokens: Vec<u32>, done: usize, then: Then) {
        self.work = Work::Reading { tokens, done, then };
        self.tell_reading();
    }

    fn view_is_written(&mut self) {
        let Some(choosing) = self.choosing.take() else {
            return self.finish(End::Finished);
        };
        let Choosing {
            offers,
            wish,
            answer,
        } = choosing;
        let chosen = Choice::read(&answer).and_then(|choice| choice.view);
        match chosen.and_then(|id| offers.only(&id)) {
            Some(offers) if !offers.views[0].fields.is_empty() => {
                self.leave_view();
                self.choose(&offers, &wish);
            }
            _ => {
                self.add(answer);
                self.finish(End::Finished);
            }
        }
    }

    /// Tells the next part of the answer.
    fn add(&mut self, text: String) {
        if let Some(choosing) = &mut self.choosing {
            return choosing.answer.push_str(&text);
        }
        if let Some(answer) = self.messages.last_mut() {
            answer.text.push_str(&text);
        }
        self.events.push(ModelEvent::Text {
            chat: self.chat,
            text,
        });
    }

    /// Returns how many of the tokens the engine still knows.
    fn begin_view(&mut self, tokens: &[u32], rules: Box<dyn Rules>) -> usize {
        let room = self.engine.room();
        let last = self.view.take().filter(|last| last.room == room);
        let same = last.map_or(0, |last| {
            let pairs = last.read.iter().zip(&tokens[..tokens.len() - 1]);
            pairs.take_while(|(old, new)| old == new).count()
        });
        self.engine.go_to(room - same);
        self.view = Some(View {
            room,
            read: tokens[..same].to_vec(),
            rules: Some(rules),
        });
        same
    }

    fn leave_view(&mut self) {
        self.choosing = None;
        if let Some(view) = &mut self.view
            && view.rules.take().is_some()
        {
            self.engine.go_to(view.room);
        }
    }

    fn tell_reading(&mut self) {
        if let Work::Reading { tokens, done, .. } = &self.work {
            self.events.push(ModelEvent::Reading {
                chat: self.chat,
                done: *done as u32,
                total: tokens.len() as u32,
            });
        }
    }

    /// Uses the time while nobody asks. Returns whether there was something to
    /// do.
    pub fn prepare(&mut self) -> bool {
        !self.is_busy() && self.engine.prepare()
    }

    /// Reads some tokens or writes one.
    pub fn step(&mut self) {
        match &mut self.work {
            Work::Waiting => {}
            Work::Reading { tokens, done, then } => {
                let end = tokens.len().min(*done + BATCH);
                self.engine.read(&tokens[*done..end]);
                if let Some(view) = &mut self.view {
                    view.read.extend(&tokens[*done..end]);
                }
                *done = end;
                if end < tokens.len() {
                    self.tell_reading();
                } else {
                    let mut acts = false;
                    match mem::replace(then, Then::Write) {
                        Then::Write => {}
                        Then::Climb { words } => return self.climb(words),
                        Then::ActOrRead { climbs, words } => {
                            acts = self.engine.acts();
                            if !acts {
                                let tokens =
                                    climbs.and_then(|text| self.engine.turn_to_tree(&text));
                                return match tokens {
                                    Some(tokens) => self.read(tokens, 0, Then::Climb { words }),
                                    None => self.answer(words),
                                };
                            }
                        }
                    }
                    let room = self.engine.room();
                    let limit = match &self.view {
                        Some(_) => room.min(LONGEST_VIEW),
                        None if acts => room,
                        None => (room / 2).clamp(SHORTEST_ANSWER, LONGEST_ANSWER),
                    };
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
                let rules = self.view.as_mut().and_then(|view| view.rules.as_mut());
                let is_over = tokens == limit;
                if let Some(rules) = rules {
                    if rules.is_complete() || *tokens > *limit {
                        return self.view_is_written();
                    }
                    let mut allows = |bytes: &[u8]| rules.allows(bytes);
                    let bytes = if is_over {
                        None
                    } else {
                        self.engine.write_allowed(&mut allows)
                    };
                    if let Some(bytes) = bytes {
                        rules.add(bytes);
                        pending.extend_from_slice(bytes);
                    } else {
                        pending.extend(rules.close());
                    }
                } else if is_over {
                    return self.finish(End::TooLong);
                } else if let Some(bytes) = self.engine.write() {
                    pending.extend_from_slice(bytes);
                } else {
                    return self.finish(End::Finished);
                }
                *tokens += 1;
                let mut text = String::new();
                flush_utf8(pending, &mut text);
                if !text.is_empty() {
                    self.add(text);
                }
            }
        }
    }

    fn climb(&mut self, words: Vec<u32>) {
        match self.engine.climb() {
            Climbed::Read(tokens) => self.read(tokens, 0, Then::Climb { words }),
            Climbed::Call(call) => {
                self.add(call);
                self.finish(End::Finished);
            }
            Climbed::Nothing => self.answer(words),
        }
    }

    /// It was no order.
    fn answer(&mut self, words: Vec<u32>) {
        self.engine.turn_to_conversation();
        self.read(words, 0, Then::Write);
    }

    fn finish(&mut self, end: End) {
        let speed = match mem::replace(&mut self.work, Work::Waiting) {
            Work::Writing { tokens, began, .. } => Speed {
                tokens,
                milliseconds: (self.clock)().saturating_sub(began).as_millis() as u32,
            },
            _ => Speed::default(),
        };
        self.engine.turn_to_conversation();
        self.leave_view();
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
        size: usize,
        used: usize,
        read: usize,
        /// Whether everything or nothing is an order, if it knows any.
        acts: Option<bool>,
        /// What it finds with one short question after the other, if it asks any.
        climbs: Option<VecDeque<Climbed>>,
        /// How much of the conversation is used, while it is at the orders.
        conversation: Option<usize>,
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
            self.read += tokens.len();
        }

        fn turn_to_orders(&mut self, text: &str) -> Option<Vec<u32>> {
            self.acts?;
            assert_eq!(self.conversation.replace(self.used), None);
            self.used = 0;
            Some(self.question(text))
        }

        fn turn_to_tree(&mut self, text: &str) -> Option<Vec<u32>> {
            self.climbs.as_ref()?;
            assert!(self.conversation.is_some() && !self.acts());
            self.used = 0;
            Some(self.question(text))
        }

        fn climb(&mut self) -> Climbed {
            self.used = 0;
            let next = self.climbs.as_mut().and_then(VecDeque::pop_front);
            next.unwrap_or(Climbed::Nothing)
        }

        fn turn_to_conversation(&mut self) {
            self.used = self.conversation.take().unwrap_or(self.used);
        }

        fn acts(&mut self) -> bool {
            self.conversation.is_some() && self.acts == Some(true)
        }

        fn prepare(&mut self) -> bool {
            assert_eq!(self.conversation, None);
            false
        }

        fn write(&mut self) -> Option<&[u8]> {
            assert!(self.room() > 0);
            let bytes = self.answer.pop_front()?;
            self.used += 1;
            Some(bytes)
        }

        fn write_allowed(&mut self, allows: &mut dyn FnMut(&[u8]) -> bool) -> Option<&[u8]> {
            assert!(self.room() > 0);
            let bytes = loop {
                let bytes = self.answer.pop_front()?;
                if allows(bytes) {
                    break bytes;
                }
            };
            self.used += 1;
            Some(bytes)
        }

        fn room(&self) -> usize {
            self.size - self.used
        }

        fn go_to(&mut self, room: usize) {
            self.used = self.size - room;
        }

        fn size(&self) -> usize {
            self.size
        }
    }

    fn session(answer: &[&'static [u8]]) -> Session<Script> {
        let engine = Script {
            size: ROOM,
            used: 0,
            read: 0,
            acts: None,
            climbs: None,
            conversation: None,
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
    fn an_order_is_understood_without_the_conversation() {
        for (question, acts, in_words, read, used) in [
            ("do it", Some(true), false, 5, 0),
            ("what?", Some(false), false, 5 + 12, 12 + 2),
            ("do it", Some(true), true, 12, 12 + 2),
            ("do it", None, false, 12, 12 + 2),
        ] {
            let mut session = session(&[b"one", b"two"]);
            session.engine.acts = acts;
            session.request(ModelRequest::Facts {
                chat: 0,
                text: "facts: ".into(),
            });
            if in_words {
                session.request(ModelRequest::Words { chat: 0 });
            }
            say(&mut session, question);
            let events = work(&mut session);
            assert_eq!((&*text(&events), end(&events).0), ("onetwo", End::Finished));
            let engine = &session.engine;
            assert_eq!((engine.read, engine.used), (read, used), "{question}");
            assert!(!session.wants_words);
        }
    }

    #[test]
    fn short_questions_find_what_the_list_does_not_have() {
        let call = r#"{"name": "restart"}"#;
        let more = || Climbed::Read(vec![1, 2, 3]);
        for (climbs, answer, read) in [
            (vec![more(), Climbed::Call(call.into())], call, 5 + 5 + 3),
            (vec![more(), Climbed::Nothing], "onetwo", 5 + 5 + 3 + 5),
            (vec![Climbed::Nothing], "onetwo", 5 + 5 + 5),
        ] {
            let mut session = session(&[b"one", b"two"]);
            session.engine.acts = Some(false);
            session.engine.climbs = Some(climbs.into());
            say(&mut session, "do it");
            let events = work(&mut session);
            assert_eq!((&*text(&events), end(&events).0), (answer, End::Finished));
            let engine = &session.engine;
            assert_eq!((engine.read, engine.conversation), (read, None));
            // Orders are no part of the conversation.
            let is_call = answer == call;
            assert_eq!(engine.used, if is_call { 0 } else { 5 + 2 });
        }
    }

    #[test]
    fn a_question_with_facts_gets_its_answer() {
        for (question, facts, is_asked) in [
            ("What is my address?", "It is 192.168.1.50. ", false),
            ("What is left to do?", "", true),
            ("Leave the Wi-Fi", "It is called Attic. ", true),
        ] {
            let mut session = session(&[b"one"]);
            session.engine.acts = Some(false);
            session.engine.climbs = Some([Climbed::Call("call".into())].into());
            session.request(ModelRequest::Facts {
                chat: 0,
                text: facts.into(),
            });
            say(&mut session, question);
            let answer = if is_asked { "call" } else { "one" };
            assert_eq!(text(&work(&mut session)), answer, "{question}");
        }
    }

    #[test]
    fn a_climb_can_be_stopped() {
        let mut session = session(&[b"one"]);
        session.engine.acts = Some(false);
        session.engine.climbs = Some(vec![Climbed::Read(vec![1])].into());
        say(&mut session, "do it");
        session.step();
        session.step();
        session.request(ModelRequest::Stop);
        assert_eq!(
            (session.engine.conversation, session.engine.used),
            (None, 0)
        );
    }

    #[test]
    fn an_order_can_be_stopped_at_any_time() {
        for (steps, acts) in [(0, true), (1, true), (2, true), (1, false), (2, false)] {
            for is_lost in [false, true] {
                let mut session = session(&[b"one", b"two", b"three"]);
                session.engine.acts = Some(acts);
                say(&mut session, "do it");
                (0..steps).for_each(|_| session.step());
                if is_lost {
                    session.disconnected();
                } else {
                    session.request(ModelRequest::Stop);
                }
                assert_eq!(session.engine.conversation, None);
                assert_eq!(session.engine.used, if acts || steps < 2 { 0 } else { 5 });
                assert!(!session.prepare());
                say(&mut session, "do it");
                assert_eq!(end(&work(&mut session)).0, End::Finished);
            }
        }
    }

    #[test]
    fn several_facts_add_up_to_a_limit() {
        let mut session = session(&[]);
        for text in ["one, ".into(), "x".repeat(LONGEST_QUESTION), "two, ".into()] {
            session.request(ModelRequest::Facts { chat: 0, text });
        }
        assert_eq!(session.facts, "one, two, ");
    }

    const PIECES: [&[u8]; 6] = [
        b"Here is it: ",
        b"{\"title\":\"T\",\"plan\":\"P\",\"blocks\":[],",
        b"<think>",
        b"\"values\":{\"a\":1},\"computed\":{},",
        b"\"content\":[{\"text\":\"{a}\"}]}",
        b" Have fun!",
    ];

    /// With room for the instructions.
    fn large_session(answer: &[&'static [u8]]) -> Session<Script> {
        let mut session = session(answer);
        session.engine.size = 20_000;
        session
    }

    fn wish(session: &mut Session<Script>, text: &str) -> Vec<ModelEvent> {
        session.request(ModelRequest::View { chat: session.chat });
        say(session, text);
        work(session)
    }

    #[test]
    fn a_wish_gets_a_valid_view() {
        let mut session = large_session(&PIECES);
        let events = wish(&mut session, "x");
        assert_eq!(end(&events), (End::Finished, 100, 3));
        let view = text(&events);
        assert_eq!(evolos_views::check(&view).unwrap().title, "T");
        assert_eq!(session.engine.used, 0, "it does not fill the conversation");
        say(&mut session, "x");
        assert_eq!(text(&work(&mut session)), " Have fun!", "only one view");
        assert_eq!(session.messages[1].text, view);
    }

    #[test]
    fn a_view_is_complete_even_if_the_model_does_not_end() {
        for answer in [&PIECES[..1], &PIECES[1..2], &PIECES[1..4]] {
            let mut session = large_session(answer);
            let events = wish(&mut session, "x");
            assert_eq!(end(&events).0, End::Finished);
            evolos_views::check(&text(&events)).unwrap();
        }
        let start: &[u8] =
            b"{\"title\":\"T\",\"plan\":\"P\",\"blocks\":[],\"values\":{\"a\":1},\"computed\":{},\"content\":[";
        let mut answer = vec![start];
        answer.resize(5000, b"{\"text\":\"{a}\"},");
        for room in [SHORTEST_VIEW, LONGEST_VIEW * 2] {
            let mut session = large_session(&answer);
            session.engine.size = INSTRUCTIONS.len() + 1 + room;
            let events = wish(&mut session, "x");
            assert_eq!(end(&events).0, End::Finished);
            evolos_views::check(&text(&events)).unwrap();
        }
    }

    #[test]
    fn a_view_needs_some_room() {
        let mut session = large_session(&PIECES);
        session.engine.size = INSTRUCTIONS.len() + SHORTEST_VIEW;
        assert_eq!(end(&wish(&mut session, "x")), (End::Full, 100, 0));
        assert_eq!(session.engine.read, 0);
        say(&mut session, "x");
        assert_eq!(end(&work(&mut session)).0, End::Finished, "this fits");
        session.connected();
        let is_view = |event: &ModelEvent| match event {
            ModelEvent::History { view, .. } => Some(*view),
            _ => None,
        };
        let views: Vec<bool> = session.take_events().iter().filter_map(is_view).collect();
        assert_eq!(views, [false, true, false, false]);
    }

    #[test]
    fn the_instructions_are_read_once_while_nothing_else_is_said() {
        let mut session = large_session(&[&PIECES[..], &PIECES, &PIECES, &PIECES].concat());
        let read = |session: &mut Session<Script>, text| {
            let before = session.engine.read;
            wish(session, text);
            session.engine.read - before
        };
        let all = INSTRUCTIONS.len();
        assert_eq!(read(&mut session, "first"), all + 5);
        assert_eq!(read(&mut session, "fast"), 3);
        assert_eq!(read(&mut session, "fast"), 1);
        say(&mut session, "question");
        work(&mut session);
        assert_eq!(read(&mut session, "fast"), all + 4);
        session.request(ModelRequest::NewChat { chat: 1 });
        assert_eq!(read(&mut session, "first"), all + 5);
        session.request(ModelRequest::NewChat { chat: 2 });
        assert_eq!(read(&mut session, "fast"), 3);
    }

    fn offer(session: &mut Session<Script>) {
        let text = r#"{"views":[{"id":"tip","about":"Splits","fields":[{"name":"bill","about":"the bill","takes":{"Number":{"now":50,"min":0,"max":null}}}]},{"id":"dice","about":"Rolls","fields":[]}]}"#;
        for text in [&text[..40], &text[40..]] {
            let (chat, text) = (session.chat, text.into());
            session.request(ModelRequest::Form { chat, text });
        }
    }

    const CHOICE: [&[u8]; 4] = [b"{\"title\"", b"{\"view\":\"", b"tip", b"\",\"values\":{}}"];
    const FILLED: [&[u8]; 4] = [b"{\"view\":\"", b"tip", b"\",\"values\":{\"bill\":", b"80"];

    #[test]
    fn a_wish_with_offers_gets_a_choice() {
        let mut session = large_session(&[&CHOICE[..], &FILLED].concat());
        offer(&mut session);
        let events = wish(&mut session, "x");
        assert_eq!(text(&events), r#"{"view":"tip","values":{"bill":80}}"#);
        assert_eq!(session.messages[1].text, text(&events));
        let ends = |event: &&ModelEvent| matches!(event, ModelEvent::Done { .. });
        assert_eq!(events.iter().filter(ends).count(), 1);
        assert_eq!(end(&events).0, End::Finished);
        assert_eq!(session.engine.used, 0);
        assert!(session.engine.read < INSTRUCTIONS.len());
        session.engine.answer = PIECES.into();
        let view = text(&wish(&mut session, "x"));
        evolos_views::check(&view).expect("offers belong to one wish");
    }

    #[test]
    fn nothing_is_filled_in_without_need() {
        for (piece, expected) in [
            ("none", NOTHING),
            ("dice", r#"{"view":"dice","values":{}}"#),
        ] {
            let mut session = large_session(&[CHOICE[1], piece.as_bytes()]);
            offer(&mut session);
            let offers = Offers::read(&session.form).unwrap();
            assert_eq!(text(&wish(&mut session, "x")), expected);
            let one_question = offers.to_choose().question().len() + 1;
            assert_eq!(session.engine.read, one_question);
        }
        let mut session = large_session(&PIECES);
        let (chat, form) = (0, r#"{"views":[]}"#.into());
        session.request(ModelRequest::Form { chat, text: form });
        let events = wish(&mut session, "x");
        assert_eq!((&*text(&events), end(&events).0), (NOTHING, End::Finished));
        assert_eq!(session.engine.read, 0, "there is nothing to choose from");
    }

    #[test]
    fn an_open_view_is_changed_at_once() {
        let mut session = large_session(&[b"{\"view\":\"open\",\"values\":{\"a\":", b"7"]);
        let form = r#"{"is_open":true,"views":[{"id":"open","about":"","fields":[{"name":"a","about":"","takes":{"Number":{"now":1,"min":null,"max":null}}}]}]}"#;
        let (chat, form) = (0, form.into());
        session.request(ModelRequest::Form { chat, text: form });
        let changed = text(&wish(&mut session, "x"));
        assert_eq!(changed, r#"{"view":"open","values":{"a":7}}"#);
    }

    #[test]
    fn a_choice_can_be_stopped_at_any_time() {
        let whole = {
            let mut session = large_session(&[&CHOICE[..], &FILLED].concat());
            offer(&mut session);
            session.request(ModelRequest::View { chat: 0 });
            say(&mut session, "x");
            let steps = std::iter::from_fn(|| session.is_busy().then(|| session.step()));
            steps.count()
        };
        for steps in 0..whole {
            let mut session = large_session(&[&CHOICE[..], &FILLED].concat());
            offer(&mut session);
            session.request(ModelRequest::View { chat: 0 });
            say(&mut session, "x");
            (0..steps).for_each(|_| session.step());
            session.request(ModelRequest::Stop);
            assert_eq!(end(&session.take_events()).0, End::Stopped);
            assert_eq!(session.engine.used, 0);
            session.engine.answer = PIECES.into();
            let view = text(&wish(&mut session, "x"));
            evolos_views::check(&view).expect("the choice is forgotten");
        }
    }

    #[test]
    fn a_choice_needs_room_for_both_questions() {
        let mut session = large_session(&[&CHOICE[..], &FILLED].concat());
        offer(&mut session);
        let offers = Offers::read(&session.form).unwrap();
        let first = offers.to_choose().question().len();
        let second = offers.only("tip").unwrap().question().len();
        assert!(second > first);
        session.engine.size = first + 1 + SHORTEST_VIEW;
        let events = wish(&mut session, "x");
        assert_eq!((&*text(&events), end(&events).0), ("", End::Full));
        assert_eq!(session.engine.used, 0);
    }

    #[test]
    fn offers_that_make_no_sense_are_survived() {
        for form in ["what?", r#"{"views":7}"#] {
            let mut session = large_session(&PIECES);
            let form = form.into();
            session.request(ModelRequest::Form {
                chat: 0,
                text: form,
            });
            let view = text(&wish(&mut session, "x"));
            evolos_views::check(&view).unwrap();
        }
        let no_way_out = r#"{"views":[{"id":"x","about":"","fields":[{"name":"x","about":"","takes":{"OneOf":{"now":"","all":[]}}}]}]}"#;
        let mut session = large_session(&[b"{\"view\":\"x\""]);
        session.request(ModelRequest::Form {
            chat: 0,
            text: no_way_out.into(),
        });
        assert_eq!(end(&wish(&mut session, "x")).0, End::Finished);
        offer(&mut session);
        say(&mut session, "x");
        work(&mut session);
        assert_eq!(session.engine.used, 1, "a question has no offers");
        offer(&mut session);
        session.disconnected();
        assert!(session.form.is_empty());
    }

    #[test]
    fn a_stopped_view_leaves_nothing_behind() {
        for (steps, is_lost) in [(0, false), (1, true), (200, false), (200, true)] {
            let mut session = large_session(&PIECES);
            session.request(ModelRequest::View { chat: 0 });
            say(&mut session, "x");
            (0..steps).for_each(|_| session.step());
            if is_lost {
                session.disconnected();
            } else {
                session.request(ModelRequest::Stop);
            }
            assert_eq!(session.engine.used, 0);
            session.take_events();
            session.engine.answer = PIECES.into();
            let events = wish(&mut session, "x");
            evolos_views::check(&text(&events)).unwrap();
        }
    }

    #[test]
    fn a_wish_belongs_to_the_right_chat_and_a_free_model() {
        let mut session = large_session(&PIECES);
        session.request(ModelRequest::View { chat: 7 });
        say(&mut session, "x");
        session.request(ModelRequest::View { chat: 0 });
        assert_eq!(text(&work(&mut session)).len(), PIECES.concat().len());
        session.engine.answer = PIECES.into();
        session.request(ModelRequest::View { chat: 0 });
        session.disconnected();
        say(&mut session, "x");
        assert_eq!(text(&work(&mut session)).len(), PIECES.concat().len());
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
            view: false,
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
