//! The code of a real device on a board that exists only in memory. The tests
//! use it, so they never agree with a wrong copy of its rules.

mod around;
mod bare;
mod calling;
mod firmware;
mod warmth;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};

use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};
use evolos_device::{
    Ear, Function, Functions, Heard, PART, PublicKey, Pull, Reply, Request, Start, VERSION,
    Voltage,
    frame::{self, Frame, MAX_FRAME, MAX_PACKED, Receiver},
};
use evolos_embedded::{Asker, Board, Entry, Facts, Log, MAX_KEPT, Node, PinUse, SLOTS, Wires};
use evolos_secure::{Connection, EXTRA, FIRST, accept};

pub use around::Around;
pub use bare::BareBoard;
pub use calling::Calling;
pub use firmware::{firmware_file, publisher, signed};

struct World {
    slots: [Vec<u8>; SLOTS],
    pins: BTreeMap<u8, bool>,
    /// A cable that holds a pin at a level, whatever the chip does.
    forced: BTreeMap<u8, bool>,
    /// In millivolts, at the pins of a board on the table.
    voltages: BTreeMap<u8, u16>,
    /// What a serial port says, and where the device listens.
    talk: Log<1000>,
    ear: Option<Ear>,
    has_bus: bool,
    chip: &'static str,
    firmware: &'static str,
    started: Instant,
    /// The clock of the device is so much later than the one of the test.
    ahead: Duration,
    /// In seconds. `None` counts since the start of the test.
    uptime: Option<u32>,
    /// Which of the two places runs, and what the bootloader follows.
    running: usize,
    choices: [Entry; 2],
    /// What arrived for the other place.
    written: Vec<u8>,
    installed: [&'static str; 2],
}

/// Bytes in each of the two places for the firmware.
pub const ROOM: usize = 16 * PART;

/// The state of a firmware, as the bootloader keeps it.
const NEW: u8 = 0;
const TRIAL: u8 = 1;
const GOOD: u8 = 2;
const FAILED: u8 = 4;

/// The first place works.
fn first_choice() -> Entry {
    let mut entry = [0xFF; 32];
    entry[..4].copy_from_slice(&1_u32.to_le_bytes());
    entry[24..28].copy_from_slice(&u32::from(GOOD).to_le_bytes());
    // The checksum of the bootloader for the number 1.
    entry[28..].copy_from_slice(&0x4743_989A_u32.to_le_bytes());
    entry
}

/// What the bootloader does at each start. Returns the place that starts.
fn boot(choices: &mut [Entry; 2]) -> usize {
    let number = |entry: &Entry| u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
    for entry in choices.iter_mut().filter(|entry| entry[24] == TRIAL) {
        entry[24] = FAILED;
    }
    let usable = choices.iter_mut().filter(|entry| entry[24] <= GOOD);
    let chosen = usable.max_by_key(|entry| number(entry));
    let chosen = chosen.expect("a firmware that works");
    if chosen[24] == NEW {
        chosen[24] = TRIAL;
    }
    (number(chosen) as usize - 1) % 2
}

#[derive(Clone)]
pub struct FakeBoard(Rc<RefCell<World>>, FakeBus);

/// Two wires with the parts that a test plugs in: [`LIGHT_SENSOR`], [`SCREEN`],
/// [`THERMOMETER`] or something that answers without a driver.
#[derive(Clone, Default)]
pub struct FakeBus(
    Rc<RefCell<Vec<u8>>>,
    Rc<Cell<Option<u8>>>,
    /// Thousandths of a degree.
    Rc<Cell<i32>>,
);

pub use warmth::THERMOMETER;

pub const LIGHT_SENSOR: u8 = 0x23;
pub const SCREEN: u8 = 0x3C;

impl ErrorType for FakeBus {
    type Error = ErrorKind;
}

impl I2c for FakeBus {
    fn transaction(&mut self, address: u8, steps: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        if !self.0.borrow().contains(&address) {
            return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
        }
        if address == THERMOMETER {
            warmth::answer(steps, self.2.get());
            return Ok(());
        }
        for step in steps {
            if let Operation::Read(data) = step {
                // Counts of light.
                data.fill(0);
                let light = self.1.get().unwrap_or(120);
                data.last_mut().into_iter().for_each(|last| *last = light);
            }
        }
        Ok(())
    }
}

impl Default for FakeBoard {
    fn default() -> FakeBoard {
        FakeBoard(
            Rc::new(RefCell::new(World {
                slots: [(); SLOTS].map(|()| vec![0xFF; MAX_KEPT]),
                pins: BTreeMap::new(),
                forced: BTreeMap::new(),
                voltages: BTreeMap::new(),
                talk: Log::new(),
                ear: None,
                has_bus: false,
                chip: "Fake",
                firmware: "0.7.0",
                started: Instant::now(),
                ahead: Duration::ZERO,
                uptime: None,
                running: 0,
                choices: [first_choice(), [0xFF; 32]],
                written: vec![0xFF; ROOM],
                installed: ["0.7.0"; 2],
            })),
            FakeBus::default(),
        )
    }
}

impl FakeBoard {
    /// Holds a pin at a level, like a cable to the ground.
    pub fn force(&self, pin: u8, high: bool) {
        self.0.borrow_mut().forced.insert(pin, high);
    }

