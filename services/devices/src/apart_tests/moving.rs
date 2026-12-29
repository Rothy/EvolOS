//! What Automation has to remember while somebody else gets the devices or
//! Automation, or while an EvolOS leaves.

use super::*;

/// A part of a state, as it comes from the cell `automate`.
fn part(apart: &mut Apart, at: usize, data: &[u8], last: bool) {
    let data = data.into();
    apart.tell(at, ControlRequest::Keep { data, last });
}

#[test]
fn the_end_of_a_state_is_no_state_after_the_devices_have_moved() {
    let mut apart = Apart::separated(2, 1);
    apart.keep(1, b"good");
    apart.pass(5);
    part(&mut apart, 1, b"begin", false);
    let kitchen = apart.home.own_key(1);
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
    apart.pass(5);
    assert!(!apart.center(1).is_through());
    part(&mut apart, 1, b" middle", false);
    part(&mut apart, 1, b" tail", true);
    apart.pass(20);
    for at in [0, 1] {
        assert_eq!(apart.kept(at), b"good", "{at}");
    }
    apart.keep(1, b"next");
    apart.pass(20);
    assert_eq!(apart.kept(1), b"next");
}

#[test]
fn the_end_of_a_state_is_no_state_after_automation_was_away() {
    for begins_there in [false, true] {
        let mut apart = Apart::new(2, 1);
        apart.keep(0, b"good");
        apart.settle();
        if begins_there {
            apart.run_on(0, 1);
        }
        part(&mut apart, 0, b"begin", false);
        if !begins_there {
            apart.run_on(0, 1);
        }
        apart.run_on(0, 0);
        part(&mut apart, 0, b" tail", true);
        apart.pass(20);
        assert_eq!(apart.kept(0), b"good", "{begins_there}");
        apart.keep(0, b"next");
        apart.pass(20);
        assert_eq!(apart.kept(0), b"next", "{begins_there}");
    }
}
