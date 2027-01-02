//! What the user and the model write to each other.

#[cfg(test)]
mod tests;

use super::{Action, App, Author, Effect, Message, Model, View};
use crate::{
    devices::Ordered,
    line::without_frame,
    made::Built,
    things::{self, is_later_without},
    wish::{self, sentence},
};
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_actions::{
    Answer, Call, Consent, argument_name, argument_proposal, is_name_in, may_be_call,
};
use evolos_protocol::{End, ModelEvent, ModelRequest, Speed, parts};

impl App {
    pub fn is_answering(&self) -> bool {
        matches!(self.model, Model::Reading { .. } | Model::Writing)
    }

    pub fn is_full(&self) -> bool {
        self.left == 0
    }

    pub(crate) fn can_ask(&self) -> bool {
        self.model == Model::Ready && !self.is_full() && !self.is_on_errand()
    }

    pub fn can_send(&self) -> bool {
        self.can_ask() && !self.editor.is_blank()
    }

    pub(crate) fn is_model_coming(&self) -> bool {
        self.is_on_errand()
            || matches!(
                self.model,
                Model::Away | Model::Loading(_) | Model::Clearing
            )
    }

    pub fn model_connected(&mut self) {
        self.model_lost();
        self.setup.models.writer = None;
        self.line.told = None;
        self.first_ready = true;
        self.restored = false;
        self.history_open = false;
    }

    pub fn model_lost(&mut self) {
        self.interrupt();
        self.model = Model::Away;
    }

    fn interrupt(&mut self) {
        if self.is_answering() {
            self.end_answer(End::Interrupted, Speed::default());
        }
        self.end_errand(End::Interrupted);
    }

    pub fn model(&mut self, event: ModelEvent) {
        match event {
            ModelEvent::Loading(percent) => {
                self.interrupt();
                self.model = Model::Loading(percent.min(100));
            }
            ModelEvent::Unavailable(reason) => {
                self.interrupt();
                self.model = Model::Unavailable(reason);
                if core::mem::take(&mut self.sends_when_ready) {
                    self.hint = None;
                }
                self.go_on_errand();
            }
            ModelEvent::By(writer) => {
                self.line.told = None;
                self.setup.models.writer = writer;
                if self.is_answering()
                    && let Some(message) = self.messages.last_mut()
                {
                    message.writer = self.setup.models.signature();
                }
            }
            ModelEvent::History {
                user,
                text,
                last,
                end,
                view,
            } => self.history(user, &text, last.then_some(end), view),
            ModelEvent::Ready { name, chat, left } => {
                self.model_name = name;
                self.ready(chat, left);
            }
            ModelEvent::Reading { chat, done, total } => {
                if chat == self.chat && self.is_answering() {
                    self.model = Model::Reading { done, total };
                }
            }
            ModelEvent::Text { chat, text } => {
                if chat == self.chat && self.give_to_errand(&text) {
                    return;
                }
                if chat == self.chat && self.is_answering() {
                    self.model = Model::Writing;
                    if let Some(message) = self.messages.last_mut() {
                        message.text.push_str(&text);
                        message.page = None;
                        if let Some(view) = &mut message.view {
                            view.read(&message.text);
                        }
                    }
                }
            }
            ModelEvent::Begins { chat, format } => {
                if chat == self.chat && self.is_answering() {
                    self.begin_view(format);
                }
            }
            ModelEvent::Thinking { chat } => {
                if chat == self.chat && self.is_answering() {
                    self.thinks_about_view();
                }
            }
            ModelEvent::Done {
                chat,
                end,
                left,
                speed,
            } => {
                if chat == self.chat && self.end_errand(end) {
                    self.send_waiting();
                    self.go_on_errand();
                    return;
                }
                if chat == self.chat && self.is_answering() {
                    // A question may still fit where a view does not.
                    let is_view = self.messages.last().is_some_and(|last| last.view.is_some());
                    self.left = if end == End::Full && !is_view {
                        0
                    } else {
                        left
                    };
                    if end == End::Finished && self.corrects_view() {
                        return;
                    }
                    self.end_answer(end, speed);
                    self.model = Model::Ready;
                    self.read_answer(end);
                    if self.waits_for_answer() {
                        self.answer_instead();
                    } else {
                        self.open_new_view();
                        self.choose_again();
                    }
                    self.go_on_errand();
                }
            }
        }
    }

    /// Whether the answer that is being written is a call and not for reading.
    pub(crate) fn is_calling(&self) -> bool {
        let answer = self.messages.last();
        answer.is_some_and(|answer| answer.view.is_none() && may_be_call(&answer.text))
    }

