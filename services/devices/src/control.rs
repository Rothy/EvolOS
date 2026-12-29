//! What Automation gets to know and what becomes of its wishes, see
//! docs/adr/0056-automation-beside-devices.md
//!
//! It has a queue of its own, so an Automation that is slow or broken never
//! holds up the chat. Things are states: only the newest one is sent, and nothing
//! piles up here.

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    vec::Vec,
};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    ControlEvent, ControlProblem, ControlRequest, DeviceProblem, DeviceThing, DevicesEvent,
    MAX_WISHES, Question, ThingId,
};

use crate::{
    device::{
        Asker, Device, Wish,
        things::{Basis, owner},
    },
    devices::{Devices, Output},
};

/// How long a question waits for a person.
const PATIENCE: Duration = Duration::from_secs(60);
/// Between two tries to send to an Automation that does not read.
const FIRST_RETRY: Duration = Duration::from_millis(1);
const LAST_RETRY: Duration = Duration::from_secs(1);

struct Open {
    /// Of this service. Automation could use its own ones twice.
    number: u32,
    id: u32,
    device: PublicKey,
    thing: ThingId,
    on: bool,
    /// `None` while the device has to do it.
    asked: Option<Asked>,
}

/// A person has to decide.
struct Asked {
    until: Duration,
    basis: Basis,
}

#[derive(Default)]
pub struct Control {
    is_connected: bool,
    /// The list was read from the stick.
    has_list: bool,
    /// What Automation was told last. `None` before the first time.
    is_active: Option<bool>,
    is_complete: bool,
    /// The things that Automation knows, by their owner.
    told: BTreeMap<[u8; 16], Vec<DeviceThing>>,
    /// Keys of devices that may be different from that.
    stale: BTreeSet<[u8; 32]>,
    /// What is new about the last devices that were compared.
    ready: VecDeque<ControlEvent>,
    wishes: Vec<Open>,
    /// What devices answered to wishes.
    results: Vec<(u32, Result<bool, DeviceProblem>)>,
    /// With the device, because its new state is sent before.
    answers: VecDeque<(Option<PublicKey>, ControlEvent)>,
    count: u32,
}

impl Control {
    /// Nothing is sent before that, or all things would look gone.
    pub fn loaded(&mut self) {
        self.has_list = true;
    }

    /// Somebody new is there. The numbers go on, so nothing old can look like an
    /// answer to them.
    pub fn connected(&mut self, devices: &mut Devices) -> Vec<Output> {
        let outputs = self.lost(devices);
        self.is_connected = true;
        outputs
    }

    pub fn lost(&mut self, devices: &mut Devices) -> Vec<Output> {
        let is_asking = self.wishes.iter().any(|wish| wish.asked.is_some());
        *self = Control {
            has_list: self.has_list,
            count: self.count,
            ..Control::default()
        };
        devices.all.iter_mut().for_each(Device::end_wishes);
        let ended = is_asking.then_some(Output::Chat(DevicesEvent::Question(None)));
        ended.into_iter().collect()
    }

    /// Whether another wish may arrive. It waits in the channel until Automation
    /// has taken the answers to the last ones.
    pub fn hears(&self) -> bool {
        self.is_connected && self.has_list && self.answers.is_empty()
    }

    /// The chat hears of each change, and so does this.
    pub fn heard(&mut self, event: &DevicesEvent) {
        if !self.is_connected {
            return;
        }
        match event {
            DevicesEvent::Device(info) => {
                self.stale.insert(info.key.0);
            }
            DevicesEvent::Removed(key) => {
                self.stale.remove(&key.0);
                let gone = self.told.remove(&owner(key)).unwrap_or_default();
                let gone = gone.into_iter().map(|thing| ControlEvent::Gone(thing.id));
                self.ready.extend(gone);
            }
            _ => {}
        }
    }

    /// Kept until [`Control::settle`].
    pub fn answered(&mut self, number: u32, result: Result<bool, DeviceProblem>) {
        self.results.push((number, result));
    }

