use crate::{Fetcher, Input, Output};
use alloc::{collections::VecDeque, sync::Arc};
use core::time::Duration;
use evolos_protocol::{
    ConnectionEvent, FetchEvent, FetchProblem, FetchRequest, InternetRequest, MADE, MAX_TEXT,
};
use rustls::{
    RootCertStore, ServerConfig, ServerConnection,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::{
    io::{Read, Write},
    string::String,
    vec::Vec,
};

const ROOT: &[u8] = include_bytes!("../../../tests/certificates/root.pem");
const CERTIFICATE: &[u8] = include_bytes!("../../../tests/certificates/server.pem");
const KEY: &[u8] = include_bytes!("../../../tests/certificates/server.key");
/// In January 2027, when the certificates are valid.
pub(crate) const DATE: u64 = 1_800_000_000;
const ADDRESS: &str = "https://github.com/file";
pub(crate) const START: Duration = Duration::from_secs(5);

pub(crate) fn roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(ROOT).unwrap())
        .unwrap();
    roots
}

pub(crate) fn server() -> ServerConnection {
    let provider = Arc::new(rustls_rustcrypto::provider());
    let settings = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            alloc::vec![CertificateDer::from_pem_slice(CERTIFICATE).unwrap()],
            PrivateKeyDer::from_pem_slice(KEY).unwrap(),
        )
        .unwrap();
    ServerConnection::new(Arc::new(settings)).unwrap()
}

/// The fetcher and an internet in which every server gives the next answer.
struct World {
    fetcher: Fetcher,
    answers: VecDeque<Vec<u8>>,
    /// Whether servers say goodbye before they close the connection.
    is_polite: bool,
    connection: Option<(u32, ServerConnection)>,
    opened: Vec<String>,
    requests: Vec<String>,
    events: Vec<FetchEvent>,
    now: Duration,
}

impl World {
    fn new(answers: &[&[u8]]) -> World {
        let mut world = World::with(Fetcher::new(roots(), true, 1), answers);
        world.input(Input::Date(DATE));
        world.input(Input::NetworkConnected);
        world
    }

    fn with(fetcher: Fetcher, answers: &[&[u8]]) -> World {
        World {
            fetcher,
            answers: answers.iter().map(|answer| answer.to_vec()).collect(),
            is_polite: true,
            connection: None,
            opened: Vec::new(),
            requests: Vec::new(),
            events: Vec::new(),
            now: START,
        }
    }

    fn get(&mut self, id: u32, address: &str) {
        let address = address.into();
        self.input(Input::Program(FetchRequest::Get { id, address }));
    }

    fn input(&mut self, input: Input) {
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            for output in self.fetcher.handle(input, self.now) {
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
                alloc::vec![ConnectionEvent::Opened { id }]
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
                return alloc::vec![ConnectionEvent::Closed { id }];
            }
        }
        let mut request = [0; 1024];
        let mut is_over = false;
        if let Ok(size @ 1..) = server.reader().read(&mut request) {
            let request = str::from_utf8(&request[..size]).unwrap();
            self.requests.push(request.into());
            if let Some(answer) = self.answers.pop_front() {
                server.set_buffer_limit(None);
                server.writer().write_all(&answer).unwrap();
                is_over = true;
                if self.is_polite {
                    server.send_close_notify();
                }
            }
        }
        let mut sent = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut sent).unwrap();
        }
        // An odd size, so that records come in pieces.
        let mut events: Vec<_> = sent
            .chunks(MAX_TEXT - 7)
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

    fn failed(&self) -> Option<FetchProblem> {
        match self.events.last() {
            Some(&FetchEvent::Failed { problem, .. }) => {
                assert!(self.connection.is_none(), "the connection stays open");
                assert_eq!(self.fetcher.deadline(), None);
                Some(problem)
            }
            _ => None,
        }
    }

    /// What came of the file, if it is complete.
    fn file(&self, id: u32) -> Option<Vec<u8>> {
        let mut file = Vec::new();
        let mut events = self.events.iter();
        let Some(&FetchEvent::Found { id: found, size }) = events.next() else {
            return None;
        };
        assert_eq!(found, id);
        for event in events {
            match event {
                FetchEvent::Data { id: from, data } => {
                    assert!(*from == id && !data.is_empty() && data.len() <= MAX_TEXT);
                    file.extend(data);
                }
                FetchEvent::Done { id: from } => {
                    assert_eq!((*from, file.len() as u64), (id, size));
                    assert_eq!(self.events.last(), Some(event));
                    return Some(file);
                }
                _ => return None,
            }
        }
        None
    }
}

