//! Two networks: the second one, a move on trial, and the way back.

use evolos_device::{Failed, Networks, Trouble, Used};

use super::*;
use crate::network::{CONFIRM, LOOK};

/// Somebody who may change everything, and who reaches the device over the
/// network.
const EVOLOS: PublicKey = PublicKey([9; 32]);

/// A device in the network "old", which EvolOS reaches.
fn ready(board: &Fake) -> Node<Fake> {
    let mut node = at_home(board);
    let reply = ask(
        &mut node,
        Request::AddOwner(Owner {
            name: "EvolOS".try_into().unwrap(),
            key: EVOLOS,
            rights: Rights::ALL,
        }),
    );
    assert!(matches!(reply, Reply::Owners { .. }), "{reply:?}");
    node
}

fn networks(node: &mut Node<Fake>) -> Networks {
    match ask(node, Request::Networks) {
        Reply::Networks(networks) => networks,
        other => panic!("{other:?}"),
    }
}

/// First, second and the one in use.
fn known(node: &mut Node<Fake>) -> (Option<String>, Option<String>, Option<Used>) {
    let all = networks(node);
    let text = |name: Option<evolos_device::NetworkName>| name.map(|name| name.as_str().into());
    (text(all.first), text(all.second), all.used)
}

fn names(
    first: &str,
    second: Option<&str>,
    used: Used,
) -> (Option<String>, Option<String>, Option<Used>) {
    (Some(first.into()), second.map(Into::into), Some(used))
}

fn connect(node: &mut Node<Fake>) {
    node.network_connected(node.network().0, &home(), -50);
}

fn fail(node: &mut Node<Fake>, times: usize) {
    for _ in 0..times {
        node.network_failed(node.network().0, NetworkProblem::Password);
    }
}

fn wait(board: &Fake, node: &mut Node<Fake>, milliseconds: u64) {
    board.0.borrow_mut().milliseconds += milliseconds;
    node.run();
}

fn confirm(node: &mut Node<Fake>, which: Used, keep_other: bool) -> Reply {
    ask_as(
        node,
        Asker::Owner(EVOLOS),
        Request::Confirm { which, keep_other },
    )
}

fn other_password(name: &str) -> Access {
    Access {
        password: Password("another secret".try_into().unwrap()),
        ..access(name)
    }
}

fn is_kept(board: &Fake, text: &str) -> bool {
    let world = board.0.borrow();
    let mut slots = world.slots.iter();
    slots.any(|slot| slot.windows(text.len()).any(|part| part == text.as_bytes()))
}

fn refused(refusal: Refusal) -> Reply {
    Reply::Refused(refusal)
}

/// The reason for all of this: the password is there before the router changes.
#[test]
fn a_new_password_is_used_as_soon_as_the_old_one_fails() {
    let board = Fake::new();
    let mut node = ready(&board);
    let turn = node.network().0;
    ask(&mut node, Request::Prepare(other_password("old")));
    assert_eq!(node.network(), (turn, Some(access("old"))), "it stays");
    assert_eq!(known(&mut node), names("old", Some("old"), Used::First));

    fail(&mut node, 3);
    assert_eq!(node.network().1, Some(other_password("old")));
    let failed = Failed {
        which: Used::First,
        name: "old".try_into().unwrap(),
        trouble: Trouble::Problem(NetworkProblem::Password),
    };
    assert_eq!(networks(&mut node).last, Some(failed));
    connect(&mut node);
    let turn = node.network().0;
    let reply = confirm(&mut node, Used::Second, false);
    assert!(matches!(reply, Reply::Networks(_)), "{reply:?}");
    assert_eq!(known(&mut node), names("old", None, Used::First));
    assert_eq!(networks(&mut node).last, None);
    assert_eq!(node.network().0, turn, "it stays connected");
    assert!(
        !is_kept(&board, "secret of old"),
        "the old password is gone"
    );
    assert_eq!(board.restart().network().1, Some(other_password("old")));
}

