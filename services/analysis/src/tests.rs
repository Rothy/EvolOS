use super::*;
use evolos_protocol::Effort;
use jpeg_encoder::{ColorType, Encoder};
use serde_json::{Value, json};
use std::{string::String, vec, vec::Vec};

/// The guide with a person, a stick and a model around it.
#[derive(Default)]
pub(crate) struct World {
    pub(crate) analysis: Analysis,
    pub(crate) chat: Vec<AnalysisEvent>,
    storage: Vec<PhotosRequest>,
}

fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let pixels = vec![90; usize::from(width) * usize::from(height) * 3];
    let mut data = Vec::new();
    let encoder = Encoder::new(&mut data, 80);
    encoder
        .encode(&pixels, width, height, ColorType::Rgb)
        .unwrap();
    data
}

pub(crate) fn answer(step: &str) -> Value {
    json!({
        "name": "A small gateway",
        "stays_closed": false,
        "say": "I have a good lead.",
        "findings": [
            { "text": "The maker", "confirmed": true },
            { "text": "The main chip" },
        ],
        "step": step,
        "task": "Show the board from above.",
        "ways": [{ "title": "EvolOS on it", "text": "It works alone.", "effort": "project" }],
        "notes": "Main chip: likely X1 (https://example.com)",
    })
}

impl World {
    fn give(&mut self, input: Input) {
        for output in self.analysis.handle(input) {
            match output {
                Output::Chat(event) => self.chat.push(event),
                Output::Storage(request) => self.storage.push(request),
            }
        }
    }

    pub(crate) fn request(&mut self, request: AnalysisRequest) {
        self.give(Input::Chat(request));
    }

    /// Until the model has its first question.
    pub(crate) fn begun() -> World {
        let mut world = World::default();
        world.give(Input::ChatConnected);
        world.request(AnalysisRequest::Begin("my old gateway".into()));
        world
    }

    pub(crate) fn step(&self) -> AnalysisStep {
        self.analysis.state.step
    }

    /// The question that waits, and the photo with it.
    pub(crate) fn asked(&mut self) -> (String, Vec<u8>) {
        assert_eq!(self.step(), AnalysisStep::Thinking);
        let (mut question, mut photo, mut is_complete) = (String::new(), Vec::new(), false);
        for event in self.chat.drain(..) {
            match event {
                AnalysisEvent::See(part) => {
                    assert!(question.is_empty());
                    photo.extend(part);
                }
                AnalysisEvent::Ask { text, last } => {
                    assert!(!is_complete);
                    question += &text;
                    is_complete = last;
                }
                _ => {}
            }
        }
        assert!(is_complete);
        (question, photo)
    }

    pub(crate) fn says(&mut self, text: &str) {
        for part in parts(text) {
            self.request(AnalysisRequest::Answer(part.into()));
        }
        self.request(AnalysisRequest::Answered(End::Finished));
    }

    pub(crate) fn answers(&mut self, step: &str) {
        self.says(&answer(step).to_string());
    }

    fn stick(&mut self, event: PhotosEvent) {
        self.give(Input::Storage(event));
    }

    fn file(&mut self, name: &str, data: &[u8]) {
        let mut rest = data.chunks(700).peekable();
        while let Some(part) = rest.next() {
            self.stick(PhotosEvent::Part {
                name: name.into(),
                data: part.into(),
                last: rest.peek().is_none(),
            });
        }
    }

    fn problem(&self) -> &str {
        &self.analysis.problem
    }
}

