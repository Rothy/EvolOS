//! What the user sees and does, without drawing it.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::ops::Range;
use evolos_protocol::{
    CellInfo, CellState, Computer, End, FromManager, Key, ModelEvent, ModelRequest, Speed,
    ToManager, WindowEvent, keys, parts,
};

use evolos_elements::{
    font::{Face, Fonts, wrap},
    layout::Page,
    paint::Rect,
    style::BODY,
};

use crate::{
    editor::{Editor, cursor_line},
    keyboard::Layout,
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
    UseLayout(Layout),
    /// Opens the question whether to switch off.
    Power,
    ShutDown,
    Restart,
    Cancel,
    Starter(usize),
    Latest,
    ToggleCells,
    CloseCells,
    SelectCell(usize),
    EndCell(usize),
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
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Model(ModelRequest),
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

    pub(crate) messages: Vec<Message>,
    pub(crate) editor: Editor,
    pub(crate) model: Model,
    pub(crate) model_name: String,
    /// Free room in this conversation, in percent.
    pub(crate) left: u8,
    chat: u32,
    /// The model was connected and has not said yet what it knows.
    first_ready: bool,
    restored: bool,
    /// The next part of history continues the last message.
    history_open: bool,

    /// The cell with its details, while the panel is open.
    pub(crate) panel: Option<usize>,
    pub(crate) question: Option<Question>,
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
            messages: Vec::new(),
            editor: Editor::default(),
            model: Model::Away,
            model_name: String::new(),
            left: 100,
            chat: 0,
            first_ready: false,
            restored: false,
            history_open: false,
            panel: None,
            question: None,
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
        let failed = self
            .cells
            .iter()
            .any(|cell| cell.name == "model" && cell.state == CellState::Failed);
        if self.keyboard == Some(false) {
            ("Connect a USB keyboard to write.".into(), true)
        } else if failed {
            (
                "The model cell has failed. Open the cells at the top left to start it.".into(),
                true,
            )
        } else if let Model::Unavailable(reason) = &self.model {
            (alloc::format!("There is no model: {reason}."), true)
        } else if self.is_full() {
            ("This chat is full. Start a new one.".into(), true)
        } else if self.left < LITTLE_ROOM {
            let text = "This chat is almost full. The model will soon need a new one.";
            (text.into(), true)
        } else {
            match self.model {
                Model::Away => ("The model is starting.".into(), false),
                Model::Loading(percent) => (
                    alloc::format!("The model is loading, {percent} percent."),
                    false,
                ),
                _ => (
                    "The model runs on this PC, without a network.".into(),
                    false,
                ),
            }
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
            _ => {}
        }
    }

    pub fn model_connected(&mut self) {
        self.model_lost();
        self.first_ready = true;
        self.restored = false;
        self.history_open = false;
    }

    pub fn model_lost(&mut self) {
        if self.is_answering() {
            self.end_answer(End::Stopped, Speed::default());
        }
        self.model = Model::Away;
    }

    pub fn model(&mut self, event: ModelEvent) {
        match event {
            ModelEvent::Loading(percent) => self.model = Model::Loading(percent.min(100)),
            ModelEvent::Unavailable(reason) => self.model = Model::Unavailable(reason),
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
                }
            }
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
            self.model = Model::Ready;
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
        self.messages.push(Message {
            author,
            text,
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
            if action == Action::ToggleCells {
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
            self.act(Action::CloseCells);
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
                if let Some(letter) = self.layout.letter(key) {
                    self.editor.insert(letter);
                }
            }
        }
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
            Action::NextLayout => self.layout = self.layout.next(),
            Action::UseLayout(layout) => self.layout = layout,
            Action::Power => {
                self.question = Some(Question::Power);
                self.focus = Some(Action::Cancel);
            }
            Action::ShutDown => self.effects.push(Effect::Manager(ToManager::ShutDown)),
            Action::Restart => self.effects.push(Effect::Manager(ToManager::Restart)),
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
                        .for_each(|letter| self.editor.insert(letter));
                }
            }
            Action::Latest => {
                self.scroll.follows = true;
                self.focus = None;
            }
            Action::ToggleCells if self.panel.is_none() => {
                self.panel_scroll = Scroll::default();
                let chat = self.cells.iter().position(|cell| cell.name == "chat");
                let chat = chat.unwrap_or(0);
                self.panel = Some(chat);
                self.focus = Some(Action::SelectCell(chat));
            }
            Action::ToggleCells | Action::CloseCells => {
                self.panel = None;
                self.focus = None;
            }
            Action::SelectCell(index) => self.panel = Some(index),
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
        if let Some(action) = command(&self.editor.text()) {
            self.editor.clear();
            self.act(action);
        } else if self.can_send() {
            let text = self.editor.text().trim().to_string();
            self.editor.clear();
            self.ask(text);
        }
    }

    fn ask(&mut self, text: String) {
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
        other => wanted_layout(other).map(Action::UseLayout),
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
        click(&mut app, Action::ShutDown);
        assert_eq!(app.take_effects(), [Effect::Manager(ToManager::ShutDown)]);
    }

    #[test]
    fn the_chat_switches_the_keyboard() {
        let mut app = started();
        app.model(ready(1));
        app.take_effects();
        write(&mut app, "switch keyboard to german\n");
        assert_eq!(app.layout, Layout::German);
        assert_eq!(app.take_effects(), [], "the model is not asked");
        for text in ["Switch Kezboard to US!", "english keyboard layout, please"] {
            assert_eq!(command(text), Some(Action::UseLayout(Layout::Us)), "{text}");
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
        for action in [Action::ToggleCells, Action::Power, Action::Starter(2)] {
            assert!(seen.contains(&action), "{action:?}");
        }
        write(&mut app, "show cells\n");
        assert_eq!(app.focus, Some(Action::SelectCell(1)));
        let mut seen = vec![];
        while !seen.contains(&app.focus) {
            seen.push(app.focus);
            press(&mut app, keys::TAB);
        }
        for action in [Action::CloseCells, Action::EndCell(1), Action::Crash] {
            assert!(seen.contains(&Some(action)), "{action:?}");
        }
        while app.focus != Some(Action::CloseCells) {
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
        assert_eq!(app.panel, Some(1));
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
        let mut app = started();
        app.model(ModelEvent::Text {
            chat: 0,
            text: "nobody asked".into(),
        });
        assert!(app.messages.is_empty());
        write(&mut app, "x\n");
        app.model(text(0, &"unbreakable".repeat(200)));
        app.act(Action::ToggleCells);
        app.act(Action::SelectCell(99));
        for (width, height) in [(0, 0), (1, 1), (320, 200), (640, 480), (5000, 300)] {
            app.window(WindowEvent::Surface { width, height });
            for question in [None, Some(Question::Power), Some(Question::NewChat)] {
                app.question = question;
                app.view();
            }
        }
    }
}
