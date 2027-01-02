//! What each output should do, who wants it, and what the device does about it.
//!
//! The order is fixed: the longest time always wins, then whoever switched the
//! output, then its rule. After a start, only the rules are left.

use evolos_device::{
    By, Desired, Function, Functions, Kind, MAX_FUNCTIONS, Name, Refusal, Reply, Rule, Rules,
    Status, Stopped, TIMES, When,
};
use evolos_parts::Parts;
use heapless::Vec;

use crate::{
    Board, Node,
    kept::{self, Place},
};

/// An input has to be off for so long before it counts as pressed again. The
/// contacts of a button bounce.
const QUIET: u64 = 50;

#[derive(Default)]
pub struct Outputs {
    pub rules: Rules,
    /// In the order of the functions. Also has a place for what is no output.
    all: Vec<Output, MAX_FUNCTIONS>,
}

pub struct Output {
    pub safe: bool,
    pub desired: Desired,
    pub stopped: Option<Stopped>,
    /// The last one that became an event.
    noted: Desired,
    /// What the pin or the other device should do.
    pub driven: bool,
    /// Since when something else than the safe state is desired.
    away: Option<u64>,
    /// When the rule began, or the input was pressed last.
    began: Option<u64>,
    /// Since when the input is off. A button that is held during the start does
    /// not count.
    quiet: Option<u64>,
}

impl Output {
    pub fn new(safe: bool) -> Self {
        Self {
            safe,
            desired: Desired {
                on: safe,
                by: By::Start,
            },
            noted: Desired {
                on: safe,
                by: By::Start,
            },
            stopped: None,
            driven: safe,
            away: None,
            began: None,
            quiet: None,
        }
    }

    /// A rule waits while somebody else decides.
    fn is_held(&self) -> bool {
        matches!(self.desired.by, By::Request | By::Neighbor)
    }

    /// What the rule wants now. `None` if it cannot know.
    fn wanted(&mut self, when: &When, now: u64, input: bool, value: Option<i32>) -> Option<bool> {
        match *when {
            When::Repeat { on, off } => {
                let since = now - *self.began.get_or_insert(now);
                Some(since % (u64::from(on) + u64::from(off)) < u64::from(on))
            }
            When::Pressed { time, .. } => {
                // What began before somebody switched the output is over, so it
                // does not come back with `Resume`.
                if self.is_held() || self.began.is_some_and(|at| now - at >= time.into()) {
                    self.began = None;
                }
                if !input {
                    self.quiet.get_or_insert(now);
                } else if self.quiet.take().is_some_and(|since| now - since >= QUIET)
                    && !self.is_held()
                {
                    self.began = Some(now);
                }
                Some(self.began.is_some())
            }
            When::Measured { on, off, .. } => {
                let value = value?;
                let reached = |limit: i32, up: bool| {
                    if up { value >= limit } else { value <= limit }
                };
                let was = self.desired.by == By::Rule && self.desired.on;
                Some(reached(on, on > off) || was && !reached(off, on < off))
            }
        }
    }

    /// Whether the output has to be on now.
    pub fn step(&mut self, rule: Option<&Rule>, now: u64, input: bool, value: Option<i32>) -> bool {
        let mut missing = false;
        if let Some(rule) = rule.filter(|rule| rule.runs) {
            let wanted = self.wanted(&rule.when, now, input, value);
            if !self.is_held() {
                missing = wanted.is_none();
                self.desired = Desired {
                    on: wanted.unwrap_or(self.safe),
                    by: By::Rule,
                };
            }
        }
        if self.desired.on == self.safe {
            self.away = None;
        }
        let over = self.desired.on != self.safe && {
            let since = now - *self.away.get_or_insert(now);
            rule.and_then(|rule| rule.longest)
                .is_some_and(|longest| since >= longest.into())
        };
        self.stopped = match (over, missing) {
            (true, _) => Some(Stopped::Longest),
            (_, true) => Some(Stopped::NoValue),
            _ => None,
        };
        if self.stopped.is_some() {
            self.safe
        } else {
            self.desired.on
        }
    }
}

