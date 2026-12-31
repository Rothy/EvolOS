//! What a person sees and what becomes of their wishes while another manager keeps the list.

use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{DeskState, DeviceProblem, DevicesEvent, PairingProblem};

use crate::front::{Front, is_of_copy};

#[test]
fn without_another_manager_the_chat_sees_its_own_list() {
    let mut front = Front::default();
    front.chat_connected();
    for second in 0..60 {
        let turn = front.go_on(None, Duration::from_secs(second));
        assert!(turn.messages.is_empty() && turn.chat.is_empty(), "{turn:?}");
        assert!(!turn.shows_copy && turn.add_here.is_empty(), "{turn:?}");
        assert_eq!(front.state(), DeskState::Here);
        assert!(front.lets_through(&DevicesEvent::Folders(Vec::new())));
        assert_eq!((front.next(), front.deadline()), (None, None));
    }
}

/// While another manager speaks, nobody else tells the chat any of the second ones.
#[test]
fn only_the_list_and_the_pages_can_be_held_back() {
    let device = PublicKey([1; 32]);
    let dots = Vec::new();
    for event in [
        DevicesEvent::Folders(Vec::new()),
        DevicesEvent::Removed(device),
        DevicesEvent::Picture {
            device,
            width: 1,
            height: 1,
            start: 0,
            dots,
        },
    ] {
        assert!(is_of_copy(&event), "{event:?}");
    }
    let (id, problem) = (1, DeviceProblem::Passive);
    for event in [
        DevicesEvent::Question(None),
        DevicesEvent::Failed { id, problem },
        DevicesEvent::Unit(None),
        DevicesEvent::KeepsWifi("Lamp".into()),
        DevicesEvent::Paired { id, device },
        DevicesEvent::NotPaired {
            id,
            problem: PairingProblem::Away,
        },
    ] {
        assert!(!is_of_copy(&event), "{event:?}");
        assert!(Front::default().lets_through(&event), "{event:?}");
    }
}
