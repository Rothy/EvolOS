use super::*;
use evolos_protocol::FetchProblem;
use questions::{EXAMPLE, tests::reader};

const SECOND: Duration = Duration::from_secs(1);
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
        assert_eq!(desk.state.step, Step::Source);
        desk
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
        self.ask(WorkshopRequest::UseFile);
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

    fn described() -> Self {
        let mut desk = Desk::new();
        desk.stick("#define PAPER 0xA1\n");
        assert_eq!(desk.state.step, Step::Ready);
        desk.ask(WorkshopRequest::Describe);
        desk.answer("It reads cards.");
        assert_eq!(desk.state.step, Step::Description);
        desk
    }

    fn written(corrections: u8) -> Self {
        let mut desk = Desk::described();
        desk.ask(WorkshopRequest::Write { corrections });
        desk.answer(&program());
        assert_eq!(desk.state.step, Step::Program);
        desk
    }

    fn trying(corrections: u8) -> Self {
        let mut desk = Desk::written(corrections);
        desk.ask(WorkshopRequest::Try);
        desk.input(Input::TrialConnected);
        assert_eq!(desk.state.step, Step::Trying);
        desk
    }
}

fn program() -> String {
    format!("Here it is.\n```js\n{EXAMPLE}```")
}

#[test]
fn a_mistake_is_corrected_and_the_person_agrees_to_each_step() {
    let mut desk = Desk::described();
    desk.ask(WorkshopRequest::Write { corrections: 3 });
    assert_eq!(desk.state.step, Step::Writing);
    desk.answer(MISTAKE);
    assert_eq!(
        (desk.state.step, desk.state.corrections),
        (Step::Writing, 2)
    );
    assert!(desk.question.contains("EvolOS cannot run the program"));
    desk.answer(&program());
    assert_eq!(desk.state.step, Step::Program);
    assert_eq!(desk.paper(Paper::Program), EXAMPLE.trim());
    assert_eq!(desk.paper(Paper::Problem), "");

    desk.ask(WorkshopRequest::Try);
    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Log("status 0x40".into()));
    desk.trial(TrialEvent::Failed("Line 3: no".into()));
    assert_eq!(
        (desk.state.step, desk.state.corrections),
        (Step::Writing, 1)
    );
    assert!(desk.question.contains("status 0x40") && desk.question.contains("Line 3: no"));
    assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));

    desk.answer(&program());
    assert_eq!(desk.state.step, Step::Program, "each version needs a yes");
    desk.ask(WorkshopRequest::Try);
    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Started);
    assert_eq!(desk.state.step, Step::Trying, "only a person can say it");
    desk.ask(WorkshopRequest::Works);
    assert_eq!(desk.state.step, Step::Works);
    assert!(desk.others.is_empty(), "the driver goes on");
}

#[test]
fn nothing_happens_without_the_step_before() {
    for request in [
        WorkshopRequest::Load,
        WorkshopRequest::Describe,
        WorkshopRequest::Write { corrections: 9 },
        WorkshopRequest::Try,
        WorkshopRequest::Works,
        WorkshopRequest::DoesNotWork,
        WorkshopRequest::More { corrections: 9 },
        WorkshopRequest::Stop,
        WorkshopRequest::Answer("a".into()),
        WorkshopRequest::Answered(End::Finished),
    ] {
        let mut desk = Desk::new();
        desk.ask(request.clone());
        assert_eq!(desk.state.step, Step::Source, "{request:?}");
        assert!(desk.others.is_empty() && desk.questions == 0);
        let mut empty = Workshop::default();
        empty.handle(Input::Chat(request), SECOND);
        assert_eq!(empty.state.step, Step::Empty);
    }
}

#[test]
fn files_come_from_freebsd_after_a_yes() {
    let mut desk = Desk::new();
    desk.ask(WorkshopRequest::Find);
    desk.answer("sys/dev/usb/serial/a.c\nsys/dev/usb/serial/b.h");
    assert_eq!(desk.state.step, Step::Found);
    assert!(desk.others.is_empty(), "nothing is loaded yet");
    desk.ask(WorkshopRequest::Load);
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
    assert_eq!(desk.state.step, Step::Ready);
    assert_eq!(desk.paper(Paper::Files), "sys/dev/usb/serial/a.c");
    desk.ask(WorkshopRequest::Describe);
    assert!(desk.question.contains("0x4711"));
}

