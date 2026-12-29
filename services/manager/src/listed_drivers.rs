//! Drivers from the signed list: the chat asks, the cell `updates` loads, and
//! this file gives the chat what is fine.

use alloc::vec;
use core::ptr::NonNull;
use evolos_cell::{
    Handle,
    api::{Error, Rights},
    log,
};
use evolos_manager::{
    driver_offer::{DriverOffer, describe},
    manifest::{CELLS, Grant},
    offer::trusted,
};
use evolos_protocol::{
    DriverNews, DriverProblem, DriverWish, FromManager, MAX_SOURCE, UpdateOrder,
};
use evolos_release::{MAX_LIST, MAX_PROGRAM};

use crate::Manager;

#[derive(Default)]
pub struct ListedDrivers {
    offer: DriverOffer,
    /// The last program that was fine. The chat can only read it. It is always
    /// the same memory, because a cell cannot map new memory without end.
    program: Option<(Handle, NonNull<u8>)>,
}

impl ListedDrivers {
    fn put(&mut self, program: &[u8]) -> Result<Handle, Error> {
        if self.program.is_none() {
            let memory = Handle::memory(MAX_SOURCE as u64)?;
            let place = memory.map(true)?;
            let place = NonNull::new(place).ok_or(Error::BadArgument)?;
            self.program = Some((memory, place));
        }
        let (memory, place) = self.program.as_ref().ok_or(Error::BadArgument)?;
        let mut data = vec![0; MAX_SOURCE];
        let start = data.get_mut(..program.len()).ok_or(Error::BadArgument)?;
        start.copy_from_slice(program);
        // SAFETY: The memory has this size, and only this function writes it.
        unsafe { place.copy_from_nonoverlapping(NonNull::from(&data[0]), data.len()) }
        memory.duplicate(Rights::ALL)
    }
}

impl Manager {
    pub fn driver_wish(&mut self, wish: DriverWish) {
        let order = match trusted().is_empty() {
            true => Err(DriverProblem::Signature),
            false => self.listed.offer.wish(wish),
        };
        match order {
            Ok(order) => {
                let mut cells = CELLS.iter();
                let updates = cells.position(|cell| cell.grants.contains(&Grant::Updates));
                let order = FromManager::Update(order);
                if updates.is_none_or(|index| self.tell(index, order).is_err()) {
                    self.driver_lost();
                }
            }
            Err(problem) => self.tell_driver_news(DriverNews::Failed(problem), None),
        }
    }

    /// The cell `updates` ended, and with it what it did for the chat.
    pub fn driver_lost(&mut self) {
        if let Some(news) = self.listed.offer.lost() {
            self.tell_driver_news(news, None);
        }
    }

    pub fn driver_fetched(&mut self, result: Result<u32, DriverProblem>) {
        const LONGEST: usize = if MAX_LIST > MAX_PROGRAM as usize {
            MAX_LIST
        } else {
            MAX_PROGRAM as usize
        };
        let data = result.map(|bytes| {
            let bytes = (bytes as usize).min(LONGEST);
            self.updating.received(bytes).unwrap_or_default()
        });
        if data.is_ok() {
            self.tell_updates(UpdateOrder::DriverTaken);
        }
        // The list has only drivers for USB.
        let devices = self.report.unused().filter(|device| device.pci.is_none());
        let devices = devices.map(|device| (device.vendor, device.product));
        let answer = data.as_deref().map_err(|problem| *problem);
        for news in self.listed.offer.fetched(answer, &trusted(), devices) {
            let program = match (&news, answer) {
                (DriverNews::Loaded { .. }, Ok(program)) => match self.listed.put(program) {
                    Ok(memory) => Some(memory),
                    Err(error) => {
                        log!("no memory for a driver from the list: {error:?}");
                        let failed = DriverNews::Failed(DriverProblem::Busy);
                        return self.tell_driver_news(failed, None);
                    }
                },
                _ => None,
            };
            self.tell_driver_news(news, program);
        }
    }

    fn tell_driver_news(&mut self, news: DriverNews, program: Option<Handle>) {
        log!("{}", describe(&news));
        let mut cells = CELLS.iter();
        let chat = cells.position(|cell| cell.grants.contains(&Grant::Control));
        let Some(chat) = chat else {
            return;
        };
        let message = FromManager::Driver(news);
        // Without the chat nobody waits for it.
        let _ = match program {
            Some(program) => self.give(chat, message, program, Rights::READ),
            None => self.tell(chat, message),
        };
    }
}
