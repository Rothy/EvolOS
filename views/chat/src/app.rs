//! What the user sees and does, without drawing it.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_actions::{Answer, Call, Consent, Layout, is_wish_for_view, may_be_call};
use evolos_protocol::{
    CellInfo, CellState, End, FetchEvent, FetchRequest, FromManager, Key, LibraryEvent, ModelEvent,
    ModelRequest, Server, SettingsEvent, SharingRequest, Speed, ToManager, WindowEvent, keys,
    parts,
};

use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Scroll, Stop, next_stop},
    font::Fonts,
    layout::Page,
    paint::Rect,
};
use evolos_made::Screen;
use evolos_setup::{
    Action as Change, Effect as Request, Section, Setup, clock, keyboard, models, network,
};

use crate::{
    made::{Built, Open},
    share::Sharing,
    shelf::Shelf,
    wish::{self, sentence},
};

pub const STARTERS: [&str; 3] = [
    "Explain what an operating system does",
    "Give me three ideas for a rainy afternoon",
    "Write a short poem about the night sky",
];

/// More would not fit into the memory of the model anyway.
const MAX_LETTERS: usize = 6000;

const CANNOT_SAVE: &str =
    "The stick does not take changes. Your settings last until you switch this PC off.";

/// Below this share of free room, in percent, the user should know.
const LITTLE_ROOM: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Send,
    Stop,
    /// Opens the question whether to forget this one.
    NewChat,
    ForgetChat,
    /// Does this without asking again.
    Run(Call),
    /// Opens the question whether to switch off.
    Power,
    Cancel,
    Starter(usize),
    Latest,
    ToggleCells,
    ClosePanel,
    SelectCell(usize),
    EndCell(usize),
    /// Opens Setup.
    Open(Section),
    /// The same from a card. The focus knows a button by its action, and the
    /// header has one for the models already.
    OpenModels,
    /// Leads to the field for the passphrase of the keys.
    OpenKeys,
    CheckNetwork,
    /// Shows what happens when this program crashes.
    Crash,
    /// Puts the cursor where the pointer is.
    Write,
    /// Covers what lies below.
    Nothing,
    /// The next message is a wish for a view, or no longer.
    Build,
    /// Opens the view of this message.
    OpenView(usize),
    /// Asks again for the last view.
    TryAgain,
    /// The model builds the last view by itself instead of choosing one.
    BuildAnyway,
    BackToChat,
    /// Sends what should change in the open view.
    Change,
    WriteChange,
    /// Sends the last wish for a view as an ordinary question.
    AnswerInstead,
    /// Opens the question whether to share the view of this message.
    ShareView(usize),
    /// Takes one of several views into the question, or out of it.
    ChooseOffer(usize),
    /// Shows every letter that is sent, or hides it.
    ShowSent,
    Share,
}

/// What fills the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Chat,
    Setup,
    /// The view of this message.
    Made(usize),
}

/// Asked on a card above everything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Power,
    NewChat,
    /// Whether to do this.
    Call(Call),
    /// Whether to share what the model built.
    Share,
    /// Shows the code for GitHub.
    SignIn,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Model(ModelRequest),
    Setup(Request),
    Manager(ToManager),
    Sharing(SharingRequest),
    Crash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    User,
    Model,
    /// The system itself.
    Notice,
}

pub struct Message {
    pub author: Author,
    pub text: String,
    /// Who wrote it, if that is worth a word.
    pub(crate) writer: Option<String>,
    /// Set when the answer is over.
    pub result: Option<(End, Speed)>,
    /// The text on lines, for a certain width.
    pub(crate) page: Option<(i32, Page)>,
    /// The text describes a view and is not for reading.
    pub(crate) view: Option<Built>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    /// Its cell does not run or has not said anything yet.
    Away,
    Loading(u8),
    /// Forgets the last conversation.
    Clearing,
    Ready,
    Reading {
        done: u32,
        total: u32,
    },
    Writing,
    Unavailable(String),
}

pub struct App {
    pub fonts: Fonts,
    pub(crate) size: (i32, i32),
    pub(crate) keyboard: Option<bool>,
    pub(crate) cells: Vec<CellInfo>,
    pub(crate) view: View,
    /// Where Setup leads back to.
    before_setup: View,
    pub setup: Setup,
    /// Setup had its chance to open by itself.
    was_welcomed: bool,
    pub(crate) now: Duration,

    pub(crate) messages: Vec<Message>,
    /// The views that keep their values. What the user sees is at the end.
    pub(crate) open: Vec<Open>,
    pub(crate) shelf: Shelf,
    pub(crate) sharing: Sharing,
    pub(crate) editor: Editor,
    /// The next message is a wish for a view.
    pub(crate) builds: bool,
    pub(crate) model: Model,
    /// Of the one on this PC.
    pub(crate) model_name: String,
    /// Free room in this conversation, in percent.
    pub(crate) left: u8,
    pub(crate) chat: u32,
    /// The model was connected and has not said yet what it knows.
    first_ready: bool,
    restored: bool,
    /// The next part of history continues the last message.
    history_open: bool,
    /// What the user asked last. Decides what the answer may cause.
    pub(crate) asked: String,
    /// What the model does not know yet: the last order and what came of it.
    did: Option<String>,
    /// The user wants an answer to it and no tool.
    in_words: bool,

    /// The cell with its details, while the cells are shown beside the chat.
    pub(crate) shown: Option<usize>,
    pub(crate) question: Option<Question>,
    /// What the last command did, and whether it is a warning.
    pub(crate) hint: Option<(String, bool)>,
    /// `None` is the text field.
    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    pub(crate) pointer: (i32, i32),
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,

    pub(crate) scroll: Scroll,
    pub(crate) panel_scroll: Scroll,

    pub(crate) effects: Vec<Effect>,
}

impl Default for App {
    fn default() -> Self {
        App::new()
    }
}

impl App {
    pub fn new() -> Self {
        App {
            fonts: Fonts::new(),
            size: (0, 0),
            keyboard: None,
            cells: Vec::new(),
            view: View::default(),
            before_setup: View::default(),
            setup: Setup::default(),
            was_welcomed: false,
            now: Duration::ZERO,
            messages: Vec::new(),
            open: Vec::new(),
            shelf: Shelf::default(),
            sharing: Sharing::default(),
            editor: Editor::new(MAX_LETTERS),
            builds: false,
            model: Model::Away,
            model_name: String::new(),
            left: 100,
            chat: 0,
            first_ready: false,
            restored: false,
            history_open: false,
            asked: String::new(),
            did: None,
            in_words: false,
            shown: None,
            question: None,
            hint: None,
            focus: None,
            hover: None,
            pressed: None,
            pointer: (-1, -1),
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            scroll: Scroll {
                follows: true,
                ..Scroll::default()
            },
            panel_scroll: Scroll::default(),
            effects: Vec::new(),
        }
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        let mut effects = core::mem::take(&mut self.effects);
        let of_setup = self.setup.take_effects();
        if of_setup.iter().any(|it| matches!(it, Request::Fetch(_))) {
            self.shelf.displaced();
        }
        effects.extend(of_setup.into_iter().map(Effect::Setup));
        effects
    }

