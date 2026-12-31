//! What a person sees while another computer keeps the list: whether it answers, and what
//! was not done.

use std::{path::Path, time::Duration};

use evolos_device::{PublicKey, Right, Rights};
use evolos_devices_view::{Action, Devices, Field};
use evolos_elements::font::Fonts;
use evolos_protocol::{Contact, DeskState, DeviceProblem, DevicesEvent};

use crate::{NOW, at_the_second, at_the_workshop, device, fill, home, info, save, unit};

const WORKSHOP: PublicKey = PublicKey([1; 32]);

fn both(view: &mut Devices, folder: &Path, name: &str) {
    save(view, folder, &format!("managers-{name}"), (1366, 768));
    save(view, folder, &format!("managers-{name}-small"), (400, 700));
}

fn desk(view: &mut Devices, state: DeskState) {
    view.event(DevicesEvent::Desk(state));
    let seconds = if state == DeskState::Asking { 2 } else { 0 };
    view.tick(NOW + Duration::from_secs(seconds));
}

/// The first computer answers no more, or not to this one.
fn first_is(view: &mut Devices, contact: Contact, name: &str) {
    let mut unit = unit(true);
    if let DevicesEvent::Unit(Some(unit)) = &mut unit {
        (unit.managers[0].contact, unit.managers[0].name) = (contact, name.into());
    }
    view.event(unit);
}

fn there() -> Devices {
    let mut view = home();
    fill(&mut view, 309);
    at_the_second(&mut view);
    view
}

fn type_in(view: &mut Devices, field: Field, text: &str) {
    view.act(Action::Write(field));
    for letter in text.chars() {
        view.write(&mut Fonts::new(), letter);
    }
}

pub fn save_all(folder: &Path) {
    let lost = Contact::Lost(Duration::from_secs(60));
    for (name, state) in [
        ("open", DeskState::Open),
        ("asking", DeskState::Asking),
        ("away", DeskState::Away),
        ("older", DeskState::Older),
        ("newer", DeskState::Newer),
    ] {
        let mut view = there();
        if state == DeskState::Away {
            first_is(&mut view, lost, "Cellar PC");
        }
        desk(&mut view, state);
        both(&mut view, folder, &format!("list-{name}"));
        view.act(Action::Open(WORKSHOP));
        both(&mut view, folder, &format!("device-{name}"));
        view.act(Action::Back);
        view.act(Action::AskUnit);
        both(&mut view, folder, &format!("unit-{name}"));
    }
    let mut view = there();
    first_is(&mut view, Contact::Refused, "");
    desk(&mut view, DeskState::Away);
    both(&mut view, folder, "list-refused");
    save_not_done(folder);
}

fn save_not_done(folder: &Path) {
    let not_taken = |device, problem| DevicesEvent::NotTaken { device, problem };
    let mut view = there();
    view.act(Action::Open(WORKSHOP));
    view.act(Action::Allow(Right::Control, false));
    view.event(not_taken(Some(WORKSHOP), DeviceProblem::LineEnded));
    both(&mut view, folder, "device-not-done");
    view.act(Action::EditTags);
    type_in(&mut view, Field::Tags, "Room: Barn");
    let mut changed = info(1, "Workshop", Some(4), true, Rights::ALL);
    changed.tags = evolos_protocol::read_tags("Room: Shed").expect("tags");
    device(&mut view, changed, at_the_workshop());
    both(&mut view, folder, "tags-changed-meanwhile");
    desk(&mut view, DeskState::Away);
    both(&mut view, folder, "tags-away");

    let mut view = there();
    view.act(Action::Open(WORKSHOP));
    view.act(Action::AskName);
    type_in(&mut view, Field::Name, " 2");
    view.act(Action::Save);
    view.event(not_taken(Some(WORKSHOP), DeviceProblem::LineEnded));
    desk(&mut view, DeskState::Away);
    both(&mut view, folder, "name-away");

    let mut view = there();
    view.act(Action::AskMore);
    type_in(&mut view, Field::Tags, "Barn");
    view.act(Action::Agree);
    for number in 1..=3 {
        let device = Some(PublicKey([number; 32]));
        view.event(not_taken(device, DeviceProblem::Busy));
    }
    both(&mut view, folder, "tagged-some");
}
