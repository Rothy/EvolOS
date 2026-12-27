//! Several EvolOS that manage the same device.

use evolos_device::{MAX_STEP, Managers};

use super::*;

struct Unit {
    board: Fake,
    node: Node<Fake>,
    one: Owner,
    two: Owner,
}

/// "one" leads with the number 1.
fn unit() -> Unit {
    let board = Fake::new();
    let mut node = board.restart();
    describe(&mut node, &[output("light", 3, false, false)]);
    let [one, two] = ["one", "two"].map(|text| owner(text, Rights::ALL));
    add(&mut node, &one);
    let reply = ask(&mut node, set(1, 0, &[&one, &two], &one));
    assert!(matches!(reply, Reply::Managers(_)), "{reply:?}");
    Unit {
        board,
        node,
        one,
        two,
    }
}

fn set(number: u32, counter: u32, all: &[&Owner], leader: &Owner) -> Request {
    Request::SetManagers(Managers {
        number,
        counter,
        all: all.iter().map(|&owner| owner.clone()).collect(),
        leader: Some(leader.key),
    })
}

fn on(is_on: bool) -> Request {
    Request::Switch {
        name: name("light"),
        on: is_on,
    }
}

impl Unit {
    fn by(&mut self, owner: &Owner, request: Request) -> Reply {
        ask_as(&mut self.node, Asker::Owner(owner.key), request)
    }

    fn leads(&mut self) -> (u32, Option<PublicKey>) {
        match ask(&mut self.node, Request::Managers) {
            Reply::Managers(managers) => (managers.number, managers.leader),
            other => panic!("{other:?}"),
        }
    }
}

const NOT_ONE: Reply = Reply::Refused(Refusal::NotLeading { number: 1 });
const WRONG: Reply = Reply::Refused(Refusal::ManagerList);

#[test]
fn only_the_leader_gives_orders_and_all_may_read() {
    let mut unit = unit();
    let (one, two) = (unit.one.clone(), unit.two.clone());
    assert_eq!(unit.by(&one, on(true)), Reply::State { on: true });
    assert_eq!(unit.by(&two, on(false)), NOT_ONE);
    let offer = update_requests().into_iter().chain([
        Request::Rename(name("new")),
        Request::Leave,
        Request::SetRule(blinking()),
        Request::Permit(permitted()),
    ]);
    for request in offer {
        assert_eq!(unit.by(&two, request.clone()), NOT_ONE, "{request:?}");
    }
    for request in [
        Request::About,
        Request::Read {
            name: name("light"),
        },
        Request::Rules,
        Request::Owners,
        Request::Managers,
    ] {
        let reply = unit.by(&two, request.clone());
        assert!(!matches!(reply, Reply::Refused(_)), "{request:?} {reply:?}");
    }
}

#[test]
fn the_highest_number_leads_also_after_a_restart() {
    let mut unit = unit();
    let (one, two) = (unit.one.clone(), unit.two.clone());
    assert!(matches!(
        unit.by(&two, Request::Lead(2)),
        Reply::Managers(_)
    ));
    let newer = Reply::Refused(Refusal::NotLeading { number: 2 });
    for _ in 0..2 {
        assert_eq!(unit.leads(), (2, Some(two.key)));
        assert_eq!(unit.by(&one, on(true)), newer);
        assert_eq!(unit.by(&one, Request::Lead(1)), newer);
        assert_eq!(unit.by(&two, on(true)), Reply::State { on: true });
        unit.node = unit.board.restart();
    }
    // Saying the same again changes nothing, and the old one can come back.
    unit.by(&two, Request::Lead(2));
    unit.by(&one, Request::Lead(3));
    assert_eq!(unit.leads(), (3, Some(one.key)));
}

#[test]
fn with_the_same_number_every_device_chooses_the_same_one() {
    for first_is_one in [true, false] {
        let mut unit = unit();
        let mut both = [unit.one.clone(), unit.two.clone()];
        let highest = both.iter().map(|owner| owner.key.0).max().unwrap();
        if !first_is_one {
            both.reverse();
        }
        for owner in &both {
            unit.by(owner, Request::Lead(5));
        }
        assert_eq!(unit.leads(), (5, Some(PublicKey(highest))));
    }
}

