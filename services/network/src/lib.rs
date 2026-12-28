//! Finds out how far the way into the internet works and connects other cells
//! with servers close to this PC and in the internet, without the hardware.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod arp;
mod check;
mod connections;
mod frames;
mod internet;
mod mdns;
#[cfg(test)]
mod router;
mod search;
mod sites;
mod sockets;
mod times;
mod units;
#[cfg(test)]
mod units_tests;

pub use connections::Allowed;
pub use internet::is_known;
pub use sites::Sites;

use alloc::{string::String, vec, vec::Vec};
use check::Check;
use connections::{Connections, is_place, is_place_of_device};
use core::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use evolos_protocol::{
    Address, Addressing, Announcement, ConnectionEvent, NetworkCard, NetworkStage, NetworkState,
    TimeServerEvent, UNIT_PORT, UnitConnectionEvent,
};
use frames::Frames;
use internet::Internet;
use search::Search;
use smoltcp::{
    iface::{Config, Interface, SocketHandle},
    socket::{dhcpv4, dns},
    time::Instant,
    wire::{EthernetAddress, IpCidr, Ipv4Cidr, Ipv6Cidr},
};
use sockets::Sockets;
use times::Times;
use units::{Places, Units};

/// How long the network may take to assign an address before the user should
/// look into it.
const LONGEST_PROBLEM: usize = 80;
const PATIENCE: Duration = Duration::from_secs(8);
const FIRST_REPEAT: Duration = Duration::from_secs(5);
const LAST_REPEAT: Duration = Duration::from_secs(300);
/// How often to look at the time while something is being tried.
const BUSY: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_secs(1);
/// For answers of models at home.
const RECEIVE: usize = 16 << 10;
const CONNECT_LIMIT: Duration = Duration::from_secs(3);

/// Where the servers of a connection are. Each side has its own numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Home,
    /// Devices with EvolOS, also at home.
    Devices,
    /// Other managers of the unit, also at home.
    Units,
    Internet,
    /// Servers of web pages.
    Sites,
}

impl Side {
    pub const ALL: [Side; 5] = [
        Side::Home,
        Side::Devices,
        Side::Units,
        Side::Internet,
        Side::Sites,
    ];
}

