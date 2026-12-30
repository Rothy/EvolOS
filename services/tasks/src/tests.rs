//! The storage, the clock, the parts and the chat, each played by a test.

use core::time::Duration;
use evolos_protocol::{
    MAX_LIVE_TASKS, MAX_PAST_TASKS, MAX_TASK_KEY, MAX_TASK_PARTS, MAX_TASK_STEP, MAX_TASK_TEXT,
    MAX_TASK_THING, MAX_TASK_TITLE, MAX_TASKS, MAX_TEXT, NewTask, Saving, Task, TaskEvent,
    TaskFileEvent, TaskFileRequest, TaskKeeping, TaskPart, TaskProblem, TaskRequest, TaskState,
    TaskTag, TasksEvent, TasksRequest, TimeEvent, TimeSource,
};
use evolos_saved::TASKS;

use crate::{Note, Tasks, allowance, kept::Kept, saved, stick::PAUSE, tasks::PATIENCE};

const AUTOMATION: TaskPart = TaskPart::AUTOMATION;
const OTHER: TaskPart = TaskPart(200);
const SECOND: Duration = Duration::from_secs(1);
/// In milliseconds since 1970.
const STARTED: u64 = 1_798_000_000_000;

/// A stick that takes everything, or nothing.
struct Home {
    tasks: Tasks,
    now: Duration,
    content: Vec<u8>,
    /// Still arriving.
    parts: Vec<u8>,
    takes: bool,
    /// How often something was written.
    saves: usize,
}

fn new(key: &str) -> NewTask {
    NewTask {
        key: key.into(),
        title: format!("Look after {key}"),
        text: "Two automations use it.".into(),
        step: "Check its display.".into(),
        thing: key.into(),
        tags: vec![TaskTag::Operator],
        ago: Duration::ZERO,
        until: None,
    }
}

fn put(key: &str) -> TaskRequest {
    TaskRequest::Put(new(key))
}

fn close(key: &str) -> TaskRequest {
    TaskRequest::Close { key: key.into() }
}

fn known(key: &str, state: TaskState) -> TaskEvent {
    let key = key.into();
    TaskEvent::Known { key, state }
}

fn time(started: u64) -> TimeEvent {
    TimeEvent::Time {
        started,
        source: TimeSource::Network,
    }
}

impl Home {
    /// The cell starts and gets everything but the content of the stick.
    fn silent(content: &[u8]) -> Home {
        let mut tasks = Tasks::new(Duration::ZERO);
        tasks.storage_connected();
        tasks.chat_connected();
        for part in [AUTOMATION, OTHER] {
            assert!(tasks.part_connected(part, Duration::ZERO));
        }
        tasks.time(time(STARTED), Duration::ZERO);
        Home {
            tasks,
            now: Duration::ZERO,
            content: content.into(),
            parts: Vec::new(),
            takes: true,
            saves: 0,
        }
    }

    fn start(content: &[u8]) -> Home {
        let mut home = Home::silent(content);
        home.read_stick();
        home
    }

    fn read_stick(&mut self) {
        let content = self.content.clone();
        let count = content.len().div_ceil(MAX_TEXT).max(1);
        for index in 0..count {
            let data = content.chunks(MAX_TEXT).nth(index).unwrap_or_default();
            let (data, last) = (data.into(), index + 1 == count);
            self.tasks
                .storage(TaskFileEvent::Content { data, last }, self.now);
        }
    }

    /// Lets the storage work for some time.
    fn wait(&mut self, time: Duration) {
        let end = self.now + time;
        for round in 0.. {
            assert!(round < 1_000_000, "it never sleeps");
            self.save();
            let due = self.tasks.due().filter(|due| *due <= end);
            let Some(due) = due else {
                break;
            };
            self.now = due.max(self.now);
            self.tasks.tick(self.now);
        }
        self.now = end;
    }

