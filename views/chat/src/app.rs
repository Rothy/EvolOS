//! What the user sees and does, without drawing it.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::ops::Range;
use evolos_actions::{Answer, Call, Consent, Layout, may_be_call};
use evolos_protocol::{
    Addressing, CellInfo, CellState, Computer, End, FetchEvent, FetchRequest, FromManager, Key,
    ModelEvent, ModelRequest, ModelsEvent, ModelsRequest, NetworkRequest, NetworkState, Saving,
    SettingsEvent, SettingsRequest, Speed, TextJoin, ToManager, WindowEvent, keys, parts,
};

use evolos_elements::{
    font::{Face, Fonts, wrap},
    layout::Page,
    paint::Rect,
    style::BODY,
};

use crate::{
    editor::{Editor, cursor_line},
    keyboard,
    models::{self, Models},
    network::{self, Probe, Wish},
    settings::{Setting, Settings},
    wish::{self, sentence},
};

pub const STARTERS: [&str; 3] = [
    "Explain what an operating system does",
    "Give me three ideas for a rainy afternoon",
    "Write a short poem about the night sky",
];

/// Below this share of free room, in percent, the user should know.
const LITTLE_ROOM: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Send,
    Stop,
    /// Opens the question whether to forget this one.
    NewChat,
    ForgetChat,
    NextLayout,
    /// Does this without asking again.
    Run(Call),
    /// Opens the question whether to switch off.
    Power,
    Cancel,
    Starter(usize),
    Latest,
    ToggleCells,
    ToggleNetwork,
    ToggleModels,
    ClosePanel,
    SelectCell(usize),
    EndCell(usize),
    CheckNetwork,
    /// Lets a model answer, after a question if its server is new.
    UseModel(usize),
    /// The user agreed that a chat goes there.
    AllowModel(usize),
    RemoveModel(usize),
    /// Lets no other model answer.
    UseThisPc,
    /// Shows what happens when this program crashes.
    Crash,
    /// Puts the cursor where the pointer is.
    Write,
    /// Covers what lies below.
    Nothing,
}

/// Asked on a card above everything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Power,
    NewChat,
    /// Whether to do this.
    Call(Call),
    /// Whether a chat may go to the server of this model.
    UseModel(usize),
}

/// Shown beside the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// With the details of one of them.
    Cells(usize),
    Network,
    Models,
    /// All devices of this PC.
    Hardware,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Model(ModelRequest),
    Models(ModelsRequest),
    Network(NetworkRequest),
    Fetch(FetchRequest),
    Settings(SettingsRequest),
    Manager(ToManager),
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
    pub(crate) layout: Layout,
    pub(crate) computer: Computer,
    pub(crate) cells: Vec<CellInfo>,
    /// The report about it, once it is there.
    pub(crate) hardware: Option<String>,
    hardware_parts: TextJoin,
    pub(crate) is_hardware_saved: bool,

    pub(crate) messages: Vec<Message>,
    pub(crate) editor: Editor,
    pub(crate) model: Model,
    /// Of the one on this PC.
    pub(crate) model_name: String,
    pub(crate) models: Models,
    /// Free room in this conversation, in percent.
    pub(crate) left: u8,
    chat: u32,
    /// The model was connected and has not said yet what it knows.
    first_ready: bool,
    restored: bool,
    /// The next part of history continues the last message.
    history_open: bool,
    /// What the user asked last. Decides what the answer may cause.
    asked: String,

    pub(crate) network: Option<NetworkState>,
    /// What the user chose. A new network cell has to be told.
    addressing: Option<Addressing>,
    can_fetch: bool,
    pub(crate) probe: Option<Probe>,
    /// Number of the last probe.
    probes: u32,
    settings: Settings,

    pub(crate) panel: Option<Panel>,
    pub(crate) question: Option<Question>,
    /// Why the last command did not work.
    hint: Option<String>,
    /// `None` is the text field.
    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    pointer: (i32, i32),
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,

    pub(crate) scroll: Scroll,
    pub(crate) panel_scroll: Scroll,
    pub(crate) panel_area: Rect,
    pub(crate) field: Field,

    effects: Vec<Effect>,
}

/// A part of the screen with more content than space.
#[derive(Default)]
pub struct Scroll {
    pub top: i32,
    /// Largest useful `top`.
    pub limit: i32,
    pub height: i32,
    /// Follows new content at the end.
    pub follows: bool,
}

impl Scroll {
    fn by(&mut self, pixels: i32) {
        self.top = (self.top + pixels).clamp(0, self.limit);
        self.follows = self.top == self.limit;
    }

    pub fn fit(&mut self, content: i32, height: i32) {
        self.height = height;
        self.limit = (content - height).max(0);
        self.top = if self.follows {
            self.limit
        } else {
            self.top.min(self.limit)
        };
    }
}