impl Outputs {
    /// Everything begins in its safe state.
    pub fn start(&mut self, functions: &Functions) {
        let outputs = functions.iter().map(|function| {
            let safe = matches!(function.kind, Kind::Output { safe: true, .. });
            Output::new(safe)
        });
        self.all = outputs.collect();
    }

    pub fn request(&mut self, index: usize, on: bool, by: By) {
        self.all[index].desired = Desired { on, by };
    }

    pub fn rule(&self, output: &str) -> Option<&Rule> {
        of(&self.rules, output)
    }
}

fn of<'a>(rules: &'a Rules, output: &str) -> Option<&'a Rule> {
    let mut rules = rules.iter();
    rules.find(|rule| rule.output.eq_ignore_ascii_case(output))
}

fn value(parts: &Parts, when: &When) -> Option<i32> {
    let When::Measured { address, what, .. } = when else {
        return None;
    };
    let mut values = parts.values(*address)?.iter();
    let value = values.find(|value| value.what.eq_ignore_ascii_case(what))?;
    Some(value.thousandths)
}

impl<B: Board> Node<B> {
    /// Lets the rules decide and switches what has to change. Call it often: it
    /// decides how exact all times are.
    pub fn run(&mut self) {
        let now = self.board.milliseconds();
        self.network.step(now);
        for index in 0..self.functions.len() {
            let function = &self.functions[index];
            let Kind::Output { active_low, .. } = function.kind else {
                continue;
            };
            let (input, value) = self.asked_by(self.outputs.rule(&function.name));
            let rule = of(&self.outputs.rules, &function.name);
            let output = &mut self.outputs.all[index];
            let on = output.step(rule, now, input, value);
            let is_new = output.driven != on;
            if is_new {
                output.driven = on;
                self.board.output(function.pin, on != active_low);
            }
            // Blinking would leave no room for anything else.
            let repeats = matches!(
                rule,
                Some(Rule {
                    when: When::Repeat { .. },
                    ..
                })
            ) && output.desired.by == By::Rule;
            if (is_new || output.desired != output.noted) && !repeats {
                output.noted = output.desired;
                let desired = output.desired;
                let reported = self.board.is_high(function.pin) != active_low;
                self.neighbors
                    .note(now, &function.name, desired, Some(reported));
            }
        }
        self.run_targets(now);
    }

    /// The input and the value that a rule waits for.
    pub(crate) fn asked_by(&self, rule: Option<&Rule>) -> (bool, Option<i32>) {
        let Some(rule) = rule else {
            return (false, None);
        };
        let input = match &rule.when {
            When::Pressed { input, .. } => {
                let input = self.find(input).and_then(|input| self.is_on(input));
                input == Ok(true)
            }
            _ => false,
        };
        (input, value(&self.parts, &rule.when))
    }

    /// Damaged rules switch nothing.
    pub(crate) fn load_rules(&mut self) {
        let rules = kept::load::<Rules>(&mut self.board, Place::Rules);
        let mut rules = rules.ok().flatten().unwrap_or_default();
        rules.retain(|rule| self.check_rule(rule).is_ok());
        self.outputs.rules = rules;
    }

    pub(crate) fn rules(&self) -> Reply {
        Reply::Rules(self.outputs.rules.clone())
    }

    pub(crate) fn status(&self, name: &Name) -> Result<Reply, Refusal> {
        if let Some(status) = self.target_status(name) {
            return Ok(Reply::Status(status));
        }
        let function = self.find(name)?;
        let reported = self.is_on(function)?;
        let output = self.output(name).ok().map(|index| &self.outputs.all[index]);
        Ok(Reply::Status(Status {
            desired: output.map(|output| output.desired),
            reported,
            stopped: output.and_then(|output| output.stopped),
        }))
    }

