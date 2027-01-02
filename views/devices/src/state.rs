//! What the view knows and what a person does in it, without drawing it.

use alloc::{boxed::Box, collections::BTreeMap, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_actions::Layout;
use evolos_device::{Function, Kind, PublicKey, Right};
use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Scroll, Stop, is_at_end, next_stop},
    font::Fonts,
    paint::Rect,
};
use evolos_protocol::{
    Changing, Choice, DeviceDetails, DeviceInfo, DeviceKind, DeviceWifi, DevicesEvent,
    DevicesRequest, FunctionInfo, Harm, IntroductionInfo, Joining, Key, MAX_TAG, MAX_TAGS,
    PartInfo, PcOrder, Plugged, Said, Tag, UnitInfo, Updates, What, add_tag, keys, read_tags,
    tags_text,
};
use evolos_setup::{clock::Clock, keyboard};

use crate::{
    access::Access,
    asked::Asked,
    board::{Shown, part_names},
    computer::Computer,
    desk::Desk,
    explain, firmware,
    folders::{Label, Word, Words},
    second::named_among,
    setup::{Choose, Draft},
    visits::Visits,
    wifi::{self, Wifi},
    words::{cautions, in_order, kind_name},
};

/// Letters in the search.
const MAX_SEARCH: usize = 40;
/// Letters in all tags of a device, as a person writes them.
const MAX_TAGS_TEXT: usize = MAX_TAGS * 2 * (MAX_TAG + 2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Finds devices in the list.
    Search,
    /// What is connected to the open function.
    About,
    /// Of the open device, or for all in the list.
    Tags,
    /// Of the open device, or of its open function.
    Name,
    Network,
    Password,
    Pin,
    Clock,
    /// The name of the unit, or of another EvolOS in it.
    Unit,
    /// Finds a device to work with.
    Find,
    /// Opens the file of keys.
    Passphrase,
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

/// A function is named by its place in the list of its device, and an introduction
/// by the number that it has in this view.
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
    /// Opens a folder in the open one.
    Folder(Word),
    /// Goes up until only so many folders are open.
    Up(usize),
    /// Opens the choice of groups that make the folders.
    AskFolders,
    /// Uses a group for the next level of folders, or not any more.
    Level(Word),
    /// Opens the choice of tags to filter by.
    AskTags,
    /// Only devices with this tag, or not any more.
    Tag(Label),
    /// Asks which tags all devices in the list should get.
    AskMore,
    /// Changes the tags of the open device.
    EditTags,
    SaveTags,
    Switch(usize, bool),
    /// Opens what is known about a function, and how it is connected.
    Details(usize),
    /// Opens the dialog for one more function.
    AddFunction,
    /// Opens the dialog for using an output of another device.
    AskUse,
    /// Chooses the device with the output.
    UseDevice(PublicKey),
    /// Chooses the output at this place of that device.
    UseOutput(usize),
    /// To the choice before.
    StepBack,
    /// Asks whether to set up again what a device lost.
    RepairUse(u32),
    /// Asks whether a device should no longer use an output.
    EndUse(u32),
    /// Opens the unit, or the dialog that starts one.
    AskUnit,
    EndUnit,
    /// Looks for units that this EvolOS can join.
    FindUnits,
    /// Joins one of the units that were found.
    Join(usize),
    /// Opens the dialog that lets another EvolOS join.
    AskAllow,
    /// Both screens show the same digits.
    SameDigits,
    /// Asks whether to remove another EvolOS from the unit.
    AskRemoveManager(PublicKey),
    LeaveUnit,
    /// Opens the page of another EvolOS of the unit.
    AskManager(PublicKey),
    /// The computer whose page is open should do this.
    Order(PcOrder),
    /// Opens the question what the other computers of the unit may do here.
    AskAccess,
    /// Selects an answer to it. Nothing counts before it is saved.
    Allowed(What, Choice),
    /// Asks whether this EvolOS should keep the list.
    AskTakeOver,
    /// The computer in the open dialog keeps the list from then on, or this one does.
    ChangeActive,
    /// Asks whether Automation should run on this EvolOS of the unit.
    AskRunThere(PublicKey),
    /// Automation runs on the computer with the list again.
    RunHere,
    AskName,
    AskNetwork,
    /// Finds out what is at this USB port. Can restart it.
    Look(u32),
    /// Opens the dialog for pairing the device at this port.
    AskPair(u32),
    Write(Field),
    Choose(Choose),
    /// Keeps what the open dialog says.
    Save,
    /// Takes the open function away from the device.
    RemoveFunction,
    Allow(Right, bool),
    /// What happens with new firmware for the open device.
    Updates(Updates),
    /// Installs the newest firmware on the open device.
    Install,
    /// Takes the functions that the device has now.
    Accept,
    /// Opens the question whether to remove the device.
    Remove,
    Agree,
    Cancel,
    /// Shows the screen of the computer whose page is open. The program does it.
    SeeScreen,
    /// The same, with mouse and keyboard.
    Operate,
    /// Shows everybody who was at this computer, and not only the last ones.
    AllVisits,
    /// About the Wi-Fi of all devices or of a group.
    Wifi(wifi::Act),
}

