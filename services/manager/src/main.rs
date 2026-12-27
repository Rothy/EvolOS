//! The first cell. It alone receives the authority over the PC, starts all
//! others with a part of it and starts them again when they crash.
#![no_std]
#![no_main]

extern crate alloc;

mod own_drivers;
mod replacing;
mod updating;
mod versions;

use alloc::{
    collections::{BTreeMap, btree_map::Entry},
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_cell::{
    Handle, Spawn,
    api::{Error, ExitReason, PowerAction, Rights, first},
    log, now, text, wait,
};
use evolos_manager::{
    boot_info::{BootInfo, screen_bytes},
    hardware::{About, Hardware},
    manifest::{
        CELLS, CONNECTIONS, Driver, Grant, INTERPRETER, Match, PROGRAM_MEMORY, TRIAL, driver_for,
        neighbours, program,
    },
    pci::{self, Configuration},
    policy::Policy,
    switch,
};
use evolos_protocol::{
    CellInfo, CellState, FromManager, Link, MAX_CARDS, NetworkCard, ROUND, RunningModel, ToManager,
    VERSION, parts,
};
use evolos_release::LIST_FILE;
use evolos_saved::{CHOSEN_MODULE, INCLUDED_MODELS};
use own_drivers::is_own_driver;
use replacing::Replacing;
use updating::Updating;
use versions::Versions;

evolos_cell::main!(main, heap: 1 << 20);

const ENDPOINT: Rights = Rights::READ.union(Rights::WRITE);
/// Drivers give up earlier. After this, the power goes in any case.
const LONGEST_REST: Duration = Duration::from_secs(15);

struct Ports(Handle);

impl Configuration for Ports {
    fn read(&mut self, address: u32) -> u32 {
        let _ = self.0.port_write(0, 4, address | 1 << 31);
        self.0.port_read(4, 4).unwrap_or(u32::MAX)
    }

    fn write(&mut self, address: u32, value: u32) {
        let _ = self.0.port_write(0, 4, address | 1 << 31);
        let _ = self.0.port_write(4, 4, value);
    }
}

/// Registers of a device for the cell that drives it.
#[derive(Clone)]
struct Resource {
    cell: usize,
    message: FromManager,
    registers: pci::Registers,
}

#[derive(Default)]
struct Found {
    resources: Vec<Resource>,
    network_cards: Vec<NetworkCard>,
    /// All of them, with the name of their driver.
    devices: Vec<(pci::Device, Option<&'static str>)>,
    /// Their drivers will not see them.
    unusable: Vec<pci::Device>,
}

fn find_devices(pci: &mut impl Configuration) -> Found {
    let mut found = Found::default();
    let Found {
        resources,
        network_cards: cards,
        devices,
        unusable,
    } = &mut found;
    for device in pci::devices(pci) {
        let driver = driver_for(&device);
        devices.push((device, driver.map(|(cell, _)| CELLS[cell].name)));
        if device.is_network_card() && cards.len() < MAX_CARDS {
            log!("network card {:04x}:{:04x}", device.vendor, device.device);
            cards.push(NetworkCard {
                vendor: device.vendor,
                device: device.device,
                wireless: device.is_wireless(),
                has_driver: driver.is_some(),
            });
        }
        let mut add = |cell, message, registers| {
            resources.push(Resource {
                cell,
                message,
                registers,
            });
        };
        match driver {
            Some((cell, Match::Virtio(_))) => {
                let structures = pci::virtio(pci, &device);
                if structures.is_none() {
                    unusable.push(device);
                }
                for structure in structures.into_iter().flatten() {
                    let message = FromManager::Virtio {
                        part: structure.part,
                        offset: structure.offset,
                    };
                    add(cell, message, structure.registers);
                }
            }
            Some((cell, _)) => {
                if let Some(registers) = pci::registers(pci, &device) {
                    let message = FromManager::PciDevice {
                        vendor: device.vendor,
                        device: device.device,
                    };
                    add(cell, message, registers);
                } else {
                    unusable.push(device);
                }
            }
            None => {}
        }
    }
    found
}

struct Cell {
    state: CellState,
    restarts: u32,
    crashes: Policy,
    /// Restarts that the user asked for.
    requests: Policy,
    /// When to start it.
    due: Option<Duration>,
    /// The user ended it, which is no crash.
    ended_by_request: bool,
    /// Its devices need some time before the power goes.
    needs_notice: bool,
    handle: Option<Handle>,
    link: Option<Link<FromManager, ToManager>>,
}

struct Manager {
    spawner: Handle,
    hardware: Handle,
    dma: Handle,
    power: Handle,
    info: BootInfo,
    modules: BTreeMap<String, Handle>,
    /// The texts of drivers, by the number of the cell.
    programs: BTreeMap<usize, Handle>,
    resources: Vec<Resource>,
    network_cards: Vec<NetworkCard>,
    report: Hardware,
    cells: Vec<Cell>,
    /// The devices of the drivers that a model wrote, by the number of the cell.
    loans: BTreeMap<usize, own_drivers::Loan>,
    /// What to do, at this time at the latest.
    switching_off: Option<(PowerAction, Duration)>,
    versions: Versions,
    updating: Updating,
    replacing: Replacing,
}

fn main() {
    let boot_info = text(&Handle::given(first::BOOT_INFO)).expect("boot information");
    let info = BootInfo::read(&boot_info);
    let modules: BTreeMap<_, _> = info
        .modules
        .iter()
        .enumerate()
        .map(|(index, name)| (name.clone(), Handle::given(first::MODULES + index as u32)))
        .collect();
    let hardware = Handle::given(first::HARDWARE);
    let found = hardware
        .ports(0xCF8, 8)
        .map(|ports| find_devices(&mut Ports(ports)))
        .unwrap_or_default();

    let mut report = Hardware::new(found.devices, now());
    for pci::Device { vendor, device, .. } in found.unusable {
        let problem = format!("Device {vendor:04x}:{device:04x}: has no usable registers");
        log!("{problem}");
        report.problem(CELLS.len(), &problem, now());
    }

    let list = modules.get(LIST_FILE).and_then(|list| text(list).ok());
    let list = list.unwrap_or_default();
    let mut manager = Manager {
        versions: Versions::new(&info, &list),
        updating: Updating::new(&list),
        replacing: Replacing::default(),
        spawner: Handle::given(first::SPAWNER),
        hardware,
        dma: Handle::given(first::DMA),
        power: Handle::given(first::POWER),
        info,
        modules,
        programs: BTreeMap::new(),
        resources: found.resources,
        network_cards: found.network_cards,
        report,
        loans: BTreeMap::new(),
        switching_off: None,
        cells: CELLS
            .iter()
            .map(|_| Cell {
                state: CellState::Restarting,
                restarts: 0,
                crashes: Policy::CRASHES,
                requests: Policy::REQUESTS,
                due: Some(Duration::ZERO),
                ended_by_request: false,
                needs_notice: false,
                handle: None,
                link: None,
            })
            .collect(),
    };
    loop {
        manager.start_due_cells();
        manager.switch_off_if_ready();
        manager.sleep();
        for index in 0..CELLS.len() {
            manager.serve(index);
            manager.check_ending(index);
        }
        manager.update_report();
        manager.work_on_versions();
    }
}

impl Manager {
    fn sleep(&self) {
        let mut handles: Vec<&Handle> = Vec::new();
        for cell in &self.cells {
            handles.extend(cell.handle.as_ref());
            handles.extend(cell.link.as_ref().map(Link::handle));
        }
        let is_on = self.switching_off.is_none();
        let due = self.cells.iter().filter_map(|cell| cell.due);
        let due = due.filter(|_| is_on);
        let switching_off = self.switching_off.map(|(_, end)| end);
        let versions = self.versions.due().filter(|_| is_on);
        let due = due
            .chain(self.report.due())
            .chain(switching_off)
            .chain(versions)
            .min();
        let behind = self
            .cells
            .iter()
            .any(|cell| cell.link.as_ref().is_some_and(Link::is_behind));
        let mut limit = due.map(|due| due.saturating_sub(now()));
        if behind {
            let soon = Duration::from_millis(20);
            limit = Some(limit.map_or(soon, |limit| limit.min(soon)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }

    fn start_due_cells(&mut self) {
        if self.switching_off.is_some() {
            return;
        }
        let time = now();
        for index in 0..CELLS.len() {
            if self.cells[index].due.is_some_and(|due| due <= time) {
                self.cells[index].due = None;
                let mut resources = self.resources.iter();
                if !CELLS[index].is_needed(resources.any(|resource| resource.cell == index)) {
                    self.set_state(index, CellState::NotNeeded);
                    continue;
                }
                let cell = &mut self.cells[index];
                cell.crashes.started(time);
                cell.requests.started(time);
                match self.start(index) {
                    Ok(()) => self.set_state(index, CellState::Running),
                    Err(error) => {
                        log!("cannot start {}: {error:?}", CELLS[index].name);
                        let cell = &mut self.cells[index];
                        if let Some(half_ready) = cell.handle.take() {
                            let _ = half_ready.kill();
                        }
                        cell.link = None;
                        self.crashed(index);
                    }
                }
            }
        }
    }

    fn start(&mut self, index: usize) -> Result<(), Error> {
        let manifest = &CELLS[index];
        let (image, program) = self.image(index).ok_or(Error::BadArgument)?;
        let (own, other) = Handle::channel()?;
        let handle = self.spawner.spawn(Spawn {
            name: manifest.name,
            image,
            priority: manifest.priority,
            memory_limit: program.map_or(manifest.memory_limit, |_| PROGRAM_MEMORY),
            handles: [other].into(),
        })?;
        self.cells[index].handle = Some(handle);
        self.cells[index].link = Some(Link::new(own));
        for &grant in manifest.grants {
            self.grant(index, grant)?;
        }
        if let Some(driver) = program {
            self.give_program(index, driver)?;
        }
        self.connect(index)?;
        if manifest.grants.contains(&Grant::Hardware) {
            self.tell_report(index)?;
        }
        Ok(())
    }

    /// What runs in a cell, and the driver if it is a program.
    fn image(&self, index: usize) -> Option<(&Handle, Option<&'static Driver>)> {
        if let Some(own) = self.modules.get(CELLS[index].file) {
            return Some((own, None));
        }
        let driver = program(index)?;
        Some((self.modules.get(INTERPRETER)?, Some(driver)))
    }

    fn give_program(&mut self, index: usize, driver: &Driver) -> Result<(), Error> {
        let memory = match self.programs.entry(index) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(place) => place.insert(copy(driver.program.unwrap_or_default())?),
        };
        let memory = memory.duplicate(Rights::ALL)?;
        let provides = driver.provides.to_vec();
        self.give(
            index,
            FromManager::Program { provides },
            memory,
            Rights::READ,
        )
    }

    fn grant(&mut self, index: usize, grant: Grant) -> Result<(), Error> {
        match grant {
            Grant::Screen => {
                let Some((address, screen)) = self.info.screen else {
                    log!("this PC has no usable screen");
                    return Err(Error::BadArgument);
                };
                let memory = self
                    .hardware
                    .device_memory(address, screen_bytes(screen), true)?;
                self.give(index, FromManager::Screen(screen), memory, ENDPOINT)
            }
            Grant::Device(matches) => {
                if matches.contains(&Match::Ps2) {
                    // The ports between them belong to other devices.
                    let data = self.hardware.ports(0x60, 1)?;
                    self.give(index, FromManager::KeyboardData, data, ENDPOINT)?;
                    let command = self.hardware.ports(0x64, 1)?;
                    self.give(index, FromManager::KeyboardCommand, command, ENDPOINT)?;
                }
                for resource in self.resources.clone() {
                    let pci::Registers { address, bytes } = resource.registers;
                    if resource.cell != index {
                        continue;
                    }
                    match self.hardware.device_memory(address, bytes, false) {
                        Ok(registers) => {
                            self.give(index, resource.message, registers, ENDPOINT)?;
                        }
                        Err(error) => log!("no access to a device: {error:?}"),
                    }
                }
                Ok(())
            }
            Grant::Dma => {
                let authority = self.dma.duplicate(Rights::ALL)?;
                self.give(index, FromManager::Dma, authority, Rights::MANAGE)
            }
            Grant::ModelFile => {
                let cores = self.info.computer.cores;
                let mut files = [CHOSEN_MODULE].iter().chain(&INCLUDED_MODELS);
                if let Some(file) = files.find_map(|name| self.modules.get(*name)) {
                    let file = file.duplicate(Rights::ALL)?;
                    let bytes = file.size()?;
                    let message = FromManager::ModelFile { bytes, cores };
                    self.give(index, message, file, Rights::READ)
                } else if self.info.running_model.id.is_some() {
                    self.tell(index, FromManager::ModelOnStick { cores })
                } else {
                    let mut missing = self.info.missing.iter();
                    let reason = missing
                        .find(|(name, _)| INCLUDED_MODELS.contains(&name.as_str()))
                        .map_or(
                            format!("{} is not on the stick", INCLUDED_MODELS[0]),
                            |(name, reason)| format!("{name} {reason}"),
                        );
                    self.tell(index, FromManager::NoModelFile(reason))
                }
            }
            Grant::NetworkCards => {
                self.tell(index, FromManager::NetworkCards(self.network_cards.clone()))
            }
            Grant::SavedFiles => {
                self.tell(index, FromManager::SavedFiles(self.info.saved_files))?;
                let running = self.info.running_model.clone();
                self.tell(index, FromManager::RunningModel(running))?;
                self.give_window(index)
            }
            Grant::Overview => {
                self.tell(index, FromManager::Computer(self.info.computer.clone()))?;
                (0..CELLS.len())
                    .try_for_each(|other| self.tell(index, cell_message(other, &self.cells)))?;
                self.ask_to_replace(index)
            }
            Grant::Date => match self.info.date {
                Some(seconds) => self.tell(index, FromManager::Date { seconds }),
                None => Ok(()),
            },
            Grant::Updates => self.introduce_updates(index),
            Grant::Hardware | Grant::Control | Grant::Loan => Ok(()),
        }
    }

    fn update_report(&mut self) {
        let about = About {
            computer: &self.info.computer,
            model: &self.info.model,
            board: &self.info.board,
        };
        if !self.report.update(&about, now()) {
            return;
        }
        for (index, manifest) in CELLS.iter().enumerate() {
            if manifest.grants.contains(&Grant::Hardware) {
                let _ = self.tell_report(index);
            }
        }
    }

    /// Does nothing before there is one.
    fn tell_report(&mut self, index: usize) -> Result<(), Error> {
        let Some(report) = self.report.text().map(String::from) else {
            return Ok(());
        };
        let mut parts = parts(&report).peekable();
        while let Some(part) = parts.next() {
            let message = FromManager::Hardware {
                text: part.into(),
                last: parts.peek().is_none(),
            };
            self.tell(index, message)?;
        }
        self.tell(index, FromManager::Unused(None))?;
        let unused: Vec<_> = self.report.unused().cloned().collect();
        for device in unused {
            self.tell(index, FromManager::Unused(Some(device)))?;
        }
        self.tell(index, FromManager::AllUnused)
    }

    /// Creates new channels to all neighbours that run.
    fn connect(&mut self, index: usize) -> Result<(), Error> {
        let name = CELLS[index].name;
        for connection in CONNECTIONS {
            let Some(side) = connection.cells.iter().position(|&cell| cell == name) else {
                continue;
            };
            let other = CELLS
                .iter()
                .position(|cell| cell.name == connection.cells[1 - side])
                .expect("checked by a test");
            if self.cells[other].link.is_none() {
                continue;
            }
            let message = FromManager::Connect {
                service: connection.service,
                version: VERSION,
            };
            let (mine, theirs) = Handle::channel()?;
            self.give(index, message.clone(), mine, ENDPOINT)?;
            // A neighbour that is just ending gets a new channel later.
            let _ = self.give(other, message, theirs, ENDPOINT);
        }
        Ok(())
    }

    fn give(
        &mut self,
        index: usize,
        message: FromManager,
        handle: Handle,
        rights: Rights,
    ) -> Result<(), Error> {
        let result = match &mut self.cells[index].link {
            Some(link) => link.give(&message, handle, rights),
            None => Err(Error::Closed),
        };
        self.end_if_stuck(index, result)
    }

    fn tell(&mut self, index: usize, message: FromManager) -> Result<(), Error> {
        let result = match &mut self.cells[index].link {
            Some(link) => link.send(&message),
            None => Err(Error::Closed),
        };
        self.end_if_stuck(index, result)
    }

    /// A cell that does not read the messages of the manager hangs.
    fn end_if_stuck(&mut self, index: usize, result: Result<(), Error>) -> Result<(), Error> {
        if result == Err(Error::Full) {
            log!("{} does not answer", CELLS[index].name);
            if let Some(cell) = &self.cells[index].handle {
                let _ = cell.kill();
            }
        }
        result
    }

    /// Handles what a cell asks for.
    fn serve(&mut self, index: usize) {
        for _ in 0..ROUND {
            let cell = &mut self.cells[index];
            let Some(link) = &mut cell.link else {
                return;
            };
            let _ = link.flush();
            let (request, memory) = match link.receive() {
                Ok(Some(received)) => received,
                Ok(None) => return,
                Err(_) => {
                    cell.link = None;
                    return;
                }
            };
            let grants = CELLS[index].grants;
            let is_allowed = match request {
                ToManager::Attached(_)
                | ToManager::Detached { .. }
                | ToManager::Problem(_)
                | ToManager::NeedsNotice => {
                    grants.iter().any(|grant| matches!(grant, Grant::Device(_)))
                }
                ToManager::Disk { .. }
                | ToManager::DiskGone { .. }
                | ToManager::RunModel { .. }
                | ToManager::Stored(_) => grants.contains(&Grant::SavedFiles),
                ToManager::ModelFailed(_) => grants.contains(&Grant::ModelFile),
                ToManager::Update(_) => grants.contains(&Grant::Updates),
                _ => grants.contains(&Grant::Control),
            };
            if !is_allowed {
                log!("{} may not ask for {request:?}", CELLS[index].name);
                continue;
            }
            match request {
                ToManager::Attached(device) => self.report.attached(index, device, now()),
                ToManager::Detached { place } => self.device_gone(index, place),
                ToManager::Problem(problem) => self.report.problem(index, &problem, now()),
                ToManager::Disk {
                    number,
                    name,
                    about,
                } => self.report.disk(index, number, &name, &about, now()),
                ToManager::Stored(is_done) => self.stored(is_done),
                ToManager::Update(answer) => self.update_answer(answer),
                ToManager::DiskGone { number } => self.report.disk_gone(index, number, now()),
                ToManager::NeedsNotice => {
                    self.cells[index].needs_notice = true;
                    if self.switching_off.is_some() {
                        let _ = self.tell(index, FromManager::SwitchOff);
                    }
                }
                ToManager::Replace => self.take_over(),
                ToManager::ShutDown => self.switch_off(PowerAction::Shutdown),
                ToManager::Restart => self.switch_off(PowerAction::Reboot),
                ToManager::EndCell(target) => self.end_cell(target.into()),
                ToManager::TryDriver { place } => self.run_driver(TRIAL, place, memory),
                ToManager::EndDriver => self.end_driver(TRIAL),
                ToManager::RunDriver { number, place } => {
                    if let Some(index) = own_drivers::kept(number) {
                        self.run_driver(index, place, memory);
                    }
                }
                ToManager::StopDriver { number } => {
                    if let Some(index) = own_drivers::kept(number) {
                        self.end_driver(index);
                    }
                }
                ToManager::RunModel { id } => {
                    if let Some(next) = switch::wanted(&self.info.running_model, id) {
                        self.run_model(next);
                    }
                }
                ToManager::ModelFailed(problem) => {
                    if let Some(next) = switch::instead(&self.info.running_model, problem) {
                        self.run_model(next);
                    }
                }
            }
        }
    }

    fn end_cell(&mut self, target: usize) {
        let Some(cell) = self.cells.get_mut(target) else {
            return;
        };
        if let Some(handle) = &cell.handle {
            cell.ended_by_request = true;
            let _ = handle.kill();
        } else if cell.state != CellState::Restarting && !is_own_driver(target) {
            let asked = cell.requests.ended(now()).again;
            cell.due = Some(cell.due.map_or(asked, |due| due.min(asked)));
            self.set_state(target, CellState::Restarting);
        }
    }

    /// The cell with the model starts again and reads the other file from the
    /// stick. All others go on.
    fn run_model(&mut self, model: RunningModel) {
        match model.id.as_deref() {
            None | Some("") => log!("the model that came with EvolOS takes over"),
            Some(id) => log!("{id} takes over"),
        }
        self.info.running_model = model.clone();
        // The memory of a file that the boot loader read has to be free first.
        for name in [CHOSEN_MODULE].iter().chain(&INCLUDED_MODELS) {
            self.modules.remove(*name);
        }
        for (index, manifest) in CELLS.iter().enumerate() {
            if manifest.grants.contains(&Grant::SavedFiles) {
                let _ = self.tell(index, FromManager::RunningModel(model.clone()));
            }
            if manifest.grants.contains(&Grant::ModelFile) {
                // How often the last model crashed says nothing about this one.
                self.cells[index].crashes = Policy::CRASHES;
                if self.cells[index].state == CellState::Restarting {
                    self.cells[index].due = Some(now());
                }
                self.end_cell(index);
            }
        }
    }

    fn switch_off(&mut self, action: PowerAction) {
        if self.switching_off.is_some() {
            return;
        }
        self.switching_off = Some((action, now() + LONGEST_REST));
        for index in 0..CELLS.len() {
            if self.cells[index].needs_notice {
                let _ = self.tell(index, FromManager::SwitchOff);
            }
        }
    }

    fn switch_off_if_ready(&mut self) {
        let mut cells = self.cells.iter();
        let is_busy = cells.any(|cell| cell.needs_notice && cell.handle.is_some());
        let is_ready = |end| !is_busy || now() >= end;
        let Some((action, _)) = self.switching_off.take_if(|(_, end)| is_ready(*end)) else {
            return;
        };
        if let Err(error) = self.power.power(action) {
            log!("cannot switch off: {error:?}");
        }
    }

    fn check_ending(&mut self, index: usize) {
        let cell = &mut self.cells[index];
        let Some(handle) = &cell.handle else {
            return;
        };
        let Ok(Some(ending)) = handle.ending() else {
            return;
        };
        cell.handle = None;
        cell.link = None;
        cell.needs_notice = false;
        self.report.forget(index, now());
        if is_own_driver(index) {
            let is_fine = cell.ended_by_request || ending == ExitReason::Exited(0);
            let state = if is_fine || index == TRIAL {
                CellState::NotNeeded
            } else {
                CellState::Failed
            };
            return self.driver_ended(index, state);
        }
        if core::mem::take(&mut cell.ended_by_request) {
            cell.restarts += 1;
            cell.due = Some(cell.requests.ended(now()).again);
            self.set_state(index, CellState::Restarting);
        } else if ending == ExitReason::Exited(0) {
            self.set_state(index, CellState::NotNeeded);
        } else {
            self.crashed(index);
        }
    }

    fn crashed(&mut self, index: usize) {
        let manifest = &CELLS[index];
        let known = self.image(index).is_some();
        let cell = &mut self.cells[index];
        let next = cell.crashes.ended(now());
        if manifest.essential && (next.too_often || !known) {
            panic!("the cell {} does not work", manifest.name);
        }
        cell.due = known.then_some(next.again);
        if next.too_often || !known {
            log!("{} does not work", manifest.name);
            self.set_state(index, CellState::Failed);
        } else {
            cell.restarts += 1;
            self.set_state(index, CellState::Restarting);
        }
    }

    fn set_state(&mut self, index: usize, state: CellState) {
        self.cells[index].state = state;
        for (other, manifest) in CELLS.iter().enumerate() {
            if manifest.grants.contains(&Grant::Overview) {
                let _ = self.tell(other, cell_message(index, &self.cells));
            }
        }
    }
}

/// The text in memory that can be given to a cell.
fn copy(text: &str) -> Result<Handle, Error> {
    let memory = Handle::memory(text.len() as u64)?;
    let place = memory.map(true)?;
    // SAFETY: New memory with room for the text. Nobody else has it yet.
    unsafe { place.copy_from_nonoverlapping(text.as_ptr(), text.len()) }
    Ok(memory)
}

fn cell_message(index: usize, cells: &[Cell]) -> FromManager {
    let manifest = &CELLS[index];
    let join = |parts: Vec<&str>| {
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join(", ")
        }
    };
    let grants = manifest.grants.iter().map(|grant| grant.description());
    FromManager::Cell {
        index: index as u8,
        cell: CellInfo {
            name: manifest.name.into(),
            state: cells[index].state,
            restarts: cells[index].restarts,
            rights: join(grants.collect()),
            talks_to: join(neighbours(manifest.name).collect()),
        },
    }
}
