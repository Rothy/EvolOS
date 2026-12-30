//! One line into the network: its address, router, neighbours and connections.

use alloc::{string::String, vec, vec::Vec};
use core::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use evolos_protocol::{
    Address, Addressing, Announcement, ConnectionEvent, NetworkCard, NetworkStage, NetworkState,
    TimeServerEvent, UnitConnectionEvent,
};
use smoltcp::{
    iface::{Config, Interface, SocketHandle},
    socket::{dhcpv4, dns},
    wire::{EthernetAddress, IpCidr, Ipv4Cidr, Ipv6Cidr},
};

use crate::{
    PATIENCE, Side, arp,
    check::Check,
    choice::Reach,
    connections::{Connections, SEND},
    frames::Frames,
    instant,
    internet::Internet,
    search::Search,
    sockets::Sockets,
    times::Times,
    units::{Places, Units},
};

const FIRST_REPEAT: Duration = Duration::from_secs(5);
const LAST_REPEAT: Duration = Duration::from_secs(300);
/// How often to look at the time while something is being tried.
const BUSY: Duration = Duration::from_millis(100);
pub const IDLE: Duration = Duration::from_secs(1);
/// For answers of models at home.
pub const RECEIVE: usize = 16 << 10;
pub const CONNECT_LIMIT: Duration = Duration::from_secs(3);
/// A doubt costs a check, so there is not another one before this.
const DOUBT_PAUSE: Duration = Duration::from_secs(30);

/// Where a connection leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Address(SocketAddr),
    /// Name of a server in the internet.
    Name(String),
}

