//! Another manager becomes the active one, and at most one is right in the end,
//! whatever breaks on the way.

use std::time::Duration;

use evolos_device::{Owner, Owners, PublicKey, Reply, Rights};
use evolos_protocol::{ChangeProblem, Changing, Contact, DevicesEvent, DevicesRequest, MAX_LOST};

use crate::{
    Input, Output,
    managers_tests::{Home, device},
    tests::{address, output},
};

const DONE: Changing = Changing::Done;

fn failed(problem: ChangeProblem) -> Changing {
    Changing::Failed(problem)
}

impl Home {
    fn key(&self, at: usize) -> PublicKey {
        self.pcs[at].center.own_key().unwrap()
    }

    fn changing(&mut self, at: usize) -> Vec<Changing> {
        let events = self.pcs[at].events.iter();
        let all = events.filter_map(|event| match event {
            DevicesEvent::Changing(changing) => Some(*changing),
            _ => None,
        });
        let all = all.collect();
        let is_other = |event: &DevicesEvent| !matches!(event, DevicesEvent::Changing(_));
        self.pcs[at].events.retain(is_other);
        all
    }

    /// Which of them believe to be the active manager.
    fn active(&mut self) -> Vec<usize> {
        let count = self.pcs.len();
        let is_active = |pc: &usize| self.pcs[*pc].center.devices.own_unit().is_some();
        (0..count).filter(is_active).collect()
    }

    fn number(&self, at: usize) -> u32 {
        let unit = self.pcs[at].center.devices.unit();
        unit.unwrap().role.version.number
    }

    fn rename(&mut self, at: usize, which: usize, name: &str) {
        let (device, name) = (device(which), name.into());
        self.ask(at, DevicesRequest::Rename { device, name });
    }

    fn assert_all_same(&mut self) {
        let active = self.active();
        assert_eq!(active.len(), 1, "{active:?}");
        for at in 0..self.pcs.len() {
            assert_eq!(self.names(at), self.names(active[0]), "{at}");
            let unit = |at: usize| self.pcs[at].center.devices.unit().cloned();
            assert_eq!(unit(at), unit(active[0]), "{at}");
        }
    }

    fn of_two() -> Home {
        let mut home = Home::with_unit(2, 3);
        home.join(1, "Kitchen");
        home
    }

    fn of_three() -> Home {
        let mut home = Home::with_unit(3, 3);
        home.join(1, "Kitchen");
        home.join(2, "Office");
        home
    }
}

#[test]
fn a_person_changes_the_active_manager_on_either_side() {
    let mut home = Home::of_two();
    let kitchen = home.key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.pass(5);
    assert_eq!(home.changing(0), [Changing::Waiting, DONE]);
    assert_eq!(home.active(), [1]);
    assert_eq!(home.number(1), 2);
    home.assert_all_same();
    assert_eq!(home.manager(0, 1).unwrap().contact, Contact::Connected);
    assert!(home.manager(1, 0).unwrap().has_all);

    // People change the list at both, and both get it.
    home.rename(0, 0, "Hall");
    home.rename(1, 1, "Table");
    home.pass(1);
    for at in [0, 1] {
        let names = home.names(at).into_iter().map(|(_, name)| name);
        assert_eq!(names.collect::<Vec<_>>(), ["Hall", "Table", "Lamp 2"]);
    }

    // And back, started by the passive one.
    home.changing(1);
    let first = home.key(0);
    home.ask(0, DevicesRequest::ChangeActive(first));
    home.pass(5);
    assert_eq!(home.changing(0), [Changing::Waiting, DONE]);
    assert_eq!(home.active(), [0]);
    assert_eq!(home.number(0), 3);
    home.assert_all_same();
    let lost = |event: &DevicesEvent| matches!(event, DevicesEvent::Overruled { .. });
    assert!(!home.pcs.iter().any(|pc| pc.events.iter().any(lost)));
}

#[test]
fn all_others_follow_the_new_one() {
    let mut home = Home::of_three();
    let office = home.key(2);
    home.ask(0, DevicesRequest::ChangeActive(office));
    home.pass(60);
    assert_eq!(home.active(), [2]);
    home.assert_all_same();
    for at in [0, 1] {
        assert_eq!(home.manager(at, 2).unwrap().contact, Contact::Connected);
        assert!(home.manager(2, at).unwrap().has_all);
    }
}

