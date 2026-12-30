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

/// The last use of the switch of a group. The runs of several groups stand in a queue.
pub(crate) struct Run {
    pub group: u32,
    pub on: bool,
    /// The things whose wishes have not left yet, and which of them need a yes.
    pub waiting: Vec<(u32, bool)>,
    began: Duration,
    /// All that it switches.
    total: usize,
    /// Those that did not work.
    pub failed: Vec<u32>,
    /// Those whose wishes never left.
    pub dropped: Vec<u32>,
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

    /// Switches exactly these, after what other groups still wait for. Of each it says
    /// whether device management asks for a yes. It knows only one question at a time, so
    /// the next one of these waits for the answer to the one before.
    pub fn switch_group(&mut self, group: u32, on: bool, things: Vec<(ThingId, bool)>) {
        let mut waiting: Vec<(u32, bool)> = Vec::new();
        let mut dropped = Vec::new();
        let mut known = BTreeSet::new();
        for (id, needs_yes) in things {
            let number = self.things.number_of(&id);
            let Some(number) = number.filter(|number| known.insert(*number)) else {
                continue;
            };
            let Some(one) = self.things.get_mut(number) else {
                continue;
            };
            (one.problem, one.answer) = (None, None);
            if self
                .things
                .get(number)
                .is_some_and(|one| self.may_switch(one))
            {
                waiting.push((number, needs_yes));
            } else {
                dropped.push(number);
            }
        }
        // What a person wants last counts, for a thing and for a group.
        self.forget_in_runs(|number| known.contains(&number));
        self.groups.runs.retain(|run| run.group != group);
        if known.is_empty() && !self.is_switching(group) {
            return;
        }
        self.unanswered.clear();
        self.did_with(Action::SwitchGroup(group, on));
        self.groups.runs.push(Run {
            group,
            on,
            total: waiting.len() + self.on_their_way(group),
            waiting,
            began: self.now,
            failed: Vec::new(),
            dropped,
        });
        self.follow_dropped();
        self.go_on_with_groups();
    }

    /// Whether not all wishes of this group are answered yet.
    pub fn is_switching(&self, group: u32) -> bool {
        let is_waiting = |run: &Run| !run.waiting.is_empty();
        self.run_of(group).is_some_and(is_waiting) || self.on_their_way(group) > 0
    }

    pub(crate) fn is_switching_any(&self) -> bool {
        self.groups.runs.iter().any(|run| !run.waiting.is_empty())
            || self.wishes.iter().any(|wish| wish.group.is_some())
    }

    /// Drops what has not left yet of this group, and says so there. The rest runs to its
    /// end.
    pub fn stop_group(&mut self, group: u32) {
        let mut runs = self.groups.runs.iter_mut();
        if let Some(run) = runs.find(|run| run.group == group) {
            run.total -= run.waiting.len();
            let waiting = core::mem::take(&mut run.waiting).into_iter();
            run.dropped.extend(waiting.map(|(number, _)| number));
        }
        self.follow_dropped();
    }

    fn run_of(&self, group: u32) -> Option<&Run> {
        self.groups.runs.iter().find(|run| run.group == group)
    }

    /// The thing behind the number of a switch.
    pub fn thing_of(&self, number: u32) -> Option<&ThingId> {
        self.things.id_of(number)
    }

    fn on_their_way(&self, group: u32) -> usize {
        let wishes = self.wishes.iter();
        wishes.filter(|wish| wish.group == Some(group)).count()
    }

