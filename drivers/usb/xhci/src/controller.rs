//! Driver for one xHCI controller. Numbers in comments are chapters of the
//! xHCI specification 1.2.

mod lend;

use alloc::{
    collections::{BTreeMap, VecDeque},
    format,
    string::String,
    vec::Vec,
};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Handle, Memory, Registers, Shared, log, now, sleep};
use evolos_protocol::{
    BlockEvent, BlockRequest, MANY_BLOCKS, MAX_SERIAL, MAX_WRITES, SerialEvent, SerialRequest,
    UsbDevice,
};
use evolos_usb::{
    descriptor::{self, Class, Configuration, Endpoint, Identity, Interface, Open},
    hid,
    recovery::{Troubles, translator_buffers},
    serial::{self, Order},
    storage::{self, Command, Outcome, Trouble},
};

use crate::{
    links::Links,
    ring::{Block, Events, PAGE, Ring},
};
use lend::Loan;

const MAX_SLOTS: usize = 32;
const MAX_INTERFACES: usize = 4;
const MAX_HUB_DEPTH: u32 = 5;
/// Reports a device can send before the driver looks at them.
const QUEUED: usize = 8;
const TRIES: u32 = 3;

/// A hub that fails this often in a row starts from the beginning.
const HUB_TRIES: u32 = 3;

const PORT_CHECK: Duration = Duration::from_millis(100);
/// Time for a port without power or with a stuck link to recover.
const PORT_PAUSE: Duration = Duration::from_secs(1);
const CONTROL_TIME: Duration = Duration::from_secs(1);
const COMMAND_TIME: Duration = Duration::from_secs(5);
/// Sticks clean up now and then before they go on.
const DISK_TIME: Duration = Duration::from_secs(5);
/// A new disk that is silent must not hold up the keyboard for long.
const NEW_DISK_TIME: Duration = Duration::from_secs(2);
/// Most transfers end earlier than the next time a sleeping cell wakes up.
const SHORT_WAIT: Duration = Duration::from_micros(500);

// Pages of the shared memory
const SLOT_TABLE: usize = 0;
const COMMANDS: usize = 1;
const EVENTS: usize = 2;
const INPUT: usize = 3;
const SLOTS: usize = 4;
// Pages of each slot
const CONTEXT: usize = 0;
const CONTROL: usize = 1;
const BUFFER: usize = 2;
const REPORTS: usize = 3;
const SLOT_PAGES: usize = REPORTS + MAX_INTERFACES;
/// Where the reports begin in the page of an interface, after its ring.
const REPORT_BUFFERS: usize = 1024;
const _: () = assert!(REPORT_BUFFERS >= Ring::BYTES);
const _: () = assert!(REPORT_BUFFERS + QUEUED * hid::MAX_REPORT <= PAGE);
const _: () = assert!(Ring::BLOCKS.is_multiple_of(QUEUED));
// Places in the page of a disk
const DISK_INPUT: usize = 0;
const DISK_OUTPUT: usize = 512;
const DISK_COMMAND: usize = 1024;
const DISK_STATUS: usize = 1088;
const _: () = assert!(DISK_OUTPUT >= Ring::BYTES && DISK_COMMAND >= DISK_OUTPUT + Ring::BYTES);
// Places in the page of a serial port. The rings are where a disk has them.
const SERIAL_WRITTEN: usize = 1024;
const SERIAL_BUFFERS: usize = 2048;
const SERIAL_QUEUED: usize = 4;
const _: () = assert!(SERIAL_WRITTEN + MAX_SERIAL <= SERIAL_BUFFERS);
const _: () = assert!(SERIAL_BUFFERS + SERIAL_QUEUED * MAX_SERIAL <= PAGE);
const _: () = assert!(Ring::BLOCKS.is_multiple_of(SERIAL_QUEUED));
const DISK_DATA: usize = MANY_BLOCKS * storage::BLOCK;

mod capability {
    pub const PARAMETERS_1: usize = 0x04;
    pub const PARAMETERS_2: usize = 0x08;
    pub const FEATURES: usize = 0x10;
    pub const DOORBELLS: usize = 0x14;
    pub const RUNTIME: usize = 0x18;
}

mod operational {
    pub const COMMAND: usize = 0x00;
    pub const STATUS: usize = 0x04;
    pub const PAGE_SIZE: usize = 0x08;
    pub const COMMAND_RING: usize = 0x18;
    pub const SLOT_TABLE: usize = 0x30;
    pub const CONFIGURE: usize = 0x38;
    pub const PORTS: usize = 0x400;
}

mod status {
    pub const HALTED: u32 = 1 << 0;
    pub const HOST_ERROR: u32 = 1 << 2;
    pub const NOT_READY: u32 = 1 << 11;
    pub const CONTROLLER_ERROR: u32 = 1 << 12;
}

mod kind {
    pub const NORMAL: u32 = 1;
    pub const SETUP: u32 = 2;
    pub const DATA: u32 = 3;
    pub const STATUS: u32 = 4;
    pub const ENABLE_SLOT: u32 = 9;
    pub const DISABLE_SLOT: u32 = 10;
    pub const ADDRESS_DEVICE: u32 = 11;
    pub const CONFIGURE_ENDPOINT: u32 = 12;
    pub const EVALUATE_CONTEXT: u32 = 13;
    pub const RESET_ENDPOINT: u32 = 14;
    pub const STOP_ENDPOINT: u32 = 15;
    pub const SET_POSITION: u32 = 16;
    pub const TRANSFER_EVENT: u32 = 32;
    pub const COMMAND_EVENT: u32 = 33;
}

const DONE: u8 = 1;
const STALLED: u8 = 6;
const SHORT: u8 = 13;
const COMMANDS_STOPPED: u8 = 24;
/// 4.6.9: what was at work when an endpoint had to stop.
const ENDPOINT_STOPPED: core::ops::RangeInclusive<u8> = 26..=28;
const COMMAND_ABORTED: u8 = 25;
const REPORT_WHEN_DONE: u32 = 1 << 5;
const REPORT_WHEN_SHORT: u32 = 1 << 2;

const FULL_SPEED: u8 = 1;
const LOW_SPEED: u8 = 2;
const HIGH_SPEED: u8 = 3;
/// Higher numbers are faster still.
const SUPER_SPEED: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    /// The device does not know this request.
    Refused,
    /// The device or the controller reported another problem.
    Code(u8),
    TimedOut,
    NoRoom,
    Nonsense,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Port {
    Root(u8),
    Hub { slot: u8, number: u8 },
}

struct PortState {
    connected: bool,
    enabled: bool,
    powered: bool,
    changed: bool,
    /// The link gave up without a device and needs a reset.
    stuck: bool,
    /// All changes, one bit each, also those that do not matter here.
    noted: u32,
    speed: u8,
}

/// Where a device is in the tree of hubs.
#[derive(Clone, Copy)]
struct Place {
    port: Port,
    root: u8,
    /// Ports of the hubs on the way, four bits each.
    route: u32,
    depth: u32,
    /// The hub and its port that translate for slow devices.
    translator: Option<(u8, u8)>,
}

struct Device {
    place: Place,
    speed: u8,
    control: Ring,
    interfaces: Vec<Active>,
    disk: Option<Disk>,
    ports: Vec<Serial>,
    /// Then it has no other use here, and its port stays in the list of those
    /// that are ignored.
    loan: Option<Loan>,
    hub_ports: u8,
    /// Failures in a row while asking a hub.
    hub_failures: u32,
}

/// An interface that reports changes.
struct Active {
    info: Interface,
    /// Its page in the memory of the slot.
    page: Shared,
    ring: Ring,
    length: u32,
    failures: u32,
    /// `None` for a hub.
    input: Option<hid::Device>,
}

/// An interface that takes commands for a disk.
struct Disk {
    /// `None` until it is ready.
    number: Option<u32>,
    blocks: u64,
    /// Its page in the memory of the slot.
    page: Shared,
    input: Pipe,
    output: Pipe,
    tag: u32,
}

/// An interface that is a serial port.
struct Serial {
    /// `None` until the device is ready.
    number: Option<u32>,
    kind: serial::Kind,
    /// The interface that takes the requests.
    interface: u8,
    /// Its page in the memory of the slot.
    page: Shared,
    input: Pipe,
    output: Pipe,
    /// Longest packet that arrives.
    packet: u16,
    /// The connection that opened it.
    owner: Option<u32>,
    /// Buffers that the controller does not have now.
    free: usize,
    waiting: VecDeque<Vec<u8>>,
    is_writing: bool,
}

struct Pipe {
    /// Address of the endpoint, as in requests.
    address: u8,
    ring: Ring,
}

impl Pipe {
    /// Its ring is at this place of the page.
    fn new(page: &Shared, address: u8, place: usize) -> Pipe {
        let ring = Ring::new(page.at(place));
        Pipe { address, ring }
    }

    fn index(&self) -> u32 {
        endpoint_index(self.address)
    }
}

/// An endpoint for the controller to open.
struct Way {
    address: u8,
    is_interrupt: bool,
    endpoint: Endpoint,
    ring: Shared,
}

/// What the driver waits for.
struct Transfer {
    blocks: [u64; 3],
    /// Bytes missing from an answer that was shorter than allowed.
    missing: u32,
    /// How it ended, and how many bytes are missing.
    result: Option<(u8, u32)>,
}

/// A standard request, as the USB specification lays it out.
#[derive(Clone, Copy)]
struct Request {
    kind: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
}

const fn request(kind: u8, request: u8, value: u16, index: u16, length: u16) -> Request {
    Request {
        kind,
        request,
        value,
        index,
        length,
    }
}

const GET_STATUS: u8 = 0;
const GET_DESCRIPTOR: u8 = 6;
const SET_CONFIGURATION: u8 = 9;
const CLEAR_FEATURE: u8 = 1;
const SET_FEATURE: u8 = 3;
const PORT_POWER: u16 = 8;
/// In the address of an endpoint.
const TO_THE_PC: u8 = 0x80;

type Completion = (u8, u8);

