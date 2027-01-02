//! Automation runs here, but another EvolOS has the devices. This hands on what
//! both say, and shows the questions of the other one:
//! docs/adr/0056-automation-beside-devices.md

use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_device::{MAX_NAME, PublicKey};
use evolos_protocol::{
    ControlEvent, ControlProblem, DevicesEvent, MAX_WISHES, NotKept, OutputRule, Question,
    RuleWhen, ThingId,
};
use evolos_unit::PART;

use crate::{
    answers::Answers,
    apart::{FromLeader, ON_WAY, ToLeader},
    automation::Results,
    devices::Output,
    keeper::in_parts,
};

#[derive(Default)]
pub struct Host {
    /// Counts up, so that nothing old is mistaken for something new.
    stream: u32,
    visit: Option<Visit>,
    /// The other one has answered.
    is_served: bool,
    /// It has not said yet that the last state has arrived. Another one would wait
    /// behind it, and too many of them end the line.
    is_state_on_way: bool,
    /// The other one says what becomes of each state.
    confirms: bool,
    /// Devices can get rules over the other one.
    knows_rules: bool,
    /// Whole states of this visit.
    sent: u32,
    /// The numbers of the wishes without an answer.
    open: Vec<u32>,
    /// Events that Automation took, and the other one does not know it yet.
    taken: u8,
    /// What the chat asks the person.
    asked: Option<Question>,
    /// For Automation, and whether the other one sent it.
    events: VecDeque<(bool, ControlEvent)>,
}

/// It lasts as long as neither of them changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Visit {
    pub line: u32,
    /// Of the record that says who runs Automation.
    pub number: u32,
}

impl Host {
    /// Whether it ends the last visit, because there is another way now or none.
    pub fn is_cut(&self, visit: Option<Visit>) -> bool {
        self.visit.is_some() && self.visit != visit
    }

    /// Nobody answers the wishes and the question any more.
    pub fn end(&mut self) -> Vec<Output> {
        let is_asking = self.asked.is_some();
        *self = Host {
            stream: self.stream,
            ..Host::default()
        };
        is_asking.then(|| shown(None)).into_iter().collect()
    }

    /// Asks for everything anew, unless that is done.
    pub fn begin(&mut self, to: PublicKey, visit: Visit, results: &mut Results) {
        if self.visit.is_none() {
            self.visit = Some(visit);
            self.stream = self.stream.wrapping_add(1);
            let stream = self.stream;
            results.say(to, &ToLeader::Sensors { stream });
            results.say(to, &ToLeader::Confirms { stream });
            results.say(to, &ToLeader::Names { stream });
            results.say(to, &ToLeader::Rules { stream });
            let begin = ToLeader::Begin {
                number: visit.number,
                stream,
            };
            results.say(to, &begin);
        }
    }

    /// Says how much Automation has taken, so that more can come.
    pub fn go_on(&mut self, to: PublicKey, results: &mut Results) {
        let count = core::mem::take(&mut self.taken);
        if count > 0 {
            let stream = self.stream;
            results.say(to, &ToLeader::Heard { stream, count });
        }
    }

    /// There is somebody who can say what becomes of a state.
    pub fn is_served(&self) -> bool {
        self.is_served
    }

    /// Whether the other one takes what Automation has to remember now.
    pub fn takes_state(&self) -> bool {
        self.is_served && !self.is_state_on_way
    }

    /// With `at_once`, a person wrote something in it.
    pub fn send_state(
        &mut self,
        to: PublicKey,
        state: &[u8],
        at_once: bool,
        answers: &mut Answers,
        results: &mut Results,
    ) {
        self.is_state_on_way = true;
        let stream = self.stream;
        if at_once && self.confirms {
            results.say(to, &ToLeader::AtOnce { stream });
        }
        for (data, last) in in_parts(state, PART) {
            results.say(to, &ToLeader::State { stream, data, last });
        }
        self.sent += 1;
        answers.hand_on(self.sent);
        if !self.confirms {
            answers.done(self.sent, Err(NotKept::TooOld));
        }
    }

    /// It never leaves this EvolOS.
    pub fn refuse(&mut self, id: u32, problem: ControlProblem) {
        let failed = ControlEvent::Failed { id, problem };
        self.events.push_back((false, failed));
    }

    pub fn wish(&mut self, id: u32, thing: ThingId, on: bool, to: PublicKey) -> Results {
        let has_names = is_short(&thing);
        let wish = ToLeader::Wish {
            stream: self.stream,
            id,
            thing,
            on,
        };
        self.send(id, &wish, has_names, to)
    }

    /// With the new rule and the one before.
    pub fn keep_rule(
        &mut self,
        id: u32,
        output: ThingId,
        rules: [Option<OutputRule>; 2],
        to: PublicKey,
    ) -> Results {
        let mut starts = rules.iter().flatten().filter_map(start);
        let has_names = is_short(&output) && starts.all(is_short);
        let wish = ToLeader::KeepRule {
            stream: self.stream,
            id,
            output,
            rules: Box::new(rules),
        };
        self.send_rule(id, &wish, has_names, to)
    }

    pub fn resume(&mut self, id: u32, output: ThingId, to: PublicKey) -> Results {
        let has_names = is_short(&output);
        let stream = self.stream;
        let wish = ToLeader::Resume { stream, id, output };
        self.send_rule(id, &wish, has_names, to)
    }

    fn send_rule(&mut self, id: u32, wish: &ToLeader, has_names: bool, to: PublicKey) -> Results {
        if self.is_served && !self.knows_rules {
            self.refuse(id, ControlProblem::TooOld);
            return Results::default();
        }
        self.send(id, wish, has_names, to)
    }

