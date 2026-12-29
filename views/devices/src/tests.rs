use std::time::Duration;

use evolos_actions::Layout;
use evolos_device::{
    Function, Kind, NetworkProblem, Part, Problem, PublicKey, Refusal, Right, Rights, Start,
};
use evolos_elements::font::Fonts;
use evolos_protocol::{
    Bus, DeviceDetails, DeviceIds, DeviceInfo, DeviceKind, DeviceProblem, DeviceSetup,
    DevicesEvent, DevicesRequest, FIRST_RIGHTS, FunctionInfo, Harm, Key, Offers, PairingProblem,
    PairingStep, PartInfo, Plugged, PluggedState, Said, TriedDevice, UsbDevice, keys, read_tags,
    tags_text,
};

use crate::{
    Action, Choose, Devices, DriverState, Field, KeptDriver, Show, Sort, explain, state::Question,
};

const READER: DeviceIds = DeviceIds::usb(8, 1);
const KEY: PublicKey = PublicKey([1; 32]);
const OTHER: PublicKey = PublicKey([2; 32]);
pub(crate) const SIZE: (i32, i32) = (1366, 768);

fn function(name: &str, harm: Harm) -> FunctionInfo {
    FunctionInfo {
        function: Function {
            name: name.try_into().unwrap(),
            pin: 8,
            kind: Kind::Output {
                active_low: false,
                safe: false,
            },
        },
        said: Said {
            about: String::new(),
            harm,
        },
        on: Some(false),
    }
}

fn add(view: &mut Devices, key: PublicKey, rights: Rights, functions: &[FunctionInfo]) {
    view.event(DevicesEvent::Device(DeviceInfo {
        key,
        kind: DeviceKind::Embedded,
        offers: Offers { functions: true },
        tags: Vec::new(),
        name: format!("Device {}", key.0[0]),
        rights,
        is_connected: true,
        is_refused: false,
        address: None,
        last_contact: Some(Duration::ZERO),
        chip: "Fake".into(),
        firmware: "1".into(),
        functions: functions.len() as u8,
        standing: evolos_protocol::Standing::Unknown,
        updates: evolos_protocol::Updates::Manual,
        update: evolos_protocol::Update::Nothing,
    }));
    for (index, function) in functions.iter().enumerate() {
        view.event(DevicesEvent::Function {
            device: key,
            index: index as u8,
            function: function.clone(),
        });
    }
}

fn three() -> [FunctionInfo; 3] {
    [
        function("light", Harm::Harmless),
        function("heater", Harm::Possible),
        function("new", Harm::Unknown),
    ]
}

fn view(rights: Rights) -> Devices {
    let mut view = Devices::default();
    add(&mut view, KEY, rights, &three());
    view.act(Action::Open(KEY));
    view
}

pub(crate) fn actions(view: &mut Devices, size: (i32, i32)) -> Vec<Action> {
    view.view(&mut Fonts::new(), size);
    view.stops.iter().map(|stop| stop.action).collect()
}

#[test]
fn only_what_can_do_harm_asks_after_a_click() {
    let mut view = view(Rights::ALL);
    for place in [0, 2] {
        view.act(Action::Switch(place, true));
        assert_eq!((view.question, view.take_effects().len()), (None, 1));
    }
    view.act(Action::Switch(1, true));
    assert_eq!(view.question, Some(Question::Switch(1, true)));
    assert_eq!(view.focus, Some(Action::Cancel), "Enter alone does nothing");
    view.act(Action::Cancel);
    assert_eq!(view.take_effects(), []);
    view.act(Action::Switch(1, true));
    view.act(Action::Agree);
    let effects = view.take_effects();
    let is_heater = matches!(
        &effects[..],
        [DevicesRequest::Switch { function, on: true, agreed: true, .. }] if function == "heater"
    );
    assert!(is_heater, "{effects:?}");
}

#[test]
fn without_the_right_nothing_can_be_switched() {
    let has_switch = |rights| {
        let mut view = view(rights);
        let actions = actions(&mut view, SIZE);
        actions.iter().any(|one| matches!(one, Action::Switch(..)))
    };
    assert!(!has_switch(FIRST_RIGHTS));
    assert!(has_switch(Rights::ALL));
}

#[test]
fn whoever_used_a_switch_stays_there() {
    let mut view = view(FIRST_RIGHTS);
    view.focus = Some(Action::Allow(Right::Control, true));
    add(&mut view, KEY, Rights::ALL, &three());
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.focus, Some(Action::Allow(Right::Control, false)));
}

#[test]
fn a_right_changes_alone() {
    let mut view = view(FIRST_RIGHTS);
    view.act(Action::Allow(Right::Control, true));
    let rights = Rights {
        control: true,
        ..FIRST_RIGHTS
    };
    let device = KEY;
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::Allow { device, rights }]
    );
}

#[test]
fn other_functions_have_to_be_accepted_as_they_are_shown() {
    let mut view = view(Rights::ALL);
    let functions = vec![function("pump", Harm::Unknown).function];
    view.event(DevicesEvent::Changed {
        device: KEY,
        functions: functions.clone(),
    });
    let shown = actions(&mut view, SIZE);
    assert!(shown.contains(&Action::Accept));
    assert!(!shown.iter().any(|one| matches!(one, Action::Switch(..))));
    view.act(Action::Accept);
    let device = KEY;
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::Accept { device, functions }]
    );
    add(&mut view, KEY, Rights::ALL, &three());
    assert!(!actions(&mut view, SIZE).contains(&Action::Accept));
}

fn write(view: &mut Devices, field: Field, text: &str) {
    view.act(Action::Write(field));
    for letter in text.chars() {
        view.write(&mut Fonts::new(), letter);
    }
}