pub struct Controller {
    /// Counts them from one.
    number: u8,
    registers: Registers<'static>,
    operational: usize,
    runtime: usize,
    doorbells: usize,
    context_bytes: usize,
    slots: u32,
    ports: Vec<u8>,
    /// Those of them for USB 3.
    fast_ports: Vec<u8>,
    memory: Shared,
    /// What a disk sends or gets. Only one of them works at a time.
    disk_data: Shared,
    /// Memory of loans that are over, for the next ones.
    lending: Vec<Shared>,
    commands: Ring,
    events: Events,
    /// The command that was waited for, with its result and slot.
    pending: Option<(u64, Option<Completion>)>,
    transfer: Option<Transfer>,
    devices: BTreeMap<u8, Device>,
    /// What the device at work now says about itself.
    about: UsbDevice,
    /// Ports with something the driver does not serve.
    ignored: Vec<Port>,
    broken: Vec<(u8, usize)>,
    /// Devices with a serial port that failed.
    failed: Vec<u8>,
    /// Ports to look at, one bit each, for the hub in each slot.
    changed_hubs: BTreeMap<u8, u32>,
    next_check: Duration,
    /// When to help ports without power or with a stuck link.
    port_due: BTreeMap<Port, Duration>,
    troubles: Troubles<Port>,
    stopped: bool,
}

fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = now() + limit;
    while !done() {
        if now() > end {
            return false;
        }
        sleep(Duration::from_millis(1));
    }
    true
}

impl Controller {
    pub fn new(number: u8, registers: &Handle, dma: &Handle) -> Result<Controller, &'static str> {
        let registers = Registers::map(registers).map_err(|_| "no access to the registers")?;
        let read = |offset: usize| registers.read::<u32>(offset);
        let operational = (read(0) & 0xFF) as usize;
        let parameters = read(capability::PARAMETERS_1);
        let slots = (parameters & 0xFF).min(MAX_SLOTS as u32);
        let port_count = parameters >> 24;
        let features = read(capability::FEATURES);
        let (ports, fast_ports) = take_over(&registers, features, port_count);

        // 4.2: a running controller has to stop before it is reset.
        let command = operational + operational::COMMAND;
        let state = operational + operational::STATUS;
        const RUN: u32 = 1 << 0;
        const RESET: u32 = 1 << 1;
        registers.write(command, read(command) & !RUN);
        wait_for(Duration::from_millis(100), || {
            read(state) & status::HALTED != 0
        });
        registers.write(command, RESET);
        // Some controllers hang if they are asked right after the reset.
        sleep(Duration::from_millis(2));
        if !wait_for(Duration::from_secs(1), || {
            read(command) & RESET == 0 && read(state) & status::NOT_READY == 0
        }) {
            return Err("does not come back from its reset");
        }
        if read(operational + operational::PAGE_SIZE) & 1 == 0 {
            return Err("does not know pages of 4 KB");
        }

        let parameters = read(capability::PARAMETERS_2);
        let scratchpads = ((parameters >> 21 & 31) << 5 | parameters >> 27) as usize;
        let list = SLOTS + slots as usize * SLOT_PAGES;
        let list_pages = (scratchpads * 8).div_ceil(PAGE);
        let memory = Shared::new(dma, list + list_pages + scratchpads).map_err(|_| "no memory")?;
        let disk_data = Shared::new(dma, 2 * DISK_DATA / PAGE).map_err(|_| "no memory")?;
        // 6.4.1: The data of one entry must not cross a border of 64 KB.
        let border = disk_data.bus().next_multiple_of(DISK_DATA as u64);
        let disk_data = disk_data.at((border - disk_data.bus()) as usize);
        let table = memory.page(SLOT_TABLE);
        if scratchpads > 0 {
            for number in 0..scratchpads {
                let page = memory.page(list + list_pages + number);
                memory.page(list).write(number * 8, page.bus());
            }
            table.write(0, memory.page(list).bus());
        }

        let commands = Ring::new(memory.page(COMMANDS));
        let events = Events::new(memory.page(EVENTS));
        // The list of event rings has one entry. It uses the free end of a page.
        let segments = memory.page(COMMANDS).at(PAGE / 2);
        segments.write(0, events.position());
        segments.write(8, Events::BLOCKS as u32);