    fn save(&mut self) {
        while let Some(request) = self.tasks.next_for_storage(self.now) {
            let TaskFileRequest::Save { data, last } = request;
            assert!(data.len() <= MAX_TEXT);
            self.parts.extend(data);
            if last {
                let new = core::mem::take(&mut self.parts);
                assert!(new.len() <= TASKS.most);
                self.saves += 1;
                let saving = if self.takes {
                    self.content = new;
                    Saving::Done
                } else {
                    Saving::Fails
                };
                self.tasks.storage(TaskFileEvent::Saving(saving), self.now);
            }
        }
    }

    /// What the part hears after this.
    fn ask(&mut self, part: TaskPart, request: TaskRequest) -> Vec<TaskEvent> {
        self.hear(part);
        assert!(self.tasks.takes_from(part, self.now), "it has asked a lot");
        self.tasks.ask(part, request, self.now);
        self.hear(part)
    }

    fn hear(&mut self, part: TaskPart) -> Vec<TaskEvent> {
        core::iter::from_fn(|| self.tasks.next_for_part(part)).collect()
    }

    fn set(&mut self, title: &str, state: TaskState) {
        let id = self.task(title).id;
        self.tasks.person(TasksRequest::Set { id, state }, self.now);
    }

    /// As a chat that was just started sees it.
    fn seen(&mut self) -> (TaskKeeping, Vec<Task>) {
        self.tasks.chat_connected();
        let Some(TasksEvent::Keeping(keeping)) = self.tasks.next_for_chat() else {
            panic!("it comes first");
        };
        let tasks = core::iter::from_fn(|| self.tasks.next_for_chat());
        let tasks = tasks.map(|event| match event {
            TasksEvent::Task(task) => task,
            other => panic!("{other:?}"),
        });
        (keeping, tasks.collect())
    }

    fn all(&mut self) -> Vec<Task> {
        self.seen().1
    }

    /// The newest one for this key, which is in the title.
    fn task(&mut self, key: &str) -> Task {
        let title = new(key).title;
        let all = self.all().into_iter();
        let mut all = all.filter(|task| task.title == title);
        all.next_back().expect(key)
    }

    fn restart(self) -> Home {
        Home::start(&self.content)
    }
}

#[test]
fn a_part_adds_changes_and_closes_a_task() {
    let mut home = Home::start(&[]);
    assert_eq!(home.hear(AUTOMATION), [TaskEvent::Ready]);
    home.now = 100 * SECOND;
    let mut first = new("pump");
    first.ago = 40 * SECOND;
    let first = TaskRequest::Put(first);
    let open = known("pump", TaskState::Open);
    assert_eq!(home.ask(AUTOMATION, first), std::slice::from_ref(&open));
    let task = home.task("pump");
    assert_eq!(task.since, Some(STARTED / 1000 + 60));
    assert_eq!((task.state, task.is_over), (TaskState::Open, false));
    assert_eq!(task.part, AUTOMATION);

    // The same cause again.
    home.now = 200 * SECOND;
    let mut again = new("pump");
    again.text = "Three automations use it.".into();
    assert_eq!(home.ask(AUTOMATION, TaskRequest::Put(again)), [open]);
    let [changed] = &home.all()[..] else {
        panic!("one cause makes one task");
    };
    assert_eq!(changed.text, "Three automations use it.");
    assert_eq!((changed.id, changed.since), (task.id, task.since));

    assert_eq!(home.ask(AUTOMATION, close("pump")), []);
    let closed = home.task("pump");
    assert_eq!((closed.state, closed.is_over), (TaskState::Done, true));
    assert!(!closed.by_person);
    assert_eq!(closed.finished, Some(STARTED / 1000 + 200));
    // It happens again later, which is another task.
    home.ask(AUTOMATION, put("pump"));
    assert_eq!(home.all().len(), 2);
    assert_ne!(home.task("pump").id, closed.id);
}

