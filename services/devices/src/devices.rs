//! The list of all paired devices, and who gets which message.

use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{Function, Functions, MAX_NAME, PublicKey, Reply, Request};
use evolos_protocol::{
    DeviceProblem, DeviceSetup, DeviceWifiRequest, DevicesEvent, DevicesRequest, MAX_DEVICES,
    MAX_FOLDERS, Tag,
};
#[cfg(test)]
use evolos_protocol::{Harm, Said};
use evolos_saved::DEVICES;
use evolos_secure::{Identity, Publisher};
use evolos_unit::{Part, Seat, Unit, Unreadable};
use sha2::{Digest, Sha256};

use crate::{
    device::{
        Answer, Device, Outcome, Wish, are_tags, is_name, is_same,
        leading::{Lead, short_name},
    },
    introducing::{Introducing, not_introduced},
    moving::Moves,
    saved::SavedList,
    updating::Updating,
    wifi_rules::Rules,
};

/// The connection proves the key before anything arrives here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    ChatConnected,
    Chat(DevicesRequest),
    Connected {
        device: PublicKey,
        address: SocketAddr,
    },
    Reply {
        device: PublicKey,
        number: u16,
        reply: Box<Reply>,
    },
    Lost(PublicKey),
    /// The connection ended, because another device needs its place.
    Left(PublicKey),
    /// No connection came about. With `is_refused`, somebody was there.
    Missed {
        device: PublicKey,
        is_refused: bool,
    },
    /// It is time to ask a connected device for its state.
    Look(PublicKey),
    /// The device with this name was removed, and nothing could tell it any more.
    KeepsWifi(String),
    /// Time has passed.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Chat(DevicesEvent),
    Send {
        device: PublicKey,
        number: u16,
        request: Box<Request>,
    },
    /// The connection to a removed device has to end.
    Disconnect(PublicKey),
    /// This device goes to another Wi-Fi. Its line ends, and only what it says on the next
    /// one counts.
    HangUp(PublicKey),
    /// For the cell `keys`.
    Keys(DeviceWifiRequest),
    /// A removed device is still connected. Before that ends, it hears this request to
    /// forget its Wi-Fi.
    Leave {
        device: PublicKey,
        number: u16,
    },
    /// The same for a device that is well, but has no connection right now, because
    /// others needed it. It gets one more visit.
    LeaveLater {
        device: PublicKey,
        name: String,
        addresses: Vec<SocketAddr>,
    },
    /// What became of a wish of Automation.
    Control {
        number: u32,
        result: Result<Answer, DeviceProblem>,
    },
    /// Its sensors have something new for Automation.
    Measured(PublicKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAdded {
    /// There is no room for another one.
    Full,
    /// This device is in the list already.
    Known,
    /// It cannot be a name, or another device has it.
    Name,
}

/// Who has the page of a device open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watcher {
    /// The chat of this computer.
    Here,
    /// A person at this other one.
    Manager(PublicKey),
}

#[derive(Default)]
pub struct Devices {
    pub(crate) all: Vec<Device>,
    /// The groups of tags that make folders, from the outside to the inside.
    pub(crate) folders: Vec<String>,
    /// Which Wi-Fi the devices should use.
    pub(crate) wifi_rules: Rules,
    /// With it, this EvolOS proves to devices who it is. Nobody else may see it.
    private_key: Option<[u8; 32]>,
    /// The place of this EvolOS in the unit.
    seat: Seat,
    /// The devices whose page is open, each watcher at most once.
    watched: Vec<(Watcher, PublicKey)>,
    /// What the devices were told to know about the unit.
    lead: Option<Rc<Lead>>,
    pub(crate) updating: Updating,
    pub(crate) introducing: Introducing,
    pub(crate) moves: Moves,
    /// Signs firmware, if it came from another manager of the unit.
    publisher: Option<[u8; 32]>,
    /// Automation waits for the stick, so the devices do not change hands yet.
    pub(crate) is_keeping: bool,
    /// A device said something that has to survive a restart.
    pub(crate) has_news: bool,
}

