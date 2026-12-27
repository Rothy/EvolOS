//! Sharing with the real fetcher, and a GitHub that exists only here.

use super::*;
use alloc::{sync::Arc, vec};
use evolos_fetcher::{Input as ToFetcher, Output as FromFetcher, Poster};
use evolos_protocol::{ConnectionEvent, InternetRequest};
use rustls::{
    RootCertStore, ServerConfig, ServerConnection,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use serde_json::{Value, json};
use std::io::{Read, Write};

const ROOT: &[u8] = include_bytes!("../../../../tests/certificates/root.pem");
const CERTIFICATE: &[u8] = include_bytes!("../../../../tests/certificates/server.pem");
const KEY: &[u8] = include_bytes!("../../../../tests/certificates/server.key");
/// In January 2027, when the certificates are valid.
const DATE: u64 = 1_800_000_000;

struct GitHub {
    connection: Option<(u32, ServerConnection)>,
    request: Vec<u8>,
    /// The server, the first line, the key and what was sent.
    requests: Vec<(String, String, Option<String>, String)>,
    answers: VecDeque<(&'static str, Value)>,
}

fn roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    let root = CertificateDer::from_pem_slice(ROOT).unwrap();
    roots.add(root).unwrap();
    roots
}

fn server() -> ServerConnection {
    let provider = Arc::new(rustls_rustcrypto::provider());
    let settings = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from_pem_slice(CERTIFICATE).unwrap()],
            PrivateKeyDer::from_pem_slice(KEY).unwrap(),
        )
        .unwrap();
    let mut server = ServerConnection::new(Arc::new(settings)).unwrap();
    server.set_buffer_limit(None);
    server
}

/// The parts of a request if all of it is here.
fn parts_of(request: &[u8]) -> Option<(String, Option<String>, String)> {
    let request = str::from_utf8(request).unwrap();
    let (head, body) = request.split_once("\r\n\r\n")?;
    let field = |name: &str| head.lines().find_map(|line| line.strip_prefix(name));
    let size: usize = field("Content-Length: ")?.parse().unwrap();
    let key = field("Authorization: Bearer ").map(String::from);
    let first = head.lines().next()?.into();
    (body.len() == size).then(|| (first, key, body.into()))
}

fn in_chunks(status: &str, answer: &Value) -> String {
    let mut text = format!("HTTP/1.1 {status}\r\nTransfer-Encoding: chunked\r\n\r\n");
    for part in answer.to_string().as_bytes().chunks(50) {
        let part = str::from_utf8(part).unwrap();
        text += &format!("{:x}\r\n{part}\r\n", part.len());
    }
    text + "0\r\n\r\n"
}

impl GitHub {
    fn serve(&mut self, request: InternetRequest) -> Vec<ConnectionEvent> {
        match request {
            InternetRequest::Open { id, .. } => {
                self.connection = Some((id, server()));
                self.request.clear();
                vec![ConnectionEvent::Opened { id }]
            }
            InternetRequest::Close { id } => {
                self.connection.take_if(|(open, _)| *open == id);
                vec![]
            }
            InternetRequest::Send { id, data } => self.answer(id, &data),
        }
    }

    fn answer(&mut self, id: u32, mut data: &[u8]) -> Vec<ConnectionEvent> {
        let connection = self.connection.as_mut();
        let Some((_, server)) = connection.filter(|(open, _)| *open == id) else {
            return vec![];
        };
        while !data.is_empty() {
            server.read_tls(&mut data).unwrap();
            server.process_new_packets().unwrap();
        }
        let mut part = [0; 1024];
        while let Ok(size @ 1..) = server.reader().read(&mut part) {
            self.request.extend(&part[..size]);
        }
        if let Some((first, key, body)) = parts_of(&self.request) {
            let name = server.server_name().unwrap().into();
            self.requests.push((name, first, key, body));
            self.request.clear();
            let (status, answer) = self.answers.pop_front().expect("one request too many");
            let answer = in_chunks(status, &answer);
            server.writer().write_all(answer.as_bytes()).unwrap();
        }
        let mut sent = vec![];
        while server.wants_write() {
            server.write_tls(&mut sent).unwrap();
        }
        let parts = sent.chunks(MAX_TEXT).map(|part| ConnectionEvent::Data {
            id,
            data: part.into(),
        });
        parts.collect()
    }
}

