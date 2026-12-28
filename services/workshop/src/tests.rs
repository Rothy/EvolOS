use super::*;
use evolos_protocol::FetchProblem;
use questions::{EXAMPLE, tests::reader};

const SECOND: Duration = Duration::from_secs(1);
const PASS: &str = "Line 9 may be slow.\nPASS";
const GUESS: &str = "I think this is a card reader. Is that right?";
/// `usb` has no function with this name.
const MISTAKE: &str = "```js\nfunction start() { return usb.sned(1) }\nfunction round( {}\n```";

#[derive(Default)]
struct Desk {
    workshop: Workshop,
    now: Duration,
    /// What the chat knows.
    state: WorkshopState,
    papers: Vec<(Paper, String)>,
    question: String,
    questions: usize,
    others: Vec<Output>,
}

impl Desk {
    fn new() -> Self {
        let mut desk = Desk::default();
        desk.input(Input::ChatConnected);
        desk.ask(WorkshopRequest::Begin(reader()));
        assert_eq!(desk.state.step, Step::Guessing);
        desk
    }

    fn asked() -> Self {
        let mut desk = Desk::new();
        desk.answer(&format!("{GUESS}\nBUILD"));
        assert_eq!(desk.state.step, Step::Question);
        desk
    }

    fn build(&mut self, words: &str) {
        let words = words.into();
        self.ask(WorkshopRequest::Build { words });
    }

    fn does_not_work(&mut self, words: &str) {
        let words = words.into();
        self.ask(WorkshopRequest::DoesNotWork { words });
    }

    fn input(&mut self, input: Input) {
        let mut is_new = true;
        for output in self.workshop.handle(input, self.now) {
            match output {
                Output::Chat(WorkshopEvent::State(state)) => self.state = state,
                Output::Chat(WorkshopEvent::Paper { paper, text, first }) => {
                    if first {
                        self.papers.retain(|(known, _)| *known != paper);
                        self.papers.push((paper, String::new()));
                    }
                    self.papers.last_mut().unwrap().1 += &text;
                }
                Output::Chat(WorkshopEvent::Ask { text, last }) => {
                    if mem::take(&mut is_new) {
                        self.question.clear();
                    }
                    self.question += &text;
                    self.questions += usize::from(last);
                }
                other => self.others.push(other),
            }
        }
    }

    fn ask(&mut self, request: WorkshopRequest) {
        self.input(Input::Chat(request));
    }

    fn answer(&mut self, text: &str) {
        for part in parts(text) {
            self.ask(WorkshopRequest::Answer(part.into()));
        }
        self.ask(WorkshopRequest::Answered(End::Finished));
    }

    fn trial(&mut self, event: TrialEvent) {
        self.input(Input::Trial(event));
    }

    fn paper(&self, paper: Paper) -> &str {
        let found = self.papers.iter().find(|(known, _)| *known == paper);
        found.map_or("", |(_, text)| text)
    }

    fn stick(&mut self, text: &str) {
        assert_eq!(
            self.others.pop(),
            Some(Output::Storage(SourceRequest::Read))
        );
        let mut rest = parts(text).peekable();
        while let Some(part) = rest.next() {
            let last = rest.peek().is_none();
            let text = part.into();
            self.input(Input::Storage(SourceEvent::Part { text, last }));
        }
    }

    /// The person agreed, and there is nothing on the stick.
    fn finding() -> Self {
        let mut desk = Desk::asked();
        desk.build("");
        desk.others.clear();
        desk.input(Input::Storage(SourceEvent::Missing));
        assert_eq!(desk.state.step, Step::Finding);
        desk
    }

    fn describing() -> Self {
        let mut desk = Desk::asked();
        desk.build("");
        desk.stick("#define PAPER 0xA1\n");
        assert_eq!(desk.state.step, Step::Describing);
        desk
    }

    fn writing() -> Self {
        let mut desk = Desk::describing();
        desk.answer("It reads cards.\nBUILD");
        assert_eq!(desk.state.step, Step::Checking);
        desk.answer(PASS);
        assert_eq!(desk.state.step, Step::Writing);
        desk
    }

