//! Keeps the device connected to the network that the [`Node`] wants.

use core::cell::RefCell;

use embassy_futures::select::{Either, select};
use embassy_net::Stack;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_radio::wifi::{
    AuthenticationMethodConfig, Config, ConnectionError, DisconnectReason, WifiController,
    WifiError, sta::StationConfig,
};
use evolos_device::{Access, NetworkProblem};
use evolos_embedded::Node;

use crate::board::Chip;

const CONNECT: Duration = Duration::from_secs(15);
const ADDRESS: Duration = Duration::from_secs(15);
const DISCONNECT: Duration = Duration::from_secs(3);
/// Between two attempts.
const PAUSE: Duration = Duration::from_secs(3);
const LOOK: Duration = Duration::from_millis(200);
const MEASURE: Duration = Duration::from_secs(2);

pub async fn run(mut radio: WifiController<'_>, stack: Stack<'_>, node: &RefCell<Node<Chip>>) -> ! {
    loop {
        let (turn, access) = node.borrow().network();
        if let Some(access) = access {
            let stay = stay(&mut radio, stack, node, &access);
            // Another wish ends whatever is going on.
            if let Either::First(problem) = select(stay, changed(node, turn)).await {
                node.borrow_mut().network_failed(problem);
            }
        }
        let _ = with_timeout(DISCONNECT, radio.disconnect_async()).await;
        // The address of one network must not count for the next.
        let _ = with_timeout(DISCONNECT, stack.wait_config_down()).await;
        select(Timer::after(PAUSE), changed(node, turn)).await;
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
    access: &Access,
) -> NetworkProblem {
    let Ok(config) = config(access) else {
        return NetworkProblem::Other;
    };
    if radio.set_config(&config).is_err() {
        return NetworkProblem::Other;
    }
    match with_timeout(CONNECT, radio.connect_async()).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => return problem(&error),
        Err(_) => return NetworkProblem::Other,
    }
    let mut last_address = Instant::now();
    while radio.is_connected() {
        if let Some(config) = stack.config_v4() {
            last_address = Instant::now();
            let address = config.address.address().into();
            let addresses = [address].into_iter().collect();
            let signal = radio.rssi().unwrap_or(0).clamp(-128, 0) as i8;
            node.borrow_mut().network_connected(&addresses, signal);
            select(Timer::after(MEASURE), radio.wait_for_disconnect_async()).await;
        } else if last_address.elapsed() > ADDRESS {
            return NetworkProblem::NoAddress;
        } else {
            Timer::after(LOOK).await;
        }
    }
    NetworkProblem::Other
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
        _ => NetworkProblem::Other,
    }
}