pub struct Network {
    interface: Interface,
    frames: Frames,
    sockets: Sockets,
    dhcp: SocketHandle,
    check: Check,
    home: Connections,
    devices: Connections,
    units: Units,
    internet: Internet,
    sites: Internet,
    times: Times,
    search: Option<Search>,
    hardware_address: [u8; 6],
    cable: bool,
    addressing: Addressing,
    lease: Option<Lease>,
    /// Since when there is no address.
    waiting_since: Duration,
    result: Option<NetworkStage>,
    next_check: Option<Duration>,
    pause: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lease {
    address: Address,
    router: Option<Ipv4Addr>,
    names: Option<Ipv4Addr>,
}

impl Lease {
    /// Leaves out what a computer cannot use.
    fn new(address: Address, router: Option<Ipv4Addr>, names: Option<Ipv4Addr>) -> Option<Lease> {
        let usable = |router, names| {
            Addressing::Fixed {
                address,
                router,
                names,
            }
            .is_usable()
        };
        usable(None, None).then(|| Lease {
            address,
            router: router.filter(|_| usable(router, None)),
            names: names.filter(|_| usable(None, names)),
        })
    }
}

/// The address of IPv6 that is valid only inside the own network. It is made
/// from the number of the card, see RFC 4291, 2.5.1 and 2.5.6. It needs no router.
fn link_local([a, b, c, d, e, f]: [u8; 6]) -> Ipv6Addr {
    let host = [a ^ 2, b, c, 0xFF, 0xFE, d, e, f];
    Ipv6Addr::from_bits(0xFE80 << 112 | u128::from(u64::from_be_bytes(host)))
}

pub(crate) fn instant(now: Duration) -> Instant {
    Instant::from_micros(now.as_micros() as i64)
}

/// The state while no driver works. `waited` tells for how long, `problem` what
/// the last driver said.
pub fn without_driver(
    cards: &[NetworkCard],
    waited: Duration,
    problem: Option<&str>,
) -> NetworkState {
    let card = card_in_use(cards);
    let may_start = waited < PATIENCE && problem.is_none();
    let stage = match card {
        None => NetworkStage::NoCard,
        Some(card) if card.has_driver && may_start => NetworkStage::Starting,
        Some(_) => NetworkStage::NoDriver,
    };
    NetworkState {
        stage,
        card,
        hardware_address: None,
        automatic: true,
        address: None,
        router: None,
        names: None,
        problem: problem.map(readable),
    }
}

/// Text of a driver, made fit to show.
fn readable(text: &str) -> String {
    let letters = text.chars().filter(|letter| !letter.is_control());
    letters.take(LONGEST_PROBLEM).collect()
}

/// The first card with a driver, or else one with a cable.
pub fn card_in_use(cards: &[NetworkCard]) -> Option<NetworkCard> {
    let with_driver = cards.iter().find(|card| card.has_driver);
    let with_cable = || cards.iter().find(|card| !card.wireless);
    with_driver
        .or_else(with_cable)
        .or_else(|| cards.first())
        .copied()
}

impl Network {
    /// Starts without a cable. `seed` makes ports and transactions hard to guess.
    pub fn new(
        hardware_address: [u8; 6],
        addressing: Addressing,
        seed: u64,
        now: Duration,
    ) -> Network {
        let mut frames = Frames::default();
        let mut config = Config::new(EthernetAddress(hardware_address).into());
        config.random_seed = seed;
        let interface = Interface::new(config, &mut frames, instant(now));
        let mut sockets = Sockets::new(seed);
        let mut dhcp = dhcpv4::Socket::new();
        let mut patience = dhcp.get_retry_config();
        patience.discover_timeout = smoltcp::time::Duration::from_secs(2);
        dhcp.set_retry_config(patience);
        let dhcp = sockets.set.add(dhcp);
        // Only one, because the first one takes the answers for all of them.
        let names = sockets.set.add(dns::Socket::new(&[], vec![]));
        let check = Check::new(&mut sockets.set, names, hardware_address, seed);
        Network {
            interface,
            frames,
            sockets,
            dhcp,
            check,
            home: Connections::new(RECEIVE, CONNECT_LIMIT),
            devices: Connections::new(RECEIVE, CONNECT_LIMIT),
            units: Units::new(),
            internet: Internet::new(names),
            sites: Internet::new(names),
            times: Times::new(names),
            search: None,
            hardware_address,
            cable: false,
            addressing,
            lease: None,
            waiting_since: now,
            result: None,
            next_check: None,
            pause: FIRST_REPEAT,
        }
    }

    pub fn set_cable(&mut self, cable: bool, now: Duration) {
        if cable != self.cable {
            self.cable = cable;
            self.devices.close_all(&mut self.sockets);
            self.units.connections.close_all(&mut self.sockets);
            self.units.stop_search();
            self.restart(now);
        }
    }

    /// Settings that no computer can use are ignored.
    pub fn set(&mut self, addressing: Addressing, now: Duration) {
        if addressing.is_usable() {
            self.addressing = addressing;
            self.restart(now);
        }
    }

    /// Checks the way into the internet again.
    pub fn check(&mut self, now: Duration) {
        if self.lease.is_some() {
            self.start_check(now);
        } else {
            self.restart(now);
        }
    }

    fn restart(&mut self, now: Duration) {
        self.sockets
            .set
            .get_mut::<dhcpv4::Socket>(self.dhcp)
            .reset();
        self.waiting_since = now;
        let lease = match self.addressing {
            Addressing::Fixed {
                address,
                router,
                names,
            } if self.cable => Lease::new(address, router, names),
            _ => None,
        };
        self.apply(lease, now);
    }