    pub(crate) fn set_rule(&mut self, rule: &Rule) -> Result<Reply, Refusal> {
        self.check_rule(rule)?;
        let mut rules = self.outputs.rules.clone();
        rules.retain(|other| !other.output.eq_ignore_ascii_case(&rule.output));
        rules
            .push(rule.clone())
            .map_err(|_| Refusal::TooManyRules)?;
        self.keep_rules(rules, &rule.output)
    }

    pub(crate) fn remove_rule(&mut self, output: &Name) -> Result<Reply, Refusal> {
        self.outputs.rule(output).ok_or(Refusal::NoRule)?;
        let mut rules = self.outputs.rules.clone();
        rules.retain(|rule| !rule.output.eq_ignore_ascii_case(output));
        self.keep_rules(rules, output)
    }

    /// The output begins again in its safe state.
    fn keep_rules(&mut self, rules: Rules, output: &Name) -> Result<Reply, Refusal> {
        self.keep_only(Place::Rules, &rules)?;
        self.outputs.rules = rules;
        self.start_target(output);
        let Ok(index) = self.output(output) else {
            return Ok(self.rules());
        };
        let function = &self.functions[index];
        if let Kind::Output { active_low, safe } = function.kind {
            self.board.output(function.pin, safe != active_low);
            self.outputs.all[index] = Output::new(safe);
        }
        Ok(self.rules())
    }

    pub(crate) fn resume(&mut self, name: &Name) -> Result<Reply, Refusal> {
        let index = self.output(name)?;
        self.outputs.rule(name).ok_or(Refusal::NoRule)?;
        let output = &mut self.outputs.all[index];
        output.desired = Desired {
            on: output.safe,
            by: By::Start,
        };
        self.run();
        self.status(name)
    }

    /// Something new can have the name of something old, and must not be
    /// switched by its rule.
    pub(crate) fn keep_fitting_rules(&mut self, new: &Functions) -> Result<(), Refusal> {
        let same = |name: &Name| self.find(name).is_ok_and(|old| new.contains(old));
        let mut rules = self.outputs.rules.clone();
        rules.retain(|rule| {
            (self.is_target(&rule.output) || same(&rule.output))
                && match &rule.when {
                    When::Pressed { input, .. } => same(input),
                    When::Repeat { .. } | When::Measured { .. } => true,
                }
        });
        if rules != self.outputs.rules {
            self.keep_only(Place::Rules, &rules)?;
            self.outputs.rules = rules;
        }
        Ok(())
    }

    /// The place of an output in the description.
    pub(crate) fn output(&self, name: &Name) -> Result<usize, Refusal> {
        if self.is_target(name) {
            return Err(Refusal::NotHere);
        }
        let function = self.find(name)?;
        match function.kind {
            Kind::Output { .. } => {}
            Kind::Input { .. } => return Err(Refusal::NotAnOutput),
            Kind::Bus { .. } => return Err(Refusal::Bus),
        }
        let is_it = |other: &Function| other.pin == function.pin;
        self.functions
            .iter()
            .position(is_it)
            .ok_or(Refusal::UnknownName)
    }

    /// A part does not have to be there yet. Until then, the output is safe.
    fn check_rule(&self, rule: &Rule) -> Result<(), Refusal> {
        if !self.is_target(&rule.output) {
            self.output(&rule.output)?;
        }
        let times = match &rule.when {
            When::Repeat { on, off } => [Some(*on), Some(*off)],
            When::Pressed { input, time } => {
                if !matches!(self.find(input)?.kind, Kind::Input { .. }) {
                    return Err(Refusal::NotAnInput);
                }
                [Some(*time), None]
            }
            When::Measured { on, off, .. } if on == off => return Err(Refusal::SameValues),
            When::Measured { .. } => [None, None],
        };
        let mut times = times.into_iter().chain([rule.longest]).flatten();
        if times.all(|time| TIMES.contains(&time)) {
            Ok(())
        } else {
            Err(Refusal::Time)
        }
    }
}
