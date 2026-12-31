//! What the view knows and what a person does in it, without drawing it.

use alloc::{string::String, vec::Vec};
use core::mem;
use evolos_elements::{
    flow::{Scroll, Stop, is_at_end, next_stop},
    paint::Rect,
    scene::hit_at,
};
use evolos_protocol::{
    AnalysisEvent, AnalysisRequest, AnalysisState, AnalysisStep as Step, Finding, Key, MAX_REMARK,
    Way, keys,
};

use crate::{helper::Helper, pictures::Pictures, usb::Usb};

/// Pixels for each press of an arrow key.
const LINE: i32 = 52;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    /// Opens the setup, where the models are.
    ChooseModel,
    /// Begins with the device that the person named.
    Begin,
    /// Forgets the old device and begins with the new one.
    Replace,
    /// Goes on with the old one.
    Keep,
    /// Looks for new photos on the stick.
    Look,
    /// The model gets this photo.
    Show(u8),
    CannotShow,
    Choose(u8),
    Done,
    DidNotWork,
    /// Gives the model what the helper shows.
    Take,
    HeardNothing,
    CannotReach,
    /// The person cannot have a helper, so the model finds another way.
    NoBoard,
    /// The program looks for another device that helps.
    OtherHelper,
    ProbeAgain,
    /// The board at USB gets EvolOS Embedded, or a newer one.
    MakeHelper,
    LookAtSpare,
    /// The device is connected, and EvolOS does not see it.
    NothingAppears,
    CannotConnect,
    Again,
    Stop,
    /// Makes room for another device.
    Clear,
    Details,
    /// Wants to share the results, or not after all.
    WantToShare,
    /// The program shows what others would see, and asks.
    Share,
}

/// What the program does for the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Tell(AnalysisRequest),
    /// The model stops its answer.
    StopModel,
}

/// What the program says about sharing.
#[derive(Default)]
pub(crate) struct Sharing {
    pub is_possible: bool,
    pub button: Option<&'static str>,
    pub note: Option<String>,
}

#[derive(Default)]
pub struct Analysis {
    pub(crate) state: AnalysisState,
    pub(crate) said: String,
    pub(crate) task: String,
    pub(crate) problem: String,
    pub(crate) notes: String,
    pub(crate) findings: Vec<Finding>,
    pub(crate) ways: Vec<Way>,
    pub(crate) pictures: Pictures,
    pub(crate) helper: Helper,
    pub(crate) usb: Usb,
    /// The photo that the model looks at.
    pub(crate) shown: Option<u8>,
    /// The model has answered before.
    pub(crate) has_begun: bool,
    /// The device that the person named and that has not begun.
    pub(crate) wish: String,
    /// The model that is asked, empty if none can see and search.
    pub(crate) model: String,
    pub(crate) has_details: bool,
    /// The person does not want to share what the AI finds out.
    pub(crate) keeps_results: bool,
    pub(crate) sharing: Sharing,
    /// The height of the bar with the buttons, 0 if they scroll with the rest.
    pub foot: i32,
    orders: Vec<Order>,
    pub(crate) scroll: Scroll,
    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
}

impl Analysis {
    /// The person wants a second life for this device. Without a name, the view
    /// shows what is there.
    pub fn open(&mut self, device: &str) {
        self.leave_page();
        self.usb.open();
        self.wish = cut(device.trim()).into();
    }

    /// The name of the device and what the model noted about it, unless it still
    /// thinks.
    pub fn results(&self) -> Option<(&str, &str)> {
        let is_there = self.has_begun && self.state.step != Step::Thinking;
        let notes = self.notes.trim();
        (is_there && !notes.is_empty()).then_some((&self.state.name, notes))
    }

    pub fn wants_to_share(&self) -> bool {
        !self.keeps_results
    }

    pub fn set_sharing(
        &mut self,
        is_possible: bool,
        button: Option<&'static str>,
        note: Option<String>,
    ) {
        self.sharing = Sharing {
            is_possible,
            button,
            note,
        };
    }

    pub fn step(&self) -> Step {
        self.state.step
    }

    /// The person wants another device than the one that is there.
    pub(crate) fn has_two(&self) -> bool {
        self.state.step != Step::Empty && !self.wish.is_empty()
    }

    /// Takes what a person wrote. Returns whether it has a place now.
    pub fn say(&mut self, text: &str) -> bool {
        let text = cut(text.trim());
        if text.is_empty() || self.model.is_empty() || self.has_two() {
            return false;
        }
        match self.state.step {
            Step::Thinking => return false,
            Step::Empty => self.tell(AnalysisRequest::Begin(text.into())),
            _ => self.tell(AnalysisRequest::Say(text.into())),
        }
        self.wish.clear();
        true
    }

