use crate::{
    Input, Output, Picker,
    picker::{
        FIRST_WORD_LIMIT, LONGEST_ANSWER, LONGEST_PARTS, LONGEST_VIEW, PAUSE,
        alone::{LONGEST_ALONE, LONGEST_ALONE_ANSWER},
    },
};
use core::{net::SocketAddrV4, time::Duration};
use evolos_protocol::{
    Cloud, CloudEvent, CloudRequest, ConnectionEvent, ConnectionRequest, End, FetchProblem, Format,
    MAX_PHOTO, MAX_POST, MAX_TEXT, ModelEvent, ModelRequest, ModelsEvent, ModelsRequest, PostEvent,
    RemoteModel, Server, Speed,
};
use serde_json::{Value, json};

const HOME: &str = "192.168.1.30:11434";
const OTHER: &str = "192.168.1.40:1234";

fn server(text: &str) -> SocketAddrV4 {
    text.parse().unwrap()
}

fn model(on: &str, name: &str) -> RemoteModel {
    RemoteModel {
        server: Server::Computer(server(on)),
        name: name.into(),
    }
}

fn big() -> RemoteModel {
    model(HOME, "big")
}

fn small() -> RemoteModel {
    model(OTHER, "small")
}

fn cloudy() -> RemoteModel {
    RemoteModel {
        server: Server::Cloud(Cloud::Mistral),
        name: "cloudy".into(),
    }
}

/// A picker with everybody around it, who only do what a test says.
struct World {
    picker: Picker,
    now: Duration,
    chat: Vec<ModelEvent>,
    models: Vec<ModelsEvent>,
    local: Vec<ModelRequest>,
    network: Vec<ConnectionRequest>,
    cloud: Vec<CloudRequest>,
}

impl World {
    fn empty() -> World {
        World {
            picker: Picker::default(),
            now: Duration::from_secs(1000),
            chat: Vec::new(),
            models: Vec::new(),
            local: Vec::new(),
            network: Vec::new(),
            cloud: Vec::new(),
        }
    }

    /// Everybody is connected, the model on this PC is ready.
    fn new() -> World {
        let mut world = World::empty();
        for input in [
            Input::ChatConnected,
            Input::NetworkConnected,
            Input::LocalConnected,
        ] {
            world.give(input);
        }
        world.give(Input::Local(ready(0, 90)));
        assert_eq!(world.chat(), [ModelEvent::Loading(0), ready(0, 90)]);
        world
    }

    fn with(models: &[RemoteModel]) -> World {
        let mut world = World::new();
        world.choose(models);
        let first = models[0].clone();
        assert_eq!(world.chat(), [ModelEvent::By(Some(first)), ready(0, 100)]);
        world
    }

    fn give(&mut self, input: Input) {
        for output in self.picker.handle(input, self.now) {
            match output {
                Output::Chat(event) => self.chat.push(event),
                Output::Models(event) => self.models.push(event),
                Output::Local(request) => self.local.push(request),
                Output::Network(request) => self.network.push(request),
                Output::Cloud(request) => self.cloud.push(request),
            }
        }
    }

    fn wait(&mut self, time: Duration) {
        self.now += time;
        self.give(Input::Nothing);
    }

    fn chat(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.chat)
    }

    fn local(&mut self) -> Vec<ModelRequest> {
        std::mem::take(&mut self.local)
    }

    fn models(&mut self) -> Vec<ModelsEvent> {
        std::mem::take(&mut self.models)
    }

    fn choose(&mut self, models: &[RemoteModel]) {
        self.give(Input::Models(ModelsRequest::Use(models.to_vec())));
    }

    fn say(&mut self, chat: u32, text: &str) {
        self.give(Input::Chat(say(chat, text)));
    }

    fn network(&mut self, event: ConnectionEvent) {
        self.give(Input::Network(event));
    }

    /// The only connection the picker asked for since the last look.
    fn opened(&mut self) -> (u32, SocketAddrV4) {
        let mut opened = self.network.drain(..).filter_map(|request| match request {
            ConnectionRequest::Open { id, to } => Some((id, to)),
            _ => None,
        });
        let first = opened.next().expect("no connection");
        assert_eq!(opened.next(), None);
        first
    }

    /// Lets the connection come about and returns what is sent.
    fn accept(&mut self, id: u32) -> String {
        self.network(ConnectionEvent::Opened { id });
        let sent = self.network.drain(..).flat_map(|request| match request {
            ConnectionRequest::Send { id: to, data } => {
                assert!(to == id && data.len() <= MAX_TEXT);
                data
            }
            other => panic!("{other:?}"),
        });
        String::from_utf8(sent.collect()).unwrap()
    }

    fn data(&mut self, id: u32, text: &str) {
        let data = text.into();
        self.network(ConnectionEvent::Data { id, data });
    }

    /// Answers a question on another computer from start to end.
    fn answer(&mut self, on: &str, text: &str) -> Value {
        let (id, to) = self.opened();
        assert_eq!(to, server(on));
        let question = self.accept(id);
        self.data(id, HEAD);
        self.data(id, &word(text));
        self.data(id, "data: [DONE]\n\n");
        body(&question)
    }

    fn open_keys(&mut self, models: &[RemoteModel]) {
        self.give(Input::Cloud(CloudEvent::Models(models.to_vec())));
    }

    fn cloud(&mut self, event: PostEvent) {
        self.give(Input::Cloud(CloudEvent::Answer(event)));
    }

    /// The only question to [`cloudy`] since the last look.
    fn asked(&mut self) -> (u32, Value) {
        let (id, model, question) = self.asked_somebody();
        assert_eq!(model, cloudy());
        (id, question)
    }

    /// The only question to a model on the internet since the last look.
    fn asked_somebody(&mut self) -> (u32, RemoteModel, Value) {
        let mut requests = self
            .cloud
            .drain(..)
            .skip_while(|it| *it == CloudRequest::Stop);
        let Some(CloudRequest::Ask { id, model, size }) = requests.next() else {
            panic!("no question");
        };
        let data = requests.flat_map(|request| match request {
            CloudRequest::Data { id: of, data } => {
                assert!(of == id && data.len() <= MAX_TEXT);
                data
            }
            other => panic!("{other:?}"),
        });
        let data: Vec<u8> = data.collect();
        assert_eq!(data.len(), size as usize);
        (id, model, serde_json::from_slice(&data).unwrap())
    }

    fn cloud_writes(&mut self, id: u32, text: &str) {
        self.cloud(PostEvent::Answer { id, status: 200 });
        let data = word(text).into();
        self.cloud(PostEvent::Data { id, data });
    }

    /// This model at home cannot write in parts, so it gets a schema next.
    fn cannot_write_parts(&mut self, on: &str) {
        self.answer(on, "I cannot do that.");
        let events = self.chat();
        assert_eq!(events.last(), Some(&begins(Format::Json)));
    }

    /// The same on this PC.
    fn answer_here(&mut self, chat: u32, text: &str) {
        self.give(Input::Local(said(chat, text)));
        self.give(Input::Local(done(chat, End::Finished, 80)));
    }
}

const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";

fn word(text: &str) -> String {
    let event = json!({ "choices": [{ "delta": { "content": text } }] });
    format!("data: {event}\n\n")
}

fn body(question: &str) -> Value {
    let (head, body) = question.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /v1/chat/completions HTTP/1.1"));
    serde_json::from_str(body).unwrap()
}

fn list(names: &[&str]) -> String {
    let data: Vec<_> = names.iter().map(|name| json!({ "id": name })).collect();
    let list = json!({ "data": data }).to_string();
    let length = list.len();
    format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{list}")
}

fn ready(chat: u32, left: u8) -> ModelEvent {
    ModelEvent::Ready {
        name: "local".into(),
        chat,
        left,
    }
}

fn say(chat: u32, text: &str) -> ModelRequest {
    ModelRequest::Say {
        chat,
        text: text.into(),
        last: true,
    }
}

fn facts(chat: u32, text: &str) -> ModelRequest {
    ModelRequest::Facts {
        chat,
        text: text.into(),
    }
}

fn said(chat: u32, text: &str) -> ModelEvent {
    ModelEvent::Text {
        chat,
        text: text.into(),
    }
}

fn begins(format: Format) -> ModelEvent {
    ModelEvent::Begins { chat: 0, format }
}

fn done(chat: u32, end: End, left: u8) -> ModelEvent {
    ModelEvent::Done {
        chat,
        end,
        left,
        speed: Speed::default(),
    }
}

fn history(user: bool, text: &str, end: End) -> ModelEvent {
    ModelEvent::History {
        user,
        text: text.into(),
        last: true,
        end,
        view: false,
    }
}

fn ends(events: &[ModelEvent]) -> Vec<End> {
    let end = |event: &ModelEvent| match event {
        ModelEvent::Done { end, .. } => Some(*end),
        _ => None,
    };
    events.iter().filter_map(end).collect()
}

fn text(events: &[ModelEvent]) -> String {
    let text = |event: &ModelEvent| match event {
        ModelEvent::Text { text, .. } => Some(text.clone()),
        _ => None,
    };
    events.iter().filter_map(text).collect()
}