const FIRST: Rights = Rights {
    develop: false,
    ..Rights::ALL
};

#[test]
fn what_a_person_says_is_kept() {
    let mut view = view(FIRST);
    view.act(Action::Details(2));
    write(&mut view, Field::About, "lamp");
    view.act(Action::Choose(Choose::Harm(Harm::Harmless)));
    assert_eq!(view.take_effects(), []);
    let enter = Key {
        usage: keys::ENTER,
        ..Key::default()
    };
    let save = view.key(&mut Fonts::new(), enter, Layout::Us);
    assert_eq!(save, Some(Action::Save));
    view.act(Action::Save);
    let said = Said {
        about: "lamp".into(),
        harm: Harm::Harmless,
    };
    let say = DevicesRequest::Say {
        device: KEY,
        function: "new".into(),
        said,
    };
    assert_eq!(view.take_effects(), [say]);
    assert_eq!(view.question, None);
}

#[test]
fn only_with_the_right_the_setup_can_be_changed() {
    let setup = [Action::AddFunction, Action::AskNetwork];
    let mut without = view(FIRST);
    let shown = actions(&mut without, SIZE);
    assert!(!setup.iter().any(|one| shown.contains(one)));
    for action in setup {
        without.act(action);
        assert_eq!(without.question, None);
    }
    without.act(Action::Details(0));
    assert!(!actions(&mut without, SIZE).contains(&Action::Write(Field::Pin)));
    without.act(Action::RemoveFunction);
    assert_eq!(without.take_effects(), []);

    let mut with = view(Rights::ALL);
    let shown = actions(&mut with, SIZE);
    assert!(setup.iter().all(|one| shown.contains(one)));
}

#[test]
fn a_new_connection_is_described_and_then_named() {
    let mut view = view(Rights::ALL);
    view.act(Action::AddFunction);
    write(&mut view, Field::Name, "Heater");
    write(&mut view, Field::About, "button");
    view.act(Action::Choose(Choose::Sort(Sort::Input)));
    view.act(Action::Save);
    assert!(view.draft.problem.contains("pin"));
    write(&mut view, Field::Pin, "9");
    view.act(Action::Save);
    assert!(view.draft.problem.contains("name"), "it is there already");
    assert_eq!(view.take_effects(), []);
    write(&mut view, Field::Name, " 2");
    view.act(Action::Save);
    view.act(Action::Save);
    let effects = view.take_effects();
    let [DevicesRequest::Describe { id, functions, .. }] = &effects[..] else {
        panic!("once and nothing else: {effects:?}");
    };
    assert_eq!(functions.len(), 4);
    assert_eq!(
        (functions[3].name.as_str(), functions[3].pin),
        ("Heater 2", 9)
    );
    assert!(matches!(functions[3].kind, Kind::Input { .. }));
    let id = *id;
    let problem = Refusal::Description {
        index: 3,
        problem: Problem::NoSuchPin,
    };
    let problem = DeviceProblem::Refused(problem);
    view.event(DevicesEvent::Failed { id, problem });
    assert_eq!(
        view.question,
        Some(Question::Function(None)),
        "to correct it"
    );
    assert!(view.draft.problem.contains("no such pin"));
    view.act(Action::Save);
    let effects = view.take_effects();
    let [DevicesRequest::Describe { id, .. }] = &effects[..] else {
        panic!("{effects:?}");
    };
    view.event(DevicesEvent::Described {
        id: *id,
        cautions: Vec::new(),
    });
    assert_eq!(view.question, None);
    let effects = view.take_effects();
    assert!(
        matches!(&effects[..], [DevicesRequest::Say { function, said, .. }]
            if function == "Heater 2" && said.about == "button"),
        "{effects:?}"
    );
}

#[test]
fn a_connection_can_be_removed() {
    let mut view = view(Rights::ALL);
    view.act(Action::Details(1));
    view.act(Action::RemoveFunction);
    let effects = view.take_effects();
    let [DevicesRequest::Describe { functions, .. }] = &effects[..] else {
        panic!("{effects:?}");
    };
    let names: Vec<&str> = functions.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["light", "new"]);
}

#[test]
fn a_new_name_reaches_the_device_only_with_the_right() {
    for (rights, count) in [(FIRST, 1), (Rights::ALL, 2)] {
        let mut view = view(rights);
        add(&mut view, OTHER, Rights::ALL, &[]);
        view.act(Action::AskName);
        view.draft.name.set("device 2");
        view.act(Action::Save);
        assert_eq!(view.take_effects(), [], "the other one has it");
        view.draft.name.set("Workshop");
        view.act(Action::Save);
        let effects = view.take_effects();
        let name = String::from("Workshop");
        let device = KEY;
        assert_eq!(effects[0], DevicesRequest::Rename { device, name });
        assert_eq!(effects.len(), count);
    }
}

#[test]
fn a_password_goes_to_the_device_and_stays_nowhere() {
    let mut view = view(Rights::ALL);
    view.act(Action::AskNetwork);
    write(&mut view, Field::Network, "Home");
    write(&mut view, Field::Password, "short");
    view.act(Action::Save);
    assert_eq!(view.take_effects(), []);
    write(&mut view, Field::Password, "-but-longer");
    view.act(Action::Save);
    let effects = view.take_effects();
    let [DevicesRequest::Setup { id, setup, .. }] = &effects[..] else {
        panic!("{effects:?}");
    };
    let DeviceSetup::Join(access) = setup else {
        panic!("{setup:?}");
    };
    assert_eq!(access.password.0, "short-but-longer");
    assert!(!format!("{effects:?}").contains("but-longer"));
    view.event(DevicesEvent::Done { id: *id });
    assert_eq!(
        (view.question, view.draft.password.text()),
        (None, "".into())
    );

    view.act(Action::AskNetwork);
    write(&mut view, Field::Password, "something else");
    view.act(Action::Cancel);
    assert_eq!(view.draft.password.text(), "");
}