#[test]
fn a_file_can_be_too_long_or_not_there() {
    let mut desk = Desk::new();
    desk.ask(WorkshopRequest::Find);
    desk.answer("sys/dev/a.c sys/dev/b.c");
    desk.ask(WorkshopRequest::Load);
    let line = b"#define NOTHING 0\n";
    for _ in 0..70 {
        let data = line.repeat(60);
        desk.input(Input::Fetcher(FetchEvent::Data { id: 1, data }));
    }
    assert_eq!(desk.state.step, Step::Ready);
    assert!(desk.state.source as usize <= MAX_SOURCE);
    assert!(
        desk.paper(Paper::Files)
            .starts_with("sys/dev/a.c, only the first 6")
    );
    assert_eq!(desk.others.pop(), Some(Output::Fetcher(FetchRequest::Stop)));

    for problem in [FetchProblem::Refused(404), FetchProblem::Offline] {
        let mut desk = Desk::new();
        desk.ask(WorkshopRequest::Find);
        desk.answer("sys/dev/a.c");
        desk.ask(WorkshopRequest::Load);
        desk.input(Input::Fetcher(FetchEvent::Failed { id: 1, problem }));
        assert_eq!(desk.state.step, Step::Found);
        assert!(
            desk.paper(Paper::Problem)
                .starts_with("sys/dev/a.c was not loaded.")
        );
        desk.ask(WorkshopRequest::Load);
        desk.input(Input::FetcherLost);
        assert_eq!(desk.state.step, Step::Found);
        desk.ask(WorkshopRequest::Load);
        desk.ask(WorkshopRequest::Stop);
        assert_eq!(desk.state.step, Step::Found);
        // What the old download still says does not matter.
        desk.ask(WorkshopRequest::Load);
        let data = b"old".to_vec();
        desk.input(Input::Fetcher(FetchEvent::Data { id: 3, data }));
        desk.input(Input::Fetcher(FetchEvent::Done { id: 3 }));
        assert_eq!(desk.state.step, Step::Loading);
    }
}

#[test]
fn a_bad_file_on_the_stick_is_no_source() {
    for event in [
        SourceEvent::Missing,
        SourceEvent::TooLong,
        SourceEvent::Unreadable,
        SourceEvent::Part {
            text: " \n".into(),
            last: true,
        },
        SourceEvent::Part {
            text: "// SPDX-License-Identifier: GPL-2.0-only\n".into(),
            last: true,
        },
    ] {
        let mut desk = Desk::new();
        desk.ask(WorkshopRequest::UseFile);
        desk.input(Input::Storage(event.clone()));
        assert_eq!(desk.state.step, Step::Source, "{event:?}");
        assert!(
            desk.paper(Paper::Problem)
                .starts_with("SOURCE.TXT on the stick was not used.")
        );
        assert_eq!(desk.state.source, 0);
        desk.ask(WorkshopRequest::UseFile);
        desk.input(Input::StorageLost);
        assert_eq!(desk.state.step, Step::Source);
    }
    let mut desk = Desk::new();
    desk.stick(&"a".repeat(MAX_SOURCE + 1));
    assert_eq!((desk.state.step, desk.state.source), (Step::Source, 0));
}

#[test]
fn corrections_run_out_and_a_person_can_allow_more() {
    let mut desk = Desk::described();
    desk.ask(WorkshopRequest::Write { corrections: 1 });
    desk.answer(MISTAKE);
    desk.answer(MISTAKE);
    assert_eq!((desk.state.step, desk.state.corrections), (Step::Stuck, 0));
    assert_eq!(desk.questions, 3, "description, program and one correction");
    assert!(!desk.paper(Paper::Problem).is_empty() && !desk.paper(Paper::Program).is_empty());
    desk.ask(WorkshopRequest::Try);
    assert_eq!(desk.state.step, Step::Stuck, "a wrong program never runs");
    desk.ask(WorkshopRequest::More { corrections: 200 });
    assert_eq!(desk.state.corrections, MAX_CORRECTIONS - 1);
    assert!(desk.question.contains("cannot run the program"));
    desk.ask(WorkshopRequest::Answered(End::Interrupted));
    assert_eq!(
        (desk.state.step, desk.state.corrections),
        (Step::Stuck, MAX_CORRECTIONS)
    );
}

#[test]
fn an_answer_can_break_off_in_each_step() {
    for end in [End::Stopped, End::TooLong, End::Interrupted, End::Unable] {
        let mut desk = Desk::new();
        desk.ask(WorkshopRequest::Find);
        desk.ask(WorkshopRequest::Answered(end));
        assert_eq!(desk.state.step, Step::Source);
        assert_eq!(desk.paper(Paper::Problem).is_empty(), end == End::Stopped);
        desk.stick("text");
        desk.ask(WorkshopRequest::Describe);
        desk.ask(WorkshopRequest::Answered(end));
        assert_eq!(desk.state.step, Step::Ready);
        let mut desk = Desk::described();
        desk.ask(WorkshopRequest::Write { corrections: 1 });
        desk.ask(WorkshopRequest::Answer("half a program".into()));
        desk.ask(WorkshopRequest::Answered(end));
        assert_eq!(desk.state.step, Step::Description);
        assert_eq!(desk.paper(Paper::Program), "");
    }
}