    /// Has to come before `view`, with the steady clock.
    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        self.setup.clock.tick(now);
        self.tick_views();
    }

    /// Until something changes by itself.
    pub fn rest(&self) -> Option<Duration> {
        let rests = [self.setup.clock.rest(), self.rest_of_views()];
        rests.into_iter().flatten().min()
    }

    pub fn is_answering(&self) -> bool {
        matches!(self.model, Model::Reading { .. } | Model::Writing)
    }

    pub fn is_full(&self) -> bool {
        self.left == 0
    }

    pub(crate) fn can_ask(&self) -> bool {
        self.model == Model::Ready && !self.is_full()
    }

    pub fn can_send(&self) -> bool {
        self.can_ask() && !self.editor.is_blank()
    }

    /// The line below the text field, and whether it is a warning.
    pub fn status(&self) -> (String, bool) {
        let failed = self.cells.iter().find(|cell| {
            let is_needed = match cell.name.as_str() {
                "picker" => true,
                "model" => self.setup.models.writer.is_none(),
                "keys" => self.setup.models.waits_for_key().is_some(),
                _ => false,
            };
            is_needed && cell.state == CellState::Failed
        });
        if let Some(hint) = &self.hint {
            hint.clone()
        } else if self.keyboard == Some(false) {
            ("Connect a USB keyboard to write.".into(), true)
        } else if let Some(cell) = failed {
            let name = &cell.name;
            let text = "Open the cells at the top left to start it.";
            (format!("The {name} cell has failed. {text}"), true)
        } else if let Some(text) = self.replacement().filter(|_| !self.messages.is_empty()) {
            (text, true)
        } else if let Model::Unavailable(reason) = &self.model {
            (format!("There is no model: {reason}."), true)
        } else if self.is_full() {
            ("This chat is full. Start a new one.".into(), true)
        } else if self.left < LITTLE_ROOM {
            let text = "This chat is almost full. The model will soon need a new one.";
            (text.into(), true)
        } else {
            let text = match (&self.model, &self.setup.models.writer) {
                (Model::Away, _) => "The model is starting.".into(),
                (Model::Loading(percent), _) => {
                    format!("The model is loading, {percent} percent.")
                }
                (_, None) => "The model runs on this PC.".into(),
                (_, Some(model)) => {
                    let clouds = self.setup.models.clouds();
                    let clouds = clouds.map(|names| format!("over the internet to {names}"));
                    let home = match model.server {
                        Server::Computer(server) => {
                            Some(format!("to {} in your network", server.ip()))
                        }
                        Server::Cloud(_) => None,
                    };
                    match (home, clouds) {
                        (Some(home), Some(clouds)) => {
                            format!("What you write goes {home}, or {clouds}.")
                        }
                        (Some(way), None) => format!("What you write goes {way}."),
                        (None, clouds) => {
                            let way = clouds.unwrap_or_default();
                            format!("What you write goes {way}, encrypted.")
                        }
                    }
                }
            };
            (text, false)
        }
    }

    /// What to say if the model was refused and another one takes over.
    pub(crate) fn replacement(&self) -> Option<String> {
        let is_refused = matches!(self.model, Model::Unavailable(_));
        let (refused, next) = self.setup.successor().filter(|_| is_refused)?;
        Some(format!(
            "{refused} does not run on this PC, so {next} answers after a restart."
        ))
    }

    pub fn fetcher_connected(&mut self) {
        self.setup.fetcher_connected();
        self.shelf.fetcher_connected();
    }

    pub fn fetcher_lost(&mut self) {
        self.setup.fetcher_lost();
        self.shelf.fetcher_lost();
    }

    pub fn fetched(&mut self, event: FetchEvent) {
        let (is_newer, request) = self.shelf.fetched(&event);
        self.fetch(request);
        self.setup.fetched(event);
        if is_newer {
            self.choose_again();
        }
    }

    pub(crate) fn fetch(&mut self, request: Option<FetchRequest>) {
        let request = request.map(|request| Effect::Setup(Request::Fetch(request)));
        self.effects.extend(request);
    }

    pub fn library(&mut self, event: LibraryEvent) {
        self.setup.library(event);
        self.replace_refused();
    }

    fn replace_refused(&mut self) {
        if matches!(self.model, Model::Unavailable(_)) {
            self.setup.own_model_refused();
        }
    }

    pub fn manager(&mut self, message: FromManager) {
        match message {
            FromManager::Computer(computer) => self.setup.computer = computer,
            FromManager::Cell { index, cell } => {
                let index = usize::from(index);
                if index < self.cells.len() {
                    self.cells[index] = cell;
                } else if index == self.cells.len() {
                    self.cells.push(cell);
                }
            }
            FromManager::Hardware { text, last } => self.setup.hardware(&text, last),
            _ => {}
        }
    }

    pub fn settings(&mut self, event: SettingsEvent) {
        let is_all = event == SettingsEvent::AllSent;
        let could_save = !self.setup.cannot_save;
        self.setup.settings(event);
        if is_all {
            self.welcome();
        }
        // Setup says it by itself.
        if could_save && self.setup.cannot_save && self.view != View::Setup {
            self.hint = Some((CANNOT_SAVE.into(), true));
        }
    }

    /// Opens Setup at the first start, unless the user already does something.
    fn welcome(&mut self) {
        if core::mem::replace(&mut self.was_welcomed, true) {
            return;
        }
        let was_restarted = self
            .cells
            .iter()
            .any(|cell| cell.name == "chat" && cell.restarts > 0);
        let is_used = !self.editor.letters().is_empty()
            || !self.messages.is_empty()
            || self.question.is_some()
            || self.shown.is_some()
            || self.builds
            || self.view != View::Chat;
        if !self.setup.is_finished && !was_restarted && !is_used {
            self.open(Section::Keyboard);
        }
    }

    pub(crate) fn open(&mut self, section: Section) {
        // Setup keeps its place if it shows this already.
        if self.view != View::Setup || self.setup.section() != section {
            self.setup.open(section);
        }
        self.show(View::Setup);
    }

    pub(crate) fn show(&mut self, view: View) {
        if view == View::Setup && self.view != View::Setup {
            self.before_setup = self.view;
        }
        self.view = view;
        if let Some(open) = self.open.last_mut() {
            match view {
                View::Made(_) => open.screen.open(),
                _ => open.screen.leave(),
            }
        }
        self.shown = None;
        self.focus = None;
        self.hover = None;
        self.pressed = None;
    }

    /// Asks the user first where the action needs it.
    fn request(&mut self, call: Call, by_user: bool) {
        let asks = match call.consent() {
            Consent::Never => false,
            Consent::ForOthers => !by_user,
            Consent::Always => true,
        };
        if asks {
            self.question = Some(Question::Call(call));
            self.focus = Some(Action::Cancel);
        } else {
            self.run(call);
        }
    }

    /// The one place where actions happen, whoever asked for them.
    fn run(&mut self, call: Call) {
        if self.question.take().is_some() {
            self.focus = None;
        }
        self.setup.run(call);
        match call {
            Call::SetKeyboard(_) | Call::SetTimeZone(Some(_)) => {}
            Call::SetTimeZone(None) => self.open_zones(""),
            Call::SetAddress(_) | Call::CheckNetwork => self.open(Section::Network),
            Call::FindModels(_) => {
                let is_open = self.view == View::Setup && self.setup.section() == Section::Model;
                self.show(View::Setup);
                if !is_open {
                    self.setup.open_search();
                }
            }
            Call::OpenSettings => self.open(Section::Keyboard),
            Call::ShowHardware => self.open(Section::Hardware),
            Call::MakeTool => self.make_tool(),
            Call::Restart => self.effects.push(Effect::Manager(ToManager::Restart)),
            Call::ShutDown => self.effects.push(Effect::Manager(ToManager::ShutDown)),
        }
    }

    fn open_zones(&mut self, typed: &str) {
        self.show(View::Setup);
        self.setup.open_zones(typed);
    }

    /// Does what the user chose in Setup.
    pub fn change(&mut self, change: Change) {
        match change {
            Change::Run(call) => self.request(call, true),
            Change::Finish | Change::Close => {
                self.setup.act(change);
                self.show(self.before_setup);
            }
            _ => self.setup.act(change),
        }
    }

    fn is_in_setup(&self) -> bool {
        self.view == View::Setup && self.question.is_none()
    }

    pub fn model_connected(&mut self) {
        self.model_lost();
        self.setup.models.writer = None;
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
                self.replace_refused();
            }
            ModelEvent::By(writer) => {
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
            ModelEvent::Done {
                chat,
                end,
                left,
                speed,
            } => {
                if chat == self.chat && self.is_answering() {
                    // A question may still fit where a view does not.
                    let is_view = self.messages.last().is_some_and(|last| last.view.is_some());
                    self.left = if end == End::Full && !is_view {
                        0
                    } else {
                        left
                    };
                    self.end_answer(end, speed);
                    self.model = Model::Ready;
                    self.read_answer(end);
                    if self.waits_for_answer() {
                        self.answer_instead();
                    } else {
                        self.open_new_view();
                        self.choose_again();
                    }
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
        let (network, layout) = (self.setup.network.as_ref(), self.setup.layout);
        let call = match wish::read(&message.text, &self.asked, network, layout) {
            Answer::Words => return,
            // The card that is open was there first.
            Answer::Call(call) if self.question.is_none() => Some(call),
            _ => None,
        };
        let has_room = self.left > 0;
        let call = call.filter(|call| !self.in_words && (*call != Call::MakeTool || has_room));
        match call {
            Some(call) => {
                let is_named = wish::is_named(call, &self.asked);
                message.text = sentence(call, is_named);
                self.did = Some(wish::did(&self.asked, &message.text));
                self.request(call, is_named);
            }
            None => {
                self.did = None;
                message.text = wish::UNUSABLE.into();
            }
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
            }
        }
    }

    pub(crate) fn knows_messages(&self) -> bool {
        self.messages
            .iter()
            .any(|message| message.author != Author::Notice)
    }

    fn clear_model(&mut self) {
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

    pub fn window(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Surface { width, height } => self.size = (width as i32, height as i32),
            WindowEvent::Devices { keyboard, .. } => self.keyboard = Some(keyboard),
            WindowEvent::Key(key) => self.key(key),
            WindowEvent::Pointer { x, y, pressed } => self.point((x as i32, y as i32), pressed),
            WindowEvent::Wheel(steps) if self.is_in_setup() => self.setup.wheel(steps),
            WindowEvent::Wheel(steps) if self.question.is_some() => {
                self.sharing.scroll.wheel(steps);
            }
            WindowEvent::Wheel(steps) => {
                let in_panel =
                    self.shown.is_some() && self.panel_scroll.area.contains(self.pointer);
                match self.view {
                    _ if in_panel => self.panel_scroll.wheel(steps),
                    View::Made(_) => _ = self.on_screen(|screen, _| screen.wheel(steps)),
                    _ => self.scroll.wheel(steps),
                }
            }
            WindowEvent::Shown => {}
        }
        self.open_sign_in();
    }

    fn point(&mut self, place: (i32, i32), button: bool) {
        self.pointer = place;
        if self.is_in_setup() {
            self.button = button;
            if let Some(change) = self.setup.point(&mut self.fonts, place, button) {
                self.change(change);
            }
            return;
        }
        let is_on_screen =
            |screen: &mut Screen, fonts: &mut Fonts| screen.point(fonts, place, button);
        if self.on_screen(is_on_screen) == Some(true) {
            self.focus = None;
        }
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(area, _)| area.contains(place))
            .map(|&(_, action)| action)
            .filter(|&action| action != Action::Nothing);
        self.hover = hit;
        if button && !self.button {
            self.pressed = hit;
            if hit.is_some() {
                self.on_screen(|screen, _| screen.leave());
            }
        }
        if !button
            && self.button
            && let Some(action) = self.pressed.take()
            && hit == Some(action)
        {
            self.focus = None;
            self.act(action);
            if action == Action::ToggleCells {
                self.focus = None;
            }
        }
        self.button = button;
    }

    fn key(&mut self, key: Key) {
        if self.is_in_setup() {
            if let Some(change) = self.setup.key(&mut self.fonts, key) {
                self.change(change);
            }
            return;
        }
        if self.is_on_screen() {
            self.key_on_screen(key);
            return;
        }
        match key.usage {
            keys::ESCAPE => self.escape(),
            keys::TAB => self.move_focus(!key.shift),
            keys::LEFT | keys::RIGHT if self.question.is_some() => {
                self.move_focus(key.usage == keys::RIGHT);
            }
            keys::PAGE_UP | keys::PAGE_DOWN => {
                let scroll = if self.question.is_some() {
                    &mut self.sharing.scroll
                } else if self.shown.is_some() && self.panel_scroll.limit > 0 {
                    &mut self.panel_scroll
                } else {
                    &mut self.scroll
                };
                scroll.page(key.usage == keys::PAGE_DOWN);
            }
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if self.focus.is_some() => {
                let action = self.focus.unwrap_or(Action::Nothing);
                self.act(action);
            }
            _ if self.question.is_some() || self.is_covered() => {}
            _ => {
                self.focus = None;
                self.edit(key);
            }
        }
    }

    pub(crate) fn escape(&mut self) {
        if self.question.is_some() {
            self.act(Action::Cancel);
        } else if self.shown.is_some() {
            self.act(Action::ClosePanel);
        } else if self.focus.is_some() {
            self.focus = None;
        } else if matches!(self.view, View::Made(_)) {
            self.act(Action::BackToChat);
        } else if self.builds {
            self.builds = false;
        } else if self.is_answering() {
            self.act(Action::Stop);
        }
    }

    fn move_focus(&mut self, forward: bool) {
        let end = if forward {
            self.stops.last()
        } else {
            self.stops.first()
        };
        let is_at_end = end.is_some_and(|stop| Some(stop.action) == self.focus);
        let has_field = self.question.is_none() && !self.is_covered();
        if is_at_end && has_field {
            self.focus = None;
        } else if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            if self.question.is_some() {
                self.sharing.scroll.show(&stop);
            } else {
                self.panel_scroll.show(&stop);
                self.scroll.show(&stop);
            }
        }
    }

    fn edit(&mut self, key: Key) {
        self.hint = None;
        const N: u8 = keys::A + 13;
        let shortcut = key.control && !key.alt && !key.alt_graph;
        let edit = match key.usage {
            keys::ENTER | keys::KEYPAD_ENTER if !key.shift => return self.act(Action::Send),
            keys::ENTER | keys::KEYPAD_ENTER => Some(Edit::Insert('\n')),
            N if shortcut => return self.act(Action::NewChat),
            _ => keyboard::edit(self.setup.layout, key),
        };
        if let Some(edit) = edit {
            self.editor.edit(&mut self.fonts, edit);
        }
    }

    pub fn write(&mut self, letter: char) {
        self.editor.insert(letter);
    }

    pub fn act(&mut self, action: Action) {
        match action {
            Action::Send => self.send(),
            Action::Stop => self.ask_model(ModelRequest::Stop),
            Action::NewChat if self.knows_messages() => {
                self.question = Some(Question::NewChat);
                self.focus = Some(Action::Cancel);
            }
            Action::NewChat | Action::ForgetChat => self.new_chat(),
            Action::Run(call) => self.run(call),
            Action::Power => {
                self.question = Some(Question::Power);
                self.focus = Some(Action::Cancel);
            }
            Action::Cancel => {
                if self.question.take() == Some(Question::SignIn) {
                    self.stop_sharing();
                }
                self.focus = None;
            }
            Action::Starter(index) => {
                self.focus = None;
                if self.model == Model::Ready {
                    self.ask(STARTERS[index].to_string(), false);
                } else {
                    self.editor.clear();
                    STARTERS[index]
                        .chars()
                        .for_each(|letter| self.write(letter));
                }
            }
            Action::Latest => {
                self.scroll.follows = true;
                self.focus = None;
            }
            Action::ToggleCells if self.shown.is_none() => {
                let chat = self.cells.iter().position(|cell| cell.name == "chat");
                let cell = chat.unwrap_or(0);
                self.panel_scroll = Scroll::default();
                self.shown = Some(cell);
                self.focus = Some(Action::SelectCell(cell));
            }
            Action::ToggleCells | Action::ClosePanel => {
                self.shown = None;
                self.focus = None;
            }
            Action::SelectCell(index) => self.shown = Some(index),
            Action::Open(section) => self.open(section),
            Action::OpenModels => self.open(Section::Model),
            Action::OpenKeys => {
                self.open(Section::Model);
                self.setup.open_keys();
            }
            Action::CheckNetwork => self.run(Call::CheckNetwork),
            Action::EndCell(index) => {
                let request = ToManager::EndCell(index as u8);
                self.effects.push(Effect::Manager(request));
            }
            Action::Crash => self.effects.push(Effect::Crash),
            Action::Write => {
                self.editor.point(&mut self.fonts, self.pointer);
            }
            Action::Nothing => {}
            Action::Build => {
                self.builds = !self.builds;
                self.focus = None;
            }
            Action::OpenView(message) => self.open_view(message),
            Action::TryAgain => self.try_again(false),
            Action::BuildAnyway => self.try_again(true),
            Action::BackToChat => self.leave_view(),
            Action::Change => self.send_change(),
            Action::WriteChange => self.write_change(),
            Action::AnswerInstead => {
                self.focus = None;
                self.answer_instead();
            }
            Action::ShareView(message) => self.share_view(message),
            Action::ChooseOffer(index) => self.choose_offer(index),
            Action::ShowSent => self.show_sent(),
            Action::Share => self.share(),
        }
    }

    fn send(&mut self) {
        let text = self.editor.text();
        if self.builds {
            if self.can_send() {
                self.editor.clear();
                self.ask_view(text.trim().to_string(), None, false);
            }
        } else if let Some(action) = command(&text) {
            self.editor.clear();
            self.act(action);
            if let Action::Run(call @ Call::SetKeyboard(_)) = action {
                self.hint = Some((sentence(call, true), false));
            }
        } else if wish::asks_for_time(&text) {
            self.editor.clear();
            let time = self.setup.clock.sentence();
            let is_unknown = time.is_none();
            let time = time.unwrap_or("EvolOS does not know the time yet.".into());
            self.hint = Some((time, is_unknown));
        } else if let Some(wish) = clock::wish(&text) {
            self.editor.clear();
            match wish {
                clock::Wish::Use(zone) => {
                    self.setup.set_zone(zone);
                    let time = self.setup.clock.sentence();
                    let text = time.unwrap_or(format!("The time zone is {} now.", zone.city()));
                    self.hint = Some((text, false));
                }
                clock::Wish::Search(typed) => {
                    self.open_zones(&typed);
                }
            }
        } else if let Some(wish) = network::wish(&text) {
            match wish {
                network::Wish::Use(addressing) => {
                    self.editor.clear();
                    self.request(Call::SetAddress(addressing), true);
                }
                network::Wish::Unclear => {
                    let hint = format!("Write it like this: {}", network::EXAMPLE);
                    self.hint = Some((hint, true));
                }
            }
        } else if let Some(wish) = models::wish(&text) {
            match wish {
                models::Wish::Find(computer) => {
                    self.editor.clear();
                    self.request(Call::FindModels(computer), true);
                }
                models::Wish::Unclear => {
                    let hint = "Models have to be in your own network. Write it like this: ";
                    self.hint = Some((format!("{hint}{}", models::EXAMPLE), true));
                }
            }
        } else if self.can_send() {
            self.editor.clear();
            let text = text.trim().to_string();
            if is_wish_for_view(&text) {
                self.ask_view(text, None, false);
            } else {
                self.ask(text, false);
            }
        }
    }

    /// With `in_words`, the answer must not be a tool.
    pub(crate) fn ask(&mut self, text: String, in_words: bool) {
        self.in_words = in_words;
        if in_words {
            self.ask_model(ModelRequest::Words { chat: self.chat });
        }
        if let Some(context) = wish::context(&text, &self.setup, self.did.as_deref(), in_words) {
            self.tell_facts(&context);
        }
        self.asked.clone_from(&text);
        self.tell(text);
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

    fn new_chat(&mut self) {
        self.messages.clear();
        self.open.clear();
        self.builds = false;
        self.before_setup = View::Chat;
        if let View::Made(_) = self.view {
            self.show(View::Chat);
        }
        self.question = None;
        self.did = None;
        self.focus = None;
        self.scroll.follows = true;
        self.left = 100;
        if self.is_answering() || matches!(self.model, Model::Ready | Model::Clearing) {
            self.clear_model();
        }
    }
}

