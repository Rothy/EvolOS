//! The Automation of another EvolOS uses the devices here. It is treated like the
//! own one, and a person there answers its questions:
//! docs/adr/0056-automation-beside-devices.md

use alloc::vec::Vec;
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{DeviceProblem, DevicesEvent};
use evolos_unit::Part;

use crate::{
    answers::Answers,
    apart::{FromLeader, ON_WAY, ToLeader},
    automation::Results,
    control::Control,
    device::Answer,
    devices::{Devices, Output},
    keeper::{Keeper, Parts},
};

pub struct Guest {
    /// The numbers of its wishes go on, so an old answer never fits.
    control: Control,
    visit: Option<Visit>,
    /// The line and the visit of the last [`ToLeader::Sensors`].
    knows_sensors: Option<(u32, u32)>,
    /// The same for the last [`ToLeader::Names`].
    knows_names: Option<(u32, u32)>,
    /// The same for the last [`ToLeader::Rules`].
    knows_rules: Option<(u32, u32)>,
    /// The same for the last [`ToLeader::Confirms`].
    knows_answers: Option<(u32, u32)>,
}

/// From one [`ToLeader::Begin`] to the next one, and on one line.
struct Visit {
    line: u32,
    stream: u32,
    /// Events that its Automation has not taken yet.
    on_way: u8,
    /// The question that the other EvolOS shows.
    asked: Option<u32>,
    /// Of its state.
    parts: Parts,
    /// The last one is here, and the other EvolOS does not know that yet.
    has_state: bool,
    /// A person there wrote something in the state that comes now.
    at_once: bool,
    /// It does not know yet that it gets an answer to each state.
    is_new: bool,
    /// Only for whoever knows them.
    knows_answers: bool,
    knows_rules: bool,
    /// To each whole state, and how many of them have left.
    answers: Answers,
    answered: u32,
}

impl Guest {
    pub fn new() -> Self {
        Guest {
            control: Control::for_another(),
            visit: None,
            knows_sensors: None,
            knows_names: None,
            knows_rules: None,
            knows_answers: None,
        }
    }

    /// What no device has heard yet does not happen.
    pub fn end(&mut self, devices: &mut Devices) {
        if self.visit.take().is_some() {
            self.control.lost(devices);
        }
    }

    pub fn heard(&mut self, event: &DevicesEvent) {
        self.control.heard(event);
    }

    pub fn measured(&mut self, device: PublicKey) {
        self.control.measured(device);
    }

    pub fn answered(&mut self, number: u32, result: Result<Answer, DeviceProblem>) {
        self.control.answered(number, result);
    }

    /// To the states of this visit.
    pub fn answers(&mut self) -> Option<&mut Answers> {
        self.visit.as_mut().map(|visit| &mut visit.answers)
    }

    /// The oldest and the newest state that wait for the stick.
    pub fn waits_for(&self) -> [Option<u32>; 2] {
        let answers = self.visit.as_ref().map(|visit| &visit.answers);
        answers.map_or([None; 2], |all| [all.oldest(), all.newest()])
    }

