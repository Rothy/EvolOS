//! The nets of a person, the plans in them and the views of their rooms: what they may be,
//! and what the chat has to hear of them. See
//! docs/adr/0057-the-net-of-automations.md#several-nets

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    vec::Vec,
};
use evolos_protocol::{
    AutomationEvent, KnownPlan, LastRun, Net, Plan, PlanState, RoomView, in_parts,
};

use crate::{
    devices::Devices,
    groups::Arriving,
    planned::{FIRST, Planned, SavedViews},
};

struct OneNet {
    net: Net,
    /// The chat knows the number.
    is_known: bool,
}

struct OnePlan {
    plan: Plan,
    /// How it goes, as of the last look.
    state: PlanState,
    last: Option<LastRun>,
    /// What the chat knows.
    shown: Option<KnownPlan>,
}

pub struct Nets {
    nets: BTreeMap<u32, OneNet>,
    plans: BTreeMap<u32, OnePlan>,
    /// Nothing here depends on them. They are only kept.
    views: SavedViews,
    last_view: u32,
    /// The last numbers that were given, also if what got them is gone or never was saved.
    last_net: u32,
    last_plan: u32,
    pub devices: Devices,
    pub arriving: Arriving,
    /// The rest of a net for the chat. Nothing else about nets comes in between.
    leaving: VecDeque<AutomationEvent>,
    changed_nets: BTreeSet<u32>,
    changed_plans: BTreeSet<u32>,
    /// Not there any more, but the chat still knows them.
    gone_nets: BTreeSet<u32>,
    gone_plans: BTreeSet<u32>,
    changed_views: BTreeSet<u32>,
    gone_views: BTreeSet<u32>,
    /// The views that the chat knows.
    shown_views: BTreeSet<u32>,
    /// Those that run have to follow.
    pub has_new_plans: bool,
    /// How many nets and plans the log knows.
    counted: (usize, usize),
}

impl Default for Nets {
    fn default() -> Self {
        let first = OneNet {
            net: Net::default(),
            is_known: false,
        };
        Nets {
            nets: BTreeMap::from([(FIRST, first)]),
            plans: BTreeMap::new(),
            views: SavedViews::new(),
            last_view: 0,
            last_net: FIRST,
            last_plan: 0,
            devices: Devices::default(),
            arriving: Arriving::default(),
            leaving: VecDeque::new(),
            changed_nets: BTreeSet::from([FIRST]),
            changed_plans: BTreeSet::new(),
            gone_nets: BTreeSet::new(),
            gone_plans: BTreeSet::new(),
            changed_views: BTreeSet::new(),
            gone_views: BTreeSet::new(),
            shown_views: BTreeSet::new(),
            has_new_plans: false,
            counted: (1, 0),
        }
    }
}

/// What a person says about them.
impl Nets {
    /// The number of the net and what is saved of it, if this can be. `all` has every answer
    /// that still waits.
    pub fn check(&mut self, number: Option<u32>, net: Net, all: &Planned) -> Option<(u32, Net)> {
        // One that somebody removed does not come back.
        if number.is_some_and(|number| !all.nets.contains_key(&number)) {
            return None;
        }
        let net = Net {
            name: net.name.trim().into(),
            ..net
        };
        if !net.is_good() {
            return None;
        }
        let given = number.or_else(|| self.last_net.checked_add(1))?;
        // It may be saved also if nobody hears of that, so no other one gets it.
        self.last_net = self.last_net.max(given);
        Some((given, net))
    }

    /// The number for a plan that can be.
    pub fn number_for_plan(&mut self, number: Option<u32>) -> Option<u32> {
        let given = number.or_else(|| self.last_plan.checked_add(1))?;
        self.last_plan = self.last_plan.max(given);
        Some(given)
    }

    pub fn number_for_view(&mut self, number: Option<u32>) -> Option<u32> {
        let given = number.or_else(|| self.last_view.checked_add(1))?;
        self.last_view = self.last_view.max(given);
        Some(given)
    }

