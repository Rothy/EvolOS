use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
use evolos_device::{
    Change, Firmware, LastUpdate, Link, MAX_OWNERS, MAX_PUBLISHERS, NetworkStatus, Offer, Password,
    VERSION,
};

use super::{
    choice::tests::{BLANK, boot},
    update::TRIAL_SECONDS,
    *,
};

mod helper;
mod managers;
mod neighbors;
mod networks;
mod rules;

const ROOM: usize = 8 * PART;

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
    /// The power went away in the middle of a slot. Nothing reaches the others.
    is_cut: bool,
    choices: [Entry; 2],
    firmwares: [Vec<u8>; 2],
    running: usize,
    can_go_back: bool,
    uptime: u32,
    milliseconds: u64,
    /// Times 20 °C. Without it, no part answers.
    warm: Option<u8>,
    start: Start,
    wires: Option<Wires>,
    ear: Option<Ear>,
    log: Log<1000>,
}

/// A bus with an HTS221 and a BH1750.
struct FakeBus(Rc<RefCell<World>>);

impl ErrorType for FakeBus {
    type Error = ErrorKind;
}

impl I2c for FakeBus {
    fn transaction(&mut self, address: u8, steps: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        let warm = self.0.borrow().warm;
        if !matches!(address, 0x23 | 0x3C | 0x5F) || warm.is_none() {
            return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
        }
        let mut register = 0;
        for step in steps {
            match step {
                Operation::Write(data) => register = data[0] & 0x7F,
                Operation::Read(data) => {
                    for (at, byte) in (register..).zip(data.iter_mut()) {
                        *byte = match at {
                            0x0F => 0xBC,
                            0x27 => 3,
                            // The second points: 100 percent and 20 degrees at 1.
                            0x31 => 200,
                            0x33 => 160,
                            0x3A | 0x3E => 1,
                            // Measured: 1 for the temperature.
                            0x2A => warm.unwrap_or(0),
                            _ => 0,
                        };
                    }
                }
            }
        }
        Ok(())
    }
}

struct Fake(Rc<RefCell<World>>, FakeBus);

impl Fake {
    fn new() -> Self {
        let world = Rc::new(RefCell::new(World {
            slots: [(); SLOTS].map(|()| vec![0xFF; MAX_KEPT]),
            pins: BTreeMap::new(),
            forced: BTreeMap::new(),
            power: None,
            is_cut: false,
            choices: [BLANK; 2],
            firmwares: [vec![1; ROOM], vec![0xFF; ROOM]],
            running: 0,
            can_go_back: true,
            uptime: 3,
            milliseconds: 0,
            warm: Some(1),
            start: Start::Power,
            wires: None,
            ear: None,
            log: Log::new(),
        }));
        Self(world.clone(), FakeBus(world))
    }

    fn pin(&self, pin: u8) -> Option<Pin> {
        self.0.borrow().pins.get(&pin).copied()
    }

    /// Starts as if the power had been gone.
    fn restart(&self) -> Node<Fake> {
        let mut world = self.0.borrow_mut();
        world.pins.clear();
        world.wires = None;
        world.power = None;
        world.is_cut = false;
        world.uptime = 3;
        world.milliseconds = 0;
        world.running = boot(&mut world.choices);
        drop(world);
        Node::start(self.clone())
    }
}

impl Clone for Fake {
    fn clone(&self) -> Self {
        Self(self.0.clone(), FakeBus(self.0.clone()))
    }
}

impl Board for Fake {
    type Bus = FakeBus;

    fn connect(&mut self, wires: Option<Wires>) {
        self.0.borrow_mut().wires = wires;
    }

    fn bus(&mut self) -> Option<&mut FakeBus> {
        self.0.borrow().wires.map(|_| &mut self.1)
    }