#[test]
fn nobody_can_take_the_highest_number_there_is() {
    let mut unit = unit();
    let two = unit.two.clone();
    assert_eq!(unit.by(&two, Request::Lead(u32::MAX)), NOT_ONE);
    assert_eq!(unit.by(&two, Request::Lead(MAX_STEP + 2)), NOT_ONE);
    unit.by(&two, Request::Lead(MAX_STEP + 1));
    assert_eq!(unit.leads(), (MAX_STEP + 1, Some(two.key)));
}

#[test]
fn somebody_who_is_no_manager_never_leads_and_is_not_concerned() {
    let mut unit = unit();
    let pc = owner("PC", Rights::ALL);
    add(&mut unit.node, &pc);
    let only_cable = Reply::Refused(Refusal::OnlyCable);
    assert_eq!(unit.by(&pc, Request::Lead(9)), only_cable);
    assert_eq!(unit.by(&pc, set(1, 1, &[&pc], &pc)), only_cable);
    assert_eq!(unit.by(&pc, on(true)), Reply::State { on: true });
    let stranger = owner("stranger", Rights::ALL);
    assert!(matches!(
        unit.by(&stranger, Request::Lead(9)),
        Reply::Refused(_)
    ));
    assert_eq!(ask(&mut unit.node, Request::Lead(9)), WRONG);
    assert_eq!(unit.leads(), (1, Some(unit.one.key)));
}

#[test]
fn a_removed_manager_loses_all_access() {
    let mut unit = unit();
    let (one, two) = (unit.one.clone(), unit.two.clone());
    let reply = unit.by(&one, set(1, 1, &[&one], &one));
    assert!(matches!(reply, Reply::Managers(_)));
    for _ in 0..2 {
        assert!(!unit.node.knows(&two.key));
        for request in [Request::About, on(true), Request::Lead(2)] {
            assert!(matches!(unit.by(&two, request), Reply::Refused(_)));
        }
        unit.node = unit.board.restart();
    }
    // A late message with the older list does not bring it back.
    assert_eq!(unit.by(&one, set(1, 1, &[&one, &two], &one)), WRONG);
}

#[test]
fn the_leader_can_give_nobody_more_than_it_has() {
    let mut unit = unit();
    let little = Rights {
        develop: false,
        ..Rights::ALL
    };
    let one = Owner {
        rights: little,
        ..unit.one.clone()
    };
    let two = unit.two.clone();
    ask(&mut unit.node, set(1, 1, &[&one, &two], &one));
    let more = Owner {
        rights: Rights::ALL,
        ..one.clone()
    };
    let new = owner("new", Rights::ALL);
    let modest = Owner {
        rights: little,
        ..new.clone()
    };
    let pc = owner("PC", Rights::ALL);
    add(&mut unit.node, &pc);
    let refused = [
        set(1, 2, &[&more, &two], &one),
        set(1, 2, &[&one, &two, &new], &one),
        // The access of a PC that is no manager does not belong to the unit.
        set(1, 2, &[&one, &two, &pc], &one),
        set(1, 2, &[&two], &two),
        set(2, 2, &[&one, &two], &one),
        Request::SetManagers(Managers::default()),
    ];
    for request in refused {
        assert_eq!(unit.by(&one, request.clone()), WRONG, "{request:?}");
    }
    // Somebody who had more before keeps it.
    let reply = unit.by(&one, set(1, 2, &[&one, &two, &modest], &one));
    assert!(matches!(reply, Reply::Managers(_)), "{reply:?}");
    assert_eq!(unit.node.rights(&modest.key), Some(little));
    assert_eq!(unit.node.rights(&two.key), Some(Rights::ALL));
}