impl Action {
    /// What is at the same place once it has worked.
    pub(crate) fn turned(self) -> Option<Action> {
        Some(match self {
            Action::Switch(place, on) => Action::Switch(place, !on),
            Action::Allow(right, on) => Action::Allow(right, !on),
            Action::Choose(Choose::ActiveLow(on)) => Action::Choose(Choose::ActiveLow(!on)),
            Action::Choose(Choose::Safe(on)) => Action::Choose(Choose::Safe(!on)),
            // Its buttons go, and these are next to them.
            Action::RepairUse(number) => Action::EndUse(number),
            Action::EndUse(_) => Action::AskUse,
            // The field for the tags is closed.
            Action::Write(Field::Tags) | Action::SaveTags | Action::Cancel => Action::EditTags,
            _ => return None,
        })
    }
}

/// Asked on a card above everything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    Folders,
    Tags,
    /// Tags for all devices in the list.
    MoreTags,
    Switch(usize, bool),
    Remove,
    Name,
    Network,
    Unit,
    /// Which unit to join.
    Units,
    /// The name for an EvolOS that may join.
    Allow,
    /// How far joining is, on either side.
    Meeting,
    RemoveManager(PublicKey),
    /// Another one: how it is, and what a person can do with it.
    Manager(PublicKey),
    /// What the others may do here.
    Access,
    /// Whether this computer should keep the list.
    TakeOver,
    /// How far that is.
    Changing,
    /// Whether Automation should run on this one.
    RunThere(PublicKey),
    /// One of the device, or a new one.
    Function(Option<usize>),
    /// What the open device should use of another one.
    Use,
    /// Whether to end that.
    EndUse,
    /// The device at this port.
    Pair(u32),
    /// Who was at this computer.
    Visits,
    /// Which Wi-Fi devices use, step by step.
    Wifi(wifi::Step),
}

pub(crate) struct Device {
    pub info: DeviceInfo,
    pub functions: Vec<FunctionInfo>,
    /// What it has instead, until a person accepts it.
    pub changed: Option<Vec<Function>>,
    /// Why the last wish did not work.
    pub problem: Option<String>,
    /// Only while its page is open.
    pub details: Option<Box<DeviceDetails>>,
    pub parts: Vec<PartInfo>,
    /// The parts that arrived since the last details, until all are there.
    coming: Vec<PartInfo>,
    pub picture: Option<Shown>,
    coming_picture: Option<Shown>,
    pub labels: Vec<Label>,
    /// `None` until the service has said something about it.
    pub wifi: Option<DeviceWifi>,
}

/// A function that a person accepted, for orders in the chat.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub device: PublicKey,
    pub device_name: &'a str,
    pub(crate) tags: &'a [Tag],
    pub name: &'a str,
    pub said: &'a Said,
    pub(crate) function: &'a Function,
}

pub struct Devices {
    pub(crate) all: Vec<Device>,
    /// Which device can use an output of which other one. No number comes twice.
    pub(crate) introductions: BTreeMap<u32, IntroductionInfo>,
    pub(crate) next_introduction: u32,
    pub(crate) unit: Option<UnitInfo>,
    pub(crate) desk: Desk,
    /// Units in the network, with their numbers.
    pub(crate) units: Vec<([u8; 16], String)>,
    pub(crate) finds_units: bool,
    pub(crate) joining: Option<Joining>,
    /// The last one began because this person let another computer join.
    pub(crate) has_allowed: bool,
    pub(crate) access: Access,
    pub(crate) visits: Visits,
    /// Somebody wanted to answer the open question from another computer, but only a
    /// person at this one can.
    pub(crate) needs_a_hand: bool,
    pub(crate) clock: Clock,
    /// Other computers of the unit whose page was open.
    pub(crate) computers: Vec<Computer>,
    pub(crate) changing: Changing,
    /// Says that another manager took over. Empty if there is nothing to say.
    pub(crate) overruled: String,
    pub(crate) plugged: Vec<Plugged>,
    /// Which device a port became by pairing, as long as it stays plugged in.
    pub(crate) paired: Vec<(u32, PublicKey)>,
    /// The device whose page is open.
    pub(crate) selected: Option<PublicKey>,
    pub(crate) search: Editor,
    pub(crate) shows: Show,
    pub(crate) kind: Option<DeviceKind>,
    pub(crate) words: Words,
    /// Only devices with these.
    pub(crate) wanted: Vec<Label>,
    /// The groups that make the folders, from the outside to the inside.
    pub(crate) levels: Vec<Word>,
    /// The open folder, with one value for each level.
    pub(crate) path: Vec<Word>,
    pub(crate) tags: Editor,
    pub(crate) edits_tags: bool,
    /// Those that the device had when a person began to write.
    pub(crate) old_tags: String,
    /// What is wrong with the written tags.
    pub(crate) tags_problem: String,
    pub(crate) draft: Draft,
    /// Nobody draws for a person right now, so no name of a network is in the picture.
    pub(crate) hides_wifi: bool,
    /// What a person said about a function that the device does not have yet.
    pub(crate) say_after: Option<(u32, DevicesRequest)>,
    is_shown: bool,
    /// The device that the service was told to watch.
    watched: Option<PublicKey>,
    /// The same for another computer.
    watched_computer: Option<PublicKey>,
    pub(crate) question: Option<Question>,
    /// The function that the open question is about.
    pub(crate) asked: Option<Asked>,
    pub(crate) now: Duration,
    /// Wishes of this view that have no answer yet.
    waiting: Vec<(u32, PublicKey)>,
    next: u32,
    pub(crate) effects: Vec<DevicesRequest>,

