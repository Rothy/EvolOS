use alloc::{string::String, vec, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    Contact, DevicesEvent, DevicesRequest, ManagerInfo, RemoteChoice, RemoteEnd, RemoteSession,
    TimeEvent, TimeSource, UnitInfo, Visit, What,
};
use evolos_setup::clock::Clock;

use crate::{Action, Devices, state::Question};

/// 24 December 2026, 15:04:30.
const NOW: u64 = 1_798_124_670;

fn unit() -> DevicesEvent {
    DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: vec![ManagerInfo {
            key: PublicKey([1; 32]),
            name: "Kitchen".into(),
            is_active: true,
            is_me: true,
            contact: Contact::None,
            has_all: true,
            cannot_save: false,
            known: None,
            runs_automation: true,
            can_run_automation: false,
        }],
    }))
}

fn visit(name: &str, ago: u64, seconds: Option<u32>, what: What) -> Visit {
    Visit {
        began: Some(NOW - ago),
        seconds,
        who: PublicKey([2; 32]),
        name: name.into(),
        what,
        end: seconds.map(|_| RemoteEnd::Closed),
    }
}

fn opened() -> Devices {
    let mut view = Devices::default();
    let mut clock = Clock::default();
    let (started, source) = (NOW * 1000, TimeSource::Network);
    clock.event(TimeEvent::Time { started, source });
    view.set_clock(clock);
    view.set_shown(true);
    view.event(unit());
    view.event(DevicesEvent::Remote {
        choice: RemoteChoice::default(),
        was_asked: true,
        can_save: true,
    });
    assert_eq!(view.take_effects(), [], "nobody looks at it");
    view.act(Action::AskUnit);
    assert_eq!(view.take_effects(), [DevicesRequest::ReadVisits]);
    assert_eq!(view.take_effects(), [], "once");
    view
}

