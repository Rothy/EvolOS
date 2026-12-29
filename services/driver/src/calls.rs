//! What a program can call. Every call is checked here, and one that breaks a
//! rule ends the program.

use alloc::{format, rc::Rc, string::String, vec::Vec};
use core::{cell::RefCell, ops::RangeInclusive, time::Duration};
use evolos_protocol::{InputEvent, POSITION_MAX};
use evolos_script::{Host, Value};

use crate::{
    Area, Limit, Outside, PAGE, Port, Rights, START,
    camera::{Sight, camera},
    network::{Card, network},
    usb::{Usb, usb},
};

pub const ALL: [&str; 9] = [
    "time",
    "log",
    "ports",
    "registers",
    "memory",
    "input",
    "usb",
    "camera",
    "network",
];

const MOST_MEMORY: usize = 1 << 20;
/// For the values of the program. It has to fit into the heap of the cell.
const MOST_VALUES: usize = 6 << 20;
/// For the service, in one round.
const MOST_MESSAGES: u32 = 128;
const MOST_LINES: u32 = 100;

/// Commands of the PS/2 controller that only concern keyboard and mouse. Others
/// restart the PC or lock the keyboard with a password.
const COMMANDS: [u8; 10] = [0x20, 0x60, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB, 0xAD, 0xAE, 0xD4];

pub struct State {
    outside: Rc<RefCell<dyn Outside>>,
    limit: Limit,
    began: Duration,
    messages: u32,
    lines: u32,
    /// Address and size of each block of memory.
    blocks: Vec<(u64, usize)>,
    pub usb: Usb,
    pub sight: Sight,
    /// As soon as the program tells about its network card.
    pub card: Option<Card>,
}

impl State {
    pub fn begin(&mut self, limit: Limit) {
        self.limit = limit;
        self.began = self.outside.borrow().now();
        self.messages = 0;
    }

    pub fn elapsed(&self) -> Duration {
        self.outside.borrow().now().saturating_sub(self.began)
    }

    pub fn now(&self) -> Duration {
        self.outside.borrow().now()
    }

    /// What is left of the time for this round.
    pub fn left(&self) -> Duration {
        self.limit.time.saturating_sub(self.elapsed())
    }

    pub fn outside(&self) -> Rc<RefCell<dyn Outside>> {
        self.outside.clone()
    }

    pub fn check_time(&self, needed: Duration) -> Result<(), String> {
        if self.elapsed() + needed <= self.limit.time {
            return Ok(());
        }
        Err(self.too_long())
    }

    pub fn too_long(&self) -> String {
        let limit = self.limit.text;
        format!("This takes longer than {limit}, so it was stopped.")
    }

    /// Adds a line to the log.
    pub fn write(&mut self, text: &str) {
        let mut outside = self.outside.borrow_mut();
        if self.lines < MOST_LINES {
            outside.log(&text.replace(char::is_control, " "));
        } else if self.lines == MOST_LINES {
            outside.log("more lines are left out");
        }
        self.lines = self.lines.saturating_add(1);
    }

    /// Finds the block that holds these bytes, and their place in it.
    pub fn block(&self, address: u64, bytes: usize) -> Result<(Area, usize), String> {
        let mut blocks = self.blocks.iter().enumerate();
        let found = blocks.find_map(|(index, &(start, size))| {
            let place = address.checked_sub(start)?;
            let is_inside = place + bytes as u64 <= size as u64;
            is_inside.then_some((Area::Memory(index), place as usize))
        });
        found.ok_or_else(|| {
            format!("The address 0x{address:X} is not in memory that this program has taken.")
        })
    }

    pub fn copy_from(&self, address: u64, bytes: usize) -> Result<Vec<u8>, String> {
        let (area, start) = self.block(address, bytes)?;
        let mut outside = self.outside.borrow_mut();
        let places = start..start + bytes;
        Ok(places.map(|at| outside.read(area, at, 1) as u8).collect())
    }

    pub fn copy_to(&self, address: u64, bytes: &[u8]) -> Result<(), String> {
        let (area, start) = self.block(address, bytes.len())?;
        let mut outside = self.outside.borrow_mut();
        for (at, &byte) in bytes.iter().enumerate() {
            outside.write(area, start + at, 1, byte.into());
        }
        Ok(())
    }
}

pub struct Calls {
    abilities: Vec<&'static str>,
    registers: usize,
    state: Rc<RefCell<State>>,
}

impl Calls {
    pub fn new(rights: Rights, outside: Rc<RefCell<dyn Outside>>) -> Self {
        let is_there = |name: &&str| match *name {
            "ports" => rights.ports,
            "registers" => rights.registers.is_some(),
            "memory" => rights.memory,
            "input" => rights.input,
            "usb" | "camera" => rights.usb.is_some(),
            "network" => rights.network,
            _ => true,
        };
        Calls {
            abilities: ALL.into_iter().filter(is_there).collect(),
            registers: rights.registers.unwrap_or(0),
            state: Rc::new(RefCell::new(State {
                outside,
                limit: START,
                began: Duration::ZERO,
                messages: 0,
                lines: 0,
                blocks: Vec::new(),
                usb: Usb::new(rights.usb.unwrap_or_default()),
                sight: Sight::default(),
                card: None,
            })),
        }
    }