        let controller = Controller {
            number,
            registers,
            operational,
            runtime: (read(capability::RUNTIME) & !31) as usize,
            doorbells: (read(capability::DOORBELLS) & !3) as usize,
            context_bytes: if features & 1 << 2 != 0 { 64 } else { 32 },
            slots,
            ports,
            fast_ports,
            memory,
            disk_data,
            lending: Vec::new(),
            commands,
            events,
            pending: None,
            transfer: None,
            devices: BTreeMap::new(),
            about: UsbDevice::default(),
            ignored: Vec::new(),
            broken: Vec::new(),
            failed: Vec::new(),
            changed_hubs: BTreeMap::new(),
            next_check: Duration::ZERO,
            port_due: BTreeMap::new(),
            troubles: Troubles::default(),
            stopped: false,
        };
        registers.write(operational + operational::CONFIGURE, slots);
        controller.write_address(operational + operational::SLOT_TABLE, table.bus());
        let start = controller.commands.position();
        controller.write_address(operational + operational::COMMAND_RING, start);
        const INTERRUPTER: usize = 0x20;
        const SEGMENT_COUNT: usize = INTERRUPTER + 0x08;
        const SEGMENTS: usize = INTERRUPTER + 0x10;
        registers.write(controller.runtime + SEGMENT_COUNT, 1u32);
        controller.acknowledge_events();
        controller.write_address(controller.runtime + SEGMENTS, segments.bus());
        registers.write(command, RUN);
        if !wait_for(Duration::from_millis(100), || {
            read(state) & status::HALTED == 0
        }) {
            return Err("does not start");
        }
        for &port in &controller.ports {
            controller.write_port(port, port_bit::POWER);
        }
        sleep(Duration::from_millis(100));
        log!(
            "controller with {} ports, {} of them for USB 3, {scratchpads} pages of its own",
            controller.ports.len(),
            controller.fast_ports.len()
        );
        Ok(controller)
    }

    fn write_address(&self, offset: usize, value: u64) {
        self.registers.write(offset, value as u32);
        self.registers.write(offset + 4, (value >> 32) as u32);
    }

    fn acknowledge_events(&self) {
        const POSITION: usize = 0x38;
        const BUSY: u64 = 1 << 3;
        self.write_address(self.runtime + POSITION, self.events.position() | BUSY);
    }

    fn slot_page(&self, slot: u8, page: usize) -> Shared {
        self.memory
            .page(SLOTS + (usize::from(slot) - 1) * SLOT_PAGES + page)
    }

    fn ring_doorbell(&self, slot: u8, target: u32) {
        let place = self.doorbells + usize::from(slot) * 4;
        self.registers.write(place, target);
    }

    // Events

    pub fn has_stopped(&self) -> bool {
        self.stopped
    }

    /// Only a reset helps now, and that comes with the next start of the cell.
    /// A controller without inputs is not worth that, because a keyboard on
    /// another one would stop too.
    fn give_up(&mut self, reason: &str) {
        assert!(self.inputs().next().is_none(), "the controller {reason}");
        log!("a controller without inputs {reason}");
        self.stopped = true;
    }

    /// Handles everything the controller reported.
    pub fn serve(&mut self, driver: &mut Links) {
        if self.stopped {
            return;
        }
        let mut any = false;
        for _ in 0..Events::BLOCKS {
            let Some(event) = self.events.next() else {
                break;
            };
            any = true;
            let code = (event.status >> 24) as u8;
            let slot = (event.control >> 24) as u8;
            match event.kind() {
                kind::COMMAND_EVENT => {
                    if let Some((address, result)) = &mut self.pending
                        && *address == event.parameter
                        && !matches!(code, COMMANDS_STOPPED | COMMAND_ABORTED)
                    {
                        *result = Some((code, slot));
                    }
                }
                kind::TRANSFER_EVENT => {
                    let endpoint = event.control >> 16 & 31;
                    if let Some(transfer) = &mut self.transfer
                        && transfer.blocks.contains(&event.parameter)
                    {
                        let missing = event.status & 0xFF_FFFF;
                        if code == SHORT && event.parameter != transfer.blocks[2] {
                            transfer.missing = missing;
                        } else {
                            transfer.result = Some((code, missing));
                        }
                    } else if endpoint != 1 {
                        self.report(driver, slot, endpoint, code, event);
                    }
                }
                _ => {}
            }
        }
        if any {
            self.acknowledge_events();
        }
        let state: u32 = self.registers.read(self.operational + operational::STATUS);
        let fatal = status::HALTED | status::HOST_ERROR | status::CONTROLLER_ERROR;
        if state & fatal != 0 {
            self.give_up(&format!("stopped ({state:#x})"));
        }
    }

    fn report(&mut self, driver: &mut Links, slot: u8, endpoint: u32, code: u8, event: Block) {
        let Some(device) = self.devices.get_mut(&slot) else {
            return;
        };
        if let Some(loan) = &mut device.loan {
            return loan.report(driver, endpoint, code, event);
        }
        if let Some(port) = device.ports.iter_mut().find(|port| port.has(endpoint)) {
            let is_input = port.input.index() == endpoint;
            let is_fine = if is_input {
                port.receive(driver, code, event)
            } else {
                port.sent(driver, code)
            };
            if !is_fine {
                self.failed.push(slot);
            }
            self.go_on(driver, slot);
            return;
        }
        let Some((number, active)) = device
            .interfaces
            .iter_mut()
            .enumerate()
            .find(|(_, active)| active.index() == endpoint)
        else {
            return;
        };
        if code != DONE && code != SHORT {
            self.broken.push((slot, number));
            return;
        }
        let Some(index) = active.ring.index(event.parameter) else {
            return;
        };
        active.failures = 0;
        let left = event.status & 0xFF_FFFF;
        let length = active.length.saturating_sub(left) as usize;
        let buffer = report_buffer(&active.page, index);
        let mut data = [0; hid::MAX_REPORT];
        for (offset, byte) in data[..length].iter_mut().enumerate() {
            *byte = buffer.read(offset);
        }
        match &mut active.input {
            Some(input) => input
                .report(&data[..length])
                .into_iter()
                .for_each(|event| driver.send(event)),
            None => {
                let ports = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
                *self.changed_hubs.entry(slot).or_default() |= ports;
            }
        }
        queue(active);
        self.ring_doorbell(slot, endpoint);
    }

    fn note_ports(&mut self, hub: u8, ports: u32) {
        *self.changed_hubs.entry(hub).or_default() |= ports;
    }

    // Commands

    fn command(
        &mut self,
        driver: &mut Links,
        kind: u32,
        slot: u8,
        parameter: u64,
        flags: u32,
    ) -> Result<u8, Fault> {
        let block = Block::new(kind, parameter, 0, flags | u32::from(slot) << 24);
        let address = self.commands.push(block);
        self.pending = Some((address, None));
        self.ring_doorbell(0, 0);
        let end = now() + COMMAND_TIME;
        loop {
            self.serve(driver);
            if let Some((_, Some((code, slot)))) = self.pending {
                self.pending = None;
                return if code == DONE {
                    Ok(slot)
                } else {
                    Err(Fault::Code(code))
                };
            }
            if now() > end {
                self.abort_command(driver);
                return Err(Fault::TimedOut);
            }
            if self.stopped {
                return Err(Fault::TimedOut);
            }
            sleep(Duration::from_millis(1));
        }
    }

    /// 4.6.1.2: a device that never answers can keep a command busy.
    fn abort_command(&mut self, driver: &mut Links) {
        const ABORT: u64 = 1 << 2;
        const RUNS: u32 = 1 << 3;
        self.pending = None;
        let register = self.operational + operational::COMMAND_RING;
        let page = self.memory.page(COMMANDS);
        self.write_address(register, page.bus() | ABORT);
        let end = now() + COMMAND_TIME;
        while self.registers.read::<u32>(register) & RUNS != 0 {
            if now() > end {
                self.give_up("does not answer");
            }
            if self.stopped {
                return;
            }
            self.serve(driver);
            sleep(Duration::from_millis(1));
        }
        self.serve(driver);
        page.clear(Ring::BYTES.next_multiple_of(8));
        self.commands = Ring::new(page);
        self.write_address(register, self.commands.position());
    }

    /// Sends a request to a device. Received data is in the buffer of the slot.
    fn control(&mut self, driver: &mut Links, slot: u8, request: Request) -> Result<(), Fault> {
        self.control_with(driver, slot, request, &[]).map(|_| ())
    }

    fn order(&mut self, driver: &mut Links, slot: u8, order: &Order) -> Result<(), Fault> {
        let length = order.data.len() as u16;
        let request = request(order.kind, order.request, order.value, order.index, length);
        self.control_with(driver, slot, request, &order.data)
            .map(|_| ())
    }

    /// The data is for requests to the device and as long as they say. Returns
    /// how many bytes went in or out.
    fn control_with(
        &mut self,
        driver: &mut Links,
        slot: u8,
        request: Request,
        data: &[u8],
    ) -> Result<u16, Fault> {
        const INWARD: u32 = 1 << 16;
        const DATA_INSIDE: u32 = 1 << 6;
        let buffer = self.slot_page(slot, BUFFER);
        buffer.clear(PAGE);
        store(&buffer, data);
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        let ring = &mut device.control;
        let setup = u64::from(request.kind)
            | u64::from(request.request) << 8
            | u64::from(request.value) << 16
            | u64::from(request.index) << 32
            | u64::from(request.length) << 48;
        let has_data = request.length > 0;
        let is_answer = request.kind & TO_THE_PC != 0;
        let direction = match (has_data, is_answer) {
            (false, _) => 0,
            (true, false) => 2 << 16,
            (true, true) => 3 << 16,
        };
        let first = ring.push(Block::new(kind::SETUP, setup, 8, DATA_INSIDE | direction));
        let mut blocks = [first; 3];
        if has_data {
            let length = request.length.into();
            let direction = if is_answer {
                INWARD | REPORT_WHEN_SHORT
            } else {
                0
            };
            blocks[1] = ring.push(Block::new(kind::DATA, buffer.bus(), length, direction));
        }
        let direction = if has_data && is_answer { 0 } else { INWARD };
        blocks[2] = ring.push(Block::new(kind::STATUS, 0, 0, direction | REPORT_WHEN_DONE));
        self.transfer = Some(Transfer {
            blocks,
            missing: 0,
            result: None,
        });
        self.ring_doorbell(slot, 1);
        let end = now() + CONTROL_TIME;
        let code = loop {
            self.serve(driver);
            if let Some((code, _)) = self.transfer.as_ref().and_then(|it| it.result) {
                break Some(code);
            }
            if self.stopped || now() > end {
                break None;
            }
            sleep(Duration::from_millis(1));
        };
        let transfer = self.transfer.take();
        let fault = match code {
            Some(DONE | SHORT) => {
                let missing = transfer.map_or(0, |it| it.missing);
                return Ok(request.length.saturating_sub(missing as u16));
            }
            Some(STALLED) => Fault::Refused,
            Some(code) => Fault::Code(code),
            None => Fault::TimedOut,
        };
        // Without this the controller would still work on the old request.
        let stopped = fault == Fault::TimedOut
            && self
                .command(driver, kind::STOP_ENDPOINT, slot, 0, 1 << 16)
                .is_ok();
        if stopped {
            self.continue_endpoint(driver, slot, 1)?;
        } else {
            self.restart_endpoint(driver, slot, 1)?;
        }
        if fault != Fault::Refused {
            self.clear_translator(driver, slot);
        }
        Err(fault)
    }

    /// A hub that translates for a slow device may still wait for it, and
    /// would then refuse the next request.
    fn clear_translator(&mut self, driver: &mut Links, slot: u8) {
        const CLEAR_BUFFER: u8 = 8;
        const ONLY_TRANSLATOR: u16 = 1;
        let hub = self.devices.get(&slot).and_then(|it| it.place.translator);
        let Some((hub, _)) = hub else {
            return;
        };
        let context = self.slot_page(slot, CONTEXT);
        let address = context.read::<u32>(12) as u8;
        for value in translator_buffers(address) {
            let clear = request(0x23, CLEAR_BUFFER, value, ONLY_TRANSLATOR, 0);
            let _ = self.control(driver, hub, clear);
        }
    }

    /// Like `control`, but a refusal is no failure.
    fn suggest(&mut self, driver: &mut Links, slot: u8, request: Request) -> Result<(), Fault> {
        match self.control(driver, slot, request) {
            Err(Fault::Refused) => Ok(()),
            result => result,
        }
    }

    /// 4.6.8: after an error an endpoint stands still until this.
    fn restart_endpoint(
        &mut self,
        driver: &mut Links,
        slot: u8,
        endpoint: u32,
    ) -> Result<(), Fault> {
        self.command(driver, kind::RESET_ENDPOINT, slot, 0, endpoint << 16)?;
        self.continue_endpoint(driver, slot, endpoint)
    }

    /// Lets an endpoint that stands still skip what it has not finished.
    fn continue_endpoint(
        &mut self,
        driver: &mut Links,
        slot: u8,
        endpoint: u32,
    ) -> Result<(), Fault> {
        let device = self.devices.get(&slot).ok_or(Fault::Nonsense)?;
        let ring = device.ring(endpoint).ok_or(Fault::Nonsense)?;
        let position = ring.position();
        self.command(driver, kind::SET_POSITION, slot, position, endpoint << 16)?;
        Ok(())
    }

    // Ports

    fn port_register(&self, port: u8) -> usize {
        self.operational + operational::PORTS + (usize::from(port) - 1) * 16
    }

    /// Sets bits without touching those that have an effect when written back.
    fn write_port(&self, port: u8, bits: u32) {
        let register = self.port_register(port);
        let old: u32 = self.registers.read(register);
        self.registers.write(register, old & port_bit::KEEP | bits);
    }

    fn port_state(&mut self, driver: &mut Links, port: Port) -> Result<PortState, Fault> {
        Ok(match port {
            Port::Root(port) => {
                const INACTIVE: u32 = 6;
                const COMPLIANCE: u32 = 10;
                let state: u32 = self.registers.read(self.port_register(port));
                let link = state >> 5 & 15;
                PortState {
                    connected: state & port_bit::CONNECTED != 0,
                    enabled: state & port_bit::ENABLED != 0 && state & port_bit::RESET == 0,
                    powered: state & port_bit::POWER != 0,
                    changed: state & port_bit::CONNECTION_CHANGED != 0,
                    stuck: self.fast_ports.contains(&port)
                        && state & port_bit::CONNECTED == 0
                        && matches!(link, INACTIVE | COMPLIANCE),
                    noted: state & port_bit::CHANGES,
                    speed: (state >> 10 & 15) as u8,
                }
            }
            Port::Hub { slot, number } => {
                self.control(driver, slot, request(0xA3, GET_STATUS, 0, number.into(), 4))?;
                let buffer = self.slot_page(slot, BUFFER);
                let state: u16 = buffer.read(0);
                let change: u16 = buffer.read(2);
                PortState {
                    connected: state & 1 << 0 != 0,
                    enabled: state & 1 << 1 != 0 && state & 1 << 4 == 0,
                    powered: state & 1 << 8 != 0,
                    changed: change & 1 << 0 != 0,
                    stuck: false,
                    noted: change.into(),
                    speed: match state >> 9 & 3 {
                        0 => FULL_SPEED,
                        1 => LOW_SPEED,
                        _ => HIGH_SPEED,
                    },
                }
            }
        })
    }

    /// Forgets the changes a port reported.
    fn acknowledge_port(
        &mut self,
        driver: &mut Links,
        port: Port,
        changes: u32,
    ) -> Result<(), Fault> {
        match port {
            Port::Root(port) => self.write_port(port, changes),
            Port::Hub { slot, number } => {
                const FIRST_CHANGE: u16 = 16;
                for nth in (0..16).filter(|nth| changes >> nth & 1 != 0) {
                    let feature = FIRST_CHANGE + nth;
                    let clear = request(0x23, CLEAR_FEATURE, feature, number.into(), 0);
                    self.suggest(driver, slot, clear)?;
                }
            }
        }
        Ok(())
    }

    fn switch_on(&mut self, driver: &mut Links, port: Port) -> Result<(), Fault> {
        match port {
            Port::Root(port) => self.write_port(port, port_bit::POWER),
            Port::Hub { slot, number } => {
                let set = request(0x23, SET_FEATURE, PORT_POWER, number.into(), 0);
                self.suggest(driver, slot, set)?;
            }
        }
        Ok(())
    }

    /// Returns whether the pause since the first question is over.
    fn is_due(&mut self, port: Port) -> bool {
        let due = *self
            .port_due
            .entry(port)
            .or_insert_with(|| now() + PORT_PAUSE);
        let is_due = now() >= due;
        if is_due {
            self.port_due.remove(&port);
        }
        is_due
    }

    /// A port loses its power when a device draws too much of it.
    fn revive(&mut self, driver: &mut Links, port: Port) {
        if !(self.is_due(port) && self.switch_on(driver, port).is_ok()) {
            self.look_again(port);
        }
    }

    /// Ports of the controller are always looked at.
    fn look_again(&mut self, port: Port) {
        if let Port::Hub { slot, number } = port {
            self.note_ports(slot, 1 << number);
        }
    }

    fn pause(&mut self, driver: &mut Links, time: Duration) {
        let end = now() + time;
        while now() < end {
            // The display may connect while a device takes its time.
            while driver.next_grant().is_some() {}
            self.serve(driver);
            driver.flush();
            sleep(Duration::from_millis(4));
        }
    }

    /// Resets the device at a port and returns its speed.
    fn reset_port(&mut self, driver: &mut Links, port: Port) -> Result<u8, Fault> {
        match port {
            Port::Root(port) => {
                let state: u32 = self.registers.read(self.port_register(port));
                let has_link = state & port_bit::ENABLED != 0;
                let reset = if self.fast_ports.contains(&port) && !has_link {
                    port_bit::WARM_RESET
                } else {
                    port_bit::RESET
                };
                self.write_port(port, reset);
            }
            Port::Hub { slot, number } => {
                const RESET: u16 = 4;
                let set = request(0x23, SET_FEATURE, RESET, number.into(), 0);
                self.control(driver, slot, set)?;
            }
        }
        let end = now() + Duration::from_millis(800);
        loop {
            self.pause(driver, Duration::from_millis(20));
            let state = self.port_state(driver, port)?;
            if state.enabled {
                self.acknowledge_port(driver, port, state.noted)?;
                // The device may need this long until it listens.
                self.pause(driver, Duration::from_millis(20));
                return Ok(state.speed);
            }
            if !state.connected || now() > end {
                return Err(Fault::TimedOut);
            }
        }
    }

    /// Looks for new and for missing devices.
    pub fn check_ports(&mut self, driver: &mut Links) {
        if self.stopped {
            while let Some(&slot) = self.devices.keys().next() {
                self.remove(driver, slot);
            }
            return;
        }
        if now() < self.next_check {
            return;
        }
        for port in self.ports.clone() {
            self.check_port(driver, Port::Root(port));
        }
        for (slot, ports) in core::mem::take(&mut self.changed_hubs) {
            let count = self.devices.get(&slot).map_or(0, |hub| hub.hub_ports);
            if ports & 1 != 0 {
                self.check_hub(driver, slot);
            }
            for number in (1..=count).filter(|number| ports >> number & 1 != 0) {
                self.check_port(driver, Port::Hub { slot, number });
            }
        }
        // After the ports, because errors are often a device that is gone.
        for (slot, number) in core::mem::take(&mut self.broken) {
            self.repair(driver, slot, number);
        }
        for slot in core::mem::take(&mut self.failed) {
            if self.devices.contains_key(&slot) {
                self.start_over(driver, slot);
            }
        }
        self.next_check = now() + PORT_CHECK;
    }

    /// The hub as a whole reports changes too, and repeats them until they
    /// are acknowledged.
    fn check_hub(&mut self, driver: &mut Links, slot: u8) {
        const CHANGES: u16 = 2;
        let get = request(0xA0, GET_STATUS, 0, 0, 4);
        if self.control(driver, slot, get).is_err() {
            return;
        }
        let noted: u16 = self.slot_page(slot, BUFFER).read(2);
        for change in (0..CHANGES).filter(|change| noted >> change & 1 != 0) {
            let clear = request(0x20, CLEAR_FEATURE, change, 0, 0);
            let _ = self.control(driver, slot, clear);
        }
        if noted != 0 {
            // All ports may have lost their power.
            self.note_ports(slot, !1);
        }
    }

    /// Counts failures of the hub, until it answers again.
    fn hub_failed(&mut self, driver: &mut Links, slot: u8, port: Port) {
        let Some(hub) = self.devices.get_mut(&slot) else {
            return;
        };
        hub.hub_failures += 1;
        if hub.hub_failures >= HUB_TRIES {
            self.start_over(driver, slot);
        } else {
            self.look_again(port);
        }
    }

    /// Removes a device, so that it is found again as if it were new.
    fn start_over(&mut self, driver: &mut Links, slot: u8) {
        let Some(port) = self.devices.get(&slot).map(|device| device.place.port) else {
            return;
        };
        if self.devices[&slot].loan.is_some() {
            return self.remove(driver, slot);
        }
        log!("{port:?}: does not recover");
        let known = driver.attached(&self.path(port)).cloned();
        self.remove(driver, slot);
        if self.troubles.note(port, now()) {
            log!("{port:?}: ignored until it is plugged in again");
            if let Some(mut device) = known {
                device.used_as.clear();
                driver.attach(device);
            }
            self.ignored.push(port);
        } else {
            self.look_again(port);
        }
    }

    fn check_port(&mut self, driver: &mut Links, port: Port) {
        let known = self.device_at(port);
        let state = match (self.port_state(driver, port), port) {
            (Ok(state), _) => state,
            (Err(Fault::Refused), _) | (Err(_), Port::Root(_)) => return,
            (Err(_), Port::Hub { slot, .. }) => return self.hub_failed(driver, slot, port),
        };
        if let Port::Hub { slot, .. } = port
            && let Some(hub) = self.devices.get_mut(&slot)
        {
            hub.hub_failures = 0;
        }
        let served = known.is_some() || self.ignored.contains(&port);
        if state.noted != 0 && self.acknowledge_port(driver, port, state.noted).is_err() {
            self.look_again(port);
        }
        if state.changed || !state.connected {
            self.ignored.retain(|&other| other != port);
            self.troubles.forget(|&other| other == port);
            driver.detach(&self.path(port));
            if let Some(slot) = known {
                self.remove(driver, slot);
            }
        } else if let Some(slot) = known.filter(|_| !state.enabled) {
            // A port switches itself off after an error.
            return self.start_over(driver, slot);
        } else if served {
            return;
        }
        if state.stuck {
            if let Port::Root(number) = port
                && self.is_due(port)
            {
                self.write_port(number, port_bit::WARM_RESET);
            }
            return;
        }
        if !state.connected && !state.powered {
            return self.revive(driver, port);
        }
        if !state.connected || !self.settles(driver, port) {
            return;
        }
        self.about = UsbDevice {
            place: self.path(port),
            ..UsbDevice::default()
        };
        for _ in 0..TRIES {
            match self.add(driver, port) {
                Ok(()) => return,
                Err(fault) => log!("{port:?}: {fault:?}"),
            }
        }
        self.ignored.push(port);
        driver.attach(core::mem::take(&mut self.about));
    }

    /// Contacts bounce, so the device has to stay for a while.
    fn settles(&mut self, driver: &mut Links, port: Port) -> bool {
        const STEPS: u32 = 5;
        (0..STEPS).all(|_| {
            self.pause(driver, Duration::from_millis(30));
            self.port_state(driver, port)
                .is_ok_and(|state| state.connected && !state.changed)
        })
    }

    fn device_at(&self, port: Port) -> Option<u8> {
        self.devices
            .iter()
            .find(|(_, device)| device.place.port == port)
            .map(|(&slot, _)| slot)
    }

    // Devices

    /// The way to a port, as the manager wants it.
    fn path(&self, mut port: Port) -> Vec<u8> {
        let mut path = Vec::new();
        while let Port::Hub { slot, number } = port {
            path.push(number);
            let Some(hub) = self.devices.get(&slot) else {
                break;
            };
            port = hub.place.port;
        }
        if let Port::Root(number) = port {
            path.push(number);
        }
        path.push(self.number);
        path.reverse();
        path
    }

    fn place(&self, port: Port, speed: u8) -> Result<Place, Fault> {
        match port {
            Port::Root(root) => Ok(Place {
                port,
                root,
                route: 0,
                depth: 0,
                translator: None,
            }),
            Port::Hub { slot, number } => {
                let hub = self.devices.get(&slot).ok_or(Fault::Nonsense)?;
                let above = hub.place;
                if above.depth >= MAX_HUB_DEPTH {
                    return Err(Fault::NoRoom);
                }
                Ok(Place {
                    port,
                    root: above.root,
                    route: above.route | u32::from(number.min(15)) << (4 * above.depth),
                    depth: above.depth + 1,
                    translator: match (hub.speed, speed) {
                        (HIGH_SPEED, FULL_SPEED | LOW_SPEED) => Some((slot, number)),
                        _ => above.translator,
                    },
                })
            }
        }
    }

    /// Resets the device at a port and makes room for it.
    fn open_slot(&mut self, driver: &mut Links, port: Port) -> Result<u8, Fault> {
        let speed = self.reset_port(driver, port)?;
        let place = self.place(port, speed)?;
        let slot = self.command(driver, kind::ENABLE_SLOT, 0, 0, 0)?;
        if slot == 0 || u32::from(slot) > self.slots {
            return Err(Fault::Nonsense);
        }
        for page in 0..SLOT_PAGES {
            self.slot_page(slot, page).clear(PAGE);
        }
        self.devices.insert(
            slot,
            Device {
                place,
                speed,
                control: Ring::new(self.slot_page(slot, CONTROL)),
                interfaces: Vec::new(),
                disk: None,
                ports: Vec::new(),
                loan: None,
                hub_ports: 0,
                hub_failures: 0,
            },
        );
        Ok(slot)
    }

    fn add(&mut self, driver: &mut Links, port: Port) -> Result<(), Fault> {
        let slot = self.open_slot(driver, port)?;
        let name = match self.set_up(driver, slot) {
            Ok(name) => name,
            Err(fault) => {
                self.remove(driver, slot);
                return Err(fault);
            }
        };
        let mut about = core::mem::take(&mut self.about);
        about.name = self.read_name(driver, slot, name).unwrap_or_default();
        match self
            .devices
            .get_mut(&slot)
            .filter(|device| device.is_useful())
        {
            Some(device) => {
                about.used_as = device.description().into();
                about.endpoints.clear();
                for port in &mut device.ports {
                    port.number = Some(driver.add_port(&about));
                }
            }
            None => {
                self.remove(driver, slot);
                self.ignored.push(port);
            }
        }
        driver.attach(about);
        Ok(())
    }

    fn read_name(&mut self, driver: &mut Links, slot: u8, name: u8) -> Option<String> {
        const STRING: u16 = 3 << 8;
        const ENGLISH: u16 = 0x0409;
        const LONGEST: u16 = 255;
        if name == 0 {
            return None;
        }
        let get = request(
            0x80,
            GET_DESCRIPTOR,
            STRING | u16::from(name),
            ENGLISH,
            LONGEST,
        );
        self.control(driver, slot, get).ok()?;
        descriptor::text(&copy(&self.slot_page(slot, BUFFER), LONGEST.into()))
    }

    /// Gives the device an address and asks what it is.
    fn identify(
        &mut self,
        driver: &mut Links,
        slot: u8,
    ) -> Result<(Identity, Configuration), Fault> {
        const DEVICE: u16 = 1 << 8;
        const CONFIGURATION: u16 = 2 << 8;

        let speed = self.devices[&slot].speed;
        let first_guess = match speed {
            SUPER_SPEED.. => 512,
            HIGH_SPEED => 64,
            _ => 8,
        };
        self.address(driver, slot, first_guess)?;
        self.pause(driver, Duration::from_millis(10));
        let buffer = self.slot_page(slot, BUFFER);
        self.control(driver, slot, request(0x80, GET_DESCRIPTOR, DEVICE, 0, 8))?;
        let max_packet = match buffer.read::<u8>(7) {
            // USB 3 devices name a power of two.
            9 if speed >= SUPER_SPEED => 512,
            size @ (8 | 16 | 32 | 64) if speed < SUPER_SPEED => size.into(),
            _ => return Err(Fault::Nonsense),
        };
        if max_packet != first_guess {
            self.change_max_packet(driver, slot, max_packet)?;
        }
        let get = request(0x80, GET_DESCRIPTOR, DEVICE, 0, Identity::LENGTH);
        self.control(driver, slot, get)?;
        let identity = Identity::read(&copy(&buffer, Identity::LENGTH.into()));
        let identity = identity.ok_or(Fault::Nonsense)?;

        let get = |length| request(0x80, GET_DESCRIPTOR, CONFIGURATION, 0, length);
        self.control(driver, slot, get(9))?;
        let length = buffer.read::<u16>(2).min(PAGE as u16);
        self.control(driver, slot, get(length))?;
        let configuration =
            Configuration::read(&copy(&buffer, length.into())).ok_or(Fault::Nonsense)?;
        Ok((identity, configuration))
    }

    /// Leaves the device without interfaces if it is of no use here. Returns
    /// where its name is, or zero.
    fn set_up(&mut self, driver: &mut Links, slot: u8) -> Result<u8, Fault> {
        const REPORT: u16 = 0x22 << 8;
        const SET_IDLE: u8 = 10;
        const SET_PROTOCOL: u8 = 11;
        const REPORT_PROTOCOL: u16 = 1;

        let (identity, configuration) = self.identify(driver, slot)?;
        let speed = self.devices[&slot].speed;
        let buffer = self.slot_page(slot, BUFFER);
        (self.about.vendor, self.about.product) = (identity.vendor, identity.product);
        self.about.endpoints = configuration.endpoints.iter().map(Open::about).collect();
        self.about.classes = configuration.classes;
        if self.about.classes.is_empty() {
            self.about.classes.push(identity.class);
        }
        let mut interfaces = configuration.interfaces;
        // Hubs for USB 3 work in another way. Their part for USB 2 is a device
        // of its own.
        interfaces.retain(|info| info.class != Class::Hub || speed < SUPER_SPEED);
        let known = serial::Kind::known(identity.vendor, identity.product);
        interfaces.retain(|info| match info.class {
            Class::Serial { control, .. } => {
                let is_fast = usize::from(info.input.max_packet) > MAX_SERIAL;
                !is_fast && known.is_some() == control.is_none()
            }
            _ => true,
        });
        interfaces.truncate(MAX_INTERFACES);
        if interfaces.is_empty() {
            return Ok(identity.name);
        }
        self.open_endpoints(driver, slot, &interfaces)?;
        let value = configuration.value.into();
        self.control(driver, slot, request(0, SET_CONFIGURATION, value, 0, 0))?;

        let mut failure = None;
        for (number, info) in interfaces.into_iter().enumerate() {
            let index = info.number.into();
            let (input, length) = match info.class {
                Class::Hub => {
                    self.set_up_hub(driver, slot)?;
                    (None, info.input.max_packet.min(4))
                }
                Class::Storage { output } => {
                    let page = self.slot_page(slot, REPORTS + number);
                    if let Err(fault) = self.set_up_disk(driver, slot, page, info.input, output) {
                        log!("slot {slot}: the disk failed: {fault:?}");
                        if let Some(device) = self.devices.get_mut(&slot) {
                            device.disk = None;
                        }
                        failure = Some(fault);
                    }
                    continue;
                }
                Class::Serial { output, control } => {
                    let page = self.slot_page(slot, REPORTS + number);
                    let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
                    device.ports.push(Serial {
                        number: None,
                        kind: known.unwrap_or(serial::Kind::Standard),
                        interface: control.unwrap_or(info.number),
                        page,
                        input: Pipe::new(&page, info.input.number | TO_THE_PC, DISK_INPUT),
                        output: Pipe::new(&page, output.number, DISK_OUTPUT),
                        packet: info.input.max_packet,
                        owner: None,
                        free: SERIAL_QUEUED,
                        waiting: VecDeque::new(),
                        is_writing: false,
                    });
                    continue;
                }
                Class::Hid { description } => {
                    let length = description.min(PAGE as u16);
                    let get = request(0x81, GET_DESCRIPTOR, REPORT, index, length);
                    let mut result = self.control(driver, slot, get);
                    if !matches!(result, Ok(()) | Err(Fault::Refused)) {
                        result = self.control(driver, slot, get);
                    }
                    // The other interfaces may work.
                    if let Err(fault) = result {
                        log!("slot {slot}: interface {index} failed: {fault:?}");
                        failure = Some(fault).filter(|&fault| fault != Fault::Refused);
                        continue;
                    }
                    let Some(input) = hid::Device::new(&copy(&buffer, length.into())) else {
                        continue;
                    };
                    for set in [
                        request(0x21, SET_PROTOCOL, REPORT_PROTOCOL, index, 0),
                        request(0x21, SET_IDLE, 0, index, 0),
                    ] {
                        // Many devices work without, although they fail here.
                        if let Err(fault) = self.control(driver, slot, set)
                            && fault != Fault::Refused
                        {
                            log!("slot {slot}: request {} failed: {fault:?}", set.request);
                        }
                    }
                    let length = transfer_length(input.longest(), info.input.max_packet);
                    (Some(input), length)
                }
            };
            let page = self.slot_page(slot, REPORTS + number);
            let mut active = Active {
                info,
                page,
                ring: Ring::new(page),
                length: length.into(),
                failures: 0,
                input,
            };
            for _ in 0..QUEUED {
                queue(&mut active);
            }
            let endpoint = active.index();
            let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
            device.interfaces.push(active);
            self.ring_doorbell(slot, endpoint);
        }
        let device = &self.devices[&slot];
        if device.is_useful() {
            log!("{:?}: {}", device.place.port, device.description());
        } else if let Some(fault) = failure {
            return Err(fault);
        }
        Ok(identity.name)
    }

    /// Leaves the device without a disk if there is none that works here.
    fn set_up_disk(
        &mut self,
        driver: &mut Links,
        slot: u8,
        page: Shared,
        input: Endpoint,
        output: Endpoint,
    ) -> Result<(), Fault> {
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        if device.disk.is_some() {
            return Ok(());
        }
        device.disk = Some(Disk {
            number: None,
            blocks: 0,
            page,
            input: Pipe::new(&page, input.number | TO_THE_PC, DISK_INPUT),
            output: Pipe::new(&page, output.number, DISK_OUTPUT),
            tag: 0,
        });
        match self.contact_disk(driver, slot)? {
            Ok((name, blocks)) => {
                let size = blocks * storage::BLOCK as u64 / 1_000_000;
                log!("disk {name} with {size} MB");
                let disk = self.disk(slot)?;
                disk.blocks = blocks;
                disk.number = Some(driver.add_disk(blocks, name));
            }
            Err(reason) => {
                log!("a disk {reason}");
                let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
                device.disk = None;
            }
        }
        Ok(())
    }

    /// Returns the name and the number of blocks, or why it cannot be used.
    fn contact_disk(
        &mut self,
        driver: &mut Links,
        slot: u8,
    ) -> Result<Result<(String, u64), &'static str>, Fault> {
        let Ok(length) = self.ask_disk(driver, &mut [], slot, &Command::INQUIRY)? else {
            return Ok(Err("does not say what it is"));
        };
        let Some(name) = storage::name(&copy(&self.disk_data, length)) else {
            return Ok(Err("is of another kind"));
        };
        let end = now() + DISK_TIME;
        while let Err(trouble) = self.ask_disk(driver, &mut [], slot, &Command::TEST_READY)? {
            match trouble {
                Trouble::NoMedium => return Ok(Err("has no medium")),
                _ if now() > end => return Ok(Err("does not get ready")),
                _ => self.pause(driver, Duration::from_millis(100)),
            }
        }
        let length = self.ask_disk(driver, &mut [], slot, &Command::CAPACITY)?;
        let capacity = copy(&self.disk_data, length.unwrap_or(0));
        Ok(match storage::blocks(&capacity) {
            Some(blocks) => Ok((name, blocks)),
            None => Err("has a size this driver does not know"),
        })
    }

    fn set_up_hub(&mut self, driver: &mut Links, slot: u8) -> Result<(), Fault> {
        const HUB: u16 = 0x29 << 8;
        self.control(driver, slot, request(0xA0, GET_DESCRIPTOR, HUB, 0, 8))?;
        let buffer = self.slot_page(slot, BUFFER);
        let ports: u8 = buffer.read(2);
        let think_time = u32::from(buffer.read::<u8>(3)) >> 5 & 3;
        let power_time: u8 = buffer.read(5);
        if ports > 31 {
            return Err(Fault::NoRoom);
        }

        // 6.2.2: the controller has to know that this is a hub.
        let speed = self.devices[&slot].speed;
        let input = self.start_input(slot);
        let context = input.at(self.context_bytes);
        context.write(0, context.read::<u32>(0) | 1 << 26);
        context.write(4, context.read::<u32>(4) | u32::from(ports) << 24);
        if speed == HIGH_SPEED {
            context.write(8, context.read::<u32>(8) | think_time << 16);
        }
        self.command(driver, kind::CONFIGURE_ENDPOINT, slot, input.bus(), 0)?;

        for port in 1..=ports {
            self.switch_on(driver, Port::Hub { slot, number: port })?;
        }
        self.pause(
            driver,
            Duration::from_millis(2 * u64::from(power_time) + 100),
        );
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        device.hub_ports = ports;
        self.note_ports(slot, u32::MAX);
        Ok(())
    }

    /// An input context with the slot as the controller knows it.
    fn start_input(&self, slot: u8) -> Shared {
        let input = self.memory.page(INPUT);
        input.clear(PAGE);
        let current = self.slot_page(slot, CONTEXT);
        for offset in (0..16).step_by(4) {
            let word: u32 = if offset == 12 {
                0
            } else {
                current.read(offset)
            };
            input.at(self.context_bytes).write(offset, word);
        }
        input.write(4, 1u32);
        input
    }

    fn write_control_endpoint(&self, slot: u8, input: Shared, max_packet: u16) {
        const CONTROL: u32 = 4;
        const TRIES: u32 = 3;
        let endpoint = input.at(2 * self.context_bytes);
        let word = u32::from(max_packet) << 16 | CONTROL << 3 | TRIES << 1;
        endpoint.write(4, word);
        endpoint.write(8, self.devices[&slot].control.position());
        endpoint.write(16, 8u32);
    }

    fn address(&mut self, driver: &mut Links, slot: u8, max_packet: u16) -> Result<(), Fault> {
        let Device { place, speed, .. } = self.devices[&slot];
        let input = self.start_input(slot);
        input.write(4, 0b11u32);
        let context = input.at(self.context_bytes);
        context.write(0, place.route | u32::from(speed) << 20 | 1 << 27);
        context.write(4, u32::from(place.root) << 16);
        if let Some((hub, port)) = place.translator {
            context.write(8, u32::from(hub) | u32::from(port) << 8);
        }
        self.write_control_endpoint(slot, input, max_packet);
        let table = self.memory.page(SLOT_TABLE);
        let bus = self.slot_page(slot, CONTEXT).bus();
        table.write(usize::from(slot) * 8, bus);
        self.command(driver, kind::ADDRESS_DEVICE, slot, input.bus(), 0)?;
        Ok(())
    }

    fn change_max_packet(
        &mut self,
        driver: &mut Links,
        slot: u8,
        max_packet: u16,
    ) -> Result<(), Fault> {
        let input = self.start_input(slot);
        input.write(4, 0b10u32);
        self.write_control_endpoint(slot, input, max_packet);
        self.command(driver, kind::EVALUATE_CONTEXT, slot, input.bus(), 0)?;
        Ok(())
    }

    fn open_endpoints(
        &mut self,
        driver: &mut Links,
        slot: u8,
        interfaces: &[Interface],
    ) -> Result<(), Fault> {
        let mut ways = Vec::new();
        for (number, interface) in interfaces.iter().enumerate() {
            let page = self.slot_page(slot, REPORTS + number);
            let from = interface.input;
            let mut input = Way {
                address: from.number | TO_THE_PC,
                is_interrupt: true,
                endpoint: from,
                ring: page,
            };
            if let Class::Storage { output } | Class::Serial { output, .. } = interface.class {
                input.is_interrupt = false;
                input.ring = page.at(DISK_INPUT);
                ways.push(Way {
                    address: output.number,
                    is_interrupt: false,
                    endpoint: output,
                    ring: page.at(DISK_OUTPUT),
                });
            }
            ways.push(input);
        }
        self.configure(driver, slot, &ways)
    }

    fn configure(&mut self, driver: &mut Links, slot: u8, ways: &[Way]) -> Result<(), Fault> {
        const BULK: u32 = 2;
        const INTERRUPT: u32 = 3;
        const TO_THE_PC: u32 = 4;
        const TRIES: u32 = 3;
        let speed = self.devices[&slot].speed;
        let input = self.start_input(slot);
        let mut added = 1u32;
        let mut last = 1;
        for way in ways {
            let index = endpoint_index(way.address);
            added |= 1 << index;
            last = last.max(index);
            let place = input.at((index as usize + 1) * self.context_bytes);
            let info = way.endpoint;
            let (max_packet, burst) = (u32::from(info.max_packet), u32::from(info.burst));
            let (mut kind, interval, expected) = if way.is_interrupt {
                let expected = (max_packet * (burst + 1)).min(0xFFFF);
                let interval = interval(speed, info.interval);
                (INTERRUPT, interval, expected << 16 | expected)
            } else {
                (BULK, 0, storage::BLOCK as u32)
            };
            if way.address >> 7 != 0 {
                kind |= TO_THE_PC;
            }
            place.write(0, interval << 16);
            place.write(4, max_packet << 16 | burst << 8 | kind << 3 | TRIES << 1);
            place.write(8, Ring::new(way.ring).position());
            place.write(16, expected);
        }
        input.write(4, added);
        let context = input.at(self.context_bytes);
        let word: u32 = context.read(0);
        context.write(0, word & !(31 << 27) | last << 27);
        self.command(driver, kind::CONFIGURE_ENDPOINT, slot, input.bus(), 0)?;
        Ok(())
    }

    /// Brings an interface back that reported an error. If that does not help,
    /// the device starts from the beginning.
    fn repair(&mut self, driver: &mut Links, slot: u8, number: usize) {
        if self.restart_interface(driver, slot, number).is_err() {
            self.start_over(driver, slot);
        }
    }

    fn restart_interface(
        &mut self,
        driver: &mut Links,
        slot: u8,
        number: usize,
    ) -> Result<(), Fault> {
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        let active = device.interfaces.get_mut(number).ok_or(Fault::Nonsense)?;
        active.failures += 1;
        if active.failures > TRIES {
            return Err(Fault::TimedOut);
        }
        let address = active.info.input.number | TO_THE_PC;
        let endpoint = active.index();
        self.clear_halt(driver, slot, address)?;
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        let active = &mut device.interfaces[number];
        for _ in 0..QUEUED {
            queue(active);
        }
        self.ring_doorbell(slot, endpoint);
        Ok(())
    }

    /// Lets both sides of an endpoint start again.
    fn clear_halt(&mut self, driver: &mut Links, slot: u8, address: u8) -> Result<(), Fault> {
        const HALT: u16 = 0;
        self.restart_endpoint(driver, slot, endpoint_index(address))?;
        let clear = request(0x02, CLEAR_FEATURE, HALT, address.into(), 0);
        self.suggest(driver, slot, clear)
    }

    // Disks

    fn disk(&mut self, slot: u8) -> Result<&mut Disk, Fault> {
        let device = self.devices.get_mut(&slot);
        let disk = device.and_then(|device| device.disk.as_mut());
        disk.ok_or(Fault::Nonsense)
    }

    /// The slot of the disk that a request is for, if it is one of those here.
    pub fn slot_for(&self, request: &BlockRequest) -> Option<u8> {
        let (BlockRequest::Read { disk: number, .. }
        | BlockRequest::Write { disk: number, .. }
        | BlockRequest::Flush { disk: number }
        | BlockRequest::ReadMany { disk: number, .. }
        | BlockRequest::WriteMany { disk: number, .. }) = *request
        else {
            return None;
        };
        self.devices.iter().find_map(|(&slot, device)| {
            let disk = device.disk.as_ref()?;
            (disk.number == Some(number)).then_some(slot)
        })
    }

    /// The other controllers report what people type and move in the meantime.
    pub fn lend(
        &mut self,
        driver: &mut Links,
        others: &mut [Controller],
        slot: u8,
        request: &BlockRequest,
    ) -> BlockEvent {
        let answer = self.serve_disk(driver, others, slot, request);
        if answer.is_err() {
            self.start_over(driver, slot);
        }
        answer.unwrap_or(BlockEvent::Failed)
    }

    fn serve_disk(
        &mut self,
        driver: &mut Links,
        others: &mut [Controller],
        slot: u8,
        request: &BlockRequest,
    ) -> Result<BlockEvent, Fault> {
        let data = self.disk_data;
        let shared = driver.shared();
        let blocks = self.disk(slot)?.blocks;
        let command = match *request {
            BlockRequest::Read { block, .. } => {
                storage::range(block, 1, blocks).map(|(block, count)| Command::read(block, count))
            }
            BlockRequest::Write {
                block,
                data: ref new,
                ..
            } if new.len() == storage::BLOCK => {
                store(&data, new);
                storage::range(block, 1, blocks).map(|(block, count)| Command::write(block, count))
            }
            BlockRequest::ReadMany { block, count, .. } if shared.is_some() => {
                storage::range(block, count, blocks)
                    .map(|(block, count)| Command::read(block, count))
            }
            BlockRequest::WriteMany { block, count, .. } => shared
                .zip(storage::range(block, count, blocks))
                .map(|(shared, (block, count))| {
                    let command = Command::write(block, count);
                    transfer(&shared, &data, command.length as usize);
                    command
                }),
            BlockRequest::Flush { .. } => Some(Command::FLUSH),
            _ => None,
        };
        let Some(command) = command else {
            return Ok(BlockEvent::Failed);
        };
        Ok(match self.ask_disk(driver, others, slot, &command)? {
            Ok(length) => match (request, shared) {
                (BlockRequest::Read { .. }, _) => BlockEvent::Data(copy(&data, length)),
                (BlockRequest::ReadMany { .. }, Some(shared)) => {
                    transfer(&data, &shared, length);
                    BlockEvent::Done
                }
                _ => BlockEvent::Done,
            },
            // A disk without a memory for later has written everything.
            Err(Trouble::UnknownCommand) if command == Command::FLUSH => BlockEvent::Done,
            Err(Trouble::UnknownCommand | Trouble::Other(_)) => BlockEvent::Failed,
            // There could be another medium in it now.
            Err(_) => return Err(Fault::Nonsense),
        })
    }

    /// Returns how much was moved, or what hinders the disk. After any other
    /// fault it has to start over.
    fn ask_disk(
        &mut self,
        driver: &mut Links,
        others: &mut [Controller],
        slot: u8,
        command: &Command,
    ) -> Result<Result<usize, Trouble>, Fault> {
        if let Some(length) = self.send_command(driver, others, slot, command)? {
            return Ok(Ok(length));
        }
        let length = self.send_command(driver, others, slot, &Command::SENSE)?;
        let trouble = storage::trouble(&copy(&self.disk_data, length.unwrap_or(0)));
        // A new disk only says that it was switched on.
        if trouble == Trouble::Attention && self.disk(slot)?.number.is_none() {
            let again = self.send_command(driver, others, slot, command)?;
            return Ok(again.ok_or(trouble));
        }
        Ok(Err(trouble))
    }

    /// Returns `None` if the disk says that it failed.
    fn send_command(
        &mut self,
        driver: &mut Links,
        others: &mut [Controller],
        slot: u8,
        command: &Command,
    ) -> Result<Option<usize>, Fault> {
        const WRAPPER: u32 = storage::WRAPPER as u32;
        const STATUS: u32 = storage::STATUS as u32;
        let disk = self.disk(slot)?;
        disk.tag = disk.tag.wrapping_add(1);
        let tag = disk.tag;
        let (wrapper, status) = (disk.page.at(DISK_COMMAND), disk.page.at(DISK_STATUS));
        let data = self.disk_data;
        store(&wrapper, &command.wrap(tag));
        let mut move_data = |to_the_pc, place: Shared, length| {
            self.move_data(driver, others, slot, to_the_pc, place.bus(), length)
        };
        move_data(false, wrapper, WRAPPER)?;
        let mut moved = 0;
        if command.length > 0 {
            match move_data(command.to_the_pc, data, command.length) {
                Ok(bytes) => moved = bytes,
                // The status tells why.
                Err(Fault::Refused) => {}
                Err(fault) => return Err(fault),
            }
        }
        let mut length = move_data(true, status, STATUS);
        if length == Err(Fault::Refused) {
            length = move_data(true, status, STATUS);
        }
        let status = copy(&status, length? as usize);
        match storage::outcome(&status, tag, command, moved) {
            Outcome::Passed => Ok(Some(moved as usize)),
            Outcome::Failed => Ok(None),
            Outcome::Broken => Err(Fault::Nonsense),
        }
    }

    /// Moves bytes between memory and a disk, and returns how many.
    fn move_data(
        &mut self,
        driver: &mut Links,
        others: &mut [Controller],
        slot: u8,
        to_the_pc: bool,
        place: u64,
        length: u32,
    ) -> Result<u32, Fault> {
        let disk = self.disk(slot)?;
        let limit = match disk.number {
            Some(_) => DISK_TIME,
            None => NEW_DISK_TIME,
        };
        let pipe = if to_the_pc {
            &mut disk.input
        } else {
            &mut disk.output
        };
        let flags = REPORT_WHEN_DONE | REPORT_WHEN_SHORT;
        let block = pipe
            .ring
            .push(Block::new(kind::NORMAL, place, length, flags));
        let (address, endpoint) = (pipe.address, pipe.index());
        self.transfer = Some(Transfer {
            blocks: [block; 3],
            missing: 0,
            result: None,
        });
        self.ring_doorbell(slot, endpoint);
        let start = now();
        let result = loop {
            self.serve(driver);
            let result = self.transfer.as_ref().and_then(|it| it.result);
            let waited = now() - start;
            if result.is_some() || self.stopped || waited > limit {
                break result;
            }
            if waited < SHORT_WAIT {
                core::hint::spin_loop();
                continue;
            }
            for other in &mut *others {
                other.serve(driver);
            }
            while driver.next_grant().is_some() {}
            driver.flush();
            sleep(Duration::from_millis(1));
        };
        self.transfer = None;
        match result {
            Some((DONE | SHORT, left)) => Ok(length.saturating_sub(left)),
            Some((STALLED, _)) => {
                self.clear_halt(driver, slot, address)?;
                Err(Fault::Refused)
            }
            Some((code, _)) => Err(Fault::Code(code)),
            None => Err(Fault::TimedOut),
        }
    }

    // Serial ports

    /// The slot of a serial port, and its place there.
    pub fn place_of(&self, port: u32) -> Option<(u8, usize)> {
        self.devices.iter().find_map(|(&slot, device)| {
            let mut ports = device.ports.iter();
            let index = ports.position(|it| it.number == Some(port))?;
            Some((slot, index))
        })
    }

    fn port(&mut self, (slot, index): (u8, usize)) -> Result<&mut Serial, Fault> {
        let device = self.devices.get_mut(&slot);
        let port = device.and_then(|device| device.ports.get_mut(index));
        port.ok_or(Fault::Nonsense)
    }

    /// Fulfils a request from this connection for a port that is here.
    pub fn serve_port(
        &mut self,
        driver: &mut Links,
        connection: u32,
        place: (u8, usize),
        request: SerialRequest,
    ) {
        let (SerialRequest::Open { port, .. }
        | SerialRequest::Write { port, .. }
        | SerialRequest::SetLines { port, .. }
        | SerialRequest::Close { port }) = request;
        match self.try_port(driver, connection, place, request) {
            Ok(true) => {}
            Ok(false) => {
                if self.close(driver, place).is_err() {
                    self.failed.push(place.0);
                }
                driver.tell_ports(connection, &SerialEvent::Refused { port });
            }
            Err(fault) => {
                log!("a serial port failed: {fault:?}");
                self.failed.push(place.0);
                driver.tell_ports(connection, &SerialEvent::Refused { port });
            }
        }
    }

    /// Returns `false` if the request makes no sense for the port.
    fn try_port(
        &mut self,
        driver: &mut Links,
        connection: u32,
        place: (u8, usize),
        request: SerialRequest,
    ) -> Result<bool, Fault> {
        let slot = place.0;
        let serial = self.port(place)?;
        let (kind, interface) = (serial.kind, serial.interface);
        let is_open = serial.owner == Some(connection);
        match request {
            SerialRequest::Open { port, speed } => {
                let orders = if is_open {
                    kind.speed(interface, speed)
                } else {
                    kind.open(interface, speed)
                };
                let Some(orders) = orders else {
                    return Ok(false);
                };
                for order in &orders {
                    // Ports inside a chip often have no speed.
                    if kind == serial::Kind::Standard {
                        self.suggest_order(driver, slot, order)?;
                    } else {
                        self.order(driver, slot, order)?;
                    }
                }
                self.port(place)?.owner = Some(connection);
                driver.tell_ports(connection, &SerialEvent::Opened { port });
                self.go_on(driver, slot);
            }
            SerialRequest::Write { bytes, .. } => {
                let has_room = serial.waiting.len() < MAX_WRITES;
                if !is_open || !has_room || bytes.is_empty() || bytes.len() > MAX_SERIAL {
                    return Ok(false);
                }
                serial.waiting.push_back(bytes);
                self.go_on(driver, slot);
            }
            SerialRequest::SetLines { dtr, rts, .. } => {
                if !is_open {
                    return Ok(false);
                }
                self.order(driver, slot, &kind.lines(interface, dtr, rts))?;
            }
            SerialRequest::Close { .. } => self.close(driver, place)?,
        }
        Ok(true)
    }

    fn suggest_order(&mut self, driver: &mut Links, slot: u8, order: &Order) -> Result<(), Fault> {
        match self.order(driver, slot, order) {
            Err(Fault::Refused) => Ok(()),
            result => result,
        }
    }

    /// Takes the buffers back from the controller.
    fn close(&mut self, driver: &mut Links, place: (u8, usize)) -> Result<(), Fault> {
        let serial = self.port(place)?;
        if serial.owner.take().is_none() {
            return Ok(());
        }
        serial.waiting.clear();
        let mut busy = Vec::new();
        if serial.free < SERIAL_QUEUED {
            busy.push(serial.input.index());
        }
        if serial.is_writing {
            busy.push(serial.output.index());
        }
        for endpoint in busy {
            self.command(driver, kind::STOP_ENDPOINT, place.0, 0, endpoint << 16)?;
            self.continue_endpoint(driver, place.0, endpoint)?;
        }
        let serial = self.port(place)?;
        serial.free = SERIAL_QUEUED;
        serial.is_writing = false;
        Ok(())
    }

    /// Gives buffers back that waited for a slow reader, and closes what
    /// belongs to a connection that is gone.
    pub fn check_serial(&mut self, driver: &mut Links) {
        let slots: Vec<(u8, usize)> = self
            .devices
            .iter()
            .filter(|(_, device)| !device.ports.is_empty())
            .map(|(&slot, device)| (slot, device.ports.len()))
            .collect();
        for (slot, count) in slots {
            for index in 0..count {
                let place = (slot, index);
                let is_lost = self
                    .port(place)
                    .is_ok_and(|it| it.owner.is_some_and(|owner| !driver.owns_ports(owner)));
                if is_lost && self.close(driver, place).is_err() {
                    self.failed.push(slot);
                }
            }
            self.go_on(driver, slot);
        }
    }

    /// Lets the open ports of a device receive and write.
    fn go_on(&mut self, driver: &Links, slot: u8) {
        let Some(device) = self.devices.get_mut(&slot) else {
            return;
        };
        let mut ready = Vec::new();
        for port in device.ports.iter_mut().filter(|port| port.owner.is_some()) {
            if port.free > 0 && !driver.is_behind_with_ports() {
                while port.free > 0 {
                    port.queue();
                }
                ready.push(port.input.index());
            }
            if port.write_next() {
                ready.push(port.output.index());
            }
        }
        for endpoint in ready {
            self.ring_doorbell(slot, endpoint);
        }
    }

    /// Forgets a device and everything behind it.
    fn remove(&mut self, driver: &mut Links, slot: u8) {
        let behind = |port: &Port| matches!(port, Port::Hub { slot: hub, .. } if *hub == slot);
        let children: Vec<u8> = self
            .devices
            .iter()
            .filter(|(_, device)| behind(&device.place.port))
            .map(|(&slot, _)| slot)
            .collect();
        for child in children {
            self.remove(driver, child);
        }
        self.ignored.retain(|port| !behind(port));
        self.port_due.retain(|port, _| !behind(port));
        self.troubles.forget(behind);
        self.broken.retain(|&(other, _)| other != slot);
        self.failed.retain(|&other| other != slot);
        self.changed_hubs.remove(&slot);
        let mut memory = None;
        if let Some(mut device) = self.devices.remove(&slot) {
            memory = device.loan.as_ref().map(|loan| loan.memory);
            // Then the device is still there, only its driver ends.
            if device.loan.is_none() {
                driver.detach(&self.path(device.place.port));
            }
            for input in device
                .interfaces
                .iter_mut()
                .filter_map(|active| active.input.as_mut())
            {
                input
                    .release()
                    .into_iter()
                    .for_each(|event| driver.send(event));
            }
            let disk = device.disk.as_ref().and_then(|disk| disk.number);
            if let Some(number) = disk {
                driver.remove_disk(number);
            }
            for port in device.ports.iter().filter_map(|port| port.number) {
                driver.remove_port(port);
            }
            if device.is_useful() {
                log!("{:?}: gone", device.place.port);
            }
        }
        match self.command(driver, kind::DISABLE_SLOT, slot, 0, 0) {
            // Before that, the controller could still write to it.
            Ok(_) => self.lending.extend(memory),
            Err(fault) => log!("slot {slot} stays in use: {fault:?}"),
        }
    }

    pub fn inputs(&self) -> impl Iterator<Item = &hid::Device> {
        self.devices
            .values()
            .flat_map(|device| &device.interfaces)
            .filter_map(|active| active.input.as_ref())
    }
}