#[test]
fn no_part_can_reach_the_task_of_another_one() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("pump"));
    home.set("pump", TaskState::NotNow);
    let before = home.task("pump");
    // It knows the key, and says that it is somebody else.
    assert_eq!(home.hear(OTHER), [TaskEvent::Ready]);
    assert_eq!(home.ask(OTHER, close("pump")), []);
    let mut lie = new("pump");
    lie.title = "Nothing to do".into();
    lie.tags = vec![TaskTag::Automation, TaskTag::Automation];
    let answer = home.ask(OTHER, TaskRequest::Put(lie));
    assert_eq!(answer, [known("pump", TaskState::Open)], "its own new one");

    assert_eq!(home.task("pump"), before);
    let all = home.all();
    let other = all.iter().find(|task| task.part == OTHER).unwrap();
    assert_eq!((all.len(), other.title.as_str()), (2, "Nothing to do"));
    assert_eq!(other.tags, [], "only the channel says where it comes from");
    assert_eq!(before.tags, [TaskTag::Automation, TaskTag::Operator]);

    // A new channel tells each of them only its own ones.
    home.now = SECOND;
    for (part, state) in [(AUTOMATION, TaskState::NotNow), (OTHER, TaskState::Open)] {
        assert!(home.tasks.part_connected(part, home.now));
        let own = [known("pump", state), TaskEvent::Ready];
        assert_eq!(home.hear(part), own);
    }
    // And after a restart as well.
    home.wait(PAUSE);
    let mut home = home.restart();
    assert_eq!(home.hear(OTHER)[0], known("pump", TaskState::Open));
    home.ask(OTHER, close("pump"));
    assert_eq!(home.task("pump").state, TaskState::NotNow);
}

#[test]
fn only_a_person_says_that_something_is_done() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("battery"));
    home.now = 50 * SECOND;
    home.set("battery", TaskState::Done);
    assert_eq!(
        home.hear(AUTOMATION),
        [known("battery", TaskState::Done)],
        "the part hears about it"
    );
    let done = home.task("battery");
    assert_eq!((done.by_person, done.is_over), (true, false));
    assert_eq!(done.finished, Some(STARTED / 1000 + 50));
    // The battery is still empty, but nobody wants to read that again.
    let still = home.ask(AUTOMATION, put("battery"));
    assert_eq!(still, [known("battery", TaskState::Done)]);
    assert_eq!(home.all(), std::slice::from_ref(&done));

    home.set("battery", TaskState::Open);
    let open = home.task("battery");
    assert_eq!((open.by_person, open.finished), (false, None));
    home.set("battery", TaskState::Done);
    home.now = 90 * SECOND;
    home.ask(AUTOMATION, close("battery"));
    let over = home.task("battery");
    assert!(over.by_person && over.is_over);
    assert_eq!(over.finished, done.finished, "when the person did it");

    // What is over stays as it is.
    home.set("battery", TaskState::Open);
    assert_eq!(home.task("battery"), over);
    let foreign = TasksRequest::Set {
        id: 77,
        state: TaskState::Done,
    };
    home.tasks.person(foreign, home.now);
    assert_eq!(home.all(), [over]);
}

#[test]
fn everything_survives_a_restart() {
    let mut home = Home::start(&[]);
    for key in ["old", "battery", "inverter", "sensor"] {
        home.ask(AUTOMATION, put(key));
    }
    home.ask(OTHER, put("update"));
    home.ask(AUTOMATION, close("old"));
    home.set("battery", TaskState::Done);
    home.set("sensor", TaskState::NotNow);
    home.wait(PAUSE);
    let without_ids = |home: &mut Home| {
        let tasks = home.all().into_iter();
        tasks.map(|task| Task { id: 0, ..task }).collect::<Vec<_>>()
    };
    let before = without_ids(&mut home);
    let mut home = home.restart();
    assert_eq!(home.seen().0, TaskKeeping::Kept);
    assert_eq!(without_ids(&mut home), before);
    let own = [
        known("inverter", TaskState::Open),
        known("battery", TaskState::Done),
        known("sensor", TaskState::NotNow),
    ];
    let heard = home.hear(AUTOMATION);
    assert_eq!(heard.last(), Some(&TaskEvent::Ready));
    assert_eq!(
        heard.len(),
        own.len() + 1,
        "the history is not its business"
    );
    assert!(own.iter().all(|one| heard.contains(one)));
    // The reason went away while nobody was there.
    home.ask(AUTOMATION, close("inverter"));
    assert!(home.task("inverter").is_over);
    home.wait(PAUSE);
    let saves = home.saves;
    home.wait(100 * PAUSE);
    assert_eq!(home.saves, saves, "nothing is different");
}

