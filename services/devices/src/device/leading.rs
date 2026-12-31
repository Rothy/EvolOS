//! Which manager a device obeys: the active one says its number before anything
//! else, and keeps the list of managers on the device up to date. See
//! docs/adr/0051-units.md

use evolos_device::{Managers, Name, Owner, Owners};

use super::*;

/// The first firmware that knows managers.
const FIRST: (u32, u32) = (0, 7);

/// What a device has to know about the unit of this EvolOS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lead {
    /// Whom the devices obey. At the cable of another manager, this is not this EvolOS.
    pub leader: PublicKey,
    pub number: u32,
    /// Also the leader.
    pub managers: Vec<(PublicKey, Name)>,
}

impl Lead {
    /// Without a unit, a device can still learn who leads. Then it does not need
    /// the cable when a unit starts later.
    pub fn alone(me: PublicKey) -> Lead {
        Lead {
            leader: me,
            number: 1,
            managers: Vec::from([(me, short_name(""))]),
        }
    }

    fn is_in(&self, key: PublicKey) -> bool {
        self.managers.iter().any(|(one, _)| *one == key)
    }

    /// The list for a device that has this one. `None` if it is right already.
    /// New managers get the rights of the leader there.
    fn list_after(&self, old: &Managers) -> Option<Managers> {
        let rights = |key| {
            let owner = old.all.iter().find(|owner| owner.key == key);
            owner.map(|owner| owner.rights)
        };
        let own = rights(self.leader).unwrap_or(Rights::ALL);
        let all = self.managers.iter().map(|(key, name)| Owner {
            key: *key,
            name: name.clone(),
            rights: rights(*key).unwrap_or(own),
        });
        let all: Owners = all.collect();
        let is_same = all.len() == old.all.len() && all.iter().all(|one| old.all.contains(one));
        (!is_same).then(|| Managers {
            number: old.number,
            counter: old.counter.saturating_add(1),
            all,
            leader: Some(self.leader),
        })
    }

    /// The first list, over the cable. `None` if the device belongs to a unit of
    /// somebody else, which stays as it is. One manager of this unit is enough: the
    /// others can have come and gone while the device was off.
    pub fn first_list(&self, old: &Managers) -> Option<Managers> {
        let is_ours = old.all.is_empty() || old.all.iter().any(|owner| self.is_in(owner.key));
        let is_right = old.leader == Some(self.leader) && self.list_after(old).is_none();
        if !is_ours || is_right {
            return None;
        }
        let number = old.number.max(self.number);
        let list = self.list_after(old);
        Some(Managers {
            number,
            counter: old.counter.saturating_add(1),
            all: list.map_or(old.all.clone(), |list| list.all),
            leader: Some(self.leader),
        })
    }
}

/// Devices allow fewer characters in the name of a manager than a unit does.
pub fn short_name(name: &str) -> Name {
    let mut short = Name::new();
    for char in name.chars() {
        let is_fine = char.is_alphanumeric() || matches!(char, ' ' | '-' | '_');
        if is_fine && short.push(char).is_err() {
            break;
        }
    }
    let trimmed = short.trim();
    let name = if trimmed.is_empty() {
        "EvolOS"
    } else {
        trimmed
    };
    name.try_into().unwrap_or_default()
}

/// Whether this firmware knows managers. An older one does not understand the
/// question.
pub fn knows_managers(firmware: &str) -> bool {
    let mut parts = firmware.split('.').map(str::parse);
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) >= FIRST,
        _ => false,
    }
}

impl Device {
    /// `None` if this EvolOS is no active manager.
    pub fn lead(&mut self, lead: Option<Rc<Lead>>) {
        self.claims = lead.is_some();
        self.lead = lead;
        self.standing = Standing::Unknown;
    }

    /// The device has to hear of the number before it gets any order.
    pub(super) fn claim(&mut self, now: Duration) {
        let is_first = |job: &Job| job.wish == Wish::About;
        if !self.claims || !self.has_line || self.jobs.front().is_some_and(is_first) {
            return;
        }
        let wish = if !self.knows_firmware {
            Wish::About
        } else {
            self.claims = false;
            if knows_managers(&self.firmware) {
                Wish::Managers
            } else {
                Wish::Owners
            }
        };
        self.add_first(wish, now);
    }

    fn add_first(&mut self, wish: Wish, now: Duration) {
        self.jobs.push_front(Job {
            id: None,
            wish,
            deadline: now + PATIENCE,
        });
    }

    fn stand(&mut self, standing: Standing, outcome: &mut Outcome) {
        outcome.is_changed |= self.standing != standing;
        self.standing = standing;
    }

    /// What the device answered to `asked`.
    pub(super) fn managed(
        &mut self,
        asked: &Wish,
        managers: Managers,
        now: Duration,
        outcome: &mut Outcome,
    ) {
        let Some(lead) = self.lead.clone() else {
            return;
        };
        let keys = managers.all.iter().map(|owner| owner.key);
        self.owners = Some(keys.collect());
        if !managers.all.iter().any(|owner| owner.key == lead.leader) {
            // Only the cable can make it a manager. As an owner, it can still
            // use the device.
            let is_free = managers.all.is_empty();
            self.stand(
                if is_free {
                    Standing::NeedsCable
                } else {
                    Standing::Other
                },
                outcome,
            );
            return self.add_first(Wish::Owners, now);
        }
        let leads = managers.leader == Some(lead.leader);
        if leads && managers.number > lead.number {
            // This EvolOS lost its number, or ended a unit before.
            outcome.number = Some(managers.number);
        }
        if !leads || managers.number < lead.number {
            let there = (managers.number, managers.leader.map(|key| key.0));
            if there > (lead.number, Some(lead.leader.0)) || matches!(asked, Wish::Lead(_)) {
                return self.obeys_other(outcome);
            }
            return self.add_first(Wish::Lead(lead.number), now);
        }
        match lead.list_after(&managers) {
            None => self.stand(Standing::Fine, outcome),
            Some(_) if matches!(asked, Wish::SetManagers(_)) => {
                self.stand(Standing::Unknown, outcome);
            }
            Some(list) => self.add_first(Wish::SetManagers(Box::new(list)), now),
        }
    }

    /// One device proves nothing about the others, so this EvolOS only looks
    /// for the other manager.
    pub(super) fn obeys_other(&mut self, outcome: &mut Outcome) {
        self.stand(Standing::Other, outcome);
        outcome.is_challenged = true;
    }

    pub(super) fn not_managed(
        &mut self,
        asked: &Wish,
        refusal: Refusal,
        now: Duration,
        outcome: &mut Outcome,
    ) {
        match (asked, refusal) {
            (Wish::Lead(_), Refusal::NotLeading { .. }) => self.obeys_other(outcome),
            (Wish::SetManagers(_), Refusal::TooManyOwners) => {
                self.stand(Standing::NoRoom, outcome);
            }
            (Wish::Managers, _) => self.add_first(Wish::Owners, now),
            _ => self.stand(Standing::Unknown, outcome),
        }
    }
}
