//! Brings automations to the devices that can carry them out by themselves, so that they work
//! while EvolOS is off. It knows what each device has, and asks for one change after the
//! other. Where a device has a rule, EvolOS leaves that automation alone.

mod fit;

use alloc::collections::{BTreeMap, BTreeSet};
use core::time::Duration;
use evolos_protocol::{ControlProblem, ControlRequest, OutputRule, Plan, RuleWhen, ThingId};
use serde::{Deserialize, Serialize};

pub use fit::rule_of;

/// The device may answer next time.
const SOON: Duration = Duration::from_secs(60);
/// A person has to do something first, such as giving the device a right.
const LATER: Duration = Duration::from_secs(60 * 60);
/// These numbers never belong to a wish of [`crate::wishes::Wishes`].
const OWN: u32 = 1 << 31;

/// Part of what is saved, so it keeps its form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub plan: u32,
    pub rule: OutputRule,
}

/// The rules that Automation gave to devices, by their outputs.
pub type Places = BTreeMap<ThingId, Placed>;

/// What an output should do by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub plan: u32,
    pub rule: OutputRule,
    /// EvolOS is still busy with this automation, so it cannot move yet.
    pub is_running: bool,
}

/// What is measured now.
pub trait Now {
    fn is_on(&self, output: &ThingId) -> Option<bool>;
    /// In thousandths.
    fn value(&self, sensor: &ThingId) -> Option<i32>;
    /// Somebody wants to switch it at this moment.
    fn is_switching(&self, output: &ThingId) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    Keep(Option<OutputRule>),
    Resume,
}

struct Open {
    /// `None` until it left.
    number: Option<u32>,
    output: ThingId,
    ask: Ask,
}

#[derive(Default)]
pub struct Placing {
    places: Places,
    /// What devices said on this channel. What is not in here, nobody knows.
    known: BTreeMap<ThingId, Option<OutputRule>>,
    /// Only one at a time.
    open: Option<Open>,
    /// What did not work, and when to try the same once more.
    again: BTreeMap<ThingId, (Ask, Duration)>,
    /// Somebody may have switched these, and then their rule waits.
    held: BTreeSet<ThingId>,
    last_number: u32,
    has_news: bool,
}

/// The rules that devices should have. An output with more than one automation stays with
/// EvolOS, because a device would let only one of them have it.
pub fn wanted<'a>(
    plans: impl Iterator<Item = (u32, &'a Plan)>,
    outputs_of: impl Fn(&Plan) -> alloc::vec::Vec<ThingId>,
    is_harmless: impl Fn(&ThingId) -> bool,
    is_running: impl Fn(u32) -> bool,
) -> BTreeMap<ThingId, Wanted> {
    let mut used: BTreeMap<ThingId, usize> = BTreeMap::new();
    let mut all = BTreeMap::new();
    for (plan, one) in plans.filter(|(_, plan)| plan.runs) {
        let outputs = outputs_of(one);
        for output in &outputs {
            *used.entry(output.clone()).or_default() += 1;
        }
        if let Some((output, rule)) = rule_of(one)
            && outputs.contains(&output)
            && is_harmless(&output)
        {
            let is_running = is_running(plan);
            let wanted = Wanted {
                plan,
                rule,
                is_running,
            };
            all.insert(output, wanted);
        }
    }
    all.retain(|output, _| used.get(output) == Some(&1));
    all
}

/// Whether the output already is as the rule wants it. Only then can the rule go on without
/// taking back what a person has switched.
fn is_as_wanted(rule: &OutputRule, output: &ThingId, now: &impl Now) -> bool {
    let Some(is_on) = now.is_on(output) else {
        return false;
    };
    match &rule.when {
        RuleWhen::Pressed { .. } => !is_on,
        RuleWhen::Measured { sensor, on, off } => {
            let is_up = on > off;
            let reached = |value: i32, limit: i32, up: bool| {
                if up { value >= limit } else { value <= limit }
            };
            now.value(sensor).is_some_and(|value| match is_on {
                true => reached(value, *on, is_up),
                false => reached(value, *off, !is_up),
            })
        }
        RuleWhen::Repeat { .. } | RuleWhen::Other => false,
    }
}

