//! Several lines at the same time, each into its own network or all into one.

use super::*;
use crate::{
    Allowed, Sites,
    line::link_local,
    router::{MODELS, Router},
};
use core::net::Ipv4Addr;
use evolos_protocol::{Address, ConnectionEvent, FIRST_ACCEPTED, UNIT_PORT};
use smoltcp::socket::tcp;

const STEP: Duration = Duration::from_millis(50);
const A: Card = [2, 0, 0, 0, 0, 0xA];
const B: Card = [2, 0, 0, 0, 0, 0xB];
const CARDS: [Card; 2] = [A, B];
const SECOND: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
const EVERYBODY: Card = [0xFF; 6];

impl Network {
    /// Only one card, without a cable.
    pub(crate) fn single(address: Card, seed: u64) -> Network {
        let mut network = Network::new(Duration::ZERO);
        let state = card(0, address, false, 1000);
        network.set_card(id(0), &state, seed, Duration::ZERO);
        network
    }

    /// Of the only card.
    pub(crate) fn set_cable(&mut self, cable: bool, now: Duration) {
        let address = self.all[0].line.hardware_address();
        self.set_card(id(0), &card(0, address, cable, 1000), 1, now);
    }

    pub(crate) fn hear(&mut self, frame: Vec<u8>) {
        self.receive(id(0), frame);
    }

    pub(crate) fn frames(&mut self) -> Vec<Vec<u8>> {
        let frames = self.take_frames().into_iter();
        frames.map(|(_, frame)| frame).collect()
    }
}

fn id(card: u8) -> LineId {
    LineId { driver: 0, card }
}

fn card(card: u8, address: Card, cable: bool, speed: u32) -> CardState {
    CardState {
        card,
        vendor: 0x8086,
        device: 0x10D3,
        address,
        cable,
        speed: Some(speed),
    }
}

/// A PC with two cards. The first one is faster.
struct World {
    network: Network,
    routers: Vec<Router>,
    /// Which router each card leads to.
    leads_to: [usize; 2],
    speeds: [u32; 2],
    now: Duration,
    /// Every frame that the PC sent, with its card.
    sent: Vec<(u8, Vec<u8>)>,
}

impl World {
    fn new(routers: Vec<Router>, leads_to: [usize; 2]) -> World {
        let mut world = World {
            network: Network::new(Duration::ZERO),
            routers,
            leads_to,
            speeds: [1000, 100],
            now: Duration::ZERO,
            sent: Vec::new(),
        };
        world.cable(0, true);
        world.cable(1, true);
        world
    }

    fn two_networks() -> World {
        let given = Ipv4Addr::new(10, 0, 0, 50);
        let second = Router::new([2, 0, 0, 0, 0, 2], SECOND, given);
        World::new(vec![Router::default(), second], [0, 1])
    }

    /// Both cards lead to the same router.
    fn one_network() -> World {
        let mut router = Router::default();
        router.clients.insert(A, Ipv4Addr::new(192, 168, 1, 60));
        router.clients.insert(B, Ipv4Addr::new(192, 168, 1, 61));
        World::new(vec![router], [0, 0])
    }

    /// Two homes that use the same addresses.
    fn twins() -> World {
        let second = Router::new([2, 0, 0, 0, 0, 2], Router::ADDRESS, Router::GIVEN);
        World::new(vec![Router::default(), second], [0, 1])
    }

    fn online(mut self) -> World {
        self.seconds(10);
        assert_eq!(self.stages(), [NetworkStage::Online; 2]);
        self
    }

    fn cable(&mut self, number: u8, cable: bool) {
        let place = usize::from(number);
        let state = card(number, CARDS[place], cable, self.speeds[place]);
        let seed = 7 + u64::from(number);
        self.network.set_card(id(number), &state, seed, self.now);
    }

    /// Like cards that let everything through, on a wire that carries every
    /// frame to everybody.
    fn step(&mut self) {
        self.now += STEP;
        self.network.poll(self.now);
        for (LineId { card, .. }, frame) in self.network.take_frames() {
            let from = usize::from(card);
            assert_eq!(frame[6..12], CARDS[from], "not a frame of this card");
            for other in [0, 1] {
                if other != from && self.leads_to[other] == self.leads_to[from] {
                    self.network.receive(id(other as u8), frame.clone());
                }
            }
            self.routers[self.leads_to[from]].receive(frame.clone());
            self.sent.push((card, frame));
        }
        for place in 0..self.routers.len() {
            for frame in self.routers[place].poll(self.now) {
                self.arrive(place, &frame);
            }
        }
    }