    /// The program comes back from the model, and the reviewer agrees.
    fn program(&mut self, text: &str) {
        self.answer(text);
        assert_eq!(self.state.step, Step::Reviewing);
        self.answer(PASS);
        assert_eq!(self.state.step, Step::Trying);
    }

    fn running() -> Self {
        let mut desk = Desk::writing();
        desk.program(&program());
        desk.input(Input::TrialConnected);
        desk.trial(TrialEvent::Started);
        assert_eq!(desk.state.step, Step::Runs);
        desk
    }

    fn at(&self) -> (Step, u8) {
        (self.state.step, self.state.corrections)
    }
}

fn program() -> String {
    format!("Put a card in.\nThe log says **so**.\n\n```js\n{EXAMPLE}```")
}

#[test]
fn one_yes_is_enough_until_the_driver_runs() {
    let mut desk = Desk::new();
    assert!(desk.question.contains("Is that right?"));
    desk.answer(&format!("**{GUESS}**\n\nBUILD"));
    assert_eq!(desk.state.step, Step::Question);
    assert_eq!(desk.paper(Paper::Question), GUESS);
    assert_eq!(desk.questions, 1, "nothing goes on without the person");

    desk.build("");
    desk.stick("#define PAPER 0xA1\n");
    assert!(desk.question.contains("The owner said yes.") && desk.question.contains(GUESS));
    assert!(desk.question.contains("0xA1"));
    desk.answer("It reads cards.\nBUILD");
    assert!(desk.question.contains("It reads cards.") && desk.question.contains("FAIL"));
    desk.answer(PASS);
    assert!(desk.question.contains("Line 9 may be slow."));
    desk.answer(&program());
    assert_eq!(desk.at(), (Step::Reviewing, 3));
    assert_eq!(desk.paper(Paper::Program), EXAMPLE.trim());
    desk.answer(PASS);
    assert_eq!(desk.at(), (Step::Trying, 3));
    assert_eq!(desk.questions, 5);

    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Log("status 0x40".into()));
    desk.trial(TrialEvent::Started);
    assert_eq!(desk.state.step, Step::Runs, "only a person can say more");
    assert_eq!(
        desk.paper(Paper::Question),
        "Put a card in. The log says so."
    );
    desk.ask(WorkshopRequest::Works);
    assert_eq!(desk.state.step, Step::Works);
    assert!(desk.others.is_empty(), "the driver goes on");
}

#[test]
fn a_person_can_say_what_is_different() {
    let mut desk = Desk::asked();
    desk.build(" No, it opens the door. ");
    desk.stick("text");
    assert!(
        desk.question
            .contains("The owner answered: No, it opens the door.\n")
    );
    let mut desk = Desk::asked();
    desk.build(&"ö".repeat(MAX_WORDS));
    assert!(desk.workshop.known.goal.len() < MAX_WORDS + 100);
}

#[test]
fn what_cannot_be_done_yet_is_said_first() {
    let mut desk = Desk::new();
    desk.answer("This is a webcam.\nSTOP: EvolOS has no camera yet.");
    assert_eq!(desk.state.step, Step::Impossible);
    assert_eq!(desk.paper(Paper::Question), "This is a webcam.");
    assert_eq!(desk.paper(Paper::Problem), "EvolOS has no camera yet.");
    desk.build(" ");
    assert_eq!(desk.state.step, Step::Impossible, "there is nothing to do");
    desk.build("Only switch its light.");
    assert_eq!(desk.paper(Paper::Problem), "");
    desk.stick("text");
    assert!(desk.question.contains("Only switch its light."));

    // The model may find out later. Then the reviewer has a say as well.
    desk.answer("Its light needs firmware.\nSTOP: It needs a file.");
    assert_eq!(desk.state.step, Step::Checking);
    assert!(desk.question.contains("cannot be built: It needs a file."));
    desk.answer(PASS);
    assert_eq!(desk.state.step, Step::Impossible);
    assert_eq!(desk.paper(Paper::Problem), "It needs a file.");
    desk.build("Then read its name.");
    assert_eq!(desk.state.step, Step::Describing);
    assert!(!desk.question.contains("Its light needs firmware."));
    desk.answer("STOP:");
    desk.answer(PASS);
    assert_eq!(desk.state.step, Step::Impossible);
    assert!(!desk.paper(Paper::Problem).is_empty());
}

