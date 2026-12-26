//! What EvolOS Embedded does on every chip. Everything about a certain chip is
//! behind [`Board`], so all of this can be tested on a PC.
#![cfg_attr(not(test), no_std)]

mod kept;
mod network;
#[cfg(test)]
mod tests;

pub use kept::{MAX_KEPT, SLOTS};

use evolos_device::{
    About, Access, Caution, Function, Functions, Kept, Kind, Name, NetworkProblem, Problem, Pull,
    Refusal, Reply, Request, Start, Task,
    frame::{Frame, refusal},
};
use kept::Place;
use network::Network;

/// Whether a function may use a pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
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

/// A chip and the board around it.
pub trait Board {
    fn rule(&self, pin: u8) -> Rule;
    /// Sets the level before the pin starts to drive, so nothing flickers.
    fn output(&mut self, pin: u8, high: bool);
    fn input(&mut self, pin: u8, pull: Pull);
    /// The pin neither drives nor pulls any more.
    fn release(&mut self, pin: u8);
    /// The level at the pin itself, also for an output.
    fn is_high(&self, pin: u8) -> bool;
    fn facts(&self) -> Facts;
    /// Reads from one of the [`SLOTS`] that survive without power.
    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool;
    /// Replaces a slot. Returns whether it worked.
    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool;
}

pub struct Node<B> {
    board: B,
    functions: Functions,
    kept: Kept,
    network: Network,
}

impl<B: Board> Node<B> {
    /// Brings all outputs to their safe state first.
    pub fn start(mut board: B) -> Self {
        let (functions, kept) = match kept::load(&mut board, Place::Description) {
            // Another firmware can have other rules for the same pins.
            Ok(Some(functions)) if check(&board, &functions).is_ok() => {
                (functions, Kept::Description)
            }
            Ok(None) => (Functions::new(), Kept::Nothing),
            _ => (Functions::new(), Kept::Damaged),
        };
        // Without a readable one, the device waits for a cable.
        let network = kept::load::<Option<Access>>(&mut board, Place::Network);
        let network = Network::new(network.ok().flatten().flatten());
        let mut node = Self {
            board,
            functions,
            kept,
            network,
        };
        node.apply();
        node
    }

    pub fn answer(&mut self, request: &Frame<Request>) -> Reply {
        let Some(content) = &request.content else {
            return refusal(request);
        };
        let result = match content {
            Request::About => Ok(Reply::About(self.about())),
            Request::Functions => Ok(Reply::Functions(self.functions.clone())),
            Request::Describe(functions) => self.describe(functions),
            Request::Switch { name, on } => self.switch(name, *on),
            Request::Read { name } => self.find(name).map(|function| self.state(function)),
            Request::Network => Ok(Reply::Network(self.network.status())),
            Request::Join(access) if self.network.join(access) => {
                Ok(Reply::Network(self.network.status()))
            }
            Request::Join(_) => Err(Refusal::Access),
            Request::Leave => self.leave(),
        };
        result.unwrap_or_else(Reply::Refused)
    }

    /// The network to connect to, and a number that changes with it.
    pub fn network(&self) -> (u32, Option<Access>) {
        (self.network.turn(), self.network.target().cloned())
    }

    pub fn network_connected(&mut self, address: [u8; 4], signal: i8) {
        let board = &mut self.board;
        self.network.connected(address, signal, |access| {
            kept::save(board, Place::Network, &Some(access.clone()))
        });
    }

    pub fn network_failed(&mut self, problem: NetworkProblem) {
        self.network.failed(problem);
    }

    fn leave(&mut self) -> Result<Reply, Refusal> {
        // Twice, so that the password is in neither of the two slots any more.
        let nothing: Option<Access> = None;
        for _ in 0..2 {
            if !kept::save(&mut self.board, Place::Network, &nothing) {
                return Err(Refusal::NotSaved);
            }
        }
        self.network.leave();
        Ok(Reply::Network(self.network.status()))
    }

    fn about(&self) -> About {
        let facts = self.board.facts();
        About {
            chip: facts.chip.try_into().unwrap_or_default(),
            firmware: facts.firmware.try_into().unwrap_or_default(),
            id: facts.id,
            uptime_seconds: facts.uptime_seconds,
            free_memory: facts.free_memory,
            start: facts.start,
            description: self.kept,
        }
    }

    fn describe(&mut self, functions: &Functions) -> Result<Reply, Refusal> {
        let cautions = check(&self.board, functions)?;
        if !kept::save(&mut self.board, Place::Description, functions) {
            return Err(Refusal::NotSaved);
        }
        for function in &self.functions {
            if !functions.iter().any(|new| new.pin == function.pin) {
                self.board.release(function.pin);
            }
        }
        self.functions = functions.clone();
        self.kept = Kept::Description;
        self.apply();
        Ok(Reply::Described(cautions))
    }

    fn switch(&mut self, name: &Name, on: bool) -> Result<Reply, Refusal> {
        let function = self.find(name)?;
        let Kind::Output { active_low, .. } = function.kind else {
            return Err(Refusal::NotAnOutput);
        };
        let pin = function.pin;
        self.board.output(pin, on != active_low);
        self.find(name).map(|function| self.state(function))
    }

    fn find(&self, name: &Name) -> Result<&Function, Refusal> {
        self.functions
            .iter()
            .find(|function| function.name.eq_ignore_ascii_case(name))
            .ok_or(Refusal::UnknownName)
    }

    fn state(&self, function: &Function) -> Reply {
        let (Kind::Output { active_low, .. } | Kind::Input { active_low, .. }) = function.kind;
        Reply::State {
            on: self.board.is_high(function.pin) != active_low,
        }
    }

    fn apply(&mut self) {
        for function in &self.functions {
            match function.kind {
                Kind::Output { active_low, safe } => {
                    self.board.output(function.pin, safe != active_low);
                }
                Kind::Input { pull, .. } => self.board.input(function.pin, pull),
            }
        }
    }
}

type Cautions = heapless::Vec<Caution, { evolos_device::MAX_FUNCTIONS }>;

fn check(board: &impl Board, functions: &Functions) -> Result<Cautions, Refusal> {
    let mut cautions = Cautions::new();
    for (index, function) in functions.iter().enumerate() {
        let earlier = &functions[..index];
        let rule = board.rule(function.pin);
        let problem = if !is_name(&function.name) {
            Some(Problem::Name)
        } else if earlier
            .iter()
            .any(|other| other.name.eq_ignore_ascii_case(&function.name))
        {
            Some(Problem::NameTwice)
        } else if earlier.iter().any(|other| other.pin == function.pin) {
            Some(Problem::PinTwice)
        } else {
            match rule {
                Rule::Missing => Some(Problem::NoSuchPin),
                Rule::Needed(task) => Some(Problem::PinNeeded(task)),
                Rule::Free | Rule::Caution(_) => None,
            }
        };
        if let Some(problem) = problem {
            return Err(Refusal::Description {
                index: index as u8,
                problem,
            });
        }
        if let Rule::Caution(task) = rule {
            // There is room for every function.
            let _ = cautions.push(Caution {
                name: function.name.clone(),
                task,
            });
        }
    }
    Ok(cautions)
}

/// Names reach the AI later, so they must not look like anything else.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name
            .chars()
            .all(|char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_'))
}
