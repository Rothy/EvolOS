//! What EvolOS Embedded does on every chip. Everything about a certain chip is
//! behind [`Board`], so all of this can be tested on a PC.
#![cfg_attr(not(test), no_std)]

mod choice;
mod helper;
mod kept;
mod managers;
mod neighbors;
mod network;
mod parts;
mod rules;
#[cfg(test)]
mod tests;
mod update;

pub use choice::Entry;
pub use helper::{FEWEST_PULSES, Log, TICK_NANOSECONDS, find_speed};
pub use kept::{MAX_KEPT, SLOTS};
pub use neighbors::Order;

use embedded_hal::i2c::I2c;
use evolos_device::{
    About, Access, Addresses, By, Caution, Ear, Function, Functions, Heard, Kept, Kind, Name,
    NetworkName, NetworkProblem, Owner, Owners, PART, Problem, PublicKey, Publisher, Publishers,
    Pull, Refusal, Reply, Request, Right, Rights, Rules, Start, Task, Voltage,
    frame::{Frame, refusal},
};
use evolos_parts::Parts;
use evolos_secure::{Identity, Key, Random};
use kept::Place;
use managers::Lead;
use neighbors::Neighbors;
use network::{Network, Saved};
use rules::Outputs;
use serde::{Serialize, de::DeserializeOwned};
use update::Update;

/// Whether a function may use a pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinUse {
    Free,
    /// Usable, but the user should know about its second task.
    Caution(Task),
    Needed(Task),
    Missing,
}

pub struct Facts {
    pub chip: &'static str,
    pub firmware: &'static str,
    pub id: [u8; 6],
    pub uptime_seconds: u32,
    pub free_memory: u32,
    pub start: Start,
}

/// The pins of a bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wires {
    pub data: u8,
    pub clock: u8,
}

/// A chip and the board around it.
pub trait Board {
    type Bus: I2c;
    fn rule(&self, pin: u8) -> PinUse;
    /// Sets the level before the pin starts to drive, so nothing flickers.
    fn output(&mut self, pin: u8, high: bool);
    fn input(&mut self, pin: u8, pull: Pull);
    /// The pin neither drives nor pulls any more.
    fn release(&mut self, pin: u8);
    /// Replaces the bus. Without wires, its pins are free again.
    fn connect(&mut self, wires: Option<Wires>);
    /// Nothing on it may stop the chip for long, whatever its wires do.
    fn bus(&mut self) -> Option<&mut Self::Bus>;
    /// The level at the pin itself, also for an output.
    fn is_high(&self, pin: u8) -> bool;
    /// Measures at a free pin without driving or pulling it, and leaves it so.
    /// `None` if the chip cannot do that there.
    fn voltage(&mut self, pin: u8) -> Option<Voltage>;
    /// Listens to a serial port at a free pin, from the start, or stops. It
    /// never sends.
    fn listen(&mut self, ear: Option<Ear>);
    /// What was heard, from the character with this number.
    fn heard(&mut self, from: u32) -> Heard;
    fn facts(&self) -> Facts;
    /// Since the start. Never goes back.
    fn milliseconds(&self) -> u64;
    /// Reads from one of the [`SLOTS`] that survive without power.
    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool;
    /// Replaces a slot. Returns whether it worked.
    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool;
    /// In which of the two places for a firmware this one is, 0 or 1. `None` if
    /// the bootloader could not go back to it after an update.
    fn running(&mut self) -> Option<usize>;
    /// Reads one of the two entries that tell the bootloader what to start.
    fn load_choice(&mut self, index: usize) -> Option<Entry>;
    fn save_choice(&mut self, index: usize, entry: &Entry) -> bool;
    /// How many bytes fit into the place that does not run.
    fn room(&mut self) -> u32;
    /// Writes there. The parts come in order, without gaps.
    fn write_firmware(&mut self, start: u32, data: &[u8]) -> bool;
    fn read_firmware(&mut self, start: u32, data: &mut [u8; PART]) -> bool;
}

