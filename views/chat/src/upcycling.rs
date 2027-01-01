//! The way to a second life for old devices. The analysis cannot reach a model
//! by itself, so its questions go through here to one that sees photos and
//! searches the web, and the answers back.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::mem;
use evolos_analysis_view::{Action as Change, Order};
use evolos_protocol::{
    AnalysisEvent, AnalysisRequest, AnalysisStep, End, MAX_TEXT, ModelRequest, parts,
};
use evolos_setup::{Section, models::described};

use crate::app::{Action, App, Effect, Model, View};

/// A question of the analysis on its way.
#[derive(Default)]
pub(crate) struct Lookup {
    /// It comes in parts, and then waits until the model is free.
    question: String,
    photo: Vec<u8>,
    is_complete: bool,
    /// What the stick should keep, until all of it is here.
    keeping: String,
    /// The analysis runs and nobody has told it yet what the stick kept.
    needs_restoring: bool,
    /// The model has it.
    pub(crate) is_asked: bool,
}

impl App {
    pub fn analysis(&mut self, event: AnalysisEvent) {
        match event {
            AnalysisEvent::See(data) => self.lookup.photo.extend(data),
            AnalysisEvent::Ask { text, last } => {
                self.lookup.question.push_str(&text);
                self.lookup.is_complete |= last;
                self.go_on_errand();
            }
            AnalysisEvent::Keep { text, last } => {
                self.lookup.keeping.push_str(&text);
                if last {
                    let text = mem::take(&mut self.lookup.keeping);
                    self.lookup.needs_restoring = false;
                    self.kept.keep_analysis(text);
                    self.save_views();
                }
            }
            _ => {
                let was_asking = self.is_analysis_asking();
                self.analysis.event(event);
                if self.is_analysis_asking() && !was_asking && self.question.is_none() {
                    self.focus = Some(Action::Write);
                }
                let is_done = self.analysis.step() == AnalysisStep::End;
                if is_done && self.view == View::Analysis {
                    self.offer_old_device();
                }
            }
        }
    }

    pub fn analysis_connected(&mut self) {
        self.analysis_lost();
        self.lookup.needs_restoring = true;
        self.restore_analysis();
    }

    /// The analysis and the stick can come in any order.
    pub(crate) fn restore_analysis(&mut self) {
        let Some(text) = self.kept.analysis().filter(|_| self.lookup.needs_restoring) else {
            return;
        };
        let mut rest = parts(text).peekable();
        while let Some(part) = rest.next() {
            self.effects
                .push(Effect::Analysis(AnalysisRequest::Restore {
                    text: part.into(),
                    last: rest.peek().is_none(),
                }));
        }
        self.lookup.needs_restoring = false;
    }

    pub fn analysis_lost(&mut self) {
        self.analysis.lost();
        self.lookup.keeping.clear();
        self.lookup.needs_restoring = false;
        self.forget_lookup();
        if self.lookup.is_asked {
            self.ask_model(ModelRequest::Stop);
        }
    }

    /// Asks the model, which is free.
    pub(crate) fn go_on_lookup(&mut self) {
        if !self.lookup.is_complete || self.is_on_errand() {
            return;
        }
        match self.model {
            Model::Ready => {
                let chat = self.chat;
                let (question, photo) = self.forget_lookup();
                self.ask_model(ModelRequest::Search { chat });
                for part in photo.chunks(MAX_TEXT) {
                    let data = part.into();
                    self.ask_model(ModelRequest::See { chat, data });
                }
                let mut rest = parts(&question).peekable();
                while let Some(part) = rest.next() {
                    self.ask_model(ModelRequest::Ask {
                        chat,
                        text: part.to_string(),
                        last: rest.peek().is_none(),
                    });
                }
                self.lookup.is_asked = true;
            }
            Model::Unavailable(_) => {
                self.forget_lookup();
                self.answer_analysis(End::Unable);
            }
            _ => {}
        }
    }

    fn forget_lookup(&mut self) -> (String, Vec<u8>) {
        self.lookup.is_complete = false;
        let question = mem::take(&mut self.lookup.question);
        (question, mem::take(&mut self.lookup.photo))
    }

