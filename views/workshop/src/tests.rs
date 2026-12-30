use evolos_actions::Layout;
use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    Key, MAX_WORDS, Paper, PciRange, Step, UsbDevice, WorkshopEvent, WorkshopRequest,
    WorkshopState, keys,
};

use crate::{Action, Order, Workshop};

const SIZE: (i32, i32) = (1366, 768);
pub(crate) const STEPS: [Step; 14] = [
    Step::Empty,
    Step::Guessing,
    Step::Question,
    Step::Impossible,
    Step::Finding,
    Step::Loading,
    Step::Describing,
    Step::Checking,
    Step::Writing,
    Step::Reviewing,
    Step::Trying,
    Step::Runs,
    Step::Stuck,
    Step::Works,
];
const PROGRAM: &str = "function start() {}";

pub(crate) fn device(product: u16) -> UsbDevice {
    UsbDevice {
        vendor: 0x08E6,
        product,
        name: format!("Reader {product}"),
        ..UsbDevice::default()
    }
}

fn go_to(view: &mut Workshop, step: Step) {
    view.event(WorkshopEvent::State(WorkshopState {
        step,
        device: device(1),
        source: 30_000,
        corrections: 2,
    }));
}

pub(crate) fn put(view: &mut Workshop, paper: Paper, text: &str) {
    view.event(WorkshopEvent::Paper {
        paper,
        text: text.into(),
        first: true,
    });
}

pub(crate) fn at(step: Step) -> Workshop {
    let mut view = Workshop::default();
    view.set_model("Strong".into());
    go_to(&mut view, step);
    view
}

fn actions(view: &mut Workshop) -> Vec<Action> {
    view.view(&mut Fonts::new(), SIZE);
    view.stops.iter().map(|stop| stop.action).collect()
}

fn words(view: &mut Workshop, size: (i32, i32)) -> String {
    let items = view.view(&mut Fonts::new(), size);
    let texts = items.into_iter().filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text),
        _ => None,
    });
    texts.collect::<Vec<_>>().join(" ")
}

fn press(view: &mut Workshop, usage: u8) -> Option<Action> {
    let fonts = &mut Fonts::new();
    view.view(fonts, SIZE);
    let key = Key {
        usage,
        ..Key::default()
    };
    view.key(fonts, key, Layout::default())
}

#[test]
fn a_hint_tells_when_a_mistake_could_reach_all_memory() {
    let mut view = at(Step::Question);
    let buttons = actions(&mut view);
    for (range, warns) in [(None, false), (Some(false), false), (Some(true), true)] {
        view.event(WorkshopEvent::State(WorkshopState {
            step: Step::Question,
            device: UsbDevice {
                pci: range.map(|reaches_all_memory| PciRange {
                    reaches_all_memory,
                    ..PciRange::default()
                }),
                ..device(1)
            },
            source: 30_000,
            corrections: 0,
        }));
        let shown = words(&mut view, SIZE);
        assert_eq!(shown.contains("Intel VT-d"), warns);
        assert_ne!(shown.contains("nothing else"), warns);
        assert_eq!(actions(&mut view), buttons, "it asks nothing more");
    }
}

#[test]
fn only_a_camera_on_trial_can_be_opened() {
    let camera = "function start() { camera.modes([]); }";
    for (step, program, can_open) in [
        (Step::Runs, camera, true),
        (Step::Runs, PROGRAM, false),
        (Step::Trying, camera, false),
        (Step::Stuck, camera, false),
    ] {
        let mut view = at(step);
        put(&mut view, Paper::Program, program);
        let actions = actions(&mut view);
        assert_eq!(actions.contains(&Action::OpenCamera), can_open, "{step:?}");
        if can_open {
            assert_eq!(told(&mut view, Action::OpenCamera), []);
            assert_eq!(view.step(), Step::Runs, "the program opens it");
        }
    }
}

fn told(view: &mut Workshop, action: Action) -> Vec<Order> {
    view.act(action);
    view.take_orders()
}

fn begin(product: u16) -> Order {
    Order::Tell(WorkshopRequest::Begin(device(product)))
}

fn build(words: &str) -> Order {
    let words = words.into();
    Order::Tell(WorkshopRequest::Build { words })
}