fn found(file: &[u8]) -> Vec<u8> {
    let head = alloc::format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", file.len());
    [head.as_bytes(), file].concat()
}

const MOVED: &[u8] =
    b"HTTP/1.1 302 Found\r\nLocation: https://release-assets.githubusercontent.com/x?y=z\r\n\r\n";

#[test]
fn a_file_arrives_unchanged() {
    for size in [0, 1, MAX_TEXT, MAX_TEXT + 1, 100_000] {
        let file: Vec<u8> = (0..size).map(|index| (index * 7 / 3) as u8).collect();
        let mut world = World::new(&[&found(&file)]);
        world.get(3, ADDRESS);
        assert_eq!(world.file(3), Some(file), "{:?}", world.failed());
        assert!(world.connection.is_none());
        assert_eq!(world.fetcher.deadline(), None);
        assert!(world.requests[0].starts_with("GET /file HTTP/1.1\r\nHost: github.com\r\n"));
    }
}

fn get_rest(world: &mut World, id: u32, start: u64) {
    let address = ADDRESS.into();
    let request = FetchRequest::GetRest { id, address, start };
    world.input(Input::Program(request));
}

const REST: &[u8] =
    b"HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 2-4/5\r\n\r\nllo";

#[test]
fn an_interrupted_file_goes_on() {
    let mut world = World::new(&[MOVED, REST]);
    get_rest(&mut world, 1, 2);
    assert_eq!(world.file(1).as_deref(), Some(&b"llo"[..]));
    for request in &world.requests {
        assert!(request.contains("\r\nRange: bytes=2-\r\n"), "{request}");
    }
    let mut world = World::new(&[&found(b"hello")]);
    get_rest(&mut world, 1, 0);
    assert_eq!(world.file(1).as_deref(), Some(&b"hello"[..]));
    assert!(!world.requests[0].contains("Range"));
}

#[test]
fn another_part_than_asked_for_is_refused() {
    for (start, answer) in [(1, REST), (0, REST), (2, &found(b"hello"))] {
        let mut world = World::new(&[answer]);
        get_rest(&mut world, 1, start);
        assert_eq!(world.failed(), Some(FetchProblem::Broken), "{start}");
    }
}

#[test]
fn several_fetchers_can_share_a_network() {
    let open = |series| {
        let mut world = World::with(Fetcher::new(roots(), true, series), &[]);
        world.input(Input::Date(DATE));
        world.input(Input::NetworkConnected);
        world.get(1, ADDRESS);
        world.connection.unwrap().0
    };
    assert_ne!(open(1), open(2));
}

#[test]
fn a_file_can_be_somewhere_else() {
    let mut world = World::new(&[MOVED, &found(b"hello")]);
    world.get(1, ADDRESS);
    assert_eq!(world.file(1).as_deref(), Some(&b"hello"[..]));
    assert_eq!(
        world.opened,
        ["github.com", "release-assets.githubusercontent.com"]
    );
    assert!(world.requests[1].starts_with("GET /x?y=z HTTP/1.1\r\n"));
}

#[test]
fn a_file_that_is_always_somewhere_else_is_given_up() {
    let mut world = World::new(&[MOVED; 20]);
    world.get(1, ADDRESS);
    assert_eq!(world.failed(), Some(FetchProblem::Broken));
    assert_eq!(world.opened.len(), 6);
}

#[test]
fn only_a_server_that_proves_its_name_is_asked() {
    let mut stranger = World::with(Fetcher::new(RootCertStore::empty(), true, 1), &[MOVED]);
    stranger.input(Input::Date(DATE));
    stranger.input(Input::NetworkConnected);
    stranger.get(1, ADDRESS);
    assert_eq!(stranger.failed(), Some(FetchProblem::Identity));
    assert!(stranger.requests.is_empty());

    let mut shipped = World::with(
        Fetcher::new(
            RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            },
            true,
            1,
        ),
        &[MOVED],
    );
    shipped.input(Input::Date(DATE));
    shipped.input(Input::NetworkConnected);
    shipped.get(1, ADDRESS);
    assert_eq!(shipped.failed(), Some(FetchProblem::Identity));

    let mut other = World::new(&[MOVED]);
    other.get(1, "https://other.example/");
    assert_eq!(other.failed(), Some(FetchProblem::Identity));
    assert!(other.requests.is_empty());
}

#[test]
fn a_wrong_clock_is_named() {
    for date in [0, DATE - 10_000_000, DATE + 100 * 366 * 86_400] {
        let mut world = World::new(&[&found(b"x")]);
        world.input(Input::Date(date));
        world.get(1, ADDRESS);
        assert_eq!(world.failed(), Some(FetchProblem::Date), "{date}");
        assert!(world.requests.is_empty());
    }
    let mut world = World::with(Fetcher::new(roots(), true, 1), &[]);
    world.input(Input::NetworkConnected);
    world.get(1, ADDRESS);
    assert_eq!(world.failed(), Some(FetchProblem::Date));
    assert!(world.opened.is_empty());
}

