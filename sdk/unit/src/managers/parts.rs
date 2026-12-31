//! What two managers say to each other about the parts that follow device
//! management, such as [`Follower`]: the copies for the passive managers, and the
//! messages of a part to the same part on another EvolOS.

use super::*;
use crate::{
    follower::Follower,
    seat::Seat,
    talk::{KNOWS_PARTS, MOST_MESSAGE, PART, WINDOW},
};

/// What is on its way in `Part`s.
pub(super) enum What {
    List,
    Copy,
}

/// What this side knows of one line.
#[derive(Default)]
pub(super) struct Parts {
    /// The passive manager on the other side said that it knows them.
    pub is_known: bool,
    /// The last copy on this line, by [`Seat::changes`]: on the active manager the
    /// one that it sent, on a passive one the one that it took. From then on,
    /// messages reach the other side.
    copy: Option<u32>,
    /// The passive manager said on this line what it has, and once more after the
    /// last copy. What it said on an earlier line can be wrong after a power cut.
    pub has_answered: bool,
    /// The passive manager had the newest list at least once on this line. Before, its
    /// own one can name somebody else as the active manager, and then it drops messages.
    pub has_had_list: bool,
}

impl Parts {
    /// Whether the other side should get a copy and has not got it yet.
    fn lacks(&self, seat: &Seat) -> bool {
        self.is_known && seat.follower().is_some() && self.copy != Some(seat.changes())
    }
}

impl<P: Part> Managers<P> {
    /// A passive manager says it before its first real [`Talk::Have`].
    pub(super) fn knows_parts(&self) -> Talk {
        Talk::Have {
            version: Some(KNOWS_PARTS),
            cannot_save: self.cannot_save,
        }
    }

    /// Whether somebody has not confirmed the newest copy, or has said nothing yet
    /// on this line.
    pub(super) fn lacks_copy(&self, id: u32, part: &P) -> bool {
        self.lines.iter().any(|line| match &line.state {
            State::Open(open) => {
                line.id == id && (!open.parts.has_answered || open.parts.lacks(part.seat()))
            }
            _ => false,
        })
    }

    /// Sends the newest copy to all that have the newest list. One is never longer
    /// than a [`WINDOW`], so nobody has to ask for more of it.
    pub(super) fn share_parts(&mut self, part: &mut P) {
        const { assert!(Follower::MOST <= PART * WINDOW) };
        let Some(newest) = part.seat().shared().map(|(version, _)| version) else {
            return;
        };
        let mut messages = Vec::new();
        let mut copy = None;
        for line in &mut self.lines {
            let State::Open(open) = &mut line.state else {
                continue;
            };
            let other = open.secured.other;
            let is_free = open.leaving.is_none() && open.parts.has_answered;
            // It can be the active manager already.
            let is_next = self
                .handover
                .as_ref()
                .is_some_and(|it| it.is_sent_to(other));
            if line.id < FIRST_ACCEPTED
                || !is_free
                || is_next
                || !open.parts.lacks(part.seat())
                || part.seat_mut().seen(other).has != Some(newest)
            {
                continue;
            }
            let write = || part.seat().follower().map(Follower::write);
            let copy = copy.get_or_insert_with(|| write().unwrap_or_default());
            let size = Talk::Copy(PartName::Automation, copy.len() as u32);
            messages.push((line.id, open.secured.write(&size)));
            for piece in copy.chunks(PART) {
                let piece = Talk::Part(piece.into());
                messages.push((line.id, open.secured.write(&piece)));
            }
            open.parts.copy = Some(part.seat().changes());
            open.parts.has_answered = false;
        }
        for (id, message) in messages {
            self.send(id, [message]);
        }
    }

    /// A copy from the active manager is here as a whole. One that this EvolOS
    /// cannot read is confirmed too, so that newer ones follow.
    pub(super) fn take_copy(&mut self, id: u32, open: &mut Open, copy: &[u8], part: &mut P) {
        let seat = part.seat_mut();
        let is_taken = seat.copy_follower(copy, open.secured.other).is_ok();
        open.parts.copy = is_taken.then_some(seat.changes());
        let have = open.secured.write(&self.have(part));
        self.send(id, [have]);
    }

    /// After anything that can change who is active, or end a line.
    pub(super) fn settle_parts(&mut self, part: &mut P) {
        for line in &mut self.lines {
            if let State::Open(open) = &mut line.state
                && !is_with_active(part.seat(), line.id, open.secured.other)
            {
                open.parts.copy = None;
            }
        }
        let lines = &self.lines;
        part.seat_mut().set_known(|key| {
            let mut open = lines.iter().filter_map(|line| match &line.state {
                State::Open(open) => Some(open),
                _ => None,
            });
            open.any(|open| open.secured.other == key && open.parts.is_known)
        });
    }
}

/// Whether one side of this line is the active manager, as far as this EvolOS
/// knows. Only then they have something to say to each other about parts.
pub(super) fn is_with_active(seat: &Seat, id: u32, other: PublicKey) -> bool {
    let active = seat.unit().map(|unit| unit.role.active);
    active.is_some_and(|active| match id >= FIRST_ACCEPTED {
        true => seat.me() == Some(active),
        false => other == active,
    })
}

/// Whether messages for the part with this name count on this line now, in both
/// directions.
fn is_way(name: PartName, id: u32, open: &Open, seat: &Seat) -> bool {
    let parts = &open.parts;
    is_with_active(seat, id, open.secured.other)
        && match name {
            PartName::Automation => parts.copy.is_some(),
            // Only the active manager says something about them, see `AboutComputers`.
            PartName::Computers => false,
            // It needs no copy of Automation, so a damaged file of that does not stop it.
            // The passive side cannot know whether the other one is too old for it, and
            // waits for its first word.
            PartName::Desk if id < FIRST_ACCEPTED => !open.joins,
            PartName::Desk => !open.joins && parts.is_known && parts.has_had_list,
        }
}

/// What a part says to the same part on another EvolOS.
impl<P: Part> Managers<P> {
    /// The number of the line on which messages for the part with this name reach this
    /// manager now. Another number is another line, and what was on its way before is
    /// gone.
    pub fn way(&self, name: PartName, to: PublicKey, part: &P) -> Option<u32> {
        let mut lines = self.lines.iter();
        let found = lines.find(|line| match &line.state {
            State::Open(open) => {
                open.secured.other == to && is_way(name, line.id, open, part.seat())
            }
            _ => false,
        });
        found.map(|line| line.id)
    }

    /// For the part with this name on another EvolOS, at most [`MOST_MESSAGE`]
    /// bytes. Without a [`Managers::way`], nothing is sent.
    pub fn send_message(
        &mut self,
        name: PartName,
        to: PublicKey,
        data: &[u8],
        part: &P,
    ) -> Vec<Act<P::Told>> {
        if let Some(id) = self.way(name, to, part)
            && data.len() <= MOST_MESSAGE
        {
            self.write(id, &Talk::Message(name, data.into()));
        }
        self.acts()
    }

    /// Also in the moment in which the active manager changes, a message counts
    /// only between this one and the active one.
    pub(super) fn hear_message(
        &mut self,
        (id, open): (u32, &Open),
        (name, data): (PartName, Vec<u8>),
        part: &P,
    ) {
        let from = open.secured.other;
        if name == PartName::Computers {
            return self.hear_about_computers(id, from, &data, part);
        }
        if is_way(name, id, open, part.seat()) {
            self.acts.push(Act::Message {
                part: name,
                from,
                line: id,
                data,
            });
        }
    }
}

#[cfg(test)]
mod tests;