    /// A frame arrives from the wire of this router.
    fn arrive(&mut self, router: usize, frame: &[u8]) {
        for card in [0, 1] {
            if self.leads_to[usize::from(card)] == router {
                self.network.receive(id(card), frame.to_vec());
            }
        }
    }

    fn seconds(&mut self, seconds: u64) {
        for _ in 0..seconds * 20 {
            self.step();
        }
    }

    /// What this PC sends while a frame arrives from the wire of this router.
    fn answers(&mut self, router: usize, frame: &[u8]) -> Vec<(u8, Vec<u8>)> {
        self.sent.clear();
        self.arrive(router, frame);
        self.seconds(3);
        core::mem::take(&mut self.sent)
    }

    fn stages(&self) -> Vec<NetworkStage> {
        let states = self.network.states(self.now).into_iter();
        states.map(|state| state.stage).collect()
    }

    fn preferred(&self) -> Card {
        let first = self.network.states(self.now).remove(0);
        first.hardware_address.unwrap()
    }

    fn address(&self, number: usize) -> Ipv4Addr {
        self.network.all[number].line.lease().unwrap().address.ip
    }

    fn events(&mut self, side: Side, seconds: u64) -> Vec<ConnectionEvent> {
        let mut events = Vec::new();
        for _ in 0..seconds * 20 {
            self.step();
            events.extend(self.network.take_events(side, 4));
        }
        events
    }

    /// Opens a connection into the internet and tells over which router it went.
    fn opens_internet(&mut self, number: u32) -> usize {
        let before = self.connections();
        self.network.open_internet(number, "github.com", self.now);
        let events = self.events(Side::Internet, 1);
        assert_eq!(events, [ConnectionEvent::Opened { id: number }]);
        let after = self.connections();
        let went = (0..before.len()).filter(|&place| after[place] > before[place]);
        let went: Vec<usize> = went.collect();
        assert_eq!(went.len(), 1, "{before:?} {after:?}");
        went[0]
    }

    fn connections(&self) -> Vec<usize> {
        let count = self.routers.iter().map(|router| router.connections);
        count.collect()
    }
}

fn opened(id: u32) -> [ConnectionEvent; 1] {
    [ConnectionEvent::Opened { id }]
}

fn closed(id: u32) -> [ConnectionEvent; 1] {
    [ConnectionEvent::Closed { id }]
}

fn frame(to: Card, kind: u16, content: &[u8]) -> Vec<u8> {
    const SOMEBODY: Card = [2, 0, 0, 0, 0, 0x77];
    let mut frame = [to, SOMEBODY].concat();
    frame.extend(kind.to_be_bytes());
    frame.extend(content);
    frame.resize(frame.len().max(60), 0);
    frame
}

fn question(of: Ipv4Addr, from: Ipv4Addr) -> Vec<u8> {
    let mut content = vec![0, 1, 8, 0, 6, 4, 0, 1, 2, 0, 0, 0, 0, 0x77];
    content.extend(from.octets());
    content.extend([0; 6]);
    content.extend(of.octets());
    frame(EVERYBODY, 0x0806, &content)
}

fn sum(parts: &[&[u8]]) -> [u8; 2] {
    let all = parts.concat();
    let words = all.chunks(2).map(|word| match word {
        [a, b] => u32::from(u16::from_be_bytes([*a, *b])),
        rest => u32::from(rest[0]) << 8,
    });
    let mut sum: u32 = words.sum();
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    (!(sum as u16)).to_be_bytes()
}

/// The question of `ping`, with a text that is easy to find.
fn ping(card: Card, from: Ipv4Addr, to: Ipv4Addr) -> Vec<u8> {
    let mut echo = [&[8, 0, 0, 0, 0, 1, 0, 1][..], MARK].concat();
    let check = sum(&[&echo]);
    echo[2..4].copy_from_slice(&check);
    let length = (20 + echo.len()) as u16;
    let mut head = vec![0x45, 0];
    head.extend(length.to_be_bytes());
    head.extend([0, 1, 0, 0, 64, 1, 0, 0]);
    head.extend(from.octets());
    head.extend(to.octets());
    let check = sum(&[&head]);
    head[10..12].copy_from_slice(&check);
    head.extend(echo);
    frame(card, 0x0800, &head)
}

const MARK: &[u8] = b"only for the first network";

