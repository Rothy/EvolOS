//! A line in a small home network.

use super::*;
use crate::{
    Allowed, Sites,
    lines::Network,
    router::{INTERNET, MODELS, Router, TIMES},
};
use alloc::collections::BTreeSet;
use evolos_protocol::{MAX_TEXT, TIME_SERVERS};
use smoltcp::{
    socket::{tcp, udp},
    wire::{IpAddress, IpEndpoint},
};

const OWN: [u8; 6] = [0x52, 0x54, 0, 0x12, 0x34, 0x56];
const STEP: Duration = Duration::from_millis(50);

struct Home {
    network: Network,
    router: Router,
    now: Duration,
    seen: Vec<NetworkStage>,
}

impl Home {
    fn new(router: Router) -> Home {
        let mut network = Network::single(OWN, 42);
        network.set_cable(true, Duration::ZERO);
        Home {
            network,
            router,
            now: Duration::ZERO,
            seen: Vec::new(),
        }
    }

    fn pass(&mut self, time: Duration) {
        let end = self.now + time;
        while self.now < end {
            self.now += STEP;
            self.network.poll(self.now);
            for frame in self.network.frames() {
                self.router.receive(frame);
            }
            for frame in self.router.poll(self.now) {
                self.network.hear(frame);
            }
            let stage = self.state().stage;
            if self.seen.last() != Some(&stage) {
                self.seen.push(stage);
            }
        }
    }

    fn seconds(&mut self, seconds: u64) -> NetworkStage {
        self.pass(Duration::from_secs(seconds));
        self.state().stage
    }

    fn state(&self) -> NetworkState {
        self.network.states(self.now).remove(0)
    }
}

fn fixed(ip: [u8; 4], router: Option<[u8; 4]>, names: Option<[u8; 4]>) -> Addressing {
    Addressing::Fixed {
        address: Address {
            ip: ip.into(),
            prefix: 24,
        },
        router: router.map(Into::into),
        names: names.map(Into::into),
    }
}

#[test]
fn a_normal_home_is_online_by_itself() {
    let mut home = Home::new(Router::default());
    assert_eq!(home.seconds(10), NetworkStage::Online);
    assert_eq!(
        home.seen,
        [
            NetworkStage::Asking,
            NetworkStage::Checking,
            NetworkStage::Online
        ]
    );
    let state = home.state();
    assert!(state.automatic);
    assert_eq!(state.hardware_address, Some(OWN));
    let address = state.address.unwrap();
    assert_eq!((address.ip, address.prefix), (Router::GIVEN, 24));
    assert_eq!(state.router, Some(Router::ADDRESS));
    assert_eq!(state.names, Some(Router::ADDRESS));
}

#[test]
fn an_online_network_is_left_alone() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    let connections = home.router.connections;
    assert_eq!(connections, 1);
    assert_eq!(home.seconds(600), NetworkStage::Online);
    assert_eq!(home.router.connections, connections);
    home.network.check(home.now);
    assert_eq!(home.state().stage, NetworkStage::Checking);
    assert_eq!(home.seconds(5), NetworkStage::Online);
    assert_eq!(home.router.connections, connections + 1);
}

#[test]
fn without_dhcp_a_person_can_set_the_address() {
    let mut home = Home::new(Router {
        assigns: false,
        ..Router::default()
    });
    assert_eq!(home.seconds(5), NetworkStage::Asking);
    assert_eq!(home.seconds(10), NetworkStage::NoAddress);
    let router = Router::ADDRESS.octets();
    home.network.set(
        fixed([192, 168, 1, 77], Some(router), Some(router)),
        None,
        home.now,
    );
    assert_eq!(home.seconds(5), NetworkStage::Online);
    assert!(!home.state().automatic);
    assert_eq!(
        home.state().address.unwrap().ip,
        Ipv4Addr::new(192, 168, 1, 77)
    );

    home.network.set(Addressing::Automatic, None, home.now);
    assert_eq!(home.state().address, None);
    assert_eq!(home.seconds(20), NetworkStage::NoAddress);
    home.router.assigns = true;
    assert_eq!(home.seconds(20), NetworkStage::Online, "keeps trying");
}

#[test]
fn unusable_settings_change_nothing() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    let before = home.state();
    home.network
        .set(fixed([192, 168, 1, 255], None, None), None, home.now);
    home.network.set(
        fixed([192, 168, 1, 5], Some([10, 0, 0, 1]), None),
        None,
        home.now,
    );
    assert_eq!(home.state(), before);
}

