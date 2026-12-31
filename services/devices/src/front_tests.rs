//! What a person sees and what becomes of their wishes while another manager keeps the list.

use core::time::Duration;
use evolos_protocol::{DeskState, DevicesEvent};

use crate::front::Front;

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