fn has_mark(frame: &[u8]) -> bool {
    frame.windows(MARK.len()).any(|part| part == MARK)
}

#[test]
fn both_lines_work_at_the_same_time() {
    let mut world = World::two_networks().online();
    let states = world.network.states(world.now);
    let seen: Vec<_> = states
        .iter()
        .map(|one| (one.hardware_address, one.router, one.speed))
        .collect();
    let expected = [
        (Some(A), Some(Router::ADDRESS), Some(1000)),
        (Some(B), Some(SECOND), Some(100)),
    ];
    assert_eq!(seen, expected, "the faster one comes first");

    // Each server at home is reached on its own line, the internet on the best.
    let mut allowed = Allowed::default();
    for (number, router) in [(1, Router::ADDRESS), (2, SECOND)] {
        let server = SocketAddrV4::new(router, MODELS.port());
        allowed.add(server);
        let before = world.connections();
        world.network.open(number, server, &allowed, world.now);
        assert_eq!(world.events(Side::Home, 1), opened(number));
        let mut expected = before;
        expected[number as usize - 1] += 1;
        assert_eq!(world.connections(), expected);
    }
    assert_eq!(world.opens_internet(1), 0);

    // Both carry data at the same time.
    for number in [1, 2] {
        world.network.send(Side::Home, number, vec![number as u8]);
    }
    let mut events = world.events(Side::Home, 1);
    events.sort_by_key(|event| format!("{event:?}"));
    let data = [1, 2].map(|id| ConnectionEvent::Data {
        id,
        data: vec![id as u8],
    });
    assert_eq!(events, data);
}

#[test]
fn nothing_is_passed_on_from_one_line_to_the_other() {
    let mut world = World::two_networks().online();
    world.seconds(60);
    let (own, other) = (world.address(0), world.address(1));
    let somebody = Ipv4Addr::new(192, 168, 1, 9);
    // The neighbour asks first, so that an answer needs no question.
    world.answers(0, &question(own, somebody));

    let echo = world.answers(0, &ping(A, somebody, own));
    assert_eq!(echo.len(), 1, "the own address answers");
    assert!(echo[0].0 == 0 && has_mark(&echo[0].1));
    for (to, target) in [
        (A, other),
        (A, SECOND),
        (A, Ipv4Addr::new(10, 0, 0, 9)),
        (A, Ipv4Addr::new(203, 0, 113, 7)),
        (B, other),
        (B, SECOND),
        (EVERYBODY, other),
        (EVERYBODY, Ipv4Addr::new(10, 0, 0, 255)),
        (EVERYBODY, Ipv4Addr::BROADCAST),
    ] {
        let sent = world.answers(0, &ping(to, somebody, target));
        let is_on_other = sent.iter().any(|(card, _)| *card == 1);
        assert!(!is_on_other, "{to:?} {target}: {sent:?}");
        let is_answered = sent.iter().any(|(_, frame)| has_mark(frame));
        let is_for_all = target == Ipv4Addr::BROADCAST;
        assert!(is_for_all || !is_answered, "{to:?} {target}: {sent:?}");
    }
    // Frames that are no packets, such as those of switches.
    for kind in [0x88CC, 0x8100, 0x0026, 0x86DD] {
        for to in [EVERYBODY, B, [1, 0x80, 0xC2, 0, 0, 0]] {
            assert_eq!(world.answers(0, &frame(to, kind, MARK)), []);
        }
    }
}

#[test]
fn only_the_line_with_the_address_answers_for_it() {
    let somebody = Ipv4Addr::new(192, 168, 1, 9);
    let answer_of = |(card, frame): &(u8, Vec<u8>)| {
        let is_answer = frame[12..14] == [8, 6] && frame[21] == 2;
        is_answer.then(|| (*card, frame[22..28].to_vec()))
    };
    // In one network, both cards hear the question.
    let mut world = World::one_network().online();
    for number in [0, 1] {
        let own = world.address(number);
        let sent = world.answers(0, &question(own, somebody));
        let answers: Vec<_> = sent.iter().filter_map(answer_of).collect();
        assert_eq!(answers, [(number as u8, CARDS[number].to_vec())]);
    }
    // In two, the address of the other line is nobody.
    let mut world = World::two_networks().online();
    let other = world.address(1);
    assert_eq!(world.answers(0, &question(other, somebody)), []);
}

