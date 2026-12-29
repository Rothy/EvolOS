//! Runs a driver written in the language of `sdk/script`, within its rights
//! and limits. What such a program looks like: `drivers/README.md`.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod calls;
mod camera;
mod network;
#[cfg(test)]
mod tests;
mod usb;

use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use calls::{Calls, State};
use core::{
    cell::{RefCell, RefMut},
    time::Duration,
};
use evolos_camera::camera::Camera;
use evolos_protocol::{Bus, InputEvent, UsbEndpoint, UsbEvent, UsbRequest};
use evolos_script::{Budget, Expression, Fault, Host, Kind, Machine, Program, Value, is_built_in};
pub use network::Card;

pub const LONGEST_PROGRAM: usize = 64 << 10;
pub const PAGE: usize = 4096;

const START: Limit = Limit {
    steps: 5_000_000,
    time: Duration::from_secs(10),
    text: "10 seconds",
};
const ROUND: Limit = Limit {
    steps: 200_000,
    time: Duration::from_secs(1),
    text: "1 second",
};
/// How often a driver looks at its device.
const REST: Duration = Duration::from_millis(5);

#[derive(Clone, Copy)]
struct Limit {
    steps: u32,
    time: Duration,
    text: &'static str,
}

/// What the manager gave to this cell.
#[derive(Clone, Debug, Default)]
pub struct Rights {
    /// Those of the PS/2 controller.
    pub ports: bool,
    /// Size of the registers.
    pub registers: Option<usize>,
    /// Memory for the device.
    pub memory: bool,
    /// Sending events of keyboards and mice.
    pub input: bool,
    /// The endpoints of its USB device.
    pub usb: Option<Vec<UsbEndpoint>>,
    /// Frames of its network card.
    pub network: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    Data,
    Command,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Registers,
    /// The block of memory with this number.
    Memory(usize),
}

/// What is around the program. Only calls within the rights and the size of
/// an area get here.
pub trait Outside {
    fn now(&self) -> Duration;
    fn wait(&mut self, time: Duration);
    fn log(&mut self, text: &str);
    fn read_port(&mut self, port: Port) -> u8;
    fn write_port(&mut self, port: Port, value: u8);
    /// Reads 1, 2 or 4 bytes.
    fn read(&mut self, area: Area, offset: usize, bytes: u8) -> u32;
    fn write(&mut self, area: Area, offset: usize, bytes: u8, value: u32);
    /// The next block of memory. Returns its address for the device.
    fn take(&mut self, pages: usize) -> Option<u64>;
    fn send(&mut self, event: InputEvent);
    fn ask(&mut self, request: UsbRequest);
    /// Waits for the next answer of the USB device, but no longer than this. The
    /// error ends the program.
    fn answer(&mut self, time: Duration) -> Result<Option<UsbEvent>, String>;
    /// Goes through the packets in this part of the stream, `None` for one that got
    /// lost.
    fn packets(&mut self, part: u8, lengths: &[u16], each: &mut dyn FnMut(Option<&[u8]>));
}

/// A program that drives its device.
pub struct Driver {
    machine: Rc<RefCell<Machine>>,
    start: Expression,
    /// A camera needs none.
    round: Option<Expression>,
    has_go: bool,
    has_end: bool,
    state: Rc<RefCell<State>>,
    /// As soon as somebody looked.
    camera: Option<Camera>,
}

impl Driver {
    /// Every error is a sentence that names the place in the program.
    pub fn new(
        source: &str,
        rights: Rights,
        outside: Rc<RefCell<dyn Outside>>,
    ) -> Result<Self, String> {
        let program = parse(source)?;
        let calls = Calls::new(rights, outside);
        check(&program, calls.abilities())?;
        let state = calls.state();
        state.borrow_mut().begin(START);
        let mut budget = Budget::new(START.steps);
        let read = |text| Expression::read(text, &[]).expect("a call");
        let machine = Machine::new(&program, Vec::new(), Box::new(calls), &mut budget);
        Ok(Driver {
            machine: Rc::new(RefCell::new(machine.map_err(|fault| place(&fault))?)),
            start: read("start()"),
            round: has(&program, "round").then(|| read("round()")),
            has_go: has(&program, "go"),
            has_end: has(&program, "end"),
            state,
            camera: None,
        })
    }