    /// Holds a pin at a voltage, in millivolts.
    pub fn apply(&self, pin: u8, millivolts: u16) {
        self.0.borrow_mut().voltages.insert(pin, millivolts);
    }

    /// A serial port on another board. It is lost if the device does not listen.
    pub fn say(&self, speed: u32, text: &[u8]) {
        let mut world = self.0.borrow_mut();
        if let Some(ear) = world.ear {
            world.talk.speed = Some(ear.speed.unwrap_or(speed));
            if world.talk.speed == Some(speed) {
                world.talk.push(text);
            } else {
                world.talk.faults += 1;
            }
        }
    }

    /// Puts a part on the bus. The device notices it with [`Node::work`].
    pub fn plug(&self, address: u8) {
        self.1.0.borrow_mut().push(address);
    }

    /// Takes it off the bus again.
    pub fn unplug(&self, address: u8) {
        self.1.0.borrow_mut().retain(|one| *one != address);
    }

    /// What [`LIGHT_SENSOR`] counts, 120 from the start. Six of them are 5 lx.
    pub fn shine(&self, counts: u8) {
        self.1.1.set(Some(counts));
    }

    /// What [`THERMOMETER`] measures, in thousandths of a degree.
    pub fn warm(&self, temperature: i32) {
        self.1.2.set(temperature);
    }

    /// Moves the clock of the device forward.
    pub fn pass(&self, time: Duration) {
        self.0.borrow_mut().ahead += time;
    }

    /// As if an older firmware ran there.
    pub fn set_firmware(&self, version: &'static str) {
        let mut world = self.0.borrow_mut();
        let running = world.running;
        world.installed[running] = version;
        world.firmware = version;
    }

    /// From now on, it says that it has this chip.
    pub fn set_chip(&self, chip: &'static str) {
        self.0.borrow_mut().chip = chip;
    }

    /// How long the device says that it runs.
    pub fn set_uptime(&self, seconds: u32) {
        self.0.borrow_mut().uptime = Some(seconds);
    }

    pub fn firmware(&self) -> &'static str {
        self.0.borrow().firmware
    }

    fn start_again(&self) {
        let mut world = self.0.borrow_mut();
        let before = world.running;
        world.pins.clear();
        world.has_bus = false;
        world.ear = None;
        world.uptime = None;
        world.running = boot(&mut world.choices);
        if world.running != before {
            // The firmware of a test begins with its version.
            let new = world.written.split(|byte| *byte == 0).next();
            let new = new.and_then(|name| str::from_utf8(name).ok());
            let is_new = world.choices.iter().any(|entry| entry[24] == TRIAL);
            if let Some(new) = new.filter(|_| is_new) {
                let place = world.running;
                world.installed[place] = String::from(new).leak();
            }
        }
        world.firmware = world.installed[world.running];
    }

    pub fn pin(&self, pin: u8) -> Option<bool> {
        self.0.borrow().pins.get(&pin).copied()
    }
}

