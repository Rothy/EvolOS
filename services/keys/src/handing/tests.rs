use super::*;
use crate::{
    Input,
    kdbx::tests::{FILES, PASSPHRASE},
    keys::tests::World,
};
use alloc::format;
use evolos_protocol::{
    DeviceWifiRequest, KeyFileEvent, KeyFileRequest, KeysRequest, KeysState, WifiKeysEvent,
    WifiKeysRequest,
};

/// Has the network "Home" for the PC and with another password for devices, and
/// "Garage" only for devices.
const WITH_WIFI: &[u8] = include_bytes!("../../../../tests/keys/with-wifi.kdbx");

const TYPED: &str = "typed for devices";

fn login(name: &str, password: &str) -> WifiLogin {
    let (name, password) = (name.into(), password.into());
    WifiLogin { name, password }
}

fn known(name: &str, is_own: bool) -> KnownWifi {
    let name = name.into();
    KnownWifi { name, is_own }
}

impl World {
    fn with_wifi() -> World {
        let mut world = World::new();
        world.file(WITH_WIFI);
        world.open(PASSPHRASE);
        assert_eq!(world.0.state, KeysState::Open);
        world
    }

    fn without_file() -> World {
        let mut world = World::new();
        world.0.handle(Input::File(KeyFileEvent::Missing));
        world
    }

    /// A person lets devices have this network.
    fn lets(&mut self, name: &str, password: Option<&str>) -> bool {
        let request = KeysRequest::LetDevices {
            id: 7,
            name: name.into(),
            password: password.map(Into::into),
        };
        let mut outputs = self.0.handle(Input::Chat(request));
        let Some(Output::Chat(KeysEvent::Let { id: 7, is_let })) = outputs.pop() else {
            panic!("no answer: {outputs:?}");
        };
        let is_list = |it: &Output| matches!(it, Output::Chat(KeysEvent::Networks { .. }));
        assert!(outputs.iter().all(is_list), "{outputs:?}");
        is_let
    }

    fn gives(&mut self, number: u32, name: &str) -> Option<WifiLogin> {
        let name = name.into();
        let give = DeviceWifiRequest::Give { number, name };
        let outputs = self.0.handle(Input::Devices(give));
        let [Output::Devices(event)] = &outputs[..] else {
            panic!("one answer, and only to devices: {outputs:?}");
        };
        match event {
            DeviceWifiEvent::Given { number: it, login } => {
                assert_eq!(*it, number);
                assert!(login.for_device().is_some());
                Some(login.clone())
            }
            DeviceWifiEvent::NotGiven { number: it } => {
                assert_eq!(*it, number);
                None
            }
        }
    }

    fn works(&mut self, number: u32) -> Vec<Output> {
        let works = DeviceWifiRequest::Works { number };
        self.0.handle(Input::Devices(works))
    }

    fn fails(&mut self, number: u32) -> Vec<Output> {
        let fails = DeviceWifiRequest::Fails { number };
        self.0.handle(Input::Devices(fails))
    }

    fn keep(&mut self, name: &str, password: &str) -> Vec<Output> {
        let (name, password) = (name.into(), password.into());
        let keep = WifiKeysRequest::Keep { name, password };
        self.0.handle(Input::Wifi(keep))
    }

    fn saved(&mut self) -> Vec<Output> {
        self.0.handle(Input::File(KeyFileEvent::Saved(true)))
    }

    /// What a new chat hears of networks.
    fn networks(&mut self) -> Vec<KnownWifi> {
        networks(&self.0.handle(Input::ChatConnected)).expect("a new chat hears it always")
    }
}

/// The list that goes to the chat, if one does, whole and before the state.
fn networks(outputs: &[Output]) -> Option<Vec<KnownWifi>> {
    let mut all: Option<Vec<KnownWifi>> = None;
    let mut is_whole = true;
    for output in outputs {
        match output {
            Output::Chat(KeysEvent::Networks {
                first,
                networks,
                last,
            }) => {
                assert_eq!(*first, is_whole);
                assert!(networks.len() <= NETWORKS_PER_MESSAGE);
                if *first {
                    all = Some(Vec::new());
                }
                all.as_mut().unwrap().extend(networks.iter().cloned());
                is_whole = *last;
            }
            Output::Chat(KeysEvent::State(_)) => assert!(is_whole),
            _ => {}
        }
    }
    assert!(is_whole);
    all
}

