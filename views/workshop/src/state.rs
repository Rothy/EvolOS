//! What the view knows and what a person does in it, without drawing it.

use alloc::{string::String, vec::Vec};
use core::mem;
use evolos_actions::Layout;
use evolos_elements::{
    editor::Editor,
    flow::{Scroll, Stop, is_at_end, next_stop},
    font::Fonts,
    layout::Page,
    paint::Rect,
    scene::hit_at,
};
use evolos_protocol::{
    Key, MAX_WORDS, Paper, Step, UsbDevice, WorkshopEvent, WorkshopRequest, WorkshopState, keys,
};
use evolos_setup::keyboard;

const PAPERS: usize = 9;
/// Pixels for each press of an arrow key.
const LINE: i32 = 52;
/// Letters that a person can write to the model.
const LETTERS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    /// Leaves a driver that works.
    Done,
    /// Opens the setup, where the models are.
    ChooseModel,
    /// Takes the device that waits and forgets the old one.
    Replace,
    /// Goes on with the old one.
    Keep,
    /// Begins again with the same device.
    StartOver,
    /// The model is right about the device and can build the driver.
    Yes,
    /// The text field.
    Write,
    /// The model gets what the person wrote.
    Send,
    GoOn,
    /// Shows the picture of the camera on trial.
    OpenCamera,
    Works,
    DoesNotWork,
    Stop,
    /// Shows or hides what the models wrote.
    ShowWork,
}

/// What the program does for the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Tell(WorkshopRequest),
    /// The person agreed to it before: the manager gets this program for this
    /// device.
    Start {
        device: UsbDevice,
        program: String,
    },
    /// The manager ends the driver.
    End,
    /// The model stops its answer.
    StopModel,
}

pub struct Workshop {
    pub(crate) state: WorkshopState,
    papers: [String; PAPERS],
    /// Another device that the person wants a driver for.
    pub(crate) waiting: Option<UsbDevice>,
    /// The strong model that is asked first, empty if there is none.
    pub(crate) model: String,
    /// How much the model has written, in bytes.
    pub(crate) written: usize,
    pub(crate) words: Editor,
    pub(crate) shows_work: bool,
    /// Drivers for this device may start after their review.
    has_agreed: bool,
    /// The person went to choose a strong model.
    needs_model: bool,
    /// The program as it was drawn last, for this width.
    pub(crate) program: Option<(i32, Page)>,
    orders: Vec<Order>,
    pub(crate) scroll: Scroll,
    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
}

impl Default for Workshop {
    fn default() -> Self {
        Workshop {
            state: WorkshopState::default(),
            papers: Default::default(),
            waiting: None,
            model: String::new(),
            written: 0,
            words: Editor::new(LETTERS),
            shows_work: false,
            has_agreed: false,
            needs_model: false,
            program: None,
            orders: Vec::new(),
            scroll: Scroll::default(),
            focus: None,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
        }
    }
}

impl Workshop {
    /// The person wants a driver for this device.
    pub fn open(&mut self, device: UsbDevice) {
        self.leave_page();
        self.waiting = None;
        let step = self.state.step;
        // EvolOS keeps a finished driver, so nothing gets lost.
        let is_over = matches!(step, Step::Empty | Step::Works | Step::Impossible);
        if is_over || step == Step::Question && !self.is_about(&device) {
            self.begin(device);
        } else if !self.is_about(&device) {
            self.waiting = Some(device);
        }
    }

    fn begin(&mut self, device: UsbDevice) {
        self.words.clear();
        self.shows_work = false;
        self.has_agreed = false;
        self.needs_model = false;
        self.tell(WorkshopRequest::Begin(device));
    }

    /// The same device can come back at another place.
    pub fn is_about(&self, device: &UsbDevice) -> bool {
        self.state.step != Step::Empty && self.state.device.ids() == device.ids()
    }

    pub fn step(&self) -> Step {
        self.state.step
    }

    /// Nothing goes on before the person does something.
    pub fn needs_person(&self) -> bool {
        let step = self.state.step;
        !step.is_working() && !matches!(step, Step::Empty | Step::Works)
    }

    pub fn device(&self) -> &UsbDevice {
        &self.state.device
    }

    pub fn event(&mut self, event: WorkshopEvent) {
        match event {
            WorkshopEvent::State(state) => self.go_to(state),
            WorkshopEvent::Paper { paper, text, first } => {
                if paper == Paper::Program {
                    self.program = None;
                }
                let old = &mut self.papers[paper as usize];
                if first {
                    old.clear();
                }
                old.push_str(&text);
            }
            WorkshopEvent::Ask { .. } => {}
        }
    }

    fn go_to(&mut self, state: WorkshopState) {
        let before = mem::replace(&mut self.state, state).step;
        let step = self.state.step;
        if before.is_trying() && !step.is_trying() {
            self.orders.push(Order::End);
        }
        if step == before {
            return;
        }
        self.leave_page();
        self.written = 0;
        if step == Step::Trying && self.has_agreed {
            self.orders.push(Order::Start {
                device: self.state.device.clone(),
                program: self.paper(Paper::Program).into(),
            });
        }
    }

