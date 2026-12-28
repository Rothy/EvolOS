//! Leads from a USB device without a driver to one that a person tried. The
//! person agrees once, then it goes on by itself. It reaches no device, starts
//! nothing and asks no model itself: others do that for it.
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
    End, FetchEvent, FetchRequest, MAX_ENDPOINTS, MAX_SOURCE, MAX_WORDS, Paper, SOURCE_FILE,
    SourceEvent, SourceRequest, Step, TrialEvent, UsbDevice, WorkshopEvent, WorkshopRequest,
    WorkshopState, parts,
};

use loading::{Loading, Progress};
use questions::{Known, end_of, start_of};

/// The longest answer of a model.
const LONGEST_ANSWER: usize = 72 << 10;
const LONGEST_DESCRIPTION: usize = 16 << 10;
const LONGEST_REVIEW: usize = 8 << 10;
const LONGEST_LOG: usize = 8 << 10;
/// More than a few sentences are no question.
const LONGEST_WORDS: usize = 500;
/// How often the model may correct a program before the person has to agree.
const CORRECTIONS: u8 = 3;
/// How long the manager may take to start a driver.
const START: Duration = Duration::from_secs(10);
/// A driver can write faster than anybody reads.
const LOG_PAUSE: Duration = Duration::from_millis(250);