    /// Whether these words of the model are for the analysis.
    pub(crate) fn give_to_analysis(&mut self, text: &str) -> bool {
        if self.lookup.is_asked {
            let answer = AnalysisRequest::Answer(text.into());
            self.effects.push(Effect::Analysis(answer));
        }
        self.lookup.is_asked
    }

    /// Returns whether the model worked for the analysis.
    pub(crate) fn end_lookup(&mut self, end: End) -> bool {
        let was_asked = mem::take(&mut self.lookup.is_asked);
        if was_asked {
            self.answer_analysis(end);
            if self.view != View::Analysis {
                let text = "There is news about your old device. Write \"upcycle\" to go on.";
                self.hint = Some((text.into(), false));
            }
        }
        was_asked
    }

    fn answer_analysis(&mut self, end: End) {
        let answer = AnalysisRequest::Answered(end);
        self.effects.push(Effect::Analysis(answer));
    }

    pub(crate) fn orders_of_analysis(&mut self) {
        for order in self.analysis.take_orders() {
            match order {
                Order::Tell(request) => self.effects.push(Effect::Analysis(request)),
                Order::StopModel if self.lookup.is_asked => self.ask_model(ModelRequest::Stop),
                Order::StopModel => {
                    self.forget_lookup();
                    self.answer_analysis(End::Stopped);
                }
            }
        }
    }

    pub(crate) fn open_analysis(&mut self, device: &str) {
        self.analysis.open(device);
        self.show(View::Analysis);
    }

    /// Does what the user chose in the view.
    pub fn change_analysis(&mut self, change: Change) {
        if matches!(change, Change::Close | Change::Clear | Change::Replace) {
            self.offer_old_device();
        }
        self.analysis.act(change);
        match change {
            Change::Close => self.show(View::Chat),
            Change::ChooseModel => self.open(Section::Model),
            Change::Share => self.share_old_device(),
            Change::OtherHelper | Change::ProbeAgain | Change::MakeHelper | Change::LookAtSpare => {
                self.change_helper(change)
            }
            _ => {}
        }
    }

    pub(crate) fn is_in_analysis(&self) -> bool {
        self.view == View::Analysis && self.question.is_none()
    }

    /// Whether the person sees a page that waits for something at USB.
    pub(crate) fn asks_for_usb(&self) -> bool {
        use AnalysisStep as Step;
        let step = self.analysis.step();
        self.view == View::Analysis && matches!(step, Step::Measure | Step::Listen | Step::Usb)
    }

    /// Whether what the person wrote is for the analysis, which is open.
    pub(crate) fn tells_analysis(&mut self, text: &str) -> bool {
        if self.view != View::Analysis {
            return false;
        }
        self.name_model_with_eyes();
        self.analysis.say(text)
    }

    /// The person wrote something while nobody can listen.
    pub(crate) fn is_analysis_busy(&self) -> bool {
        self.view == View::Analysis && self.analysis.step() == AnalysisStep::Thinking
    }

    /// It waits for an answer in words, and the person sees that.
    pub(crate) fn is_analysis_asking(&self) -> bool {
        self.view == View::Analysis && self.analysis.step() == AnalysisStep::Question
    }

    /// The model that sees and searches.
    pub(crate) fn name_model_with_eyes(&mut self) {
        let models = self.setup.models.list();
        let model = models.iter().find(|model| model.sees_and_searches());
        self.analysis
            .set_model(model.map(described).unwrap_or_default());
    }
}

/// The device if a person wants to give one a second life. It is empty if they
/// name none.
pub(crate) fn wish(text: &str) -> Option<&str> {
    const WORDS: [&str; 4] = ["upcycle", "upcycling", "upcyceln", "upcycling:"];
    const EXTRA: [&str; 8] = ["my", "the", "a", "an", "old", "for", "mein", "meinen"];
    let text = text.trim().trim_end_matches(['.', '!']);
    let (first, mut device) = text.split_once(' ').unwrap_or((text, ""));
    let is = |word: &str, all: &[&str]| all.iter().any(|it| word.eq_ignore_ascii_case(it));
    if !is(first, &WORDS) {
        return None;
    }
    while let Some((word, rest)) = device.trim_start().split_once(' ')
        && is(word, &EXTRA)
    {
        device = rest;
    }
    Some(device.trim())
}

pub(crate) mod helper;
#[cfg(test)]
pub(crate) mod tests;
