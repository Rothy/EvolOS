//! Switches on VT-d, so that a device reaches only the memory of its driver.
//! Whatever is not as expected leaves it off. Sources: `kernel/SOURCES.md`.

use alloc::vec::Vec;
use core::{
    arch::x86_64::{_mm_clflush, _mm_mfence},
    hint::spin_loop,
};
use evolos_api::PAGE;
use evolos_kernel::{
    Extent,
    device_tables::DeviceTables,
    dmar::{self, Dmar, Refusal},
    frames::Frames,
    vtd::{self, Abilities, Attempt, Fault},
};

use crate::{apic, cpu};

// Registers.
const CAPABILITY: u64 = 0x08;
const EXTENDED: u64 = 0x10;
const COMMAND: u64 = 0x18;
const STATUS: u64 = 0x1C;
const ROOT: u64 = 0x20;
const FAULTS: u64 = 0x34;
const FAULT_INTERRUPT: u64 = 0x38;
const CLOSED_MEMORY: u64 = 0x64;
const QUEUE_HEAD: u64 = 0x80;
const QUEUE_TAIL: u64 = 0x88;
const QUEUE: u64 = 0x90;
const INTERRUPTS: u64 = 0xB8;

// Bits of COMMAND and STATUS.
const LIMIT_MEMORY: u32 = 1 << 31;
const TAKE_ROOT: u32 = 1 << 30;
const USE_QUEUE: u32 = 1 << 26;
const LIMIT_INTERRUPTS: u32 = 1 << 25;
const TAKE_INTERRUPTS: u32 = 1 << 24;
const PASS_OLD_INTERRUPTS: u32 = 1 << 23;
/// The others start something once.
const STAYS: u32 = 0x96FF_FFFF;

const QUEUE_LENGTH: u64 = PAGE / 16;
/// Nanoseconds. A unit answers within microseconds.
const PATIENCE: u64 = 100_000_000;
const LOOK_EVERY: u64 = 1_000_000_000;
const MAX_REPORTED: usize = 64;

const MISSING: &str = "this PC has no Intel VT-d, or it is off in the firmware";
const OPT_OUT: &str = "the firmware asks not to use VT-d";
const BROKEN: &str = "the firmware describes VT-d in a way EvolOS does not understand";
const LACKING: &str = "VT-d of this PC lacks something EvolOS needs";
const SCREEN: &str = "the screen could go dark";
const SILENT: &str = "VT-d does not answer";
const MEMORY: &str = "there is not enough memory for VT-d";

fn wait(is_done: impl Fn() -> bool) -> bool {
    let end = apic::now() + PATIENCE;
    while !is_done() {
        if apic::now() > end {
            return false;
        }
        spin_loop();
    }
    true
}

/// Some units do not look into the caches of the processor.
fn written(address: u64, bytes: u64) {
    // SAFETY: Changes nothing in memory, and the tables just wrote to it.
    unsafe {
        for line in (address & !63..address + bytes).step_by(64) {
            _mm_clflush(line as *const u8);
        }
        _mm_mfence();
    }
}

fn new_page(frames: &mut Frames) -> Option<u64> {
    let page = frames.allocate_page()?;
    // SAFETY: The page was just taken, and the kernel sees all memory.
    unsafe { (page as *mut u8).write_bytes(0, PAGE as usize) }
    Some(page)
}

/// Reads the settings of a device on PCI.
fn settings(device: u16, offset: u64) -> u64 {
    cpu::port_write(0xCF8, 4, 1 << 31 | u64::from(device) << 8 | offset);
    cpu::port_read(0xCFC, 4)
}

fn bus_behind(bridge: u16) -> Option<u8> {
    let is_bridge = settings(bridge, 0x0C) >> 16 & 0x7F == 1;
    let bus = (settings(bridge, 0x18) >> 8) as u8;
    (is_bridge && bus != 0).then_some(bus)
}