#[test]
fn only_an_open_page_is_watched() {
    let mut view = view(Rights::ALL);
    let watch = |key| [DevicesRequest::Watch(key)];
    assert_eq!(view.take_effects(), []);
    view.set_shown(true);
    assert_eq!(view.take_effects(), watch(Some(KEY)));
    assert_eq!(view.take_effects(), []);
    view.event(DevicesEvent::Folders(Vec::new()));
    assert_eq!(view.take_effects(), watch(Some(KEY)), "a new service");
    view.set_shown(false);
    assert_eq!(view.take_effects(), watch(None));
    view.set_shown(true);
    view.take_effects();
    view.act(Action::Back);
    assert_eq!(view.take_effects(), watch(None));
}

fn details(parts: u8) -> DevicesEvent {
    DevicesEvent::Details {
        device: KEY,
        details: Box::new(DeviceDetails {
            own_name: String::new(),
            id: [1, 2, 3, 4, 5, 0xAB],
            uptime_seconds: 7200,
            free_memory: 100 * 1024,
            start: Start::Power,
            network: None,
            parts,
        }),
    }
}

fn part(index: u8, name: &str) -> DevicesEvent {
    DevicesEvent::Part {
        device: KEY,
        index,
        part: PartInfo {
            part: Part {
                address: index,
                name: name.try_into().unwrap(),
                certain: true,
                works: true,
            },
            values: Vec::new(),
        },
    }
}

#[test]
fn a_picture_appears_only_when_all_of_it_is_there() {
    let mut view = view(Rights::ALL);
    let picture = |width, start, count| DevicesEvent::Picture {
        device: KEY,
        width,
        height: 64,
        start,
        dots: vec![0xF0; count],
    };
    let is_there = |view: &Devices| view.all[0].picture.is_some();
    view.event(picture(128, 512, 512));
    view.event(picture(128, 0, 512));
    assert!(!is_there(&view));
    let before = view.view(&mut Fonts::new(), SIZE).len();
    view.event(picture(128, 512, 512));
    assert!(is_there(&view));
    let after = view.view(&mut Fonts::new(), SIZE).len();
    assert_eq!(
        after - before,
        64 * 16 + 2,
        "each line, the glass and its name"
    );
    view.event(picture(128, 0, 512));
    assert!(is_there(&view), "the old one stays until then");
    view.event(picture(0, 0, 0));
    assert!(!is_there(&view));
}

#[test]
fn parts_change_only_when_all_have_arrived() {
    let mut view = view(Rights::ALL);
    let parts = |view: &Devices| view.all[0].parts.len();
    view.event(details(2));
    view.event(part(0, "HTS221"));
    assert_eq!(parts(&view), 0);
    view.event(part(1, "SSD1306"));
    assert_eq!(parts(&view), 2);
    search(&mut view, "ssd13");
    assert_eq!(names(&view).len(), 1, "the search finds parts");
    view.event(details(1));
    assert_eq!(parts(&view), 2, "nothing disappears for a moment");
    add(&mut view, KEY, Rights::ALL, &three());
    assert_eq!(parts(&view), 2);
    assert!(view.all[0].details.is_some());
    view.event(part(0, "HTS221"));
    assert_eq!(parts(&view), 1);
    view.event(details(0));
    assert_eq!(parts(&view), 0);
}

#[test]
fn a_failed_wish_is_explained_at_its_device() {
    let mut view = view(Rights::ALL);
    add(&mut view, OTHER, Rights::ALL, &three());
    view.act(Action::Switch(0, true));
    let Some(DevicesRequest::Switch { id, .. }) = view.take_effects().pop() else {
        panic!("no wish");
    };
    view.act(Action::Open(OTHER));
    let problem = DeviceProblem::Unreachable;
    let of_chat = DevicesEvent::Failed {
        id: 5,
        problem: problem.clone(),
    };
    assert!(!view.event(of_chat), "it belongs to somebody else");
    assert!(view.event(DevicesEvent::Failed {
        id,
        problem: problem.clone()
    }));
    assert_eq!(view.all[0].problem, Some(explain(&problem)));
    assert_eq!(view.all[1].problem, None);
}

fn plugged(state: PluggedState) -> DevicesEvent {
    DevicesEvent::Plugged(Plugged {
        port: 3,
        name: "USB\u{202e} port\n".into(),
        state,
    })
}

fn embedded(name: &str) -> PluggedState {
    PluggedState::Embedded {
        name: name.into(),
        chip: "ESP32-C3".into(),
        firmware: "0.4.0".into(),
        id: [1; 6],
    }
}

#[test]
fn a_device_without_a_driver_leads_to_the_workshop() {
    let device = |product, port| UsbDevice {
        place: vec![1, port],
        product,
        ..UsbDevice::default()
    };
    let mut view = Devices::default();
    for old in [None, Some(device(1, 1)), None] {
        view.unused(old);
    }
    view.all_arrived();
    assert!(!view.has_any());
    for new in [device(1, 1), device(2, 2), device(2, 3)] {
        view.unused(Some(new));
    }
    assert!(!view.has_any(), "not all are there");
    view.all_arrived();
    assert!(view.has_any());
    for size in [SIZE, (320, 200)] {
        let builds = [0, 1, 2].map(Action::Build);
        assert!(actions(&mut view, size).starts_with(&builds));
    }
    assert_eq!(view.without_driver(1), Some(&device(2, 2)));
    assert_eq!(view.without_driver(3), None);
    assert_eq!(view.place_of(&device(2, 3)), Some(&[1, 3][..]));
    assert_eq!(view.place_of(&device(2, 9)), Some(&[1, 2][..]));
    assert_eq!(view.place_of(&device(3, 1)), None);
    view.in_workshop(Some(device(1, 7)));
    view.act(Action::Build(0));
    assert_eq!(view.take_effects(), []);
}

