//! What an automation has to tell the person. It stands above every view as an alert until
//! they have seen it.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_elements::content::Tone;
use evolos_protocol::{AutomationRequest, KnownPlan, PlanDoes, PlanStart, PlanState, Target};

use super::{paths::Names, state::Page, words};
use crate::{alerts::Alert, nets::About, state::Automation};

/// When a plan told something last. `None` if that should have been while EvolOS was off.
pub(crate) type Told = Option<Duration>;

fn told_by(known: &KnownPlan) -> Option<Told> {
    if known.plan.does != PlanDoes::Tells {
        return None;
    }
    if known.state == PlanState::Missed {
        return Some(None);
    }
    known.last.map(|last| Some(last.at))
}

impl Automation {
    /// The plans of all nets with something that the person has not seen yet.
    pub(crate) fn plans_with_news(&self) -> Vec<u32> {
        let plans = self.nets.plans().filter(|known| {
            let seen = self.told_seen.get(&known.number);
            told_by(known).is_some_and(|told| seen != Some(&told))
        });
        plans.map(|known| known.number).collect()
    }

    pub(crate) fn alert_of_plan(&self, number: u32) -> Option<Alert> {
        let known = self.nets.plan(number)?;
        let plan = &known.plan;
        let Target::You(wanted) = &plan.target else {
            return None;
        };
        let told = told_by(known)?;
        let is_over = told.is_none() || self.is_over(&plan.start);
        let is_tried = told.is_some_and(|at| self.nets.was_tried(number, at));
        let said = self.said(
            &Names::new(self),
            Some(&plan.start),
            Some(&plan.target),
            plan.does,
            plan.between,
        );
        let happened = words::happened(said.begins, said.start.as_deref(), &said.value);
        let when = match (told, &plan.start) {
            _ if is_tried => String::from(words::WAS_TRIED),
            (Some(at), _) => words::told_at(at, &self.net.clock(self.now)),
            (None, PlanStart::Once { day, minute }) => words::was_for(*day, *minute, self.today()),
            (None, _) => return None,
        };
        let (title, text) = match happened {
            Some(happened) if wanted.is_empty() => (happened, when),
            Some(happened) if !is_tried => (wanted.clone(), words::because(&happened, &when)),
            _ => (wanted.clone(), when),
        };
        Some(Alert {
            title,
            text,
            tone: Tone::Info,
            // A single time is over, and there is nothing left to look at.
            can_show: !is_over,
        })
    }

    /// Whether it is a single time that is over, so that it never starts again.
    fn is_over(&self, start: &PlanStart) -> bool {
        match (start, self.day_and_minute()) {
            (PlanStart::Once { day, minute }, Some(now)) => (*day, *minute) <= now,
            _ => false,
        }
    }

    /// The person has seen it. Nobody needs a single time after that.
    pub(crate) fn see_told(&mut self, number: u32) {
        let Some(known) = self.nets.plan(number) else {
            return;
        };
        let Some(told) = told_by(known) else {
            return;
        };
        let is_over = told.is_none() || self.is_over(&known.plan.start);
        self.told_seen.insert(number, told);
        if !is_over || !self.may_change_nets() {
            return;
        }
        let id = self.next_id();
        self.nets.begin(id, About::Gone(number), self.now);
        self.effects
            .push(AutomationRequest::RemovePlan { id, number });
    }

    /// Goes to the automation that has told something.
    pub(crate) fn show_told(&mut self, number: u32) {
        let Some(known) = self.nets.plan(number) else {
            return;
        };
        let net = known.plan.net;
        self.nets.choose(net);
        self.net.page = Page::Net;
        self.put_choice_aside();
        self.net.asked = None;
        self.select_plan(number);
    }
}