fn wrong(words: &str) -> Order {
    let words = words.into();
    Order::Tell(WorkshopRequest::DoesNotWork { words })
}

fn start() -> Order {
    Order::Start {
        device: device(1),
        program: PROGRAM.into(),
    }
}

#[test]
fn a_device_begins_unless_another_one_would_be_lost() {
    let mut view = Workshop::default();
    view.open(device(1));
    assert_eq!(view.take_orders(), [begin(1)]);

    for step in [Step::Guessing, Step::Question, Step::Runs, Step::Stuck] {
        let mut view = at(step);
        let elsewhere = UsbDevice {
            place: vec![1, 2],
            ..device(1)
        };
        view.open(elsewhere);
        assert_eq!(view.take_orders(), [], "{step:?}");
        assert!(view.waiting.is_none());
    }
    for step in [Step::Works, Step::Impossible] {
        let mut view = at(step);
        view.open(device(1));
        assert_eq!(view.take_orders(), [begin(1)], "again");
    }
    for step in [Step::Works, Step::Impossible, Step::Question] {
        let mut view = at(step);
        view.open(device(2));
        assert_eq!(view.take_orders(), [begin(2)], "{step:?}");
    }

    let mut view = at(Step::Stuck);
    view.open(device(2));
    assert_eq!(view.take_orders(), []);
    assert_eq!(
        actions(&mut view),
        [Action::Keep, Action::Replace, Action::Close]
    );
    assert_eq!(told(&mut view, Action::Keep), []);
    view.open(device(2));
    assert_eq!(told(&mut view, Action::Replace), [begin(2)]);
    assert_eq!(told(&mut view, Action::Replace), []);

    go_to(&mut view, Step::Writing);
    view.open(device(2));
    assert_eq!(actions(&mut view), [Action::Keep, Action::Close]);
}

#[test]
fn every_step_has_its_decisions() {
    use Action::{Close, DoesNotWork, Done, GoOn, StartOver, Stop, Works, Write, Yes};
    for step in STEPS {
        let expected: &[Action] = match step {
            Step::Empty => &[Close],
            Step::Question => &[Write, Yes],
            Step::Impossible => &[Write, Close],
            Step::Runs => &[Write, Works, DoesNotWork, Stop],
            Step::Stuck => &[GoOn, StartOver],
            Step::Works => &[Write, Done, DoesNotWork],
            _ => &[Stop],
        };
        let mut found = actions(&mut at(step));
        assert_eq!(found.pop(), Some(Close));
        assert_eq!(found, expected, "{step:?}");
    }
}

#[test]
fn one_yes_is_enough_until_the_driver_runs() {
    let mut view = at(Step::Question);
    put(&mut view, Paper::Question, "This is a reader. Right?");
    let shown = words(&mut view, (1366, 1500));
    for needed in ["This is a reader.", "13 at most", "30,000", "damage"] {
        assert!(shown.contains(needed), "{needed}: {shown}");
    }
    assert_eq!(press(&mut view, keys::ENTER), None);
    assert_eq!(told(&mut view, Action::Yes), [build("")]);
    put(&mut view, Paper::Program, "function start()");
    view.event(WorkshopEvent::Paper {
        paper: Paper::Program,
        text: " {}".into(),
        first: false,
    });
    for step in [Step::Describing, Step::Checking, Step::Writing] {
        go_to(&mut view, step);
        assert_eq!(view.take_orders(), []);
        assert!(!view.needs_person());
    }
    go_to(&mut view, Step::Trying);
    assert_eq!(view.take_orders(), [start()]);
    go_to(&mut view, Step::Runs);
    assert_eq!(view.take_orders(), []);
    assert!(view.needs_person());

    // It crashed, and the model corrects it by itself.
    go_to(&mut view, Step::Writing);
    assert_eq!(view.take_orders(), [Order::End]);
    go_to(&mut view, Step::Trying);
    assert_eq!(view.take_orders(), [start()]);
}

