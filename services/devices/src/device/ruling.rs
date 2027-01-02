//! What a device does by itself with its outputs, for Automation:
//! docs/adr/0056-automation-beside-devices.md
//!
//! The device is asked for its rules before its outputs are read. An output with a rule
//! then says in one answer how it is and whether its rule waits.

use alloc::{boxed::Box, string::String};
use evolos_device::{By, Kind, Name, Refusal, Rule, Rules, Status, When};
use evolos_protocol::{OutputRule, RuleWhen, ThingId};

use super::*;

/// The first firmware with rules.
const HAS_RULES: [u32; 3] = [0, 5, 0];
/// The first one in which the time begins anew each time that the input goes on, and where
/// it is over as soon as somebody switches the output.
const BEGINS_ANEW: [u32; 3] = [0, 10, 1];

/// What a device said about one of its outputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Does {
    pub rule: Option<OutputRule>,
    /// Somebody else has switched the output, and the rule does nothing until it goes on.
    pub waits: bool,
}

/// Another rule for an output, or none any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    output: Name,
    rule: Option<Rule>,
    /// The one that the device has as far as Automation knows.
    instead_of: Option<OutputRule>,
}

impl Change {
    pub(super) fn is_new(&self) -> bool {
        self.rule.is_some()
    }
}

/// The device never gets such a rule, because it would do something else than EvolOS.
fn unfit<T>() -> Result<T, DeviceProblem> {
    Err(DeviceProblem::Refused(Refusal::NotUnderstood))
}

fn rule_of<'a>(rules: &'a Rules, output: &str) -> Option<&'a Rule> {
    rules.iter().find(|rule| is_same(&rule.output, output))
}

impl Device {
    /// What Automation gets. `None` as long as nobody knows it.
    pub fn does(&self, output: &str) -> Option<&Does> {
        let known = self.find(output).ok().filter(|_| self.rights.observe)?;
        known.does.as_ref()
    }

    /// Whether the rules come before the states of its outputs.
    pub(super) fn asks_rules(&self) -> bool {
        self.rights.observe && self.changed.is_none() && self.is_since(HAS_RULES)
    }

    /// What the device said last. An older one has none.
    fn rule(&self, output: &str) -> Option<Option<&Rule>> {
        match &self.rules {
            Some(rules) => Some(rule_of(rules, output)),
            None if self.knows_firmware && !self.is_since(HAS_RULES) => Some(None),
            None => None,
        }
    }

    /// The form in which Automation knows a rule.
    fn said(&self, rule: &Rule) -> OutputRule {
        let id = |name: String| ThingId {
            owner: self.owner,
            name,
        };
        let when = match &rule.when {
            When::Repeat { on, off } => RuleWhen::Repeat { on: *on, off: *off },
            When::Pressed { input, time } => match self.find(input) {
                Ok(known) => RuleWhen::Pressed {
                    input: id(known.function.name.as_str().into()),
                    time: *time,
                },
                Err(_) => RuleWhen::Other,
            },
            // Also if the part is not found now, so that the rule stays the same.
            When::Measured {
                address,
                what,
                on,
                off,
            } if is_name(what) => RuleWhen::Measured {
                sensor: id(sensing::name(*address, what)),
                on: *on,
                off: *off,
            },
            When::Measured { .. } => RuleWhen::Other,
        };
        OutputRule {
            runs: rule.runs,
            when,
            longest: rule.longest,
        }
    }

