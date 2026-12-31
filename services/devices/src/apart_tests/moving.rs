//! What Automation has to remember while somebody else gets the devices or
//! Automation, or while an EvolOS leaves.

use super::*;

/// A part of a state, as it comes from the cell `automate`. Each one could be the
/// beginning, so only the order says that it is not.
fn part(apart: &mut Apart, at: usize, data: &[u8], last: bool) {
    let data = written(data);
    let at_once = false;
    apart.tell(
        at,
        ControlRequest::Keep {
            data,
            last,
            at_once,
        },
    );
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

/// The devices change hands, but an order for a slow device has to end before.
fn slow_handover(apart: &mut Apart) {
    apart.home.things[0].0.is_silent = |_| true;
    let device = apart.home.things[0].0.key();
    let order = DevicesRequest::Switch {
        id: 5,
        device,
        function: LIGHT.into(),
        on: true,
        agreed: true,
    };
    apart.ask(0, order);
    let kitchen = apart.home.own_key(1);
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
}

fn is_paused(apart: &mut Apart) -> bool {
    apart.center(0).devices.seat().is_paused()
}

#[test]
fn a_state_that_comes_during_a_handover_goes_along() {
    let mut apart = Apart::new(2, 1);
    apart.keep(0, b"first");
    apart.settle();
    apart.keep(0, b"second");
    slow_handover(&mut apart);
    apart.pass(1);
    assert!(is_paused(&mut apart));
    assert_eq!(apart.kept(0), b"second");
    apart.keep(0, b"third");
    apart.pass(2);
    assert!(is_paused(&mut apart), "there was enough time");
    assert_eq!(apart.kept(0), b"third");
    apart.pass(20);
    assert_eq!(apart.active_minds(), [1]);
    assert_eq!(apart.minds[1].state.as_deref(), Some(&b"third"[..]));
}

/// The next active manager has to confirm each copy. With a new one all the time,
/// it might not get the devices in time.
#[test]
fn a_flood_of_states_does_not_hold_up_a_handover() {
    let mut apart = Apart::new(2, 1);
    let before = apart.center(0).devices.seat().changes();
    slow_handover(&mut apart);
    let mut quarters = 0;
    while is_paused(&mut apart) {
        for number in 0..20 {
            apart.keep(0, &[quarters, number]);
        }
        apart.home.now += STEP;
        apart.settle();
        quarters += 1;
        assert!(quarters < 60, "it never ends");
    }
    assert!(quarters > 8, "{quarters}");
    assert_eq!(apart.active_minds(), [1]);
    let count = apart.center(0).devices.seat().changes() - before;
    let most = u32::from(quarters) / 8 + 2;
    assert!((2..=most).contains(&count), "{count} of {most}");
}

#[test]
fn whoever_leaves_the_unit_forgets_its_notes() {
    for is_removed in [false, true] {
        let mut apart = Apart::separated(2, 1);
        apart.keep(1, b"things of the other home");
        apart.pass(5);
        apart.keep(1, b"newer ones");
        part(&mut apart, 1, b"half", false);
        let kitchen = apart.home.own_key(1);
        if is_removed {
            // It is only refused then, until a person there leaves as well.
            apart.ask(0, DevicesRequest::RemoveManager(kitchen));
            apart.pass(5);
        }
        apart.ask(1, DevicesRequest::LeaveUnit);
        apart.pass(5);
        assert_eq!(apart.center(1).devices.unit(), None);
        part(&mut apart, 1, b" of one", true);
        apart.pass(20);
        assert_eq!(apart.kept(1), b"", "{is_removed}");
        assert_eq!(apart.minds[1].active, Some(true));
        assert_eq!(apart.minds[1].state.as_deref(), Some(&b""[..]));
        // They stay where the things are.
        assert!(!apart.kept(0).is_empty());
        apart.keep(1, b"own ones");
        apart.pass(1);
        assert_eq!(apart.kept(1), b"own ones");
    }
}