/// The cell ends after each message that it sends to the storage.
#[test]
fn a_restart_in_the_middle_leaves_the_old_or_the_new_tasks() {
    let mut home = Home::start(&[]);
    for number in 0..10 {
        home.ask(AUTOMATION, put(&format!("sensor {number}")));
    }
    home.wait(PAUSE);
    let old = home.content.clone();
    for number in 0..10 {
        home.ask(AUTOMATION, close(&format!("sensor {number}")));
    }
    home.now += PAUSE;
    let mut messages = Vec::new();
    while let Some(TaskFileRequest::Save { data, last }) = home.tasks.next_for_storage(home.now) {
        messages.push((data, last));
    }
    assert!(messages.len() > 1);
    assert!(messages.iter().rev().skip(1).all(|(_, last)| !last));
    // The storage takes only what came to its end.
    let new: Vec<u8> = messages.into_iter().flat_map(|(data, _)| data).collect();
    for (content, is_over) in [(old, false), (new, true)] {
        let all = Home::start(&content).all();
        assert_eq!(all.len(), 10);
        assert!(all.iter().all(|task| task.is_over == is_over));
    }
}

#[test]
fn damaged_tasks_stay_on_the_stick() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("pump"));
    home.ask(OTHER, put("update"));
    home.wait(PAUSE);
    let good = home.content.clone();
    let mut bad: Vec<Vec<u8>> = (1..good.len()).map(|end| good[..end].into()).collect();
    // From a newer version, or from none.
    bad.extend([0, 2, 255].map(|form| [&[form], &good[1..]].concat()));
    bad.push([&good[..], &[0]].concat());
    bad.push(vec![1; TASKS.most]);
    bad.push(vec![255; 5000]);
    for content in bad {
        let mut home = Home::start(&content);
        assert_eq!(home.seen(), (TaskKeeping::Unreadable, vec![]));
        assert!(home.tasks.take_notes().contains(&Note::Unreadable));
        assert_eq!(home.hear(AUTOMATION), [TaskEvent::Ready]);
        // It works, but only until the next start.
        home.ask(AUTOMATION, put("pump"));
        home.set("pump", TaskState::Done);
        home.wait(10 * PAUSE);
        assert_eq!((home.saves, &home.content), (0, &content));
        assert_eq!(home.seen().0, TaskKeeping::Unreadable);
        // Also if the storage starts again.
        home.tasks.storage_connected();
        home.read_stick();
        home.wait(10 * PAUSE);
        assert_eq!((home.saves, home.all().len()), (0, 1));
    }
}

/// Each byte of a good file gets each value that differs in one bit.
#[test]
fn no_damaged_byte_ends_the_cell_or_breaks_a_limit() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("pump"));
    home.ask(AUTOMATION, put("lamp"));
    home.ask(AUTOMATION, close("lamp"));
    home.wait(PAUSE);
    let good = home.content.clone();
    for place in 0..good.len() {
        for bit in 0..8 {
            let mut content = good.clone();
            content[place] ^= 1 << bit;
            let mut home = Home::start(&content);
            for task in home.all() {
                assert!(task.title.len() <= MAX_TASK_TITLE);
            }
            home.ask(AUTOMATION, put("new"));
            home.wait(PAUSE);
            home.restart().all();
        }
    }
}