#[test]
fn time_servers_only_replace_an_impossible_clock() {
    let too_early = MADE - START.as_secs() - 1;
    let too_late = DATE + 100 * 366 * 86_400;
    let first = MADE - START.as_secs();
    for (own, agreed, is_fine) in [
        (Some(0), Some(DATE), true),
        (Some(too_early), Some(DATE), true),
        (None, Some(DATE), true),
        (Some(DATE), Some(0), true),
        (Some(DATE), Some(too_late), true),
        (Some(too_late), Some(DATE), false),
        (Some(first), Some(DATE), false),
        (Some(0), Some(too_early), false),
        (Some(0), Some(u64::MAX), false),
        (None, Some(too_early), false),
    ] {
        let mut world = World::with(Fetcher::new(roots(), true, 1), &[&found(b"x")]);
        world.input(Input::NetworkConnected);
        for input in [own.map(Input::Date), agreed.map(Input::AgreedDate)] {
            input.into_iter().for_each(|input| world.input(input));
        }
        world.get(1, ADDRESS);
        let expected = (!is_fine).then_some(FetchProblem::Date);
        assert_eq!(world.failed(), expected, "{own:?} {agreed:?}");
        assert_eq!(world.file(1).is_some(), is_fine);
    }
}

#[test]
fn nothing_is_sent_without_secure_random_numbers() {
    let mut world = World::with(Fetcher::new(roots(), false, 1), &[]);
    world.input(Input::Date(DATE));
    world.input(Input::NetworkConnected);
    world.get(1, ADDRESS);
    assert_eq!(world.failed(), Some(FetchProblem::Random));
    assert!(world.opened.is_empty());
}

#[test]
fn without_a_network_nothing_is_reachable() {
    let mut world = World::with(Fetcher::new(roots(), true, 1), &[]);
    world.input(Input::Date(DATE));
    world.get(1, ADDRESS);
    assert_eq!(world.failed(), Some(FetchProblem::Unreachable));

    type Answer = fn(u32) -> ConnectionEvent;
    let ways: [(Answer, FetchProblem); 2] = [
        (
            |id| ConnectionEvent::Closed { id },
            FetchProblem::Unreachable,
        ),
        (|id| ConnectionEvent::Offline { id }, FetchProblem::Offline),
    ];
    for (answer, problem) in ways {
        let mut fetcher = World::new(&[]).fetcher;
        let address = ADDRESS.into();
        let get = FetchRequest::Get { id: 1, address };
        let outputs = fetcher.handle(Input::Program(get), START);
        let [Output::Network(InternetRequest::Open { id, .. })] = outputs[..] else {
            panic!("{outputs:?}");
        };
        assert_eq!(
            fetcher.handle(Input::Network(answer(id)), START).last(),
            Some(&Output::Program(FetchEvent::Failed { id: 1, problem }))
        );
    }
}

#[test]
fn a_cut_connection_is_no_file() {
    let whole = found(&[1; 5000]);
    for size in [0, 10, whole.len() - 1] {
        for is_polite in [false, true] {
            let mut world = World::new(&[&whole[..size]]);
            world.is_polite = is_polite;
            world.get(1, ADDRESS);
            assert_eq!(world.failed(), Some(FetchProblem::Broken), "{size}");
        }
    }
}

#[test]
fn a_server_that_sends_too_much_is_not_believed() {
    let mut answer = found(b"hello");
    answer.push(b'!');
    let mut world = World::new(&[&answer]);
    world.get(1, ADDRESS);
    assert_eq!(world.failed(), Some(FetchProblem::Broken));
}

#[test]
fn a_refusal_is_passed_on() {
    let mut world = World::new(&[b"HTTP/1.1 404 Not Found\r\n\r\n", b"SSH-2.0\r\n\r\n"]);
    world.get(1, ADDRESS);
    assert_eq!(world.failed(), Some(FetchProblem::Refused(404)));
    world.get(2, ADDRESS);
    assert_eq!(world.failed(), Some(FetchProblem::Broken));
    world.get(3, "http://github.com/");
    assert_eq!(world.failed(), Some(FetchProblem::Address));
}

