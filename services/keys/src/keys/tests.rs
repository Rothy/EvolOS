use super::*;
use crate::kdbx::tests::{FILES, Lender, PASSPHRASE, random};
use crate::list::tests::ANSWER;
use alloc::vec;
use evolos_protocol::{Keeping, MAX_TEXT};

const MISTRAL: Server = Server::Cloud(Cloud::Mistral);

pub struct World(pub Keys<Lender>);

impl World {
    pub fn new() -> Self {
        let mut keys = Keys::new(Lender::new(1 << 16), random);
        keys.handle(Input::FetcherConnected);
        World(keys)
    }

    fn chat(&mut self, input: Input) -> Vec<KeysEvent> {
        let events = self.0.handle(input).into_iter();
        let events = events.filter_map(|output| match output {
            Output::Chat(event) => Some(event),
            _ => None,
        });
        events.collect()
    }

    pub fn state(&mut self, input: Input) -> Option<KeysState> {
        self.chat(input).into_iter().find_map(|event| match event {
            KeysEvent::State(state) => Some(state),
            _ => None,
        })
    }

    pub fn file(&mut self, file: &[u8]) -> Option<KeysState> {
        let count = file.len().div_ceil(MAX_TEXT);
        let mut state = None;
        for (index, data) in file.chunks(MAX_TEXT).enumerate() {
            assert_eq!(state, None);
            let content = KeyFileEvent::Content {
                data: data.into(),
                last: index + 1 == count,
            };
            state = self.state(Input::File(content));
        }
        state
    }

    pub fn open(&mut self, passphrase: &str) -> Vec<KeysEvent> {
        self.chat(Input::Chat(KeysRequest::Open(passphrase.into())))
    }

    pub fn opened() -> Self {
        let mut world = World::new();
        world.file(FILES[0]);
        world.open(PASSPHRASE);
        assert_eq!(world.0.state, KeysState::Open);
        world
    }

    fn ask(&mut self, id: u32, model: RemoteModel) -> Vec<Output> {
        let size = 2;
        let ask = CloudRequest::Ask { id, model, size };
        self.0.handle(Input::Picker(ask))
    }
}

fn model(server: Server, name: &str) -> RemoteModel {
    let name = name.into();
    RemoteModel { server, name }
}

fn failed(id: u32, problem: FetchProblem) -> [Output; 1] {
    let event = PostEvent::Failed { id, problem };
    [Output::Picker(CloudEvent::Answer(event))]
}

fn models() -> Vec<RemoteModel> {
    let foundry = Server::Cloud(Cloud::Foundry);
    vec![
        model(MISTRAL, "mistral-large-latest"),
        model(MISTRAL, "small"),
        model(MISTRAL, "&"),
        model(MISTRAL, "<quick>"),
        model(foundry, "my-deployment"),
    ]
}

#[test]
fn a_passphrase_opens_the_keys() {
    let mut world = World::new();
    assert_eq!(world.state(Input::ChatConnected), Some(KeysState::Unknown));
    assert_eq!(world.file(FILES[1]), Some(KeysState::Locked));
    let locked = KeysEvent::State(KeysState::Locked);
    let none = KeysEvent::Models(vec![]);
    let list = || KeysEvent::List(ModelList::None);
    let keeping = || KeysEvent::Keeping(Keeping::Nothing);
    assert_eq!(
        world.open("a"),
        [KeysEvent::WrongPassphrase, keeping(), none, list(), locked]
    );
    let outputs = world
        .0
        .handle(Input::Chat(KeysRequest::Open(PASSPHRASE.into())));
    let expected = [
        Output::Chat(KeysEvent::Proven),
        Output::Picker(CloudEvent::Models(models())),
        Output::Chat(keeping()),
        Output::Chat(KeysEvent::Models(models())),
        Output::Chat(list()),
        Output::Chat(KeysEvent::State(KeysState::Open)),
    ];
    assert_eq!(outputs, expected);
    let picker = world.0.handle(Input::PickerConnected);
    assert_eq!(picker, [Output::Picker(CloudEvent::Models(models()))]);
}