#[test]
fn a_new_cable_starts_over() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    home.network.set_cable(false, home.now);
    assert_eq!(home.seconds(1), NetworkStage::NoCable);
    assert_eq!(home.state().address, None);
    assert_eq!(home.network.frames(), Vec::<Vec<u8>>::new());
    home.network.set_cable(true, home.now);
    assert_eq!(home.state().stage, NetworkStage::Asking);
    assert_eq!(home.seconds(10), NetworkStage::Online);
}

#[test]
fn a_fixed_address_survives_the_cable() {
    let mut home = Home::new(Router::default());
    let router = Router::ADDRESS.octets();
    let settings = fixed([192, 168, 1, 77], Some(router), Some(router));
    home.network.set(settings, None, home.now);
    home.network.set_cable(false, home.now);
    home.network.set_cable(true, home.now);
    assert_eq!(home.seconds(5), NetworkStage::Online);
    assert!(!home.state().automatic);
}

#[test]
fn every_gap_on_the_way_has_a_name() {
    let router = Router::ADDRESS.octets();
    let mut home = Home::new(Router::default());
    home.network
        .set(fixed([192, 168, 1, 77], None, None), None, home.now);
    assert_eq!(home.seconds(2), NetworkStage::NoRouter);
    home.network.set(
        fixed([192, 168, 1, 77], Some([192, 168, 1, 9]), None),
        None,
        home.now,
    );
    assert_eq!(home.seconds(5), NetworkStage::RouterSilent);
    home.network
        .set(fixed([192, 168, 1, 77], Some(router), None), None, home.now);
    assert_eq!(home.seconds(2), NetworkStage::NamesFail);
    home.network.set(
        fixed([192, 168, 1, 77], Some(router), Some([192, 168, 1, 9])),
        None,
        home.now,
    );
    assert_eq!(home.seconds(10), NetworkStage::NamesFail);

    let mut home = Home::new(Router {
        knows_names: false,
        ..Router::default()
    });
    assert_eq!(home.seconds(10), NetworkStage::NamesFail);
    for address in [Ipv4Addr::new(9, 9, 9, 9), Router::ADDRESS] {
        let mut home = Home::new(Router {
            answer: address,
            ..Router::default()
        });
        assert_eq!(home.seconds(12), NetworkStage::NoInternet);
    }
}

#[test]
fn it_notices_when_the_internet_is_back() {
    let mut home = Home::new(Router {
        answer: Ipv4Addr::new(9, 9, 9, 9),
        ..Router::default()
    });
    assert_eq!(home.seconds(60), NetworkStage::NoInternet);
    let expected = [
        NetworkStage::Asking,
        NetworkStage::Checking,
        NetworkStage::NoInternet,
    ];
    assert_eq!(home.seen, expected, "without flickering");
    home.router.answer = INTERNET;
    assert_eq!(home.seconds(120), NetworkStage::Online);
}

#[test]
fn unusable_offers_are_not_taken() {
    let mut home = Home::new(Router {
        given: Ipv4Addr::new(192, 168, 1, 255),
        ..Router::default()
    });
    assert_eq!(home.seconds(20), NetworkStage::NoAddress);
    assert_eq!(home.state().address, None);
}

fn device_events(home: &mut Home, seconds: u64) -> Vec<ConnectionEvent> {
    let mut events = Vec::new();
    for _ in 0..seconds * 20 {
        home.pass(STEP);
        events.extend(home.network.take_events(Side::Devices, 4));
    }
    events
}

const DEVICE: SocketAddr =
    SocketAddr::new(core::net::IpAddr::V6(Router::DEVICE), evolos_device::PORT);

#[test]
fn the_own_address_comes_from_the_card() {
    assert_eq!(
        link_local(OWN),
        "fe80::5054:ff:fe12:3456".parse::<Ipv6Addr>().unwrap()
    );
}

