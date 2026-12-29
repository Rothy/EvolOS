//! What the unit on the screen says about Automation is always what is true now,
//! because a button there depends on it.

use super::*;

/// For each manager in order: whether it is active, runs Automation, and can get it.
type Shown = Vec<(PublicKey, [bool; 3])>;

fn shown(event: &DevicesEvent) -> Option<Shown> {
    let DevicesEvent::Unit(unit) = event else {
        return None;
    };
    let managers = unit.iter().flat_map(|unit| &unit.managers);
    let states = managers.map(|one| {
        let state = [one.is_active, one.runs_automation, one.can_run_automation];
        (one.key, state)
    });
    Some(states.collect())
}

impl Apart {
    /// The chat there has heard of the last change.
    pub(super) fn assert_shown(&mut self, at: usize) -> Vec<[bool; 3]> {
        let pc = &self.home.pcs[at];
        let now = shown(&pc.center.devices.show_unit()).unwrap();
        let mut events = pc.events.iter().rev();
        // After a start, a chat hears it when it connects.
        if let Some(last) = events.find_map(shown) {
            assert_eq!(last, now, "{at}");
        }
        now.into_iter().map(|(_, state)| state).collect()
    }
}

#[test]
fn everybody_sees_who_runs_it_and_who_can_get_it() {
    let mut apart = Apart::new(3, 1);
    let (active, runs, can) = ([true, false, false], [false, true, false], [false; 3]);
    let both = [true, true, false];
    let can_get = [false, false, true];
    assert_eq!(apart.assert_shown(0), [both, can_get, can_get]);
    for at in [1, 2] {
        assert_eq!(apart.assert_shown(at), [both, can, can], "only there");
    }
    apart.run_on(0, 1);
    apart.pass(1);
    assert_eq!(
        apart.assert_shown(0),
        [[true, false, true], runs, can_get],
        "also back"
    );
    for at in [1, 2] {
        assert_eq!(apart.assert_shown(at), [active, runs, can]);
    }
    // Not to somebody who is away.
    apart.home.switch_off(2);
    apart.pass(1);
    assert_eq!(apart.assert_shown(0)[2], can);
    apart.restart(2);
    apart.pass(60);
    assert_eq!(apart.assert_shown(0)[2], can_get);
    // Not if the stick would forget it.
    apart.center(0).automation_saved(Saving::Fails);
    apart.pass(1);
    assert!(apart.assert_shown(0).iter().all(|state| !state[2]));
    apart.center(0).automation_saved(Saving::Done);
    apart.pass(1);
    assert_eq!(apart.assert_shown(0)[2], can_get);
}

#[test]
fn a_handover_that_fails_gives_the_button_back() {
    let mut apart = Apart::new(2, 1);
    let before = apart.assert_shown(0);
    // An order for a slow device has to end first, and then the other one is gone.
    apart.home.things[0].0.is_silent = |_| true;
    let device = apart.home.things[0].0.key();
    let function = LIGHT.into();
    let order = DevicesRequest::Switch {
        id: 5,
        device,
        function,
        on: true,
        agreed: true,
    };
    apart.ask(0, order);
    let kitchen = apart.home.own_key(1);
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
    apart.pass(1);
    assert!(apart.center(0).devices.seat().is_paused());
    assert!(apart.assert_shown(0).iter().all(|state| !state[2]));
    apart.home.split();
    apart.pass(60);
    assert!(!apart.center(0).devices.seat().is_paused());
    apart.assert_shown(0);
    apart.home.is_split = false;
    apart.pass(60);
    assert_eq!(apart.assert_shown(0), before);
}

/// Its stick has no file for who runs Automation, so it knows nothing about the
/// kitchen and runs Automation itself. In the kitchen, the view has to say
/// something else than that nobody is there.
#[test]
fn an_active_manager_without_a_record_is_connected_and_runs_it_itself() {
    let mut apart = Apart::separated(3, 1);
    apart.home.switch_off(0);
    apart.pass(30);
    apart.ask(2, DevicesRequest::TakeOver);
    apart.pass(30);
    assert_eq!(apart.minds[1].active, Some(true));
    apart.home.switch_off(2);
    apart.home.switch_on_without_record(2);
    apart.home.connect_things(2);
    apart.start(2);
    apart.pass(60);
    assert!(apart.minds[2].is_complete);
    assert_eq!(
        (apart.minds[1].active, apart.minds[2].active),
        (None, Some(true))
    );
    let there = apart.home.manager(1, 2).unwrap();
    assert!(there.is_active && there.contact == evolos_protocol::Contact::Connected);
    assert!(apart.assert_shown(1)[1][1], "as its own record says");
}