#[test]
fn with_ipv6_only_the_right_line_answers() {
    let mut world = World::one_network().online();
    for number in [0, 1] {
        let to = SocketAddr::new(link_local(CARDS[number]).into(), 1);
        let router = &mut world.routers[0];
        let socket = router.sockets.get_mut::<tcp::Socket>(router.device);
        socket.abort();
        let context = router.interface.context();
        socket.connect(context, to, 50000 + number as u16).unwrap();
        world.sent.clear();
        world.seconds(2);
        const ADVERTISEMENT: u8 = 136;
        let is_answer =
            |frame: &Vec<u8>| frame[12..14] == [0x86, 0xDD] && frame[54] == ADVERTISEMENT;
        let answers = world.sent.iter().filter(|(_, frame)| is_answer(frame));
        let cards: Vec<u8> = answers.map(|(card, _)| *card).collect();
        assert_eq!(cards, [number as u8]);
    }
}

fn unit() -> Announcement {
    Announcement {
        id: [7; 16],
        name: "Our home".into(),
        number: 3,
    }
}

fn is_about_units(frame: &[u8]) -> bool {
    let port = 5353u16.to_be_bytes();
    frame.get(36..38) == Some(&port[..]) || frame.get(56..58) == Some(&port[..])
}

#[test]
fn what_units_say_stays_on_its_line() {
    let mut world = World::two_networks().online();
    world.network.announce(Some(unit()), world.now);
    world.seconds(5);
    let told: Vec<u8> = world.sent.iter().map(|(card, _)| *card).collect();
    assert!(told.contains(&0) && told.contains(&1), "both hear of it");

    // Another PC asks in the first network.
    let mut other = Network::single([2, 0, 0, 0, 0, 0xC], 5);
    let address = Address {
        ip: Ipv4Addr::new(192, 168, 1, 70),
        prefix: 24,
    };
    let fixed = Addressing::Fixed {
        address,
        router: None,
        names: None,
    };
    other.set(fixed, None, world.now);
    other.set_cable(true, world.now);
    other.poll(world.now);
    other.find_units(world.now);
    world.sent.clear();
    let mut found = Vec::new();
    for _ in 0..80 {
        world.step();
        other.poll(world.now);
        for frame in other.frames() {
            world.arrive(0, &frame);
        }
        for (_, frame) in world.sent.iter().filter(|(card, _)| *card == 0) {
            other.hear(frame.clone());
        }
        let is_on_other = |(card, frame): &(u8, Vec<u8>)| *card == 1 && is_about_units(frame);
        assert!(!world.sent.iter().any(is_on_other), "an echo");
        world.sent.clear();
        found.extend(other.take_unit_events(9));
    }
    let own = SocketAddr::new(world.address(0).into(), UNIT_PORT);
    let is_own = |event: &UnitConnectionEvent| matches!(event, UnitConnectionEvent::Found { at, .. } if *at == own);
    assert!(found.iter().any(is_own), "{found:?}");
}

#[test]
fn both_lines_in_one_network_do_not_find_themselves() {
    let mut world = World::one_network().online();
    world.network.announce(Some(unit()), world.now);
    world.network.find_units(world.now);
    world.seconds(4);
    let events = world.network.take_unit_events(usize::MAX);
    assert_eq!(events, [UnitConnectionEvent::Searched], "one end for both");
    // They do not start to talk to each other either.
    world.sent.clear();
    world.seconds(60);
    assert_eq!(world.sent, []);
}

#[test]
fn an_answer_takes_the_line_of_the_question() {
    let mut world = World::one_network().online();
    world.network.announce(Some(unit()), world.now);
    world.seconds(3);
    // The slower line is not the preferred one.
    for number in [1, 0] {
        let to = SocketAddr::new(world.address(number).into(), UNIT_PORT);
        let router = &mut world.routers[0];
        let socket = router.sockets.get_mut::<tcp::Socket>(router.device);
        socket.abort();
        let context = router.interface.context();
        socket.connect(context, to, 50000 + number as u16).unwrap();
        world.seconds(1);
        world.sent.clear();
        let events = world.network.take_events(Side::Units, 9);
        let accepted = events.iter().find_map(|event| match event {
            ConnectionEvent::Opened { id } => Some(*id),
            _ => None,
        });
        let accepted = accepted.expect("somebody connected");
        assert!(accepted >= FIRST_ACCEPTED);
        world.network.send(Side::Units, accepted, MARK.to_vec());
        world.seconds(1);
        let answers = world.sent.iter().filter(|(_, frame)| has_mark(frame));
        let cards: Vec<u8> = answers.map(|(card, _)| *card).collect();
        assert_eq!(cards, [number as u8]);
    }
}