#[test]
fn a_reviewer_can_ask_for_another_description_once() {
    let mut desk = Desk::describing();
    desk.answer("It reads coins.\nBUILD");
    desk.answer("It reads cards, not coins.\nFAIL");
    assert_eq!(desk.at(), (Step::Describing, 3));
    assert!(desk.question.contains("It reads coins.") && desk.question.contains("not coins."));
    desk.answer("It reads cards.\nBUILD");
    assert_eq!(desk.state.step, Step::Checking);
    desk.answer("Its byte 3 is wrong.\nFAIL");
    assert_eq!(desk.state.step, Step::Writing);
    assert!(desk.question.contains("Its byte 3 is wrong."));
}

#[test]
fn mistakes_are_corrected_without_the_person() {
    let mut desk = Desk::writing();
    desk.answer(MISTAKE);
    assert_eq!(desk.at(), (Step::Writing, 2));
    assert!(desk.question.contains("EvolOS cannot run the program"));
    desk.program(&program());
    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Log("status 0x40".into()));
    desk.trial(TrialEvent::Failed("Line 3: no".into()));
    assert_eq!(desk.at(), (Step::Writing, 1));
    assert!(desk.question.contains("status 0x40") && desk.question.contains("Line 3: no"));
    assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));

    desk.program(&program());
    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Started);
    desk.trial(TrialEvent::NoDevice);
    assert_eq!(desk.at(), (Step::Writing, 0));
    desk.answer(MISTAKE);
    assert_eq!(desk.at(), (Step::Stuck, 0));
    assert!(desk.paper(Paper::Problem).contains("in 3 corrections"));
    desk.ask(WorkshopRequest::GoOn);
    assert_eq!(desk.at(), (Step::Writing, 2));
    assert!(desk.question.contains("cannot run the program"));
}

#[test]
fn a_person_says_what_is_wrong() {
    let mut desk = Desk::running();
    desk.does_not_work("The light stays off.");
    assert_eq!(desk.at(), (Step::Writing, 2));
    assert!(
        desk.question
            .contains("In their words: The light stays off.")
    );
    assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));
    desk.program(&program());
    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Started);
    desk.ask(WorkshopRequest::Works);
    desk.does_not_work("");
    assert_eq!(desk.at(), (Step::Writing, 2));
    assert!(!desk.question.contains("In their words"));
}

#[test]
fn nothing_happens_without_the_step_before() {
    let words = String::from("a");
    let build = WorkshopRequest::Build {
        words: words.clone(),
    };
    let wrong = WorkshopRequest::DoesNotWork { words };
    let requests = [
        build.clone(),
        WorkshopRequest::GoOn,
        WorkshopRequest::Works,
        wrong,
        WorkshopRequest::Stop,
        WorkshopRequest::Answer("a".into()),
        WorkshopRequest::Answered(End::Finished),
    ];
    for request in requests {
        let mut empty = Workshop::default();
        empty.handle(Input::Chat(request.clone()), SECOND);
        assert_eq!(empty.state.step, Step::Empty, "{request:?}");
        if request != build {
            let mut desk = Desk::asked();
            desk.ask(request.clone());
            assert_eq!(desk.at(), (Step::Question, 0), "{request:?}");
        }
        let is_answer = matches!(
            request,
            WorkshopRequest::Answer(_) | WorkshopRequest::Answered(_)
        );
        if !is_answer {
            let mut desk = Desk::writing();
            desk.ask(request.clone());
            assert_eq!(desk.at(), (Step::Writing, 3), "{request:?}");
        }
    }
}