    /// With `has_names`, all things in it have names that a device can have.
    fn send(&mut self, id: u32, wish: &ToLeader, has_names: bool, to: PublicKey) -> Results {
        let mut results = Results::default();
        if !self.is_served {
            self.refuse(id, ControlProblem::Unreachable);
        } else if !has_names {
            self.refuse(id, ControlProblem::Unknown);
        } else {
            self.open.push(id);
            results.say(to, wish);
        }
        results
    }

    /// What the person here said. Another number belongs to no question.
    pub fn answer(&mut self, number: u32, agreed: bool, to: PublicKey) -> Results {
        let mut results = Results::default();
        let asked = self.asked.take_if(|asked| asked.number == number);
        if asked.is_some() {
            results.outputs.push(shown(None));
            let answer = ToLeader::Answer {
                stream: self.stream,
                number,
                agreed,
            };
            results.say(to, &answer);
        }
        results
    }

    /// A message of the active manager.
    pub fn receive(
        &mut self,
        message: FromLeader,
        line: u32,
        answers: &mut Answers,
        now: Duration,
    ) -> Vec<Output> {
        if self.visit.is_none_or(|visit| visit.line != line) {
            return Vec::new();
        }
        match message {
            FromLeader::Event {
                stream,
                sent,
                event,
            } if stream == self.stream => {
                // More than that were never allowed.
                if self.events.len() <= usize::from(ON_WAY) {
                    match self.translated(event, sent, now) {
                        Some(event) => self.events.push_back((true, event)),
                        None => self.taken = self.taken.saturating_add(1),
                    }
                }
                Vec::new()
            }
            FromLeader::Question { stream, question }
                if stream == self.stream && question != self.asked =>
            {
                self.asked = question;
                Vec::from([shown(self.asked.clone())])
            }
            FromLeader::Taken { stream } if stream == self.stream => {
                self.is_state_on_way = false;
                Vec::new()
            }
            FromLeader::Confirms { stream } if stream == self.stream => {
                self.confirms = true;
                Vec::new()
            }
            FromLeader::Rules { stream } if stream == self.stream => {
                self.knows_rules = true;
                Vec::new()
            }
            FromLeader::Kept {
                stream,
                states,
                result,
            } if stream == self.stream => {
                // It cannot know more than what was sent.
                if states <= self.sent {
                    answers.done(states, result);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The event for Automation here. `None` if there is nothing to hand on.
    fn translated(
        &mut self,
        event: ControlEvent,
        sent: Duration,
        now: Duration,
    ) -> Option<ControlEvent> {
        Some(match event {
            ControlEvent::Active(true) => {
                self.is_served = true;
                event
            }
            ControlEvent::Thing(mut thing) => {
                // The clocks of two PCs have nothing in common.
                let ago = |at| now.saturating_sub(sent.saturating_sub(at));
                thing.measured = thing.measured.map(ago);
                ControlEvent::Thing(thing)
            }
            ControlEvent::Sensor(mut sensor) => {
                // Before this PC started, its clock has no time for that.
                let ago = |at| now.checked_sub(sent.saturating_sub(at));
                sensor.measured = sensor.measured.and_then(ago);
                ControlEvent::Sensor(sensor)
            }
            ControlEvent::Gone(_)
            | ControlEvent::SensorGone(_)
            | ControlEvent::Bus { .. }
            | ControlEvent::Device(_)
            | ControlEvent::DeviceGone(_)
            | ControlEvent::Rule { .. }
            | ControlEvent::Complete => event,
            ControlEvent::Waiting { id } if self.open.contains(&id) => event,
            ControlEvent::Switched { id, on } => {
                self.close(id)?;
                ControlEvent::Switched { id, on }
            }
            ControlEvent::Ruled { id } => {
                self.close(id)?;
                ControlEvent::Ruled { id }
            }
            ControlEvent::Failed { id, problem } => {
                self.close(id)?;
                let problem = match problem {
                    // It only hands over the devices, and the next one takes wishes.
                    ControlProblem::Passive => ControlProblem::Busy,
                    problem => problem,
                };
                ControlEvent::Failed { id, problem }
            }
            // The state comes from the record here.
            ControlEvent::Active(false)
            | ControlEvent::Waiting { .. }
            | ControlEvent::State { .. }
            | ControlEvent::Kept(_)
            | ControlEvent::Away => return None,
        })
    }

    fn close(&mut self, id: u32) -> Option<()> {
        let at = self.open.iter().position(|open| *open == id)?;
        self.open.remove(at);
        Some(())
    }

    /// What the person has to decide now.
    pub fn question(&self) -> Option<Question> {
        self.asked.clone()
    }

    /// Whether another wish may arrive. It waits in the channel until there is
    /// room for its answer.
    pub fn hears(&self) -> bool {
        self.open.len() < MAX_WISHES && self.events.is_empty()
    }

    /// The next message, while Automation reads.
    pub fn next(&mut self) -> Option<ControlEvent> {
        let (is_sent, event) = self.events.pop_front()?;
        if is_sent {
            self.taken = self.taken.saturating_add(1);
        }
        Some(event)
    }

    /// The other one waits for a word about what was taken.
    pub fn deadline(&self) -> Option<Duration> {
        (self.taken > 0).then_some(Duration::ZERO)
    }
}

fn is_short(thing: &ThingId) -> bool {
    thing.name.len() <= MAX_NAME
}

fn start(rule: &OutputRule) -> Option<&ThingId> {
    match &rule.when {
        RuleWhen::Pressed { input, .. } => Some(input),
        RuleWhen::Measured { sensor, .. } => Some(sensor),
        RuleWhen::Repeat { .. } | RuleWhen::Other => None,
    }
}

fn shown(question: Option<Question>) -> Output {
    Output::Chat(DevicesEvent::Question(question))
}
