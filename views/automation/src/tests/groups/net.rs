//! A group that EvolOS watches is an automation in the net: its contacts start it, and a
//! person hears of it.

use super::*;
use crate::net::{Kind, NetView, Source, Step};

/// Selects the group with this number, wherever it stands.
fn select(view: &mut Automation, number: u32) {
    view.act(Action::Net(Step::Pick(Source::Group(number))));
    view.view(&mut Fonts::new(), SIZE);
}

fn is_there(net: &NetView, number: u32) -> bool {
    net.sources().contains(&Source::Group(number))
}

fn view(watched: Watched) -> Automation {
    let all = [
        window(1, "Bath", Some(false)),
        window(2, "Bath", Some(true)),
    ];
    let mut view = home(&all, Some(Tells::AfterAWhile), watched);
    let lamp = output(3, "lamp", "Hall", Some(true));
    view.event(AutomationEvent::Thing(lamp.clone()));
    // EvolOS does not watch it, so it is not in the net.
    tell(
        &mut view,
        8,
        &group("Lights", members([&lamp]), None),
        Watched::Well,
    );
    let second = [Member::Thing(all[0].id.clone())];
    let second = group("One window", second, Some(Tells::AtOnce));
    tell(&mut view, 9, &second, Watched::Well);
    view.act(Action::Net(Step::ToNet));
    view.view(&mut Fonts::new(), SIZE);
    view
}

#[test]
fn a_group_starts_something_in_the_net() {
    let mut view = view(Watched::Well);
    assert!(is_there(&view.net, 7) && is_there(&view.net, 9));
    assert!(!is_there(&view.net, 8));
    for text in ["Windows, Downstairs", "One window", "Bath", "You"] {
        assert!(says(&mut view, text), "{text}");
    }
    select(&mut view, 7);
    for text in [
        "open for 15 minutes",
        "EvolOS tells you once one contact of \"Windows, Downstairs\" is open for 15 minutes.",
        "Show it in Things",
    ] {
        assert!(says(&mut view, text), "{text}");
    }
    // Its state and its contacts are on the other page.
    view.act(Action::Net(Step::ShowThing));
    assert!(says(&mut view, "1 of 2 is open: window of Board 1."));
    assert!(says(&mut view, "Back to the net"));
}

#[test]
fn a_group_without_an_automation_is_not_there_any_more() {
    let all = [window(1, "Bath", Some(false))];
    let mut view = home(&all, Some(Tells::AtOnce), Watched::Well);
    view.act(Action::Net(Step::ToNet));
    select(&mut view, 7);
    assert!(says(&mut view, "Show it in Things"));
    // It disappears while a person looks at it.
    view.event(AutomationEvent::GroupGone(7));
    assert!(says(&mut view, "Nothing happens by itself yet"));
    assert!(!says(&mut view, "Show it in Things"));
}

#[test]
fn each_state_of_a_group_has_its_words() {
    let since = NOW - Duration::from_secs(25 * 60);
    for (watched, text) in [
        (Watched::Alert { since }, "should be closed, is open"),
        (Watched::Silent { since }, "not reached for 25 minutes"),
        (Watched::Gone, "something in it is missing"),
        (
            Watched::Away { since },
            "EvolOS has not reached your devices for 25 minutes.",
        ),
    ] {
        let mut view = view(watched);
        assert!(says(&mut view, text), "{text}");
        // Up to its type.
        view.act(Action::Net(Step::Starts(Some(Kind::Contacts))));
        select(&mut view, 7);
        assert!(says(&mut view, text), "{text}");
    }
}