impl Active {
    fn index(&self) -> u32 {
        endpoint_index(self.info.input.number | TO_THE_PC)
    }
}

impl Serial {
    fn has(&self, endpoint: u32) -> bool {
        [self.input.index(), self.output.index()].contains(&endpoint)
    }

    fn buffer(&self, index: usize) -> Shared {
        self.page
            .at(SERIAL_BUFFERS + index % SERIAL_QUEUED * MAX_SERIAL)
    }

    /// Whole packets, because a longer one would be an error.
    fn length(&self) -> usize {
        let packet = usize::from(self.packet).max(1);
        MAX_SERIAL / packet * packet
    }

    /// Lets the controller receive once more.
    fn queue(&mut self) {
        let buffer = self.buffer(self.input.ring.next_index());
        let flags = REPORT_WHEN_DONE | REPORT_WHEN_SHORT;
        let block = Block::new(kind::NORMAL, buffer.bus(), self.length() as u32, flags);
        self.input.ring.push(block);
        self.free -= 1;
    }

    /// Returns whether the port still works.
    fn receive(&mut self, driver: &mut Links, code: u8, event: Block) -> bool {
        let (Some(owner), Some(port)) = (self.owner, self.number) else {
            return true;
        };
        if ENDPOINT_STOPPED.contains(&code) {
            return true;
        }
        let Some(index) = self.input.ring.index(event.parameter) else {
            return code == DONE || code == SHORT;
        };
        if code != DONE && code != SHORT {
            return false;
        }
        let left = (event.status & 0xFF_FFFF) as usize;
        let data = copy(&self.buffer(index), self.length().saturating_sub(left));
        self.free = (self.free + 1).min(SERIAL_QUEUED);
        let bytes = self.kind.received(self.packet, data);
        if !bytes.is_empty() {
            driver.tell_ports(owner, &SerialEvent::Data { port, bytes });
        }
        true
    }