/// Reads and checks what the firmware says. `memory` is all memory, `usable`
/// what EvolOS gives to cells.
pub fn find(
    table: Option<&[u8]>,
    memory: &[(u64, u64)],
    usable: &[(u64, u64)],
) -> Result<Dmar, &'static str> {
    /// Bus 0, device 2, function 0.
    const INTEL_GRAPHICS: u16 = 0x10;

    let dmar =
        dmar::read(table.ok_or(MISSING)?, &mut bus_behind).map_err(|refusal| match refusal {
            Refusal::OptOut => OPT_OUT,
            Refusal::Broken => BROKEN,
        })?;
    let overlaps = |ranges: &[(u64, u64)], start, end| {
        let mut ranges = ranges.iter();
        ranges.any(|&(from, to)| start < to && from < end)
    };
    let mut units = dmar.units.iter();
    let mut regions = dmar.regions.iter();
    if units.any(|&(start, end)| overlaps(memory, start, end))
        || regions.any(|region| overlaps(usable, region.start, region.end))
    {
        return Err(BROKEN);
    }
    let has_graphics =
        settings(INTEL_GRAPHICS, 0) & 0xFFFF == 0x8086 && settings(INTEL_GRAPHICS, 8) >> 24 == 3;
    let mut regions = dmar.regions.iter();
    if has_graphics && !regions.any(|region| region.devices.contains(&INTEL_GRAPHICS)) {
        return Err(SCREEN);
    }
    Ok(dmar)
}

struct Unit {
    registers: u64,
    abilities: Abilities,
    /// A page for commands, and one that begins with the answer.
    queue: u64,
    tail: u64,
    number: u32,
    is_silent: bool,
}

impl Unit {
    fn read(&self, register: u64) -> u32 {
        // SAFETY: `find` checked that these are no memory, and the kernel sees
        // them.
        unsafe { ((self.registers + register) as *const u32).read_volatile() }
    }

    fn write(&self, register: u64, value: u32) {
        // SAFETY: As in `read`.
        unsafe { ((self.registers + register) as *mut u32).write_volatile(value) }
    }

    fn write_long(&self, register: u64, value: u64) {
        // SAFETY: As in `read`.
        unsafe { ((self.registers + register) as *mut u64).write_volatile(value) }
    }

    fn set(&self, bit: u32, on: bool) -> bool {
        let status = self.read(STATUS);
        if !on && status & bit == 0 {
            return true;
        }
        let others = status & STAYS & !bit;
        self.write(COMMAND, if on { others | bit } else { others });
        wait(|| (self.read(STATUS) & bit != 0) == on)
    }

    /// The firmware may have used it.
    fn switch_off(&self) -> bool {
        const CLOSED: u32 = 1;

        let has_queue = self.read(STATUS) & USE_QUEUE != 0;
        let is_off = self.set(LIMIT_MEMORY, false)
            && self.set(LIMIT_INTERRUPTS, false)
            && self.set(PASS_OLD_INTERRUPTS, false)
            && (!has_queue || wait(|| self.read(QUEUE_HEAD) == self.read(QUEUE_TAIL)))
            && self.set(USE_QUEUE, false);
        if self.abilities.closes_memory {
            self.write(CLOSED_MEMORY, 0);
            return is_off && wait(|| self.read(CLOSED_MEMORY) & CLOSED == 0);
        }
        is_off
    }