#[test]
fn a_person_takes_over_from_one_that_is_gone() {
    let mut home = Home::of_three();
    home.ask(1, DevicesRequest::TakeOver);
    let still_there = failed(ChangeProblem::StillThere);
    assert_eq!(home.changing(1), [still_there]);
    home.switch_off(0);
    home.pass(60);
    assert_eq!(home.active(), [0], "no program decides this");
    let kitchen = home.key(1);
    home.ask(1, DevicesRequest::ChangeActive(kitchen));
    let not_connected = failed(ChangeProblem::NotConnected);
    assert_eq!(home.changing(1), [not_connected]);
    home.ask(1, DevicesRequest::TakeOver);
    assert_eq!(home.changing(1), [DONE]);
    home.rename(1, 0, "After");
    home.pass(60);
    assert_eq!(home.names(2)[0].1, "After");

    // The old one still believes to be right, until it hears the higher number.
    home.switch_on(0);
    home.pass(60);
    assert_eq!(home.active(), [1]);
    home.assert_all_same();
    let nothing_lost = DevicesEvent::Overruled {
        lost: Vec::new(),
        more: 0,
    };
    assert!(home.pcs[0].events.contains(&nothing_lost));
}

#[test]
fn an_old_manager_says_what_only_it_knew() {
    let mut home = Home::of_two();
    for id in home.pcs[1].lines.keys().copied().collect::<Vec<_>>() {
        home.cut(1, id);
    }
    // The network between both is broken, and both go on.
    home.pcs[0].is_on = false;
    home.pass(40);
    home.ask(1, DevicesRequest::TakeOver);
    home.pcs[0].is_on = true;
    for at in 10..10 + MAX_LOST + 2 {
        let devices = &mut home.pcs[0].center.devices;
        let name = format!("New {at}");
        let place = [address("192.168.1.9:48630")];
        devices.add(device(at), &name, &place).unwrap();
    }
    home.pass(90);
    home.assert_all_same();
    assert_eq!(home.active(), [1]);
    assert_eq!(home.names(0).len(), 3);
    let overruled = home.pcs[0].events.iter().find_map(|event| match event {
        DevicesEvent::Overruled { lost, more } => Some((lost.clone(), *more)),
        _ => None,
    });
    let (lost, more) = overruled.unwrap();
    assert_eq!((lost.len(), more), (MAX_LOST, 2));
    assert_eq!(lost[0], "New 10");
}

#[test]
fn it_says_why_the_other_one_cannot_be_active() {
    let mut home = Home::of_two();
    let kitchen = home.key(1);
    home.pcs[1].center.saved(evolos_protocol::Saving::Fails);
    home.pass(11);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    let problem = failed(ChangeProblem::CannotSave);
    assert_eq!(home.changing(0), [problem]);
    home.ask(1, DevicesRequest::ChangeActive(kitchen));
    assert_eq!(home.changing(1), [Changing::Waiting, problem]);
    home.pcs[1].center.saved(evolos_protocol::Saving::Done);
    home.pass(11);
    home.lies = Some((0, |data| {
        if data.len() > 300 {
            data[250] ^= 1;
        }
    }));
    for at in 0..3 {
        home.rename(0, at, &format!("A longer name {at}"));
    }
    home.pass(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    assert!(matches!(home.changing(0)[..], [Changing::Failed(_)]));
    home.lies = None;
    home.switch_off(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    let not_connected = failed(ChangeProblem::NotConnected);
    assert_eq!(home.changing(0), [not_connected]);
    assert_eq!(home.active(), [0]);
    // Neither itself nor somebody unknown.
    for key in [home.key(0), device(3)] {
        home.ask(0, DevicesRequest::ChangeActive(key));
        assert_eq!(home.changing(0), [not_connected]);
    }
}

#[test]
fn orders_are_finished_first_and_new_ones_wait() {
    let mut home = Home::of_two();
    let lamp = device(0);
    let now = home.now;
    let devices = &mut home.pcs[0].center.devices;
    devices.know(lamp, &[output("light", 8)], "");
    let reached = Input::Connected {
        device: lamp,
        address: address("192.168.1.10:48630"),
    };
    devices.handle(reached, now);
    home.pass(1);
    let read = |id| DevicesRequest::Read {
        id,
        device: lamp,
        function: "light".into(),
    };
    home.ask(0, read(1));
    let kitchen = home.key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.ask(0, read(2));
    home.rename(0, 0, "Too late");
    let not_reached = evolos_protocol::DeviceProblem::NotReached;
    let refused = |id| DevicesEvent::Failed {
        id,
        problem: not_reached.clone(),
    };
    assert!(home.pcs[0].events.contains(&refused(2)));
    let not_taken = DevicesEvent::NotTaken {
        device: Some(lamp),
        problem: not_reached.clone(),
    };
    assert!(home.pcs[0].events.contains(&not_taken));
    home.pass(1);
    assert_eq!(home.active(), [0], "somebody still waits");
    home.pass(9);
    assert!(!home.pcs[0].events.contains(&refused(1)));
    let is_over = |event: &DevicesEvent| matches!(event, DevicesEvent::Failed { id: 1, .. });
    assert!(home.pcs[0].events.iter().any(is_over));
    home.pass(5);
    assert_eq!(home.active(), [1]);
    home.assert_all_same();
    assert_eq!(home.names(1)[0].1, "Lamp 0");
}

/// Each message of the change gets lost once, on either side.
#[test]
fn whatever_gets_lost_one_manager_stays_active() {
    let mut ends = [0; 2];
    for who in [0, 1] {
        for count in 0..12 {
            let mut home = Home::of_two();
            home.breaks = Some((who, count));
            let kitchen = home.key(1);
            home.ask(who, DevicesRequest::ChangeActive(kitchen));
            home.pass(120);
            home.assert_all_same();
            ends[home.active()[0]] += 1;
            let said = home.changing(who);
            let is_over = matches!(said.last(), Some(Changing::Done | Changing::Failed(_)));
            assert!(is_over, "{who} {count} {said:?}");
            // It still works afterwards.
            let active = home.active()[0];
            let other = home.key(1 - active);
            home.ask(active, DevicesRequest::ChangeActive(other));
            home.pass(60);
            assert_eq!(home.active(), [1 - active], "{who} {count}");
            home.assert_all_same();
        }
    }
    assert!(ends[0] > 0 && ends[1] > 0, "both ends happened: {ends:?}");
}

#[test]
fn two_that_take_over_at_once_agree_in_the_end() {
    let mut home = Home::of_three();
    home.switch_off(0);
    home.pass(40);
    for at in [1, 2] {
        home.ask(at, DevicesRequest::TakeOver);
    }
    assert_eq!(home.number(1), home.number(2));
    home.pcs[0].is_on = false;
    home.pass(150);
    let right = if home.key(1).0 > home.key(2).0 { 1 } else { 2 };
    assert_eq!(home.active(), [0, right]);
    home.switch_on(0);
    home.pass(150);
    assert_eq!(home.active(), [right]);
    home.assert_all_same();
}

/// Restarts, broken lines and wishes at any moment.
#[test]
fn after_any_trouble_all_managers_agree() {
    for seed in 1..=60_u64 {
        let mut home = Home::of_three();
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = |most: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 20) % most
        };
        let mut highest = 1;
        for _ in 0..25 {
            let (at, other) = (next(3) as usize, next(3) as usize);
            match next(7) {
                0 if home.pcs[at].is_on => home.switch_off(at),
                0 | 1 if !home.pcs[at].is_on => home.switch_on(at),
                2 if home.pcs[at].is_on => {
                    let key = home.key(other);
                    home.breaks = Some((at, next(9) as usize));
                    home.ask(at, DevicesRequest::ChangeActive(key));
                }
                3 if home.pcs[at].is_on => home.ask(at, DevicesRequest::TakeOver),
                4 if home.pcs[at].is_on => home.rename(at, other, &format!("N{}", next(99))),
                _ => {}
            }
            home.pass(next(20));
            let seen = (0..3).map(|at| home.number(at)).max().unwrap();
            assert!(seen >= highest, "a number never goes back");
            highest = seen;
        }
        home.breaks = None;
        for at in 0..3 {
            if !home.pcs[at].is_on {
                home.switch_on(at);
            }
        }
        home.pass(400);
        if home.active().is_empty() {
            // The next one lost its power before it was active. A person decides.
            let last = (0..3).max_by_key(|at| home.number(*at)).unwrap();
            home.ask(last, DevicesRequest::TakeOver);
            home.pass(200);
        }
        home.assert_all_same();
    }
}