/// Kiosk mode only ends for somebody who knows it, also while the keys are open.
#[test]
fn a_passphrase_is_checked_while_the_keys_are_open() {
    let mut world = World::opened();
    let wrong = world.open("a");
    assert_eq!(wrong.first(), Some(&KeysEvent::WrongPassphrase));
    let right = world.open(PASSPHRASE);
    assert_eq!(right.first(), Some(&KeysEvent::Proven));
    for said in [wrong, right] {
        let state = KeysEvent::State(KeysState::Open);
        assert_eq!(said.last(), Some(&state), "they stay open");
    }
    let picker = world.0.handle(Input::PickerConnected);
    assert_eq!(picker, [Output::Picker(CloudEvent::Models(models()))]);
}

#[test]
fn wifi_gets_its_passwords_and_loses_them_with_the_file() {
    let wifi = |outputs: Vec<Output>| -> Vec<WifiKeysEvent> {
        let events = outputs.into_iter().filter_map(|output| match output {
            Output::Wifi(event) => Some(event),
            _ => None,
        });
        events.collect()
    };
    let mut world = World::opened();
    let connected = wifi(world.0.handle(Input::WifiConnected));
    assert_eq!(connected, [WifiKeysEvent::Clear], "this file has none");
    let missing = || Input::File(KeyFileEvent::Missing);
    assert_eq!(wifi(world.0.handle(missing())), []);

    world.0.networks.push(Network {
        joins: Joins::Pc,
        name: "Home".into(),
        password: Zeroizing::new("secret".into()),
    });
    let home = WifiKeysEvent::Network {
        name: "Home".into(),
        password: "secret".into(),
    };
    let connected = wifi(world.0.handle(Input::WifiConnected));
    assert_eq!(connected, [WifiKeysEvent::Clear, home]);
    assert_eq!(wifi(world.0.handle(missing())), [WifiKeysEvent::Clear]);
}

/// Nobody is there to open the file.
#[test]
fn after_a_restart_from_far_away_wifi_has_its_network_without_the_file() {
    let login = |password: &str| WifiLogin {
        name: "Home".into(),
        password: password.into(),
    };
    let network = |password: &str| WifiKeysEvent::Network {
        name: "Home".into(),
        password: password.into(),
    };
    let wifi = |outputs: Vec<Output>| -> Vec<WifiKeysEvent> {
        let events = outputs.into_iter().filter_map(|output| match output {
            Output::Wifi(event) => Some(event),
            Output::Chat(event) => {
                assert!(!alloc::format!("{event:?}").contains("Home"));
                None
            }
            _ => None,
        });
        events.collect()
    };
    let mut world = World::new();
    assert_eq!(world.file(FILES[0]), Some(KeysState::Locked));
    let first = Input::File(KeyFileEvent::AfterRestart(login("first")));
    let expected = [WifiKeysEvent::Clear, network("first")];
    assert_eq!(wifi(world.0.handle(first)), expected);
    assert_eq!(world.0.state, KeysState::Locked, "nothing else is open");
    let again = wifi(world.0.handle(Input::WifiConnected));
    assert_eq!(again, expected, "wifi may crash");

    // This file knows it with another password, and says so once it is open.
    world.0.networks.push(Network {
        joins: Joins::Pc,
        name: "Home".into(),
        password: Zeroizing::new("second".into()),
    });
    let opened = wifi(world.0.handle(Input::WifiConnected));
    assert_eq!(opened, [WifiKeysEvent::Clear, network("second")]);
    let gone = wifi(world.0.handle(Input::File(KeyFileEvent::Missing)));
    assert_eq!(gone, expected, "as before it was opened");
}

#[test]
fn what_the_next_start_needs_goes_through_unseen() {
    let login = WifiLogin {
        name: "Home".into(),
        password: "secret".into(),
    };
    let empty = WifiLogin {
        password: String::new(),
        ..login.clone()
    };
    for mut world in [World::new(), World::opened()] {
        for (given, passed) in [
            (Some(&login), Some(&login)),
            (Some(&empty), None),
            (None, None),
        ] {
            let request = WifiKeysRequest::ForRestart(given.cloned());
            let outputs = world.0.handle(Input::Wifi(request));
            let request = KeyFileRequest::ForRestart(passed.cloned());
            assert_eq!(outputs, [Output::Storage(request)]);
            assert!(!alloc::format!("{outputs:?}").contains("secret"));
        }
    }
}