/// The new file for the storage.
fn file(outputs: &[Output]) -> Option<Vec<u8>> {
    let parts = outputs.iter().filter_map(|output| match output {
        Output::Storage(KeyFileRequest::Save { data, .. }) => Some(&data[..]),
        _ => None,
    });
    let file = parts.collect::<Vec<_>>().concat();
    (!file.is_empty()).then_some(file)
}

/// What `wifi` hears, as lines.
fn for_wifi(outputs: &[Output]) -> Vec<String> {
    let events = outputs.iter().filter_map(|output| match output {
        Output::Wifi(WifiKeysEvent::Clear) => Some("clear".into()),
        Output::Wifi(WifiKeysEvent::Network { name, password }) => {
            Some(format!("{name}: {password}"))
        }
        _ => None,
    });
    events.collect()
}

/// What a new start gives to `wifi` from this file.
fn of_the_pc(file: &[u8]) -> Vec<String> {
    let mut world = World::new();
    world.file(file);
    world.open(PASSPHRASE);
    for_wifi(&world.0.handle(Input::WifiConnected))
}

#[test]
fn devices_get_only_what_a_person_let_them_have() {
    let mut world = World::with_wifi();
    for name in ["Home", "Garage", "Other", ""] {
        assert_eq!(world.gives(1, name), None, "{name}");
    }
    assert!(world.lets("Garage", None));
    let garage = login("Garage", "password of the garage");
    assert_eq!(world.gives(2, "Garage"), Some(garage));
    assert_eq!(world.gives(3, "Home"), None, "this one is not let");
    assert_eq!(world.gives(3, "garage"), None);

    assert!(!world.lets("Other", None), "nobody knows its password");
    assert_eq!(world.gives(4, "Other"), None);
    assert!(world.lets("Other", Some(TYPED)));
    assert_eq!(world.gives(5, "Other"), Some(login("Other", TYPED)));
}

#[test]
fn a_new_start_lets_nothing() {
    let mut world = World::with_wifi();
    assert!(world.lets("Home", None) && world.lets("Shed", Some(TYPED)));
    assert!(world.gives(1, "Home").is_some());
    world.0.handle(Input::ChatConnected);
    world.0.handle(Input::DevicesConnected);
    assert!(world.gives(2, "Home").is_some(), "only a channel is new");

    let mut world = World::with_wifi();
    assert_eq!(world.gives(3, "Home"), None);
    assert_eq!(world.gives(3, "Shed"), None);
}

#[test]
fn a_closed_file_gives_nothing() {
    let mut world = World::new();
    world.file(WITH_WIFI);
    assert!(!world.lets("Home", None));
    assert_eq!(world.networks(), []);
    let opened = world
        .0
        .handle(Input::Chat(KeysRequest::Open(PASSPHRASE.into())));
    let both = [known("Home", true), known("Garage", true)];
    assert_eq!(networks(&opened).unwrap(), both);
    assert_eq!(world.gives(1, "Home"), None, "nobody asked a person again");
    assert!(world.lets("Home", None));
    assert!(world.gives(2, "Home").is_some());

    // Another file is there now.
    let state = world.file(FILES[0]);
    assert_eq!(state, Some(KeysState::Locked));
    assert_eq!(world.gives(3, "Home"), None);
    assert_eq!(world.networks(), []);
    world.file(WITH_WIFI);
    world.open(PASSPHRASE);
    assert!(
        world.gives(4, "Home").is_some(),
        "a person let them already"
    );
}

#[test]
fn what_is_typed_counts_without_a_file_too() {
    let locked = || {
        let mut world = World::new();
        world.file(WITH_WIFI);
        world
    };
    let unusable = || {
        let mut world = World::new();
        world.0.handle(Input::File(KeyFileEvent::TooLarge));
        world
    };
    for mut world in [World::new(), World::without_file(), locked(), unusable()] {
        assert!(!world.lets("Home", None));
        assert!(world.lets("Home", Some(TYPED)));
        assert_eq!(world.networks(), [known("Home", true)]);
        assert_eq!(world.gives(1, "Home"), Some(login("Home", TYPED)));
        assert!(world.lets("Home", None), "the next device needs no typing");
        assert!(world.lets("Home", Some("typed once more")));
        assert_eq!(
            world.gives(2, "Home"),
            Some(login("Home", "typed once more"))
        );
        assert_eq!(world.networks().len(), 1);
    }
}