#[test]
fn a_line_without_internet_is_not_asked_for_it() {
    let mut world = World::two_networks();
    world.routers[0].answer = Ipv4Addr::new(9, 9, 9, 9);
    world.routers[0].addresses.clear();
    world.seconds(12);
    let stages = [NetworkStage::Online, NetworkStage::NoInternet];
    assert_eq!(world.stages(), stages, "the slower one is preferred");
    assert_eq!(world.preferred(), B);
    assert!(world.network.is_online());
    assert_eq!(world.opens_internet(1), 1);
    // At home, it is still used.
    let mut allowed = Allowed::default();
    allowed.add(MODELS);
    world.network.open(1, MODELS, &allowed, world.now);
    assert_eq!(world.events(Side::Home, 1), opened(1));
    // The internet is back, but the open connection stays.
    world.routers[0].answer = crate::router::INTERNET;
    world.seconds(120);
    assert_eq!(world.preferred(), A);
    assert_eq!(world.network.take_events(Side::Internet, 9), []);
    assert_eq!(world.opens_internet(2), 0);
}

#[test]
fn a_pulled_cable_moves_only_what_was_there() {
    let mut world = World::two_networks().online();
    assert_eq!(world.opens_internet(1), 0);
    let mut allowed = Allowed::default();
    let second = SocketAddrV4::new(SECOND, MODELS.port());
    allowed.add(second);
    world.network.open(1, second, &allowed, world.now);
    assert_eq!(world.events(Side::Home, 1), opened(1));

    world.cable(0, false);
    assert_eq!(
        world.preferred(),
        B,
        "nobody hears that the network is gone"
    );
    let events = world.network.take_events(Side::Internet, 9);
    assert_eq!(events, closed(1), "without a timeout");
    assert_eq!(world.opens_internet(2), 1, "at once");
    let stages = [NetworkStage::Online, NetworkStage::NoCable];
    assert_eq!(world.stages(), stages);

    world.cable(0, true);
    world.seconds(5);
    assert_eq!(world.stages(), [NetworkStage::Online; 2]);
    assert_eq!(world.opens_internet(3), 1, "it has to stay for a while");
    world.seconds(15);
    assert_eq!(world.opens_internet(4), 0, "and is preferred again");
    world.network.send(Side::Home, 1, b"still here".to_vec());
    let data = b"still here".to_vec();
    let events = world.events(Side::Home, 1);
    assert_eq!(events, [ConnectionEvent::Data { id: 1, data }]);
    assert_eq!(world.events(Side::Internet, 1), []);
}

/// A restart from far away keeps the password of the Wi-Fi only if this says no.
#[test]
fn a_cable_counts_only_with_a_network_and_never_a_radio() {
    let radio = NetworkCard {
        vendor: 0x8086,
        device: 0x10D3,
        wireless: true,
        has_driver: true,
    };
    for wireless in [true, false] {
        let mut world = World::one_network();
        world.network = Network::new(Duration::ZERO);
        world
            .network
            .set_cards(vec![NetworkCard { wireless, ..radio }]);
        world.cable(0, true);
        assert!(!world.network.has_cable(), "it has no address yet");
        world.seconds(10);
        assert_eq!(world.stages(), [NetworkStage::Online]);
        assert_eq!(world.network.has_cable(), !wireless);
        world.cable(0, false);
        assert!(!world.network.has_cable());
    }
}

#[test]
fn a_line_that_comes_and_goes_disturbs_nobody() {
    let mut world = World::two_networks().online();
    world.cable(0, false);
    assert_eq!(world.opens_internet(1), 1);
    for round in 0..40 {
        world.cable(0, round % 2 == 0);
        world.seconds(6);
        assert_eq!(world.preferred(), B, "{round}");
    }
    assert_eq!(world.events(Side::Internet, 1), []);
}

