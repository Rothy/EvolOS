//! What one manager that shows this list does not know yet, and what its person waits for.
//! These are only marks: the newest state is read as soon as there is room for it, so a slow
//! manager lets nothing pile up here.

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet, VecDeque},
    string::String,
    vec::Vec,
};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{DevicesEvent, Introduction};

use super::{FromDesk, MOST_OPEN, ON_WAY, id_of_answer};
use crate::devices::Devices;

/// What a person replaces as a whole, made from what their screen showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Thing {
    Folders,
    Device([u8; 32]),
}

/// There is one of each, and they go first, in this order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Single {
    Folders,
    Rules,
    Move,
    /// Of the device whose page is open there.
    Page,
    Picture,
}

/// What may be different from what the manager knows.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Old {
    Device(PublicKey),
    Introduction(Introduction),
    /// Everything that was there at the beginning stands before it.
    Complete,
}

/// A request that waits for its answer.
struct Asked {
    /// Of this service.
    number: u32,
    /// Of the chat there.
    id: u32,
    about: Option<Old>,
}

/// The line to a manager, and the chat there that uses it.
pub(super) struct Visit {
    pub who: PublicKey,
    pub line: u32,
    /// `None` until a chat there wants something, and after something that cannot be read.
    pub open: Option<Open>,
    /// It ended, and [`super::Desk::go_on`] has to say so.
    pub has_ended: bool,
    /// How many events left on this line. Their numbers begin with 1.
    count: u32,
    /// Those without a [`super::ToDesk::Heard`].
    on_way: u8,
    /// What somebody else edited, and the number of the event after which the chat there
    /// knows that. `None`: it did not leave yet.
    edited: BTreeMap<Thing, Option<u32>>,
}

/// From one [`super::ToDesk::Open`] to the next.
pub(super) struct Open {
    pub stream: u32,
    singles: BTreeSet<Single>,
    /// Each at most once, so something that changes all the time holds up nothing.
    old: VecDeque<Old>,
    /// The rest of a block. It is from one moment and stays together.
    ready: VecDeque<DevicesEvent>,
    asked: Vec<Asked>,
    /// With what they are about, because its new state goes first.
    answers: VecDeque<(Option<Old>, DevicesEvent)>,
    keeps_wifi: VecDeque<String>,
    watches: Option<PublicKey>,
    /// Devices that left the list while their page was open there. The page has to close,
    /// also if the device is back before the manager hears of it.
    closes: BTreeSet<[u8; 32]>,
}

impl Visit {
    pub fn new(who: PublicKey, line: u32) -> Visit {
        Visit {
            who,
            line,
            open: None,
            has_ended: false,
            count: 0,
            on_way: 0,
            edited: BTreeMap::new(),
        }
    }

    /// A new chat there knows nothing. What is on the way still needs its room.
    pub fn begin(&mut self, stream: u32, devices: &Devices) {
        self.has_ended = false;
        self.edited.values_mut().for_each(|sent| *sent = None);
        self.open = Some(Open::new(stream, devices));
    }

    pub fn open_as(&mut self, stream: u32) -> Option<&mut Open> {
        self.open.as_mut().filter(|open| open.stream == stream)
    }

    pub fn heard_events(&mut self, count: u8) {
        self.on_way = self.on_way.saturating_sub(count);
    }

    /// Somebody else edits this.
    pub fn edited(&mut self, thing: Thing) {
        self.edited.insert(thing, None);
    }

    /// Whether the chat there knew the newest edit, after so many events of this line.
    pub fn has_seen(&self, thing: Thing, seen: u32) -> bool {
        match self.edited.get(&thing) {
            Some(Some(sent)) => *sent <= seen,
            Some(None) => false,
            None => true,
        }
    }

    /// So much is kept for this manager.
    #[cfg(test)]
    pub fn kept(&self) -> usize {
        let open = self.open.iter().map(|open| {
            let waiting = open.answers.len() + open.asked.len() + open.keeps_wifi.len();
            waiting + open.old.len() + open.ready.len() + open.singles.len()
        });
        self.edited.len() + open.sum::<usize>()
    }

