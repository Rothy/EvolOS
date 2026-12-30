//! A new version takes over without a restart: cells whose program is new start
//! again with it. If one of them does not work, all go back to the old ones.

use alloc::{collections::BTreeMap, string::String};
use core::mem::{swap, take};
use evolos_cell::{Handle, api::Error, log, now};
use evolos_manager::{
    manifest::{CELLS, Grant},
    policy::Policy,
    trial::Trial,
    update::{Update, needs_a_quiet_chat},
};
use evolos_protocol::{CellState, FromManager, UpdateOrder, UpdateProblem};
use evolos_release::{Choice, List, Place};

use crate::{Manager, versions::Asked};

/// This cell never gives such memory back, so later versions wait for the next
/// start.
const MOST_BYTES: usize = 32 << 20;

struct Program {
    memory: Handle,
    start: *mut u8,
    bytes: usize,
}

struct Takeover {
    list: List,
    /// With the cells that may fail.
    text: String,
    // Of the new version, and of the old one as soon as the new one runs.
    place: Place,
    version: String,
    programs: BTreeMap<String, Handle>,
}

#[derive(Default)]
pub struct Replacing {
    loading: BTreeMap<String, Program>,
    used: usize,
    /// Until nobody loses anything.
    waiting: Option<Takeover>,
    /// On trial.
    running: Option<Takeover>,
}

impl Replacing {
    pub fn forget(&mut self) {
        self.loading.clear();
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub fn waiting_version(&self) -> Option<String> {
        self.waiting.as_ref().map(|new| new.version.clone())
    }

    /// Returns false if the new program has no room here.
    pub fn begin(&mut self, name: &str, bytes: usize) -> bool {
        if self.used + bytes > MOST_BYTES {
            return false;
        }
        let memory = Handle::memory(bytes as u64);
        let Ok((memory, start)) = memory.and_then(|memory| {
            let start = memory.map(true)?;
            Ok((memory, start))
        }) else {
            return false;
        };
        self.used += bytes;
        let program = Program {
            memory,
            start,
            bytes,
        };
        self.loading.insert(name.into(), program);
        true
    }

    pub fn add(&mut self, name: &str, place: usize, data: &[u8]) {
        let Some(program) = self.loading.get(name) else {
            return;
        };
        if place + data.len() <= program.bytes {
            // SAFETY: The data fits. No cell has this memory before it is full.
            unsafe {
                let start = program.start.add(place);
                start.copy_from_nonoverlapping(data.as_ptr(), data.len());
            }
        }
    }
}

impl Manager {
    /// The new version is on the stick. Returns whether it can take over now.
    pub fn prepare_takeover(&mut self, update: Update) -> bool {
        let loaded = take(&mut self.replacing.loading);
        if !update.is_live || loaded.is_empty() {
            return false;
        }
        let programs = loaded.into_iter();
        self.replacing.waiting = Some(Takeover {
            version: update.list.version.clone(),
            list: update.list,
            text: update.text,
            place: update.place,
            programs: programs.map(|(name, it)| (name, it.memory)).collect(),
        });
        self.ask_the_chat();
        true
    }

    pub fn ask_the_chat(&mut self) {
        for (index, manifest) in CELLS.iter().enumerate() {
            if manifest.grants.contains(&Grant::Control) {
                let _ = self.ask_to_replace(index);
            }
        }
    }

    /// Only the chat knows what the person is doing.
    pub fn ask_to_replace(&mut self, index: usize) -> Result<(), Error> {
        let Some(new) = &self.replacing.waiting else {
            return Ok(());
        };
        let chat = new.programs.keys().any(|name| needs_a_quiet_chat(name));
        self.tell(index, FromManager::MayReplace { chat })
    }

    pub fn take_over(&mut self) {
        // The chat hears the question again after an installation.
        if self.versions.is_busy() || self.switching_off.is_some() || self.is_installing() {
            return;
        }
        let Some(mut new) = self.replacing.waiting.take() else {
            return;
        };
        log!("version {} takes over", new.version);
        self.versions.trial = Some(Trial::new(&new.text, now()));
        let version = new.version.clone();
        self.exchange(&mut new, true);
        self.replacing.running = Some(new);
        self.tell_updates(UpdateOrder::Runs { version });
    }

    /// Returns false if the version that does not work came with the start.
    pub fn go_back(&mut self) -> bool {
        let Some(mut new) = self.replacing.running.take() else {
            return false;
        };
        log!("this version does not work, so the one before it is back");
        self.versions.trial = None;
        self.exchange(&mut new, false);
        let (place, version) = (new.place, new.version);
        self.info.failed = Some((new.list.number, version.clone()));
        let problem = UpdateProblem::DidNotWork { version };
        self.tell_updates(UpdateOrder::Failed(problem));
        // As if it had begun at a start, so that nobody tries it again.
        self.choose(Asked::Back, |good| {
            let next = Choice::works(good).with_trial(place);
            next.begin().map_or(next, |(_, begun)| begun)
        });
        true
    }

    pub fn takeover_works(&mut self) {
        if let Some(new) = self.replacing.running.take() {
            self.updating.takes(new.list);
        }
    }

    /// Exchanges what runs with the other programs.
    fn exchange(&mut self, other: &mut Takeover, is_trial: bool) {
        for (name, program) in &mut other.programs {
            if let Some(running) = self.modules.get_mut(name) {
                swap(running, program);
            }
            self.updating.changed(name);
        }
        if let Some(version) = &mut self.info.version {
            swap(&mut version.place, &mut other.place);
            version.is_trial = is_trial;
        }
        swap(&mut self.info.computer.version, &mut other.version);
        for (index, manifest) in CELLS.iter().enumerate() {
            let knows_computer = |grant| matches!(grant, &Grant::Overview | &Grant::Remote);
            if manifest.grants.iter().any(knows_computer) {
                let computer = self.info.computer.clone();
                let _ = self.tell(index, FromManager::Computer(computer));
            }
            // It may have hung only because of what a neighbor said.
            let health = &mut self.cells[index].health;
            health.forget();
            let was_given_up = health.is_given_up();
            // What a person opened goes on with its old program.
            let is_new =
                manifest.speaks_for_the_version() && other.programs.contains_key(manifest.file);
            if is_new || was_given_up {
                // How often the other one crashed says nothing about this one.
                self.cells[index].crashes = Policy::CRASHES;
                if self.cells[index].state == CellState::Restarting {
                    self.cells[index].due = Some(now());
                }
                self.end_cell(index);
            }
        }
    }
}
