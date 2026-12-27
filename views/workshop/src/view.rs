//! Arranges the view: where the work stands, what there is to read, and below it
//! what the person can decide, which stays while the rest scrolls.

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    font::{Face, Fonts},
    icon::Icon,
    layout::{plain, rich},
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    select::Choice,
    style::{BUTTON, GAP, GROUND, ICON, LINE, LIVING, MARGIN, MUTED, NEAR, SMALL, TEXT},
};
use evolos_protocol::{Paper, SOURCE_FILE, Step, UsbDevice, UsbKind};

use crate::{Action, Workshop};

type Scene<'a> = AnyScene<'a, Action>;

const COLUMN: i32 = 760;
const STRIP: i32 = 60;
const STAGES: [&str; 4] = ["Document", "Description", "Program", "Try"];
const CORRECTIONS: [(u8, &str); 3] = [(1, "1"), (3, "3"), (5, "5")];
/// What the workshop adds to every question.
const RULES: usize = 4 << 10;
/// The workshop sends no longer question.
const LONGEST_QUESTION: usize = 88 << 10;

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
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_page(scene, at));
            if !has_foot {
                flow.add(|at| scene.buttons(at, &buttons));
            }
            flow.height()
        });
        self.scroll = scroll;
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
        if self.program.as_ref().is_none_or(|(old, _)| *old != width) {
            let program = self.paper(Paper::Program);
            let page = plain(fonts, program, SMALL, Face::Mono, width);
            self.program = Some((width, page));
        }
    }

    fn buttons(&self) -> Vec<Button<'static, Action>> {
        let strong = |action, label| Button::new(Some(action), label, Look::Strong);
        let other = |action, label| Button::new(Some(action), label, Look::Outlined);
        let quiet = |action, label| Button::new(Some(action), label, Look::Quiet);
        // Without a model, the way to one is what helps.
        let asks = |action, label| match self.model.is_empty() {
            true => strong(Action::ChooseModel, "Choose a model"),
            false => strong(action, label),
        };
        if self.waiting.is_some() {
            let keep = strong(Action::Keep, "Go on with the old one");
            let replace = other(Action::Replace, "Begin the new one");
            return match self.is_busy() {
                true => Vec::from([keep]),
                false => Vec::from([keep, replace]),
            };
        }
        let stop = || Vec::from([other(Action::Stop, "Stop")]);
        let use_file = other(Action::UseFile, "Use my document");
        match self.state.step {
            Step::Empty => Vec::from([other(Action::Close, "Close")]),
            Step::Source => Vec::from([asks(Action::Find, "Look in FreeBSD"), use_file]),
            Step::Found => Vec::from([
                strong(Action::Load, "Load from GitHub"),
                other(Action::Find, "Ask again"),
                use_file,
            ]),
            Step::Ready => Vec::from([
                asks(Action::Describe, "Describe the device"),
                other(Action::Find, "Look for others"),
                use_file,
            ]),
            Step::Description => Vec::from([
                asks(Action::Write, "Write the program"),
                other(Action::Describe, "Describe it again"),
                quiet(Action::Find, "Look for other files"),
                quiet(Action::UseFile, "Use my document"),
            ]),
            Step::Finding | Step::Loading | Step::Describing | Step::Writing => stop(),
            Step::Program => Vec::from([
                strong(Action::Try, "Try it"),
                other(Action::DoesNotWork, "Let the model check it"),
            ]),
            Step::Trying => Vec::from([
                strong(Action::Works, "It works"),
                other(Action::DoesNotWork, "It does not work"),
                quiet(Action::Stop, "Stop"),
            ]),
            Step::Stuck => Vec::from([
                asks(Action::More, "Correct it"),
                other(Action::StartOver, "Begin again"),
            ]),
            Step::Works => Vec::from([
                strong(Action::Done, "Done"),
                other(Action::DoesNotWork, "It stopped working"),
                quiet(Action::StartOver, "Begin again"),
            ]),
        }
    }

    fn is_busy(&self) -> bool {
        self.state.step.is_asking() || self.state.step == Step::Loading
    }

    fn draw_page(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        let name = title(&self.state.device);
        if let Some(waiting) = &self.waiting {
            let new = title(waiting);
            flow.add(|at| scene.heading(at, 1, "One driver at a time"));
            let text = format!(
                "The workshop still holds the driver for {name}. If you begin one for {new}, its \
                 documents and its program are gone."
            );
            flow.add(|at| scene.body(at, &text));
            if self.is_busy() {
                let text = "The old one is being worked on. Go there and stop it first.";
                flow.add(|at| scene.note(at, text));
            }
            return flow.height();
        }
        let step = self.state.step;
        if step == Step::Empty {
            flow.add(|at| scene.heading(at, 1, "The workshop is empty"));
            let text = "Choose a device under Devices to build a driver for it. A driver that is \
                        not finished is gone when the workshop or the PC starts again.";
            flow.add(|at| scene.body(at, text));
            return flow.height();
        }
        flow.add(|at| scene.heading(at, 1, &format!("Driver for {name}")));
        flow.near(|at| draw_stages(scene, at, step));
        flow.apart(|at| scene.heading(at, 2, self.headline()));
        let problem = self.paper(Paper::Problem);
        flow.add(|at| scene.alert(at, Tone::Warning, "", problem));
        match step {
            Step::Empty => {}
            Step::Source => self.draw_source(scene, &mut flow),
            Step::Found => self.draw_found(scene, &mut flow),
            Step::Loading => {
                flow.add(|at| scene.body(at, self.paper(Paper::Files)));
                flow.near(|at| scene.note(at, &so_far(self.state.source as usize)));
            }
            Step::Ready => {
                let size = kilobytes(self.state.source as usize);
                let files = self.paper(Paper::Files).replace('\n', ", ");
                flow.add(|at| scene.body(at, &format!("{files}, {size}")));
                let text = "Next, a model writes down how the device works, and where each number \
                            comes from.";
                flow.add(|at| scene.body(at, text));
                self.draw_cost(scene, &mut flow, 1, self.question());
            }
            Step::Finding | Step::Describing | Step::Writing => {
                let text = match self.model.as_str() {
                    "" => "The model is writing.".into(),
                    model => format!("{model} is writing."),
                };
                flow.add(|at| scene.body(at, &text));
                flow.near(|at| scene.note(at, &so_far(self.written)));
                if step == Step::Writing {
                    let left = corrections_left(self.state.corrections);
                    flow.near(|at| scene.note(at, &left));
                }
            }
            Step::Description => {
                let text = "The program is written from this. Compare the numbers with a second \
                            source if you have one.";
                flow.add(|at| scene.body(at, text));
                self.draw_description(scene, &mut flow);
                self.draw_corrections(scene, &mut flow, 1);
            }
            Step::Program => self.draw_approval(scene, &mut flow),
            Step::Trying => {
                let text = "Does the device do what it should? Only you can say that.";
                flow.add(|at| scene.body(at, text));
                let left = corrections_left(self.state.corrections);
                let text = format!(
                    "If it works, EvolOS keeps the driver. If not, a model corrects the program. \
                     {left}"
                );
                flow.near(|at| scene.note(at, &text));
                self.draw_log(scene, &mut flow, "What it reports");
            }
            Step::Stuck => {
                self.draw_corrections(scene, &mut flow, 0);
                self.draw_log(scene, &mut flow, "What it reported");
                self.draw_program(scene, &mut flow);
            }
            Step::Works => {
                let text = "EvolOS keeps it on the stick and starts it with the device. Under \
                            Devices you can build it again or remove it.";
                flow.add(|at| scene.body(at, text));
                self.draw_log(scene, &mut flow, "What it reports");
                self.draw_program(scene, &mut flow);
            }
        }
        flow.height()
    }

    fn headline(&self) -> &'static str {
        match self.state.step {
            Step::Empty => "",
            Step::Source => "It needs a document first",
            Step::Finding => "Looking for files",
            Step::Found => "These files could fit",
            Step::Loading => "Loading the document",
            Step::Ready => "The document is here",
            Step::Describing => "Describing the device",
            Step::Description => "How the device works",
            Step::Writing if self.paper(Paper::Program).is_empty() => "Writing the program",
            Step::Writing => "Correcting the program",
            Step::Program => "Try this program?",
            Step::Trying => "The driver has the device",
            Step::Stuck if self.state.corrections > 0 => "The correction is not finished",
            Step::Stuck => "It does not work yet",
            Step::Works => "The driver works",
        }
    }

    fn draw_source(&self, scene: &mut Scene, flow: &mut Flow) {
        let text = "EvolOS has no driver for this device. A strong model can write one here, and \
                    you approve every step. It works from a document about the device, because \
                    without one it would guess.";
        flow.add(|at| scene.body(at, text));
        let facts = facts(&self.state.device);
        let facts: Vec<(&str, &str)> = facts.iter().map(|(name, it)| (*name, &**it)).collect();
        flow.add(|at| scene.facts(at, &facts));
        self.draw_cost(scene, flow, 1, 0);
        let text = format!(
            "Your own document has to be plain text of 64 KiB at most. Save it as {SOURCE_FILE} \
             in the folder EVOLOS on the stick."
        );
        flow.add(|at| scene.note(at, &text));
    }

    fn draw_found(&self, scene: &mut Scene, flow: &mut Flow) {
        let files = plain(
            scene.fonts,
            self.paper(Paper::Files),
            SMALL,
            Face::Mono,
            COLUMN,
        );
        flow.add(|at| {
            scene.page(&files, (at.x, at.y), TEXT);
            files.height
        });
        let text = "They are source code of FreeBSD, whose license allows a new driver. GitHub \
                    only learns which files EvolOS loads.";
        flow.add(|at| scene.body(at, text));
    }

    /// What the person agrees to.
    fn draw_approval(&self, scene: &mut Scene, flow: &mut Flow) {
        let text = "It gets this device and nothing else: no files, no network, no other device.";
        flow.add(|at| scene.body(at, text));
        let text = "EvolOS blocks the known orders that would change its firmware. It cannot \
                    judge orders that the manufacturer made up, and a wrong one can damage the \
                    device.";
        flow.near(|at| scene.body(at, text));
        let guesses = self.paper(Paper::Guesses);
        if !guesses.is_empty() {
            let text = format!("The document does not contain them: {guesses}");
            flow.add(|at| scene.alert(at, Tone::Warning, "Numbers without a source", &text));
        }
        let left = corrections_left(self.state.corrections);
        flow.add(|at| scene.note(at, &left));
        self.draw_log(scene, flow, "What the last try reported");
        self.draw_program(scene, flow);
        flow.apart(|at| scene.heading(at, 3, "The description"));
        self.draw_description(scene, flow);
    }

    fn draw_description(&self, scene: &mut Scene, flow: &mut Flow) {
        flow.add(|at| {
            let page = rich(scene.fonts, self.paper(Paper::Description), at.width);
            scene.page(&page, (at.x, at.y), TEXT);
            page.height
        });
    }

    fn draw_program(&self, scene: &mut Scene, flow: &mut Flow) {
        let Some((_, page)) = &self.program else {
            return;
        };
        flow.apart(|at| scene.heading(at, 3, "The program"));
        flow.near(|at| {
            scene.page(page, (at.x, at.y), TEXT);
            page.height
        });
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

    /// The person sets how often a model may be asked again.
    fn draw_corrections(&self, scene: &mut Scene, flow: &mut Flow, before: usize) {
        let action = |count| Some(Action::Corrections(count));
        let choices = CORRECTIONS.map(|(count, label)| Choice::new(label, action(count)));
        let mut all = CORRECTIONS.iter();
        let chosen = all.position(|(count, _)| *count == self.corrections);
        let label = "Corrections if something is wrong";
        flow.apart(|at| scene.segments(at, label, &choices, chosen));
        let most = before + usize::from(self.corrections);
        self.draw_cost(scene, flow, most, self.question());
    }

    /// Size of a question with the document.
    fn question(&self) -> usize {
        let papers = [Paper::Description, Paper::Program, Paper::Log];
        let papers = papers.iter().map(|&paper| self.paper(paper).len());
        (self.state.source as usize + papers.sum::<usize>() + RULES).min(LONGEST_QUESTION)
    }

    /// Each question can cost money.
    fn draw_cost(&self, scene: &mut Scene, flow: &mut Flow, most: usize, bytes: usize) {
        if self.model.is_empty() {
            let text = "Choose one in the setup, on another computer or in the cloud. A small \
                        one would only guess.";
            flow.add(|at| scene.alert(at, Tone::Info, "No strong model is chosen", text));
            return;
        }
        // Source code has about three letters in each token.
        let thousands = bytes.div_ceil(3000).max(1);
        let model = &self.model;
        let text = match most {
            1 => format!("{model} gets one question of about {thousands},000 tokens."),
            _ => format!(
                "{model} gets up to {most} questions, each of about {thousands},000 tokens."
            ),
        };
        flow.near(|at| scene.note(at, &text));
    }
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
        Step::Empty | Step::Source | Step::Finding | Step::Found | Step::Loading => 0,
        Step::Ready | Step::Describing | Step::Description => 1,
        Step::Writing | Step::Program | Step::Stuck => 2,
        Step::Trying => 3,
        Step::Works => 4,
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
        "" => format!("USB device {:04x}:{:04x}", device.vendor, device.product),
        name => name.into(),
    }
}