impl Devices {
    /// Takes the list from the stick in place of this one. It stays as it is if
    /// the stick has something that this EvolOS does not understand, and then
    /// nothing may be saved over it.
    pub fn load(&mut self, data: &[u8]) -> Result<(), Unreadable> {
        let (saved, unit) = SavedList::read(data)?;
        let private_key = saved.private_key;
        let new = Devices {
            moves: self.hand_over_moves(),
            seat: self.seat.with_unit(unit),
            ..Devices::from_saved(saved)
        };
        let mut old = core::mem::replace(self, new);
        self.take_sensors(&mut old);
        if let Some(key) = private_key {
            self.set_private_key(key);
        }
        Ok(())
    }

    fn take_sensors(&mut self, old: &mut Devices) {
        for device in &mut self.all {
            if let Some(old) = old.all.iter_mut().find(|old| old.key == device.key) {
                device.take_sensors(old);
            }
        }
    }

    fn from_saved(saved: SavedList) -> Devices {
        let mut new = Devices::default();
        let chosen = &saved.updates.chosen;
        for device in saved.devices {
            let updates = chosen.iter().find(|(key, _)| *key == device.key);
            let updates = updates.map(|(_, updates)| *updates);
            let is_new = new.all.iter().all(|other| other.key != device.key);
            if is_new && new.all.len() < MAX_DEVICES && new.is_free(&device.name, device.key) {
                let mut device = Device::from_saved(device);
                device.updates = updates.unwrap_or_default();
                new.all.push(device);
            }
        }
        new.sort_by(saved.folders);
        new.updating = Updating::from_saved(saved.updates);
        new.introducing = Introducing::from_saved(saved.introductions, &new.all);
        new.publisher = saved.publisher;
        new.wifi_rules = Rules::from_saved(saved.wifi_rules);
        new
    }

    /// Whether this EvolOS may talk to the devices now. They belong to the
    /// active manager only.
    pub fn may_visit(&self) -> bool {
        !self.seat.is_passive() && (!self.seat.is_paused() || self.is_waited_for())
    }

    /// Somebody waits for a device.
    fn is_waited_for(&self) -> bool {
        self.introducing.is_running() || self.all.iter().any(Device::has_orders)
    }

    /// What a device has to know about the unit, or about this EvolOS alone.
    /// `None` without a key and on a passive manager.
    pub fn lead_for_new(&self) -> Option<Lead> {
        let lead = self.lead_at_cable()?;
        (Some(lead.leader) == self.me()).then_some(lead)
    }

    /// The same for a device at the cable of any manager: it obeys the active one.
    pub fn lead_at_cable(&self) -> Option<Lead> {
        let me = self.me()?;
        let Some(unit) = self.unit() else {
            return Some(Lead::alone(me));
        };
        let managers = unit.members.all.iter();
        let managers = managers.map(|one| (one.key, short_name(&one.name)));
        Some(Lead {
            leader: unit.role.active,
            number: unit.role.version.number,
            managers: managers.collect(),
        })
    }

    /// Tells the devices about a change of the unit.
    fn tell_lead(&mut self) {
        // Also after a unit, because its other managers have to lose their rights.
        let lead = self.lead_for_new();
        if self.lead.as_deref() != lead.as_ref() {
            self.lead = lead.map(Rc::new);
            for device in &mut self.all {
                device.lead(self.lead.clone());
            }
        }
    }

    /// The public key of this EvolOS.
    pub fn me(&self) -> Option<PublicKey> {
        self.seat.me()
    }

    pub fn unit(&self) -> Option<&Unit> {
        self.seat.unit()
    }

    /// `None` as well if another EvolOS is the active manager.
    #[cfg(test)]
    pub(crate) fn own_unit(&mut self) -> Option<&mut Unit> {
        self.seat.own_unit()
    }

    /// Whether this EvolOS only keeps a copy for the active manager.
    pub fn is_passive(&self) -> bool {
        self.seat.is_passive()
    }

    /// The list belongs to another manager, or will in a moment.
    pub fn is_fixed(&self) -> bool {
        self.seat.is_fixed()
    }

    /// Gives a new version to what changed. `stamp` is by chance.
    pub fn count_changes(&mut self, stamp: impl FnOnce() -> u32) {
        let mut list = self.to_saved();
        // Each manager has its own key, but all of them sign with the same one.
        list.private_key = None;
        list.publisher = self.publisher_key();
        self.seat
            .count_changes(|unit| list.write(Some(unit)), stamp);
    }