#[test]
fn a_camera_can_be_opened_without_the_workshop() {
    let device = |product, class| UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product,
        classes: vec![class],
        ..UsbDevice::default()
    };
    let mut view = Devices::default();
    view.unused(Some(device(1, 0x0E_0200)));
    view.unused(Some(device(2, 0xFF_0000)));
    view.all_arrived();
    assert_eq!(view.cameras().count(), 1);
    let first = [Action::OpenCamera(0), Action::Build(1)];
    for size in [SIZE, (320, 200)] {
        assert!(actions(&mut view, size).starts_with(&first));
    }
    view.act(Action::OpenCamera(0));
    assert_eq!(view.take_effects(), []);
    // Then the person has a program for it that they want to use.
    view.show_drivers(vec![], vec![Some(DriverState::Running), None]);
    assert_eq!(view.cameras().count(), 0);
    let first = [Action::Build(0), Action::Build(1)];
    assert!(actions(&mut view, SIZE).starts_with(&first));
}

#[test]
fn a_camera_with_an_own_driver_can_be_opened_while_it_runs() {
    let mut view = Devices::default();
    view.unused(Some(UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product: 1,
        classes: vec![0xFF_0000],
        ..UsbDevice::default()
    }));
    view.all_arrived();
    for (state, is_camera, can_open) in [
        (DriverState::Running, true, true),
        (DriverState::Running, false, false),
        (DriverState::Failed, true, false),
        (DriverState::OnTrial, true, false),
    ] {
        let kept = KeptDriver {
            is_camera,
            device: TriedDevice {
                vendor: 8,
                product: 1,
                ..TriedDevice::default()
            },
            origin: None,
            note: None,
            share: None,
        };
        view.show_drivers(vec![kept], vec![Some(state)]);
        let actions = actions(&mut view, SIZE);
        assert_eq!(actions.contains(&Action::OpenCamera(0)), can_open);
        assert!(actions.contains(&Action::Build(0)), "a better one");
        assert_eq!(view.cameras().count(), usize::from(can_open));
    }
}

#[test]
fn a_pci_device_gets_an_own_driver_but_none_from_the_list() {
    let card = UsbDevice {
        place: vec![0, 1, 8],
        vendor: 8,
        product: 1,
        pci: Some(evolos_protocol::PciRange { bar: 1, bytes: 256 }),
        ..UsbDevice::default()
    };
    let mut view = Devices::default();
    view.show_listed(crate::Search::Ready, Vec::new());
    view.unused(Some(card.clone()));
    view.all_arrived();
    for size in [SIZE, (320, 200)] {
        let all = actions(&mut view, size);
        assert!(all.starts_with(&[Action::Build(0)]), "{all:?}");
        assert!(!all.contains(&Action::LookForDriver(0)));
    }

    let reader = UsbDevice {
        product: 2,
        ..UsbDevice::default()
    };
    for device in [None, Some(card.clone()), Some(reader)] {
        view.unused(device);
    }
    view.all_arrived();
    let order = [1, 0].map(Action::Build);
    let all = actions(&mut view, SIZE);
    let builds: Vec<_> = all
        .iter()
        .filter(|it| matches!(it, Action::Build(_)))
        .collect();
    assert_eq!(builds, order.each_ref(), "USB first");
    for device in [None, Some(card.clone())] {
        view.unused(device);
    }
    view.all_arrived();

    let driver = |bus| KeptDriver {
        is_camera: false,
        device: TriedDevice {
            bus,
            vendor: 8,
            product: 1,
            ..TriedDevice::default()
        },
        origin: None,
        note: None,
        share: None,
    };
    let remove = Action::RemoveDriver(card.ids());
    view.show_drivers(vec![driver(Bus::Usb)], vec![None]);
    assert!(!actions(&mut view, SIZE).contains(&remove));
    view.show_drivers(vec![driver(Bus::Pci)], vec![Some(DriverState::Running)]);
    assert!(actions(&mut view, SIZE).starts_with(&[Action::Build(0), remove]));
    let (title, _) = view.remove_driver_text(card.ids());
    assert_eq!(title, "Remove the driver for PCI device 0008:0001?");
}

#[test]
fn a_driver_that_a_person_keeps_is_shown_with_its_device() {
    let kept = |product, share| KeptDriver {
        is_camera: false,
        device: TriedDevice {
            bus: Bus::Usb,
            vendor: 8,
            product,
            name: "Reader".into(),
            works: true,
        },
        origin: None,
        note: None,
        share,
    };
    let device = |product| UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product,
        ..UsbDevice::default()
    };
    let mut view = Devices::default();
    view.show_drivers(vec![kept(1, None)], vec![]);
    assert!(view.has_any());
    let remove = Action::RemoveDriver(READER);
    for size in [SIZE, (320, 200)] {
        assert!(actions(&mut view, size).starts_with(&[remove]));
    }
    view.unused(Some(device(1)));
    view.unused(Some(device(2)));
    view.all_arrived();
    let builds = [Action::Build(0), Action::Build(1)];
    for (state, first) in [
        (DriverState::Running, vec![builds[0], remove, builds[1]]),
        (DriverState::Waiting, vec![builds[0], remove, builds[1]]),
        (
            DriverState::Failed,
            vec![Action::StartAgain(0), builds[0], remove, builds[1]],
        ),
    ] {
        view.show_drivers(vec![kept(1, None)], vec![Some(state), None]);
        for size in [SIZE, (320, 200)] {
            assert!(actions(&mut view, size).starts_with(&first), "{state:?}");
        }
    }

    view.act(remove);
    let (title, _) = view.remove_driver_text(READER);
    assert_eq!(title, "Remove the driver for Reader?");
    view.act(Action::Cancel);
    assert_eq!(view.take_removed(), None);
    view.act(remove);
    view.act(Action::Agree);
    assert_eq!(view.take_removed(), Some(READER));
    assert_eq!((view.take_removed(), view.question), (None, None));
    view.act(remove);
    view.show_drivers(vec![], vec![]);
    assert_eq!(view.question, None, "it is gone already");
}

