use super::{Poster, places::Place};
use crate::{
    Input, Output,
    tests::{DATE, START, roots, server},
};
use alloc::{collections::VecDeque, format, string::String, vec, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    CloudPlace, ConnectionEvent, FetchProblem, InternetRequest, MAX_POST, MAX_TEXT, PostEvent,
    PostPlace, PostRequest,
};
use rustls::{RootCertStore, ServerConnection};
use std::io::{Read, Write};

const KEY: &str = "ghu_16C7e42F292c6912E7710c838347Ae178B4a";
const FORM: &[u8] = b"client_id=Iv1.x&scope=";

/// The poster and an internet in which every server gives the next answer.
struct World<P: Place = PostPlace> {
    poster: Poster<P>,
    answers: VecDeque<Vec<u8>>,
    /// Bytes of the answer that are encrypted together.
    step: usize,
    connection: Option<(u32, ServerConnection)>,
    opened: Vec<String>,
    /// What came over the connection until now.
    arriving: Vec<u8>,
    requests: Vec<Vec<u8>>,
    events: Vec<PostEvent>,
    now: Duration,
}

impl<P: Place> World<P> {
    fn new(answers: &[&[u8]]) -> World<P> {
        let mut world = World::with(Poster::new(roots(), true, 1), answers);
        world.input(Input::Date(DATE));
        world.input(Input::NetworkConnected);
        world
    }

    fn with(poster: Poster<P>, answers: &[&[u8]]) -> World<P> {
        World {
            poster,
            answers: answers.iter().map(|answer| answer.to_vec()).collect(),
            step: usize::MAX,
            connection: None,
            opened: Vec::new(),
            arriving: Vec::new(),
            requests: Vec::new(),
            events: Vec::new(),
            now: START,
        }
    }

    fn begin(&mut self, id: u32, place: P, key: &str, size: usize) {
        self.input(Input::Program(PostRequest::Post {
            id,
            place,
            key: key.into(),
            size: size as u32,
        }));
    }

    fn data(&mut self, id: u32, data: &[u8]) {
        let data = data.to_vec();
        self.input(Input::Program(PostRequest::Data { id, data }));
    }

    fn post(&mut self, id: u32, place: P, key: &str, body: &[u8]) {
        self.begin(id, place, key, body.len());
        for part in body.chunks(MAX_TEXT) {
            self.data(id, part);
        }
    }

    fn input(&mut self, input: Input<PostRequest<P>>) {
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            for output in self.poster.handle(input, self.now) {
                match output {
                    Output::Program(event) => self.events.push(event),
                    Output::Network(request) => {
                        inputs.extend(self.network(request).into_iter().map(Input::Network));
                    }
                }
            }
        }
    }

    fn network(&mut self, request: InternetRequest) -> Vec<ConnectionEvent> {
        match request {
            InternetRequest::Open { id, server: name } => {
                self.opened.push(name);
                self.arriving.clear();
                self.connection = Some((id, server()));
                vec![ConnectionEvent::Opened { id }]
            }
            InternetRequest::Close { id } => {
                self.connection.take_if(|(open, _)| *open == id);
                Vec::new()
            }
            InternetRequest::Send { id, data } => self.serve(id, &data),
        }
    }

    fn serve(&mut self, id: u32, mut data: &[u8]) -> Vec<ConnectionEvent> {
        let Some((_, server)) = self.connection.as_mut().filter(|(open, _)| *open == id) else {
            return Vec::new();
        };
        while !data.is_empty() {
            server.read_tls(&mut data).unwrap();
            if server.process_new_packets().is_err() {
                return vec![ConnectionEvent::Closed { id }];
            }
            let mut part = [0; 4096];
            while let Ok(size @ 1..) = server.reader().read(&mut part) {
                self.arriving.extend_from_slice(&part[..size]);
            }
        }
        let mut is_over = false;
        if is_whole(&self.arriving) {
            self.requests.push(core::mem::take(&mut self.arriving));
            if let Some(answer) = self.answers.pop_front() {
                server.set_buffer_limit(None);
                for part in answer.chunks(self.step) {
                    server.writer().write_all(part).unwrap();
                }
                server.send_close_notify();
                is_over = true;
            }
        }
        let mut events = send(server, id);
        if is_over {
            events.push(ConnectionEvent::Closed { id });
        }
        events
    }

    fn failed(&self) -> Option<FetchProblem> {
        match self.events.last() {
            Some(&PostEvent::Failed { problem, .. }) => {
                assert!(self.connection.is_none(), "the connection stays open");
                assert_eq!(self.poster.deadline(), None);
                Some(problem)
            }
            _ => None,
        }
    }

    /// Status and body, if the answer is complete.
    fn answer(&self, id: u32) -> Option<(u16, Vec<u8>)> {
        let [
            PostEvent::Answer { id: from, status },
            parts @ ..,
            PostEvent::Done { id: done },
        ] = &self.events[..]
        else {
            return None;
        };
        assert_eq!((*from, *done), (id, id));
        assert!(self.connection.is_none() && self.poster.deadline().is_none());
        let mut body = Vec::new();
        for part in parts {
            let PostEvent::Data { id: from, data } = part else {
                panic!("{part:?}");
            };
            assert!(*from == id && !data.is_empty() && data.len() <= MAX_TEXT);
            body.extend_from_slice(data);
        }
        Some((*status, body))
    }
}