#[test]
fn a_silent_line_is_noticed_and_left() {
    let mut world = World::two_networks().online();
    assert_eq!(world.opens_internet(1), 0);
    world.routers[0].is_on = false;
    world.network.open_internet(2, "github.com", world.now);
    world.network.send(Side::Internet, 2, b"hello".to_vec());
    let events = world.events(Side::Internet, 11);
    // The new one goes on with the other line and keeps its number.
    let second = ConnectionEvent::Opened { id: 2 };
    assert!(events.contains(&second), "{events:?}");
    let router = &mut world.routers[1];
    let server = router.sockets.get_mut::<tcp::Socket>(router.server);
    let received = server.recv(|data| (data.len(), data.to_vec())).unwrap();
    assert_eq!(received, b"hello", "what was sent early is not lost");
    server.abort();
    // The old one ends long before its timeout.
    let more = world.events(Side::Internet, 5);
    let is_over = [events, more].concat().contains(&closed(1)[0]);
    assert!(is_over);
    let stages = [NetworkStage::Online, NetworkStage::RouterSilent];
    assert_eq!(world.stages(), stages);
    assert_eq!(world.opens_internet(3), 1, "at once from now on");
}

#[test]
fn a_server_that_is_down_does_not_shake_the_lines() {
    let mut world = World::two_networks().online();
    let mut sites = Sites::default();
    sites.add("evolos.example".into());
    for router in &mut world.routers {
        let nobody = Ipv4Addr::new(9, 9, 9, 9);
        router.addresses.insert("evolos.example".into(), nobody);
    }
    world.sent.clear();
    let mut moves = 0;
    for number in 0..10 {
        world
            .network
            .open_site(number, "evolos.example", &sites, world.now);
        assert_eq!(world.events(Side::Sites, 25), closed(number));
        moves += usize::from(world.preferred() != A);
    }
    assert_eq!(moves, 0);
    assert_eq!(world.stages(), [NetworkStage::Online; 2]);
    // Checked again, but not for every attempt.
    let server = crate::router::INTERNET.octets();
    let checks = world.sent.iter().filter(|(_, frame)| {
        const SYN: u8 = 2;
        frame[30..34] == server && frame[47] == SYN
    });
    let checks = checks.count();
    assert!((1..=20).contains(&checks), "{checks}");
}

#[test]
fn the_same_addresses_in_two_homes_are_kept_apart() {
    let mut world = World::twins().online();
    assert_eq!(world.address(0), world.address(1));
    let mut allowed = Allowed::default();
    allowed.add(MODELS);
    // Only the second home has the server that was found there.
    world.cable(0, false);
    world.network.open(1, MODELS, &allowed, world.now);
    assert_eq!(world.events(Side::Home, 1), opened(1));
    world.cable(0, true);
    world.seconds(20);
    assert_eq!(world.preferred(), A);
    let before = world.connections();
    world.network.open(2, MODELS, &allowed, world.now);
    // It takes one connection at a time, so this one is refused, but the
    // server with the same address in the first home is not asked.
    let events = world.events(Side::Home, 1);
    assert_eq!(world.connections()[0], before[0], "{events:?}");
    assert!(world.connections()[1] > before[1]);
}

#[test]
fn a_search_covers_all_lines_and_ends_once() {
    let mut world = World::two_networks().online();
    world.network.search(world.now);
    let mut events = world.events(Side::Home, 15);
    assert_eq!(events.pop(), Some(ConnectionEvent::Searched));
    events.sort_by_key(|event| format!("{event:?}"));
    let second = SocketAddrV4::new(SECOND, MODELS.port());
    let found = [second, MODELS].map(ConnectionEvent::Found);
    assert_eq!(events, found);

    let mut world = World::twins().online();
    world.network.search(world.now);
    let expected = [ConnectionEvent::Found(MODELS), ConnectionEvent::Searched];
    assert_eq!(world.events(Side::Home, 15), expected, "once, not twice");
    // A line that goes away does not keep the others waiting.
    world.network.search(world.now);
    world.seconds(1);
    world.network.remove_driver(0, world.now);
    let events = world.network.take_events(Side::Home, 9);
    assert_eq!(events.last(), Some(&ConnectionEvent::Searched));
}

#[test]
fn limits_count_for_all_lines_together() {
    let mut world = World::two_networks().online();
    let mut allowed = Allowed::default();
    let second = SocketAddrV4::new(SECOND, MODELS.port());
    allowed.add(MODELS);
    allowed.add(second);
    for number in 0..100 {
        let server = [MODELS, second][number as usize % 2];
        world.network.open(number, server, &allowed, world.now);
    }
    let refused = world.network.take_events(Side::Home, 1000);
    assert_eq!(refused.len(), 92);
    // Nothing waits without end for a server that is not there yet.
    for _ in 0..1000 {
        world.network.send(Side::Home, 0, vec![0; 512]);
    }
    let events = world.network.take_events(Side::Home, 1000);
    assert_eq!(events, closed(0));
    assert!(world.network.places.len() <= 64);
}

