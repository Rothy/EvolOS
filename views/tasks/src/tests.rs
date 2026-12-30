use evolos_elements::{
    font::Fonts,
    paint::{Rect, Shape},
};
use evolos_protocol::{
    Key, MAX_TASK_STEP, MAX_TASK_TEXT, MAX_TASK_THING, MAX_TASK_TITLE, MAX_TASKS, Task,
    TaskKeeping, TaskPart, TaskState, TaskTag, TasksEvent, TasksRequest, keys,
};
use evolos_zones::ZONES;

use crate::{Action, Tasks};

const SIZE: (i32, i32) = (1366, 768);
/// Shows everything at once.
const TALL: (i32, i32) = (1366, 4000);
/// The 29th of December 2026, 08:12 in UTC.
const MORNING: u64 = 1_798_531_920;

fn task(id: u32, title: &str) -> Task {
    Task {
        id,
        part: TaskPart::AUTOMATION,
        title: title.into(),
        text: format!("The text of {title}."),
        step: format!("The step of {title}."),
        thing: format!("Thing {id}"),
        tags: vec![TaskTag::Automation, TaskTag::Operator],
        state: TaskState::Open,
        is_over: false,
        by_person: false,
        since: Some(MORNING + u64::from(id)),
        finished: None,
        until: None,
    }
}

fn finished(id: u32, title: &str) -> Task {
    Task {
        state: TaskState::Done,
        is_over: true,
        finished: Some(MORNING + 3600 + u64::from(id)),
        ..task(id, title)
    }
}

fn with(tasks: impl IntoIterator<Item = Task>) -> Tasks {
    let mut view = Tasks::default();
    view.connected();
    view.event(TasksEvent::Keeping(TaskKeeping::Kept));
    for one in tasks {
        view.event(TasksEvent::Task(one));
    }
    view.view(&mut Fonts::new(), SIZE);
    view
}

/// Everything that is written on the screen.
fn texts(view: &mut Tasks) -> Vec<String> {
    let items = view.view(&mut Fonts::new(), TALL).into_iter();
    let texts = items.filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text),
        _ => None,
    });
    texts.collect()
}

fn says(view: &mut Tasks, text: &str) -> bool {
    // A paragraph has many pieces.
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    words(&texts(view).join(" ")).contains(text)
}

/// Buttons can say the same as a heading, so it looks only below the one before.
fn assert_order(view: &mut Tasks, order: &[&str]) {
    let shown = texts(view);
    let mut below = shown.iter();
    for one in order {
        assert!(below.any(|text| text == one), "{one}: {shown:?}");
    }
}

fn press(view: &mut Tasks, usage: u8) -> Option<Action> {
    let action = view.key(Key {
        usage,
        ..Key::default()
    });
    if let Some(action) = action {
        view.act(action);
    }
    view.view(&mut Fonts::new(), SIZE);
    action
}

#[test]
fn open_ones_come_first_and_the_newest_of_them_on_top() {
    let not_now = Task {
        state: TaskState::NotNow,
        ..task(9, "Later")
    };
    let timeless = Task {
        since: None,
        ..task(8, "Timeless")
    };
    let all = [
        finished(7, "Past"),
        finished(6, "Long past"),
        timeless,
        task(1, "Old"),
        task(2, "New"),
        not_now,
    ];
    let mut view = with(all);
    let order = [
        "Open",
        "New",
        "Old",
        "Timeless",
        "Not now",
        "Later",
        "Finished",
        "Past",
        "Long past",
    ];
    assert_order(&mut view, &order);
}

#[test]
fn an_open_task_says_what_since_when_and_the_next_step() {
    let mut view = with([Task {
        until: Some(MORNING + 86_400),
        ..task(1, "The battery is empty")
    }]);
    view.set_zone(&ZONES[0]);
    for text in [
        "The battery is empty",
        "The text of The battery is empty.",
        "The step of The battery is empty.",
        "Thing 1",
        "Tuesday, 29 December 2026",
        "Wednesday, 30 December 2026",
        "Automation",
        "Operator",
    ] {
        assert!(says(&mut view, text), "{text}: {:?}", texts(&mut view));
    }
}

#[test]
fn a_finished_task_says_who_finished_it() {
    let mut view = with([finished(1, "Past")]);
    assert!(says(&mut view, "Closed by itself"));
    assert!(says(&mut view, "Nothing is open."));
    assert!(!says(&mut view, "The step of"));
    view.event(TasksEvent::Task(Task {
        by_person: true,
        ..finished(1, "Past")
    }));
    assert!(!says(&mut view, "Closed by itself"));
    // Nobody can change what is over.
    let set = |action: &Action| matches!(action, Action::Set(..));
    assert!(!view.stops.iter().any(|stop| set(&stop.action)));
    view.act(Action::Set(1, TaskState::Open));
    assert_eq!(view.take_effects(), []);
}

