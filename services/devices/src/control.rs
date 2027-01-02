//! What Automation gets to know and what becomes of its wishes, see
//! docs/adr/0056-automation-beside-devices.md
//!
//! It has a queue of its own, so an Automation that is slow or broken never
//! holds up the chat. Things are states: only the newest one is sent, and nothing
//! piles up here.
//!
//! There are two of them if Automation on another EvolOS uses the devices here. The
//! numbers of their wishes say whose they are.

mod names;
mod rules;
mod sensors;

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    vec::Vec,
};
use core::time::Duration;
use evolos_device::{PublicKey, Refusal};
use evolos_protocol::{
    ControlEvent, ControlProblem, DeviceProblem, DeviceThing, DevicesEvent, MAX_WISHES, OutputRule,
    Question, ThingId,
};

use crate::{
    device::{
        Answer, Asker, Device, Outcome, Wish,
        things::{Basis, owner},
    },
    devices::{Devices, Output},
};
use names::Names;
use rules::Rules;
use sensors::Sensors;

/// How long a question waits for a person.
const PATIENCE: Duration = Duration::from_secs(60);
/// Between two tries to send to an Automation that does not read.
const FIRST_RETRY: Duration = Duration::from_millis(1);
const LAST_RETRY: Duration = Duration::from_secs(1);
/// All wishes of another EvolOS have this bit in their number, and no others.
const ANOTHER: u32 = 1 << 31;

struct Open {
    /// Of this service. Automation could use its own ones twice.
    number: u32,
    id: u32,
    device: PublicKey,
    thing: ThingId,
    /// `None` if it is about the rule of this output.
    on: Option<bool>,
    /// `None` while the device has to do it.
    asked: Option<Asked>,
}

/// A person has to decide.
struct Asked {
    until: Duration,
    basis: Basis,
}

/// What goes with an answer.
enum Order {
    Alone,
    /// The new state of this device is sent before.
    After(PublicKey),
    /// The word of this device about the rule of the output follows, also if it is as
    /// before.
    Before(PublicKey, ThingId),
}

#[derive(Default)]
pub struct Control {
    is_another: bool,
    is_connected: bool,
    /// Whether its wishes are carried out. `None` until that is known.
    serves: Option<bool>,
    /// What Automation was told last. `None` before the first time.
    is_active: Option<bool>,
    is_complete: bool,
    /// The things that Automation knows, by their owner.
    told: BTreeMap<[u8; 16], Vec<DeviceThing>>,
    /// Keys of devices that may be different from that.
    stale: BTreeSet<[u8; 32]>,
    /// What is new about the last devices that were compared.
    ready: VecDeque<ControlEvent>,
    sensors: Sensors,
    /// The other EvolOS is an older one and does not know them.
    pub without_sensors: bool,
    names: Names,
    /// The same for the names of devices.
    pub without_names: bool,
    rules: Rules,
    /// The same for what devices do by themselves.
    pub without_rules: bool,
    wishes: Vec<Open>,
    /// What devices answered to wishes.
    results: Vec<(u32, Result<Answer, DeviceProblem>)>,
    answers: VecDeque<(Order, ControlEvent)>,
    count: u32,
}

impl Control {
    /// For the Automation of another EvolOS.
    pub fn for_another() -> Self {
        Control {
            is_another: true,
            serves: Some(true),
            ..Control::default()
        }
    }

    /// Whether a wish with this number came from the Automation of another EvolOS.
    pub fn is_of_another(number: u32) -> bool {
        number & ANOTHER != 0
    }

    /// Whether Automation here may switch something. Nothing is told before that is
    /// known, or all things would look gone. What no device has heard yet when it
    /// ends does not happen.
    pub fn serve(&mut self, serves: bool, devices: &mut Devices) {
        if self.serves == Some(true) && !serves {
            self.end_wishes(devices);
        }
        self.serves = Some(serves);
    }