#[test]
fn what_waits_from_setup_counts_too() {
    let mut world = World::without_file();
    let told = world.keep("Home", "from Setup");
    assert_eq!(networks(&told).unwrap(), [known("Home", false)]);
    assert_eq!(world.gives(1, "Home"), None);
    assert!(world.lets("Home", None));
    assert_eq!(world.gives(2, "Home"), Some(login("Home", "from Setup")));
    assert_eq!(world.works(2), [], "nobody typed it for devices");
}

#[test]
fn what_is_for_devices_goes_before_what_is_for_the_pc() {
    let mut world = World::with_wifi();
    world.lets("Home", None);
    let from_file = login("Home", "password for devices");
    assert_eq!(world.gives(1, "Home"), Some(from_file.clone()));
    world.keep("Home", "a new one of the PC");
    assert_eq!(world.gives(2, "Home"), Some(from_file));
    world.lets("Home", Some(TYPED));
    assert_eq!(world.gives(3, "Home"), Some(login("Home", TYPED)));
}

#[test]
fn no_device_gets_what_it_cannot_use() {
    let mut world = World::without_file();
    for password in ["1234567", &"x".repeat(64)] {
        world.keep("Home", password);
        assert_eq!(world.networks(), []);
        assert!(!world.lets("Home", None));
        assert_eq!(world.gives(1, "Home"), None);
    }
    let long = "x".repeat(33);
    for (name, password) in [
        ("Home", "1234567"),
        ("Home", &"x".repeat(64)),
        ("Home", ""),
        ("", TYPED),
        ("a\nb", TYPED),
        (&long, TYPED),
    ] {
        assert!(!world.lets(name, Some(password)), "{name:?}");
        assert_eq!(world.gives(2, name), None);
    }
    assert!(world.lets("Home", Some(TYPED)));
    assert!(!world.lets("Home", Some("short")));
    let before = Some(login("Home", TYPED));
    assert_eq!(world.gives(3, "Home"), before, "a refusal changes nothing");
}

#[test]
fn the_login_for_one_restart_is_not_for_devices() {
    let mut world = World::new();
    let login = login("Home", "for one restart");
    world
        .0
        .handle(Input::File(KeyFileEvent::AfterRestart(login)));
    assert_eq!(world.networks(), []);
    assert!(!world.lets("Home", None));
    assert_eq!(world.gives(1, "Home"), None);
}

#[test]
fn what_worked_is_saved_for_devices_only() {
    let mut world = World::with_wifi();
    let before = for_wifi(&world.0.handle(Input::WifiConnected));
    assert_eq!(before, ["clear", "Home: password of the PC"]);
    world.lets("Home", Some(TYPED));
    world.gives(1, "Home");
    let works = world.works(1);
    let new = file(&works).expect("it is saved");
    let saved = world.saved();
    assert_eq!(for_wifi(&works), [""; 0]);
    assert_eq!(for_wifi(&saved), [""; 0], "it is not its business");
    assert_eq!(world.works(1), [], "once is enough");
    assert_eq!(for_wifi(&world.0.handle(Input::WifiConnected)), before);
    assert_eq!(of_the_pc(&new), before);

    let mut next = World::new();
    next.file(&new);
    next.open(PASSPHRASE);
    let both = [known("Home", true), known("Garage", true)];
    assert_eq!(next.networks(), both);
    next.lets("Home", None);
    assert_eq!(next.gives(1, "Home"), Some(login("Home", TYPED)));
}

