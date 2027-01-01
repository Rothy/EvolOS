//! Arranges the view: what happens now or what the person is asked, and below it
//! what they can do, which stays while the rest scrolls.

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    editor::Editor,
    field::Field,
    flow::{At, Flow},
    font::{Face, Fonts},
    icon::Icon,
    layout::{plain, rich},
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    style::{BUTTON, GAP, GROUND, ICON, LINE, LIVING, MARGIN, MUTED, NEAR, SMALL, TEXT},
};
use evolos_protocol::{Paper, Step, UsbDevice};

use crate::{Action, Workshop};
use evolos_driver_files::is_camera;

type Scene<'a> = AnyScene<'a, Action>;

const COLUMN: i32 = 760;
const STRIP: i32 = 60;
const LINES: u16 = 2;
const STAGES: [&str; 4] = ["Description", "Program", "Review", "Try"];
/// Questions to the model after a yes, if nothing has to be corrected.
const QUESTIONS: usize = 5;
/// The most with a second description and three corrections, each with a review.
const MOST_QUESTIONS: usize = 13;
/// The most for a program that is there already.
const MOST_CORRECTIONS: usize = 7;
/// The workshop sends no longer question than 88 KiB, and source code has about
/// three letters in each token.
const TOKENS: &str = "30,000";

impl Workshop {
    pub fn view(&mut self, fonts: &mut Fonts, (width, height): (i32, i32)) -> Vec<Item> {
        let whole = Rect::new(0, 0, width, height);
        let items = self.draw(fonts, whole);
        let is_there = |focus| self.stops.iter().any(|stop| stop.action == focus);
        if self.focus.is_some_and(|focus| !is_there(focus)) {
            self.focus = None;
            return self.draw(fonts, whole);
        }
        items
    }