#[test]
fn a_device_needs_no_router_that_assigns_addresses() {
    let mut home = Home::new(Router {
        assigns: false,
        ..Router::default()
    });
    home.network.open_device(1, DEVICE, home.now);
    let opened = [ConnectionEvent::Opened { id: 1 }];
    assert_eq!(device_events(&mut home, 1), opened);
    assert_eq!(home.state().address, None);

    // It is not lost when an address comes and changes.
    home.router.assigns = true;
    assert_eq!(home.seconds(20), NetworkStage::Online);
    let settings = fixed([192, 168, 1, 77], None, None);
    home.network.set(settings, None, home.now);
    assert_eq!(device_events(&mut home, 5), []);

    home.network.set_cable(false, home.now);
    let closed = [ConnectionEvent::Closed { id: 1 }];
    assert_eq!(device_events(&mut home, 1), closed);
    home.network.open_device(2, DEVICE, home.now);
    let offline = [ConnectionEvent::Offline { id: 2 }];
    assert_eq!(device_events(&mut home, 1), offline);
}

#[test]
fn a_connection_with_ipv4_ends_with_its_address() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    let device = SocketAddr::new(Router::ADDRESS.into(), evolos_device::PORT);
    home.network.open_device(1, device, home.now);
    let opened = [ConnectionEvent::Opened { id: 1 }];
    assert_eq!(device_events(&mut home, 1), opened);
    let settings = fixed([192, 168, 1, 77], None, None);
    home.network.set(settings, None, home.now);
    let closed = [ConnectionEvent::Closed { id: 1 }];
    assert_eq!(device_events(&mut home, 1), closed);
}

#[test]
fn others_find_this_pc_with_ipv6() {
    // The question goes to a group of addresses, as from every device that
    // has not talked to this PC yet.
    let mut home = Home::new(Router::default());
    home.seconds(1);
    let own = SocketAddr::new(link_local(OWN).into(), 1);
    let Router {
        sockets,
        interface,
        device,
        ..
    } = &mut home.router;
    let socket = sockets.get_mut::<tcp::Socket>(*device);
    socket.abort();
    socket.connect(interface.context(), own, 50000).unwrap();
    home.seconds(1);
    // Refused, so the question got an answer.
    let device = home.router.device;
    let socket = home.router.sockets.get_mut::<tcp::Socket>(device);
    assert_ne!(socket.state(), tcp::State::SynSent);
}

/// Waits for messages about connections, as a cell does.
fn events(home: &mut Home, seconds: u64) -> Vec<ConnectionEvent> {
    let mut events = Vec::new();
    for _ in 0..seconds * 20 {
        home.pass(STEP);
        events.extend(home.network.take_events(Side::Home, 4));
    }
    events
}

fn all_data(events: &[ConnectionEvent], wanted: u32) -> Vec<u8> {
    let parts = events.iter().filter_map(|event| match event {
        ConnectionEvent::Data { id, data } if *id == wanted => Some(data.clone()),
        _ => None,
    });
    parts.flatten().collect()
}

fn connected() -> (Home, Allowed) {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    let mut allowed = Allowed::default();
    allowed.add(MODELS);
    home.network.open(1, MODELS, &allowed, home.now);
    let events = events(&mut home, 1);
    assert_eq!(events, [ConnectionEvent::Opened { id: 1 }]);
    (home, allowed)
}

#[test]
fn a_search_finds_models_and_nothing_else_happens_without_one() {
    let mut home = Home::new(Router::default());
    home.seconds(60);
    assert_eq!(home.router.questions, [Router::ADDRESS].into());
    assert_eq!(home.router.connections, 1, "only the check");
    home.network.search(home.now);
    let events = events(&mut home, 12);
    let expected = [ConnectionEvent::Found(MODELS), ConnectionEvent::Searched];
    assert_eq!(events, expected);
    assert_eq!(home.router.questions.len(), 253);
    let connections = home.router.connections;
    assert_eq!(home.seconds(60), NetworkStage::Online);
    assert_eq!(home.router.connections, connections, "it is over");
    assert!(home.network.time_to_wait(home.now) >= Duration::from_millis(500));
}

#[test]
fn a_search_always_ends() {
    let mut home = Home::new(Router::default());
    home.network.search(home.now);
    assert_eq!(
        home.network.take_events(Side::Home, 9),
        [ConnectionEvent::Searched]
    );
    home.seconds(10);
    home.network.search(home.now);
    home.seconds(1);
    home.network.set_cable(false, home.now);
    assert_eq!(
        home.network.take_events(Side::Home, 9),
        [ConnectionEvent::Searched]
    );
    assert_eq!(events(&mut home, 5), []);
}