    /// Like [`Serial::receive`], for what was written.
    fn sent(&mut self, driver: &mut Links, code: u8) -> bool {
        let (Some(owner), Some(port)) = (self.owner, self.number) else {
            return true;
        };
        if ENDPOINT_STOPPED.contains(&code) {
            return true;
        }
        self.is_writing = false;
        if code == DONE {
            driver.tell_ports(owner, &SerialEvent::Written { port });
        }
        code == DONE
    }

    /// Returns whether there is something to write now.
    fn write_next(&mut self) -> bool {
        if self.is_writing {
            return false;
        }
        let Some(bytes) = self.waiting.pop_front() else {
            return false;
        };
        let buffer = self.page.at(SERIAL_WRITTEN);
        store(&buffer, &bytes);
        let length = bytes.len() as u32;
        let block = Block::new(kind::NORMAL, buffer.bus(), length, REPORT_WHEN_DONE);
        self.output.ring.push(block);
        self.is_writing = true;
        true
    }
}

impl Device {
    fn ring(&self, endpoint: u32) -> Option<&Ring> {
        if endpoint == 1 {
            return Some(&self.control);
        }
        let pipes = self
            .disk
            .iter()
            .flat_map(|disk| [&disk.input, &disk.output]);
        let ports = self.ports.iter();
        let pipes = pipes.chain(ports.flat_map(|port| [&port.input, &port.output]));
        let pipes = pipes.chain(self.loan.iter().flat_map(Loan::pipes));
        let interfaces = self.interfaces.iter();
        pipes
            .map(|pipe| (pipe.index(), &pipe.ring))
            .chain(interfaces.map(|active| (active.index(), &active.ring)))
            .find_map(|(index, ring)| (index == endpoint).then_some(ring))
    }