#[test]
fn a_device_at_usb_is_paired_and_opened() {
    let mut view = Devices::default();
    assert!(!view.has_any());
    view.event(plugged(PluggedState::Waiting));
    assert!(view.has_any());
    assert!(actions(&mut view, SIZE).contains(&Action::Look(3)));
    view.act(Action::Look(3));
    view.act(Action::AskPair(3));
    assert_eq!(view.question, None, "nobody knows yet what it is");
    assert_eq!(view.take_effects(), [DevicesRequest::Look { port: 3 }]);

    view.event(plugged(embedded("")));
    for size in [SIZE, (800, 600), (320, 200)] {
        assert!(actions(&mut view, size).contains(&Action::AskPair(3)));
    }
    view.act(Action::AskPair(3));
    view.act(Action::Save);
    assert!(view.draft.problem.contains("name"));
    write(&mut view, Field::Name, "Balcony");
    write(&mut view, Field::Password, "a long password");
    view.act(Action::Save);
    assert!(view.draft.problem.contains("name of the Wi-Fi"));
    write(&mut view, Field::Network, "Home");
    view.act(Action::Save);
    let effects = view.take_effects();
    let [
        DevicesRequest::Pair {
            id,
            port: 3,
            name,
            access: Some(_),
        },
    ] = &effects[..]
    else {
        panic!("{effects:?}");
    };
    assert_eq!(name, "Balcony");
    let id = *id;
    let step = PairingStep::Joining;
    assert!(view.event(DevicesEvent::Pairing { id, step }));
    let problem = PairingProblem::Network(NetworkProblem::Password);
    view.event(DevicesEvent::NotPaired { id, problem });
    assert!(view.draft.problem.contains("password"));
    assert_eq!(view.draft.network.text(), "Home", "only one field is wrong");

    view.act(Action::Save);
    let effects = view.take_effects();
    let [DevicesRequest::Pair { id, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    add(&mut view, KEY, FIRST_RIGHTS, &[]);
    let device = KEY;
    view.event(DevicesEvent::Paired { id, device });
    assert_eq!((view.question, view.selected), (None, Some(KEY)));
    assert_eq!(view.draft.password.text(), "");
    assert_eq!(view.take_effects(), []);

    view.act(Action::Back);
    let seen = actions(&mut view, SIZE);
    assert!(seen.contains(&Action::Open(KEY)) && !seen.contains(&Action::AskPair(3)));
    view.event(DevicesEvent::Removed(KEY));
    assert!(actions(&mut view, SIZE).contains(&Action::AskPair(3)));
}

#[test]
fn whoever_cancels_ends_the_pairing() {
    let mut view = Devices::default();
    view.event(plugged(embedded("Balcony")));
    view.act(Action::AskPair(3));
    view.act(Action::Cancel);
    assert_eq!(view.take_effects(), []);
    view.act(Action::AskPair(3));
    view.act(Action::Save);
    let effects = view.take_effects();
    assert!(matches!(
        effects[..],
        [DevicesRequest::Pair { access: None, .. }]
    ));
    view.act(Action::Cancel);
    assert_eq!(view.take_effects(), [DevicesRequest::StopPairing]);

    view.act(Action::AskPair(3));
    view.event(DevicesEvent::Unplugged(3));
    assert_eq!((view.question, view.has_any()), (None, false));
}

#[test]
fn a_removed_device_leaves_nothing_open() {
    let mut view = view(Rights::ALL);
    add(&mut view, OTHER, Rights::ALL, &three());
    view.act(Action::Remove);
    view.act(Action::Agree);
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::Remove { device: KEY }]
    );
    view.event(DevicesEvent::Removed(KEY));
    assert_eq!(view.selected, None, "back in the list");
    view.event(DevicesEvent::Removed(OTHER));
    assert_eq!(actions(&mut view, SIZE), [Action::AskUnit, Action::Close]);
    for action in [Action::Switch(0, true), Action::Agree, Action::Save] {
        view.act(action);
    }
    assert_eq!(view.take_effects(), []);
}

#[test]
fn everything_can_be_reached_on_every_screen() {
    for size in [(1920, 1080), SIZE, (800, 600), (320, 200), (1, 1)] {
        let mut view = view(Rights::ALL);
        add(&mut view, OTHER, FIRST_RIGHTS, &[]);
        view.act(Action::Back);
        let shown = actions(&mut view, size);
        for action in [
            Action::Close,
            Action::Write(Field::Search),
            Action::Show(Show::NotReached),
            Action::Kind(Some(DeviceKind::Computer)),
            Action::AskFolders,
            Action::AskMore,
            Action::Open(KEY),
            Action::Open(OTHER),
        ] {
            assert!(shown.contains(&action), "{action:?} at {size:?}");
        }
        view.act(Action::Open(KEY));
        let page = [
            Action::Close,
            Action::Back,
            Action::Switch(0, true),
            Action::Details(0),
            Action::AddFunction,
            Action::EditTags,
            Action::Allow(Right::Develop, false),
            Action::AskName,
            Action::AskNetwork,
            Action::Remove,
        ];
        let function = [
            Action::Write(Field::Name),
            Action::Write(Field::Pin),
            Action::Write(Field::About),
            Action::Choose(Choose::Harm(Harm::Possible)),
            Action::Cancel,
            Action::Save,
            Action::RemoveFunction,
        ];
        let network = [
            Action::Write(Field::Network),
            Action::Write(Field::Password),
            Action::Cancel,
            Action::Save,
        ];
        for (open, expected) in [
            (Action::Cancel, &page[..]),
            (Action::Details(0), &function),
            (Action::AskNetwork, &network),
        ] {
            view.act(open);
            let shown = actions(&mut view, size);
            for action in expected {
                assert!(shown.contains(action), "{action:?} at {size:?}");
            }
        }
    }
}