impl World {
    fn sign_in(&mut self, id: u32) {
        self.post(id, PostPlace::SignInCode, "", FORM);
    }
}

fn send(server: &mut ServerConnection, id: u32) -> Vec<ConnectionEvent> {
    let mut sent = Vec::new();
    while server.wants_write() {
        server.write_tls(&mut sent).unwrap();
    }
    // An odd size, so that records come in pieces.
    sent.chunks(MAX_TEXT - 7)
        .map(|part| ConnectionEvent::Data {
            id,
            data: part.to_vec(),
        })
        .collect()
}

fn is_whole(request: &[u8]) -> bool {
    let Some(end) = request.windows(4).position(|part| part == b"\r\n\r\n") else {
        return false;
    };
    let head = str::from_utf8(&request[..end]).unwrap();
    let size = head.split("\r\nContent-Length: ").nth(1).unwrap_or("0");
    let size: usize = size.split("\r\n").next().unwrap().parse().unwrap();
    request.len() >= end + 4 + size
}

fn sized(status: &str, body: &str) -> Vec<u8> {
    let size = body.len();
    format!("HTTP/1.1 {status}\r\nContent-Length: {size}\r\n\r\n{body}").into_bytes()
}

#[test]
fn a_question_to_a_model_has_exactly_this_text() {
    let answer = sized("200 OK", "{}");
    for (place, server, path, key) in [
        (
            CloudPlace::Mistral,
            "api.mistral.ai",
            "/v1/chat/completions",
            "Authorization: Bearer a-key_1",
        ),
        (
            foundry("evolos.openai.azure.com"),
            "evolos.openai.azure.com",
            "/openai/v1/chat/completions",
            "api-key: a-key_1",
        ),
        (
            claude("evolos.services.ai.azure.com"),
            "evolos.services.ai.azure.com",
            "/anthropic/v1/messages",
            "x-api-key: a-key_1\r\nanthropic-version: 2023-06-01",
        ),
    ] {
        let mut world = World::new(&[&answer]);
        world.post(4, place, "a-key_1", b"hello");
        assert_eq!(world.answer(4), Some((200, b"{}".to_vec())));
        assert_eq!(world.opened, [server]);
        let expected = format!(
            "POST {path} HTTP/1.1\r\nHost: {server}\r\nUser-Agent: EvolOS\r\n\
             Accept-Encoding: identity\r\nContent-Type: application/json\r\n\
             Accept: text/event-stream\r\n{key}\r\nContent-Length: 5\r\n\
             Connection: close\r\n\r\nhello"
        );
        assert_eq!(str::from_utf8(&world.requests[0]).unwrap(), expected);
    }
}

fn foundry(server: &str) -> CloudPlace {
    let server = server.into();
    CloudPlace::Foundry { server }
}