#[test]
fn a_new_file_ends_the_one_before() {
    let mut world = World::new(&[]);
    world.get(1, ADDRESS);
    let (first, _) = world.connection.take().unwrap();
    world.answers.push_back(found(b"second"));
    world.get(2, ADDRESS);
    assert_eq!(world.file(2).as_deref(), Some(&b"second"[..]));

    world.events.clear();
    world.get(3, ADDRESS);
    world.input(Input::Network(ConnectionEvent::Closed { id: first }));
    world.input(Input::Network(ConnectionEvent::Data {
        id: first,
        data: alloc::vec![0; 100],
    }));
    assert!(world.events.is_empty() && world.connection.is_some());
    world.input(Input::Program(FetchRequest::Stop));
    assert!(world.events.is_empty() && world.connection.is_none());
    world.get(4, ADDRESS);
    world.input(Input::ProgramLost);
    assert!(world.events.is_empty() && world.connection.is_none());
}

#[test]
fn a_silent_server_is_given_up() {
    let mut world = World::new(&[]);
    world.get(1, ADDRESS);
    let first = world.fetcher.deadline().unwrap();
    world.now = first - Duration::from_millis(1);
    world.input(Input::Nothing);
    assert!(world.events.is_empty());
    // As long as nobody takes the file, the server has to wait.
    world.input(Input::Busy);
    world.now = first;
    world.input(Input::Nothing);
    assert!(world.events.is_empty());
    world.now = world.fetcher.deadline().unwrap();
    world.input(Input::Nothing);
    assert_eq!(world.failed(), Some(FetchProblem::Broken));
}

/// Sends the head at once and then `size` bytes of the file each second.
fn seconds_until_the_end(size: usize) -> (u64, World) {
    let mut world = World::new(&[]);
    world.get(1, ADDRESS);
    let (id, mut server) = world.connection.take().unwrap();
    let mut second = 0;
    let mut data = found(&[7; 400_000]);
    data.truncate(data.len() - 400_000);
    while !matches!(
        world.events.last(),
        Some(FetchEvent::Failed { .. } | FetchEvent::Done { .. })
    ) {
        server.writer().write_all(&data).unwrap();
        let mut sent = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut sent).unwrap();
        }
        for part in sent.chunks(MAX_TEXT) {
            let data = part.to_vec();
            world.input(Input::Network(ConnectionEvent::Data { id, data }));
        }
        second += 1;
        assert!(second < 1000);
        world.now += Duration::from_secs(1);
        world.input(Input::Nothing);
        data = alloc::vec![7; size];
    }
    (second, world)
}

#[test]
fn a_server_that_only_drips_is_given_up() {
    let (seconds, world) = seconds_until_the_end(100);
    assert_eq!((seconds, world.failed()), (20, Some(FetchProblem::Broken)));
    // Slow, but it goes on.
    let (seconds, world) = seconds_until_the_end(4000);
    assert!(seconds >= 100 && world.events.last() == Some(&FetchEvent::Done { id: 1 }));
}

#[test]
fn an_answer_has_to_begin_in_time() {
    let mut fetcher = World::new(&[]).fetcher;
    let address = ADDRESS.into();
    let get = FetchRequest::Get { id: 1, address };
    let outputs = fetcher.handle(Input::Program(get), START);
    let [Output::Network(InternetRequest::Open { id, .. })] = outputs[..] else {
        panic!("{outputs:?}");
    };
    let limit = fetcher.deadline();
    let later = START + Duration::from_secs(9);
    fetcher.handle(Input::Network(ConnectionEvent::Opened { id }), later);
    assert!(limit.is_some() && fetcher.deadline() == limit);
}

#[test]
fn a_lost_network_ends_the_transfer() {
    for input in [Input::NetworkLost, Input::NetworkConnected] {
        let mut world = World::new(&[]);
        world.get(1, ADDRESS);
        world.input(input);
        assert_eq!(world.failed(), Some(FetchProblem::Broken));
    }
}

#[test]
fn servers_that_take_keys_send_no_files() {
    for server in [
        "api.mistral.ai",
        "API.Mistral.AI",
        "api.mistral.ai.",
        "evolos.openai.azure.com",
        "evolos.services.ai.azure.com",
    ] {
        let mut world = World::new(&[]);
        world.get(1, &alloc::format!("https://{server}/v1/models"));
        let problem = FetchProblem::Address;
        assert_eq!(world.events, [FetchEvent::Failed { id: 1, problem }]);
        assert!(world.opened.is_empty());
    }
    let moved = b"HTTP/1.1 302 Found\r\nLocation: https://api.mistral.ai/v1\r\n\r\n";
    let mut world = World::new(&[moved]);
    world.get(1, ADDRESS);
    assert_eq!(world.opened, ["github.com"]);
    let problem = FetchProblem::Broken;
    assert_eq!(world.events, [FetchEvent::Failed { id: 1, problem }]);
}