/// The second one goes where firmware before 0.10.0 does not see it.
fn keep(board: &mut impl Board, [first, second]: &Saved) -> bool {
    let mut save = || kept::save_with(board, Place::Network, first, second);
    // The other time, so that no password from before is left.
    let is_saved = save();
    if is_saved {
        save();
    }
    is_saved
}

/// Who sent a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    /// Whoever holds the cable may do everything.
    Cable,
    /// Over a connection that proved this key.
    Owner(PublicKey),
}

pub struct Node<B> {
    board: B,
    functions: Functions,
    kept: Kept,
    network: Network,
    name: Name,
    identity: Option<Identity>,
    owners: Owners,
    lead: Lead,
    publishers: Publishers,
    update: Update,
    parts: Parts,
    outputs: Outputs,
    neighbors: Neighbors,
    /// Where the device listens now.
    ear: Option<Ear>,
}

impl<B: Board> Node<B> {
    /// Brings all outputs to their safe state first.
    pub fn start(mut board: B) -> Self {
        let (functions, kept) = match kept::load::<Functions>(&mut board, Place::Description) {
            Ok(Some(functions)) if functions.is_empty() => (functions, Kept::Nothing),
            // Another firmware can have other rules for the same pins.
            Ok(Some(functions)) if check(&board, &functions).is_ok() => {
                (functions, Kept::Description)
            }
            Ok(None) => (Functions::new(), Kept::Nothing),
            _ => (Functions::new(), Kept::Damaged),
        };
        // Without a readable one, the device waits for a cable.
        let networks = kept::load_with(&mut board, Place::Network).ok().flatten();
        let (first, second): (Option<Access>, Option<Access>) = networks.unwrap_or_default();
        let network = Network::new([first, second]);
        let name = kept::load(&mut board, Place::Name).ok().flatten();
        let key = kept::load::<Option<Key>>(&mut board, Place::Key);
        // If the list is damaged, nobody is an owner.
        let owners = kept::load_with(&mut board, Place::Owners).ok().flatten();
        let (owners, lead): (Owners, Lead) = owners.unwrap_or_default();
        let publishers = kept::load(&mut board, Place::Publishers).ok().flatten();
        let update = Update::start(&mut board);
        let mut node = Self {
            board,
            functions,
            kept,
            network,
            name: name.unwrap_or_default(),
            identity: key.ok().flatten().flatten().map(Identity::from_private),
            owners,
            lead,
            publishers: publishers.unwrap_or_default(),
            update,
            parts: Parts::default(),
            outputs: Outputs::default(),
            neighbors: Neighbors::default(),
            ear: None,
        };
        node.apply();
        node.load_neighbors();
        node.load_rules();
        node
    }