    pub fn event(&mut self, event: AnalysisEvent) {
        match event {
            AnalysisEvent::State(state) => {
                if state.step != self.state.step {
                    self.leave_page();
                    self.helper.forget();
                    self.usb.begin(self.state.step == Step::Empty);
                }
                if state.step != Step::Thinking {
                    self.shown = None;
                }
                self.has_begun |=
                    !matches!(state.step, Step::Empty | Step::Thinking | Step::Failed);
                self.has_begun &= state.step != Step::Empty;
                // The next device is shared again, unless the person says no.
                self.keeps_results &= state.step != Step::Empty || self.state.step == Step::Empty;
                self.state = state;
            }
            AnalysisEvent::Said(text) => {
                self.said = text;
                self.task.clear();
                self.findings.clear();
                self.ways.clear();
                self.notes.clear();
            }
            AnalysisEvent::Task(text) => self.task = text,
            AnalysisEvent::Finding { finding, .. } => self.findings.push(finding),
            AnalysisEvent::Way { way, .. } => self.ways.push(way),
            AnalysisEvent::Notes { text, first } => {
                if first {
                    self.notes.clear();
                }
                self.notes.push_str(&text);
            }
            AnalysisEvent::Problem(text) => self.problem = text,
            AnalysisEvent::Photo {
                index,
                width,
                height,
                ..
            } => self.pictures.begin(index.into(), width, height),
            AnalysisEvent::Pixels { index, data } => self.pictures.add(index.into(), &data),
            AnalysisEvent::AllPhotos(0) => self.pictures.clear(),
            AnalysisEvent::AllPhotos(_)
            | AnalysisEvent::See(_)
            | AnalysisEvent::Ask { .. }
            | AnalysisEvent::Keep { .. } => {}
        }
    }

    pub fn lost(&mut self) {
        let old = mem::take(self);
        self.pictures = old.pictures;
        self.pictures.clear();
        (self.model, self.wish) = (old.model, old.wish);
        self.keeps_results = old.keeps_results;
        (self.helper, self.usb) = (old.helper, old.usb);
        self.helper.forget();
    }

    pub fn set_model(&mut self, name: String) {
        self.model = name;
    }

    pub fn take_orders(&mut self) -> Vec<Order> {
        mem::take(&mut self.orders)
    }

    pub(crate) fn tell(&mut self, request: AnalysisRequest) {
        self.orders.push(Order::Tell(request));
    }

    /// The next page begins at its top, and Enter does nothing there at first.
    fn leave_page(&mut self) {
        self.scroll = Scroll::default();
        self.focus = None;
        self.pressed = None;
    }

    /// The program itself opens other views.
    pub fn act(&mut self, action: Action) {
        match action {
            Action::Details => {
                self.has_details = !self.has_details;
                return;
            }
            Action::WantToShare => {
                self.keeps_results = !self.keeps_results;
                return;
            }
            Action::Share => return,
            Action::Close | Action::ChooseModel => {}
            Action::Begin => {
                let wish = mem::take(&mut self.wish);
                self.tell(AnalysisRequest::Begin(wish));
            }
            Action::Replace => {
                self.tell(AnalysisRequest::Clear);
                let wish = mem::take(&mut self.wish);
                self.tell(AnalysisRequest::Begin(wish));
            }
            Action::Keep => self.wish.clear(),
            Action::Look => self.tell(AnalysisRequest::Look),
            Action::Show(index) => {
                self.shown = Some(index);
                self.tell(AnalysisRequest::Show(index));
            }
            Action::CannotShow => self.say_words("I cannot take this photo."),
            Action::Take if self.state.step == Step::Usb => self.take_seen(),
            Action::Take => self.take_probe(),
            Action::HeardNothing => {
                self.say_words("I started the device again. It says nothing here.")
            }
            Action::CannotReach => self.say_words("I cannot reach this contact."),
            Action::NothingAppears => {
                self.say_words("I connected it. Nothing new appears at the USB of this PC.")
            }
            Action::CannotConnect => self.say_words("I cannot connect it by USB."),
            Action::NoBoard => self.say_words("I have no board for the helper."),
            Action::OtherHelper | Action::ProbeAgain => self.helper.forget(),
            Action::MakeHelper | Action::LookAtSpare => {}
            Action::DidNotWork => self.say_words("I tried it. It did not work."),
            Action::Choose(index) => self.tell(AnalysisRequest::Choose(index)),
            Action::Done => self.tell(AnalysisRequest::Done),
            Action::Again => self.tell(AnalysisRequest::Again),
            Action::Clear => self.tell(AnalysisRequest::Clear),
            // The end of the answer comes back to the analysis.
            Action::Stop => self.orders.push(Order::StopModel),
        }
        self.leave_page();
    }

    fn say_words(&mut self, text: &str) {
        self.tell(AnalysisRequest::Say(text.into()));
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
            keys::ESCAPE if self.has_two() => return Some(Action::Keep),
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

    /// Whether the Tab key would leave the view.
    pub fn is_at_end(&self, forward: bool) -> bool {
        is_at_end(&self.stops, self.focus, forward)
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        self.focus = None;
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

fn cut(text: &str) -> &str {
    &text[..text.floor_char_boundary(MAX_REMARK)]
}