#[test]
fn nothing_starts_without_a_yes() {
    let mut view = at(Step::Trying);
    assert_eq!(view.take_orders(), [], "this view heard no yes");
    go_to(&mut view, Step::Stuck);
    view.take_orders();
    let go_on = Order::Tell(WorkshopRequest::GoOn);
    assert_eq!(told(&mut view, Action::GoOn), [go_on]);
    put(&mut view, Paper::Program, PROGRAM);
    go_to(&mut view, Step::Trying);
    assert_eq!(view.take_orders(), [start()]);

    go_to(&mut view, Step::Works);
    view.open(device(1));
    view.take_orders();
    go_to(&mut view, Step::Guessing);
    assert_eq!(view.take_orders(), [Order::End]);
    go_to(&mut view, Step::Trying);
    assert_eq!(view.take_orders(), [], "a yes counts for one driver");
}

#[test]
fn a_person_can_write_what_is_different() {
    let mut view = at(Step::Question);
    press(&mut view, keys::TAB);
    assert_eq!(view.focus, Some(Action::Write));
    for usage in [4, keys::SPACE, 5] {
        assert_eq!(press(&mut view, usage), None);
    }
    assert_eq!(view.words.text(), "a b");
    let found = actions(&mut view);
    assert_eq!(found[..3], [Action::Write, Action::Yes, Action::Send]);
    assert_eq!(press(&mut view, keys::ENTER), Some(Action::Send));
    assert_eq!(told(&mut view, Action::Send), [build("a b")]);
    assert_eq!(told(&mut view, Action::Send), [], "nothing is left");

    for (step, order) in [
        (Step::Impossible, build("ü")),
        (Step::Runs, wrong("ü")),
        (Step::Works, wrong("ü")),
    ] {
        go_to(&mut view, step);
        view.take_orders();
        view.words.set("ü");
        assert_eq!(told(&mut view, Action::Send), [order], "{step:?}");
    }
    assert_eq!(told(&mut view, Action::DoesNotWork), [wrong("")]);

    view.words.set(&"\u{1F600}".repeat(400));
    let orders = told(&mut view, Action::Send);
    let [Order::Tell(WorkshopRequest::DoesNotWork { words })] = &orders[..] else {
        panic!("{orders:?}");
    };
    assert_eq!(words.len(), MAX_WORDS);
}

#[test]
fn the_work_goes_on_with_a_new_model() {
    let mut view = at(Step::Stuck);
    view.set_model(String::new());
    let found = actions(&mut view);
    assert_eq!(found[..2], [Action::ChooseModel, Action::StartOver]);
    assert_eq!(told(&mut view, Action::ChooseModel), []);
    view.set_model(String::new());
    assert_eq!(view.take_orders(), []);
    assert!(view.needs_model());
    view.set_model("Strong".into());
    let go_on = Order::Tell(WorkshopRequest::GoOn);
    assert_eq!(view.take_orders(), [go_on]);
    view.set_model("Strong".into());
    assert_eq!(view.take_orders(), [], "once");
}

#[test]
fn a_driver_goes_on_when_the_page_is_closed() {
    let mut view = at(Step::Runs);
    assert_eq!(told(&mut view, Action::Close), []);
    let works = Order::Tell(WorkshopRequest::Works);
    assert_eq!(told(&mut view, Action::Works), [works]);
    go_to(&mut view, Step::Works);
    assert_eq!(view.take_orders(), []);
    assert!(!view.needs_person());
    let stop = Order::Tell(WorkshopRequest::Stop);
    assert_eq!(told(&mut view, Action::Stop), [Order::End, stop]);
    view.lost();
    assert_eq!(view.take_orders(), [Order::End]);
    assert_eq!(view.step(), Step::Empty);
}

#[test]
fn a_model_stops_before_anything_else() {
    for step in STEPS.into_iter().filter(|step| step.is_asking()) {
        let mut view = at(step);
        assert_eq!(told(&mut view, Action::Stop), [Order::StopModel]);
        assert_eq!(told(&mut view, Action::Close), [], "it goes on");
    }
    let mut view = at(Step::Loading);
    let stop = Order::Tell(WorkshopRequest::Stop);
    assert_eq!(told(&mut view, Action::Stop), [stop]);
}