    pub fn private_key(&self) -> Option<[u8; 32]> {
        self.private_key
    }

    pub fn set_private_key(&mut self, key: [u8; 32]) {
        self.private_key = Some(key);
        let me = Identity::from_private(key);
        self.seat.set_me(PublicKey(*me.public()));
    }

    /// The devices that this EvolOS paired take the firmware that it signs. The
    /// key comes from its own one, so there is nothing more to keep.
    fn publisher_key(&self) -> Option<[u8; 32]> {
        let own = || {
            let mut hash = Sha256::new();
            hash.update(b"EvolOS signs firmware 1");
            hash.update(self.private_key?);
            Some(hash.finalize().into())
        };
        self.publisher.or_else(own)
    }

    /// `None` without a key for this EvolOS.
    pub fn publisher(&self) -> Option<Publisher> {
        self.publisher_key().map(Publisher::from_private)
    }

    pub fn keys(&self) -> impl Iterator<Item = PublicKey> {
        self.all.iter().map(|device| device.key)
    }

    pub fn names(&self) -> Vec<(PublicKey, String)> {
        let all = self.all.iter();
        all.map(|device| (device.key, device.name.clone()))
            .collect()
    }

    /// Whether somebody waits for something from this device or looks at it.
    pub fn is_busy(&self, key: PublicKey) -> bool {
        let mut all = self.all.iter();
        self.is_wanted(key) || all.any(|device| device.key == key && device.is_busy())
    }

    fn is_wanted(&self, key: PublicKey) -> bool {
        self.is_watched(key) || self.introducing.is_running_on(key)
    }

    /// Whether this one has the page of this device open.
    pub fn is_watched_by(&self, who: Watcher, key: PublicKey) -> bool {
        self.watched.contains(&(who, key))
    }

    fn is_watched(&self, key: PublicKey) -> bool {
        self.watched.iter().any(|(_, device)| *device == key)
    }

    /// Whether this device can lose its line. It may finish reading its sensors, unless
    /// somebody needs the other device.
    pub fn can_leave(&self, key: PublicKey, for_needed: bool) -> bool {
        let mut all = self.all.iter();
        let is_measured = |device: &Device| device.key == key && device.is_only_measured();
        !self.is_busy(key) || for_needed && !self.is_wanted(key) && all.any(is_measured)
    }

    /// When a visit is due because of the sensors of this device.
    pub fn measures_at(&self, key: PublicKey) -> Option<Duration> {
        let device = self.all.iter().find(|device| device.key == key);
        device?.measures_at()
    }

    pub fn count(&self) -> usize {
        self.all.len()
    }

    pub fn knows(&self, key: PublicKey) -> bool {
        self.keys().any(|one| one == key)
    }

    /// What a person calls this device.
    pub fn name(&self, key: PublicKey) -> Option<&str> {
        let device = self.all.iter().find(|device| device.key == key);
        device.map(|device| device.name.as_str())
    }

    /// This name, or the first one with a number behind it that no device has.
    pub fn free_name(&self, wish: &str) -> String {
        first_free(wish, |name| {
            self.all.iter().all(|device| !is_same(&device.name, name))
        })
    }

    /// The name of a device that was just paired. It belongs to this EvolOS already, so a
    /// name never stops it. One that is in the list keeps its own if nobody typed another.
    pub fn name_for(&self, key: PublicKey, wish: &str, is_typed: bool) -> String {
        match self.name(key).filter(|_| !is_typed) {
            Some(own) => own.into(),
            None => first_free(wish, |name| self.is_free(name, key)),
        }
    }

    /// Whether a person has to say yes before this is switched.
    pub fn needs_consent(&self, key: PublicKey, function: &str) -> bool {
        let device = self.all.iter().find(|device| device.key == key);
        device.is_some_and(|device| device.needs_consent(function))
    }

    /// A person was shown what this device measures, and wants to use it. If it
    /// reports exactly these functions next, nobody has to look at them again.
    pub fn expect(&mut self, key: PublicKey, functions: Vec<Function>) {
        if let Some(device) = self.all.iter_mut().find(|device| device.key == key) {
            device.expected = Some(functions).filter(|functions| !functions.is_empty());
        }
    }

    /// Everything that has to survive a restart.
    pub fn save(&self) -> Vec<u8> {
        self.to_saved().write(self.unit())
    }

