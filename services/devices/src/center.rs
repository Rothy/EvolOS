//! Puts the list, the lines to devices and those to other managers together:
//! one side is the chat, the other one the network.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    ConnectionEvent, ControlEvent, ControlRequest, DeviceConnectionRequest, DeviceListRequest,
    DevicesEvent, DevicesRequest, PairingProblem, Saving, UnitConnectionEvent,
    UnitConnectionRequest,
};
use evolos_secure::{Identity, Random};
use evolos_unit::{Act, Managers, News, Order, PartName, Unreadable};

use crate::{
    control::Control,
    devices::{Devices, Input, NotAdded, Output},
    lines::{Lines, Step},
    pairing::Paired,
    stick::OnStick,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Chat(DevicesEvent),
    Network(DeviceConnectionRequest),
    Units(UnitConnectionRequest),
}

pub struct Center {
    pub devices: Devices,
    pub on_stick: OnStick,
    lines: Lines,
    managers: Managers<Devices>,
    /// For Automation.
    control: Control,
    /// Other managers may need a newer list.
    may_share: bool,
    random: Random,
    me: Option<Identity>,
    has_network: bool,
}

impl Center {
    pub fn new(random: Random) -> Self {
        Center {
            devices: Devices::default(),
            on_stick: OnStick::default(),
            lines: Lines::new(random),
            managers: Managers::new(random),
            control: Control::default(),
            may_share: true,
            random,
            me: None,
            has_network: false,
        }
    }

    /// Takes a part of the list from the stick. Returns whether these are new
    /// devices. A stick without a key for this EvolOS gets one.
    pub fn loaded(&mut self, data: &[u8], last: bool) -> Result<bool, Unreadable> {
        let is_new = self.on_stick.receive(data, last, &mut self.devices)?;
        if is_new {
            if self.devices.private_key().is_none()
                && let Ok(new) = Identity::new(self.random)
            {
                self.devices.set_private_key(*new.private());
                self.on_stick.changed();
            }
            let key = self.devices.private_key();
            self.me = key.map(Identity::from_private);
            self.control.loaded();
        }
        Ok(is_new)
    }

    /// Something may be different from what others have.
    fn changed(&mut self) {
        self.on_stick.changed();
        self.may_share = true;
    }

    /// What became of the last list for the stick.
    pub fn saved(&mut self, saving: Saving) {
        self.managers.cannot_save = saving == Saving::Fails;
    }

    /// A part of a file with firmware arrived.
    pub fn firmware(&mut self, chip: &str, start: u32, length: u32, data: &[u8]) {
        self.devices.file_arrived(chip, start, length, data);
    }

    pub fn storage_connected(&mut self) {
        self.on_stick.storage_connected();
        self.devices.updating.storage_connected();
    }

    /// The next message for the storage: a part of the list that is not on the
    /// stick yet, or a question for firmware.
    pub fn next_save(&mut self) -> Option<DeviceListRequest> {
        let save = self.on_stick.next_request(&self.devices);
        save.or_else(|| self.devices.updating.next_request())
    }

    /// The public key of this EvolOS.
    pub fn own_key(&self) -> Option<PublicKey> {
        self.me.as_ref().map(|me| PublicKey(*me.public()))
    }

    /// Takes a device into the list after pairing. The visits begin at once.
    pub fn paired(&mut self, name: &str, paired: &Paired) -> Result<Vec<Effect>, PairingProblem> {
        if self.devices.is_fixed() {
            return Err(PairingProblem::Passive);
        }
        let result = self.devices.paired(paired.key, name, &paired.addresses);
        let outputs = result.map_err(|problem| match problem {
            NotAdded::Full => PairingProblem::Full,
            NotAdded::Name | NotAdded::Known => PairingProblem::Name,
        })?;
        self.changed();
        Ok(self.told(outputs))
    }

    /// Nothing is sent to a device by these.
    fn told(&mut self, outputs: Vec<Output>) -> Vec<Effect> {
        let mut effects = Vec::new();
        for output in outputs {
            match output {
                Output::Chat(event) => {
                    self.control.heard(&event);
                    effects.push(Effect::Chat(event));
                }
                Output::Control { number, result } => self.control.answered(number, result),
                Output::Send { .. } | Output::Disconnect(_) => {}
            }
        }
        effects
    }

    /// Whether this EvolOS can prove who it is.
    pub fn has_key(&self) -> bool {
        self.me.is_some()
    }

