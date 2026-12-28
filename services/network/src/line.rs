//! One line into the network: its address, router, neighbours and connections.

use alloc::{vec, vec::Vec};
use core::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use evolos_protocol::{
    Address, Addressing, Announcement, ConnectionEvent, NetworkCard, NetworkStage, NetworkState,
    TimeServerEvent, UNIT_PORT, UnitConnectionEvent,
};
use smoltcp::{
    iface::{Config, Interface, SocketHandle},
    socket::{dhcpv4, dns},
    wire::{EthernetAddress, IpCidr, Ipv4Cidr, Ipv6Cidr},
};

use crate::{
    Allowed, PATIENCE, Side, Sites, arp,
    check::Check,
    connections::{Connections, is_place, is_place_of_device},
    frames::Frames,
    instant,
    internet::{Internet, is_known},
    search::Search,
    sockets::Sockets,
    times::Times,
    units::{Places, Units},
};

const FIRST_REPEAT: Duration = Duration::from_secs(5);
const LAST_REPEAT: Duration = Duration::from_secs(300);
/// How often to look at the time while something is being tried.
const BUSY: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_secs(1);
/// For answers of models at home.
pub const RECEIVE: usize = 16 << 10;
pub const CONNECT_LIMIT: Duration = Duration::from_secs(3);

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
    /// Starts without a cable. `seed` makes ports and transactions hard to guess.
    pub fn new(
        hardware_address: [u8; 6],
        addressing: Addressing,
        seed: u64,
        now: Duration,
    ) -> Line {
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
        let Line {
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
    /// [`Side::Units`], there is [`Line::take_unit_events`].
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
mod tests;
#[cfg(test)]
mod units_tests;
