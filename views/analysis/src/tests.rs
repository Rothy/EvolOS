use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    AnalysisEvent, AnalysisRequest, AnalysisState, AnalysisStep as Step, Effort, Finding, Key, Way,
    keys,
};

use crate::{Action, Analysis, Order};

pub(crate) const SIZE: (i32, i32) = (1366, 768);
pub(crate) const STEPS: [Step; 11] = [
    Step::Empty,
    Step::Thinking,
    Step::Photo,
    Step::Choice,
    Step::Task,
    Step::End,
    Step::Failed,
    Step::Question,
    Step::Measure,
    Step::Listen,
    Step::Usb,
];

/// What the manager says about this PC, with these devices that wait for a driver.
pub(crate) fn report(lines: &[&str]) -> String {
    format!(
        "EvolOS hardware report 1\n\nThis PC\nModel: Maker: Book 5\n\nNo driver yet\n\
         Sound: Intel, 8086:a348, class 040300, revision 10, PCI 00:1f.3\n{}\n\
         \nDisks\nStick: 32 GB, USB\n\
         \nWith a driver\nUSB controller: Intel, 8086:a36d, driver usb\n\
         Keyboard: Typing, 046d:c31c, class 030101, USB 1-1, used as keyboard\n",
        lines.join("\n")
    )
}

pub(crate) fn go_to(view: &mut Analysis, step: Step) {
    view.event(AnalysisEvent::State(AnalysisState {
        step,
        name: "Small gateway".into(),
        ..AnalysisState::default()
    }));
}

pub(crate) fn at(step: Step) -> Analysis {
    let mut view = Analysis::default();
    view.set_model("Strong".into());
    view.event(AnalysisEvent::Said("I have a good lead.".into()));
    view.event(AnalysisEvent::Task("Show the board from above.".into()));
    for (index, is_confirmed) in [true, false].into_iter().enumerate() {
        view.event(AnalysisEvent::Finding {
            index: index as u8,
            finding: Finding {
                text: format!("Part {index}"),
                is_confirmed,
            },
        });
    }
    for index in 0..2 {
        view.event(AnalysisEvent::Way {
            index,
            way: Way {
                title: format!("Way {index}"),
                text: "It works alone.".into(),
                effort: Effort::Evening,
            },
        });
    }
    view.event(AnalysisEvent::Notes {
        text: "Chip X1, likely".into(),
        first: true,
    });
    view.event(AnalysisEvent::Problem("The stick is gone.".into()));
    go_to(&mut view, step);
    view
}

fn add_photos(view: &mut Analysis, count: u8) {
    for index in 0..count {
        view.event(AnalysisEvent::Photo {
            index,
            name: "A.JPG".into(),
            width: 2,
            height: 1,
        });
        for data in [&[1, 2][..], &[3, 4, 5, 6]] {
            let data = data.into();
            view.event(AnalysisEvent::Pixels { index, data });
        }
    }
    view.event(AnalysisEvent::AllPhotos(count));
}

pub(crate) fn actions(view: &mut Analysis) -> Vec<Action> {
    view.view(&mut Fonts::new(), SIZE);
    view.stops.iter().map(|stop| stop.action).collect()
}

pub(crate) fn words(view: &mut Analysis, size: (i32, i32)) -> String {
    let items = view.view(&mut Fonts::new(), size);
    let texts = items.into_iter().filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text),
        _ => None,
    });
    texts.collect::<Vec<_>>().join(" ")
}

pub(crate) fn told(view: &mut Analysis, action: Action) -> Vec<Order> {
    view.act(action);
    view.take_orders()
}

#[test]
fn each_device_is_shared_unless_the_person_says_no() {
    let mut view = at(Step::Empty);
    let sharing = |view: &mut Analysis| view.set_sharing(true, Some("Share"), None);
    assert!(
        !actions(&mut view).contains(&Action::WantToShare),
        "nobody can"
    );
    sharing(&mut view);
    assert!(actions(&mut view).contains(&Action::WantToShare));
    assert!(view.wants_to_share() && view.results().is_none());
    view.act(Action::WantToShare);
    assert!(!view.wants_to_share());
    go_to(&mut view, Step::Thinking);
    assert_eq!(view.results(), None, "it still thinks");
    go_to(&mut view, Step::Task);
    assert_eq!(view.results(), Some(("Small gateway", "Chip X1, likely")));
    assert!(actions(&mut view).contains(&Action::Share));
    assert!(!view.wants_to_share(), "a no stays");
    go_to(&mut view, Step::Empty);
    assert!(view.wants_to_share(), "the next device");
}

#[test]
fn a_device_begins_with_its_name() {
    let mut view = Analysis::default();
    assert!(words(&mut view, SIZE).contains("No such model is chosen"));
    assert!(actions(&mut view).contains(&Action::ChooseModel));
    assert!(!view.say("a gateway"));

    view.set_model("Strong".into());
    assert!(words(&mut view, SIZE).contains("Which device do you have?"));
    assert!(!view.say(" \n"));
    let begin = |name: &str| Order::Tell(AnalysisRequest::Begin(name.into()));
    assert!(view.say(" a gateway "));
    assert_eq!(view.take_orders(), [begin("a gateway")]);

    view.open("my old gateway");
    assert!(words(&mut view, SIZE).contains("my old gateway"));
    assert!(actions(&mut view).contains(&Action::Begin));
    assert_eq!(told(&mut view, Action::Begin), [begin("my old gateway")]);
}