    pub(crate) focus: Option<Action>,
    /// What opened the dialog.
    pub(crate) opener: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
    /// Of the list, which keeps its place while a page is open.
    pub(crate) list: Scroll,
    pub(crate) scroll: Scroll,
    pub(crate) dialog: Scroll,
    pub(crate) wifi: Wifi,
}

impl Default for Devices {
    fn default() -> Self {
        Devices {
            all: Vec::new(),
            introductions: BTreeMap::new(),
            next_introduction: 0,
            unit: None,
            desk: Desk::default(),
            units: Vec::new(),
            finds_units: false,
            joining: None,
            has_allowed: false,
            access: Access::default(),
            visits: Visits::default(),
            needs_a_hand: false,
            clock: Clock::default(),
            computers: Vec::new(),
            changing: Changing::Waiting,
            overruled: String::new(),
            plugged: Vec::new(),
            paired: Vec::new(),
            selected: None,
            search: Editor::new(MAX_SEARCH),
            shows: Show::All,
            kind: None,
            words: Words::default(),
            wanted: Vec::new(),
            levels: Vec::new(),
            path: Vec::new(),
            tags: Editor::new(MAX_TAGS_TEXT),
            edits_tags: false,
            old_tags: String::new(),
            tags_problem: String::new(),
            draft: Draft::default(),
            hides_wifi: false,
            say_after: None,
            is_shown: false,
            watched: None,
            watched_computer: None,
            question: None,
            asked: None,
            now: Duration::ZERO,
            waiting: Vec::new(),
            next: Self::FIRST,
            effects: Vec::new(),
            focus: None,
            opener: None,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            list: Scroll::default(),
            scroll: Scroll::default(),
            dialog: Scroll::default(),
            wifi: Wifi::default(),
        }
    }
}