#[test]
fn only_one_line_gets_a_fixed_address() {
    let fixed = Addressing::Fixed {
        address: Address {
            ip: Ipv4Addr::new(192, 168, 1, 77),
            prefix: 24,
        },
        router: Some(Router::ADDRESS),
        names: Some(Router::ADDRESS),
    };
    let automatic = |world: &World| {
        let mut states = world.network.states(world.now);
        states.sort_by_key(|state| state.hardware_address);
        let automatic = states.iter().map(|state| state.automatic);
        automatic.collect::<Vec<bool>>()
    };
    for (card, expected) in [(None, [false, true]), (Some(B), [true, false])] {
        let mut world = World::one_network().online();
        world.network.set(fixed, card, world.now);
        assert_eq!(automatic(&world), expected);
        world.seconds(10);
        assert_eq!(world.stages(), [NetworkStage::Online; 2]);
        assert_ne!(world.address(0), world.address(1));
        // It stays with its card.
        world.cable(0, false);
        world.cable(1, false);
        world.cable(1, true);
        assert_eq!(automatic(&world), expected);
    }
    // The card is not there, so nobody gets it.
    let mut world = World::one_network().online();
    world.network.set(fixed, Some([9; 6]), world.now);
    assert_eq!(automatic(&world), [true, true]);
    // Without a wish, a card with a cable is the right one.
    let mut world = World::one_network();
    world.cable(0, false);
    world.network.set(fixed, None, world.now);
    assert_eq!(automatic(&world), [true, false]);
    // The line that did not change goes on.
    let mut world = World::two_networks().online();
    assert_eq!(world.opens_internet(1), 0);
    world.network.set(fixed, Some(B), world.now);
    assert_eq!(world.events(Side::Internet, 2), []);
}

#[test]
fn a_card_that_fails_leaves_the_others_alone() {
    let mut world = World::two_networks().online();
    world.network.open_internet(1, "github.com", world.now);
    world.network.fail(id(0), None, "does not\nreset");
    // Not open yet, so the other line takes over.
    assert_eq!(world.events(Side::Internet, 2), opened(1));
    assert_eq!(world.connections()[0], 1, "only the check");
    let states = world.network.states(world.now);
    let stages = [NetworkStage::Online, NetworkStage::NoDriver];
    assert_eq!(world.stages(), stages);
    assert_eq!(states[1].problem.as_deref(), Some("does notreset"));

    // The reason stays until the driver is back.
    world.network.remove_driver(0, world.now);
    assert_eq!(world.stages(), [NetworkStage::NoDriver]);
    assert_eq!(world.events(Side::Internet, 1), closed(1));
    let state = card(0, A, true, 1000);
    let again = LineId { driver: 1, card: 0 };
    world.network.set_card(again, &state, 1, world.now);
    assert_eq!(world.stages(), [NetworkStage::Asking]);

    // A card that never worked has a reason as well.
    let other = LineId { driver: 2, card: 0 };
    let unknown = Some((1, 2));
    world.network.fail(other, unknown, "has no memory");
    let stages = [NetworkStage::Asking, NetworkStage::NoDriver];
    assert_eq!(world.stages(), stages);
}

#[test]
fn two_cards_with_one_address_are_not_used_together() {
    let mut world = World::one_network().online();
    let twin = LineId { driver: 1, card: 0 };
    let state = card(0, A, true, 1000);
    world.network.set_card(twin, &state, 1, world.now);
    let lines = world.network.all.iter().map(|one| one.id);
    assert_eq!(lines.collect::<Vec<_>>(), [id(1), twin]);
    let problem = world.network.states(world.now).remove(2).problem;
    let problem = problem.unwrap();
    assert_eq!(problem, "has the same hardware address as another card");
}

