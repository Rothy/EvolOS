//! The way to the workshop for drivers. It cannot reach a model by itself, so
//! its questions go through here to a strong model, and the answers back.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::mem;
use evolos_protocol::{
    End, ModelRequest, Step, ToManager, UsbDevice, WorkshopEvent, WorkshopRequest, parts,
};
use evolos_setup::{Section, models::described};
use evolos_workshop_view::{Action as Change, Order};

use crate::app::{App, Effect, Model, View};

/// A question of the workshop on its way.
#[derive(Default)]
pub(crate) struct Errand {
    /// It comes in parts, and then waits until the model is free.
    question: String,
    is_complete: bool,
    /// The model has it.
    pub(crate) is_asked: bool,
}

impl App {
    pub fn workshop(&mut self, event: WorkshopEvent) {
        if let WorkshopEvent::Ask { text, last } = event {
            self.errand.question.push_str(&text);
            self.errand.is_complete |= last;
            self.go_on_errand();
            return;
        }
        let is_state = matches!(event, WorkshopEvent::State(_));
        let before = self.workshop.step();
        self.workshop.event(event);
        if is_state {
            self.show_at_device();
        }
        let is_new = self.workshop.step() != before && self.workshop.needs_person();
        if is_new && self.view != View::Workshop {
            let text = "The workshop needs you. Write \"show hardware\" to go on there.";
            self.hint = Some((text.into(), false));
        }
    }

    pub fn workshop_lost(&mut self) {
        self.workshop.lost();
        self.show_at_device();
        self.forget_question();
        if self.errand.is_asked {
            self.ask_model(ModelRequest::Stop);
        }
    }

    fn show_at_device(&mut self) {
        // A finished driver belongs to its device, no longer to the workshop.
        let is_used = !matches!(
            self.workshop.step(),
            Step::Empty | Step::Impossible | Step::Works
        );
        let device = is_used.then(|| self.workshop.device().clone());
        self.setup.in_workshop(device);
        self.start_drivers();
    }

    /// Asks the model as soon as it is free.
    pub(crate) fn go_on_errand(&mut self) {
        if !self.errand.is_complete || self.is_on_errand() {
            return self.go_on_lookup();
        }
        match self.model {
            Model::Ready => {
                let question = self.forget_question();
                let mut rest = parts(&question).peekable();
                while let Some(part) = rest.next() {
                    self.ask_model(ModelRequest::Ask {
                        chat: self.chat,
                        text: part.to_string(),
                        last: rest.peek().is_none(),
                    });
                }
                self.errand.is_asked = true;
            }
            Model::Unavailable(_) => {
                self.forget_question();
                self.answer_workshop(End::Unable);
            }
            _ => {}
        }
    }

    /// Whether the model works for the workshop or for the analysis.
    pub(crate) fn is_on_errand(&self) -> bool {
        self.errand.is_asked || self.lookup.is_asked
    }

    fn forget_question(&mut self) -> String {
        self.errand.is_complete = false;
        mem::take(&mut self.errand.question)
    }

    /// Whether these words of the model are not for the conversation.
    pub(crate) fn give_to_errand(&mut self, text: &str) -> bool {
        self.give_to_workshop(text) || self.give_to_analysis(text)
    }

    fn give_to_workshop(&mut self, text: &str) -> bool {
        if self.errand.is_asked {
            self.workshop.add_written(text.len());
            let answer = WorkshopRequest::Answer(text.into());
            self.effects.push(Effect::Workshop(answer));
        }
        self.errand.is_asked
    }

    /// Returns whether the model did not work for the conversation.
    pub(crate) fn end_errand(&mut self, end: End) -> bool {
        let was_asked = mem::take(&mut self.errand.is_asked);
        if was_asked {
            self.answer_workshop(end);
        }
        was_asked || self.end_lookup(end)
    }

    fn answer_workshop(&mut self, end: End) {
        let answer = WorkshopRequest::Answered(end);
        self.effects.push(Effect::Workshop(answer));
    }

    pub(crate) fn effects_of_workshop(&mut self) -> Vec<Effect> {
        if self.workshop.needs_model() {
            self.name_strong_model();
        }
        let orders = self.workshop.take_orders();
        let is_over = orders.contains(&Order::End);
        for order in orders {
            let effect = match order {
                Order::Tell(request) => Effect::Workshop(request),
                Order::Start { device, program } => {
                    let place = self.setup.place_of(&device);
                    let place = place.unwrap_or(&device.place).to_vec();
                    self.drivers.begin_trial(&place);
                    Effect::Try { place, program }
                }
                Order::End => {
                    self.drivers.trial = None;
                    Effect::Manager(ToManager::EndDriver)
                }
                Order::StopModel if self.errand.is_asked => Effect::Model(ModelRequest::Stop),
                Order::StopModel => {
                    self.forget_question();
                    Effect::Workshop(WorkshopRequest::Answered(End::Stopped))
                }
            };
            self.effects.push(effect);
        }
        if is_over {
            self.start_drivers();
        }
        mem::take(&mut self.effects)
    }

    pub(crate) fn open_workshop(&mut self, device: UsbDevice) {
        self.workshop.open(device);
        // Setup also helps out the workshop, which must not lead to itself.
        if self.view == View::Setup && self.before_setup != View::Workshop {
            self.before_workshop = self.before_setup;
        }
        self.show(View::Workshop);
    }

    /// Does what the user chose in the workshop.
    pub fn change_workshop(&mut self, change: Change) {
        self.workshop.act(change);
        match change {
            Change::Close | Change::Done => {
                self.open(Section::Hardware);
                self.before_setup = self.before_workshop;
            }
            Change::ChooseModel => self.open(Section::Model),
            Change::Works => self.keep_driver(),
            Change::OpenCamera => self.open_camera(self.workshop.device().clone()),
            _ => {}
        }
    }

    pub(crate) fn is_in_workshop(&self) -> bool {
        self.view == View::Workshop && self.question.is_none()
    }

    /// The strong model that writes, or that is asked first.
    pub(crate) fn name_strong_model(&mut self) {
        let models = &self.setup.models;
        let writer = models.writer.as_ref().filter(|_| self.errand.is_asked);
        let first = models.list().iter().find(|model| model.is_strong());
        let name = writer.or(first).map(described);
        self.workshop.set_model(name.unwrap_or_default());
    }
}

#[cfg(test)]
pub(crate) mod tests;