    /// `interrupts` is an empty table if they can be limited.
    fn switch_on(&mut self, root: u64, interrupts: Option<u64>) -> bool {
        const NO_INTERRUPT: u32 = 1 << 31;
        const LONG_IDS: u64 = 1 << 11;
        /// 256 entries, a whole page.
        const LENGTH: u64 = 7;

        self.write(FAULT_INTERRUPT, NO_INTERRUPT);
        self.take_faults(|_| {});
        self.write_long(ROOT, root);
        if !self.set(TAKE_ROOT, true) {
            return false;
        }
        self.write_long(QUEUE_TAIL, 0);
        self.write_long(QUEUE, self.queue);
        if !self.set(USE_QUEUE, true) || !self.run(&[vtd::FORGET_DEVICES, vtd::FORGET_MEMORY]) {
            return false;
        }
        if let Some(table) = interrupts {
            let long_ids = if self.abilities.knows_long_ids {
                LONG_IDS
            } else {
                0
            };
            self.write_long(INTERRUPTS, table | long_ids | LENGTH);
            if !self.set(TAKE_INTERRUPTS, true)
                || !self.run(&[vtd::FORGET_INTERRUPTS])
                || !self.set(LIMIT_INTERRUPTS, true)
            {
                return false;
            }
        }
        self.set(LIMIT_MEMORY, true)
    }

    /// Returns true when all commands are done.
    fn run(&mut self, commands: &[u128]) -> bool {
        if self.is_silent {
            return false;
        }
        self.number = self.number.wrapping_add(1);
        let answer = self.queue + PAGE;
        let last = vtd::answer(answer, self.number);
        for command in commands.iter().copied().chain([last]) {
            // SAFETY: The page belongs to the queue of this unit. It has read
            // all commands before, as it has answered them.
            unsafe { ((self.queue + self.tail * 16) as *mut u128).write_volatile(command) }
            self.tail = (self.tail + 1) % QUEUE_LENGTH;
        }
        self.write_long(QUEUE_TAIL, self.tail * 16);
        // SAFETY: The page belongs to the answers of this unit.
        let is_done = || unsafe { (answer as *const u32).read_volatile() } == self.number;
        self.is_silent = !wait(is_done);
        !self.is_silent
    }

    /// Makes room for new ones.
    fn take_faults(&self, mut report: impl FnMut(Fault)) {
        const LOST: u32 = 1 << 0;
        const WAITING: u32 = 1 << 1;
        const TAKEN: u32 = 1 << 31;

        if self.read(FAULTS) & (LOST | WAITING) == 0 {
            return;
        }
        for index in 0..self.abilities.fault_count {
            let place = self.abilities.faults + index * 16;
            let part = |at| u64::from(self.read(place + at));
            let high = part(12) << 32 | part(8);
            if let Some(fault) = Fault::read(part(4) << 32 | part(0), high) {
                report(fault);
                self.write(place + 12, TAKEN);
            }
        }
        self.write(FAULTS, LOST);
    }
}

pub struct Iommu {
    tables: DeviceTables,
    units: Vec<Unit>,
    pub limits_interrupts: bool,
    /// Faults that are in the log already.
    reported: Vec<(u16, Attempt)>,
    next_look: u64,
}

impl Iommu {
    /// # Safety
    /// `dmar` must come from [`find`], and the kernel must see the registers
    /// without a cache. Drivers must not run yet.
    pub unsafe fn switch_on(dmar: &Dmar, frames: &mut Frames) -> Result<Iommu, &'static str> {
        let mut units = Vec::new();
        for &(start, end) in &dmar.units {
            // SAFETY: Guaranteed by the caller.
            let [capability, extended] = [CAPABILITY, EXTENDED]
                .map(|register| unsafe { ((start + register) as *const u64).read_volatile() });
            let abilities = Abilities::read(capability, extended, end - start).ok_or(LACKING)?;
            let queue = frames.allocate_for_device(2 * PAGE).ok_or(MEMORY)?.address;
            // SAFETY: The pages were just taken.
            unsafe { (queue as *mut u8).write_bytes(0, 2 * PAGE as usize) }
            units.push(Unit {
                registers: start,
                abilities,
                queue,
                tail: 0,
                number: 0,
                is_silent: false,
            });
        }
        let abilities = || units.iter().map(|unit| unit.abilities);
        let levels = match abilities().fold(!0, |common, unit| common & unit.levels) {
            0 => return Err(LACKING),
            common if common & 2 != 0 => 4,
            _ => 3,
        };
        let domains = abilities().map(|unit| unit.domains).min().unwrap_or(0);
        let limits_interrupts =
            dmar.limits_interrupts && abilities().all(|unit| unit.limits_interrupts);
        let interrupts = new_page(frames).ok_or(MEMORY)?;
        written(interrupts, PAGE);
        let root = new_page(frames).ok_or(MEMORY)?;
        let mut iommu = Iommu {
            // SAFETY: The pages are new, and `frames` only has visible memory.
            tables: unsafe { DeviceTables::new(root, levels, domains, written) },
            units,
            limits_interrupts,
            reported: Vec::new(),
            next_look: 0,
        };
        if !iommu.allow_regions(dmar, frames) {
            return Err(LACKING);
        }