#[test]
fn a_connection_carries_data_both_ways() {
    let (mut home, _) = connected();
    let data: Vec<u8> = (0..100_000u32).map(|number| number as u8).collect();
    for part in data.chunks(MAX_TEXT) {
        home.network.send(Side::Home, 1, part.to_vec());
    }
    let received = events(&mut home, 60);
    assert_eq!(all_data(&received, 1).len(), data.len());
    assert_eq!(all_data(&received, 1), data, "the server sends it back");
    home.router.closes = true;
    assert_eq!(
        events(&mut home, 2),
        [ConnectionEvent::Closed { id: 1 }],
        "the server ends it"
    );
    home.network.send(Side::Home, 1, vec![1]);
    home.network.close(Side::Home, 1);
    assert_eq!(events(&mut home, 2), []);
}

#[test]
fn only_allowed_servers_are_reached() {
    let (mut home, allowed) = connected();
    let before = home.router.connections;
    let mut refused = Vec::new();
    for (id, server) in [
        (2, "192.168.1.1:80"),
        (3, "192.168.1.9:11434"),
        (4, "203.0.113.7:443"),
    ] {
        let server = server.parse().unwrap();
        home.network.open(id, server, &allowed, home.now);
        refused.push(ConnectionEvent::Closed { id });
    }
    assert_eq!(events(&mut home, 5), refused);
    assert_eq!(home.router.connections, before);
    let nobody = "192.168.1.9:11434".parse().unwrap();
    let mut allowed = allowed;
    allowed.add(nobody);
    home.network.open(5, nobody, &allowed, home.now);
    assert_eq!(events(&mut home, 2), []);
    let closed = [ConnectionEvent::Closed { id: 5 }];
    assert_eq!(events(&mut home, 3), closed, "nobody answers");
}

#[test]
fn other_cells_cannot_open_or_send_without_end() {
    let (mut home, allowed) = connected();
    for id in 1..100 {
        home.network.open(id, MODELS, &allowed, home.now);
    }
    let refused = home.network.take_events(Side::Home, 1000);
    assert_eq!(refused.len(), 92, "one is open, seven follow");
    for _ in 0..1000 {
        home.network.send(Side::Home, 1, vec![0; MAX_TEXT]);
    }
    let closed = ConnectionEvent::Closed { id: 1 };
    assert!(home.network.take_events(Side::Home, 1000).contains(&closed));
}

#[test]
fn devices_have_connections_of_their_own() {
    let (mut home, _) = connected();
    let before = home.router.connections;
    home.router.has_device = false;
    for (id, place) in [
        (1, "192.168.1.30:11434"),
        (2, "[2001:db8::7]:48630"),
        // The router is no device and refuses.
        (3, "192.168.1.1:48630"),
    ] {
        let place = place.parse().unwrap();
        home.network.open_device(id, place, home.now);
    }
    home.seconds(1);
    let closed = [1, 2, 3].map(|id| ConnectionEvent::Closed { id });
    assert_eq!(home.network.take_events(Side::Devices, 9), closed);
    assert_eq!(home.router.connections, before + 1, "only the last one");
    assert_eq!(home.network.take_events(Side::Home, 9), []);

    home.network.set_cable(false, home.now);
    home.network.take_events(Side::Devices, 9);
    let place = "192.168.1.30:48630".parse().unwrap();
    home.network.open_device(4, place, home.now);
    assert_eq!(
        home.network.take_events(Side::Devices, 9),
        [ConnectionEvent::Offline { id: 4 }]
    );
}

#[test]
fn connections_end_with_the_address() {
    let (mut home, _) = connected();
    home.network.set_cable(false, home.now);
    home.network.set_cable(true, home.now);
    let closed = ConnectionEvent::Closed { id: 1 };
    assert_eq!(home.network.take_events(Side::Home, 9), [closed]);
    assert_eq!(home.seconds(10), NetworkStage::Online);
}

#[test]
fn a_server_that_is_switched_off_is_noticed() {
    let (mut home, _) = connected();
    assert_eq!(events(&mut home, 100), [], "silence alone is fine");
    home.router.is_on = false;
    let closed = [ConnectionEvent::Closed { id: 1 }];
    assert_eq!(events(&mut home, 60), closed);
}