#[test]
fn files_come_from_freebsd() {
    let mut desk = Desk::finding();
    desk.answer("sys/dev/usb/serial/a.c\nsys/dev/usb/serial/b.h");
    assert_eq!(desk.state.step, Step::Loading);
    let get = |id, name: &str| {
        let address = format!(
            "https://raw.githubusercontent.com/freebsd/freebsd-src/main/sys/dev/usb/serial/{name}"
        );
        Output::Fetcher(FetchRequest::Get { id, address })
    };
    assert_eq!(desk.others, [get(1, "a.c")]);
    let data = b"#define A 0x4711\n".to_vec();
    desk.input(Input::Fetcher(FetchEvent::Data { id: 1, data }));
    desk.input(Input::Fetcher(FetchEvent::Done { id: 1 }));
    assert_eq!(desk.others.pop(), Some(get(2, "b.h")));
    // The model made the second one up.
    let problem = FetchProblem::Refused(404);
    desk.input(Input::Fetcher(FetchEvent::Failed { id: 2, problem }));
    assert_eq!(desk.state.step, Step::Describing);
    assert_eq!(desk.paper(Paper::Files), "sys/dev/usb/serial/a.c");
    assert!(desk.question.contains("0x4711"));
}

#[test]
fn a_long_file_is_cut() {
    let mut desk = Desk::finding();
    desk.answer("sys/dev/a.c sys/dev/b.c");
    let line = b"#define NOTHING 0\n";
    for _ in 0..70 {
        let data = line.repeat(60);
        desk.input(Input::Fetcher(FetchEvent::Data { id: 1, data }));
    }
    assert_eq!(desk.state.step, Step::Describing);
    assert!(desk.state.source as usize <= MAX_SOURCE);
    assert!(
        desk.paper(Paper::Files)
            .starts_with("sys/dev/a.c, only the first 6")
    );
    assert_eq!(desk.others.pop(), Some(Output::Fetcher(FetchRequest::Stop)));
}

#[test]
fn documents_help_and_are_not_needed() {
    let failed = |id, problem| Input::Fetcher(FetchEvent::Failed { id, problem });
    for lost in [
        failed(1, FetchProblem::Refused(404)),
        failed(1, FetchProblem::Offline),
        Input::FetcherLost,
    ] {
        let mut desk = Desk::finding();
        desk.answer("sys/dev/a.c");
        desk.input(lost);
        assert_eq!(desk.state.step, Step::Describing);
        assert!(desk.question.contains("Work from what you know."));
        assert_eq!(desk.paper(Paper::Files), "");
    }
    let mut desk = Desk::finding();
    desk.answer("none");
    assert_eq!(desk.state.step, Step::Describing);
    desk.answer("It reads cards.\nBUILD");
    desk.answer(PASS);
    desk.program(&program());
    assert_eq!(
        desk.paper(Paper::Guesses),
        "",
        "there is nothing to compare"
    );
}

#[test]
fn a_download_can_be_stopped() {
    let mut desk = Desk::finding();
    desk.answer("sys/dev/a.c");
    desk.ask(WorkshopRequest::Stop);
    assert_eq!(desk.state.step, Step::Stuck);
    assert_eq!(desk.others.pop(), Some(Output::Fetcher(FetchRequest::Stop)));
    desk.ask(WorkshopRequest::GoOn);
    // What the old download still says does not matter.
    let data = b"old".to_vec();
    desk.input(Input::Fetcher(FetchEvent::Data { id: 1, data }));
    desk.input(Input::Fetcher(FetchEvent::Done { id: 1 }));
    assert_eq!(desk.state.step, Step::Loading);
}

