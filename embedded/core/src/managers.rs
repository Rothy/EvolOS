//! Several EvolOS that manage this device together. It takes orders from only one
//! of them, also if an old one is still connected or comes back later.

use evolos_device::{
    MAX_OWNERS, MAX_STEP, Managers, Owner, Owners, PublicKey, Refusal, Reply, Request,
};
use heapless::Vec;
use serde::{Deserialize, Serialize};

use crate::{Asker, Board, Node, is_name, kept};

/// Saved behind the owners, see [`kept::save_with`]. An older firmware sees only
/// the owners there, so going back to it is safe.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Lead {
    number: u32,
    counter: u32,
    managers: Vec<PublicKey, MAX_OWNERS>,
    leader: Option<PublicKey>,
}

impl Lead {
    fn is_manager(&self, key: &PublicKey) -> bool {
        self.managers.contains(key)
    }

    /// Without those that are no owners any more.
    pub fn among(&self, owners: &Owners) -> Self {
        let stays = |key: &PublicKey| owners.iter().any(|owner| owner.key == *key);
        let mut lead = self.clone();
        lead.managers.retain(stays);
        lead.leader = lead.leader.filter(stays);
        lead
    }
}

/// Whether a request leaves everything as it is.
fn only_reads(request: &Request) -> bool {
    matches!(
        request,
        Request::About
            | Request::Functions
            | Request::Read { .. }
            | Request::Network
            | Request::Networks
            | Request::Owners
            | Request::Publishers
            | Request::Search
            | Request::Measure(_)
            | Request::Health
            | Request::Picture { .. }
            | Request::Status(_)
            | Request::Rules
            | Request::Permits
            | Request::Targets
            | Request::Events(_)
            | Request::Managers
    )
}

impl<B: Board> Node<B> {
    pub(crate) fn is_manager(&self, key: &PublicKey) -> bool {
        self.lead.is_manager(key)
    }

    /// Owners that are no managers, such as the PC of a developer, need no
    /// leader. Asked for each request, because a connection can be older than
    /// the leader.
    pub(crate) fn obeys(&self, key: &PublicKey, request: &Request) -> Result<(), Refusal> {
        let is_free = !self.lead.is_manager(key)
            || self.lead.leader == Some(*key)
            || only_reads(request)
            // It decides by itself.
            || matches!(request, Request::Lead(_));
        if is_free {
            return Ok(());
        }
        Err(self.not_leading())
    }

    fn not_leading(&self) -> Refusal {
        Refusal::NotLeading {
            number: self.lead.number,
        }
    }

    pub(crate) fn managers(&self) -> Reply {
        let owners = self.owners.iter();
        let all = owners.filter(|owner| self.lead.is_manager(&owner.key));
        Reply::Managers(Managers {
            number: self.lead.number,
            counter: self.lead.counter,
            all: all.cloned().collect(),
            leader: self.lead.leader,
        })
    }

    /// The highest number leads, and with the same one the higher key. So every
    /// device decides in the same way.
    pub(crate) fn lead(&mut self, asker: Asker, number: u32) -> Result<Reply, Refusal> {
        let Asker::Owner(key) = asker else {
            return Err(Refusal::ManagerList);
        };
        if !self.lead.is_manager(&key) {
            return Err(Refusal::ManagerList);
        }
        let now = (self.lead.number, self.lead.leader.map(|key| key.0));
        let new = (number, Some(key.0));
        if new == now {
            return Ok(self.managers());
        }
        if new < now || number > self.lead.number.saturating_add(MAX_STEP) {
            return Err(self.not_leading());
        }
        let lead = Lead {
            number,
            counter: 0,
            managers: self.lead.managers.clone(),
            leader: Some(key),
        };
        self.keep_owners(self.owners.clone(), lead)?;
        // Half of an update from the old one is no use to the new one.
        self.update.forget();
        Ok(self.managers())
    }

    /// Whoever is no longer in the list is no owner any more either. Otherwise
    /// a lost EvolOS could go on without being asked for its number.
    pub(crate) fn set_managers(&mut self, asker: Asker, new: &Managers) -> Result<Reply, Refusal> {
        for (index, manager) in new.all.iter().enumerate() {
            if !is_name(&manager.name) {
                return Err(Refusal::Name);
            }
            if !evolos_secure::is_usable(&manager.key.0) {
                return Err(Refusal::Key);
            }
            if new.all[..index]
                .iter()
                .any(|other| other.key == manager.key)
            {
                return Err(Refusal::ManagerList);
            }
        }
        let is_in = |key: &PublicKey| new.all.iter().any(|manager| manager.key == *key);
        // Nobody can lead without being in the list, and an empty one has nobody.
        let fits = match &new.leader {
            Some(leader) => is_in(leader),
            None => new.all.is_empty(),
        };
        if !fits {
            return Err(Refusal::ManagerList);
        }
        if let Asker::Owner(key) = asker {
            self.may_set(&key, new)?;
        }
        // Whoever led a unit that ends stays an owner.
        let last = self.lead.leader.filter(|_| new.all.is_empty());
        let mut owners = self.owners.clone();
        owners.retain(|owner| {
            let was = self.lead.is_manager(&owner.key) && last != Some(owner.key);
            !was && !is_in(&owner.key)
        });
        owners
            .extend_from_slice(&new.all)
            .map_err(|_| Refusal::TooManyOwners)?;
        let lead = Lead {
            number: new.number,
            counter: new.counter,
            managers: new.all.iter().map(|manager| manager.key).collect(),
            leader: new.leader,
        };
        self.keep_owners(owners, lead)?;
        Ok(self.managers())
    }

    /// What the leader may change without the cable.
    fn may_set(&self, key: &PublicKey, new: &Managers) -> Result<(), Refusal> {
        let stays = new.leader == Some(*key) && new.number == self.lead.number;
        if !stays || new.counter <= self.lead.counter {
            return Err(Refusal::ManagerList);
        }
        let own = self.rights(key).unwrap_or_default();
        let fits = |manager: &Owner| {
            let old = self.owners.iter().find(|owner| owner.key == manager.key);
            let is_same = old.is_some_and(|old| old.rights == manager.rights);
            // Somebody with an access of their own must not lose it this way.
            let is_foreign = old.is_some() && !self.lead.is_manager(&manager.key);
            !is_foreign && (is_same || own.include(manager.rights))
        };
        if new.all.iter().all(fits) {
            Ok(())
        } else {
            Err(Refusal::ManagerList)
        }
    }

    pub(crate) fn keep_owners(&mut self, owners: Owners, lead: Lead) -> Result<(), Refusal> {
        if !kept::save_only_with(&mut self.board, kept::Place::Owners, &owners, &lead) {
            return Err(Refusal::NotSaved);
        }
        self.owners = owners;
        self.lead = lead;
        Ok(())
    }
}