    pub fn answer(&mut self, asker: Asker, request: &Frame<Request>) -> Reply {
        let Some(content) = &request.content else {
            return refusal(request);
        };
        if let Err(refusal) = self.allowed(asker, content) {
            return Reply::Refused(refusal);
        }
        self.update.reached(&mut self.board);
        let result = match content {
            Request::About => Ok(Reply::About(self.about())),
            Request::Functions => Ok(Reply::Functions(self.functions.clone())),
            Request::Describe(functions) => self.describe(functions),
            Request::Switch { name, on } => self.switch(name, *on, asker),
            Request::Read { name } => self.find(name).and_then(|function| self.state(function)),
            Request::Network => Ok(Reply::Network(self.network.status())),
            Request::Join(access) => {
                let joined = self.network.join(access);
                joined.map(|()| Reply::Network(self.network.status()))
            }
            Request::Leave => self.leave(),
            Request::Rename(name) => self.rename(name),
            Request::Owners => Ok(self.listed()),
            Request::AddOwner(owner) => self.add_owner(owner),
            Request::RemoveOwner(key) => self.remove_owner(key),
            Request::Forget => self.forget(),
            Request::Publishers => Ok(Reply::Publishers(self.publishers.clone())),
            Request::Trust(publisher) => self.trust(publisher),
            Request::Distrust(key) => self.distrust(key),
            Request::Update(offer) => {
                let next = self.update.offer(&mut self.board, &self.publishers, offer);
                next.map(Reply::Next)
            }
            Request::Part { start, data } => {
                let next = self.update.part(&mut self.board, *start, data);
                next.map(Reply::Next)
            }
            Request::Install => {
                let installed = self.update.install(&mut self.board);
                installed.map(|()| Reply::Installing)
            }
            Request::Search => self.search(),
            Request::Measure(address) => self.measured(*address),
            Request::Health => Ok(self.health()),
            Request::Picture { start } => self.picture(*start),
            Request::Status(name) => self.status(name),
            Request::Rules => Ok(self.rules()),
            Request::SetRule(rule) => self.set_rule(rule),
            Request::RemoveRule(name) => self.remove_rule(name),
            Request::Resume(name) => self.resume(name),
            Request::Permits => Ok(self.permits()),
            Request::Permit(permit) => self.permit(permit),
            Request::Forbid(permit) => self.forbid(permit),
            Request::Targets => Ok(self.targets()),
            Request::SetTarget(target) => self.set_target(target),
            Request::RemoveTarget(name) => self.remove_target(name),
            Request::Events(after) => Ok(self.events(*after)),
            Request::Managers => Ok(self.managers()),
            Request::SetManagers(managers) => self.set_managers(asker, managers),
            Request::Lead(number) => self.lead(asker, *number),
            Request::Voltage(pin) => self.voltage(*pin),
            Request::Listen(ear) => self.listen(*ear),
            Request::Heard(from) => self.heard(*from),
            Request::Networks => Ok(self.networks()),
            Request::Prepare(access) => {
                let board = &mut self.board;
                let prepared = self.network.prepare(access, |new| keep(board, new));
                prepared.map(|()| self.networks())
            }
            Request::Move(access) => self.network.go(access).map(|()| self.networks()),
            Request::Confirm { .. } if asker == Asker::Cable => Err(Refusal::OnlyNetwork),
            Request::Confirm { which, keep_other } => {
                let board = &mut self.board;
                let save = |new: &Saved| keep(board, new);
                let confirmed = self.network.confirm(*which, *keep_other, save);
                confirmed.map(|()| self.networks())
            }
        };
        result.unwrap_or_else(Reply::Refused)
    }

    fn allowed(&self, asker: Asker, request: &Request) -> Result<(), Refusal> {
        let Asker::Owner(key) = asker else {
            return Ok(());
        };
        let needed = match request {
            Request::About | Request::Functions => None,
            Request::Read { .. }
            | Request::Network
            | Request::Networks
            | Request::Search
            | Request::Measure(_)
            | Request::Health
            | Request::Picture { .. }
            | Request::Status(_)
            | Request::Rules
            | Request::Events(_)
            | Request::Managers => Some(Right::Observe),
            Request::Switch { .. } | Request::Resume(_) => Some(Right::Control),
            Request::Describe(_)
            | Request::Join(_)
            | Request::Prepare(_)
            | Request::Move(_)
            | Request::Confirm { .. }
            | Request::Leave
            | Request::Rename(_)
            | Request::Owners
            | Request::Publishers
            | Request::Update(_)
            | Request::Part { .. }
            | Request::Install
            | Request::SetRule(_)
            | Request::RemoveRule(_)
            | Request::Permits
            | Request::Permit(_)
            | Request::Forbid(_)
            | Request::Targets
            | Request::SetTarget(_)
            | Request::RemoveTarget(_)
            // What another device says while it starts can hold passwords.
            | Request::Voltage(_)
            | Request::Listen(_)
            | Request::Heard(_) => Some(Right::Develop),
            // Being a manager is a right of its own.
            Request::SetManagers(_) | Request::Lead(_) if self.is_manager(&key) => None,
            Request::SetManagers(_)
            | Request::Lead(_)
            | Request::AddOwner(_)
            | Request::RemoveOwner(_)
            | Request::Trust(_)
            | Request::Distrust(_)
            | Request::Forget => {
                return Err(Refusal::OnlyCable);
            }
        };
        if self.is_permitted(&key, request) {
            return Ok(());
        }
        // Somebody can be removed while still connected.
        let Some(rights) = self.rights(&key) else {
            return Err(Refusal::NotAllowed(needed.unwrap_or(Right::Observe)));
        };
        match needed {
            Some(right) if !rights.has(right) => Err(Refusal::NotAllowed(right)),
            _ => self.obeys(&key, request),
        }
    }