#[test]
fn only_another_file_closes_the_keys() {
    let mut world = World::opened();
    assert_eq!(world.file(FILES[0]), None, "the stick came back");
    let half = KeyFileEvent::Content {
        data: vec![1; 5],
        last: false,
    };
    assert_eq!(world.state(Input::File(half)), None);
    assert_eq!(world.state(Input::StorageConnected), None);
    assert_eq!(world.file(FILES[0]), None, "the storage began again");

    assert_eq!(world.file(FILES[1]), Some(KeysState::Locked));
    let model = model(MISTRAL, "small");
    assert_eq!(world.ask(1, model), failed(1, FetchProblem::Address));
    let mut world = World::opened();
    let missing = world.0.handle(Input::File(KeyFileEvent::Missing));
    assert!(missing.contains(&Output::Picker(CloudEvent::Models(vec![]))));
    assert!(missing.contains(&Output::Chat(KeysEvent::State(KeysState::NoFile))));
    assert_eq!(world.file(FILES[0]), Some(KeysState::Locked));
}

#[test]
fn a_file_that_cannot_be_used_is_told_at_once() {
    let mut world = World::new();
    for (file, fault) in [
        (&b"text"[..], KeyFileFault::Unsupported),
        (&FILES[0][..100], KeyFileFault::Damaged),
        (&[0; MAX_KEY_FILE], KeyFileFault::Unsupported),
        (&[0; MAX_KEY_FILE + 1], KeyFileFault::TooLarge),
    ] {
        assert_eq!(world.file(file), Some(KeysState::Unusable(fault)));
        world.0.handle(Input::StorageConnected);
        assert_eq!(world.open("a").len(), 4, "there is nothing to open");
    }
    let state = world.state(Input::File(KeyFileEvent::TooLarge));
    let fault = KeyFileFault::TooLarge;
    assert_eq!(state, Some(KeysState::Unusable(fault)));

    let mut world = World(Keys::new(Lender::new(1), random));
    world.file(FILES[0]);
    world.open(PASSPHRASE);
    let costly = KeysState::Unusable(KeyFileFault::TooCostly);
    assert_eq!(world.0.state, costly);
}

#[test]
fn a_question_goes_to_the_provider_with_its_key() {
    let mut world = World::opened();
    let [.., foundry] = &models()[..] else {
        panic!()
    };
    let server = "evolos.services.ai.azure.com".into();
    let place = CloudPlace::Foundry { server };
    for (id, model, place, key) in [
        (
            7,
            model(MISTRAL, "small"),
            CloudPlace::Mistral,
            "mistral-key",
        ),
        (3, foundry.clone(), place, "foundry-key"),
    ] {
        let post = world.0.posts + 1;
        let expected = PostRequest::Post {
            id: post,
            place,
            key: key.into(),
            size: 2,
        };
        assert_eq!(world.ask(id, model), [Output::Fetcher(expected)]);
        let data = b"{}".to_vec();
        for (other, expected) in [
            (id + 1, vec![]),
            (
                id,
                vec![PostRequest::Data {
                    id: post,
                    data: data.clone(),
                }],
            ),
        ] {
            let data = CloudRequest::Data {
                id: other,
                data: data.clone(),
            };
            let outputs = world.0.handle(Input::Picker(data));
            assert_eq!(
                outputs,
                expected
                    .into_iter()
                    .map(Output::Fetcher)
                    .collect::<Vec<_>>()
            );
        }
        let late = PostEvent::Done { id: post - 1 };
        assert_eq!(world.0.handle(Input::Fetcher(late)), []);
        let answer = PostEvent::Answer {
            id: post,
            status: 200,
        };
        let outputs = world.0.handle(Input::Fetcher(answer));
        let answer = PostEvent::Answer { id, status: 200 };
        assert!(matches!(
            outputs[0],
            Output::Chat(KeysEvent::Answered { status: 200, .. })
        ));
        assert_eq!(outputs[1..], [Output::Picker(CloudEvent::Answer(answer))]);
        let outputs = world.0.handle(Input::Fetcher(PostEvent::Done { id: post }));
        let done = CloudEvent::Answer(PostEvent::Done { id });
        assert_eq!(outputs, [Output::Picker(done)]);
        assert_eq!(world.0.handle(Input::PickerLost), [], "nothing is running");
    }
}