    /// The next message. Asked for only while Automation reads.
    pub fn next(&mut self, devices: &Devices) -> Option<ControlEvent> {
        if !self.is_connected || !self.has_list {
            return None;
        }
        let is_active = !devices.is_passive();
        if self.is_active != Some(is_active) {
            self.is_active = Some(is_active);
            self.stale = devices.keys().map(|key| key.0).collect();
            return Some(ControlEvent::Active(is_active));
        }
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some(event);
            }
            let first = self.answers.front().map(|(device, _)| *device);
            if let Some(device) = first {
                match device.filter(|device| self.stale.remove(&device.0)) {
                    Some(device) => self.compare(device, devices, is_active),
                    None => return self.answers.pop_front().map(|(_, answer)| answer),
                }
            } else if let Some(key) = self.stale.pop_first() {
                self.compare(PublicKey(key), devices, is_active);
            } else if !core::mem::replace(&mut self.is_complete, true) {
                return Some(ControlEvent::Complete);
            } else {
                return None;
            }
        }
    }

    fn compare(&mut self, key: PublicKey, devices: &Devices, is_active: bool) {
        let Some(device) = devices.all.iter().find(|device| device.key == key) else {
            return;
        };
        let new = device.things(is_active);
        let old = self.told.insert(device.owner, new.clone());
        let old = old.unwrap_or_default();
        let gone = old
            .iter()
            .filter(|old| new.iter().all(|new| new.id != old.id));
        let gone = gone.map(|old| ControlEvent::Gone(old.id.clone()));
        self.ready.extend(gone);
        let changed = new.into_iter().filter(|new| !old.contains(new));
        self.ready.extend(changed.map(ControlEvent::Thing));
    }

    pub fn wish(
        &mut self,
        request: ControlRequest,
        devices: &mut Devices,
        now: Duration,
    ) -> Vec<Output> {
        let ControlRequest::Switch { id, thing, on } = request else {
            // Built in the next step.
            return Vec::new();
        };
        let mut all = devices.all.iter();
        let device = all.find(|one| one.owner == thing.owner && one.has_thing(&thing.name));
        let device = match device {
            _ if self.wishes.len() >= MAX_WISHES => Err(ControlProblem::Busy),
            _ if devices.is_fixed() => Err(ControlProblem::Passive),
            Some(device) => Ok(device.key),
            None => Err(ControlProblem::Unknown),
        };
        let device = match device {
            Ok(device) => device,
            Err(problem) => {
                let failed = ControlEvent::Failed { id, problem };
                self.answers.push_back((None, failed));
                return Vec::new();
            }
        };
        self.count = self.count.wrapping_add(1);
        let wish = Open {
            number: self.count,
            id,
            device,
            thing,
            on,
            asked: None,
        };
        let outputs = switch(&wish, false, devices, now);
        self.wishes.push(wish);
        outputs
    }

    /// What a person said. An answer that is too late belongs to no question.
    pub fn answer(
        &mut self,
        number: u32,
        agreed: bool,
        devices: &mut Devices,
        now: Duration,
    ) -> Vec<Output> {
        // Something may have happened since they saw the question.
        let mut outputs = self.settle(devices, now);
        let mut wishes = self.wishes.iter_mut();
        let wish = wishes.find(|wish| wish.number == number && wish.asked.is_some());
        let Some(wish) = wish else {
            return outputs;
        };
        wish.asked = None;
        outputs.push(Output::Chat(DevicesEvent::Question(None)));
        if agreed {
            outputs.extend(switch(wish, true, devices, now));
        } else {
            self.fail(number, ControlProblem::Declined);
        }
        outputs
    }

    /// Hands on what devices answered, and looks whether the wishes still make
    /// sense. What comes out is only for the chat.
    pub fn settle(&mut self, devices: &Devices, now: Duration) -> Vec<Output> {
        let mut outputs = Vec::new();
        for (number, result) in core::mem::take(&mut self.results) {
            match result {
                Ok(on) => self.end(number, |id| ControlEvent::Switched { id, on }),
                Err(DeviceProblem::Consent) => {
                    outputs.extend(self.ask(number, devices, now));
                }
                Err(problem) => self.fail(number, reason(&problem)),
            }
        }
        // The list can be another one now, without the wishes of the old one.
        let forgotten = self.wishes.iter().filter(|wish| {
            let device = devices.all.iter().find(|one| one.key == wish.device);
            wish.asked.is_none() && device.is_none_or(|device| !device.has_wish(wish.number))
        });
        for number in forgotten.map(|wish| wish.number).collect::<Vec<u32>>() {
            self.fail(number, ControlProblem::Unconfirmed);
        }
        if let Some((number, problem)) = self.no_longer(devices, now) {
            self.fail(number, problem);
            outputs.push(Output::Chat(DevicesEvent::Question(None)));
        }
        outputs
    }

    /// The question that nobody has to answer any more, and why.
    fn no_longer(&self, devices: &Devices, now: Duration) -> Option<(u32, ControlProblem)> {
        let mut wishes = self.wishes.iter();
        let (wish, asked) = wishes.find_map(|wish| Some((wish, wish.asked.as_ref()?)))?;
        let problem = if devices.is_fixed() {
            ControlProblem::Passive
        } else {
            match basis(wish, devices) {
                Err(problem) => reason(&problem),
                Ok(basis) if basis == asked.basis && now < asked.until => return None,
                // Nobody has agreed to this.
                Ok(_) => ControlProblem::Declined,
            }
        };
        Some((wish.number, problem))
    }

    /// One question at a time.
    fn ask(&mut self, number: u32, devices: &Devices, now: Duration) -> Option<Output> {
        if self.wishes.iter().any(|wish| wish.asked.is_some()) {
            self.fail(number, ControlProblem::Busy);
            return None;
        }
        let mut wishes = self.wishes.iter_mut();
        let wish = wishes.find(|wish| wish.number == number)?;
        match basis(wish, devices) {
            Ok(basis) => {
                let until = now + PATIENCE;
                wish.asked = Some(Asked { until, basis });
                let waiting = ControlEvent::Waiting { id: wish.id };
                self.answers.push_back((Some(wish.device), waiting));
                self.question()
            }
            Err(problem) => {
                self.fail(number, reason(&problem));
                None
            }
        }
    }

    /// For the chat, and once more for a new one.
    pub fn question(&self) -> Option<Output> {
        let mut wishes = self.wishes.iter();
        let wish = wishes.find(|wish| wish.asked.is_some())?;
        Some(Output::Chat(DevicesEvent::Question(Some(Question {
            number: wish.number,
            thing: wish.thing.clone(),
            device: wish.device,
            function: wish.thing.name.clone(),
            on: wish.on,
        }))))
    }

    fn fail(&mut self, number: u32, problem: ControlProblem) {
        self.end(number, |id| ControlEvent::Failed { id, problem });
    }

    /// A wish of an earlier Automation has no answer.
    fn end(&mut self, number: u32, answer: impl FnOnce(u32) -> ControlEvent) {
        let mut wishes = self.wishes.iter();
        if let Some(at) = wishes.position(|wish| wish.number == number) {
            let wish = self.wishes.remove(at);
            self.answers.push_back((Some(wish.device), answer(wish.id)));
        }
    }

    /// When [`Control::settle`] has something to do at the latest.
    pub fn deadline(&self) -> Option<Duration> {
        let mut asked = self.wishes.iter().filter_map(|wish| wish.asked.as_ref());
        asked.next().map(|asked| asked.until)
    }
}