    pub fn network_connected(&mut self, now: Duration) -> Vec<Effect> {
        let effects = self.network_lost(now);
        self.has_network = true;
        effects
    }

    pub fn network_lost(&mut self, now: Duration) -> Vec<Effect> {
        self.has_network = false;
        let steps = self.lines.network_lost(now);
        self.follow(steps, now)
    }

    pub fn chat_connected(&mut self, now: Duration) -> Vec<Effect> {
        let acts = self.managers.chat_connected();
        self.act(acts);
        let mut effects = self.follow(Vec::from([Step::Device(Input::ChatConnected)]), now);
        // It needs the device in its list to show what this is about.
        let question = self.control.question();
        effects.extend(self.told(question.into_iter().collect()));
        effects
    }

    pub fn control_connected(&mut self) -> Vec<Effect> {
        let outputs = self.control.connected(&mut self.devices);
        self.told(outputs)
    }

    pub fn control_lost(&mut self) -> Vec<Effect> {
        let outputs = self.control.lost(&mut self.devices);
        self.told(outputs)
    }

    /// Whether Automation may ask for more.
    pub fn hears_control(&self) -> bool {
        self.control.hears()
    }

    /// The next message for Automation, while it reads.
    pub fn next_control(&mut self) -> Option<ControlEvent> {
        self.control.next(&self.devices)
    }

    /// A wish of Automation. It changes nothing in the list.
    pub fn control(&mut self, request: ControlRequest, now: Duration) -> Vec<Effect> {
        let outputs = self.control.wish(request, &mut self.devices, now);
        let mut effects = self.follow_all(outputs, now);
        effects.extend(self.settle(now));
        effects
    }

    fn settle(&mut self, now: Duration) -> Vec<Effect> {
        let outputs = self.control.settle(&self.devices, now);
        self.told(outputs)
    }

    pub fn units_connected(&mut self, now: Duration) -> Vec<Effect> {
        let acts = self.managers.network_connected(&mut self.devices, now);
        self.act(acts)
    }

    pub fn units_lost(&mut self, now: Duration) -> Vec<Effect> {
        let acts = self.managers.network_lost(&mut self.devices, now);
        self.act(acts)
    }

    pub fn units(&mut self, event: UnitConnectionEvent, now: Duration) -> Vec<Effect> {
        let Some(me) = &self.me else {
            return Vec::new();
        };
        let acts = self.managers.event(event, &mut self.devices, me, now);
        self.changed();
        self.act(acts)
    }

    fn act(&mut self, acts: Vec<Act<Vec<Output>>>) -> Vec<Effect> {
        let mut effects = Vec::new();
        for act in acts {
            match act {
                Act::Network(request) => effects.push(Effect::Units(request)),
                Act::News(news) => effects.push(Effect::Chat(event(news))),
                Act::Changed(outputs) => effects.extend(self.told(outputs)),
                // Built in the next step.
                Act::Message { .. } => {}
            }
        }
        effects
    }

    pub fn chat(&mut self, request: DevicesRequest, now: Duration) -> Vec<Effect> {
        let mut effects = match request {
            DevicesRequest::Answer { number, agreed } => {
                let outputs = self.control.answer(number, agreed, &mut self.devices, now);
                self.follow_all(outputs, now)
            }
            request => self.asked(request, now),
        };
        effects.extend(self.settle(now));
        effects
    }

    fn asked(&mut self, request: DevicesRequest, now: Duration) -> Vec<Effect> {
        self.changed();
        if let Some(order) = order(&request) {
            let me = self.me.as_ref();
            let acts = self.managers.order(order, &mut self.devices, me, now);
            return self.act(acts);
        }
        match request {
            DevicesRequest::StartUnit(name) => {
                let mut id = [0; 16];
                let id = (self.random)(&mut id).then_some(id);
                Vec::from([Effect::Chat(self.devices.start_unit(&name, id))])
            }
            request => self.follow(Vec::from([Step::Device(Input::Chat(request))]), now),
        }
    }

    pub fn network(&mut self, event: ConnectionEvent, now: Duration) -> Vec<Effect> {
        let Some(me) = &self.me else {
            return Vec::new();
        };
        let steps = self.lines.event(event, me, now);
        let mut effects = self.follow(steps, now);
        effects.extend(self.settle(now));
        effects
    }

