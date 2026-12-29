//! Who can find and call this EvolOS, and who gets an answer.

use super::*;
use crate::unit::Unit;
use evolos_secure::accept;

impl<P: Part> Managers<P> {
    /// Only the active manager can be found. All others can be called too, but only
    /// directly.
    pub(super) fn announce(&mut self, part: &mut P) {
        let is_member = part.seat().unit().is_some();
        if is_member && !self.listens {
            // Before the announcement ends. Otherwise it would take all lines with it.
            self.listens = true;
            self.network(UnitConnectionRequest::Listen(true));
        }
        let unit = part.seat_mut().own_unit().map(|unit| Announcement {
            id: unit.members.id,
            name: unit.members.name.clone(),
            number: unit.role.version.number,
        });
        if self.announced != unit {
            if unit.is_none() {
                self.permission = None;
                self.end_lines_of_others();
            }
            self.announced = unit.clone();
            self.network(UnitConnectionRequest::Announce(unit));
        }
        if !is_member && self.listens {
            self.listens = false;
            self.network(UnitConnectionRequest::Listen(false));
        }
    }

    /// Nobody follows this EvolOS any more. Whoever has not said yet what it wants can
    /// still ask directly.
    fn end_lines_of_others(&mut self) {
        let is_over = |line: &Line| {
            line.id >= FIRST_ACCEPTED && !line.is_direct() && !matches!(line.state, State::Called)
        };
        for line in self.lines.extract_if(.., |line| is_over(line)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
    }

    /// Only another manager of this unit gets an answer. Everybody else hears nothing.
    pub(super) fn accept(
        &mut self,
        id: u32,
        first: &[u8],
        unit: Option<&Unit>,
        me: &Identity,
    ) -> Option<Secured> {
        let first = <&[u8; FIRST]>::try_from(first).ok()?;
        let unit = unit?;
        let is_other = |key: &[u8; 32]| key != me.public() && unit.members.knows(PublicKey(*key));
        let (connection, other, answer) = accept(me, first, self.random, is_other).ok()?;
        self.send(id, [frame(&answer)]);
        Some(Secured::new(connection, PublicKey(other)))
    }
}
