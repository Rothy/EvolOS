//! What the view knows and what a person does in it, without drawing it.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_actions::Layout;
use evolos_device::{Function, Kind, PublicKey, Right};
use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Scroll, Stop, next_stop},
    font::Fonts,
    paint::Rect,
};
use evolos_protocol::{
    DeviceInfo, DeviceKind, DevicesEvent, DevicesRequest, FunctionInfo, Harm, Key, MAX_SAID, Said,
    keys,
};
use evolos_setup::keyboard;

use crate::{explain, words::kind_name};

/// Letters in the search.
const MAX_SEARCH: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Finds devices in the list.
    Search,
    /// What is connected to the open function.
    About,
}

/// Which devices the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    All,
    /// Nothing works there until a person has looked at it.
    NeedsYou,
    Connected,
    NotReached,
}

/// A function is named by its place in the list of its device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    /// Opens the page of a device.
    Open(PublicKey),
    /// From the page of a device to the list.
    Back,
    Show(Show),
    /// Only this kind, or every kind.
    Kind(Option<DeviceKind>),
    Switch(usize, bool),
    /// Opens what a person can say about a function, or closes it.
    Details(usize),
    Write(Field),
    Harm(Harm),
    /// Keeps what is written about the open function.
    Save,
    Allow(Right, bool),
    /// Takes the functions that the device has now.
    Accept,
    /// Opens the question whether to remove the device.
    Remove,
    Agree,
    Cancel,
}

/// Asked on a card above everything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    Switch(usize, bool),
    Remove,
}

pub(crate) struct Device {
    pub info: DeviceInfo,
    pub functions: Vec<FunctionInfo>,
    /// What it has instead, until a person accepts it.
    pub changed: Option<Vec<Function>>,
    /// Why the last wish did not work.
    pub problem: Option<String>,
}

pub struct Devices {
    pub(crate) all: Vec<Device>,
    /// The device whose page is open.
    pub(crate) selected: Option<PublicKey>,
    pub(crate) search: Editor,
    pub(crate) shows: Show,
    pub(crate) kind: Option<DeviceKind>,
    /// The function with its details.
    pub(crate) details: Option<usize>,
    pub(crate) about: Editor,
    pub(crate) question: Option<Question>,
    pub(crate) now: Duration,
    /// Wishes of this view that have no answer yet.
    waiting: Vec<(u32, PublicKey)>,
    next: u32,
    effects: Vec<DevicesRequest>,

    pub(crate) focus: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
    /// Of the list, which keeps its place while a page is open.
    pub(crate) list: Scroll,
    pub(crate) scroll: Scroll,
    pub(crate) dialog: Scroll,
}

impl Default for Devices {
    fn default() -> Self {
        Devices {
            all: Vec::new(),
            selected: None,
            search: Editor::new(MAX_SEARCH),
            shows: Show::All,
            kind: None,
            details: None,
            about: Editor::new(MAX_SAID),
            question: None,
            now: Duration::ZERO,
            waiting: Vec::new(),
            next: Self::FIRST,
            effects: Vec::new(),
            focus: None,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            list: Scroll::default(),
            scroll: Scroll::default(),
            dialog: Scroll::default(),
        }
    }
}

/// What the service says.
impl Devices {
    /// The wishes of this view have the upper half of the numbers.
    const FIRST: u32 = 1 << 31;

    pub fn tick(&mut self, now: Duration) {
        self.now = now;
    }

    /// The service is gone. A new one sends its list again.
    pub fn lost(&mut self) {
        self.all.clear();
        self.waiting.clear();
        self.question = None;
        self.details = None;
    }