    /// The form in which the device keeps it.
    fn to_rule(&self, output: &Name, rule: &OutputRule) -> Result<Rule, DeviceProblem> {
        let when = match &rule.when {
            RuleWhen::Repeat { on, off } => When::Repeat { on: *on, off: *off },
            RuleWhen::Pressed { input, time } if input.owner == self.owner => {
                let wanted = &input.name;
                let input = &self.find(wanted)?.function;
                // Automation would not know its own rule again by another name.
                if input.name.as_str() != wanted {
                    return Err(DeviceProblem::UnknownFunction);
                }
                if !matches!(input.kind, Kind::Input { .. }) {
                    return Err(DeviceProblem::Refused(Refusal::NotAnInput));
                }
                When::Pressed {
                    input: input.name.clone(),
                    time: *time,
                }
            }
            RuleWhen::Measured { sensor, on, off } if sensor.owner == self.owner => {
                // Right after a start, nobody has looked for the parts yet.
                let place = sensing::place(&sensor.name);
                let (address, what) = place.ok_or(DeviceProblem::UnknownFunction)?;
                let Ok(what) = what.try_into() else {
                    return unfit();
                };
                When::Measured {
                    address,
                    what,
                    on: *on,
                    off: *off,
                }
            }
            _ => return unfit(),
        };
        Ok(Rule {
            output: output.clone(),
            runs: rule.runs,
            when,
            longest: rule.longest,
        })
    }

    pub fn keep_rule(
        &mut self,
        asker: Asker,
        output: &str,
        rule: Option<OutputRule>,
        instead_of: Option<OutputRule>,
        now: Duration,
    ) -> Outcome {
        let change = self.find(output).and_then(|known| {
            let output = known.function.name.clone();
            let rule = rule.map(|rule| self.to_rule(&output, &rule)).transpose()?;
            Ok(Change {
                output,
                rule,
                instead_of,
            })
        });
        match change {
            Ok(change) => self.ask(asker, Wish::KeepRule(Box::new(change)), now),
            Err(problem) => {
                let mut outcome = Outcome::default();
                outcome.fail(Some(asker), problem);
                outcome
            }
        }
    }

    /// The rights were looked at before. To take a rule away is always possible.
    pub(super) fn can_change(&self, change: &Change) -> Result<(), DeviceProblem> {
        let known = self.ruled_output(&change.output)?;
        let Some(rule) = &change.rule else {
            return Ok(());
        };
        // Its rule would begin with the output on, and switch it on without a value.
        if matches!(known.function.kind, Kind::Output { safe: true, .. }) {
            return unfit();
        }
        self.can_carry_out(rule)?;
        is_harmless(known)
    }

    pub(super) fn can_resume(&self, output: &str) -> Result<(), DeviceProblem> {
        let known = self.ruled_output(output)?;
        match self.rule(output) {
            Some(Some(rule)) => self.can_carry_out(rule)?,
            Some(None) => return Err(DeviceProblem::Refused(Refusal::NoRule)),
            // The device is asked for it first.
            None => {}
        }
        is_harmless(known)
    }

    fn ruled_output(&self, output: &str) -> Result<&Known, DeviceProblem> {
        if !self.is_since(HAS_RULES) {
            return Err(DeviceProblem::OldFirmware);
        }
        let known = self.find(output)?;
        match known.function.kind {
            Kind::Output { .. } => Ok(known),
            _ => Err(DeviceProblem::NotAnOutput),
        }
    }

    /// Whether the device does the same as EvolOS would.
    fn can_carry_out(&self, rule: &Rule) -> Result<(), DeviceProblem> {
        let is_fine = !matches!(rule.when, When::Pressed { .. }) || self.is_since(BEGINS_ANEW);
        is_fine.then_some(()).ok_or(DeviceProblem::OldFirmware)
    }

    /// What goes to the device for this wish.
    pub(super) fn request(&self, wish: &Wish) -> Request {
        match wish {
            // This says more than a question for the state.
            Wish::Read(output) | Wish::ReadOther(output)
                if self.rule(output).flatten().is_some() =>
            {
                Request::Status(output.as_str().try_into().unwrap_or_default())
            }
            Wish::Resume(output) if self.rule(output).is_none() => Request::Rules,
            _ => request(wish),
        }
    }