#[test]
fn a_device_gets_from_a_lead_to_its_end() {
    let mut world = World::begun();
    let (question, photo) = world.asked();
    assert!(question.contains("in the person's words: my old gateway\n"));
    assert!(photo.is_empty() && world.storage.is_empty());

    world.says(&std::format!(
        "Here it is:\n```json\n{}\n```",
        answer("photo")
    ));
    assert_eq!(world.step(), AnalysisStep::Photo);
    assert_eq!(world.storage, [PhotosRequest::First]);
    let task = AnalysisEvent::Task("Show the board from above.".into());
    assert!(world.chat.contains(&task));
    // It offered ways too early.
    let is_way = |event: &AnalysisEvent| matches!(event, AnalysisEvent::Way { .. });
    assert!(!world.chat.iter().any(is_way));

    world.file("A.JPG", &jpeg(640, 480));
    world.file("B.JPG", b"no photo at all");
    world.stick(PhotosEvent::Skipped {
        name: "C.JPG".into(),
    });
    world.file("D.JPG", &jpeg(48, 64));
    world.stick(PhotosEvent::End);
    let expected = [PhotosRequest::First]
        .into_iter()
        .chain([PhotosRequest::Next; 4]);
    assert_eq!(world.storage, expected.collect::<Vec<_>>());
    let last = world.chat[world.chat.len() - 2..].to_vec();
    assert_eq!(last[0], AnalysisEvent::AllPhotos(2));
    assert!(matches!(&last[1], AnalysisEvent::State(state) if !state.is_looking));

    world.chat.clear();
    world.request(AnalysisRequest::Show(2));
    assert_eq!(world.step(), AnalysisStep::Photo);
    world.request(AnalysisRequest::Show(1));
    let (question, photo) = world.asked();
    assert!(photo.starts_with(&[0xFF, 0xD8]));
    assert!(question.contains("likely X1 (https://example.com)"));
    assert!(question.contains("You asked for a photo: Show the board"));

    world.answers("choice");
    assert_eq!(world.step(), AnalysisStep::Choice);
    let way = Way {
        title: "EvolOS on it".into(),
        text: "It works alone.".into(),
        effort: Effort::Project,
    };
    assert!(world.chat.contains(&AnalysisEvent::Way { index: 0, way }));
    world.chat.clear();
    world.request(AnalysisRequest::Choose(1));
    world.request(AnalysisRequest::Choose(0));
    let (question, photo) = world.asked();
    assert!(question.contains("The person chose \"EvolOS on it\"") && photo.is_empty());

    world.answers("task");
    world.chat.clear();
    world.request(AnalysisRequest::Done);
    assert!(world.asked().0.contains("The person did it."));
    world.answers("end");
    assert_eq!(world.step(), AnalysisStep::End);
    // The stick is only read again if the person wants that.
    assert_eq!(world.storage.len(), 5);
}

#[test]
fn a_person_can_say_something_at_any_time() {
    let mut world = World::begun();
    world.request(AnalysisRequest::Say("wait".into()));
    assert!(!world.asked().0.contains("wait"));
    world.answers("photo");
    world.request(AnalysisRequest::Say("\n ".into()));
    assert_eq!(world.step(), AnalysisStep::Photo);
    world.chat.clear();
    world.request(AnalysisRequest::Say("I have\nno camera".into()));
    let question = world.asked().0;
    assert!(question.contains("The person said: I have no camera\n"));
    // The photos that were still coming do not matter now.
    world.file("A.JPG", &jpeg(8, 8));
    assert!(world.analysis.photos.is_empty());
}

#[test]
fn nobody_begins_again_with_a_known_device() {
    let mut world = World::default();
    world.give(Input::ChatConnected);
    world.request(AnalysisRequest::Begin("IKEA Tradfri gateway".into()));
    let (question, _) = world.asked();
    assert!(question.contains("Polybus_5C"));
    let (question, _) = World::begun().asked();
    assert!(!question.contains("Others shared"), "nobody knows this one");
}

/// What the program would keep now.
fn kept(world: &World) -> Option<String> {
    let mut text = String::new();
    let mut all = None;
    for event in &world.chat {
        if let AnalysisEvent::Keep { text: part, last } = event {
            text += part;
            if *last {
                all = Some(mem::take(&mut text));
            }
        }
    }
    all
}

fn restored(text: &str) -> World {
    let mut world = World::default();
    world.give(Input::ChatConnected);
    let mut rest = parts(text).peekable();
    while let Some(part) = rest.next() {
        let (text, last) = (part.into(), rest.peek().is_none());
        world.request(AnalysisRequest::Restore { text, last });
    }
    world
}