#[test]
fn a_bad_file_on_the_stick_is_no_source() {
    let part = |text: &str| SourceEvent::Part {
        text: text.into(),
        last: true,
    };
    for (event, is_there) in [
        (SourceEvent::Missing, false),
        (SourceEvent::TooLong, true),
        (SourceEvent::Unreadable, true),
        (part(" \n"), true),
        (part("// SPDX-License-Identifier: GPL-2.0-only\n"), true),
    ] {
        let mut desk = Desk::asked();
        desk.build("");
        desk.input(Input::Storage(event.clone()));
        assert_eq!(desk.at(), (Step::Finding, 3), "{event:?}");
        assert_eq!(desk.state.source, 0);
        let problem = desk.paper(Paper::Problem);
        assert_eq!(
            problem.starts_with("SOURCE.TXT on the stick was not used."),
            is_there
        );
    }
    let mut desk = Desk::asked();
    desk.build("");
    desk.input(Input::StorageLost);
    assert_eq!(desk.state.step, Step::Finding);
    let mut desk = Desk::asked();
    desk.build("");
    desk.stick(&"a".repeat(MAX_SOURCE + 1));
    assert_eq!((desk.state.step, desk.state.source), (Step::Finding, 0));
}

#[test]
fn an_answer_can_break_off_in_each_step() {
    let steps: [(Step, fn() -> Desk); 6] = [
        (Step::Guessing, Desk::new),
        (Step::Finding, Desk::finding),
        (Step::Describing, Desk::describing),
        (Step::Checking, || {
            let mut desk = Desk::describing();
            desk.answer("It reads cards.");
            desk
        }),
        (Step::Writing, Desk::writing),
        (Step::Reviewing, || {
            let mut desk = Desk::writing();
            desk.answer(&program());
            desk
        }),
    ];
    for (step, desk) in steps {
        for end in [
            End::Stopped,
            End::TooLong,
            End::Interrupted,
            End::Unable,
            End::Finished,
        ] {
            let mut desk = desk();
            assert_eq!(desk.state.step, step);
            let questions = desk.questions;
            if end != End::Finished {
                desk.ask(WorkshopRequest::Answer("half an answer\nPASS".into()));
            }
            desk.ask(WorkshopRequest::Answered(end));
            assert_eq!(desk.state.step, Step::Stuck, "{step:?}, {end:?}");
            assert_eq!(desk.paper(Paper::Problem).is_empty(), end == End::Stopped);
            desk.ask(WorkshopRequest::GoOn);
            assert_eq!(desk.state.step, step);
            assert_eq!(desk.questions, questions + 1);
            assert_eq!(desk.paper(Paper::Problem), "");
        }
    }
}

#[test]
fn a_try_that_says_nothing_about_the_program_costs_nothing() {
    let end: [fn(&mut Desk); 3] = [
        |desk| desk.trial(TrialEvent::Gone),
        |desk| desk.input(Input::TrialLost),
        |desk| desk.ask(WorkshopRequest::Stop),
    ];
    for end in end {
        let mut desk = Desk::running();
        end(&mut desk);
        assert_eq!(desk.at(), (Step::Stuck, 3));
        assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));
        desk.ask(WorkshopRequest::GoOn);
        assert_eq!(desk.at(), (Step::Trying, 3));
    }
    let mut desk = Desk::writing();
    desk.program(&program());
    desk.now = desk.workshop.deadline().unwrap();
    desk.input(Input::Nothing);
    assert_eq!(desk.at(), (Step::Stuck, 3));
    assert!(desk.paper(Paper::Problem).contains("could not be started"));
}

#[test]
fn the_driver_can_be_there_before_the_try() {
    let mut desk = Desk::writing();
    desk.answer(&program());
    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Failed("too early".into()));
    assert_eq!(desk.state.step, Step::Reviewing);
    desk.answer(PASS);
    assert_eq!(desk.workshop.deadline(), None);
    desk.trial(TrialEvent::Started);
    assert_eq!(desk.state.step, Step::Runs);
}

#[test]
fn a_driver_that_worked_can_fail_later() {
    let mut desk = Desk::running();
    desk.ask(WorkshopRequest::Works);
    desk.trial(TrialEvent::Failed("Line 9".into()));
    assert_eq!(desk.at(), (Step::Stuck, 3));
    assert!(desk.paper(Paper::Problem).contains("Line 9"));
    desk.ask(WorkshopRequest::GoOn);
    assert_eq!(desk.at(), (Step::Writing, 2));
    assert!(desk.question.contains("Line 9"));
}

