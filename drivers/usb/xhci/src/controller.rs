//! Driver for one xHCI controller. Numbers in comments are chapters of the
//! xHCI specification 1.2.

use alloc::{collections::BTreeMap, format, vec::Vec};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Handle, Memory, Registers, Shared, log, now, sleep};
use evolos_protocol::InputDriver;
use evolos_usb::{
    descriptor::{Class, Configuration, Interface},
    hid,
    recovery::{Troubles, translator_buffers},
};

use crate::ring::{Block, Events, PAGE, Ring};

const MAX_SLOTS: usize = 32;
const MAX_INTERFACES: usize = 4;
const MAX_HUB_DEPTH: u32 = 5;
/// Reports a device can send before the driver looks at them.
const QUEUED: usize = 8;
const TRIES: u32 = 3;

/// A hub that fails this often in a row starts from the beginning.
const HUB_TRIES: u32 = 3;

const PORT_CHECK: Duration = Duration::from_millis(100);
/// Time for a port without power to recover.
const POWER_PAUSE: Duration = Duration::from_secs(1);
const CONTROL_TIME: Duration = Duration::from_secs(1);
const COMMAND_TIME: Duration = Duration::from_secs(5);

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
const COMMAND_ABORTED: u8 = 25;
const REPORT_WHEN_DONE: u32 = 1 << 5;

const FULL_SPEED: u8 = 1;
const LOW_SPEED: u8 = 2;
const HIGH_SPEED: u8 = 3;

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

type Completion = (u8, u8);

pub struct Controller {
    registers: Registers<'static>,
    operational: usize,
    runtime: usize,
    doorbells: usize,
    context_bytes: usize,
    slots: u32,
    /// Root ports for USB 2. Keyboards and mice never use the others.
    ports: Vec<u8>,
    memory: Shared,
    commands: Ring,
    events: Events,
    /// The command that was waited for, with its result and slot.
    pending: Option<(u64, Option<Completion>)>,
    /// The blocks of the request that is waited for, with its result.
    transfer: Option<([u64; 3], Option<u8>)>,
    devices: BTreeMap<u8, Device>,
    /// Ports with something the driver does not serve.
    ignored: Vec<Port>,
    broken: Vec<(u8, usize)>,
    /// Ports to look at, one bit each, for the hub in each slot.
    changed_hubs: BTreeMap<u8, u32>,
    next_check: Duration,
    /// When to switch on ports that lost their power.
    power_due: BTreeMap<Port, Duration>,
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
    pub fn new(registers: &Handle, dma: &Handle) -> Result<Controller, &'static str> {
        let registers = Registers::map(registers).map_err(|_| "no access to the registers")?;
        let read = |offset: usize| registers.read::<u32>(offset);
        let operational = (read(0) & 0xFF) as usize;
        let parameters = read(capability::PARAMETERS_1);
        let slots = (parameters & 0xFF).min(MAX_SLOTS as u32);
        let port_count = parameters >> 24;
        let features = read(capability::FEATURES);
        let ports = take_over(&registers, features, port_count);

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
            registers,
            operational,
            runtime: (read(capability::RUNTIME) & !31) as usize,
            doorbells: (read(capability::DOORBELLS) & !3) as usize,
            context_bytes: if features & 1 << 2 != 0 { 64 } else { 32 },
            slots,
            ports,
            memory,
            commands,
            events,
            pending: None,
            transfer: None,
            devices: BTreeMap::new(),
            ignored: Vec::new(),
            broken: Vec::new(),
            changed_hubs: BTreeMap::new(),
            next_check: Duration::ZERO,
            power_due: BTreeMap::new(),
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
            "controller with {} ports for USB 2, {scratchpads} pages of its own",
            controller.ports.len()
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
    /// A controller without inputs is not worth that.
    fn give_up(&mut self, reason: &str) {
        assert!(self.inputs().next().is_none(), "the controller {reason}");
        log!("a controller without inputs {reason}");
        self.stopped = true;
    }