    fn end_wishes(&self, devices: &mut Devices) {
        let is_another = self.is_another;
        let is_own = |number| Control::is_of_another(number) == is_another;
        for device in &mut devices.all {
            device.end_wishes(is_own);
        }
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
            is_another: self.is_another,
            serves: self.serves,
            count: self.count,
            ..Control::default()
        };
        self.end_wishes(devices);
        let ended = is_asking.then_some(Output::Chat(DevicesEvent::Question(None)));
        ended.into_iter().collect()
    }

    /// Whether another wish may arrive. It waits in the channel until Automation
    /// has taken the answers to the last ones.
    pub fn hears(&self) -> bool {
        self.is_connected && self.serves.is_some() && self.answers.is_empty()
    }

    /// Whether it has as many wishes as it may have, with those whose answers it
    /// has not taken yet. A word that a person has to decide is no answer: its wish
    /// is still open, and the other side counts it once.
    pub fn is_full(&self) -> bool {
        let is_end = |event: &ControlEvent| !matches!(event, ControlEvent::Waiting { .. });
        let ended = self.answers.iter().filter(|(_, event)| is_end(event));
        self.wishes.len() + ended.count() >= MAX_WISHES
    }

    /// Whether [`Control::next`] can have something.
    pub fn has_news(&self) -> bool {
        self.is_connected
            && !(self.is_complete
                && self.stale.is_empty()
                && self.ready.is_empty()
                && (self.without_sensors || self.sensors.is_quiet())
                && self.answers.is_empty())
    }

    /// The chat hears of each change, and so does this.
    pub fn heard(&mut self, event: &DevicesEvent) {
        if !self.is_connected {
            return;
        }
        match event {
            DevicesEvent::Device(info) => {
                self.stale.insert(info.key.0);
                self.sensors.changed(info.key);
            }
            DevicesEvent::Removed(key) => {
                self.stale.remove(&key.0);
                let gone = self.told.remove(&owner(key)).unwrap_or_default();
                for thing in gone {
                    self.rules.forget(&thing.id);
                    self.ready.push_back(ControlEvent::Gone(thing.id));
                }
                self.ready.extend(self.sensors.removed(*key));
                self.ready.extend(self.names.removed(owner(key)));
            }
            _ => {}
        }
    }

    /// The sensors of this device have something new.
    pub fn measured(&mut self, device: PublicKey) {
        if self.is_connected {
            self.sensors.changed(device);
        }
    }

    /// Kept until [`Control::settle`].
    pub fn answered(&mut self, number: u32, result: Result<Answer, DeviceProblem>) {
        self.results.push((number, result));
    }

    /// The next message. Asked for only while Automation reads.
    pub fn next(&mut self, devices: &Devices) -> Option<ControlEvent> {
        let serves = self.serves.filter(|_| self.is_connected)?;
        let is_active = serves && !devices.is_passive();
        if self.is_active != Some(is_active) {
            self.is_active = Some(is_active);
            self.stale = devices.keys().map(|key| key.0).collect();
            self.sensors.all_changed(devices);
            // Whoever hears that it is not active forgets them.
            self.rules = Rules::default();
            return Some(ControlEvent::Active(is_active));
        }
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some(event);
            }
            if let Some((Order::After(device), _)) = self.answers.front()
                && self.stale.remove(&device.0)
            {
                let device = *device;
                self.compare(device, devices, is_active);
            } else if let Some((order, answer)) = self.answers.pop_front() {
                // Not sooner, because an answer before this one can send it too.
                if let Order::Before(device, output) = order {
                    self.rules.forget(&output);
                    self.stale.insert(device.0);
                }
                return Some(answer);
            } else if let Some(key) = self.stale.pop_first() {
                self.compare(PublicKey(key), devices, is_active);
            } else if !self.without_sensors
                && let Some(event) = self.sensors.next(devices, is_active, self.is_complete)
            {
                return Some(event);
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
        if !self.without_names {
            self.ready.extend(self.names.told(device));
        }
        let new = device.things(is_active);
        let old = self.told.insert(device.owner, new.clone());
        let old = old.unwrap_or_default();
        for old in &old {
            if new.iter().all(|new| new.id != old.id) {
                self.rules.forget(&old.id);
                self.ready.push_back(ControlEvent::Gone(old.id.clone()));
            }
        }
        for new in new {
            let knows_rules = is_active && !self.without_rules;
            let rule = knows_rules.then(|| self.rules.told(device, &new.id));
            let rule = rule.flatten();
            // Both are from the same moment, so the state comes again with its rule.
            if rule.is_some() || !old.contains(&new) {
                self.ready.extend(rule);
                self.ready.push_back(ControlEvent::Thing(new));
            }
        }
    }

    pub fn wish(
        &mut self,
        id: u32,
        thing: ThingId,
        on: bool,
        devices: &mut Devices,
        now: Duration,
    ) -> Vec<Output> {
        match self.open(id, thing, Some(on), devices) {
            Some(wish) => switch(wish, on, false, devices, now),
            None => Vec::new(),
        }
    }

    /// The device shall do this by itself, or nothing any more.
    pub fn keep_rule(
        &mut self,
        id: u32,
        output: ThingId,
        [rule, instead_of]: [Option<OutputRule>; 2],
        devices: &mut Devices,
        now: Duration,
    ) -> Vec<Output> {
        self.rule(id, output, devices, |device, asker, output| {
            device.keep_rule(asker, output, rule, instead_of, now)
        })
    }

    /// The rule of this output counts again.
    pub fn resume(
        &mut self,
        id: u32,
        output: ThingId,
        devices: &mut Devices,
        now: Duration,
    ) -> Vec<Output> {
        self.rule(id, output, devices, |device, asker, output| {
            device.ask(asker, Wish::Resume(output.into()), now)
        })
    }

    fn rule(
        &mut self,
        id: u32,
        output: ThingId,
        devices: &mut Devices,
        ask: impl FnOnce(&mut Device, Asker, &str) -> Outcome,
    ) -> Vec<Output> {
        let Some(wish) = self.open(id, output, None, devices) else {
            return Vec::new();
        };
        let asker = Asker::Control(wish.number);
        devices.with(wish.device, |device| ask(device, asker, &wish.thing.name))
    }

    /// `None` if it has its answer already.
    fn open(
        &mut self,
        id: u32,
        thing: ThingId,
        on: Option<bool>,
        devices: &Devices,
    ) -> Option<&Open> {
        let mut all = devices.all.iter();
        let device = all.find(|one| one.owner == thing.owner && one.has_thing(&thing.name));
        let device = match device {
            _ if self.wishes.len() >= MAX_WISHES => Err(ControlProblem::Busy),
            _ if self.is_refused(devices) => Err(ControlProblem::Passive),
            Some(device) => Ok(device.key),
            None => Err(ControlProblem::Unknown),
        };
        let device = match device {
            Ok(device) => device,
            Err(problem) => {
                self.refuse(id, problem);
                return None;
            }
        };
        self.count = self.count.wrapping_add(1) & !ANOTHER;
        self.wishes.push(Open {
            number: self.count | if self.is_another { ANOTHER } else { 0 },
            id,
            device,
            thing,
            on,
            asked: None,
        });
        self.wishes.last()
    }

    pub fn refuse(&mut self, id: u32, problem: ControlProblem) {
        let failed = ControlEvent::Failed { id, problem };
        self.answers.push_back((Order::Alone, failed));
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
        match wish.on.filter(|_| agreed) {
            Some(on) => outputs.extend(switch(wish, on, true, devices, now)),
            None => self.fail(number, ControlProblem::Declined),
        }
        outputs
    }

    /// Hands on what devices answered, and looks whether the wishes still make
    /// sense. What comes out is only for the chat.
    pub fn settle(&mut self, devices: &Devices, now: Duration) -> Vec<Output> {
        let mut outputs = Vec::new();
        for (number, result) in core::mem::take(&mut self.results) {
            match result {
                Ok(Answer::Is(on)) => self.end(number, |id| ControlEvent::Switched { id, on }),
                Ok(Answer::Ruled) => self.end_rule(number, |id| ControlEvent::Ruled { id }),
                Ok(Answer::OtherRule) => self.fail(number, ControlProblem::Changed),
                // Nobody is asked whether a device may do harm by itself.
                Err(DeviceProblem::Consent) if self.is_about_rule(number) => {
                    self.fail(number, ControlProblem::NotAllowed);
                }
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
        let problem = if self.is_refused(devices) {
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

    fn is_refused(&self, devices: &Devices) -> bool {
        devices.is_fixed() || self.serves != Some(true)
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
                self.answers.push_back((Order::After(wish.device), waiting));
                let question = self.question()?;
                Some(Output::Chat(DevicesEvent::Question(Some(question))))
            }
            Err(problem) => {
                self.fail(number, reason(&problem));
                None
            }
        }
    }

    /// What a person has to decide now.
    pub fn question(&self) -> Option<Question> {
        let mut wishes = self.wishes.iter();
        let wish = wishes.find(|wish| wish.asked.is_some())?;
        Some(Question {
            number: wish.number,
            thing: wish.thing.clone(),
            device: wish.device,
            function: wish.thing.name.clone(),
            on: wish.on?,
        })
    }

    fn is_about_rule(&self, number: u32) -> bool {
        let mut wishes = self.wishes.iter();
        wishes.any(|wish| wish.number == number && wish.on.is_none())
    }

    fn fail(&mut self, number: u32, problem: ControlProblem) {
        let failed = |id| ControlEvent::Failed { id, problem };
        match problem {
            ControlProblem::Unconfirmed => self.end_rule(number, failed),
            _ => self.end(number, failed),
        }
    }

    /// With this answer, Automation believes something about the rule of the output.
    /// Somebody can have switched it since then, and after a doubt, also about a switch,
    /// nobody knows whether the rule waits. So the word of the device has to come after it.
    fn end_rule(&mut self, number: u32, answer: impl FnOnce(u32) -> ControlEvent) {
        if let Some(at) = self.wishes.iter().position(|wish| wish.number == number) {
            let wish = self.wishes.remove(at);
            let order = Order::Before(wish.device, wish.thing);
            self.answers.push_back((order, answer(wish.id)));
        }
    }

    /// A wish of an earlier Automation has no answer.
    fn end(&mut self, number: u32, answer: impl FnOnce(u32) -> ControlEvent) {
        let mut wishes = self.wishes.iter();
        if let Some(at) = wishes.position(|wish| wish.number == number) {
            let wish = self.wishes.remove(at);
            let order = Order::After(wish.device);
            self.answers.push_back((order, answer(wish.id)));
        }
    }

    /// When [`Control::settle`] has something to do at the latest.
    pub fn deadline(&self) -> Option<Duration> {
        if !self.results.is_empty() {
            return Some(Duration::ZERO);
        }
        let mut asked = self.wishes.iter().filter_map(|wish| wish.asked.as_ref());
        asked.next().map(|asked| asked.until)
    }
}

/// The device checks the rules now and again right before it gets the message.
fn switch(
    wish: &Open,
    on: bool,
    agreed: bool,
    devices: &mut Devices,
    now: Duration,
) -> Vec<Output> {
    let what = Wish::Switch {
        function: wish.thing.name.clone(),
        on,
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
        DeviceProblem::OldFirmware => ControlProblem::TooOld,
        DeviceProblem::Refused(Refusal::TooManyRules) => ControlProblem::Full,
        // The others are about setup and firmware.
        _ => ControlProblem::Refused,
    }
}

/// How long to wait before the next try to send, if Automation has not read since
/// this time. The longer it takes, the less it costs.
pub fn retry_after(waiting: Duration) -> Duration {
    (waiting / 2).clamp(FIRST_RETRY, LAST_RETRY)
}