#[test]
fn what_no_version_would_write_is_not_taken() {
    let content = |change: fn(&mut Vec<Kept>)| {
        let mut home = Home::start(&[]);
        home.ask(AUTOMATION, put("pump"));
        home.wait(PAUSE);
        let mut all = saved::read(&home.content).unwrap();
        change(&mut all);
        saved::write(&all, None)
    };
    fn more(all: &mut Vec<Kept>, count: usize, key: fn(usize) -> String) {
        for number in 0..count {
            let (part, words, since) = (all[0].part, all[0].words.clone(), all[0].since);
            all.push(Kept::new(0, part, key(number), words, since));
        }
    }
    assert!(saved::read(&content(|_| {})).is_ok());
    let wrong: [fn(&mut Vec<Kept>); 9] = [
        |all| all[0].key = "x".repeat(MAX_TASK_KEY + 1),
        |all| all[0].key.clear(),
        |all| all[0].words.title = "x".repeat(MAX_TASK_TITLE + 1),
        |all| all[0].words.text = "x".repeat(MAX_TASK_TEXT + 1),
        |all| all[0].is_over = true,
        |all| all[0].by_person = true,
        |all| more(all, 1, |_| "pump".into()),
        |all| more(all, MAX_LIVE_TASKS, |number| format!("{number}")),
        |all| {
            for part in 0..MAX_TASK_PARTS as u8 {
                more(all, 1, |_| "pump".into());
                all.last_mut().unwrap().part = TaskPart(100 + part);
            }
        },
    ];
    for (index, change) in wrong.into_iter().enumerate() {
        let read = saved::read(&content(change));
        assert!(read.is_err(), "{index}");
    }
}

#[test]
fn a_part_that_floods_harms_only_itself() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("battery"));
    home.ask(AUTOMATION, put("lamp"));
    home.ask(AUTOMATION, close("lamp"));
    home.hear(OTHER);
    let (mut taken, mut refused) = (0, 0);
    let hour = 3600 * SECOND;
    let start = home.now;
    let mut number = 0;
    while home.now < start + hour {
        while home.tasks.takes_from(OTHER, home.now) {
            number += 1;
            // Never the same, sometimes much too long, and sometimes closed.
            let key = format!("flood {}", number % 1000);
            let request = match number % 3 {
                0 => close(&format!("flood {}", (number - 2) % 1000)),
                _ => TaskRequest::Put(NewTask {
                    text: "\u{1F4A1}".repeat(number % 300),
                    ..new(&key)
                }),
            };
            home.tasks.ask(OTHER, request, home.now);
            taken += 1;
            let answers = home.hear(OTHER);
            let is_refused = |event: &&TaskEvent| matches!(event, TaskEvent::Refused { .. });
            refused += answers.iter().filter(is_refused).count();
        }
        home.wait(SECOND / 10);
        while home.tasks.next_for_chat().is_some() {}
    }
    let most = allowance::MOST as usize + (hour.as_millis() / allowance::EACH.as_millis()) as usize;
    assert!(taken > 1000 && taken <= most + 1, "{taken}");
    assert!(refused > 0);
    assert!(home.saves <= (hour.as_secs() / PAUSE.as_secs()) as usize + 2);
    let all = home.all();
    let of = |part| all.iter().filter(move |task| task.part == part);
    let live = of(OTHER).filter(|task| !task.is_over).count();
    assert_eq!(live, MAX_LIVE_TASKS);
    assert_eq!(of(OTHER).count() - live, MAX_PAST_TASKS);
    assert!(of(OTHER).all(|task| task.text.len() <= MAX_TASK_TEXT));
    let count = |notes: &[Note]| {
        let is_refusal = |note: &&Note| matches!(note, Note::Refused(..));
        notes.iter().filter(is_refusal).count()
    };
    assert_eq!(count(&home.tasks.take_notes()), 1, "the log stays short");

    // The other part still has its tasks, its history and its room.
    let own: Vec<_> = of(AUTOMATION).map(|task| task.is_over).collect();
    assert_eq!(own.len(), 2);
    let open = [known("inverter", TaskState::Open)];
    assert_eq!(home.ask(AUTOMATION, put("inverter")), open);
    // A new channel gives no new allowance.
    while home.tasks.takes_from(OTHER, home.now) {
        home.tasks.ask(OTHER, close("nothing"), home.now);
    }
    assert!(home.tasks.part_connected(OTHER, home.now));
    assert!(!home.tasks.takes_from(OTHER, home.now));
    assert!(home.tasks.due().is_some_and(|due| due > home.now));
}

