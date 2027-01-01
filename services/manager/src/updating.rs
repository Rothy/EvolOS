//! A new version of EvolOS: the cell `updates` loads what changed, the storage
//! writes it beside the running version, and this file decides about each step.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use evolos_cell::{
    Handle, Registers,
    api::{Error, Rights},
    log,
};
use evolos_manager::{
    manifest::{CELLS, Grant},
    offer::{self, Refused, trusted},
    trial::with_failures,
    update::{Added, Step, Update, about},
};
use evolos_protocol::{
    CellState, FromManager, PIECE, RunningVersion, UpdateAnswer, UpdateOrder, UpdateProblem,
    UpdateState,
};
use evolos_release::{Choice, List, MAX_LIST};

use crate::{ENDPOINT, Manager};

#[derive(Default)]
pub struct Updating {
    /// What runs, `None` in a build without updates.
    running: Option<List>,
    /// The cell `updates` writes into it.
    window: Option<(Handle, Registers<'static>)>,
    /// A newer version by somebody we trust, and the text of its list.
    offer: Option<(List, String)>,
    update: Option<Update>,
    /// The version that starts the next time.
    next: Option<String>,
    /// Files of the running version that are mapped.
    files: BTreeMap<String, &'static [u8]>,
    paused: Option<Paused>,
}

/// What comes next after an installation.
enum Paused {
    Step,
    /// So many bytes wait in the window.
    Piece(usize),
}

impl Updating {
    pub fn new(list: &str) -> Updating {
        Updating {
            running: List::read(list),
            ..Updating::default()
        }
    }

    fn window(&mut self) -> Result<Handle, Error> {
        if self.window.is_none() {
            let memory = Handle::memory(PIECE as u64)?;
            let place = Registers::map_to_read(&memory)?;
            self.window = Some((memory, place));
        }
        let (memory, _) = self.window.as_ref().ok_or(Error::BadArgument)?;
        memory.duplicate(Rights::ALL)
    }

    /// How large the signed list says that this file is.
    pub fn bytes_of(&self, file: &str) -> Option<u64> {
        let list = self.running.as_ref()?;
        Some(list.file(file)?.bytes.into())
    }

    /// This version runs now.
    pub fn takes(&mut self, list: List) {
        self.running = Some(list);
        self.offer = None;
    }

    /// Another program runs in place of this one.
    pub fn changed(&mut self, name: &str) {
        self.files.remove(name);
    }

    /// A copy, because the other cell can still change it.
    pub fn received(&self, bytes: usize) -> Option<Vec<u8>> {
        let (_, window) = self.window.as_ref()?;
        let data = (0..bytes).map(|place| window.read(place));
        (bytes <= window.bytes()).then(|| data.collect())
    }
}

impl Manager {
    /// The cell `updates` is new and knows nothing.
    pub fn introduce_updates(&mut self, index: usize) -> Result<(), Error> {
        if !self.versions.is_choosing() {
            self.updating.update = None;
        }
        let state = self.update_state();
        // A driver from the list needs no room for a second version.
        let is_possible = state != UpdateState::NoKey;
        let failed = self.info.failed.as_ref().map(|(number, _)| *number);
        let running = RunningVersion { state, failed };
        let message = FromManager::Update(UpdateOrder::Running(running));
        if is_possible {
            let memory = self.updating.window()?;
            self.give(index, message, memory, ENDPOINT)
        } else {
            self.tell(index, message)
        }
    }

    fn update_state(&self) -> UpdateState {
        if trusted().is_empty() {
            return UpdateState::NoKey;
        }
        let Some(place) = self.info.version else {
            return UpdateState::NoRoom;
        };
        if place.is_trial {
            let version = self.info.computer.version.clone();
            return UpdateState::OnTrial { version };
        }
        if let Some(version) = self.updating.next.clone() {
            return UpdateState::NextStart { version };
        }
        if let Some(version) = self.replacing.waiting_version() {
            return UpdateState::TakesOver { version };
        }
        let failed = self.info.failed.clone();
        failed.map_or(UpdateState::Unknown, |(_, version)| {
            UpdateState::Failed(UpdateProblem::DidNotWork { version })
        })
    }

    pub fn tell_updates(&mut self, order: UpdateOrder) {
        let mut cells = CELLS.iter();
        if let Some(index) = cells.position(|cell| cell.grants.contains(&Grant::Updates)) {
            let _ = self.tell(index, FromManager::Update(order));
        }
    }

    pub fn update_answer(&mut self, answer: UpdateAnswer) {
        match answer {
            UpdateAnswer::List { bytes } => self.check_offer(bytes as usize),
            UpdateAnswer::Install => self.begin_update(),
            UpdateAnswer::Piece { bytes } => self.add_piece(bytes as usize),
            UpdateAnswer::Stop => {
                if !self.versions.is_choosing() {
                    self.updating.update = None;
                }
            }
            UpdateAnswer::Fetched(result) => self.driver_fetched(result),
        }
    }