fn facts(device: &UsbDevice) -> Vec<(&'static str, String)> {
    let mut facts = Vec::from([(
        "Number",
        format!("{:04x}:{:04x}", device.vendor, device.product),
    )]);
    let classes = device.classes.iter().map(|it| format!("{it:06x}"));
    let classes: Vec<String> = classes.collect();
    if !classes.is_empty() {
        facts.push(("Class", classes.join(", ")));
    }
    let endpoints = device.endpoints.iter().map(|it| {
        let kind = match it.kind {
            UsbKind::Bulk => "bulk",
            UsbKind::Interrupt => "interrupt",
        };
        let way = if it.address & 0x80 == 0 { "out" } else { "in" };
        format!("{kind} {way}")
    });
    let endpoints: Vec<String> = endpoints.collect();
    if !endpoints.is_empty() {
        facts.push(("Endpoints", endpoints.join(", ")));
    }
    facts
}

fn corrections_left(count: u8) -> String {
    match count {
        0 => "No correction is left, but you can allow more.".into(),
        1 => "1 correction is left.".into(),
        _ => format!("{count} corrections are left."),
    }
}

fn so_far(bytes: usize) -> String {
    match bytes {
        0 => "Nothing has come yet.".into(),
        _ => format!("{} so far", kilobytes(bytes)),
    }
}

fn kilobytes(bytes: usize) -> String {
    format!("{} KiB", bytes.div_ceil(1024))
}