    fn read_answer(&mut self, end: End) {
        if !self.is_calling() {
            if self.messages.last().is_some_and(|last| last.view.is_none()) {
                self.did = None;
            }
            return;
        }
        let Some(message) = self.messages.last_mut() else {
            return;
        };
        message.page = None;
        if end != End::Finished {
            message.text.clear();
            return;
        }
        let (network, layout) = (&self.setup.network, self.setup.layout);
        let call = match wish::read(&message.text, &self.asked, network, layout) {
            Answer::Words => return,
            // The card that is open was there first.
            Answer::Call(call) if self.question.is_none() => Some(call),
            _ => None,
        };
        let written = core::mem::take(&mut message.text);
        let has_room = self.left > 0 || !matches!(call, Some(Call::MakeTool | Call::ChangeView));
        let call = call.filter(|_| !self.in_words && has_room);
        let call = call.ok_or_else(|| wish::UNUSABLE.into());
        let call = call.and_then(|call| self.with_device(call, &self.asked));
        let name = argument_name(&written);
        let call = call.and_then(|call| self.with_name(call, name.as_deref()));
        self.proposal = argument_proposal(&written);
        if call == Ok(Call::OpenView) {
            return self.open_called(&name.unwrap_or_default());
        }
        if let Ok(call @ (Call::UseView | Call::ChangeView)) = call {
            return self.act_in_view(call, &written);
        }
        if let Ok(call @ (Call::MakeAutomation | Call::ChangeAutomation | Call::RemoveAutomation)) =
            call
        {
            return self.plan_of_model(call, &written);
        }
        if call == Ok(Call::ChangeRooms) {
            return self.rooms_of_model(&written);
        }
        let is_named = match &call {
            Ok(call) => self.goes_at_once(*call, name.as_deref().unwrap_or_default()),
            Err(_) => false,
        };
        let call = call.and_then(|call| self.with_value(call));
        let text = match &call {
            Ok(call) => self.told(*call, is_named),
            Err(problem) => problem.clone(),
        };
        let heard = match &call {
            Ok(Call::Choose(_)) => things::heard(is_named),
            _ => text.as_str(),
        };
        self.did = call.is_ok().then(|| wish::did(&self.asked, heard));
        let place = self.messages.len() - 1;
        self.messages[place].text = text;
        if let Ok(call) = call {
            self.answers_order = Some((place, self.asked.clone()));
            self.request(call, is_named);
            self.model_wants = true;
        }
    }

    /// Whether the last message is clear enough for this call of a model, so that it needs no
    /// card. What always needs one gets it anyway.
    fn goes_at_once(&self, call: Call, name: &str) -> bool {
        let is_strong = self.setup.models.writer.is_some();
        // Whoever wrote that text must not be the one who wants it.
        if self.has_read_foreign && !wish::is_ordered(call, &self.asked) {
            return false;
        }
        match call {
            // The small model is wrong too often to switch something by itself.
            // "At 10 pm" does not mean now.
            Call::SwitchDevice(function, _) => {
                is_strong && self.is_harmless(&function) && !self.asked_for_later()
            }
            // What it chose can be taken back.
            Call::Set(..) | Call::Undo | Call::Do(_) => {
                (is_strong || wish::is_named(call, &self.asked))
                    && call.consent() != Consent::Always
                    && !self.asked_for_later()
            }
            // Who wrote the name means exactly this one.
            Call::Choose(_) => {
                (is_strong || is_name_in(name, &self.asked))
                    && call.consent() != Consent::Always
                    && !is_later_without(name, &self.asked)
            }
            _ => wish::is_named(call, &self.asked),
        }
    }

    /// Opens the view that a model named.
    fn open_called(&mut self, name: &str) {
        let view = self.view_called(name);
        let text = view.as_ref().map(|(_, name)| format!("Here is {name}."));
        self.did = text.as_ref().map(|text| wish::did(&self.asked, text));
        if let Some(message) = self.messages.last_mut() {
            message.text = text.unwrap_or(wish::NO_VIEW.into());
        }
        if let Some((view, _)) = view {
            self.act(view);
        }
    }

    fn history(&mut self, user: bool, text: &str, end: Option<End>, is_view: bool) {
        if !self.first_ready || self.knows_messages() && !self.restored {
            return;
        }
        self.restored = true;
        if !self.history_open {
            let author = if user { Author::User } else { Author::Model };
            self.say(author, String::new());
        }
        if let Some(message) = self.messages.last_mut() {
            message.text.push_str(text);
            message.page = None;
            message.result = end.map(|end| (end, Speed::default()));
            if is_view && !user && message.view.is_none() {
                message.view = Some(Built::again());
            }
            if let Some(view) = &mut message.view {
                view.read(&message.text);
                if end.is_some() {
                    view.recall(&message.text);
                }
            } else if !user
                && end.is_some()
                && let Answer::Call(call) = evolos_actions::read(&message.text)
            {
                // Nobody knows any more which layout was in use.
                message.text = match call {
                    Call::SetKeyboard(_) => "Switch the keyboard layout?".into(),
                    _ => sentence(call, false),
                };
            }
        }
        if let Some(end) = end {
            self.end_view(end);
        }
        self.history_open = end.is_none();
    }