        let interrupts = limits_interrupts.then_some(interrupts);
        let units = &mut iommu.units;
        if units.iter().all(Unit::switch_off)
            && units
                .iter_mut()
                .all(|unit| unit.switch_on(root, interrupts))
        {
            return Ok(iommu);
        }
        for unit in units {
            unit.switch_off();
        }
        Err(SILENT)
    }

    /// Devices keep the memory of the firmware until they get a driver.
    fn allow_regions(&mut self, dmar: &Dmar, frames: &mut Frames) -> bool {
        let named = |region: &dmar::Region| region.devices.clone();
        let mut devices: Vec<u16> = dmar.regions.iter().flat_map(named).collect();
        devices.sort_unstable();
        devices.dedup();
        devices.into_iter().all(|device| {
            let Some(domain) = self.tables.create(&[device], &mut || new_page(frames)) else {
                return false;
            };
            let mut regions = dmar.regions.iter();
            regions.all(|region| {
                let extent = Extent {
                    address: region.start,
                    bytes: region.end - region.start,
                };
                !region.devices.contains(&device)
                    || self.tables.add(domain, extent, &mut || new_page(frames))
            })
        })
    }

    /// Returns true when no device uses the old state any more.
    fn forget(&mut self) -> bool {
        let commands = [vtd::FORGET_DEVICES, vtd::FORGET_MEMORY];
        let run = |all, unit: &mut Unit| unit.run(&commands) && all;
        self.units.iter_mut().fold(true, run)
    }

    pub fn create(&mut self, devices: &[u16], frames: &mut Frames) -> Option<u16> {
        self.tables.detach(devices);
        if !self.forget() {
            return None;
        }
        let reported = &mut self.reported;
        reported.retain(|(device, _)| !devices.contains(device));
        let domain = self.tables.create(devices, &mut || new_page(frames))?;
        if !self.forget() {
            self.end(domain, frames);
            return None;
        }
        Some(domain)
    }

    pub fn add(&mut self, domain: u16, extent: Extent, frames: &mut Frames) -> bool {
        self.tables.add(domain, extent, &mut || new_page(frames)) && self.forget()
    }

    pub fn remove(&mut self, domain: u16, extent: Extent) -> bool {
        self.tables.remove(domain, extent);
        self.forget()
    }

    pub fn end(&mut self, domain: u16, frames: &mut Frames) {
        let pages = self.tables.end(domain);
        if self.forget() {
            for address in pages {
                frames.release(Extent {
                    address,
                    bytes: PAGE,
                });
            }
        }
    }

    /// Calls `report` for what is not in the log yet.
    pub fn look_for_faults(&mut self, mut report: impl FnMut(Fault)) {
        let now = apic::now();
        if now < self.next_look {
            return;
        }
        self.next_look = now + LOOK_EVERY;
        let reported = &mut self.reported;
        for unit in &self.units {
            unit.take_faults(|fault| {
                let kind = (fault.device, fault.attempt);
                if reported.len() < MAX_REPORTED && !reported.contains(&kind) {
                    reported.push(kind);
                    report(fault);
                }
            });
        }
    }
}
