use super::*;
use crate::{
    kdbx::tests::{FILES, PASSPHRASE},
    keys::{Input, tests::World},
};
use evolos_protocol::{
    KeyFileEvent, KeyFileFault, KeysEvent, KeysRequest, WifiKeysEvent, WifiKeysRequest,
};

fn keep(name: &str, password: &str) -> Input {
    let (name, password) = (name.into(), password.into());
    Input::Wifi(WifiKeysRequest::Keep { name, password })
}

fn create(passphrase: &str) -> Input {
    Input::Chat(KeysRequest::Create(passphrase.into()))
}

fn answer(is_saved: bool) -> Input {
    Input::File(KeyFileEvent::Saved(is_saved))
}

/// What happened after one input.
#[derive(Default, Debug)]
struct Happened {
    keeping: Option<Keeping>,
    state: Option<KeysState>,
    /// The file for the storage, with the checksum of the one it replaces.
    file: Option<(u32, Vec<u8>)>,
    networks: Vec<[String; 2]>,
}

impl Happened {
    fn saves(&self, before: &[u8]) -> Vec<u8> {
        let (base, file) = self.file.clone().expect("nothing is saved");
        assert_eq!(base, checksum(&[before]));
        assert_eq!(self.keeping, Some(Keeping::Saving));
        file
    }
}

impl World {
    fn give(&mut self, input: Input) -> Happened {
        let mut happened = Happened::default();
        let mut parts = Vec::new();
        for output in self.0.handle(input) {
            match output {
                Output::Chat(KeysEvent::Keeping(keeping)) => happened.keeping = Some(keeping),
                Output::Chat(KeysEvent::State(state)) => happened.state = Some(state),
                Output::Storage(KeyFileRequest::Save { base, data, last }) => {
                    assert!(happened.file.is_none(), "one at a time");
                    assert!(data.len() <= MAX_TEXT);
                    parts.extend(data);
                    if last {
                        happened.file = Some((base, core::mem::take(&mut parts)));
                    }
                }
                Output::Wifi(WifiKeysEvent::Network { name, password }) => {
                    happened.networks.push([name, password]);
                }
                _ => {}
            }
        }
        assert!(parts.is_empty());
        happened
    }

    fn missing() -> World {
        let mut world = World::new();
        world.0.handle(Input::File(KeyFileEvent::Missing));
        world
    }
}

/// What a new start reads from the file.
fn networks_in(file: &[u8], passphrase: &str) -> Vec<[String; 2]> {
    let mut world = World::new();
    world.file(file);
    world.open(passphrase);
    assert_eq!(world.0.state, KeysState::Open);
    world.give(Input::WifiConnected).networks
}

fn network(name: &str, password: &str) -> [String; 2] {
    [name.into(), password.into()]
}

#[test]
fn a_password_goes_into_an_open_file() {
    let mut world = World::opened();
    let file = world.give(keep("Home", "secret")).saves(FILES[0]);
    let done = world.give(answer(true));
    let home = network("Home", "secret");
    assert_eq!(done.keeping, Some(Keeping::Saved));
    assert_eq!(done.networks, std::slice::from_ref(&home));
    assert_eq!(networks_in(&file, PASSPHRASE), [home]);

    let after = world.give(Input::File(KeyFileEvent::Missing));
    assert_eq!(after.state, Some(KeysState::NoFile));
    assert_eq!(after.keeping, Some(Keeping::Nothing));
    let same = world.file(&file);
    assert_eq!(same, Some(KeysState::Locked));
    world.open(PASSPHRASE);
    let again = world.give(keep("Home", "secret"));
    assert!(again.file.is_none(), "it is there already");
    assert_eq!(again.keeping, Some(Keeping::Saved));

    let changed = world.give(keep("Home", "other")).saves(&file);
    world.give(answer(true));
    let other = network("Home", "other");
    assert_eq!(networks_in(&changed, PASSPHRASE), [other]);
}

#[test]
fn a_password_waits_for_the_passphrase() {
    let mut world = World::new();
    assert!(world.give(keep("Home", "first")).file.is_none());
    world.file(FILES[1]);
    let waiting = world.give(keep("Home", "secret"));
    assert_eq!(waiting.keeping, Some(Keeping::Waiting));
    assert!(waiting.file.is_none());
    world.give(keep("Work", "other"));
    let wrong = world.give(Input::Chat(KeysRequest::Open("a".into())));
    assert_eq!(wrong.keeping, Some(Keeping::Waiting));
    let opened = world.give(Input::Chat(KeysRequest::Open(PASSPHRASE.into())));
    let file = opened.saves(FILES[1]);
    let mut there = networks_in(&file, PASSPHRASE);
    there.sort();
    assert_eq!(there, [network("Home", "secret"), network("Work", "other")]);
}

#[test]
fn a_person_makes_a_file_with_a_passphrase() {
    let mut world = World::missing();
    assert_eq!(
        world.give(keep("Home", "secret")).keeping,
        Some(Keeping::Waiting)
    );
    let short = world.give(create("1234567"));
    assert!(short.file.is_none());
    let file = world.give(create("a new passphrase")).saves(&[]);
    let done = world.give(answer(true));
    assert_eq!(done.state, Some(KeysState::Open));
    assert_eq!(done.keeping, Some(Keeping::Saved));
    let home = network("Home", "secret");
    assert_eq!(networks_in(&file, "a new passphrase"), [home]);
    assert_eq!(world.file(&file), None, "the storage reads it again");
    assert_eq!(world.0.state, KeysState::Open);
    let more = world.give(keep("Work", "other"));
    more.saves(&file);
}

