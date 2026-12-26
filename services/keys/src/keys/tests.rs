use super::*;
use crate::kdbx::tests::{FILES, Lender, PASSPHRASE};
use alloc::vec;

const MISTRAL: Server = Server::Cloud(Cloud::Mistral);

struct World(Keys<Lender>);

impl World {
    fn new() -> Self {
        let mut keys = Keys::new(Lender::new(1 << 10));
        keys.fetcher_connected();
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

    fn state(&mut self, input: Input) -> Option<KeysState> {
        self.chat(input).into_iter().find_map(|event| match event {
            KeysEvent::State(state) => Some(state),
            _ => None,
        })
    }

    fn file(&mut self, file: &[u8]) -> Option<KeysState> {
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

    fn open(&mut self, passphrase: &str) -> Vec<KeysEvent> {
        self.chat(Input::Chat(KeysRequest::Open(passphrase.into())))
    }

    fn opened() -> Self {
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
    assert_eq!(world.open("a"), [KeysEvent::WrongPassphrase, none, locked]);
    let outputs = world
        .0
        .handle(Input::Chat(KeysRequest::Open(PASSPHRASE.into())));
    let expected = [
        Output::Picker(CloudEvent::Models(models())),
        Output::Chat(KeysEvent::Models(models())),
        Output::Chat(KeysEvent::State(KeysState::Open)),
    ];
    assert_eq!(outputs, expected);
    let picker = world.0.handle(Input::PickerConnected);
    assert_eq!(picker, [Output::Picker(CloudEvent::Models(models()))]);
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
        assert_eq!(world.open("a").len(), 2, "there is nothing to open");
    }
    let state = world.state(Input::File(KeyFileEvent::TooLarge));
    let fault = KeyFileFault::TooLarge;
    assert_eq!(state, Some(KeysState::Unusable(fault)));

    let mut world = World(Keys::new(Lender::new(1)));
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

#[test]
fn the_address_says_whose_key_it_is() {
    let entry = |url: &str, user: &str, password: &str| Entry {
        user: user.into(),
        url: url.into(),
        password: Zeroizing::new(password.into()),
    };
    let foundry = |server: &str| CloudPlace::Foundry {
        server: server.into(),
    };
    for (url, expected) in [
        ("https://api.mistral.ai", Some(CloudPlace::Mistral)),
        (" HTTPS://API.Mistral.ai/v1 ", Some(CloudPlace::Mistral)),
        ("api.mistral.ai", Some(CloudPlace::Mistral)),
        (
            "https://a.openai.azure.com/",
            Some(foundry("a.openai.azure.com")),
        ),
        (
            "https://a.openai.azure.com/openai/v1?b#c",
            Some(foundry("a.openai.azure.com")),
        ),
        ("http://api.mistral.ai", None),
        ("https://api.mistral.ai.example.com", None),
        ("https://api.mistral.ai@example.com", None),
        ("https://example.com/api.mistral.ai", None),
        ("https://openai.azure.com", None),
        ("https://console.mistral.ai", None),
        ("", None),
    ] {
        let keys = usable(vec![entry(url, "a", " key\n")]);
        assert_eq!(keys.first().map(|key| key.place.clone()), expected, "{url}");
        assert!(keys.iter().all(|key| *key.key == "key"));
    }

    let mistral = "https://api.mistral.ai";
    let many: String = (0..20)
        .map(|number| alloc::format!("m{number}, "))
        .collect();
    let entries = vec![
        entry(mistral, "", "1"),
        entry(mistral, "a", ""),
        entry(mistral, "a", "two words"),
        entry(mistral, "a", "schlüssel"),
        entry(mistral, "a", &"x".repeat(MAX_TEXT + 1)),
        entry(mistral, "a b,a", "2"),
        entry(mistral, "b ü", "3"),
        entry(mistral, &"x".repeat(101), "4"),
        entry(mistral, &many, "5"),
    ];
    let keys = usable(entries);
    assert_eq!(keys.len(), MAX_CLOUD_MODELS);
    let first: Vec<_> = keys[..3]
        .iter()
        .map(|key| (key.model.name.as_str(), key.key.as_str()))
        .collect();
    assert_eq!(first, [("a", "2"), ("b", "2"), ("m0", "5")]);
}