fn many(count: u16) -> Devices {
    let mut view = Devices::default();
    for index in 0..count {
        let mut key = [0; 32];
        key[..2].copy_from_slice(&index.to_le_bytes());
        // Nobody writes the same word in the same way every time.
        let tags = match index % 4 {
            0 => "Place: Berlin, Room: Lab",
            1 => "place: berlin, Room: Office 10",
            2 => "Place: Bonn, spare",
            _ => "",
        };
        view.event(DevicesEvent::Device(DeviceInfo {
            key: PublicKey(key),
            kind: match index % 5 {
                0 => DeviceKind::Computer,
                _ => DeviceKind::Embedded,
            },
            offers: Offers::default(),
            tags: read_tags(tags).unwrap(),
            name: format!("Device {index:03}"),
            rights: FIRST_RIGHTS,
            is_connected: index % 10 != 3,
            is_refused: false,
            address: None,
            last_contact: None,
            chip: "Fake".into(),
            firmware: if index < 7 { "0.1.0" } else { "0.2.0" }.into(),
            functions: 0,
            standing: evolos_protocol::Standing::Unknown,
            updates: evolos_protocol::Updates::Manual,
            update: evolos_protocol::Update::Nothing,
        }));
    }
    view
}

fn names(view: &Devices) -> Vec<&str> {
    let found = view.found().into_iter();
    found.map(|device| device.info.name.as_str()).collect()
}

fn search(view: &mut Devices, text: &str) {
    view.search.set(text);
}

#[test]
fn filters_and_the_search_work_together() {
    let mut view = many(500);
    assert_eq!(names(&view).len(), 500);
    view.act(Action::Show(Show::NotReached));
    assert_eq!(names(&view).len(), 50);
    view.act(Action::Kind(Some(DeviceKind::Computer)));
    assert_eq!(names(&view).len(), 0);
    view.act(Action::Show(Show::All));
    assert_eq!(names(&view).len(), 100);
    assert_eq!(view.count(Show::Connected), 100);
    search(&mut view, " 0.1.0  DEVICE ");
    assert_eq!(names(&view), ["Device 000", "Device 005"]);
    search(&mut view, "evolos 495");
    assert_eq!(names(&view), ["Device 495"]);
    search(&mut view, "nobody");
    assert_eq!(names(&view).len(), 0);
}

#[test]
fn the_search_finds_what_a_person_said() {
    let mut view = view(Rights::ALL);
    add(&mut view, OTHER, Rights::ALL, &[]);
    search(&mut view, "heater");
    assert_eq!(names(&view), ["Device 1"]);
}

#[test]
fn what_needs_a_person_comes_first() {
    let mut view = many(30);
    let last = view.all[29].info.key;
    view.event(DevicesEvent::Changed {
        device: last,
        functions: Vec::new(),
    });
    assert_eq!(names(&view)[..2], ["Device 029", "Device 000"]);
    assert_eq!(view.count(Show::NeedsYou), 1);
}

#[test]
fn numbers_in_names_are_in_order() {
    let mut view = Devices::default();
    let wanted = [
        "2 b", "10 a", "Hall", "hall 1", "Hall 2 a", "Hall 2 b", "Hall 010",
    ];
    for (index, name) in wanted.iter().enumerate().rev() {
        let key = PublicKey([index as u8; 32]);
        add(&mut view, key, Rights::ALL, &[]);
        view.all.last_mut().unwrap().info.name = (*name).into();
    }
    assert_eq!(names(&view), wanted);
}

#[test]
fn the_list_keeps_its_place_and_can_be_used_by_keys() {
    let mut fonts = Fonts::new();
    let mut view = many(100);
    view.view(&mut fonts, SIZE);
    view.wheel(-3);
    let top = view.list.top;
    assert!(top > 0);
    let key = view.all[20].info.key;
    view.act(Action::Open(key));
    view.view(&mut fonts, SIZE);
    let mut press = |view: &mut Devices, usage| {
        let key = Key {
            usage,
            ..Key::default()
        };
        view.key(&mut fonts, key, Layout::Us)
    };
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Back));
    view.act(Action::Back);
    assert_eq!((view.list.top, view.focus), (top, Some(Action::Open(key))));
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
    view.focus = None;
    // "42" without choosing the field first.
    assert_eq!(press(&mut view, 0x21), None);
    assert_eq!(press(&mut view, 0x1F), None);
    let found = view.all[42].info.key;
    assert_eq!(press(&mut view, keys::ENTER), Some(Action::Open(found)));
}

fn folders(view: &Devices) -> Vec<(&str, usize)> {
    let folders = view.listed().0.into_iter();
    folders
        .map(|folder| (view.words.get(folder.value), folder.count))
        .collect()
}

/// Chooses groups for the folders, as a person does in the dialog.
fn sort_by(view: &mut Devices, groups: &[&str]) {
    for &name in groups {
        let mut all = view.groups().into_iter();
        let group = all.find(|&(group, _)| view.words.get(group) == name);
        view.act(Action::Level(group.unwrap().0));
    }
}