    pub fn lost(&mut self) {
        // Nobody watches over the driver any more.
        if self.state.step.is_trying() {
            self.orders.push(Order::End);
        }
        self.leave_page();
        self.waiting = None;
        self.has_agreed = false;
        self.needs_model = false;
        self.state = WorkshopState::default();
        self.papers = Default::default();
        self.program = None;
    }

    pub fn set_model(&mut self, name: String) {
        self.model = name;
        if self.needs_model && !self.model.is_empty() {
            self.needs_model = false;
            if self.state.step == Step::Stuck {
                self.tell(WorkshopRequest::GoOn);
            }
        }
    }

    /// The work goes on as soon as there is a strong model.
    pub fn needs_model(&self) -> bool {
        self.needs_model
    }

    pub fn add_written(&mut self, bytes: usize) {
        self.written += bytes;
    }

    pub fn take_orders(&mut self) -> Vec<Order> {
        mem::take(&mut self.orders)
    }

    pub fn paper(&self, paper: Paper) -> &str {
        &self.papers[paper as usize]
    }

    fn tell(&mut self, request: WorkshopRequest) {
        self.orders.push(Order::Tell(request));
    }

    /// The next page begins at its top, and Enter does nothing there at first.
    fn leave_page(&mut self) {
        self.scroll = Scroll::default();
        self.focus = None;
        self.pressed = None;
    }

    /// The program itself opens other views and keeps a driver that works.
    pub fn act(&mut self, action: Action) {
        match action {
            Action::Close | Action::Keep => self.waiting = None,
            Action::ChooseModel => {
                self.waiting = None;
                self.needs_model = true;
            }
            Action::Replace => {
                if let Some(device) = self.waiting.take() {
                    self.begin(device);
                }
            }
            Action::Done => {}
            Action::StartOver => self.begin(self.state.device.clone()),
            Action::Yes => {
                self.words.clear();
                self.build();
            }
            Action::Write => {
                self.focus = Some(Action::Write);
                return;
            }
            Action::Send if self.words.is_blank() => return,
            Action::Send if self.state.step.is_trying() => self.does_not_work(),
            Action::Send => self.build(),
            Action::GoOn => {
                self.has_agreed = true;
                self.tell(WorkshopRequest::GoOn);
            }
            Action::Works => self.tell(WorkshopRequest::Works),
            Action::DoesNotWork => self.does_not_work(),
            Action::Stop if self.state.step.is_asking() => {
                // The end of the answer comes back to the workshop.
                self.orders.push(Order::StopModel);
            }
            Action::Stop => {
                if self.state.step.is_trying() {
                    self.orders.push(Order::End);
                }
                self.tell(WorkshopRequest::Stop);
            }
            Action::OpenCamera => return,
            Action::ShowWork => {
                self.shows_work = !self.shows_work;
                return;
            }
        }
        self.leave_page();
    }

    fn build(&mut self) {
        self.has_agreed = true;
        let words = self.take_words();
        self.tell(WorkshopRequest::Build { words });
    }

    fn does_not_work(&mut self) {
        self.has_agreed = true;
        let words = self.take_words();
        self.tell(WorkshopRequest::DoesNotWork { words });
    }

    fn take_words(&mut self) -> String {
        let mut words = self.words.text();
        words.truncate(words.floor_char_boundary(MAX_WORDS));
        self.words.clear();
        words
    }

    pub fn wheel(&mut self, steps: i32) {
        self.scroll.wheel(steps);
    }

    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
        let hit = hit_at(&self.hits, place);
        self.hover = hit;
        let was_pressed = mem::replace(&mut self.button, button);
        if button && !was_pressed {
            self.pressed = hit;
        }
        if button || !was_pressed {
            return None;
        }
        let action = self.pressed.take().filter(|&action| hit == Some(action))?;
        self.focus = None;
        if action == Action::Write {
            self.focus = Some(action);
            self.words.point(fonts, place);
            return None;
        }
        Some(action)
    }

    pub fn key(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) -> Option<Action> {
        let writes = self.focus == Some(Action::Write);
        match key.usage {
            keys::ESCAPE if self.waiting.is_some() => return Some(Action::Keep),
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => self.scroll.page(key.usage == keys::PAGE_DOWN),
            keys::ENTER | keys::KEYPAD_ENTER if writes => return Some(Action::Send),
            _ if writes => {
                if let Some(edit) = keyboard::edit(layout, key) {
                    self.words.edit(fonts, edit);
                }
            }
            keys::LEFT | keys::RIGHT => self.move_focus(key.usage == keys::RIGHT),
            keys::UP => self.scroll.by(-LINE),
            keys::DOWN => self.scroll.by(LINE),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE => return self.focus,
            _ => {}
        }
        None
    }

    /// Whether the Tab key would leave the view. A dialog keeps it.
    pub fn is_at_end(&self, forward: bool) -> bool {
        self.waiting.is_none() && is_at_end(&self.stops, self.focus, forward)
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        if self.waiting.is_none() {
            self.focus = None;
        }
    }

    pub fn move_focus(&mut self, forward: bool) {
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            if stop.clip == self.scroll.area {
                self.scroll.show(&stop);
            }
        }
    }
}