fn claude(server: &str) -> CloudPlace {
    let server = server.into();
    CloudPlace::Claude { server }
}

fn models(server: &str, project: &str) -> CloudPlace {
    let (server, project) = (server.into(), project.into());
    CloudPlace::Models { server, project }
}

#[test]
fn the_models_of_a_project_are_asked_for_with_exactly_this_text() {
    let answer = sized("200 OK", "{}");
    let server = "evolos.services.ai.azure.com";
    let mut world = World::new(&[&answer]);
    world.post(4, models(server, "My-one"), "a-key_1", b"");
    assert_eq!(world.answer(4), Some((200, b"{}".to_vec())));
    assert_eq!(world.opened, [server]);
    let expected = format!(
        "GET /api/projects/My-one/deployments?api-version=v1 HTTP/1.1\r\nHost: {server}\r\n\
         User-Agent: EvolOS\r\nAccept-Encoding: identity\r\nAccept: application/json\r\n\
         api-key: a-key_1\r\nConnection: close\r\n\r\n"
    );
    assert_eq!(str::from_utf8(&world.requests[0]).unwrap(), expected);

    let mut world = World::new(&[]);
    world.post(1, models(server, "one"), KEY, b"{}");
    assert_eq!(world.failed(), Some(FetchProblem::Address));
}

#[test]
fn a_key_for_a_model_only_goes_to_its_provider() {
    let too_long = "a".repeat(MAX_TEXT + 1);
    for (place, key) in [
        (CloudPlace::Mistral, ""),
        (CloudPlace::Mistral, &too_long),
        (CloudPlace::Mistral, "a\r\nHost: example.com"),
        (foundry("evolos.openai.azure.com"), "a b"),
        (foundry("example.com"), KEY),
        (foundry("api.mistral.ai"), KEY),
        (foundry("openai.azure.com"), KEY),
        (foundry("a.b.openai.azure.com"), KEY),
        (foundry("a\r\n.openai.azure.com"), KEY),
        (foundry("evolos.openai.azure.com.example.com"), KEY),
        (claude("evolos.openai.azure.com"), KEY),
        (claude("example.com"), KEY),
        (models("evolos.openai.azure.com", "one"), KEY),
        (models("evolos.services.ai.azure.com", "../one"), KEY),
        (models("evolos.services.ai.azure.com", "a b"), KEY),
    ] {
        let mut world = World::new(&[]);
        world.post(1, place, key, b"");
        assert_eq!(world.failed(), Some(FetchProblem::Address), "{key:?}");
        assert!(world.opened.is_empty());
    }
    // Whoever has no certificate for the name learns nothing.
    let mut world = World::new(&[]);
    world.post(1, foundry("other.openai.azure.com"), KEY, b"{}");
    assert_eq!(world.failed(), Some(FetchProblem::Identity));
    assert!(world.requests.is_empty() && world.arriving.is_empty());
}

#[test]
fn a_model_may_think_and_then_write_for_long() {
    let mut world = World::new(&[]);
    world.post(1, CloudPlace::Mistral, KEY, b"{}");
    let (id, mut server) = world.connection.take().unwrap();
    let mut answer = |world: &mut World<CloudPlace>, text: &[u8]| {
        server.writer().write_all(text).unwrap();
        for event in send(&mut server, id) {
            world.input(Input::Network(event));
        }
    };
    let wait = |world: &mut World<CloudPlace>, seconds| {
        world.now += Duration::from_secs(seconds);
        world.input(Input::Busy);
        world.input(Input::Nothing);
    };
    wait(&mut world, 299);
    answer(
        &mut world,
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
    );
    assert_eq!(world.events, [PostEvent::Answer { id: 1, status: 200 }]);
    for _ in 0..5 {
        wait(&mut world, 299);
        answer(&mut world, b"2\r\nab\r\n");
        let data = b"ab".to_vec();
        assert_eq!(world.events.pop(), Some(PostEvent::Data { id: 1, data }));
    }
    world.now += Duration::from_secs(300);
    world.input(Input::Nothing);
    let problem = FetchProblem::Broken;
    assert_eq!(
        world.events.pop(),
        Some(PostEvent::Failed { id: 1, problem })
    );
    assert_eq!(world.poster.deadline(), None);
}

