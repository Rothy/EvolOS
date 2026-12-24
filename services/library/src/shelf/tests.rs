use super::*;
use crate::list::tests::{entry, list};
use alloc::{format, vec};
use serde_json::json;

const MODEL: &str = "small";
const PASSED: Duration = Duration::from_secs(1);

/// The cell between a chat, a fetcher and a storage that a test plays.
struct World {
    library: Library,
    now: Duration,
    chat: Vec<LibraryEvent>,
    fetcher: Vec<FetchRequest>,
    storage: Vec<ModelFilesRequest>,
}

fn file(id: &str, bytes: u32) -> StickModel {
    StickModel {
        id: id.into(),
        bytes,
        memory_mib: 6000,
    }
}

/// A list with one more model, and what its file holds.
fn small_list(content: &[u8]) -> Vec<u8> {
    let mut small = entry(MODEL, content.len() as u64);
    let hash: String = Sha256::digest(content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    small["sha256"] = json!(hash);
    list(&[small, entry("other", 5000)])
}

/// The stick has the model that came with EvolOS.
fn runs(id: &str, problem: Option<(&str, StartProblem)>) -> ModelFilesEvent {
    ModelFilesEvent::Running(RunningModel {
        id: Some(id.into()),
        problem: problem.map(|(id, problem)| (id.into(), problem)),
        has_included: true,
    })
}

impl World {
    fn new() -> World {
        let mut world = World {
            library: Library::default(),
            now: PASSED,
            chat: vec![],
            fetcher: vec![],
            storage: vec![],
        };
        world.input(Input::FetcherConnected);
        world.input(Input::StorageConnected);
        world.storage(runs("", None));
        world.storage(ModelFilesEvent::Files(vec![]));
        world.storage(ModelFilesEvent::Chosen(String::new()));
        world.storage(ModelFilesEvent::Room(1 << 32));
        world.input(Input::ChatConnected);
        world
    }

    /// With a list from the internet.
    fn with(content: &[u8]) -> World {
        let mut world = World::new();
        world.refresh(&small_list(content));
        world.forget();
        world
    }

    fn input(&mut self, input: Input) {
        for output in self.library.handle(input, self.now) {
            match output {
                Output::Chat(event) => self.chat.push(event),
                Output::Fetcher(request) => self.fetcher.push(request),
                Output::Storage(request) => self.storage.push(request),
            }
        }
    }

    fn forget(&mut self) {
        self.chat.clear();
        self.fetcher.clear();
        self.storage.clear();
    }

    fn chat(&mut self, request: LibraryRequest) {
        self.input(Input::Chat(request));
    }

    fn get(&mut self, id: &str) {
        self.chat(LibraryRequest::Get { id: id.into() });
    }

    fn storage(&mut self, event: ModelFilesEvent) {
        self.input(Input::Storage(event));
    }

    fn fetched(&mut self, event: FetchEvent) {
        self.input(Input::Fetcher(event));
    }

    /// Of the last file that was asked for.
    fn id(&self) -> u32 {
        let ids = self
            .fetcher
            .iter()
            .rev()
            .filter_map(|request| match request {
                FetchRequest::Get { id, .. } | FetchRequest::GetRest { id, .. } => Some(*id),
                FetchRequest::Stop => None,
            });
        ids.into_iter().next().expect("nothing was asked for")
    }

    fn found(&mut self, size: u64) {
        let id = self.id();
        self.fetched(FetchEvent::Found { id, size });
    }

    fn data(&mut self, content: &[u8]) {
        let id = self.id();
        for part in content.chunks(MAX_TEXT) {
            let data = part.into();
            self.fetched(FetchEvent::Data { id, data });
        }
    }

    fn done(&mut self) {
        let id = self.id();
        self.fetched(FetchEvent::Done { id });
    }

    fn failed(&mut self, problem: FetchProblem) {
        let id = self.id();
        self.fetched(FetchEvent::Failed { id, problem });
    }

    /// Until the next try. Returns how long that was.
    fn pass(&mut self) -> Duration {
        let before = self.now;
        self.now = self.library.deadline().expect("there is no next try");
        self.input(Input::Nothing);
        self.now - before
    }

    fn refresh(&mut self, list: &[u8]) {
        self.chat(LibraryRequest::Refresh);
        self.found(list.len() as u64);
        self.data(list);
        self.done();
    }

    /// Until the file is asked for.
    fn begin(&mut self) {
        self.get(MODEL);
        self.storage(ModelFilesEvent::Ready);
    }

    /// Until all was read back.
    fn load(&mut self, content: &[u8]) {
        self.begin();
        self.found(content.len() as u64);
        self.data(content);
        self.storage(ModelFilesEvent::Written(content.len() as u32));
        self.done();
        self.read_back(content);
    }

    fn read_back(&mut self, content: &[u8]) {
        for part in content.chunks(MAX_TEXT) {
            self.storage(ModelFilesEvent::Data(part.into()));
        }
    }

    fn state(&self, id: &str) -> Option<ModelState> {
        let mut state = None;
        for event in &self.chat {
            match event {
                LibraryEvent::List { .. } => state = None,
                LibraryEvent::Offer(offer) if offer.id == id => state = Some(offer.state),
                LibraryEvent::State {
                    id: other,
                    state: new,
                } if other == id => {
                    state = Some(*new);
                }
                _ => {}
            }
        }
        state
    }

    /// The last list, with whether it is new.
    fn list(&self) -> Option<(Vec<&str>, bool)> {
        let is_list = |event: &LibraryEvent| matches!(event, LibraryEvent::List { .. });
        let start = self.chat.iter().rposition(is_list)?;
        let LibraryEvent::List { count, is_new } = self.chat[start] else {
            return None;
        };
        let offers = self.chat[start + 1..]
            .iter()
            .map_while(|event| match event {
                LibraryEvent::Offer(offer) => Some(&*offer.id),
                _ => None,
            });
        let ids: Vec<&str> = offers.collect();
        assert_eq!(ids.len(), usize::from(count));
        Some((ids, is_new))
    }
}

const FAILED: fn(LibraryProblem) -> Option<ModelState> =
    |problem| Some(ModelState::Failed(problem));

#[test]
fn the_built_in_list_is_there_at_once() {
    let world = World::new();
    let ids = vec!["qwen3-0.6b", "qwen3-1.7b", "granite-4.1-3b", "qwen3-4b"];
    assert_eq!(world.list(), Some((ids, false)));
    assert_eq!(world.state("qwen3-0.6b"), Some(ModelState::Offered));
    assert_eq!(world.state("qwen3-1.7b"), Some(ModelState::Running));
    assert_eq!(world.chat.last(), Some(&LibraryEvent::Room(1 << 32)));
    assert!(world.fetcher.is_empty(), "nobody asked for a newer one");
}

#[test]
fn a_model_is_loaded_and_checked() {
    let content: Vec<u8> = (0..10_000).map(|index| (index * 7) as u8).collect();
    let mut world = World::with(&content);
    world.get(MODEL);
    let create = ModelFilesRequest::Create {
        id: MODEL.into(),
        bytes: 10_000,
        memory_mib: 6000,
    };
    assert_eq!(world.storage, [create]);
    assert!(world.fetcher.is_empty(), "there is no room yet");
    assert_eq!(world.state(MODEL), Some(ModelState::Loading { done: 0 }));

    world.storage(ModelFilesEvent::Ready);
    let [FetchRequest::Get { address, .. }] = &world.fetcher[..] else {
        panic!("{:?}", world.fetcher);
    };
    assert!(address.starts_with("https://huggingface.co/a/b/resolve/"));
    world.storage.clear();
    world.found(10_000);
    world.data(&content);
    let mut written: Vec<u8> = vec![];
    for request in &world.storage {
        let ModelFilesRequest::Write(data) = request else {
            panic!("{request:?}");
        };
        assert!(data.len() <= MAX_TEXT);
        written.extend(data);
    }
    assert_eq!(written, content);
    world.storage(ModelFilesEvent::Written(4000));
    assert_eq!(world.state(MODEL), Some(ModelState::Loading { done: 4000 }));
    world.done();
    assert_eq!(world.storage.last(), Some(&ModelFilesRequest::ReadBack));
    assert_eq!(world.state(MODEL), Some(ModelState::Checking));

    world.read_back(&content[..9999]);
    assert_eq!(world.storage.last(), Some(&ModelFilesRequest::ReadBack));
    world.read_back(&content[9999..]);
    assert_eq!(world.storage.last(), Some(&ModelFilesRequest::Keep));
    assert_eq!(world.state(MODEL), Some(ModelState::Checking));
    world.storage(ModelFilesEvent::Kept);
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
    assert_eq!(world.library.deadline(), None);
}

#[test]
fn a_wrong_file_is_forgotten() {
    let content = [5; 3000];
    let mut other = content;
    other[2999] = 6;
    let (short, long) = ([5; 2999], [5; 3001]);
    type Way = (&'static str, fn(&mut World, &[u8]));
    let ways: [Way; 2] = [
        ("size", |world, data| world.found(data.len() as u64)),
        ("no size", |_, _| {}),
    ];
    for (name, way) in ways {
        for wrong in [&other[..], &long] {
            let mut world = World::with(&content);
            world.begin();
            way(&mut world, wrong);
            let id = world.id();
            for part in wrong.chunks(MAX_TEXT) {
                let data = part.into();
                world.fetched(FetchEvent::Data { id, data });
            }
            world.fetched(FetchEvent::Done { id });
            assert_eq!(
                world.storage.last(),
                Some(&ModelFilesRequest::Drop),
                "{name}"
            );
            assert!(!world.storage.contains(&ModelFilesRequest::ReadBack));
            assert_eq!(world.state(MODEL), FAILED(LibraryProblem::WrongFile));
        }
    }
    let mut world = World::with(&content);
    world.begin();
    world.found(short.len() as u64);
    assert_eq!(world.state(MODEL), FAILED(LibraryProblem::WrongFile));
    assert_eq!(world.fetcher.last(), Some(&FetchRequest::Stop));

    // Another try is possible as soon as the storage is done.
    world.storage(ModelFilesEvent::Dropped);
    world.load(&content);
    world.storage(ModelFilesEvent::Kept);
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
}

#[test]
fn a_stick_that_forgets_is_noticed() {
    let content = [5; 3000];
    for wrong in [&[5; 2999][..], &[5; 3000], &[5; 3001]] {
        let mut read = wrong.to_vec();
        *read.last_mut().unwrap() = 4;
        let mut world = World::with(&content);
        world.load(&read);
        // The loading itself already notices it.
        assert!(!world.storage.contains(&ModelFilesRequest::Keep));

        let mut world = World::with(&content);
        world.begin();
        world.data(&content);
        world.done();
        world.read_back(&read);
        world.read_back(&[5; 2]);
        assert!(!world.storage.contains(&ModelFilesRequest::Keep));
        assert_eq!(world.storage.last(), Some(&ModelFilesRequest::Drop));
        assert_eq!(world.state(MODEL), FAILED(LibraryProblem::Stick));
    }
}

#[test]
fn an_interrupted_file_goes_on() {
    let content: Vec<u8> = (0..3000).map(|index| (index / 3) as u8).collect();
    let mut world = World::with(&content);
    world.begin();
    world.found(3000);
    world.data(&content[..1000]);
    world.failed(FetchProblem::Broken);
    assert_eq!(world.library.deadline(), Some(PASSED + PAUSE));
    assert_eq!(world.state(MODEL), Some(ModelState::Waiting { done: 0 }));
    world.storage(ModelFilesEvent::Written(1000));
    let waiting = Some(ModelState::Waiting { done: 1000 });
    assert_eq!(world.state(MODEL), waiting);
    let before = world.fetcher.len();
    world.input(Input::Nothing);
    assert_eq!(world.fetcher.len(), before, "too early");

    let old = world.id();
    world.now += PAUSE;
    world.input(Input::Nothing);
    let Some(&FetchRequest::GetRest { id, start, .. }) = world.fetcher.last() else {
        panic!("{:?}", world.fetcher);
    };
    assert_eq!(start, 1000);
    assert_ne!(id, old);
    world.fetched(FetchEvent::Data {
        id: old,
        data: vec![1; 10],
    });
    world.fetched(FetchEvent::Done { id: old });
    assert_eq!(world.state(MODEL), waiting);
    world.found(2000);
    let loading = ModelState::Loading { done: 1000 };
    assert_eq!(world.state(MODEL), Some(loading));
    world.data(&content[1000..]);
    world.done();
    world.read_back(&content);
    world.storage(ModelFilesEvent::Kept);
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
}

#[test]
fn a_dead_network_ends_the_loading_after_some_tries() {
    let mut world = World::with(&[1; 3000]);
    world.begin();
    for _ in 1..TRIES {
        world.failed(FetchProblem::Unreachable);
        world.pass();
    }
    world.failed(FetchProblem::Refused(503));
    assert_eq!(world.state(MODEL), FAILED(LibraryProblem::Unreachable));
    assert_eq!(world.storage.last(), Some(&ModelFilesRequest::Drop));
    assert_eq!(world.library.deadline(), None);
}

#[test]
fn what_has_begun_waits_for_the_network() {
    let mut world = World::with(&[1; 3000]);
    world.begin();
    world.found(3000);
    world.data(&[1; 1]);
    let problems = [
        FetchProblem::Broken,
        FetchProblem::Unreachable,
        FetchProblem::Refused(503),
        FetchProblem::Refused(403),
        FetchProblem::Identity,
        FetchProblem::Date,
        FetchProblem::Unreachable,
    ];
    let pauses = problems.map(|problem| {
        world.failed(problem);
        world.pass().as_secs()
    });
    assert_eq!(pauses, [5, 10, 20, 40, 60, 60, 60]);
    for _ in 0..1000 {
        world.failed(FetchProblem::Unreachable);
        world.pass();
    }
    assert!(!world.storage.contains(&ModelFilesRequest::Drop));
    world.found(2999);
    world.data(&[1; 2999]);
    world.done();
    assert_eq!(world.state(MODEL), Some(ModelState::Checking));

    let mut world = World::with(&[1; 3000]);
    world.begin();
    world.data(&[1; 1]);
    world.failed(FetchProblem::Unreachable);
    world.chat(LibraryRequest::Stop);
    assert_eq!(world.storage.last(), Some(&ModelFilesRequest::Drop));
    assert_eq!(world.state(MODEL), Some(ModelState::Offered));
}

#[test]
fn nobody_waits_for_a_file_that_is_gone() {
    for has_begun in [false, true] {
        let mut world = World::with(&[1; 3000]);
        world.begin();
        if has_begun {
            world.found(3000);
            world.data(&[1; 1]);
        }
        world.failed(FetchProblem::Refused(404));
        assert_eq!(world.state(MODEL), FAILED(LibraryProblem::Gone));
        assert_eq!(world.storage.last(), Some(&ModelFilesRequest::Drop));
        assert_eq!(world.library.deadline(), None);
    }
}

#[test]
fn tries_without_an_address_do_not_count() {
    let mut world = World::with(&[1; 3000]);
    world.begin();
    for _ in 0..100 {
        world.failed(FetchProblem::Offline);
        assert_eq!(world.state(MODEL), Some(ModelState::Waiting { done: 0 }));
        assert_eq!(world.pass(), PAUSE, "it goes on soon after the network");
    }
    for _ in 1..TRIES {
        world.failed(FetchProblem::Unreachable);
        world.pass();
    }
    world.failed(FetchProblem::Unreachable);
    assert_eq!(world.state(MODEL), FAILED(LibraryProblem::Unreachable));
}

#[test]
fn a_large_file_can_break_often() {
    let content = vec![9; 12 * PROGRESS as usize];
    let mut world = World::with(&content);
    world.begin();
    for part in content.chunks(PROGRESS as usize) {
        world.data(part);
        world.storage.clear();
        world.failed(FetchProblem::Broken);
        assert_eq!(world.pass(), PAUSE);
    }
    world.done();
    assert_eq!(world.state(MODEL), Some(ModelState::Checking));
}

#[test]
fn some_problems_do_not_pass() {
    for (problem, expected) in [
        (FetchProblem::Address, LibraryProblem::Unreachable),
        (FetchProblem::Random, LibraryProblem::Unreachable),
        (FetchProblem::Date, LibraryProblem::Clock),
        (FetchProblem::Identity, LibraryProblem::Unreachable),
        (FetchProblem::Refused(404), LibraryProblem::Gone),
        (FetchProblem::Refused(403), LibraryProblem::Unreachable),
        (FetchProblem::Refused(0), LibraryProblem::Unreachable),
    ] {
        let mut world = World::with(&[1; 3000]);
        world.begin();
        world.failed(problem);
        assert_eq!(world.state(MODEL), FAILED(expected));
        assert_eq!(world.storage.last(), Some(&ModelFilesRequest::Drop));
    }
}

#[test]
fn a_new_fetcher_goes_on_with_the_file() {
    let mut world = World::with(&[1; 3000]);
    world.begin();
    world.data(&[1; 2000]);
    world.input(Input::FetcherLost);
    world.now += PAUSE;
    world.fetcher.clear();
    world.input(Input::Nothing);
    assert!(world.fetcher.is_empty(), "nobody is there");
    world.input(Input::FetcherConnected);
    world.pass();
    assert!(matches!(
        world.fetcher[..],
        [FetchRequest::GetRest { start: 2000, .. }]
    ));
}

#[test]
fn a_storage_that_ends_takes_the_file_with_it() {
    let mut world = World::with(&[1; 3000]);
    world.begin();
    world.data(&[1; 2000]);
    world.input(Input::StorageLost);
    assert_eq!(world.fetcher.last(), Some(&FetchRequest::Stop));
    assert_eq!(world.state(MODEL), FAILED(LibraryProblem::Stick));
    assert_eq!(world.library.deadline(), None);
    world.get(MODEL);
    assert_eq!(world.state(MODEL), FAILED(LibraryProblem::Stick));

    world.input(Input::StorageConnected);
    world.storage.clear();
    world.get(MODEL);
    assert!(matches!(
        world.storage[..],
        [ModelFilesRequest::Create { .. }]
    ));
}

#[test]
fn the_storage_can_refuse_at_any_time() {
    for (no_room, problem) in [
        (true, LibraryProblem::NoRoom),
        (false, LibraryProblem::Stick),
    ] {
        for steps in 0..5 {
            let mut world = World::with(&[1; 3000]);
            world.get(MODEL);
            if steps > 0 {
                world.storage(ModelFilesEvent::Ready);
            }
            if steps > 1 {
                world.data(&[1; 3000]);
            }
            if steps > 2 {
                world.done();
            }
            if steps > 3 {
                world.read_back(&[1; 3000]);
            }
            world.fetcher.clear();
            let id = MODEL.into();
            world.storage(ModelFilesEvent::Failed { id, no_room });
            assert_eq!(world.state(MODEL), FAILED(problem), "{steps}");
            let is_loading = steps == 1 || steps == 2;
            assert_eq!(!world.fetcher.is_empty(), is_loading, "{steps}");
            world.storage.clear();
            world.get("other");
            assert_eq!(world.storage.len(), 1, "the next one can be loaded");
        }
    }
}

#[test]
fn loading_can_be_ended() {
    for steps in 0..4 {
        let mut world = World::with(&[1; 3000]);
        world.get(MODEL);
        if steps > 0 {
            world.storage(ModelFilesEvent::Ready);
        }
        if steps > 1 {
            world.data(&[1; 3000]);
        }
        if steps > 2 {
            world.done();
        }
        world.chat(LibraryRequest::Stop);
        world.chat(LibraryRequest::Stop);
        let is_drop = |request: &&ModelFilesRequest| **request == ModelFilesRequest::Drop;
        assert_eq!(world.storage.iter().filter(is_drop).count(), 1);
        assert_eq!(world.state(MODEL), Some(ModelState::Offered));
        // What was on its way changes nothing.
        world.storage.clear();
        world.storage(ModelFilesEvent::Ready);
        world.storage(ModelFilesEvent::Written(5));
        world.storage(ModelFilesEvent::Data(vec![1; 100]));
        let id = MODEL.into();
        world.storage(ModelFilesEvent::Failed { id, no_room: true });
        assert_eq!(world.state(MODEL), Some(ModelState::Offered));
        world.storage(ModelFilesEvent::Dropped);
        assert!(world.storage.is_empty());
        world.get(MODEL);
        assert_eq!(world.storage.len(), 1);
    }
    let mut world = World::new();
    world.forget();
    world.chat(LibraryRequest::Stop);
    assert!(world.storage.is_empty() && world.fetcher.is_empty() && world.chat.is_empty());
}

#[test]
fn only_one_model_loads_at_a_time() {
    let mut world = World::with(&[1; 3000]);
    world.begin();
    world.forget();
    world.get("other");
    world.get(MODEL);
    world.get("nobody");
    world.get("");
    assert!(world.storage.is_empty() && world.fetcher.is_empty());
    assert_eq!(world.state("other"), Some(ModelState::Offered));
    assert_eq!(world.state(MODEL), Some(ModelState::Loading { done: 0 }));
}

#[test]
fn what_is_there_is_not_loaded_again() {
    let mut world = World::with(&[1; 3000]);
    world.storage(ModelFilesEvent::Files(vec![file(MODEL, 3000)]));
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
    world.forget();
    world.get(MODEL);
    world.get("qwen3-1.7b");
    assert!(world.storage.is_empty());
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
    assert_eq!(world.state("qwen3-1.7b"), Some(ModelState::Running));
}

#[test]
fn an_old_file_can_be_replaced() {
    let content = [1; 3000];
    let mut world = World::with(&content);
    world.storage(ModelFilesEvent::Files(vec![
        file(MODEL, 2900),
        file("other", 5000),
    ]));
    let old = Some(ModelState::Outdated { bytes: 2900 });
    assert_eq!(world.state(MODEL), old);
    assert_eq!(world.state("other"), Some(ModelState::OnStick));

    // It is still a model that can be chosen.
    world.chat(LibraryRequest::Use { id: MODEL.into() });
    world.storage(ModelFilesEvent::Chosen(MODEL.into()));
    assert_eq!(world.state(MODEL), Some(ModelState::Next));
    world.storage(ModelFilesEvent::Chosen(String::new()));
    assert_eq!(world.state(MODEL), old);

    world.storage.clear();
    world.get(MODEL);
    let id = MODEL.to_string();
    let create = ModelFilesRequest::Create {
        id: id.clone(),
        bytes: 3000,
        memory_mib: 6000,
    };
    assert_eq!(world.storage, [ModelFilesRequest::Remove { id }, create]);
    assert_eq!(world.state(MODEL), Some(ModelState::Loading { done: 0 }));
    world.storage(ModelFilesEvent::Files(vec![file("other", 5000)]));
    world.storage(ModelFilesEvent::Ready);
    world.found(3000);
    world.data(&content);
    world.done();
    world.read_back(&content);
    world.storage(ModelFilesEvent::Kept);
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
}

#[test]
fn an_old_file_stays_while_it_runs() {
    let mut world = World::with(&[1; 3000]);
    world.storage(ModelFilesEvent::Files(vec![file(MODEL, 2900)]));
    world.storage(runs(MODEL, None));
    assert_eq!(world.state(MODEL), Some(ModelState::Running));
    world.storage.clear();
    world.get(MODEL);
    assert!(world.storage.is_empty());
    let about = |world: &mut World| {
        world.input(Input::ChatConnected);
        let mut offers = world.chat.iter().rev().filter_map(|event| match event {
            LibraryEvent::Offer(offer) if offer.id == MODEL => Some(offer.about.clone()),
            _ => None,
        });
        offers.next().unwrap()
    };
    assert_eq!(about(&mut world), RUNS_OLD);
    assert!(RUNS_OLD.is_ascii() && !RUNS_OLD.contains(['\n', '\\']));
    world.storage(ModelFilesEvent::Files(vec![file(MODEL, 3000)]));
    assert_ne!(about(&mut world), RUNS_OLD);
}

#[test]
fn a_model_can_be_chosen() {
    let mut world = World::with(&[1; 3000]);
    let choose = |id: &str| LibraryRequest::Use { id: id.into() };
    world.chat(choose(MODEL));
    world.chat(choose("nobody"));
    assert!(world.storage.is_empty(), "it is not there");
    world.storage(ModelFilesEvent::Files(vec![file(MODEL, 3000)]));
    world.chat(choose(MODEL));
    let id = MODEL.to_string();
    assert_eq!(world.storage, [ModelFilesRequest::Use { id }]);
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
    world.storage(ModelFilesEvent::Chosen(MODEL.into()));
    assert_eq!(world.state(MODEL), Some(ModelState::Next));
    assert_eq!(world.state("qwen3-1.7b"), None, "it still runs");

    // Back to the included one, which has no name for the storage.
    world.storage.clear();
    world.chat(choose("qwen3-1.7b"));
    let id = String::new();
    assert_eq!(world.storage, [ModelFilesRequest::Use { id }]);
    world.storage(ModelFilesEvent::Chosen(String::new()));
    assert_eq!(world.state(MODEL), Some(ModelState::OnStick));
    assert_eq!(world.state("qwen3-1.7b"), Some(ModelState::Running));
}

#[test]
fn the_user_hears_which_model_runs_and_why() {
    let mut world = World::with(&[1; 3000]);
    world.storage(ModelFilesEvent::Files(vec![file(MODEL, 3000)]));
    world.storage(ModelFilesEvent::Chosen(MODEL.into()));
    world.storage(runs(MODEL, None));
    assert_eq!(world.state(MODEL), Some(ModelState::Running));
    assert_eq!(world.state("qwen3-1.7b"), Some(ModelState::OnStick));
    world.storage(ModelFilesEvent::Chosen(String::new()));
    assert_eq!(world.state("qwen3-1.7b"), Some(ModelState::Next));

    world.storage(ModelFilesEvent::Chosen(MODEL.into()));
    for (problem, state) in [
        (StartProblem::Memory, LibraryProblem::Memory),
        (StartProblem::Missing, LibraryProblem::Damaged),
        (StartProblem::Unreadable, LibraryProblem::Damaged),
    ] {
        world.storage(runs("", Some((MODEL, problem))));
        assert_eq!(world.state(MODEL), FAILED(state));
        assert_eq!(world.state("qwen3-1.7b"), Some(ModelState::Running));
    }

    // The included one is too large as well.
    world.storage(ModelFilesEvent::Chosen(String::new()));
    world.storage(ModelFilesEvent::Running(RunningModel {
        id: None,
        problem: Some((String::new(), StartProblem::Memory)),
        has_included: true,
    }));
    let state = world.state("qwen3-1.7b");
    assert_eq!(state, FAILED(LibraryProblem::Memory));
}

#[test]
fn a_stick_without_the_included_model_can_get_it() {
    let id = "qwen3-1.7b";
    let mut world = World::new();
    world.storage(ModelFilesEvent::Running(RunningModel::default()));
    assert_eq!(world.state(id), Some(ModelState::Offered));
    let is_included =
        |event: &LibraryEvent| matches!(event, LibraryEvent::Offer(offer) if offer.is_included);
    let last = world
        .chat
        .iter()
        .rposition(|event| matches!(event, LibraryEvent::List { .. }));
    assert!(!world.chat[last.unwrap()..].iter().any(is_included));

    let bytes = 1_107_409_472;
    world.storage.clear();
    world.get(id);
    let [
        ModelFilesRequest::Create {
            id: created,
            bytes: size,
            ..
        },
    ] = &world.storage[..]
    else {
        panic!("{:?}", world.storage);
    };
    assert_eq!((&**created, *size), (id, bytes));
    world.chat(LibraryRequest::Stop);
    world.storage(ModelFilesEvent::Dropped);

    world.storage(ModelFilesEvent::Files(vec![file(id, bytes)]));
    assert_eq!(world.state(id), Some(ModelState::OnStick));
    world.storage.clear();
    world.chat(LibraryRequest::Use { id: id.into() });
    assert_eq!(world.storage, [ModelFilesRequest::Use { id: id.into() }]);
    world.storage(ModelFilesEvent::Chosen(id.into()));
    assert_eq!(world.state(id), Some(ModelState::Next));
    world.storage.clear();
    world.chat(LibraryRequest::Remove { id: id.into() });
    assert_eq!(world.storage, [ModelFilesRequest::Remove { id: id.into() }]);

    // An id without a name belongs to nobody then.
    world.chat.clear();
    world.storage(ModelFilesEvent::Failed {
        id: String::new(),
        no_room: false,
    });
    assert!(world.chat.is_empty(), "{:?}", world.chat);
}

#[test]
fn a_model_can_be_removed() {
    let mut world = World::with(&[1; 3000]);
    let remove = |id: &str| LibraryRequest::Remove { id: id.into() };
    let files = vec![file(MODEL, 3000), file("other", 5000)];
    world.storage(ModelFilesEvent::Files(files));
    world.storage(runs("other", None));
    world.chat.clear();
    for id in ["other", "qwen3-1.7b", "nobody", ""] {
        world.chat(remove(id));
    }
    assert!(world.storage.is_empty(), "{:?}", world.storage);
    assert_eq!(world.state("other"), Some(ModelState::Running));

    world.chat(remove(MODEL));
    let id = MODEL.to_string();
    assert_eq!(world.storage, [ModelFilesRequest::Remove { id }]);
    let files = vec![file("other", 5000)];
    world.storage(ModelFilesEvent::Files(files));
    assert_eq!(world.state(MODEL), Some(ModelState::Offered));
}

#[test]
fn removing_waits_for_the_file_that_loads() {
    let mut world = World::with(&[1; 3000]);
    world.storage(ModelFilesEvent::Files(vec![file("other", 5000)]));
    world.begin();
    world.storage.clear();
    for _ in 0..3 {
        world.chat(LibraryRequest::Remove { id: "other".into() });
    }
    assert!(world.storage.is_empty());
    world.chat(LibraryRequest::Stop);
    world.storage(ModelFilesEvent::Dropped);
    let remove = ModelFilesRequest::Remove { id: "other".into() };
    assert_eq!(world.storage, [ModelFilesRequest::Drop, remove]);
    world.input(Input::Nothing);
    assert_eq!(world.storage.len(), 2);
}

#[test]
fn a_failed_change_is_said_once() {
    let mut world = World::with(&[1; 3000]);
    world.storage(ModelFilesEvent::Files(vec![file(MODEL, 3000)]));
    world.chat.clear();
    world.storage(ModelFilesEvent::Failed {
        id: MODEL.into(),
        no_room: false,
    });
    let state = |state| LibraryEvent::State {
        id: MODEL.into(),
        state,
    };
    let failed = state(ModelState::Failed(LibraryProblem::Stick));
    assert_eq!(world.chat, [failed]);
    world.chat.clear();
    world.storage(ModelFilesEvent::Failed {
        id: String::new(),
        no_room: false,
    });
    assert_eq!(world.state("qwen3-1.7b"), FAILED(LibraryProblem::Stick));
}

#[test]
fn a_newer_list_replaces_the_old_one() {
    let mut world = World::new();
    world.forget();
    world.chat(LibraryRequest::Refresh);
    world.chat(LibraryRequest::Refresh);
    let [FetchRequest::Get { address, .. }] = &world.fetcher[..] else {
        panic!("{:?}", world.fetcher);
    };
    assert_eq!(address, LIST);
    let list = small_list(&[1; 3000]);
    world.found(list.len() as u64);
    world.data(&list);
    assert_eq!(world.list(), None);
    world.done();
    let ids = vec![MODEL, "other", "qwen3-1.7b"];
    assert_eq!(world.list(), Some((ids, true)), "the included one stays");
    let mut included = world.chat.iter().filter_map(|event| match event {
        LibraryEvent::Offer(offer) if offer.is_included => Some(&*offer.id),
        _ => None,
    });
    assert_eq!(
        (included.next(), included.next()),
        (Some("qwen3-1.7b"), None)
    );
    world.chat.clear();
    world.input(Input::ChatConnected);
    assert_eq!(world.list().unwrap().0.len(), 3);
}

#[test]
fn a_list_that_cannot_be_used_changes_nothing() {
    let good = small_list(&[1; 3000]);
    let old = vec!["qwen3-0.6b", "qwen3-1.7b", "granite-4.1-3b", "qwen3-4b"];
    let ways: [fn(&mut World, &[u8]); 9] = [
        |world, _| world.failed(FetchProblem::Unreachable),
        |world, _| world.failed(FetchProblem::Refused(404)),
        |world, _| world.done(),
        |world, _| world.found(MAX_LIST as u64 + 1),
        |world, _| world.found(u64::MAX),
        |world, good| {
            world.data(&good[..good.len() - 1]);
            world.done();
        },
        |world, _| {
            let id = world.id();
            for _ in 0..=MAX_LIST / MAX_TEXT {
                let data = vec![b' '; MAX_TEXT];
                world.fetched(FetchEvent::Data { id, data });
            }
        },
        |world, good| {
            world.data(good);
            world.input(Input::FetcherLost);
        },
        |world, good| {
            world.data(good);
            world.get("qwen3-4b");
            world.storage(ModelFilesEvent::Ready);
        },
    ];
    for (index, way) in ways.into_iter().enumerate() {
        let mut world = World::new();
        world.chat(LibraryRequest::Refresh);
        world.chat.clear();
        way(&mut world, &good);
        assert_eq!(world.list(), Some((old.clone(), false)), "{index}");
    }
}

#[test]
fn the_list_waits_while_a_model_loads() {
    let mut world = World::with(&[1; 3000]);
    world.begin();
    world.forget();
    world.chat(LibraryRequest::Refresh);
    assert!(world.fetcher.is_empty());
    assert!(world.list().unwrap().1, "it came from the internet before");
    let mut world = World::new();
    world.input(Input::FetcherLost);
    world.forget();
    world.chat(LibraryRequest::Refresh);
    assert!(world.fetcher.is_empty());
    assert!(!world.list().unwrap().1);
}

#[test]
fn a_model_that_left_the_list_can_still_be_removed() {
    let mut world = World::new();
    world.storage(ModelFilesEvent::Files(vec![file("old", 100)]));
    let ids = vec![
        "old",
        "qwen3-0.6b",
        "qwen3-1.7b",
        "granite-4.1-3b",
        "qwen3-4b",
    ];
    assert_eq!(world.list().unwrap().0, ids);
    assert_eq!(world.state("old"), Some(ModelState::OnStick));
    world.storage.clear();
    world.chat(LibraryRequest::Remove { id: "old".into() });
    assert_eq!(world.storage.len(), 1);
    world.storage(ModelFilesEvent::Files(vec![]));
    assert_eq!(world.list().unwrap().0, &ids[1..]);
}

#[test]
fn what_is_on_the_stick_is_always_offered() {
    let full: Vec<_> = (0..MAX_OFFERS)
        .map(|number| entry(&format!("m{number}"), 10 + number as u64))
        .collect();
    let mut world = World::new();
    world.refresh(&list(&full));
    let last = format!("m{}", MAX_OFFERS - 1);
    let files = ["old", "older", &last].map(|id| file(id, 1_000_000));
    world.storage(ModelFilesEvent::Files(files.into()));
    let (ids, _) = world.list().unwrap();
    assert_eq!(ids.len(), MAX_OFFERS);
    for id in ["old", "older", &last, "qwen3-1.7b", "m0"] {
        assert!(ids.contains(&id), "{id}");
    }
}

#[test]
fn a_storage_gone_mad_does_no_harm() {
    let content = [1; 3000];
    let long = "x".repeat(900);
    let odd = vec![
        ModelFilesEvent::Files(vec![file(&long, 1), file("", 1), file("A b", 1)]),
        ModelFilesEvent::Files(vec![file(MODEL, 1), file(MODEL, 2)]),
        ModelFilesEvent::Files(vec![]),
        ModelFilesEvent::Room(u64::MAX),
        ModelFilesEvent::Chosen(long.clone()),
        ModelFilesEvent::Running(RunningModel {
            id: Some(long.clone()),
            problem: Some((long, StartProblem::Missing)),
            has_included: false,
        }),
        ModelFilesEvent::Ready,
        ModelFilesEvent::Written(u32::MAX),
        ModelFilesEvent::Data(vec![]),
        ModelFilesEvent::Data(vec![1; 1000]),
        ModelFilesEvent::Kept,
        ModelFilesEvent::Dropped,
        ModelFilesEvent::Failed {
            id: MODEL.into(),
            no_room: true,
        },
        ModelFilesEvent::Failed {
            id: "A b".into(),
            no_room: false,
        },
    ];
    let mut state = 1_u32;
    for _ in 0..300 {
        let mut world = World::with(&content);
        for _ in 0..60 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let choice = (state >> 8) as usize;
            match choice % 7 {
                0 => world.get(MODEL),
                1 if !world.fetcher.is_empty() => {
                    world.data(&content);
                    world.done();
                }
                2 => world.chat(LibraryRequest::Stop),
                3 if world.library.deadline().is_some() => {
                    world.pass();
                }
                3 if !world.fetcher.is_empty() => world.failed(FetchProblem::Broken),
                _ => world.storage(odd[choice / 7 % odd.len()].clone()),
            }
        }
        for event in &world.chat {
            assert!(postcard::to_allocvec(event).unwrap().len() <= 1024);
            if let LibraryEvent::State {
                state: ModelState::Loading { done } | ModelState::Waiting { done },
                ..
            } = event
            {
                assert!(*done <= 3000);
            }
        }
        let keeps = world.storage.iter();
        let keeps = keeps.filter(|request| **request == ModelFilesRequest::Keep);
        let reads = world.storage.iter();
        let reads = reads.filter(|request| **request == ModelFilesRequest::ReadBack);
        assert!(keeps.count() <= reads.count());
    }
}