/// It could be the only way into a PC that somebody operates from afar.
#[test]
fn no_word_of_a_device_changes_the_wifi_of_the_pc() {
    let mut world = World::opened();
    world.keep("Home", "password of the PC");
    world.saved();
    let before = for_wifi(&world.0.handle(Input::WifiConnected));
    assert_eq!(before, ["clear", "Home: password of the PC"]);
    world.lets("Home", Some(TYPED));
    world.gives(1, "Home");
    for number in [0, 2, u32::MAX] {
        assert_eq!(world.works(number), [], "nothing was given with it");
    }
    let new = file(&world.works(1)).unwrap();
    assert_eq!(of_the_pc(&new), before);

    // A password of the PC that still waits is another one, too.
    let mut world = World::without_file();
    world.keep("Home", "password of the PC");
    world.lets("Home", Some(TYPED));
    world.gives(1, "Home");
    world.works(1);
    let create = KeysRequest::Create(PASSPHRASE.into());
    let new = file(&world.0.handle(Input::Chat(create))).unwrap();
    assert_eq!(for_wifi(&world.saved()), before);
    assert_eq!(of_the_pc(&new), before);
    assert_eq!(world.networks(), [known("Home", true)]);
}

#[test]
fn exactly_what_a_device_tried_is_saved() {
    let mut world = World::opened();
    world.lets("Shed", Some("the first one"));
    world.gives(1, "Shed");
    world.lets("Shed", Some("the second one"));
    let new = file(&world.works(1)).unwrap();
    let mut next = World::new();
    next.file(&new);
    next.open(PASSPHRASE);
    next.lets("Shed", None);
    assert_eq!(next.gives(1, "Shed"), Some(login("Shed", "the first one")));

    // The numbers of another channel count anew.
    let mut world = World::opened();
    world.lets("Shed", Some(TYPED));
    world.gives(1, "Shed");
    world.0.handle(Input::DevicesConnected);
    assert_eq!(world.works(1), []);
    // The same number for something else.
    world.lets("Barn", Some(TYPED));
    world.gives(2, "Shed");
    assert_eq!(world.gives(2, "Unknown"), None);
    assert_eq!(world.works(2), []);
}

/// Otherwise it would hide the right one until the PC is off.
#[test]
fn a_typed_password_that_is_wrong_is_forgotten() {
    let mut world = World::with_wifi();
    world.lets("Home", Some("typed wrong"));
    world.lets("Shed", Some("typed wrong"));
    assert!(world.gives(1, "Home").is_some() && world.gives(2, "Shed").is_some());
    assert_eq!(world.fails(3), [], "nothing was given with it");
    let mut names = networks(&world.fails(1)).unwrap();
    names.sort_by(|a, b| a.name.cmp(&b.name));
    let all = [
        known("Garage", true),
        known("Home", true),
        known("Shed", true),
    ];
    assert_eq!(names, all, "the file has this network, too");
    let from_file = login("Home", "password for devices");
    assert_eq!(world.gives(4, "Home"), Some(from_file.clone()));
    let left = [known("Home", true), known("Garage", true)];
    assert_eq!(networks(&world.fails(2)).unwrap(), left);
    assert_eq!(world.gives(5, "Shed"), None);

    // No word of a device changes the file.
    assert_eq!(world.fails(4), []);
    assert_eq!(world.gives(6, "Home"), Some(from_file));

    // The person has typed it right by now.
    world.lets("Shed", Some("typed wrong"));
    world.gives(7, "Shed");
    world.lets("Shed", Some(TYPED));
    assert_eq!(world.fails(7), []);
    assert_eq!(world.gives(8, "Shed"), Some(login("Shed", TYPED)));

    // It worked before, so the next device is only too far away.
    let mut world = World::without_file();
    world.lets("Home", Some(TYPED));
    world.gives(1, "Home");
    world.works(1);
    world.gives(2, "Home");
    assert_eq!(world.fails(2), []);
    assert_eq!(world.gives(3, "Home"), Some(login("Home", TYPED)));
}

#[test]
fn what_the_file_has_already_is_not_saved_again() {
    let mut world = World::with_wifi();
    for (number, name, password) in [
        (1, "Garage", "password of the garage"),
        (2, "Home", "password for devices"),
    ] {
        world.lets(name, Some(password));
        world.gives(number, name);
        assert_eq!(file(&world.works(number)), None, "{name}");
    }

    // The PC has it, and devices use that one.
    let mut world = World::opened();
    world.keep("Home", "password of the PC");
    world.saved();
    world.lets("Home", Some("password of the PC"));
    world.gives(1, "Home");
    assert_eq!(file(&world.works(1)), None);

    // Both wait for the same file.
    let mut world = World::without_file();
    world.lets("Home", Some("password of the PC"));
    world.gives(1, "Home");
    world.works(1);
    world.keep("Home", "password of the PC");
    let create = KeysRequest::Create(PASSPHRASE.into());
    world.0.handle(Input::Chat(create));
    world.saved();
    assert!(world.0.for_devices.is_empty());
    assert_eq!(world.0.networks.len(), 1);
    assert!(world.0.saving.waiting.is_empty());
}

