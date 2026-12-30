//! The first cell. It alone receives the authority over the PC, starts all
//! others with a part of it and starts them again when they crash.
#![no_std]
#![no_main]

extern crate alloc;

mod answers;
mod cameras;
mod grants;
mod inner_disks;
mod listed_drivers;
mod own_drivers;
mod remote;
mod replacing;
mod updating;
mod versions;
mod views;

use alloc::{
    collections::BTreeMap,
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
    boot_info::BootInfo,
    hardware::{About, Hardware, pci_kind},
    health::Health,
    manifest::{
        CELLS, CONNECTIONS, Driver, Grant, INSTALLER, INTERPRETER, Match, PROGRAM_MEMORY, TRIAL,
        driver_for, may_restart, neighbours, program,
    },
    pci::{self, Configuration, lending::Lendable},
    policy::Policy,
    switch,
};
use evolos_protocol::{
    CellInfo, CellState, ChosenDisk, FromManager, Link, MAX_CARDS, NetworkCard, ROUND,
    RunningModel, Service, ToManager, VERSION, parts,
};
use evolos_random::Seeds;
use evolos_release::LIST_FILE;
use evolos_saved::{CHOSEN_MODULE, INCLUDED_MODELS};
use listed_drivers::ListedDrivers;
use replacing::Replacing;
use updating::Updating;
use versions::Versions;
use views::is_view;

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
    /// Bus, device and function.
    device: u16,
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
    lendable: Vec<Lendable>,
}