    fn is_useful(&self) -> bool {
        self.disk.is_some() || !self.ports.is_empty() || !self.interfaces.is_empty()
    }

    fn description(&self) -> &'static str {
        let inputs = || {
            self.interfaces
                .iter()
                .filter_map(|active| active.input.as_ref())
        };
        match (
            inputs().any(hid::Device::is_keyboard),
            inputs().any(hid::Device::is_mouse),
        ) {
            (true, true) => "keyboard and mouse",
            (true, false) => "keyboard",
            (false, true) => "mouse",
            (false, false) if self.disk.is_some() => "disk",
            (false, false) if !self.ports.is_empty() => "serial port",
            (false, false) => "hub",
        }
    }
}

mod port_bit {
    pub const CONNECTED: u32 = 1 << 0;
    pub const ENABLED: u32 = 1 << 1;
    pub const RESET: u32 = 1 << 4;
    pub const POWER: u32 = 1 << 9;
    pub const CONNECTION_CHANGED: u32 = 1 << 17;
    pub const CHANGES: u32 = 0x7F << 17;
    /// Also brings back a link for USB 3 that does not answer any more.
    pub const WARM_RESET: u32 = 1 << 31;
    /// Power, light and wake settings.
    pub const KEEP: u32 = 1 << 9 | 3 << 14 | 7 << 25;
}

