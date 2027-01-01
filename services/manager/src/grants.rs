//! Gives a cell that starts what its manifest grants, and nothing else.

use alloc::{
    collections::{BTreeSet, btree_map::Entry},
    format,
    vec::Vec,
};
use evolos_cell::{
    Handle,
    api::{Error, Rights},
    log,
};
use evolos_manager::{
    boot_info::{SCREEN_IN_MEMORY, screen_bytes},
    manifest::{CELLS, Driver, Grant, Match},
    pci,
};
use evolos_protocol::FromManager;
use evolos_random::Seeds;
use evolos_saved::{CHOSEN_MODULE, INCLUDED_MODELS};

use crate::{ENDPOINT, Manager};

impl Manager {
    pub fn give_program(&mut self, index: usize, driver: &Driver) -> Result<(), Error> {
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

    pub fn grant(&mut self, index: usize, grant: Grant) -> Result<(), Error> {
        match grant {
            Grant::Screen => {
                let (screen, memory) = if let Some((address, screen)) = self.info.screen {
                    let bytes = screen_bytes(screen);
                    (screen, self.hardware.device_memory(address, bytes, true)?)
                } else {
                    log!("no screen, drawing into memory");
                    let bytes = screen_bytes(SCREEN_IN_MEMORY);
                    (SCREEN_IN_MEMORY, Handle::memory(bytes)?)
                };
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
                let own = self.resources.iter().filter(|known| known.cell == index);
                let devices: BTreeSet<u16> = own.map(|known| known.device).collect();
                self.give_memory_for(index, &Vec::from_iter(devices))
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
                            format!("{} is missing", INCLUDED_MODELS[0]),
                            |(name, reason)| format!("{name} {reason}"),
                        );
                    self.tell(index, FromManager::NoModelFile(reason))
                }
            }
            Grant::DeviceFiles(names) => {
                for name in names {
                    // The driver says which one it misses.
                    let Some(file) = self.modules.get(*name) else {
                        continue;
                    };
                    let file = file.duplicate(Rights::ALL)?;
                    let name = (*name).into();
                    self.give(index, FromManager::DeviceFile { name }, file, Rights::READ)?;
                }
                Ok(())
            }
            Grant::NetworkCards => {
                self.tell(index, FromManager::NetworkCards(self.network_cards.clone()))
            }
            Grant::SavedFiles => {
                // Before it reads anything. The version before may need the same.
                let is_on_trial = self.versions.trial.is_some();
                self.tell(index, FromManager::Trial(is_on_trial))?;
                self.tell_saved_files(index)?;
                self.give_window(index)
            }
            Grant::Install => self.tell_saved_files(index),
            Grant::Overview => {
                self.tell(index, FromManager::Computer(self.info.computer.clone()))?;
                (0..CELLS.len())
                    .try_for_each(|other| self.tell(index, self.cell_message(other)))?;
                self.tell_sizes(index)?;
                self.ask_to_replace(index)
            }
            Grant::Date => match self.info.date {
                Some(seconds) => self.tell(index, FromManager::Date { seconds }),
                None => Ok(()),
            },
            Grant::Random => {
                let seed = self.seeds.as_mut().map(Seeds::another);
                self.tell(index, FromManager::Random(seed))
            }
            Grant::Updates => self.introduce_updates(index),
            Grant::Remote => self.tell(index, FromManager::Computer(self.info.computer.clone())),
            Grant::Hardware | Grant::Control | Grant::Loan => Ok(()),
        }
    }

    /// Lets the cell take memory for these devices. They reach nothing else if
    /// this PC can limit them.
    pub fn give_memory_for(&mut self, index: usize, devices: &[u16]) -> Result<(), Error> {
        let authority = match self.info.limits_devices {
            true => self.dma.dma_for(devices)?,
            false => self.dma.duplicate(Rights::ALL)?,
        };
        self.give(index, FromManager::Dma, authority, Rights::MANAGE)
    }

    fn tell_saved_files(&mut self, index: usize) -> Result<(), Error> {
        self.tell(index, FromManager::SavedFiles(self.info.saved_files))?;
        let running = self.info.running_model.clone();
        self.tell(index, FromManager::RunningModel(running))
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