fn text(view: &mut Devices) -> String {
    let items = view.view(&mut Fonts::new(), (1366, 1600));
    let texts = items.iter().filter_map(|item| match &item.shape {
        Shape::Text { text, .. } => Some(text.as_str()),
        _ => None,
    });
    let all = texts.collect::<Vec<_>>().join(" ");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has(view: &mut Devices, action: Action) -> bool {
    view.view(&mut Fonts::new(), (1366, 1600));
    view.stops.iter().any(|stop| stop.action == action)
}

#[test]
fn the_unit_says_who_was_here() {
    let mut view = opened();
    view.event(DevicesEvent::Visits {
        visits: vec![],
        last: true,
    });
    assert!(!text(&mut view).contains("Who was here"), "nobody");
    let visits = vec![
        visit("Study", 60, None, What::See),
        visit("", 3600, Some(720), What::Operate),
        visit("Cellar", 86_400, Some(40), What::See),
    ];
    let last = true;
    view.event(DevicesEvent::Visits { visits, last });
    let shown = text(&mut view);
    for part in [
        "Study Today at 15:03. Saw this screen. Nobody knows for how long.",
        "The EvolOS that started the unit Today at 14:04. Operated this computer for 12 minutes.",
        "Cellar Yesterday at 15:04. Saw this screen for 40 seconds.",
    ] {
        assert!(shown.contains(part), "{shown}");
    }
    assert!(!has(&mut view, Action::AllVisits), "that was everybody");
}

#[test]
fn all_visits_have_a_page_of_their_own() {
    let mut view = opened();
    let old = |days| visit("Study", days * 86_400, Some(60), What::See);
    for last in [false, true] {
        let visits = (0..6).map(|day| old(day + 6 * u64::from(last))).collect();
        view.event(DevicesEvent::Visits { visits, last });
        assert_eq!(has(&mut view, Action::AllVisits), last, "all are there");
    }
    assert!(!text(&mut view).contains("13 December"));
    view.act(Action::AllVisits);
    assert_eq!(view.question, Some(Question::Visits));
    let shown = text(&mut view);
    let oldest = "On 13 December 2026 at 15:04. Saw this screen for 1 minute.";
    assert!(shown.contains(oldest), "{shown}");
    assert_eq!(view.take_effects(), [], "they are known");
    view.act(Action::AskUnit);
    assert_eq!(view.question, Some(Question::Unit));
}

#[test]
fn a_visit_that_goes_on_is_said_and_read_again_when_it_is_over() {
    let mut view = opened();
    let session = |end| {
        DevicesEvent::Session(RemoteSession {
            with: "Study".into(),
            what: What::See,
            layout: String::new(),
            end,
        })
    };
    view.event(session(None));
    assert_eq!(view.take_effects(), [DevicesRequest::ReadVisits]);
    let answer = |seconds| DevicesEvent::Visits {
        visits: vec![visit("Study", 60, seconds, What::See)],
        last: true,
    };
    view.event(answer(None));
    assert!(text(&mut view).contains("Sees this screen now."));
    view.event(session(Some(RemoteEnd::Closed)));
    assert_eq!(view.take_effects(), [DevicesRequest::ReadVisits]);
    view.event(answer(Some(61)));
    assert!(text(&mut view).contains("Saw this screen for 1 minute."));
    view.act(Action::Cancel);
    view.event(session(Some(RemoteEnd::Line)));
    assert_eq!(view.take_effects(), [], "nobody looks at it");
}

#[test]
fn without_a_clock_or_a_unit_nothing_wrong_is_said() {
    let mut view = opened();
    let mut without = visit("Study", 0, Some(5), What::See);
    without.began = None;
    let (visits, last) = (vec![without], true);
    view.event(DevicesEvent::Visits { visits, last });
    let shown = text(&mut view);
    assert!(
        shown.contains("Study Saw this screen for 5 seconds."),
        "{shown}"
    );
    view.act(Action::AllVisits);
    view.event(DevicesEvent::Unit(None));
    assert_eq!(view.question, None);
    view.tick(Duration::from_secs(1));
    view.act(Action::AskUnit);
    assert!(!text(&mut view).contains("Study"));
}

/// Nobody may be here to help them back.
#[test]
fn whoever_operates_this_computer_hears_what_locks_them_out() {
    let less = "If you allow less than now, this connection ends.";
    let cut_off = "Whoever operates this computer from there is cut off at once.";
    let operates = |with: &str, end| {
        DevicesEvent::Session(RemoteSession {
            with: with.into(),
            what: What::Operate,
            layout: String::new(),
            end,
        })
    };
    let mut view = opened();
    let DevicesEvent::Unit(Some(mut unit)) = unit() else {
        unreachable!();
    };
    let key = PublicKey([2; 32]);
    unit.managers.push(ManagerInfo {
        key,
        name: "Study".into(),
        is_active: false,
        is_me: false,
        ..unit.managers[0].clone()
    });
    view.event(DevicesEvent::Unit(Some(unit)));
    for (with, is_said) in [("Study", true), ("Somewhere else", false)] {
        for (action, sentence, is_said) in [
            (Action::AskAccess, less, true),
            (Action::AskRemoveManager(key), cut_off, is_said),
        ] {
            view.act(action);
            assert!(!text(&mut view).contains(sentence));
            view.event(operates(with, None));
            let shown = text(&mut view);
            assert_eq!(shown.contains(sentence), is_said, "{shown}");
            view.event(operates(with, Some(RemoteEnd::Closed)));
            assert!(!text(&mut view).contains(sentence));
            view.act(Action::Cancel);
        }
    }
}

#[test]
fn whoever_operates_this_computer_hears_what_ends_it_for_good() {
    let nobody = "nobody can operate this computer from elsewhere";
    let session = |what, end| {
        DevicesEvent::Session(RemoteSession {
            with: "Study".into(),
            what,
            layout: String::new(),
            end,
        })
    };
    for is_active in [true, false] {
        let mut view = opened();
        if !is_active {
            let DevicesEvent::Unit(Some(mut unit)) = unit() else {
                unreachable!();
            };
            unit.managers[0].is_active = false;
            view.event(DevicesEvent::Unit(Some(unit)));
        }
        assert!(!text(&mut view).contains(nobody));
        view.event(session(What::See, None));
        assert!(!text(&mut view).contains(nobody), "only the screen");
        view.event(session(What::Operate, None));
        let shown = text(&mut view);
        let first = match is_active {
            true => "If you end the unit, nobody",
            false => "If you leave the unit, nobody",
        };
        assert!(shown.contains(first), "{shown}");
        view.event(session(What::Operate, Some(RemoteEnd::Closed)));
        assert!(!text(&mut view).contains(nobody));
    }
}