/// Who answers next.
fn next_by(events: &[ModelEvent]) -> Option<RemoteModel> {
    let by = |event: &ModelEvent| match event {
        ModelEvent::By(by) => Some(by.clone()),
        _ => None,
    };
    events.iter().rev().find_map(by).flatten()
}

#[test]
fn a_question_for_words_is_only_one() {
    let mut world = World::new();
    let words = |chat| ModelRequest::Words { chat };
    world.give(Input::Chat(words(1)));
    world.say(0, "Hi");
    assert_eq!(world.local(), [say(0, "Hi")], "another conversation");
    world.give(Input::Local(done(0, End::Finished, 90)));
    world.give(Input::Chat(words(0)));
    world.say(0, "Hi");
    assert_eq!(world.local(), [words(0), say(0, "Hi")]);
    world.give(Input::Local(done(0, End::Finished, 90)));
    world.say(0, "Hi");
    assert_eq!(world.local(), [say(0, "Hi")]);
}

#[test]
fn without_a_choice_everything_stays_on_this_pc() {
    let mut world = World::new();
    world.give(Input::Chat(facts(0, "It is noon. ")));
    world.say(0, "Hi");
    assert_eq!(world.local(), [facts(0, "It is noon. "), say(0, "Hi")]);
    let reading = ModelEvent::Reading {
        chat: 0,
        done: 1,
        total: 9,
    };
    world.give(Input::Local(reading.clone()));
    world.answer_here(0, "Hello");
    assert_eq!(
        world.chat(),
        [reading, said(0, "Hello"), done(0, End::Finished, 80)]
    );
    world.say(0, "Go on");
    assert_eq!(world.local(), [say(0, "Go on")], "it knows the rest");
    assert!(world.network.is_empty());
}

