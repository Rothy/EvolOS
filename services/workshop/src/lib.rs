//! Leads from a USB device without a driver to one that a person tried. It
//! reaches no device, starts nothing and asks no model itself: others do that
//! after the person agreed.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod answers;
mod loading;
mod questions;
#[cfg(test)]
mod tests;

use alloc::{format, string::String, vec::Vec};
use core::{mem, time::Duration};
use evolos_protocol::{
    End, FetchEvent, FetchRequest, MAX_CORRECTIONS, MAX_ENDPOINTS, MAX_SOURCE, Paper, SOURCE_FILE,
    SourceEvent, SourceRequest, Step, TrialEvent, UsbDevice, WorkshopEvent, WorkshopRequest,
    WorkshopState, parts,
};

use loading::{Loading, Progress};
use questions::{Known, end_of, start_of};

/// The longest answer of a model.
const LONGEST_ANSWER: usize = 72 << 10;
const LONGEST_DESCRIPTION: usize = 16 << 10;
const LONGEST_LOG: usize = 8 << 10;
/// How long the manager may take to start a driver.
const START: Duration = Duration::from_secs(10);
/// A driver can write faster than anybody reads.
const LOG_PAUSE: Duration = Duration::from_millis(250);

const PAPERS: [Paper; 6] = [
    Paper::Files,
    Paper::Description,
    Paper::Program,
    Paper::Guesses,
    Paper::Log,
    Paper::Problem,
];

pub enum Input {
    ChatConnected,
    Chat(WorkshopRequest),
    FetcherLost,
    Fetcher(FetchEvent),
    StorageLost,
    Storage(SourceEvent),
    /// A driver runs and can tell what happens.
    TrialConnected,
    TrialLost,
    Trial(TrialEvent),
    /// Only time went by.
    Nothing,
}

#[derive(Debug, PartialEq)]
pub enum Output {
    Chat(WorkshopEvent),
    Fetcher(FetchRequest),
    Storage(SourceRequest),
    /// What this driver says does not matter any more.
    ForgetTrial,
}

#[derive(Default)]
pub struct Workshop {
    now: Duration,
    outputs: Vec<Output>,
    state: WorkshopState,
    /// The last state that the chat knows.
    told: Option<WorkshopState>,
    known: Known,
    /// The files that the model named.
    named: Vec<String>,
    files: String,
    guesses: String,
    answer: String,
    loading: Option<Loading>,
    is_reading_stick: bool,
    ids: u32,
    has_trial: bool,
    /// When the driver on trial has to be there.
    due: Option<Duration>,
    /// When the chat may get the log again, if it changed.
    log_due: Option<Duration>,
}

