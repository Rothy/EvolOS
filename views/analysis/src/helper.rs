//! What the helper shows while a person holds a wire to a contact.

use alloc::{format, string::String, vec::Vec};
use evolos_device::Voltage;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    font::Face,
    paint::Rect,
    scene::{Button, Look},
    style::{BODY, GAP, INSET, RADIUS, RAISED, TEXT},
};
use evolos_protocol::{
    AnalysisRequest, AnalysisStep as Step, BoardProblem, BoardStep, MAX_HEARD, MAX_TEXT, Probe,
    ProbeProblem, Probed, parts,
};

use crate::{Action, Analysis, view::Scene};

/// Less than this is the ground or noise, in millivolts.
const NOTHING: u32 = 100;
/// The last lines are the ones that a person waits for.
const LINES: usize = 8;

#[derive(Default)]
pub(crate) struct Helper {
    /// What the device is called. `None` if there is none.
    pub name: Option<String>,
    has_others: bool,
    voltage: Option<Voltage>,
    speed: Option<u32>,
    heard: String,
    is_unclear: bool,
    problem: Option<ProbeProblem>,
    /// What is plugged in and no helper yet.
    spare: Option<Spare>,
    /// How far that is on its way to become one.
    step: Option<BoardStep>,
}

/// Something at USB without a use so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spare {
    /// EvolOS has not looked, because that can start it again.
    Unknown,
    Looking,
    /// It can become the helper. What is on it now, empty if nothing is.
    Fits(String),
    /// The name of its chip.
    Unfit(String),
}

impl Helper {
    /// Nobody can use anything until it is over.
    fn is_installing(&self) -> bool {
        let step = self.step.as_ref();
        step.is_some_and(|step| !matches!(step, BoardStep::Done | BoardStep::Failed(_)))
    }

    /// A new contact, or a new helper.
    pub fn forget(&mut self) {
        *self = Helper {
            name: self.name.take(),
            has_others: self.has_others,
            spare: self.spare.take(),
            step: self.step.take(),
            ..Helper::default()
        };
    }
}

impl Analysis {
    /// What the helper has to do now, while the person sees this view.
    pub fn wanted_probe(&self) -> Option<Probe> {
        match self.state.step {
            _ if self.has_two() || self.state.stays_closed => None,
            Step::Measure => Some(Probe::Voltage),
            Step::Listen => Some(Probe::Listen),
            _ => None,
        }
    }

    /// The device at USB that helps, and whether there are more of them.
    pub fn set_helper(&mut self, name: Option<String>, has_others: bool, is_new: bool) {
        self.helper.name = name;
        self.helper.has_others = has_others;
        if is_new {
            self.helper.forget();
        }
    }

    pub(crate) fn spare(&self) -> Option<&Spare> {
        self.helper.spare.as_ref()
    }

    /// What could become the helper.
    pub fn set_spare(&mut self, spare: Option<Spare>) {
        self.helper.spare = spare;
    }

    /// How far it is. `None` if that does not matter any more.
    pub fn set_step(&mut self, step: Option<BoardStep>) {
        self.helper.step = step;
    }

    pub fn probed(&mut self, probed: Probed) {
        let helper = &mut self.helper;
        match probed {
            Probed::Voltage(voltage) => helper.voltage = Some(voltage),
            Probed::Listening => helper.forget(),
            Probed::Heard {
                speed,
                text,
                is_unclear,
            } => {
                helper.speed = Some(speed);
                helper.is_unclear |= is_unclear;
                // The beginning says the most about a device.
                let room = MAX_HEARD.saturating_sub(helper.heard.len());
                helper.heard += &text[..text.floor_char_boundary(room)];
            }
            Probed::Failed(problem) => {
                helper.forget();
                helper.problem = Some(problem);
            }
        }
    }

    /// The person takes what is on the screen.
    pub(crate) fn take_probe(&mut self) {
        match self.state.step {
            Step::Measure => {
                if let Some(voltage) = self.helper.voltage {
                    self.tell(AnalysisRequest::Measured(voltage));
                }
            }
            Step::Listen => {
                let Some(speed) = self.helper.speed else {
                    return;
                };
                let text = self.helper.heard.clone();
                let mut rest = parts(&text).peekable();
                while let Some(part) = rest.next() {
                    debug_assert!(part.len() <= MAX_TEXT);
                    let (text, last) = (part.into(), rest.peek().is_none());
                    self.tell(AnalysisRequest::Heard { speed, text, last });
                }
            }
            _ => {}
        }
    }