#[test]
fn it_counts_the_devices_that_accept_a_manager() {
    let mut home = Home::of_two();
    assert_eq!(home.manager(0, 1).unwrap().known, None);
    let owner = |key| Owner {
        key,
        name: "EvolOS".try_into().unwrap(),
        rights: Rights::ALL,
    };
    let both = [home.key(0), home.key(1)];
    for (at, owners) in [(0, &both[..1]), (1, &both[..])] {
        let (device, now) = (device(at), home.now);
        let devices = &mut home.pcs[0].center.devices;
        let mut outputs = devices.handle(
            Input::Connected {
                device,
                address: address("192.168.1.10:48630"),
            },
            now,
        );
        let mut is_asked = false;
        for _ in 0..8 {
            let sent = outputs.iter().find_map(|output| match output {
                Output::Send {
                    number, request, ..
                } => Some((*number, (**request).clone())),
                _ => None,
            });
            let Some((number, request)) = sent else {
                outputs = devices.handle(Input::Nothing, now);
                continue;
            };
            is_asked |= request == evolos_device::Request::Owners;
            let reply = Reply::Owners {
                key: None,
                owners: Owners::from_iter(owners.iter().copied().map(owner)),
            };
            let reply = Box::new(match request {
                evolos_device::Request::Owners => reply,
                _ => Reply::Refused(evolos_device::Refusal::NotUnderstood),
            });
            outputs = devices.handle(
                Input::Reply {
                    device,
                    number,
                    reply,
                },
                now,
            );
        }
        assert!(is_asked);
    }
    home.pass(11);
    for at in [0, 1] {
        assert_eq!(home.manager(at, 1).unwrap().known, Some(1), "{at}");
    }
    assert_eq!(home.manager(0, 0).unwrap().known, Some(2));
    home.pass(Duration::from_secs(5).as_secs());
}
