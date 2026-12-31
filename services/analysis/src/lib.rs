//! Leads from an old device to what it can become. It reaches no device and no
//! network and asks no model itself: others do that after the person agreed.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod answer;
mod helper;
mod known;
pub mod photo;
mod question;
mod saved;
#[cfg(test)]
mod tests;
mod usb;

use alloc::{format, string::String, vec::Vec};
use core::mem;
use evolos_protocol::{
    AnalysisEvent, AnalysisRequest, AnalysisState, AnalysisStep, End, Finding, MAX_PHOTO_FILE,
    MAX_PHOTOS, MAX_REMARK, MAX_TEXT, PhotosEvent, PhotosRequest, Way, parts,
};

use photo::{Photo, Pixels};
use question::{Known, question};

const LONGEST_ANSWER: usize = 48 << 10;

pub enum Input {
    ChatConnected,
    Chat(AnalysisRequest),
    StorageLost,
    Storage(PhotosEvent),
}

#[derive(Debug, PartialEq)]
pub enum Output {
    Chat(AnalysisEvent),
    Storage(PhotosRequest),
}

struct Stored {
    name: String,
    jpeg: Vec<u8>,
    preview: Pixels,
}

#[derive(Default)]
pub struct Analysis {
    outputs: Vec<Output>,
    state: AnalysisState,
    /// The last state that the chat knows.
    told: Option<AnalysisState>,
    /// What the person calls the device.
    wish: String,
    said: String,
    task: String,
    findings: Vec<Finding>,
    ways: Vec<Way>,
    notes: String,
    problem: String,
    history: Vec<String>,
    photos: Vec<Stored>,
    /// The person was asked for a photo and the stick was looked at for it.
    has_looked: bool,
    /// The photo that is being read from the stick.
    file: Vec<u8>,
    /// The photo that goes with the last question.
    shown: Option<usize>,
    answer: String,
    /// What the program kept, until all of it is here.
    arriving: String,
    /// What the helper heard, until all of it is here.
    heard: String,
    /// The last contact that was measured takes the wire for listening.
    can_listen: bool,
    /// The model already got a second chance to write in the right form.
    was_unreadable: bool,
}

impl Analysis {
    pub fn handle(&mut self, input: Input) -> Vec<Output> {
        match input {
            Input::ChatConnected => self.chat_connected(),
            Input::Chat(request) => self.request(request),
            Input::StorageLost if self.state.is_looking => self.looked("The stick did not answer."),
            Input::Storage(event) if self.state.is_looking => self.read_stick(event),
            Input::StorageLost | Input::Storage(_) => {}
        }
        if self.told.as_ref() != Some(&self.state) {
            self.told = Some(self.state.clone());
            self.tell(AnalysisEvent::State(self.state.clone()));
        }
        mem::take(&mut self.outputs)
    }

    // What the chat sees.

    fn tell(&mut self, event: AnalysisEvent) {
        self.outputs.push(Output::Chat(event));
    }

    fn chat_connected(&mut self) {
        if self.state.step == AnalysisStep::Thinking {
            // Whoever carried the question is gone.
            self.answered(End::Interrupted);
        }
        self.outputs.clear();
        self.tell_answer();
        self.tell(AnalysisEvent::Problem(self.problem.clone()));
        for index in 0..self.photos.len() {
            self.tell_photo(index);
        }
        if !self.state.is_looking {
            self.tell(AnalysisEvent::AllPhotos(self.photos.len() as u8));
        }
        self.told = None;
    }

    fn tell_answer(&mut self) {
        self.tell(AnalysisEvent::Said(self.said.clone()));
        self.tell(AnalysisEvent::Task(self.task.clone()));
        for (index, finding) in self.findings.clone().into_iter().enumerate() {
            let index = index as u8;
            self.tell(AnalysisEvent::Finding { index, finding });
        }
        for (index, way) in self.ways.clone().into_iter().enumerate() {
            let index = index as u8;
            self.tell(AnalysisEvent::Way { index, way });
        }
        for (index, part) in parts(&self.notes.clone()).enumerate() {
            self.tell(AnalysisEvent::Notes {
                text: part.into(),
                first: index == 0,
            });
        }
    }