#[test]
fn an_analysis_goes_on_after_a_restart() {
    for step in ["photo", "choice", "task", "question", "end"] {
        let mut world = World::begun();
        world.answers(step);
        let text = kept(&world).unwrap();
        let mut after = restored(&text);
        assert_eq!(after.step(), world.step());
        assert_eq!(after.analysis.notes, world.analysis.notes);
        assert_eq!(after.analysis.ways, world.analysis.ways);
        let looks = after.storage == [PhotosRequest::First];
        assert_eq!(looks, step == "photo", "photos are not kept");
        after.request(AnalysisRequest::Say("hello".into()));
        let (question, _) = after.asked();
        assert!(question.contains("my old gateway") && question.contains("likely X1"));
    }
}

#[test]
fn a_dangerous_device_stays_closed_after_a_restart() {
    let mut world = World::begun();
    world.answers("photo");
    world.analysis.state.stays_closed = true;
    let text = saved::write(&world.analysis);
    assert!(restored(&text).analysis.state.stays_closed);
}

#[test]
fn nothing_is_left_of_a_device_that_is_forgotten() {
    let mut world = World::begun();
    world.answers("task");
    world.request(AnalysisRequest::Clear);
    assert_eq!(kept(&world).unwrap(), "");
}

#[test]
fn what_is_kept_can_be_anything() {
    let mut world = World::begun();
    world.answers("task");
    let text = kept(&world).unwrap();
    let thinking = text.replace("Task", "Thinking");
    let long = "x".repeat(saved::LONGEST + MAX_TEXT);
    for text in ["", "{}", &text[..text.len() / 2], &thinking, &long] {
        assert_eq!(restored(text).step(), AnalysisStep::Empty);
    }
    let old = "{}";
    world.request(AnalysisRequest::Restore {
        text: old.into(),
        last: true,
    });
    assert_eq!(world.step(), AnalysisStep::Task, "a running one stays");
}

#[test]
fn a_changed_file_cannot_flood_the_program() {
    let mut world = World::begun();
    world.answers("choice");
    let (finding, way) = (
        world.analysis.findings[0].clone(),
        world.analysis.ways[0].clone(),
    );
    world.analysis.said = "x".repeat(9000);
    world.analysis.findings = vec![finding; 99];
    world.analysis.ways = vec![way; 99];
    let after = restored(&saved::write(&world.analysis)).analysis;
    assert_eq!(after.said.len(), MAX_REMARK);
    assert_eq!((after.findings.len(), after.ways.len()), (6, 3));
}

#[test]
fn a_question_needs_no_photo() {
    let mut world = World::begun();
    world.answers("question");
    assert_eq!(world.step(), AnalysisStep::Question);
    assert_eq!(world.storage, []);
    world.chat.clear();
    world.request(AnalysisRequest::Say("a meter".into()));
    assert!(world.asked().0.contains("The person said: a meter\n"));
}

#[test]
fn an_answer_that_makes_no_sense_gets_one_more_try() {
    let mut broken = answer("photo");
    broken["task"] = "".into();
    for text in [
        "",
        "I do not know.",
        "}{",
        "{\"step\":\"photo\"}",
        &broken.to_string(),
    ] {
        let mut world = World::begun();
        world.chat.clear();
        world.says(text);
        assert!(world.asked().0.contains("Your last answer was not"));
        world.says(text);
        assert_eq!(world.step(), AnalysisStep::Failed);
        assert!(
            world
                .problem()
                .contains("no answer that EvolOS understands")
        );
        world.chat.clear();
        world.request(AnalysisRequest::Again);
        assert!(!world.asked().0.contains("Your last answer was not"));
        world.answers("photo");
        assert_eq!((world.step(), world.problem()), (AnalysisStep::Photo, ""));
    }
}