#[test]
fn the_longest_tasks_fit_into_the_file() {
    let mut home = Home::silent(&[]);
    home.read_stick();
    let parts = (100..98 + MAX_TASK_PARTS as u8).map(TaskPart);
    let parts: Vec<_> = parts.chain([AUTOMATION, OTHER]).collect();
    let long = |most: usize| "x".repeat(most + 50);
    for &part in &parts {
        assert!(home.tasks.part_connected(part, home.now));
        for number in 0..MAX_PAST_TASKS + MAX_LIVE_TASKS {
            let key = format!("{number:0>width$}", width = MAX_TASK_KEY);
            let task = NewTask {
                key: key.clone(),
                title: long(MAX_TASK_TITLE),
                text: long(MAX_TASK_TEXT),
                step: long(MAX_TASK_STEP),
                thing: long(MAX_TASK_THING),
                tags: vec![TaskTag::Operator; 9],
                ago: Duration::ZERO,
                until: Some(u64::MAX),
            };
            home.tasks.ask(part, TaskRequest::Put(task), home.now);
            if number < MAX_PAST_TASKS {
                home.tasks.ask(part, TaskRequest::Close { key }, home.now);
            }
        }
    }
    assert!(
        !home.tasks.part_connected(TaskPart(99), home.now),
        "no room"
    );
    assert_eq!(home.all().len(), MAX_TASKS);
    home.wait(PAUSE);
    assert!(home.content.len() > TASKS.most / 2);
    let mut home = Home::start(&home.content.clone());
    assert_eq!(home.seen().0, TaskKeeping::Kept);
    assert_eq!(home.all().len(), MAX_TASKS);
}

#[test]
fn unusable_tasks_are_refused_and_long_ones_cut() {
    let mut home = Home::start(&[]);
    let refused = |key: &str| {
        let (key, problem) = (key.into(), TaskProblem::Unusable);
        [TaskEvent::Refused { key, problem }]
    };
    let long = "k".repeat(MAX_TASK_KEY + 1);
    assert_eq!(home.ask(AUTOMATION, put("")), refused(""));
    assert_eq!(home.ask(AUTOMATION, put(&long)), refused(&long[1..]));
    let nameless = NewTask {
        title: "  ".into(),
        ..new("pump")
    };
    let nameless = TaskRequest::Put(nameless);
    assert_eq!(home.ask(AUTOMATION, nameless), refused("pump"));
    assert_eq!(home.all(), []);
    let task = NewTask {
        // Each character has three bytes, so the limit is inside of one.
        title: "\u{20AC}".repeat(MAX_TASK_TITLE),
        ago: Duration::MAX,
        ..new("pump")
    };
    home.ask(AUTOMATION, TaskRequest::Put(task));
    let [task] = &home.all()[..] else {
        panic!("one task");
    };
    assert_eq!(task.title.chars().count(), MAX_TASK_TITLE / 3);
    assert_eq!(task.since, Some(0));
}

#[test]
fn nobody_can_ask_before_the_stick_was_read() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("pump"));
    home.wait(PAUSE);
    let mut home = Home::silent(&home.content);
    assert_eq!(home.seen(), (TaskKeeping::Starting, vec![]));
    assert!(!home.tasks.takes_from(AUTOMATION, home.now));
    assert_eq!(home.hear(AUTOMATION), []);
    home.read_stick();
    let own = [known("pump", TaskState::Open), TaskEvent::Ready];
    assert_eq!(home.hear(AUTOMATION), own);
    assert!(home.tasks.takes_from(AUTOMATION, home.now));
}