    /// Sends as many wishes as there is room for, the oldest ones first.
    pub(crate) fn go_on_with_groups(&mut self) {
        loop {
            let of_groups = self.wishes.iter().filter(|wish| wish.group.is_some());
            if of_groups.count() >= MOST_AT_ONCE {
                return;
            }
            let mut wishes = self.wishes.iter();
            let is_asking = wishes.any(|wish| wish.needs_yes || wish.is_asked_now());
            let may_go = |&(number, needs_yes): &(u32, bool)| {
                // One wish after the other, or nobody knows which one an answer means.
                !(needs_yes && is_asking) && self.wish_for(number).is_none()
            };
            let mut runs = self.groups.runs.iter().enumerate();
            let next = runs.find_map(|(at, run)| Some((at, run.waiting.iter().position(may_go)?)));
            let Some((at, place)) = next else {
                return;
            };
            let run = &mut self.groups.runs[at];
            let (group, on) = (run.group, run.on);
            let (number, needs_yes) = run.waiting.remove(place);
            // An older wish for it can have failed meanwhile.
            run.failed.retain(|one| *one != number);
            let one = self.things.get(number);
            let may_switch = one.is_some_and(|one| self.may_switch(one));
            if let Some(one) = self.things.get_mut(number).filter(|_| may_switch) {
                (one.problem, one.answer) = (None, None);
            }
            if !(may_switch && self.send_wish(number, on, Some(group), needs_yes)) {
                let run = &mut self.groups.runs[at];
                run.total -= 1;
                run.dropped.push(number);
                self.follow_dropped();
            }
        }
    }

    /// The person wants something else for these now.
    pub(crate) fn forget_in_runs(&mut self, is_forgotten: impl Fn(u32) -> bool) {
        for run in &mut self.groups.runs {
            let count = run.waiting.len();
            run.waiting.retain(|(number, _)| !is_forgotten(*number));
            run.total -= count - run.waiting.len();
            run.failed.retain(|number| !is_forgotten(*number));
            run.dropped.retain(|number| !is_forgotten(*number));
        }
    }

    /// What was dropped can be so anyway now, and then nobody has to hear of it.
    pub(crate) fn follow_dropped(&mut self) {
        let (things, wishes) = (&self.things, &self.wishes);
        for run in &mut self.groups.runs {
            let on = run.on;
            run.dropped.retain(|number| {
                // An older wish on its way can still turn it round.
                let mut wishes = wishes.iter();
                let will_be = wishes.find(|wish| wish.number == *number);
                let is = things.get(*number).and_then(|one| one.reported);
                is != Some(on) || will_be.is_some_and(|wish| wish.on != on)
            });
        }
    }

    pub(crate) fn waits_in_group(&self, number: u32) -> bool {
        let mut runs = self.groups.runs.iter();
        runs.any(|run| run.waiting.iter().any(|(one, _)| *one == number))
    }

    /// A wish of a group did not work.
    pub(crate) fn note_failure(&mut self, group: u32, number: u32) {
        let mut runs = self.groups.runs.iter_mut();
        if let Some(run) = runs.find(|run| run.group == group) {
            run.failed.push(number);
        }
    }

    pub(crate) fn end_late_groups(&mut self) {
        let now = self.now;
        let mut late = Vec::new();
        for run in &mut self.groups.runs {
            if now.saturating_sub(run.began) >= LONGEST {
                let own = core::mem::take(&mut run.waiting).into_iter();
                let own: Vec<u32> = own.map(|(number, _)| number).collect();
                run.failed.extend(&own);
                late.extend(own);
            }
        }
        for number in late {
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
        let run = self.run_of(group).filter(|_| self.is_switching(group))?;
        let open = run.waiting.len() + self.on_their_way(group);
        Some(words::switching(run.on, run.total - open, run.total))
    }

    /// One sentence for all that did not work, and one for all that was dropped, as long
    /// as it is true.
    pub(super) fn failure(&self, group: u32, how: &How) -> Option<String> {
        let run = self.run_of(group)?;
        let mut texts = Vec::new();
        let failed = run.failed.iter().filter_map(|&number| {
            let one = self.things.get(number)?;
            Some((one.problem?, one))
        });
        let failed: Vec<_> = failed.collect();
        let mut problems = failed.iter().map(|(problem, _)| *problem);
        if let Some(first) = problems.next() {
            let same = problems.all(|one| one == first).then_some(first);
            let all: Vec<_> = failed.iter().map(|(_, one)| *one).collect();
            texts.push(words::not_switched(same, all.len(), &how.names(&all)));
        }
        let dropped = run.dropped.iter();
        let dropped: Vec<_> = dropped.filter_map(|one| self.things.get(*one)).collect();
        if !dropped.is_empty() {
            texts.push(words::dropped(dropped.len(), &how.names(&dropped)));
        }
        (!texts.is_empty()).then(|| texts.join(" "))
    }
}