/// What the service says.
impl Devices {
    /// The wishes of this view have the upper half of the numbers.
    const FIRST: u32 = 1 << 31;

    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        self.ask_waiting();
        self.wait_for_keys();
    }

    /// The time in the zone of the person.
    pub fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }

    /// The service is gone. A new one sends its list again.
    pub fn lost(&mut self) {
        self.all.clear();
        self.introductions.clear();
        self.unit = None;
        self.forget_desk();
        self.units.clear();
        self.finds_units = false;
        self.plugged.clear();
        self.paired.clear();
        self.waiting.clear();
        self.say_after = None;
        self.draft.saving = None;
        self.edits_tags = false;
        self.close_dialog();
        self.access = Access::default();
        self.visits = Visits::default();
        self.computers.clear();
        self.wifi.lost();
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// What a person calls this device, if it is in the list.
    pub fn name_of(&self, key: PublicKey) -> Option<&str> {
        Some(&self.device(key)?.info.name)
    }

    pub fn is_connected(&self, key: PublicKey) -> bool {
        self.device(key).is_some_and(|one| one.info.is_connected)
    }

    /// Leaves out the names of networks, for a picture that no person sees.
    pub fn hide_wifi(&mut self, hides: bool) {
        self.hides_wifi = hides;
    }

    /// Whether a person writes or sees the names of networks here.
    pub fn asks_for_wifi(&self) -> bool {
        let writes = matches!(self.question, Some(Question::Pair(_) | Question::Network));
        writes || self.shows_networks()
    }

    pub fn functions(&self) -> impl Iterator<Item = Known<'_>> {
        self.all.iter().flat_map(Device::known)
    }

    /// The device whose name is in the text, if it is only one. Its second names count if there
    /// is no name.
    pub fn named_in(&self, text: &str) -> Option<PublicKey> {
        named_among(self.all.iter().map(|device| &device.info), text)
    }

    /// Returns whether the event answers a wish of this view.
    pub fn event(&mut self, event: DevicesEvent) -> bool {
        match event {
            DevicesEvent::Folders(groups) => {
                // A new service begins with this, and watches nothing yet.
                (self.watched, self.watched_computer) = (None, None);
                self.visits = Visits::default();
                self.show_folders(&groups);
            }
            DevicesEvent::Unit(unit) => self.show_unit(unit),
            DevicesEvent::UnitFound { id, name } => self.units.push((id, name)),
            DevicesEvent::UnitsSearched => self.finds_units = false,
            DevicesEvent::Joining(joining) => self.show_joining(joining),
            DevicesEvent::Changing(changing) => self.show_changing(changing),
            DevicesEvent::Overruled { lost, more } => self.show_overruled(&lost, more),
            DevicesEvent::Device(info) => {
                let key = info.key;
                self.note_tags(key, &info.tags);
                self.show(info);
                self.check_asked(key);
            }
            DevicesEvent::Function {
                device: key,
                index,
                function,
            } => {
                if let Some(device) = self.find(key)
                    && device.functions.len() == usize::from(index)
                {
                    device.functions.push(function);
                    self.check_asked(key);
                }
            }
            DevicesEvent::Changed { device, functions } => {
                if let Some(device) = self.find(device) {
                    device.changed = Some(functions);
                }
            }
            DevicesEvent::Removed(key) => {
                let name = self.device(key).map(|device| device.info.name.clone());
                self.all.retain(|device| device.info.key != key);
                self.introductions_without(key, name);
                if self.selected == Some(key) {
                    self.select(None);
                }
            }
            DevicesEvent::Plugged(plugged) => self.plug(plugged),
            DevicesEvent::Unplugged(port) => self.unplug(port),
            event @ (DevicesEvent::Pairing { .. }
            | DevicesEvent::Paired { .. }
            | DevicesEvent::NotPaired { .. }) => return self.pairing(event),
            DevicesEvent::Details { device, details } => {
                if let Some(device) = self.find(device) {
                    device.coming.clear();
                    if details.parts == 0 {
                        device.parts.clear();
                    }
                    device.details = Some(details);
                }
            }
            DevicesEvent::Part {
                device,
                index,
                part,
            } => {
                if let Some(device) = self.find(device)
                    && device.coming.len() == usize::from(index)
                {
                    device.coming.push(part);
                    let all = device.details.as_ref().map(|details| details.parts);
                    if all.map(usize::from) == Some(device.coming.len()) {
                        device.parts = core::mem::take(&mut device.coming);
                    }
                }
            }
            DevicesEvent::Picture {
                device,
                width,
                height,
                start,
                dots,
            } => {
                if let Some(device) = self.find(device) {
                    device.draw(width, height, start.into(), &dots);
                }
            }
            DevicesEvent::State { id, .. } | DevicesEvent::Done { id } => {
                return self.wifi_answered(id, None) || self.answered(id, None);
            }
            DevicesEvent::Described {
                id,
                cautions: known,
            } => {
                let say = self.say_after.take_if(|(one, _)| *one == id);
                self.effects.extend(say.map(|(_, say)| say));
                let device = self.waiting.iter().find(|(one, _)| *one == id);
                let device = device.map(|&(_, key)| key);
                let is_own = self.answered(id, None);
                if let Some(device) = device.and_then(|key| self.find(key)) {
                    device.problem = cautions(&known);
                }
                return is_own;
            }
            DevicesEvent::Introduced(info) => self.show_introduction(info),
            DevicesEvent::IntroductionEnded(ended) => self.introduction_ended(&ended),
            DevicesEvent::NotIntroduced {
                id,
                device,
                problem,
            } => return self.not_introduced(id, device, &problem),
            // The chat asks it, and does what a manager wants here.
            DevicesEvent::Question(_)
            | DevicesEvent::RemoteQuestion(_)
            | DevicesEvent::AskState
            | DevicesEvent::Update(_)
            | DevicesEvent::Restart { .. } => {}
            DevicesEvent::Session(session) => self.show_session(&session),
            DevicesEvent::Visits { visits, last } => self.show_visits(visits, last),
            // The chat shows the other screen.
            DevicesEvent::Away { .. } => {}
            // The analysis shows it.
            DevicesEvent::Probed { .. } | DevicesEvent::Installing { .. } => {}
            // The card in the chat shows it.
            DevicesEvent::Met(_) => {}
            // The chat shows a hint.
            DevicesEvent::KeepsWifi(_) => {}
            DevicesEvent::Desk(state) => self.show_desk(state),
            DevicesEvent::NotTaken { device, problem } => self.show_not_taken(device, &problem),
            event @ (DevicesEvent::WifiRules { .. }
            | DevicesEvent::DeviceWifi(_)
            | DevicesEvent::Moving(_)) => self.wifi_event(event),
            DevicesEvent::Remote {
                choice,
                was_asked,
                can_save,
            } => self.show_access(choice, was_asked, can_save),
            DevicesEvent::Pc { key, says } => self.show_computer(key, says),
            DevicesEvent::Ordered { to, order, result } => self.show_ordered(to, order, result),
            DevicesEvent::Failed { id, problem } => {
                self.say_after.take_if(|(one, _)| *one == id);
                let problem = explain(&problem);
                return self.wifi_answered(id, Some(&problem)) || self.answered(id, Some(problem));
            }
        }
        false
    }

    fn show(&mut self, info: DeviceInfo) {
        let key = info.key;
        let device = Device {
            labels: self.words.labels(&info),
            info,
            functions: Vec::new(),
            changed: None,
            problem: None,
            details: None,
            parts: Vec::new(),
            coming: Vec::new(),
            picture: None,
            coming_picture: None,
            wifi: None,
        };
        match self.find(key) {
            Some(old) => {
                let old = core::mem::replace(old, device);
                if let Some(device) = self.find(key) {
                    device.problem = old.problem;
                    // It does not come again with the device.
                    device.wifi = old.wifi;
                    device.parts = old.parts;
                    device.coming = old.coming;
                    // What it said about itself is old once it is away.
                    if device.info.is_connected {
                        (device.details, device.picture) = (old.details, old.picture);
                    }
                }
            }
            None => self.all.push(device),
        }
    }

    pub(crate) fn answered(&mut self, id: u32, problem: Option<String>) -> bool {
        let Some(place) = self.waiting.iter().position(|&(one, _)| one == id) else {
            return false;
        };
        let (_, key) = self.waiting.remove(place);
        if self.draft.saving.take_if(|one| *one == id).is_some() {
            match problem {
                // What was written stays, to correct it.
                Some(problem) => self.draft.problem = problem,
                None => self.close_dialog(),
            }
            return true;
        }
        if let Some(device) = self.find(key) {
            device.problem = problem;
        }
        true
    }

    pub(crate) fn find(&mut self, key: PublicKey) -> Option<&mut Device> {
        self.all.iter_mut().find(|device| device.info.key == key)
    }

    pub(crate) fn device(&self, key: PublicKey) -> Option<&Device> {
        self.all.iter().find(|device| device.info.key == key)
    }

    pub(crate) fn current(&self) -> Option<&Device> {
        let mut all = self.all.iter();
        all.find(|device| Some(device.info.key) == self.selected)
    }

    fn select(&mut self, key: Option<PublicKey>) {
        // The way back from a device leads to the list.
        self.wifi.is_open &= key.is_none();
        self.selected = key;
        self.close_dialog();
        self.focus = None;
        self.edits_tags = false;
        self.scroll = Scroll::default();
    }
}

