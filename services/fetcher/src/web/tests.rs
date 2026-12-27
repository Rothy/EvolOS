use super::{MOST_FILE, WebFile};
use crate::{
    Input, Output, Worker,
    tests::{DATE, START, roots, server},
};
use alloc::{collections::VecDeque, format, string::String, vec, vec::Vec};
use evolos_protocol::{
    ConnectionEvent, FetchProblem, InternetRequest, MAX_TEXT, WebEvent, WebRequest,
};
use rustls::ServerConnection;
use std::io::{Read, Write};

/// The cell and a server that gives one answer.
struct World {
    worker: Worker<WebFile>,
    answer: Vec<u8>,
    /// Whether the server says goodbye before it closes the connection.
    is_polite: bool,
    connection: Option<(u32, ServerConnection)>,
    opened: Vec<String>,
    requests: Vec<String>,
    events: Vec<WebEvent>,
}

impl World {
    fn new(answer: &str) -> World {
        let mut world = World {
            worker: Worker::new(roots(), true, 1),
            answer: answer.into(),
            is_polite: true,
            connection: None,
            opened: Vec::new(),
            requests: Vec::new(),
            events: Vec::new(),
        };
        world.input(Input::Date(DATE));
        world.input(Input::NetworkConnected);
        world
    }

    fn get(&mut self, id: u32, address: &str) {
        let address = address.into();
        self.input(Input::Program(WebRequest::Get { id, address }));
    }

    fn input(&mut self, input: Input<WebRequest>) {
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            for output in self.worker.handle(input, START) {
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
        }
        let mut request = [0; 1024];
        let mut is_over = false;
        if let Ok(size @ 1..) = server.reader().read(&mut request) {
            let request = str::from_utf8(&request[..size]).unwrap();
            self.requests.push(request.into());
            server.set_buffer_limit(None);
            server.writer().write_all(&self.answer).unwrap();
            if self.is_polite {
                server.send_close_notify();
            }
            is_over = true;
        }
        let mut sent = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut sent).unwrap();
        }
        let mut events: Vec<_> = sent
            .chunks(MAX_TEXT)
            .map(|part| ConnectionEvent::Data {
                id,
                data: part.to_vec(),
            })
            .collect();
        if is_over {
            events.push(ConnectionEvent::Closed { id });
        }
        events
    }

    /// What kind of file came and what is in it, if it is complete.
    fn file(&self) -> Option<(String, Vec<u8>)> {
        let mut events = self.events.iter();
        let Some(WebEvent::Found { id: 1, kind }) = events.next() else {
            return None;
        };
        let mut file = Vec::new();
        for event in events {
            match event {
                WebEvent::Data { id: 1, data } => file.extend(data),
                WebEvent::Done { id: 1 } => {
                    assert!(self.connection.is_none() && self.worker.deadline().is_none());
                    assert_eq!(self.events.last(), Some(event));
                    return Some((kind.clone(), file));
                }
                _ => return None,
            }
        }
        None
    }
}

const PAGE: &str = "https://github.com/a/b?c";

fn failed(problem: FetchProblem) -> WebEvent {
    WebEvent::Failed { id: 1, problem }
}

#[test]
fn a_file_arrives_with_its_kind() {
    let text = "x".repeat(3 * MAX_TEXT + 1);
    let size = text.len();
    for how in [
        format!("Content-Length: {size}\r\n\r\n{text}"),
        format!("Transfer-Encoding: chunked\r\n\r\n{size:x}\r\n{text}\r\n0\r\n\r\n"),
        format!("Server: old\r\n\r\n{text}"),
    ] {
        let answer = format!("HTTP/1.1 200 OK\r\nContent-Type: text/HTML; charset=x\r\n{how}");
        let mut world = World::new(&answer);
        world.get(1, PAGE);
        let file = Some(("text/html".into(), text.clone().into_bytes()));
        assert_eq!(world.file(), file, "{}", &how[..20]);
        assert_eq!(world.opened, ["github.com"]);
        let request = world.requests[0].to_ascii_lowercase();
        assert!(request.starts_with("get /a/b?c http/1.1\r\nhost: github.com\r\n"));
        assert!(!request.contains("cookie") && !request.contains("referer"));
    }
}

#[test]
fn a_cut_file_is_never_taken_for_a_whole_one() {
    for (how, is_polite) in [("Server: old", false), ("Content-Length: 9", true)] {
        let mut world = World::new(&format!("HTTP/1.1 200 OK\r\n{how}\r\n\r\nabc"));
        world.is_polite = is_polite;
        world.get(1, PAGE);
        assert_eq!(world.events.last(), Some(&failed(FetchProblem::Broken)));
    }
}

#[test]
fn a_move_is_told_and_not_followed() {
    for (location, address) in [
        ("https://example.com/x", "https://example.com/x"),
        ("/x", "https://github.com/x"),
    ] {
        let answer = format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\n\r\n");
        let mut world = World::new(&answer);
        world.get(1, PAGE);
        let address = address.into();
        assert_eq!(world.events, [WebEvent::Moved { id: 1, address }]);
        assert_eq!(world.opened, ["github.com"]);
        assert!(world.connection.is_none() && world.worker.deadline().is_none());
    }
}

#[test]
fn what_is_no_file_of_a_page_fails() {
    let big = format!("200 OK\r\nContent-Length: {}", MOST_FILE + 1);
    for (answer, problem) in [
        ("404 Not Found", FetchProblem::Refused(404)),
        ("206 Partial Content", FetchProblem::Refused(206)),
        ("302 Found", FetchProblem::Broken),
        (&big, FetchProblem::Broken),
    ] {
        let mut world = World::new(&format!("HTTP/1.1 {answer}\r\n\r\n"));
        world.get(1, PAGE);
        assert_eq!(world.events, [failed(problem)], "{answer}");
    }
    for address in [
        "http://github.com/",
        "https://api.mistral.ai/v1/models",
        "https://github.com:22/",
        "file:///a",
        "",
    ] {
        let mut world = World::new("");
        world.get(1, address);
        assert_eq!(world.events, [failed(FetchProblem::Address)], "{address}");
        assert!(world.opened.is_empty());
    }
}

#[test]
fn an_endless_file_ends_at_the_limit() {
    let text = "x".repeat(MOST_FILE + 1);
    let mut world = World::new(&format!("HTTP/1.1 200 OK\r\n\r\n{text}"));
    world.get(1, PAGE);
    assert_eq!(world.events.last(), Some(&failed(FetchProblem::Broken)));
}

#[test]
fn the_next_file_ends_the_one_before() {
    let mut world = World::new("HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx");
    world.worker.handle(
        Input::Program(WebRequest::Get {
            id: 7,
            address: PAGE.into(),
        }),
        START,
    );
    world.get(1, PAGE);
    assert_eq!(world.file(), Some((String::new(), b"x".to_vec())));
    world.input(Input::Program(WebRequest::Stop));
    assert!(world.worker.deadline().is_none());
}