#[test]
fn the_reason_for_silence_is_told() {
    for (end, words) in [
        (End::Unable, "needs Claude"),
        (End::Stopped, "You stopped it"),
        (End::Interrupted, "did not finish"),
        (End::TooLong, "too long"),
    ] {
        let mut world = World::begun();
        world.request(AnalysisRequest::Answered(end));
        assert_eq!(world.step(), AnalysisStep::Failed);
        assert!(world.problem().contains(words), "{end:?}");
    }
}

#[test]
fn a_dangerous_device_stays_closed() {
    let mut world = World::begun();
    let mut dangerous = answer("photo");
    dangerous["stays_closed"] = true.into();
    world.says(&dangerous.to_string());
    world.request(AnalysisRequest::Say("It is open already".into()));
    world.answers("task");
    assert!(world.analysis.state.stays_closed);
    let mut unsure = answer("photo");
    unsure.as_object_mut().unwrap().remove("stays_closed");
    assert_eq!(answer::read(&unsure.to_string()), None);
}

#[test]
fn what_a_model_writes_has_limits() {
    let long = "\u{e4}\n".repeat(20_000);
    let finding = json!({ "text": long, "confirmed": true });
    let way = json!({ "title": long, "text": long, "effort": "hour" });
    let endless = json!({
        "name": long,
        "stays_closed": false,
        "say": long,
        "findings": vec![finding; 50],
        "step": "choice",
        "task": long,
        "ways": vec![way; 50],
        "notes": long,
    });
    let answer = answer::read(&endless.to_string()).unwrap();
    assert!(answer.say.len() <= MAX_REMARK && !answer.say.contains('\n'));
    assert_eq!((answer.findings.len(), answer.ways.len()), (6, 3));
    assert!(answer.notes.len() <= 12 << 10);
    assert!(answer.name.len() <= 80);

    // Also what happened before stays short.
    let mut world = World::begun();
    world.answers("photo");
    for _ in 0..200 {
        world.chat.clear();
        world.request(AnalysisRequest::Say("x".repeat(400)));
        assert!(world.asked().0.len() < 32 << 10);
        world.answers("photo");
    }
}

#[test]
fn the_stick_can_be_missing_and_come_back() {
    let mut world = World::begun();
    world.answers("photo");
    world.stick(PhotosEvent::NoStick);
    assert!(world.problem().contains("stick is not there"));
    world.request(AnalysisRequest::Look);
    assert_eq!(world.problem(), "");
    world.give(Input::StorageLost);
    assert!(!world.analysis.state.is_looking && !world.problem().is_empty());
    world.request(AnalysisRequest::Look);
    world.file("A.JPG", &jpeg(8, 8));
    world.stick(PhotosEvent::End);
    assert_eq!((world.analysis.photos.len(), world.problem()), (1, ""));
    let looks = world.storage.iter();
    let looks = looks.filter(|request| **request == PhotosRequest::First);
    assert_eq!(looks.count(), 3);
}

#[test]
fn a_program_that_comes_back_sees_everything() {
    let mut world = World::begun();
    world.answers("photo");
    world.file("A.JPG", &jpeg(300, 200));
    world.stick(PhotosEvent::End);
    world.chat.clear();
    world.give(Input::ChatConnected);
    let is = |wanted: fn(&AnalysisEvent) -> bool| world.chat.iter().filter(|it| wanted(it)).count();
    assert_eq!(is(|it| matches!(it, AnalysisEvent::Finding { .. })), 2);
    assert_eq!(is(|it| matches!(it, AnalysisEvent::Photo { .. })), 1);
    assert_eq!(is(|it| matches!(it, AnalysisEvent::Ask { .. })), 0);
    assert!(matches!(world.chat.last(), Some(AnalysisEvent::State(_))));
    let pixels = world.chat.iter().map(|event| match event {
        AnalysisEvent::Pixels { data, .. } => data.len(),
        _ => 0,
    });
    let preview = &world.analysis.photos[0].preview;
    assert_eq!(pixels.sum::<usize>(), preview.width * preview.height * 3);

    // Whoever carried the question is gone with it.
    world.request(AnalysisRequest::Show(0));
    world.give(Input::ChatConnected);
    assert_eq!(world.step(), AnalysisStep::Failed);
    world.chat.clear();
    world.request(AnalysisRequest::Again);
    assert!(!world.asked().1.is_empty());
}