    /// Returns whether the event answers a wish of this view.
    pub fn event(&mut self, event: DevicesEvent) -> bool {
        match event {
            DevicesEvent::Device(info) => self.show(info),
            DevicesEvent::Function {
                device,
                index,
                function,
            } => {
                if let Some(device) = self.find(device)
                    && device.functions.len() == usize::from(index)
                {
                    device.functions.push(function);
                }
            }
            DevicesEvent::Changed { device, functions } => {
                if let Some(device) = self.find(device) {
                    device.changed = Some(functions);
                }
            }
            DevicesEvent::Removed(key) => {
                self.all.retain(|device| device.info.key != key);
                if self.selected == Some(key) {
                    self.select(None);
                }
            }
            DevicesEvent::State { id, .. } | DevicesEvent::Described { id, .. } => {
                return self.answered(id, None);
            }
            DevicesEvent::Failed { id, problem } => {
                return self.answered(id, Some(explain(&problem)));
            }
        }
        false
    }

    fn show(&mut self, info: DeviceInfo) {
        let key = info.key;
        let device = Device {
            info,
            functions: Vec::new(),
            changed: None,
            problem: None,
        };
        match self.find(key) {
            Some(old) => {
                let problem = old.problem.take();
                *old = Device { problem, ..device };
            }
            None => self.all.push(device),
        }
    }

    fn answered(&mut self, id: u32, problem: Option<String>) -> bool {
        let Some(place) = self.waiting.iter().position(|&(one, _)| one == id) else {
            return false;
        };
        let (_, key) = self.waiting.remove(place);
        if let Some(device) = self.find(key) {
            device.problem = problem;
        }
        true
    }

    fn find(&mut self, key: PublicKey) -> Option<&mut Device> {
        self.all.iter_mut().find(|device| device.info.key == key)
    }

    pub(crate) fn current(&self) -> Option<&Device> {
        let mut all = self.all.iter();
        all.find(|device| Some(device.info.key) == self.selected)
    }

    fn select(&mut self, key: Option<PublicKey>) {
        self.selected = key;
        self.details = None;
        self.question = None;
        self.scroll = Scroll::default();
    }
}

/// What the list shows.
impl Devices {
    /// The devices that fit the search and the filters. What needs a person
    /// comes first, then the names in order.
    pub(crate) fn found(&self) -> Vec<&Device> {
        let mut found: Vec<&Device> = self.searched().collect();
        found.retain(|device| device.fits(self.shows));
        found.sort_by_cached_key(|device| (device.changed.is_none(), in_order(&device.info.name)));
        found
    }

    /// How many the list would have with this filter.
    pub(crate) fn count(&self, show: Show) -> usize {
        self.searched().filter(|device| device.fits(show)).count()
    }

    fn searched(&self) -> impl Iterator<Item = &Device> {
        let text = self.search.text().to_lowercase();
        let words: Vec<String> = text.split_whitespace().map(String::from).collect();
        let of_kind = move |device: &&Device| {
            let is_kind = self.kind.is_none_or(|kind| kind == device.info.kind);
            is_kind && words.iter().all(|word| device.has(word))
        };
        self.all.iter().filter(of_kind)
    }
}

impl Device {
    fn fits(&self, show: Show) -> bool {
        match show {
            Show::All => true,
            Show::NeedsYou => self.changed.is_some(),
            Show::Connected => self.info.is_connected,
            Show::NotReached => !self.info.is_connected,
        }
    }

    /// Whether the word is in anything that a person knows about it.
    fn has(&self, word: &str) -> bool {
        let info = &self.info;
        let own = [&info.name, &info.chip, &info.firmware].map(String::as_str);
        let functions = self.functions.iter().flat_map(|one| {
            let name = one.function.name.as_str();
            [name, one.said.about.as_str()]
        });
        let mut all = own
            .into_iter()
            .chain([kind_name(info.kind)])
            .chain(functions);
        all.any(|text| text.to_lowercase().contains(word))
    }
}

/// What a person does. The program around it carries out what these return.
impl Devices {
    pub fn take_effects(&mut self) -> Vec<DevicesRequest> {
        core::mem::take(&mut self.effects)
    }