/// A mistyped password cannot be noticed before. The way out is the old one in
/// the router.
#[test]
fn the_old_password_works_again_until_somebody_confirms() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Prepare(other_password("old")));
    for round in 0..100 {
        assert_eq!(node.network().1, Some(access("old")), "{round}");
        fail(&mut node, 3);
        assert_eq!(node.network().1, Some(other_password("old")), "{round}");
        fail(&mut node, 3);
    }
    connect(&mut node);
    assert_eq!(known(&mut node), names("old", Some("old"), Used::First));
    fail(&mut node, 3);
    let mut node = board.restart();
    assert_eq!(node.network().1, Some(access("old")));
    assert_eq!(known(&mut node), names("old", Some("old"), Used::First));
}

#[test]
fn a_few_lost_connections_over_time_are_no_reason_to_leave() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Prepare(access("new")));
    for _ in 0..10 {
        fail(&mut node, 2);
        connect(&mut node);
    }
    assert_eq!(target(&node).as_deref(), Some("old"));
}

#[test]
fn a_move_stays_only_if_somebody_confirms_it() {
    for keep_other in [false, true] {
        let board = Fake::new();
        let mut node = ready(&board);
        ask(&mut node, Request::Prepare(access("spare")));
        ask(&mut node, Request::Move(access("new")));
        connect(&mut node);
        wait(&board, &mut node, 0);
        wait(&board, &mut node, 20_000);
        assert_eq!(networks(&mut node).back_in, Some(100));
        assert_eq!(known(&mut node), names("old", Some("spare"), Used::Trial));
        // An older EvolOS sees that it is not decided yet.
        assert_eq!(
            status(&mut node).change,
            Change::Trying("new".try_into().unwrap())
        );
        assert_eq!(target(&board.restart()).as_deref(), Some("old"));

        let turn = node.network().0;
        confirm(&mut node, Used::Trial, keep_other);
        let second = keep_other.then_some("old");
        assert_eq!(known(&mut node), names("new", second, Used::First));
        assert_eq!(
            status(&mut node).change,
            Change::Accepted("new".try_into().unwrap())
        );
        wait(&board, &mut node, 10 * CONFIRM);
        assert_eq!(node.network().0, turn, "it stays connected");
        assert_eq!(
            known(&mut board.restart()),
            names("new", second, Used::First)
        );
        assert_eq!(is_kept(&board, "secret of old"), keep_other);
        assert!(!is_kept(&board, "secret of spare"));
    }
}

#[test]
fn a_move_that_nobody_confirms_ends_in_the_old_network() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Move(access("new")));
    connect(&mut node);
    wait(&board, &mut node, 0);
    // Coming and going does not make it longer.
    fail(&mut node, 1);
    wait(&board, &mut node, CONFIRM - 1);
    connect(&mut node);
    assert_eq!(known(&mut node).2, Some(Used::Trial));
    wait(&board, &mut node, 1);
    assert_eq!(known(&mut node), names("old", None, Used::First));
    let last = Failed {
        which: Used::Trial,
        name: "new".try_into().unwrap(),
        trouble: Trouble::NotConfirmed,
    };
    assert_eq!(networks(&mut node).last, Some(last.clone()));
    assert_eq!(
        status(&mut node).change,
        Change::Failed("new".try_into().unwrap(), NetworkProblem::Other)
    );
    // The reason is still there after a bumpy way back.
    fail(&mut node, 2);
    connect(&mut node);
    assert_eq!(networks(&mut node).last, Some(last));
    assert_eq!(
        confirm(&mut node, Used::Trial, false),
        refused(Refusal::NotInUse),
        "too late"
    );
    assert!(!is_kept(&board, "secret of new"));
}

#[test]
fn a_move_that_does_not_get_in_goes_back() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Move(access("new")));
    wait(&board, &mut node, 10 * CONFIRM);
    assert_eq!(
        networks(&mut node).back_in,
        None,
        "it counts from the connection"
    );
    fail(&mut node, 3);
    assert_eq!(known(&mut node), names("old", None, Used::First));
    assert_eq!(
        networks(&mut node).last.map(|last| last.trouble),
        Some(Trouble::Problem(NetworkProblem::Password))
    );
}