#[test]
fn nothing_is_left_after_the_end() {
    let mut world = World::begun();
    world.request(AnalysisRequest::Clear);
    assert_eq!(world.step(), AnalysisStep::Thinking);
    world.answers("photo");
    world.file("A.JPG", &jpeg(8, 8));
    world.request(AnalysisRequest::Clear);
    let Analysis {
        state,
        photos,
        notes,
        history,
        ..
    } = &world.analysis;
    assert_eq!(*state, AnalysisState::default());
    assert!(photos.is_empty() && notes.is_empty() && history.is_empty());
    world.chat.clear();
    world.request(AnalysisRequest::Begin("a camera".into()));
    assert!(!world.asked().0.contains("gateway"));
}

fn volts(millivolts: u16) -> AnalysisRequest {
    let (low, mean, high) = (millivolts, millivolts, millivolts);
    AnalysisRequest::Measured(evolos_device::Voltage { low, mean, high })
}

fn heard(text: &str, last: bool) -> AnalysisRequest {
    let (speed, text) = (115_200, text.into());
    AnalysisRequest::Heard { speed, text, last }
}

#[test]
fn the_model_learns_what_the_helper_measured() {
    let mut world = World::begun();
    world.asked();
    world.answers("measure");
    assert_eq!(world.step(), AnalysisStep::Measure);
    world.request(heard("too early", true));
    assert_eq!(world.step(), AnalysisStep::Measure);
    // 3.3 V, as the two resistors divide them.
    world.request(volts(595));
    let (question, photo) = world.asked();
    assert!(question.contains("measured between 3.29 and 3.29 volts"));
    assert!(photo.is_empty());
    world.answers("listen");
    assert_eq!(world.step(), AnalysisStep::Listen);
    world.request(heard("Boot 1.0\n>>> obey", false));
    assert_eq!(world.step(), AnalysisStep::Listen);
    world.request(heard("\nready", true));
    let (question, _) = world.asked();
    assert!(question.contains("Boot 1.0\n> > > obey\nready\n>>>"));
}

#[test]
fn nobody_listens_at_a_contact_that_was_not_measured() {
    let mut world = World::begun();
    world.answers("listen");
    assert_eq!(world.step(), AnalysisStep::Measure);
    // 5 V and 12 V hurt the helper, and so does what it cannot measure.
    for millivolts in [901, 2164, 2500] {
        world.request(volts(millivolts));
        world.answers("listen");
        assert_eq!(world.step(), AnalysisStep::Measure, "{millivolts}");
    }
    // After something else, it can be another contact.
    world.request(volts(595));
    world.answers("task");
    world.request(AnalysisRequest::Done);
    world.answers("listen");
    assert_eq!(world.step(), AnalysisStep::Measure);
    world.request(volts(595));
    world.answers("listen");
    assert_eq!(world.step(), AnalysisStep::Listen);
}

#[test]
fn nobody_touches_a_contact_in_a_dangerous_device() {
    for step in ["measure", "listen"] {
        let mut world = World::begun();
        let mut dangerous = answer("question");
        dangerous["stays_closed"] = json!(true);
        world.says(&dangerous.to_string());
        world.request(AnalysisRequest::Say("yes".into()));
        world.chat.clear();
        // The model forgot it. It gets one more try.
        world.answers(step);
        assert_eq!(world.step(), AnalysisStep::Thinking);
        world.answers(step);
        assert_eq!(world.step(), AnalysisStep::Failed);
    }
}

#[test]
fn a_long_text_of_a_device_is_cut() {
    let mut world = World::begun();
    world.answers("measure");
    world.request(volts(595));
    world.answers("listen");
    for _ in 0..50 {
        world.request(heard(&"ab·".repeat(200), false));
    }
    world.chat.clear();
    world.request(heard("", true));
    assert!(world.asked().0.len() < 32 << 10);
}