    /// Does what is due.
    pub fn go_on(&mut self, now: Duration) -> Vec<Effect> {
        let mut effects = self.follow(Vec::from([Step::Device(Input::Nothing)]), now);
        if self.visits() {
            let steps = self.lines.go_on(&self.devices, now);
            effects.extend(self.follow(steps, now));
        } else if self.has_network {
            let steps = self.lines.stop(now);
            effects.extend(self.follow(steps, now));
        }
        let visits = self.visits();
        let mut outputs = self.devices.go_on_updating(visits, now);
        outputs.extend(self.devices.go_on_introducing(visits, now));
        if !outputs.is_empty() {
            self.changed();
            effects.extend(self.follow_all(outputs, now));
        }
        if core::mem::take(&mut self.may_share) {
            let random = self.random;
            self.devices.count_changes(|| {
                let mut stamp = [0; 4];
                // Without it, only a power cut at a bad moment matters.
                random(&mut stamp);
                u32::from_be_bytes(stamp)
            });
            self.on_stick.changed();
        }
        let acts = self.managers.go_on(&mut self.devices, now);
        // Somebody else can be the active manager now.
        if !acts.is_empty() {
            self.changed();
        }
        effects.extend(self.act(acts));
        effects.extend(self.settle(now));
        effects
    }

    pub fn deadline(&self, now: Duration) -> Option<Duration> {
        let lines = self
            .visits()
            .then(|| self.lines.deadline(&self.devices, now))
            .flatten();
        let managers = self.managers.deadline(&self.devices, now);
        let control = self.control.deadline();
        let all = [self.devices.deadline(), lines, managers, control];
        all.into_iter().flatten().min()
    }

    /// Devices obey only the active manager.
    fn visits(&self) -> bool {
        self.has_network && self.me.is_some() && self.devices.may_visit()
    }

    /// One step leads to the next, until something has to happen outside.
    fn follow(&mut self, steps: Vec<Step>, now: Duration) -> Vec<Effect> {
        let mut steps = VecDeque::from(steps);
        let mut effects = Vec::new();
        while let Some(step) = steps.pop_front() {
            let input = match step {
                Step::Network(request) => {
                    effects.push(Effect::Network(request));
                    continue;
                }
                Step::Device(input) => input,
            };
            // Its new address has to survive a restart.
            if let Input::Connected { .. } = input {
                self.changed();
            }
            for output in self.devices.handle(input, now) {
                steps.extend(self.carry(output, &mut effects, now));
            }
        }
        effects
    }

    fn follow_all(&mut self, outputs: Vec<Output>, now: Duration) -> Vec<Effect> {
        let mut effects = Vec::new();
        for output in outputs {
            let steps = self.carry(output, &mut effects, now);
            effects.extend(self.follow(steps, now));
        }
        effects
    }

    fn carry(&mut self, output: Output, effects: &mut Vec<Effect>, now: Duration) -> Vec<Step> {
        match output {
            output @ (Output::Chat(_) | Output::Control { .. }) => {
                effects.extend(self.told(Vec::from([output])));
                Vec::new()
            }
            Output::Send {
                device,
                number,
                request,
            } => self.lines.send(device, number, &request, now),
            Output::Disconnect(device) => self.lines.forget(device),
        }
    }
}

/// What a person asked for, if it is about the unit.
fn order(request: &DevicesRequest) -> Option<Order> {
    Some(match request {
        DevicesRequest::FindUnits => Order::Find,
        DevicesRequest::JoinUnit(unit) => Order::Join(*unit),
        DevicesRequest::AllowJoin(name) => Order::Allow(name.clone()),
        DevicesRequest::SameDigits => Order::SameDigits,
        DevicesRequest::StopJoining => Order::StopJoining,
        DevicesRequest::RemoveManager(key) => Order::Remove(*key),
        DevicesRequest::LeaveUnit => Order::Leave,
        DevicesRequest::ChangeActive(key) => Order::ChangeActive(*key),
        DevicesRequest::TakeOver => Order::TakeOver,
        DevicesRequest::RunAutomation(key) => Order::Run(PartName::Automation, *key),
        _ => return None,
    })
}

fn event(news: News) -> DevicesEvent {
    match news {
        News::Unit(unit) => DevicesEvent::Unit(unit),
        News::Found { id, name } => DevicesEvent::UnitFound { id, name },
        News::Searched => DevicesEvent::UnitsSearched,
        News::Joining(joining) => DevicesEvent::Joining(joining),
        News::Changing(changing) => DevicesEvent::Changing(changing),
        News::Overruled { lost, more } => DevicesEvent::Overruled { lost, more },
    }
}