#[test]
fn a_page_only_comes_from_a_site_a_person_agreed_to() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    let mut sites = Sites::default();
    sites.add("example.com".into());
    for (id, server, name_leads_to, is_reached) in [
        (1, "example.org", INTERNET, false),
        (2, "github.com", INTERNET, false),
        (3, "img.example.com", *MODELS.ip(), false),
        (4, "img.example.com", INTERNET, true),
    ] {
        home.router.answer = name_leads_to;
        home.network.open_site(id, server, &sites, home.now);
        home.seconds(2);
        let expected = match is_reached {
            true => ConnectionEvent::Opened { id },
            false => ConnectionEvent::Closed { id },
        };
        assert_eq!(home.network.take_events(Side::Sites, 9), [expected]);
    }
    assert_eq!(home.network.take_events(Side::Internet, 9), []);
    home.network.open_internet(5, "example.com", home.now);
    let closed = [ConnectionEvent::Closed { id: 5 }];
    let events = home.network.take_events(Side::Internet, 9);
    assert_eq!(events, closed, "nobody else may use the site");
}

fn internet_events(home: &mut Home, seconds: u64) -> Vec<ConnectionEvent> {
    let mut events = Vec::new();
    for _ in 0..seconds * 20 {
        home.pass(STEP);
        events.extend(home.network.take_events(Side::Internet, 4));
    }
    events
}

#[test]
fn known_servers_in_the_internet_are_reached_by_name() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    home.network.open_internet(1, "github.com", home.now);
    let opened = [ConnectionEvent::Opened { id: 1 }];
    assert_eq!(internet_events(&mut home, 2), opened);
    home.network.send(Side::Home, 1, b"no".to_vec());
    home.network.send(Side::Internet, 1, b"hello".to_vec());
    home.seconds(1);
    let socket = home
        .router
        .sockets
        .get_mut::<tcp::Socket>(home.router.server);
    let mut data = [0; 16];
    let count = socket.recv_slice(&mut data).unwrap();
    assert_eq!(&data[..count], b"hello");
    socket.send_slice(b"answer").unwrap();
    let events = internet_events(&mut home, 1);
    assert_eq!(all_data(&events, 1), b"answer");
    assert_eq!(home.network.take_events(Side::Home, 9), []);
    home.network.disconnect(Side::Home);
    assert_eq!(internet_events(&mut home, 1), [], "the other side stays");
    home.network.set_cable(false, home.now);
    let closed = [ConnectionEvent::Closed { id: 1 }];
    assert_eq!(home.network.take_events(Side::Internet, 9), closed);
    home.network.open_internet(2, "github.com", home.now);
    let offline = [ConnectionEvent::Offline { id: 2 }];
    assert_eq!(home.network.take_events(Side::Internet, 9), offline);
}

#[test]
fn other_servers_in_the_internet_stay_out_of_reach() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    let before = home.router.connections;
    home.network.open_internet(1, "example.com", home.now);
    let closed = [ConnectionEvent::Closed { id: 1 }];
    assert_eq!(internet_events(&mut home, 1), closed);
    home.router.answer = *MODELS.ip();
    home.network.open_internet(2, "github.com", home.now);
    let closed = [ConnectionEvent::Closed { id: 2 }];
    assert_eq!(
        internet_events(&mut home, 2),
        closed,
        "not a device at home"
    );
    assert_eq!(home.router.connections, before);
    home.router.knows_names = false;
    home.network.open_internet(3, "github.com", home.now);
    assert!(home.network.time_to_wait(home.now) <= BUSY);
    assert_eq!(internet_events(&mut home, 5), []);
    let closed = [ConnectionEvent::Closed { id: 3 }];
    assert_eq!(
        internet_events(&mut home, 2),
        closed,
        "nobody knows the name"
    );
    home.router.answer = Ipv4Addr::new(9, 9, 9, 9);
    home.router.knows_names = true;
    home.network.open_internet(4, "github.com", home.now);
    assert_eq!(internet_events(&mut home, 9), []);
    let closed = [ConnectionEvent::Closed { id: 4 }];
    assert_eq!(internet_events(&mut home, 3), closed, "nobody answers");
}

#[test]
fn a_question_for_a_name_can_be_ended() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    for id in 0..100 {
        home.network.open_internet(id, "github.com", home.now);
    }
    assert_eq!(home.network.take_events(Side::Internet, 1000).len(), 92);
    for id in 0..8 {
        home.network.close(Side::Internet, id);
    }
    assert_eq!(internet_events(&mut home, 15), []);
    home.network.open_internet(200, "github.com", home.now);
    home.network.disconnect(Side::Internet);
    let closed = [ConnectionEvent::Closed { id: 200 }];
    assert_eq!(internet_events(&mut home, 5), closed);
}