    fn apply(&mut self, lease: Option<Lease>, now: Duration) {
        self.disconnect(Side::Home);
        self.disconnect(Side::Internet);
        self.disconnect(Side::Sites);
        self.devices.close_ipv4(&mut self.sockets);
        self.units.connections.close_ipv4(&mut self.sockets);
        self.units.moved(now);
        self.forget_time();
        self.lease = lease;
        let own = Ipv6Cidr::new(link_local(self.hardware_address), 64);
        self.interface.update_ip_addrs(|addresses| {
            addresses.clear();
            addresses
                .push(IpCidr::Ipv6(own))
                .expect("two addresses fit");
            if let Some(Lease { address, .. }) = lease {
                let cidr = IpCidr::Ipv4(Ipv4Cidr::new(address.ip, address.prefix));
                addresses.push(cidr).expect("two addresses fit");
            }
        });
        let routes = self.interface.routes_mut();
        routes.remove_default_ipv4_route();
        if let Some(router) = lease.and_then(|lease| lease.router) {
            routes
                .add_default_ipv4_route(router)
                .expect("one route fits");
        }
        self.start_check(now);
    }

    fn start_check(&mut self, now: Duration) {
        self.check.stop(&mut self.sockets.set);
        self.result = None;
        self.pause = FIRST_REPEAT;
        self.next_check = self.lease.map(|_| now);
    }

    /// Looks for servers with models close to this PC.
    pub fn search(&mut self, now: Duration) {
        self.stop_search();
        match self.lease {
            Some(Lease { address, .. }) => {
                self.search = Some(Search::new(self.hardware_address, address, now));
            }
            None => self.home.tell(ConnectionEvent::Searched),
        }
    }

    fn stop_search(&mut self) {
        if let Some(search) = self.search.take() {
            search.stop(&mut self.sockets);
            self.home.tell(ConnectionEvent::Searched);
        }
    }

    pub fn open(&mut self, id: u32, to: SocketAddrV4, allowed: &Allowed, now: Duration) {
        if self.lease.is_none() || !allowed.contains(to) {
            return self.home.refuse(id);
        }
        self.home
            .open(id, to.into(), &mut self.interface, &mut self.sockets, now);
    }

    /// Opens a connection to a device with EvolOS. With IPv6, it needs nobody
    /// who assigns addresses.
    pub fn open_device(&mut self, id: u32, to: SocketAddr, now: Duration) {
        if !self.cable || to.is_ipv4() && self.lease.is_none() {
            return self.devices.tell(ConnectionEvent::Offline { id });
        }
        if !is_place_of_device(to) {
            return self.devices.refuse(id);
        }
        self.devices
            .open(id, to, &mut self.interface, &mut self.sockets, now);
    }

    fn places(&self) -> Places {
        Places {
            six: link_local(self.hardware_address),
            four: self.lease.map(|lease| lease.address.ip),
        }
    }

    /// Tells the home network about this unit and lets others connect to it,
    /// until there is none any more.
    pub fn announce(&mut self, unit: Option<Announcement>, now: Duration) {
        let places = self.places();
        self.units.announce(unit, places, &mut self.sockets, now);
    }

    /// Looks for units.
    pub fn find_units(&mut self, now: Duration) {
        self.units.find(now);
        if !self.cable {
            self.units.stop_search();
        }
    }

    /// Opens a connection to another manager.
    pub fn open_unit(&mut self, id: u32, to: SocketAddr, now: Duration) {
        let connections = &mut self.units.connections;
        if !self.cable || to.is_ipv4() && self.lease.is_none() {
            return connections.tell(ConnectionEvent::Offline { id });
        }
        if !is_place(to, UNIT_PORT) {
            return connections.refuse(id);
        }
        connections.open(id, to, &mut self.interface, &mut self.sockets, now);
    }

    pub fn take_unit_events(&mut self, most: usize) -> Vec<UnitConnectionEvent> {
        self.units.take_events(&mut self.sockets, most)
    }

    /// Opens an encrypted connection to a server in the internet, if EvolOS
    /// knows it.
    pub fn open_internet(&mut self, id: u32, server: &str, now: Duration) {
        self.open_name(Side::Internet, id, server, is_known(server), now);
    }

    /// The same for a server of a web page, if a person agreed to it.
    pub fn open_site(&mut self, id: u32, server: &str, sites: &Sites, now: Duration) {
        self.open_name(Side::Sites, id, server, sites.contains(server), now);
    }