#[test]
fn no_file_is_replaced_by_a_new_one() {
    let mut unusable = World::new();
    unusable.0.handle(Input::File(KeyFileEvent::TooLarge));
    let mut locked = World::new();
    locked.file(FILES[0]);
    for world in [World::new(), unusable, locked, World::opened()] {
        let mut world = world;
        let state = world.0.state;
        world.give(keep("Home", "secret"));
        world.0.handle(answer(false));
        assert!(world.give(create("a new passphrase")).file.is_none());
        assert_eq!(world.0.state, state);
    }
    let fault = KeysState::Unusable(KeyFileFault::TooLarge);
    let mut world = World::new();
    assert_eq!(
        world.state(Input::File(KeyFileEvent::TooLarge)),
        Some(fault)
    );
}

#[test]
fn a_disk_that_does_not_write_changes_nothing() {
    let mut world = World::opened();
    world.give(keep("Home", "secret")).saves(FILES[0]);
    let failed = world.give(answer(false));
    assert_eq!(failed.keeping, Some(Keeping::Failed(KeepProblem::Disk)));
    assert!(failed.file.is_none(), "it does not try forever");
    assert_eq!(world.0.state, KeysState::Open);
    let next = world.give(keep("Work", "other")).saves(FILES[0]);
    assert_eq!(networks_in(&next, PASSPHRASE).len(), 2, "both wait");

    let mut world = World::missing();
    world.give(keep("Home", "secret"));
    world.give(create("a new passphrase")).saves(&[]);
    let failed = world.give(answer(false));
    assert_eq!(failed.state, Some(KeysState::NoFile));
    world.give(create("another passphrase")).saves(&[]);
}

#[test]
fn two_passwords_follow_one_another() {
    let mut world = World::opened();
    let first = world.give(keep("Home", "secret")).saves(FILES[0]);
    let more = world.give(keep("Work", "other"));
    assert!(more.file.is_none());
    assert_eq!(more.keeping, Some(Keeping::Saving));
    let changed = world.give(keep("Home", "changed"));
    assert!(changed.file.is_none());
    let second = world.give(answer(true)).saves(&first);
    assert_eq!(world.give(answer(true)).keeping, Some(Keeping::Saved));
    let mut there = networks_in(&second, PASSPHRASE);
    there.sort();
    assert_eq!(
        there,
        [network("Home", "changed"), network("Work", "other")]
    );
}

#[test]
fn another_file_from_outside_is_not_overwritten() {
    let mut world = World::opened();
    world.give(keep("Home", "secret")).saves(FILES[0]);
    // The person copied another one while the storage was at work.
    assert_eq!(world.file(FILES[1]), Some(KeysState::Locked));
    let refused = world.give(answer(false));
    assert!(refused.file.is_none());
    assert_eq!(refused.keeping, Some(Keeping::Waiting));
    let opened = world.give(Input::Chat(KeysRequest::Open(PASSPHRASE.into())));
    let next = opened.saves(FILES[1]);
    assert_eq!(networks_in(&next, PASSPHRASE).len(), 1);
}

#[test]
fn an_answer_that_got_lost_is_found_in_the_file() {
    for is_there in [false, true] {
        let mut world = World::opened();
        let new = world.give(keep("Home", "secret")).saves(FILES[0]);
        world.give(Input::StorageConnected);
        let file = if is_there { &new[..] } else { FILES[0] };
        let mut happened = Vec::new();
        let count = file.len().div_ceil(MAX_TEXT);
        for (index, part) in file.chunks(MAX_TEXT).enumerate() {
            let last = index + 1 == count;
            let data = part.into();
            let event = KeyFileEvent::Content { data, last };
            happened.push(world.give(Input::File(event)));
        }
        assert_eq!(world.0.state, KeysState::Open);
        let last = happened.pop().unwrap();
        match is_there {
            true => assert_eq!(last.keeping, Some(Keeping::Saved)),
            false => assert_eq!(networks_in(&last.saves(FILES[0]), PASSPHRASE).len(), 1),
        }
    }
}

#[test]
fn what_is_no_network_is_not_kept() {
    let mut world = World::opened();
    let long = "x".repeat(MAX_NETWORK_NAME + 1);
    let longer = "x".repeat(MAX_WIFI_PASSWORD + 1);
    for (name, password) in [("", "a"), ("a", ""), (&*long, "a"), ("a", &*longer)] {
        assert!(world.give(keep(name, password)).file.is_none());
    }
    let mut world = World::new();
    for index in 0..MAX_NETWORKS * 2 {
        world.give(keep(&alloc::format!("network {index}"), "a"));
    }
    assert_eq!(world.0.saving.waiting.len(), MAX_NETWORKS);
    let odd = World::opened().give(keep("a\nb", "secret"));
    let problem = KeepProblem::NotUnderstood;
    assert_eq!(odd.keeping, Some(Keeping::Failed(problem)));
}