/// Ends the work of the firmware and returns the root ports, and which of them
/// are for USB 3.
fn take_over(registers: &Registers, features: u32, port_count: u32) -> (Vec<u8>, Vec<u8>) {
    const LEGACY: u32 = 1;
    const PROTOCOL: u32 = 2;
    const FIRMWARE_OWNS: u32 = 1 << 16;
    const SYSTEM_OWNS: u32 = 1 << 24;
    let read = |offset: usize| registers.read::<u32>(offset);
    let (mut ports, mut fast_ports) = (Vec::new(), Vec::new());
    let mut place = (features >> 16) as usize * 4;
    // A broken list must not keep the driver here forever.
    for _ in 0..64 {
        if place == 0 {
            break;
        }
        let head = read(place);
        match head & 0xFF {
            LEGACY => {
                registers.write(place, head | SYSTEM_OWNS);
                wait_for(Duration::from_secs(1), || read(place) & FIRMWARE_OWNS == 0);
                // Switches off the interrupts of the firmware and clears old ones.
                const ENABLED: u32 = 1 << 0 | 1 << 4 | 7 << 13;
                const EVENTS: u32 = 7 << 29;
                registers.write(place + 4, read(place + 4) & !ENABLED | EVENTS);
            }
            PROTOCOL if matches!(head >> 24, 2 | 3) => {
                let range = read(place + 8);
                let (first, count) = (range & 0xFF, range >> 8 & 0xFF);
                let last = (first + count).min(port_count + 1);
                let found = (first.max(1)..last).map(|port| port as u8);
                if head >> 24 == 3 {
                    fast_ports.extend(found.clone());
                }
                ports.extend(found);
            }
            _ => {}
        }
        let next = (head >> 8 & 0xFF) as usize * 4;
        place = if next == 0 { 0 } else { place + next };
    }
    (ports, fast_ports)
}