#[test]
fn a_person_sets_the_state_and_the_cell_answers() {
    let mut view = with([task(1, "One")]);
    view.act(Action::Set(1, TaskState::Done));
    let (id, state) = (1, TaskState::Done);
    assert_eq!(view.take_effects(), [TasksRequest::Set { id, state }]);
    // Only the cell knows whether it worked.
    assert!(says(&mut view, "Not now"));
    view.event(TasksEvent::Task(Task {
        state,
        by_person: true,
        finished: Some(MORNING),
        ..task(1, "One")
    }));
    assert!(says(&mut view, "EvolOS has not noticed yet"));
    let (id, state) = (1, TaskState::Open);
    view.act(Action::Set(id, state));
    assert_eq!(view.take_effects(), [TasksRequest::Set { id, state }]);
    // What it is already and what is gone are no wishes.
    view.act(Action::Set(1, TaskState::Done));
    view.act(Action::Set(2, TaskState::Done));
    assert_eq!(view.take_effects(), []);
}

#[test]
fn enter_twice_does_not_change_the_next_task() {
    let mut view = with([task(1, "One"), task(2, "Two"), task(3, "Three")]);
    press(&mut view, keys::TAB);
    while view.focus != Some(Action::Set(2, TaskState::Done)) {
        press(&mut view, keys::TAB);
    }
    assert!(press(&mut view, keys::ENTER).is_some());
    view.event(TasksEvent::Task(finished(2, "Two")));
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(press(&mut view, keys::ENTER), None);
    assert_eq!(view.take_effects().len(), 1);
    // The next key goes on from there.
    press(&mut view, keys::TAB);
    assert_eq!(view.focus, Some(Action::Set(1, TaskState::Done)));
}

#[test]
fn the_focus_goes_on_where_a_button_was() {
    for (forward, expected) in [(true, 1), (false, 3)] {
        let mut view = with([task(1, "One"), task(2, "Two"), task(3, "Three")]);
        while view.focus != Some(Action::Set(2, TaskState::Done)) {
            press(&mut view, keys::TAB);
        }
        view.event(TasksEvent::Gone(2));
        view.view(&mut Fonts::new(), SIZE);
        assert!(!view.is_at_end(forward));
        view.move_focus(forward);
        let Some(Action::Set(id, _)) = view.focus else {
            panic!("{:?}", view.focus);
        };
        assert_eq!(id, expected);
    }
}

#[test]
fn the_mouse_presses_and_lets_go_on_the_same_button() {
    let mut view = with([task(1, "One")]);
    let done = Action::Set(1, TaskState::Done);
    let place = |view: &Tasks, of: Action| {
        let hit = view.hits.iter().find(|(_, action)| *action == of);
        let Rect { x, y, .. } = hit.expect("the button").0;
        (x + 2, y + 2)
    };
    let (on_done, on_close) = (place(&view, done), place(&view, Action::Close));
    assert_eq!(view.point(on_done, true), None);
    assert_eq!(view.point(on_done, false), Some(done));
    assert_eq!(view.point(on_done, true), None);
    assert_eq!(view.point(on_close, false), None);
}

#[test]
fn it_says_if_tasks_do_not_stay() {
    let mut view = with([task(1, "One")]);
    assert!(!says(&mut view, "cannot"));
    view.event(TasksEvent::Keeping(TaskKeeping::NotKept));
    assert!(says(&mut view, "EvolOS cannot save tasks now."));
    view.event(TasksEvent::Keeping(TaskKeeping::Unreadable));
    assert!(says(&mut view, "They stay as they are."));
    // Even without any task.
    view.event(TasksEvent::Gone(1));
    assert!(says(&mut view, "They stay as they are."));
}

#[test]
fn it_never_says_nothing_to_do_before_it_knows() {
    let mut view = Tasks::default();
    assert!(says(&mut view, "Tasks are starting"));
    assert!(says(&mut view, "Show the cells"));
    view.connected();
    assert!(says(&mut view, "Tasks are starting"));
    assert!(!says(&mut view, "Show the cells"));
    view.event(TasksEvent::Keeping(TaskKeeping::Kept));
    assert!(says(&mut view, "Nothing to do"));
    view.event(TasksEvent::Task(task(1, "One")));
    view.lost();
    assert!(!says(&mut view, "Nothing to do"));
    assert!(!says(&mut view, "One"));
}

#[test]
fn it_survives_whatever_the_cell_says() {
    let wide = |most: usize| "W".repeat(most);
    let mut view = with([]);
    for id in 0..=u32::try_from(MAX_TASKS).unwrap() {
        view.event(TasksEvent::Task(Task {
            title: wide(MAX_TASK_TITLE),
            text: wide(MAX_TASK_TEXT),
            step: wide(MAX_TASK_STEP),
            thing: wide(MAX_TASK_THING),
            tags: vec![TaskTag::Operator; 40],
            since: Some(u64::MAX - u64::from(id)),
            until: Some(u64::MAX / 1000),
            ..task(id, "")
        }));
    }
    let last = u32::try_from(MAX_TASKS).unwrap();
    view.act(Action::Set(last, TaskState::Done));
    assert_eq!(view.take_effects(), [], "one too many");
    view.event(TasksEvent::Task(Task {
        title: "\u{1b}[2J\nred".into(),
        tags: Vec::new(),
        since: Some(u64::MAX),
        ..task(0, "")
    }));
    assert!(says(&mut view, "[2Jred"));
    for size in [(0, 0), (1, 1), (320, 200), (640, 480), (3840, 2160)] {
        view.view(&mut Fonts::new(), size);
    }
}