impl Board for FakeBoard {
    type Bus = FakeBus;

    fn connect(&mut self, wires: Option<Wires>) {
        self.0.borrow_mut().has_bus = wires.is_some();
    }

    fn bus(&mut self) -> Option<&mut FakeBus> {
        self.0.borrow().has_bus.then_some(&mut self.1)
    }

    fn rule(&self, _: u8) -> PinUse {
        PinUse::Free
    }

    fn output(&mut self, pin: u8, high: bool) {
        self.0.borrow_mut().pins.insert(pin, high);
    }

    fn input(&mut self, pin: u8, pull: Pull) {
        self.0.borrow_mut().pins.insert(pin, pull == Pull::Up);
    }

    fn release(&mut self, pin: u8) {
        self.0.borrow_mut().pins.remove(&pin);
    }

    fn is_high(&self, pin: u8) -> bool {
        let world = self.0.borrow();
        let level = world.forced.get(&pin).or(world.pins.get(&pin));
        level.copied().unwrap_or_default()
    }

    fn voltage(&mut self, pin: u8) -> Option<Voltage> {
        let mean = self.0.borrow().voltages.get(&pin).copied().unwrap_or(0);
        let (low, high) = (mean, mean);
        Some(Voltage { low, mean, high })
    }

    fn listen(&mut self, ear: Option<Ear>) {
        let mut world = self.0.borrow_mut();
        world.talk.clear();
        world.ear = ear;
    }

    fn heard(&mut self, from: u32) -> Heard {
        self.0.borrow().talk.heard(from)
    }

    fn facts(&self) -> Facts {
        Facts {
            chip: self.0.borrow().chip,
            firmware: self.0.borrow().firmware,
            id: [1; 6],
            uptime_seconds: self.0.borrow().uptime.unwrap_or(1),
            free_memory: 1000,
            start: Start::Power,
        }
    }

    fn milliseconds(&self) -> u64 {
        let world = self.0.borrow();
        (world.started.elapsed() + world.ahead).as_millis() as u64
    }

    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool {
        data.copy_from_slice(&self.0.borrow().slots[slot]);
        true
    }

    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool {
        self.0.borrow_mut().slots[slot] = data.to_vec();
        true
    }

    fn running(&mut self) -> Option<usize> {
        Some(self.0.borrow().running)
    }

    fn load_choice(&mut self, index: usize) -> Option<Entry> {
        Some(self.0.borrow().choices[index])
    }

    fn save_choice(&mut self, index: usize, entry: &Entry) -> bool {
        self.0.borrow_mut().choices[index] = *entry;
        true
    }

    fn room(&mut self) -> u32 {
        ROOM as u32
    }

    fn write_firmware(&mut self, start: u32, data: &[u8]) -> bool {
        let start = start as usize;
        self.0.borrow_mut().written[start..start + data.len()].copy_from_slice(data);
        true
    }

    fn read_firmware(&mut self, start: u32, data: &mut [u8; PART]) -> bool {
        let start = start as usize;
        data.copy_from_slice(&self.0.borrow().written[start..start + PART]);
        true
    }
}

pub fn random(bytes: &mut [u8]) -> bool {
    getrandom::fill(bytes).is_ok()
}

/// One connection, on the side of the device.
#[derive(Default)]
pub struct Place {
    received: Vec<u8>,
    talk: Option<(Connection, PublicKey)>,
}

pub struct FakeDevice {
    pub node: Node<FakeBoard>,
    pub board: FakeBoard,
    cable: Receiver,
    /// To another device, one at a time as in the firmware.
    pub calling: Option<Calling>,
    /// Of which requests the answers get lost.
    pub is_silent: fn(&Request) -> bool,
    /// What it says in place of its own answer, as if somebody had taken it over.
    pub claims: fn(&Request) -> Option<Reply>,
    /// Every new firmware crashes on this device.
    pub is_broken: bool,
    /// Every switch and every new name from the network that it did not refuse.
    pub did: Vec<Request>,
}