/// What the list shows.
impl Devices {
    /// The devices that fit the search and the filters. What needs a person
    /// comes first, then the names in order.
    pub(crate) fn found(&self) -> Vec<&Device> {
        let shown = self.shown();
        let mut found: Vec<&Device> = self.searched().collect();
        found.retain(|device| device.fits(shown));
        found.sort_by_cached_key(|device| {
            (!device.fits(Show::NeedsYou), in_order(&device.info.name))
        });
        found
    }

    /// How many the list would have with this filter.
    pub(crate) fn count(&self, show: Show) -> usize {
        self.searched().filter(|device| device.fits(show)).count()
    }

    fn searched(&self) -> impl Iterator<Item = &Device> {
        let text = self.search.text().to_lowercase();
        let words: Vec<String> = text.split_whitespace().map(String::from).collect();
        let folders = self.folders_of_filter();
        let of_kind = move |device: &&Device| {
            let is_kind = self.kind.is_none_or(|kind| kind == device.info.kind);
            let is_here = self.is_inside(device) && self.is_wanted(device);
            let fits = is_kind && is_here && self.fits_wifi(device, &folders);
            fits && words.iter().all(|word| device.has(word))
        };
        self.all.iter().filter(of_kind)
    }
}

impl Device {
    /// What a person accepted.
    pub(crate) fn known(&self) -> impl Iterator<Item = Known<'_>> {
        self.functions.iter().map(|one| Known {
            device: self.info.key,
            device_name: &self.info.name,
            tags: &self.info.tags,
            name: &one.function.name,
            said: &one.said,
            function: &one.function,
        })
    }

    fn fits(&self, show: Show) -> bool {
        match show {
            Show::All => true,
            Show::NeedsYou => self.changed.is_some() || firmware::needs_you(&self.info.update),
            Show::Connected => self.info.is_connected,
            Show::NotReached => !self.info.is_connected,
        }
    }

    /// The picture changes only when all of it is there.
    fn draw(&mut self, width: u16, height: u16, start: usize, dots: &[u8]) {
        if start == 0 {
            self.coming_picture = Some(Shown {
                width,
                height,
                dots: Vec::new(),
            });
        }
        let Some(coming) = &mut self.coming_picture else {
            return;
        };
        if coming.dots.len() == start {
            coming.dots.extend(dots);
        }
        if coming.dots.len() >= coming.size() {
            let is_there = coming.size() > 0;
            self.picture = self.coming_picture.take().filter(|_| is_there);
        }
    }

    /// Whether the word is in anything that a person knows about it.
    pub(crate) fn has(&self, word: &str) -> bool {
        let info = &self.info;
        let own = [&info.name, &info.chip, &info.firmware].map(String::as_str);
        let functions = self.functions.iter().flat_map(|one| {
            let name = one.function.name.as_str();
            [name, one.said.about.as_str()]
        });
        let tags = info
            .tags
            .iter()
            .flat_map(|tag| [tag.group.as_deref(), Some(&tag.value)]);
        let mut all = own
            .into_iter()
            .chain([kind_name(info.kind)])
            .chain(functions)
            .chain(part_names(self))
            .chain(tags.flatten());
        all.any(|text| text.to_lowercase().contains(word))
    }
}

