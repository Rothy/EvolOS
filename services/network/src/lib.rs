//! Finds out how far the way into the internet works, without the hardware.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod check;
mod frames;
#[cfg(test)]
mod router;

use alloc::{string::String, vec, vec::Vec};
use check::Check;
use core::{net::Ipv4Addr, time::Duration};
use evolos_protocol::{Address, Addressing, NetworkCard, NetworkStage, NetworkState};
use frames::Frames;
use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet},
    socket::dhcpv4,
    time::Instant,
    wire::{EthernetAddress, IpCidr, Ipv4Cidr},
};

/// How long the network may take to assign an address before the user should
/// look into it.
const LONGEST_PROBLEM: usize = 80;
const PATIENCE: Duration = Duration::from_secs(8);
const FIRST_REPEAT: Duration = Duration::from_secs(5);
const LAST_REPEAT: Duration = Duration::from_secs(300);
/// How often to look at the time while something is being tried.
const BUSY: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_secs(1);

pub struct Network {
    interface: Interface,
    frames: Frames,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    check: Check,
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
        let mut sockets = SocketSet::new(vec![]);
        let mut dhcp = dhcpv4::Socket::new();
        let mut patience = dhcp.get_retry_config();
        patience.discover_timeout = smoltcp::time::Duration::from_secs(2);
        dhcp.set_retry_config(patience);
        let dhcp = sockets.add(dhcp);
        let check = Check::new(&mut sockets, hardware_address, seed);
        Network {
            interface,
            frames,
            sockets,
            dhcp,
            check,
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
        self.sockets.get_mut::<dhcpv4::Socket>(self.dhcp).reset();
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
        self.lease = lease;
        self.interface.update_ip_addrs(|addresses| {
            addresses.clear();
            if let Some(Lease { address, .. }) = lease {
                let cidr = IpCidr::Ipv4(Ipv4Cidr::new(address.ip, address.prefix));
                addresses.push(cidr).expect("one address fits");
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
        self.check.stop(&mut self.sockets);
        self.result = None;
        self.pause = FIRST_REPEAT;
        self.next_check = self.lease.map(|_| now);
    }

    pub fn receive(&mut self, frame: Vec<u8>) {
        if let Some(Lease { router, .. }) = self.lease {
            self.check.look_at(&frame, router);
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
            return;
        }
        self.interface
            .poll(instant(now), &mut self.frames, &mut self.sockets);
        if self.addressing == Addressing::Automatic {
            self.read_lease(now);
        }
        let Some(lease) = self.lease else {
            return;
        };
        if self.next_check.is_some_and(|time| time <= now) {
            self.next_check = None;
            self.check.start(now);
        }
        let result = self.check.poll(
            &lease,
            &mut self.interface,
            &mut self.sockets,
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
        // Sends what the check just asked for.
        self.interface
            .poll(instant(now), &mut self.frames, &mut self.sockets);
    }

    fn read_lease(&mut self, now: Duration) {
        let lease = match self.sockets.get_mut::<dhcpv4::Socket>(self.dhcp).poll() {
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
        let limit = if self.check.is_running() { BUSY } else { IDLE };
        self.interface
            .poll_delay(instant(now), &self.sockets)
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
    use crate::router::{INTERNET, Router};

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
