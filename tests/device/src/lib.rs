//! The code of a real device on a board that exists only in memory. The tests
//! use it, so they never agree with a wrong copy of its rules.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Instant};

use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};
use evolos_device::{
    Function, Functions, PART, PublicKey, Pull, Reply, Request, Start, VERSION,
    frame::{self, Frame, MAX_FRAME, MAX_PACKED, Receiver},
};
use evolos_embedded::{Asker, Board, Entry, Facts, MAX_KEPT, Node, PinUse, SLOTS, Wires};
use evolos_secure::{Connection, EXTRA, FIRST, accept};

struct World {
    slots: [Vec<u8>; SLOTS],
    pins: BTreeMap<u8, bool>,
    /// A cable that holds a pin at a level, whatever the chip does.
    forced: BTreeMap<u8, bool>,
    has_bus: bool,
    firmware: &'static str,
    started: Instant,
}

#[derive(Clone)]
pub struct FakeBoard(Rc<RefCell<World>>, FakeBus);

/// Two wires with the parts that a test plugs in: [`LIGHT_SENSOR`], [`SCREEN`]
/// or something that answers without a driver.
#[derive(Clone, Default)]
pub struct FakeBus(Rc<RefCell<Vec<u8>>>);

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
        for step in steps {
            if let Operation::Read(data) = step {
                // 120 counts of light.
                data.fill(0);
                data.last_mut().into_iter().for_each(|last| *last = 120);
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
                has_bus: false,
                firmware: "0.7.0",
                started: Instant::now(),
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

    /// Puts a part on the bus. The device notices it with [`Node::work`].
    pub fn plug(&self, address: u8) {
        self.1.0.borrow_mut().push(address);
    }

    /// As if an older firmware ran there.
    pub fn set_firmware(&self, version: &'static str) {
        self.0.borrow_mut().firmware = version;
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

    fn facts(&self) -> Facts {
        Facts {
            chip: "Fake",
            firmware: self.0.borrow().firmware,
            id: [1; 6],
            uptime_seconds: 1,
            free_memory: 1000,
            start: Start::Power,
        }
    }

    fn milliseconds(&self) -> u64 {
        self.0.borrow().started.elapsed().as_millis() as u64
    }

    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool {
        data.copy_from_slice(&self.0.borrow().slots[slot]);
        true
    }

    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool {
        self.0.borrow_mut().slots[slot] = data.to_vec();
        true
    }

    /// This board takes no updates.
    fn running(&mut self) -> Option<usize> {
        None
    }

    fn load_choice(&mut self, _: usize) -> Option<Entry> {
        None
    }

    fn save_choice(&mut self, _: usize, _: &Entry) -> bool {
        false
    }

    fn room(&mut self) -> u32 {
        0
    }

    fn write_firmware(&mut self, _: u32, _: &[u8]) -> bool {
        false
    }

    fn read_firmware(&mut self, _: u32, _: &mut [u8; PART]) -> bool {
        false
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
    /// Of which requests the answers get lost.
    pub is_silent: fn(&Request) -> bool,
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
            is_silent: |_| false,
        };
        let functions = Functions::from_slice(functions).expect("few functions");
        device.over_cable(Request::Describe(functions));
        device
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