/// What a person does. The program around it carries out what these return.
impl Devices {
    /// Whether a person sees this view now.
    pub fn set_shown(&mut self, is_shown: bool) {
        self.is_shown = is_shown;
    }

    pub fn take_effects(&mut self) -> Vec<DevicesRequest> {
        let watched = self.selected.filter(|_| self.is_shown);
        if core::mem::replace(&mut self.watched, watched) != watched {
            self.effects.push(DevicesRequest::Watch(watched));
        }
        let computer = self.open_computer().filter(|_| self.is_shown);
        if core::mem::replace(&mut self.watched_computer, computer) != computer {
            self.effects.push(DevicesRequest::WatchPc(computer));
        }
        self.read_visits(self.is_shown);
        core::mem::take(&mut self.effects)
    }

    /// What `Close` means is up to the program around it.
    pub fn act(&mut self, action: Action) {
        if !self.may(action) {
            // The button was there a moment ago.
            return;
        }
        let (is_change, before) = (self.is_change(action), self.effects.len());
        self.carry_out(action);
        if is_change && self.effects.len() > before {
            self.forget_not_taken();
        }
    }

    fn carry_out(&mut self, action: Action) {
        if self.question.is_none() {
            self.opener = Some(action);
        }
        match action {
            Action::Open(key) if self.find(key).is_some() => return self.select(Some(key)),
            Action::Back if self.selected.is_none() && self.close_wifi() => return,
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
            Action::Updates(updates) => return self.choose_updates(updates),
            Action::Install => return self.install(),
            Action::Kind(kind) => {
                self.kind = kind;
                self.list = Scroll::default();
                return;
            }
            Action::Write(_) => {
                self.focus = Some(action);
                return;
            }
            Action::Folder(value) => {
                if self.path.len() < self.levels.len() {
                    self.path.push(value);
                    self.list = Scroll::default();
                }
                return;
            }
            Action::Up(count) => {
                let from = self.path.get(count).copied().map(Action::Folder);
                self.path.truncate(count);
                self.list = Scroll::default();
                self.focus = from;
                return;
            }
            Action::AskFolders => return self.ask(Question::Folders),
            Action::AskTags => return self.ask(Question::Tags),
            Action::AskMore => {
                self.write_tags("");
                self.ask(Question::MoreTags);
                self.focus = Some(Action::Write(Field::Tags));
                return;
            }
            Action::Level(group) => {
                self.toggle_level(group);
                self.list = Scroll::default();
                return;
            }
            Action::Tag(label) => {
                self.toggle_tag(label);
                self.list = Scroll::default();
                return;
            }
            Action::Agree if self.question == Some(Question::MoreTags) => return self.add_tags(),
            Action::Agree if let Some(Question::Wifi(step)) = self.question => {
                return self.agree_to_wifi(step);
            }
            Action::Wifi(act) => return self.act_on_wifi(act),
            Action::Cancel if self.question == Some(Question::Access) => {
                return self.close_access();
            }
            Action::Cancel => {
                if self.question.is_some() {
                    self.close_dialog();
                }
                self.edits_tags = false;
                return;
            }
            Action::Look(port) => {
                self.effects.push(DevicesRequest::Look { port });
                return;
            }
            Action::AskPair(port) => return self.ask_pair(port),
            Action::AskUnit => return self.ask_unit(),
            Action::EndUnit => return self.end_unit(),
            Action::FindUnits => return self.find_units(),
            Action::Join(place) => return self.join(place),
            Action::AskAllow => return self.ask_allow(),
            Action::SameDigits => return self.same_digits(),
            Action::AskRemoveManager(key) => return self.ask(Question::RemoveManager(key)),
            Action::LeaveUnit => return self.leave_unit(),
            Action::AskManager(key) => return self.ask_manager(key),
            Action::Order(order) => return self.order_computer(order),
            Action::SeeScreen | Action::Operate => return,
            Action::AllVisits => return self.ask(Question::Visits),
            Action::AskAccess => return self.ask_access(),
            Action::Allowed(what, choice) => return self.select_access(what, choice),
            Action::AskTakeOver => return self.ask_take_over(),
            Action::ChangeActive => return self.change_active(),
            Action::AskRunThere(key) => return self.ask_run_there(key),
            Action::RunHere => return self.run_here(),
            Action::Agree if let Some(Question::RunThere(key)) = self.question => {
                return self.run_there(key);
            }
            Action::Agree if let Some(Question::RemoveManager(key)) = self.question => {
                self.effects.push(DevicesRequest::RemoveManager(key));
                let still_known = self.wifi_of_manager(key);
                self.ask_unit();
                self.wifi.still_known = still_known;
                return;
            }
            Action::AskName => return self.ask_name(),
            Action::AskNetwork => return self.ask_network(),
            Action::Details(place) => return self.ask_function(Some(place)),
            Action::AddFunction => return self.ask_function(None),
            Action::AskUse => return self.ask_use(),
            Action::UseDevice(key) => return self.use_device(key),
            Action::UseOutput(place) => return self.use_output(place),
            Action::StepBack => return self.step_back(),
            Action::RepairUse(number) => return self.ask_repair(number),
            Action::EndUse(number) => return self.ask_end_use(number),
            Action::Agree if self.question == Some(Question::Use) => return self.introduce(),
            Action::Agree if self.question == Some(Question::EndUse) => return self.end_use(),
            Action::Choose(choice) => return self.draft.choose(choice),
            Action::Save => return self.save(),
            Action::RemoveFunction => return self.remove_function(),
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
            | Action::Write(_)
            | Action::Folder(_)
            | Action::Up(_)
            | Action::AskFolders
            | Action::Level(_)
            | Action::AskTags
            | Action::Tag(_)
            | Action::AskMore
            | Action::Updates(_)
            | Action::Install
            | Action::AskUnit
            | Action::EndUnit
            | Action::FindUnits
            | Action::Join(_)
            | Action::AskAllow
            | Action::SameDigits
            | Action::AskRemoveManager(_)
            | Action::LeaveUnit
            | Action::AskManager(_)
            | Action::Order(_)
            | Action::SeeScreen
            | Action::Operate
            | Action::AllVisits
            | Action::AskAccess
            | Action::Allowed(..)
            | Action::AskTakeOver
            | Action::ChangeActive
            | Action::AskRunThere(_)
            | Action::RunHere
            | Action::AskName
            | Action::AskNetwork
            | Action::Look(_)
            | Action::AskPair(_)
            | Action::Details(_)
            | Action::AddFunction
            | Action::AskUse
            | Action::UseDevice(_)
            | Action::UseOutput(_)
            | Action::StepBack
            | Action::RepairUse(_)
            | Action::EndUse(_)
            | Action::Choose(_)
            | Action::Save
            | Action::RemoveFunction
            | Action::Wifi(_)
            | Action::Cancel => {}
            Action::EditTags => {
                self.old_tags = tags_text(&device.info.tags);
                self.write_tags(&self.old_tags.clone());
                self.edits_tags = true;
                self.focus = Some(Action::Write(Field::Tags));
            }
            Action::SaveTags => {
                if let Some(tags) = self.read_tags()
                    && self.edits_tags
                {
                    if let Some(problem) = self.second_name_problem(key, &tags) {
                        self.tags_problem = problem;
                        return;
                    }
                    self.edits_tags = false;
                    self.effects.push(DevicesRequest::Tag {
                        device: key,
                        tags: tags.clone(),
                    });
                    self.ask_after_tags(Vec::from([(key, tags)]));
                }
            }
            Action::Switch(place, on) => {
                let harm = device.functions.get(place).map(|one| one.said.harm);
                match harm {
                    Some(Harm::Possible) => {
                        self.ask(Question::Switch(place, on));
                        self.note_asked(key, place);
                    }
                    Some(_) => self.switch(place, on),
                    None => {}
                }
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
                    self.effects.push(DevicesRequest::Accept {
                        device: key,
                        functions,
                    });
                }
            }
            Action::Remove => self.ask(Question::Remove),
            Action::Agree => {
                let question = self.question;
                self.close_dialog();
                match question {
                    Some(Question::Switch(place, on)) => self.switch(place, on),
                    Some(Question::Remove) => {
                        self.effects.push(DevicesRequest::Remove { device: key });
                    }
                    _ => {}
                }
            }
        }
    }

    pub(crate) fn write_tags(&mut self, text: &str) {
        self.tags.set(text);
        self.tags_problem.clear();
    }

    fn read_tags(&mut self) -> Option<Vec<Tag>> {
        let problem = match read_tags(&self.tags.text()) {
            Ok(tags) if tags.len() <= MAX_TAGS => return Some(tags),
            Ok(_) => format!("A device can have {MAX_TAGS} tags."),
            Err(part) => format!("\"{part}\" cannot be a tag. Write it like Lab or Place: Berlin."),
        };
        self.tags_problem = problem;
        None
    }

    /// Gives the written tags to all devices in the list, or to none.
    fn add_tags(&mut self) {
        let Some(more) = self.read_tags() else {
            return;
        };
        let mut tagged = Vec::new();
        if more.iter().any(|tag| tag.second_name().is_some()) {
            self.tags_problem = "A second name belongs on the page of one device.".into();
            return;
        }
        for device in self.found() {
            let mut tags = device.info.tags.clone();
            more.iter().for_each(|tag| add_tag(&mut tags, tag.clone()));
            if tags.len() > MAX_TAGS {
                let name = &device.info.name;
                self.tags_problem = format!("{name} would have more than {MAX_TAGS} tags.");
                return;
            }
            if tags != device.info.tags {
                tagged.push((device.info.key, tags));
            }
        }
        let wishes = tagged.iter().cloned();
        let wishes = wishes.map(|(device, tags)| DevicesRequest::Tag { device, tags });
        self.effects.extend(wishes);
        self.close_dialog();
        self.wait_for_tags(tagged.clone());
        self.ask_after_tags(tagged);
    }

    pub(crate) fn ask(&mut self, question: Question) {
        self.question = Some(question);
        self.asked = None;
        self.dialog = Scroll::default();
        self.focus = Some(Action::Cancel);
        self.needs_a_hand = false;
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
        let id = self.wait_for(key);
        self.effects.push(DevicesRequest::Switch {
            id,
            device: key,
            function,
            on,
            agreed: true,
        });
    }

    /// The number for a wish to this device.
    pub(crate) fn wait_for(&mut self, device: PublicKey) -> u32 {
        let id = self.next_number();
        self.waiting.push((id, device));
        id
    }

    pub(crate) fn next_number(&mut self) -> u32 {
        self.next = self.next.wrapping_add(1).max(Self::FIRST);
        self.next
    }

    pub fn wheel(&mut self, steps: i32) {
        self.scrolled().wheel(steps);
    }

    fn scrolled(&mut self) -> &mut Scroll {
        match (self.question, self.selected) {
            (Some(_), _) => &mut self.dialog,
            (None, Some(_)) => &mut self.scroll,
            (None, None) if self.wifi.is_open => &mut self.scroll,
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
            keys::ESCAPE if self.edits_tags => return Some(Action::Cancel),
            keys::ESCAPE if self.selected.is_some() || self.wifi.is_open => {
                return Some(Action::Back);
            }
            keys::ESCAPE if !self.path.is_empty() => {
                return Some(Action::Up(self.path.len() - 1));
            }
            keys::ESCAPE => return Some(Action::Close),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => {
                self.scrolled().page(key.usage == keys::PAGE_DOWN);
            }
            keys::UP | keys::DOWN => self.move_focus(key.usage == keys::DOWN),
            keys::ENTER | keys::KEYPAD_ENTER if writes => {
                return match field? {
                    Field::Search => {
                        let (folders, devices) = self.listed();
                        let device = devices.first().map(|device| Action::Open(device.info.key));
                        let folder = folders.first();
                        folder.map(|folder| Action::Folder(folder.value)).or(device)
                    }
                    Field::Tags if self.question.is_some() => Some(Action::Agree),
                    Field::Tags => Some(Action::SaveTags),
                    Field::Find => self.first_candidate(),
                    // Only the button itself allows it.
                    Field::Name if self.question == Some(Question::Use) => {
                        self.focus = Some(Action::Agree);
                        None
                    }
                    Field::Network if matches!(self.question, Some(Question::Wifi(_))) => {
                        self.focus = Some(Action::Write(Field::Password));
                        None
                    }
                    _ => Some(Action::Save),
                };
            }
            keys::LEFT | keys::RIGHT if !writes => self.move_focus(key.usage == keys::RIGHT),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if !writes => return self.focus,
            _ if self.question.is_none() || writes => {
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
            Field::About => &mut self.draft.about,
            Field::Name => &mut self.draft.name,
            Field::Network => &mut self.draft.network,
            Field::Password => &mut self.draft.password,
            Field::Pin => &mut self.draft.pin,
            Field::Clock => &mut self.draft.clock,
            Field::Unit => &mut self.draft.unit,
            Field::Tags => &mut self.tags,
            Field::Find => &mut self.draft.uses.search,
            Field::Passphrase => &mut self.draft.passphrase,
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
        let is_list = self.selected.is_none() && !self.wifi.is_open && self.question.is_none();
        let begins = is_list && matches!(edit, Edit::Insert(_));
        let Some(field) = field.or(begins.then_some(Field::Search)) else {
            return;
        };
        self.focus = Some(Action::Write(field));
        self.editor(field).edit(fonts, edit);
        match field {
            Field::Search => self.list = Scroll::default(),
            Field::Find => self.dialog = Scroll::default(),
            _ => {}
        }
    }

    /// Whether the Tab key would leave the view. A dialog keeps it.
    pub fn is_at_end(&self, forward: bool) -> bool {
        self.question.is_none() && is_at_end(&self.stops, self.focus, forward)
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        if self.question.is_none() {
            self.focus = None;
        }
    }

    pub fn move_focus(&mut self, forward: bool) {
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.focus = Some(stop.action);
            self.list.show(&stop);
            self.scroll.show(&stop);
            self.dialog.show(&stop);
        }
    }
}

pub(crate) fn is_output(function: &Function) -> bool {
    matches!(function.kind, Kind::Output { .. })
}

pub(crate) fn is_bus(function: &Function) -> bool {
    matches!(function.kind, Kind::Bus { .. })
}