/// The device checks the rules now and again right before it gets the message.
fn switch(wish: &Open, agreed: bool, devices: &mut Devices, now: Duration) -> Vec<Output> {
    let what = Wish::Switch {
        function: wish.thing.name.clone(),
        on: wish.on,
        agreed,
    };
    let asker = Asker::Control(wish.number);
    devices.with(wish.device, |device| device.ask(asker, what, now))
}

fn basis(wish: &Open, devices: &Devices) -> Result<Basis, DeviceProblem> {
    let mut all = devices.all.iter();
    let device = all.find(|device| device.key == wish.device);
    let device = device.ok_or(DeviceProblem::UnknownDevice)?;
    device.basis(&wish.thing.name)
}

fn reason(problem: &DeviceProblem) -> ControlProblem {
    match problem {
        DeviceProblem::UnknownDevice | DeviceProblem::UnknownFunction => ControlProblem::Unknown,
        DeviceProblem::NotAnOutput => ControlProblem::NotAnOutput,
        DeviceProblem::Missing(_) | DeviceProblem::Changed => ControlProblem::NotAllowed,
        DeviceProblem::Consent => ControlProblem::Declined,
        DeviceProblem::Unreachable => ControlProblem::Unreachable,
        DeviceProblem::Unconfirmed => ControlProblem::Unconfirmed,
        DeviceProblem::Busy => ControlProblem::Busy,
        DeviceProblem::Passive => ControlProblem::Passive,
        // The others are about setup and firmware.
        _ => ControlProblem::Refused,
    }
}

/// How long to wait before the next try to send, if Automation has not read since
/// this time. The longer it takes, the less it costs.
pub fn retry_after(waiting: Duration) -> Duration {
    (waiting / 2).clamp(FIRST_RETRY, LAST_RETRY)
}