/// Number of the endpoint in the lists of the controller.
fn endpoint_index(address: u8) -> u32 {
    u32::from(address & 15) * 2 + u32::from(address >> 7)
}

/// 6.2.3.6: time between two questions, as a power of two of 125 µs.
fn interval(speed: u8, value: u8) -> u32 {
    let value = u32::from(value.max(1));
    if speed >= HIGH_SPEED {
        value.min(16) - 1
    } else {
        (value * 8).ilog2().clamp(3, 10)
    }
}

/// Whole packets, because a device that sends more than it described would
/// otherwise cause an error.
fn transfer_length(longest: usize, max_packet: u16) -> u16 {
    let packet = usize::from(max_packet).max(1);
    longest.next_multiple_of(packet).min(hid::MAX_REPORT) as u16
}

fn report_buffer(page: &Shared, index: usize) -> Shared {
    page.at(REPORT_BUFFERS + index % QUEUED * hid::MAX_REPORT)
}

/// Lets the controller receive one more report.
fn queue(active: &mut Active) {
    let buffer = report_buffer(&active.page, active.ring.next_index());
    let flags = REPORT_WHEN_DONE | REPORT_WHEN_SHORT;
    let block = Block::new(kind::NORMAL, buffer.bus(), active.length, flags);
    active.ring.push(block);
}

fn copy(memory: &Shared, bytes: usize) -> Vec<u8> {
    (0..bytes).map(|offset| memory.read(offset)).collect()
}

/// Copies whole blocks.
fn transfer(from: &impl Memory, to: &impl Memory, bytes: usize) {
    for offset in (0..bytes).step_by(8) {
        to.write::<u64>(offset, from.read(offset));
    }
}

fn store(memory: &Shared, data: &[u8]) {
    for (offset, &byte) in data.iter().enumerate() {
        memory.write(offset, byte);
    }
}
