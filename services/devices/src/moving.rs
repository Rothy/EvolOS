//! Moves devices to another Wi-Fi over the network, one after the other, see
//! [`evolos_protocol::Moving`]. This EvolOS keeps no rules for the Wi-Fi of devices yet, so
//! there is nothing to move.

use alloc::vec::Vec;
use evolos_protocol::DeviceProblem;

use crate::devices::{Output, failed};

/// The answer to the `Move` with this number. It comes after the last part.
pub(crate) fn begin(id: u32, last: bool) -> Vec<Output> {
    if last {
        failed(id, DeviceProblem::NothingToMove)
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Devices, Input};
    use core::time::Duration;
    use evolos_device::PublicKey;
    use evolos_protocol::{MAX_DEVICES, WifiName, move_devices};

    #[test]
    fn a_wish_in_many_parts_gets_one_answer() {
        let mut devices = Devices::default();
        let all = [PublicKey([1; 32]); MAX_DEVICES];
        let requests = move_devices(7, &WifiName("Garage".into()), &all);
        assert!(requests.len() > 1);
        let requests = requests.into_iter().map(Input::Chat);
        let answers: Vec<Output> = requests
            .flat_map(|request| devices.handle(request, Duration::ZERO))
            .collect();
        assert_eq!(answers, failed(7, DeviceProblem::NothingToMove));
    }
}
