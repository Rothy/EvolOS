//! Somebody plugs a new device into a computer that a person operates from another one.

use super::*;
use crate::{
    app::{Question, View},
    arriving::tests::{PORT, plugged, tell_keys, thermometer},
};
use evolos_protocol::{DevicesEvent, KeysRequest, KeysState};
use evolos_setup::Effect as Request;
use std::boxed::Box;

/// The person sits here, and uses the computer that manages the devices.
const HERE: usize = 1;
const THERE: usize = 0;

impl Home {
    fn managed_from_afar() -> Home {
        let mut home = Home::together(2);
        home.open_page(HERE, 2);
        home.operate(HERE);
        home.press(HERE, &[ESCAPE, ESCAPE]);
        assert_eq!(home.all[THERE].app.view, View::Chat);
        home
    }

    fn plug_in(&mut self, at: usize) {
        let app = &mut self.all[at].app;
        app.device(plugged());
        app.device(DevicesEvent::Met(Box::new(thermometer(1))));
        app.tick(app.now);
    }

    /// The networks that this computer let devices have since the last time.
    fn let_devices(&mut self, at: usize) -> Vec<(String, Option<String>)> {
        let asked = self.all[at].asked.drain(..);
        let wishes = asked.filter_map(|request| match request {
            Request::Keys(KeysRequest::LetDevices { name, password, .. }) => Some((name, password)),
            _ => None,
        });
        wishes.collect()
    }
}

#[test]
fn a_yes_from_far_away_counts_only_for_a_card_that_the_person_saw() {
    let mut home = Home::managed_from_afar();
    tell_keys(&mut home.all[THERE].app, &["Harbour"], KeysState::Open);
    home.plug_in(THERE);
    home.pass(2);
    let yes = home.place_of(THERE, "Use it");
    home.press(HERE, &[ESCAPE]);
    assert_eq!(home.all[THERE].app.question, None, "a no from there counts");
    assert_eq!(home.let_devices(THERE), []);

    // The click is on its way while the card opens.
    home.all[THERE].app.device(DevicesEvent::Unplugged(PORT));
    home.pass(1);
    home.be_late(HERE);
    home.hold(HERE, yes);
    home.release(HERE, yes);
    home.plug_in(THERE);
    home.arrive();
    home.pass(1);
    assert_eq!(home.all[THERE].app.question, Some(Question::Device));
    assert_eq!(home.let_devices(THERE), []);

    // Now the person has seen it.
    home.click_there(HERE, yes);
    assert_eq!(home.let_devices(THERE), [("Harbour".into(), None)]);
    home.assert_sees(THERE, "The device joins \"Harbour\".");
}

#[test]
fn a_password_from_far_away_is_never_to_be_read() {
    let mut home = Home::managed_from_afar();
    tell_keys(&mut home.all[THERE].app, &[], KeysState::NoFile);
    home.plug_in(THERE);
    home.pass(2);
    home.write(HERE, "garage");
    home.press(HERE, &[ENTER]);
    home.write(HERE, "sevenredboats");
    home.assert_sees(THERE, "garage");
    for at in [HERE, THERE] {
        assert!(!home.sees(at).contains("sevenred"));
    }
    home.press(HERE, &[ENTER]);
    let wanted = ("garage".into(), Some("sevenredboats".into()));
    assert_eq!(home.let_devices(THERE), [wanted]);
}

/// The person far away writes on without a look, too.
#[test]
fn half_a_password_from_far_away_stays_out_of_the_conversation() {
    let mut home = Home::managed_from_afar();
    tell_keys(&mut home.all[THERE].app, &[], KeysState::NoFile);
    home.plug_in(THERE);
    home.pass(2);
    home.write(HERE, "garage");
    home.press(HERE, &[ENTER]);
    home.write(HERE, "sevenred");
    home.all[THERE].app.device(DevicesEvent::Unplugged(PORT));
    home.write(HERE, "boats\n");
    assert_eq!(home.all[THERE].app.question, None);
    assert_eq!(home.all[THERE].app.editor.text(), "");
    assert!(!home.sees(THERE).contains("boats"));
}