#[test]
fn the_work_is_only_there_for_whoever_wants_it() {
    let texts = [
        (Paper::Files, "sys/dev/a.c"),
        (Paper::Description, "It answers"),
        (Paper::Check, "Line 9 is new"),
        (Paper::Review, "Nothing found."),
        (Paper::Guesses, "0x65, 0x66"),
        (Paper::Program, PROGRAM),
    ];
    for step in &STEPS[1..] {
        let mut view = at(*step);
        assert!(!actions(&mut view).contains(&Action::ShowWork));
        for (paper, text) in texts {
            put(&mut view, paper, text);
        }
        put(&mut view, Paper::Log, "line one");
        let shown = words(&mut view, (1366, 3000));
        for (_, text) in texts {
            assert!(!shown.contains(text), "{step:?}: {shown}");
        }
        let has_log = matches!(step, Step::Runs | Step::Stuck | Step::Works);
        assert_eq!(shown.contains("line one"), has_log, "{step:?}");
        assert_eq!(told(&mut view, Action::ShowWork), []);
        let shown = words(&mut view, (1366, 3000));
        for (_, text) in texts {
            assert!(shown.contains(text), "{step:?}, {text}: {shown}");
        }
        assert_eq!(shown.matches("line one").count(), 1, "{step:?}");
        view.act(Action::ShowWork);
        assert!(!words(&mut view, (1366, 3000)).contains("sys/dev/a.c"));
    }
}

#[test]
fn a_problem_is_always_told() {
    for step in STEPS {
        // At the question and with a driver that runs, there is none.
        if matches!(
            step,
            Step::Empty | Step::Question | Step::Runs | Step::Works
        ) {
            continue;
        }
        let mut view = at(step);
        put(&mut view, Paper::Problem, "Nothing came.");
        assert!(words(&mut view, SIZE).contains("Nothing came."), "{step:?}");
        put(&mut view, Paper::Problem, "");
        assert!(!words(&mut view, SIZE).contains("Nothing came."));
    }
}

#[test]
fn a_long_page_scrolls_below_its_buttons() {
    let mut view = at(Step::Works);
    let program: String = (0..400).map(|line| format!("line {line};\n")).collect();
    put(&mut view, Paper::Program, &program);
    view.act(Action::ShowWork);
    assert!(!words(&mut view, SIZE).contains("line 390;"));
    for _ in 0..40 {
        press(&mut view, keys::PAGE_DOWN);
    }
    assert!(words(&mut view, SIZE).contains("line 390;"));
    let before = view.scroll.top;
    view.focus = Some(Action::Write);
    press(&mut view, keys::TAB);
    assert_eq!((view.focus, view.scroll.top), (Some(Action::Done), before));
    go_to(&mut view, Step::Stuck);
    assert_eq!((view.focus, view.scroll.top), (None, 0));
}

#[test]
fn it_fits_on_every_screen() {
    for size in [(320, 200), (640, 480), (800, 600), (3840, 2160), (1, 1)] {
        for step in STEPS {
            let mut view = at(step);
            put(&mut view, Paper::Program, &"wide ".repeat(200));
            put(&mut view, Paper::Description, "# Title\n\n- `0x65`");
            put(&mut view, Paper::Log, "a\u{7}b");
            view.act(Action::ShowWork);
            view.words.set(&"word ".repeat(60));
            view.view(&mut Fonts::new(), size);
            for (area, action) in &view.hits {
                let is_inside = area.x >= 0 && area.right() <= size.0;
                assert!(is_inside || size.0 < 320, "{step:?} {action:?} at {size:?}");
            }
        }
    }
}

#[test]
fn a_click_counts_where_it_began() {
    let fonts = &mut Fonts::new();
    let mut view = at(Step::Runs);
    view.view(fonts, SIZE);
    let place = |view: &Workshop, wanted| {
        let mut hits = view.hits.iter();
        let (area, _) = hits.find(|(_, action)| *action == wanted).unwrap();
        (area.x + 2, area.y + 2)
    };
    let (works, stop) = (place(&view, Action::Works), place(&view, Action::Stop));
    assert_eq!(view.point(fonts, works, true), None);
    assert_eq!(view.point(fonts, stop, false), None);
    assert_eq!(view.point(fonts, stop, true), None);
    assert_eq!(view.point(fonts, stop, false), Some(Action::Stop));
    let field = place(&view, Action::Write);
    view.point(fonts, field, true);
    assert_eq!(view.point(fonts, field, false), None);
    assert_eq!(view.focus, Some(Action::Write));
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
}