fn open(view: &mut Devices, name: &str) {
    let mut all = view.listed().0.into_iter();
    let folder = all.find(|folder| view.words.get(folder.value) == name);
    let value = folder.unwrap().value;
    view.act(Action::Folder(value));
}

#[test]
fn folders_come_from_tags() {
    let mut view = many(40);
    assert_eq!((folders(&view).len(), view.listed().1.len()), (0, 40));
    sort_by(&mut view, &["Place", "Room", "Type"]);
    assert_eq!(folders(&view), [("Berlin", 20), ("Bonn", 10)]);
    assert_eq!(view.listed().1.len(), 10, "those without a place");
    assert_eq!(view.short_tags(&view.all[0]), "Berlin, Lab");
    open(&mut view, "Berlin");
    assert_eq!(view.short_tags(&view.all[0]), "Lab");
    assert_eq!(folders(&view), [("Lab", 10), ("Office 10", 10)]);
    open(&mut view, "Lab");
    assert_eq!(folders(&view), [("Embedded", 8), ("EvolOS", 2)]);
    open(&mut view, "EvolOS");
    assert_eq!(names(&view), ["Device 000", "Device 020"]);
    assert_eq!(folders(&view), []);
    view.act(Action::Folder(0));
    assert_eq!(view.path.len(), 3, "there is nothing deeper");
    // Other groups give other folders at once.
    sort_by(&mut view, &["Place", "Room"]);
    assert_eq!(folders(&view), [("Embedded", 32), ("EvolOS", 8)]);
}

#[test]
fn there_are_only_three_levels() {
    let mut view = many(4);
    let mut first = view.all[0].info.clone();
    first.tags = read_tags("A: 1, B: 1, C: 1, D: 1").unwrap();
    view.event(DevicesEvent::Device(first));
    sort_by(&mut view, &["A", "B", "C", "D"]);
    let levels = view.levels.iter().map(|&one| view.words.get(one));
    assert_eq!(levels.collect::<Vec<_>>(), ["A", "B", "C"]);
}

#[test]
fn a_search_looks_into_all_folders_below() {
    let mut view = many(40);
    sort_by(&mut view, &["Place", "Room"]);
    open(&mut view, "Berlin");
    search(&mut view, "00");
    assert_eq!(folders(&view), []);
    assert_eq!(names(&view).len(), 6);
    search(&mut view, "lab 00");
    assert_eq!(names(&view), ["Device 000", "Device 004", "Device 008"]);
    search(&mut view, "");
    let mut fonts = Fonts::new();
    let escape = Key {
        usage: keys::ESCAPE,
        ..Key::default()
    };
    assert_eq!(
        view.key(&mut fonts, escape, Layout::Us),
        Some(Action::Up(0))
    );
}

#[test]
fn tags_filter_the_list() {
    let mut view = many(40);
    let tags = view.tags().into_iter();
    let tags: Vec<_> = tags
        .map(|(label, count)| (view.words.text(label), count, label))
        .collect();
    let shown: Vec<_> = tags
        .iter()
        .map(|(text, count, _)| (&text[..], *count))
        .collect();
    assert_eq!(
        shown,
        [
            ("Place: Berlin", 20),
            ("Place: Bonn", 10),
            ("Room: Lab", 10),
            ("Room: Office 10", 10),
            ("spare", 10)
        ]
    );
    let mut count = |place: usize| {
        view.act(Action::Tag(tags[place].2));
        names(&view).len()
    };
    assert_eq!(count(0), 20);
    assert_eq!(count(1), 30, "either of two places");
    assert_eq!(count(2), 10, "and in this room");
    assert_eq!(count(4), 0, "and spare");
    assert_eq!(count(2), 10, "spare without the room");
}

/// A small device page has all of these.
#[test]
fn after_a_dialog_the_keyboard_goes_on_where_it_was() {
    let mut fonts = Fonts::new();
    let press = |view: &mut Devices, fonts: &mut Fonts, usage| {
        let key = Key {
            usage,
            ..Key::default()
        };
        if let Some(action) = view.key(fonts, key, Layout::Us) {
            view.act(action);
        }
        view.view(fonts, (1366, 2400));
    };
    let on_page = [
        Action::Switch(1, true),
        Action::Details(0),
        Action::AddFunction,
        Action::EditTags,
        Action::AskName,
        Action::AskNetwork,
        Action::Remove,
    ];
    let in_list = [Action::AskFolders, Action::AskMore, Action::AskUnit];
    for open in on_page.into_iter().chain(in_list) {
        let mut view = view(Rights::ALL);
        if in_list.contains(&open) {
            view.act(Action::Back);
        }
        let shown = actions(&mut view, (1366, 2400));
        assert!(shown.contains(&open), "{open:?}");
        view.focus = Some(open);
        press(&mut view, &mut fonts, keys::ENTER);
        assert!(view.question.is_some() || view.edits_tags, "{open:?}");
        press(&mut view, &mut fonts, keys::ESCAPE);
        assert!(view.question.is_none() && !view.edits_tags, "{open:?}");
        assert_eq!(view.focus, Some(open), "the next Tab begins at the top");
    }

    // One dialog after the other: both began at the same place.
    let mut view = view(Rights::ALL);
    view.act(Action::Back);
    view.act(Action::AskUnit);
    view.act(Action::FindUnits);
    view.act(Action::Cancel);
    assert_eq!(view.focus, Some(Action::AskUnit));

    // A dialog that the program opens does not lead to what was used before.
    view.act(Action::Open(KEY));
    view.view(&mut fonts, SIZE);
    view.ask_unit();
    view.act(Action::Cancel);
    assert_eq!(view.focus, None);

    // Whoever clicks needs no place for the keyboard.
    view.act(Action::AskName);
    view.view(&mut fonts, SIZE);
    let mut hits = view.hits.iter().rev();
    let hit = hits.find(|(_, action)| *action == Action::Cancel);
    let (area, _) = *hit.unwrap();
    let place = (area.x + area.width / 2, area.y + area.height / 2);
    view.point(&mut fonts, place, true);
    let clicked = view.point(&mut fonts, place, false);
    assert_eq!(clicked, Some(Action::Cancel));
    view.act(Action::Cancel);
    assert_eq!(view.focus, None);
}