    /// A message of the EvolOS that runs Automation. What belongs to an earlier
    /// visit is not looked at.
    pub fn receive(
        &mut self,
        message: ToLeader,
        line: u32,
        keeper: &mut Keeper,
        devices: &mut Devices,
        now: Duration,
    ) -> Vec<Output> {
        if let ToLeader::Sensors { stream } = message {
            self.knows_sensors = Some((line, stream));
            return Vec::new();
        }
        if let ToLeader::Names { stream } = message {
            self.knows_names = Some((line, stream));
            return Vec::new();
        }
        if let ToLeader::Rules { stream } = message {
            self.knows_rules = Some((line, stream));
            return Vec::new();
        }
        if let ToLeader::Confirms { stream } = message {
            self.knows_answers = Some((line, stream));
            return Vec::new();
        }
        if let ToLeader::Begin { number, stream } = message {
            // With another one, a newer record is on its way to it.
            let newest = devices.seat().follower().map(|record| record.number());
            if newest == Some(number) {
                self.end(devices);
                self.control.connected(devices);
                let knows_sensors = self.knows_sensors.take() == Some((line, stream));
                self.control.without_sensors = !knows_sensors;
                let knows_names = self.knows_names.take() == Some((line, stream));
                self.control.without_names = !knows_names;
                let knows_rules = self.knows_rules.take() == Some((line, stream));
                self.control.without_rules = !knows_rules;
                let knows_answers = self.knows_answers.take() == Some((line, stream));
                self.visit = Some(Visit {
                    line,
                    stream,
                    on_way: 0,
                    asked: None,
                    parts: Parts::default(),
                    has_state: false,
                    at_once: false,
                    is_new: true,
                    knows_answers,
                    knows_rules,
                    answers: Answers::default(),
                    answered: 0,
                });
            }
            return Vec::new();
        }
        let visit = self.visit.as_mut().filter(|visit| visit.line == line);
        let Some(visit) = visit else {
            return Vec::new();
        };
        let outputs = match message {
            ToLeader::Wish {
                stream,
                id,
                thing,
                on,
            } if stream == visit.stream && !self.control.is_full() => {
                self.control.wish(id, thing, on, devices, now)
            }
            ToLeader::KeepRule {
                stream,
                id,
                output,
                rules,
            } if stream == visit.stream && !self.control.is_full() => {
                self.control.keep_rule(id, output, *rules, devices, now)
            }
            ToLeader::Resume { stream, id, output }
                if stream == visit.stream && !self.control.is_full() =>
            {
                self.control.resume(id, output, devices, now)
            }
            ToLeader::State { stream, data, last } if stream == visit.stream => {
                let answers = &mut visit.answers;
                match visit.parts.add(&data, last) {
                    Some(Ok(state)) => {
                        let at_once = core::mem::take(&mut visit.at_once);
                        keeper.take(state, at_once, Some(devices.seat()), answers);
                    }
                    Some(Err(problem)) => answers.refuse(problem),
                    None => {}
                }
                visit.has_state |= last;
                Vec::new()
            }
            ToLeader::AtOnce { stream } if stream == visit.stream => {
                visit.at_once = true;
                Vec::new()
            }
            ToLeader::Heard { stream, count } if stream == visit.stream => {
                visit.on_way = visit.on_way.saturating_sub(count);
                Vec::new()
            }
            ToLeader::Answer {
                stream,
                number,
                agreed,
            } if stream == visit.stream => self.control.answer(number, agreed, devices, now),
            _ => Vec::new(),
        };
        without_questions(outputs)
    }

    /// Sends what is new. `line` is the way to this manager now.
    pub fn go_on(
        &mut self,
        to: PublicKey,
        line: Option<u32>,
        devices: &mut Devices,
        now: Duration,
        results: &mut Results,
    ) {
        if self.visit.as_ref().is_some_and(|it| Some(it.line) != line) {
            self.end(devices);
        }
        let Some(visit) = &mut self.visit else {
            return;
        };
        let outputs = self.control.settle(devices, now);
        results.outputs.extend(without_questions(outputs));
        let stream = visit.stream;
        if core::mem::take(&mut visit.is_new) {
            if visit.knows_answers {
                results.say(to, &FromLeader::Confirms { stream });
            }
            if visit.knows_rules {
                results.say(to, &FromLeader::Rules { stream });
            }
        }
        if core::mem::take(&mut visit.has_state) {
            results.say(to, &FromLeader::Taken { stream });
        }
        while let Some((count, result)) = visit.answers.next_all() {
            visit.answered = visit.answered.saturating_add(count);
            let states = visit.answered;
            let kept = FromLeader::Kept {
                stream,
                states,
                result,
            };
            if visit.knows_answers {
                results.say(to, &kept);
            }
        }
        let question = self.control.question();
        let number = question.as_ref().map(|question| question.number);
        // The person sees the names and the harm of the list there.
        if number != visit.asked && (number.is_none() || has_newest_list(to, devices)) {
            visit.asked = number;
            if question.is_some() {
                let note = "automation: the other EvolOS gets a question";
                results.notes.push(note);
            }
            results.say(to, &FromLeader::Question { stream, question });
        }
        while visit.on_way < ON_WAY
            && let Some(event) = self.control.next(devices)
        {
            visit.on_way += 1;
            let sent = now;
            let event = FromLeader::Event {
                stream,
                sent,
                event,
            };
            results.say(to, &event);
        }
    }

    pub fn deadline(&self) -> Option<Duration> {
        let visit = self.visit.as_ref()?;
        if visit.has_state
            || visit.answers.is_ready()
            || visit.on_way < ON_WAY && self.control.has_news()
        {
            return Some(Duration::ZERO);
        }
        self.control.deadline()
    }
}

/// They are not for the person here.
fn without_questions(mut outputs: Vec<Output>) -> Vec<Output> {
    outputs.retain(|output| !matches!(output, Output::Chat(DevicesEvent::Question(_))));
    outputs
}

fn has_newest_list(manager: PublicKey, devices: &mut Devices) -> bool {
    let newest = devices.unit().map(|unit| unit.role.version);
    newest.is_some() && devices.seat_mut().seen(manager).has == newest
}