    fn rule(&self, pin: u8) -> PinUse {
        match pin {
            9 => PinUse::Caution(Task::Start),
            12 => PinUse::Needed(Task::Flash),
            0..=21 => PinUse::Free,
            _ => PinUse::Missing,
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

    fn voltage(&mut self, pin: u8) -> Option<Voltage> {
        let mean = 100 * u16::from(pin);
        let (low, high) = (mean - 1, mean + 1);
        (1..5).contains(&pin).then_some(Voltage { low, mean, high })
    }

    fn listen(&mut self, ear: Option<Ear>) {
        let mut world = self.0.borrow_mut();
        world.ear = ear;
        world.log.clear();
    }

    fn heard(&mut self, from: u32) -> Heard {
        self.0.borrow().log.heard(from)
    }

    fn facts(&self) -> Facts {
        Facts {
            chip: "fake",
            firmware: "0",
            id: [1; 6],
            uptime_seconds: self.0.borrow().uptime,
            free_memory: 4,
            start: self.0.borrow().start,
        }
    }

    fn milliseconds(&self) -> u64 {
        self.0.borrow().milliseconds
    }

    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool {
        data.copy_from_slice(&self.0.borrow().slots[slot]);
        true
    }

    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool {
        let mut world = self.0.borrow_mut();
        let left = world.power.unwrap_or(usize::MAX);
        if left == 0 && world.is_cut {
            return false;
        }
        let written = left.min(MAX_KEPT);
        world.slots[slot].fill(0xFF);
        world.slots[slot][..written].copy_from_slice(&data[..written]);
        world.power = world.power.map(|left| left - written);
        world.is_cut = written < MAX_KEPT;
        !world.is_cut
    }

    fn running(&mut self) -> Option<usize> {
        let world = self.0.borrow();
        world.can_go_back.then_some(world.running)
    }

    fn load_choice(&mut self, index: usize) -> Option<Entry> {
        Some(self.0.borrow().choices[index])
    }

    fn save_choice(&mut self, index: usize, entry: &Entry) -> bool {
        self.0.borrow_mut().choices[index] = *entry;
        true
    }

    fn room(&mut self) -> u32 {
        self.running().map_or(0, |_| ROOM as u32)
    }

    fn write_firmware(&mut self, start: u32, data: &[u8]) -> bool {
        let mut world = self.0.borrow_mut();
        let other = 1 - world.running;
        world.firmwares[other][start as usize..][..data.len()].copy_from_slice(data);
        true
    }

    fn read_firmware(&mut self, start: u32, data: &mut [u8; PART]) -> bool {
        let world = self.0.borrow();
        data.copy_from_slice(&world.firmwares[1 - world.running][start as usize..][..PART]);
        true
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
    node.network_connected(node.network().0, &home(), -50);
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
    node.network_connected(node.network().0, &home(), -50);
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
        node.network_failed(node.network().0, NetworkProblem::Password);
        assert_eq!(
            (node.network().0, target(&node).as_deref()),
            (turn, Some("new"))
        );
    }
    node.network_failed(node.network().0, NetworkProblem::Password);
    assert_ne!(node.network().0, turn);
    assert_eq!(target(&node).as_deref(), Some("old"));
    let failed = Change::Failed("new".try_into().unwrap(), NetworkProblem::Password);
    assert_eq!(status(&mut node).change, failed);
    node.network_connected(node.network().0, &home(), -50);
    assert_eq!(status(&mut node).change, failed);
    assert_eq!(target(&board.restart()).as_deref(), Some("old"));
}

/// The radio notices a new wish a moment later. Until then it still reports the
/// connection it had.
#[test]
fn the_old_connection_says_nothing_about_a_new_network() {
    let board = Fake::new();
    let mut node = at_home(&board);
    let (old, _) = node.network();
    ask(&mut node, Request::Join(access("new")));
    let trying = Change::Trying("new".try_into().unwrap());
    node.network_connected(old, &home(), -50);
    assert_eq!(status(&mut node).change, trying);
    assert_eq!(target(&board.restart()).as_deref(), Some("old"));
    for _ in 0..10 {
        node.network_failed(old, NetworkProblem::Password);
    }
    assert_eq!(status(&mut node).change, trying);
    assert_eq!(target(&node).as_deref(), Some("new"));
}

#[test]
fn a_new_network_that_cannot_be_saved_is_not_used() {
    let board = Fake::new();
    let mut node = at_home(&board);
    ask(&mut node, Request::Join(access("new")));
    board.0.borrow_mut().power = Some(100);
    node.network_connected(node.network().0, &home(), -50);
    assert_eq!(target(&node).as_deref(), Some("old"));
    assert_eq!(target(&board.restart()).as_deref(), Some("old"));
}

#[test]
fn a_known_network_is_never_given_up() {
    let mut node = at_home(&Fake::new());
    for _ in 0..1000 {
        node.network_failed(node.network().0, NetworkProblem::NotFound);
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
    node.network_connected(node.network().0, &home(), -50);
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
fn permitted() -> evolos_device::Permit {
    evolos_device::Permit {
        key: owner("other", Rights::ALL).key,
        function: name("light"),
    }
}

fn far_light() -> evolos_device::Target {
    evolos_device::Target {
        name: name("far light"),
        key: owner("other", Rights::ALL).key,
        ipv6: None,
        ipv4: None,
        function: name("light"),
        safe: false,
    }
}

fn blinking() -> evolos_device::Rule {
    evolos_device::Rule {
        output: name("light"),
        runs: true,
        when: evolos_device::When::Repeat { on: 100, off: 100 },
        longest: None,
    }
}

fn requests() -> Vec<(Request, Result<Option<Right>, ()>)> {
    let light = || name("light");
    vec![
        (Request::About, Ok(None)),
        (Request::Functions, Ok(None)),
        (Request::Read { name: light() }, Ok(Some(Right::Observe))),
        (Request::Network, Ok(Some(Right::Observe))),
        (Request::Search, Ok(Some(Right::Observe))),
        (Request::Measure(0x5F), Ok(Some(Right::Observe))),
        (Request::Picture { start: 0 }, Ok(Some(Right::Observe))),
        (Request::Status(light()), Ok(Some(Right::Observe))),
        (Request::Rules, Ok(Some(Right::Observe))),
        (Request::Events(0), Ok(Some(Right::Observe))),
        (Request::Managers, Ok(Some(Right::Observe))),
        (
            Request::SetManagers(evolos_device::Managers::default()),
            Err(()),
        ),
        (Request::Lead(1), Err(())),
        (Request::Permits, Ok(Some(Right::Develop))),
        (Request::Permit(permitted()), Ok(Some(Right::Develop))),
        (Request::Forbid(permitted()), Ok(Some(Right::Develop))),
        (Request::Targets, Ok(Some(Right::Develop))),
        (Request::SetTarget(far_light()), Ok(Some(Right::Develop))),
        (
            Request::RemoveTarget(name("far light")),
            Ok(Some(Right::Develop)),
        ),
        (Request::SetRule(blinking()), Ok(Some(Right::Develop))),
        (Request::Resume(light()), Ok(Some(Right::Control))),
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
        (Request::RemoveRule(light()), Ok(Some(Right::Develop))),
        (Request::Rename(name("lamp")), Ok(Some(Right::Develop))),
        (Request::Owners, Ok(Some(Right::Develop))),
        (Request::AddOwner(owner("new", Rights::ALL)), Err(())),
        (Request::RemoveOwner(PublicKey([0; 32])), Err(())),
        (Request::Forget, Err(())),
        (Request::Publishers, Ok(Some(Right::Develop))),
        (Request::Trust(publisher(1).1), Err(())),
        (Request::Distrust(PublicKey([0; 32])), Err(())),
    ]
}

/// The ones that belong to an update need more than a right.
fn update_requests() -> Vec<Request> {
    vec![
        Request::Update(offer(1, &[1; 700])),
        Request::Part {
            start: 0,
            data: Default::default(),
        },
        Request::Install,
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
        describe(
            &mut node,
            &[output("light", 3, false, false), bus("parts", 5, 6)],
        );
        ask(&mut node, Request::SetRule(blinking()));
        node.work();
        node.work();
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
        for request in update_requests() {
            let reply = ask_as(&mut node, Asker::Owner(owner.key), request.clone());
            let refused = reply == Reply::Refused(Refusal::NotAllowed(Right::Develop));
            assert_eq!(
                refused,
                has != Some(Right::Develop),
                "{request:?} {reply:?}"
            );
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
        let all = requests().into_iter().map(|(request, _)| request);
        for request in all.chain(update_requests()) {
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
    trust(&mut node, 1);
    assert_eq!(ask(&mut node, Request::Forget), Reply::Forgotten);
    assert_eq!(
        ask(&mut node, Request::Update(offer(1, &[1; 700]))),
        Reply::Refused(Refusal::Signature)
    );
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

fn publisher(number: u8) -> (evolos_secure::Publisher, Publisher) {
    let signs = evolos_secure::Publisher::from_private([number; 32]);
    let shown = Publisher {
        key: PublicKey(signs.public()),
        name: name("somebody"),
    };
    (signs, shown)
}

fn trust(node: &mut Node<Fake>, number: u8) -> Reply {
    ask(node, Request::Trust(publisher(number).1))
}

fn sign(number: u8, firmware: Firmware) -> Offer {
    let (signs, shown) = publisher(number);
    let mark = signs.sign(&firmware.signed_bytes());
    let half = |at: usize| mark[at..at + 32].try_into().unwrap();
    Offer {
        firmware,
        publisher: shown.key,
        signature: [half(0), half(32)],
    }
}

fn firmware(content: &[u8]) -> Firmware {
    use sha2::{Digest, Sha256};
    Firmware {
        chip: "fake".try_into().unwrap(),
        version: "2".try_into().unwrap(),
        length: content.len() as u32,
        hash: Sha256::digest(content).into(),
    }
}

fn offer(number: u8, content: &[u8]) -> Offer {
    sign(number, firmware(content))
}

fn part(content: &[u8], start: usize) -> Request {
    let end = content.len().min(start + PART);
    Request::Part {
        start: start as u32,
        data: content[start..end].iter().copied().collect(),
    }
}

/// Sends the whole firmware and installs it.
fn update(node: &mut Node<Fake>, content: &[u8]) -> Reply {
    trust(node, 1);
    let mut reply = ask(node, Request::Update(offer(1, content)));
    while let Reply::Next(next) = reply {
        reply = if next as usize == content.len() {
            ask(node, Request::Install)
        } else {
            ask(node, part(content, next as usize))
        };
    }
    reply
}

fn last_update(node: &mut Node<Fake>) -> (LastUpdate, Start) {
    // Asking would end the trial.
    let about = node.about();
    (about.update, about.start)
}

#[test]
fn a_new_firmware_stays_when_somebody_reaches_it() {
    let board = Fake::new();
    let mut node = board.restart();
    for (round, length) in [700, PART, ROOM, 4].into_iter().enumerate() {
        let content = vec![round as u8 + 7; length];
        assert!(!node.wants_restart());
        assert_eq!(update(&mut node, &content), Reply::Installing);
        // Until it starts, nothing may overwrite it.
        assert_eq!(
            update(&mut node, &[99; 700]),
            Reply::Refused(Refusal::NoUpdate)
        );
        assert!(node.wants_restart());
        board.0.borrow_mut().start = Start::Crash;
        node = board.restart();
        let running = board.0.borrow().running;
        assert!(board.0.borrow().firmwares[running].starts_with(&content));
        assert_eq!(last_update(&mut node), (LastUpdate::Trial, Start::Update));
        ask(&mut node, Request::Functions);
        assert_eq!(last_update(&mut node), (LastUpdate::Fine, Start::Update));
        board.0.borrow_mut().uptime = TRIAL_SECONDS;
        assert!(!node.wants_restart());
        node = board.restart();
        assert_eq!(board.0.borrow().running, running);
        assert_eq!(last_update(&mut node).0, LastUpdate::Fine);
    }
}

#[test]
fn a_firmware_that_crashes_or_reaches_nobody_goes_back() {
    let board = Fake::new();
    let mut node = board.restart();
    for waits in [false, true, false] {
        update(&mut node, &[9; 700]);
        node = board.restart();
        assert_eq!(board.0.borrow().running, 1);
        // Neither a stranger nor a message that is no request counts.
        ask_as(&mut node, Asker::Owner(PublicKey([5; 32])), Request::About);
        let empty = Frame {
            version: VERSION,
            number: 0,
            content: None,
        };
        node.answer(Asker::Cable, &empty);
        assert_eq!(last_update(&mut node).0, LastUpdate::Trial);
        if waits {
            board.0.borrow_mut().uptime = TRIAL_SECONDS - 1;
            assert!(!node.wants_restart());
            board.0.borrow_mut().uptime = TRIAL_SECONDS;
            assert!(node.wants_restart());
        }
        node = board.restart();
        assert_eq!(board.0.borrow().running, 0);
        assert_eq!(last_update(&mut node).0, LastUpdate::WentBack);
        assert!(!node.wants_restart());
    }
    update(&mut node, &[9; 700]);
    node = board.restart();
    ask(&mut node, Request::About);
    assert_eq!(last_update(&mut board.restart()).0, LastUpdate::Fine);
}

#[test]
fn a_firmware_that_the_bootloader_refuses_does_not_end_all_updates() {
    let board = Fake::new();
    let mut node = board.restart();
    for _ in 0..3 {
        assert_eq!(update(&mut node, &[9; 700]), Reply::Installing);
        // It chooses the new one, finds it damaged and starts the old one.
        board.restart();
        board.0.borrow_mut().running = 0;
        let choices = board.0.borrow().choices;
        node = Node::start(board.clone());
        assert_eq!(last_update(&mut node).0, LastUpdate::WentBack);
        ask(&mut node, Request::About);
        assert_eq!(board.0.borrow().choices, choices);
    }
    assert_eq!(update(&mut node, &[9; 700]), Reply::Installing);
    node = board.restart();
    assert_eq!(board.0.borrow().running, 1);
    assert_eq!(last_update(&mut node).0, LastUpdate::Trial);
}

#[test]
fn only_signed_firmware_that_fits_is_taken() {
    let board = Fake::new();
    let mut node = board.restart();
    let good = offer(1, &[1; 700]);
    let refused = |node: &mut Node<Fake>, offer: &Offer| {
        let Reply::Refused(refusal) = ask(node, Request::Update(offer.clone())) else {
            panic!("{offer:?}");
        };
        assert_eq!(
            ask(node, Request::Install),
            Reply::Refused(Refusal::NoUpdate)
        );
        refusal
    };
    assert_eq!(refused(&mut node, &good), Refusal::Signature);
    trust(&mut node, 1);
    assert_eq!(refused(&mut node, &offer(2, &[1; 700])), Refusal::Signature);
    let mut changed = good.clone();
    changed.firmware.hash[0] ^= 1;
    assert_eq!(refused(&mut node, &changed), Refusal::Signature);
    let mut pretended = offer(2, &[1; 700]);
    pretended.publisher = good.publisher;
    assert_eq!(refused(&mut node, &pretended), Refusal::Signature);
    let mut other = firmware(&[1; 700]);
    other.chip = "other".try_into().unwrap();
    assert_eq!(refused(&mut node, &sign(1, other)), Refusal::OtherChip);
    for length in [0, ROOM as u32 + 1, u32::MAX] {
        let wrong = Firmware {
            length,
            ..firmware(&[1; 700])
        };
        assert_eq!(refused(&mut node, &sign(1, wrong)), Refusal::Length);
    }
    board.0.borrow_mut().can_go_back = false;
    assert_eq!(refused(&mut node, &good), Refusal::Bootloader);
    board.0.borrow_mut().can_go_back = true;
    ask(&mut node, Request::Distrust(good.publisher));
    assert_eq!(refused(&mut node, &good), Refusal::Signature);
    assert_eq!(board.0.borrow().firmwares[1], [0xFF; ROOM]);
}

#[test]
fn a_firmware_that_arrives_wrong_is_not_started() {
    let board = Fake::new();
    let mut node = board.restart();
    trust(&mut node, 1);
    let content = [7; 700];
    ask(&mut node, Request::Update(offer(1, &content)));
    let choices = board.0.borrow().choices;
    // Too early, a gap, a wrong length, and the same part twice.
    let no_update = Reply::Refused(Refusal::NoUpdate);
    assert_eq!(ask(&mut node, Request::Install), no_update);
    assert_eq!(ask(&mut node, part(&content, PART)), Reply::Next(0));
    assert_eq!(
        ask(&mut node, part(&content[..100], 0)),
        Reply::Refused(Refusal::Length)
    );
    let next = Reply::Next(PART as u32);
    assert_eq!(ask(&mut node, part(&content, 0)), next);
    assert_eq!(ask(&mut node, part(&content, 0)), next);
    // The connection was lost, and the update goes on.
    assert_eq!(ask(&mut node, Request::Update(offer(1, &content))), next);
    assert_eq!(ask(&mut node, part(&content, PART)), Reply::Next(700));
    board.0.borrow_mut().firmwares[1][699] ^= 1;
    assert_eq!(
        ask(&mut node, Request::Install),
        Reply::Refused(Refusal::Damaged)
    );
    assert!(!node.wants_restart());
    assert_eq!(board.0.borrow().choices, choices);
    assert_eq!(update(&mut node, &content), Reply::Installing);
}

#[test]
fn publishers_stay_and_need_a_real_key() {
    let board = Fake::new();
    let mut node = board.restart();
    for number in 1..=MAX_PUBLISHERS as u8 {
        trust(&mut node, number);
    }
    let before = trust(&mut node, 1);
    assert_eq!(
        trust(&mut node, 99),
        Reply::Refused(Refusal::TooManyPublishers)
    );
    let everybody = Publisher {
        key: PublicKey([0; 32]),
        name: name("everybody"),
    };
    assert_eq!(
        ask(&mut node, Request::Trust(everybody)),
        Reply::Refused(Refusal::Key)
    );
    assert_eq!(ask(&mut board.restart(), Request::Publishers), before);
}

fn bus(text: &str, data: u8, clock: u8) -> Function {
    Function {
        name: name(text),
        pin: data,
        kind: Kind::Bus { clock },
    }
}

#[test]
fn a_bus_is_kept_and_its_pins_are_free_again_after_it() {
    let board = Fake::new();
    let mut node = board.restart();
    assert_eq!(
        ask(&mut node, Request::Search),
        Reply::Refused(Refusal::NoBus)
    );
    assert!(matches!(
        describe(&mut node, &[bus("parts", 5, 6)]),
        Reply::Described(_)
    ));
    let wires = Some(Wires { data: 5, clock: 6 });
    assert_eq!(board.0.borrow().wires, wires);
    let mut node = board.restart();
    assert_eq!(board.0.borrow().wires, wires);

    let light = output("light", 6, false, false);
    assert!(matches!(describe(&mut node, &[light]), Reply::Described(_)));
    assert_eq!(board.0.borrow().wires, None);
    assert_eq!(board.pin(6), Some(Pin::Output(false)));
    assert_eq!(
        ask(&mut node, Request::Search),
        Reply::Refused(Refusal::NoBus)
    );
}

#[test]
fn a_bus_needs_two_free_pins_for_itself() {
    let light = output("light", 3, false, false);
    for (functions, problem) in [
        (vec![light.clone(), bus("parts", 5, 3)], Problem::PinTwice),
        (vec![light.clone(), bus("parts", 3, 5)], Problem::PinTwice),
        (vec![bus("parts", 5, 5)], Problem::PinTwice),
        (vec![bus("parts", 5, 12)], Problem::PinNeeded(Task::Flash)),
        (vec![bus("parts", 5, 40)], Problem::NoSuchPin),
        (
            vec![bus("parts", 5, 6), bus("more", 7, 8)],
            Problem::SecondBus,
        ),
        (
            vec![bus("parts", 5, 6), output("light", 6, false, false)],
            Problem::PinTwice,
        ),
    ] {
        let board = Fake::new();
        let refusal = Refusal::Description {
            index: functions.len() as u8 - 1,
            problem,
        };
        let reply = describe(&mut board.restart(), &functions);
        assert_eq!(reply, Reply::Refused(refusal));
        assert_eq!(board.0.borrow().wires, None);
    }
}

#[test]
fn a_bus_shows_its_parts_but_cannot_be_switched() {
    let mut node = Fake::new().restart();
    describe(&mut node, &[bus("parts", 5, 9)]);
    let picture = |node: &mut Node<Fake>, start| ask(node, Request::Picture { start });
    let none = Reply::Refused(Refusal::NoScreen);
    assert_eq!(picture(&mut node, 0), none);
    node.work();
    node.work();
    let Reply::Found(found) = ask(&mut node, Request::Search) else {
        panic!("the bus was not searched");
    };
    let found: Vec<_> = found
        .iter()
        .map(|part| (part.name.as_str(), part.certain, part.works))
        .collect();
    assert_eq!(
        found,
        [
            ("HTS221", true, true),
            ("BH1750", false, true),
            ("SSD1306", false, true)
        ]
    );
    let Reply::Measured(values) = ask(&mut node, Request::Measure(0x5F)) else {
        panic!("nothing was measured");
    };
    let values: Vec<_> = values
        .iter()
        .map(|value| (value.what.as_str(), value.unit.as_str(), value.thousandths))
        .collect();
    assert_eq!(
        values,
        [("temperature", "°C", 20_000), ("humidity", "%", 0)]
    );
    let missing = Reply::Refused(Refusal::NoSuchPart);
    assert_eq!(ask(&mut node, Request::Measure(0x44)), missing);
    let mut dots = Vec::new();
    for count in [512, 512, 0] {
        let Reply::Picture(part) = picture(&mut node, dots.len() as u16) else {
            panic!("no picture");
        };
        assert_eq!((part.address, part.width, part.height), (0x3C, 128, 64));
        assert_eq!(part.dots.len(), count);
        dots.extend(part.dots);
    }
    assert!(dots.iter().any(|byte| *byte != 0));
    assert!(matches!(
        picture(&mut node, u16::MAX),
        Reply::Picture(part) if part.dots.is_empty()
    ));
    let refused = Reply::Refused(Refusal::Bus);
    assert_eq!(switch(&mut node, "parts", true), refused);
    let read = Request::Read {
        name: name("parts"),
    };
    assert_eq!(ask(&mut node, read), refused);
}

#[test]
fn a_device_tells_how_its_parts_are_doing() {
    let board = Fake::new();
    let mut node = board.restart();
    let all = |node: &mut Node<Fake>| {
        let Reply::Health(all) = ask(node, Request::Health) else {
            panic!("the device does not say how its parts are doing");
        };
        all
    };
    assert!(all(&mut node).is_empty());
    describe(&mut node, &[bus("parts", 5, 9)]);
    for second in 10..13 {
        board.0.borrow_mut().milliseconds = second * 1000;
        node.work();
    }
    board.0.borrow_mut().milliseconds = 15_900;
    let health = all(&mut node);
    let sensor = health.iter().find(|one| one.address == 0x5F).unwrap();
    assert_eq!(sensor.name, "HTS221");
    assert_eq!((sensor.works, sensor.losses), (true, 0));
    assert_eq!((sensor.age, sensor.since), (Some(3), 4));
    let screen = health.iter().find(|one| one.address == 0x3C).unwrap();
    assert_eq!((screen.works, screen.age), (true, None));
}