    fn check_offer(&mut self, bytes: usize) {
        if self.updating.update.is_some() {
            return;
        }
        let data = self.updating.received(bytes.min(MAX_LIST));
        let running = self.updating.running.as_ref();
        let number = running.map_or(u32::MAX, |list| list.number);
        let order = match offer::check(&data.unwrap_or_default(), &trusted(), number) {
            Ok((list, text)) => {
                log!("version {} is new", list.version);
                let new = about(&list, running);
                self.updating.offer = Some((list, text.into()));
                UpdateOrder::Checked(Some(new))
            }
            Err(Refused::NotNewer) => UpdateOrder::Checked(None),
            Err(refused) => {
                log!("a list of a new version is refused: {refused:?}");
                UpdateOrder::Failed(match refused {
                    Refused::Signature(_) => UpdateProblem::Signature,
                    _ => UpdateProblem::Unusable,
                })
            }
        };
        self.tell_updates(order);
    }

    fn begin_update(&mut self) {
        let is_ready = self.updating.update.is_none()
            && self.updating.next.is_none()
            && !self.replacing.is_waiting();
        let place = self.info.version.filter(|place| !place.is_trial);
        let (Some((list, text)), Some(place), true) = (&self.updating.offer, place, is_ready)
        else {
            return;
        };
        let cells = CELLS.iter().zip(&self.cells);
        let failed = cells.filter(|(manifest, cell)| {
            manifest.speaks_for_the_version() && cell.state == CellState::Failed
        });
        let text = with_failures(text, failed.map(|(manifest, _)| manifest.name));
        let free = Choice::works(place.place).free();
        let running = self.updating.running.as_ref();
        self.updating.update = Update::new(list.clone(), text, free, running);
        if self.updating.update.is_none() {
            return self.update_failed(UpdateProblem::Unusable);
        }
        self.replacing.forget();
        self.go_on_with_update();
    }

    /// The installer copied the versions, so they may change again.
    pub fn resume_update(&mut self) {
        match self.updating.paused.take() {
            Some(Paused::Step) => self.go_on_with_update(),
            Some(Paused::Piece(bytes)) => self.add_piece(bytes),
            None => {}
        }
    }

    fn go_on_with_update(&mut self) {
        if self.is_installing() {
            self.updating.paused = Some(Paused::Step);
            return;
        }
        while !self.versions.is_busy() && !self.is_ending() {
            let Some(update) = &mut self.updating.update else {
                return;
            };
            let place = update.place;
            match update.step() {
                None => return self.update_failed(UpdateProblem::Unusable),
                Some(Step::Copy { name, start, bytes }) => {
                    let file = self.running_file(&name);
                    if let Some(data) = file.and_then(|file| file.get(start..start + bytes)) {
                        self.store_piece(data);
                    } else if let Some(update) = &mut self.updating.update {
                        update.reload();
                    }
                }
                Some(Step::Load { name, bytes }) => {
                    update.is_live &= self.replacing.begin(&name, bytes as usize);
                    return self.tell_updates(UpdateOrder::Load { name, bytes });
                }
                Some(Step::Next) => return self.tell_updates(UpdateOrder::Next),
                Some(Step::Head(head)) => self.store_part(place, 0, &head),
                Some(Step::Choose) => return self.choose_new(place),
            }
        }
    }

    fn running_file(&mut self, name: &str) -> Option<&'static [u8]> {
        if let Some(file) = self.updating.files.get(name) {
            return Some(file);
        }
        // SAFETY: Files from the stick never change once they are in memory.
        let file = unsafe { self.modules.get(name)?.map_constant() }.ok()?;
        self.updating.files.insert(name.into(), file);
        Some(file)
    }

    fn add_piece(&mut self, bytes: usize) {
        let update = self.updating.update.as_ref();
        if self.versions.is_busy() || update.and_then(Update::loading).is_none() {
            return;
        }
        if self.is_installing() {
            self.updating.paused = Some(Paused::Piece(bytes));
            return;
        }
        match self.updating.received(bytes) {
            Some(data) => self.store_piece(&data),
            None => self.update_failed(UpdateProblem::WrongFile),
        }
    }

    fn store_piece(&mut self, data: &[u8]) {
        let Some(update) = &mut self.updating.update else {
            return;
        };
        let place = update.place;
        let program = update.loading().map(|(name, at)| (String::from(name), at));
        match update.add(data) {
            Added::Write(start) => {
                if let Some((name, at)) = program {
                    self.replacing.add(&name, at, data);
                }
                self.store_part(place, start, data);
            }
            Added::Reload => {}
            Added::Wrong => self.update_failed(UpdateProblem::WrongFile),
        }
    }

    pub fn part_stored(&mut self, is_done: bool) {
        if self.updating.update.is_none() {
            return;
        }
        if is_done {
            self.go_on_with_update();
        } else {
            self.update_failed(UpdateProblem::Stick);
        }
    }

    pub fn choice_stored(&mut self, is_done: bool) {
        if !is_done {
            return self.update_failed(UpdateProblem::Stick);
        }
        if let Some(update) = self.updating.update.take() {
            let version = update.list.version.clone();
            let takes_over = self.prepare_takeover(update);
            if !takes_over {
                log!("version {version} starts the next time");
                self.updating.next = Some(version);
            }
            self.tell_updates(UpdateOrder::Stored { takes_over });
        }
    }

    fn update_failed(&mut self, problem: UpdateProblem) {
        log!("the update ends: {problem:?}");
        self.updating.update = None;
        self.tell_updates(UpdateOrder::Failed(problem));
    }
}