pub struct Line {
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
    /// The last check that ended reached the internet.
    is_proven: bool,
    /// A connection into the internet failed here, so it is checked again.
    is_doubted: bool,
    doubted_at: Option<Duration>,
    next_check: Option<Duration>,
    pause: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub address: Address,
    pub router: Option<Ipv4Addr>,
    pub names: Option<Ipv4Addr>,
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
pub fn link_local([a, b, c, d, e, f]: [u8; 6]) -> Ipv6Addr {
    let host = [a ^ 2, b, c, 0xFF, 0xFE, d, e, f];
    Ipv6Addr::from_bits(0xFE80 << 112 | u128::from(u64::from_be_bytes(host)))
}

impl Line {
    /// Starts without a cable. `number` is one that no other line has, `seed`
    /// makes ports and transactions hard to guess.
    pub fn new(hardware_address: [u8; 6], number: u8, seed: u64, now: Duration) -> Line {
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
        Line {
            interface,
            frames,
            sockets,
            dhcp,
            check,
            home: Connections::new((RECEIVE, SEND), CONNECT_LIMIT),
            devices: Connections::new((RECEIVE, SEND), CONNECT_LIMIT),
            units: Units::new(number),
            internet: Internet::new(names),
            sites: Internet::new(names),
            times: Times::new(names),
            search: None,
            hardware_address,
            cable: false,
            addressing: Addressing::Automatic,
            lease: None,
            waiting_since: now,
            result: None,
            is_proven: false,
            is_doubted: false,
            doubted_at: None,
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

    pub fn set(&mut self, addressing: Addressing, now: Duration) {
        self.addressing = addressing;
        self.restart(now);
    }

    pub fn addressing(&self) -> Addressing {
        self.addressing
    }

    pub fn hardware_address(&self) -> [u8; 6] {
        self.hardware_address
    }

    pub fn has_cable(&self) -> bool {
        self.cable
    }

    pub fn lease(&self) -> Option<Lease> {
        self.lease
    }

    pub fn reach(&self) -> Reach {
        match (self.cable, self.lease) {
            (false, _) => Reach::Nothing,
            (true, None) => Reach::Cable,
            (true, Some(_)) if self.is_proven => Reach::Internet,
            (true, Some(_)) => Reach::Network,
        }
    }

    pub fn is_doubted(&self) -> bool {
        self.is_doubted
    }

    /// A connection into the internet failed here. Checks the way again, while
    /// everything else goes on.
    pub fn doubt(&mut self, now: Duration) {
        let is_new = self.doubted_at.is_none_or(|time| now >= time + DOUBT_PAUSE);
        if self.is_proven && is_new && !self.check.is_running() {
            self.is_doubted = true;
            self.doubted_at = Some(now);
            self.pause = FIRST_REPEAT;
            self.next_check = Some(now);
        }
    }

    /// The own addresses, valid or not.
    pub fn own(&self) -> impl Iterator<Item = IpAddr> + use<> {
        let Places { six, four } = self.places();
        [Some(six.into()), four.map(Into::into)]
            .into_iter()
            .flatten()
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
        (self.is_proven, self.is_doubted) = (false, false);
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

    /// Opens a connection. Whether it is allowed is known before.
    pub fn open(&mut self, side: Side, id: u32, to: &Place, now: Duration) {
        let offline = ConnectionEvent::Offline { id };
        let (interface, sockets) = (&mut self.interface, &mut self.sockets);
        match to {
            Place::Name(server) => {
                let way = match side {
                    Side::Sites => &mut self.sites,
                    _ => &mut self.internet,
                };
                match self.lease.map(|lease| lease.names) {
                    Some(Some(names)) => way.open(id, server, names, interface, sockets, now),
                    Some(None) => way.connections.refuse(id),
                    None => way.connections.tell(offline),
                }
            }
            Place::Address(to) => {
                // With IPv6, nobody has to assign addresses.
                let is_ready = self.cable && (to.is_ipv6() || self.lease.is_some());
                let connections = self.connections(side);
                if !is_ready {
                    return connections.tell(offline);
                }
                let (interface, sockets) = (&mut self.interface, &mut self.sockets);
                let connections = match side {
                    Side::Devices => &mut self.devices,
                    Side::Units => &mut self.units.connections,
                    _ => &mut self.home,
                };
                connections.open(id, *to, interface, sockets, now);
            }
        }
    }

    fn connections(&mut self, side: Side) -> &mut Connections {
        match side {
            Side::Home => &mut self.home,
            Side::Devices => &mut self.devices,
            Side::Units => &mut self.units.connections,
            Side::Internet => &mut self.internet.connections,
            Side::Sites => &mut self.sites.connections,
        }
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

    /// Lets others connect also without an announcement.
    pub fn listen(&mut self, is_wanted: bool) {
        self.units.listen(is_wanted, &mut self.sockets);
    }

    /// The connections to other managers, for what another cell has of them.
    pub fn units(&mut self) -> (&mut Connections, &mut Sockets) {
        (&mut self.units.connections, &mut self.sockets)
    }

    /// Looks for units.
    pub fn find_units(&mut self, now: Duration) {
        self.units.find(now);
        if !self.cable {
            self.units.stop_search();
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
                self.listen(false);
                self.units.stop_search();
                self.units.connections.close_all(&mut self.sockets);
            }
            Side::Internet => self.internet.close_all(&mut self.sockets),
            Side::Sites => self.sites.close_all(&mut self.sockets),
        }
    }

    /// What happened on this side, at most this many messages.
    pub fn take(&mut self, side: Side, most: usize) -> Vec<UnitConnectionEvent> {
        let sockets = &mut self.sockets;
        let connections = match side {
            Side::Home => &mut self.home,
            Side::Devices => &mut self.devices,
            Side::Units => return self.units.take_events(sockets, most),
            Side::Internet => &mut self.internet.connections,
            Side::Sites => &mut self.sites.connections,
        };
        let events = connections.take_events(sockets, most).into_iter();
        events.map(UnitConnectionEvent::Connection).collect()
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

    /// Does everything that is due. `own` are the addresses of all lines.
    pub fn poll(&mut self, own: &[IpAddr], now: Duration) {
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
            .poll(places, own, &mut self.interface, &mut self.sockets, now);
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
            self.is_proven = stage == NetworkStage::Online;
            if self.is_doubted && stage == NetworkStage::RouterSilent {
                // Nothing gets through, so nobody has to wait for a timeout.
                self.disconnect(Side::Internet);
                self.disconnect(Side::Sites);
            }
            self.is_doubted = false;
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

    pub fn state(&self, card: NetworkCard, speed: Option<u32>, now: Duration) -> NetworkState {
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
            card: Some(card),
            hardware_address: Some(self.hardware_address),
            automatic: self.addressing == Addressing::Automatic,
            address: self.lease.map(|lease| lease.address),
            router: self.lease.and_then(|lease| lease.router),
            names: self.lease.and_then(|lease| lease.names),
            speed: speed.filter(|_| self.cable),
            problem: None,
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod units_tests;