#[test]
fn tags_are_written_with_commas() {
    let mut fonts = Fonts::new();
    let mut view = view(Rights::ALL);
    view.act(Action::EditTags);
    assert_eq!(view.focus, Some(Action::Write(Field::Tags)));
    view.tags.set("Place: Berlin, <b>");
    view.act(Action::SaveTags);
    assert!(view.tags_problem.contains("<b>"));
    assert_eq!(view.take_effects(), []);
    view.tags.set("Place: Berlin, spare");
    view.act(Action::SaveTags);
    let effects = view.take_effects();
    let [DevicesRequest::Tag { device: KEY, tags }] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(tags_text(tags), "Place: Berlin, spare");
    // Escape leaves only the field.
    view.act(Action::EditTags);
    let escape = Key {
        usage: keys::ESCAPE,
        ..Key::default()
    };
    let left = view.key(&mut fonts, escape, Layout::Us);
    assert_eq!(left, Some(Action::Cancel));
    view.act(Action::Cancel);
    assert_eq!((view.edits_tags, view.selected), (false, Some(KEY)));
}

#[test]
fn all_devices_in_the_list_can_get_a_tag() {
    let mut view = many(40);
    search(&mut view, "spare");
    view.act(Action::AskMore);
    view.tags.set("Place: Köln");
    view.act(Action::Agree);
    let effects = view.take_effects();
    assert_eq!((effects.len(), view.question), (10, None));
    let is_right = |effect: &DevicesRequest| matches!(effect, DevicesRequest::Tag { tags, .. } if tags_text(tags) == "Place: Köln, spare");
    assert!(effects.iter().all(is_right), "{effects:?}");
    // One device without room stops it for all.
    view.act(Action::AskMore);
    view.tags.set("a, b, c, d, e, f, g");
    view.act(Action::Agree);
    assert_eq!(view.take_effects(), []);
    assert_eq!(view.question, Some(Question::MoreTags));
}

#[test]
fn the_dialogs_can_be_used_on_every_screen() {
    for size in [(1920, 1080), SIZE, (320, 200)] {
        let mut view = many(40);
        let last = view.tags()[4].0;
        let group = view.groups()[0].0;
        for (ask, wanted) in [
            (Action::AskFolders, Action::Level(group)),
            (Action::AskTags, Action::Tag(last)),
            (Action::AskMore, Action::Agree),
        ] {
            view.act(ask);
            let shown = actions(&mut view, size);
            assert!(shown.contains(&wanted), "{wanted:?} at {size:?}");
            assert!(shown.contains(&Action::Cancel));
            assert!(!shown.contains(&Action::Close), "only the dialog");
            view.act(Action::Cancel);
        }
    }
}

#[test]
fn a_kept_driver_can_be_shared_from_its_device() {
    let kept = |note: Option<&str>, share| KeptDriver {
        is_camera: false,
        device: TriedDevice {
            vendor: 8,
            product: 1,
            name: "Reader".into(),
            ..TriedDevice::default()
        },
        origin: None,
        note: note.map(Into::into),
        share,
    };
    let share = Action::ShareDriver(READER);
    let remove = Action::RemoveDriver(READER);
    let mut view = Devices::default();
    view.show_drivers(vec![kept(None, Some("Share"))], vec![]);
    for size in [SIZE, (320, 200)] {
        assert!(actions(&mut view, size).starts_with(&[share, remove]));
    }
    view.act(share);
    assert_eq!(
        (view.take_shared(), view.take_shared()),
        (Some(READER), None)
    );
    assert_eq!(view.question, None, "the program asks");
    view.unused(Some(UsbDevice {
        place: vec![1, 1],
        vendor: 8,
        product: 1,
        ..UsbDevice::default()
    }));
    view.all_arrived();
    view.show_drivers(
        vec![kept(None, Some("Share"))],
        vec![Some(DriverState::Running)],
    );
    let first = [Action::Build(0), share, remove];
    assert!(actions(&mut view, SIZE).starts_with(&first));
    view.show_drivers(
        vec![kept(Some("Shared as number 7"), None)],
        vec![Some(DriverState::Running)],
    );
    assert!(actions(&mut view, SIZE).starts_with(&[Action::Build(0), remove]));
}

/// Only the active manager uses and changes devices.
#[test]
fn a_passive_manager_only_shows() {
    use evolos_protocol::{Contact, ManagerInfo, UnitInfo};

    let mut view = view(Rights::ALL);
    let manager = |number: u8| ManagerInfo {
        key: PublicKey([number; 32]),
        name: String::new(),
        is_active: number == 1,
        is_me: number == 2,
        contact: Contact::None,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: number == 1,
        can_run_automation: false,
    };
    view.event(DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: [manager(1), manager(2)].into(),
    })));
    for size in [(1366, 2000), (640, 2000)] {
        let page = actions(&mut view, size);
        for action in &page {
            let is_harmless = matches!(action, Action::Back | Action::Close);
            assert!(is_harmless, "{action:?}");
        }
    }
    view.act(Action::Back);
    let list = actions(&mut view, (1366, 768));
    assert!(list.iter().any(|action| matches!(action, Action::Open(_))));
    assert!(!list.contains(&Action::AskFolders) && !list.contains(&Action::AskMore));
}