impl FakeDevice {
    pub fn new(functions: &[Function]) -> FakeDevice {
        let board = FakeBoard::default();
        let mut node = Node::start(board.clone());
        node.make_identity(random);
        let mut device = FakeDevice {
            node,
            board,
            cable: Receiver::new(),
            calling: None,
            is_silent: |_| false,
            claims: |_| None,
            is_broken: false,
            did: Vec::new(),
        };
        let functions = Functions::from_slice(functions).expect("few functions");
        device.over_cable(Request::Describe(functions));
        device
    }

    /// Starts again if the device wants to, for example with a new firmware.
    /// Returns whether it did. All its connections are gone then.
    pub fn start_if_wanted(&mut self) -> bool {
        let wants = self.node.wants_restart();
        if wants {
            self.start();
            if self.is_broken {
                // The new firmware crashed before anybody could reach it.
                self.start();
            }
        }
        wants
    }

    pub fn start(&mut self) {
        self.board.start_again();
        self.node = Node::start(self.board.clone());
        self.node.make_identity(random);
    }

    pub fn key(&self) -> PublicKey {
        PublicKey(*self.node.identity().expect("a key").public())
    }

    /// Panics if the device refuses.
    pub fn over_cable(&mut self, request: Request) -> Reply {
        let frame = Frame {
            version: VERSION,
            number: 0,
            content: Some(request),
        };
        let reply = self.node.answer(Asker::Cable, &frame);
        assert!(!matches!(reply, Reply::Refused(_)), "{reply:?}");
        reply
    }

    /// Does the same as the firmware with bytes from the cable. Returns what to
    /// send.
    pub fn arrived_by_cable(&mut self, data: &[u8]) -> Vec<u8> {
        let mut answers = Vec::new();
        for byte in data {
            if let Some(request) = self.cable.push::<Request>(*byte) {
                let reply = self.node.answer(Asker::Cable, &request);
                let mut buffer = [0; MAX_FRAME];
                answers.extend_from_slice(
                    frame::write(request.number, &reply, &mut buffer).expect("a short answer"),
                );
            }
        }
        answers
    }

    /// Does the same as the firmware with bytes from the network. Returns what
    /// to send, or `None` to end the connection.
    pub fn arrived(&mut self, place: &mut Place, data: &[u8]) -> Option<Vec<u8>> {
        place.received.extend(data);
        let mut answers = Vec::new();
        if place.talk.is_none() {
            let Some(first) = place.received.first_chunk::<FIRST>() else {
                return Some(answers);
            };
            let knows = |key: &_| self.node.knows(&PublicKey(*key));
            let identity = self.node.identity()?;
            let (connection, key, second) = accept(identity, first, random, knows).ok()?;
            place.received.drain(..FIRST);
            place.talk = Some((connection, PublicKey(key)));
            answers.extend(second);
        }
        let (connection, key) = place.talk.as_mut()?;
        while let Some((length, rest)) = place.received.split_first_chunk::<2>() {
            let length = usize::from(u16::from_be_bytes(*length));
            if length > MAX_PACKED + EXTRA {
                return None;
            }
            let Some(message) = rest.get(..length) else {
                break;
            };
            let mut plain = [0; MAX_PACKED + EXTRA];
            let request: Frame<Request> =
                frame::unpack(connection.read(message, &mut plain).ok()?)?;
            place.received.drain(..2 + length);
            // Somebody can be removed while still connected.
            self.node.knows(key).then_some(())?;
            let reply = self.node.answer(Asker::Owner(*key), &request);
            if let Some(order @ (Request::Switch { .. } | Request::Rename(_))) = &request.content
                && !matches!(reply, Reply::Refused(_))
            {
                self.did.push(order.clone());
            }
            let claimed = request.content.as_ref().and_then(self.claims);
            let reply = claimed.unwrap_or(reply);
            if request.content.as_ref().is_some_and(self.is_silent) {
                continue;
            }
            let (mut plain, mut sent) = ([0; MAX_PACKED], [0; MAX_PACKED + EXTRA]);
            let plain = frame::pack(request.number, &reply, &mut plain)?;
            let message = connection.write(plain, &mut sent).ok()?;
            answers.extend((message.len() as u16).to_be_bytes());
            answers.extend(message);
        }
        Some(answers)
    }
}