#[test]
fn a_view_reaches_github() {
    let content = vec![json!({"text": "ä".repeat(400)}); 5];
    let view = json!({"title": "Dice", "content": content}).to_string();
    let parts: Vec<&str> = evolos_protocol::parts(&view).collect();
    assert!(parts.len() > 1);
    let requests = (1..)
        .zip(&parts)
        .map(|(number, part)| SharingRequest::View {
            id: 1,
            text: (*part).into(),
            last: number == parts.len(),
        });
    let issue: Value = serde_json::from_str(&issue_from(requests.collect())).unwrap();
    assert!(issue["body"].as_str().unwrap().contains(&view));
}

#[test]
fn a_driver_reaches_github() {
    let driver = super::tests::driver();
    let issue = Contribution::of_driver(&driver).ok().unwrap().issue();
    assert_eq!(issue_from(driver.requests(1)).as_bytes(), issue);
}

/// What GitHub gets as an issue after a person signed in.
fn issue_from(requests: Vec<SharingRequest>) -> String {
    let code = json!({
        "device_code": "3584d83",
        "user_code": "WDJB-MJHT",
        "expires_in": 900,
        "interval": 5,
    });
    let answers = [
        ("200 OK", code),
        ("200 OK", json!({"error": "authorization_pending"})),
        (
            "200 OK",
            json!({"access_token": "ghu_1", "expires_in": 28800}),
        ),
        (
            "201 Created",
            json!({"number": 12, "user": {"login": "octocat"}, "body": "x".repeat(5000)}),
        ),
    ];
    let mut github = GitHub {
        connection: None,
        request: vec![],
        requests: vec![],
        answers: answers.into(),
    };
    let mut sharing = Sharing::new("Iv1");
    let mut fetcher = Poster::new(roots(), true, 1);
    let mut to_fetcher = VecDeque::from([ToFetcher::Date(DATE), ToFetcher::NetworkConnected]);
    let mut to_sharing = VecDeque::from([Input::ChatConnected, Input::FetcherConnected]);
    to_sharing.extend(requests.into_iter().map(Input::Chat));

    let mut now = Duration::from_secs(5);
    let mut chat = vec![];
    for _ in 0..10_000 {
        if let Some(input) = to_fetcher.pop_front() {
            for output in fetcher.handle(input, now) {
                match output {
                    FromFetcher::Program(event) => to_sharing.push_back(Input::Fetcher(event)),
                    FromFetcher::Network(request) => {
                        let events = github.serve(request);
                        to_fetcher.extend(events.into_iter().map(ToFetcher::Network));
                    }
                }
            }
            continue;
        }
        let input = to_sharing.pop_front().unwrap_or_else(|| {
            now = now.max(sharing.deadline().unwrap_or(now));
            Input::Nothing
        });
        for output in sharing.handle(input, now) {
            match output {
                Output::Chat(event) => chat.push(event),
                Output::Fetcher(request) => to_fetcher.push_back(ToFetcher::Program(request)),
            }
        }
        if matches!(chat.last(), Some(SharingEvent::Shared { .. })) {
            break;
        }
    }

    let expected = [
        SharingEvent::State(SignIn::Out),
        SharingEvent::State(SignIn::Asking),
        SharingEvent::State(SignIn::Code("WDJB-MJHT".into())),
        SharingEvent::State(SignIn::In),
        SharingEvent::Shared {
            id: 1,
            number: 12,
            by: "octocat".into(),
        },
    ];
    assert_eq!(chat, expected);
    assert_eq!(now, Duration::from_secs(15), "asked twice, 5 seconds apart");
    let seen: Vec<_> = github
        .requests
        .iter()
        .map(|(server, first, key, _)| (&**server, &**first, key.as_deref()))
        .collect();
    let ask = "POST /login/oauth/access_token HTTP/1.1";
    let expected = [
        ("github.com", "POST /login/device/code HTTP/1.1", None),
        ("github.com", ask, None),
        ("github.com", ask, None),
        (
            "api.github.com",
            "POST /repos/Rothy/EvolOS/issues HTTP/1.1",
            Some("ghu_1"),
        ),
    ];
    assert_eq!(seen, expected);
    github.requests.swap_remove(3).3
}