    fn to_saved(&self) -> SavedList {
        SavedList {
            private_key: self.private_key,
            folders: self.folders.clone(),
            devices: self.all.iter().map(Device::to_saved).collect(),
            updates: self.updating.to_saved(&self.all),
            publisher: self.publisher,
            introductions: self.introducing.to_saved(),
            wifi_rules: self.wifi_rules.to_saved(),
        }
    }

    /// As if the device had reported these functions and a person had
    /// described each of them.
    #[cfg(test)]
    pub(crate) fn know(&mut self, key: PublicKey, functions: &[Function], about: &str) {
        let device = self.all.iter_mut().find(|device| device.key == key);
        let device = device.expect("a device");
        let mut saved = device.to_saved();
        let said = Said {
            about: about.into(),
            harm: Harm::Possible,
        };
        let functions = functions.iter().cloned();
        saved.functions = functions.map(|one| (one, said.clone())).collect();
        *device = Device::from_saved(saved);
    }

    /// Takes along the devices that are in the list. A unit that is there stays.
    pub fn start_unit(&mut self, name: &str, id: Option<[u8; 16]>) -> DevicesEvent {
        self.seat.start(name, id);
        self.show_unit()
    }

    pub fn show_unit(&self) -> DevicesEvent {
        DevicesEvent::Unit(self.seat.show(|key| self.known(key)))
    }

    fn sort_by(&mut self, folders: Vec<String>) -> bool {
        let is_fine = are_folders(&folders);
        if is_fine {
            self.folders = folders;
        }
        is_fine
    }

    /// Adds a device after pairing. Nothing but its key makes it known.
    pub fn add(
        &mut self,
        key: PublicKey,
        name: &str,
        addresses: &[SocketAddr],
    ) -> Result<Vec<Output>, NotAdded> {
        if self.all.iter().any(|device| device.key == key) {
            return Err(NotAdded::Known);
        }
        if self.all.len() >= MAX_DEVICES {
            return Err(NotAdded::Full);
        }
        if !self.is_free(name, key) {
            return Err(NotAdded::Name);
        }
        let mut device = Device::new(key, name.into(), addresses);
        device.lead(self.lead.clone());
        let events = device.show();
        self.all.push(device);
        Ok(events.into_iter().map(Output::Chat).collect())
    }

    /// Adds a device after pairing, or finds it again. The new addresses count.
    pub fn paired(
        &mut self,
        key: PublicKey,
        name: &str,
        addresses: &[SocketAddr],
    ) -> Result<Vec<Output>, NotAdded> {
        if !self.keys().any(|one| one == key) {
            return self.add(key, name, addresses);
        }
        if !self.is_free(name, key) {
            return Err(NotAdded::Name);
        }
        let lead = self.lead.clone();
        Ok(self.with(key, |device| {
            device.name = name.into();
            // The cable can have changed whom it obeys.
            device.lead(lead);
            addresses
                .iter()
                .rev()
                .for_each(|one| device.reached_at(*one));
            shown()
        }))
    }

    /// Where to look for a device, the best address first.
    pub fn addresses(&self, key: PublicKey) -> &[SocketAddr] {
        let device = self.all.iter().find(|device| device.key == key);
        device.map_or(&[], Device::addresses)
    }

    /// When [`Input::Nothing`] has something to do at the latest.
    pub fn deadline(&self) -> Option<Duration> {
        let devices = self.all.iter().filter_map(Device::deadline);
        let more = [
            self.updating_deadline(),
            self.introducing_deadline(),
            self.moving_deadline(),
        ];
        devices.chain(more.into_iter().flatten()).min()
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        self.tell_lead();
        match input {
            Input::ChatConnected => {
                self.watch(Watcher::Here, None, now);
                let folders = DevicesEvent::Folders(self.folders.clone());
                let devices = self.all.iter().flat_map(Device::show);
                let events = [folders, self.show_unit()].into_iter().chain(devices);
                let events = events.chain(self.introducing.show());
                let events = events.chain(self.wifi_rules.show());
                let mut events: Vec<DevicesEvent> = events.collect();
                events.extend(self.show_moving());
                events.into_iter().map(Output::Chat).collect()
            }
            Input::Chat(request) => self.request(request, now),
            Input::Connected { device, address } => {
                self.with(device, |device| device.connected(address, now))
            }
            Input::Reply {
                device,
                number,
                reply,
            } => self.with(device, |device| device.reply(number, *reply, now)),
            Input::Lost(device) => self.with(device, |device| device.lost(now)),
            Input::Left(device) => self.with(device, Device::left),
            Input::Missed { device, is_refused } => {
                self.with(device, |device| device.missed(is_refused))
            }
            Input::Look(device) => self.with(device, |device| device.look(now)),
            Input::KeepsWifi(name) => Vec::from([Output::Chat(DevicesEvent::KeepsWifi(name))]),
            Input::Nothing => {
                let keys: Vec<PublicKey> = self.all.iter().map(|device| device.key).collect();
                let step = |key| self.with(key, |device| device.check_time(now));
                keys.into_iter().flat_map(step).collect()
            }
        }
    }