    /// Every output was asked once, so Automation may hear that it is reached. Before that, it
    /// would not know what the device does by itself. A question of the chat does not count,
    /// because it can come before the one for the rules.
    pub(super) fn was_asked(&mut self, job: &Job, outcome: &mut Outcome) {
        if let (None, Wish::Read(name)) = (job.id, &job.wish)
            && let Some(known) = self.find_mut(name)
        {
            outcome.is_changed |= !core::mem::replace(&mut known.was_asked, true);
        }
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut Known> {
        let mut all = self.known.iter_mut();
        all.find(|known| is_same(&known.function.name, name))
    }

    /// An output was read or switched. The rule is from right before that.
    pub(super) fn read(&mut self, name: &str, waits: bool, outcome: &mut Outcome) {
        let Some(rule) = self.rule(name) else {
            return;
        };
        let rule = rule.map(|rule| self.said(rule));
        let waits = waits && rule.is_some();
        if let Some(known) = self.find_mut(name)
            && matches!(known.function.kind, Kind::Output { .. })
        {
            let new = Some(Does { rule, waits });
            outcome.is_changed |= known.does != new;
            known.does = new;
        }
    }

    /// Returns whether its rule waits.
    fn read_status(
        &mut self,
        name: &str,
        status: &Status,
        now: Duration,
        outcome: &mut Outcome,
    ) -> bool {
        let by = status.desired.map(|desired| desired.by);
        let waits = matches!(by, Some(By::Request | By::Neighbor));
        self.set_state(name, Some((status.reported, now)), outcome);
        self.read(name, waits, outcome);
        waits
    }

    /// The answer to a wish about rules, and to each question for a [`Status`].
    pub(super) fn ruled(&mut self, job: Job, reply: Reply, now: Duration, outcome: &mut Outcome) {
        match (job.wish, reply) {
            (Wish::Rules, Reply::Rules(rules)) => self.rules = Some(rules),
            // Nobody knows them then.
            (Wish::Rules, _) => self.rules = None,
            (Wish::Read(output), Reply::Status(status)) => {
                self.read_status(&output, &status, now, outcome);
                outcome.measured(job.id, status.reported);
            }
            (Wish::ReadOther(output), Reply::Status(status)) => {
                self.read_status(&output, &status, now, outcome);
                outcome.answer(job.id, Answer::OtherRule);
            }
            (Wish::ReadOther(output), Reply::State { on }) => {
                self.set_state(&output, Some((on, now)), outcome);
                self.read(&output, false, outcome);
                outcome.answer(job.id, Answer::OtherRule);
            }
            (Wish::Resume(output), Reply::Status(status)) => {
                match self.read_status(&output, &status, now, outcome) {
                    false => outcome.answer(job.id, Answer::Ruled),
                    true => outcome.fail(job.id, DeviceProblem::Nonsense),
                }
            }
            // That was only the question before it.
            (Wish::Resume(output), Reply::Rules(rules)) if self.rule(&output).is_none() => {
                self.rules = Some(rules);
                if job.id.is_some() {
                    let wish = Wish::Resume(output);
                    self.send_next(Job { wish, ..job }, now, outcome);
                }
            }
            (Wish::KeepRule(change), Reply::Rules(rules)) => {
                let has = rule_of(&rules, &change.output).map(|rule| self.said(rule));
                self.rules = Some(rules);
                // Whoever wanted it is gone, and the device has not heard of it yet.
                if job.id.is_none() {
                    return;
                }
                let wanted = change.rule.as_ref().map(|rule| self.said(rule));
                let wish = if has != change.instead_of {
                    Wish::ReadOther(change.output.as_str().into())
                } else if has == wanted {
                    return outcome.answer(job.id, Answer::Ruled);
                } else {
                    // Until the output is read again, what it did before does not count.
                    self.forget_rule(&change.output);
                    Wish::SetRule(change)
                };
                self.send_next(Job { wish, ..job }, now, outcome);
            }
            (Wish::SetRule(change), Reply::Rules(rules)) => {
                let has = rule_of(&rules, &change.output).map(|rule| self.said(rule));
                self.rules = Some(rules);
                match has == change.rule.as_ref().map(|rule| self.said(rule)) {
                    true => outcome.answer(job.id, Answer::Ruled),
                    false => outcome.fail(job.id, DeviceProblem::Nonsense),
                }
                // The output began anew.
                if self.rights.observe && self.jobs.len() < MOST_JOBS {
                    self.add(None, Wish::Read(change.output.as_str().into()), now);
                }
            }
            (wish, Reply::Refused(refusal)) => {
                if let Wish::Read(_) | Wish::ReadOther(_) = wish {
                    self.forget_state(&wish, outcome);
                }
                outcome.fail(job.id, DeviceProblem::Refused(refusal));
            }
            (wish, _) => {
                self.forget_state(&wish, outcome);
                outcome.fail(job.id, DeviceProblem::Nonsense);
            }
        }
    }

    /// The next step of the same wish, before anything else gets a turn.
    fn send_next(&mut self, job: Job, now: Duration, outcome: &mut Outcome) {
        if let Err(problem) = self.check(&job.wish) {
            return self.fail(&job, problem, outcome);
        }
        if now >= job.deadline {
            return self.fail(&job, given_up(&job.wish, false), outcome);
        }
        let request = self.request(&job.wish);
        self.jobs.push_front(job);
        self.send(request, false, outcome);
    }

    /// Nobody knows whether the device did it. It counts again what the device says next.
    pub(super) fn doubt(&mut self, wish: &Wish) {
        let is_switch = matches!(wish, Wish::Switch { .. });
        if is_switch || wish.is_about_rules() {
            self.forget_rule(wish.output().unwrap_or_default());
        }
        if !is_switch && wish.is_about_rules() {
            self.rules = None;
        }
    }

    /// What a person switches overtakes the wishes of Automation. One about the rule of the
    /// same output would take it back after that, so Automation has to decide anew.
    pub(super) fn comes_first(&mut self, asker: Asker, wish: &Wish, outcome: &mut Outcome) {
        let (Asker::Chat(_), Wish::Switch { function, .. }) = (asker, wish) else {
            return;
        };
        let mut is_sent = self.sent.is_some();
        self.jobs.retain(|job| {
            let output = match &job.wish {
                Wish::KeepRule(change) => change.output.as_str(),
                Wish::Resume(output) => output,
                _ => "",
            };
            let stays = core::mem::take(&mut is_sent) || !is_same(output, function);
            if !stays {
                outcome.answer(job.id, Answer::OtherRule);
            }
            stays
        });
    }

    fn forget_rule(&mut self, output: &str) {
        if let Some(known) = self.find_mut(output) {
            known.does = None;
        }
    }
}

impl Wish {
    pub(super) fn is_about_rules(&self) -> bool {
        matches!(
            self,
            Wish::Rules
                | Wish::KeepRule(_)
                | Wish::SetRule(_)
                | Wish::ReadOther(_)
                | Wish::Resume(_)
        )
    }

    /// The output whose state nobody knows if this gets no answer.
    pub(super) fn output(&self) -> Option<&str> {
        match self {
            Wish::Read(output)
            | Wish::ReadOther(output)
            | Wish::Resume(output)
            | Wish::Switch {
                function: output, ..
            } => Some(output),
            Wish::SetRule(change) => Some(&change.output),
            _ => None,
        }
    }
}

fn is_harmless(known: &Known) -> Result<(), DeviceProblem> {
    let is_harmless = known.said.harm == Harm::Harmless;
    is_harmless.then_some(()).ok_or(DeviceProblem::Consent)
}

/// The change was checked before.
pub(super) fn set_rule(change: &Change) -> Request {
    match &change.rule {
        Some(rule) => Request::SetRule(rule.clone()),
        None => Request::RemoveRule(change.output.clone()),
    }
}