    /// What `Close` means is up to the program around it.
    pub fn act(&mut self, action: Action) {
        match action {
            Action::Open(key) if self.find(key).is_some() => return self.select(Some(key)),
            Action::Back => {
                // The focus stays where the person came from.
                let from = self.selected.map(Action::Open);
                self.select(None);
                self.focus = from;
                return;
            }
            Action::Show(show) => {
                self.shows = show;
                self.list = Scroll::default();
                return;
            }
            Action::Kind(kind) => {
                self.kind = kind;
                self.list = Scroll::default();
                return;
            }
            Action::Write(_) => {
                self.focus = Some(action);
                return;
            }
            _ => {}
        }
        let Some(device) = self.current() else {
            return;
        };
        let key = device.info.key;
        match action {
            Action::Close
            | Action::Open(_)
            | Action::Back
            | Action::Show(_)
            | Action::Kind(_)
            | Action::Write(_) => {}
            Action::Switch(place, on) => {
                let harm = device.functions.get(place).map(|one| one.said.harm);
                match harm {
                    Some(Harm::Possible) => self.ask(Question::Switch(place, on)),
                    Some(_) => self.switch(place, on),
                    None => {}
                }
            }
            Action::Details(place) => {
                let about = device
                    .functions
                    .get(place)
                    .map(|one| one.said.about.clone());
                self.details = about.is_some().then_some(place);
                self.about.set(&about.unwrap_or_default());
            }
            Action::Harm(harm) => self.say(Some(harm)),
            Action::Save => {
                self.say(None);
                self.details = None;
            }
            Action::Allow(right, on) => {
                let mut rights = device.info.rights;
                match right {
                    Right::Observe => rights.observe = on,
                    Right::Control => rights.control = on,
                    Right::Develop => rights.develop = on,
                }
                let device = key;
                self.effects.push(DevicesRequest::Allow { device, rights });
            }
            Action::Accept => {
                if let Some(functions) = device.changed.clone() {
                    self.details = None;
                    self.effects.push(DevicesRequest::Accept {
                        device: key,
                        functions,
                    });
                }
            }
            Action::Remove => self.ask(Question::Remove),
            Action::Agree => {
                self.focus = None;
                match self.question.take() {
                    Some(Question::Switch(place, on)) => self.switch(place, on),
                    Some(Question::Remove) => {
                        self.effects.push(DevicesRequest::Remove { device: key });
                    }
                    None => {}
                }
            }
            Action::Cancel => {
                self.question = None;
                self.focus = None;
            }
        }
    }

    fn ask(&mut self, question: Question) {
        self.question = Some(question);
        self.dialog = Scroll::default();
        self.focus = Some(Action::Cancel);
    }

    /// A person pressed the button for exactly this, so it is agreed.
    fn switch(&mut self, place: usize, on: bool) {
        let Some(device) = self.current() else {
            return;
        };
        let key = device.info.key;
        let Some(function) = device.functions.get(place) else {
            return;
        };
        let function = function.function.name.as_str().into();
        self.next = self.next.wrapping_add(1).max(Self::FIRST);
        self.waiting.push((self.next, key));
        self.effects.push(DevicesRequest::Switch {
            id: self.next,
            device: key,
            function,
            on,
            agreed: true,
        });
    }