    /// What counts now.
    pub fn known(&self) -> Planned {
        let nets = self.nets.iter();
        let plans = self.plans.iter();
        Planned {
            nets: nets
                .map(|(number, one)| (*number, one.net.clone()))
                .collect(),
            last_net: self.last_net,
            plans: plans
                .map(|(number, one)| (*number, one.plan.clone()))
                .collect(),
            last_plan: self.last_plan,
            views: self.views.clone(),
            last_view: self.last_view,
            ..Planned::default()
        }
    }

    pub fn net(&self, number: u32) -> Option<&Net> {
        self.nets.get(&number).map(|one| &one.net)
    }

    pub fn plans(&self) -> impl Iterator<Item = (u32, &Plan)> {
        self.plans.iter().map(|(number, one)| (*number, &one.plan))
    }

    pub fn views(&self) -> &SavedViews {
        &self.views
    }

    /// This is saved. `None` ends it, and all its plans and views.
    pub fn set_net(&mut self, number: u32, net: Option<Net>) {
        let is_known = self.nets.remove(&number).is_some_and(|old| old.is_known);
        if let Some(net) = net {
            // Also if it is the same, because somebody waits to hear of it.
            self.nets.insert(number, OneNet { net, is_known });
            self.changed_nets.insert(number);
            return;
        }
        if is_known {
            self.gone_nets.insert(number);
        }
        let own = self.plans.iter().filter(|(_, one)| one.plan.net == number);
        let own: Vec<u32> = own.map(|(number, _)| *number).collect();
        own.into_iter().for_each(|plan| self.set_plan(plan, None));
        let own = self.views.iter().filter(|(_, view)| view.net == number);
        let own: Vec<u32> = own.map(|(number, _)| *number).collect();
        own.into_iter().for_each(|view| self.set_view(view, None));
    }

    pub fn set_view(&mut self, number: u32, view: Option<RoomView>) {
        match view {
            Some(view) => {
                self.views.insert(number, view);
                self.changed_views.insert(number);
            }
            None => {
                self.views.remove(&number);
                if self.shown_views.remove(&number) {
                    self.gone_views.insert(number);
                }
            }
        }
    }

    pub fn set_plan(&mut self, number: u32, plan: Option<Plan>) {
        self.has_new_plans = true;
        let old = self.plans.remove(&number);
        let is_known = old.as_ref().is_some_and(|old| old.shown.is_some());
        let Some(plan) = plan else {
            if is_known {
                self.gone_plans.insert(number);
            }
            return;
        };
        let (state, last) = old
            .as_ref()
            .map_or((PlanState::Ready, None), |old| (old.state, old.last));
        let one = OnePlan {
            plan,
            state,
            last,
            shown: old.and_then(|old| old.shown),
        };
        self.plans.insert(number, one);
        self.changed_plans.insert(number);
    }

    /// These count from now on, and no others.
    pub fn remember(&mut self, new: Planned) {
        self.last_net = self.last_net.max(new.last_net);
        self.last_plan = self.last_plan.max(new.last_plan);
        self.last_view = self.last_view.max(new.last_view);
        let known = self.known();
        // First the new ones, because plans can change to them.
        for (number, net) in &new.nets {
            if known.nets.get(number) != Some(net) {
                self.set_net(*number, Some(net.clone()));
            }
        }
        for (number, plan) in &new.plans {
            if known.plans.get(number) != Some(plan) {
                self.set_plan(*number, Some(plan.clone()));
            }
        }
        for (number, view) in &new.views {
            if known.views.get(number) != Some(view) {
                self.set_view(*number, Some(view.clone()));
            }
        }
        let gone = known.views.keys();
        let gone = gone.filter(|number| !new.views.contains_key(number));
        gone.for_each(|number| self.set_view(*number, None));
        let gone = known
            .plans
            .keys()
            .filter(|number| !new.plans.contains_key(number));
        gone.for_each(|number| self.set_plan(*number, None));
        let gone = known
            .nets
            .keys()
            .filter(|number| !new.nets.contains_key(number));
        gone.for_each(|number| self.set_net(*number, None));
    }
}

