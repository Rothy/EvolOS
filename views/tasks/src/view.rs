//! Arranges the view: the open tasks below each other, each with what a person can
//! say about it, then those for later, then the finished ones.

use alloc::vec::Vec;
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    font::Fonts,
    icon::Icon,
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    style::{BUTTON, GROUND, MARGIN, NEAR, ROW},
};
use evolos_protocol::{Task, TaskKeeping, TaskState};

use crate::{
    state::{Action, Tasks},
    words::{INTRO, NO_CELL, NOT_KEPT, NOT_READ, NOTHING, STILL_THERE, UNREADABLE, tag_name, time},
};

type Scene<'a> = AnyScene<'a, Action>;

const COLUMN: i32 = 760;
const STRIP: i32 = 60;

impl Tasks {
    pub fn view(&mut self, fonts: &mut Fonts, (width, height): (i32, i32)) -> Vec<Item> {
        let whole = Rect::new(0, 0, width, height);
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        if self.is_empty() && self.keeping != TaskKeeping::Unreadable {
            self.draw_nothing(&mut scene, whole);
        } else {
            self.draw_list(&mut scene, whole);
        }
        draw_close(&mut scene, whole);
        let Drawn { items, hits, stops } = scene.finish();
        self.settle_focus(&stops);
        (self.hits, self.stops) = (hits, stops);
        items
    }

    fn draw_nothing(&self, scene: &mut Scene, whole: Rect) {
        let cells = Button::new(Some(Action::ShowCells), "Show the cells", Look::Outlined);
        let ((title, text), buttons) = match (self.is_there, self.keeping) {
            (false, _) => (NO_CELL, &[cells][..]),
            (true, TaskKeeping::Starting) => (NOT_READ, &[][..]),
            (true, _) => (NOTHING, &[][..]),
        };
        let width = 480.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, whole.height * 3 / 10, width);
        let mut flow = Flow::new(at);
        flow.add(|at| scene.empty(at, title, text, buttons));
        flow.add(|at| self.draw_keeping(scene, at));
    }

    /// Says it only if tasks do not stay.
    fn draw_keeping(&self, scene: &mut Scene, at: At) -> i32 {
        match self.keeping {
            TaskKeeping::NotKept => scene.alert(at, Tone::Warning, "", NOT_KEPT),
            TaskKeeping::Unreadable => scene.alert(at, Tone::Warning, "", UNREADABLE),
            TaskKeeping::Starting | TaskKeeping::Kept => 0,
        }
    }

    fn draw_list(&mut self, scene: &mut Scene, whole: Rect) {
        let width = COLUMN.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, MARGIN, width);
        let top = at.y + scene.heading(at, 1, "Tasks") + NEAR;
        // On a tiny screen, everything scrolls out of the way instead.
        let area = Rect::new(0, top, whole.width, (whole.height - top).max(ROW));
        let mut scroll = take(&mut self.list);
        let parts = [TaskState::Open, TaskState::NotNow, TaskState::Done];
        let parts = parts.map(|state| (state, self.with(state)));
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_keeping(scene, at));
            flow.add(|at| scene.note(at, INTRO));
            for (state, tasks) in &parts {
                flow.apart(|at| self.draw_part(scene, at, *state, tasks));
            }
            flow.height()
        });
        self.list = scroll;
    }

    fn draw_part(&self, scene: &mut Scene, at: At, state: TaskState, tasks: &[&Task]) -> i32 {
        let (title, nothing) = match state {
            TaskState::Open => ("Open", "Nothing is open."),
            TaskState::NotNow => ("Not now", ""),
            TaskState::Done => ("Finished", ""),
        };
        if tasks.is_empty() && nothing.is_empty() {
            return 0;
        }
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 2, title));
        if tasks.is_empty() {
            flow.near(|at| scene.note(at, nothing));
        }
        for (index, task) in tasks.iter().enumerate() {
            if index == 0 {
                flow.near(|at| scene.divider(at));
            } else {
                flow.add(|at| scene.divider(at));
            }
            flow.add(|at| self.draw_task(scene, at, task));
        }
        flow.height()
    }

    fn draw_task(&self, scene: &mut Scene, at: At, task: &Task) -> i32 {
        let is_done = task.state == TaskState::Done;
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, &task.title));
        if !is_done {
            flow.near(|at| scene.body(at, &task.text));
        }
        let since = time(task.since, self.zone);
        let until = task.until.map(|until| time(Some(until), self.zone));
        let finished = is_done.then(|| time(task.finished, self.zone));
        let ended = if task.by_person {
            "Done"
        } else {
            "Closed by itself"
        };
        let step = Some(task.step.as_str()).filter(|step| !is_done && !step.is_empty());
        let thing = Some(task.thing.as_str()).filter(|thing| !thing.is_empty());
        let facts = [
            ("Next step", step),
            ("About", thing),
            ("Since", Some(since.as_str())),
            ("Until", until.as_deref().filter(|_| !is_done)),
            (ended, finished.as_deref()),
        ];
        let facts = facts.into_iter();
        let facts: Vec<_> = facts
            .filter_map(|(name, value)| Some((name, value?)))
            .collect();
        flow.near(|at| scene.facts(at, &facts));
        let tags: Vec<_> = task.tags.iter().map(|&tag| tag_name(tag)).collect();
        flow.near(|at| scene.badges(at, Tone::Plain, &tags));
        if task.is_over {
            return flow.height();
        }
        if is_done {
            flow.near(|at| scene.note(at, STILL_THERE));
        }
        let button =
            |label, state, look| Button::new(Some(Action::Set(task.id, state)), label, look);
        let done = button("Done", TaskState::Done, Look::Filled);
        let not_now = button("Not now", TaskState::NotNow, Look::Quiet);
        let open = button("Open again", TaskState::Open, Look::Quiet);
        let buttons = match task.state {
            TaskState::Open => &[done, not_now][..],
            TaskState::NotNow => &[done, open][..],
            TaskState::Done => &[open][..],
        };
        flow.add(|at| scene.buttons(at, buttons));
        flow.height()
    }
}

fn draw_close(scene: &mut Scene, whole: Rect) {
    let place = (STRIP - BUTTON) / 2;
    let at = At::new(whole.width - place - BUTTON, place, BUTTON);
    let button = Button::new(Some(Action::Close), "", Look::Quiet).icon(Icon::Close);
    scene.buttons(at, &[button]);
}
