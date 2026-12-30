//! Where the other managers of the unit are. The active one sees where their lines
//! come from and tells all of them, so that each can call each other one directly,
//! also without the active one.

use super::{parts::is_with_active, *};
use crate::direct::{AboutComputers, Belongs, MOST_PLACES, Place};
use core::net::IpAddr;
use evolos_protocol::UNIT_PORT;

/// Another manager, as far as this EvolOS can reach it.
pub(super) struct Reach {
    key: PublicKey,
    /// The most likely one first, at most [`MOST_PLACES`]. They stay after a line is
    /// lost.
    at: Vec<SocketAddr>,
    /// It has answered a direct call or made one, so it is not too old for them.
    knows_calls: bool,
}

impl Reach {
    #[cfg(test)]
    pub(super) fn is(&self, key: PublicKey) -> bool {
        self.key == key
    }

    pub(super) fn add_first(&mut self, places: &[SocketAddr]) {
        let old = core::mem::take(&mut self.at);
        for at in places.iter().chain(&old) {
            if !self.at.contains(at) && self.at.len() < MOST_PLACES {
                self.at.push(*at);
            }
        }
    }
}

impl<P: Part> Managers<P> {
    /// The connection with this number may open next. If it never does, this means
    /// nothing.
    pub(super) fn came_from(&mut self, id: u32, at: IpAddr) {
        self.origins.retain(|(one, _)| *one != id);
        if self.origins.len() >= MOST_LINES {
            self.origins.remove(0);
        }
        self.origins.push((id, SocketAddr::new(at, UNIT_PORT)));
    }

    /// Where this new connection comes from.
    pub(super) fn origin(&mut self, id: u32) -> Option<SocketAddr> {
        let at = self.origins.iter().position(|(one, _)| *one == id)?;
        Some(self.origins.remove(at).1)
    }

    /// Whoever is on this line has just proved who it is, so the address is right. It
    /// is kept as soon as that one belongs to the unit.
    pub(super) fn is_there(&mut self, id: u32, key: PublicKey, part: &P) {
        let is_member = is_member(part, key);
        let mut lines = self.lines.iter_mut();
        let line = lines.find(|line| line.id == id && is_member);
        if let Some(at) = line.and_then(|line| line.place.take()) {
            self.reach(key).add_first(&[at]);
        }
    }

    /// Whoever announces the unit with this number is the active manager, if it says
    /// the truth. So this never takes the place of what is known already.
    pub(super) fn may_be_active(&mut self, unit: &Announcement, at: SocketAddr, part: &P) {
        let own = part.seat().unit().filter(|own| {
            own.members.id == unit.id
                && own.role.version.number == unit.number
                && part.seat().is_passive()
        });
        if let Some(own) = own {
            let reach = self.reach(own.role.active);
            if !reach.at.contains(&at) && reach.at.len() < MOST_PLACES {
                reach.at.push(at);
            }
        }
    }

    pub(super) fn reach(&mut self, key: PublicKey) -> &mut Reach {
        let at = self.reach.iter().position(|one| one.key == key);
        let at = at.unwrap_or_else(|| {
            self.reach.push(Reach {
                key,
                at: Vec::new(),
                knows_calls: false,
            });
            self.reach.len() - 1
        });
        &mut self.reach[at]
    }

    /// The most likely one first.
    pub(super) fn places_of(&self, key: PublicKey) -> &[SocketAddr] {
        let mut all = self.reach.iter();
        all.find(|one| one.key == key).map_or(&[], |one| &one.at)
    }

    pub(super) fn knows_calls(&self, key: PublicKey) -> bool {
        let mut all = self.reach.iter();
        all.any(|one| one.key == key && one.knows_calls)
    }

    pub(super) fn has_called(&mut self, key: PublicKey) {
        self.reach(key).knows_calls = true;
    }

    /// Only the managers of the unit count.
    pub(super) fn forget_strangers(&mut self, part: &P) {
        self.reach.retain(|one| is_member(part, one.key));
    }

    /// The active manager tells the others where everybody is, whenever that is
    /// another place than before. Whoever has the newest list knows by then that this
    /// is the active one.
    pub(super) fn share_places(&mut self, part: &mut P) {
        let Some((newest, _)) = part.seat().shared() else {
            return;
        };
        let Some(unit) = part.seat().unit().cloned() else {
            return;
        };
        let managers = unit.members.all.into_iter().map(|one| Place {
            at: self.places_of(one.key).into(),
            key: one.key,
            name: one.name,
        });
        let managers: Vec<Place> = managers.collect();
        let mut ids = Vec::new();
        for line in &mut self.lines {
            if let State::Open(open) = &mut line.state
                && line.id >= FIRST_ACCEPTED
                && open.leaving.is_none()
                && open.parts.is_known
                && open.parts.has_answered
                && open.places != managers
                && part.seat_mut().seen(open.secured.other).has == Some(newest)
            {
                open.places = managers.clone();
                ids.push(line.id);
            }
        }
        let about = AboutComputers::Unit(Belongs {
            id: unit.members.id,
            name: unit.members.name,
            version: newest,
            active: unit.role.active,
            managers,
        });
        for id in ids {
            let data = postcard::to_allocvec(&about).expect("it can always be written");
            self.write(id, &Talk::Message(PartName::Computers, data));
        }
    }