    /// Prepares the device. Returns whether there is one.
    pub fn start(&mut self) -> Result<bool, String> {
        let machine = &mut self.machine.borrow_mut();
        let found = call(machine, &self.state, &self.start, &[], START)?;
        self.state.borrow_mut().sight.is_settled = true;
        Ok(found.as_flag() != Some(false))
    }

    /// Looks at the device once. Returns how long to rest after it.
    pub fn round(&mut self) -> Result<Duration, String> {
        let Some(round) = &self.round else {
            return Ok(Duration::MAX);
        };
        call(
            &mut self.machine.borrow_mut(),
            &self.state,
            round,
            &[],
            ROUND,
        )?;
        // A slow program gets half of a core at most.
        Ok(self.state.borrow().elapsed().max(REST))
    }

    /// The network card, as soon as the program told about it.
    pub fn card(&mut self) -> Option<RefMut<'_, Card>> {
        RefMut::filter_map(self.state.borrow_mut(), |state| state.card.as_mut()).ok()
    }
}

fn call(
    machine: &mut Machine,
    state: &RefCell<State>,
    function: &Expression,
    values: &[Value],
    limit: Limit,
) -> Result<Value, String> {
    state.borrow_mut().begin(limit);
    let mut budget = Budget::new(limit.steps);
    let result = machine.value(function, values, &mut budget);
    result.map_err(|fault| place(&fault))
}

fn parse(source: &str) -> Result<Program, String> {
    if source.len() > LONGEST_PROGRAM {
        return Err(format!(
            "The program is longer than {} KiB.",
            LONGEST_PROGRAM >> 10
        ));
    }
    Program::read(source).map_err(|problem| {
        let evolos_script::Problem { line, column, text } = problem;
        format!("line {line}, column {column}: {text}")
    })
}

/// Finds the mistakes that show without running it, in a driver from the
/// workshop for a device on this bus.
pub fn check_for(bus: Bus, source: &str) -> Result<(), String> {
    let abilities: &[&str] = match bus {
        Bus::Usb => &["time", "log", "usb", "camera"],
        Bus::Pci => &["time", "log", "registers", "memory", "network"],
    };
    check(&parse(source)?, abilities)
}

fn has(program: &Program, function: &str) -> bool {
    let mut parts = program.parts().iter();
    parts.any(|part| part.kind == Kind::Function && part.name == function)
}

/// Finds missing names before anything reaches the device.
fn check(program: &Program, abilities: &[&str]) -> Result<(), String> {
    let has_camera =
        abilities.contains(&"camera") && program.names().iter().any(|it| it == "camera");
    let second = if has_camera { "begin" } else { "round" };
    if let Some(needed) = ["start", second].iter().find(|it| !has(program, it)) {
        return Err(format!("The program has no function {needed}."));
    }
    let is_missing = |name: &&String| !abilities.contains(&&***name) && !is_built_in(name);
    let Some(name) = program.names().iter().find(is_missing) else {
        return Ok(());
    };
    let text = if calls::ALL.contains(&&**name) {
        format!("This driver has no right to use {name}.")
    } else {
        let known = abilities.join(", ");
        format!("{name} is not known. This driver can use {known}.")
    };
    let mut parts = program.parts().iter();
    Err(match parts.find(|part| part.names.contains(name)) {
        Some(part) => format!("{}, line {}: {text}", part.name, part.line),
        None => text,
    })
}

fn place(fault: &Fault) -> String {
    let Fault {
        function,
        line,
        text,
        ..
    } = fault;
    if function.is_empty() {
        format!("line {line}: {text}")
    } else {
        format!("{function}, line {line}: {text}")
    }
}