    fn say(&mut self, harm: Option<Harm>) {
        let about = self.about.text().trim().into();
        let function = self.details.zip(self.current());
        let function = function.and_then(|(place, device)| {
            let function = device.functions.get(place)?;
            Some((device.info.key, function))
        });
        if let Some((device, info)) = function {
            let harm = harm.unwrap_or(info.said.harm);
            let function = info.function.name.as_str().into();
            self.effects.push(DevicesRequest::Say {
                device,
                function,
                said: Said { about, harm },
            });
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        self.scrolled().wheel(steps);
    }

    fn scrolled(&mut self) -> &mut Scroll {
        match (self.question, self.selected) {
            (Some(_), _) => &mut self.dialog,
            (None, Some(_)) => &mut self.scroll,
            (None, None) => &mut self.list,
        }
    }

    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
        let mut hits = self.hits.iter().rev();
        let hit = hits.find(|(area, _)| area.contains(place));
        let hit = hit.map(|&(_, action)| action);
        self.hover = hit;
        let was_pressed = core::mem::replace(&mut self.button, button);
        if button && !was_pressed {
            self.pressed = hit;
        }
        if button || !was_pressed {
            return None;
        }
        let action = self.pressed.take().filter(|&action| hit == Some(action))?;
        self.focus = None;
        if let Action::Write(field) = action {
            self.focus = Some(action);
            self.editor(field).point(fonts, place);
            return None;
        }
        Some(action)
    }

    pub fn key(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) -> Option<Action> {
        let field = match self.focus {
            Some(Action::Write(field)) => Some(field),
            _ => None,
        };
        let writes = field.is_some();
        match key.usage {
            keys::ESCAPE if self.question.is_some() => return Some(Action::Cancel),
            keys::ESCAPE if self.selected.is_some() => return Some(Action::Back),
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => {
                self.scrolled().page(key.usage == keys::PAGE_DOWN);
            }
            keys::UP | keys::DOWN => self.move_focus(key.usage == keys::DOWN),
            keys::ENTER | keys::KEYPAD_ENTER if writes => {
                return match field? {
                    Field::Search => {
                        let first = self.found().first().map(|device| device.info.key);
                        first.map(Action::Open)
                    }
                    Field::About => Some(Action::Save),
                };
            }
            keys::LEFT | keys::RIGHT if !writes => self.move_focus(key.usage == keys::RIGHT),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if !writes => return self.focus,
            _ if self.question.is_none() => {
                if let Some(edit) = keyboard::edit(layout, key) {
                    self.edit(fonts, field, edit);
                }
            }
            _ => {}
        }
        None
    }

    fn editor(&mut self, field: Field) -> &mut Editor {
        match field {
            Field::Search => &mut self.search,
            Field::About => &mut self.about,
        }
    }

    /// Writes a letter into the field with the focus, or into the search.
    pub fn write(&mut self, fonts: &mut Fonts, letter: char) {
        let field = match self.focus {
            Some(Action::Write(field)) => Some(field),
            _ => None,
        };
        self.edit(fonts, field, Edit::Insert(letter));
    }

    /// Whoever just begins to write in the list means the search.
    fn edit(&mut self, fonts: &mut Fonts, field: Option<Field>, edit: Edit) {
        let begins = self.selected.is_none() && matches!(edit, Edit::Insert(_));
        let Some(field) = field.or(begins.then_some(Field::Search)) else {
            return;
        };
        self.focus = Some(Action::Write(field));
        self.editor(field).edit(fonts, edit);
        if field == Field::Search {
            self.list = Scroll::default();
        }
    }

    fn move_focus(&mut self, forward: bool) {
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            self.list.show(&stop);
            self.scroll.show(&stop);
            self.dialog.show(&stop);
        }
    }
}

/// Sorts "Sensor 2" before "Sensor 10": each number begins with its length.
fn in_order(name: &str) -> String {
    let name = name.to_lowercase();
    let mut key = String::new();
    let mut rest = name.as_str();
    while let Some(start) = rest.find(|letter: char| letter.is_ascii_digit()) {
        key.push_str(&rest[..start]);
        rest = rest[start..].trim_start_matches('0');
        let end = rest.find(|letter: char| !letter.is_ascii_digit());
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        key.push(char::from(b'0' + number.len().min(9) as u8));
        key.push_str(number);
        rest = after;
    }
    key + rest
}

pub(crate) fn is_output(function: &Function) -> bool {
    matches!(function.kind, Kind::Output { .. })
}