#[test]
fn a_stick_that_comes_late_joins_what_is_there() {
    let mut before = Home::start(&[]);
    for key in ["battery", "pump", "gate"] {
        before.ask(AUTOMATION, put(key));
    }
    before.set("battery", TaskState::NotNow);
    before.wait(PAUSE);
    let since = before.task("pump").since;

    // The storage never answers, or it says that there is nothing.
    for says_so in [false, true] {
        let mut home = Home::silent(&before.content);
        if says_so {
            let fails = TaskFileEvent::Saving(Saving::Fails);
            home.tasks.storage(fails, home.now);
        }
        home.wait(PATIENCE);
        assert_eq!(home.seen(), (TaskKeeping::NotKept, vec![]));
        assert_eq!(home.hear(AUTOMATION), [TaskEvent::Ready]);
        home.now = 1000 * SECOND;
        for key in ["battery", "pump", "lamp", "fan"] {
            home.ask(AUTOMATION, put(key));
        }
        home.set("pump", TaskState::Done);
        home.ask(AUTOMATION, close("fan"));
        home.wait(PAUSE);
        assert_eq!(home.saves, 0, "nobody knows what is there");

        home.read_stick();
        let heard = home.hear(AUTOMATION);
        assert_eq!(heard.last(), Some(&TaskEvent::Ready), "it hears all again");
        assert_eq!(heard.len(), 5);
        assert_eq!(home.all().len(), 5);
        assert_eq!(home.task("battery").state, TaskState::NotNow);
        let pump = home.task("pump");
        assert_eq!((pump.state, pump.since), (TaskState::Done, since));
        assert_eq!(home.seen().0, TaskKeeping::Kept);
        home.wait(PAUSE);
        assert_eq!(home.restart().all().len(), 5);
    }
}

#[test]
fn too_many_tasks_after_a_late_stick_are_refused() {
    let fill = |home: &mut Home, name: &str, count: usize| {
        for number in 0..count {
            home.ask(AUTOMATION, put(&format!("{name} {number}")));
        }
    };
    let mut before = Home::start(&[]);
    fill(&mut before, "old", MAX_LIVE_TASKS - 1);
    before.wait(PAUSE);
    let mut home = Home::silent(&before.content);
    home.wait(PATIENCE);
    fill(&mut home, "new", 3);
    while home.tasks.next_for_chat().is_some() {}
    home.read_stick();
    let refused = home.hear(AUTOMATION).into_iter();
    let refused = refused.filter(|event| matches!(event, TaskEvent::Refused { .. }));
    assert_eq!(refused.count(), 2);
    let gone = core::iter::from_fn(|| home.tasks.next_for_chat());
    let gone = gone.filter(|event| matches!(event, TasksEvent::Gone(_)));
    assert_eq!(gone.count(), 2);
    assert_eq!(home.all().len(), MAX_LIVE_TASKS);
    home.wait(PAUSE);
    assert_eq!(home.restart().seen().0, TaskKeeping::Kept);
}

#[test]
fn what_a_person_did_is_saved_at_once() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("battery"));
    home.save();
    assert_eq!(home.saves, 1);
    home.ask(AUTOMATION, put("pump"));
    home.save();
    assert_eq!(home.saves, 1, "a part has to wait");
    home.set("battery", TaskState::Done);
    home.save();
    assert_eq!(home.saves, 2);
    let mut home = home.restart();
    assert_eq!(home.task("battery").state, TaskState::Done);
    assert_eq!(home.task("pump").state, TaskState::Open);
}