#[test]
fn without_a_line_everybody_gets_an_answer() {
    let mut network = Network::new(Duration::ZERO);
    let stage = |network: &Network, seconds| {
        let states = network.states(Duration::from_secs(seconds));
        assert_eq!(states.len(), 1);
        states[0].stage
    };
    assert_eq!(stage(&network, 0), NetworkStage::NoCard);
    network.set_cards(vec![NetworkCard {
        vendor: 1,
        device: 2,
        wireless: false,
        has_driver: true,
    }]);
    assert_eq!(stage(&network, 0), NetworkStage::Starting);
    assert_eq!(stage(&network, 60), NetworkStage::NoDriver);

    let now = Duration::ZERO;
    let mut allowed = Allowed::default();
    allowed.add(MODELS);
    network.open(1, MODELS, &allowed, now);
    assert_eq!(network.take_events(Side::Home, 9), closed(1));
    network.open_internet(1, "github.com", now);
    let offline = [ConnectionEvent::Offline { id: 1 }];
    assert_eq!(network.take_events(Side::Internet, 9), offline);
    network.search(now);
    let searched = [ConnectionEvent::Searched];
    assert_eq!(network.take_events(Side::Home, 9), searched);
    network.find_units(now);
    let searched = [UnitConnectionEvent::Searched];
    assert_eq!(network.take_unit_events(9), searched);
    network.poll(now);
    assert_eq!(network.time_to_wait(now), IDLE);
}

#[test]
fn more_cards_than_lines_do_no_harm() {
    let mut network = Network::new(Duration::ZERO);
    for number in 0..50 {
        let line = LineId {
            driver: u32::from(number),
            card: number,
        };
        let state = card(number, [2, 0, 0, 0, 1, number], true, 10);
        network.set_card(line, &state, 1, Duration::ZERO);
        network.fail(line, Some((number.into(), 1)), "is broken");
        network.set_card(line, &state, 1, Duration::ZERO);
        network.poll(Duration::ZERO);
    }
    assert_eq!(network.all.len(), MAX_LINES);
    assert_eq!(network.states(Duration::ZERO).len(), MAX_LINES);
    let mut numbers: Vec<u8> = network.all.iter().map(|one| one.number).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, [0, 1, 2, 3]);
    assert!(network.faults.len() <= MAX_LINES);
}

/// Another EvolOS with an address of IPv6 only, beside one of the routers.
fn neighbour(world: &World) -> Network {
    let mut other = Network::single([2, 0, 0, 0, 0, 0xC], 5);
    other.set_cable(true, world.now);
    other
}

/// Lets time pass for both. The other one is beside this router.
fn together(world: &mut World, other: &mut Network, router: usize, seconds: u64) {
    for _ in 0..seconds * 20 {
        world.step();
        other.poll(world.now);
        for frame in other.frames() {
            world.arrive(router, &frame);
        }
        for (card, frame) in core::mem::take(&mut world.sent) {
            if world.leads_to[usize::from(card)] == router {
                other.hear(frame);
            }
        }
    }
}

/// An address that is only valid inside a network says nothing about which one.
#[test]
fn whoever_called_is_called_back_on_the_same_line() {
    for router in [0, 1] {
        let mut world = World::two_networks().online();
        world.network.listen(true);
        let mut other = neighbour(&world);
        other.listen(true);
        let at = |card| SocketAddr::new(link_local(card).into(), UNIT_PORT);
        other.open_unit(1, at(CARDS[router]), world.now);
        together(&mut world, &mut other, router, 1);
        let place = at([2, 0, 0, 0, 0, 0xC]);
        let events = world.network.take_unit_events(usize::MAX);
        let Some(UnitConnectionEvent::CameFrom { id, at }) = events.first() else {
            panic!("{events:?}");
        };
        assert_eq!(*at, place.ip());
        let is_open = UnitConnectionEvent::Connection(ConnectionEvent::Opened { id: *id });
        assert_eq!(events[1..], [is_open]);

        world.network.open_unit(2, place, world.now);
        // Too short for a try on the other line before.
        together(&mut world, &mut other, router, 1);
        let events = world.network.take_unit_events(usize::MAX);
        let is_open = UnitConnectionEvent::Connection(ConnectionEvent::Opened { id: 2 });
        assert_eq!(events, [is_open]);
    }
}

#[test]
fn a_new_line_listens_like_the_others_until_nobody_wants_it() {
    for ends in [false, true] {
        let mut world = World::two_networks().online();
        world.network.listen(true);
        if ends {
            world.network.disconnect(Side::Units);
        }
        // The card gets another driver.
        world.network.remove(id(1));
        world.cable(1, true);
        world.seconds(1);
        let mut other = neighbour(&world);
        for (number, router) in [(1, 0), (2, 1)] {
            let at = SocketAddr::new(link_local(CARDS[router]).into(), UNIT_PORT);
            other.open_unit(number, at, world.now);
            together(&mut world, &mut other, router, 1);
            let expected = if ends { closed(number) } else { opened(number) };
            let events = other.take_events(Side::Units, usize::MAX);
            assert_eq!(events, expected, "line {router}, ends: {ends}");
        }
    }
}