    fn open_name(&mut self, side: Side, id: u32, server: &str, is_allowed: bool, now: Duration) {
        let Network {
            internet,
            sites,
            interface,
            sockets,
            ..
        } = self;
        let way = if side == Side::Sites { sites } else { internet };
        let Some(lease) = self.lease else {
            return way.connections.tell(ConnectionEvent::Offline { id });
        };
        match lease.names.filter(|_| is_allowed) {
            Some(names) => way.open(id, server, names, interface, sockets, now),
            None => way.connections.refuse(id),
        }
    }

    pub fn send(&mut self, side: Side, id: u32, data: Vec<u8>) {
        let connections = match side {
            Side::Home => &mut self.home,
            Side::Devices => &mut self.devices,
            Side::Units => &mut self.units.connections,
            Side::Internet => &mut self.internet.connections,
            Side::Sites => &mut self.sites.connections,
        };
        connections.send(id, data, &mut self.sockets);
    }

    /// Whether the servers on the internet are slower than the fetcher.
    pub fn is_internet_busy(&self) -> bool {
        self.internet.connections.is_busy()
    }

    pub fn close(&mut self, side: Side, id: u32) {
        match side {
            Side::Home => self.home.close(id, &mut self.sockets),
            Side::Devices => self.devices.close(id, &mut self.sockets),
            Side::Units => self.units.connections.close(id, &mut self.sockets),
            Side::Internet => self.internet.close(id, &mut self.sockets),
            Side::Sites => self.sites.close(id, &mut self.sockets),
        }
    }

    /// Ends everything that runs on this side for another cell.
    pub fn disconnect(&mut self, side: Side) {
        match side {
            Side::Home => {
                self.stop_search();
                self.home.close_all(&mut self.sockets);
            }
            Side::Devices => self.devices.close_all(&mut self.sockets),
            Side::Units => {
                self.announce(None, Duration::ZERO);
                self.units.stop_search();
                self.units.connections.close_all(&mut self.sockets);
            }
            Side::Internet => self.internet.close_all(&mut self.sockets),
            Side::Sites => self.sites.close_all(&mut self.sockets),
        }
    }

    /// What happened to the connections, at most this many messages. For
    /// [`Side::Units`], there is [`Network::take_unit_events`].
    pub fn take_events(&mut self, side: Side, most: usize) -> Vec<ConnectionEvent> {
        let connections = match side {
            Side::Home => &mut self.home,
            Side::Devices => &mut self.devices,
            Side::Units => return Vec::new(),
            Side::Internet => &mut self.internet.connections,
            Side::Sites => &mut self.sites.connections,
        };
        connections.take_events(&mut self.sockets, most)
    }

    /// Sends a packet to a time server, unless that one was asked just now.
    pub fn ask_time(&mut self, server: u8, packet: Vec<u8>, now: Duration) {
        if let Some(names) = self.lease.and_then(|lease| lease.names) {
            let (interface, sockets) = (&mut self.interface, &mut self.sockets);
            self.times
                .ask(server, packet, names, interface, sockets, now);
        }
    }

    pub fn take_times(&mut self) -> Vec<TimeServerEvent> {
        self.times.take_events()
    }

    /// Drops what the clock asked for.
    pub fn forget_time(&mut self) {
        self.times.stop(&mut self.sockets);
    }

    pub fn is_online(&self) -> bool {
        self.cable && self.lease.is_some() && self.result == Some(NetworkStage::Online)
    }

    pub fn receive(&mut self, frame: Vec<u8>) {
        if let Some(Lease { router, .. }) = self.lease {
            self.check.look_at(&frame, router);
        }
        if let (Some(search), Some(ip)) = (&mut self.search, arp::answer(&frame)) {
            search.answered(ip);
        }
        self.frames.arrived(frame);
    }

    /// Frames to send.
    pub fn take_frames(&mut self) -> Vec<Vec<u8>> {
        self.frames.take_outgoing()
    }

    /// Does everything that is due.
    pub fn poll(&mut self, now: Duration) {
        if !self.cable {
            self.frames.clear();
            self.sockets.clean();
            return;
        }
        self.exchange(now);
        if self.addressing == Addressing::Automatic {
            self.read_lease(now);
        }
        self.devices.poll(&mut self.sockets, now);
        let places = self.places();
        self.units
            .poll(places, &mut self.interface, &mut self.sockets, now);
        if let Some(lease) = self.lease {
            self.use_lease(&lease, now);
        }
        // Sends what was just asked for.
        self.exchange(now);
    }

