//! Switches all outputs of a group. Each of them is a wish of its own, and device
//! management decides about each. Few are on their way at a time, so that nothing is
//! refused because there is too much to do.

use alloc::{collections::BTreeSet, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{ControlProblem, Member, ThingId};

use super::{How, Part, words};
use crate::state::{Action, Automation};

/// Wishes of a group that are on their way.
pub(crate) const MOST_AT_ONCE: usize = 4;
/// Nobody expects a lamp to go on so long after they used the switch.
const LONGEST: Duration = Duration::from_secs(5 * 60);

/// One use of the switch of a group.
pub(crate) struct Run {
    /// No other run has it.
    pub id: u32,
    pub group: u32,
    pub on: bool,
    /// The things whose wishes have not left yet, and which of them need a yes.
    pub waiting: Vec<(u32, bool)>,
    began: Duration,
    /// All that it switches.
    total: usize,
    /// Those that did not work.
    failed: Vec<u32>,
}

/// What the switch of a group shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum All {
    /// There is nothing to switch now.
    Nothing,
    Same(bool),
    /// Some are on and some are off, or nobody knows it of all.
    Mixed,
}

impl Automation {
    /// The outputs of a group that would be switched now.
    pub fn outputs_to_switch(&self, group: u32, on: bool) -> Vec<ThingId> {
        let Some(known) = self.groups.get(group) else {
            return Vec::new();
        };
        let mut found = BTreeSet::new();
        for part in self.parts_of(&known.group.members) {
            let Part::Thing(number, one) = part else {
                continue;
            };
            // What is on its way counts as done.
            let will_be = self.wish_for(number).map(|wish| wish.on).or(one.reported);
            if self.may_switch(one) && will_be != Some(on) {
                found.insert(number);
            }
        }
        let mut ids = Vec::new();
        for member in &known.group.members {
            let own: Vec<&ThingId> = match member {
                Member::Thing(id) => Vec::from([id]),
                Member::Device(owner) => self.things.ids_of(*owner).collect(),
            };
            for id in own {
                let number = self.things.number_of(id);
                if number.is_some_and(|number| found.remove(&number)) {
                    ids.push(id.clone());
                }
            }
        }
        ids
    }

    /// Switches exactly these, and says of each whether device management asks for a
    /// yes. It knows only one question at a time, so the next one of these waits for the
    /// answer to the one before.
    pub fn switch_group(&mut self, group: u32, on: bool, things: Vec<(ThingId, bool)>) {
        self.stop_group();
        let mut waiting: Vec<(u32, bool)> = Vec::new();
        let mut known = BTreeSet::new();
        for (id, needs_yes) in things {
            let number = self.things.number_of(&id);
            let number = number.filter(|&number| {
                let one = self.things.get(number);
                one.is_some_and(|one| self.may_switch(one)) && known.insert(number)
            });
            waiting.extend(number.map(|number| (number, needs_yes)));
        }
        if waiting.is_empty() {
            return;
        }
        for (number, _) in &waiting {
            if let Some(one) = self.things.get_mut(*number) {
                (one.problem, one.answer) = (None, None);
            }
        }
        self.unanswered.clear();
        self.did_with(Action::SwitchGroup(group, on));
        self.groups.run = Some(Run {
            id: self.next_id(),
            group,
            on,
            total: waiting.len(),
            waiting,
            began: self.now,
            failed: Vec::new(),
        });
        self.go_on_with_group();
    }

    /// The group whose wishes are not all answered yet.
    pub fn switches_group(&self) -> Option<u32> {
        let run = self.groups.run.as_ref()?;
        let is_going_on = !run.waiting.is_empty() || self.on_their_way(run.id) > 0;
        is_going_on.then_some(run.group)
    }

    /// Drops what has not left yet. The rest runs to its end.
    pub fn stop_group(&mut self) {
        if let Some(run) = &mut self.groups.run {
            run.total -= run.waiting.len();
            run.waiting.clear();
        }
    }

    /// The thing behind the number of a switch.
    pub fn thing_of(&self, number: u32) -> Option<&ThingId> {
        self.things.id_of(number)
    }

    fn on_their_way(&self, run: u32) -> usize {
        let wishes = self.wishes.iter();
        wishes.filter(|wish| wish.run == Some(run)).count()
    }

