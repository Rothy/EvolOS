//! Connections between managers that belong to the small cell of a session now. The
//! connection and the channel of its cell come from two others in any order, so the
//! first one waits here for the second one:
//! docs/adr/0073-operate-another-evolos.md

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::api::Error;
use evolos_protocol::{FIRST_ACCEPTED, Link, PassedEvent, PassedRequest, RemoteSide};

use crate::{Network, Side, connections::GOODBYE};

/// How long a connection waits for its channel.
const PATIENCE: Duration = Duration::from_secs(2);

/// The channel to a small cell. An error means that it is gone.
pub trait SmallCell {
    fn flush(&mut self) -> Result<(), Error>;
    /// It has not read what is for it yet.
    fn is_behind(&self) -> bool;
    fn send(&mut self, event: &PassedEvent) -> Result<(), Error>;
    /// The next message that was not read yet, also if the cell has just ended.
    fn receive(&mut self) -> Result<Option<PassedRequest>, Error>;
}

impl SmallCell for Link<PassedEvent, PassedRequest> {
    fn flush(&mut self) -> Result<(), Error> {
        Link::flush(self)
    }

    fn is_behind(&self) -> bool {
        Link::is_behind(self)
    }

    fn send(&mut self, event: &PassedEvent) -> Result<(), Error> {
        Link::send(self, event)
    }

    fn receive(&mut self) -> Result<Option<PassedRequest>, Error> {
        Ok(Link::receive(self)?.map(|(request, _)| request))
    }
}

/// A channel without a connection.
struct Waiting<C> {
    side: RemoteSide,
    cell: C,
    /// Its first words. The rest stays in the channel.
    said: Option<Vec<u8>>,
}

struct Session<C> {
    id: u32,
    /// `None` as soon as one of both has ended. Then only the rest leaves.
    cell: Option<C>,
    said: Option<Vec<u8>>,
    /// The other side has ended, and the cell has so long to take the rest.
    until: Option<Duration>,
}

pub struct Passed<C> {
    sessions: Vec<Session<C>>,
    /// At most one for each side.
    channels: Vec<Waiting<C>>,
    /// Connections without a channel, the newest one last.
    connections: Vec<(u32, Duration)>,
}

impl<C> Default for Passed<C> {
    fn default() -> Self {
        Passed {
            sessions: Vec::new(),
            channels: Vec::new(),
            connections: Vec::new(),
        }
    }
}

fn side(id: u32) -> RemoteSide {
    match id >= FIRST_ACCEPTED {
        true => RemoteSide::Shown,
        false => RemoteSide::Looker,
    }
}

impl<C: SmallCell> Passed<C> {
    /// A small cell has started. Of two that wait, the newer one counts.
    pub fn connected(&mut self, of: RemoteSide, cell: C) {
        self.channels.retain(|one| one.side != of);
        self.channels.push(Waiting {
            side: of,
            cell,
            said: None,
        });
        self.join(of);
    }

    /// This connection belongs to a small cell from now on. An unknown one, or one that
    /// was passed on before, changes nothing.
    pub fn pass(&mut self, id: u32, network: &mut Network, now: Duration) {
        if network.pass(id) {
            self.connections.push((id, now + PATIENCE));
            // Its channel can have closed since the last look.
            self.look_at_channels();
            self.join(side(id));
        }
    }

    fn join(&mut self, of: RemoteSide) {
        let connection = self.connections.iter().rposition(|(id, _)| side(*id) == of);
        let channel = self.channels.iter().position(|one| one.side == of);
        if let Some((connection, channel)) = connection.zip(channel) {
            let (id, _) = self.connections.remove(connection);
            let Waiting { cell, said, .. } = self.channels.remove(channel);
            self.sessions.push(Session {
                id,
                cell: Some(cell),
                said,
                until: None,
            });
        }
    }

    /// Carries what there is in both directions.
    pub fn serve(&mut self, network: &mut Network, now: Duration) {
        self.look_at_channels();
        self.connections.retain(|(id, until)| {
            if now >= *until {
                network.give_up(*id);
            }
            network.has_passed(*id)
        });
        self.sessions
            .retain_mut(|session| session.serve(network, now));
    }

    /// Drops the ones of cells that have ended, for example of a view that is closed
    /// before the other computer has agreed.
    fn look_at_channels(&mut self) {
        self.channels.retain_mut(|one| {
            if one.said.is_none() {
                match one.cell.receive() {
                    Ok(Some(PassedRequest::Send(data))) => one.said = Some(data),
                    Ok(None) => {}
                    Err(_) => return false,
                }
            }
            true
        });
    }

    /// Whether some cell has not read what is for it yet.
    pub fn is_behind(&self) -> bool {
        let mut cells = self.sessions.iter().filter_map(|one| one.cell.as_ref());
        cells.any(SmallCell::is_behind)
    }

    /// Those that may say something now. The others wait for the network.
    pub fn speakers(&self, network: &mut Network) -> Vec<&C> {
        let channels = self.channels.iter().filter(|one| one.said.is_none());
        let sessions = self.sessions.iter().filter(|one| network.takes(one.id));
        let sessions = sessions.filter_map(|one| one.cell.as_ref());
        channels.map(|one| &one.cell).chain(sessions).collect()
    }

    /// When [`Passed::serve`] has something to do at the latest.
    pub fn deadline(&self) -> Option<Duration> {
        let connections = self.connections.iter().map(|(_, until)| *until);
        let sessions = self.sessions.iter().filter(|one| one.cell.is_some());
        connections
            .chain(sessions.filter_map(|one| one.until))
            .min()
    }
}

impl<C: SmallCell> Session<C> {
    /// False if there is nothing left of the connection. Then the channel closes too.
    fn serve(&mut self, network: &mut Network, now: Duration) -> bool {
        if !network.has_passed(self.id) {
            return false;
        }
        // What the cell said last leaves also after its end.
        if self.exchange(network, now).unwrap_or(true) {
            self.cell = None;
            network.finish(self.id);
        }
        true
    }

    /// Whether the other side is gone, and the cell has everything from it.
    fn exchange(&mut self, network: &mut Network, now: Duration) -> Result<bool, Error> {
        let Some(cell) = &mut self.cell else {
            return Ok(false);
        };
        // The rest of what it said is still in the channel then.
        let mut is_gone = cell.flush().is_err();
        while network.takes(self.id) {
            let data = match self.said.take() {
                Some(data) => data,
                None => match cell.receive()? {
                    Some(PassedRequest::Send(data)) => data,
                    None => break,
                },
            };
            network.send(Side::Units, self.id, data);
        }
        while !is_gone
            && !cell.is_behind()
            && let Some(data) = network.take_passed(self.id)
        {
            is_gone = cell.send(&PassedEvent::Data(data)).is_err();
        }
        if !network.has_left(self.id) {
            return Ok(false);
        }
        let until = *self.until.get_or_insert(now + GOODBYE);
        Ok(is_gone || !cell.is_behind() || now >= until)
    }
}