const PAPERS: [Paper; 9] = [
    Paper::Question,
    Paper::Files,
    Paper::Description,
    Paper::Check,
    Paper::Program,
    Paper::Guesses,
    Paper::Review,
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

/// What lies behind on the way to a driver.
#[derive(Default)]
struct Done {
    stick: bool,
    search: bool,
    /// The reviewer wants another description. It can only ask for one.
    doubt: bool,
    revision: bool,
    check: bool,
    /// The program has a mistake.
    mistake: bool,
    review: bool,
}

#[derive(Default)]
pub struct Workshop {
    now: Duration,
    outputs: Vec<Output>,
    state: WorkshopState,
    /// The last state that the chat knows.
    told: Option<WorkshopState>,
    known: Known,
    question: String,
    problem: String,
    done: Done,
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
            Input::FetcherLost if self.loading.is_some() => self.not_loaded(),
            Input::Fetcher(event) => self.fetched(event),
            Input::StorageLost if self.is_reading_stick => self.has_source(String::new(), ""),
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
            self.stuck("The driver could not be started.");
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
        self.state.step.is_trying()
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
            Paper::Review => &mut self.known.review,
            Paper::Log => &mut self.known.log,
            Paper::Problem => &mut self.problem,
            Paper::Question => &mut self.question,
            Paper::Check => &mut self.known.check,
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
            WorkshopRequest::Build { words }
                if step == Step::Question
                    || step == Step::Impossible && !words.trim().is_empty() =>
            {
                self.build(&words);
            }
            WorkshopRequest::GoOn if step == Step::Stuck => self.agreed(),
            WorkshopRequest::Works if step == Step::Runs => self.go_to(Step::Works),
            WorkshopRequest::DoesNotWork { words } if matches!(step, Step::Runs | Step::Works) => {
                let words = words_of(&words);
                let mut mistake = String::from(
                    "The program runs, but the owner says that the device does not do what it \
                     should.",
                );
                if !words.is_empty() {
                    mistake += &format!(" In their words: {words}");
                }
                self.tell_log();
                self.is_wrong(&mistake);
                self.agreed();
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

    /// The person wants it. This also allows new corrections.
    fn agreed(&mut self) {
        self.state.corrections = CORRECTIONS;
        self.put(Paper::Problem, "");
        self.go_on();
    }

    fn build(&mut self, words: &str) {
        let answer = match words_of(words) {
            "" => "The owner said yes.".into(),
            words => format!("The owner answered: {words}"),
        };
        self.known.goal = format!("{}\n{answer}", self.question);
        self.known.obstacle = None;
        self.done = Done {
            stick: self.done.stick,
            search: self.done.search,
            ..Done::default()
        };
        for paper in [Paper::Description, Paper::Check] {
            self.put(paper, "");
        }
        self.agreed();
    }

    /// Does the next thing that is missing on the way to a driver that runs.
    fn go_on(&mut self) {
        let (known, done) = (&self.known, &self.done);
        let has_source = !known.source.is_empty();
        if known.goal.is_empty() {
            self.ask(Step::Guessing, questions::guess(&known.device));
        } else if !done.stick {
            self.is_reading_stick = true;
            self.outputs.push(Output::Storage(SourceRequest::Read));
            self.go_to(Step::Loading);
        } else if !has_source && !done.search {
            self.ask(Step::Finding, questions::find(known));
        } else if !has_source && !self.named.is_empty() {
            self.load();
        } else if known.description.is_empty() || done.doubt {
            self.ask(Step::Describing, questions::describe(known));
        } else if !done.check {
            self.ask(Step::Checking, questions::check(known));
        } else if let Some(obstacle) = known.obstacle.clone() {
            self.is_impossible(&obstacle);
        } else if known.program.is_empty() {
            self.ask(Step::Writing, questions::write(known));
        } else if done.mistake {
            self.correct();
        } else if !done.review {
            self.ask(Step::Reviewing, questions::review(known));
        } else {
            self.try_it();
        }
    }

    fn is_impossible(&mut self, obstacle: &str) {
        let obstacle = match obstacle {
            "" => "EvolOS cannot do yet what this device needs.",
            known => known,
        };
        self.put(Paper::Problem, obstacle);
        self.go_to(Step::Impossible);
    }

    /// Only the person can let it go on.
    fn stuck(&mut self, problem: &str) {
        if self.is_trying() {
            self.tell_log();
        }
        self.put(Paper::Problem, problem);
        self.go_to(Step::Stuck);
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
        self.done = Done::default();
        self.named.clear();
        for text in [
            &mut self.files,
            &mut self.guesses,
            &mut self.question,
            &mut self.problem,
        ] {
            text.clear();
        }
        self.log_due = None;
        for paper in PAPERS {
            self.show(paper);
        }
        self.state = WorkshopState {
            device,
            ..WorkshopState::default()
        };
        self.go_on();
    }

    /// Ends what others do for the workshop. An answer of a model ends with
    /// [`WorkshopRequest::Answered`].
    fn stop(&mut self) {
        // The stick is faster than any person.
        let is_loading = self.loading.take().is_some();
        if is_loading {
            self.outputs.push(Output::Fetcher(FetchRequest::Stop));
        }
        if is_loading || self.is_trying() {
            self.stuck("");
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
        self.stuck(match end {
            End::Finished if answer.trim().is_empty() => "The model gave no answer.",
            End::Finished => return self.read(&answer),
            End::Stopped => "",
            End::TooLong | End::Full => "The answer of the model was too long.",
            End::Interrupted => "The model did not finish its answer.",
            End::Unable => {
                "No strong model answered. Choose one on another computer or in the cloud. A \
                 small one would only guess."
            }
        });
    }

    fn read(&mut self, answer: &str) {
        match self.state.step {
            Step::Guessing => self.guessed(answer),
            Step::Finding => {
                self.named = answers::files(answer);
                self.done.search = true;
                self.go_on();
            }
            Step::Describing => self.described(answer),
            Step::Checking => self.checked(answer),
            Step::Reviewing => self.reviewed(answer),
            _ => self.written(answer),
        }
    }

    fn guessed(&mut self, answer: &str) {
        let (guess, obstacle) = answers::decision(answer);
        self.put(Paper::Question, &answers::plain(guess, LONGEST_WORDS));
        match obstacle {
            Some(obstacle) => self.is_impossible(&obstacle),
            None if self.question.is_empty() => self.stuck("The model did not say what it is."),
            None => {
                self.put(Paper::Problem, "");
                self.go_to(Step::Question);
            }
        }
    }

    // Documents. They help, but the model can also work without them.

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
            Progress::Failed => {
                self.outputs.push(Output::Fetcher(FetchRequest::Stop));
                self.not_loaded();
            }
        }
    }

    fn not_loaded(&mut self) {
        self.named.clear();
        self.has_source(String::new(), "");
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
            SourceEvent::Missing => self.has_source(String::new(), ""),
            SourceEvent::TooLong => self.no_file("It may have 64 KiB at most."),
            SourceEvent::Unreadable => self.no_file("It could not be read as plain text."),
        }
    }

    /// Whoever put it there wants to know why it does not help.
    fn no_file(&mut self, reason: &str) {
        let problem = format!("{SOURCE_FILE} on the stick was not used. {reason}");
        self.put(Paper::Problem, &problem);
        self.has_source(String::new(), "");
    }

    fn has_source(&mut self, source: String, files: &str) {
        self.done.stick = true;
        self.state.source = source.len() as u32;
        self.known.source = source;
        self.loading = None;
        self.is_reading_stick = false;
        self.put(Paper::Files, files);
        self.go_on();
    }

    // The description.

    fn described(&mut self, answer: &str) {
        let (text, obstacle) = answers::decision(answer);
        self.known.obstacle = obstacle;
        // Without a word, the reason is all there is.
        let text = match start_of(text, LONGEST_DESCRIPTION) {
            "" => answer.trim(),
            text => text,
        };
        self.put(Paper::Description, start_of(text, LONGEST_DESCRIPTION));
        if self.known.description.is_empty() {
            return self.stuck("The model did not describe the device.");
        }
        self.put(Paper::Problem, "");
        self.done.doubt = false;
        self.go_on();
    }

    /// The second description counts, whatever the reviewer says. The program
    /// gets a review of its own.
    fn checked(&mut self, answer: &str) {
        let Some((is_fine, text)) = answers::review(answer) else {
            return self.stuck("The reviewer gave no clear answer.");
        };
        self.put(Paper::Check, start_of(text, LONGEST_REVIEW));
        if is_fine || self.done.revision {
            self.done.check = true;
        } else {
            self.done.doubt = true;
            self.done.revision = true;
        }
        self.go_on();
    }

    // The program.

    fn written(&mut self, answer: &str) {
        let program = answers::program(answer);
        self.put(Paper::Program, program);
        self.put(Paper::Review, "");
        self.done.mistake = false;
        self.done.review = false;
        let question = answers::before_program(answer);
        let question = match answers::plain(question, LONGEST_WORDS) {
            none if none.is_empty() => "Does the device do what it should?".into(),
            question => question,
        };
        self.put(Paper::Question, &question);
        let guesses = if self.known.source.is_empty() {
            String::new()
        } else {
            let documents = questions::about(&self.known.device) + &self.known.source;
            answers::guesses(program, &documents).join(", ")
        };
        self.put(Paper::Guesses, &guesses);
        if let Err(mistake) = evolos_driver::check_usb(program) {
            self.put(Paper::Log, "");
            self.is_wrong(&format!("EvolOS cannot run the program. {mistake}"));
        }
        self.go_on();
    }

    /// No program starts without it.
    fn reviewed(&mut self, answer: &str) {
        let Some((is_fine, text)) = answers::review(answer) else {
            return self.stuck("The reviewer gave no clear answer.");
        };
        self.put(Paper::Review, start_of(text, LONGEST_REVIEW));
        self.done.review = is_fine;
        if !is_fine {
            self.put(Paper::Log, "");
            self.is_wrong("The reviewer does not agree with the program.");
        }
        self.go_on();
    }

    fn is_wrong(&mut self, mistake: &str) {
        self.known.mistake = mistake.into();
        self.done.mistake = true;
    }

    fn correct(&mut self) {
        let Some(left) = self.state.corrections.checked_sub(1) else {
            let mistake = &self.known.mistake;
            return self.stuck(&format!(
                "The model did not get it right in {CORRECTIONS} corrections. {mistake}"
            ));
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
            TrialEvent::Started => {
                if self.state.step == Step::Trying {
                    self.go_to(Step::Runs);
                }
            }
            TrialEvent::NoDevice => self.failed(
                "The function start returned false, so the program says that this is not its \
                 device. It is the right one.",
            ),
            TrialEvent::Failed(problem) => {
                self.failed(&format!("The program ended with a mistake. {problem}"));
            }
            TrialEvent::Gone => {
                self.stuck("The device is gone or did not answer at all. Plug it in again.");
            }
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

    fn failed(&mut self, mistake: &str) {
        self.tell_log();
        self.is_wrong(mistake);
        // It ran for a while, so nobody expects that it changes by itself.
        if self.state.step == Step::Works {
            return self.stuck(mistake);
        }
        self.go_on();
    }

    fn trial_lost(&mut self) {
        self.has_trial = false;
        if self.is_trying() {
            self.stuck("The driver ended without a message. Check that the device is plugged in.");
        }
    }
}

fn words_of(text: &str) -> &str {
    let text = text.trim();
    &text[..text.floor_char_boundary(MAX_WORDS)]
}
