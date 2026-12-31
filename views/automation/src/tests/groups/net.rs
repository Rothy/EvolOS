//! A group in the net is one node, which opens.

use super::*;
use crate::net::{Step, What};

fn shown(view: &mut Automation) -> Vec<What> {
    view.view(&mut Fonts::new(), SIZE);
    let nodes = view.net.net.nodes().iter();
    nodes.map(|node| node.what.clone()).collect()
}

fn go(view: &mut Automation, what: &What) {
    let place = shown(view).iter().position(|one| one == what).unwrap();
    view.act(Action::Net(Step::Select(place as u32)));
}

fn is_member(what: &What) -> bool {
    matches!(what, What::Member(_))
}

fn view(watched: Watched) -> Automation {
    let all = [
        window(1, "Bath", Some(false)),
        window(2, "Bath", Some(true)),
    ];
    let mut view = home(&all, Some(Tells::AfterAWhile), watched);
    let lamp = output(3, "lamp", "Hall", Some(true));
    view.event(AutomationEvent::Thing(lamp.clone()));
    // Without an automation, it is not in the net.
    tell(
        &mut view,
        8,
        &group("Lights", members([&lamp]), None),
        Watched::Well,
    );
    let second = [Member::Thing(all[0].id.clone())];
    let second = group("One window", second, Some(Tells::AtOnce));
    tell(&mut view, 9, &second, Watched::Well);
    view.act(Action::Net(Step::Open));
    view
}

#[test]
fn a_group_is_one_node_that_opens() {
    let mut view = view(Watched::Well);
    let all = shown(&mut view);
    assert_eq!(
        all.iter()
            .filter(|one| matches!(one, What::Group(_)))
            .count(),
        2
    );
    assert!(!all.iter().any(is_member) && !all.contains(&What::Group(8)));

    go(&mut view, &What::Group(7));
    assert_eq!(
        shown(&mut view).iter().filter(|one| is_member(one)).count(),
        2
    );
    for text in [
        "One is open for 15 minutes",
        "in",
        "Windows, Downstairs",
        "1 of 2 is open.",
        "tells",
        "You",
        "belongs to",
        "EvolOS tells you once one contact of \"Windows, Downstairs\" is open for 15 minutes.",
    ] {
        assert!(says(&mut view, text), "{text}");
    }
    // It stays open while one of its members is in the middle.
    let member = shown(&mut view).into_iter().find(is_member).unwrap();
    go(&mut view, &member);
    assert!(shown(&mut view).contains(&member) && view.net.selected.is_some());
    assert!(says(&mut view, "Windows, Downstairs"));
    view.act(Action::Net(Step::ToWhole));
    assert!(!shown(&mut view).iter().any(is_member), "and closes again");
    go(&mut view, &What::Group(9));
    assert_eq!(
        shown(&mut view).iter().filter(|one| is_member(one)).count(),
        1
    );
}

#[test]
fn the_only_group_is_in_the_middle_at_once() {
    let all = [window(1, "Bath", Some(false))];
    let mut view = home(&all, Some(Tells::AtOnce), Watched::Well);
    view.act(Action::Net(Step::Open));
    assert!(shown(&mut view).iter().any(is_member));
    assert!(
        !says(&mut view, "Show the whole net"),
        "it says nothing more"
    );
    // It disappears while it is in the middle.
    view.event(AutomationEvent::GroupGone(7));
    assert!(says(&mut view, "No automations yet"));
}

#[test]
fn each_state_of_a_group_has_its_look() {
    let since = NOW - Duration::from_secs(25 * 60);
    for (watched, text) in [
        (Watched::Alert { since }, "Should be closed, is open"),
        (Watched::Silent { since }, "Not reached for 25 minutes"),
        (Watched::Gone, "Something in it does not exist any more"),
        (
            Watched::Away { since },
            "EvolOS has not reached your devices for 25 minutes.",
        ),
    ] {
        let mut view = view(watched);
        go(&mut view, &What::Group(7));
        assert!(says(&mut view, text), "{text}");
    }
}

#[test]
fn a_state_that_changes_is_seen_in_the_net() {
    let mut view = view(Watched::Well);
    go(&mut view, &What::Group(7));
    assert!(says(&mut view, "1 of 2 is open."));
    view.event(AutomationEvent::Thing(window(1, "Bath", Some(true))));
    assert!(says(&mut view, "All 2 are closed."));
}