    /// Whether the device has to start again now, for a new firmware or for the
    /// old one. Ask regularly.
    pub fn wants_restart(&mut self) -> bool {
        self.update.wants_restart(&mut self.board)
    }

    /// Whether somebody with this key may connect at all: an owner, or a device
    /// that may use something here.
    pub fn knows(&self, key: &PublicKey) -> bool {
        self.rights(key).is_some() || self.is_neighbor(key)
    }

    /// `None` for everybody who is no owner.
    pub fn rights(&self, key: &PublicKey) -> Option<Rights> {
        let owner = self.owners.iter().find(|owner| owner.key == *key)?;
        Some(owner.rights)
    }

    /// `None` until [`Node::make_identity`] worked.
    pub fn identity(&self) -> Option<&Identity> {
        self.identity.as_ref()
    }

    /// Makes the key of the device if it has none. Without secure random numbers
    /// nothing happens, so ask again later.
    pub fn make_identity(&mut self, random: Random) {
        if self.identity.is_none()
            && let Ok(identity) = Identity::new(random)
            && kept::save_only(&mut self.board, Place::Key, &Some(*identity.private()))
        {
            self.identity = Some(identity);
        }
    }

    /// The network to connect to, and a number that changes with it.
    pub fn network(&self) -> (u32, Option<Access>) {
        (self.network.turn(), self.network.target().cloned())
    }

    /// `turn` is the one of [`Self::network`] that the radio works on.
    pub fn network_connected(&mut self, turn: u32, addresses: &Addresses, signal: i8) {
        let board = &mut self.board;
        let save = |new: &Saved| keep(board, new);
        self.network.connected(turn, addresses, signal, save);
    }

    /// The network that the radio should listen for now, without leaving the one
    /// it is in. Then call [`Self::network_heard`].
    pub fn looks_for(&self) -> Option<NetworkName> {
        self.network.looks_for().cloned()
    }

    pub fn network_heard(&mut self, turn: u32, is_there: bool) {
        self.network.heard(turn, is_there);
    }

    fn networks(&self) -> Reply {
        Reply::Networks(self.network.all(self.board.milliseconds()))
    }

    pub fn network_failed(&mut self, turn: u32, problem: NetworkProblem) {
        self.network.failed(turn, problem);
    }

    fn leave(&mut self) -> Result<Reply, Refusal> {
        self.keep_only(Place::Network, &None::<Access>)?;
        self.network.leave();
        Ok(Reply::Network(self.network.status()))
    }

    fn rename(&mut self, name: &Name) -> Result<Reply, Refusal> {
        if !is_name(name) {
            return Err(Refusal::Name);
        }
        self.keep_only(Place::Name, name)?;
        self.name = name.clone();
        Ok(Reply::Renamed)
    }

    fn listed(&self) -> Reply {
        Reply::Owners {
            key: self
                .identity()
                .map(|identity| PublicKey(*identity.public())),
            owners: self.owners.clone(),
        }
    }

    fn add_owner(&mut self, new: &Owner) -> Result<Reply, Refusal> {
        if !is_name(&new.name) {
            return Err(Refusal::Name);
        }
        if !evolos_secure::is_usable(&new.key.0) {
            return Err(Refusal::Key);
        }
        let mut owners = self.owners.clone();
        match owners.iter_mut().find(|owner| owner.key == new.key) {
            Some(owner) => *owner = new.clone(),
            None => owners
                .push(new.clone())
                .map_err(|_| Refusal::TooManyOwners)?,
        }
        self.change_owners(owners)
    }