#[test]
fn a_question_ends_when_somebody_is_gone() {
    let mut world = World::opened();
    let small = || model(MISTRAL, "small");
    let stop = || Output::Fetcher(PostRequest::Stop);
    world.ask(1, small());
    assert_eq!(world.ask(2, small())[0], stop());
    assert_eq!(world.0.handle(Input::Picker(CloudRequest::Stop)), [stop()]);
    world.ask(3, small());
    assert_eq!(world.0.handle(Input::PickerLost), [stop()]);
    world.ask(4, small());
    let unreachable = FetchProblem::Unreachable;
    let outputs = world.0.handle(Input::FetcherLost);
    assert_eq!(outputs, failed(4, unreachable));
    assert_eq!(world.ask(5, small()), failed(5, unreachable));
}

#[test]
fn only_what_it_knows_can_be_asked() {
    let mut world = World::opened();
    let computer = Server::Computer("192.168.1.30:11434".parse().unwrap());
    for model in [
        model(MISTRAL, "other"),
        model(MISTRAL, "my-deployment"),
        model(computer, "small"),
    ] {
        assert_eq!(world.ask(1, model), failed(1, FetchProblem::Address));
    }
}

const SERVER: &str = "evolos.services.ai.azure.com";

/// Nothing but these projects, whose keys are open.
fn with_projects(names: &[&str]) -> (World, Vec<Output>) {
    let mut world = World::opened();
    world.0.keys.clear();
    let project = |name: &&str| Project {
        server: SERVER.into(),
        name: (*name).into(),
        key: Zeroizing::new("project-key".into()),
        list: ModelList::Ready,
    };
    world.0.projects = names.iter().map(project).collect();
    let outputs = world.0.handle(Input::Chat(KeysRequest::Look));
    (world, outputs)
}

fn look(id: u32, project: &str) -> Output {
    let (server, project) = (SERVER.into(), project.into());
    Output::Fetcher(PostRequest::Post {
        id,
        place: CloudPlace::Models { server, project },
        key: "project-key".into(),
        size: 0,
    })
}

fn told(models: &[RemoteModel], list: ModelList) -> [Output; 4] {
    [
        Output::Chat(KeysEvent::Keeping(Keeping::Nothing)),
        Output::Chat(KeysEvent::Models(models.to_vec())),
        Output::Chat(KeysEvent::List(list)),
        Output::Chat(KeysEvent::State(KeysState::Open)),
    ]
}

impl World {
    /// The project gives this answer to the last request.
    fn list(&mut self, status: u16, answer: &str) -> Vec<Output> {
        let id = self.0.posts;
        let mut outputs = self
            .0
            .handle(Input::Fetcher(PostEvent::Answer { id, status }));
        for data in answer.as_bytes().chunks(MAX_TEXT) {
            let data = data.to_vec();
            outputs.extend(self.0.handle(Input::Fetcher(PostEvent::Data { id, data })));
        }
        outputs.extend(self.0.handle(Input::Fetcher(PostEvent::Done { id })));
        outputs.retain(|output| *output != Output::Fetcher(PostRequest::Stop));
        outputs
    }
}

fn listed() -> [RemoteModel; 2] {
    [
        model(Server::Cloud(Cloud::Foundry), "gpt-5-mini"),
        model(Server::Cloud(Cloud::Claude), "my-opus"),
    ]
}

