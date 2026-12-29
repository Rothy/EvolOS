//! Starts drivers that a model wrote. The cell of each gets the program and one
//! device on loan, the one on trial also a way to the workshop.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{
    Handle, Spawn,
    api::{Error, PAGE, Rights},
    log, now, wait,
};
use evolos_manager::{
    manifest::{CELLS, KEPT, TRIAL},
    pci::{
        self, Registers,
        lending::{Lendable, choose_card},
    },
};
use evolos_protocol::{CellState, DRIVER_CELLS, FromManager, Link, MAX_SOURCE, Service, VERSION};

use crate::{ENDPOINT, Manager, Ports};

/// The device on loan: who lends it and its place there. For USB it is the cell
/// of its controller, for PCI the manager.
pub type Loan = (usize, Vec<u8>);

const MANAGER: usize = CELLS.len();
/// Source: PCI Express Base Specification, function level reset.
const RESET: Duration = Duration::from_millis(100);
/// Source: PCI Power Management Specification, from D3 to D0.
const WAKING: Duration = Duration::from_millis(10);

pub fn network() -> usize {
    let mut cells = CELLS.iter();
    let place = cells.position(|cell| cell.name == "network");
    place.expect("part of EvolOS")
}

fn pause(time: Duration) {
    if !time.is_zero() {
        let _ = wait(&[], Some(time));
    }
}

/// The cell that the chat means by this number.
pub fn kept(number: u8) -> Option<usize> {
    let number = usize::from(number);
    (number < DRIVER_CELLS.len()).then_some(KEPT + number)
}

impl Manager {
    /// A person read this program and agreed. The last one in this cell and the
    /// last one with this device end in any case.
    pub fn run_driver(&mut self, index: usize, place: Vec<u8>, program: Option<Handle>) {
        self.end_driver(index);
        let mut loans = self.loans.iter();
        if let Some((&other, _)) = loans.find(|(_, (_, lent))| *lent == place) {
            self.end_driver(other);
        }
        if self.switching_off.is_some() {
            return;
        }
        if self.owner(&place).is_none() {
            // Told in any case, because the chat waits for an answer.
            return self.set_state(index, CellState::NotNeeded);
        }
        if let Err(error) = self.start_driver(index, place, program) {
            log!("cannot start {}: {error:?}", CELLS[index].name);
            self.end_driver(index);
            if index != TRIAL {
                self.set_state(index, CellState::Failed);
            }
        }
    }

    fn start_driver(
        &mut self,
        index: usize,
        place: Vec<u8>,
        program: Option<Handle>,
    ) -> Result<(), Error> {
        let program = program.ok_or(Error::BadArgument)?;
        let owner = self.owner(&place).ok_or(Error::BadArgument)?;
        let is_too_long = program.size()? > MAX_SOURCE as u64;
        let interpreter = self.modules.get(CELLS[index].file);
        let image = interpreter.filter(|_| !is_too_long);
        let image = image.ok_or(Error::BadArgument)?;
        let (own, other) = Handle::channel()?;
        let cell = self.spawner.spawn(Spawn {
            name: CELLS[index].name,
            image,
            priority: CELLS[index].priority,
            memory_limit: CELLS[index].memory_limit,
            handles: [other].into(),
        })?;
        self.cells[index].handle = Some(cell);
        self.cells[index].link = Some(Link::new(own));
        self.connect(index)?;
        // From here on it has to come back, whatever happens.
        self.loans.insert(index, (owner, place.clone()));
        // A keyboard could press the keys that agree, so nothing else is possible.
        let mut provides = Vec::new();
        if owner == MANAGER {
            let device = self.lend_pci(index, &place)?;
            if device.is_network_card() && !device.is_wireless() {
                provides.push(Service::Frames);
                if index != TRIAL {
                    self.offer_card(index, &device);
                }
            }
        } else {
            let (device, driver) = Handle::channel()?;
            self.give(owner, FromManager::Lend { place }, device, ENDPOINT)?;
            let connect = FromManager::Connect {
                service: Service::Usb,
                version: VERSION,
            };
            self.give(index, connect, driver, ENDPOINT)?;
        }
        self.give(
            index,
            FromManager::Program { provides },
            program,
            Rights::READ,
        )?;
        self.set_state(index, CellState::Running);
        Ok(())
    }