/// Where the text field was drawn.
#[derive(Default)]
pub struct Field {
    pub text: Rect,
    /// Lines that are scrolled out at the top.
    pub skipped: usize,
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
            layout: Layout::default(),
            computer: Computer::default(),
            cells: Vec::new(),
            hardware: None,
            hardware_parts: TextJoin::default(),
            is_hardware_saved: false,
            messages: Vec::new(),
            editor: Editor::default(),
            model: Model::Away,
            model_name: String::new(),
            models: Models::default(),
            left: 100,
            chat: 0,
            first_ready: false,
            restored: false,
            history_open: false,
            asked: String::new(),
            network: None,
            addressing: None,
            can_fetch: false,
            probe: None,
            probes: 0,
            settings: Settings::default(),
            panel: None,
            question: None,
            hint: None,
            focus: None,
            hover: None,
            pressed: None,
            pointer: (-1, -1),
            button: false,
            hits: Vec::new(),
            scroll: Scroll {
                follows: true,
                ..Scroll::default()
            },
            panel_scroll: Scroll::default(),
            panel_area: Rect::default(),
            field: Field::default(),
            effects: Vec::new(),
        }
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        core::mem::take(&mut self.effects)
    }

    pub fn is_answering(&self) -> bool {
        matches!(self.model, Model::Reading { .. } | Model::Writing)
    }

    pub fn is_full(&self) -> bool {
        self.left == 0
    }

    pub fn can_send(&self) -> bool {
        self.model == Model::Ready && !self.is_full() && !self.editor.is_blank()
    }

    /// The line below the text field, and whether it is a warning.
    pub fn status(&self) -> (String, bool) {
        let failed = self.cells.iter().find(|cell| {
            let is_needed = match cell.name.as_str() {
                "picker" => true,
                "model" => self.models.writer.is_none(),
                _ => false,
            };
            is_needed && cell.state == CellState::Failed
        });
        if let Some(hint) = &self.hint {
            (hint.clone(), true)
        } else if self.keyboard == Some(false) {
            ("Connect a USB keyboard to write.".into(), true)
        } else if let Some(cell) = failed {
            let name = &cell.name;
            let text = "Open the cells at the top left to start it.";
            (alloc::format!("The {name} cell has failed. {text}"), true)
        } else if let Model::Unavailable(reason) = &self.model {
            (alloc::format!("There is no model: {reason}."), true)
        } else if self.is_full() {
            ("This chat is full. Start a new one.".into(), true)
        } else if self.left < LITTLE_ROOM {
            let text = "This chat is almost full. The model will soon need a new one.";
            (text.into(), true)
        } else {
            let text = match (&self.model, &self.models.writer) {
                (Model::Away, _) => "The model is starting.".into(),
                (Model::Loading(percent), _) => {
                    alloc::format!("The model is loading, {percent} percent.")
                }
                (_, None) => "The model runs on this PC.".into(),
                (_, Some(model)) => {
                    let ip = model.server.ip();
                    alloc::format!("What you write goes to {ip} in your network.")
                }
            };
            (text, false)
        }
    }

    pub fn manager(&mut self, message: FromManager) {
        match message {
            FromManager::Computer(computer) => self.computer = computer,
            FromManager::Cell { index, cell } => {
                let index = usize::from(index);
                if index < self.cells.len() {
                    self.cells[index] = cell;
                } else if index == self.cells.len() {
                    self.cells.push(cell);
                }
            }
            FromManager::Hardware { text, last } => {
                if let Some(report) = self.hardware_parts.add(&text, last) {
                    self.hardware = Some(report);
                }
            }
            _ => {}
        }
    }

    pub fn network_connected(&mut self) {
        if let Some(addressing) = self.addressing {
            self.ask_network(NetworkRequest::Set(addressing));
        }
        self.effects.extend(self.models.network_connected());
    }

    pub fn network_lost(&mut self) {
        self.network = None;
        self.models.network_lost();
    }

    pub fn models_connected(&mut self) {
        self.effects.extend(self.models.connected());
    }

    pub fn models_lost(&mut self) {
        self.models.lost();
    }

    pub fn models(&mut self, event: ModelsEvent) {
        self.models.event(event);
    }

    pub fn network(&mut self, state: NetworkState) {
        self.network = Some(state);
    }

    pub fn fetcher_connected(&mut self) {
        self.can_fetch = true;
        self.probe = None;
    }

    pub fn fetcher_lost(&mut self) {
        self.can_fetch = false;
        self.probe = None;
    }

    pub fn fetched(&mut self, event: FetchEvent) {
        if self.probe != Some(Probe::Running) {
            return;
        }
        match event {
            FetchEvent::Found { id, .. } if id == self.probes => {
                self.probe = Some(Probe::Reached);
                self.effects.push(Effect::Fetch(FetchRequest::Stop));
            }
            FetchEvent::Failed { id, problem } if id == self.probes => {
                self.probe = Some(Probe::Failed(problem));
            }
            _ => {}
        }
    }

    pub fn settings_connected(&mut self) {
        self.is_hardware_saved = false;
        self.effects.extend(self.settings.connected());
    }

    pub fn settings(&mut self, event: SettingsEvent) {
        let (name, value) = match event {
            SettingsEvent::Value { name, value } => (name, value),
            SettingsEvent::Saving(Saving::Done)
            | SettingsEvent::AllSent
            | SettingsEvent::Disk(_)
            | SettingsEvent::DiskGone { .. } => return,
            SettingsEvent::ReportSaved(is_saved) => {
                self.is_hardware_saved = is_saved;
                return;
            }
            SettingsEvent::Saving(Saving::Fails) => {
                self.hint = Some("Your settings stay until you switch this PC off.".into());
                return;
            }
        };
        match self.settings.read(&name, &value) {
            Some(Setting::Keyboard(layout)) => self.layout = layout,
            Some(Setting::Address(addressing)) => self.use_addressing(addressing),
            Some(Setting::Model(model)) => self.effects.extend(self.models.restore(model)),
            None => {}
        }
    }

    fn save_models(&mut self) {
        let models = self.models.list();
        self.effects.extend(self.settings.models(models));
    }

    fn ask_network(&mut self, request: NetworkRequest) {
        self.effects.push(Effect::Network(request));
    }

    fn use_addressing(&mut self, addressing: Addressing) {
        self.addressing = Some(addressing);
        self.ask_network(NetworkRequest::Set(addressing));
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
        match call {
            Call::SetKeyboard(layout) => {
                self.layout = layout;
                self.effects.extend(self.settings.keyboard(layout));
            }
            Call::SetAddress(addressing) => {
                self.use_addressing(addressing);
                self.effects.extend(self.settings.address(addressing));
                if self.panel == Some(Panel::Network) {
                    self.focus = None;
                } else {
                    self.open_panel(Panel::Network);
                }
            }
            Call::FindModels(computer) => {
                if self.models.is_connected {
                    self.effects.extend(self.models.find(computer));
                } else {
                    self.hint = Some("The search is starting. Try again in a moment.".into());
                }
                self.open_panel(Panel::Models);
            }
            Call::ShowHardware => self.open_panel(Panel::Hardware),
            Call::Restart => self.effects.push(Effect::Manager(ToManager::Restart)),
            Call::ShutDown => self.effects.push(Effect::Manager(ToManager::ShutDown)),
        }
    }

    fn open_panel(&mut self, panel: Panel) {
        self.panel_scroll = Scroll::default();
        self.panel = Some(panel);
        self.focus = Some(match panel {
            Panel::Cells(cell) => Action::SelectCell(cell),
            Panel::Network if self.can_check() => Action::CheckNetwork,
            Panel::Models if self.can_find() => Action::Run(Call::FindModels(None)),
            Panel::Network | Panel::Models | Panel::Hardware => Action::ClosePanel,
        });
    }

    /// Without a working driver there is nothing to check.
    pub(crate) fn can_check(&self) -> bool {
        let state = self.network.as_ref();
        state.is_some_and(|state| state.hardware_address.is_some())
    }

    /// Without an address there is nobody to find.
    pub(crate) fn can_find(&self) -> bool {
        let state = self.network.as_ref();
        state.is_some_and(|state| state.address.is_some()) && !self.models.is_busy()
    }

    pub fn model_connected(&mut self) {
        self.model_lost();
        self.models.writer = None;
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
            }
            ModelEvent::By(writer) => {
                self.models.writer = writer;
                if self.is_answering()
                    && let Some(message) = self.messages.last_mut()
                {
                    message.writer = self.models.signature();
                }
            }
            ModelEvent::History {
                user,
                text,
                last,
                end,
            } => self.history(user, &text, last.then_some(end)),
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
                    self.left = if end == End::Full { 0 } else { left };
                    self.end_answer(end, speed);
                    self.model = Model::Ready;
                    self.read_answer(end);
                }
            }
        }
    }

    /// Whether the answer that is being written is a call and not for reading.
    pub(crate) fn is_calling(&self) -> bool {
        let answer = self.messages.last();
        answer.is_some_and(|answer| may_be_call(&answer.text))
            && !evolos_actions::meant(&self.asked).is_empty()
    }

    fn read_answer(&mut self, end: End) {
        if !self.is_calling() {
            return;
        }
        let Some(message) = self.messages.last_mut() else {
            return;
        };
        message.page = None;
        let answer = core::mem::take(&mut message.text);
        if end != End::Finished {
            return;
        }
        match wish::read(&answer, &self.asked, self.network.as_ref(), self.layout) {
            // The card that is open was there first.
            Answer::Call(call) if self.question.is_none() => {
                message.text = sentence(call);
                self.request(call, false);
            }
            _ => message.text = wish::UNUSABLE.into(),
        }
    }

    fn history(&mut self, user: bool, text: &str, end: Option<End>) {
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
            if !user
                && end.is_some()
                && let Answer::Call(call) = evolos_actions::read(&message.text)
            {
                message.text = sentence(call);
            }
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

    fn knows_messages(&self) -> bool {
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

    fn ask_model(&mut self, request: ModelRequest) {
        self.effects.push(Effect::Model(request));
    }

    fn end_answer(&mut self, end: End, speed: Speed) {
        if let Some(message) = self.messages.last_mut() {
            message.result = Some((end, speed));
        }
    }

    fn say(&mut self, author: Author, text: String) {
        let writer = (author == Author::Model).then(|| self.models.signature());
        self.messages.push(Message {
            author,
            text,
            writer: writer.flatten(),
            result: None,
            page: None,
        });
    }

    pub fn window(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Surface { width, height } => self.size = (width as i32, height as i32),
            WindowEvent::Devices { keyboard, .. } => self.keyboard = Some(keyboard),
            WindowEvent::Key(key) => self.key(key),
            WindowEvent::Pointer { x, y, pressed } => self.point((x as i32, y as i32), pressed),
            WindowEvent::Wheel(steps) => {
                const STEP: i32 = 78;
                let in_panel = self.panel.is_some() && self.panel_area.contains(self.pointer);
                let scroll = if in_panel {
                    &mut self.panel_scroll
                } else {
                    &mut self.scroll
                };
                scroll.by(steps
                    .saturating_neg()
                    .saturating_mul(STEP)
                    .clamp(-5000, 5000));
            }
            WindowEvent::Shown => {}
        }
    }

    fn point(&mut self, place: (i32, i32), button: bool) {
        self.pointer = place;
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
        }
        if !button
            && self.button
            && let Some(action) = self.pressed.take()
            && hit == Some(action)
        {
            self.focus = None;
            self.act(action);
            if matches!(
                action,
                Action::ToggleCells | Action::ToggleNetwork | Action::ToggleModels
            ) {
                self.focus = None;
            }
        }
        self.button = button;
    }

    fn key(&mut self, key: Key) {
        match key.usage {
            keys::ESCAPE => self.escape(),
            keys::TAB => self.move_focus(!key.shift),
            keys::LEFT | keys::RIGHT if self.question.is_some() => {
                self.move_focus(key.usage == keys::RIGHT);
            }
            keys::PAGE_UP | keys::PAGE_DOWN => {
                let scroll = if self.panel.is_some() && self.panel_scroll.limit > 0 {
                    &mut self.panel_scroll
                } else {
                    &mut self.scroll
                };
                let page = (scroll.height - BODY.1 * 2).max(BODY.1);
                scroll.by(if key.usage == keys::PAGE_UP {
                    -page
                } else {
                    page
                });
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

    fn escape(&mut self) {
        if self.question.is_some() {
            self.act(Action::Cancel);
        } else if self.panel.is_some() {
            self.act(Action::ClosePanel);
        } else if self.focus.is_some() {
            self.focus = None;
        } else if self.is_answering() {
            self.act(Action::Stop);
        }
    }

    fn move_focus(&mut self, forward: bool) {
        let mut places: Vec<Option<Action>> = self
            .hits
            .iter()
            .map(|&(_, action)| action)
            .filter(|action| !matches!(action, Action::Nothing | Action::Write))
            .map(Some)
            .collect();
        if self.question.is_none() && !self.is_covered() {
            places.insert(0, None);
        }
        let count = places.len();
        if count == 0 {
            return;
        }
        let now = places.iter().position(|&place| place == self.focus);
        let next = match (now, forward) {
            (Some(now), true) => now + 1,
            (Some(now), false) => now + count - 1,
            (None, _) => 0,
        };
        self.focus = places[next % count];
    }

    fn edit(&mut self, key: Key) {
        self.hint = None;
        const N: u8 = keys::A + 13;
        let word = key.control;
        let shortcut = key.control && !key.alt && !key.alt_graph;
        match key.usage {
            keys::ENTER | keys::KEYPAD_ENTER if !key.shift => self.act(Action::Send),
            keys::ENTER | keys::KEYPAD_ENTER => self.editor.insert('\n'),
            keys::BACKSPACE => self.editor.backspace(word),
            keys::DELETE => self.editor.delete(word),
            keys::LEFT => self.editor.left(word),
            keys::RIGHT => self.editor.right(word),
            keys::UP | keys::DOWN => self.move_line(key.usage == keys::DOWN),
            keys::HOME | keys::END => {
                let lines = self.field_lines().1;
                let line = lines[cursor_line(&lines, self.editor.cursor())].clone();
                self.editor.place(if key.usage == keys::HOME {
                    line.start
                } else {
                    self.line_end(&line)
                });
            }
            N if shortcut => self.act(Action::NewChat),
            _ => {
                if let Some(letter) = keyboard::letter(self.layout, key) {
                    self.editor.insert(letter);
                }
            }
        }
    }

    pub fn write(&mut self, letter: char) {
        self.editor.insert(letter);
    }

    /// Letters of the text field with their widths, and its lines.
    pub(crate) fn field_lines(&mut self) -> (Vec<(char, f32)>, Vec<Range<usize>>) {
        let style = BODY.style(Face::Regular);
        let letters: Vec<(char, f32)> = self
            .editor
            .letters()
            .iter()
            .map(|&letter| match letter {
                '\n' => (letter, 0.0),
                _ => (letter, self.fonts.glyph(style, letter).advance),
            })
            .collect();
        let lines = wrap(&letters, self.field.text.width as f32);
        (letters, lines)
    }

    /// The last place on a line. At a soft break, the place behind the last
    /// letter already belongs to the next line.
    fn line_end(&self, line: &Range<usize>) -> usize {
        let letters = self.editor.letters();
        let hard = line.end == letters.len() || letters[line.end] == '\n';
        if hard || line.is_empty() {
            line.end
        } else {
            line.end - 1
        }
    }

    fn move_line(&mut self, down: bool) {
        let (letters, lines) = self.field_lines();
        let line = cursor_line(&lines, self.editor.cursor());
        let x: f32 = letters[lines[line].start..self.editor.cursor()]
            .iter()
            .map(|(_, width)| width)
            .sum();
        let target = if down { line + 1 } else { line.wrapping_sub(1) };
        match lines.get(target) {
            Some(target) => self.place_cursor(&letters, target, x),
            None if down => self.editor.place(letters.len()),
            None => self.editor.place(0),
        }
    }

    fn place_cursor(&mut self, letters: &[(char, f32)], line: &Range<usize>, x: f32) {
        let mut left = 0.0;
        let end = self.line_end(line);
        let place = (line.start..end)
            .find(|&index| {
                let width = letters[index].1;
                left += width;
                left - width / 2.0 > x
            })
            .unwrap_or(end);
        self.editor.place(place);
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
            Action::NextLayout => {
                let layout = keyboard::next(self.layout);
                self.request(Call::SetKeyboard(layout), true);
            }
            Action::Run(call) => self.run(call),
            Action::Power => {
                self.question = Some(Question::Power);
                self.focus = Some(Action::Cancel);
            }
            Action::Cancel => {
                self.question = None;
                self.focus = None;
            }
            Action::Starter(index) => {
                self.focus = None;
                if self.model == Model::Ready {
                    self.ask(STARTERS[index].to_string());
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
            Action::ToggleCells if !matches!(self.panel, Some(Panel::Cells(_))) => {
                let chat = self.cells.iter().position(|cell| cell.name == "chat");
                self.open_panel(Panel::Cells(chat.unwrap_or(0)));
            }
            Action::ToggleNetwork if self.panel != Some(Panel::Network) => {
                self.open_panel(Panel::Network);
            }
            Action::ToggleModels if self.panel != Some(Panel::Models) => {
                self.open_panel(Panel::Models);
            }
            Action::ToggleCells
            | Action::ToggleNetwork
            | Action::ToggleModels
            | Action::ClosePanel => {
                self.panel = None;
                self.focus = None;
            }
            Action::SelectCell(index) => self.panel = Some(Panel::Cells(index)),
            Action::CheckNetwork => {
                self.ask_network(NetworkRequest::Check);
                if self.can_fetch {
                    self.probes = self.probes.wrapping_add(1);
                    self.probe = Some(Probe::Running);
                    self.effects.push(Effect::Fetch(FetchRequest::Get {
                        id: self.probes,
                        address: network::PROBE.into(),
                    }));
                }
                if self.panel != Some(Panel::Network) {
                    self.open_panel(Panel::Network);
                }
            }
            Action::UseModel(index) if self.models.needs_consent(index) => {
                self.question = Some(Question::UseModel(index));
                self.focus = Some(Action::Cancel);
            }
            Action::UseModel(index) | Action::AllowModel(index) => {
                self.question = None;
                self.focus = None;
                self.effects.extend(self.models.choose(index));
                self.save_models();
            }
            Action::RemoveModel(index) => {
                self.focus = None;
                self.effects.extend(self.models.remove(index));
                self.save_models();
            }
            Action::UseThisPc => {
                self.focus = None;
                self.effects.extend(self.models.only_this_pc());
                self.save_models();
            }
            Action::EndCell(index) => {
                let request = ToManager::EndCell(index as u8);
                self.effects.push(Effect::Manager(request));
            }
            Action::Crash => self.effects.push(Effect::Crash),
            Action::Write => {
                let (letters, lines) = self.field_lines();
                let area = self.field.text;
                let row = (self.pointer.1 - area.y).max(0) / BODY.1;
                let line = (row as usize + self.field.skipped).min(lines.len() - 1);
                let x = (self.pointer.0 - area.x) as f32;
                self.place_cursor(&letters, &lines[line], x);
            }
            Action::Nothing => {}
        }
    }

    fn send(&mut self) {
        let text = self.editor.text();
        if let Some(action) = command(&text) {
            self.editor.clear();
            self.act(action);
        } else if let Some(wish) = network::wish(&text) {
            match wish {
                Wish::Use(addressing) => {
                    self.editor.clear();
                    self.request(Call::SetAddress(addressing), true);
                }
                Wish::Unclear => {
                    let hint = alloc::format!("Write it like this: {}", network::EXAMPLE);
                    self.hint = Some(hint);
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
                    self.hint = Some(alloc::format!("{hint}{}", models::EXAMPLE));
                }
            }
        } else if self.can_send() {
            self.editor.clear();
            self.ask(text.trim().to_string());
        }
    }

    fn ask(&mut self, text: String) {
        let context = wish::context(&text, self.network.as_ref(), self.layout);
        for part in context.iter().flat_map(|context| parts(context)) {
            self.effects.push(Effect::Model(ModelRequest::Facts {
                chat: self.chat,
                text: part.to_string(),
            }));
        }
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
        self.asked.clone_from(&text);
        self.say(Author::User, text);
        self.say(Author::Model, String::new());
        self.model = Model::Reading { done: 0, total: 0 };
        self.scroll.follows = true;
    }

    fn new_chat(&mut self) {
        self.messages.clear();
        self.question = None;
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
        "show cells" | "about this pc" => Some(Action::ToggleCells),
        "hardware" | "show hardware" | "show devices" | "show drivers" => {
            Some(Action::Run(Call::ShowHardware))
        }
        "network" | "show network" => Some(Action::ToggleNetwork),
        "models" | "show models" => Some(Action::ToggleModels),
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
mod tests {
    use super::*;
    use crate::{hardware::tests::REPORT, models::tests::model, network::tests::online};
    use evolos_actions::RemoteComputer;
    use evolos_protocol::FetchProblem;
    use std::vec;

    fn press(app: &mut App, usage: u8) {
        app.window(WindowEvent::Key(Key {
            usage,
            ..Key::default()
        }));
        app.view();
    }

    fn write(app: &mut App, text: &str) {
        for letter in text.chars() {
            press(
                app,
                match letter {
                    ' ' => keys::SPACE,
                    '\n' => keys::ENTER,
                    letter => keys::A + (letter as u8 - b'a'),
                },
            );
        }
    }

    fn click(app: &mut App, action: Action) {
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
    fn caused(app: &mut App) -> Vec<Effect> {
        let mut effects = app.take_effects();
        effects.retain(|effect| !matches!(effect, Effect::Settings(_)));
        effects
    }

    fn is_shown(app: &mut App, action: Action) -> bool {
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

    fn ready(chat: u32) -> ModelEvent {
        ModelEvent::Ready {
            name: "Test".into(),
            chat,
            left: 100,
        }
    }

    fn text(chat: u32, text: &str) -> ModelEvent {
        ModelEvent::Text {
            chat,
            text: text.into(),
        }
    }

    fn done(chat: u32, end: End, left: u8) -> ModelEvent {
        ModelEvent::Done {
            chat,
            end,
            left,
            speed: Speed::default(),
        }
    }

    fn started() -> App {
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

    fn say(chat: u32, text: &str) -> Effect {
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
        click(&mut app, Action::Power);
        assert!(!is_shown(&mut app, Action::NewChat), "the card covers all");
        click(&mut app, Action::Run(Call::ShutDown));
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::ShutDown)]);
    }

    #[test]
    fn the_chat_switches_the_keyboard() {
        let mut app = started();
        app.model(ready(1));
        app.take_effects();
        write(&mut app, "switch keyboard to german\n");
        assert_eq!(app.layout, Layout::German);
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
            Action::ToggleModels,
            Action::ToggleNetwork,
            Action::Power,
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
        assert_eq!((app.panel, app.focus), (None, None));
        while app.focus != Some(Action::Power) {
            press(&mut app, keys::TAB);
        }
        press(&mut app, keys::SPACE);
        press(&mut app, keys::LEFT);
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::Restart)]);
    }

    #[test]
    fn cells_can_be_restarted() {
        let mut app = started();
        click(&mut app, Action::ToggleCells);
        assert_eq!(app.panel, Some(Panel::Cells(1)));
        assert!(is_shown(&mut app, Action::Crash));
        click(&mut app, Action::SelectCell(2));
        assert!(!is_shown(&mut app, Action::Crash));
        click(&mut app, Action::EndCell(2));
        let effect = Effect::Manager(ToManager::EndCell(2));
        assert_eq!(app.take_effects(), [effect]);
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.panel, None);
    }

    #[test]
    fn the_hardware_is_shown() {
        let mut app = started();
        write(&mut app, "show hardware\n");
        assert_eq!(app.panel, Some(Panel::Hardware));
        assert_eq!(app.take_effects(), []);
        app.view();
        let empty = app.panel_scroll.limit;
        for part in [&REPORT[..30], &REPORT[30..]] {
            app.manager(FromManager::Hardware {
                text: part.into(),
                last: part.len() != 30,
            });
        }
        assert_eq!(app.hardware.as_deref(), Some(REPORT));
        app.settings(SettingsEvent::ReportSaved(true));
        assert!(app.is_hardware_saved && !app.status().1);
        app.settings_connected();
        assert!(!app.is_hardware_saved, "the service says it again");
        app.manager(FromManager::Hardware {
            text: REPORT.to_string() + &"Sound: Intel\n".repeat(200),
            last: true,
        });
        app.view();
        assert!(app.panel_scroll.limit > empty);
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.panel, None);

        click(&mut app, Action::ToggleCells);
        app.view();
        app.panel_scroll.by(i32::MAX / 2);
        click(&mut app, Action::Run(Call::ShowHardware));
        assert_eq!(app.panel, Some(Panel::Hardware));
        click(&mut app, Action::ToggleCells);
        assert_eq!(app.panel, Some(Panel::Cells(1)));
    }

    fn facts(chat: u32, app: &App, question: &str) -> Vec<Effect> {
        let context = wish::context(question, app.network.as_ref(), app.layout).unwrap();
        let facts = |text: &str| {
            Effect::Model(ModelRequest::Facts {
                chat,
                text: text.into(),
            })
        };
        parts(&context).map(facts).collect()
    }

    fn enter(app: &mut App, text: &str) {
        text.chars().for_each(|letter| app.editor.insert(letter));
        press(app, keys::ENTER);
    }

    fn usual() -> Addressing {
        match network::wish(network::EXAMPLE) {
            Some(Wish::Use(addressing)) => addressing,
            other => panic!("{other:?}"),
        }
    }

    const AUTOMATIC: Call = Call::SetAddress(Addressing::Automatic);

    fn set(addressing: Addressing) -> Effect {
        Effect::Network(NetworkRequest::Set(addressing))
    }

    #[test]
    fn the_network_can_be_checked() {
        let mut app = started();
        click(&mut app, Action::ToggleNetwork);
        assert_eq!(app.panel, Some(Panel::Network));
        assert!(
            !is_shown(&mut app, Action::CheckNetwork),
            "nothing is known"
        );
        app.network(online());
        assert!(!is_shown(&mut app, Action::Run(AUTOMATIC)));
        click(&mut app, Action::CheckNetwork);
        assert_eq!(app.take_effects(), [Effect::Network(NetworkRequest::Check)]);
        click(&mut app, Action::ToggleCells);
        assert_eq!(app.panel, Some(Panel::Cells(1)));
        write(&mut app, "network\n");
        assert_eq!(app.panel, Some(Panel::Network));
        assert_eq!(app.focus, Some(Action::CheckNetwork));
        press(&mut app, keys::ESCAPE);
        write(&mut app, "check network\n");
        assert_eq!(app.take_effects(), [Effect::Network(NetworkRequest::Check)]);
        assert_eq!(app.panel, Some(Panel::Network));
    }

    #[test]
    fn a_check_reaches_for_github() {
        let mut app = started();
        app.network(online());
        assert_eq!(app.probe, None);
        app.fetcher_connected();
        assert_eq!(app.take_effects(), [], "never without being asked");
        let get = |id| {
            let address = network::PROBE.into();
            Effect::Fetch(FetchRequest::Get { id, address })
        };
        write(&mut app, "check network\n");
        let check = Effect::Network(NetworkRequest::Check);
        assert_eq!(app.take_effects(), [check.clone(), get(1)]);
        assert_eq!(app.probe, Some(Probe::Running));
        app.fetched(FetchEvent::Found { id: 1, size: 9 });
        assert_eq!(app.probe, Some(Probe::Reached));
        assert_eq!(app.take_effects(), [Effect::Fetch(FetchRequest::Stop)]);
        let problem = FetchProblem::Broken;
        app.fetched(FetchEvent::Failed { id: 1, problem });
        assert_eq!(app.probe, Some(Probe::Reached), "it broke afterwards");

        click(&mut app, Action::CheckNetwork);
        assert_eq!(app.take_effects(), [check, get(2)]);
        let problem = FetchProblem::Date;
        app.fetched(FetchEvent::Failed { id: 1, problem });
        assert_eq!(app.probe, Some(Probe::Running), "an old answer");
        app.fetched(FetchEvent::Failed { id: 2, problem });
        assert_eq!(app.probe, Some(Probe::Failed(problem)));
        app.fetcher_lost();
        assert_eq!(app.probe, None);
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
        assert_eq!(app.panel, Some(Panel::Network));

        app.network_lost();
        app.network_connected();
        assert_eq!(app.take_effects(), [set(usual())], "a new cell is told");
        let state = NetworkState {
            automatic: false,
            ..online()
        };
        app.network(state);
        click(&mut app, Action::Run(AUTOMATIC));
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
        app.network(online());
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
        exchange(
            &mut app,
            "My keyboard mixes up some letters",
            GERMAN,
            End::Finished,
        );
        assert_eq!(app.layout, Layout::Us, "nobody named a layout");
        enter(&mut app, "My German keyboard mixes up some letters");
        app.model(text(0, &GERMAN[..20]));
        app.view();
        assert!(app.is_calling(), "nobody has to read this");
        app.model(text(0, &GERMAN[20..]));
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.layout, Layout::German);
        let answer = &app.messages.last().unwrap().text;
        assert_eq!(answer, "The keyboard layout is now German.");
        let us = GERMAN.replace("german", "us");
        exchange(&mut app, "Change my keyboard", &us, End::Finished);
        assert_eq!(app.layout, Layout::Us);

        app.take_effects();
        exchange(&mut app, "Can you reboot?", RESTART, End::Finished);
        assert_eq!(app.question, Some(Question::Call(Call::Restart)));
        press(&mut app, keys::ENTER);
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
        exchange(&mut app, "Can you reboot?", RESTART, End::Finished);
        click(&mut app, Action::Run(Call::Restart));
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::Restart)]);
    }

    #[test]
    fn the_model_decides_nothing() {
        let mut app = started();
        for (ask, answer) in [
            ("Fix my internet", ADDRESS),
            ("Fix my internet", RESTART),
            ("Tell me a joke", DHCP),
            ("Tell me a joke", GERMAN),
            ("Is my keyboard German?", "Then write: set address 10.0.0.5"),
            ("Is my keyboard German?", "{\"name\": \"format\"}"),
        ] {
            exchange(&mut app, ask, answer, End::Finished);
            assert_eq!((app.question, app.take_effects()), (None, vec![]), "{ask}");
            assert_eq!(app.layout, Layout::Us);
        }
        exchange(&mut app, "Fix my internet", DHCP, End::Finished);
        assert_eq!(app.take_effects(), [], "a person has to agree");
        assert_eq!(app.question, Some(Question::Call(AUTOMATIC)));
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
            });
        }
        app.model(ready(0));
        assert_eq!(app.layout, Layout::Us);
        assert_eq!(app.messages[1].text, "The keyboard layout is now German.");
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
    }

    const SERVER: &str = "192.168.1.30:11434";
    const FIND: Action = Action::Run(Call::FindModels(None));

    fn allow() -> Effect {
        Effect::Network(NetworkRequest::Allow(SERVER.parse().unwrap()))
    }

    fn using(names: &[&str]) -> Effect {
        let models = names.iter().map(|name| model(SERVER, name)).collect();
        Effect::Models(ModelsRequest::Use(models))
    }

    fn with_models() -> App {
        let mut app = started();
        app.network(online());
        app.models_connected();
        write(&mut app, "find models\n");
        let search = Effect::Network(NetworkRequest::Search);
        assert_eq!(app.take_effects(), [search], "a person asked");
        assert_eq!(app.panel, Some(Panel::Models));
        assert!(!is_shown(&mut app, FIND), "it is already searching");
        for name in ["gemma3:4b", "qwen3:30b"] {
            app.models(ModelsEvent::Found(model(SERVER, name)));
        }
        app.models(ModelsEvent::Searched);
        assert!(is_shown(&mut app, FIND));
        app
    }

    #[test]
    fn another_model_answers_only_after_a_question() {
        let mut app = with_models();
        click(&mut app, Action::UseModel(0));
        assert_eq!(app.question, Some(Question::UseModel(0)));
        press(&mut app, keys::ENTER);
        assert_eq!((app.question, app.take_effects()), (None, vec![]));
        click(&mut app, Action::UseModel(0));
        click(&mut app, Action::AllowModel(0));
        assert_eq!(caused(&mut app), [allow(), using(&["gemma3:4b"])]);
        app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
        assert!(app.status().0.contains("192.168.1.30"));
        click(&mut app, Action::UseModel(1));
        assert_eq!(app.question, None, "once for each server");
        let both = using(&["qwen3:30b", "gemma3:4b"]);
        assert_eq!(caused(&mut app), [allow(), both.clone()]);

        app.network_connected();
        app.models_connected();
        assert_eq!(app.take_effects(), [allow(), both], "new cells are told");
        click(&mut app, Action::RemoveModel(0));
        assert_eq!(caused(&mut app), [using(&["qwen3:30b"])]);
        click(&mut app, Action::UseThisPc);
        assert_eq!(caused(&mut app), [using(&[])]);
        app.model(ModelEvent::By(None));
        assert_eq!(app.status().0, "The model runs on this PC.");
    }

    fn saved(app: &mut App) -> Vec<(String, String)> {
        let effects = app.take_effects().into_iter();
        effects
            .filter_map(|effect| match effect {
                Effect::Settings(SettingsRequest::Set { name, value }) => Some((name, value)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn settings_survive_a_restart() {
        let mut app = with_models();
        app.act(Action::AllowModel(0));
        app.act(Action::UseModel(1));
        app.act(Action::NextLayout);
        app.act(Action::Run(Call::SetAddress(usual())));
        assert!(!saved(&mut app).is_empty());
        app.settings_connected();
        let settings = saved(&mut app);

        let mut app = started();
        for (name, value) in settings {
            app.settings(SettingsEvent::Value { name, value });
        }
        assert_eq!(app.layout, Layout::German);
        let effects = app.take_effects();
        assert!(effects.contains(&set(usual())) && effects.contains(&allow()));
        assert!(app.question.is_none() && app.panel.is_none() && !app.status().1);
        app.network_connected();
        app.models_connected();
        let both = using(&["qwen3:30b", "gemma3:4b"]);
        assert_eq!(app.take_effects(), [set(usual()), allow(), both]);

        app.act(Action::UseThisPc);
        let value = SettingsEvent::Value {
            name: "model.1".into(),
            value: alloc::format!("{SERVER} gemma3:4b"),
        };
        app.settings(value);
        assert!(!app.models.has_chosen(), "the last word counts");
        app.settings(SettingsEvent::Saving(Saving::Done));
        assert!(!app.status().1);
        app.settings(SettingsEvent::Saving(Saving::Fails));
        assert!(app.status().1);
    }

    #[test]
    fn every_answer_names_its_writer() {
        let mut app = with_models();
        app.act(Action::AllowModel(0));
        press(&mut app, keys::ESCAPE);
        app.take_effects();
        let writer = |app: &App| app.messages.last().unwrap().writer.clone();
        app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
        write(&mut app, "hello\n");
        let ip = model(SERVER, "").server.ip().to_string();
        assert_eq!(writer(&app).unwrap(), alloc::format!("gemma3:4b on {ip}"));
        app.model(ModelEvent::By(None));
        assert_eq!(writer(&app).unwrap(), "This PC");
        app.model(text(0, "Hi"));
        app.model(done(0, End::Finished, 90));
        app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
        assert_eq!(writer(&app).unwrap(), "This PC", "it is already written");
        app.act(Action::UseThisPc);
        app.model(ModelEvent::By(None));
        write(&mut app, "hello\n");
        assert_eq!(writer(&app), None, "nothing special");
    }

    #[test]
    fn a_computer_is_asked_by_hand() {
        let mut app = started();
        app.network(online());
        enter(&mut app, models::EXAMPLE);
        assert!(app.status().1, "nobody is there to ask");
        assert_eq!(app.take_effects(), []);
        app.models_connected();
        press(&mut app, keys::ESCAPE);
        enter(&mut app, "connect to 192.168.1.30:11434");
        let ask = Effect::Models(ModelsRequest::Ask(SERVER.parse().unwrap()));
        assert_eq!(app.take_effects(), [allow(), ask]);
        press(&mut app, keys::ESCAPE);
        enter(&mut app, "connect to 203.0.113.7");
        assert!(app.status().0.contains(models::EXAMPLE));
        assert_eq!(app.take_effects(), []);
    }

    #[test]
    fn the_model_may_only_propose_a_search() {
        let mut app = started();
        app.models_connected();
        let find = r#"{"name": "find_models", "arguments": {}}"#;
        exchange(&mut app, "Connect to my Ollama", find, End::Finished);
        assert_eq!(app.take_effects(), [], "a person has to agree");
        click(&mut app, FIND);
        let search = Effect::Network(NetworkRequest::Search);
        assert_eq!(app.take_effects(), [search]);
    }

    #[test]
    fn what_the_cells_cover_cannot_be_used() {
        let mut app = started();
        app.window(WindowEvent::Surface {
            width: 800,
            height: 600,
        });
        click(&mut app, Action::ToggleCells);
        assert!(is_shown(&mut app, Action::Power));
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
        let lines = app.field_lines().1;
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
        app.network(online());
        for number in 0..200 {
            let name = "long name ".repeat(number % 11);
            app.models(ModelsEvent::Found(model("10.0.0.1:1", &name)));
        }
        app.act(Action::AllowModel(9));
        app.model(ModelEvent::By(Some(model("10.0.0.1:1", &"w".repeat(100)))));
        app.hardware = Some(REPORT.repeat(9) + &"x".repeat(2000));
        for (width, height) in [(0, 0), (1, 1), (320, 200), (640, 480), (5000, 300)] {
            app.window(WindowEvent::Surface { width, height });
            for question in [
                None,
                Some(Question::Power),
                Some(Question::NewChat),
                Some(Question::Call(Call::SetAddress(usual()))),
                Some(Question::Call(Call::Restart)),
                Some(Question::Call(FIND_THERE)),
                Some(Question::UseModel(9)),
                Some(Question::UseModel(usize::MAX)),
            ] {
                app.question = question;
                for panel in [
                    None,
                    Some(Panel::Cells(99)),
                    Some(Panel::Network),
                    Some(Panel::Models),
                    Some(Panel::Hardware),
                ] {
                    app.panel = panel;
                    app.view();
                }
            }
        }
    }
}
