//! Starts a cell for each open view. The chat gives it one end of a channel,
//! and that is all it ever has.

use evolos_cell::{Handle, Spawn, api::Error, api::ExitReason, log};
use evolos_manager::manifest::{CELLS, Grant, VIEWS, program_of_view};
use evolos_protocol::{CellState, FromManager, Link, Service, VERSION, VIEW_CELLS, ViewKind};

use crate::{ENDPOINT, Manager};

/// Such a cell only runs while the chat shows its view.
pub fn is_view(index: usize) -> bool {
    (VIEWS..VIEWS + VIEW_CELLS.len()).contains(&index)
}

impl Manager {
    /// The last view at this place ends in any case. If the new one cannot
    /// start, the chat notices because its channel closes.
    pub fn open_view(&mut self, place: u8, kind: ViewKind, channel: Option<Handle>) {
        let index = VIEWS + usize::from(place);
        if !is_view(index) {
            return;
        }
        self.end_view(index);
        if self.switching_off.is_some() {
            return;
        }
        if let Err(error) = self.start_view(index, kind, channel) {
            log!("cannot start {}: {error:?}", CELLS[index].name);
            self.end_view(index);
            self.set_state(index, CellState::Failed);
        }
    }

    fn start_view(
        &mut self,
        index: usize,
        kind: ViewKind,
        channel: Option<Handle>,
    ) -> Result<(), Error> {
        let channel = channel.ok_or(Error::BadArgument)?;
        let (file, memory_limit) = program_of_view(kind);
        let (own, other) = Handle::channel()?;
        let cell = self.spawner.spawn(Spawn {
            name: CELLS[index].name,
            image: self.modules.get(file).ok_or(Error::BadArgument)?,
            priority: CELLS[index].priority,
            memory_limit,
            handles: [other].into(),
        })?;
        self.cells[index].handle = Some(cell);
        self.cells[index].link = Some(Link::new(own));
        let connect = FromManager::Connect {
            service: Service::View,
            version: VERSION,
        };
        self.give(index, connect, channel, ENDPOINT)?;
        if kind == ViewKind::Remote {
            self.connect_afar(index)?;
        }
        self.set_state(index, CellState::Running);
        Ok(())
    }

    pub fn close_view(&mut self, place: u8) {
        let index = VIEWS + usize::from(place);
        if is_view(index) {
            self.end_view(index);
        }
    }

    fn end_view(&mut self, index: usize) {
        let cell = &mut self.cells[index];
        cell.link = None;
        if let Some(cell) = cell.handle.take() {
            let _ = cell.kill();
        }
        self.view_ended(index, ExitReason::Exited(0));
    }

    /// It does not start again by itself, because only a person knows whether
    /// it still matters.
    pub fn view_ended(&mut self, index: usize, ending: ExitReason) {
        let was_asked = core::mem::take(&mut self.cells[index].ended_by_request);
        let state = if was_asked || ending == ExitReason::Exited(0) {
            CellState::NotNeeded
        } else {
            CellState::Failed
        };
        if self.cells[index].state != state {
            self.set_state(index, state);
        }
    }

    /// A new chat knows nothing about the views of the last one, and one that
    /// never rests would not notice that nobody shows it any more.
    pub fn end_views_of(&mut self, index: usize) {
        if CELLS[index].grants.contains(&Grant::Control) {
            for place in 0..VIEW_CELLS.len() {
                self.end_view(VIEWS + place);
            }
        }
    }
}
