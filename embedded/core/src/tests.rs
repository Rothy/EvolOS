use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use evolos_device::{Change, Link, MAX_OWNERS, NetworkStatus, Password, VERSION};

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pin {
    Output(bool),
    Input(Pull),
}

/// What stays when the power is gone, and what a test looks at from outside.
struct World {
    slots: [Vec<u8>; SLOTS],
    pins: BTreeMap<u8, Pin>,
    /// A cable that holds a pin at a level, whatever the chip does.
    forced: BTreeMap<u8, bool>,
    /// Bytes until the power is cut while saving.
    power: Option<usize>,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<World>>);

impl Fake {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(World {
            slots: [(); SLOTS].map(|()| vec![0xFF; MAX_KEPT]),
            pins: BTreeMap::new(),
            forced: BTreeMap::new(),
            power: None,
        })))
    }

    fn pin(&self, pin: u8) -> Option<Pin> {
        self.0.borrow().pins.get(&pin).copied()
    }

    /// Starts as if the power had been gone.
    fn restart(&self) -> Node<Fake> {
        self.0.borrow_mut().pins.clear();
        self.0.borrow_mut().power = None;
        Node::start(self.clone())
    }
}

impl Board for Fake {
    fn rule(&self, pin: u8) -> Rule {
        match pin {
            9 => Rule::Caution(Task::Start),
            12 => Rule::Needed(Task::Flash),
            0..=21 => Rule::Free,
            _ => Rule::Missing,
        }
    }

    fn output(&mut self, pin: u8, high: bool) {
        self.0.borrow_mut().pins.insert(pin, Pin::Output(high));
    }

    fn input(&mut self, pin: u8, pull: Pull) {
        self.0.borrow_mut().pins.insert(pin, Pin::Input(pull));
    }

    fn release(&mut self, pin: u8) {
        self.0.borrow_mut().pins.remove(&pin);
    }

    fn is_high(&self, pin: u8) -> bool {
        let world = self.0.borrow();
        world
            .forced
            .get(&pin)
            .copied()
            .unwrap_or(match world.pins.get(&pin) {
                Some(Pin::Output(high)) => *high,
                Some(Pin::Input(pull)) => *pull == Pull::Up,
                None => false,
            })
    }

    fn facts(&self) -> Facts {
        Facts {
            chip: "fake",
            firmware: "0",
            id: [1; 6],
            uptime_seconds: 3,
            free_memory: 4,
            start: Start::Power,
        }
    }

    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool {
        data.copy_from_slice(&self.0.borrow().slots[slot]);
        true
    }

    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool {
        let mut world = self.0.borrow_mut();
        let written = world.power.unwrap_or(MAX_KEPT);
        world.slots[slot].fill(0xFF);
        world.slots[slot][..written].copy_from_slice(&data[..written]);
        written == MAX_KEPT
    }
}

fn name(text: &str) -> Name {
    text.try_into().unwrap()
}

fn output(text: &str, pin: u8, active_low: bool, safe: bool) -> Function {
    Function {
        name: name(text),
        pin,
        kind: Kind::Output { active_low, safe },
    }
}

fn button(text: &str, pin: u8) -> Function {
    let kind = Kind::Input {
        active_low: true,
        pull: Pull::Up,
    };
    Function {
        name: name(text),
        pin,
        kind,
    }
}

fn ask(node: &mut Node<Fake>, request: Request) -> Reply {
    ask_as(node, Asker::Cable, request)
}

fn ask_as(node: &mut Node<Fake>, asker: Asker, request: Request) -> Reply {
    let request = Frame {
        version: VERSION,
        number: 0,
        content: Some(request),
    };
    node.answer(asker, &request)
}

fn describe(node: &mut Node<Fake>, functions: &[Function]) -> Reply {
    ask(node, Request::Describe(functions.iter().cloned().collect()))
}