    pub fn state(&self) -> Rc<RefCell<State>> {
        self.state.clone()
    }
}

impl Host for Calls {
    fn abilities(&self) -> &[&str] {
        &self.abilities
    }

    fn call(&mut self, ability: &str, function: &str, values: &[Value]) -> Result<Value, String> {
        let state = &mut *self.state.borrow_mut();
        state.check_time(Duration::ZERO)?;
        let given = Given {
            call: format!("{ability}.{function}"),
            values,
        };
        match ability {
            "time" => time(state, function, &given),
            "log" => log(state, function, &given),
            "ports" => ports(state, function, &given),
            "registers" => registers(state, self.registers, function, &given),
            "memory" => memory(state, function, &given),
            "usb" => usb(state, function, &given),
            "camera" => camera(state, function, &given),
            "network" => network(state, function, &given),
            _ => input(state, function, &given),
        }
    }

    fn seed(&mut self) -> u64 {
        self.state.borrow().outside.borrow().now().as_nanos() as u64
    }

    fn memory(&self) -> usize {
        MOST_VALUES
    }

    fn is_strict(&self) -> bool {
        true
    }
}

fn time(state: &State, function: &str, given: &Given) -> Result<Value, String> {
    match function {
        "now" => {
            let time = state.outside.borrow().now();
            Ok(Value::Number(time.as_micros() as f64 / 1000.0))
        }
        "wait" => {
            let time = given.whole(0, "the milliseconds", 0..=u32::MAX.into())?;
            let time = Duration::from_millis(time as u64);
            state.check_time(time)?;
            state.outside.borrow_mut().wait(time);
            Ok(Value::Undefined)
        }
        _ => given.unknown("time.now and time.wait"),
    }
}

fn log(state: &mut State, function: &str, given: &Given) -> Result<Value, String> {
    if function != "write" {
        return given.unknown("log.write");
    }
    state.write(&given.value(0).text());
    Ok(Value::Undefined)
}

fn ports(state: &State, function: &str, given: &Given) -> Result<Value, String> {
    let port = match given.value(0).as_text() {
        Some("data") => Port::Data,
        Some("command") => Port::Command,
        _ => return given.wrong("\"data\" or \"command\"", "the port", 0),
    };
    let mut outside = state.outside.borrow_mut();
    match function {
        "read" => Ok(Value::Number(outside.read_port(port).into())),
        "write" => {
            let value = given.whole(1, "the value", 0..=0xFF)? as u8;
            if port == Port::Command && !COMMANDS.contains(&value) {
                return Err(format!(
                    "The command 0x{value:02X} is locked, because it can reach more than \
                     keyboard and mouse."
                ));
            }
            outside.write_port(port, value);
            Ok(Value::Undefined)
        }
        _ => given.unknown("ports.read and ports.write"),
    }
}

/// What a name such as `read16` stands for.
struct Access {
    writes: bool,
    bytes: u8,
}

impl Access {
    fn of(function: &str) -> Option<Self> {
        let (writes, bits) = match function.strip_prefix("write") {
            Some(bits) => (true, bits),
            None => (false, function.strip_prefix("read")?),
        };
        let bytes = match bits {
            "8" => 1,
            "16" => 2,
            "32" => 4,
            _ => return None,
        };
        Some(Access { writes, bytes })
    }

    fn run(
        &self,
        state: &State,
        (area, offset): (Area, usize),
        given: &Given,
    ) -> Result<Value, String> {
        let bytes = self.bytes;
        if !offset.is_multiple_of(bytes.into()) {
            return Err(format!("{} needs a multiple of {bytes}.", given.call));
        }
        let mut outside = state.outside.borrow_mut();
        if !self.writes {
            return Ok(Value::Number(outside.read(area, offset, bytes).into()));
        }
        let most = (1_i64 << (bytes * 8)) - 1;
        // Bit operations give negative numbers if the highest bit is set.
        let least = if bytes == 4 { i32::MIN.into() } else { 0 };
        let value = given.whole(1, "the value", least..=most)?;
        outside.write(area, offset, bytes, value as u32);
        Ok(Value::Undefined)
    }
}

fn registers(state: &State, size: usize, name: &str, given: &Given) -> Result<Value, String> {
    let Some(access) = Access::of(name) else {
        return given.unknown("registers.read8, read16, read32, write8, write16 and write32");
    };
    let last = size as i64 - i64::from(access.bytes);
    let offset = given.whole(0, "the place", 0..=last)?;
    access.run(state, (Area::Registers, offset as usize), given)
}

