//! Keeps the device connected to the network that the [`Node`] wants.

use core::{cell::RefCell, net::Ipv6Addr};

use embassy_futures::select::{Either, select};
use embassy_net::{Ipv6Cidr, Stack, StaticConfigV6};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_hal::efuse;
use esp_radio::wifi::{
    AuthenticationMethodConfig, Config, ConnectionError, DisconnectReason, WifiController,
    WifiError, scan::ScanConfig, sta::StationConfig,
};
use evolos_device::{Access, NetworkName, NetworkProblem};
use evolos_embedded::Node;

use crate::board::Chip;

const CONNECT: Duration = Duration::from_secs(15);
/// How long the network may take to assign an address of IPv4.
const ADDRESS: Duration = Duration::from_secs(15);
const DISCONNECT: Duration = Duration::from_secs(3);
/// Between two attempts.
const PAUSE: Duration = Duration::from_secs(3);
const LOOK: Duration = Duration::from_millis(200);
/// So that the answer to the wish for another network still gets out.
const FAREWELL: Duration = Duration::from_millis(500);
const MEASURE: Duration = Duration::from_secs(2);
/// How long the radio may listen for another network.
const LISTEN: Duration = Duration::from_secs(10);
/// The strongest transmit power that is allowed, in steps of 0.25 dBm: 20, 15
/// and 8.5 dBm. Some boards cannot sign in with full power, see `SOURCES.md`.
const POWERS: [i8; 3] = [80, 60, 34];
/// The access point did not answer in time, before any password was checked.
const SIGN_IN_EXPIRED: NetworkProblem = NetworkProblem::Reason(2);

pub async fn run(mut radio: WifiController<'_>, stack: Stack<'_>, node: &RefCell<Node<Chip>>) -> ! {
    // What worked stays until the next start.
    let mut power = 0;
    loop {
        let (turn, access) = node.borrow().network();
        if let Some(access) = access {
            let stay = stay(&mut radio, stack, node, turn, &access, &mut power);
            // Another wish ends whatever is going on.
            match select(stay, changed(node, turn)).await {
                Either::First(problem) => node.borrow_mut().network_failed(turn, problem),
                Either::Second(()) => Timer::after(FAREWELL).await,
            }
        }
        let _ = with_timeout(DISCONNECT, radio.disconnect_async()).await;
        // The address of one network must not count for the next.
        let gone = async {
            while stack.config_v4().is_some() {
                Timer::after(LOOK).await;
            }
        };
        let _ = with_timeout(DISCONNECT, gone).await;
        select(Timer::after(PAUSE), changed(node, turn)).await;
    }
}

/// The IPv6 address that is valid only inside the own network. It is made from
/// the number of the chip, as RFC 4291 describes, so it never changes.
pub fn own_address() -> StaticConfigV6 {
    let id = efuse::base_mac_address();
    let &[a, b, c, d, e, f] = id.as_bytes() else {
        unreachable!("it has six bytes");
    };
    let pair = |high, low| u16::from_be_bytes([high, low]);
    let host = [pair(a ^ 2, b), pair(c, 0xFF), pair(0xFE, d), pair(e, f)];
    let address = Ipv6Addr::new(0xFE80, 0, 0, 0, host[0], host[1], host[2], host[3]);
    StaticConfigV6 {
        address: Ipv6Cidr::new(address, 64),
        gateway: None,
        dns_servers: Default::default(),
    }
}

async fn changed(node: &RefCell<Node<Chip>>, turn: u32) {
    while node.borrow().network().0 == turn {
        Timer::after(LOOK).await;
    }
}