    /// Handles everything the controller reported.
    pub fn serve(&mut self, driver: &mut InputDriver) {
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
                    if endpoint == 1 {
                        if let Some((blocks, result)) = &mut self.transfer
                            && blocks.contains(&event.parameter)
                        {
                            *result = Some(code);
                        }
                    } else {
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

    fn report(
        &mut self,
        driver: &mut InputDriver,
        slot: u8,
        endpoint: u32,
        code: u8,
        event: Block,
    ) {
        let Some(device) = self.devices.get_mut(&slot) else {
            return;
        };
        let Some((number, active)) = device
            .interfaces
            .iter_mut()
            .enumerate()
            .find(|(_, active)| endpoint_index(active.info) == endpoint)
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
        driver: &mut InputDriver,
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
    fn abort_command(&mut self, driver: &mut InputDriver) {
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
    fn control(
        &mut self,
        driver: &mut InputDriver,
        slot: u8,
        request: Request,
    ) -> Result<(), Fault> {
        const TO_THE_PC: u32 = 1 << 16;
        const DATA_INSIDE: u32 = 1 << 6;
        let buffer = self.slot_page(slot, BUFFER);
        buffer.clear(PAGE);
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        let ring = &mut device.control;
        let setup = u64::from(request.kind)
            | u64::from(request.request) << 8
            | u64::from(request.value) << 16
            | u64::from(request.index) << 32
            | u64::from(request.length) << 48;
        let has_data = request.length > 0;
        let direction = if has_data { 3 << 16 } else { 0 };
        let first = ring.push(Block::new(kind::SETUP, setup, 8, DATA_INSIDE | direction));
        let mut blocks = [first; 3];
        if has_data {
            let length = request.length.into();
            blocks[1] = ring.push(Block::new(kind::DATA, buffer.bus(), length, TO_THE_PC));
        }
        let direction = if has_data { 0 } else { TO_THE_PC };
        blocks[2] = ring.push(Block::new(kind::STATUS, 0, 0, direction | REPORT_WHEN_DONE));
        self.transfer = Some((blocks, None));
        self.ring_doorbell(slot, 1);
        let end = now() + CONTROL_TIME;
        let code = loop {
            self.serve(driver);
            if let Some((_, Some(code))) = self.transfer {
                break Some(code);
            }
            if self.stopped || now() > end {
                break None;
            }
            sleep(Duration::from_millis(1));
        };
        self.transfer = None;
        let fault = match code {
            Some(DONE | SHORT) => return Ok(()),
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
    fn clear_translator(&mut self, driver: &mut InputDriver, slot: u8) {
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
    fn suggest(
        &mut self,
        driver: &mut InputDriver,
        slot: u8,
        request: Request,
    ) -> Result<(), Fault> {
        match self.control(driver, slot, request) {
            Err(Fault::Refused) => Ok(()),
            result => result,
        }
    }

    /// 4.6.8: after an error an endpoint stands still until this.
    fn restart_endpoint(
        &mut self,
        driver: &mut InputDriver,
        slot: u8,
        endpoint: u32,
    ) -> Result<(), Fault> {
        self.command(driver, kind::RESET_ENDPOINT, slot, 0, endpoint << 16)?;
        self.continue_endpoint(driver, slot, endpoint)
    }

    /// Lets an endpoint that stands still skip what it has not finished.
    fn continue_endpoint(
        &mut self,
        driver: &mut InputDriver,
        slot: u8,
        endpoint: u32,
    ) -> Result<(), Fault> {
        let device = self.devices.get(&slot).ok_or(Fault::Nonsense)?;
        let ring = if endpoint == 1 {
            &device.control
        } else {
            let find = |active: &&Active| endpoint_index(active.info) == endpoint;
            let active = device.interfaces.iter().find(find);
            &active.ok_or(Fault::Nonsense)?.ring
        };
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

    fn port_state(&mut self, driver: &mut InputDriver, port: Port) -> Result<PortState, Fault> {
        Ok(match port {
            Port::Root(port) => {
                let state: u32 = self.registers.read(self.port_register(port));
                PortState {
                    connected: state & port_bit::CONNECTED != 0,
                    enabled: state & port_bit::ENABLED != 0 && state & port_bit::RESET == 0,
                    powered: state & port_bit::POWER != 0,
                    changed: state & port_bit::CONNECTION_CHANGED != 0,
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
        driver: &mut InputDriver,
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

    fn switch_on(&mut self, driver: &mut InputDriver, port: Port) -> Result<(), Fault> {
        match port {
            Port::Root(port) => self.write_port(port, port_bit::POWER),
            Port::Hub { slot, number } => {
                let set = request(0x23, SET_FEATURE, PORT_POWER, number.into(), 0);
                self.suggest(driver, slot, set)?;
            }
        }
        Ok(())
    }

    /// A port loses its power when a device draws too much of it.
    fn revive(&mut self, driver: &mut InputDriver, port: Port) {
        let due = *self
            .power_due
            .entry(port)
            .or_insert_with(|| now() + POWER_PAUSE);
        if now() >= due {
            self.power_due.remove(&port);
            if self.switch_on(driver, port).is_ok() {
                return;
            }
        }
        self.look_again(port);
    }

    /// Ports of the controller are always looked at.
    fn look_again(&mut self, port: Port) {
        if let Port::Hub { slot, number } = port {
            self.note_ports(slot, 1 << number);
        }
    }

    fn pause(&mut self, driver: &mut InputDriver, time: Duration) {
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
    fn reset_port(&mut self, driver: &mut InputDriver, port: Port) -> Result<u8, Fault> {
        match port {
            Port::Root(port) => self.write_port(port, port_bit::RESET),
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
    pub fn check_ports(&mut self, driver: &mut InputDriver) {
        if self.stopped || now() < self.next_check {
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
        self.next_check = now() + PORT_CHECK;
    }

    /// The hub as a whole reports changes too, and repeats them until they
    /// are acknowledged.
    fn check_hub(&mut self, driver: &mut InputDriver, slot: u8) {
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
    fn hub_failed(&mut self, driver: &mut InputDriver, slot: u8, port: Port) {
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
    fn start_over(&mut self, driver: &mut InputDriver, slot: u8) {
        let Some(port) = self.devices.get(&slot).map(|device| device.place.port) else {
            return;
        };
        log!("{port:?}: does not recover");
        self.remove(driver, slot);
        if self.troubles.note(port, now()) {
            log!("{port:?}: ignored until it is plugged in again");
            self.ignored.push(port);
        } else {
            self.look_again(port);
        }
    }

    fn check_port(&mut self, driver: &mut InputDriver, port: Port) {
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
            if let Some(slot) = known {
                self.remove(driver, slot);
            }
        } else if let Some(slot) = known.filter(|_| !state.enabled) {
            // A port switches itself off after an error.
            return self.start_over(driver, slot);
        } else if served {
            return;
        }
        if !state.connected && !state.powered {
            return self.revive(driver, port);
        }
        if !state.connected || !self.settles(driver, port) {
            return;
        }
        for _ in 0..TRIES {
            match self.add(driver, port) {
                Ok(()) => return,
                Err(fault) => log!("{port:?}: {fault:?}"),
            }
        }
        self.ignored.push(port);
    }

    /// Contacts bounce, so the device has to stay for a while.
    fn settles(&mut self, driver: &mut InputDriver, port: Port) -> bool {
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

    fn add(&mut self, driver: &mut InputDriver, port: Port) -> Result<(), Fault> {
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
                hub_ports: 0,
                hub_failures: 0,
            },
        );
        let result = self.set_up(driver, slot);
        match result {
            Ok(true) => {}
            Ok(false) => {
                self.remove(driver, slot);
                self.ignored.push(port);
            }
            Err(_) => self.remove(driver, slot),
        }
        result.map(drop)
    }

    /// Returns whether the device is of any use here.
    fn set_up(&mut self, driver: &mut InputDriver, slot: u8) -> Result<bool, Fault> {
        const DEVICE: u16 = 1 << 8;
        const CONFIGURATION: u16 = 2 << 8;
        const REPORT: u16 = 0x22 << 8;
        const SET_IDLE: u8 = 10;
        const SET_PROTOCOL: u8 = 11;
        const REPORT_PROTOCOL: u16 = 1;

        let speed = self.devices[&slot].speed;
        let first_guess = if speed == HIGH_SPEED { 64 } else { 8 };
        self.address(driver, slot, first_guess)?;
        self.pause(driver, Duration::from_millis(10));
        let buffer = self.slot_page(slot, BUFFER);
        self.control(driver, slot, request(0x80, GET_DESCRIPTOR, DEVICE, 0, 8))?;
        let max_packet: u8 = buffer.read(7);
        if !matches!(max_packet, 8 | 16 | 32 | 64) {
            return Err(Fault::Nonsense);
        }
        if u16::from(max_packet) != first_guess {
            self.change_max_packet(driver, slot, max_packet.into())?;
        }

        let get = |length| request(0x80, GET_DESCRIPTOR, CONFIGURATION, 0, length);
        self.control(driver, slot, get(9))?;
        let length = buffer.read::<u16>(2).min(PAGE as u16);
        self.control(driver, slot, get(length))?;
        let configuration =
            Configuration::read(&copy(&buffer, length.into())).ok_or(Fault::Nonsense)?;
        let mut interfaces = configuration.interfaces;
        interfaces.truncate(MAX_INTERFACES);
        if interfaces.is_empty() {
            return Ok(false);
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
                    (None, info.max_packet.min(4))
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
                    let length = transfer_length(input.longest(), info.max_packet);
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
            let endpoint = endpoint_index(info);
            let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
            device.interfaces.push(active);
            self.ring_doorbell(slot, endpoint);
        }
        let device = &self.devices[&slot];
        let useful = !device.interfaces.is_empty();
        if !useful && let Some(fault) = failure {
            return Err(fault);
        }
        if useful {
            log!("{:?}: {}", device.place.port, device.description());
        }
        Ok(useful)
    }

    fn set_up_hub(&mut self, driver: &mut InputDriver, slot: u8) -> Result<(), Fault> {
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

    fn address(
        &mut self,
        driver: &mut InputDriver,
        slot: u8,
        max_packet: u16,
    ) -> Result<(), Fault> {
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
        driver: &mut InputDriver,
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
        driver: &mut InputDriver,
        slot: u8,
        interfaces: &[Interface],
    ) -> Result<(), Fault> {
        const INTERRUPT_IN: u32 = 7;
        const TRIES: u32 = 3;
        let speed = self.devices[&slot].speed;
        let input = self.start_input(slot);
        let mut added = 1u32;
        let mut last = 1;
        for (number, &interface) in interfaces.iter().enumerate() {
            let index = endpoint_index(interface);
            added |= 1 << index;
            last = last.max(index);
            let endpoint = input.at((index as usize + 1) * self.context_bytes);
            let max_packet = u32::from(interface.max_packet);
            let start = Ring::new(self.slot_page(slot, REPORTS + number)).position();
            endpoint.write(0, interval(speed, interface.interval) << 16);
            endpoint.write(4, max_packet << 16 | INTERRUPT_IN << 3 | TRIES << 1);
            endpoint.write(8, start);
            endpoint.write(16, max_packet << 16 | max_packet);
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
    fn repair(&mut self, driver: &mut InputDriver, slot: u8, number: usize) {
        if self.restart_interface(driver, slot, number).is_err() {
            self.start_over(driver, slot);
        }
    }

    fn restart_interface(
        &mut self,
        driver: &mut InputDriver,
        slot: u8,
        number: usize,
    ) -> Result<(), Fault> {
        const HALT: u16 = 0;
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        let active = device.interfaces.get_mut(number).ok_or(Fault::Nonsense)?;
        active.failures += 1;
        if active.failures > TRIES {
            return Err(Fault::TimedOut);
        }
        let address = u16::from(active.info.endpoint) | 0x80;
        let endpoint = endpoint_index(active.info);
        let clear = request(0x02, CLEAR_FEATURE, HALT, address, 0);
        self.restart_endpoint(driver, slot, endpoint)?;
        match self.control(driver, slot, clear) {
            Ok(()) | Err(Fault::Refused) => {}
            Err(fault) => return Err(fault),
        }
        let device = self.devices.get_mut(&slot).ok_or(Fault::Nonsense)?;
        let active = &mut device.interfaces[number];
        for _ in 0..QUEUED {
            queue(active);
        }
        self.ring_doorbell(slot, endpoint);
        Ok(())
    }

    /// Forgets a device and everything behind it.
    fn remove(&mut self, driver: &mut InputDriver, slot: u8) {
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
        self.power_due.retain(|port, _| !behind(port));
        self.troubles.forget(behind);
        self.broken.retain(|&(other, _)| other != slot);
        self.changed_hubs.remove(&slot);
        if let Some(mut device) = self.devices.remove(&slot) {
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
            if !device.interfaces.is_empty() {
                log!("{:?}: gone", device.place.port);
            }
        }
        if let Err(fault) = self.command(driver, kind::DISABLE_SLOT, slot, 0, 0) {
            log!("slot {slot} stays in use: {fault:?}");
        }
    }

    pub fn inputs(&self) -> impl Iterator<Item = &hid::Device> {
        self.devices
            .values()
            .flat_map(|device| &device.interfaces)
            .filter_map(|active| active.input.as_ref())
    }
}

impl Device {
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
    /// Power, light and wake settings.
    pub const KEEP: u32 = 1 << 9 | 3 << 14 | 7 << 25;
}

/// Ends the work of the firmware and returns the root ports for USB 2.
fn take_over(registers: &Registers, features: u32, port_count: u32) -> Vec<u8> {
    const LEGACY: u32 = 1;
    const PROTOCOL: u32 = 2;
    const FIRMWARE_OWNS: u32 = 1 << 16;
    const SYSTEM_OWNS: u32 = 1 << 24;
    let read = |offset: usize| registers.read::<u32>(offset);
    let mut ports = Vec::new();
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
            PROTOCOL if head >> 24 == 2 => {
                let range = read(place + 8);
                let (first, count) = (range & 0xFF, range >> 8 & 0xFF);
                let last = (first + count).min(port_count + 1);
                ports.extend((first.max(1)..last).map(|port| port as u8));
            }
            _ => {}
        }
        let next = (head >> 8 & 0xFF) as usize * 4;
        place = if next == 0 { 0 } else { place + next };
    }
    ports
}

/// Number of the endpoint in the lists of the controller.
fn endpoint_index(interface: Interface) -> u32 {
    u32::from(interface.endpoint) * 2 + 1
}

/// 6.2.3.6: time between two questions, as a power of two of 125 µs.
fn interval(speed: u8, value: u8) -> u32 {
    let value = u32::from(value.max(1));
    if speed == HIGH_SPEED {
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
    const REPORT_WHEN_SHORT: u32 = 1 << 2;
    let buffer = report_buffer(&active.page, active.ring.next_index());
    let flags = REPORT_WHEN_DONE | REPORT_WHEN_SHORT;
    let block = Block::new(kind::NORMAL, buffer.bus(), active.length, flags);
    active.ring.push(block);
}

fn copy(memory: &Shared, bytes: usize) -> Vec<u8> {
    (0..bytes).map(|offset| memory.read(offset)).collect()
}