fn memory(state: &mut State, function: &str, given: &Given) -> Result<Value, String> {
    if function == "take" {
        return take(state, given);
    }
    let Some(access) = Access::of(function) else {
        return given.unknown("memory.take, read8, read16, read32, write8, write16 and write32");
    };
    let place = state.block(given.address(0)?, access.bytes.into())?;
    access.run(state, place, given)
}

fn take(state: &mut State, given: &Given) -> Result<Value, String> {
    let bytes = given.whole(0, "the size", 1..=MOST_MEMORY as i64)? as usize;
    let size = bytes.next_multiple_of(PAGE);
    let taken: usize = state.blocks.iter().map(|(_, size)| size).sum();
    if taken + size > MOST_MEMORY {
        return Err("A driver can take 1 MiB of memory for its device at most.".into());
    }
    let address = state.outside.borrow_mut().take(size / PAGE);
    let address = address.ok_or("There is no memory left for the device.")?;
    state.blocks.push((address, size));
    Ok(Value::Number(address as f64))
}

fn input(state: &mut State, function: &str, given: &Given) -> Result<Value, String> {
    let event = match function {
        "devices" => InputEvent::Devices {
            keyboard: given.flag(0, "whether there is a keyboard")?,
            mouse: given.flag(1, "whether there is a mouse")?,
        },
        "key" => InputEvent::Key {
            usage: given.whole(0, "the key", 0..=0xFF)? as u8,
            pressed: given.flag(1, "whether it is pressed")?,
        },
        "move" => {
            let axis = |index, name| given.whole(index, name, -0x7FFF..=0x7FFF);
            InputEvent::Move {
                x: axis(0, "x")? as i16,
                y: axis(1, "y")? as i16,
            }
        }
        "position" => {
            let axis = |index, name| given.whole(index, name, 0..=POSITION_MAX.into());
            InputEvent::Position {
                x: axis(0, "x")? as u16,
                y: axis(1, "y")? as u16,
            }
        }
        "button" => InputEvent::Button {
            button: given.whole(0, "the button", 0..=7)? as u8,
            pressed: given.flag(1, "whether it is pressed")?,
        },
        "wheel" => InputEvent::Wheel(given.whole(0, "the steps", -0x7F..=0x7F)? as i8),
        _ => return given.unknown("input.devices, key, move, position, button and wheel"),
    };
    if state.messages == MOST_MESSAGES {
        return Err(format!(
            "One round can send {MOST_MESSAGES} messages at most."
        ));
    }
    state.messages += 1;
    state.outside.borrow_mut().send(event);
    Ok(Value::Undefined)
}

pub struct Given<'a> {
    pub call: String,
    values: &'a [Value],
}

impl Given<'_> {
    pub fn value(&self, index: usize) -> &Value {
        self.values.get(index).unwrap_or(&Value::Undefined)
    }

    pub fn whole(
        &self,
        index: usize,
        name: &str,
        range: RangeInclusive<i64>,
    ) -> Result<i64, String> {
        let fits = |number: &f64| {
            let whole = *number as i64;
            whole as f64 == *number && range.contains(&whole)
        };
        if let Some(number) = self.value(index).as_number().filter(fits) {
            return Ok(number as i64);
        }
        let (first, last) = range.into_inner();
        let needed = format!("a whole number from {first} to {last}");
        self.wrong(&needed, name, index)
    }

    pub fn address(&self, index: usize) -> Result<u64, String> {
        let address = self.whole(index, "the address", 0..=1 << 53)?;
        Ok(address as u64)
    }

    pub fn flag(&self, index: usize, name: &str) -> Result<bool, String> {
        let flag = self.value(index).as_flag();
        flag.map_or_else(|| self.wrong("true or false", name, index), Ok)
    }

    pub fn bytes(&self, index: usize, name: &str, most: usize) -> Result<Vec<u8>, String> {
        let byte = |value: Value| {
            let number = value.as_number()?;
            let byte = number as u8;
            (f64::from(byte) == number).then_some(byte)
        };
        let list = self.value(index).as_list();
        let list = list.filter(|list| list.len() <= most);
        let bytes = list.and_then(|list| list.items().into_iter().map(byte).collect());
        let needed = format!("a list of up to {most} bytes");
        bytes.map_or_else(|| self.wrong(&needed, name, index), Ok)
    }

    pub fn wrong<T>(&self, needed: &str, name: &str, index: usize) -> Result<T, String> {
        let value = self.value(index).text();
        let value: String = value.chars().take(40).collect();
        let call = &self.call;
        Err(format!("{call} needs {needed} for {name}, not {value}."))
    }

    pub fn unknown(&self, known: &str) -> Result<Value, String> {
        Err(format!("There is no {}, only {known}.", self.call))
    }
}