    /// The chat here hears this.
    pub fn heard(&mut self, event: &DevicesEvent) {
        if let DevicesEvent::Removed(device) = event {
            self.edited.remove(&Thing::Device(device.0));
        }
        if let Some(open) = &mut self.open {
            open.heard(event);
        }
    }

    pub fn has_news(&self) -> bool {
        let mut open = self.open.iter();
        self.on_way < ON_WAY && open.any(Open::has_news)
    }

    /// The next message, if there is one and the line has room for it.
    pub fn next(&mut self, devices: &Devices, now: Duration) -> Option<FromDesk> {
        let open = self.open.as_mut().filter(|_| self.on_way < ON_WAY)?;
        while open.ready.is_empty() {
            let thing = match open.next()? {
                Next::Single(single) => {
                    let block = open.single(single, devices);
                    open.ready.extend(block);
                    (single == Single::Folders).then_some(Thing::Folders)
                }
                Next::Event(event) => {
                    open.ready.push_back(*event);
                    None
                }
                Next::Old(Old::Device(key)) => {
                    let closes = open.closes.remove(&key.0);
                    let closes = closes.then_some(DevicesEvent::Removed(key));
                    open.ready
                        .extend(closes.into_iter().chain(device(key, devices)));
                    Some(Thing::Device(key.0))
                }
                Next::Old(Old::Introduction(what)) => {
                    open.ready.push_back(introduction(what, devices));
                    None
                }
                Next::Old(Old::Complete) => {
                    let stream = open.stream;
                    return Some(FromDesk::Complete { stream });
                }
            };
            let edited = thing.and_then(|thing| self.edited.get_mut(&thing));
            if let Some(sent @ None) = edited {
                *sent = Some(self.count + open.ready.len() as u32);
            }
        }
        let event = open.ready.pop_front()?;
        self.count += 1;
        self.on_way += 1;
        Some(FromDesk::Event {
            stream: open.stream,
            sent: now,
            event: Box::new(event),
        })
    }
}

enum Next {
    Single(Single),
    Event(Box<DevicesEvent>),
    Old(Old),
}

impl Open {
    fn new(stream: u32, devices: &Devices) -> Open {
        let introductions = devices.introducing.show().filter_map(|event| match event {
            DevicesEvent::Introduced(info) => Some(Old::Introduction(info.introduction)),
            _ => None,
        });
        let old = devices.keys().map(Old::Device).chain(introductions);
        Open {
            stream,
            singles: BTreeSet::from([Single::Folders, Single::Rules, Single::Move]),
            old: old.chain([Old::Complete]).collect(),
            ready: VecDeque::new(),
            asked: Vec::new(),
            answers: VecDeque::new(),
            keeps_wifi: VecDeque::new(),
            watches: None,
            closes: BTreeSet::new(),
        }
    }

    pub fn mark(&mut self, thing: Thing) {
        match thing {
            Thing::Folders => {
                self.singles.insert(Single::Folders);
            }
            Thing::Device(key) => self.mark_old(Old::Device(PublicKey(key))),
        }
    }

    fn mark_old(&mut self, old: Old) {
        // The events of one device come right behind each other.
        if !self.old.iter().rev().any(|other| *other == old) {
            self.old.push_back(old);
        }
    }

    fn heard(&mut self, event: &DevicesEvent) {
        let single = match event {
            DevicesEvent::Folders(_) => Single::Folders,
            DevicesEvent::WifiRules { .. } => Single::Rules,
            DevicesEvent::Moving(_) => Single::Move,
            DevicesEvent::Details { device, .. } | DevicesEvent::Part { device, .. }
                if self.watches == Some(*device) =>
            {
                Single::Page
            }
            DevicesEvent::Picture { device, .. } if self.watches == Some(*device) => {
                Single::Picture
            }
            DevicesEvent::Device(info) => return self.mark_old(Old::Device(info.key)),
            DevicesEvent::Function { device, .. } | DevicesEvent::Changed { device, .. } => {
                return self.mark_old(Old::Device(*device));
            }
            DevicesEvent::DeviceWifi(wifi) => return self.mark_old(Old::Device(wifi.device)),
            DevicesEvent::Removed(device) => {
                if self.watches == Some(*device) {
                    self.watch(None);
                    self.closes.insert(device.0);
                }
                return self.mark_old(Old::Device(*device));
            }
            DevicesEvent::Introduced(info) => {
                return self.mark_old(Old::Introduction(info.introduction.clone()));
            }
            DevicesEvent::IntroductionEnded(what) => {
                return self.mark_old(Old::Introduction(what.clone()));
            }
            _ => return,
        };
        self.singles.insert(single);
    }