/// Connects and returns when the connection fails or is lost.
async fn stay(
    radio: &mut WifiController<'_>,
    stack: Stack<'_>,
    node: &RefCell<Node<Chip>>,
    turn: u32,
    access: &Access,
    power: &mut usize,
) -> NetworkProblem {
    let Ok(config) = config(access) else {
        return NetworkProblem::Other;
    };
    if radio.set_config(&config).is_err() {
        return NetworkProblem::Other;
    }
    loop {
        if radio.set_max_tx_power(POWERS[*power]).is_err() {
            return NetworkProblem::Other;
        }
        let problem = match with_timeout(CONNECT, radio.connect_async()).await {
            Ok(Ok(_)) => break,
            Ok(Err(error)) => problem(&error),
            Err(_) => return NetworkProblem::Silent,
        };
        if problem != SIGN_IN_EXPIRED {
            return problem;
        }
        *power = (*power + 1) % POWERS.len();
        if *power == 0 {
            return problem;
        }
        let _ = with_timeout(DISCONNECT, radio.disconnect_async()).await;
    }
    let mut last_address = Instant::now();
    while radio.is_connected() {
        let assigned = stack.config_v4().map(|config| config.address.address());
        if assigned.is_some() {
            last_address = Instant::now();
        }
        // Its own address is always there. Nobody has to assign one.
        if assigned.is_some() || last_address.elapsed() > ADDRESS {
            let own = own_address().address.address();
            let addresses = [Some(own.into()), assigned.map(Into::into)];
            let addresses = addresses.into_iter().flatten().collect();
            let signal = radio.rssi().unwrap_or(0).clamp(-128, 0) as i8;
            node.borrow_mut()
                .network_connected(turn, &addresses, signal);
            let looks_for = node.borrow().looks_for();
            if let Some(name) = looks_for {
                let is_there = hears(radio, &name).await;
                node.borrow_mut().network_heard(turn, is_there);
            }
            select(Timer::after(MEASURE), radio.wait_for_disconnect_async()).await;
        } else {
            Timer::after(LOOK).await;
        }
    }
    NetworkProblem::Other
}

/// Listens for a network and stays connected.
async fn hears(radio: &mut WifiController<'_>, name: &NetworkName) -> bool {
    let Ok(ssid) = name.as_str().try_into() else {
        return false;
    };
    let config = ScanConfig::default().with_ssid(ssid).with_max(1);
    let found = with_timeout(LISTEN, radio.scan_async(&config)).await;
    matches!(found, Ok(Ok(found)) if !found.is_empty())
}

fn config(access: &Access) -> Result<Config, WifiError> {
    let password = access.password.0.as_str();
    let authentication = if password.is_empty() {
        AuthenticationMethodConfig::Open
    } else {
        AuthenticationMethodConfig::Wpa2Personal(password.try_into()?)
    };
    let station = StationConfig::default()
        .with_ssid(access.name.as_str().try_into()?)
        .with_authentication(authentication);
    Ok(Config::Station(station))
}

fn problem(error: &ConnectionError) -> NetworkProblem {
    use DisconnectReason::*;
    let ConnectionError::Failed(info) = error else {
        return NetworkProblem::Other;
    };
    match info.reason {
        NoAccessPointFound
        | NoAccessPointFoundWithCompatibleSecurity
        | NoAccessPointFoundInAuthmodeThreshold
        | NoAccessPointFoundInRssiThreshold => NetworkProblem::NotFound,
        FourWayHandshakeTimeout | HandshakeTimeout | AuthenticationFailed | MicFailure => {
            NetworkProblem::Password
        }
        AuthenticationExpired => SIGN_IN_EXPIRED,
        AuthenticationLeave => NetworkProblem::Reason(3),
        DisassociatedDueToInactivity => NetworkProblem::Reason(4),
        AssociationTooMany => NetworkProblem::Reason(5),
        AssociationLeave => NetworkProblem::Reason(8),
        BeaconTimeout => NetworkProblem::Reason(200),
        AssociationFailed => NetworkProblem::Reason(203),
        ConnectionFailed => NetworkProblem::Reason(205),
        _ => NetworkProblem::Other,
    }
}