/// Otherwise a late yes could keep the wrong password, and both have one name.
#[test]
fn only_the_network_in_use_can_be_confirmed() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Prepare(other_password("old")));
    for which in [Used::Second, Used::Trial] {
        assert_eq!(confirm(&mut node, which, false), refused(Refusal::NotInUse));
    }
    fail(&mut node, 1);
    assert_eq!(
        confirm(&mut node, Used::First, false),
        refused(Refusal::NotInUse),
        "it is not connected"
    );
    connect(&mut node);
    assert_eq!(known(&mut node), names("old", Some("old"), Used::First));
    // This takes back what nobody needs any more.
    confirm(&mut node, Used::First, false);
    assert_eq!(known(&mut node), names("old", None, Used::First));
    assert!(!is_kept(&board, "another secret"));
}

#[test]
fn nothing_new_begins_before_the_last_thing_is_settled() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Move(access("new")));
    let more = [
        Request::Move(access("third")),
        Request::Prepare(access("third")),
    ];
    for request in &more {
        assert_eq!(
            ask(&mut node, request.clone()),
            refused(Refusal::NotConfirmed)
        );
    }
    fail(&mut node, 3);
    connect(&mut node);
    ask(&mut node, Request::Prepare(access("new")));
    fail(&mut node, 3);
    connect(&mut node);
    assert_eq!(known(&mut node), names("old", Some("new"), Used::Second));
    for request in &more {
        assert_eq!(
            ask(&mut node, request.clone()),
            refused(Refusal::NotConfirmed)
        );
    }
    // Whoever has the cable can always join and leave.
    ask(&mut node, Request::Join(access("third")));
    connect(&mut node);
    assert_eq!(known(&mut node), names("third", None, Used::First));
    assert!(!is_kept(&board, "secret of old") && !is_kept(&board, "secret of new"));
    ask(&mut node, Request::Prepare(access("new")));
    ask(&mut node, Request::Leave);
    assert_eq!(known(&mut node), (None, None, None));
    assert!(!is_kept(&board, "secret"));
}

#[test]
fn a_join_that_fails_changes_nothing() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Prepare(access("new")));
    ask(&mut node, Request::Join(access("third")));
    fail(&mut node, 3);
    assert_eq!(known(&mut node), names("old", Some("new"), Used::First));
    assert_eq!(
        known(&mut board.restart()),
        names("old", Some("new"), Used::First)
    );
}

#[test]
fn the_first_network_is_looked_for_once_an_hour() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Prepare(access("new")));
    fail(&mut node, 3);
    connect(&mut node);
    wait(&board, &mut node, 0);
    wait(&board, &mut node, LOOK - 1);
    assert_eq!(node.looks_for(), None);
    for _ in 0..2 {
        wait(&board, &mut node, LOOK);
        assert_eq!(node.looks_for().as_deref(), Some("old"));
        node.network_heard(node.network().0, false);
        assert_eq!(node.looks_for(), None);
        assert_eq!(known(&mut node).2, Some(Used::Second), "it stays");
        wait(&board, &mut node, 0);
    }
    wait(&board, &mut node, LOOK);
    let turn = node.network().0;
    node.network_heard(turn.wrapping_sub(1), true);
    assert_eq!(
        known(&mut node).2,
        Some(Used::Second),
        "this was about something else"
    );
    node.network_heard(turn, true);
    assert_eq!(known(&mut node).2, Some(Used::First));
    assert_ne!(node.network().0, turn);
    // It was there, but does not let the device in.
    fail(&mut node, 3);
    assert_eq!(known(&mut node).2, Some(Used::Second));
}