#[test]
fn the_best_model_answers() {
    let mut world = World::with(&[big(), small()]);
    world.give(Input::Chat(facts(0, "It is noon. ")));
    world.say(0, "Hi");
    let question = world.answer(HOME, "Hello");
    assert_eq!(question["model"], "big");
    let messages = question["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert!(messages[0]["content"].as_str().unwrap().contains("EvolOS"));
    assert_eq!(messages[1]["content"], "It is noon. Hi");
    let events = world.chat();
    assert_eq!(events[0], said(0, "Hello"));
    assert!(
        matches!(&events[1..], [ModelEvent::Done { chat: 0, end: End::Finished, left: 100, speed }]
            if speed.tokens == 1)
    );
    assert!(matches!(
        world.network[..],
        [ConnectionRequest::Close { .. }]
    ));
    assert!(world.local().is_empty());

    world.say(0, "And now?");
    let question = world.answer(HOME, "Later");
    let said: Vec<_> = question["messages"].as_array().unwrap()[1..]
        .iter()
        .map(|message| (message["role"].as_str(), message["content"].as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (Some("user"), Some("Hi")),
            (Some("assistant"), Some("Hello")),
            (Some("user"), Some("And now?")),
        ],
        "facts are not repeated"
    );
}

#[test]
fn if_one_fails_the_next_one_answers_and_this_pc_at_last() {
    type Failure = fn(&mut World, u32);
    let failures: [Failure; 6] = [
        |world, id| world.network(ConnectionEvent::Closed { id }),
        |world, _| world.wait(Duration::from_secs(5)),
        |world, id| {
            world.accept(id);
            world.data(id, "HTTP/1.1 404 Not Found\r\n\r\n");
        },
        |world, id| {
            world.accept(id);
            world.data(id, HEAD);
            world.data(id, "data: {\"error\":\"no memory\"}\n\n");
        },
        |world, id| {
            world.accept(id);
            world.data(id, HEAD);
            world.network(ConnectionEvent::Closed { id });
        },
        |world, id| {
            world.accept(id);
            world.wait(FIRST_WORD_LIMIT);
        },
    ];
    for (number, fail) in failures.into_iter().enumerate() {
        let mut world = World::with(&[big(), small()]);
        world.say(0, "Hi");
        let (id, to) = world.opened();
        assert_eq!(to, server(HOME));
        fail(&mut world, id);
        assert_eq!(world.chat(), [ModelEvent::By(Some(small()))], "{number}");
        let (id, to) = world.opened();
        assert_eq!(to, server(OTHER));
        fail(&mut world, id);
        assert_eq!(world.chat(), [ModelEvent::By(None)], "{number}");
        assert_eq!(world.local(), [say(0, "Hi")]);
        world.answer_here(0, "Hello");
        assert_eq!(text(&world.chat()), "Hello");
    }
}

#[test]
fn a_model_that_failed_gets_another_chance_later() {
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.network(ConnectionEvent::Closed { id });
    world.answer_here(0, "Hello");
    assert_eq!(world.chat()[0], ModelEvent::By(None));
    world.local();
    world.network.clear();

    world.say(0, "Again");
    assert_eq!(world.local(), [say(0, "Again")]);
    assert!(world.network.is_empty(), "not asked again right away");
    world.answer_here(0, "Yes");
    world.chat();

    assert_eq!(world.picker.deadline(), Some(world.now + PAUSE));
    world.wait(PAUSE);
    assert_eq!(world.chat(), [ModelEvent::By(Some(big())), ready(0, 100)]);
    world.say(0, "Hi");
    world.answer(HOME, "Hello");
}

#[test]
fn a_model_that_failed_is_asked_again_at_once_if_there_is_no_other() {
    let mut world = World::with(&[big()]);
    let nothing = ModelEvent::Unavailable("no file".into());
    world.give(Input::Local(nothing));
    world.chat();
    for text in ["Hi", "Again"] {
        world.say(0, text);
        let (id, _) = world.opened();
        world.network(ConnectionEvent::Closed { id });
        assert_eq!(ends(&world.chat()), [End::Interrupted]);
        assert_eq!(world.picker.deadline(), None);
    }
    world.say(0, "Once more");
    world.answer(HOME, "Hello");
    assert_eq!(ends(&world.chat()), [End::Finished]);

    world.give(Input::NetworkLost);
    let offline = ModelEvent::Unavailable("this PC is offline".into());
    assert_eq!(world.chat(), [ModelEvent::By(None), offline]);
}

#[test]
fn what_follows_an_error_does_not_reach_the_next_model() {
    let mut world = World::with(&[big(), small()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    let error = "data: {\"error\":\"no memory\"}\n\n";
    let rest = word("I am not small");
    world.data(id, &format!("{HEAD}{error}{rest}data: [DONE]\n\n"));
    world.answer(OTHER, "Hello");
    let events = world.chat();
    assert_eq!(text(&events), "Hello");
    assert_eq!(ends(&events), [End::Finished]);
}

#[test]
fn a_large_model_has_time_to_load() {
    let mut world = World::with(&[big(), small()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    world.wait(Duration::from_secs(240));
    assert!(world.network.is_empty() && world.chat().is_empty());
    world.data(id, HEAD);
    world.data(id, &word("Hello"));
    assert_eq!(text(&world.chat()), "Hello");
}

#[test]
fn a_server_that_only_keeps_the_line_busy_loses_its_turn() {
    let mut world = World::with(&[big(), small()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    world.data(id, HEAD);
    for _ in 0..9 {
        world.wait(Duration::from_secs(60));
        world.data(id, ": please wait\n\n");
        assert!(world.network.is_empty(), "it may think for a while");
    }
    world.wait(Duration::from_secs(60));
    world.answer(OTHER, "Hello");
    assert_eq!(text(&world.chat()), "Hello");
}

#[test]
fn no_answer_is_longer_than_allowed() {
    let huge = "ä".repeat(LONGEST_ANSWER / 2 - 3) + "aäöü";
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    world.data(id, HEAD);
    world.data(id, &word(&huge));
    let events = world.chat();
    assert_eq!(text(&events).len(), LONGEST_ANSWER - 1, "whole letters");
    assert_eq!(ends(&events), [End::TooLong]);

    world.choose(&[]);
    world.chat();
    world.say(0, "Hi");
    for _ in 0..100 {
        world.give(Input::Local(said(0, &"x".repeat(LONGEST_ANSWER / 9))));
    }
    world.give(Input::Local(done(0, End::Finished, 80)));
    let events = world.chat();
    assert_eq!(text(&events).len(), LONGEST_ANSWER);
    assert_eq!(ends(&events), [End::Finished]);
}

#[test]
fn an_endless_history_does_not_fill_the_memory() {
    let mut world = World::empty();
    world.give(Input::ChatConnected);
    world.give(Input::LocalConnected);
    let text = "x".repeat(LONGEST_ANSWER / 2);
    for _ in 0..1000 {
        for user in [true, false] {
            world.give(Input::Local(history(user, &text, End::Finished)));
        }
    }
    for _ in 0..1000 {
        world.give(Input::Local(ModelEvent::History {
            user: true,
            text: text.clone(),
            last: false,
            end: End::Finished,
            view: false,
        }));
    }
    world.chat();
    world.give(Input::Local(ready(3, 50)));
    let length = |event: &ModelEvent| match event {
        ModelEvent::History { text, .. } => text.len(),
        _ => 0,
    };
    let told: usize = world.chat().iter().map(length).sum();
    assert!(told > 0 && told <= 6 * LONGEST_ANSWER, "{told}");
}

#[test]
fn a_missing_model_does_not_spoil_its_server() {
    let mut world = World::with(&[big(), model(HOME, "tiny")]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    world.data(id, "HTTP/1.1 404 Not Found\r\n\r\n");
    assert_eq!(world.answer(HOME, "Hello")["model"], "tiny");
    assert_eq!(ends(&world.chat()), [End::Finished]);

    let mut world = World::with(&[big(), model(HOME, "tiny")]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.network(ConnectionEvent::Closed { id });
    assert_eq!(world.local(), [say(0, "Hi")], "the server is off");
}

#[test]
fn half_an_answer_stays_and_is_not_repeated() {
    let mut world = World::with(&[big(), small()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    world.data(id, HEAD);
    world.data(id, &word("Hel"));
    world.network(ConnectionEvent::Closed { id });
    let events = world.chat();
    assert_eq!(text(&events), "Hel");
    assert_eq!(ends(&events), [End::Interrupted]);
    assert_eq!(next_by(&events), Some(small()));
    assert!(world.local().is_empty());
}

#[test]
fn a_complete_answer_needs_no_last_line() {
    for end in ["stop", "length"] {
        let mut world = World::with(&[big()]);
        world.say(0, "Hi");
        let (id, _) = world.opened();
        world.accept(id);
        world.data(id, HEAD);
        world.data(id, &word("Hello"));
        let last = json!({ "choices": [{ "delta": {}, "finish_reason": end }] });
        world.data(id, &format!("data: {last}\n\n"));
        world.network(ConnectionEvent::Closed { id });
        let expected = if end == "stop" {
            End::Finished
        } else {
            End::TooLong
        };
        assert_eq!(ends(&world.chat()), [expected]);
    }
}

#[test]
fn an_answer_without_end_is_cut() {
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    world.data(id, HEAD);
    for _ in 0..200 {
        world.data(id, &word(&"ä".repeat(500)));
    }
    let events = world.chat();
    assert_eq!(ends(&events), [End::TooLong]);
    assert!(text(&events).len() < 40_000);
    assert!(events.iter().all(|event| match event {
        ModelEvent::Text { text, .. } => text.len() <= MAX_TEXT,
        _ => true,
    }));
}

#[test]
fn stop_ends_every_answer() {
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.give(Input::Chat(ModelRequest::Stop));
    assert_eq!(ends(&world.chat()), [End::Stopped]);
    assert_eq!(world.network, [ConnectionRequest::Close { id }]);
    world.data(id, "late");
    world.network(ConnectionEvent::Closed { id });
    assert!(world.chat().is_empty());

    let mut world = World::new();
    world.say(0, "Hi");
    world.give(Input::Chat(ModelRequest::Stop));
    assert_eq!(world.local(), [say(0, "Hi"), ModelRequest::Stop]);
    assert!(world.chat().is_empty(), "the model ends its answer itself");
    world.give(Input::Local(done(0, End::Stopped, 70)));
    assert_eq!(world.chat(), [done(0, End::Stopped, 70)]);
}

#[test]
fn whoever_takes_over_knows_what_was_said() {
    let mut world = World::with(&[big()]);
    world.say(0, "I am Kim");
    world.answer(HOME, "Hi Kim");
    world.choose(&[]);
    world.chat();
    world.say(0, "Who am I?");
    let recap = "This was said before:\nUser: I am Kim\nYou: Hi Kim\n\n";
    assert_eq!(world.local(), [facts(0, recap), say(0, "Who am I?")]);
    world.answer_here(0, "Kim");
    world.say(0, "Sure?");
    assert_eq!(world.local(), [say(0, "Sure?")], "told only once");
    world.answer_here(0, "Yes");

    world.choose(&[small()]);
    world.network.clear();
    world.say(0, "Bye");
    let question = world.answer(OTHER, "Bye");
    let messages = question["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 8);
    assert_eq!(messages[4]["content"], "Kim");
}

#[test]
fn what_is_told_again_stays_small() {
    let mut world = World::with(&[big()]);
    let long = "long ".repeat(800);
    for _ in 0..40 {
        world.say(0, &long);
        world
            .network
            .retain(|request| matches!(request, ConnectionRequest::Open { .. }));
        let question = world.answer(HOME, &long).to_string();
        assert!(question.len() < 40_000);
        world.network.clear();
    }
    world.choose(&[]);
    world.say(0, "Hi");
    let recap: usize = world
        .local()
        .iter()
        .map(|request| match request {
            ModelRequest::Facts { text, .. } => text.len(),
            _ => 0,
        })
        .sum();
    assert!((1000..3100).contains(&recap), "{recap}");
}

#[test]
fn a_chat_that_comes_back_sees_everything() {
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    world.answer(HOME, "Hello");
    world.choose(&[]);
    world.say(0, "Bye");
    world.give(Input::Local(said(0, "Good")));
    world.chat();
    world.local();
    world.give(Input::ChatLost);
    assert_eq!(world.local(), [ModelRequest::Stop]);
    world.give(Input::ChatConnected);
    assert_eq!(
        world.chat(),
        [
            history(true, "Hi", End::Finished),
            ModelEvent::By(Some(big())),
            history(false, "Hello", End::Finished),
            history(true, "Bye", End::Finished),
            ModelEvent::By(None),
            history(false, "Good", End::Stopped),
            ready(0, 90),
        ]
    );

    // The end of the answer before must not end the next one.
    world.say(0, "Go on");
    world.give(Input::Local(said(0, " old")));
    world.give(Input::Local(done(0, End::Stopped, 60)));
    assert!(world.chat().is_empty());
    world.answer_here(0, "New");
    assert_eq!(text(&world.chat()), "New");
}

#[test]
fn nobody_answers_for_a_chat_that_is_gone() {
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.give(Input::ChatLost);
    assert_eq!(world.network, [ConnectionRequest::Close { id }]);
    world.network.clear();
    world.give(Input::ChatConnected);
    world.chat();
    world.say(0, "Hi");
    assert_eq!(world.local().last(), Some(&say(0, "Hi")));
    assert!(world.network.is_empty(), "the user has to agree again");
}

#[test]
fn a_refused_model_stops_at_once() {
    let mut world = World::with(&[big(), small()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.accept(id);
    world.choose(&[small()]);
    assert_eq!(world.network, [ConnectionRequest::Close { id }]);
    assert_eq!(ends(&world.chat()), [End::Stopped]);

    world.network.clear();
    world.choose(&[big(), small()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.choose(&[big()]);
    world.network(ConnectionEvent::Closed { id });
    assert!(
        !world
            .network
            .iter()
            .any(|request| matches!(request, ConnectionRequest::Open { .. }))
    );
    assert_eq!(world.local().last(), Some(&say(0, "Hi")));
}

#[test]
fn a_new_chat_begins_for_everybody() {
    let mut world = World::new();
    world.say(0, "Hi");
    world.local();
    world.give(Input::Chat(ModelRequest::NewChat { chat: 1 }));
    assert_eq!(
        world.local(),
        [ModelRequest::Stop, ModelRequest::NewChat { chat: 1 }]
    );
    world.give(Input::Local(done(0, End::Stopped, 80)));
    assert!(world.chat().is_empty(), "not ready yet");
    world.give(Input::Local(ready(1, 90)));
    assert_eq!(world.chat(), [ready(1, 90)]);
    world.say(0, "old");
    assert!(world.local().is_empty());
    world.say(1, "Hi");
    assert_eq!(world.local(), [say(1, "Hi")], "nothing of the chat before");

    let mut world = World::with(&[big()]);
    world.say(0, "I am Kim");
    world.answer(HOME, "Hi Kim");
    world.chat();
    world.give(Input::Chat(ModelRequest::NewChat { chat: 1 }));
    assert_eq!(world.chat(), [ready(1, 100)], "does not wait for this PC");
    world.network.clear();
    world.say(1, "Hi");
    let question = world.answer(HOME, "Hello");
    assert_eq!(question["messages"].as_array().unwrap().len(), 2);
}

#[test]
fn the_conversation_survives_a_crash_of_the_local_model() {
    let mut world = World::new();
    world.say(0, "I am Kim");
    world.answer_here(0, "Hi Kim");
    world.say(0, "Who am I?");
    world.chat();
    world.local();
    world.give(Input::LocalLost);
    let events = world.chat();
    assert_eq!(ends(&events), [End::Interrupted]);
    assert_eq!(events.last(), Some(&ModelEvent::Loading(0)));
    world.give(Input::LocalConnected);
    world.give(Input::Local(ModelEvent::Loading(50)));
    world.give(Input::Local(ready(0, 100)));
    assert_eq!(world.chat(), [ModelEvent::Loading(50)]);
    assert_eq!(world.local(), [ModelRequest::NewChat { chat: 0 }]);
    world.give(Input::Local(ready(0, 90)));
    assert_eq!(world.chat(), [ready(0, 90)]);
    world.say(0, "Go on");
    let ModelRequest::Facts { text, .. } = &world.local()[0] else {
        panic!("knows nothing");
    };
    assert!(text.contains("I am Kim") && text.contains("Who am I?"));
}

#[test]
fn a_picker_that_crashed_learns_from_the_local_model() {
    let mut world = World::empty();
    world.give(Input::LocalConnected);
    world.give(Input::ChatConnected);
    for (text, last) in [("Hel", false), ("lo", true)] {
        world.give(Input::Local(ModelEvent::History {
            user: true,
            text: text.into(),
            last,
            end: End::Finished,
            view: false,
        }));
    }
    world.give(Input::Local(history(false, "Hi", End::Stopped)));
    world.give(Input::Local(ready(7, 50)));
    assert_eq!(
        world.chat(),
        [
            ModelEvent::Loading(0),
            history(true, "Hello", End::Finished),
            history(false, "Hi", End::Stopped),
            ready(7, 50),
        ]
    );
    world.say(7, "Go on");
    assert_eq!(world.local(), [say(7, "Go on")]);
}

#[test]
fn another_computer_helps_a_pc_without_a_model() {
    let mut world = World::empty();
    world.give(Input::ChatConnected);
    world.give(Input::NetworkConnected);
    world.give(Input::LocalConnected);
    let refusal = ModelEvent::Unavailable("too little memory".into());
    world.give(Input::Local(refusal.clone()));
    assert_eq!(world.chat(), [ModelEvent::Loading(0), refusal]);
    world.choose(&[big()]);
    let named = |chat| ModelEvent::Ready {
        name: String::new(),
        chat,
        left: 100,
    };
    assert_eq!(world.chat(), [ModelEvent::By(Some(big())), named(0)]);
    world.say(0, "Hi");
    world.answer(HOME, "Hello");
    assert_eq!(ends(&world.chat()), [End::Finished]);
    world.network.clear();
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.network(ConnectionEvent::Closed { id });
    let events = world.chat();
    assert_eq!(ends(&events), [End::Interrupted]);
    assert_eq!(events.last(), Some(&ModelEvent::By(Some(big()))));
}

#[test]
fn without_a_network_this_pc_answers() {
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    world.give(Input::NetworkLost);
    assert_eq!(world.chat(), [ModelEvent::By(None)]);
    world.answer_here(0, "Hello");
    world.chat();
    world.say(0, "Hi");
    world.answer_here(0, "Hello");
    world.chat();
    world.give(Input::NetworkConnected);
    assert_eq!(
        world.chat(),
        [ModelEvent::By(Some(big())), ready(0, 100)],
        "used again at once"
    );
}

#[test]
fn a_search_names_the_models_of_every_server() {
    let mut world = World::new();
    world.network(ConnectionEvent::Found(server(HOME)));
    let (first, to) = world.opened();
    assert_eq!(to, server(HOME));
    world.network(ConnectionEvent::Found(server(OTHER)));
    let (second, _) = world.opened();
    world.network(ConnectionEvent::Searched);
    let question = {
        world.network(ConnectionEvent::Opened { id: first });
        world.network.drain(..).next().unwrap()
    };
    assert!(matches!(question, ConnectionRequest::Send { data, .. }
        if data.starts_with(b"GET /v1/models HTTP/1.1\r\n")));
    world.data(first, &list(&["big", "tiny"]));
    assert_eq!(
        world.models(),
        [
            ModelsEvent::Found(big()),
            ModelsEvent::Found(model(HOME, "tiny")),
            ModelsEvent::Server {
                server: server(HOME),
                answers: true
            },
        ]
    );
    world.data(second, "SSH-2.0\r\n\r\n");
    assert_eq!(
        world.models(),
        [
            ModelsEvent::Server {
                server: server(OTHER),
                answers: false
            },
            ModelsEvent::Searched,
        ]
    );
    assert!(world.chat().is_empty() && world.local().is_empty());
}

#[test]
fn a_silent_server_does_not_hold_up_the_search() {
    let mut world = World::new();
    for port in 1..=6 {
        world.network(ConnectionEvent::Found(SocketAddrV4::new(
            [10, 0, 0, 9].into(),
            port,
        )));
    }
    world.network(ConnectionEvent::Searched);
    assert_eq!(world.network.len(), 4, "a few at once");
    for _ in 0..2 {
        assert_eq!(
            world.picker.deadline(),
            Some(world.now + Duration::from_secs(5))
        );
        world.wait(Duration::from_secs(5));
    }
    let events = world.models();
    assert_eq!(events.len(), 7);
    assert_eq!(events[6], ModelsEvent::Searched);
}

#[test]
fn asking_a_server_without_a_network_fails_at_once() {
    let mut world = World::new();
    world.give(Input::NetworkLost);
    world.give(Input::Models(ModelsRequest::Ask(server(HOME))));
    let failed = ModelsEvent::Server {
        server: server(HOME),
        answers: false,
    };
    assert_eq!(world.models(), [failed]);
    assert!(world.network.is_empty());
}

const VIEW: &str = r#"{"title":"T","values":{"a":1},"content":[{"text":"{a}"}]}"#;

fn wish(world: &mut World, text: &str) {
    world.give(Input::Chat(ModelRequest::View { chat: 0 }));
    world.say(0, text);
}

fn messages(question: &Value) -> Vec<(&str, &str)> {
    let all = question["messages"].as_array().unwrap().iter();
    all.map(|one| {
        (
            one["role"].as_str().unwrap(),
            one["content"].as_str().unwrap(),
        )
    })
    .collect()
}

#[test]
fn another_computer_makes_a_view() {
    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    world.answer(HOME, "Hello");
    world.chat();
    world.network.clear();
    world.give(Input::Chat(facts(0, "It is noon. ")));
    wish(&mut world, "One, please");
    world.cannot_write_parts(HOME);
    let (id, _) = world.opened();
    let question = world.accept(id);
    let question = body(&question);
    let format = &question["response_format"]["json_schema"];
    assert_eq!(format["schema"]["type"], "object");
    let said = messages(&question);
    assert_eq!(said[0], ("system", evolos_views::INSTRUCTIONS));
    assert_eq!(
        said[2..],
        [("assistant", "Hello"), ("user", "It is noon. One, please")]
    );
    world.data(id, HEAD);
    world.data(id, &word(&VIEW[..20]));
    assert!(world.chat().is_empty(), "nobody knows yet if it is valid");
    world.data(id, &(word(&VIEW[20..]) + "data: [DONE]\n\n"));
    let events = world.chat();
    assert_eq!(text(&events), VIEW);
    assert_eq!(ends(&events), [End::Finished]);

    world.network.clear();
    world.say(0, "Thanks");
    let question = world.answer(HOME, "Sure");
    assert!(question.get("response_format").is_none(), "only one view");
    let said = messages(&question);
    assert_eq!(said[4], ("assistant", "I built the view \"T\"."));
}

#[test]
fn a_server_that_knows_no_schemas_is_asked_without() {
    let refusals: [&[&str]; 3] = [
        &["HTTP/1.1 400 Bad Request\r\n\r\n"],
        &["HTTP/1.1 500 Internal Server Error\r\n\r\n"],
        &[HEAD, "data: {\"error\":\"no grammar\"}\n\n"],
    ];
    for refusal in refusals {
        let mut world = World::with(&[big(), small()]);
        wish(&mut world, "Hi");
        world.cannot_write_parts(HOME);
        let (id, _) = world.opened();
        world.accept(id);
        for part in refusal {
            world.data(id, part);
        }
        let (id, to) = world.opened();
        assert_eq!(to, server(HOME));
        let question = world.accept(id);
        assert!(body(&question).get("response_format").is_none());
        world.data(id, refusal[0]);
        for part in &refusal[1..] {
            world.data(id, part);
        }
        let next = [ModelEvent::By(Some(small())), begins(Format::Parts)];
        assert_eq!(world.chat(), next);
        world.cannot_write_parts(OTHER);
        world.answer(OTHER, &format!("```json\n{VIEW}\n```"));
        assert_eq!(ends(&world.chat()), [End::Finished]);
    }
}

#[test]
fn a_mistake_can_be_corrected_once() {
    let wrong = VIEW.replace("{a}", "{b}");
    let mut world = World::with(&[big(), small()]);
    wish(&mut world, "Hi");
    world.cannot_write_parts(HOME);
    world.answer(HOME, &wrong);
    let (id, _) = world.opened();
    let question = body(&world.accept(id));
    let said = messages(&question);
    assert_eq!(said[1..3], [("user", "Hi"), ("assistant", wrong.as_str())]);
    let reason = evolos_views::check(&wrong).unwrap_err().model;
    assert!(said[3].0 == "user" && said[3].1.contains(&reason));
    assert!(question.get("response_format").is_some());
    world.data(id, &(HEAD.to_owned() + &word(VIEW) + "data: [DONE]\n\n"));
    assert_eq!(text(&world.chat()), VIEW);

    let mut world = World::with(&[big(), small()]);
    wish(&mut world, "Hi");
    world.cannot_write_parts(HOME);
    world.answer(HOME, &wrong);
    world.answer(HOME, &wrong);
    let next = [ModelEvent::By(Some(small())), begins(Format::Parts)];
    assert_eq!(world.chat(), next);
    world.cannot_write_parts(OTHER);
    world.answer(OTHER, &wrong);
    world.answer(OTHER, "I cannot do that.");
    let next = [ModelEvent::By(None), begins(Format::Json)];
    assert_eq!(world.chat(), next);
    assert_eq!(
        world.local(),
        [ModelRequest::View { chat: 0 }, say(0, "Hi")]
    );
    world.answer_here(0, VIEW);
    let events = world.chat();
    assert_eq!(text(&events), VIEW);
    assert_eq!(next_by(&events), Some(big()), "it still can chat");
}

#[test]
fn half_a_view_is_never_shown() {
    let failures: [fn(&mut World, u32); 4] = [
        |world, id| world.network(ConnectionEvent::Closed { id }),
        |world, _| world.wait(FIRST_WORD_LIMIT),
        |world, id| world.data(id, &word(&"x".repeat(LONGEST_VIEW))),
        |world, id| {
            let end = json!({ "choices": [{ "delta": {}, "finish_reason": "length" }] });
            world.data(id, &format!("data: {end}\n\ndata: [DONE]\n\n"));
        },
    ];
    for (number, fail) in failures.into_iter().enumerate() {
        let mut world = World::with(&[big(), small()]);
        wish(&mut world, "Hi");
        world.cannot_write_parts(HOME);
        let (id, _) = world.opened();
        world.accept(id);
        world.data(id, HEAD);
        world.data(id, &word(&VIEW[..30]));
        fail(&mut world, id);
        let next = [ModelEvent::By(Some(small())), begins(Format::Parts)];
        assert_eq!(world.chat(), next, "{number}");
        let (id, to) = world.opened();
        assert_eq!(to, server(OTHER));
        world.give(Input::Chat(ModelRequest::Stop));
        world.network(ConnectionEvent::Closed { id });
        let events = world.chat();
        assert_eq!(ends(&events), [End::Stopped]);
        assert_eq!(text(&events), "");
    }
}

#[test]
fn this_pc_makes_a_view() {
    let mut world = World::new();
    world.give(Input::Chat(ModelRequest::View { chat: 5 }));
    world.say(0, "Hi");
    assert_eq!(world.local(), [say(0, "Hi")]);
    world.answer_here(0, "Hello");
    world.give(Input::Chat(facts(0, "It is noon. ")));
    wish(&mut world, "One, please");
    let view = ModelRequest::View { chat: 0 };
    let expected = [view, facts(0, "It is noon. "), say(0, "One, please")];
    assert_eq!(world.local(), expected);
    world.answer_here(0, VIEW);
    assert_eq!(text(&world.chat()), "Hello".to_owned() + VIEW);

    world.say(0, "Thanks");
    let recap = "This was said before:\nUser: One, please\nYou: I built the view \"T\".\n\n";
    assert_eq!(world.local(), [facts(0, recap), say(0, "Thanks")]);
    world.answer_here(0, "Sure");
    world.say(0, "Bye");
    assert_eq!(world.local(), [say(0, "Bye")]);
}

/// Nobody can crash the picker or make it answer without a question.
#[test]
fn a_chat_that_comes_back_knows_which_answers_are_views() {
    let mut world = World::new();
    wish(&mut world, "One");
    world.answer_here(0, VIEW);
    world.say(0, "Write JSON");
    world.answer_here(0, VIEW);
    wish(&mut world, "Two");
    world.give(Input::Local(said(0, &VIEW[..20])));
    world.give(Input::ChatLost);
    world.chat();
    world.give(Input::ChatConnected);
    let is_view = |event: &ModelEvent| match event {
        ModelEvent::History { view, .. } => Some(*view),
        _ => None,
    };
    let views: Vec<bool> = world.chat().iter().filter_map(is_view).collect();
    assert_eq!(views, [false, true, false, false, false, true]);
}

#[test]
fn a_picker_that_crashed_still_knows_which_answers_are_views() {
    let mut world = World::empty();
    world.give(Input::LocalConnected);
    world.give(Input::NetworkConnected);
    world.give(Input::ChatConnected);
    for (user, text) in [(true, "One, please"), (false, VIEW)] {
        world.give(Input::Local(ModelEvent::History {
            user,
            text: text.into(),
            last: true,
            end: End::Finished,
            view: !user,
        }));
    }
    world.give(Input::Local(ready(0, 50)));
    world.choose(&[big()]);
    world.say(0, "Thanks");
    let question = world.answer(HOME, "Sure");
    let said = messages(&question);
    assert_eq!(said[2], ("assistant", "I built the view \"T\"."));
}

const OFFERS: &str = r#"{"views":[{"id":"tip","about":"Splits a bill","words":"bill","fields":[]}],"today":"","is_open":false}"#;
const NO_OFFERS: &str = r#"{"views":[],"today":"","is_open":false}"#;
const CHOICE: &str = r#"{"view":"tip","values":{}}"#;
const CHANGE: &str = r#"{"view":"open","values":{}}"#;

fn form(chat: u32, text: &str) -> ModelRequest {
    let text = text.into();
    ModelRequest::Form { chat, text }
}

fn wish_with(world: &mut World, offers: &str) {
    let (first, second) = offers.split_at(10);
    world.give(Input::Chat(form(0, first)));
    world.give(Input::Chat(form(0, second)));
    wish(world, "Split it");
}

#[test]
fn small_models_choose_and_large_ones_build() {
    for (name, chooses) in [
        ("gemma3:4b", true),
        ("Qwen3-1.7B-GGUF", true),
        ("gemma-3n-E4B-it", true),
        ("qwen3-coder:30b-a3b", false),
        ("gpt-oss:120b", false),
        ("web", false),
        ("big", false),
    ] {
        let mut world = World::with(&[model(HOME, name)]);
        wish_with(&mut world, OFFERS);
        world.cannot_write_parts(HOME);
        let answer = if chooses { CHOICE } else { VIEW };
        let question = world.answer(HOME, answer);
        let (_, system) = messages(&question)[0];
        assert_eq!(system.contains("Splits a bill"), chooses, "{name}");
        assert_eq!(system == evolos_views::INSTRUCTIONS, !chooses, "{name}");
        let schema = question["response_format"].to_string();
        assert_eq!(schema.contains("tip"), chooses, "{name}");
        assert_eq!(text(&world.chat()), answer);
    }
}

#[test]
fn a_choice_that_does_not_exist_is_corrected() {
    let mut world = World::with(&[model(HOME, "small:4b")]);
    wish_with(&mut world, OFFERS);
    world.cannot_write_parts(HOME);
    world.answer(HOME, r#"{"view":"cake"}"#);
    let question = world.answer(HOME, CHOICE);
    let (_, correction) = messages(&question)[3];
    assert!(correction.contains("name of a tool"));
    assert_eq!(text(&world.chat()), CHOICE);
    world.network.clear();
    world.say(0, "Thanks");
    let question = world.answer(HOME, "Sure");
    let opened = "I opened the ready-made view \"tip\".";
    assert_eq!(messages(&question)[2], ("assistant", opened));
}

#[test]
fn a_choice_needs_no_facts_and_is_remembered_in_words() {
    let mut world = World::with(&[model(HOME, "small:4b")]);
    world.give(Input::Chat(facts(0, "The open view")));
    wish_with(&mut world, OFFERS);
    world.cannot_write_parts(HOME);
    let question = world.answer(HOME, CHOICE);
    assert!(!question.to_string().contains("The open view"));
    wish_with(&mut world, &OFFERS.replace("tip", "open"));
    world.cannot_write_parts(HOME);
    world.answer(HOME, CHANGE);
    wish_with(&mut world, OFFERS);
    world.cannot_write_parts(HOME);
    world.answer(HOME, evolos_views::NOTHING);
    world.say(0, "Thanks");
    let question = world.answer(HOME, "Sure");
    let said = messages(&question);
    for (at, summary) in [
        (2, "I opened the ready-made view \"tip\"."),
        (4, "I changed the open view."),
        (6, "There is no ready-made view for this."),
    ] {
        assert_eq!(said[at], ("assistant", summary));
    }
}

#[test]
fn this_pc_chooses_a_view() {
    let mut world = World::new();
    wish_with(&mut world, OFFERS);
    let view = ModelRequest::View { chat: 0 };
    let expected = [view, form(0, OFFERS), say(0, "Split it")];
    assert_eq!(world.local(), expected);
    world.answer_here(0, CHOICE);
    world.give(Input::Chat(facts(0, "The open view")));
    wish_with(&mut world, OFFERS);
    let is_fact = |one: &ModelRequest| matches!(one, ModelRequest::Facts { .. });
    assert!(!world.local().iter().any(is_fact), "the offers say it");
    world.answer_here(0, CHANGE);
    wish(&mut world, "Another one");
    let is_form = |one: &ModelRequest| matches!(one, ModelRequest::Form { .. });
    assert!(!world.local().iter().any(is_form));
    world.answer_here(0, VIEW);
    world.give(Input::Chat(form(0, OFFERS)));
    world.say(0, "A question");
    assert!(!world.local().iter().any(is_form));
}

#[test]
fn without_offers_nobody_has_to_choose() {
    for models in [&[][..], &[model(HOME, "small:4b")]] {
        let mut world = World::new();
        world.choose(models);
        world.chat();
        wish_with(&mut world, NO_OFFERS);
        if !models.is_empty() {
            world.answer(HOME, "I cannot do that.");
            world.network.clear();
        }
        assert!(world.local().is_empty() && world.network.is_empty());
        let events = world.chat();
        assert!(text(&events).ends_with(evolos_views::NOTHING));
        assert_eq!(ends(&events), [End::Finished]);
    }
    let mut world = World::with(&[big()]);
    wish_with(&mut world, NO_OFFERS);
    world.cannot_write_parts(HOME);
    world.answer(HOME, VIEW);
    assert_eq!(text(&world.chat()), VIEW);
}

const PARTS: &str = "=== view\n{\"title\":\"Cards\",\"content\":[{\"element\":\"card\"}]}\n\
                     === element card\n{\"size\":[1,2],\"content\":[]}\n\
                     === processes\n// Mixes.\nfunction mix() {}\n";

fn open(world: &mut World, text: &str) {
    for part in evolos_protocol::parts(text) {
        let text = part.into();
        world.give(Input::Chat(ModelRequest::Open { chat: 0, text }));
    }
}

fn repair(world: &mut World, text: &str) {
    let (first, second) = text.split_at(3);
    for (text, last) in [(first, false), (second, true)] {
        let text = text.into();
        world.give(Input::Chat(ModelRequest::Repair {
            chat: 0,
            text,
            last,
        }));
    }
}

fn cloud_ends(world: &mut World, id: u32) {
    let data = b"data: [DONE]\n\n".to_vec();
    world.cloud(PostEvent::Data { id, data });
}

#[test]
fn other_computers_build_views_in_parts() {
    for name in ["big", "small:4b"] {
        let mut world = World::with(&[model(HOME, name)]);
        world.give(Input::Chat(facts(0, "It is noon. ")));
        wish_with(&mut world, OFFERS);
        assert_eq!(world.chat(), [begins(Format::Parts)]);
        let (id, _) = world.opened();
        let question = body(&world.accept(id));
        assert!(question.get("response_format").is_none(), "{name}");
        let expected = [
            ("system", evolos_view_parts::INSTRUCTIONS),
            ("user", "It is noon. Split it"),
        ];
        assert_eq!(messages(&question), expected);
        world.data(id, HEAD);
        world.data(id, &word(&PARTS[..30]));
        assert_eq!(world.chat(), [said(0, &PARTS[..30])], "seen at once");
        world.data(id, &(word(&PARTS[30..]) + "data: [DONE]\n\n"));
        let events = world.chat();
        assert_eq!(text(&events), PARTS[30..]);
        assert_eq!(ends(&events), [End::Finished]);
        world.network.clear();
        world.say(0, "Thanks");
        let question = world.answer(HOME, "Sure");
        let summary = ("assistant", "I built the view \"Cards\".");
        assert_eq!(messages(&question)[2], summary);
    }
}

#[test]
fn a_change_goes_into_the_open_view() {
    let mut world = with_cloud();
    open(&mut world, PARTS);
    wish(&mut world, "Mix them");
    let (id, question) = world.asked();
    let asked = messages(&question)[1].1.to_owned();
    assert!(asked.contains("function mix()") && asked.ends_with("Mix them"));
    world.cloud_writes(id, "=== processes\n// Turns.\nfunction turn() {}\n");
    cloud_ends(&mut world, id);
    world.chat();
    world.cloud.clear();
    repair(&mut world, "turn is wrong");
    let (_, question) = world.asked();
    let said = messages(&question);
    assert!(said[2].1.contains("=== element card") && said[2].1.contains("turn()"));
    assert!(!said[2].1.contains("mix()"), "the change takes its place");

    let mut world = with_cloud();
    open(&mut world, VIEW);
    wish(&mut world, "Larger");
    let (_, question) = world.asked();
    let asked = messages(&question)[1].1.to_owned();
    assert!(asked.contains(VIEW) && asked.contains("older format"));
}

#[test]
fn a_model_corrects_its_parts_twice() {
    let mut world = with_cloud();
    wish(&mut world, "Cards");
    let (id, _) = world.asked();
    world.cloud_writes(id, PARTS);
    cloud_ends(&mut world, id);
    assert_eq!(ends(&world.chat()), [End::Finished]);
    for _ in 0..2 {
        world.cloud.clear();
        repair(&mut world, "In card: no size");
        assert_eq!(world.chat(), [begins(Format::Repair)]);
        let (id, question) = world.asked();
        let said = messages(&question);
        assert_eq!(said[1], ("user", "Cards"));
        assert!(said[2].0 == "assistant" && said[2].1.contains("function mix()"));
        assert_eq!(said[3], ("user", "In card: no size"));
        world.cloud_writes(id, "=== element card\n{\"size\":[3,4]}\n");
        cloud_ends(&mut world, id);
        assert_eq!(ends(&world.chat()), [End::Finished]);
    }
    world.cloud.clear();
    repair(&mut world, "In card: no size");
    assert!(world.cloud.is_empty());
    assert_eq!(ends(&world.chat()), [End::Unable]);
    repair(&mut world, "Again");
    assert_eq!(ends(&world.chat()), [End::Unable], "nobody waits forever");
}

#[test]
fn a_model_at_home_gets_a_schema_if_corrections_do_not_help() {
    let mut world = World::with(&[big()]);
    wish(&mut world, "Cards");
    world.answer(HOME, PARTS);
    for _ in 0..2 {
        world.network.clear();
        repair(&mut world, "Wrong");
        world.answer(HOME, PARTS);
    }
    world.chat();
    world.network.clear();
    repair(&mut world, "Wrong");
    assert_eq!(world.chat(), [begins(Format::Json)]);
    let question = world.answer(HOME, VIEW);
    assert!(question["response_format"].is_object());
    assert_eq!(messages(&question).len(), 2, "it begins anew");
    let events = world.chat();
    assert_eq!(
        (text(&events).as_str(), ends(&events)),
        (VIEW, vec![End::Finished])
    );

    // It could not change a view in parts that way.
    world.network.clear();
    open(&mut world, PARTS);
    wish(&mut world, "Larger");
    world.answer(HOME, "I cannot do that.");
    assert_eq!(ends(&world.chat()), [End::Unable]);
}

#[test]
fn the_model_on_this_pc_takes_over_in_the_old_format() {
    let mut world = with_cloud();
    open(&mut world, VIEW);
    wish(&mut world, "Larger");
    let (id, _) = world.asked();
    world.cloud_writes(id, PARTS);
    world.chat();
    world.cloud(PostEvent::Failed {
        id,
        problem: FetchProblem::Unreachable,
    });
    let expected = [ModelEvent::By(None), begins(Format::Json)];
    assert_eq!(world.chat(), expected);
    let about = evolos_views::about_open_view(VIEW);
    let view = ModelRequest::View { chat: 0 };
    assert_eq!(world.local(), [view, facts(0, &about), say(0, "Larger")]);
    world.answer_here(0, VIEW);
    assert_eq!(text(&world.chat()), VIEW);

    let mut world = World::new();
    open(&mut world, PARTS);
    wish(&mut world, "Larger");
    assert!(world.local().is_empty(), "it cannot read parts");
    assert_eq!(ends(&world.chat()), [End::Unable]);
}

#[test]
fn an_answer_in_parts_without_end_is_cut() {
    let mut world = with_cloud();
    wish(&mut world, "Cards");
    let (id, _) = world.asked();
    world.cloud_writes(id, PARTS);
    for _ in 0..=LONGEST_PARTS / 1000 {
        let data = word(&"x".repeat(1000)).into();
        world.cloud(PostEvent::Data { id, data });
    }
    assert_eq!(ends(&world.chat()), [End::TooLong]);
}

#[test]
fn any_message_at_any_time_is_fine() {
    let mut random = 1u32;
    let mut next = move |below: u32| {
        random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (random >> 16) % below
    };
    for _ in 0..300 {
        let mut world = World::empty();
        let (mut asked, mut answered) = (0, 0);
        for _ in 0..200 {
            let chat = next(2);
            let id = next(12);
            let answer = |event| Input::Cloud(CloudEvent::Answer(event));
            let input = match next(40) {
                0 => Input::ChatConnected,
                1 => Input::ChatLost,
                2 | 3 => {
                    asked += 1;
                    Input::Chat(say(chat, "Hi"))
                }
                4 => Input::Chat(ModelRequest::Stop),
                5 => Input::Chat(ModelRequest::NewChat { chat }),
                6 => Input::Chat(facts(chat, "x")),
                7 => Input::Models(ModelsRequest::Use(vec![
                    big(),
                    cloudy(),
                    model(OTHER, "small:1b"),
                ])),
                8 => Input::Models(ModelsRequest::Use(vec![])),
                9 => Input::Models(ModelsRequest::Ask(server(HOME))),
                10 => Input::LocalConnected,
                11 => Input::LocalLost,
                12 | 13 => Input::Local(ready(chat, 50)),
                14 => Input::Local(said(chat, "x")),
                15 => Input::Local(done(chat, End::Finished, 0)),
                16 => Input::Local(history(chat == 0, "x", End::Full)),
                17 => Input::NetworkConnected,
                18 => Input::NetworkLost,
                19 => Input::Network(ConnectionEvent::Found(server(OTHER))),
                20 => Input::Network(ConnectionEvent::Searched),
                21 => Input::Network(ConnectionEvent::Opened { id }),
                22 => Input::Network(ConnectionEvent::Data {
                    id,
                    data: format!("{HEAD}{}", word("x")).into(),
                }),
                23 => Input::Network(ConnectionEvent::Data {
                    id,
                    data: b"data: [DONE]\n".into(),
                }),
                24 => Input::Network(ConnectionEvent::Closed { id }),
                25 => Input::Chat(ModelRequest::View { chat }),
                26 => Input::Chat(form(chat, OFFERS)),
                27 => Input::Chat(ModelRequest::Words { chat }),
                28 => Input::CloudConnected,
                29 => Input::CloudLost,
                30 | 31 => Input::Cloud(CloudEvent::Models(vec![cloudy()])),
                32 => Input::Cloud(CloudEvent::Models(vec![])),
                33 => answer(PostEvent::Data {
                    id,
                    data: word("x").into(),
                }),
                34 => answer(PostEvent::Answer { id, status: 401 }),
                35 => answer(PostEvent::Done { id }),
                36 => Input::Chat(ModelRequest::Open {
                    chat,
                    text: ["x", PARTS, VIEW][next(3) as usize].into(),
                }),
                37 => {
                    asked += 1;
                    Input::Chat(ModelRequest::Repair {
                        chat,
                        text: "x".into(),
                        last: next(2) == 0,
                    })
                }
                38 => Input::Network(ConnectionEvent::Data {
                    id,
                    data: format!("{HEAD}{}data: [DONE]\n\n", word(PARTS)).into(),
                }),
                _ => {
                    world.now += Duration::from_secs(next(100).into());
                    Input::Nothing
                }
            };
            world.give(input);
            answered += ends(&world.chat()).len();
            assert!(answered <= asked);
            let deadline = world.picker.deadline();
            assert!(deadline.is_none_or(|deadline| deadline > world.now));
        }
    }
}

/// The keys are open, and nothing else was chosen.
fn with_cloud() -> World {
    let mut world = World::new();
    world.open_keys(&[cloudy()]);
    world.choose(&[cloudy()]);
    let by = ModelEvent::By(Some(cloudy()));
    assert_eq!(world.chat(), [by, ready(0, 100)]);
    world
}

#[test]
fn a_model_on_the_internet_answers() {
    let mut world = with_cloud();
    world.give(Input::Chat(facts(0, "It is noon. ")));
    world.say(0, "Hi");
    let (id, question) = world.asked();
    assert_eq!(question["model"], "cloudy");
    assert_eq!(question["messages"][1]["content"], "It is noon. Hi");
    world.cloud_writes(id, "Hello");
    let data = b"data: [DONE]\n\n".to_vec();
    world.cloud(PostEvent::Data { id, data });
    world.cloud(PostEvent::Done { id });
    let events = world.chat();
    assert_eq!(text(&events), "Hello");
    assert_eq!(ends(&events), [End::Finished]);
    assert_eq!(world.cloud, [CloudRequest::Stop]);
    assert!(world.network.is_empty() && world.local().is_empty());
}

#[test]
fn an_open_key_alone_sends_nothing_to_the_internet() {
    let mut world = World::new();
    world.open_keys(&[cloudy()]);
    world.say(0, "Hi");
    assert_eq!(world.local(), [say(0, "Hi")]);
    assert!(world.cloud.is_empty() && world.chat().is_empty());
}

#[test]
fn without_its_key_nobody_asks_a_model_on_the_internet() {
    let mut world = World::new();
    world.choose(&[cloudy()]);
    assert_eq!(world.chat(), []);
    world.say(0, "Hi");
    world.answer_here(0, "Hello");
    assert!(world.cloud.is_empty());
    world.chat();
    world.open_keys(&[cloudy()]);
    assert_eq!(next_by(&world.chat()), Some(cloudy()));
    world.open_keys(&[]);
    assert_eq!(world.chat()[0], ModelEvent::By(None));

    let mut world = World::empty();
    world.give(Input::ChatConnected);
    world.give(Input::Local(ModelEvent::Unavailable("too old".into())));
    world.choose(&[cloudy()]);
    let locked = ModelEvent::Unavailable("the keys are locked".into());
    assert_eq!(world.chat().last(), Some(&locked));
}

#[test]
fn if_the_internet_fails_the_next_one_answers() {
    let failures: [fn(u32) -> CloudEvent; 5] = [
        |id| CloudEvent::Answer(PostEvent::Answer { id, status: 401 }),
        |id| CloudEvent::Answer(PostEvent::Answer { id, status: 404 }),
        |id| CloudEvent::Answer(PostEvent::Answer { id, status: 429 }),
        |id| CloudEvent::Answer(PostEvent::Done { id }),
        |id| {
            let problem = FetchProblem::Offline;
            CloudEvent::Answer(PostEvent::Failed { id, problem })
        },
    ];
    for fail in failures {
        let mut world = World::new();
        world.open_keys(&[cloudy()]);
        world.choose(&[cloudy(), big()]);
        world.say(0, "Hi");
        let (id, _) = world.asked();
        world.give(Input::Cloud(fail(id)));
        assert_eq!(world.cloud, [CloudRequest::Stop]);
        world.chat();
        world.answer(HOME, "Hello");
        assert_eq!(text(&world.chat()), "Hello");
        world.say(0, "Again");
        assert_eq!(world.cloud, [CloudRequest::Stop], "not so soon");
        world.answer(HOME, "Yes");
        world.cloud.clear();
        world.wait(PAUSE);
        world.say(0, "Later");
        world.asked();
    }
}

#[test]
fn the_ways_to_other_models_are_apart() {
    let mut world = with_cloud();
    world.say(0, "Hi");
    let (id, _) = world.asked();
    world.give(Input::NetworkLost);
    world.cloud(PostEvent::Failed {
        id: id + 1,
        problem: FetchProblem::Broken,
    });
    world.network(ConnectionEvent::Closed { id });
    world.cloud_writes(id, "Hel");
    world.give(Input::CloudLost);
    let events = world.chat();
    assert_eq!(
        (text(&events).as_str(), &ends(&events)[..]),
        ("Hel", &[End::Interrupted][..])
    );
    assert_eq!(next_by(&events), None);

    let mut world = World::with(&[big()]);
    world.say(0, "Hi");
    let (id, _) = world.opened();
    world.give(Input::CloudLost);
    world.cloud_writes(id, "no");
    assert_eq!(world.chat(), []);
}

#[test]
fn a_model_on_the_internet_may_think_for_a_while() {
    let mut world = with_cloud();
    world.say(0, "Hi");
    let (id, _) = world.asked();
    world.wait(FIRST_WORD_LIMIT - Duration::from_secs(1));
    world.cloud(PostEvent::Answer { id, status: 200 });
    let thought = r#"data: {"choices":[{"delta":{"content":[{"type":"thinking"}]}}]}"#;
    let data = format!("{thought}\n\n").into_bytes();
    world.cloud(PostEvent::Data { id, data });
    assert_eq!(world.chat(), [ModelEvent::Thinking { chat: 0 }]);
    let data = format!("{thought}\n\n").into_bytes();
    world.cloud(PostEvent::Data { id, data });
    assert_eq!(world.chat(), [], "once is enough");
    world.wait(FIRST_WORD_LIMIT - Duration::from_secs(1));
    world.cloud_writes(id, "Hello");
    assert_eq!(text(&world.chat()), "Hello");
    world.wait(FIRST_WORD_LIMIT);
    assert_eq!(ends(&world.chat()), [End::Interrupted]);
}

#[test]
fn a_model_on_the_internet_makes_a_view() {
    let mut world = with_cloud();
    wish(&mut world, "A list");
    let (id, question) = world.asked();
    assert!(question.get("response_format").is_none());
    // The chat says what is wrong, as it can open views.
    world.cloud_writes(id, "I cannot do that.");
    cloud_ends(&mut world, id);
    assert_eq!(ends(&world.chat()), [End::Finished]);
    world.cloud.clear();
    repair(&mut world, "There are no parts");
    let (id, question) = world.asked();
    let said = messages(&question);
    assert_eq!(said[2], ("assistant", "I cannot do that."));
    world.chat();
    world.cloud(PostEvent::Answer { id, status: 422 });
    let next = [ModelEvent::By(None), begins(Format::Json)];
    assert_eq!(world.chat(), next);
}

#[test]
fn a_question_that_is_too_long_stays_here() {
    let mut world = with_cloud();
    let long = "\\".repeat(MAX_TEXT);
    for _ in 0..MAX_POST / MAX_TEXT / 2 - 5 {
        world.give(Input::Chat(ModelRequest::Say {
            chat: 0,
            text: long.clone(),
            last: false,
        }));
        world.give(Input::Chat(facts(0, &long)));
    }
    world.say(0, "Hi");
    assert!(world.cloud.is_empty());
    assert!(!world.local().is_empty());
}

/// Asks in two parts, as a long question comes.
fn ask_alone(world: &mut World, text: &str) {
    let chat = 0;
    let (first, rest) = text.split_at(text.len() / 2);
    for (text, last) in [(first, false), (rest, true)] {
        let text = text.into();
        world.give(Input::Chat(ModelRequest::Ask { chat, text, last }));
    }
}

#[test]
fn a_question_that_stands_alone_leaves_no_trace() {
    let mut world = World::with(&[big()]);
    world.say(0, "My name is Ada.");
    world.answer(HOME, "Hello Ada.");
    world.chat();

    ask_alone(&mut world, "Which files describe this reader?");
    let question = world.answer(HOME, "sys/dev/usb/reader.c");
    let alone = [("user", "Which files describe this reader?")];
    assert_eq!(messages(&question), alone);
    let events = world.chat();
    assert_eq!(text(&events), "sys/dev/usb/reader.c");
    assert_eq!(ends(&events), [End::Finished]);

    world.say(0, "What is my name?");
    let question = world.answer(HOME, "Ada.").to_string();
    assert!(question.contains("Hello Ada.") && !question.contains("reader"));
    world.chat();
    world.give(Input::ChatConnected);
    let told = format!("{:?}", world.chat());
    assert!(told.contains("Hello Ada.") && !told.contains("reader"));
}

#[test]
fn only_strong_models_answer_what_stands_alone() {
    let mut world = World::new();
    ask_alone(&mut world, "How does it work?");
    assert_eq!(ends(&world.chat()), [End::Unable]);
    assert_eq!(world.local(), []);

    let tiny = model(HOME, "gemma3:4b");
    let mut world = World::with(&[tiny.clone(), small()]);
    ask_alone(&mut world, "How does it work?");
    let (id, to) = world.opened();
    assert_eq!(to, server(OTHER));
    assert_eq!(world.chat(), [ModelEvent::By(Some(small()))]);
    // Nobody is left, and the model on this PC would only guess.
    world.network(ConnectionEvent::Offline { id });
    assert_eq!(ends(&world.chat()), [End::Unable]);
    assert_eq!(world.local(), []);

    let mut world = World::with(&[big()]);
    ask_alone(&mut world, "How does it work?");
    world.opened();
    world.give(Input::Chat(ModelRequest::Stop));
    assert_eq!(ends(&world.chat()), [End::Stopped]);
}

#[test]
fn what_stands_alone_has_limits_too() {
    let mut world = World::with(&[big()]);
    ask_alone(&mut world, &"a".repeat(LONGEST_ALONE + 1));
    assert_eq!(ends(&world.chat()), [End::Unable]);

    // Nothing of it is left for the next one.
    ask_alone(&mut world, &"b".repeat(LONGEST_ALONE));
    let (id, _) = world.opened();
    let question = body(&world.accept(id));
    assert_eq!(messages(&question)[0].1.len(), LONGEST_ALONE);
    world.data(id, HEAD);
    let piece = "c".repeat(1 << 10);
    for _ in 0..=LONGEST_ALONE_ANSWER >> 10 {
        world.data(id, &word(&piece));
    }
    let events = world.chat();
    assert_eq!(ends(&events), [End::TooLong]);
    assert_eq!(text(&events).len(), LONGEST_ALONE_ANSWER);
}

fn claude(name: &str) -> RemoteModel {
    RemoteModel {
        server: Server::Cloud(Cloud::Claude),
        name: name.into(),
    }
}

/// Asks with a photo of so many bytes.
fn show(world: &mut World, bytes: usize) {
    let chat = 0;
    world.give(Input::Chat(ModelRequest::Search { chat }));
    for data in vec![7; bytes].chunks(MAX_TEXT) {
        let data = data.into();
        world.give(Input::Chat(ModelRequest::See { chat, data }));
    }
    ask_alone(world, "What is this?");
}

#[test]
fn only_a_model_with_eyes_gets_a_photo() {
    let mut world = World::with(&[big()]);
    show(&mut world, 10);
    assert_eq!(ends(&world.chat()), [End::Unable]);
    assert!(world.network.is_empty() && world.local().is_empty());

    let models = [big(), claude("claude-sonnet-5-6")];
    let mut world = World::with(&models);
    world.open_keys(&models[1..]);
    show(&mut world, MAX_PHOTO);
    let (id, model, question) = world.asked_somebody();
    assert_eq!(model, models[1]);
    assert_eq!(question["tools"][0]["name"], "web_search");
    let content = &question["messages"][0]["content"];
    let photo = content[0]["source"]["data"].as_str().unwrap();
    assert_eq!(photo.len(), MAX_PHOTO.div_ceil(3) * 4);
    assert_eq!(content[1]["text"], "What is this?");
    world.cloud(PostEvent::Failed {
        id,
        problem: FetchProblem::Broken,
    });
    // Nobody else gets it, whatever happens.
    assert_eq!(ends(&world.chat()), [End::Unable]);
    assert!(world.network.is_empty() && world.local().is_empty());

    // Nothing of it is left for the next question.
    ask_alone(&mut world, "How are you?");
    let question = world.answer(HOME, "Fine.").to_string();
    assert!(!question.contains("web_search") && !question.contains("image"));
}

#[test]
fn a_photo_that_is_too_long_is_not_cut() {
    let model = claude("claude-sonnet-5-6");
    let mut world = World::with(&[big(), model.clone()]);
    world.open_keys(&[model]);
    show(&mut world, MAX_PHOTO + 1);
    assert_eq!(ends(&world.chat()), [End::Unable]);
}

const LOOKS_UP: &str = r#"{"name": "more_functions", "arguments": {"about": "music"}}"#;
const PLAYS: &str = r#"{"name": "choose", "arguments": {"what": "play_song", "name": "So What"}}"#;

#[test]
fn a_model_looks_something_up_before_it_answers() {
    let mut world = World::with(&[big(), small()]);
    world.say(0, "Play So What");
    let question = world.answer(HOME, LOOKS_UP);
    let about = question["messages"][0]["content"].as_str().unwrap();
    assert!(about.contains("more_functions") && !about.contains("play_song"));
    assert_eq!(text(&world.chat()), "", "nobody sees this");

    let question = world.answer(HOME, PLAYS);
    let said = question["messages"].as_array().unwrap();
    let who: Vec<_> = said
        .iter()
        .map(|one| one["role"].as_str().unwrap())
        .collect();
    assert_eq!(who, ["system", "user", "assistant", "user"]);
    assert_eq!(said[1]["content"], "Play So What");
    assert_eq!(said[2]["content"], LOOKS_UP);
    let functions = said[3]["content"].as_str().unwrap();
    assert!(functions.contains("play_song") && !functions.contains("join_wifi"));
    let events = world.chat();
    assert_eq!(text(&events), PLAYS);
    assert_eq!(ends(&events), [End::Finished]);

    // The next question does not know of it.
    world.say(0, "Thanks");
    let question = world.answer(HOME, "You are welcome");
    assert!(
        !question
            .to_string()
            .contains("more_functions\\\", \\\"arguments")
    );
    assert!(question.to_string().contains("So What"));
}

#[test]
fn only_a_lookup_is_held_back() {
    let mut world = World::with(&[big()]);
    for answer in ["Hello", "{\"a\": 1}", "<b>", "", PLAYS] {
        world.say(0, "Something");
        world.answer(HOME, answer);
        let events = world.chat();
        assert_eq!(text(&events), answer);
        assert_eq!(ends(&events), [End::Finished]);
    }
    // The first letter is there at once.
    world.say(0, "Something");
    let (id, _) = world.opened();
    world.accept(id);
    world.data(id, HEAD);
    world.data(id, &word("H"));
    assert_eq!(text(&world.chat()), "H");
}

#[test]
fn nobody_looks_something_up_forever() {
    let mut world = World::with(&[big()]);
    world.say(0, "Play So What");
    world.answer(HOME, LOOKS_UP);
    world.answer(HOME, LOOKS_UP);
    let events = world.chat();
    assert_eq!(text(&events), LOOKS_UP, "the chat says that this is no use");
    assert_eq!(ends(&events), [End::Finished]);
    let unknown = LOOKS_UP.replace("music", "love");
    world.say(0, "And now?");
    world.answer(HOME, &unknown);
    assert_eq!(text(&world.chat()), unknown);
}

#[test]
fn the_next_model_answers_if_a_lookup_breaks_off() {
    let mut world = World::with(&[big(), small()]);
    world.say(0, "Play So What");
    let (id, _) = world.opened();
    world.accept(id);
    world.data(id, HEAD);
    world.data(id, &word(&LOOKS_UP[..20]));
    world.network(ConnectionEvent::Closed { id });
    world.answer(OTHER, "I am here");
    let events = world.chat();
    assert_eq!(text(&events), "I am here");
    assert_eq!(ends(&events), [End::Finished]);

    world.say(0, "Play So What");
    world.answer(OTHER, LOOKS_UP);
    let (id, _) = world.opened();
    world.accept(id);
    world.give(Input::Chat(ModelRequest::Stop));
    assert_eq!(ends(&world.chat()), [End::Stopped]);
}
