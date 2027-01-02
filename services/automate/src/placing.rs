//! Brings automations to the devices that can carry them out by themselves, so that they work
//! while EvolOS is off. It knows what each device has, and asks for one change after the
//! other. Where a device has a rule, EvolOS leaves that automation alone.

mod fit;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    ControlProblem, ControlRequest, OutputRule, Plan, RuleWhen, Target, ThingId,
};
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

/// The rules from here that devices may have, by their outputs. There are two while nobody
/// knows whether the device has taken the newer one, which is the last.
pub type Places = BTreeMap<ThingId, Vec<Placed>>;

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

/// What a device said about one output.
struct Known {
    rule: Option<OutputRule>,
    /// Somebody else has switched the output, and the rule does nothing until it counts again.
    waits: bool,
    /// What is measured can be from before this. It says that a lamp is off that somebody has
    /// just turned on.
    is_ahead: bool,
    /// The firmware keeps the rule, but cannot make it count again. Somebody has installed an
    /// older one.
    is_too_old: bool,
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
    known: BTreeMap<ThingId, Known>,
    /// Only one at a time.
    open: Option<Open>,
    /// What did not work, and when to try the same once more.
    again: BTreeMap<ThingId, (Ask, Duration)>,
    last_number: u32,
    has_news: bool,
}