#[test]
fn a_stick_that_takes_nothing_is_no_secret() {
    let mut home = Home::start(&[]);
    home.takes = false;
    home.ask(AUTOMATION, put("battery"));
    home.save();
    assert_eq!(
        home.tasks.next_for_chat(),
        Some(keeping(TaskKeeping::NotKept))
    );
    // The storage goes on trying by itself.
    let done = TaskFileEvent::Saving(Saving::Done);
    home.tasks.storage(done, home.now);
    assert_eq!(home.seen().0, TaskKeeping::Kept);
}

fn keeping(keeping: TaskKeeping) -> TasksEvent {
    TasksEvent::Keeping(keeping)
}

#[test]
fn a_storage_that_starts_again_gets_what_is_newer_here() {
    let mut home = Home::start(&[]);
    home.ask(AUTOMATION, put("battery"));
    home.wait(PAUSE);
    home.ask(AUTOMATION, close("battery"));
    home.tasks.storage_connected();
    home.wait(PAUSE);
    assert_eq!(home.saves, 1, "first it has to say what is there");
    home.read_stick();
    home.wait(PAUSE);
    assert_eq!(home.saves, 2);
    assert!(home.restart().task("battery").is_over);
}

#[test]
fn times_follow_the_clock_and_stay_after_a_restart() {
    let mut home = Home::silent(&[]);
    home.tasks = Tasks::new(Duration::ZERO);
    home.tasks.storage_connected();
    home.tasks.part_connected(AUTOMATION, Duration::ZERO);
    home.read_stick();
    home.now = 10 * SECOND;
    home.ask(AUTOMATION, put("battery"));
    assert_eq!(home.task("battery").since, None, "nobody knows the time");
    home.wait(PAUSE);
    assert_eq!(home.content, {
        let mut home = Home::start(&home.content);
        home.ask(AUTOMATION, put("battery"));
        home.wait(PAUSE);
        home.content
    });
    // The clock of the PC is years behind, and the network knows better.
    for started in [1_000_000_000_000, STARTED] {
        home.tasks.time(time(started), home.now);
        assert_eq!(home.task("battery").since, Some(started / 1000 + 10));
    }
    home.wait(2 * PAUSE);
    let mut home = Home::silent(&home.content);
    home.tasks.time(time(STARTED + 5_000_000), home.now);
    home.read_stick();
    assert_eq!(home.task("battery").since, Some(STARTED / 1000 + 10));
}

#[test]
fn the_chat_hears_only_what_is_new() {
    let mut home = Home::start(&[]);
    for number in 0..=MAX_PAST_TASKS {
        home.now += 60 * SECOND;
        let key = format!("{number}");
        home.ask(AUTOMATION, put(&key));
        home.ask(AUTOMATION, close(&key));
        let first = home.tasks.next_for_chat();
        if number == 0 {
            assert_eq!(first, Some(keeping(TaskKeeping::Kept)));
        } else if number == MAX_PAST_TASKS {
            assert!(matches!(first, Some(TasksEvent::Gone(_))), "the oldest one");
        } else {
            assert!(matches!(first, Some(TasksEvent::Task(_))));
            assert_eq!(home.tasks.next_for_chat(), None);
        }
        while home.tasks.next_for_chat().is_some() {}
    }
    let all = home.all();
    assert_eq!(all.len(), MAX_PAST_TASKS);
    assert!(all.iter().all(|task| task.title != new("0").title));
}

/// It asked for a lot, and its channel broke. Nobody reads from it any more.
#[test]
fn a_part_that_is_gone_does_not_keep_the_cell_awake() {
    let mut home = Home::start(&[]);
    while home.tasks.takes_from(OTHER, home.now) {
        home.tasks.ask(OTHER, put("update"), home.now);
    }
    home.wait(PAUSE);
    assert_eq!(home.tasks.due(), None);
}

#[test]
fn without_news_it_sleeps() {
    let mut home = Home::start(&[]);
    home.hear(AUTOMATION);
    home.wait(1000 * SECOND);
    assert_eq!((home.saves, home.tasks.due()), (0, None));
}