#[test]
fn a_person_can_disagree() {
    let mut desk = Desk::written(2);
    desk.ask(WorkshopRequest::DoesNotWork);
    assert_eq!(
        (desk.state.step, desk.state.corrections),
        (Step::Writing, 1)
    );
    assert!(desk.question.contains("does not agree"));
    let mut desk = Desk::trying(1);
    desk.ask(WorkshopRequest::DoesNotWork);
    assert_eq!(
        (desk.state.step, desk.state.corrections),
        (Step::Writing, 0)
    );
    assert!(desk.question.contains("the person says"));
    assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));
    let mut desk = Desk::trying(0);
    desk.trial(TrialEvent::NoDevice);
    assert_eq!(desk.state.step, Step::Stuck);
}

#[test]
fn a_try_that_says_nothing_about_the_program_costs_nothing() {
    let end: [fn(&mut Desk); 3] = [
        |desk| desk.trial(TrialEvent::Gone),
        |desk| desk.input(Input::TrialLost),
        |desk| desk.ask(WorkshopRequest::Stop),
    ];
    for end in end {
        let mut desk = Desk::trying(3);
        end(&mut desk);
        assert_eq!(
            (desk.state.step, desk.state.corrections),
            (Step::Program, 3)
        );
        assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));
        desk.ask(WorkshopRequest::Try);
        assert_eq!(desk.state.step, Step::Trying);
    }
    let mut desk = Desk::written(3);
    desk.ask(WorkshopRequest::Try);
    desk.now = desk.workshop.deadline().unwrap();
    desk.input(Input::Nothing);
    assert_eq!(
        (desk.state.step, desk.state.corrections),
        (Step::Program, 3)
    );
    assert!(desk.paper(Paper::Problem).contains("could not be started"));
}

#[test]
fn the_driver_can_be_there_before_the_try() {
    let mut desk = Desk::written(1);
    desk.input(Input::TrialConnected);
    desk.trial(TrialEvent::Failed("too early".into()));
    assert_eq!(desk.state.step, Step::Program);
    desk.ask(WorkshopRequest::Try);
    assert_eq!(desk.workshop.deadline(), None);
    desk.trial(TrialEvent::Started);
    assert_eq!(desk.state.step, Step::Trying);
}

#[test]
fn a_driver_that_worked_can_fail_later() {
    let mut desk = Desk::trying(3);
    desk.ask(WorkshopRequest::Works);
    desk.trial(TrialEvent::Failed("Line 9".into()));
    assert_eq!(
        (desk.state.step, desk.state.corrections),
        (Step::Program, 3)
    );
    assert!(desk.paper(Paper::Problem).contains("Line 9"));
    desk.ask(WorkshopRequest::DoesNotWork);
    assert!(desk.question.contains("Line 9"));
}

#[test]
fn a_log_stays_short_and_calm() {
    let mut desk = Desk::trying(1);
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
    let mut desk = Desk::described();
    desk.ask(WorkshopRequest::Write { corrections: 0 });
    let program = EXAMPLE.replace("PAPER_EMPTY = 1 << 5", "PAPER_EMPTY = 0x1234");
    desk.answer(&program);
    assert_eq!(desk.state.step, Step::Program);
    assert_eq!(desk.paper(Paper::Guesses), "0x1234");
}

#[test]
fn a_new_chat_sees_everything_again() {
    let mut desk = Desk::trying(2);
    let papers = desk.papers.clone();
    desk.papers.clear();
    desk.state = WorkshopState::default();
    desk.input(Input::ChatConnected);
    assert_eq!(desk.state.step, Step::Trying);
    for (paper, text) in papers {
        assert_eq!(desk.paper(paper), text);
    }
    // The question was with the chat that is gone.
    desk.ask(WorkshopRequest::DoesNotWork);
    desk.input(Input::ChatConnected);
    assert_eq!((desk.state.step, desk.state.corrections), (Step::Stuck, 2));
}

#[test]
fn another_device_begins_anew() {
    let mut desk = Desk::trying(2);
    let other = UsbDevice {
        product: 7,
        endpoints: vec![reader().endpoints[0]; 1000],
        ..reader()
    };
    desk.ask(WorkshopRequest::Begin(other));
    assert_eq!(
        (desk.state.step, desk.state.device.product),
        (Step::Source, 7)
    );
    assert_eq!(desk.state.device.endpoints.len(), MAX_ENDPOINTS);
    assert!(desk.papers.iter().all(|(_, text)| text.is_empty()));
    assert_eq!(desk.others.pop(), Some(Output::ForgetTrial));
    desk.ask(WorkshopRequest::Find);
    desk.ask(WorkshopRequest::Begin(reader()));
    assert_eq!(desk.state.step, Step::Finding, "the question is still open");
}
