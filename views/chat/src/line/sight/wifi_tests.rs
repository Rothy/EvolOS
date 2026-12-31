//! No model reads the name of a network, whatever view is open.

use super::*;
use crate::{
    app::tests::*,
    arriving::tests::{NEW, connected, meets, ready_for, settle, thermometer},
    devices::tests::info,
};
use evolos_device::{Rights, Start};
use evolos_devices_view::Action as Change;
use evolos_protocol::{
    DeviceDetails, DeviceInfo, DevicesEvent, ForDevices, KeysState, Safety, WifiEvent, WifiState,
};
use std::boxed::Box;

const NAME: &str = "Harbour";

/// Its page is open, and it is in a network.
fn at_the_page() -> App {
    let mut app = ready_for(&[NAME], KeysState::Open);
    app.setup.is_finished = true;
    app.device(DevicesEvent::Device(DeviceInfo {
        rights: Rights::ALL,
        ..info(NEW, "Thermometer")
    }));
    app.device(DevicesEvent::Details {
        device: NEW,
        details: Box::new(DeviceDetails {
            own_name: String::new(),
            id: [1; 6],
            uptime_seconds: 7200,
            free_memory: 100 * 1024,
            start: Start::Power,
            network: Some(connected(thermometer(1), NAME).network),
            parts: 0,
        }),
    });
    app.show_devices("thermometer");
    app.window(evolos_protocol::WindowEvent::Surface {
        width: 1366,
        height: 3000,
    });
    app.view();
    app
}

#[test]
fn the_page_of_a_device_keeps_the_name_for_the_person() {
    let mut app = at_the_page();
    let shown = crate::arriving::tests::texts(&mut app);
    assert!(shown.contains(NAME), "the person sees it");
    let sight = app.sight();
    assert!(sight.contains("Last start"), "{sight}");
    assert!(!sight.contains(NAME), "{sight}");
    let shown = crate::arriving::tests::texts(&mut app);
    assert!(shown.contains(NAME), "and still does");
}

#[test]
fn neither_do_dialogs_and_setup_tell_it() {
    let mut app = at_the_page();
    app.change_device(Change::AskNetwork);
    write(&mut app, "harbour");
    let sight = app.sight();
    assert!(!sight.is_empty() && !sight.contains("harbour"), "{sight}");
    let mut app = at_the_page();
    app.wifi(WifiEvent::State {
        state: WifiState::Joined {
            name: NAME.into(),
            signal: -50,
            safety: Safety::Wpa2,
            for_devices: ForDevices::Fits,
        },
        looking: false,
    });
    app.act(crate::app::Action::Open(Section::Network));
    let sight = app.sight();
    assert!(!sight.is_empty() && !sight.contains(NAME), "{sight}");
}

#[test]
fn nor_does_the_card_for_a_new_device() {
    let mut app = at_the_page();
    meets(&mut app, thermometer(2));
    settle(&mut app);
    assert!(app.question.is_some());
    let sight = app.sight();
    assert!(!sight.contains(NAME), "{sight}");
}