#[test]
fn the_cable_is_always_the_way_out() {
    let mut unit = unit();
    let (one, two) = (unit.one.clone(), unit.two.clone());
    unit.by(&two, Request::Lead(900));
    ask(&mut unit.node, set(1, 0, &[&one], &one));
    assert_eq!(unit.leads(), (1, Some(one.key)));
    assert!(!unit.node.knows(&two.key));
    // Without the leader, any other manager can go on.
    ask(&mut unit.node, set(1, 0, &[&one, &two], &one));
    ask(&mut unit.node, Request::RemoveOwner(one.key));
    assert_eq!(unit.leads(), (1, None));
    assert_eq!(unit.by(&two, on(true)), NOT_ONE);
    unit.by(&two, Request::Lead(1));
    assert_eq!(unit.leads(), (1, Some(two.key)));
    // The last leader stays an owner when the unit ends.
    ask(&mut unit.node, Request::SetManagers(Managers::default()));
    assert_eq!(owners(&mut unit.node).1, core::slice::from_ref(&two));
    assert_eq!(unit.by(&two, on(true)), Reply::State { on: true });
}

#[test]
fn a_list_that_does_not_fit_changes_nothing() {
    let mut unit = unit();
    let (one, two) = (unit.one.clone(), unit.two.clone());
    let nobody = Managers {
        all: core::iter::once(one.clone()).collect(),
        ..Managers::default()
    };
    for request in [
        set(1, 1, &[&one, &one], &one),
        set(1, 1, &[&one], &two),
        set(1, 1, &[], &one),
        Request::SetManagers(nobody),
    ] {
        assert_eq!(ask(&mut unit.node, request), WRONG);
    }
    for text in ["PC", "phone"] {
        add(&mut unit.node, &owner(text, Rights::ALL));
    }
    let three = owner("three", Rights::ALL);
    assert_eq!(
        unit.by(&one, set(1, 1, &[&one, &two, &three], &one)),
        Reply::Refused(Refusal::TooManyOwners)
    );
    assert_eq!(owners(&mut unit.node).1.len(), 4);
}

#[test]
fn a_new_leader_starts_an_update_again() {
    let mut unit = unit();
    let (one, two) = (unit.one.clone(), unit.two.clone());
    let (_, shown) = publisher(1);
    ask(&mut unit.node, Request::Trust(shown));
    let content = [1; 100];
    unit.by(&one, Request::Update(offer(1, &content)));
    assert_eq!(unit.by(&one, part(&content, 0)), Reply::Next(100));
    unit.by(&two, Request::Lead(2));
    assert_eq!(
        unit.by(&two, Request::Install),
        Reply::Refused(Refusal::NoUpdate)
    );
}

/// The form before there were managers, so an update can go back.
#[test]
fn an_older_firmware_still_finds_the_owners() {
    let mut unit = unit();
    let mut board = Fake(unit.board.0.clone(), FakeBus(unit.board.0.clone()));
    let old = kept::load::<Owners>(&mut board, Place::Owners);
    let old = old.unwrap().unwrap();
    assert_eq!(old.as_slice(), owners(&mut unit.node).1);
    // And the new one finds no unit in what the old one saved.
    assert!(kept::save_only(&mut board, Place::Owners, &old));
    unit.node = unit.board.restart();
    assert_eq!(unit.leads(), (0, None));
    let two = unit.two.clone();
    assert_eq!(unit.by(&two, on(true)), Reply::State { on: true });
}

#[test]
fn a_power_cut_leaves_the_owners_and_the_leader_together() {
    for left in [0, 1, 50, MAX_KEPT - 1, MAX_KEPT] {
        let mut unit = unit();
        let (one, two) = (unit.one.clone(), unit.two.clone());
        unit.board.0.borrow_mut().power = Some(left);
        unit.by(&two, Request::Lead(2));
        unit.node = unit.board.restart();
        let leads = unit.leads();
        assert!(
            leads == (1, Some(one.key)) || leads == (2, Some(two.key)),
            "{left}: {leads:?}"
        );
        assert_eq!(owners(&mut unit.node).1.len(), 2);
    }
}