    pub(crate) fn helper_buttons(&self) -> Vec<Button<'static, Action>> {
        let button = |action, label, look| Button::new(Some(action), label, look);
        let mut all = Vec::new();
        let helper = &self.helper;
        if helper.is_installing() {
            // Without the board, there is nothing to do but to wait.
            return all;
        }
        if helper.name.is_none() {
            match &helper.spare {
                Some(Spare::Fits(_)) => {
                    let label = "Make it my helper";
                    all.push(button(Action::MakeHelper, label, Look::Strong));
                }
                Some(Spare::Unknown) => {
                    all.push(button(Action::LookAtSpare, "Look at it", Look::Strong));
                }
                _ => {}
            }
        } else if helper.problem == Some(ProbeProblem::TooOld) {
            all.push(button(
                Action::MakeHelper,
                "Update the helper",
                Look::Strong,
            ));
        } else if helper.problem.is_some() {
            all.push(button(Action::ProbeAgain, "Try again", Look::Strong));
        } else if self.state.step == Step::Measure && helper.voltage.is_some() {
            all.push(button(Action::Take, "Take this value", Look::Strong));
        } else if self.state.step == Step::Listen && !helper.heard.trim().is_empty() {
            all.push(button(Action::Take, "Show it to the AI", Look::Strong));
        }
        if self.state.step == Step::Listen && helper.name.is_some() {
            all.push(button(
                Action::HeardNothing,
                "It says nothing",
                Look::Outlined,
            ));
        }
        let (cannot, label) = match helper.name {
            Some(_) => (Action::CannotReach, "I cannot reach it"),
            None => (Action::NoBoard, "I have no such board"),
        };
        all.push(button(cannot, label, Look::Outlined));
        if helper.has_others {
            all.push(button(
                Action::OtherHelper,
                "Use the other helper",
                Look::Quiet,
            ));
        }
        all
    }

    pub(crate) fn draw_helper(&self, scene: &mut Scene, flow: &mut Flow) {
        let title = match self.state.step {
            Step::Listen => "Listen to this contact",
            _ => "Measure this contact",
        };
        flow.add(|at| scene.heading(at, 2, title));
        flow.near(|at| scene.body(at, &self.task));
        // It does not matter any more as soon as a helper works.
        let is_missing = self.helper.name.is_none() || self.helper.problem.is_some();
        if let Some(BoardStep::Failed(problem)) = self.helper.step.filter(|_| is_missing) {
            flow.add(|at| scene.alert(at, Tone::Warning, "", explain_board(problem)));
        }
        if self.helper.is_installing() {
            flow.add(|at| self.draw_reading(scene, at));
            return;
        }
        let Some(name) = &self.helper.name else {
            let (title, text) = missing(self.helper.spare.as_ref());
            flow.add(|at| scene.alert(at, Tone::Info, title, &text));
            return;
        };
        if let Some(problem) = &self.helper.problem {
            flow.add(|at| scene.alert(at, Tone::Warning, "", explain(problem)));
            return;
        }
        flow.add(|at| self.draw_reading(scene, at));
        flow.add(|at| {
            let text = "The device has power now. Touch only this one contact, and never two at \
                        once. Never do this where mains voltage can be.";
            scene.alert(at, Tone::Warning, "", text)
        });
        if self.state.step == Step::Listen && !self.helper.heard.is_empty() {
            let text = format!(
                "It can contain passwords or the name of your Wi-Fi, so read it first. It goes to \
                 {} only if you select \"Show it to the AI\".",
                self.model
            );
            flow.near(|at| scene.note(at, &text));
        }
        flow.near(|at| scene.note(at, &format!("The helper is \"{name}\". It never sends.")));
    }

    /// Large, because the person looks at the board and not at the screen.
    fn draw_reading(&self, scene: &mut Scene, at: At) -> i32 {
        let inner = At::new(at.x + INSET, at.y + GAP, at.width - 2 * INSET);
        let draw = |scene: &mut Scene| {
            let mut flow = Flow::new(inner);
            match self.state.step {
                _ if self.helper.is_installing() => self.draw_installing(scene, &mut flow),
                Step::Listen => self.draw_heard(scene, &mut flow),
                _ => {
                    let (value, note) = match self.helper.voltage {
                        Some(voltage) => reading(voltage),
                        None => ("One moment".into(), "The helper gets ready."),
                    };
                    flow.add(|at| scene.heading(at, 1, &value));
                    flow.near(|at| scene.note(at, note));
                }
            }
            flow.height() + 2 * GAP
        };
        let height = scene.measure(draw);
        scene.fill(Rect::new(at.x, at.y, at.width, height), RADIUS, RAISED);
        draw(scene)
    }

    fn draw_installing(&self, scene: &mut Scene, flow: &mut Flow) {
        let percent = match self.helper.step {
            Some(BoardStep::Writing { percent }) => percent,
            Some(BoardStep::Starting) => 100,
            _ => 0,
        };
        flow.add(|at| scene.heading(at, 1, &format!("{percent} %")));
        let text = match self.helper.step {
            Some(BoardStep::Starting) => "Your helper starts.",
            _ => "EvolOS makes your helper. Leave the board connected.",
        };
        flow.near(|at| scene.note(at, text));
    }

    fn draw_heard(&self, scene: &mut Scene, flow: &mut Flow) {
        let helper = &self.helper;
        if helper.speed.is_none() {
            flow.add(|at| scene.heading(at, 2, "Listening"));
            let text = "Unplug the old device and plug it in again. It says the most while it \
                        starts.";
            flow.near(|at| scene.note(at, text));
            return;
        }
        if helper.heard.trim().is_empty() {
            flow.add(|at| scene.heading(at, 2, "It talks"));
            let text = "The helper knows its speed now. Unplug the old device and plug it in \
                        again, to hear it from the beginning.";
            flow.near(|at| scene.note(at, text));
            return;
        }
        let lines: Vec<&str> = helper.heard.trim_end().lines().collect();
        let last = &lines[lines.len().saturating_sub(LINES)..];
        flow.add(|at| {
            for (line, row) in last.iter().zip(0..) {
                let line = scene.shortened(BODY, Face::Mono, line, at.width);
                let place = (at.x, at.y + row * BODY.1);
                scene.text(place, BODY, Face::Mono, TEXT, &line);
            }
            last.len() as i32 * BODY.1
        });
        if helper.is_unclear {
            let text = "Some of it is not readable. Hold the wire still.";
            flow.near(|at| scene.note(at, text));
        }
    }
}