    /// The page of this device is open there, or none.
    pub fn watch(&mut self, device: Option<PublicKey>) {
        self.watches = device;
        for single in [Single::Page, Single::Picture] {
            if device.is_some() {
                self.singles.insert(single);
            } else {
                self.singles.remove(&single);
            }
        }
    }

    /// Whether as many answers are open as one manager may have.
    pub fn is_full(&self) -> bool {
        self.asked.len() + self.answers.len() >= MOST_OPEN
    }

    pub fn ask(&mut self, number: u32, id: u32, about: Option<Old>) {
        self.asked.push(Asked { number, id, about });
    }

    /// The answer to the request with this number, if this chat has asked it.
    pub fn answer(&mut self, number: u32, event: &DevicesEvent) {
        let at = self.asked.iter().position(|asked| asked.number == number);
        if let Some(Asked { id, about, .. }) = at.map(|at| self.asked.remove(at)) {
            let mut event = event.clone();
            if let Some(number) = id_of_answer(&mut event) {
                *number = id;
            }
            self.answers.push_back((about, event));
        }
    }

    /// An answer that has the right number already.
    pub fn add_answer(&mut self, about: Option<Old>, event: DevicesEvent) {
        self.answers.push_back((about, event));
    }

    pub fn keeps_wifi(&mut self, name: String) {
        self.keeps_wifi.push_back(name);
    }

    fn has_news(&self) -> bool {
        !(self.ready.is_empty()
            && self.singles.is_empty()
            && self.answers.is_empty()
            && self.keeps_wifi.is_empty()
            && self.old.is_empty())
    }

    fn next(&mut self) -> Option<Next> {
        if let Some(single) = self.singles.pop_first() {
            return Some(Next::Single(single));
        }
        if let Some((about, _)) = self.answers.front() {
            // An answer never contradicts the list.
            let about = about.as_ref();
            let at = about.and_then(|about| self.old.iter().position(|old| old == about));
            if let Some(old) = at.and_then(|at| self.old.remove(at)) {
                return Some(Next::Old(old));
            }
            let answer = self.answers.pop_front();
            return answer.map(|(_, event)| Next::Event(Box::new(event)));
        }
        if let Some(name) = self.keeps_wifi.pop_front() {
            return Some(Next::Event(Box::new(DevicesEvent::KeepsWifi(name))));
        }
        self.old.pop_front().map(Next::Old)
    }

    fn single(&self, single: Single, devices: &Devices) -> Vec<DevicesEvent> {
        let watched = || {
            let mut all = devices.all.iter();
            all.find(|device| Some(device.key) == self.watches)
        };
        match single {
            Single::Folders => Vec::from([DevicesEvent::Folders(devices.folders.clone())]),
            Single::Rules => devices.wifi_rules.show().collect(),
            Single::Move => {
                let moving = devices.moving_now().map(DevicesEvent::Moving);
                moving.into_iter().collect()
            }
            Single::Page => watched().map_or(Vec::new(), |device| device.page()),
            Single::Picture => watched().map_or(Vec::new(), |device| device.picture()),
        }
    }
}

fn device(key: PublicKey, devices: &Devices) -> Vec<DevicesEvent> {
    let Some(device) = devices.all.iter().find(|device| device.key == key) else {
        return Vec::from([DevicesEvent::Removed(key)]);
    };
    let mut events = device.show();
    events.push(DevicesEvent::DeviceWifi(device.wifi_now()));
    events
}

fn introduction(what: Introduction, devices: &Devices) -> DevicesEvent {
    let mut all = devices.introducing.show();
    let is_it = |event: &DevicesEvent| matches!(event, DevicesEvent::Introduced(info) if info.introduction == what);
    all.find(is_it)
        .unwrap_or_else(|| DevicesEvent::IntroductionEnded(what.clone()))
}