#[test]
fn a_provider_that_does_not_connect_is_given_up_early() {
    let mut poster = World::<CloudPlace>::new(&[]).poster;
    let post = PostRequest::Post {
        id: 1,
        place: CloudPlace::Mistral,
        key: KEY.into(),
        size: 0,
    };
    let outputs = poster.handle(Input::Program(post), START);
    let limit = START + Duration::from_secs(30);
    assert_eq!(poster.deadline(), Some(limit));

    let [Output::Network(InternetRequest::Open { id, .. })] = outputs[..] else {
        panic!("{outputs:?}");
    };
    let opened = Input::Network(ConnectionEvent::Opened { id });
    let later = START + Duration::from_secs(10);
    assert!(!poster.handle(opened, later).is_empty());
    assert_eq!(poster.deadline(), Some(limit), "nobody has proved anything");
}

#[test]
fn a_request_has_exactly_this_text() {
    let answer = sized("200 OK", "{}");
    for (place, key, server, expected) in [
        (
            PostPlace::SignInCode,
            "",
            "github.com",
            "POST /login/device/code HTTP/1.1\r\n\
             Host: github.com\r\n\
             User-Agent: EvolOS\r\n\
             Accept-Encoding: identity\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n\
             Accept: application/json\r\n\
             Content-Length: 5\r\n\
             Connection: close\r\n\r\nhello",
        ),
        (
            PostPlace::SignInKey,
            "",
            "github.com",
            "POST /login/oauth/access_token HTTP/1.1\r\n\
             Host: github.com\r\n\
             User-Agent: EvolOS\r\n\
             Accept-Encoding: identity\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n\
             Accept: application/json\r\n\
             Content-Length: 5\r\n\
             Connection: close\r\n\r\nhello",
        ),
        (
            PostPlace::Issues,
            "a-key_1",
            "api.github.com",
            "POST /repos/Rothy/EvolOS/issues HTTP/1.1\r\n\
             Host: api.github.com\r\n\
             User-Agent: EvolOS\r\n\
             Accept-Encoding: identity\r\n\
             Content-Type: application/json\r\n\
             Accept: application/vnd.github+json\r\n\
             X-GitHub-Api-Version: 2022-11-28\r\n\
             Authorization: Bearer a-key_1\r\n\
             Content-Length: 5\r\n\
             Connection: close\r\n\r\nhello",
        ),
    ] {
        let mut world = World::new(&[&answer]);
        world.post(4, place, key, b"hello");
        assert_eq!(world.answer(4), Some((200, b"{}".to_vec())));
        assert_eq!(world.opened, [server]);
        assert_eq!(world.requests.len(), 1);
        assert_eq!(str::from_utf8(&world.requests[0]).unwrap(), expected);
    }
}

#[test]
fn a_body_of_any_size_arrives_unchanged() {
    for size in [0, 1, MAX_TEXT + 1, MAX_POST] {
        let body: Vec<u8> = (0..size).map(|index| (index * 7 / 3) as u8).collect();
        let mut world = World::new(&[&sized("201 Created", "")]);
        world.post(1, PostPlace::Issues, KEY, &body);
        assert_eq!(world.answer(1), Some((201, Vec::new())), "{size}");
        assert!(world.requests[0].ends_with(&body));
    }
}

#[test]
fn nobody_is_reached_before_everything_is_there() {
    let mut world = World::new(&[&sized("200 OK", "")]);
    world.begin(1, PostPlace::SignInCode, "", 5);
    world.data(1, b"hell");
    world.data(2, b"o");
    assert!(world.opened.is_empty() && world.events.is_empty());
    world.data(1, b"o");
    assert_eq!(world.answer(1), Some((200, Vec::new())));
}

