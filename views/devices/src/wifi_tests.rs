//! What the views say about the Wi-Fi of devices, and what no model may read.

use evolos_device::{Change, Link, NetworkStatus, PublicKey, Rights};
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::DevicesEvent;

use crate::{
    Action, Devices, Field, WifiAct,
    state::Question,
    tests::{KEY, actions, details, embedded, plugged, view, write},
    unit_tests::{manager, with_managers},
};

/// High enough for a whole page.
const SIZE: (i32, i32) = (1366, 4000);

/// All texts on the screen, with spaces between the lines.
pub(crate) fn texts(view: &mut Devices) -> String {
    texts_in(view, SIZE)
}

pub(crate) fn texts_in(view: &mut Devices, size: (i32, i32)) -> String {
    let items = view.view(&mut Fonts::new(), size);
    let texts = items.iter().filter_map(|item| match &item.shape {
        Shape::Text { text, .. } => Some(text.trim()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join(" ")
}

#[test]
fn removing_says_what_becomes_of_the_password() {
    let mut view = view(Rights::ALL);
    view.act(Action::Remove);
    let forgets = "It also forgets your Wi-Fi.";
    let keeps = "It still knows your Wi-Fi password, and whoever has it can read it. If you \
                 remove it while it is connected, it forgets the password.";
    let shown = texts(&mut view);
    assert!(shown.contains(forgets) && !shown.contains(keeps), "{shown}");
    view.all[0].info.is_connected = false;
    let shown = texts(&mut view);
    assert!(shown.contains(keeps) && !shown.contains(forgets), "{shown}");
}

#[test]
fn a_device_at_usb_says_whether_it_needs_its_cable() {
    let mut view = view(Rights::ALL);
    view.act(Action::Back);
    view.event(plugged(embedded("")));
    view.note_paired(3, KEY);
    let shown = texts(&mut view);
    let text = "Paired. You can unplug it and use it over your network.";
    assert!(shown.contains(text), "{shown}");
    assert!(!actions(&mut view, SIZE).contains(&Action::AskPair(3)));
    // For example in a guest Wi-Fi.
    view.all[0].info.is_connected = false;
    let shown = texts(&mut view);
    assert!(!shown.contains(text), "{shown}");
    let text = "Paired. EvolOS does not reach it over your network.";
    assert!(
        shown.contains(text) && shown.contains("Another Wi-Fi"),
        "{shown}"
    );
    assert!(actions(&mut view, SIZE).contains(&Action::AskPair(3)));
}

#[test]
fn only_an_empty_dialog_makes_way_for_the_card() {
    for name in ["", "Balcony"] {
        let open = || {
            let mut view = Devices::default();
            view.event(plugged(embedded(name)));
            view.act(Action::AskPair(3));
            view
        };
        let mut view = open();
        view.leave_empty_pairing(4);
        assert_eq!(view.question, Some(Question::Pair(3)));
        view.leave_empty_pairing(3);
        assert_eq!((view.question, view.take_effects()), (None, Vec::new()));
        for field in [Field::Name, Field::Network, Field::Password] {
            let mut view = open();
            write(&mut view, field, "2");
            view.leave_empty_pairing(3);
            assert_eq!(view.question, Some(Question::Pair(3)));
        }
    }
    let mut view = Devices::default();
    view.event(plugged(embedded("Balcony")));
    view.act(Action::AskPair(3));
    view.act(Action::Save);
    view.leave_empty_pairing(3);
    assert_eq!(view.question, Some(Question::Pair(3)), "it is on its way");
}

#[test]
fn a_manager_that_is_removed_still_knows_the_wifi() {
    let mut view = Devices::default();
    let managers = [manager(1, ""), manager(2, "Kitchen"), manager(3, "")];
    view.event(with_managers("Home", managers.into()));
    view.act(Action::AskRemoveManager(PublicKey([2; 32])));
    let shown = texts(&mut view);
    let text = "The computer Kitchen still knows your Wi-Fi. Only a new password for the Wi-Fi \
                shuts it out.";
    assert!(shown.contains(text), "{shown}");
    view.act(Action::Cancel);
    view.act(Action::AskRemoveManager(PublicKey([3; 32])));
    let shown = texts(&mut view);
    assert!(
        shown.contains("That computer still knows your Wi-Fi."),
        "{shown}"
    );
    // Afterwards there is a way on.
    view.act(Action::Agree);
    let page = Action::Wifi(WifiAct::Open);
    let shown = texts(&mut view);
    assert!(
        shown.contains("That computer still knows your Wi-Fi."),
        "{shown}"
    );
    assert!(actions(&mut view, SIZE).contains(&page));
    view.act(page);
    let shown = texts(&mut view);
    assert!(shown.contains("Wi-Fi of your devices"), "{shown}");
    view.act(Action::AskUnit);
    let shown = texts(&mut view);
    assert!(!shown.contains("still knows"), "once is enough: {shown}");
}

#[test]
fn a_person_sees_the_network_of_a_device_and_nobody_else() {
    let mut view = view(Rights::ALL);
    let DevicesEvent::Details { mut details, .. } = details(0) else {
        panic!("no details");
    };
    details.network = Some(NetworkStatus {
        kept: None,
        change: Change::None,
        link: Link::Connected {
            name: "Harbour".try_into().unwrap(),
            addresses: Default::default(),
            signal: -50,
        },
    });
    view.event(DevicesEvent::Details {
        device: KEY,
        details,
    });
    assert!(texts(&mut view).contains("Harbour"));
    view.hide_wifi(true);
    let shown = texts(&mut view);
    assert!(!shown.contains("Harbour") && shown.contains("Last start"));
    view.hide_wifi(false);
    assert!(texts(&mut view).contains("Harbour"));
}