    fn owner(&self, place: &[u8]) -> Option<usize> {
        let mut pci = self.lendable.iter();
        if pci.any(|known| known.place() == *place) {
            return Some(MANAGER);
        }
        self.report.owner(place)
    }

    fn lend_pci(&mut self, index: usize, place: &[u8]) -> Result<pci::Device, Error> {
        let mut all = self.lendable.iter();
        let device = all.find(|known| known.place() == *place);
        let device: Lendable = device.cloned().ok_or(Error::BadArgument)?;
        let mut pci = Ports(self.hardware.ports(0xCF8, 8)?);
        pause(self.is_reset.saturating_sub(now()));
        if device.wake(&mut pci) {
            pause(WAKING);
        }
        // It may still do what the firmware wanted.
        if device.take_back(&mut pci) {
            pause(RESET);
        }
        let Registers { address, bytes } = device.registers;
        let start = if device.are_ports { 0 } else { address % PAGE };
        let registers = if device.are_ports {
            self.hardware.ports(address as u16, bytes as u16)?
        } else {
            let pages = (start + bytes).next_multiple_of(PAGE);
            self.hardware.device_memory(address - start, pages, false)?
        };
        // Before the device reaches memory at all.
        self.give_memory_for(index, &[device.number()])?;
        device.switch_on(&mut pci);
        let about = FromManager::LentDevice {
            vendor: device.device.vendor,
            device: device.device.device,
            range: device.range(!self.info.limits_devices),
            start: start as u16,
        };
        self.give(index, about, registers, ENDPOINT)?;
        Ok(device.device)
    }

    /// The person keeps the driver, so the network may use its card. It works
    /// without the network as well.
    fn offer_card(&mut self, index: usize, device: &pci::Device) {
        if let Some(card) = choose_card(&mut self.network_cards, device) {
            self.own_cards.insert(index, card);
            self.tell_cards();
            let _ = self.introduce(index, network(), Service::Frames);
        }
    }

    fn tell_cards(&mut self) {
        let cards = FromManager::NetworkCards(self.network_cards.clone());
        let _ = self.tell(network(), cards);
    }

    fn take_back(&mut self, index: usize) {
        let Some((_, place)) = self.loans.remove(&index) else {
            return;
        };
        if let Some(card) = self.own_cards.remove(&index) {
            self.network_cards[card].has_driver = false;
            self.tell_cards();
        }
        let mut all = self.lendable.iter();
        let device = all.find(|known| known.place() == *place);
        if let (Some(device), Ok(ports)) = (device, self.hardware.ports(0xCF8, 8))
            && device.take_back(&mut Ports(ports))
        {
            self.is_reset = now() + RESET;
        }
    }

    pub fn end_driver(&mut self, index: usize) {
        self.take_back(index);
        self.cells[index].link = None;
        if let Some(cell) = self.cells[index].handle.take() {
            let _ = cell.kill();
        }
        self.driver_ended(index, CellState::NotNeeded);
    }

    pub fn driver_ended(&mut self, index: usize, state: CellState) {
        self.take_back(index);
        self.cells[index].due = None;
        self.cells[index].ended_by_request = false;
        if self.cells[index].state != state {
            self.set_state(index, state);
        }
    }

    /// The driver has to go with its device.
    pub fn device_gone(&mut self, owner: usize, place: Vec<u8>) {
        self.report.detached(owner, &place, now());
        let loan = (owner, place);
        let mut loans = self.loans.iter();
        if let Some((&index, _)) = loans.find(|(_, other)| **other == loan) {
            self.end_driver(index);
        }
    }
}
