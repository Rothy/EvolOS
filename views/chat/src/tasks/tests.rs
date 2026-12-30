use super::*;
use crate::app::{Effect, tests::*};
use evolos_elements::paint::Shape;
use evolos_protocol::{End, Task, TaskKeeping, TaskPart, TaskState, TaskTag, TasksRequest, keys};
use std::{string::String, vec};

fn task(id: u32, title: &str) -> Task {
    Task {
        id,
        part: TaskPart::AUTOMATION,
        title: title.into(),
        text: String::new(),
        step: "Look at it.".into(),
        thing: String::new(),
        tags: vec![TaskTag::Automation],
        state: TaskState::Open,
        is_over: false,
        by_person: false,
        since: None,
        finished: None,
        until: None,
    }
}

fn with_tasks() -> App {
    let mut app = started();
    app.tasks_connected();
    app.task(TasksEvent::Keeping(TaskKeeping::Kept));
    app.task(TasksEvent::Task(task(1, "Change the battery")));
    app.take_effects();
    app
}

fn shows(app: &mut App, text: &str) -> bool {
    let items = app.view();
    let mut items = items.iter();
    items.any(|item| matches!(&item.shape, Shape::Text { text: shown, .. } if shown == text))
}

#[test]
fn the_menu_and_words_open_the_tasks_and_escape_leads_back() {
    let mut app = with_tasks();
    app.act(Action::ToggleCells);
    click(&mut app, Action::OpenTasks);
    assert_eq!(app.view, View::Tasks);
    for words in ["tasks", "Show tasks.", "my tasks", "Show my tasks"] {
        let mut app = with_tasks();
        enter(&mut app, words);
        assert_eq!(app.view, View::Tasks, "{words}");
        assert!(shows(&mut app, "Change the battery"));
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.view, View::Chat);
    }
}

#[test]
fn the_tasks_lead_back_to_the_list_before() {
    let mut app = with_tasks();
    app.act(Action::OpenAutomation);
    app.act(Action::OpenTasks);
    app.act(Action::OpenTasks);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Automation);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
}

#[test]
fn a_person_says_that_a_task_is_done() {
    let mut app = with_tasks();
    app.act(Action::OpenTasks);
    app.view();
    press(&mut app, keys::TAB);
    assert_eq!(app.take_effects(), []);
    press(&mut app, keys::ENTER);
    let (id, state) = (1, TaskState::Done);
    let done = Effect::Tasks(TasksRequest::Set { id, state });
    assert_eq!(app.take_effects(), [done]);
}

#[test]
fn a_cell_that_starts_again_sends_its_tasks_again() {
    let mut app = with_tasks();
    app.act(Action::OpenTasks);
    app.tasks_lost();
    assert!(shows(&mut app, "Tasks are starting"));
    app.tasks_connected();
    app.task(TasksEvent::Keeping(TaskKeeping::Kept));
    app.task(TasksEvent::Task(task(7, "Look at the inverter")));
    assert!(shows(&mut app, "Look at the inverter"));
    assert!(!shows(&mut app, "Change the battery"));
}

#[test]
fn a_view_of_a_person_with_this_name_comes_first() {
    let mut app = with_tasks();
    let view = r#"{"title":"Tasks","content":[{"text":"Hello"}]}"#;
    exchange(&mut app, "I need a flibber", view, End::Finished);
    app.act(Action::OpenChat);
    enter(&mut app, "show my tasks");
    assert!(matches!(app.view, View::Made(_)));
    // The menu still leads to the list of EvolOS.
    app.act(Action::ToggleCells);
    click(&mut app, Action::OpenTasks);
    assert_eq!(app.view, View::Tasks);
}