    fn tell_photo(&mut self, index: usize) {
        let Some(photo) = self.photos.get(index) else {
            return;
        };
        let Pixels {
            width,
            height,
            data,
        } = &photo.preview;
        let index = index as u8;
        let head = AnalysisEvent::Photo {
            index,
            name: photo.name.clone(),
            width: *width as u16,
            height: *height as u16,
        };
        let pixels = data.chunks(MAX_TEXT).map(|part| AnalysisEvent::Pixels {
            index,
            data: part.into(),
        });
        let events = [head].into_iter().chain(pixels);
        self.outputs.extend(events.map(Output::Chat));
    }

    fn put_problem(&mut self, problem: &str) {
        if self.problem != problem {
            self.problem = problem.into();
            self.tell(AnalysisEvent::Problem(problem.into()));
        }
    }

    // The steps.

    fn request(&mut self, request: AnalysisRequest) {
        use AnalysisStep as Step;
        let step = self.state.step;
        match request {
            AnalysisRequest::Begin(wish) if step == Step::Empty => self.begin(&wish),
            AnalysisRequest::Look if step == Step::Photo && !self.state.is_looking => self.look(),
            AnalysisRequest::Show(index) if step == Step::Photo => {
                let index = usize::from(index);
                if index < self.photos.len() {
                    self.shown = Some(index);
                    let line = format!(
                        "You asked for a photo: {}\nThe person showed one.",
                        self.task
                    );
                    self.ask(line);
                }
            }
            AnalysisRequest::Say(text) if step != Step::Empty && step != Step::Thinking => {
                let text = answer::line(&text, MAX_REMARK);
                if !text.is_empty() {
                    self.shown = None;
                    let line = match self.task.as_str() {
                        "" => format!("The person said: {text}"),
                        task => format!("You asked: {task}\nThe person said: {text}"),
                    };
                    self.ask(line);
                }
            }
            AnalysisRequest::Choose(index) if step == Step::Choice => {
                if let Some(way) = self.ways.get(usize::from(index)) {
                    let line = format!(
                        "You offered ways. The person chose \"{}\": {}",
                        way.title, way.text
                    );
                    self.shown = None;
                    self.ask(line);
                }
            }
            AnalysisRequest::Done if step == Step::Task => {
                self.shown = None;
                self.ask(format!(
                    "You asked for this step: {}\nThe person did it.",
                    self.task
                ));
            }
            AnalysisRequest::Measured(voltage) if step == Step::Measure => self.measured(voltage),
            AnalysisRequest::Heard { speed, text, last } if step == Step::Listen => {
                self.hear(speed, &text, last);
            }
            AnalysisRequest::Seen(text) if step == Step::Usb => self.seen(&text),
            AnalysisRequest::Again if step == Step::Failed => self.ask_again(),
            AnalysisRequest::Clear if step != Step::Thinking => {
                self.outputs.clear();
                *self = Analysis {
                    outputs: mem::take(&mut self.outputs),
                    ..Analysis::default()
                };
                self.chat_connected();
                self.keep("");
            }
            AnalysisRequest::Restore { text, last } if step == Step::Empty => {
                self.arriving += &text;
                if last || self.arriving.len() > saved::LONGEST {
                    let text = mem::take(&mut self.arriving);
                    self.restore(&text);
                }
            }
            AnalysisRequest::Answer(text) if step == Step::Thinking => {
                let room = LONGEST_ANSWER.saturating_sub(self.answer.len());
                self.answer += &text[..text.floor_char_boundary(room)];
            }
            AnalysisRequest::Answered(end) if step == Step::Thinking => self.answered(end),
            _ => {}
        }
    }

    fn keep(&mut self, text: &str) {
        let mut rest = parts(text).peekable();
        while let Some(part) = rest.next() {
            let (text, last) = (part.into(), rest.peek().is_none());
            self.tell(AnalysisEvent::Keep { text, last });
        }
    }

    fn restore(&mut self, text: &str) {
        let Some(saved) = saved::read(text) else {
            return;
        };
        *self = Analysis {
            outputs: mem::take(&mut self.outputs),
            ..saved
        };
        self.chat_connected();
        if self.state.step == AnalysisStep::Photo {
            self.look();
        }
    }

    fn begin(&mut self, wish: &str) {
        self.wish = answer::line(wish, MAX_REMARK);
        if self.wish.is_empty() {
            return;
        }
        self.state.name.clone_from(&self.wish);
        self.ask("Nothing yet. Search the web first.".into());
    }

    fn ask(&mut self, line: String) {
        self.history.push(line);
        self.was_unreadable = false;
        self.ask_again();
    }

