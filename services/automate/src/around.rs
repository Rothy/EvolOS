//! What is there for a plan: its start, its outputs, and whether they belong to its net.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    Group, Harm, Member, Net, Plan, PlanStart, PlanState, Target, ThingId, ThingKind,
};

use crate::{
    groups::Presence,
    kept::{Kept, of_owner},
    memory::Saved,
    running::{Output, Running, World},
    watching::Watching,
};

pub struct Around<'a> {
    pub things: &'a BTreeMap<ThingId, Kept>,
    pub watching: &'a Watching,
    /// Before everything was named, nothing is known to be gone.
    pub is_complete: bool,
}

impl World for Around<'_> {
    fn outputs(&self, plan: &Plan) -> Vec<ThingId> {
        let group = |number| self.watching.groups.get(number);
        let Some(net) = self.watching.nets.net(plan.net) else {
            return Vec::new();
        };
        let all = self.targets(&plan.target, group).into_iter();
        let own = all.filter(|kept| self.is_in(net, &kept.thing.id));
        own.map(|kept| kept.thing.id.clone()).collect()
    }

    fn has_start(&self, plan: &Plan) -> bool {
        let (PlanStart::Contact { thing: id, .. } | PlanStart::Value { sensor: id, .. }) =
            &plan.start
        else {
            return true;
        };
        let net = self.watching.nets.net(plan.net);
        net.is_some_and(|net| self.is_in(net, id))
    }

    fn output(&self, id: &ThingId) -> Option<Output> {
        let thing = &self.find_output(id)?.thing;
        Some(Output {
            is_on: thing.reported.or(thing.desired),
            is_harmless: thing.harm == Harm::Harmless,
        })
    }
}

impl<'a> Around<'a> {
    fn is_in(&self, net: &Net, id: &ThingId) -> bool {
        net.has(&id.owner, self.watching.nets.devices.tags(&id.owner))
    }

    fn find_output(&self, id: &ThingId) -> Option<&'a Kept> {
        let kept = self.things.get(id);
        kept.filter(|kept| kept.thing.kind == ThingKind::Output)
    }

    /// Whatever net they are in.
    fn targets<'b>(
        &self,
        target: &Target,
        group: impl Fn(u32) -> Option<&'b Group>,
    ) -> Vec<&'a Kept> {
        let ids: BTreeSet<&ThingId> = match target {
            Target::Output(id) => return self.find_output(id).into_iter().collect(),
            Target::You(_) => return Vec::new(),
            Target::Group(number) => {
                let members = group(*number).into_iter().flat_map(|group| &group.members);
                // The same one can come twice, as itself and with its device.
                let ids = members.flat_map(|member| {
                    let (one, all) = match member {
                        Member::Thing(id) => (self.things.get_key_value(id), None),
                        Member::Device(owner) => (None, Some(of_owner(self.things, *owner))),
                    };
                    let one = one.into_iter();
                    one.chain(all.into_iter().flatten()).map(|(id, _)| id)
                });
                ids.collect()
            }
        };
        ids.into_iter()
            .filter_map(|id| self.find_output(id))
            .collect()
    }

    /// Whether a person can say this now. `old` is what they change, and `all` has every
    /// answer that still waits.
    pub fn allows(&self, plan: &Plan, old: Option<&Plan>, all: &Saved) -> bool {
        let Some(net) = all.planned.nets.get(&plan.net) else {
            return false;
        };
        // What was there before can stay, or nobody could change the rest of it.
        let old = old.filter(|old| old.net == plan.net);
        let has_start = match &plan.start {
            PlanStart::At { .. } | PlanStart::Once { .. } | PlanStart::Sun { .. } => true,
            PlanStart::Contact { thing: id, .. } => {
                let was_there = old.is_some_and(
                    |old| matches!(&old.start, PlanStart::Contact { thing, .. } if thing == id),
                );
                let kept = self.things.get(id);
                let is_contact = kept.is_some_and(|kept| kept.thing.kind == ThingKind::Contact);
                was_there || is_contact && self.is_in(net, id)
            }
            PlanStart::Value { sensor: id, .. } => {
                let was_there = old.is_some_and(
                    |old| matches!(&old.start, PlanStart::Value { sensor, .. } if sensor == id),
                );
                let is_there = self.watching.presence(id) == Presence::There;
                was_there || is_there && self.is_in(net, id)
            }
        };
        let is_you = matches!(plan.target, Target::You(_));
        let had_target = is_you || old.is_some_and(|old| old.target == plan.target);
        let targets = self.targets(&plan.target, |number| all.groups.get(&number));
        let mut targets = targets.into_iter();
        plan.check().is_ok()
            && has_start
            && (had_target || targets.any(|kept| self.is_in(net, &kept.thing.id)))
    }

    /// How it goes with a plan. What a person has to change comes before what can pass by
    /// itself. With a group, one output is enough for each reason, apart from the net.
    pub fn state(&self, number: u32, plan: &Plan, running: &Running, now: Duration) -> PlanState {
        if !plan.runs {
            return PlanState::Stopped;
        }
        if running.is_missed(number) {
            return PlanState::Missed;
        }
        let (start, is_start_known) = match &plan.start {
            PlanStart::At { .. } | PlanStart::Once { .. } | PlanStart::Sun { .. } => {
                (Presence::There, true)
            }
            PlanStart::Contact { thing: id, .. } => match self.things.get(id) {
                Some(kept) if kept.thing.kind == ThingKind::Contact => {
                    let is_known = kept.thing.is_reached && kept.thing.reported.is_some();
                    (Presence::There, is_known)
                }
                _ => (Presence::Gone, false),
            },
            PlanStart::Value { sensor: id, .. } => {
                let is_known = self.watching.is_measured(id) && running.knows_value(id, now);
                (self.watching.presence(id), is_known)
            }
        };
        if start == Presence::Gone && self.is_complete {
            return PlanState::StartGone;
        }
        let group = |number| self.watching.groups.get(number);
        let targets = self.targets(&plan.target, group);
        let is_you = matches!(plan.target, Target::You(_));
        if targets.is_empty() && !is_you && self.is_complete {
            return PlanState::TargetGone;
        }
        let net = self.watching.nets.net(plan.net);
        let is_in = |id: &ThingId| net.is_some_and(|net| self.is_in(net, id));
        let has_targets = !targets.is_empty();
        let own = targets.into_iter().filter(|kept| is_in(&kept.thing.id));
        let own: Vec<&Kept> = own.collect();
        let any = |is_so: fn(&Kept) -> bool| own.iter().any(|kept| is_so(kept));
        let has_time = match plan.start {
            PlanStart::Sun { .. } => running.has_sun(),
            _ if plan.start.is_time() || plan.between.is_some() => running.has_time(),
            _ => true,
        };
        if !self.has_start(plan) || has_targets && own.is_empty() {
            PlanState::NotInNet
        } else if any(|kept| kept.thing.harm != Harm::Harmless) {
            PlanState::MayHarm
        } else if any(|kept| kept.is_named && !kept.thing.may_switch) {
            PlanState::NotAllowed
        } else if !has_time {
            PlanState::NoTime
        } else if !is_start_known {
            PlanState::StartAway
        } else if !has_targets && !is_you || any(|kept| !kept.thing.is_reached) {
            PlanState::TargetAway
        } else if running.is_running(number) {
            PlanState::Running
        } else {
            PlanState::Ready
        }
    }
}