    fn remove_owner(&mut self, key: &PublicKey) -> Result<Reply, Refusal> {
        let mut owners = self.owners.clone();
        owners.retain(|owner| owner.key != *key);
        self.change_owners(owners)
    }

    fn change_owners(&mut self, owners: Owners) -> Result<Reply, Refusal> {
        let lead = self.lead.among(&owners);
        self.keep_owners(owners, lead)?;
        Ok(self.listed())
    }

    fn trust(&mut self, new: &Publisher) -> Result<Reply, Refusal> {
        if !is_name(&new.name) {
            return Err(Refusal::Name);
        }
        if !evolos_secure::is_publisher(&new.key.0) {
            return Err(Refusal::Key);
        }
        let mut publishers = self.publishers.clone();
        publishers.retain(|publisher| publisher.key != new.key);
        publishers
            .push(new.clone())
            .map_err(|_| Refusal::TooManyPublishers)?;
        self.keep_publishers(publishers)
    }

    fn distrust(&mut self, key: &PublicKey) -> Result<Reply, Refusal> {
        let mut publishers = self.publishers.clone();
        publishers.retain(|publisher| publisher.key != *key);
        self.update.forget();
        self.keep_publishers(publishers)
    }

    fn keep_publishers(&mut self, publishers: Publishers) -> Result<Reply, Refusal> {
        self.keep_only(Place::Publishers, &publishers)?;
        self.publishers = publishers.clone();
        Ok(Reply::Publishers(publishers))
    }

    /// The owners go first: if the power is cut in between, nobody has access to
    /// what is left.
    fn forget(&mut self) -> Result<Reply, Refusal> {
        self.keep_owners(Owners::new(), Lead::default())?;
        self.forget_neighbors()?;
        self.update.forget();
        self.keep_publishers(Publishers::new())?;
        // Whoever had the device before could have read its key.
        self.keep_only(Place::Key, &None::<Key>)?;
        self.identity = None;
        self.leave()?;
        self.keep_only(Place::Name, &Name::new())?;
        self.name = Name::new();
        self.keep_only(Place::Rules, &Rules::new())?;
        self.keep_only(Place::Description, &Functions::new())?;
        self.describe(&Functions::new())?;
        self.kept = Kept::Nothing;
        Ok(Reply::Forgotten)
    }

    fn keep_only<T: Serialize + DeserializeOwned>(
        &mut self,
        place: Place,
        content: &T,
    ) -> Result<(), Refusal> {
        if kept::save_only(&mut self.board, place, content) {
            Ok(())
        } else {
            Err(Refusal::NotSaved)
        }
    }

    fn about(&self) -> About {
        let facts = self.board.facts();
        let start = match facts.start {
            // The firmware before this one started the chip again.
            Start::Crash if self.update.first_start() => Start::Update,
            start => start,
        };
        About {
            name: self.name.clone(),
            chip: facts.chip.try_into().unwrap_or_default(),
            firmware: facts.firmware.try_into().unwrap_or_default(),
            id: facts.id,
            uptime_seconds: facts.uptime_seconds,
            free_memory: facts.free_memory,
            start,
            description: self.kept,
            update: self.update.last(),
        }
    }

    fn describe(&mut self, functions: &Functions) -> Result<Reply, Refusal> {
        let cautions = check(&self.board, functions)?;
        self.check_targets(functions)?;
        // First, so that an old rule never switches something new.
        self.keep_fitting_rules(functions)?;
        self.keep_fitting_permits(functions)?;
        if !kept::save(&mut self.board, Place::Description, functions) {
            return Err(Refusal::NotSaved);
        }
        // First of all, so that the bus no longer moves its pins.
        self.board.connect(None);
        self.parts = Parts::default();
        let mut new = functions.iter().flat_map(pins);
        if self.ear.is_some_and(|ear| new.any(|pin| pin == ear.pin)) {
            self.board.listen(None);
            self.ear = None;
        }
        for pin in self.functions.iter().flat_map(pins) {
            if !functions.iter().flat_map(pins).any(|new| new == pin) {
                self.board.release(pin);
            }
        }
        self.functions = functions.clone();
        self.kept = Kept::Description;
        self.apply();
        Ok(Reply::Described(cautions))
    }

