//! Takes a new firmware, starts it on trial and goes back if it does not work.

use evolos_device::{Firmware, LastUpdate, Offer, PART, Publishers, Refusal};
use evolos_secure::is_signed;
use sha2::{Digest, Sha256};

use crate::{
    Board,
    choice::{self, Entry, State},
};

/// How long a new firmware may wait until somebody reaches it. Joining a
/// network and finding the device again takes less.
pub const TRIAL_SECONDS: u32 = 5 * 60;

pub struct Update {
    last: LastUpdate,
    /// Whether this is the first start of this firmware.
    first_start: bool,
    /// What is on its way, and how much of it is there.
    coming: Option<(Firmware, u32)>,
    restart: bool,
}

impl Update {
    pub fn start(board: &mut impl Board) -> Self {
        let last = last(board).unwrap_or(LastUpdate::Fine);
        Self {
            last,
            first_start: last == LastUpdate::Trial,
            coming: None,
            restart: false,
        }
    }

    pub fn last(&self) -> LastUpdate {
        self.last
    }

    pub fn first_start(&self) -> bool {
        self.first_start
    }

    /// Somebody who may use the device reached it.
    pub fn reached(&mut self, board: &mut impl Board) {
        if self.last == LastUpdate::Trial && set(board, State::Good) {
            self.last = LastUpdate::Fine;
        }
    }

    /// Whether the device has to start again now.
    pub fn wants_restart(&mut self, board: &mut impl Board) -> bool {
        if self.last == LastUpdate::Trial && board.facts().uptime_seconds >= TRIAL_SECONDS {
            // Even if this is not saved, the trial ends with the restart.
            set(board, State::GaveUp);
            return true;
        }
        self.restart
    }

    /// Returns where the next part starts.
    pub fn offer(
        &mut self,
        board: &mut impl Board,
        trusted: &Publishers,
        offer: &Offer,
    ) -> Result<u32, Refusal> {
        // What is installed already must not be overwritten before it starts.
        if self.restart {
            return Err(Refusal::NoUpdate);
        }
        let firmware = &offer.firmware;
        if let Some((coming, next)) = &self.coming
            && coming == firmware
        {
            return Ok(*next);
        }
        let mut mark = [0; 64];
        mark[..32].copy_from_slice(&offer.signature[0]);
        mark[32..].copy_from_slice(&offer.signature[1]);
        let signed = firmware.signed_bytes();
        if !trusted.iter().any(|one| one.key == offer.publisher)
            || !is_signed(&signed, &mark, &offer.publisher.0)
        {
            return Err(Refusal::Signature);
        }
        if firmware.chip != board.facts().chip {
            return Err(Refusal::OtherChip);
        }
        // During a trial, the other place holds the way back.
        if board.running().is_none() || self.last == LastUpdate::Trial {
            return Err(Refusal::Bootloader);
        }
        if firmware.length == 0 || firmware.length > board.room() {
            return Err(Refusal::Length);
        }
        self.coming = Some((firmware.clone(), 0));
        Ok(0)
    }

    pub fn part(
        &mut self,
        board: &mut impl Board,
        start: u32,
        data: &[u8],
    ) -> Result<u32, Refusal> {
        let Some((firmware, next)) = &mut self.coming else {
            return Err(Refusal::NoUpdate);
        };
        let left = firmware.length - *next;
        // An answer can get lost, so the same part can come twice.
        if start != *next || left == 0 {
            return Ok(*next);
        }
        if data.len() != left.min(PART as u32) as usize {
            return Err(Refusal::Length);
        }
        if !board.write_firmware(start, data) {
            return Err(Refusal::NotSaved);
        }
        *next += data.len() as u32;
        Ok(*next)
    }

    pub fn install(&mut self, board: &mut impl Board) -> Result<(), Refusal> {
        let Some((firmware, next)) = &self.coming else {
            return Err(Refusal::NoUpdate);
        };
        if *next != firmware.length {
            return Err(Refusal::NoUpdate);
        }
        let is_whole = hash(board, firmware.length) == Some(firmware.hash);
        self.coming = None;
        if !is_whole {
            return Err(Refusal::Damaged);
        }
        let running = board.running().ok_or(Refusal::Bootloader)?;
        let entries = entries(board).ok_or(Refusal::NotSaved)?;
        let (index, entry) = choice::other(&entries, running).ok_or(Refusal::Bootloader)?;
        if !board.save_choice(index, &entry) || board.load_choice(index) != Some(entry) {
            return Err(Refusal::NotSaved);
        }
        self.restart = true;
        Ok(())
    }

    pub fn forget(&mut self) {
        self.coming = None;
    }
}

/// Reads back what is really in the memory.
fn hash(board: &mut impl Board, length: u32) -> Option<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut data = [0; PART];
    for start in (0..length).step_by(PART) {
        if !board.read_firmware(start, &mut data) {
            return None;
        }
        hash.update(&data[..(length - start).min(PART as u32) as usize]);
    }
    Some(hash.finalize().into())
}

fn entries(board: &mut impl Board) -> Option<[Entry; 2]> {
    Some([board.load_choice(0)?, board.load_choice(1)?])
}

fn last(board: &mut impl Board) -> Option<LastUpdate> {
    let entries = entries(board)?;
    let active = choice::active(&entries)?;
    // The bootloader found the chosen firmware damaged and started the other.
    if board
        .running()
        .is_some_and(|running| choice::place_of(&entries[active]) != Some(running))
    {
        return Some(LastUpdate::WentBack);
    }
    Some(match choice::state(&entries[active]) {
        Some(State::New | State::Trial) => LastUpdate::Trial,
        _ if choice::is_newer(&entries[1 - active], &entries[active]) => LastUpdate::WentBack,
        _ => LastUpdate::Fine,
    })
}

/// Changes the state of the running firmware.
fn set(board: &mut impl Board, state: State) -> bool {
    let Some(entries) = entries(board) else {
        return false;
    };
    let Some(active) = choice::active(&entries) else {
        return false;
    };
    choice::with(&entries[active], state).is_some_and(|entry| board.save_choice(active, &entry))
}