fn named(names: &[&str]) -> String {
    let models = names
        .iter()
        .map(|name| alloc::format!(r#"{{"name":"{name}"}}"#));
    let models: Vec<String> = models.collect();
    alloc::format!(r#"{{"value":[{}]}}"#, models.join(","))
}

#[test]
fn a_project_names_its_models() {
    let (mut world, outputs) = with_projects(&["One"]);
    assert_eq!(outputs[..4], told(&[], ModelList::Looking));
    assert_eq!(outputs[4..], [look(1, "One")]);
    let outputs = world.list(200, ANSWER);
    let models = listed();
    assert_eq!(
        outputs[0],
        Output::Picker(CloudEvent::Models(models.to_vec()))
    );
    assert_eq!(outputs[1..], told(&models, ModelList::Ready));

    let [_, claude] = models;
    let post = PostRequest::Post {
        id: 2,
        place: CloudPlace::Claude {
            server: SERVER.into(),
        },
        key: "project-key".into(),
        size: 2,
    };
    assert_eq!(world.ask(1, claude), [Output::Fetcher(post)]);
}

#[test]
fn a_project_is_asked_as_soon_as_its_key_is_open() {
    let mut world = World::new();
    world.file(include_bytes!("../../../../tests/keys/with-project.kdbx"));
    let passphrase = KeysRequest::Open(PASSPHRASE.into());
    let outputs = world.0.handle(Input::Chat(passphrase));
    let list = KeysEvent::List(ModelList::Looking);
    assert!(outputs.contains(&Output::Chat(list)));
    assert_eq!(outputs.last(), Some(&look(1, "two")));
    let before = world.0.keys.len();
    world.list(200, ANSWER);
    assert_eq!(world.0.keys.len(), before + 2);
}

#[test]
fn projects_are_asked_one_after_another() {
    let (mut world, outputs) = with_projects(&["one", "two"]);
    assert_eq!(outputs[4..], [look(1, "one")]);
    let foundry = |name: &str| model(Server::Cloud(Cloud::Foundry), name);
    let outputs = world.list(200, &named(&["a", "b"]));
    let models = [foundry("a"), foundry("b")];
    assert_eq!(outputs[1..5], told(&models, ModelList::Looking));
    assert_eq!(outputs[5..], [look(2, "two")]);
    let outputs = world.list(200, &named(&["b", "c"]));
    let models = [foundry("a"), foundry("b"), foundry("c")];
    assert_eq!(outputs[1..], told(&models, ModelList::Ready));
}

#[test]
fn models_stay_if_a_later_list_does_not_come() {
    let (mut world, _) = with_projects(&["one"]);
    world.list(200, ANSWER);
    let failed = |problem| told(&listed(), ModelList::Failed(problem));
    let large = " ".repeat(MAX_LIST + 1);
    for (status, answer, problem) in [
        (401, "{}", ListProblem::Refused),
        (403, "{}", ListProblem::Refused),
        (404, "{}", ListProblem::Missing),
        (500, "{}", ListProblem::Unreachable),
        (200, "<html>", ListProblem::Unreachable),
        (200, &large, ListProblem::Unreachable),
    ] {
        world.0.handle(Input::Chat(KeysRequest::Look));
        assert_eq!(world.list(status, answer), failed(problem), "{status}");
    }
    world.0.handle(Input::Chat(KeysRequest::Look));
    let outputs = world.0.handle(Input::FetcherLost);
    assert_eq!(outputs, failed(ListProblem::Unreachable));
    let outputs = world.0.handle(Input::Chat(KeysRequest::Look));
    assert_eq!(outputs, told(&listed(), ModelList::Looking));
    let outputs = world.0.handle(Input::FetcherConnected);
    assert_eq!(outputs, [look(world.0.posts, "one")]);
    let outputs = world.list(200, &named(&[]));
    assert_eq!(outputs[0], Output::Picker(CloudEvent::Models(vec![])));
    assert_eq!(outputs[1..], told(&[], ModelList::Ready));
}

#[test]
fn a_question_goes_before_a_list() {
    let (mut world, _) = with_projects(&["one"]);
    world.list(200, ANSWER);
    world.0.handle(Input::Chat(KeysRequest::Look));
    let stop = Output::Fetcher(PostRequest::Stop);
    assert_eq!(world.0.handle(Input::Picker(CloudRequest::Stop)), []);
    let [first, _] = listed();
    let outputs = world.ask(1, first);
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0], stop);
    let id = world.0.posts;
    let outputs = world.0.handle(Input::Fetcher(PostEvent::Done { id }));
    assert_eq!(outputs[1..], [look(id + 1, "one")]);
}

#[test]
fn another_file_forgets_the_projects() {
    let (mut world, _) = with_projects(&["one"]);
    let missing = world.0.handle(Input::File(KeyFileEvent::Missing));
    assert_eq!(missing[0], Output::Fetcher(PostRequest::Stop));
    assert!(missing.contains(&Output::Chat(KeysEvent::List(ModelList::None))));
    assert_eq!(world.list(200, ANSWER), []);
    assert_eq!(world.0.handle(Input::Chat(KeysRequest::Look)).len(), 4);
}