    /// Everything that needs an address of IPv4.
    fn use_lease(&mut self, lease: &Lease, now: Duration) {
        if self.next_check.is_some_and(|time| time <= now) {
            self.next_check = None;
            self.check.start(now);
        }
        let result = self.check.poll(
            lease,
            &mut self.interface,
            &mut self.sockets.set,
            &mut self.frames,
            now,
        );
        if let Some(stage) = result {
            self.result = Some(stage);
            if stage != NetworkStage::Online {
                self.next_check = Some(now + self.pause);
                self.pause = (self.pause * 2).min(LAST_REPEAT);
            }
        }
        if let Some(search) = &mut self.search {
            let found = search.poll(
                &mut self.interface,
                &mut self.sockets,
                &mut self.frames,
                now,
            );
            for server in found {
                self.home.tell(ConnectionEvent::Found(server));
            }
            if search.is_over() {
                self.stop_search();
            }
        }
        self.home.poll(&mut self.sockets, now);
        for way in [&mut self.internet, &mut self.sites] {
            way.poll(&mut self.interface, &mut self.sockets, now);
        }
        self.times.poll(&mut self.sockets, now);
    }

    fn exchange(&mut self, now: Duration) {
        self.interface
            .poll(instant(now), &mut self.frames, &mut self.sockets.set);
        self.sockets.clean();
    }

    fn read_lease(&mut self, now: Duration) {
        let lease = match self.sockets.set.get_mut::<dhcpv4::Socket>(self.dhcp).poll() {
            None => return,
            Some(dhcpv4::Event::Deconfigured) => None,
            Some(dhcpv4::Event::Configured(config)) => Lease::new(
                Address {
                    ip: config.address.address(),
                    prefix: config.address.prefix_len(),
                },
                config.router,
                config.dns_servers.first().copied(),
            ),
        };
        if lease != self.lease {
            if self.lease.is_some() {
                self.waiting_since = now;
            }
            self.apply(lease, now);
        }
    }

    /// How long nothing has to be done unless a frame arrives.
    pub fn time_to_wait(&mut self, now: Duration) -> Duration {
        if !self.cable {
            return IDLE;
        }
        let is_busy = self.check.is_running()
            || self.search.is_some()
            || self.home.is_connecting()
            || self.devices.is_connecting()
            || self.units.is_searching()
            || self.units.connections.is_connecting()
            || self.internet.is_connecting()
            || self.sites.is_connecting();
        let limit = if is_busy { BUSY } else { IDLE };
        self.interface
            .poll_delay(instant(now), &self.sockets.set)
            .map_or(limit, |delay| limit.min(delay.into()))
    }