/// What is saved.
impl Placing {
    pub fn places(&self) -> &Places {
        &self.places
    }

    pub fn remember(&mut self, places: Places) {
        self.places = places;
    }

    /// Whether there is something new to save.
    pub fn take_news(&mut self) -> bool {
        core::mem::take(&mut self.has_news)
    }

    fn place(&mut self, output: &ThingId, placed: Option<Placed>) {
        if self.places.get(output) == placed.as_ref() {
            return;
        }
        self.has_news = true;
        match placed {
            Some(placed) => _ = self.places.insert(output.clone(), placed),
            None => _ = self.places.remove(output),
        }
    }
}

/// What device management says.
impl Placing {
    /// Everything comes again. What was on its way can have worked.
    pub fn disconnected(&mut self) {
        self.known.clear();
        self.open = None;
        self.again.clear();
        self.held.clear();
    }

    pub fn end_role(&mut self) {
        *self = Placing {
            last_number: self.last_number,
            ..Placing::default()
        };
    }

    pub fn told(&mut self, output: ThingId, rule: Option<OutputRule>) {
        if !self.known.contains_key(&output) && rule.is_some() {
            // Nobody knows what happened to it before.
            self.held.insert(output.clone());
        }
        if self.known.get(&output) != Some(&rule) {
            self.again.remove(&output);
            self.known.insert(output, rule);
        }
    }

    pub fn gone(&mut self, output: &ThingId) {
        self.known.remove(output);
        self.held.remove(output);
    }

    /// EvolOS has switched it, for a person or for another automation.
    pub fn switched(&mut self, output: &ThingId) {
        if self.places.contains_key(output) {
            self.held.insert(output.clone());
        }
    }

    /// The answer to a request. False if it belongs to something else, or to nothing.
    pub fn answered(
        &mut self,
        number: u32,
        result: Result<(), ControlProblem>,
        now: Duration,
    ) -> bool {
        let is_it = |open: &mut Open| open.number == Some(number);
        let Some(open) = self.open.take_if(is_it) else {
            return false;
        };
        let Open { output, ask, .. } = open;
        match (result, ask) {
            (Ok(()), Ask::Resume) => _ = self.held.remove(&output),
            (Ok(()), Ask::Keep(rule)) => {
                if rule.is_none() {
                    self.place(&output, None);
                }
                self.held.remove(&output);
                self.known.insert(output, rule);
            }
            (Err(problem), ask) => {
                let wait = match problem {
                    ControlProblem::Unreachable
                    | ControlProblem::Unconfirmed
                    | ControlProblem::Busy
                    | ControlProblem::Passive
                    | ControlProblem::Changed => SOON,
                    _ => LATER,
                };
                // The device never had it, so EvolOS has to carry it out.
                let is_new = self.known.get(&output) == Some(&None);
                if is_new && problem != ControlProblem::Unconfirmed {
                    self.place(&output, None);
                }
                self.again.insert(output, (ask, now + wait));
            }
        }
        true
    }
}

/// What happens next.
impl Placing {
    /// Whether EvolOS carries out this automation itself.
    pub fn runs_here(&self, number: u32, plan: &Plan) -> bool {
        let Some((output, _)) = rule_of(plan) else {
            return true;
        };
        let placed = self.places.get(&output);
        let Some(placed) = placed.filter(|placed| placed.plan == number) else {
            return true;
        };
        match self.known.get(&output) {
            // It most likely has it, and does it right now.
            None => false,
            Some(Some(rule)) if *rule == placed.rule => false,
            Some(_) => !self.is_open(&output),
        }
    }

    /// The device said that it does it, so it also works without EvolOS.
    pub fn is_on_device(&self, number: u32, plan: &Plan) -> bool {
        let is_there = |(output, rule): (ThingId, OutputRule)| {
            let placed = self.places.get(&output);
            placed.is_some_and(|placed| placed.plan == number)
                && self.known.get(&output) == Some(&Some(rule))
        };
        rule_of(plan).is_some_and(is_there)
    }

