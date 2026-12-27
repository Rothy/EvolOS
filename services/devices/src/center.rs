//! Puts the list and the lines together: one side is the chat, the other one
//! the network.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_protocol::{
    ConnectionEvent, DeviceConnectionRequest, DeviceListRequest, DevicesEvent, DevicesRequest,
    PairingProblem,
};
use evolos_secure::{Identity, Random};

use crate::{
    devices::{Devices, Input, NotAdded, Output},
    lines::{Lines, Step},
    pairing::Paired,
    saved::Unreadable,
    stick::OnStick,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Chat(DevicesEvent),
    Network(DeviceConnectionRequest),
}

pub struct Center {
    pub devices: Devices,
    pub on_stick: OnStick,
    lines: Lines,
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
        }
        Ok(is_new)
    }

    /// The next part of the list for the stick, if it is not there yet.
    pub fn next_save(&mut self) -> Option<DeviceListRequest> {
        self.on_stick.next_request(&self.devices)
    }

    /// The public key of this EvolOS.
    pub fn own_key(&self) -> Option<PublicKey> {
        self.me.as_ref().map(|me| PublicKey(*me.public()))
    }

    /// Takes a device into the list after pairing. The visits begin at once.
    pub fn paired(&mut self, name: &str, paired: &Paired) -> Result<Vec<Effect>, PairingProblem> {
        let result = self.devices.paired(paired.key, name, &paired.addresses);
        let outputs = result.map_err(|problem| match problem {
            NotAdded::Full => PairingProblem::Full,
            NotAdded::Name | NotAdded::Known => PairingProblem::Name,
        })?;
        self.on_stick.changed();
        Ok(Self::chat_only(outputs))
    }

    /// Nothing is sent to a device by these.
    fn chat_only(outputs: Vec<Output>) -> Vec<Effect> {
        let events = outputs.into_iter().filter_map(|output| match output {
            Output::Chat(event) => Some(Effect::Chat(event)),
            Output::Send { .. } | Output::Disconnect(_) => None,
        });
        events.collect()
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
        self.follow(Vec::from([Step::Device(Input::ChatConnected)]), now)
    }

    pub fn chat(&mut self, request: DevicesRequest, now: Duration) -> Vec<Effect> {
        self.on_stick.changed();
        if let DevicesRequest::StartUnit(name) = &request {
            let mut id = [0; 16];
            let id = (self.random)(&mut id).then_some(id);
            return Vec::from([Effect::Chat(self.devices.start_unit(name, id))]);
        }
        self.follow(Vec::from([Step::Device(Input::Chat(request))]), now)
    }

    pub fn network(&mut self, event: ConnectionEvent, now: Duration) -> Vec<Effect> {
        let Some(me) = &self.me else {
            return Vec::new();
        };
        let steps = self.lines.event(event, me, now);
        self.follow(steps, now)
    }

    /// Does what is due.
    pub fn go_on(&mut self, now: Duration) -> Vec<Effect> {
        let mut effects = self.follow(Vec::from([Step::Device(Input::Nothing)]), now);
        if self.has_network && self.me.is_some() {
            let steps = self.lines.go_on(&self.devices, now);
            effects.extend(self.follow(steps, now));
        }
        effects
    }

    pub fn deadline(&self, now: Duration) -> Option<Duration> {
        let lines = (self.has_network && self.me.is_some())
            .then(|| self.lines.deadline(&self.devices, now))
            .flatten();
        [self.devices.deadline(), lines].into_iter().flatten().min()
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
                self.on_stick.changed();
            }
            for output in self.devices.handle(input, now) {
                match output {
                    Output::Chat(event) => effects.push(Effect::Chat(event)),
                    Output::Send {
                        device,
                        number,
                        request,
                    } => steps.extend(self.lines.send(device, number, &request, now)),
                    Output::Disconnect(device) => steps.extend(self.lines.forget(device)),
                }
            }
        }
        effects
    }
}