impl Workshop {
    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        self.now = now;
        match input {
            Input::ChatConnected => self.chat_connected(),
            Input::Chat(request) => self.request(request),
            Input::FetcherLost if self.loading.is_some() => {
                self.not_loaded("The file was not loaded. Try again.");
            }
            Input::Fetcher(event) => self.fetched(event),
            Input::StorageLost if self.is_reading_stick => self.no_file("Try again."),
            Input::Storage(event) if self.is_reading_stick => self.read_stick(event),
            Input::TrialConnected => {
                self.has_trial = true;
                self.due = None;
            }
            Input::TrialLost => self.trial_lost(),
            Input::Trial(event) if self.is_trying() => self.trial(event),
            Input::FetcherLost
            | Input::StorageLost
            | Input::Storage(_)
            | Input::Trial(_)
            | Input::Nothing => {}
        }
        if self.due.is_some_and(|due| due <= now) {
            self.end_trial(Step::Program, "The driver could not be started. Try again.");
        }
        if self.log_due.is_some_and(|due| due <= now) {
            self.tell_log();
        }
        if self.told.as_ref() != Some(&self.state) {
            self.told = Some(self.state.clone());
            let state = WorkshopEvent::State(self.state.clone());
            self.outputs.push(Output::Chat(state));
        }
        mem::take(&mut self.outputs)
    }

    /// When [`Input::Nothing`] is due if nothing else happens.
    pub fn deadline(&self) -> Option<Duration> {
        self.due.into_iter().chain(self.log_due).min()
    }

    /// Only then it matters what the driver says.
    pub fn is_trying(&self) -> bool {
        matches!(self.state.step, Step::Trying | Step::Works)
    }

    // What the chat sees.

    fn chat_connected(&mut self) {
        if self.state.step.is_asking() {
            // Whoever carried the question is gone.
            self.answered(End::Interrupted);
        }
        self.outputs.clear();
        self.log_due = None;
        for paper in PAPERS {
            if !self.paper(paper).is_empty() {
                self.show(paper);
            }
        }
        self.told = None;
    }

    fn paper(&mut self, paper: Paper) -> &mut String {
        match paper {
            Paper::Files => &mut self.files,
            Paper::Description => &mut self.known.description,
            Paper::Program => &mut self.known.program,
            Paper::Guesses => &mut self.guesses,
            Paper::Log => &mut self.known.log,
            Paper::Problem => &mut self.known.problem,
        }
    }

    fn show(&mut self, paper: Paper) {
        let text = self.paper(paper).clone();
        for (index, part) in parts(&text).enumerate() {
            let event = WorkshopEvent::Paper {
                paper,
                text: part.into(),
                first: index == 0,
            };
            self.outputs.push(Output::Chat(event));
        }
    }

    fn put(&mut self, paper: Paper, text: &str) {
        let place = self.paper(paper);
        if place != text {
            *place = text.into();
            self.show(paper);
        }
    }

    fn tell_log(&mut self) {
        self.log_due = None;
        self.show(Paper::Log);
    }

    // The steps.

    fn request(&mut self, request: WorkshopRequest) {
        let step = self.state.step;
        match request {
            WorkshopRequest::Begin(device) if !step.is_asking() && !self.is_reading_stick => {
                self.begin(device);
            }
            WorkshopRequest::Find if self.can_choose() => {
                self.ask(Step::Finding, questions::find(&self.known.device));
            }
            WorkshopRequest::Load if step == Step::Found => self.load(),
            WorkshopRequest::UseFile if self.can_choose() => {
                self.is_reading_stick = true;
                self.known.source.clear();
                self.outputs.push(Output::Storage(SourceRequest::Read));
                self.go_to(Step::Loading);
            }
            WorkshopRequest::Describe if matches!(step, Step::Ready | Step::Description) => {
                self.ask(Step::Describing, questions::describe(&self.known));
            }
            WorkshopRequest::Write { corrections } if step == Step::Description => {
                self.state.corrections = corrections.min(MAX_CORRECTIONS);
                self.ask(Step::Writing, questions::write(&self.known));
            }
            WorkshopRequest::Try if step == Step::Program => self.try_it(),
            WorkshopRequest::Works if step == Step::Trying => self.go_to(Step::Works),
            WorkshopRequest::DoesNotWork
                if matches!(step, Step::Trying | Step::Program | Step::Works) =>
            {
                let problem = match (step, self.known.problem.is_empty()) {
                    (Step::Program, false) => self.known.problem.clone(),
                    (Step::Program, true) => {
                        "A person read the program and does not agree with it. Check it against \
                         the description and the documents."
                            .into()
                    }
                    _ => "The program runs, but the person says that the device does not do what \
                          it should."
                        .into(),
                };
                self.correct(&problem);
            }
            WorkshopRequest::More { corrections } if step == Step::Stuck => {
                self.state.corrections = corrections.min(MAX_CORRECTIONS);
                let problem = self.known.problem.clone();
                self.correct(&problem);
            }
            WorkshopRequest::Stop => self.stop(),
            WorkshopRequest::Answer(text) if step.is_asking() => {
                let room = LONGEST_ANSWER.saturating_sub(self.answer.len());
                self.answer += &text[..text.floor_char_boundary(room)];
            }
            WorkshopRequest::Answered(end) if step.is_asking() => self.answered(end),
            _ => {}
        }
    }

    /// The documents can still change.
    fn can_choose(&self) -> bool {
        matches!(
            self.state.step,
            Step::Source | Step::Found | Step::Ready | Step::Description
        )
    }

    fn go_to(&mut self, step: Step) {
        let was_trying = self.is_trying();
        self.state.step = step;
        if was_trying && !self.is_trying() {
            self.has_trial = false;
            self.due = None;
            self.outputs.push(Output::ForgetTrial);
        }
    }

    fn begin(&mut self, mut device: UsbDevice) {
        self.stop();
        device.endpoints.truncate(MAX_ENDPOINTS);
        self.known = Known {
            device: device.clone(),
            ..Known::default()
        };
        self.named.clear();
        self.files.clear();
        self.guesses.clear();
        self.log_due = None;
        for paper in PAPERS {
            self.show(paper);
        }
        self.state = WorkshopState {
            device,
            ..WorkshopState::default()
        };
        self.go_to(Step::Source);
    }

    /// Ends what others do for the workshop. An answer of a model ends with
    /// [`WorkshopRequest::Answered`].
    fn stop(&mut self) {
        match self.state.step {
            // The stick is faster than any person.
            Step::Loading if self.loading.is_some() => {
                self.outputs.push(Output::Fetcher(FetchRequest::Stop));
                self.not_loaded("");
            }
            Step::Trying | Step::Works => self.go_to(Step::Program),
            _ => {}
        }
    }

    fn ask(&mut self, step: Step, question: String) {
        self.answer.clear();
        let mut rest = parts(&question).peekable();
        while let Some(part) = rest.next() {
            let ask = WorkshopEvent::Ask {
                text: part.into(),
                last: rest.peek().is_none(),
            };
            self.outputs.push(Output::Chat(ask));
        }
        self.go_to(step);
    }

    fn answered(&mut self, end: End) {
        let answer = mem::take(&mut self.answer);
        let problem = match end {
            End::Finished => None,
            End::Stopped => Some(""),
            End::TooLong | End::Full => Some("The answer of the model was too long. Try again."),
            End::Interrupted => Some("The model did not finish its answer. Try again."),
            End::Unable => Some(
                "No strong model answered. Choose one in the setup, on another computer or in \
                 the cloud. A small one would only guess.",
            ),
        };
        match (self.state.step, problem) {
            (Step::Finding, None) => self.found(&answer),
            (Step::Describing, None) => self.described(&answer),
            (_, None) => self.written(&answer),
            (Step::Finding, Some(problem)) => {
                self.put(Paper::Problem, problem);
                self.go_to(self.before_source());
            }
            (Step::Describing, Some(problem)) => {
                self.put(Paper::Problem, problem);
                let is_new = self.known.description.is_empty();
                self.go_to(if is_new {
                    Step::Ready
                } else {
                    Step::Description
                });
            }
            (_, Some(problem)) if self.known.program.is_empty() => {
                self.put(Paper::Problem, problem);
                self.go_to(Step::Description);
            }
            // The last problem is what the next correction is about. A number
            // above 0 says that the model did not finish this one.
            (_, Some(_)) => {
                self.state.corrections += 1;
                self.go_to(Step::Stuck);
            }
        }
    }

    // Documents.

    fn found(&mut self, answer: &str) {
        self.named = answers::files(answer);
        if self.named.is_empty() {
            let problem = "The model knows no file of FreeBSD for this device. Put a document \
                           about it on the stick.";
            self.put(Paper::Problem, problem);
            return self.go_to(self.before_source());
        }
        self.known.source.clear();
        self.state.source = 0;
        self.put(Paper::Problem, "");
        self.put(Paper::Files, &self.named.join("\n"));
        self.go_to(Step::Found);
    }

    fn load(&mut self) {
        let Some((loading, first)) = Loading::new(&self.named, self.ids) else {
            return;
        };
        self.ids = loading.id();
        self.loading = Some(loading);
        self.outputs.push(Output::Fetcher(first));
        self.go_to(Step::Loading);
    }

    fn fetched(&mut self, event: FetchEvent) {
        let Some(loading) = &mut self.loading else {
            return;
        };
        let progress = loading.read(event);
        self.ids = loading.id();
        match progress {
            Progress::More(next) => {
                self.state.source = loading.bytes() as u32 & !0xFFF;
                self.outputs.extend(next.map(Output::Fetcher));
            }
            Progress::Done { source, files } => {
                // The rest of a long file is not needed.
                self.outputs.push(Output::Fetcher(FetchRequest::Stop));
                self.has_source(source, &files);
            }
            Progress::Failed(problem) => {
                self.outputs.push(Output::Fetcher(FetchRequest::Stop));
                self.not_loaded(&problem);
            }
        }
    }

    fn read_stick(&mut self, event: SourceEvent) {
        match event {
            SourceEvent::Part { text, last } => {
                if self.known.source.len() + text.len() > MAX_SOURCE {
                    return self.no_file("It is too long.");
                }
                self.known.source += &text;
                if last {
                    let source = mem::take(&mut self.known.source);
                    match answers::refusal(&source) {
                        Some(problem) => self.no_file(&problem),
                        None if source.trim().is_empty() => self.no_file("It is empty."),
                        None => self.has_source(source, SOURCE_FILE),
                    }
                }
            }
            SourceEvent::Missing => self.no_file("There is no such file in the folder EVOLOS."),
            SourceEvent::TooLong => self.no_file("It may have 64 KiB at most."),
            SourceEvent::Unreadable => self.no_file("It could not be read as plain text."),
        }
    }

    fn no_file(&mut self, reason: &str) {
        self.not_loaded(&format!(
            "{SOURCE_FILE} on the stick was not used. {reason}"
        ));
    }

    fn not_loaded(&mut self, problem: &str) {
        self.known.source.clear();
        self.state.source = 0;
        self.loading = None;
        self.is_reading_stick = false;
        self.put(Paper::Files, &self.named.join("\n"));
        self.put(Paper::Problem, problem);
        self.go_to(self.before_source());
    }

    fn before_source(&self) -> Step {
        match (self.known.source.is_empty(), self.named.is_empty()) {
            (false, _) => Step::Ready,
            (true, false) => Step::Found,
            (true, true) => Step::Source,
        }
    }

    fn has_source(&mut self, source: String, files: &str) {
        self.state.source = source.len() as u32;
        self.known.source = source;
        self.loading = None;
        self.is_reading_stick = false;
        self.put(Paper::Files, files);
        self.put(Paper::Description, "");
        self.put(Paper::Problem, "");
        self.go_to(Step::Ready);
    }

    // The program.

    fn described(&mut self, answer: &str) {
        let answer = start_of(answer.trim(), LONGEST_DESCRIPTION);
        if answer.is_empty() {
            return self.answered(End::Interrupted);
        }
        self.put(Paper::Description, answer);
        self.put(Paper::Problem, "");
        self.go_to(Step::Description);
    }

    fn written(&mut self, answer: &str) {
        let program = answers::program(answer);
        self.put(Paper::Program, program);
        let documents = questions::about(&self.known.device) + &self.known.source;
        let guesses = answers::guesses(program, &documents).join(", ");
        self.put(Paper::Guesses, &guesses);
        match evolos_driver::check_usb(program) {
            Ok(()) => {
                self.put(Paper::Problem, "");
                self.go_to(Step::Program);
            }
            Err(mistake) => {
                self.put(Paper::Log, "");
                self.correct(&format!("EvolOS cannot run the program. {mistake}"));
            }
        }
    }

    /// Costs one correction.
    fn correct(&mut self, problem: &str) {
        self.put(Paper::Problem, problem);
        let Some(left) = self.state.corrections.checked_sub(1) else {
            return self.go_to(Step::Stuck);
        };
        self.state.corrections = left;
        self.ask(Step::Writing, questions::correct(&self.known));
    }

    fn try_it(&mut self) {
        self.put(Paper::Log, "");
        self.put(Paper::Problem, "");
        // The manager may have been faster.
        self.due = (!self.has_trial).then_some(self.now + START);
        self.go_to(Step::Trying);
    }

    fn trial(&mut self, event: TrialEvent) {
        match event {
            TrialEvent::Log(line) => self.add_line(&line),
            TrialEvent::Started => self.add_line("(start is done)"),
            TrialEvent::NoDevice => self.failed(
                "The function start returned false, so the program says that this is not its \
                 device. It is the right one.",
            ),
            TrialEvent::Failed(problem) => {
                self.failed(&format!("The program ended with a mistake. {problem}"));
            }
            TrialEvent::Gone => self.end_trial(
                Step::Program,
                "The device is gone or did not answer at all. Plug it in again, then try again.",
            ),
        }
    }

    fn add_line(&mut self, line: &str) {
        let log = &mut self.known.log;
        *log += line;
        log.push('\n');
        if log.len() > 2 * LONGEST_LOG {
            *log = end_of(log, LONGEST_LOG).into();
        }
        self.log_due.get_or_insert(self.now + LOG_PAUSE);
    }

    fn failed(&mut self, problem: &str) {
        self.tell_log();
        // It ran for a while, so only the person can say what this means.
        if self.state.step == Step::Works {
            return self.end_trial(Step::Program, problem);
        }
        self.correct(problem);
    }

    fn end_trial(&mut self, step: Step, problem: &str) {
        self.tell_log();
        self.put(Paper::Problem, problem);
        self.go_to(step);
    }

    fn trial_lost(&mut self) {
        self.has_trial = false;
        if self.is_trying() {
            let problem = "The driver ended without a message. Check that the device is still \
                           plugged in, then try again.";
            self.end_trial(Step::Program, problem);
        }
    }
}