    /// Why a request would change nothing, for those that [`Devices::handle`] drops without a
    /// word. Those with a number get their own answer in any case.
    pub fn objection(&self, request: &DevicesRequest) -> Option<DeviceProblem> {
        let find = |key: &PublicKey| self.all.iter().find(|device| device.key == *key);
        let (DevicesRequest::Read { device, .. }
        | DevicesRequest::Switch { device, .. }
        | DevicesRequest::Describe { device, .. }
        | DevicesRequest::Tag { device, .. }
        | DevicesRequest::Allow { device, .. }
        | DevicesRequest::Rename { device, .. }
        | DevicesRequest::Say { device, .. }
        | DevicesRequest::Accept { device, .. }
        | DevicesRequest::Remove { device }
        | DevicesRequest::Setup { device, .. }
        | DevicesRequest::Updates { device, .. }
        | DevicesRequest::Update { device, .. }) = request
        else {
            let is_fine = !matches!(request, DevicesRequest::Folders(all) if !are_folders(all));
            return (!is_fine).then_some(DeviceProblem::Busy);
        };
        let Some(known) = find(device) else {
            return Some(DeviceProblem::UnknownDevice);
        };
        match request {
            DevicesRequest::Tag { tags, .. } if !are_tags(tags) => Some(DeviceProblem::Busy),
            DevicesRequest::Rename { name, .. } if !self.is_free(name, *device) => {
                Some(DeviceProblem::Name)
            }
            DevicesRequest::Accept { functions, .. } if !known.can_accept(functions) => {
                Some(DeviceProblem::Changed)
            }
            // It comes right behind a `Rename`. The list and the device never differ, whoever
            // was faster.
            DevicesRequest::Setup {
                setup: DeviceSetup::Rename(name),
                ..
            } if known.name != *name => Some(DeviceProblem::ChangedMeanwhile),
            _ => None,
        }
    }