/// What the log and the chat hear.
impl Nets {
    /// How it goes with a plan now.
    pub fn goes(&mut self, number: u32, state: PlanState, last: Option<LastRun>) {
        if let Some(one) = self.plans.get_mut(&number)
            && (one.state, one.last) != (state, last)
        {
            (one.state, one.last) = (state, last);
            self.changed_plans.insert(number);
        }
    }

    /// How many nets and plans there are, for a line in the log.
    pub fn counted(&mut self) -> (usize, usize) {
        self.counted = (self.nets.len(), self.plans.len());
        self.counted
    }

    /// How many there are, if these are other numbers than the last time.
    pub fn count(&mut self) -> Option<(usize, usize)> {
        let before = self.counted;
        (self.counted() != before).then_some(self.counted)
    }

    pub fn chat_connected(&mut self) {
        self.devices.chat_connected();
        self.gone_nets.clear();
        self.gone_plans.clear();
        self.gone_views.clear();
        self.shown_views.clear();
        self.nets.values_mut().for_each(|one| one.is_known = false);
        self.plans.values_mut().for_each(|one| one.shown = None);
        self.changed_nets = self.nets.keys().copied().collect();
        self.changed_plans = self.plans.keys().copied().collect();
        self.changed_views = self.views.keys().copied().collect();
    }

    /// Nobody waits for the rest any more, and nobody says it.
    pub fn chat_lost(&mut self) {
        self.leaving.clear();
        self.arriving = Arriving::default();
    }

    /// More parts of a net have to follow.
    pub fn is_telling(&self) -> bool {
        !self.leaving.is_empty()
    }

    pub fn next_part(&mut self) -> Option<AutomationEvent> {
        self.leaving.pop_front()
    }

    /// The devices, then the nets and then their plans and views, so the chat knows what each
    /// one is about.
    pub fn next_for_chat(&mut self) -> Option<AutomationEvent> {
        if self.is_telling() {
            return self.next_part();
        }
        if let Some(number) = self.gone_plans.pop_first() {
            return Some(AutomationEvent::PlanGone(number));
        }
        if let Some(number) = self.gone_views.pop_first() {
            return Some(AutomationEvent::ViewGone(number));
        }
        // A plan that the chat still has in this net can be in another one now, and has to
        // go there first.
        let is_empty = |net: &&u32| {
            let mut shown = self.plans.values().filter_map(|one| one.shown.as_ref());
            !shown.any(|shown| shown.plan.net == **net)
        };
        if let Some(number) = self.gone_nets.iter().find(is_empty).copied() {
            self.gone_nets.remove(&number);
            return Some(AutomationEvent::NetGone(number));
        }
        if let Some(event) = self.devices.next_for_chat() {
            return Some(event);
        }
        while let Some(number) = self.changed_nets.pop_first() {
            if let Some(one) = self.nets.get_mut(&number) {
                one.is_known = true;
                let parts = in_parts(&(number, &one.net)).into_iter();
                self.leaving = parts
                    .map(|(data, last)| AutomationEvent::Net { data, last })
                    .collect();
                return self.next_part();
            }
        }
        while let Some(number) = self.changed_plans.pop_first() {
            let Some(one) = self.plans.get_mut(&number) else {
                continue;
            };
            let known = KnownPlan {
                number,
                plan: one.plan.clone(),
                state: one.state,
                last: one.last,
            };
            if one.shown.as_ref() != Some(&known) {
                one.shown = Some(known.clone());
                return Some(AutomationEvent::Plan(known));
            }
        }
        while let Some(number) = self.changed_views.pop_first() {
            if let Some(view) = self.views.get(&number).cloned() {
                self.shown_views.insert(number);
                return Some(AutomationEvent::View { number, view });
            }
        }
        None
    }
}
