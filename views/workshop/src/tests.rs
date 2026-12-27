use evolos_elements::{font::Fonts, paint::Shape};
use evolos_protocol::{
    Key, Paper, Step, UsbDevice, UsbEndpoint, UsbKind, WorkshopEvent, WorkshopRequest,
    WorkshopState, keys,
};

use crate::{Action, Order, Workshop};

const SIZE: (i32, i32) = (1366, 768);
const STEPS: [Step; 13] = [
    Step::Empty,
    Step::Source,
    Step::Finding,
    Step::Found,
    Step::Loading,
    Step::Ready,
    Step::Describing,
    Step::Description,
    Step::Writing,
    Step::Program,
    Step::Trying,
    Step::Stuck,
    Step::Works,
];

fn device(product: u16) -> UsbDevice {
    UsbDevice {
        vendor: 0x08E6,
        product,
        classes: vec![0x0B_0000],
        name: format!("Reader {product}"),
        endpoints: vec![UsbEndpoint {
            address: 0x81,
            kind: UsbKind::Interrupt,
            size: 8,
            interface: 0,
        }],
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

fn put(view: &mut Workshop, paper: Paper, text: &str) {
    view.event(WorkshopEvent::Paper {
        paper,
        text: text.into(),
        first: true,
    });
}

fn at(step: Step) -> Workshop {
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
    view.view(&mut Fonts::new(), SIZE);
    view.key(Key {
        usage,
        ..Key::default()
    })
}

fn told(view: &mut Workshop, action: Action) -> Vec<Order> {
    view.act(action);
    view.take_orders()
}

#[test]
fn a_device_begins_only_in_an_empty_workshop() {
    let mut view = Workshop::default();
    view.open(device(1));
    let begin = |product| Order::Tell(WorkshopRequest::Begin(device(product)));
    assert_eq!(view.take_orders(), [begin(1)]);

    go_to(&mut view, Step::Description);
    let elsewhere = UsbDevice {
        place: vec![1, 2],
        ..device(1)
    };
    view.open(elsewhere);
    assert_eq!(
        (view.take_orders().len(), view.waiting.is_none()),
        (0, true)
    );

    view.open(device(2));
    assert_eq!(view.take_orders(), []);
    assert_eq!(
        actions(&mut view),
        [Action::Keep, Action::Replace, Action::Close]
    );
    assert_eq!(told(&mut view, Action::Keep), []);
    view.open(device(2));
    assert_eq!(told(&mut view, Action::Replace), [Order::End, begin(2)]);
    assert_eq!(told(&mut view, Action::Replace), []);

    go_to(&mut view, Step::Writing);
    view.open(device(2));
    assert_eq!(actions(&mut view), [Action::Keep, Action::Close]);
}

#[test]
fn every_step_has_its_decisions() {
    use Action::*;
    let expected: [&[Action]; 13] = [
        &[Close],
        &[Find, UseFile],
        &[Stop],
        &[Load, Find, UseFile],
        &[Stop],
        &[Describe, Find, UseFile],
        &[Stop],
        &[
            Corrections(1),
            Corrections(3),
            Corrections(5),
            Write,
            Describe,
            Find,
            UseFile,
        ],
        &[Stop],
        &[Try, DoesNotWork],
        &[Works, DoesNotWork, Stop],
        &[
            Corrections(1),
            Corrections(3),
            Corrections(5),
            More,
            StartOver,
        ],
        &[Done, DoesNotWork, StartOver],
    ];
    for (step, expected) in STEPS.into_iter().zip(expected) {
        let mut found = actions(&mut at(step));
        assert_eq!(found.pop(), Some(Close));
        assert_eq!(found, expected, "{step:?}");
    }
}

#[test]
fn without_a_strong_model_the_way_leads_to_one() {
    for step in [Step::Source, Step::Ready, Step::Description, Step::Stuck] {
        let mut view = at(step);
        view.set_model(String::new());
        let found = actions(&mut view);
        assert!(found.contains(&Action::ChooseModel), "{step:?}");
        assert!(words(&mut view, (1366, 1500)).contains("No strong model"));
        assert_eq!(told(&mut view, Action::ChooseModel), []);
    }
}

#[test]
fn a_program_starts_only_after_its_approval() {
    let mut view = at(Step::Program);
    put(&mut view, Paper::Program, "function start() {}");
    view.event(WorkshopEvent::Paper {
        paper: Paper::Program,
        text: "\n// the end".into(),
        first: false,
    });
    put(&mut view, Paper::Guesses, "0x65, 0x66");
    let shown = words(&mut view, (1366, 1500));
    for needed in [
        "function start() {}",
        "// the end",
        "0x65, 0x66",
        "nothing else",
        "damage",
    ] {
        assert!(shown.contains(needed), "{needed}: {shown}");
    }
    assert_eq!(press(&mut view, keys::ENTER), None);
    press(&mut view, keys::TAB);
    assert_eq!(press(&mut view, keys::ENTER), Some(Action::Try));
    let start = Order::Start {
        device: device(1),
        program: "function start() {}\n// the end".into(),
    };
    assert_eq!(
        told(&mut view, Action::Try),
        [Order::Tell(WorkshopRequest::Try), start]
    );
    assert_eq!(press(&mut view, keys::ENTER), None, "not a second time");
}

#[test]
fn a_driver_ends_with_the_try() {
    let end = |request| [Order::End, Order::Tell(request)];
    let mut view = at(Step::Trying);
    let stop = WorkshopRequest::Stop;
    assert_eq!(told(&mut view, Action::Stop), end(stop.clone()));
    assert_eq!(told(&mut view, Action::Close), end(stop.clone()));
    let wrong = WorkshopRequest::DoesNotWork;
    assert_eq!(told(&mut view, Action::DoesNotWork), end(wrong));

    let works = [Order::Tell(WorkshopRequest::Works)];
    assert_eq!(told(&mut view, Action::Works), works);
    go_to(&mut view, Step::Works);
    assert_eq!(view.take_orders(), []);
    assert_eq!(told(&mut view, Action::Close), [], "it goes on");
    assert_eq!(told(&mut view, Action::Stop), end(stop));

    // The workshop gave it up, for example because it came too late.
    go_to(&mut view, Step::Program);
    assert_eq!(view.take_orders(), [Order::End]);
    go_to(&mut view, Step::Trying);
    view.lost();
    assert_eq!(view.take_orders(), [Order::End]);
    assert_eq!(view.step(), Step::Empty);
}

#[test]
fn a_model_stops_before_anything_else() {
    for step in [Step::Finding, Step::Describing, Step::Writing] {
        let mut view = at(step);
        assert_eq!(told(&mut view, Action::Stop), [Order::StopModel]);
        assert_eq!(told(&mut view, Action::Close), [], "it goes on");
    }
    let mut view = at(Step::Loading);
    let stop = [Order::Tell(WorkshopRequest::Stop)];
    assert_eq!(told(&mut view, Action::Stop), stop);
}

#[test]
fn the_person_sets_the_corrections() {
    let mut view = at(Step::Description);
    assert!(words(&mut view, (1366, 1500)).contains("up to 4 questions, each of about 12,000"));
    assert_eq!(told(&mut view, Action::Corrections(5)), []);
    let write = Order::Tell(WorkshopRequest::Write { corrections: 5 });
    assert_eq!(told(&mut view, Action::Write), [write]);
    go_to(&mut view, Step::Stuck);
    assert!(words(&mut view, (1366, 1500)).contains("up to 5 questions"));
    view.act(Action::Corrections(1));
    assert!(words(&mut view, (1366, 1500)).contains("one question"));
    let more = Order::Tell(WorkshopRequest::More { corrections: 1 });
    assert_eq!(told(&mut view, Action::More), [more]);
}

#[test]
fn everything_is_shown_where_it_is_needed() {
    let cases = [
        (Step::Found, Paper::Files, "sys/dev/usb/a.c"),
        (Step::Ready, Paper::Files, "SOURCE.TXT"),
        (Step::Description, Paper::Description, "It answers"),
        (Step::Program, Paper::Description, "It answers"),
        (Step::Program, Paper::Log, "line one"),
        (Step::Trying, Paper::Log, "line one"),
        (Step::Stuck, Paper::Log, "line one"),
        (Step::Stuck, Paper::Program, "function start"),
        (Step::Works, Paper::Program, "function start"),
    ];
    for (step, paper, text) in cases {
        let mut view = at(step);
        put(&mut view, paper, text);
        let shown = words(&mut view, (1366, 1500));
        assert!(shown.contains(text), "{step:?}: {shown}");
    }
    for step in &STEPS[1..] {
        let mut view = at(*step);
        put(&mut view, Paper::Problem, "Nothing came.");
        assert!(words(&mut view, SIZE).contains("Nothing came."), "{step:?}");
        put(&mut view, Paper::Problem, "");
        assert!(!words(&mut view, SIZE).contains("Nothing came."));
    }
}

#[test]
fn a_long_page_scrolls_below_its_buttons() {
    let mut view = at(Step::Program);
    let program: String = (0..400).map(|line| format!("line {line};\n")).collect();
    put(&mut view, Paper::Program, &program);
    assert!(!words(&mut view, SIZE).contains("line 390;"));
    for _ in 0..40 {
        press(&mut view, keys::PAGE_DOWN);
    }
    assert!(words(&mut view, SIZE).contains("line 390;"));
    let before = view.scroll.top;
    press(&mut view, keys::TAB);
    assert_eq!((view.focus, view.scroll.top), (Some(Action::Try), before));
    go_to(&mut view, Step::Trying);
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
    let mut view = at(Step::Trying);
    view.view(&mut Fonts::new(), SIZE);
    let place = |view: &Workshop, wanted| {
        let mut hits = view.hits.iter();
        let (area, _) = hits.find(|(_, action)| *action == wanted).unwrap();
        (area.x + 2, area.y + 2)
    };
    let (works, stop) = (place(&view, Action::Works), place(&view, Action::Stop));
    assert_eq!(view.point(works, true), None);
    assert_eq!(view.point(stop, false), None);
    assert_eq!(view.point(stop, true), None);
    assert_eq!(view.point(stop, false), Some(Action::Stop));
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
}