/// Questions that reached the time servers: which one, from where, and what.
fn questions(home: &mut Home) -> Vec<(Ipv4Addr, IpEndpoint, Vec<u8>)> {
    let socket = home.router.times[0];
    let socket = home.router.sockets.get_mut::<udp::Socket>(socket);
    let mut questions = Vec::new();
    while let Ok((packet, from)) = socket.recv() {
        let IpAddress::Ipv4(server) = from.local_address.unwrap() else {
            panic!("nobody asks with IPv6");
        };
        questions.push((server, from.endpoint, packet.to_vec()));
    }
    questions
}

/// Sends from a time server, or from the port next to it.
fn answer(home: &mut Home, port: usize, from: Ipv4Addr, to: IpEndpoint, packet: &[u8]) {
    let socket = home.router.times[port];
    let socket = home.router.sockets.get_mut::<udp::Socket>(socket);
    let meta = udp::UdpMetadata {
        local_address: Some(from.into()),
        ..to.into()
    };
    socket.send_slice(packet, meta).unwrap();
}

fn asked(server: u8) -> (Home, IpEndpoint) {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    home.network.ask_time(server, vec![server; 48], home.now);
    home.seconds(1);
    let questions = questions(&mut home);
    let [(address, from, packet)] = &questions[..] else {
        panic!("{questions:?}");
    };
    assert_eq!(*address, TIMES[usize::from(server)]);
    assert_eq!(*packet, [server; 48]);
    (home, *from)
}

/// Server and first byte of all answers that the clock gets.
fn times(home: &mut Home) -> Vec<(u8, u8)> {
    let events = home.network.take_times().into_iter();
    events
        .map(|event| match event {
            TimeServerEvent::Answer {
                server,
                sent,
                received,
                packet,
            } => {
                assert!(sent <= received && received <= home.now);
                assert_eq!(packet.len(), 48);
                (server, packet[0])
            }
            TimeServerEvent::Online(_) => panic!("only the cell tells this"),
        })
        .collect()
}

#[test]
fn the_clock_reaches_every_time_server_once() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    for server in 0..TIME_SERVERS {
        home.network.ask_time(server, vec![server; 48], home.now);
    }
    home.seconds(1);
    let questions = questions(&mut home);
    assert_eq!(questions.len(), 4);
    for (address, from, packet) in &questions {
        answer(&mut home, 0, *address, *from, packet);
    }
    home.seconds(1);
    let mut found = times(&mut home);
    found.sort_unstable();
    assert_eq!(found, [(0, 0), (1, 1), (2, 2), (3, 3)]);
    let ports: BTreeSet<u16> = questions.iter().map(|(_, from, _)| from.port).collect();
    assert_eq!(ports.len(), 4, "each has a port of its own");
}

#[test]
fn the_time_on_the_way_does_not_include_the_name() {
    let (mut home, from) = asked(1);
    let start = home.now;
    home.seconds(2);
    answer(&mut home, 0, TIMES[1], from, &[7; 48]);
    home.seconds(1);
    let events = home.network.take_times();
    let [TimeServerEvent::Answer { sent, received, .. }] = events[..] else {
        panic!("{events:?}");
    };
    assert!(sent > Duration::from_secs(10) && sent < start);
    assert!(received > start + Duration::from_secs(2) && received < home.now);
}

#[test]
fn only_the_asked_time_server_is_heard() {
    let (mut home, from) = asked(2);
    answer(&mut home, 0, TIMES[1], from, &[1; 48]);
    answer(&mut home, 0, INTERNET, from, &[2; 48]);
    answer(&mut home, 1, TIMES[2], from, &[3; 48]);
    let elsewhere = IpEndpoint::new(from.addr, from.port + 1);
    answer(&mut home, 0, TIMES[2], elsewhere, &[4; 48]);
    home.seconds(1);
    for size in [0, 1, 47, 49, 1000] {
        answer(&mut home, 0, TIMES[2], from, &vec![5; size]);
        home.pass(STEP);
    }
    assert_eq!(times(&mut home), []);
    for _ in 0..3 {
        answer(&mut home, 0, TIMES[2], from, &[6; 48]);
    }
    home.seconds(1);
    assert_eq!(times(&mut home), [(2, 6)], "and only once");
    answer(&mut home, 0, TIMES[2], from, &[7; 48]);
    home.seconds(1);
    assert_eq!(times(&mut home), []);
}