    pub fn state(&self, card: Option<NetworkCard>, now: Duration) -> NetworkState {
        let stage = if !self.cable {
            NetworkStage::NoCable
        } else if self.lease.is_some() {
            self.result.unwrap_or(NetworkStage::Checking)
        } else if now.saturating_sub(self.waiting_since) < PATIENCE {
            NetworkStage::Asking
        } else {
            NetworkStage::NoAddress
        };
        NetworkState {
            stage,
            card,
            hardware_address: Some(self.hardware_address),
            automatic: self.addressing == Addressing::Automatic,
            address: self.lease.map(|lease| lease.address),
            router: self.lease.and_then(|lease| lease.router),
            names: self.lease.and_then(|lease| lease.names),
            problem: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::{INTERNET, MODELS, Router, TIMES};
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
            let mut network = Network::new(OWN, Addressing::Automatic, 42, Duration::ZERO);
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
                for frame in self.network.take_frames() {
                    self.router.receive(frame);
                }
                for frame in self.router.poll(self.now) {
                    self.network.receive(frame);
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
            self.network.state(None, self.now)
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
            home.now,
        );
        assert_eq!(home.seconds(5), NetworkStage::Online);
        assert!(!home.state().automatic);
        assert_eq!(
            home.state().address.unwrap().ip,
            Ipv4Addr::new(192, 168, 1, 77)
        );

        home.network.set(Addressing::Automatic, home.now);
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
            .set(fixed([192, 168, 1, 255], None, None), home.now);
        home.network
            .set(fixed([192, 168, 1, 5], Some([10, 0, 0, 1]), None), home.now);
        assert_eq!(home.state(), before);
    }

    #[test]
    fn a_new_cable_starts_over() {
        let mut home = Home::new(Router::default());
        home.seconds(10);
        home.network.set_cable(false, home.now);
        assert_eq!(home.seconds(1), NetworkStage::NoCable);
        assert_eq!(home.state().address, None);
        assert_eq!(home.network.take_frames(), Vec::<Vec<u8>>::new());
        home.network.set_cable(true, home.now);
        assert_eq!(home.state().stage, NetworkStage::Asking);
        assert_eq!(home.seconds(10), NetworkStage::Online);
    }

    #[test]
    fn a_fixed_address_survives_the_cable() {
        let mut home = Home::new(Router::default());
        let router = Router::ADDRESS.octets();
        let settings = fixed([192, 168, 1, 77], Some(router), Some(router));
        home.network.set(settings, home.now);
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
            .set(fixed([192, 168, 1, 77], None, None), home.now);
        assert_eq!(home.seconds(2), NetworkStage::NoRouter);
        home.network.set(
            fixed([192, 168, 1, 77], Some([192, 168, 1, 9]), None),
            home.now,
        );
        assert_eq!(home.seconds(5), NetworkStage::RouterSilent);
        home.network
            .set(fixed([192, 168, 1, 77], Some(router), None), home.now);
        assert_eq!(home.seconds(2), NetworkStage::NamesFail);
        home.network.set(
            fixed([192, 168, 1, 77], Some(router), Some([192, 168, 1, 9])),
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
        home.network.set(settings, home.now);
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
        home.network.set(settings, home.now);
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
            home.network.receive(frame);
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
            home.network.receive(vec![0; 1514]);
        }
        assert!(home.network.frames.waiting() <= 256);
    }

    #[test]
    fn it_sleeps_while_there_is_nothing_to_do() {
        let mut home = Home::new(Router::default());
        home.seconds(10);
        assert!(home.network.time_to_wait(home.now) >= Duration::from_millis(500));
        home.network.set_cable(false, home.now);
        assert_eq!(home.network.time_to_wait(home.now), IDLE);
    }

    #[test]
    fn the_right_card_is_reported() {
        let card = |device, wireless, has_driver| NetworkCard {
            vendor: 1,
            device,
            wireless,
            has_driver,
        };
        let stage = |cards: &[NetworkCard], seconds| {
            let state = without_driver(cards, Duration::from_secs(seconds), None);
            (state.stage, state.card.map(|card| card.device))
        };
        assert_eq!(stage(&[], 0), (NetworkStage::NoCard, None));
        let foreign = [card(1, true, false), card(2, false, false)];
        assert_eq!(stage(&foreign, 0), (NetworkStage::NoDriver, Some(2)));
        assert_eq!(stage(&foreign[..1], 0), (NetworkStage::NoDriver, Some(1)));
        let known = [card(1, false, false), card(3, false, true)];
        assert_eq!(stage(&known, 0), (NetworkStage::Starting, Some(3)));
        assert_eq!(stage(&known, 60), (NetworkStage::NoDriver, Some(3)));
    }

    #[test]
    fn a_driver_that_gives_up_is_reported_at_once() {
        let card = NetworkCard {
            vendor: 1,
            device: 3,
            wireless: false,
            has_driver: true,
        };
        let state = without_driver(&[card], Duration::ZERO, Some("does not reset"));
        assert_eq!(state.stage, NetworkStage::NoDriver);
        assert_eq!(state.problem.as_deref(), Some("does not reset"));
        let long = "a\nb\u{1b}".repeat(1000);
        let state = without_driver(&[card], Duration::ZERO, Some(&long));
        assert_eq!(state.problem, Some("ab".repeat(LONGEST_PROBLEM / 2)));
    }
}