fn switch(node: &mut Node<Fake>, text: &str, on: bool) -> Reply {
    ask(
        node,
        Request::Switch {
            name: name(text),
            on,
        },
    )
}

fn kept(node: &mut Node<Fake>) -> Kept {
    match ask(node, Request::About) {
        Reply::About(about) => about.description,
        other => panic!("{other:?}"),
    }
}

fn functions(node: &mut Node<Fake>) -> Vec<Function> {
    match ask(node, Request::Functions) {
        Reply::Functions(functions) => functions.iter().cloned().collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_boards_differ_only_by_their_description() {
    let (first, second) = (Fake::new(), Fake::new());
    let (mut one, mut two) = (first.restart(), second.restart());
    describe(&mut one, &[output("light", 3, false, false)]);
    describe(&mut two, &[output("light", 4, true, false)]);
    for node in [&mut one, &mut two] {
        assert_eq!(switch(node, "light", true), Reply::State { on: true });
    }
    assert_eq!(
        (first.pin(3), first.pin(4)),
        (Some(Pin::Output(true)), None)
    );
    assert_eq!(
        (second.pin(3), second.pin(4)),
        (None, Some(Pin::Output(false)))
    );
}

#[test]
fn outputs_are_safe_after_a_restart() {
    let board = Fake::new();
    let mut node = board.restart();
    let wanted = [
        output("pump", 3, false, false),
        output("fan", 4, true, true),
    ];
    describe(&mut node, &wanted);
    switch(&mut node, "pump", true);
    switch(&mut node, "fan", false);
    let mut node = board.restart();
    assert_eq!(board.pin(3), Some(Pin::Output(false)));
    assert_eq!(board.pin(4), Some(Pin::Output(false)));
    assert_eq!(
        ask(&mut node, Request::Read { name: name("fan") }),
        Reply::State { on: true }
    );
    assert_eq!(functions(&mut node), wanted);
}

#[test]
fn a_new_device_touches_no_pin() {
    let board = Fake::new();
    let mut node = board.restart();
    assert_eq!(kept(&mut node), Kept::Nothing);
    assert!(board.0.borrow().pins.is_empty());
}

#[test]
fn a_bad_description_changes_nothing() {
    let board = Fake::new();
    let mut node = board.restart();
    let good = [output("light", 3, false, false)];
    describe(&mut node, &good);
    switch(&mut node, "light", true);
    let cases = [
        (
            output("light", 12, false, false),
            Problem::PinNeeded(Task::Flash),
        ),
        (output("light", 22, false, false), Problem::NoSuchPin),
        (output("Lamp", 5, false, false), Problem::NameTwice),
        (output("other", 2, false, false), Problem::PinTwice),
        (output("", 5, false, false), Problem::Name),
        (output(" light", 5, false, false), Problem::Name),
        (output("a\nb", 5, false, false), Problem::Name),
    ];
    for (function, problem) in cases {
        let reply = describe(&mut node, &[output("lamp", 2, false, false), function]);
        assert_eq!(
            reply,
            Reply::Refused(Refusal::Description { index: 1, problem })
        );
        assert_eq!(functions(&mut node), good);
        assert_eq!(board.pin(3), Some(Pin::Output(true)));
        assert_eq!(board.pin(2), None);
    }
}

#[test]
fn a_new_description_releases_old_pins_and_names_cautions() {
    let board = Fake::new();
    let mut node = board.restart();
    describe(&mut node, &[output("light", 3, false, true)]);
    let reply = describe(&mut node, &[button("button", 9)]);
    let caution = Caution {
        name: name("button"),
        task: Task::Start,
    };
    assert_eq!(reply, Reply::Described([caution].into_iter().collect()));
    assert_eq!(
        (board.pin(3), board.pin(9)),
        (None, Some(Pin::Input(Pull::Up)))
    );
    assert_eq!(
        switch(&mut node, "light", true),
        Reply::Refused(Refusal::UnknownName)
    );
}

#[test]
fn inputs_are_read_and_never_switched() {
    let board = Fake::new();
    let mut node = board.restart();
    describe(&mut node, &[button("button", 9)]);
    let read = Request::Read {
        name: name("BUTTON"),
    };
    assert_eq!(ask(&mut node, read.clone()), Reply::State { on: false });
    board.0.borrow_mut().forced.insert(9, false);
    assert_eq!(ask(&mut node, read), Reply::State { on: true });
    assert_eq!(
        switch(&mut node, "button", true),
        Reply::Refused(Refusal::NotAnOutput)
    );
    assert_eq!(board.pin(9), Some(Pin::Input(Pull::Up)));
}

#[test]
fn the_measured_state_counts() {
    let board = Fake::new();
    let mut node = board.restart();
    describe(&mut node, &[output("light", 3, false, false)]);
    board.0.borrow_mut().forced.insert(3, false);
    assert_eq!(switch(&mut node, "light", true), Reply::State { on: false });
}

#[test]
fn a_power_cut_while_saving_leaves_the_old_description() {
    let old = [output("light", 3, false, false)];
    for written in 0..MAX_KEPT {
        let board = Fake::new();
        let mut node = board.restart();
        // Both slots are in use before the cut.
        describe(&mut node, &[button("button", 9)]);
        describe(&mut node, &old);
        board.0.borrow_mut().power = Some(written);
        let reply = describe(&mut node, &[output("light", 4, false, true)]);
        assert_eq!(reply, Reply::Refused(Refusal::NotSaved));
        assert_eq!(board.pin(4), None);
        assert_eq!(functions(&mut board.restart()), old, "{written}");
    }
}

#[test]
fn the_newest_description_wins_every_time() {
    let board = Fake::new();
    let mut node = board.restart();
    for pin in 0..8 {
        let wanted = [output("light", pin, false, false)];
        describe(&mut node, &wanted);
        node = board.restart();
        assert_eq!(functions(&mut node), wanted);
    }
}

#[test]
fn damaged_memory_is_reported_and_can_be_replaced() {
    let board = Fake::new();
    describe(&mut board.restart(), &[output("light", 3, false, true)]);
    board.0.borrow_mut().slots[0][20] ^= 1;
    let mut node = board.restart();
    assert_eq!(kept(&mut node), Kept::Damaged);
    assert!(board.0.borrow().pins.is_empty());
    describe(&mut node, &[output("light", 4, false, true)]);
    assert_eq!(kept(&mut board.restart()), Kept::Description);
}

#[test]
fn a_full_description_fits() {
    let board = Fake::new();
    let mut node = board.restart();
    let pins = (0..=21)
        .filter(|&pin| pin != 12)
        .take(evolos_device::MAX_FUNCTIONS);
    let wanted: Vec<_> = pins
        .map(|pin| {
            button(
                &format!("{pin:0>width$}", width = evolos_device::MAX_NAME),
                pin,
            )
        })
        .collect();
    assert!(matches!(describe(&mut node, &wanted), Reply::Described(_)));
    assert_eq!(functions(&mut board.restart()), wanted);
}

fn home() -> Addresses {
    [[192, 168, 1, 20].into()].into_iter().collect()
}

fn access(text: &str) -> Access {
    let password = format!("secret of {text}");
    Access {
        name: text.try_into().unwrap(),
        password: Password(password.as_str().try_into().unwrap()),
    }
}

fn status(node: &mut Node<Fake>) -> NetworkStatus {
    match ask(node, Request::Network) {
        Reply::Network(status) => status,
        other => panic!("{other:?}"),
    }
}

fn target(node: &Node<Fake>) -> Option<String> {
    node.network().1.map(|access| access.name.as_str().into())
}

/// A device that belongs to the network "old".
fn at_home(board: &Fake) -> Node<Fake> {
    let mut node = board.restart();
    ask(&mut node, Request::Join(access("old")));
    node.network_connected(&home(), -50);
    node
}

#[test]
fn a_network_is_kept_only_after_it_worked() {
    let board = Fake::new();
    let mut node = board.restart();
    assert_eq!((target(&node), status(&mut node).link), (None, Link::Off));
    ask(&mut node, Request::Join(access("old")));
    assert_eq!(
        status(&mut node).change,
        Change::Trying("old".try_into().unwrap())
    );
    assert_eq!(target(&board.restart()), None);
    node.network_connected(&home(), -50);
    let status = status(&mut node);
    assert_eq!(status.change, Change::Accepted("old".try_into().unwrap()));
    let connected = Link::Connected {
        name: "old".try_into().unwrap(),
        addresses: home(),
        signal: -50,
    };
    assert_eq!(status.link, connected);
    assert_eq!(board.restart().network().1, Some(access("old")));
}

#[test]
fn a_network_that_fails_leads_back_to_the_old_one() {
    let board = Fake::new();
    let mut node = at_home(&board);
    ask(&mut node, Request::Join(access("new")));
    let (turn, _) = node.network();
    for _ in 0..2 {
        node.network_failed(NetworkProblem::Password);
        assert_eq!(
            (node.network().0, target(&node).as_deref()),
            (turn, Some("new"))
        );
    }
    node.network_failed(NetworkProblem::Password);
    assert_ne!(node.network().0, turn);
    assert_eq!(target(&node).as_deref(), Some("old"));
    let failed = Change::Failed("new".try_into().unwrap(), NetworkProblem::Password);
    assert_eq!(status(&mut node).change, failed);
    node.network_connected(&home(), -50);
    assert_eq!(status(&mut node).change, failed);
    assert_eq!(target(&board.restart()).as_deref(), Some("old"));
}

#[test]
fn a_new_network_that_cannot_be_saved_is_not_used() {
    let board = Fake::new();
    let mut node = at_home(&board);
    ask(&mut node, Request::Join(access("new")));
    board.0.borrow_mut().power = Some(100);
    node.network_connected(&home(), -50);
    assert_eq!(target(&node).as_deref(), Some("old"));
    assert_eq!(target(&board.restart()).as_deref(), Some("old"));
}

#[test]
fn a_known_network_is_never_given_up() {
    let mut node = at_home(&Fake::new());
    for _ in 0..1000 {
        node.network_failed(NetworkProblem::NotFound);
    }
    assert_eq!(target(&node).as_deref(), Some("old"));
    assert_eq!(
        status(&mut node).link,
        Link::Connecting(Some(NetworkProblem::NotFound))
    );
}

#[test]
fn an_impossible_network_changes_nothing() {
    let mut node = at_home(&Fake::new());
    let before = (node.network(), status(&mut node));
    let short = Password("1234567".try_into().unwrap());
    for wrong in [
        access(""),
        Access {
            password: short,
            ..access("new")
        },
    ] {
        assert_eq!(
            ask(&mut node, Request::Join(wrong)),
            Reply::Refused(Refusal::Access)
        );
    }
    assert_eq!((node.network(), status(&mut node)), before);
}

#[test]
fn leaving_removes_the_password() {
    let board = Fake::new();
    let mut node = at_home(&board);
    ask(&mut node, Request::Join(access("new")));
    node.network_connected(&home(), -50);
    describe(&mut node, &[output("light", 3, false, false)]);
    ask(&mut node, Request::Leave);
    assert_eq!((target(&node), status(&mut node).link), (None, Link::Off));
    for slot in &board.0.borrow().slots {
        assert!(!slot.windows(6).any(|part| part == b"secret"));
    }
    let mut node = board.restart();
    assert_eq!((target(&node), functions(&mut node).len()), (None, 1));
}

#[test]
fn no_answer_shows_the_password() {
    let mut node = at_home(&Fake::new());
    let mut texts = vec![format!("{:?}", node.network())];
    for request in [
        Request::Join(access("new")),
        Request::Network,
        Request::About,
    ] {
        texts.push(format!("{request:?} {:?}", ask(&mut node, request.clone())));
    }
    assert!(
        texts.iter().all(|text| !text.contains("secret")),
        "{texts:?}"
    );
}

fn random(bytes: &mut [u8]) -> bool {
    use std::hash::{BuildHasher, RandomState};
    for byte in bytes {
        *byte = RandomState::new().hash_one(0) as u8;
    }
    true
}

fn owner(text: &str, rights: Rights) -> Owner {
    Owner {
        key: PublicKey(*Identity::new(random).unwrap().public()),
        name: name(text),
        rights,
    }
}

fn add(node: &mut Node<Fake>, owner: &Owner) -> Reply {
    ask(node, Request::AddOwner(owner.clone()))
}

fn owners(node: &mut Node<Fake>) -> (Option<PublicKey>, Vec<Owner>) {
    match ask(node, Request::Owners) {
        Reply::Owners { key, owners } => (key, owners.iter().cloned().collect()),
        other => panic!("{other:?}"),
    }
}

/// Every request, with the right it needs. `Err` means only over the cable.
fn requests() -> Vec<(Request, Result<Option<Right>, ()>)> {
    let light = || name("light");
    vec![
        (Request::About, Ok(None)),
        (Request::Functions, Ok(None)),
        (Request::Read { name: light() }, Ok(Some(Right::Observe))),
        (Request::Network, Ok(Some(Right::Observe))),
        (
            Request::Switch {
                name: light(),
                on: true,
            },
            Ok(Some(Right::Control)),
        ),
        (
            Request::Describe([output("light", 3, false, false)].into_iter().collect()),
            Ok(Some(Right::Develop)),
        ),
        (Request::Join(access("new")), Ok(Some(Right::Develop))),
        (Request::Leave, Ok(Some(Right::Develop))),
        (Request::Rename(name("lamp")), Ok(Some(Right::Develop))),
        (Request::Owners, Ok(Some(Right::Develop))),
        (Request::AddOwner(owner("new", Rights::ALL)), Err(())),
        (Request::RemoveOwner(PublicKey([0; 32])), Err(())),
        (Request::Forget, Err(())),
    ]
}

#[test]
fn an_owner_may_do_only_what_the_rights_say() {
    let none = Rights::default();
    let cases = [
        (none, None),
        (
            Rights {
                observe: true,
                ..none
            },
            Some(Right::Observe),
        ),
        (
            Rights {
                control: true,
                ..none
            },
            Some(Right::Control),
        ),
        (
            Rights {
                develop: true,
                ..none
            },
            Some(Right::Develop),
        ),
    ];
    for (rights, has) in cases {
        let mut node = Fake::new().restart();
        describe(&mut node, &[output("light", 3, false, false)]);
        let owner = owner("PC", rights);
        add(&mut node, &owner);
        for (request, needed) in requests() {
            let reply = ask_as(&mut node, Asker::Owner(owner.key), request.clone());
            let refused = match needed {
                Err(()) => Some(Refusal::OnlyCable),
                Ok(Some(right)) if has != Some(right) => Some(Refusal::NotAllowed(right)),
                Ok(_) => None,
            };
            match refused {
                Some(refusal) => assert_eq!(reply, Reply::Refused(refusal), "{request:?}"),
                None => assert!(!matches!(reply, Reply::Refused(_)), "{request:?} {reply:?}"),
            }
        }
    }
}

#[test]
fn somebody_unknown_or_removed_may_do_nothing() {
    let board = Fake::new();
    let mut node = board.restart();
    let removed = owner("PC", Rights::ALL);
    add(&mut node, &removed);
    assert_eq!(node.rights(&removed.key), Some(Rights::ALL));
    ask(&mut node, Request::RemoveOwner(removed.key));
    // Also not after a restart in which the newest list is damaged.
    for damaged in [None, Some(8), Some(9)] {
        if let Some(slot) = damaged {
            board.0.borrow_mut().slots[slot][20] ^= 1;
            node = board.restart();
        }
        assert_eq!(node.rights(&removed.key), None);
        for (request, _) in requests() {
            let reply = ask_as(&mut node, Asker::Owner(removed.key), request.clone());
            assert!(matches!(reply, Reply::Refused(_)), "{request:?}");
        }
    }
}

#[test]
fn owners_stay_and_can_be_changed() {
    let board = Fake::new();
    let mut node = board.restart();
    let mut expected: Vec<_> = (0..MAX_OWNERS)
        .map(|number| owner(&format!("PC {number}"), Rights::ALL))
        .collect();
    for owner in &expected {
        add(&mut node, owner);
    }
    assert_eq!(
        add(&mut node, &owner("one more", Rights::ALL)),
        Reply::Refused(Refusal::TooManyOwners)
    );
    expected[1].rights = Rights::default();
    add(&mut node, &expected[1]);
    assert_eq!(owners(&mut board.restart()).1, expected);
}

#[test]
fn an_owner_needs_a_real_key_and_a_name() {
    let mut node = Fake::new().restart();
    let good = owner("PC", Rights::ALL);
    let everybody = Owner {
        key: PublicKey([0; 32]),
        ..good.clone()
    };
    let nameless = Owner {
        name: name("a\nb"),
        ..good
    };
    assert_eq!(add(&mut node, &everybody), Reply::Refused(Refusal::Key));
    assert_eq!(add(&mut node, &nameless), Reply::Refused(Refusal::Name));
    assert_eq!(owners(&mut node).1, []);
}

#[test]
fn a_device_makes_its_key_once_and_only_with_random_numbers() {
    let board = Fake::new();
    let mut node = board.restart();
    node.make_identity(|_| false);
    assert_eq!(owners(&mut node).0, None);
    board.0.borrow_mut().power = Some(100);
    node.make_identity(random);
    assert_eq!(owners(&mut node).0, None);
    let mut node = board.restart();
    node.make_identity(random);
    let key = owners(&mut node).0;
    assert!(key.is_some());
    node.make_identity(random);
    let mut node = board.restart();
    node.make_identity(random);
    assert_eq!(owners(&mut node).0, key);
}

#[test]
fn a_name_stays() {
    let board = Fake::new();
    let mut node = board.restart();
    assert_eq!(
        ask(&mut node, Request::Rename(name("Kitchen"))),
        Reply::Renamed
    );
    assert_eq!(
        ask(&mut node, Request::Rename(name(" "))),
        Reply::Refused(Refusal::Name)
    );
    let Reply::About(about) = ask(&mut board.restart(), Request::About) else {
        panic!();
    };
    assert_eq!(about.name, "Kitchen");
}

#[test]
fn forgetting_leaves_nothing() {
    let board = Fake::new();
    let mut node = at_home(&board);
    node.make_identity(random);
    let private = *node.identity().unwrap().private();
    let before = owners(&mut node).0;
    describe(&mut node, &[output("light", 3, false, true)]);
    ask(&mut node, Request::Rename(name("Kitchen")));
    let owner = owner("Study", Rights::ALL);
    add(&mut node, &owner);
    assert_eq!(ask(&mut node, Request::Forget), Reply::Forgotten);
    let secrets = [
        &private[..],
        &owner.key.0,
        b"secret",
        b"Kitchen",
        b"Study",
        b"light",
    ];
    for slot in &board.0.borrow().slots {
        for secret in secrets {
            assert!(!slot.windows(secret.len()).any(|part| part == secret));
        }
    }
    assert_eq!(board.pin(3), None);
    for mut node in [node, board.restart()] {
        assert_eq!(kept(&mut node), Kept::Nothing);
        assert_eq!(owners(&mut node), (None, vec![]));
        assert_eq!((target(&node), functions(&mut node).len()), (None, 0));
    }
    let mut node = board.restart();
    node.make_identity(random);
    assert_ne!(owners(&mut node).0, before);
}
