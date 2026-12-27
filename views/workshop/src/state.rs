//! What the view knows and what a person does in it, without drawing it.

use alloc::{string::String, vec::Vec};
use core::mem;
use evolos_elements::{
    flow::{Scroll, Stop, is_at_end, next_stop},
    layout::Page,
    paint::Rect,
    scene::hit_at,
};
use evolos_protocol::{
    Key, Paper, Step, UsbDevice, WorkshopEvent, WorkshopRequest, WorkshopState, keys,
};

const PAPERS: usize = 6;
/// Pixels for each press of an arrow key.
const LINE: i32 = 52;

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
    Find,
    Load,
    UseFile,
    Describe,
    /// How often the model may correct the program.
    Corrections(u8),
    Write,
    Try,
    Works,
    DoesNotWork,
    More,
    Stop,
}

/// What the program does for the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Tell(WorkshopRequest),
    /// The person agreed: the manager gets this program for this device.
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
    pub(crate) corrections: u8,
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
            corrections: 3,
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
        // EvolOS keeps a finished driver, so nothing gets lost.
        let is_free = matches!(self.state.step, Step::Empty | Step::Works);
        match self.is_about(&device) {
            true => {}
            false if is_free => self.tell(WorkshopRequest::Begin(device)),
            false => self.waiting = Some(device),
        }
    }

    /// The same device can come back at another place.
    pub fn is_about(&self, device: &UsbDevice) -> bool {
        let ids = |it: &UsbDevice| (it.vendor, it.product);
        self.state.step != Step::Empty && ids(&self.state.device) == ids(device)
    }

    pub fn step(&self) -> Step {
        self.state.step
    }

    pub fn device(&self) -> &UsbDevice {
        &self.state.device
    }

    pub fn event(&mut self, event: WorkshopEvent) {
        match event {
            WorkshopEvent::State(state) => {
                if is_running(self.state.step) && !is_running(state.step) {
                    self.orders.push(Order::End);
                }
                if state.step != self.state.step {
                    self.leave_page();
                    self.written = 0;
                }
                self.state = state;
            }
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

    pub fn lost(&mut self) {
        // Nobody watches over the driver any more.
        if is_running(self.state.step) {
            self.orders.push(Order::End);
        }
        self.leave_page();
        self.waiting = None;
        self.state = WorkshopState::default();
        self.papers = Default::default();
        self.program = None;
    }

    pub fn set_model(&mut self, name: String) {
        self.model = name;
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
        let corrections = self.corrections;
        match action {
            Action::Corrections(count) => {
                self.corrections = count;
                return;
            }
            Action::Close | Action::ChooseModel => {
                self.waiting = None;
                // Only somebody who looks can say whether it works.
                if self.state.step == Step::Trying {
                    self.stop();
                }
            }
            Action::Replace => {
                if let Some(device) = self.waiting.take() {
                    self.orders.push(Order::End);
                    self.tell(WorkshopRequest::Begin(device));
                }
            }
            Action::Keep => self.waiting = None,
            Action::Done => {}
            Action::StartOver => {
                let device = self.state.device.clone();
                self.tell(WorkshopRequest::Begin(device));
            }
            Action::Find => self.tell(WorkshopRequest::Find),
            Action::Load => self.tell(WorkshopRequest::Load),
            Action::UseFile => self.tell(WorkshopRequest::UseFile),
            Action::Describe => self.tell(WorkshopRequest::Describe),
            Action::Write => self.tell(WorkshopRequest::Write { corrections }),
            Action::More => self.tell(WorkshopRequest::More { corrections }),
            Action::Try => {
                self.tell(WorkshopRequest::Try);
                self.orders.push(Order::Start {
                    device: self.state.device.clone(),
                    program: self.paper(Paper::Program).into(),
                });
            }
            Action::Works => self.tell(WorkshopRequest::Works),
            Action::DoesNotWork => {
                self.orders.push(Order::End);
                self.tell(WorkshopRequest::DoesNotWork);
            }
            Action::Stop => self.stop(),
        }
        self.leave_page();
    }

    fn stop(&mut self) {
        match self.state.step {
            // The end of the answer comes back to the workshop.
            step if step.is_asking() => self.orders.push(Order::StopModel),
            Step::Trying | Step::Works => {
                self.orders.push(Order::End);
                self.tell(WorkshopRequest::Stop);
            }
            _ => self.tell(WorkshopRequest::Stop),
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        self.scroll.wheel(steps);
    }

    pub fn point(&mut self, place: (i32, i32), button: bool) -> Option<Action> {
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
        Some(action)
    }

    pub fn key(&mut self, key: Key) -> Option<Action> {
        match key.usage {
            keys::ESCAPE if self.waiting.is_some() => return Some(Action::Keep),
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::LEFT | keys::RIGHT => self.move_focus(key.usage == keys::RIGHT),
            keys::UP => self.scroll.by(-LINE),
            keys::DOWN => self.scroll.by(LINE),
            keys::PAGE_UP | keys::PAGE_DOWN => self.scroll.page(key.usage == keys::PAGE_DOWN),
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

fn is_running(step: Step) -> bool {
    matches!(step, Step::Trying | Step::Works)
}