#[test]
fn late_times_are_dropped() {
    let (mut home, from) = asked(0);
    home.seconds(8);
    answer(&mut home, 0, TIMES[0], from, &[1; 48]);
    home.seconds(1);
    assert_eq!(times(&mut home), []);
}

#[test]
fn the_clock_cannot_flood_time_servers_or_send_anything_else() {
    let mut home = Home::new(Router::default());
    home.network.ask_time(0, vec![0; 48], home.now);
    home.seconds(10);
    assert_eq!(questions(&mut home).len(), 0, "without an address");
    for size in [0, 47, 49, 68, 100_000] {
        home.network.ask_time(0, vec![0; size], home.now);
    }
    for server in TIME_SERVERS..=u8::MAX {
        home.network.ask_time(server, vec![0; 48], home.now);
    }
    home.seconds(1);
    assert_eq!(questions(&mut home).len(), 0);
    let mut count = 0;
    for _ in 0..1600 {
        for server in 0..TIME_SERVERS {
            home.network.ask_time(server, vec![0; 48], home.now);
        }
        home.pass(STEP);
        count += questions(&mut home).len();
    }
    assert_eq!(count, 40, "each server every eight seconds");
    assert_eq!(home.state().stage, NetworkStage::Online);
}

#[test]
fn names_of_time_servers_lead_to_different_public_addresses() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    home.router.addresses.clear();
    home.router.answer = TIMES[0];
    for server in 0..TIME_SERVERS {
        home.network.ask_time(server, vec![server; 48], home.now);
    }
    home.seconds(10);
    assert_eq!(questions(&mut home).len(), 1, "one server is not four");
    home.router.answer = Router::ADDRESS;
    home.network.ask_time(0, vec![0; 48], home.now);
    home.seconds(10);
    assert_eq!(questions(&mut home).len(), 0, "not a device at home");
    home.router.knows_names = false;
    home.network.ask_time(0, vec![0; 48], home.now);
    home.seconds(10);
    home.router.knows_names = true;
    home.router.answer = TIMES[0];
    home.network.ask_time(0, vec![0; 48], home.now);
    home.seconds(1);
    assert_eq!(questions(&mut home).len(), 1, "works again");
}

#[test]
fn questions_for_the_time_end_with_the_clock_and_the_address() {
    let (mut home, from) = asked(0);
    answer(&mut home, 0, TIMES[0], from, &[1; 48]);
    home.network.forget_time();
    home.seconds(1);
    assert_eq!(times(&mut home), []);
    home.network.ask_time(1, vec![1; 48], home.now);
    home.network.set_cable(false, home.now);
    home.network.ask_time(2, vec![2; 48], home.now);
    home.network.set_cable(true, home.now);
    assert!(!home.network.is_online());
    home.seconds(10);
    assert!(home.network.is_online());
    assert_eq!(questions(&mut home).len(), 0);
    assert_eq!(times(&mut home), []);
}

#[test]
fn broken_frames_do_no_harm() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    let mut value = 1u32;
    for length in 0..1600usize {
        let mut frame: Vec<u8> = (0..length)
            .map(|_| {
                value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (value >> 24) as u8
            })
            .collect();
        for (place, byte) in OWN.iter().enumerate().take(length) {
            frame[place] = *byte;
        }
        if length > 24 {
            let kinds = [[8, 0], [8, 6], [0x86, 0xDD]];
            frame[12..14].copy_from_slice(&kinds[length % 3]);
            frame[14] = 0x45;
            frame[23] = [1, 6, 17][length / 3 % 3];
        }
        home.network.hear(frame);
        home.network.poll(home.now);
    }
    home.network.check(home.now);
    assert_eq!(home.seconds(5), NetworkStage::Online);
}

#[test]
fn nobody_can_fill_the_memory() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    for _ in 0..10_000 {
        home.network.hear(vec![0; 1514]);
    }
    assert!(home.network.all[0].line.frames.waiting() <= 256);
}

#[test]
fn it_sleeps_while_there_is_nothing_to_do() {
    let mut home = Home::new(Router::default());
    home.seconds(10);
    assert!(home.network.time_to_wait(home.now) >= Duration::from_millis(500));
    home.network.set_cable(false, home.now);
    assert_eq!(home.network.time_to_wait(home.now), IDLE);
}
