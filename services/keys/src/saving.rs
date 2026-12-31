//! Puts passwords of Wi-Fi networks into the file. The storage swaps the files,
//! and the old one counts until it says that the new one is there.

#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use evolos_protocol::{
    KeepProblem, Keeping, KeyFileRequest, KeysState, MAX_NETWORK_NAME, MAX_NETWORKS, MAX_TEXT,
    MAX_WIFI_PASSWORD, MIN_PASSPHRASE,
};
use evolos_saved::checksum;

use crate::{
    entries::{Joins, Network, has, networks},
    kdbx::{
        Locked, Memory,
        write::{new_file, with_network},
    },
    keys::{Keys, Output},
};

#[derive(Default)]
pub struct Saving {
    pub(crate) waiting: Vec<Network>,
    /// The new file, while the storage works on it.
    file: Option<Vec<u8>>,
    /// The storage is another one now, so no answer comes any more. The file
    /// may be there nevertheless.
    is_doubtful: bool,
    keeping: Keeping,
}

impl Saving {
    pub fn storage_lost(&mut self) {
        self.is_doubtful = self.file.is_some();
    }

    /// Whether the storage has the new file. Ends an attempt without an answer.
    pub fn is_done(&mut self, file: &[u8]) -> bool {
        if self.file.as_deref() == Some(file) {
            return true;
        }
        if core::mem::take(&mut self.is_doubtful) {
            self.file = None;
        }
        false
    }

    pub fn is_running(&self) -> bool {
        self.file.is_some()
    }

    pub fn locked(&mut self) {
        self.keeping = match self.waiting.is_empty() {
            true => Keeping::Nothing,
            false => Keeping::Waiting,
        };
    }

    pub fn told(&self) -> Keeping {
        match self.file {
            Some(_) => Keeping::Saving,
            None => self.keeping,
        }
    }
}

impl<M: Memory> Keys<M> {
    pub(crate) fn keep(&mut self, new: Network) {
        let is_network = (1..=MAX_NETWORK_NAME).contains(&new.name.len())
            && (1..=MAX_WIFI_PASSWORD).contains(&new.password.len());
        if !is_network {
            return;
        }
        let waiting = &mut self.saving.waiting;
        waiting.retain(|network| (network.joins, &network.name) != (new.joins, &new.name));
        if waiting.len() < MAX_NETWORKS {
            waiting.push(new);
        }
        self.saving.keeping = Keeping::Waiting;
        self.save();
        self.tell_chat();
    }

    pub(crate) fn create(&mut self, passphrase: &str) {
        let is_long_enough = passphrase.chars().count() >= MIN_PASSPHRASE;
        if self.state == KeysState::NoFile && self.saving.file.is_none() && is_long_enough {
            match new_file(passphrase, &mut self.memory, self.random) {
                Ok((file, derived)) => {
                    self.derived = Some(derived);
                    self.send(file);
                }
                Err(problem) => self.saving.keeping = Keeping::Failed(problem),
            }
        }
        self.tell_chat();
    }

    /// Asks the storage to save what waits, if it can be done now.
    pub(crate) fn save(&mut self) {
        if self.state == KeysState::Open
            && self.saving.file.is_none()
            && !self.saving.waiting.is_empty()
        {
            self.send(self.file.clone());
        }
    }

    fn send(&mut self, file: Vec<u8>) {
        let new = match self.with_waiting(file) {
            Ok(new) if new == self.file => {
                self.saving.waiting.clear();
                self.saving.keeping = Keeping::Saved;
                return;
            }
            Ok(new) => new,
            Err(problem) => {
                self.saving.keeping = Keeping::Failed(problem);
                return;
            }
        };
        let base = checksum(&[&self.file]);
        let count = new.len().div_ceil(MAX_TEXT);
        let parts = new.chunks(MAX_TEXT).enumerate();
        self.outputs.extend(parts.map(|(index, part)| {
            Output::Storage(KeyFileRequest::Save {
                base,
                data: part.into(),
                last: index + 1 == count,
            })
        }));
        self.saving.file = Some(new);
        self.saving.is_doubtful = false;
    }

    fn with_waiting(&self, mut file: Vec<u8>) -> Result<Vec<u8>, KeepProblem> {
        const NOT_UNDERSTOOD: KeepProblem = KeepProblem::NotUnderstood;
        let derived = self.derived.as_ref().ok_or(NOT_UNDERSTOOD)?;
        // Those of the PC first, because devices need no entry with the same password.
        let waiting = |joins| {
            self.saving
                .waiting
                .iter()
                .filter(move |it| it.joins == joins)
        };
        for network in waiting(Joins::Pc).chain(waiting(Joins::Devices)) {
            let entries = Locked::read(&file).map_err(|_| NOT_UNDERSTOOD)?;
            let entries = entries.open(derived).map_err(|_| NOT_UNDERSTOOD)?;
            if !has(&entries, network) {
                file = with_network(&file, derived, network, self.random, self.date)?;
            }
        }
        Ok(file)
    }

    pub(crate) fn saved(&mut self) {
        let Some(file) = self.saving.file.take() else {
            return;
        };
        self.saving.is_doubtful = false;
        let opened = self.derived.as_ref().and_then(|derived| {
            let entries = Locked::read(&file).ok()?.open(derived);
            entries.ok()
        });
        // Otherwise the file on the disk is another one by now, and follows.
        if let Some(entries) = opened {
            self.file = file;
            self.state = KeysState::Open;
            let before = core::mem::replace(&mut self.networks, networks(&entries, Joins::Pc));
            self.for_devices = networks(&entries, Joins::Devices);
            let is_there = |network: &Network| has(&entries, network);
            self.saving.waiting.retain(|network| !is_there(network));
            self.saving.keeping = Keeping::Saved;
            // What was saved for devices is not its business.
            if self.networks != before {
                self.tell_wifi();
            }
            self.save();
        }
        self.tell_chat();
    }

    /// The next try is when a person does something, or with another stick.
    pub(crate) fn not_saved(&mut self) {
        if self.saving.file.take().is_none() {
            return;
        }
        self.saving.is_doubtful = false;
        match self.state {
            KeysState::Locked => self.saving.locked(),
            _ => self.saving.keeping = Keeping::Failed(KeepProblem::Disk),
        }
        if self.state == KeysState::NoFile {
            self.derived = None;
        }
        self.tell_chat();
    }
}