    fn request(&mut self, request: DevicesRequest, now: Duration) -> Vec<Output> {
        if self.is_fixed() {
            return match request {
                DevicesRequest::Setup { id, setup, .. } => {
                    Wish::Setup(setup).forget();
                    failed(id, DeviceProblem::Passive)
                }
                DevicesRequest::Read { id, .. }
                | DevicesRequest::Switch { id, .. }
                | DevicesRequest::Describe { id, .. }
                | DevicesRequest::Update { id, .. }
                | DevicesRequest::EndIntroduction { id, .. }
                | DevicesRequest::SetWifi { id, .. }
                | DevicesRequest::Move { id, last: true, .. } => failed(id, DeviceProblem::Passive),
                DevicesRequest::Introduce { id, .. } => {
                    let answer = not_introduced(id, None, DeviceProblem::Passive);
                    Vec::from([Output::Chat(answer)])
                }
                // Only the active manager changes something. The view does not
                // offer it.
                _ => Vec::new(),
            };
        }
        match request {
            // Belongs to what is plugged in, see `Ports`.
            DevicesRequest::Look { .. }
            | DevicesRequest::Pair { .. }
            | DevicesRequest::Rejoin { .. }
            | DevicesRequest::StopPairing
            // Needs random numbers, see `Center`.
            | DevicesRequest::StartUnit(_)
            // See `Managers`.
            | DevicesRequest::FindUnits
            | DevicesRequest::JoinUnit(_)
            | DevicesRequest::AllowJoin(_)
            | DevicesRequest::SameDigits
            | DevicesRequest::StopJoining
            | DevicesRequest::RemoveManager(_)
            | DevicesRequest::LeaveUnit
            | DevicesRequest::ChangeActive(_)
            | DevicesRequest::TakeOver
            | DevicesRequest::RunAutomation(_)
            // See `remote`.
            | DevicesRequest::AllowRemote(_)
            | DevicesRequest::MyState(_)
            | DevicesRequest::WatchPc(_)
            | DevicesRequest::OrderPc { .. }
            | DevicesRequest::AnswerRemote { .. }
            | DevicesRequest::OpenRemote { .. }
            | DevicesRequest::CloseRemote(_)
            | DevicesRequest::ReadVisits
            | DevicesRequest::CloseFromAfar
            // See `Automation`.
            | DevicesRequest::StartAutomationOver => Vec::new(),
            DevicesRequest::RenameUnit(name) => {
                if let Some(unit) = self.seat.own_unit() {
                    unit.members.rename(&name);
                }
                Vec::from([Output::Chat(self.show_unit())])
            }
            DevicesRequest::EndUnit => {
                self.seat.end();
                Vec::from([Output::Chat(self.show_unit())])
            }
            DevicesRequest::Read {
                id,
                device,
                function,
            } => self.wish(id, device, Wish::Read(function), now),
            DevicesRequest::Switch {
                id,
                device,
                function,
                on,
                agreed,
            } => {
                let wish = Wish::Switch {
                    function,
                    on,
                    agreed,
                };
                self.wish(id, device, wish, now)
            }
            DevicesRequest::Describe {
                id,
                device,
                functions,
            } => match Functions::from_slice(&functions) {
                Ok(functions) => self.wish(id, device, Wish::Describe(Box::new(functions)), now),
                Err(_) => failed(id, DeviceProblem::TooMany),
            },
            DevicesRequest::Allow { device, rights } => {
                self.with(device, |device| device.allow(rights, now))
            }
            DevicesRequest::Rename { device, name } => {
                if !self.is_free(&name, device) {
                    return Vec::new();
                }
                self.with(device, |device| {
                    device.name = name;
                    shown()
                })
            }
            DevicesRequest::Tag { device, tags } => self.with(device, |device| device.tag(tags)),
            DevicesRequest::Folders(folders) => {
                if !self.sort_by(folders) {
                    return Vec::new();
                }
                let folders = DevicesEvent::Folders(self.folders.clone());
                Vec::from([Output::Chat(folders)])
            }
            DevicesRequest::Say {
                device,
                function,
                said,
            } => self.with(device, |device| Outcome {
                is_changed: device.say(&function, said),
                ..Outcome::default()
            }),
            DevicesRequest::Accept { device, functions } => {
                self.with(device, |device| device.accept_seen(&functions, now))
            }
            DevicesRequest::Watch(device) => self.watch(Watcher::Here, device, now),
            DevicesRequest::Setup { id, device, setup } => {
                if let DeviceSetup::Join(_) = setup {
                    self.decide_wifi(device);
                }
                self.wish(id, device, Wish::Setup(setup), now)
            }
            DevicesRequest::Introduce { id, introduction } => self.introduce(id, introduction),
            DevicesRequest::EndIntroduction { id, introduction } => {
                self.end_introduction(id, &introduction)
            }
            // See `Control`.
            DevicesRequest::Answer { .. }
            | DevicesRequest::Probe { .. }
            | DevicesRequest::StopProbe
            | DevicesRequest::Install { .. } => Vec::new(),
            DevicesRequest::SetWifi { id, place, network } => self.set_wifi(id, place, network),
            DevicesRequest::Move {
                id,
                network,
                devices,
                last,
            } => self.ask_move(id, network, devices, last),
            DevicesRequest::StopMoving => {
                self.stop_moving();
                Vec::new()
            }
            DevicesRequest::Updates { device, updates } => {
                self.choose_updates(device, updates);
                self.with(device, |_| shown())
            }
            DevicesRequest::Update { id, device } => match self.ask_update(device) {
                Ok(()) => Vec::from([Output::Chat(DevicesEvent::Done { id })]),
                Err(problem) => failed(id, problem),
            },
            DevicesRequest::Remove { device } => {
                self.watched.retain(|(_, one)| *one != device);
                let Some(index) = self.all.iter().position(|one| one.key == device) else {
                    return Vec::new();
                };
                self.decide_wifi(device);
                let mut removed = self.all.remove(index);
                let goodbye = removed.goodbye();
                let mut outputs = told(removed.end());
                outputs.push(Output::Chat(DevicesEvent::Removed(device)));
                outputs.extend(self.end_introductions_of(device));
                outputs.push(match goodbye {
                    Some(number) => Output::Leave { device, number },
                    None if removed.is_connected() => Output::LeaveLater {
                        device,
                        addresses: removed.addresses().into(),
                        name: removed.name,
                    },
                    None => Output::Disconnect(device),
                });
                outputs
            }
        }
    }