    fn is_open(&self, output: &ThingId) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| open.output == *output)
    }

    /// Finds the next change, if none is on its way. `wanted` is all that devices should do.
    pub fn look(&mut self, wanted: &BTreeMap<ThingId, Wanted>, now: Duration, is: &impl Now) {
        // What has not left yet can be out of date.
        self.open.take_if(|open| open.number.is_none());
        let all: BTreeSet<ThingId> = self.places.keys().chain(wanted.keys()).cloned().collect();
        for output in &all {
            if !self.is_open(output) {
                self.settle(output, wanted.get(output));
            }
        }
        if self.open.is_some() {
            return;
        }
        let mut asks = all.into_iter().filter_map(|output| {
            let ask = self.missing(&output, wanted.get(&output), is)?;
            (!self.has_to_wait(&output, &ask, now)).then_some((output, ask))
        });
        self.open = asks.next().map(|(output, ask)| Open {
            number: None,
            output,
            ask,
        });
    }

    fn has_to_wait(&self, output: &ThingId, ask: &Ask, now: Duration) -> bool {
        let again = self.again.get(output);
        again.is_some_and(|(before, at)| before == ask && now < *at)
    }

    /// The rule that the device has is the one that Automation gave it.
    fn is_ours(&self, output: &ThingId) -> bool {
        let placed = self.places.get(output).map(|placed| &placed.rule);
        placed.is_some_and(|rule| self.known.get(output) == Some(&Some(rule.clone())))
    }

    /// Notes what the device has by now.
    fn settle(&mut self, output: &ThingId, wanted: Option<&Wanted>) {
        let Some(known) = self.known.get(output) else {
            return;
        };
        if let Some(wanted) = wanted.filter(|wanted| known.as_ref() == Some(&wanted.rule)) {
            let placed = Placed {
                plan: wanted.plan,
                rule: wanted.rule.clone(),
            };
            self.place(output, Some(placed));
        } else if !self.is_ours(output) {
            // Somebody gave the device another rule, or took this one away.
            self.place(output, None);
        }
    }

    /// What this output needs to do what it should. Only after [`Placing::settle`].
    fn missing(&self, output: &ThingId, wanted: Option<&Wanted>, is: &impl Now) -> Option<Ask> {
        let known = self.known.get(output)?;
        match wanted {
            Some(wanted) if known.as_ref() == Some(&wanted.rule) => {
                let can_go_on = self.held.contains(output)
                    && !is.is_switching(output)
                    && is_as_wanted(&wanted.rule, output, is);
                can_go_on.then_some(Ask::Resume)
            }
            Some(wanted) if known.is_none() || self.is_ours(output) => {
                (!wanted.is_running).then(|| Ask::Keep(Some(wanted.rule.clone())))
            }
            None if self.is_ours(output) => Some(Ask::Keep(None)),
            _ => None,
        }
    }

    /// Leaves now.
    pub fn next(&mut self, wanted: &BTreeMap<ThingId, Wanted>) -> Option<ControlRequest> {
        let open = self.open.as_mut().filter(|open| open.number.is_none())?;
        self.last_number = self.last_number.wrapping_add(1) & !OWN;
        let id = self.last_number | OWN;
        open.number = Some(id);
        let output = open.output.clone();
        let rule = match open.ask.clone() {
            Ask::Resume => return Some(ControlRequest::Resume { id, output }),
            Ask::Keep(rule) => rule,
        };
        let instead_of = self.known.get(&output).cloned().flatten();
        // From here on, the device may have it.
        if let (Some(rule), None, Some(wanted)) = (&rule, &instead_of, wanted.get(&output)) {
            let placed = Placed {
                plan: wanted.plan,
                rule: rule.clone(),
            };
            self.place(&output, Some(placed));
        }
        Some(ControlRequest::KeepRule {
            id,
            output,
            rule,
            instead_of,
        })
    }

    /// A request is on its way. Device management takes only a few at once.
    pub fn is_asking(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.number.is_some())
    }

    /// A device is about to get or to lose a rule.
    pub fn is_moving(&self) -> bool {
        let mut open = self.open.iter();
        open.any(|open| open.number.is_some() && open.ask != Ask::Resume)
    }

    /// When the next try is due.
    pub fn deadline(&self, now: Duration) -> Option<Duration> {
        let times = self.again.values().map(|(_, at)| *at);
        times.filter(|at| *at > now).min()
    }
}

#[cfg(test)]
mod tests;