    fn ask_again(&mut self) {
        if self.state.is_looking {
            // The photos that are here are enough for now.
            self.looked("");
        }
        self.put_problem("");
        self.answer.clear();
        let photo = self.shown.and_then(|index| self.photos.get(index));
        let known = Known {
            wish: &self.wish,
            others: known::known(&format!("{} {}", self.wish, self.state.name)),
            notes: &self.notes,
            history: &self.history,
        };
        let question = question(&known, photo.is_some(), self.was_unreadable);
        let photo = photo.map(|photo| photo.jpeg.chunks(MAX_TEXT));
        let see = photo.into_iter().flatten();
        let see = see.map(|part| Output::Chat(AnalysisEvent::See(part.into())));
        self.outputs.extend(see);
        let mut rest = parts(&question).peekable();
        while let Some(part) = rest.next() {
            let ask = AnalysisEvent::Ask {
                text: part.into(),
                last: rest.peek().is_none(),
            };
            self.outputs.push(Output::Chat(ask));
        }
        self.state.step = AnalysisStep::Thinking;
    }

    fn answered(&mut self, end: End) {
        let text = mem::take(&mut self.answer);
        let problem = match end {
            End::Finished => match answer::read(&text).filter(|it| self.is_allowed(it)) {
                Some(answer) => return self.follow(answer),
                None if !self.was_unreadable => {
                    self.was_unreadable = true;
                    return self.ask_again();
                }
                None => "The model gave no answer that EvolOS understands. Try again.",
            },
            End::Stopped => "You stopped it. Go on whenever you like.",
            End::TooLong | End::Full => "The answer of the model was too long. Try again.",
            End::Interrupted => "The model did not finish its answer. Try again.",
            End::Unable => {
                "No model answered that sees photos and searches the web. So far, this needs \
                 Claude in the cloud, with its key open. You choose both in the setup."
            }
        };
        self.was_unreadable = false;
        self.put_problem(problem);
        self.state.step = AnalysisStep::Failed;
    }

    fn follow(&mut self, answer: answer::Answer) {
        self.said = answer.say;
        self.task = answer.task;
        self.findings = answer.findings;
        self.ways = answer.ways;
        if !answer.notes.is_empty() {
            self.notes = answer.notes;
        }
        self.heard.clear();
        // Only what comes right after measuring is about the same contact.
        self.can_listen &= answer.step == AnalysisStep::Listen;
        self.state.step = self.careful(answer.step);
        if !answer.name.is_empty() {
            self.state.name = answer.name;
        }
        // Once a device is dangerous, no later answer opens it.
        self.state.stays_closed |= answer.stays_closed;
        self.tell_answer();
        self.keep(&saved::write(self));
        if self.state.step == AnalysisStep::Photo && !self.has_looked {
            self.look();
        }
    }

    // Photos.

    fn look(&mut self) {
        self.has_looked = true;
        self.photos.clear();
        self.shown = None;
        self.file.clear();
        self.state.is_looking = true;
        self.put_problem("");
        self.tell(AnalysisEvent::AllPhotos(0));
        self.outputs.push(Output::Storage(PhotosRequest::First));
    }

    fn read_stick(&mut self, event: PhotosEvent) {
        match event {
            PhotosEvent::Part { name, data, last } => {
                self.file.extend_from_slice(&data);
                if self.file.len() > MAX_PHOTO_FILE {
                    self.file.clear();
                    return self.looked("The stick did not answer as it should.");
                }
                if last {
                    let file = mem::take(&mut self.file);
                    if let Ok(Photo { jpeg, preview }) = photo::prepare(&file) {
                        self.photos.push(Stored {
                            name,
                            jpeg,
                            preview,
                        });
                        self.tell_photo(self.photos.len() - 1);
                    }
                    self.look_at_next();
                }
            }
            PhotosEvent::Skipped { .. } => {
                self.file.clear();
                self.look_at_next();
            }
            PhotosEvent::End => self.looked(""),
            PhotosEvent::NoStick => self.looked("The stick is not there. Plug it in again."),
        }
    }

    fn look_at_next(&mut self) {
        if self.photos.len() < MAX_PHOTOS {
            self.outputs.push(Output::Storage(PhotosRequest::Next));
        } else {
            self.looked("");
        }
    }

    fn looked(&mut self, problem: &str) {
        self.state.is_looking = false;
        self.file.clear();
        self.put_problem(problem);
        self.tell(AnalysisEvent::AllPhotos(self.photos.len() as u8));
    }
}