#[test]
fn an_answer_can_come_in_chunks() {
    let answer = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
        b\r\n{\"code\":\"AB\r\n4;x=y\r\nCD\"}\r\n0\r\nA: b\r\n\r\n";
    for step in 1..=answer.len() {
        let mut world = World::new(&[answer]);
        world.step = step;
        world.sign_in(1);
        let body = b"{\"code\":\"ABCD\"}".to_vec();
        assert_eq!(world.answer(1), Some((200, body)), "{step}");
    }
}

#[test]
fn every_status_is_passed_on_with_its_body() {
    for (status, number) in [
        ("401 Unauthorized", 401),
        ("404 Not Found", 404),
        ("422 Unprocessable Entity", 422),
        ("500 Internal Server Error", 500),
        ("302 Found\r\nLocation: https://github.com/other", 302),
    ] {
        let mut world = World::new(&[&sized(status, "{\"message\":\"no\"}")]);
        world.post(1, PostPlace::Issues, KEY, b"{}");
        let body = b"{\"message\":\"no\"}".to_vec();
        assert_eq!(world.answer(1), Some((number, body)));
        assert_eq!((world.opened.len(), world.requests.len()), (1, 1));
    }
}

#[test]
fn a_key_only_goes_where_it_belongs() {
    let long = "k".repeat(MAX_TEXT + 1);
    for (place, key) in [
        (PostPlace::SignInCode, KEY),
        (PostPlace::SignInKey, KEY),
        (PostPlace::Issues, ""),
        (PostPlace::Issues, "a b"),
        (PostPlace::Issues, "a\r\nHost: example.com"),
        (PostPlace::Issues, "a\n"),
        (PostPlace::Issues, "a\r"),
        (PostPlace::Issues, "a\0"),
        (PostPlace::Issues, "a\x7f"),
        (PostPlace::Issues, "\u{e4}"),
        (PostPlace::Issues, &long),
    ] {
        let mut world = World::new(&[]);
        world.post(1, place, key, FORM);
        assert_eq!(world.failed(), Some(FetchProblem::Address), "{key:?}");
        assert_eq!(world.events.len(), 1);
        assert!(world.opened.is_empty());
    }
    let mut world = World::new(&[&sized("201 Created", "")]);
    world.post(1, PostPlace::Issues, &long[1..], b"{}");
    assert_eq!(world.answer(1), Some((201, Vec::new())));
}

#[test]
fn a_wrong_size_is_refused() {
    for size in [MAX_POST + 1, u32::MAX as usize] {
        let mut world = World::new(&[]);
        world.begin(1, PostPlace::SignInCode, "", size);
        assert_eq!(world.failed(), Some(FetchProblem::Address));
    }
    let mut world = World::new(&[]);
    world.begin(1, PostPlace::SignInCode, "", 3);
    world.data(1, b"four");
    assert_eq!(world.failed(), Some(FetchProblem::Address));
    assert!(world.opened.is_empty());

    world.post(2, PostPlace::SignInCode, "", b"four");
    assert!(world.connection.is_some());
    world.data(2, b"!");
    assert_eq!(world.failed(), Some(FetchProblem::Address));
}

#[test]
fn an_incomplete_answer_is_no_answer() {
    let sized = sized("200 OK", "hello");
    let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
    for whole in [&sized[..], chunked] {
        for size in 0..whole.len() {
            let mut world = World::new(&[&whole[..size]]);
            world.sign_in(1);
            assert_eq!(world.failed(), Some(FetchProblem::Broken), "{size}");
            assert_eq!(world.requests.len(), 1);
        }
    }
    let mut endless = World::new(&[b"HTTP/1.1 200 OK\r\n\r\nhello"]);
    endless.sign_in(1);
    assert_eq!(endless.failed(), Some(FetchProblem::Broken));
}

#[test]
fn a_lost_connection_is_not_tried_again() {
    for (is_secured, event) in [
        (true, None),
        (false, None),
        (false, Some(FetchProblem::Offline)),
        (true, Some(FetchProblem::Broken)),
    ] {
        let mut poster = World::new(&[]).poster;
        let post = PostRequest::Post {
            id: 1,
            place: PostPlace::SignInCode,
            key: String::new(),
            size: 0,
        };
        let outputs = poster.handle(Input::Program(post), START);
        let [Output::Network(InternetRequest::Open { id, .. })] = outputs[..] else {
            panic!("{outputs:?}");
        };
        if is_secured {
            poster.handle(Input::Network(ConnectionEvent::Opened { id }), START);
        }
        let (lost, problem) = match (event, is_secured) {
            (Some(problem), _) => (ConnectionEvent::Offline { id }, problem),
            (None, true) => (ConnectionEvent::Closed { id }, FetchProblem::Broken),
            (None, false) => (ConnectionEvent::Closed { id }, FetchProblem::Unreachable),
        };
        assert_eq!(
            poster.handle(Input::Network(lost), START),
            [
                Output::Network(InternetRequest::Close { id }),
                Output::Program(PostEvent::Failed { id: 1, problem }),
            ]
        );
        let opened = Input::Network(ConnectionEvent::Opened { id });
        assert_eq!(poster.handle(opened, START), []);
    }
    for input in [Input::NetworkLost, Input::NetworkConnected] {
        let mut world = World::new(&[]);
        world.sign_in(1);
        world.input(input);
        assert_eq!(world.failed(), Some(FetchProblem::Broken));
        assert_eq!(world.requests.len(), 1);
    }
}

#[test]
fn a_request_is_sent_once_even_if_the_connection_opens_twice() {
    let mut world = World::new(&[]);
    world.sign_in(1);
    let id = world.connection.as_ref().unwrap().0;
    world.input(Input::Network(ConnectionEvent::Opened { id }));
    assert_eq!((world.opened.len(), world.requests.len()), (1, 1));
}

#[test]
fn only_github_gets_something() {
    let mut world = World::<PostPlace>::with(Poster::new(RootCertStore::empty(), true, 1), &[]);
    world.input(Input::Date(DATE));
    world.input(Input::NetworkConnected);
    world.post(1, PostPlace::Issues, KEY, b"{}");
    assert_eq!(world.failed(), Some(FetchProblem::Identity));
    assert!(world.requests.is_empty() && world.arriving.is_empty());
}

#[test]
fn nothing_is_sent_without_date_random_numbers_or_network() {
    for (has_random, inputs, problem) in [
        (true, vec![Input::NetworkConnected], FetchProblem::Date),
        (true, vec![Input::Date(DATE)], FetchProblem::Unreachable),
        (
            false,
            vec![Input::Date(DATE), Input::NetworkConnected],
            FetchProblem::Random,
        ),
    ] {
        let mut world = World::with(Poster::new(roots(), has_random, 1), &[]);
        inputs.into_iter().for_each(|input| world.input(input));
        world.sign_in(1);
        assert_eq!(world.events, [PostEvent::Failed { id: 1, problem }]);
        assert!(world.opened.is_empty());
    }
}

#[test]
fn whoever_is_silent_is_given_up() {
    let mut world = World::new(&[]);
    world.begin(1, PostPlace::SignInCode, "", 5);
    world.data(1, b"hell");
    world.now = START + Duration::from_secs(29);
    world.input(Input::Nothing);
    assert!(world.events.is_empty());
    world.now = START + Duration::from_secs(30);
    world.input(Input::Nothing);
    assert_eq!(world.failed(), Some(FetchProblem::Unreachable));

    let mut world = World::new(&[]);
    world.sign_in(1);
    world.now = START + Duration::from_secs(29);
    world.input(Input::Nothing);
    assert!(world.events.is_empty());
    world.now = START + Duration::from_secs(30);
    world.input(Input::Nothing);
    assert_eq!(world.failed(), Some(FetchProblem::Broken));
}

#[test]
fn an_answer_that_only_drips_is_given_up() {
    let mut world = World::new(&[]);
    world.sign_in(1);
    let (id, mut server) = world.connection.take().unwrap();
    let mut answer = sized("200 OK", &"x".repeat(100));
    let mut rest = answer.split_off(answer.len() - 100).into_iter();
    let mut seconds = 0;
    while world.failed().is_none() {
        server.writer().write_all(&answer).unwrap();
        for event in send(&mut server, id) {
            world.input(Input::Network(event));
        }
        seconds += 1;
        world.now += Duration::from_secs(1);
        world.input(Input::Nothing);
        answer = vec![rest.next().unwrap()];
    }
    assert_eq!((seconds, world.failed()), (20, Some(FetchProblem::Broken)));
}

#[test]
fn one_post_can_follow_another() {
    let mut world = World::new(&[&sized("200 OK", "a"), &sized("201 Created", "b")]);
    world.sign_in(1);
    assert_eq!(world.answer(1), Some((200, b"a".to_vec())));
    world.events.clear();
    world.post(2, PostPlace::Issues, KEY, b"{}");
    assert_eq!(world.answer(2), Some((201, b"b".to_vec())));
    assert_eq!(world.opened, ["github.com", "api.github.com"]);
}

#[test]
fn a_new_post_ends_the_one_before() {
    let mut world = World::new(&[]);
    world.sign_in(1);
    let (first, _) = world.connection.take().unwrap();
    world.begin(2, PostPlace::SignInKey, "", 5);
    assert!(world.connection.is_none());
    world.data(1, b"hello");
    world.input(Input::Network(ConnectionEvent::Closed { id: first }));
    world.input(Input::Network(ConnectionEvent::Data {
        id: first,
        data: vec![0; 100],
    }));
    assert!(world.events.is_empty() && world.opened.len() == 1);
    world.answers.push_back(sized("200 OK", "b"));
    world.data(2, b"hello");
    assert_eq!(world.answer(2), Some((200, b"b".to_vec())));
}

#[test]
fn a_post_ends_with_stop_and_with_its_program() {
    for is_complete in [false, true] {
        for end in [Input::Program(PostRequest::Stop), Input::ProgramLost] {
            let mut world = World::new(&[]);
            world.begin(1, PostPlace::SignInCode, "", 5);
            world.data(1, if is_complete { b"hello" } else { b"hell" });
            assert_eq!(world.connection.is_some(), is_complete);
            world.input(end);
            world.data(1, b"o");
            assert!(world.events.is_empty() && world.connection.is_none());
            assert_eq!(world.poster.deadline(), None);
            assert_eq!(world.opened.len(), usize::from(is_complete));
        }
    }
}

#[test]
fn nonsense_changes_nothing() {
    let mut world = World::new(&[&sized("200 OK", "a")]);
    let nonsense = |world: &mut World| {
        for id in [0, 1, u32::MAX] {
            for event in [
                ConnectionEvent::Opened { id },
                ConnectionEvent::Data {
                    id,
                    data: vec![22; 9],
                },
                ConnectionEvent::Closed { id },
                ConnectionEvent::Offline { id },
            ] {
                world.input(Input::Network(event));
            }
        }
        world.data(7, b"what");
        world.input(Input::Busy);
        world.input(Input::Nothing);
    };
    nonsense(&mut world);
    world.input(Input::Program(PostRequest::Stop));
    world.begin(1, PostPlace::SignInCode, "", 5);
    nonsense(&mut world);
    assert!(world.events.is_empty() && world.opened.is_empty());
    world.data(1, b"hello");
    assert_eq!(world.answer(1), Some((200, b"a".to_vec())));
    nonsense(&mut world);
    assert_eq!(world.events.len(), 3);
}

#[test]
fn a_server_that_speaks_no_tls_is_refused() {
    let mut poster = World::new(&[]).poster;
    let post = PostRequest::Post {
        id: 1,
        place: PostPlace::Issues,
        key: KEY.into(),
        size: 0,
    };
    let outputs = poster.handle(Input::Program(post), START);
    let [Output::Network(InternetRequest::Open { id, .. })] = outputs[..] else {
        panic!("{outputs:?}");
    };
    poster.handle(Input::Network(ConnectionEvent::Opened { id }), START);
    let data = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec();
    let outputs = poster.handle(Input::Network(ConnectionEvent::Data { id, data }), START);
    let problem = FetchProblem::Broken;
    assert_eq!(
        outputs.last(),
        Some(&Output::Program(PostEvent::Failed { id: 1, problem }))
    );
}
