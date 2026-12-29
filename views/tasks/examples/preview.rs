//! Writes pictures of the view, to check its look without starting EvolOS:
//! `cargo run -p evolos-tasks-view --example preview --target <your PC> -- <folder>`

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use evolos_elements::{
    font::Fonts,
    paint::{Picture, Rect},
};
use evolos_protocol::{MAX_TASKS, Task, TaskKeeping, TaskPart, TaskState, TaskTag, TasksEvent};
use evolos_tasks_view::Tasks;

/// The 29th of December 2026, 08:12 in UTC.
const MORNING: u64 = 1_798_531_920;
const USUAL: (i32, i32) = (1366, 768);
/// Shows all of it at once.
const TALL: (i32, i32) = (1366, 1900);

fn task(id: u32, thing: &str, words: [&str; 3], tags: &[TaskTag]) -> Task {
    let [title, text, step] = words.map(String::from);
    Task {
        id,
        part: TaskPart::AUTOMATION,
        title,
        text,
        step,
        thing: thing.into(),
        tags: tags.to_vec(),
        state: TaskState::Open,
        is_over: false,
        by_person: false,
        since: Some(MORNING - u64::from(id) * 7000),
        finished: None,
        until: None,
    }
}

fn battery(id: u32) -> Task {
    let words = [
        "The battery of the window contact is almost empty",
        "It has 4 % left. The rule \"Heating off when a window is open\" depends on it.",
        "Put a new battery of the kind CR2032 into the contact.",
    ];
    let tags = [TaskTag::Automation, TaskTag::Operator];
    task(id, "Window contact in the kitchen", words, &tags)
}

fn inverter(id: u32) -> Task {
    let words = [
        "The inverter has not answered since this morning",
        "",
        "Check whether it has power and a network.",
    ];
    task(id, "Inverter", words, &[TaskTag::Automation])
}

fn all() -> Vec<Task> {
    let done = |task: Task, is_over, by_person| Task {
        state: TaskState::Done,
        is_over,
        by_person,
        finished: Some(MORNING),
        ..task
    };
    vec![
        battery(1),
        Task {
            until: Some(MORNING + 86_400),
            since: None,
            ..inverter(2)
        },
        Task {
            state: TaskState::NotNow,
            ..battery(3)
        },
        done(inverter(4), false, true),
        done(battery(5), true, true),
        done(inverter(6), true, false),
    ]
}

fn with(keeping: TaskKeeping, tasks: Vec<Task>) -> Tasks {
    let mut view = Tasks::default();
    view.connected();
    view.event(TasksEvent::Keeping(keeping));
    for one in tasks {
        view.event(TasksEvent::Task(one));
    }
    view
}

fn save(view: &mut Tasks, folder: &Path, name: &str, (width, height): (i32, i32)) {
    let mut fonts = Fonts::new();
    view.view(&mut fonts, (width, height));
    let items = view.view(&mut fonts, (width, height));
    let mut picture = Picture::new(width, height);
    picture.paint(&items, Rect::new(0, 0, width, height), &mut fonts);
    let mut data = format!("P6 {width} {height} 255\n").into_bytes();
    for pixel in picture.pixels {
        data.extend_from_slice(&pixel.to_be_bytes()[1..]);
    }
    std::fs::write(folder.join(format!("{name}.ppm")), data).expect("the picture");
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&folder).expect("the folder");
    let mut view = with(TaskKeeping::Kept, all());
    save(&mut view, &folder, "1-all", TALL);
    save(&mut view, &folder, "1-usual", USUAL);
    save(&mut view, &folder, "1-narrow", (400, 2600));
    view.move_focus(true);
    save(&mut view, &folder, "1-focus", USUAL);
    let mut view = with(TaskKeeping::Unreadable, all());
    save(&mut view, &folder, "2-unreadable", USUAL);
    save(&mut Tasks::default(), &folder, "3-no-cell", USUAL);
    for (name, keeping) in [
        ("4-starting", TaskKeeping::Starting),
        ("5-nothing", TaskKeeping::Kept),
        ("6-not-kept", TaskKeeping::NotKept),
    ] {
        let mut view = with(keeping, Vec::new());
        save(&mut view, &folder, name, USUAL);
        save(&mut view, &folder, &format!("{name}-tiny"), (320, 200));
    }
    let count = u32::try_from(MAX_TASKS).expect("a small number");
    let mut view = with(TaskKeeping::Kept, (0..count).map(battery).collect());
    let mut fonts = Fonts::new();
    view.view(&mut fonts, USUAL);
    let start = Instant::now();
    for _ in 0..20 {
        view.view(&mut fonts, USUAL);
    }
    println!("{count} tasks: {:?} for each picture", start.elapsed() / 20);
}
