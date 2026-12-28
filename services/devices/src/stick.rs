//! Keeps the list on the stick the same as the one here. The storage writes it
//! and does not read it.

use alloc::vec::Vec;
use evolos_protocol::{DeviceListRequest, MAX_TEXT};
use evolos_saved::DEVICES;
use evolos_unit::Unreadable;

use crate::{devices::Devices, saved::SavedList};

#[derive(Default)]
pub struct OnStick {
    /// The list that is still arriving.
    parts: Vec<u8>,
    /// What the storage has or is getting. `None` until it has said what is on
    /// the stick, and forever if that cannot be read. Then nothing is saved.
    list: Option<Vec<u8>>,
    /// How much of it was sent. `None` if there is nothing to send.
    sent: Option<usize>,
    /// The devices here come from a stick already.
    is_loaded: bool,
    may_differ: bool,
}

impl OnStick {
    /// A new storage says first what is on the stick.
    pub fn storage_connected(&mut self) {
        self.parts.clear();
        self.list = None;
        self.sent = None;
    }

    /// Takes a part of the list from the stick. Returns whether these are new
    /// devices.
    pub fn receive(
        &mut self,
        data: &[u8],
        last: bool,
        devices: &mut Devices,
    ) -> Result<bool, Unreadable> {
        if self.parts.len() + data.len() > DEVICES.most {
            self.parts.clear();
            return Err(Unreadable);
        }
        self.parts.extend(data);
        if !last {
            return Ok(false);
        }
        let list = core::mem::take(&mut self.parts);
        if self.is_loaded {
            // Only the storage has started again, so the list here is newer.
            SavedList::read(&list)?;
            self.list = Some(list);
            self.may_differ = true;
            return Ok(false);
        }
        devices.load(&list)?;
        self.is_loaded = true;
        self.list = Some(devices.save());
        Ok(true)
    }

    /// Something may be different from what is on the stick.
    pub fn changed(&mut self) {
        self.may_differ = true;
    }

    /// The next message to the storage, so that a long list never has to wait
    /// in a channel. A list is sent to its end before the next one begins.
    pub fn next_request(&mut self, devices: &Devices) -> Option<DeviceListRequest> {
        let list = self.list.as_mut()?;
        if self.sent.is_none() && core::mem::take(&mut self.may_differ) {
            let new = devices.save();
            if *list != new {
                *list = new;
                self.sent = Some(0);
            }
        }
        let start = self.sent?;
        let end = list.len().min(start + MAX_TEXT);
        let last = end == list.len();
        self.sent = (!last).then_some(end);
        let data = list[start..end].into();
        Some(DeviceListRequest::Save { data, last })
    }
}