/// The rules that devices should have. An output with more than one automation stays with
/// EvolOS, because a device would let only one of them have it.
pub fn wanted<'a>(
    plans: impl Iterator<Item = (u32, &'a Plan)>,
    outputs_of: impl Fn(&Plan) -> Vec<ThingId>,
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

/// Whether a value counts for this limit, or lies beyond it.
fn reached(value: i32, limit: i32, up: bool) -> bool {
    if up { value >= limit } else { value <= limit }
}

/// A new rule begins with the output off. So it must be off already, and the rule must not
/// turn it on at once, because somebody can have turned it off just now.
fn can_begin(rule: &OutputRule, output: &ThingId, now: &impl Now) -> bool {
    let stays_off = match &rule.when {
        RuleWhen::Pressed { .. } => true,
        RuleWhen::Measured { sensor, on, off } => now
            .value(sensor)
            .is_some_and(|value| !reached(value, *on, on > off)),
        RuleWhen::Repeat { .. } | RuleWhen::Other => false,
    };
    stays_off && now.is_on(output) == Some(false)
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

    fn place(&mut self, output: &ThingId, placed: Vec<Placed>) {
        let before = self.places.get(output).map_or(&[][..], Vec::as_slice);
        if before == placed {
            return;
        }
        self.has_news = true;
        if placed.is_empty() {
            self.places.remove(output);
        } else {
            self.places.insert(output.clone(), placed);
        }
    }

    /// Forgets the rules that the device does not have. True if it has lost one from here.
    fn clean(&mut self, output: &ThingId) -> bool {
        let (Some(known), Some(placed)) = (self.known.get(output), self.places.get(output)) else {
            return false;
        };
        let has = |placed: &&Placed| known.rule.as_ref() == Some(&placed.rule);
        let left: Vec<Placed> = placed.iter().filter(has).take(1).cloned().collect();
        let is_lost = known.rule.is_none();
        self.place(output, left);
        is_lost
    }
}

/// What device management says.
impl Placing {
    /// Everything comes again. What was on its way can have worked.
    pub fn disconnected(&mut self) {
        self.known.clear();
        self.open = None;
        self.again.clear();
    }

    pub fn end_role(&mut self) {
        *self = Placing {
            last_number: self.last_number,
            ..Placing::default()
        };
    }

    /// With `waits`, somebody else has switched the output, and its rule does nothing.
    /// What was measured at the same time comes right after this.
    pub fn told(&mut self, output: ThingId, rule: Option<OutputRule>, waits: bool) {
        let known = Known {
            rule,
            waits,
            is_ahead: true,
            is_too_old: false,
        };
        self.known.insert(output, known);
    }

    /// The output says how it is now.
    pub fn measured(&mut self, output: &ThingId) {
        if let Some(known) = self.known.get_mut(output) {
            known.is_ahead = false;
        }
    }

    pub fn gone(&mut self, output: &ThingId) {
        self.known.remove(output);
    }

    /// EvolOS has switched it, for a person or for another automation. The device says so
    /// too, but only later. With `is_ahead`, what is measured is from before that.
    pub fn switched(&mut self, output: &ThingId, is_ahead: bool) {
        if let Some(known) = self.known.get_mut(output) {
            (known.waits, known.is_ahead) = (true, is_ahead);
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
        let problem = match (result, &ask) {
            (Ok(()), Ask::Resume) => {
                if let Some(known) = self.known.get_mut(&output) {
                    known.waits = false;
                }
                None
            }
            (Ok(()), Ask::Keep(rule)) => {
                let known = Known {
                    rule: rule.clone(),
                    waits: false,
                    is_ahead: false,
                    is_too_old: false,
                };
                self.known.insert(output.clone(), known);
                None
            }
            // It may have it or not. The device says it anew.
            (Err(ControlProblem::Unconfirmed), Ask::Keep(_)) => {
                self.known.remove(&output);
                Some(ControlProblem::Unconfirmed)
            }
            (Err(ControlProblem::TooOld), Ask::Resume) => {
                if let Some(known) = self.known.get_mut(&output) {
                    known.is_too_old = true;
                }
                Some(ControlProblem::TooOld)
            }
            (Err(problem), _) => Some(problem),
        };
        self.clean(&output);
        if let Some(problem) = problem {
            let wait = match problem {
                ControlProblem::Unreachable
                | ControlProblem::Unconfirmed
                | ControlProblem::Busy
                | ControlProblem::Passive
                | ControlProblem::Changed => SOON,
                _ => LATER,
            };
            self.again.insert(output, (ask, now + wait));
        } else {
            self.again.remove(&output);
        }
        true
    }
}

/// What happens next.
impl Placing {
    /// The rule from here that the device has, or may have.
    fn has(&self, output: &ThingId) -> Option<&Placed> {
        let placed = self.places.get(output)?;
        match self.known.get(output) {
            Some(Known {
                rule: Some(rule), ..
            }) => placed.iter().find(|one| one.rule == *rule),
            Some(_) if !self.is_open(output) => None,
            // It is on its way, or nobody has heard of the device yet.
            _ => placed.last(),
        }
    }

    /// Whether EvolOS carries out this automation itself. As long as the device does what
    /// was said before, both would switch the same output.
    pub fn runs_here(&self, number: u32, plan: &Plan) -> bool {
        let Target::Output(output) = &plan.target else {
            return true;
        };
        let has = self.has(output);
        has.is_none_or(|has| has.plan != number && rule_of(plan).is_none())
    }

    /// The device said that it does it, so it also works without EvolOS.
    pub fn is_on_device(&self, plan: &Plan) -> bool {
        rule_of(plan).is_some_and(|(output, rule)| {
            let known = self.known.get(&output);
            known.is_some_and(|known| known.rule == Some(rule)) && self.is_ours(&output)
        })
    }

    /// The device still does what was said before the last change.
    pub fn is_behind(&self, number: u32, plan: &Plan) -> bool {
        let Target::Output(output) = &plan.target else {
            return false;
        };
        let Some(has) = self.has(output) else {
            return false;
        };
        if !plan.runs {
            return has.plan == number;
        }
        let is_right = rule_of(plan).is_some_and(|(_, rule)| rule == has.rule);
        !is_right && !self.runs_here(number, plan)
    }

    /// The device decides about this output now, by a rule from here.
    pub fn does_itself(&self, output: &ThingId) -> bool {
        let known = self.known.get(output);
        known.is_some_and(|known| !known.waits) && self.is_ours(output)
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
                self.settle(output, wanted.get(output), now);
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

    /// The device said that it has a rule, and it is from here.
    fn is_ours(&self, output: &ThingId) -> bool {
        let known = self.known.get(output);
        known.is_some_and(|known| known.rule.is_some()) && self.has(output).is_some()
    }

    /// Notes what the device has by now.
    fn settle(&mut self, output: &ThingId, wanted: Option<&Wanted>, now: Duration) {
        let Some(known) = self.known.get(output) else {
            return;
        };
        if let Some(wanted) = wanted.filter(|wanted| known.rule.as_ref() == Some(&wanted.rule)) {
            let placed = Placed {
                plan: wanted.plan,
                rule: wanted.rule.clone(),
            };
            self.place(output, Vec::from([placed]));
            return;
        }
        let last = self.places.get(output).and_then(|placed| placed.last());
        let last = last.map(|placed| Ask::Keep(Some(placed.rule.clone())));
        if self.clean(output)
            && let Some(last) = last
        {
            // One that loses it each time must not write it again and again.
            self.again.insert(output.clone(), (last, now + SOON));
        }
    }

    /// What this output needs to do what it should. Only after [`Placing::settle`].
    fn missing(&self, output: &ThingId, wanted: Option<&Wanted>, is: &impl Now) -> Option<Ask> {
        let known = self.known.get(output)?;
        if known.is_ahead || is.is_switching(output) {
            return None;
        }
        // Each change turns the output off. If a person may have it on, the rule waits, so
        // there is time. While the device is not reached, nobody knows it.
        let can_change = !known.waits || is.is_on(output) == Some(false);
        match wanted {
            // The rule would do nothing for ever. Without it, EvolOS carries out the automation.
            Some(wanted) if known.rule.as_ref() == Some(&wanted.rule) && known.is_too_old => {
                can_change.then_some(Ask::Keep(None))
            }
            Some(wanted) if known.rule.as_ref() == Some(&wanted.rule) => {
                let can_go_on = known.waits && is_as_wanted(&wanted.rule, output, is);
                can_go_on.then_some(Ask::Resume)
            }
            Some(wanted) if wanted.is_running => None,
            Some(wanted) if known.rule.is_none() => {
                let can_begin = can_begin(&wanted.rule, output, is);
                can_begin.then(|| Ask::Keep(Some(wanted.rule.clone())))
            }
            _ if self.is_ours(output) && can_change => {
                Some(Ask::Keep(wanted.map(|wanted| wanted.rule.clone())))
            }
            _ => None,
        }
    }

    /// Leaves now, if it still is what the output needs.
    pub fn next(
        &mut self,
        wanted: &BTreeMap<ThingId, Wanted>,
        is: &impl Now,
    ) -> Option<ControlRequest> {
        let open = self.open.take_if(|open| open.number.is_none())?;
        let Open { output, ask, .. } = open;
        let wanted = wanted.get(&output);
        if self.missing(&output, wanted, is).as_ref() != Some(&ask) {
            return None;
        }
        self.last_number = self.last_number.wrapping_add(1) & !OWN;
        let id = self.last_number | OWN;
        self.open = Some(Open {
            number: Some(id),
            output: output.clone(),
            ask: ask.clone(),
        });
        let Ask::Keep(rule) = ask else {
            return Some(ControlRequest::Resume { id, output });
        };
        if let (Some(rule), Some(wanted)) = (&rule, wanted) {
            // From here on, the device may have it, or still the one before.
            let mut placed = self.places.get(&output).cloned().unwrap_or_default();
            placed.push(Placed {
                plan: wanted.plan,
                rule: rule.clone(),
            });
            self.place(&output, placed);
        }
        let known = self.known.get(&output);
        Some(ControlRequest::KeepRule {
            id,
            instead_of: known.and_then(|known| known.rule.clone()),
            output,
            rule,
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
