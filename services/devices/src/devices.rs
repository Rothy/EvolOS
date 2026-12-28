//! The list of all paired devices, and who gets which message.

use alloc::{boxed::Box, rc::Rc, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
#[cfg(test)]
use evolos_device::Function;
use evolos_device::{Functions, MAX_STEP, PublicKey, Reply, Request};
use evolos_protocol::{
    Contact, DeviceProblem, DevicesEvent, DevicesRequest, MAX_DEVICES, MAX_FOLDERS, ManagerInfo,
    Tag, UnitInfo,
};
#[cfg(test)]
use evolos_protocol::{Harm, Said};
use evolos_secure::{Identity, Publisher};
use sha2::{Digest, Sha256};

use crate::{
    device::{
        Device, Outcome, Wish, is_name,
        leading::{Lead, short_name},
    },
    saved::{SavedList, Unreadable},
    unit::{Unit, Version},
    updating::Updating,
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

/// What is known about another manager until EvolOS ends.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    key: PublicKey,
    pub contact: Contact,
    pub has: Option<Version>,
    pub cannot_save: bool,
    /// How many devices accept it, as the active manager says.
    pub known: Option<u16>,
}

#[derive(Default)]
pub struct Devices {
    pub(crate) all: Vec<Device>,
    /// The groups of tags that make folders, from the outside to the inside.
    folders: Vec<String>,
    /// With it, this EvolOS proves to devices who it is. Nobody else may see it.
    private_key: Option<[u8; 32]>,
    /// The public key that belongs to it.
    me: Option<PublicKey>,
    /// `None` until a person starts one or joins one.
    unit: Option<Unit>,
    /// What the other managers get, to notice a change.
    shared: Option<Vec<u8>>,
    seen: Vec<Seen>,
    /// Its page is open.
    watched: Option<PublicKey>,
    /// Another manager is about to take over, so nothing new begins here.
    is_paused: bool,
    /// What the devices were told to know about the unit.
    lead: Option<Rc<Lead>>,
    /// A device obeys another manager.
    is_challenged: bool,
    pub(crate) updating: Updating,
    /// Signs firmware, if it came from another manager of the unit.
    publisher: Option<[u8; 32]>,
}

/// Another manager took over in the meantime. These devices are only here.
pub struct Overruled(pub Vec<String>);

impl Devices {
    /// Takes the list from the stick in place of this one. It stays as it is if
    /// the stick has something that this EvolOS does not understand, and then
    /// nothing may be saved over it.
    pub fn load(&mut self, data: &[u8]) -> Result<(), Unreadable> {
        let (saved, unit) = SavedList::read(data)?;
        let private_key = saved.private_key;
        *self = Devices::from_saved(saved, unit);
        if let Some(key) = private_key {
            self.set_private_key(key);
        }
        Ok(())
    }

    fn from_saved(saved: SavedList, unit: Option<Unit>) -> Devices {
        let mut new = Devices {
            unit,
            ..Devices::default()
        };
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
        new.publisher = saved.publisher;
        new
    }

    /// Takes what the active manager sent in place of everything here. Returns
    /// what the chat has to know.
    pub fn adopt(
        &mut self,
        data: &[u8],
        from: PublicKey,
        unit_id: [u8; 16],
        now: Duration,
    ) -> Result<(Vec<Output>, Option<Overruled>), Unreadable> {
        let (saved, unit) = SavedList::read(data)?;
        let unit = unit.ok_or(Unreadable)?;
        let was_active = self.own_unit().is_some();
        let is_right = unit.id == unit_id
            && unit.active == from
            && self
                .unit
                .as_ref()
                .is_none_or(|own| unit.rank() >= own.rank())
            && self.me().is_some_and(|me| me != from && unit.knows(me));
        if !is_right {
            return Err(Unreadable);
        }
        let new = Devices {
            private_key: self.private_key,
            me: self.me,
            seen: core::mem::take(&mut self.seen),
            ..Devices::from_saved(saved, Some(unit))
        };
        let mut old = core::mem::replace(self, new);
        self.updating.take_files(&mut old.updating);
        let is_gone = |key: &PublicKey| self.keys().all(|one| one != *key);
        let (gone, names): (Vec<PublicKey>, Vec<String>) = old
            .names()
            .into_iter()
            .filter(|(key, _)| is_gone(key))
            .unzip();
        let overruled = was_active.then_some(Overruled(names));
        let gone = gone.into_iter().map(DevicesEvent::Removed);
        let mut outputs: Vec<Output> = gone.map(Output::Chat).collect();
        outputs.extend(self.handle(Input::ChatConnected, now));
        Ok((outputs, overruled))
    }

    /// Before another manager takes over, nothing new begins, but what a person
    /// asked for already is finished.
    pub fn pause(&mut self, is_paused: bool) {
        self.is_paused = is_paused;
    }

    /// The list belongs to another manager, or will in a moment.
    pub fn is_fixed(&self) -> bool {
        self.is_paused || self.is_passive()
    }

    /// Somebody waits for a device.
    pub fn has_orders(&self) -> bool {
        self.all.iter().any(Device::has_orders)
    }

    /// Whether this EvolOS may talk to the devices now. They belong to the
    /// active manager only.
    pub fn may_visit(&self) -> bool {
        !self.is_passive() && (!self.is_paused || self.has_orders())
    }

    /// Changes who is active. Everything else in the list stays.
    pub fn lead(&mut self, active: PublicKey, number: u32, stamp: u32) {
        self.is_paused = false;
        if let Some(unit) = &mut self.unit {
            unit.lead(active, number, stamp);
        }
        // What was known about the others came from the old manager.
        self.seen.clear();
        self.shared = None;
        self.is_challenged = false;
    }

    /// Whether a device obeys another manager since the last question.
    pub fn take_challenge(&mut self) -> bool {
        core::mem::take(&mut self.is_challenged)
    }

    /// What a device has to know about the unit, or about this EvolOS alone.
    /// `None` without a key and on a passive manager.
    pub fn lead_for_new(&self) -> Option<Lead> {
        let me = self.me()?;
        let Some(unit) = &self.unit else {
            return Some(Lead::alone(me));
        };
        let managers = unit.managers.iter();
        let managers = managers.map(|one| (one.key, short_name(&one.name)));
        (unit.active == me).then(|| Lead {
            me,
            number: unit.version.number,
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

    /// How many devices accept this manager. `None` if none has said it yet.
    pub fn known(&self, key: PublicKey) -> Option<u16> {
        let owners = self.all.iter().filter_map(|device| device.owners.as_ref());
        let mut owners = owners.peekable();
        owners.peek()?;
        Some(owners.filter(|all| all.contains(&key)).count() as u16)
    }

    /// The copy goes, but the key of this EvolOS stays.
    pub fn leave(&mut self, now: Duration) -> Vec<Output> {
        let new = Devices {
            private_key: self.private_key,
            me: self.me,
            ..Devices::default()
        };
        let old = core::mem::replace(self, new);
        let gone = old.keys().map(DevicesEvent::Removed);
        let mut outputs: Vec<Output> = gone.map(Output::Chat).collect();
        outputs.extend(self.handle(Input::ChatConnected, now));
        outputs
    }

    /// The public key of this EvolOS.
    pub fn me(&self) -> Option<PublicKey> {
        self.me
    }

    pub fn unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }

    /// `None` as well if another EvolOS is the active manager.
    pub fn own_unit(&mut self) -> Option<&mut Unit> {
        let me = self.me();
        self.unit.as_mut().filter(|unit| Some(unit.active) == me)
    }

    /// Whether this EvolOS only keeps a copy for the active manager.
    pub fn is_passive(&self) -> bool {
        self.unit.is_some() && self.unit.as_ref().map(|unit| unit.active) != self.me()
    }

    pub fn seen(&mut self, key: PublicKey) -> &mut Seen {
        let at = self.seen.iter().position(|one| one.key == key);
        let at = at.unwrap_or_else(|| {
            self.seen.push(Seen {
                key,
                contact: Contact::None,
                has: None,
                cannot_save: false,
                known: None,
            });
            self.seen.len() - 1
        });
        &mut self.seen[at]
    }

    /// Gives a new version to what changed. `stamp` is by chance.
    pub fn count_changes(&mut self, stamp: impl FnOnce() -> u32) {
        if self.own_unit().is_none() {
            self.shared = None;
            return;
        }
        let new = self.to_share();
        if self.shared != new {
            if self.shared.is_some()
                && let Some(unit) = &mut self.unit
            {
                unit.version.counter = unit.version.counter.wrapping_add(1);
                unit.version.stamp = stamp();
            }
            self.shared = self.to_share();
        }
    }

    /// Everything that another manager needs, and its version. Only the active
    /// one has it.
    pub fn shared(&self) -> Option<(Version, &[u8])> {
        Some((self.unit.as_ref()?.version, self.shared.as_deref()?))
    }

    fn to_share(&self) -> Option<Vec<u8>> {
        let mut list = self.to_saved();
        list.private_key = None;
        list.publisher = self.publisher_key();
        self.unit.as_ref().map(|unit| list.write(Some(unit)))
    }

    pub fn private_key(&self) -> Option<[u8; 32]> {
        self.private_key
    }

    pub fn set_private_key(&mut self, key: [u8; 32]) {
        self.private_key = Some(key);
        self.me = Some(PublicKey(*Identity::from_private(key).public()));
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
        self.watched == Some(key) || all.any(|device| device.key == key && device.is_busy())
    }

    pub fn count(&self) -> usize {
        self.all.len()
    }

    /// Everything that has to survive a restart.
    pub fn save(&self) -> Vec<u8> {
        self.to_saved().write(self.unit.as_ref())
    }

    fn to_saved(&self) -> SavedList {
        SavedList {
            private_key: self.private_key,
            folders: self.folders.clone(),
            devices: self.all.iter().map(Device::to_saved).collect(),
            updates: self.updating.to_saved(&self.all),
            publisher: self.publisher,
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
        if self.unit.is_none() {
            let me = self.me();
            self.unit = id.zip(me).and_then(|(id, me)| Unit::start(name, id, me));
        }
        self.show_unit()
    }

    pub fn show_unit(&self) -> DevicesEvent {
        let me = self.me();
        let info = |unit: &Unit| {
            let managers = unit.managers.iter().map(|one| {
                let seen = self.seen.iter().find(|seen| seen.key == one.key);
                let is_me = Some(one.key) == me;
                let is_active = one.key == unit.active;
                let has = seen.and_then(|seen| seen.has);
                let known = if self.is_passive() {
                    seen.and_then(|seen| seen.known)
                } else {
                    self.known(one.key)
                };
                ManagerInfo {
                    known,
                    key: one.key,
                    name: one.name.clone(),
                    is_active,
                    is_me,
                    contact: seen.map_or(Contact::None, |seen| seen.contact),
                    has_all: is_active || is_me || has == Some(unit.version),
                    cannot_save: seen.is_some_and(|seen| seen.cannot_save),
                }
            });
            UnitInfo {
                name: unit.name.clone(),
                managers: managers.collect(),
            }
        };
        DevicesEvent::Unit(self.unit.as_ref().map(info))
    }

    fn sort_by(&mut self, folders: Vec<String>) -> bool {
        let is_group = |group: &String| {
            Tag {
                group: None,
                value: group.clone(),
            }
            .is_valid()
        };
        let is_fine = folders.len() <= MAX_FOLDERS && folders.iter().all(is_group);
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
        devices.chain(self.updating_deadline()).min()
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        self.tell_lead();
        match input {
            Input::ChatConnected => {
                self.watch(None, now);
                let folders = DevicesEvent::Folders(self.folders.clone());
                let devices = self.all.iter().flat_map(Device::show);
                let events = [folders, self.show_unit()].into_iter().chain(devices);
                events.map(Output::Chat).collect()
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
            Input::Nothing => {
                let keys: Vec<PublicKey> = self.all.iter().map(|device| device.key).collect();
                let step = |key| self.with(key, |device| device.check_time(now));
                keys.into_iter().flat_map(step).collect()
            }
        }
    }

    fn request(&mut self, request: DevicesRequest, now: Duration) -> Vec<Output> {
        if self.is_fixed() {
            return match request {
                DevicesRequest::Read { id, .. }
                | DevicesRequest::Switch { id, .. }
                | DevicesRequest::Describe { id, .. }
                | DevicesRequest::Setup { id, .. }
                | DevicesRequest::Update { id, .. } => failed(id, DeviceProblem::Passive),
                // Only the active manager changes something. The view does not
                // offer it.
                _ => Vec::new(),
            };
        }
        match request {
            // Belongs to what is plugged in, see `Ports`.
            DevicesRequest::Look { .. }
            | DevicesRequest::Pair { .. }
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
            | DevicesRequest::TakeOver => Vec::new(),
            DevicesRequest::RenameUnit(name) => {
                if let Some(unit) = &mut self.unit {
                    unit.rename(&name);
                }
                Vec::from([Output::Chat(self.show_unit())])
            }
            DevicesRequest::EndUnit => {
                self.unit = None;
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
            DevicesRequest::Watch(device) => self.watch(device, now),
            DevicesRequest::Setup { id, device, setup } => {
                self.wish(id, device, Wish::Setup(setup), now)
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
                if self.watched == Some(device) {
                    self.watched = None;
                }
                let Some(index) = self.all.iter().position(|one| one.key == device) else {
                    return Vec::new();
                };
                let events = self.all.remove(index).end().events;
                let mut outputs: Vec<Output> = events.into_iter().map(Output::Chat).collect();
                outputs.push(Output::Chat(DevicesEvent::Removed(device)));
                outputs.push(Output::Disconnect(device));
                outputs
            }
        }
    }

    fn watch(&mut self, key: Option<PublicKey>, now: Duration) -> Vec<Output> {
        if let Some(old) = self.watched.take() {
            self.with(old, |device| device.watch(false, now));
        }
        self.watched = key.filter(|key| self.keys().any(|one| one == *key));
        self.watched.map_or(Vec::new(), |key| {
            self.with(key, |device| device.watch(true, now))
        })
    }

    fn wish(&mut self, id: u32, key: PublicKey, wish: Wish, now: Duration) -> Vec<Output> {
        if self.all.iter().all(|device| device.key != key) {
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
        let outcome = step(device);
        self.is_challenged |= outcome.is_challenged;
        if let (Some(number), Some(unit)) = (outcome.number, &mut self.unit)
            && !self.is_paused
            && number.saturating_sub(unit.version.number) <= MAX_STEP
        {
            unit.version.number = unit.version.number.max(number);
        }
        // The new state comes first, so an answer never contradicts the list.
        let mut events = if outcome.is_changed {
            device.show()
        } else {
            Vec::new()
        };
        events.extend(outcome.events);
        let mut outputs: Vec<Output> = events.into_iter().map(Output::Chat).collect();
        outputs.extend(outcome.send.map(|(number, request)| Output::Send {
            device: key,
            number,
            request: Box::new(request),
        }));
        outputs
    }

    fn is_free(&self, name: &str, key: PublicKey) -> bool {
        let mut others = self.all.iter().filter(|device| device.key != key);
        is_name(name) && !others.any(|device| device.name.eq_ignore_ascii_case(name))
    }
}

fn shown() -> Outcome {
    Outcome {
        is_changed: true,
        ..Outcome::default()
    }
}

fn failed(id: u32, problem: DeviceProblem) -> Vec<Output> {
    Vec::from([Output::Chat(DevicesEvent::Failed { id, problem })])
}