/// `picture` is where the memory of the screen begins.
fn find_devices(pci: &mut impl Configuration, picture: Option<u64>) -> Found {
    let mut found = Found::default();
    let Found {
        resources,
        network_cards: cards,
        devices,
        unusable,
        lendable,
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
        let number = (device.address >> 8) as u16;
        let mut add = |cell, message, registers| {
            resources.push(Resource {
                cell,
                device: number,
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
                        vendor: device.vendor,
                        device: device.device,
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
    let all: Vec<_> = devices.iter().map(|(device, _)| *device).collect();
    let waiting = devices.iter().filter(|(_, driver)| driver.is_none());
    let waiting = waiting.map(|(device, _)| *device);
    *lendable = pci::lending::lendable(pci, &all, waiting, picture);
    found
}

struct Cell {
    state: CellState,
    restarts: u32,
    crashes: Policy,
    /// Restarts that the user asked for.
    requests: Policy,
    /// Whether it hangs. Only for cells without which nobody can use the PC.
    health: Health,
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
    /// `None` if only the processor can help.
    seeds: Option<Seeds>,
    modules: BTreeMap<String, Handle>,
    /// The texts of drivers, by the number of the cell.
    programs: BTreeMap<usize, Handle>,
    resources: Vec<Resource>,
    network_cards: Vec<NetworkCard>,
    report: Hardware,
    cells: Vec<Cell>,
    /// The devices of the drivers that a model wrote, by the number of the cell.
    loans: BTreeMap<usize, own_drivers::Loan>,
    /// Those of them that serve the network, each with the place of its card
    /// among the network cards.
    own_cards: BTreeMap<usize, usize>,
    /// PCI devices for such drivers.
    lendable: Vec<Lendable>,
    /// When the last PCI device that came back is reset.
    is_reset: Duration,
    /// Name and size of the disk inside the PC that EvolOS started from.
    start_disk: Option<(String, u64)>,
    /// What to do, at this time at the latest.
    switching_off: Option<(PowerAction, Duration)>,
    versions: Versions,
    updating: Updating,
    listed: ListedDrivers,
    replacing: Replacing,
    /// For the installer, as soon as nobody writes a version any more.
    chosen_disk: Option<ChosenDisk>,
}

fn main() {
    let boot_info = text(&Handle::given(first::BOOT_INFO)).expect("boot information");
    let info = BootInfo::read(&boot_info);
    let seeds = info.random.seeds(evolos_cell::random());
    if seeds.is_some() {
        log!("random numbers come from the firmware");
    }
    let modules: BTreeMap<_, _> = info
        .modules
        .iter()
        .enumerate()
        .map(|(index, name)| (name.clone(), Handle::given(first::MODULES + index as u32)))
        .collect();
    let hardware = Handle::given(first::HARDWARE);
    let picture = info.screen.map(|(address, _)| address);
    let found = hardware
        .ports(0xCF8, 8)
        .map(|ports| find_devices(&mut Ports(ports), picture))
        .unwrap_or_default();

    let mut report = Hardware::new(found.devices, now());
    for pci::Device { vendor, device, .. } in found.unusable {
        let problem = format!("Device {vendor:04x}:{device:04x}: has no usable registers");
        log!("{problem}");
        report.problem(CELLS.len(), &problem, now());
    }
    let offered = found.lendable.iter();
    let offered =
        offered.map(|known| known.about(pci_kind(known.device.class), !info.limits_devices));
    report.offer(offered.collect());

    let list = modules.get(LIST_FILE).and_then(|list| text(list).ok());
    let list = list.unwrap_or_default();
    let mut manager = Manager {
        versions: Versions::new(&info, &list),
        updating: Updating::new(&list),
        listed: ListedDrivers::default(),
        replacing: Replacing::default(),
        spawner: Handle::given(first::SPAWNER),
        hardware,
        dma: Handle::given(first::DMA),
        power: Handle::given(first::POWER),
        info,
        seeds,
        modules,
        programs: BTreeMap::new(),
        resources: found.resources,
        network_cards: found.network_cards,
        report,
        loans: BTreeMap::new(),
        own_cards: BTreeMap::new(),
        lendable: found.lendable,
        is_reset: Duration::ZERO,
        start_disk: None,
        chosen_disk: None,
        switching_off: None,
        cells: CELLS
            .iter()
            .map(|_| Cell {
                state: CellState::Restarting,
                restarts: 0,
                crashes: Policy::CRASHES,
                requests: Policy::REQUESTS,
                health: Health::default(),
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
        // Before it sleeps: nothing else may tell it that a cell runs again.
        manager.work_on_versions();
        manager.install_if_ready();
        manager.switch_off_if_ready();
        manager.sleep();
        for index in 0..CELLS.len() {
            manager.serve(index);
            manager.check_ending(index);
            manager.check_health(index);
        }
        manager.update_report();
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
        let health = self.cells.iter().filter_map(|cell| cell.health.due());
        let due = due
            .chain(health.filter(|_| is_on))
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
                cell.ended_by_request = false;
                match self.start(index) {
                    Ok(()) => {
                        if CELLS[index].essential {
                            self.cells[index].health.started(now());
                        }
                        self.set_state(index, CellState::Running);
                    }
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

    fn update_report(&mut self) {
        let about = About {
            computer: &self.info.computer,
            model: &self.info.model,
            board: &self.info.board,
            devices: &self.info.devices(),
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
            self.introduce(index, other, connection.service)?;
        }
        if index == own_drivers::network() {
            for card in self.own_cards.keys().copied().collect::<Vec<_>>() {
                self.introduce(index, card, Service::Frames)?;
            }
        }
        Ok(())
    }

    /// Creates a new channel between two cells, if the other one runs.
    fn introduce(&mut self, index: usize, other: usize, service: Service) -> Result<(), Error> {
        if self.cells[other].link.is_none() {
            return Ok(());
        }
        let message = FromManager::Connect {
            service,
            version: VERSION,
        };
        let (mine, theirs) = Handle::channel()?;
        self.give(index, message.clone(), mine, ENDPOINT)?;
        // A neighbour that is just ending gets a new channel later.
        let _ = self.give(other, message, theirs, ENDPOINT);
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
        if result == Err(Error::Full) && CELLS[index].essential {
            // As a crash, the sixth one in a row would stop the PC.
            self.misses_a_message(index);
        } else if result == Err(Error::Full) {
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
                | ToManager::OpenStart(_)
                | ToManager::RunModel { .. }
                | ToManager::Stored(_) => grants.contains(&Grant::SavedFiles),
                ToManager::ModelFailed(_) => grants.contains(&Grant::ModelFile),
                ToManager::Update(_) => grants.contains(&Grant::Updates),
                ToManager::Alive(_) => CELLS[index].essential,
                ToManager::Restart => may_restart(grants),
                ToManager::OpenRemote | ToManager::CloseRemote => grants.contains(&Grant::Remote),
                ToManager::StopRemote => grants.contains(&Grant::Screen),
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
                ToManager::Alive(number) => self.answered(index, number),
                ToManager::Replace => self.take_over(),
                ToManager::Driver(wish) => self.driver_wish(wish),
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
                ToManager::OpenView { place, kind } => self.open_view(place, kind, memory),
                ToManager::OpenCamera { place, device } => {
                    self.open_camera(place, device, memory);
                }
                ToManager::CloseView { place } => self.close_view(place),
                ToManager::Install(chosen) => self.install(chosen),
                ToManager::OpenStart(chosen) => self.open_start(chosen),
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
                ToManager::OpenRemote => self.open_remote(),
                ToManager::CloseRemote => self.close_remote(),
                ToManager::StopRemote => self.stop_remote(),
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
        } else if cell.state != CellState::Restarting
            && !CELLS[target].is_for_a_person()
            && !is_view(target)
        {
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
        cell.health.ended();
        self.report.forget(index, now());
        self.end_views_of(index);
        self.end_remote_of(index);
        if CELLS[index].grants.contains(&Grant::Updates) {
            self.driver_lost();
        }
        if is_view(index) {
            return self.view_ended(index, ending);
        }
        let cell = &mut self.cells[index];
        if CELLS[index].is_for_a_person() {
            let is_fine = cell.ended_by_request || ending == ExitReason::Exited(0);
            let state = if is_fine || index == TRIAL {
                CellState::NotNeeded
            } else {
                CellState::Failed
            };
            self.driver_ended(index, state);
            if index == INSTALLER {
                self.go_on_after_installation();
            }
            return;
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
                let _ = self.tell(other, self.cell_message(index));
            }
        }
    }

    fn cell_message(&self, index: usize) -> FromManager {
        let manifest = &CELLS[index];
        let join = |parts: Vec<&str>| {
            if parts.is_empty() {
                "none".to_string()
            } else {
                parts.join(", ")
            }
        };
        let limits_devices = self.info.limits_devices;
        let grants = manifest.grants.iter();
        let rights = grants.map(|grant| grant.description(limits_devices));
        FromManager::Cell {
            index: index as u8,
            cell: CellInfo {
                name: manifest.name.into(),
                state: self.cells[index].state,
                restarts: self.cells[index].restarts,
                rights: join(rights.collect()),
                talks_to: join(neighbours(manifest.name).collect()),
            },
        }
    }
}