#[test]
fn a_log_stays_short_and_calm() {
    let mut desk = Desk::running();
    let mut shown = 0;
    for round in 0..4000 {
        desk.now += Duration::from_millis(1);
        desk.papers.clear();
        desk.trial(TrialEvent::Log(format!("line {round}")));
        shown += desk.papers.len();
    }
    assert!((10..=17).contains(&shown), "{shown}");
    desk.now = desk.workshop.deadline().unwrap();
    desk.input(Input::Nothing);
    let log = desk.paper(Paper::Log);
    assert!(log.ends_with("line 3999\n") && log.starts_with("line "));
    assert!(log.len() <= 2 * LONGEST_LOG);
}

#[test]
fn numbers_without_a_source_are_shown() {
    let mut desk = Desk::writing();
    let program = EXAMPLE.replace("PAPER_EMPTY = 1 << 5", "PAPER_EMPTY = 0x1234");
    desk.program(&program);
    assert_eq!(desk.paper(Paper::Guesses), "0x1234");
    assert_eq!(
        desk.paper(Paper::Question),
        "Does the device do what it should?"
    );
}

#[test]
fn no_program_starts_before_the_reviewer_agrees() {
    let mut desk = Desk::writing();
    for left in [2, 1, 0] {
        desk.answer(&program());
        assert_eq!(desk.at(), (Step::Reviewing, left + 1));
        assert!(desk.question.contains("GET_PORT_STATUS") && desk.question.contains("FAIL"));
        assert_eq!(desk.paper(Paper::Review), "", "it was about the old one");
        desk.answer("It erases the device.\nFAIL");
        assert_eq!(desk.at(), (Step::Writing, left));
        assert!(desk.question.contains("It erases the device."));
    }
    desk.answer(&program());
    desk.answer("It still erases the device.\nFAIL");
    assert_eq!(desk.at(), (Step::Stuck, 0));

    desk.ask(WorkshopRequest::GoOn);
    assert!(desk.question.contains("It still erases the device."));
    desk.answer(&program());
    desk.answer("PASS or FAIL");
    assert_eq!(desk.at(), (Step::Stuck, 2));
    desk.ask(WorkshopRequest::GoOn);
    assert_eq!(desk.state.step, Step::Reviewing, "no way around it");
    desk.answer(PASS);
    assert_eq!(desk.state.step, Step::Trying);
    assert_eq!(desk.paper(Paper::Review), "Line 9 may be slow.");
}

#[test]
fn a_new_chat_sees_everything_again() {
    let mut desk = Desk::running();
    let papers = desk.papers.clone();
    desk.papers.clear();
    desk.state = WorkshopState::default();
    desk.input(Input::ChatConnected);
    assert_eq!(desk.state.step, Step::Runs);
    for (paper, text) in papers {
        assert_eq!(desk.paper(paper), text);
    }
    // The question was with the chat that is gone.
    desk.does_not_work("");
    desk.input(Input::ChatConnected);
    assert_eq!(desk.state.step, Step::Stuck);
}

#[test]
fn another_device_begins_anew() {
    let mut desk = Desk::running();
    let other = UsbDevice {
        product: 7,
        endpoints: vec![reader().endpoints[0]; 1000],
        ..reader()
    };
    desk.ask(WorkshopRequest::Begin(other));
    assert_eq!(
        (desk.state.step, desk.state.device.product),
        (Step::Guessing, 7)
    );
    assert_eq!(desk.state.device.endpoints.len(), MAX_ENDPOINTS);
    assert!(desk.papers.iter().all(|(_, text)| text.is_empty()));
    assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));
    desk.ask(WorkshopRequest::Begin(reader()));
    assert_eq!(desk.state.device.product, 7, "the question is still open");
}
