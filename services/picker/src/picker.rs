//! Holds the conversation and hands each question to the best model there is.

pub(crate) mod alone;
mod views;

use alone::Alone;
use views::Draft;

use crate::{
    http,
    lookup::Lookups,
    message::{Message, is_in_parts, shorten},
    openai,
    question::{Attempt, LONGEST_CONTEXT, Question},
    speech::{Dialect, Piece, Stream},
};
use alloc::{
    collections::VecDeque,
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::{mem, net::SocketAddrV4, time::Duration};
use evolos_actions::{Subject, may_look_up};
use evolos_protocol::{
    CloudEvent, CloudRequest, ConnectionEvent, ConnectionRequest, End, Format, MAX_CHOSEN,
    MAX_POST, MAX_POST_WITH_PHOTO, MAX_TEXT, ModelEvent, ModelRequest, ModelsEvent, ModelsRequest,
    PostEvent, RemoteModel, SMALL_MODEL, Server, Speed, billions, parts,
};
use evolos_views::{Offers, about_open_view};

const LONGEST_QUESTION: usize = 64 << 10;
/// Models sometimes repeat themselves without end.
pub const LONGEST_ANSWER: usize = 32 << 10;
/// The same for the description of a view.
pub const LONGEST_VIEW: usize = 16 << 10;
/// The same in parts. The checker allows less, but a model can correct that.
pub const LONGEST_PARTS: usize = 96 << 10;
/// A call that only looks something up is much shorter.
const LONGEST_LOOKUP: usize = 1 << 10;
/// The model on this PC reads slowly, so it gets less of what it missed.
const LONGEST_RECAP: usize = 3000;
const LONGEST_RECAP_MESSAGE: usize = 1000;

const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// A large model has to be loaded first, from a slow disk if need be.
pub const FIRST_WORD_LIMIT: Duration = Duration::from_secs(300);
pub const NEXT_WORD_LIMIT: Duration = Duration::from_secs(120);
/// For models that think before they answer.
const THINKING_LIMIT: Duration = Duration::from_secs(600);
/// How long a model that failed is left out.
pub const PAUSE: Duration = Duration::from_secs(60);

pub enum Input {
    ChatConnected,
    ChatLost,
    Chat(ModelRequest),
    Models(ModelsRequest),
    LocalConnected,
    LocalLost,
    Local(ModelEvent),
    NetworkConnected,
    NetworkLost,
    Network(ConnectionEvent),
    CloudConnected,
    CloudLost,
    Cloud(CloudEvent),
    /// Only time went by.
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Chat(ModelEvent),
    Models(ModelsEvent),
    Local(ModelRequest),
    Network(ConnectionRequest),
    Cloud(CloudRequest),
}

/// The model on this PC.
enum Local {
    Loading(u8),
    Ready { name: String, chat: u32, left: u8 },
    Unavailable(String),
}

struct Pause {
    server: Server,
    /// Without a name, the whole server is left out.
    name: Option<String>,
    until: Duration,
}

/// A question that waits for its answer.
struct Turn {
    /// The question if it does not belong to the conversation.
    alone: Option<Alone>,
    facts: String,
    /// The view that the wish changes, or nothing.
    open: String,
    is_view: bool,
    in_words: bool,
    /// The ready-made views for this wish.
    offers: Option<Offers>,
    /// What a model looked up before it answers.
    looked_up: Vec<Subject>,
    /// Who else could answer, the best one first.
    others: VecDeque<RemoteModel>,
    /// The model on this PC answers if there is none.
    remote: Option<Remote>,
    draft: Option<Draft>,
}

impl Turn {
    /// What the model with this name chooses from, unless it builds the view.
    fn offers_for(&self, name: &str, is_here: bool) -> Option<&Offers> {
        let is_small = billions(name).map_or(is_here, |size| size <= SMALL_MODEL);
        self.offers.as_ref().filter(|_| is_small)
    }
}

struct Remote {
    model: RemoteModel,
    id: u32,
    question: Vec<u8>,
    response: http::Response,
    stream: Stream,
    until: Duration,
    asked: Duration,
    /// When the first text came.
    began: Option<Duration>,
    pieces: u32,
    attempt: Option<Attempt>,
    /// The start of an answer that may only look something up. Nobody has seen it yet.
    held: String,
    /// The user reads it from now on.
    is_read: bool,
    /// The description so far. If it is one JSON object, the chat only gets it
    /// if it is valid.
    view: String,
    has_thought: bool,
}

pub struct Picker {
    now: Duration,
    outputs: Vec<Output>,
    has_chat: bool,
    has_network: bool,
    /// Models on the internet whose keys are open.
    cloud: Vec<RemoteModel>,
    local: Local,
    /// Until its first sign of being ready, the model on this PC tells what was
    /// said before.
    is_local_new: bool,
    /// Answers the model on this PC still has to finish. More than one if
    /// nobody waits for the first any more.
    local_owes: u32,
    history: Vec<Message>,
    /// The last message of it goes on.
    is_history_open: bool,
    /// Nothing was asked yet, so the model on this PC may know more.
    is_fresh: bool,
    chat: u32,
    messages: Vec<Message>,
    /// How many of the messages the model on this PC knows.
    known_here: usize,
    chosen: Vec<RemoteModel>,
    pauses: Vec<Pause>,
    incoming: String,
    facts: String,
    open: String,
    form: String,
    wants_view: bool,
    wants_words: bool,
    turn: Option<Turn>,
    /// The last turn if its answer is a view in parts, as long as the chat may
    /// find a mistake in it.
    tried: Option<Turn>,
    repair: String,
    alone: alone::Draft,
    lookups: Lookups,
    ids: u32,
    told_by: Option<RemoteModel>,
    told_status: Option<ModelEvent>,
}

impl Default for Picker {
    fn default() -> Picker {
        Picker {
            now: Duration::ZERO,
            outputs: Vec::new(),
            has_chat: false,
            has_network: false,
            cloud: Vec::new(),
            local: Local::Loading(0),
            is_local_new: true,
            local_owes: 0,
            history: Vec::new(),
            is_history_open: false,
            is_fresh: true,
            chat: 0,
            messages: Vec::new(),
            known_here: 0,
            chosen: Vec::new(),
            pauses: Vec::new(),
            incoming: String::new(),
            facts: String::new(),
            open: String::new(),
            form: String::new(),
            wants_view: false,
            wants_words: false,
            turn: None,
            tried: None,
            repair: String::new(),
            alone: alone::Draft::default(),
            lookups: Lookups::default(),
            ids: 0,
            told_by: None,
            told_status: None,
        }
    }
}

impl Picker {
    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        self.now = now;
        self.pauses.retain(|pause| now < pause.until);
        match input {
            Input::ChatConnected => self.chat_connected(),
            Input::ChatLost => self.chat_lost(),
            Input::Chat(request) => self.request(request),
            Input::Models(ModelsRequest::Ask(server)) => self.look_up(server),
            Input::Models(ModelsRequest::Use(models)) => self.choose(models),
            Input::LocalConnected => self.local_lost(),
            Input::LocalLost => self.local_lost(),
            Input::Local(event) => self.local(event),
            Input::NetworkConnected => {
                self.network_lost();
                self.has_network = true;
                self.pauses.clear();
            }
            Input::NetworkLost => self.network_lost(),
            Input::Network(event) => self.network(event),
            Input::CloudConnected | Input::CloudLost => self.cloud_lost(),
            Input::Cloud(event) => self.cloud(event),
            Input::Nothing => {}
        }
        if self.remote().is_some_and(|remote| now >= remote.until) {
            self.fail(false);
        }
        self.lookups.go_on(now, &mut self.ids, &mut self.outputs);
        if self.has_chat && self.turn.is_none() {
            let is_alone = matches!(self.local, Local::Unavailable(_));
            if is_alone && self.next_remote().is_none() {
                self.pauses.clear();
            }
            self.tell_status();
        }
        mem::take(&mut self.outputs)
    }

    /// When [`Input::Nothing`] is due if nothing else happens.
    pub fn deadline(&self) -> Option<Duration> {
        let pauses = self.pauses.iter().map(|pause| pause.until);
        let answer = self.remote().map(|remote| remote.until);
        pauses.chain(answer).chain(self.lookups.deadline()).min()
    }

    fn remote(&self) -> Option<&Remote> {
        self.turn.as_ref()?.remote.as_ref()
    }

    // What the chat sees.

    fn tell(&mut self, event: ModelEvent) {
        self.outputs.push(Output::Chat(event));
    }

    fn tell_by(&mut self, by: Option<RemoteModel>) {
        if self.told_by != by {
            self.told_by.clone_from(&by);
            self.tell(ModelEvent::By(by));
        }
    }

    fn tell_status(&mut self) {
        self.tell_by(self.next_remote().cloned());
        let status = self.status();
        if status.is_some() && status != self.told_status {
            self.told_status.clone_from(&status);
            self.outputs.extend(status.map(Output::Chat));
        }
    }

    fn next_remote(&self) -> Option<&RemoteModel> {
        self.chosen.iter().find(|model| self.is_usable(model))
    }

    fn is_usable(&self, model: &RemoteModel) -> bool {
        let is_paused = self.pauses.iter().any(|pause| {
            pause.server == model.server
                && pause.name.as_ref().is_none_or(|name| *name == model.name)
        });
        let is_there = match model.server {
            Server::Computer(_) => self.has_network,
            Server::Cloud(_) => self.cloud.contains(model),
        };
        is_there && !is_paused
    }

    /// `None` as long as the model on this PC gets ready for this conversation.
    fn status(&self) -> Option<ModelEvent> {
        if self.next_remote().is_some() {
            let name = match &self.local {
                Local::Ready { name, .. } => name.clone(),
                _ => String::new(),
            };
            return Some(ModelEvent::Ready {
                name,
                chat: self.chat,
                left: 100,
            });
        }
        match &self.local {
            Local::Loading(percent) => Some(ModelEvent::Loading(*percent)),
            // It does not matter why this PC has no model.
            Local::Unavailable(_) if !self.chosen.is_empty() => {
                let is_computer = |model: &RemoteModel| matches!(model.server, Server::Computer(_));
                let reason = match self.chosen.iter().any(is_computer) {
                    true => "this PC is offline",
                    false => "the keys are locked",
                };
                Some(ModelEvent::Unavailable(reason.into()))
            }
            Local::Unavailable(reason) => Some(ModelEvent::Unavailable(reason.clone())),
            Local::Ready { name, chat, left } => (*chat == self.chat).then(|| ModelEvent::Ready {
                name: name.clone(),
                chat: *chat,
                left: *left,
            }),
        }
    }

    fn chat_connected(&mut self) {
        self.chat_lost();
        self.has_chat = true;
        self.tell_history();
    }

    /// Nobody listens any more, and whoever asked the user is gone, too.
    fn chat_lost(&mut self) {
        self.give_up();
        self.lookups.stop(&mut self.outputs);
        self.forget_wish();
        self.chosen.clear();
        self.has_chat = false;
        self.told_by = None;
        self.told_status = None;
    }

    /// What the chat said before its question, and what is wrong with the last
    /// view.
    fn forget_wish(&mut self) {
        self.incoming.clear();
        self.facts.clear();
        self.open.clear();
        self.form.clear();
        self.wants_view = false;
        self.wants_words = false;
        self.tried = None;
        self.repair.clear();
        self.alone = alone::Draft::default();
    }

    fn tell_history(&mut self) {
        let mut events = Vec::new();
        let mut by = None;
        for message in &self.messages {
            if !message.user && message.by != by {
                by.clone_from(&message.by);
                events.push(ModelEvent::By(by.clone()));
            }
            let mut rest = parts(&message.text).peekable();
            while let Some(part) = rest.next() {
                events.push(ModelEvent::History {
                    user: message.user,
                    text: part.into(),
                    last: rest.peek().is_none(),
                    end: message.end,
                    view: message.summary.is_some(),
                });
            }
        }
        self.told_by = by;
        self.outputs.extend(events.into_iter().map(Output::Chat));
    }

    fn request(&mut self, request: ModelRequest) {
        match request {
            ModelRequest::Say { chat, text, last } => {
                if chat != self.chat || self.turn.is_some() {
                    return;
                }
                if self.incoming.len() + text.len() <= LONGEST_QUESTION {
                    self.incoming.push_str(&text);
                }
                if last {
                    self.ask();
                }
            }
            ModelRequest::View { chat } => {
                self.wants_view |= chat == self.chat && self.turn.is_none();
            }
            ModelRequest::Words { chat } => {
                self.wants_words |= chat == self.chat && self.turn.is_none();
            }
            ModelRequest::Facts { chat, text } => {
                let fits = self.facts.len() + text.len() <= LONGEST_QUESTION;
                if chat == self.chat && self.turn.is_none() && fits {
                    self.facts.push_str(&text);
                }
            }
            ModelRequest::Open { chat, text } => {
                let fits = self.open.len() + text.len() <= LONGEST_PARTS;
                if chat == self.chat && self.turn.is_none() && fits {
                    self.open.push_str(&text);
                }
            }
            ModelRequest::Repair { chat, text, last } => {
                if chat == self.chat && self.turn.is_none() {
                    self.repair(&text, last);
                }
            }
            ModelRequest::Form { chat, text } => {
                let fits = self.form.len() + text.len() <= LONGEST_QUESTION;
                if chat == self.chat && self.turn.is_none() && fits {
                    self.form.push_str(&text);
                }
            }
            ModelRequest::Ask { chat, text, last } => {
                if chat == self.chat {
                    self.add_alone(&text, last);
                }
            }
            ModelRequest::Search { chat } => {
                if chat == self.chat {
                    self.needs_eyes();
                }
            }
            ModelRequest::See { chat, data } => {
                if chat == self.chat {
                    self.add_photo(&data);
                }
            }
            ModelRequest::Stop => match self.remote() {
                Some(_) => self.finish_remote(End::Stopped),
                // Its answer says when it is over.
                None if self.turn.is_some() => self.tell_local(ModelRequest::Stop),
                None => {}
            },
            ModelRequest::NewChat { chat } => {
                self.give_up();
                self.forget_wish();
                self.messages.clear();
                self.is_fresh = false;
                self.chat = chat;
                self.told_status = None;
                self.start_again_here();
            }
        }
    }

    // Who answers.

    fn choose(&mut self, mut models: Vec<RemoteModel>) {
        models.truncate(MAX_CHOSEN);
        self.pauses.clear();
        if let Some(turn) = &mut self.turn {
            turn.others.retain(|model| models.contains(model));
        }
        let is_refused = |remote: &Remote| !models.contains(&remote.model);
        let is_refused = self.remote().is_some_and(is_refused);
        self.chosen = models;
        if is_refused {
            self.finish_remote(End::Stopped);
        }
    }

    fn ask(&mut self) {
        self.is_fresh = false;
        let question = mem::take(&mut self.incoming);
        let is_view = mem::take(&mut self.wants_view);
        for (user, text, end, summary) in [
            (true, question, End::Finished, None),
            (
                false,
                String::new(),
                End::Stopped,
                is_view.then(String::new),
            ),
        ] {
            self.messages.push(Message {
                user,
                text,
                end,
                by: None,
                summary,
            });
        }
        self.tried = None;
        self.repair.clear();
        self.turn = Some(Turn {
            alone: None,
            facts: mem::take(&mut self.facts),
            open: mem::take(&mut self.open),
            is_view,
            in_words: mem::take(&mut self.wants_words),
            offers: Offers::read(&mem::take(&mut self.form)).filter(|_| is_view),
            looked_up: Vec::new(),
            others: self.chosen.iter().cloned().collect(),
            remote: None,
            draft: None,
        });
        self.ask_next();
    }

    fn ask_next(&mut self) {
        let next = loop {
            let Some(turn) = &mut self.turn else {
                return;
            };
            turn.remote = None;
            turn.draft = None;
            match turn.others.pop_front() {
                Some(model) if self.is_usable(&model) => break Some(model),
                Some(_) => {}
                None => break None,
            }
        };
        self.tell_by(next.clone());
        let Some(turn) = &self.turn else {
            return;
        };
        if turn.alone.is_some() {
            return match next {
                Some(model) => self.ask_remote(model, None),
                None => self.finish(End::Unable, Speed::default()),
            };
        }
        if let Some(answer) = self.messages.last_mut() {
            answer.by.clone_from(&next);
        }
        let (is_view, is_in_parts) = (turn.is_view, is_in_parts(&turn.open));
        match next {
            Some(model) if is_view => {
                self.begin(Format::Parts);
                self.ask_remote(model, Some(Attempt::Parts { repair: None }));
            }
            Some(model) => self.ask_remote(model, None),
            None if is_view && is_in_parts => self.finish(End::Unable, Speed::default()),
            None => {
                if is_view {
                    self.begin(Format::Json);
                }
                if self.has_nothing_ready(None) {
                    return self.answer_with_nothing();
                }
                self.ask_local();
            }
        }
    }

    fn answer_with_nothing(&mut self) {
        self.write(evolos_views::NOTHING);
        self.finish(End::Finished, Speed::default());
    }

    /// Whether this model would have to choose, but there is nothing to choose
    /// from.
    fn has_nothing_ready(&self, model: Option<&RemoteModel>) -> bool {
        let Some(turn) = &self.turn else {
            return false;
        };
        let offers = match (model, &self.local) {
            (Some(model), _) => turn.offers_for(&model.name, false),
            (None, Local::Ready { name, .. }) => turn.offers_for(name, true),
            _ => None,
        };
        offers.is_some_and(|offers| offers.views.is_empty())
    }

    fn ask_remote(&mut self, model: RemoteModel, attempt: Option<Attempt>) {
        let Some(turn) = &mut self.turn else {
            return;
        };
        let is_in_parts = attempt.as_ref().is_some_and(Attempt::is_in_parts);
        let offers = turn.offers_for(&model.name, false);
        let offers = offers.filter(|_| !is_in_parts);
        let dialect = Dialect::of(model.server);
        let question = Question {
            dialect,
            model: &model.name,
            // The offers say all that a choice needs.
            facts: offers.map_or(&*turn.facts, |_| ""),
            open: &turn.open,
            messages: &self.messages,
            attempt: attempt.as_ref(),
            looked_up: &turn.looked_up,
            offers,
        };
        let mut json = match &turn.alone {
            Some(alone) => alone.write(dialect, &model.name),
            None => question.write(LONGEST_CONTEXT),
        };
        if json.len() > MAX_POST && turn.alone.is_none() {
            json = question.write(0);
        }
        self.ids += 1;
        let id = self.ids;
        let (question, limit) = match model.server {
            Server::Computer(to) => {
                let open = ConnectionRequest::Open { id, to };
                self.outputs.push(Output::Network(open));
                (http::post(to, openai::CHAT, &json), CONNECT_LIMIT)
            }
            Server::Cloud(_) => {
                let most = match turn.alone {
                    Some(_) => MAX_POST_WITH_PHOTO,
                    None => MAX_POST,
                };
                if json.len() > most {
                    return self.ask_next();
                }
                let ask = CloudRequest::Ask {
                    id,
                    model: model.clone(),
                    size: json.len() as u32,
                };
                self.outputs.push(Output::Cloud(ask));
                for part in json.as_bytes().chunks(MAX_TEXT) {
                    let data = part.to_vec();
                    let data = CloudRequest::Data { id, data };
                    self.outputs.push(Output::Cloud(data));
                }
                // The fetcher gives up earlier if nobody connects.
                (Vec::new(), FIRST_WORD_LIMIT)
            }
        };
        turn.remote = Some(Remote {
            question,
            model,
            id,
            response: http::Response::default(),
            stream: Stream::new(dialect),
            until: self.now + limit,
            asked: self.now,
            began: None,
            pieces: 0,
            attempt,
            held: String::new(),
            is_read: false,
            view: String::new(),
            has_thought: false,
        });
    }

    fn ask_local(&mut self) {
        let name = match &self.local {
            Local::Ready { name, chat, .. } if *chat == self.chat => name.clone(),
            _ => return self.finish(End::Interrupted, Speed::default()),
        };
        let missed = self.missed();
        let Some(turn) = &mut self.turn else {
            return;
        };
        let (is_view, in_words) = (turn.is_view, turn.in_words);
        let form = turn.offers_for(&name, true).map(Offers::write);
        let facts = match form {
            Some(_) => String::new(),
            None if turn.open.is_empty() => missed + &turn.facts,
            None => missed + &turn.facts + &about_open_view(&turn.open),
        };
        let chat = self.chat;
        if is_view {
            // It forgets everything about it afterwards.
            self.tell_local(ModelRequest::View { chat });
            for part in form.iter().flat_map(|form| parts(form)) {
                let text = part.into();
                self.tell_local(ModelRequest::Form { chat, text });
            }
        } else {
            self.known_here = self.messages.len();
        }
        if in_words {
            self.tell_local(ModelRequest::Words { chat });
        }
        if !facts.is_empty() {
            for part in parts(&facts) {
                let text = part.into();
                self.outputs
                    .push(Output::Local(ModelRequest::Facts { chat, text }));
            }
        }
        let question = self.messages[self.messages.len() - 2].text.clone();
        let mut rest = parts(&question).peekable();
        while let Some(part) = rest.next() {
            self.outputs.push(Output::Local(ModelRequest::Say {
                chat,
                text: part.into(),
                last: rest.peek().is_none(),
            }));
        }
        self.local_owes += 1;
    }

    /// What the model on this PC did not hear, the newest of it.
    fn missed(&self) -> String {
        let mut lines = Vec::new();
        let mut room = LONGEST_RECAP;
        for message in self.messages[self.known_here..self.messages.len() - 2]
            .iter()
            .rev()
            .filter(|message| !message.for_models().is_empty())
        {
            let who = if message.user { "User" } else { "You" };
            let text = message.for_models();
            let end = text.floor_char_boundary(LONGEST_RECAP_MESSAGE);
            let line = format!("{who}: {}\n", &text[..end]);
            if line.len() > room {
                break;
            }
            room -= line.len();
            lines.push(line);
        }
        if lines.is_empty() {
            return String::new();
        }
        lines.reverse();
        format!("This was said before:\n{}\n", lines.concat())
    }

    /// Nobody waits for the answer any more.
    fn give_up(&mut self) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        match turn.remote {
            Some(Remote { id, model, .. }) => self.disconnect(id, model.server),
            None => self.tell_local(ModelRequest::Stop),
        }
    }

    fn finish(&mut self, end: End, speed: Speed) {
        let turn = self.turn.take();
        if turn.as_ref().is_none_or(|turn| turn.alone.is_none()) {
            self.tried = turn.filter(|turn| end == End::Finished && turn.draft.is_some());
            if let Some(answer) = self.messages.last_mut() {
                answer.end = end;
                answer.summarize();
            }
            let forgotten = shorten(&mut self.messages);
            self.known_here = self.known_here.saturating_sub(forgotten);
        }
        let status = self.status();
        let left = match &status {
            Some(ModelEvent::Ready { left, .. }) => {
                let left = *left;
                self.told_status = status;
                left
            }
            _ => 100,
        };
        self.tell(ModelEvent::Done {
            chat: self.chat,
            end,
            left,
            speed,
        });
    }

    // The model on this PC.

    fn tell_local(&mut self, request: ModelRequest) {
        self.outputs.push(Output::Local(request));
    }

    /// It forgets everything and joins the conversation of the chat.
    fn start_again_here(&mut self) {
        self.known_here = 0;
        self.local_owes = 0;
        if !self.is_local_new && matches!(self.local, Local::Ready { .. }) {
            // Not ready until it says so for this conversation.
            if let Local::Ready { chat, .. } = &mut self.local {
                *chat = self.chat.wrapping_add(1);
            }
            self.tell_local(ModelRequest::NewChat { chat: self.chat });
        }
    }

    fn local_lost(&mut self) {
        self.local = Local::Loading(0);
        self.is_local_new = true;
        self.local_owes = 0;
        self.known_here = 0;
        self.history.clear();
        self.is_history_open = false;
        if self.turn.as_ref().is_some_and(|turn| turn.remote.is_none()) {
            self.finish(End::Interrupted, Speed::default());
        }
    }

    fn local(&mut self, event: ModelEvent) {
        let is_awaited =
            self.local_owes == 1 && self.turn.as_ref().is_some_and(|turn| turn.remote.is_none());
        match event {
            ModelEvent::Loading(percent) => self.local = Local::Loading(percent),
            ModelEvent::Unavailable(reason) => self.local = Local::Unavailable(reason),
            ModelEvent::History {
                user,
                text,
                last,
                end,
                view,
            } => self.local_history(user, &text, last.then_some(end), view),
            ModelEvent::Ready { name, chat, left } => {
                self.local = Local::Ready { name, chat, left };
                if mem::take(&mut self.is_local_new) {
                    self.meet_local(chat);
                }
            }
            ModelEvent::Reading { chat, .. } => {
                if is_awaited && chat == self.chat {
                    self.tell(event);
                }
            }
            ModelEvent::Text { chat, text } => {
                if is_awaited && chat == self.chat {
                    self.write(&text);
                }
            }
            ModelEvent::Done {
                chat,
                end,
                left: room,
                speed,
            } => {
                if chat != self.chat || self.local_owes == 0 {
                    return;
                }
                self.local_owes -= 1;
                if let Local::Ready { left, .. } = &mut self.local {
                    *left = room;
                }
                if is_awaited {
                    self.finish(end, speed);
                }
            }
            ModelEvent::By(_) | ModelEvent::Begins { .. } | ModelEvent::Thinking { .. } => {}
        }
    }

    fn local_history(&mut self, user: bool, text: &str, end: Option<End>, is_view: bool) {
        if !self.is_local_new || !self.is_fresh {
            return;
        }
        if !self.is_history_open {
            shorten(&mut self.history);
            self.history.push(Message {
                user,
                text: String::new(),
                end: End::Finished,
                by: None,
                summary: is_view.then(String::new),
            });
        }
        if let Some(message) = self.history.last_mut() {
            let room = LONGEST_QUESTION.saturating_sub(message.text.len());
            let fitting = &text[..text.floor_char_boundary(room)];
            message.text.push_str(fitting);
            if let Some(end) = end {
                message.end = end;
                message.summarize();
            }
        }
        self.is_history_open = end.is_none();
    }

    /// The first conversation is that of the model on this PC, every other one
    /// is that of the chat.
    fn meet_local(&mut self, chat: u32) {
        if !self.is_fresh {
            self.history.clear();
            return self.start_again_here();
        }
        self.is_fresh = false;
        self.chat = chat;
        self.messages = mem::take(&mut self.history);
        self.known_here = self.messages.len();
        if self.has_chat {
            self.tell_history();
        }
    }

    // Models on other computers.

    fn look_up(&mut self, server: SocketAddrV4) {
        self.lookups.add(server);
        if !self.has_network {
            self.lookups.network_lost(&mut self.outputs);
        }
    }

    fn disconnect(&mut self, id: u32, server: Server) {
        self.outputs.push(match server {
            Server::Computer(_) => Output::Network(ConnectionRequest::Close { id }),
            Server::Cloud(_) => Output::Cloud(CloudRequest::Stop),
        });
    }

    fn is_asking_cloud(&self) -> Option<bool> {
        let remote = self.remote()?;
        Some(matches!(remote.model.server, Server::Cloud(_)))
    }

    fn network_lost(&mut self) {
        self.has_network = false;
        self.lookups.network_lost(&mut self.outputs);
        if self.is_asking_cloud() == Some(false) {
            self.fail(false);
        }
    }

    fn cloud_lost(&mut self) {
        self.cloud.clear();
        if self.is_asking_cloud() == Some(true) {
            self.fail(false);
        }
    }

    fn cloud(&mut self, event: CloudEvent) {
        let event = match event {
            CloudEvent::Models(models) => {
                self.cloud = models;
                // Maybe with other keys.
                let is_computer = |pause: &Pause| matches!(pause.server, Server::Computer(_));
                return self.pauses.retain(is_computer);
            }
            CloudEvent::Answer(event) => event,
        };
        let (PostEvent::Answer { id, .. }
        | PostEvent::Data { id, .. }
        | PostEvent::Done { id }
        | PostEvent::Failed { id, .. }) = event;
        if self.is_asking_cloud() != Some(true) || self.remote().is_none_or(|it| it.id != id) {
            return;
        }
        match event {
            PostEvent::Answer { status, .. } => match status {
                200..=299 => {}
                // The provider works, but not for this model or question.
                400 | 404 | 413 | 422 => self.fail(true),
                _ => self.fail(false),
            },
            PostEvent::Data { data, .. } => self.read_content(&data),
            PostEvent::Done { .. } => self.answer_is_over(),
            PostEvent::Failed { .. } => self.fail(false),
        }
    }

    fn network(&mut self, event: ConnectionEvent) {
        let has_question = self.is_asking_cloud() == Some(false);
        let is_answer = |id| has_question && self.remote().is_some_and(|it| it.id == id);
        match event {
            ConnectionEvent::Found(server) => self.look_up(server),
            ConnectionEvent::Searched => self.lookups.search_is_over(),
            ConnectionEvent::Opened { id } if is_answer(id) => self.send_question(),
            ConnectionEvent::Opened { id } => self.lookups.opened(id, &mut self.outputs),
            ConnectionEvent::Data { id, data } if is_answer(id) => self.read_answer(&data),
            ConnectionEvent::Data { id, data } => {
                self.lookups.data(id, &data, &mut self.outputs);
            }
            ConnectionEvent::Closed { id } | ConnectionEvent::Offline { id } if is_answer(id) => {
                let end = self.remote().and_then(|remote| remote.stream.end());
                match end {
                    Some(piece) => self.piece(piece),
                    None => self.fail(self.was_connected()),
                }
            }
            ConnectionEvent::Closed { id } | ConnectionEvent::Offline { id } => {
                self.lookups.closed(id, &mut self.outputs);
            }
        }
    }

    fn remote_mut(&mut self) -> Option<&mut Remote> {
        self.turn.as_mut()?.remote.as_mut()
    }

    /// The question leaves only over an open connection.
    fn was_connected(&self) -> bool {
        self.remote()
            .is_some_and(|remote| remote.question.is_empty())
    }

    fn send_question(&mut self) {
        let until = self.now + FIRST_WORD_LIMIT;
        let Some(remote) = self.remote_mut() else {
            return;
        };
        remote.until = until;
        let id = remote.id;
        for part in mem::take(&mut remote.question).chunks(MAX_TEXT) {
            let data = part.to_vec();
            self.outputs
                .push(Output::Network(ConnectionRequest::Send { id, data }));
        }
    }

    fn read_answer(&mut self, data: &[u8]) {
        let Some(remote) = self.remote_mut() else {
            return;
        };
        let id = remote.id;
        let Ok(content) = remote.response.add(data) else {
            return self.fail(true);
        };
        self.read_content(&content);
        let is_over = |remote: &Remote| remote.id == id && remote.response.is_over();
        if self.remote().is_some_and(is_over) {
            self.answer_is_over();
        }
    }

    fn answer_is_over(&mut self) {
        match self.remote().and_then(|remote| remote.stream.end()) {
            Some(piece) => self.piece(piece),
            None => self.fail(true),
        }
    }

    fn read_content(&mut self, content: &[u8]) {
        let now = self.now;
        let Some(remote) = self.remote_mut() else {
            return;
        };
        // Also counts if the model only thinks so far.
        remote.until = match remote.began {
            Some(_) => now + NEXT_WORD_LIMIT,
            None => (now + FIRST_WORD_LIMIT).min(remote.asked + THINKING_LIMIT),
        };
        let id = remote.id;
        for piece in remote.stream.add(content) {
            self.piece(piece);
            // The next model may have its turn already.
            if self.remote().is_none_or(|remote| remote.id != id) {
                return;
            }
        }
    }

    fn piece(&mut self, piece: Piece) {
        let now = self.now;
        match piece {
            Piece::Text(text) => {
                if let Some(remote) = self.remote_mut() {
                    remote.began.get_or_insert(now);
                    remote.pieces += 1;
                    if remote.attempt.is_some() {
                        return self.add_to_view(&text);
                    }
                }
                let Some(text) = self.hold(text) else {
                    return;
                };
                if !self.write(&text) {
                    self.finish_remote(End::TooLong);
                }
            }
            Piece::Thinking => {
                if let Some(remote) = self.remote_mut()
                    && !mem::replace(&mut remote.has_thought, true)
                {
                    self.tell(ModelEvent::Thinking { chat: self.chat });
                }
            }
            Piece::End(is_cut) => {
                let attempt = self.remote().map(|remote| &remote.attempt);
                if matches!(attempt, Some(Some(_))) {
                    self.finish_view(is_cut);
                } else if !is_cut && self.looks_up() {
                    // The answer follows.
                } else {
                    let held = self.remote_mut().map(|remote| mem::take(&mut remote.held));
                    let fits = held.is_none_or(|held| self.write(&held));
                    self.finish_remote(match is_cut || !fits {
                        true => End::TooLong,
                        false => End::Finished,
                    });
                }
            }
            Piece::Failed => self.fail(true),
        }
    }

    /// Keeps the start of an answer until it is clear that somebody has to read it, and
    /// returns what they can read now.
    fn hold(&mut self, text: String) -> Option<String> {
        let is_alone = self.turn.as_ref().is_some_and(|turn| turn.alone.is_some());
        let Some(remote) = self.remote_mut().filter(|_| !is_alone) else {
            return Some(text);
        };
        if remote.is_read {
            return Some(text);
        }
        remote.held.push_str(&text);
        // Spaces alone say nothing yet.
        if remote.held.len() <= LONGEST_LOOKUP
            && (remote.held.trim().is_empty() || may_look_up(&remote.held))
        {
            return None;
        }
        remote.is_read = true;
        Some(mem::take(&mut remote.held))
    }

    /// Returns whether everything fitted into the answer.
    fn write(&mut self, text: &str) -> bool {
        if let Some(alone) = self.turn.as_mut().and_then(|turn| turn.alone.as_mut()) {
            let fits = alone.add(text.len());
            if fits {
                self.tell_text(text);
            }
            return fits;
        }
        let Some(answer) = self.messages.last_mut() else {
            return false;
        };
        let room = LONGEST_ANSWER.saturating_sub(answer.text.len());
        let fitting = &text[..text.floor_char_boundary(room)];
        answer.text.push_str(fitting);
        self.tell_text(fitting);
        fitting.len() == text.len()
    }

    fn tell_text(&mut self, text: &str) {
        for part in parts(text).filter(|part| !part.is_empty()) {
            self.tell(ModelEvent::Text {
                chat: self.chat,
                text: part.to_string(),
            });
        }
    }

    fn finish_remote(&mut self, end: End) {
        let now = self.now;
        let Some(remote) = self.remote() else {
            return;
        };
        let began = remote.began.unwrap_or(now);
        let speed = Speed {
            tokens: remote.pieces,
            milliseconds: (now - began).as_millis() as u32,
        };
        self.disconnect(remote.id, remote.model.server);
        self.finish(end, speed);
    }

    /// The next model answers, unless a part of the answer is already there.
    fn fail(&mut self, only_this_model: bool) {
        let Some(remote) = self.remote_mut() else {
            return;
        };
        let has_begun = remote.began.is_some();
        if only_this_model
            && !has_begun
            && let Some(Attempt::Json {
                has_schema: true,
                refused,
            }) = &mut remote.attempt
        {
            // Maybe the server only does not know schemas.
            let refused = refused.take();
            return self.ask_again(Attempt::Json {
                has_schema: false,
                refused,
            });
        }
        let has_told = has_begun && remote.attempt.is_none() && remote.held.is_empty();
        let id = remote.id;
        let RemoteModel { server, name } = remote.model.clone();
        self.pauses.push(Pause {
            server,
            name: only_this_model.then_some(name),
            until: self.now + PAUSE,
        });
        if has_told {
            self.finish_remote(End::Interrupted);
        } else {
            self.disconnect(id, server);
            self.ask_next();
        }
    }
}