    fn switch(&mut self, name: &Name, on: bool, asker: Asker) -> Result<Reply, Refusal> {
        let by = match asker {
            Asker::Owner(key) if self.rights(&key).is_none() => By::Neighbor,
            _ => By::Request,
        };
        let index = self.output(name)?;
        self.outputs.request(index, on, by);
        self.run();
        self.find(name).and_then(|function| self.state(function))
    }

    fn find(&self, name: &Name) -> Result<&Function, Refusal> {
        self.functions
            .iter()
            .find(|function| function.name.eq_ignore_ascii_case(name))
            .ok_or(Refusal::UnknownName)
    }

    fn state(&self, function: &Function) -> Result<Reply, Refusal> {
        let on = self.is_on(function)?;
        Ok(Reply::State { on })
    }

    /// Measured at the pin.
    fn is_on(&self, function: &Function) -> Result<bool, Refusal> {
        let (Kind::Output { active_low, .. } | Kind::Input { active_low, .. }) = function.kind
        else {
            return Err(Refusal::Bus);
        };
        Ok(self.board.is_high(function.pin) != active_low)
    }

    fn apply(&mut self) {
        self.outputs.start(&self.functions);
        for function in &self.functions {
            match function.kind {
                Kind::Output { active_low, safe } => {
                    self.board.output(function.pin, safe != active_low);
                }
                Kind::Input { pull, .. } => self.board.input(function.pin, pull),
                Kind::Bus { clock } => self.board.connect(Some(Wires {
                    data: function.pin,
                    clock,
                })),
            }
        }
    }
}

fn pins(function: &Function) -> impl Iterator<Item = u8> {
    let clock = match function.kind {
        Kind::Bus { clock } => Some(clock),
        Kind::Output { .. } | Kind::Input { .. } => None,
    };
    core::iter::once(function.pin).chain(clock)
}

type Cautions = heapless::Vec<Caution, { evolos_device::MAX_FUNCTIONS }>;

fn check(board: &impl Board, functions: &Functions) -> Result<Cautions, Refusal> {
    let mut cautions = Cautions::new();
    for (index, function) in functions.iter().enumerate() {
        let earlier = &functions[..index];
        let problem = if !is_name(&function.name) {
            Some(Problem::Name)
        } else if earlier
            .iter()
            .any(|other| other.name.eq_ignore_ascii_case(&function.name))
        {
            Some(Problem::NameTwice)
        } else if is_bus(function) && earlier.iter().any(is_bus) {
            Some(Problem::SecondBus)
        } else {
            let others = || earlier.iter().flat_map(pins);
            pins(function).enumerate().find_map(|(at, pin)| {
                if others().chain(pins(function).take(at)).any(|it| it == pin) {
                    return Some(Problem::PinTwice);
                }
                match board.rule(pin) {
                    PinUse::Missing => Some(Problem::NoSuchPin),
                    PinUse::Needed(task) => Some(Problem::PinNeeded(task)),
                    PinUse::Free | PinUse::Caution(_) => None,
                }
            })
        };
        if let Some(problem) = problem {
            return Err(Refusal::Description {
                index: index as u8,
                problem,
            });
        }
        for pin in pins(function) {
            if let PinUse::Caution(task) = board.rule(pin) {
                // There is room for every function. Only a bus could have two.
                let _ = cautions.push(Caution {
                    name: function.name.clone(),
                    task,
                });
            }
        }
    }
    Ok(cautions)
}

fn is_bus(function: &Function) -> bool {
    matches!(function.kind, Kind::Bus { .. })
}

/// Names reach the AI later, so they must not look like anything else.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name
            .chars()
            .all(|char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_'))
}