    /// Counts only from the active manager. Whatever else a newer one says about
    /// computers is skipped.
    pub(super) fn hear_about_computers(&mut self, id: u32, from: PublicKey, data: &[u8], part: &P) {
        let Some(unit) = part.seat().unit() else {
            return;
        };
        let Ok((AboutComputers::Unit(about), _)) = postcard::take_from_bytes(data) else {
            return;
        };
        let is_right = id < FIRST_ACCEPTED && is_with_active(part.seat(), id, from);
        if !is_right || about.id != unit.members.id {
            return;
        }
        for Place { key, at, .. } in about.managers {
            if part.seat().me() != Some(key) && unit.members.knows(key) {
                self.reach(key).add_first(&at);
            }
        }
    }
}

pub(super) fn is_member<P: Part>(part: &P, key: PublicKey) -> bool {
    let unit = part.seat().unit();
    unit.is_some_and(|unit| unit.members.knows(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Home, address};

    impl Home {
        fn places(&self, pc: usize, of: usize) -> Vec<SocketAddr> {
            self.pcs[pc].managers.places_of(self.key(of)).into()
        }

        /// What this one hears about computers from another one.
        fn hears(&mut self, pc: usize, from: usize, data: &[u8]) {
            let from = self.key(from);
            let pc = &mut self.pcs[pc];
            let mut lines = pc.managers.lines.iter();
            let line = lines.find(|line| line.other() == Some(from));
            let id = line.map_or(1, |line| line.id);
            pc.managers.hear_about_computers(id, from, data, &pc.note);
        }

        fn belongs(&self, places: &[(PublicKey, &[SocketAddr])]) -> Belongs {
            let unit = self.pcs[0].note.seat.unit().unwrap();
            let place = |&(key, at): &(PublicKey, &[SocketAddr])| Place {
                key,
                name: String::new(),
                at: at.into(),
            };
            Belongs {
                id: unit.members.id,
                name: unit.members.name.clone(),
                version: unit.role.version,
                active: unit.role.active,
                managers: places.iter().map(place).collect(),
            }
        }
    }

    fn bytes(about: Belongs) -> Vec<u8> {
        postcard::to_allocvec(&AboutComputers::Unit(about)).unwrap()
    }

    #[test]
    fn everybody_knows_where_everybody_else_is() {
        let mut home = Home::together(4);
        let assert_known = |home: &Home| {
            for pc in 0..4 {
                for of in 0..4 {
                    let expected = if pc == of { None } else { Some(address(of)) };
                    assert_eq!(home.places(pc, of), Vec::from_iter(expected), "{pc} {of}");
                }
            }
        };
        assert_known(&home);
        // It stays, also without the line, and it is told again after a start.
        home.turn_off(0);
        home.pass(200);
        assert_known(&home);
        home.turn_on(0);
        home.restart(2);
        assert_eq!(home.places(2, 1), []);
        home.pass(200);
        assert_known(&home);
        // Whoever was removed has no place any more.
        home.order(0, Order::Remove(home.key(3)));
        home.pass(4);
        for pc in 0..3 {
            assert_eq!(home.places(pc, 3), []);
        }
    }

    /// After a power cut, it has the list from before the change. It would not believe
    /// the new active one yet.
    #[test]
    fn whoever_has_an_old_list_gets_the_new_one_first() {
        let mut home = Home::together(3);
        home.is_busy = true;
        let stick = home.stick(2);
        home.order(0, Order::ChangeActive(home.key(1)));
        home.pass(40);
        home.restart_with(2, stick);
        assert_eq!(home.places(2, 0), []);
        home.pass(60);
        assert_eq!(home.places(2, 0), [address(0)]);
    }

    /// They need no copy of Automation for that, and whoever has nothing new to hear
    /// hears nothing.
    #[test]
    fn it_is_told_once_and_without_automation() {
        let mut home = Home::together(3);
        assert_eq!(home.places(1, 2), [address(2)]);
        assert_eq!(home.pcs[1].managers.way(home.key(0)), None);
        let sent = |home: &Home| {
            home.pcs[0]
                .sent
                .iter()
                .map(|(_, count)| count)
                .sum::<usize>()
        };
        let before = sent(&home);
        home.go_on(0);
        assert_eq!(sent(&home), before);
        // The list and its end, and no word about places.
        home.write(0, "bread");
        home.pass(4);
        assert_eq!(sent(&home), before + 2 * 4);
        assert!(home.pcs[1].messages.is_empty());
    }

    #[test]
    fn an_address_belongs_to_the_connection_with_its_number() {
        let mut home = Home::together(3);
        let managers = &mut home.pcs[0].managers;
        let ip = |pc| address(pc).ip();
        managers.came_from(1, ip(7));
        managers.came_from(2, ip(8));
        managers.came_from(1, ip(9));
        assert_eq!(managers.origin(1), Some(address(9)));
        assert_eq!(managers.origin(1), None);
        // Those that never open are forgotten.
        for id in 10..100 {
            managers.came_from(id, ip(7));
        }
        assert_eq!(managers.origins.len(), MOST_LINES);
        assert_eq!(
            (managers.origin(2), managers.origin(99)),
            (None, Some(address(7)))
        );
    }

    #[test]
    fn only_the_active_one_says_where_others_are() {
        let new = [address(50)];
        for (from, to, is_heard) in [(0, 1, true), (1, 0, false), (2, 1, false)] {
            let mut home = Home::together(3);
            let third = home.key(3 - from - to);
            let before = home.places(to, 3 - from - to);
            let about = home.belongs(&[(third, &new)]);
            home.hears(to, from, &bytes(about));
            let expected = match is_heard {
                true => [&new[..], &before].concat(),
                false => before,
            };
            assert_eq!(home.places(to, 3 - from - to), expected);
        }
        // About another unit.
        let mut home = Home::together(3);
        let mut about = home.belongs(&[(home.key(2), &new)]);
        about.id = [8; 16];
        home.hears(1, 0, &bytes(about));
        assert_eq!(home.places(1, 2), [address(2)]);
    }

    #[test]
    fn whatever_it_says_only_a_few_places_of_managers_are_kept() {
        let mut home = Home::together(3);
        let many: Vec<SocketAddr> = (50..70).map(address).collect();
        let stranger = PublicKey([9; 32]);
        let [active, own, third] = [0, 1, 2].map(|pc| home.key(pc));
        let about = home.belongs(&[
            (active, &[]),
            (own, &many),
            (third, &many),
            (stranger, &many),
        ]);
        home.hears(1, 0, &bytes(about));
        assert_eq!(home.places(1, 2), many[..MOST_PLACES]);
        assert_eq!(
            home.places(1, 0),
            [address(0)],
            "nothing new about this one"
        );
        let managers = &home.pcs[1].managers;
        assert_eq!(
            (managers.places_of(own), managers.places_of(stranger)),
            (&[][..], &[][..])
        );
    }

    /// A later version says more about computers.
    #[test]
    fn what_a_newer_one_says_about_computers_is_skipped() {
        let mut home = Home::together(2);
        let key = home.key(1);
        for data in [&[1, 2, 3][..], &[], &[0, 7]] {
            let managers = &mut home.pcs[0].managers;
            let line = managers.lines.iter().find(|line| line.other() == Some(key));
            let id = line.unwrap().id;
            managers.write(id, &Talk::Message(PartName::Computers, data.into()));
            let acts = managers.acts();
            home.carry(0, acts);
            home.deliver();
        }
        home.write(0, "bread");
        let calls = home.calls();
        home.pass(100);
        assert_eq!((home.texts()[1], home.calls()), ("bread", calls));
        assert_eq!(home.places(1, 0), [address(0)]);
    }

    /// Anybody can announce this unit.
    #[test]
    fn what_was_only_found_never_replaces_what_is_known() {
        let mut home = Home::together(3);
        let unit = home.pcs[0].announced.clone().unwrap();
        let find = |home: &mut Home, pc: usize, unit: &Announcement, at| {
            let pc = &mut home.pcs[pc];
            pc.managers.searching = true;
            pc.managers.found(unit.clone(), at, &pc.note);
        };
        for at in [60, 61, 62] {
            find(&mut home, 1, &unit, address(at));
        }
        assert_eq!(home.places(1, 0), [address(0), address(60)]);
        // With another number, it is somebody else.
        let mut newer = unit.clone();
        newer.number += 1;
        find(&mut home, 2, &newer, address(60));
        find(&mut home, 0, &unit, address(60));
        assert_eq!(home.places(2, 0), [address(0)]);
        assert_eq!(home.places(0, 0), []);
    }

    /// While people still compare the digits, it can be anybody.
    #[test]
    fn whoever_only_wants_to_join_hears_nothing_and_is_nowhere() {
        let mut home = Home::together(2);
        home.pcs.push(Home::founded(1).pcs.remove(0));
        home.pcs[2].note = Default::default();
        let key = home.key(2);
        home.pcs[2].note.seat.set_me(key);
        home.compare(2);
        let sent = |home: &Home| home.pcs[0].sent.last().unwrap().1;
        let before = sent(&home);
        home.write(0, "bread");
        home.pass(8);
        assert_eq!(sent(&home), before);
        assert_eq!(
            (home.places(0, 2), home.places(1, 2)),
            (Vec::new(), Vec::new())
        );
    }
}