    /// Sends as many wishes as there is room for.
    pub(crate) fn go_on_with_group(&mut self) {
        loop {
            // Also those of the last group, if the person was fast.
            let of_groups = self.wishes.iter().filter(|wish| wish.run.is_some());
            if of_groups.count() >= MOST_AT_ONCE {
                return;
            }
            let mut wishes = self.wishes.iter();
            let is_asking = wishes.any(|wish| wish.needs_yes || wish.is_asked_now());
            let Some(run) = &self.groups.run else {
                return;
            };
            let place = run.waiting.iter().position(|&(number, needs_yes)| {
                // One wish after the other, or nobody knows which one an answer means.
                !(needs_yes && is_asking) && self.wish_for(number).is_none()
            });
            let Some(place) = place else {
                return;
            };
            let (id, on) = (run.id, run.on);
            let (number, needs_yes) = self.take_waiting(place);
            let one = self.things.get(number);
            let is_sent = one.is_some_and(|one| self.may_switch(one))
                && self.send_wish(number, on, Some(id), needs_yes);
            if let Some(run) = self.groups.run.as_mut().filter(|_| !is_sent) {
                run.total -= 1;
            }
        }
    }

    fn take_waiting(&mut self, place: usize) -> (u32, bool) {
        let run = self.groups.run.as_mut().expect("somebody looked");
        run.waiting.remove(place)
    }

    /// The person wants something else for this one, or it is gone.
    pub(crate) fn drop_waiting(&mut self, is_dropped: impl Fn(u32) -> bool) {
        if let Some(run) = &mut self.groups.run {
            let count = run.waiting.len();
            run.waiting.retain(|(number, _)| !is_dropped(*number));
            run.total -= count - run.waiting.len();
        }
    }

    pub(crate) fn waits_in_group(&self, number: u32) -> bool {
        let run = self.groups.run.as_ref();
        run.is_some_and(|run| run.waiting.iter().any(|(one, _)| *one == number))
    }

    /// A wish of a group did not work.
    pub(crate) fn note_failure(&mut self, run: u32, number: u32) {
        let own = self.groups.run.as_mut();
        if let Some(own) = own.filter(|own| own.id == run) {
            own.failed.push(number);
        }
    }

    pub(crate) fn end_late_group(&mut self) {
        let run = self.groups.run.as_mut();
        let Some(run) = run.filter(|run| self.now.saturating_sub(run.began) >= LONGEST) else {
            return;
        };
        let late = core::mem::take(&mut run.waiting);
        run.failed.extend(late.iter().map(|(number, _)| *number));
        for (number, _) in late {
            self.fail(number, ControlProblem::Busy);
        }
    }

    pub(super) fn state_of_all(
        &self,
        outputs: &[(super::Known, u32, &crate::things::Kept)],
    ) -> All {
        let mut states = outputs
            .iter()
            .filter(|(_, _, one)| self.may_switch(one))
            .map(|(_, _, one)| one.reported);
        let Some(first) = states.next() else {
            return All::Nothing;
        };
        match first {
            Some(on) if states.all(|one| one == first) => All::Same(on),
            _ => All::Mixed,
        }
    }

    /// How far the switch of this group is.
    pub(super) fn progress(&self, group: u32) -> Option<String> {
        self.switches_group().filter(|one| *one == group)?;
        let run = self.groups.run.as_ref()?;
        let open = run.waiting.len() + self.on_their_way(run.id);
        Some(words::switching(run.on, run.total - open, run.total))
    }

    /// One sentence for all that did not work, as long as it is true.
    pub(super) fn failure(&self, group: u32, how: &How) -> Option<String> {
        let run = self.groups.run.as_ref().filter(|run| run.group == group)?;
        let failed = run.failed.iter().filter_map(|&number| {
            let one = self.things.get(number)?;
            Some((one.problem?, one))
        });
        let failed: Vec<_> = failed.collect();
        let mut problems = failed.iter().map(|(problem, _)| *problem);
        let first = problems.next()?;
        let same = problems.all(|one| one == first).then_some(first);
        let all: Vec<_> = failed.iter().map(|(_, one)| *one).collect();
        Some(words::not_switched(same, all.len(), &how.names(&all)))
    }
}