    fn draw(&mut self, fonts: &mut Fonts, whole: Rect) -> Vec<Item> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        let buttons = self.buttons();
        let width = COLUMN.min(whole.width - 2 * MARGIN).max(1);
        let left = (whole.width - width) / 2;
        let foot = scene.measure(|scene| scene.buttons(At::new(left, 0, width), &buttons));
        let foot = foot + 2 * GAP;
        // On a tiny screen, the buttons scroll with the rest.
        let has_foot = foot <= whole.height / 3;
        let bottom = whole.height - if has_foot { foot } else { 0 };
        let area = Rect::new(0, STRIP, whole.width, (bottom - STRIP).max(1));
        self.lay_out_program(scene.fonts, width);
        let mut scroll = take(&mut self.scroll);
        let mut words = take(&mut self.words);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_page(scene, at, &mut words));
            if !has_foot {
                flow.add(|at| scene.buttons(at, &buttons));
            }
            flow.height()
        });
        self.scroll = scroll;
        self.words = words;
        if has_foot {
            scene.fill(Rect::new(0, bottom, whole.width, 1), 0, LINE);
            scene.buttons(At::new(left, bottom + GAP, width), &buttons);
        }
        draw_close(&mut scene, whole);
        let Drawn { items, hits, stops } = scene.finish();
        self.hits = hits;
        self.stops = stops;
        items
    }

    /// A long program takes a while, and it does not change while it is read.
    fn lay_out_program(&mut self, fonts: &mut Fonts, width: i32) {
        if self.shows_work && self.program.as_ref().is_none_or(|(old, _)| *old != width) {
            let program = self.paper(Paper::Program);
            let page = plain(fonts, program, SMALL, Face::Mono, width);
            self.program = Some((width, page));
        }
    }

    /// Whether the page has this button now.
    pub(crate) fn offers(&self, action: Action) -> bool {
        self.buttons().iter().any(|one| one.action == Some(action))
    }

    fn buttons(&self) -> Vec<Button<'static, Action>> {
        let strong = |action, label| Button::new(Some(action), label, Look::Strong);
        let other = |action, label| Button::new(Some(action), label, Look::Outlined);
        let quiet = |action, label| Button::new(Some(action), label, Look::Quiet);
        if self.waiting.is_some() {
            let keep = strong(Action::Keep, "Go on with the old one");
            let replace = other(Action::Replace, "Begin the new one");
            return match self.state.step.is_working() {
                true => Vec::from([keep]),
                false => Vec::from([keep, replace]),
            };
        }
        // Whoever wrote something wants to send it.
        let writes = !self.words.is_blank();
        let first = |action, label| match writes {
            true => other(action, label),
            false => strong(action, label),
        };
        let send = match writes {
            true => strong(Action::Send, "Send"),
            false => Button::new(None, "Send", Look::Outlined),
        };
        // Without its picture, nobody can say whether it works.
        let is_camera = is_camera(self.paper(Paper::Program));
        let mut buttons = match self.state.step {
            Step::Empty => Vec::from([other(Action::Close, "Close")]),
            Step::Question => Vec::from([first(Action::Yes, "Yes, build the driver"), send]),
            Step::Impossible => Vec::from([first(Action::Close, "Close"), send]),
            Step::Runs => Vec::from([
                match is_camera {
                    true => other(Action::Works, "Yes, it works"),
                    false => first(Action::Works, "Yes, it works"),
                },
                match writes {
                    true => send,
                    false => other(Action::DoesNotWork, "No, correct it"),
                },
                quiet(Action::Stop, "Stop"),
            ]),
            Step::Works => Vec::from([
                first(Action::Done, "Done"),
                match writes {
                    true => send,
                    false => other(Action::DoesNotWork, "It stopped working"),
                },
            ]),
            Step::Stuck => Vec::from([
                match self.model.is_empty() {
                    true => strong(Action::ChooseModel, "Choose a model"),
                    false => strong(Action::GoOn, "Go on"),
                },
                other(Action::StartOver, "Start over"),
            ]),
            _ => Vec::from([other(Action::Stop, "Stop")]),
        };
        if self.state.step == Step::Runs && is_camera {
            buttons.insert(0, first(Action::OpenCamera, "Open camera"));
        }
        if self.has_work() {
            buttons.push(match self.shows_work {
                true => quiet(Action::ShowWork, "Hide the work"),
                false => quiet(Action::ShowWork, "Show the work"),
            });
        }
        buttons
    }

    /// Whether the models wrote something that a person may want to read.
    fn has_work(&self) -> bool {
        let papers = [Paper::Files, Paper::Description, Paper::Program];
        self.state.step != Step::Empty && papers.iter().any(|&it| !self.paper(it).is_empty())
    }

    fn draw_page(&self, scene: &mut Scene, at: At, words: &mut Editor) -> i32 {
        let mut flow = Flow::new(at);
        let name = title(&self.state.device);
        let step = self.state.step;
        if let Some(waiting) = &self.waiting {
            let new = title(waiting);
            flow.add(|at| scene.heading(at, 1, "One driver at a time"));
            let text = format!(
                "The workshop still holds the driver for {name}. If you begin one for {new}, the \
                 old one is gone."
            );
            flow.add(|at| scene.body(at, &text));
            if step.is_working() {
                let text = "The old one is being worked on. Go there and stop it first.";
                flow.add(|at| scene.note(at, text));
            }
            return flow.height();
        }
        if step == Step::Empty {
            flow.add(|at| scene.heading(at, 1, "The workshop is empty"));
            let text = "Choose a device under Hardware in Setup to build a driver for it.";
            flow.add(|at| scene.body(at, text));
            return flow.height();
        }
        flow.add(|at| scene.heading(at, 1, &name));
        let question = self.paper(Paper::Question);
        let problem = self.paper(Paper::Problem);
        match step {
            Step::Question => {
                flow.add(|at| scene.body(at, question));
                let label = "Not quite? Write what it is or what it should do.";
                flow.add(|at| draw_field(scene, at, label, words));
                self.draw_agreement(scene, &mut flow);
            }
            Step::Impossible => {
                flow.add(|at| scene.body(at, question));
                let title = "EvolOS cannot do this yet";
                flow.add(|at| scene.alert(at, Tone::Info, title, problem));
                let label = "Should it do something else? Write it here.";
                flow.add(|at| draw_field(scene, at, label, words));
            }
            Step::Runs => {
                flow.near(|at| draw_stages(scene, at, step));
                flow.apart(|at| scene.heading(at, 2, "The driver runs. Does it work?"));
                flow.add(|at| scene.body(at, question));
                self.draw_log(scene, &mut flow, "What it reports");
                let label = "What is wrong?";
                flow.add(|at| draw_field(scene, at, label, words));
                let (model, questions) = (self.model(), MOST_CORRECTIONS - 1);
                let text = match self.state.device.is_network_card() {
                    true => format!(
                        "If it works, EvolOS keeps the driver. After a restart, it uses the card \
                         for your network. If something is wrong, \
                         {model} corrects it with up to {questions} questions."
                    ),
                    false => format!(
                        "If it works, EvolOS keeps the driver. If not, {model} corrects it with \
                         up to {questions} questions."
                    ),
                };
                flow.near(|at| scene.note(at, &text));
            }
            Step::Works => {
                flow.near(|at| draw_stages(scene, at, step));
                flow.apart(|at| scene.heading(at, 2, "The driver works"));
                let text = "EvolOS keeps it and starts it with the device. Under Hardware in Setup you can \
                            build it again or remove it.";
                flow.add(|at| scene.body(at, text));
                self.draw_log(scene, &mut flow, "What it reports");
                flow.add(|at| draw_field(scene, at, "Is something wrong later?", words));
            }
            Step::Stuck => {
                let title = match problem {
                    "" => "Stopped",
                    _ => "The work stopped",
                };
                flow.near(|at| scene.heading(at, 2, title));
                flow.add(|at| scene.body(at, problem));
                if !self.model.is_empty() {
                    let text = self.price();
                    flow.near(|at| scene.note(at, &text));
                }
                if !self.shows_work {
                    self.draw_log(scene, &mut flow, "What it reported");
                }
            }
            _ => {
                if step != Step::Guessing {
                    flow.near(|at| draw_stages(scene, at, step));
                }
                flow.apart(|at| scene.heading(at, 2, self.headline()));
                let text = self.activity();
                flow.add(|at| scene.body(at, &text));
                if step.is_asking() && self.written > 0 {
                    let text = format!("{} KiB so far", self.written.div_ceil(1024));
                    flow.near(|at| scene.note(at, &text));
                }
                flow.add(|at| scene.alert(at, Tone::Info, "", problem));
            }
        }
        if self.shows_work {
            self.draw_work(scene, &mut flow);
        }
        flow.height()
    }

    fn model(&self) -> &str {
        match self.model.as_str() {
            "" => "the model",
            model => model,
        }
    }

    fn headline(&self) -> &'static str {
        match self.state.step {
            Step::Guessing => "Finding out what this is",
            Step::Finding | Step::Loading => "Reading about the device",
            Step::Describing => "Describing how it works",
            Step::Checking => "Checking the description",
            Step::Writing if self.paper(Paper::Program).is_empty() => "Writing the driver",
            Step::Writing => "Correcting the driver",
            Step::Reviewing => "Reviewing the driver",
            _ => "Starting the driver",
        }
    }

    fn activity(&self) -> String {
        let model = self.model();
        match self.state.step {
            Step::Guessing => format!("{model} looks at what the device says about itself."),
            Step::Checking | Step::Reviewing => format!(
                "A reviewer that did not write it looks for mistakes and for anything that could \
                 harm the device. It is {model} with a new task."
            ),
            Step::Finding | Step::Describing | Step::Writing => format!(
                "{model} works on it. You can leave this page. EvolOS tells you when it needs you."
            ),
            _ => "This takes a moment.".into(),
        }
    }

    /// What the person agrees to with a yes.
    fn draw_agreement(&self, scene: &mut Scene, flow: &mut Flow) {
        let model = self.model();
        let text = format!(
            "After your yes, {model} works alone and asks you again when the driver runs. A \
             reviewer checks the driver before that. All of it usually takes {QUESTIONS} questions \
             and {MOST_QUESTIONS} at most, each of up to {TOKENS} tokens."
        );
        flow.add(|at| scene.note(at, &text));
        let range = self.state.device.pci;
        let text = if range.is_some_and(|range| range.reaches_all_memory) {
            "A wrong order could damage the device, and on this PC, a mistake in the driver can \
             reach all memory. If the settings of the firmware offer Intel VT-d, it is safer to \
             turn it on first."
        } else {
            "The driver gets this device and nothing else. A wrong order could still damage the \
             device."
        };
        flow.near(|at| scene.note(at, text));
    }

    fn price(&self) -> String {
        let model = self.model();
        let has = |paper| !self.paper(paper).is_empty();
        let most = match () {
            () if has(Paper::Program) => MOST_CORRECTIONS,
            () if has(Paper::Question) => MOST_QUESTIONS,
            () => return format!("{model} gets one short question."),
        };
        format!("{model} gets up to {most} more questions, each of up to {TOKENS} tokens.")
    }

    /// Everything the models wrote, for whoever wants to know.
    fn draw_work(&self, scene: &mut Scene, flow: &mut Flow) {
        let files = self.paper(Paper::Files).replace('\n', ", ");
        let texts = [
            ("What the model read", &*files),
            ("The description", self.paper(Paper::Description)),
            ("What the reviewer says about it", self.paper(Paper::Check)),
            (
                "What the reviewer says about the driver",
                self.paper(Paper::Review),
            ),
            ("Numbers without a source", self.paper(Paper::Guesses)),
        ];
        for (title, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
            flow.apart(|at| scene.heading(at, 3, title));
            flow.near(|at| {
                let page = rich(scene.fonts, text, at.width);
                scene.page(&page, (at.x, at.y), TEXT);
                page.height
            });
        }
        if !matches!(self.state.step, Step::Runs | Step::Works) {
            self.draw_log(scene, flow, "What the last try reported");
        }
        let program = self.program.as_ref();
        if let Some((_, page)) = program.filter(|_| !self.paper(Paper::Program).is_empty()) {
            flow.apart(|at| scene.heading(at, 3, "The program"));
            flow.near(|at| {
                scene.page(page, (at.x, at.y), TEXT);
                page.height
            });
        }
    }

    fn draw_log(&self, scene: &mut Scene, flow: &mut Flow, title: &str) {
        let log = self.paper(Paper::Log).trim_end();
        if log.is_empty() {
            return;
        }
        flow.apart(|at| scene.heading(at, 3, title));
        flow.near(|at| {
            let page = plain(scene.fonts, log, SMALL, Face::Mono, at.width);
            scene.page(&page, (at.x, at.y), TEXT);
            page.height
        });
    }
}

