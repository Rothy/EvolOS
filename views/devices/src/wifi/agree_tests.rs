//! Whom a rule moves, before anybody agrees to it.

use evolos_protocol::{DevicesEvent, MoveState, MoveStep, WifiName, WifiRule};

use super::{
    agree::Plan,
    tests::{add, house, info, is_in, key, moving, tag},
};
use crate::Devices;

fn plan(view: &Devices, place: Option<&str>, network: &str) -> Plan {
    let rule = WifiRule {
        place: place.map(tag),
        network: WifiName(network.into()),
    };
    view.plan(&rule, |_| None, None)
}

fn names(plan: &Plan) -> Vec<&str> {
    plan.moves.iter().map(|(_, name)| name.as_str()).collect()
}

#[test]
fn a_rule_for_all_leaves_the_groups_alone() {
    let view = house();
    let plan = plan(&view, None, "Harbour");
    assert_eq!(names(&plan), ["Desk lamp", "Hall light", "Porch"]);
    assert_eq!((plan.there, plan.others, plan.all), (0, 1, 4));
    assert_eq!(plan.moves[0].0, key(1));
}

#[test]
fn a_new_group_takes_its_devices_from_all() {
    let mut view = house();
    add(&mut view, 5, "Shelf", &["room: STUDY"], "Harbour");
    let plan = plan(&view, Some("Room: Study"), "Harbour");
    assert_eq!(names(&plan), ["Desk lamp"], "the other one is there");
    assert_eq!((plan.there, plan.others, plan.all), (1, 0, 2));
}

#[test]
fn who_cannot_move_is_named_and_stays() {
    let mut view = house();
    let mut old = info(5, "Pump", &[]);
    old.firmware = "0.9.0".into();
    let mut blind = info(6, "Fan", &[]);
    blind.rights.observe = false;
    view.event(DevicesEvent::Device(old));
    view.event(DevicesEvent::Device(blind));
    // Nobody knows its firmware yet, so the service looks at it.
    let mut new = info(7, "Attic", &[]);
    new.firmware = String::new();
    view.event(DevicesEvent::Device(new));
    let plan = plan(&view, None, "Home");
    assert_eq!(names(&plan), ["Attic", "Porch"]);
    assert_eq!(
        (&plan.old[..], &plan.blind[..]),
        (&["Pump".into()][..], &["Fan".into()][..])
    );
}

#[test]
fn a_device_on_its_way_is_not_named_twice() {
    let mut view = house();
    moving(&mut view, "Home", 2, 3, MoveStep::At(key(3)));
    is_in(&mut view, 3, "Old", MoveState::Waits);
    assert!(names(&plan(&view, None, "Home")).is_empty());
    assert_eq!(names(&plan(&view, None, "Harbour")).len(), 3);
}