/// Fixed words work without the model, which could misunderstand them.
fn command(text: &str) -> Option<Action> {
    let plain: String = text
        .chars()
        .filter(|letter| letter.is_alphanumeric() || *letter == ' ')
        .flat_map(char::to_lowercase)
        .collect();
    match plain.trim() {
        "shut down" | "shutdown" | "power off" | "restart" | "reboot" => Some(Action::Power),
        "new chat" => Some(Action::NewChat),
        "cells" | "show cells" => Some(Action::ToggleCells),
        "settings" | "open settings" | "show settings" | "setup" | "open setup" | "show setup" => {
            Some(Action::Run(Call::OpenSettings))
        }
        "hardware" | "show hardware" | "show devices" | "show drivers" | "about this pc" => {
            Some(Action::Run(Call::ShowHardware))
        }
        "network" | "show network" => Some(Action::Open(Section::Network)),
        "models" | "show models" => Some(Action::Open(Section::Model)),
        "sharing" | "show sharing" => Some(Action::Open(Section::Sharing)),
        "check network" | "check internet" => Some(Action::CheckNetwork),
        other => wanted_layout(other).map(|layout| Action::Run(Call::SetKeyboard(layout))),
    }
}

/// Understands "Switch keyboard to German", but no other text about keyboards.
fn wanted_layout(text: &str) -> Option<Layout> {
    const EXTRA: [&str; 9] = [
        "please", "switch", "change", "set", "use", "the", "my", "layout", "to",
    ];
    let mut words = text.split_whitespace().filter(|word| !EXTRA.contains(word));
    let (one, other) = (words.next()?, words.next()?);
    if words.next().is_some() {
        return None;
    }
    // On a German keyboard with the US layout, the Y key writes a Z.
    let language = match (one, other) {
        ("keyboard" | "kezboard", language) | (language, "keyboard" | "kezboard") => language,
        _ => return None,
    };
    match language {
        "german" | "germany" => Some(Layout::German),
        "us" | "english" | "american" => Some(Layout::Us),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::wish::tests::{online, time};
    use evolos_actions::RemoteComputer;
    use evolos_elements::paint::{Item, damage};
    use evolos_protocol::{
        Addressing, Cloud, KeysEvent, KeysRequest, KeysState, LibraryRequest, ModelOffer,
        ModelState, ModelsEvent, ModelsRequest, NetworkRequest, RemoteModel, Saving,
        SettingsRequest,
    };
    use evolos_zones::named;
    use std::vec;

    pub fn press(app: &mut App, usage: u8) {
        app.window(WindowEvent::Key(Key {
            usage,
            ..Key::default()
        }));
        app.view();
        for (at, stop) in app.stops.iter().enumerate() {
            let is_twice = app.stops[..at].iter().any(|one| one.action == stop.action);
            assert!(!is_twice, "the focus gets lost at {:?}", stop.action);
        }
    }

    pub fn write(app: &mut App, text: &str) {
        for letter in text.chars() {
            press(
                app,
                match letter {
                    ' ' => keys::SPACE,
                    '\n' => keys::ENTER,
                    '0' => keys::A + 35,
                    '1'..='9' => keys::A + 26 + (letter as u8 - b'1'),
                    letter => keys::A + (letter as u8 - b'a'),
                },
            );
        }
    }

    pub fn click(app: &mut App, action: Action) {
        app.view();
        let area = app
            .hits
            .iter()
            .find(|hit| hit.1 == action)
            .expect("shown")
            .0;
        let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
        for pressed in [false, true, false] {
            app.window(WindowEvent::Pointer {
                x: x as u32,
                y: y as u32,
                pressed,
            });
        }
        app.view();
    }

    /// Everything but the requests to save, which have their own test.
    pub fn caused(app: &mut App) -> Vec<Effect> {
        let mut effects = app.take_effects();
        effects.retain(|effect| !matches!(effect, Effect::Setup(Request::Settings(_))));
        effects
    }

    pub fn is_shown(app: &mut App, action: Action) -> bool {
        app.view();
        app.hits.iter().any(|hit| hit.1 == action)
    }

    fn cell(name: &str, talks_to: &str) -> CellInfo {
        CellInfo {
            name: name.into(),
            state: CellState::Running,
            restarts: 0,
            rights: "none".into(),
            talks_to: talks_to.into(),
        }
    }

    pub fn ready(chat: u32) -> ModelEvent {
        ModelEvent::Ready {
            name: "Test".into(),
            chat,
            left: 100,
        }
    }

    pub fn text(chat: u32, text: &str) -> ModelEvent {
        ModelEvent::Text {
            chat,
            text: text.into(),
        }
    }

    pub fn done(chat: u32, end: End, left: u8) -> ModelEvent {
        ModelEvent::Done {
            chat,
            end,
            left,
            speed: Speed::default(),
        }
    }

    pub fn started() -> App {
        let mut app = App::new();
        app.window(WindowEvent::Surface {
            width: 1280,
            height: 800,
        });
        let cells = [
            cell("display", "chat"),
            cell("chat", "display, model"),
            cell("model", "chat"),
        ];
        for (index, cell) in cells.into_iter().enumerate() {
            let index = index as u8;
            app.manager(FromManager::Cell { index, cell });
        }
        app.model_connected();
        app.model(ready(0));
        app.view();
        app
    }

    pub fn say(chat: u32, text: &str) -> Effect {
        Effect::Model(ModelRequest::Say {
            chat,
            text: text.into(),
            last: true,
        })
    }

    #[test]
    fn a_question_gets_an_answer() {
        let mut app = started();
        write(&mut app, "hello you\n");
        assert_eq!(app.take_effects(), [say(0, "hello you")]);
        app.model(ModelEvent::Reading {
            chat: 0,
            done: 2,
            total: 9,
        });
        app.model(text(0, "Hi"));
        app.model(text(0, " there"));
        write(&mut app, "next\n");
        assert_eq!(app.take_effects(), [], "one question at a time");
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.messages[1].text, "Hi there");
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [say(0, "next")]);
    }

    #[test]
    fn long_questions_arrive_complete() {
        let mut app = started();
        let long = "ä".repeat(1000);
        long.chars().for_each(|letter| app.editor.insert(letter));
        app.act(Action::Send);
        let effects = app.take_effects();
        let mut all = String::new();
        for (index, effect) in effects.iter().enumerate() {
            let Effect::Model(ModelRequest::Say { text, last, .. }) = effect else {
                panic!("{effect:?}");
            };
            all.push_str(text);
            assert_eq!(*last, index == effects.len() - 1);
        }
        assert_eq!(all, long);
    }

    #[test]
    fn a_new_chat_ignores_the_old_answer() {
        let mut app = started();
        write(&mut app, "hello\n");
        app.take_effects();
        click(&mut app, Action::NewChat);
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [], "holding Enter must not confirm");
        assert_eq!(app.messages.len(), 2);
        click(&mut app, Action::NewChat);
        click(&mut app, Action::ForgetChat);
        let clear = Effect::Model(ModelRequest::NewChat { chat: 1 });
        assert_eq!(app.take_effects(), [clear]);
        app.model(text(0, "late"));
        app.model(done(0, End::Stopped, 50));
        app.model(ready(0));
        assert!(app.messages.is_empty());
        assert_eq!(app.model, Model::Clearing);
        app.model(ready(1));
        write(&mut app, "again\n");
        assert_eq!(app.take_effects(), [say(1, "again")]);
    }

    #[test]
    fn a_new_program_continues_the_conversation() {
        let mut app = App::new();
        app.window(WindowEvent::Surface {
            width: 800,
            height: 600,
        });
        app.model_connected();
        for (user, text, last, end) in [
            (true, "Who", false, End::Finished),
            (true, " are you?", true, End::Finished),
            (false, "A mod", true, End::Stopped),
        ] {
            app.model(ModelEvent::History {
                user,
                text: text.into(),
                last,
                end,
                view: false,
            });
        }
        app.model(ModelEvent::Ready {
            name: "Test".into(),
            chat: 7,
            left: 12,
        });
        assert!(app.status().1, "the chat is almost full");
        let texts: Vec<&str> = app.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["Who are you?", "A mod"]);
        assert_eq!(app.messages[1].result.unwrap().0, End::Stopped);
        assert_eq!(app.take_effects(), []);
        write(&mut app, "ok\n");
        assert_eq!(app.take_effects(), [say(7, "ok")]);
    }

    #[test]
    fn the_conversation_survives_a_crash_of_the_model() {
        let mut app = started();
        write(&mut app, "hello\n");
        app.model(text(0, "Hi"));
        app.model(done(0, End::Interrupted, 90));
        app.model(ModelEvent::Loading(0));
        assert!(!app.can_send() && !app.is_answering());
        assert_eq!(app.messages[1].result.unwrap().0, End::Interrupted);
        app.take_effects();
        app.model(ready(0));
        assert_eq!(app.messages.len(), 2, "nothing was forgotten");
        write(&mut app, "again\n");
        assert_eq!(app.take_effects(), [say(0, "again")]);
        app.model(ready(0));
        assert!(app.is_answering(), "news during an answer do not end it");
        app.model(ModelEvent::Loading(0));
        assert_eq!(app.messages[3].result.unwrap().0, End::Interrupted);
    }

    #[test]
    fn a_new_model_is_honest_about_what_it_forgot() {
        let mut app = started();
        write(&mut app, "hello\n");
        app.model(text(0, "Hi"));
        app.take_effects();
        app.model_lost();
        assert!(!app.is_answering());
        app.model_connected();
        app.model(ModelEvent::Loading(50));
        app.model(ready(0));
        assert_eq!(app.messages.last().unwrap().author, Author::Notice);
        let clear = Effect::Model(ModelRequest::NewChat { chat: 1 });
        assert_eq!(app.take_effects(), [clear]);
        app.model(ready(1));
        assert_eq!(app.model, Model::Ready);
    }

    #[test]
    fn stopping_keeps_the_text() {
        let mut app = started();
        write(&mut app, "hello\n");
        app.model(text(0, "Some"));
        app.take_effects();
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.take_effects(), [Effect::Model(ModelRequest::Stop)]);
        app.model(done(0, End::Stopped, 80));
        assert_eq!(app.messages[1].text, "Some");
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.take_effects(), []);
    }

    #[test]
    fn a_full_chat_accepts_nothing() {
        let mut app = started();
        write(&mut app, "hello\n");
        app.model(done(0, End::Finished, 10));
        assert!(app.status().1);
        write(&mut app, "more\n");
        app.model(done(0, End::Full, 0));
        app.take_effects();
        write(&mut app, "even more\n");
        assert_eq!(app.take_effects(), []);
        write(&mut app, "x");
        click(&mut app, Action::NewChat);
        click(&mut app, Action::ForgetChat);
        app.model(ready(1));
        assert!(!app.status().1 && app.can_send());
    }

    #[test]
    fn switching_off_needs_a_confirmation() {
        let mut app = started();
        app.model(ModelEvent::Unavailable("no file".into()));
        write(&mut app, "shut down\n");
        assert_eq!(app.question, Some(Question::Power));
        press(&mut app, keys::ENTER);
        assert_eq!(app.question, None, "holding Enter must not confirm");
        assert_eq!(app.take_effects(), []);
        write(&mut app, "shut down\n");
        assert!(!is_shown(&mut app, Action::NewChat), "the card covers all");
        click(&mut app, Action::Run(Call::ShutDown));
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::ShutDown)]);
        for call in [Call::ShutDown, Call::Restart] {
            app.open(Section::Power);
            app.change(Change::Run(call));
            assert_eq!(app.question, Some(Question::Call(call)));
            press(&mut app, keys::ENTER);
            assert_eq!((app.question, app.take_effects()), (None, vec![]));
            assert_eq!(app.view, View::Setup);
        }
    }

    #[test]
    fn the_chat_switches_the_keyboard() {
        let mut app = started();
        app.model(ready(1));
        app.take_effects();
        write(&mut app, "switch keyboard to german\n");
        assert_eq!(app.setup.layout, Layout::German);
        assert_eq!(caused(&mut app), [], "the model is not asked");
        for text in ["Switch Kezboard to US!", "english keyboard layout, please"] {
            assert_eq!(
                command(text),
                Some(Action::Run(Call::SetKeyboard(Layout::Us))),
                "{text}"
            );
        }
        for text in [
            "keyboard",
            "german",
            "keyboard keyboard",
            "Switch keyboard to Klingon",
            "Is a German keyboard good?",
            "Do not use the German keyboard",
        ] {
            assert_eq!(command(text), None, "{text}");
        }
    }

    #[test]
    fn everything_works_without_a_mouse() {
        let mut app = started();
        let mut seen = vec![];
        loop {
            press(&mut app, keys::TAB);
            match app.focus {
                Some(action) if !seen.contains(&action) => seen.push(action),
                _ => break,
            }
        }
        assert_eq!(app.focus, None, "the way ends in the text field");
        for action in [
            Action::ToggleCells,
            Action::Open(Section::Model),
            Action::Open(Section::Network),
            Action::Open(Section::Keyboard),
            Action::NewChat,
            Action::Starter(2),
        ] {
            assert!(seen.contains(&action), "{action:?}");
        }
        write(&mut app, "show cells\n");
        assert_eq!(app.focus, Some(Action::SelectCell(1)));
        let mut seen = vec![];
        while !seen.contains(&app.focus) {
            seen.push(app.focus);
            press(&mut app, keys::TAB);
        }
        for action in [Action::ClosePanel, Action::EndCell(1), Action::Crash] {
            assert!(seen.contains(&Some(action)), "{action:?}");
        }
        while app.focus != Some(Action::ClosePanel) {
            press(&mut app, keys::TAB);
        }
        press(&mut app, keys::ENTER);
        assert_eq!((app.shown, app.focus), (None, None));
        app.setup.is_finished = true;
        while app.focus != Some(Action::Open(Section::Keyboard)) {
            press(&mut app, keys::TAB);
        }
        press(&mut app, keys::SPACE);
        assert_eq!(app.view, View::Setup);
        press(&mut app, keys::UP);
        while app.setup.section() != Section::Power {
            press(&mut app, keys::DOWN);
        }
        press(&mut app, keys::RIGHT);
        press(&mut app, keys::RIGHT);
        press(&mut app, keys::ENTER);
        assert_eq!(app.question, Some(Question::Call(Call::Restart)));
        press(&mut app, keys::RIGHT);
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::Restart)]);
    }

    #[test]
    fn cells_can_be_restarted() {
        let mut app = started();
        click(&mut app, Action::ToggleCells);
        assert_eq!(app.shown, Some(1));
        assert!(is_shown(&mut app, Action::Crash));
        click(&mut app, Action::SelectCell(2));
        assert!(!is_shown(&mut app, Action::Crash));
        click(&mut app, Action::EndCell(2));
        let effect = Effect::Manager(ToManager::EndCell(2));
        assert_eq!(app.take_effects(), [effect]);
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.shown, None);
    }

    #[test]
    fn the_hardware_is_shown() {
        let mut app = started();
        write(&mut app, "show hardware\n");
        assert!(is_open(&app, Section::Hardware));
        assert_eq!(app.take_effects(), []);
        let empty = app.view();
        for part in [
            "EvolOS hardware report 1\n\nNo dri",
            "ver yet\nSound: Intel\n",
        ] {
            app.manager(FromManager::Hardware {
                text: part.into(),
                last: part.starts_with("ver"),
            });
        }
        assert_ne!(damage(&empty, &app.view()), Rect::default());
        app.settings(SettingsEvent::ReportSaved(true));
        assert!(!app.status().1);
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.view, View::Chat);
    }

    fn is_open(app: &App, section: Section) -> bool {
        app.view == View::Setup && app.setup.section() == section
    }

    fn facts(chat: u32, app: &App, question: &str) -> Vec<Effect> {
        let context = wish::context(question, &app.setup, None, false).unwrap();
        let facts = |text: &str| {
            Effect::Model(ModelRequest::Facts {
                chat,
                text: text.into(),
            })
        };
        parts(&context).map(facts).collect()
    }

    pub fn enter(app: &mut App, text: &str) {
        text.chars().for_each(|letter| app.editor.insert(letter));
        press(app, keys::ENTER);
    }

    fn usual() -> Addressing {
        match network::wish(network::EXAMPLE) {
            Some(network::Wish::Use(addressing)) => addressing,
            other => panic!("{other:?}"),
        }
    }

    const AUTOMATIC: Call = Call::SetAddress(Addressing::Automatic);

    fn set(addressing: Addressing) -> Effect {
        Effect::Setup(Request::Network(NetworkRequest::Set(addressing)))
    }

    #[test]
    fn the_network_can_be_checked() {
        let mut app = started();
        let check = [Effect::Setup(Request::Network(NetworkRequest::Check))];
        click(&mut app, Action::Open(Section::Network));
        assert!(is_open(&app, Section::Network));
        app.setup.network = Some(online());
        app.change(Change::CheckNetwork);
        assert_eq!(app.take_effects(), check);
        press(&mut app, keys::ESCAPE);
        write(&mut app, "network\n");
        assert!(is_open(&app, Section::Network));
        assert_eq!(app.take_effects(), []);
        press(&mut app, keys::ESCAPE);
        write(&mut app, "check network\n");
        assert_eq!(app.take_effects(), check);
        assert!(is_open(&app, Section::Network));
    }

    /// EvolOS started with a chosen model, and brought another one.
    fn with_chosen_model(app: &mut App) {
        let offer = |id: &str, state| ModelOffer {
            id: id.into(),
            name: id.into(),
            about: String::new(),
            license: String::new(),
            source: String::new(),
            bytes: 1,
            memory_mib: 1,
            state,
            is_included: id == "usual",
        };
        let (count, is_new) = (2, true);
        app.library(LibraryEvent::List { count, is_new });
        app.library(LibraryEvent::Offer(offer("usual", ModelState::OnStick)));
        app.library(LibraryEvent::Offer(offer("large", ModelState::Running)));
    }

    #[test]
    fn a_refused_model_gives_way_to_the_included_one() {
        let refused = || ModelEvent::Unavailable("its file is damaged".into());
        let restart = Action::Run(Call::Restart);
        for is_list_first in [true, false] {
            let mut app = started();
            app.model(ModelEvent::Loading(40));
            if is_list_first {
                with_chosen_model(&mut app);
                app.model_lost();
                assert_eq!(app.take_effects(), [], "it can still start");
                app.model(refused());
            } else {
                app.model(refused());
                with_chosen_model(&mut app);
            }
            let id = "usual".to_string();
            let back = Effect::Setup(Request::Library(LibraryRequest::Use { id }));
            assert_eq!(app.take_effects(), [back]);
            assert!(!is_shown(&mut app, restart), "nothing is saved yet");

            let (id, state) = ("usual".into(), ModelState::Next);
            app.library(LibraryEvent::State { id, state });
            app.model(refused());
            let text = "large does not run on this PC, so usual answers after a restart.";
            assert_eq!(app.replacement().as_deref(), Some(text));
            assert_eq!(app.take_effects(), []);
            click(&mut app, restart);
            assert_eq!(app.take_effects(), [Effect::Manager(ToManager::Restart)]);
        }
    }

    #[test]
    fn a_chosen_model_that_runs_stays() {
        let mut app = started();
        with_chosen_model(&mut app);
        assert_eq!((app.take_effects(), app.replacement()), (vec![], None));
    }

    #[test]
    fn settings_need_a_confirmation_but_no_model() {
        let mut app = started();
        app.model(ModelEvent::Unavailable("no file".into()));
        enter(&mut app, network::EXAMPLE);
        assert_eq!(
            app.question,
            Some(Question::Call(Call::SetAddress(usual())))
        );
        press(&mut app, keys::ENTER);
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
        enter(&mut app, network::EXAMPLE);
        click(&mut app, Action::Run(Call::SetAddress(usual())));
        assert_eq!(caused(&mut app), [set(usual())]);
        assert!(is_open(&app, Section::Network));

        app.setup.network_lost();
        app.setup.network_connected();
        assert_eq!(app.take_effects(), [set(usual())], "a new cell is told");
        app.change(Change::Run(AUTOMATIC));
        assert_eq!(caused(&mut app), [set(Addressing::Automatic)]);
    }

    #[test]
    fn wrong_settings_can_be_corrected() {
        let mut app = started();
        let wrong = "set address 192.168.1.500";
        enter(&mut app, wrong);
        assert_eq!(app.editor.text(), wrong);
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
        assert!(app.status().0.contains(network::EXAMPLE) && app.status().1);
        press(&mut app, keys::BACKSPACE);
        assert!(!app.status().1);
        press(&mut app, keys::ENTER);
        assert!(matches!(app.question, Some(Question::Call(_))));
    }

    const ADDRESS: &str = r#"{"name": "set_address", "arguments": {"address": "192.168.1.50/24", "router": "192.168.1.1"}}"#;
    const DHCP: &str = r#"{"name": "use_automatic_address", "arguments": {}}"#;
    const GERMAN: &str = r#"{"name": "set_keyboard", "arguments": {"layout": "german"}}"#;
    const RESTART: &str = r#"{"name": "restart", "arguments": {}}"#;

    /// The user asks and the model answers.
    fn exchange(app: &mut App, question: &str, answer: &str, end: End) {
        enter(app, question);
        app.take_effects();
        app.model(text(0, answer));
        app.view();
        app.model(done(0, end, 90));
        app.view();
    }

    #[test]
    fn the_model_explains_the_network_and_proposes() {
        let mut app = started();
        app.setup.network = Some(online());
        enter(&mut app, "Am I online?");
        let mut expected = facts(0, &app, "Am I online?");
        expected.push(say(0, "Am I online?"));
        assert_eq!(app.take_effects(), expected);
        assert_eq!(app.messages[0].text, "Am I online?");
        app.model(text(0, "Yes, you are."));
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.question, None);

        let ask = "Could you give me the ip 192.168.1.50? The router is 192.168.1.1";
        for (end, asks) in [(End::Stopped, false), (End::Finished, true)] {
            exchange(&mut app, ask, ADDRESS, end);
            assert_eq!(app.question.is_some(), asks);
        }
        assert_eq!(app.take_effects(), [], "a person has to agree");
        let call = Call::SetAddress(usual());
        assert_eq!(app.question, Some(Question::Call(call)));
        click(&mut app, Action::Run(call));
        assert_eq!(caused(&mut app), [set(usual())]);
    }

    #[test]
    fn the_model_uses_actions() {
        let mut app = started();
        enter(&mut app, "My German keyboard mixes up some letters");
        app.model(text(0, &GERMAN[..20]));
        app.view();
        assert!(app.is_calling(), "nobody has to read this");
        app.model(text(0, &GERMAN[20..]));
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.setup.layout, Layout::German);
        let answer = &app.messages.last().unwrap().text;
        assert_eq!(answer, "The keyboard layout is now German.");
        for layout in [Layout::Us, Layout::German] {
            exchange(&mut app, "Keyboard umschalten", GERMAN, End::Finished);
            assert_eq!(app.setup.layout, layout, "nobody named one");
        }

        app.take_effects();
        for knows in [true, false] {
            enter(&mut app, "What did you do?");
            let knew = app.take_effects().iter().any(|effect| match effect {
                Effect::Model(ModelRequest::Facts { text, .. }) => text.contains(
                    "I wrote \"Keyboard umschalten\" and you answered: The keyboard layout is now German.",
                ),
                _ => false,
            });
            assert_eq!(knew, knows, "it hears this until it answered");
            app.model(text(0, "I changed the keyboard."));
            app.model(done(0, End::Finished, 90));
        }
        exchange(&mut app, "Can you reboot?", RESTART, End::Finished);
        assert_eq!(app.question, Some(Question::Call(Call::Restart)));
        press(&mut app, keys::ENTER);
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
        exchange(&mut app, "Can you reboot?", RESTART, End::Finished);
        click(&mut app, Action::Run(Call::Restart));
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::Restart)]);
    }

    #[test]
    fn the_model_sets_the_time_zone() {
        let berlin = r#"{"name": "set_time_zone", "arguments": {"city": "Berlin"}}"#;
        let zone = Call::SetTimeZone(named("Berlin"));
        let mut app = started();
        exchange(&mut app, "Fix the clock", berlin, End::Finished);
        assert_eq!(app.question, Some(Question::Call(zone)), "nobody named it");
        assert_eq!(app.setup.clock.zone.name, "UTC");
        click(&mut app, Action::Run(zone));
        assert_eq!(app.setup.clock.zone.name, "Europe/Berlin");
        let mut app = started();
        exchange(&mut app, "Stell die Uhr auf Berlin", berlin, End::Finished);
        assert_eq!(app.setup.clock.zone.name, "Europe/Berlin");
        assert_eq!((app.view, app.question), (View::Chat, None));
        let unknown = berlin.replace("Berlin", "Atlantis");
        exchange(&mut app, "Fix the clock", &unknown, End::Finished);
        assert!(is_open(&app, Section::Zone));
    }

    #[test]
    fn the_model_checks_the_network() {
        let mut app = started();
        app.setup.network = Some(online());
        let check = r#"{"name": "check_network", "arguments": {}}"#;
        exchange(&mut app, "No page loads", check, End::Finished);
        let expected = Effect::Setup(Request::Network(NetworkRequest::Check));
        assert_eq!(app.take_effects(), [expected]);
        assert!(is_open(&app, Section::Network));
    }

    #[test]
    fn the_model_starts_a_tool() {
        let mut app = started();
        let tool = r#"{"name": "make_tool", "arguments": {"what": "push-ups"}}"#;
        let ask = "Count my push-ups";
        exchange(&mut app, ask, tool, End::Finished);
        let effects = app.take_effects();
        assert_eq!(effects[0], Effect::Model(ModelRequest::View { chat: 0 }));
        assert_eq!(effects.last(), Some(&say(0, ask)));
        assert_eq!(app.messages.len(), 2, "the question is there once");
        assert!(app.messages[1].view.is_some() && app.is_answering());

        app.act(Action::AnswerInstead);
        app.model(done(0, End::Stopped, 90));
        app.model(text(0, tool));
        app.take_effects();
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.messages[1].text, wish::UNUSABLE, "not in a circle");
        assert_eq!(app.take_effects(), []);

        exchange(&mut app, ask, tool, End::Finished);
        app.act(Action::AnswerInstead);
        app.model(done(0, End::Stopped, 90));
        app.model(text(0, RESTART));
        app.model(done(0, End::Finished, 90));
        let last = app.messages.last().unwrap();
        assert_eq!((&*last.text, app.question), (wish::UNUSABLE, None));
    }

    #[test]
    fn the_model_decides_nothing() {
        let mut app = started();
        for (ask, answer) in [
            ("Fix my internet", ADDRESS),
            ("Is my keyboard German?", "Then write: set address 10.0.0.5"),
            ("Is my keyboard German?", "{\"name\": \"format\"}"),
            (
                "Is my keyboard German?",
                "<tool_call>{\"name\": \"format\"}",
            ),
        ] {
            exchange(&mut app, ask, answer, End::Finished);
            assert_eq!((app.question, app.take_effects()), (None, vec![]), "{ask}");
            assert_eq!(app.setup.layout, Layout::Us);
        }
        let zone = r#"{"name": "set_time_zone", "arguments": {"city": "Berlin"}}"#;
        for (answer, call) in [
            (RESTART, Call::Restart),
            (DHCP, AUTOMATIC),
            (GERMAN, Call::SetKeyboard(Layout::German)),
            (zone, Call::SetTimeZone(named("Berlin"))),
        ] {
            exchange(&mut app, "Tell me a joke", answer, End::Finished);
            assert_eq!(app.take_effects(), [], "a person has to agree");
            assert_eq!(app.question, Some(Question::Call(call)));
            app.act(Action::Cancel);
        }
        exchange(&mut app, "Fix my internet", DHCP, End::Finished);
        assert_eq!(app.take_effects(), [], "a person has to agree");
        assert_eq!(app.question, Some(Question::Call(AUTOMATIC)));
    }

    #[test]
    fn what_only_begins_like_a_call_can_be_read() {
        let mut app = started();
        exchange(&mut app, "How does a block begin?", "{", End::Finished);
        assert_eq!(app.messages[1].text, "{");
    }

    #[test]
    fn an_open_card_does_not_change() {
        let mut app = started();
        enter(&mut app, "Can you reboot?");
        app.model(text(0, RESTART));
        app.act(Action::Power);
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.question, Some(Question::Power));
        assert_eq!(app.messages.last().unwrap().text, wish::UNUSABLE);
    }

    #[test]
    fn old_calls_do_not_happen_again() {
        let mut app = App::new();
        app.model_connected();
        for (user, text) in [(true, "My keyboard is German"), (false, GERMAN)] {
            app.model(ModelEvent::History {
                user,
                text: text.into(),
                last: true,
                end: End::Finished,
                view: false,
            });
        }
        app.model(ready(0));
        assert_eq!(app.setup.layout, Layout::Us);
        assert_eq!(app.messages[1].text, "Switch the keyboard layout?");
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
    }

    const SERVER: &str = "192.168.1.30:11434";
    const FIND: Action = Action::Run(Call::FindModels(None));

    fn model(server: &str, name: &str) -> RemoteModel {
        RemoteModel {
            server: Server::Computer(server.parse().unwrap()),
            name: name.into(),
        }
    }

    fn flash() -> RemoteModel {
        RemoteModel {
            server: Server::Cloud(Cloud::Mistral),
            name: "flash".into(),
        }
    }

    fn allow() -> Effect {
        Effect::Setup(Request::Network(NetworkRequest::Allow(
            SERVER.parse().unwrap(),
        )))
    }

    fn search() -> Effect {
        Effect::Setup(Request::Network(NetworkRequest::Search))
    }

    fn with_models() -> App {
        let mut app = started();
        app.setup.network = Some(online());
        app.setup.models_connected();
        write(&mut app, "find models\n");
        assert_eq!(app.take_effects(), [search()], "a person asked");
        assert!(is_open(&app, Section::Model));
        for name in ["gemma3:4b", "qwen3:30b"] {
            app.setup.models(ModelsEvent::Found(model(SERVER, name)));
        }
        app.setup.models(ModelsEvent::Searched);
        app
    }

    #[test]
    fn another_model_answers_only_after_a_question() {
        let mut app = with_models();
        app.change(Change::UseModel(0));
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [], "holding Enter must not confirm");
        assert_eq!(app.view, View::Setup);
        app.change(Change::UseModel(0));
        app.change(Change::Agree);
        let using = ModelsRequest::Use(vec![model(SERVER, "gemma3:4b")]);
        let using = Effect::Setup(Request::Models(using));
        assert_eq!(caused(&mut app), [allow(), using]);
        app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
        assert!(app.status().0.contains("192.168.1.30"));
        app.model(ModelEvent::By(None));
        assert_eq!(app.status().0, "The model runs on this PC.");
    }

    #[test]
    fn every_answer_names_its_writer() {
        let mut app = with_models();
        app.change(Change::UseModel(0));
        app.change(Change::Agree);
        press(&mut app, keys::ESCAPE);
        app.take_effects();
        let writer = |app: &App| app.messages.last().unwrap().writer.clone();
        app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
        write(&mut app, "hello\n");
        assert_eq!(writer(&app).unwrap(), "gemma3:4b on 192.168.1.30");
        app.model(ModelEvent::By(None));
        assert_eq!(writer(&app).unwrap(), "This PC");
        app.model(text(0, "Hi"));
        app.model(done(0, End::Finished, 90));
        app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
        assert_eq!(writer(&app).unwrap(), "This PC", "it is already written");
        app.change(Change::UseThisPc);
        app.model(ModelEvent::By(None));
        write(&mut app, "hello\n");
        assert_eq!(writer(&app), None, "nothing special");
    }

    #[test]
    fn a_model_in_the_cloud_never_answers_unnoticed() {
        let mut app = started();
        assert!(!is_shown(&mut app, Action::OpenKeys));
        app.setup.keys(KeysEvent::Models(vec![flash()]));
        app.setup.keys(KeysEvent::State(KeysState::Open));
        assert_eq!(caused(&mut app), [], "a key alone sends nothing");
        app.open(Section::Model);
        app.change(Change::UseModel(0));
        assert_eq!(caused(&mut app), [], "a person has to agree");
        app.change(Change::Agree);
        let using = ModelsRequest::Use(vec![flash()]);
        let using = Effect::Setup(Request::Models(using));
        assert_eq!(caused(&mut app), [using]);
        app.show(View::Chat);
        assert_eq!(app.status().0, "The model runs on this PC.", "not yet");
        app.model(ModelEvent::By(Some(flash())));
        assert!(app.status().0.contains("over the internet to Mistral"));
        write(&mut app, "hello\n");
        let writer = app.messages.last().unwrap().writer.clone();
        assert_eq!(writer.unwrap(), "flash from Mistral");
    }

    #[test]
    fn a_cloud_behind_a_model_at_home_is_named() {
        let mut app = with_models();
        app.change(Change::UseModel(0));
        app.change(Change::Agree);
        let home = model(SERVER, "gemma3:4b");
        app.model(ModelEvent::By(Some(home.clone())));
        assert_eq!(
            app.status().0,
            "What you write goes to 192.168.1.30 in your network."
        );
        app.setup.keys(KeysEvent::Models(vec![flash()]));
        app.setup.keys(KeysEvent::State(KeysState::Open));
        for index in [2, 0] {
            app.change(Change::UseModel(index));
            app.change(Change::Agree);
        }
        assert_eq!(app.setup.models.list(), [home, flash()]);
        assert_eq!(
            app.status().0,
            "What you write goes to 192.168.1.30 in your network, or over the internet to Mistral."
        );
    }

    #[test]
    fn after_a_start_the_keys_are_one_click_away() {
        let mut app = started();
        app.setup.settings(SettingsEvent::Value {
            name: "model.1".into(),
            value: "mistral flash".into(),
        });
        app.setup.keys(KeysEvent::Models(vec![]));
        app.setup.keys(KeysEvent::State(KeysState::Locked));
        caused(&mut app);
        click(&mut app, Action::OpenKeys);
        assert!(is_open(&app, Section::Model));
        write(&mut app, "secret\n");
        let open = KeysRequest::Open("secret".into());
        assert_eq!(caused(&mut app), [Effect::Setup(Request::Keys(open))]);
        app.setup.keys(KeysEvent::Models(vec![flash()]));
        app.setup.keys(KeysEvent::State(KeysState::Open));
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.view, View::Chat);
        assert!(!is_shown(&mut app, Action::OpenKeys));
    }

    #[test]
    fn a_computer_is_asked_by_hand() {
        let mut app = started();
        app.setup.network = Some(online());
        enter(&mut app, models::EXAMPLE);
        assert_eq!(app.take_effects(), [], "nobody is there to ask");
        assert!(is_open(&app, Section::Model));
        app.setup.models_connected();
        press(&mut app, keys::ESCAPE);
        enter(&mut app, "connect to 192.168.1.30:11434");
        let ask = ModelsRequest::Ask(SERVER.parse().unwrap());
        let ask = Effect::Setup(Request::Models(ask));
        assert_eq!(app.take_effects(), [allow(), ask]);
        press(&mut app, keys::ESCAPE);
        enter(&mut app, "connect to 203.0.113.7");
        assert!(app.status().0.contains(models::EXAMPLE));
        assert_eq!(app.take_effects(), []);
    }

    #[test]
    fn the_model_may_only_propose_a_search() {
        let mut app = started();
        app.setup.models_connected();
        let find = r#"{"name": "find_models", "arguments": {}}"#;
        exchange(&mut app, "Connect to my Ollama", find, End::Finished);
        assert_eq!(app.take_effects(), [], "a person has to agree");
        click(&mut app, FIND);
        assert_eq!(app.take_effects(), [search()]);
    }

    fn first_start(app: &mut App) {
        app.tick(Duration::from_secs(5));
        app.settings(SettingsEvent::AllSent);
    }

    #[test]
    fn setup_opens_at_the_first_start() {
        let mut app = started();
        first_start(&mut app);
        assert!(is_open(&app, Section::Keyboard));
        press(&mut app, keys::ESCAPE);
        assert_eq!((app.view, app.take_effects()), (View::Chat, vec![]));
        app.settings(SettingsEvent::AllSent);
        assert_eq!(app.view, View::Chat, "only once");

        let mut app = started();
        first_start(&mut app);
        app.view();
        press(&mut app, keys::ENTER);
        assert_eq!(app.view, View::Chat, "Enter is enough");
        let finished = Effect::Setup(Request::Settings(SettingsRequest::Set {
            name: "setup".into(),
            value: "finished".into(),
        }));
        assert_eq!(app.take_effects(), [finished]);
        write(&mut app, "hello");
        assert_eq!(app.editor.text(), "hello");
    }

    #[test]
    fn setup_never_disturbs() {
        let disturbed: [fn(&mut App); 5] = [
            |app| {
                app.settings(SettingsEvent::Value {
                    name: "setup".into(),
                    value: "finished".into(),
                });
                assert_eq!(app.view, View::Chat);
            },
            |app| write(app, "h"),
            |app| write(app, "hello\n"),
            |app| click(app, Action::ToggleCells),
            |app| {
                let mut cell = cell("chat", "display");
                cell.restarts = 1;
                app.manager(FromManager::Cell { index: 1, cell });
            },
        ];
        for (number, disturb) in disturbed.iter().enumerate() {
            let mut app = started();
            app.tick(Duration::ZERO);
            disturb(&mut app);
            app.settings(SettingsEvent::AllSent);
            assert_eq!(app.view, View::Chat, "{number}");
        }
        let mut app = started();
        app.tick(Duration::ZERO);
        app.tick(Duration::from_secs(60));
        assert_eq!(app.view, View::Chat, "nobody knows the settings yet");
        app.settings(SettingsEvent::AllSent);
        assert!(is_open(&app, Section::Keyboard), "a slow stick");
    }

    #[test]
    fn a_stick_that_cannot_save_is_named_once() {
        let mut app = started();
        app.settings(SettingsEvent::Saving(Saving::Done));
        assert!(!app.status().1);
        app.settings(SettingsEvent::Saving(Saving::Fails));
        assert!(app.status().1);
        write(&mut app, "x");
        app.settings(SettingsEvent::Saving(Saving::Fails));
        assert!(!app.status().1);

        let mut app = started();
        app.act(Action::Open(Section::Keyboard));
        app.settings(SettingsEvent::Saving(Saving::Fails));
        press(&mut app, keys::ESCAPE);
        assert!(!app.status().1, "Setup said it");
    }

    #[test]
    fn settings_open_at_the_right_place() {
        for (text, section) in [
            ("Open settings", Section::Keyboard),
            ("Hardware", Section::Hardware),
            ("Show models", Section::Model),
            ("Sharing", Section::Sharing),
            ("Set the time zone to USA", Section::Zone),
        ] {
            let mut app = started();
            enter(&mut app, text);
            assert!(is_open(&app, section), "{text}");
            assert!(app.editor.is_blank() && app.take_effects().is_empty());
        }
        let mut app = started();
        let open = r#"{"name": "open_settings", "arguments": {}}"#;
        exchange(&mut app, "Please open the settings", open, End::Finished);
        assert!(is_open(&app, Section::Keyboard));
        assert_eq!(app.messages[1].text, "Here are the settings.");
    }

    #[test]
    fn the_clock_answers_without_a_model() {
        let mut app = started();
        enter(&mut app, "What time is it?");
        assert!(app.status().1 && app.take_effects().is_empty());
        app.setup.clock.event(time());
        enter(&mut app, "What time is it?");
        let utc = "It is 15:04 UTC on Thursday, 24 December 2026.";
        assert_eq!(app.status(), (utc.into(), false));
        enter(&mut app, "Set the time zone to Berlin");
        let berlin = "It is 16:04 in Berlin on Thursday, 24 December 2026.";
        assert_eq!(app.status(), (berlin.into(), false));
        let saved = Effect::Setup(Request::Settings(SettingsRequest::Set {
            name: "zone".into(),
            value: "Europe/Berlin".into(),
        }));
        assert_eq!(app.take_effects(), [saved]);
        assert!(app.messages.is_empty());
    }

    /// What changes on the screen when the time is known.
    fn clock_area(app: &mut App) -> Rect {
        app.setup.clock = clock::Clock::default();
        app.view();
        let before: Vec<Item> = app.view();
        app.setup.clock.event(time());
        damage(&before, &app.view())
    }

    #[test]
    fn the_clock_covers_nothing() {
        for size in [
            (1920, 1080),
            (1366, 768),
            (1280, 800),
            (1024, 768),
            (800, 600),
        ] {
            let mut app = started();
            let (width, height) = size;
            app.window(WindowEvent::Surface { width, height });
            app.hint = Some(("long text ".repeat(30), false));
            write(&mut app, "hello\n");
            app.model(text(0, &"many words ".repeat(500)));
            for has_panel in [false, true] {
                app.shown = has_panel.then_some(1);
                let area = clock_area(&mut app);
                assert_eq!(area.is_empty(), app.is_covered(), "{size:?}");
                let screen = Rect::new(0, 0, width as i32, height as i32);
                assert_eq!(area.intersection(screen), area, "{size:?}");
                if area.is_empty() {
                    continue;
                }
                let (field, _) = app
                    .hits
                    .iter()
                    .find(|(_, action)| *action == Action::Write)
                    .unwrap();
                let is_beside = area.x > field.right();
                assert!(is_beside || area.y >= field.bottom(), "{size:?}");
                let has_room = width == 1920 || !has_panel && width > 1000;
                assert_eq!(is_beside, has_room, "{size:?}");
            }
        }
    }

    #[test]
    fn a_new_minute_changes_only_the_clock() {
        let mut app = started();
        app.tick(Duration::ZERO);
        assert_eq!(app.rest(), None, "nobody knows the time");
        app.setup.clock.event(time());
        assert_eq!(app.rest(), Some(Duration::from_secs(60)));
        let area = clock_area(&mut app);
        let before = app.view();
        app.tick(Duration::from_secs(59));
        assert!(damage(&before, &app.view()).is_empty());
        app.tick(Duration::from_secs(60));
        let changed = damage(&before, &app.view());
        assert!(!changed.is_empty());
        assert_eq!(changed.intersection(area), changed);
    }

    #[test]
    fn what_the_cells_cover_cannot_be_used() {
        let mut app = started();
        app.window(WindowEvent::Surface {
            width: 800,
            height: 600,
        });
        click(&mut app, Action::ToggleCells);
        assert!(is_shown(&mut app, Action::Open(Section::Keyboard)));
        assert!(!is_shown(&mut app, Action::Starter(0)) && !is_shown(&mut app, Action::Write));
        write(&mut app, "hello\n");
        assert!(app.editor.letters().is_empty());
        for _ in 0..20 {
            press(&mut app, keys::TAB);
            assert_ne!(app.focus, None);
        }
        press(&mut app, keys::ESCAPE);
        write(&mut app, "hello");
        assert_eq!(app.editor.text(), "hello");
    }

    #[test]
    fn scrolling_up_stops_following() {
        let mut app = started();
        write(&mut app, "hello\n");
        for _ in 0..100 {
            app.model(text(0, "line\n\n"));
        }
        app.view();
        assert!(app.scroll.top > 0 && !is_shown(&mut app, Action::Latest));
        app.window(WindowEvent::Wheel(2));
        app.view();
        let top = app.scroll.top;
        app.model(text(0, "more\n\nand more"));
        app.view();
        assert_eq!(app.scroll.top, top);
        click(&mut app, Action::Latest);
        assert_eq!(app.scroll.top, app.scroll.limit);
        for steps in [i32::MIN, i32::MAX] {
            app.window(WindowEvent::Wheel(steps));
            app.view();
        }
    }

    #[test]
    fn the_cursor_moves_between_lines() {
        let mut app = started();
        let words = "word ".repeat(60);
        words.chars().for_each(|letter| app.editor.insert(letter));
        app.view();
        let lines = app.editor.lines(&mut app.fonts);
        assert!(lines.len() > 2);
        press(&mut app, keys::HOME);
        assert_eq!(app.editor.cursor(), lines.last().unwrap().start);
        press(&mut app, keys::UP);
        let line = &lines[lines.len() - 2];
        assert_eq!(app.editor.cursor(), line.start);
        press(&mut app, keys::END);
        assert_eq!(app.editor.cursor(), line.end - 1);
        (0..9).for_each(|_| press(&mut app, keys::UP));
        assert_eq!(app.editor.cursor(), 0);
        click(&mut app, Action::Write);
        assert_ne!(app.editor.cursor(), 0);
    }

    #[test]
    fn any_screen_and_any_message_is_fine() {
        const FIND_THERE: Call = Call::FindModels(Some(RemoteComputer {
            ip: core::net::Ipv4Addr::new(192, 168, 1, 30),
            port: Some(11434),
        }));
        let mut app = started();
        app.model(ModelEvent::Text {
            chat: 0,
            text: "nobody asked".into(),
        });
        assert!(app.messages.is_empty());
        write(&mut app, "x\n");
        app.model(text(0, &"unbreakable".repeat(200)));
        app.setup.network = Some(online());
        app.setup.clock.event(time());
        for number in 0..200 {
            let name = "long name ".repeat(number % 11);
            app.setup
                .models(ModelsEvent::Found(model("10.0.0.1:1", &name)));
        }
        app.change(Change::UseModel(9));
        app.change(Change::Agree);
        app.model(ModelEvent::By(Some(model("10.0.0.1:1", &"w".repeat(100)))));
        for (width, height) in [(0, 0), (1, 1), (320, 200), (640, 480), (5000, 300)] {
            app.window(WindowEvent::Surface { width, height });
            for question in [
                None,
                Some(Question::Power),
                Some(Question::NewChat),
                Some(Question::Call(Call::SetAddress(usual()))),
                Some(Question::Call(Call::Restart)),
                Some(Question::Call(FIND_THERE)),
            ] {
                app.question = question;
                for shown in [None, Some(1), Some(99)] {
                    app.view = View::Chat;
                    app.shown = shown;
                    app.view();
                }
                for section in Section::ALL {
                    app.setup.open(section);
                    app.view = View::Setup;
                    app.view();
                }
            }
        }
    }
}