    /// Somebody opens the page of a device, or closes it. The device is asked for its
    /// details as long as anybody has it open.
    pub fn watch(&mut self, who: Watcher, key: Option<PublicKey>, now: Duration) -> Vec<Output> {
        let old = self.watched.iter().position(|(one, _)| *one == who);
        if let Some((_, old)) = old.map(|at| self.watched.remove(at))
            && !self.is_watched(old)
        {
            self.with(old, |device| device.watch(false, now));
        }
        let Some(key) = key.filter(|key| self.knows(*key)) else {
            return Vec::new();
        };
        self.watched.push((who, key));
        self.with(key, |device| device.watch(true, now))
    }

    /// The chat here is gone, and what it wanted goes on.
    pub fn chat_lost(&mut self) {
        self.all.iter_mut().for_each(Device::chat_lost);
        self.introducing.chat_lost();
    }

    fn wish(&mut self, id: u32, key: PublicKey, wish: Wish, now: Duration) -> Vec<Output> {
        if self.all.iter().all(|device| device.key != key) {
            wish.forget();
            return failed(id, DeviceProblem::UnknownDevice);
        }
        self.with(key, |device| device.wish(id, wish, now))
    }

    /// An unknown device changes nothing.
    pub(crate) fn with(
        &mut self,
        key: PublicKey,
        step: impl FnOnce(&mut Device) -> Outcome,
    ) -> Vec<Output> {
        let Some(device) = self.all.iter_mut().find(|device| device.key == key) else {
            return Vec::new();
        };
        let mut outcome = step(device);
        if outcome.is_challenged {
            self.seat.challenge();
        }
        if let Some(number) = outcome.number {
            self.seat.raise(number);
        }
        self.has_news |= outcome.has_accepted;
        // The new state comes first, so an answer never contradicts the list.
        let events = if outcome.is_changed {
            device.show()
        } else {
            Vec::new()
        };
        let send = outcome.send.take();
        let hangs_up = outcome.hangs_up;
        let mut outputs: Vec<Output> = events.into_iter().map(Output::Chat).collect();
        outputs.extend(outcome.has_measured.then_some(Output::Measured(key)));
        outputs.extend(told(outcome));
        outputs.extend(send.map(|(number, request)| Output::Send {
            device: key,
            number,
            request: Box::new(request),
        }));
        // Whatever goes out right before that gets lost.
        outputs.extend(hangs_up.then_some(Output::HangUp(key)));
        outputs
    }

    /// Another list counts now, so nobody here does what still waits for a device of this
    /// one. Whoever asked for it hears that.
    fn give_up(&mut self) -> Vec<Output> {
        let devices = self.all.iter_mut();
        devices.flat_map(|device| told(device.end())).collect()
    }

    fn is_free(&self, name: &str, key: PublicKey) -> bool {
        let mut others = self.all.iter().filter(|device| device.key != key);
        is_name(name) && !others.any(|device| device.name.eq_ignore_ascii_case(name))
    }
}

impl Part for Devices {
    type Told = Vec<Output>;

    const MOST: usize = DEVICES.most;

    fn seat(&self) -> &Seat {
        &self.seat
    }

    fn seat_mut(&mut self) -> &mut Seat {
        &mut self.seat
    }