#[test]
fn what_worked_waits_for_the_passphrase() {
    let mut world = World::new();
    world.file(WITH_WIFI);
    world.lets("Shed", Some(TYPED));
    world.gives(1, "Shed");
    assert_eq!(file(&world.works(1)), None);
    let open = KeysRequest::Open(PASSPHRASE.into());
    let new = file(&world.0.handle(Input::Chat(open))).unwrap();
    let mut next = World::new();
    next.file(&new);
    next.open(PASSPHRASE);
    let mut names: Vec<_> = next.networks().into_iter().map(|it| it.name).collect();
    names.sort();
    assert_eq!(names, ["Garage", "Home", "Shed"]);
}

#[test]
fn the_chat_hears_of_networks_only_when_they_change() {
    let mut world = World::with_wifi();
    let look = world.0.handle(Input::Chat(KeysRequest::Look));
    assert_eq!(networks(&look), None);
    let request = |name: &str, password: Option<&str>| {
        Input::Chat(KeysRequest::LetDevices {
            id: 1,
            name: name.into(),
            password: password.map(Into::into),
        })
    };
    assert_eq!(networks(&world.0.handle(request("Home", None))), None);
    let typed = world.0.handle(request("Shed", Some(TYPED)));
    assert_eq!(networks(&typed).unwrap().len(), 3);
    let again = world.0.handle(request("Shed", Some("another password")));
    assert_eq!(networks(&again), None, "its name is there already");
    let missing = world.0.handle(Input::File(KeyFileEvent::Missing));
    assert_eq!(networks(&missing).unwrap(), [known("Shed", true)]);
    assert_eq!(world.networks(), [known("Shed", true)]);
}

#[test]
fn there_is_an_end_to_everything() {
    let mut world = World::without_file();
    for index in 0..MAX_NETWORKS + 6 {
        assert!(world.lets(&format!("typed {index}"), Some(TYPED)));
        world.keep(&format!("of the PC {index}"), TYPED);
    }
    assert_eq!(world.networks().len(), MAX_NETWORKS);
    assert_eq!(world.0.handing.let_to_devices.len(), MAX_NETWORKS);
    assert_eq!(world.gives(1, "typed 0"), None, "the oldest one is gone");
    for number in 0..100 {
        assert!(world.gives(number, "typed 60").is_some());
    }
    assert_eq!(world.0.handing.given.len(), MOST_GIVEN);
}

#[test]
fn nothing_says_a_password_or_a_name() {
    let mut world = World::with_wifi();
    let mut printed = String::new();
    let mut note = |outputs: &[Output]| {
        for output in outputs {
            if matches!(output, Output::Chat(_) | Output::Devices(_)) {
                printed += &format!("{output:?}\n");
            }
        }
    };
    note(&world.0.handle(Input::ChatConnected));
    for request in [
        KeysRequest::LetDevices {
            id: 1,
            name: "Garage".into(),
            password: None,
        },
        KeysRequest::LetDevices {
            id: 2,
            name: "Harbour".into(),
            password: Some(TYPED.into()),
        },
    ] {
        printed_is_silent(&format!("{request:?}"));
        note(&world.0.handle(Input::Chat(request)));
    }
    for (number, name) in [(1, "Garage"), (2, "Harbour"), (3, "Home")] {
        let name = name.into();
        let give = DeviceWifiRequest::Give { number, name };
        note(&world.0.handle(Input::Devices(give)));
        note(&world.works(number));
    }
    note(&world.saved());
    assert!(printed.contains("Given") && printed.contains("Saving"));
    printed_is_silent(&printed);
}

fn printed_is_silent(printed: &str) {
    for word in ["Garage", "Harbour", "Home", TYPED, "password of", "garage"] {
        assert!(!printed.contains(word), "{word}: {printed}");
    }
}