/// What a person can do to get a helper.
fn missing(spare: Option<&Spare>) -> (&'static str, String) {
    match spare {
        None => (
            "The helper is missing",
            "Connect a board with an ESP32-C3 to a USB port of this PC. EvolOS makes the helper \
             from it."
                .into(),
        ),
        Some(Spare::Unknown) => (
            "Is this the board for the helper?",
            "Something is connected to USB. EvolOS can look at it. It may start again by that."
                .into(),
        ),
        Some(Spare::Looking) => (
            "One moment",
            "EvolOS looks at what you have connected.".into(),
        ),
        Some(Spare::Fits(has)) if has.is_empty() => (
            "This board can be your helper",
            "It is empty. EvolOS puts EvolOS Embedded on it.".into(),
        ),
        Some(Spare::Fits(has)) => (
            "This board can be your helper",
            format!(
                "On it is now: {has}. EvolOS replaces this with EvolOS Embedded, and it cannot be \
                 brought back."
            ),
        ),
        Some(Spare::Unfit(chip)) if chip == "ESP32-C3" => (
            "This board cannot be the helper",
            "Its chip is locked or has too little memory. Use another board with an ESP32-C3."
                .into(),
        ),
        Some(Spare::Unfit(chip)) if chip.is_empty() => (
            "This board cannot be the helper",
            "EvolOS does not know its chip. Use a board with an ESP32-C3.".into(),
        ),
        Some(Spare::Unfit(chip)) => (
            "This board cannot be the helper",
            format!("Its chip is the {chip}. Use a board with an ESP32-C3."),
        ),
    }
}

fn explain_board(problem: BoardProblem) -> &'static str {
    match problem {
        BoardProblem::NoFile => "This EvolOS has no firmware for the helper.",
        BoardProblem::NotNewer => "The board already has the firmware that this EvolOS has.",
        BoardProblem::Unfit => {
            "The chip of this board is another one, is locked or has too little memory. Nothing \
             was changed on it."
        }
        BoardProblem::Busy => "Something else uses the board. Try it again in a moment.",
        BoardProblem::Silent => "The board does not answer. Unplug it and plug it in again.",
        BoardProblem::Unplugged => {
            "The board was unplugged before the helper was ready. Plug it in and begin again."
        }
        BoardProblem::Stopped => {
            "The board did not take all of it, so it does not work now. Unplug it, plug it in \
             and begin again."
        }
    }
}

/// The value as a person reads it, and what it can mean.
fn reading(voltage: Voltage) -> (String, &'static str) {
    let there = voltage.at_contact();
    let volts = |millivolts: u32| {
        let tenths = (millivolts + 50) / 100;
        format!("{}.{} V", tenths / 10, tenths % 10)
    };
    if there.is_more {
        let note = "This is more than the helper can measure. Take the wire off.";
        return (volts(there.high), note);
    }
    if there.high < NOTHING {
        let note = "This is the ground, or a contact without a voltage.";
        return (volts(0), note);
    }
    if there.high - there.low > NOTHING.max(there.high / 10) {
        let note = "The voltage changes all the time. Something may be talking here.";
        return (volts(there.mean), note);
    }
    (
        volts(there.mean),
        "Hold the wire still until the value stays.",
    )
}

fn explain(problem: &ProbeProblem) -> &'static str {
    match problem {
        ProbeProblem::Unplugged => "The helper is not connected any more. Plug it in again.",
        ProbeProblem::Silent => "The helper does not answer. Unplug it and plug it in again.",
        ProbeProblem::TooOld => {
            "This helper cannot measure yet, because its EvolOS Embedded is too old."
        }
        ProbeProblem::Refused(_) => {
            "This device uses the pins 3 or 4 for something else, or its chip cannot measure. Use \
             a board with an ESP32-C3 whose pins are free."
        }
        ProbeProblem::Busy => "The helper is busy. Try it again in a moment.",
    }
}