    fn adopt(
        &mut self,
        data: &[u8],
        from: PublicKey,
        unit_id: [u8; 16],
        now: Duration,
    ) -> Result<(Vec<Output>, Option<Vec<String>>), Unreadable> {
        let (saved, unit) = SavedList::read(data)?;
        let unit = unit.ok_or(Unreadable)?;
        let was_active = self.seat.own_unit().is_some();
        if !self.seat.accepts(&unit, from, unit_id) {
            return Err(Unreadable);
        }
        let new = Devices {
            private_key: self.private_key,
            moves: self.hand_over_moves(),
            seat: self.seat.with_copy(unit),
            ..Devices::from_saved(saved)
        };
        let mut old = core::mem::replace(self, new);
        self.updating.take_files(&mut old.updating);
        self.take_sensors(&mut old);
        let is_gone = |key: &PublicKey| self.keys().all(|one| one != *key);
        let (gone, names): (Vec<PublicKey>, Vec<String>) = old
            .names()
            .into_iter()
            .filter(|(key, _)| is_gone(key))
            .unzip();
        let overruled = was_active.then_some(names);
        let gone = gone.into_iter().map(DevicesEvent::Removed);
        let ended = old.introducing.replaced_by(&self.introducing);
        let mut outputs: Vec<Output> = gone.chain(ended).map(Output::Chat).collect();
        outputs.extend(self.handle(Input::ChatConnected, now));
        outputs.extend(old.introducing.stopped().map(Output::Chat));
        outputs.extend(old.give_up());
        Ok((outputs, overruled))
    }

    /// The key of this EvolOS stays.
    fn leave(&mut self, now: Duration) -> Vec<Output> {
        let new = Devices {
            private_key: self.private_key,
            moves: self.hand_over_moves(),
            seat: self.seat.left(),
            ..Devices::default()
        };
        let mut old = core::mem::replace(self, new);
        let gone = old.keys().map(DevicesEvent::Removed);
        let ended = old.introducing.replaced_by(&self.introducing);
        let mut outputs: Vec<Output> = gone.chain(ended).map(Output::Chat).collect();
        outputs.extend(self.handle(Input::ChatConnected, now));
        outputs.extend(old.give_up());
        outputs
    }

    fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    fn has_orders(&self) -> bool {
        self.is_keeping || self.is_waited_for()
    }

    /// `None` if no device has said it yet.
    fn known(&self, manager: PublicKey) -> Option<u16> {
        let owners = self.all.iter().filter_map(|device| device.owners.as_ref());
        let mut owners = owners.peekable();
        owners.peek()?;
        Some(owners.filter(|all| all.contains(&manager)).count() as u16)
    }
}

/// Nobody does this, so its password goes at once.
pub(crate) fn forget(request: DevicesRequest) {
    if let DevicesRequest::Setup { setup, .. } = request {
        Wish::Setup(setup).forget();
    }
}

/// The first one of `wish`, `wish 2`, `wish 3` and so on. A number that stands there already
/// goes on.
fn first_free(wish: &str, is_free: impl Fn(&str) -> bool) -> String {
    let wish = if is_name(wish) { wish } else { "Device" };
    if is_free(wish) {
        return wish.into();
    }
    let split = wish.rsplit_once(' ');
    let split = split.and_then(|(base, last)| Some((base, last.parse::<u16>().ok()?)));
    let (base, last) = split.unwrap_or((wish, 1));
    let mut numbered = (u32::from(last) + 1..).map(|number| {
        let number = format!(" {number}");
        let end = base.floor_char_boundary(MAX_NAME - number.len());
        format!("{}{number}", base[..end].trim_end())
    });
    // There are more names than devices.
    numbered.find(|name| is_free(name)).unwrap_or_default()
}

/// Whether these groups of tags can make the folders.
fn are_folders(folders: &[String]) -> bool {
    let is_group = |group: &String| {
        Tag {
            group: None,
            value: group.clone(),
        }
        .is_valid()
    };
    folders.len() <= MAX_FOLDERS && folders.iter().all(is_group)
}

/// For whoever asked.
fn told(outcome: Outcome) -> Vec<Output> {
    let events = outcome.events.into_iter().map(Output::Chat);
    let control = outcome.control.into_iter();
    let control = control.map(|(number, result)| Output::Control { number, result });
    events.chain(control).collect()
}

fn shown() -> Outcome {
    Outcome {
        is_changed: true,
        ..Outcome::default()
    }
}

pub fn failed(id: u32, problem: DeviceProblem) -> Vec<Output> {
    Vec::from([Output::Chat(DevicesEvent::Failed { id, problem })])
}