/// The old password of the same router can only fail, and the device would be
/// away for minutes each time.
#[test]
fn nobody_looks_for_a_first_network_with_the_same_name() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Prepare(other_password("old")));
    fail(&mut node, 3);
    connect(&mut node);
    for _ in 0..5 {
        wait(&board, &mut node, LOOK);
        assert_eq!(node.looks_for(), None);
    }
    assert_eq!(known(&mut node).2, Some(Used::Second));
}

#[test]
fn what_cannot_be_saved_changes_nothing() {
    let board = Fake::new();
    let mut node = ready(&board);
    let turn = node.network().0;
    board.0.borrow_mut().power = Some(100);
    assert_eq!(
        ask(&mut node, Request::Prepare(access("new"))),
        refused(Refusal::NotSaved)
    );
    board.0.borrow_mut().power = None;
    assert_eq!(known(&mut node), names("old", None, Used::First));
    ask(&mut node, Request::Move(access("new")));
    connect(&mut node);
    board.0.borrow_mut().power = Some(100);
    assert_eq!(
        confirm(&mut node, Used::Trial, false),
        refused(Refusal::NotSaved)
    );
    assert_eq!(
        known(&mut node),
        names("old", None, Used::Trial),
        "it can be tried again"
    );
    assert_ne!(node.network().0, turn);
    assert_eq!(target(&board.restart()).as_deref(), Some("old"));
}

#[test]
fn a_power_cut_while_saving_leaves_one_that_works() {
    for bytes in 0..=2 * MAX_KEPT {
        let board = Fake::new();
        let mut node = ready(&board);
        ask(&mut node, Request::Prepare(access("new")));
        fail(&mut node, 3);
        connect(&mut node);
        board.0.borrow_mut().power = Some(bytes);
        confirm(&mut node, Used::Second, false);
        let now = known(&mut board.restart());
        let before = names("old", Some("new"), Used::First);
        assert!(
            now == before || now == names("new", None, Used::First),
            "{bytes}: {now:?}"
        );
    }
}

/// So going back to an older firmware does not lose the network.
#[test]
fn an_older_firmware_still_finds_the_first_network() {
    let board = Fake::new();
    let mut node = ready(&board);
    ask(&mut node, Request::Prepare(access("new")));
    let mut old = board.restart();
    let first = kept::load::<Option<Access>>(&mut old.board, Place::Network);
    assert_eq!(first, Ok(Some(Some(access("old")))));
    assert!(kept::save(
        &mut old.board,
        Place::Network,
        &first.unwrap().unwrap()
    ));
    assert_eq!(known(&mut board.restart()), names("old", None, Used::First));
}

#[test]
fn only_whoever_may_can_change_networks() {
    let board = Fake::new();
    let mut node = ready(&board);
    let looker = PublicKey([8; 32]);
    ask(
        &mut node,
        Request::AddOwner(Owner {
            name: "Looker".try_into().unwrap(),
            key: looker,
            rights: Rights {
                observe: true,
                control: true,
                develop: false,
            },
        }),
    );
    let change = Request::Confirm {
        which: Used::First,
        keep_other: true,
    };
    for request in [
        Request::Prepare(access("new")),
        Request::Move(access("new")),
        change.clone(),
    ] {
        assert_eq!(
            ask_as(&mut node, Asker::Owner(looker), request),
            refused(Refusal::NotAllowed(Right::Develop))
        );
    }
    let reply = ask_as(&mut node, Asker::Owner(looker), Request::Networks);
    assert!(matches!(reply, Reply::Networks(_)));
    assert_eq!(ask(&mut node, change), refused(Refusal::OnlyNetwork));
}

#[test]
fn no_password_is_shown() {
    let board = Fake::new();
    let mut node = ready(&board);
    let mut texts = vec![];
    for request in [
        Request::Prepare(access("spare")),
        Request::Move(access("new")),
        Request::Networks,
    ] {
        texts.push(format!("{request:?}"));
        texts.push(format!("{:?}", ask(&mut node, request)));
    }
    assert!(
        texts.iter().all(|text| !text.contains("secret")),
        "{texts:?}"
    );
}