fn draw_field(scene: &mut Scene, at: At, label: &str, words: &mut Editor) -> i32 {
    let field = Field {
        label,
        placeholder: "",
        error: "",
    };
    scene.long_field(at, &field, LINES, words, Some(Action::Write))
}

fn draw_close(scene: &mut Scene, whole: Rect) {
    let place = (STRIP - BUTTON) / 2;
    let at = At::new(whole.width - place - BUTTON, place, BUTTON);
    let button = Button::new(Some(Action::Close), "", Look::Quiet).icon(Icon::Close);
    scene.buttons(at, &[button]);
}

/// How far it is, in one line.
fn draw_stages(scene: &mut Scene, at: At, step: Step) -> i32 {
    let now = match step {
        Step::Writing => 1,
        Step::Reviewing => 2,
        Step::Trying | Step::Runs => 3,
        Step::Works => 4,
        _ => 0,
    };
    let (mut x, mut y) = (at.x, at.y);
    for (index, stage) in STAGES.iter().enumerate() {
        let (face, color) = match index {
            _ if index < now => (Face::Regular, LIVING),
            _ if index == now => (Face::Bold, TEXT),
            _ => (Face::Regular, MUTED),
        };
        let icon = if index < now { ICON + NEAR } else { 0 };
        let width = icon + scene.fonts.width(SMALL.style(face), stage) as i32 + 1;
        if x > at.x && x + width > at.x + at.width {
            (x, y) = (at.x, y + SMALL.1 + NEAR);
        }
        if index < now {
            scene.icon((x, y), Icon::Check, color);
        }
        scene.text((x + icon, y), SMALL, face, color, stage);
        x += width + GAP;
    }
    y + SMALL.1 - at.y
}

/// The name is from the device, so it can be anything.
fn title(device: &UsbDevice) -> String {
    let name = device.name.replace(char::is_control, " ");
    match name.trim() {
        "" => {
            let bus = device.ids().bus.name().to_uppercase();
            format!("{bus} device {:04x}:{:04x}", device.vendor, device.product)
        }
        name => name.into(),
    }
}