#[test]
fn a_second_device_waits_for_a_decision() {
    let mut view = at(Step::Photo);
    view.open("a camera");
    assert!(words(&mut view, SIZE).contains("still busy with this device: Small gateway"));
    assert!(!view.say("hello"));
    let escape = Key {
        usage: keys::ESCAPE,
        ..Key::default()
    };
    assert_eq!(view.key(escape), Some(Action::Keep));
    let begin = AnalysisRequest::Begin("a camera".into());
    let orders = [AnalysisRequest::Clear, begin].map(Order::Tell);
    assert_eq!(told(&mut view, Action::Replace), orders);
    view.open("a camera");
    assert_eq!(told(&mut view, Action::Keep), []);
    assert_eq!(view.key(escape), Some(Action::Close));
    view.open("a camera");
    go_to(&mut view, Step::Thinking);
    assert!(!actions(&mut view).contains(&Action::Replace));
}

#[test]
fn every_step_offers_what_helps() {
    for (step, expected) in [
        (Step::Thinking, vec![Action::Stop]),
        (Step::Photo, vec![Action::Look, Action::CannotShow]),
        (Step::Choice, vec![Action::Choose(0), Action::Choose(1)]),
        (Step::Task, vec![Action::Done, Action::DidNotWork]),
        (Step::End, vec![Action::Clear]),
        (Step::Failed, vec![Action::Again]),
    ] {
        let mut view = at(step);
        let actions = actions(&mut view);
        for action in expected {
            assert!(actions.contains(&action), "{step:?}: {action:?}");
        }
        assert!(words(&mut view, SIZE).contains("Small gateway"));
    }
    let mut view = at(Step::Task);
    let tell = |request| [Order::Tell(request)];
    assert_eq!(told(&mut view, Action::Done), tell(AnalysisRequest::Done));
    let said = AnalysisRequest::Say("Red wire".into());
    assert!(view.say("Red wire"));
    assert_eq!(view.take_orders(), tell(said));
    let mut view = at(Step::Thinking);
    assert_eq!(told(&mut view, Action::Stop), [Order::StopModel]);
    assert!(!view.say("wait"));
}

#[test]
fn details_stay_away_until_somebody_wants_them() {
    let mut view = at(Step::Photo);
    assert!(!words(&mut view, SIZE).contains("Chip X1"));
    view.act(Action::Details);
    assert!(words(&mut view, SIZE).contains("Chip X1"));
}

#[test]
fn the_warning_does_not_depend_on_the_model() {
    for step in [Step::Photo, Step::Task] {
        let mut view = at(step);
        assert!(words(&mut view, SIZE).contains("Unplug the device"));
        view.state.stays_closed = true;
        assert!(words(&mut view, SIZE).contains("Do not open it"));
    }
}

#[test]
fn photos_can_be_chosen() {
    let mut view = at(Step::Photo);
    assert!(words(&mut view, SIZE).contains("EVOLOS\\PHOTOS"));
    add_photos(&mut view, 6);
    let actions = actions(&mut view);
    assert!((0..6).all(|index| actions.contains(&Action::Show(index))));
    let tall = (SIZE.0, 1600);
    let items = view.view(&mut Fonts::new(), tall);
    let pictures = items.iter().filter_map(|item| match &item.shape {
        Shape::Picture { pixels, .. } => Some(pixels.size()),
        _ => None,
    });
    assert_eq!(pictures.collect::<Vec<_>>(), [(2, 1); 6]);
    let show = Order::Tell(AnalysisRequest::Show(4));
    assert_eq!(told(&mut view, Action::Show(4)), [show]);
    go_to(&mut view, Step::Thinking);
    assert!(words(&mut view, SIZE).contains("Looking at your photo"));

    // New photos take the place of the old ones, and wrong ones do no harm.
    view.event(AnalysisEvent::AllPhotos(0));
    view.event(AnalysisEvent::Pixels {
        index: 3,
        data: vec![1; 800],
    });
    add_photos(&mut view, 255);
    assert_eq!(view.pictures.count, evolos_protocol::MAX_PHOTOS);
    view.event(AnalysisEvent::Pixels {
        index: 0,
        data: vec![1; 200_000],
    });
}

#[test]
fn a_new_answer_replaces_the_old_one() {
    let mut view = at(Step::Photo);
    view.event(AnalysisEvent::Said("Something else.".into()));
    assert!(view.findings.is_empty() && view.ways.is_empty() && view.notes.is_empty());
    view.lost();
    assert_eq!((view.step(), &*view.model), (Step::Empty, "Strong"));
}

#[test]
fn any_size_and_any_text_can_be_drawn() {
    let long = "\u{e4}\u{1F600}word ".repeat(80);
    for step in STEPS {
        let mut view = at(step);
        add_photos(&mut view, 24);
        view.act(Action::Details);
        view.set_hardware("");
        let line = format!("Other device: {long}, 0451:6141, class ff0000, USB 1-2");
        view.set_hardware(&report(&[&line]));
        view.event(AnalysisEvent::Task(long.clone()));
        view.event(AnalysisEvent::Finding {
            index: 2,
            finding: Finding {
                text: long.clone(),
                is_confirmed: true,
            },
        });
        for size in [(0, 0), (1, 1), (200, 150), (640, 480), (3840, 2160)] {
            view.view(&mut Fonts::new(), size);
        }
    }
}