    fn ready(&mut self, chat: u32, left: u8) {
        if core::mem::take(&mut self.first_ready) {
            if self.knows_messages() && !self.restored {
                self.say(
                    Author::Notice,
                    "The model was started again. It no longer knows what was said above.".into(),
                );
                self.chat = chat;
                self.clear_model();
                return;
            }
            self.chat = chat;
        }
        if chat == self.chat {
            self.left = left;
            if !self.is_answering() {
                self.model = Model::Ready;
                self.send_waiting();
                self.go_on_errand();
            }
        }
    }

    fn send_waiting(&mut self) {
        if core::mem::take(&mut self.sends_when_ready) {
            self.hint = None;
            self.act(Action::Send);
        }
    }

    pub(crate) fn knows_messages(&self) -> bool {
        self.messages
            .iter()
            .any(|message| message.author != Author::Notice)
    }

    fn clear_model(&mut self) {
        self.end_errand(End::Interrupted);
        self.chat = self.chat.wrapping_add(1);
        self.left = 100;
        self.model = Model::Clearing;
        let chat = self.chat;
        self.ask_model(ModelRequest::NewChat { chat });
    }

    pub(crate) fn ask_model(&mut self, request: ModelRequest) {
        self.effects.push(Effect::Model(request));
    }

    fn end_answer(&mut self, end: End, speed: Speed) {
        if let Some(message) = self.messages.last_mut() {
            message.result = Some((end, speed));
        }
        self.end_view(end);
    }

    fn say(&mut self, author: Author, text: String) {
        let writer = (author == Author::Model).then(|| self.setup.models.signature());
        self.messages.push(Message {
            author,
            text,
            writer: writer.flatten(),
            result: None,
            page: None,
            view: None,
        });
    }

    /// With `in_words`, the answer must not be a tool.
    pub(crate) fn ask(&mut self, text: String, in_words: bool) {
        self.in_words = in_words;
        if in_words {
            self.ask_model(ModelRequest::Words { chat: self.chat });
        }
        let mut before = self.did.clone().unwrap_or_default();
        // A model that knows how to switch at once does that instead of planning it.
        if !in_words
            && !self.is_about_net(&text)
            && let Some(facts) = self.device_facts(&text)
        {
            before += &facts;
        }
        if !in_words && let Some(facts) = self.camera_facts(&text) {
            before += &facts;
        }
        if !in_words {
            let wall = self.setup.clock.on_the_wall();
            let rooms = self.rooms_in_menu();
            let rooms: Vec<&str> = rooms.iter().map(|(_, name)| &name[..]).collect();
            let names = self.kept.names_for(&text, &rooms, wall);
            if !names.is_empty() {
                before += &wish::about_views(&names);
            }
        }
        self.has_read_foreign = self.shows_foreign();
        // It has names from devices and answers from views.
        before = without_frame(&before) + &self.look_at_view(in_words);
        if !in_words {
            before += &self.plan_facts(&text);
        }
        if let Some(context) = wish::context(&text, &self.setup, Some(&before), in_words) {
            self.tell_facts(&context);
        }
        self.asked.clone_from(&text);
        self.tell(text);
        self.show_conversation();
    }

    /// What the model should know about the next message.
    pub(crate) fn tell_facts(&mut self, context: &str) {
        for part in parts(context) {
            self.ask_model(ModelRequest::Facts {
                chat: self.chat,
                text: part.to_string(),
            });
        }
    }

    /// Sends a message and makes room for the answer.
    pub(crate) fn tell(&mut self, text: String) {
        let mut rest = parts(&text).peekable();
        while let Some(part) = rest.next() {
            let request = ModelRequest::Say {
                chat: self.chat,
                text: part.to_string(),
                last: rest.peek().is_none(),
            };
            self.effects.push(Effect::Model(request));
        }
        drop(rest);
        self.say(Author::User, text);
        self.say(Author::Model, String::new());
        self.model = Model::Reading { done: 0, total: 0 };
        self.builds = false;
        self.scroll.follows = true;
    }

    pub(crate) fn new_chat(&mut self) {
        self.sends_when_ready = false;
        self.messages.clear();
        self.leave_screens();
        // Another screen still says goodbye.
        self.open.retain(|open| open.look.is_some());
        self.builds = false;
        self.before_setup = View::Chat;
        self.before_devices = View::Chat;
        self.before_workshop = View::Chat;
        self.before_automation = View::Chat;
        self.before_tasks = View::Chat;
        self.before_music = View::Chat;
        self.answer_automation(false);
        self.end_all_groups();
        // Their results no longer have a place in the conversation.
        self.ordered.iter_mut().for_each(Ordered::leave_message);
        self.answers_order = None;
        self.forget_plan_talk();
        if let View::Made(_) = self.view {
            self.show(View::Chat);
        }
        self.question = None;
        self.did = None;
        self.steps = None;
        self.line.told = None;
        self.focus = None;
        self.scroll.follows = true;
        self.left = 100;
        if self.is_answering() || matches!(self.model, Model::Ready | Model::Clearing) {
            self.clear_model();
        }
    }
}
