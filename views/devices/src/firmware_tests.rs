use alloc::{string::String, vec, vec::Vec};
use evolos_device::{PublicKey, Refusal, Right, Rights};
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    DeviceInfo, DeviceKind, DeviceProblem, DevicesEvent, DevicesRequest, Offers, Update,
    UpdateWait, Updates,
};

use crate::{Action, Devices, Show, explain};

const KEY: PublicKey = PublicKey([1; 32]);

fn told(view: &mut Devices, rights: Rights, updates: Updates, update: Update) {
    view.event(DevicesEvent::Device(DeviceInfo {
        key: KEY,
        kind: DeviceKind::Embedded,
        offers: Offers { functions: true },
        tags: vec![],
        name: "Kitchen".into(),
        rights,
        is_connected: true,
        is_refused: false,
        address: None,
        last_contact: None,
        chip: "Fake".into(),
        firmware: "0.7.0".into(),
        functions: 0,
        standing: evolos_protocol::Standing::Unknown,
        updates,
        update,
    }));
}

fn page(rights: Rights, updates: Updates, update: Update) -> Devices {
    let mut view = Devices::default();
    told(&mut view, rights, updates, update);
    view.act(Action::Open(KEY));
    view.take_effects();
    view
}

fn version() -> String {
    "0.8.0".into()
}

fn ready(waits: Option<UpdateWait>) -> Update {
    Update::Ready {
        version: version(),
        waits,
    }
}

fn can_install(view: &mut Devices) -> bool {
    view.view(&mut Fonts::new(), (1366, 2000));
    let mut stops = view.stops.iter();
    stops.any(|stop| stop.action == Action::Install)
}

#[test]
fn a_person_chooses_and_installs() {
    let mut view = page(Rights::ALL, Updates::Manual, ready(None));
    assert!(can_install(&mut view));
    for updates in [Updates::Never, Updates::Automatic, Updates::Manual] {
        view.act(Action::Updates(updates));
        let device = KEY;
        let expected = [DevicesRequest::Updates { device, updates }];
        assert_eq!(view.take_effects(), expected);
    }
    view.act(Action::Install);
    let effects = view.take_effects();
    let [DevicesRequest::Update { id, device: KEY }] = effects[..] else {
        panic!("{effects:?}");
    };
    let problem = DeviceProblem::NoUpdate;
    view.event(DevicesEvent::Failed { id, problem });
    let expected = explain(&DeviceProblem::NoUpdate);
    assert_eq!(view.all[0].problem, Some(expected));
}

#[test]
fn nothing_is_offered_that_cannot_work() {
    let rights = Rights {
        develop: false,
        ..Rights::ALL
    };
    for (rights, updates, update) in [
        (rights, Updates::Manual, ready(None)),
        (Rights::ALL, Updates::Never, Update::Nothing),
        (Rights::ALL, Updates::Manual, Update::Nothing),
        (
            Rights::ALL,
            Updates::Manual,
            Update::Starting { version: version() },
        ),
    ] {
        let mut view = page(rights, updates, update);
        assert!(!can_install(&mut view), "{updates:?}");
        view.act(Action::Install);
        assert_eq!(view.take_effects(), []);
    }
}

#[test]
fn only_what_went_wrong_needs_a_person() {
    let missing = DeviceProblem::Missing(Right::Develop);
    let signature = DeviceProblem::Refused(Refusal::Signature);
    let failed = |problem| Update::Failed {
        version: version(),
        problem,
    };
    for (update, needs) in [
        (Update::Nothing, 0),
        (ready(None), 0),
        (ready(Some(UpdateWait::Person)), 0),
        (Update::Queued { version: version() }, 0),
        (Update::Starting { version: version() }, 0),
        (Update::Away { version: version() }, 1),
        (Update::WentBack { version: version() }, 1),
        (failed(missing), 1),
        (failed(signature), 1),
    ] {
        let view = page(Rights::ALL, Updates::Automatic, update.clone());
        assert_eq!(view.count(Show::NeedsYou), needs, "{update:?}");
    }
}

#[test]
fn the_page_says_what_an_update_waits_for() {
    let mut seen: Vec<Vec<String>> = Vec::new();
    for waits in [
        UpdateWait::Allowed,
        UpdateWait::Reached,
        UpdateWait::SwitchedOff,
        UpdateWait::Proven,
        UpdateWait::Person,
        UpdateWait::Unseen,
    ] {
        let mut view = page(Rights::ALL, Updates::Automatic, ready(Some(waits)));
        let items = view.view(&mut Fonts::new(), (1366, 2000));
        let texts = items.into_iter().filter_map(|item| match item.shape {
            Shape::Text { text, .. } => Some(text),
            _ => None,
        });
        let texts: Vec<String> = texts.collect();
        assert!(texts.iter().any(|text| text.contains("0.8.0")));
        assert!(!seen.contains(&texts), "{waits:?} has its own text");
        seen.push(texts);
    }
}
